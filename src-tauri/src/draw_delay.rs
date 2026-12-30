//! How long the drawn levels wait so that they move with the sound.
//!
//! The analyzer reads an auxiliary MPD output that runs in real time from the
//! block it starts at. When it starts while music is already playing, that
//! block is the one being *written* to the real output, heard only after the
//! output buffers. After a seek with the drawing already on, both start
//! together. Only the frames for the screen wait here; no audio passes through.
//!
//! Outputs that start together are also a problem for the sound: MPD changes
//! track only when the slowest output is done, and the drawing is then a whole
//! buffer behind, so the real output runs dry at the next change (125 to 200 ms
//! of silence, measured). `Timeline::realign_due` says when the drawing output
//! must be switched off and on again to join at the block being written. That
//! waits for the end of the track: until then a drawing that started together
//! keeps in MPD the music the real output has not played, and a pause followed
//! by a resume loses nothing.
//!
//! Measured with the packaged engines on a PipeWire null sink
//! (docs/VU-ESPECTRO-0.9.3.md). Direct is computed from the card's own buffers.

use crate::analyzer::{bass_only_bands, AudioLevelFrame, BASS_LATE_FRAMES};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const SHARED_MS: u32 = 1090;
const DIRECT_FALLBACK_MS: u32 = 1060;
const EQ_MS: u32 = 595;
const EQ_AFTER_SEEK_MS: u32 = 440;
/// If the realignment did not happen in time, MPD plays one period of silence at the
/// first natural track change and the drawing is ahead by that much afterwards.
const TRACK_CHANGE_MS: u32 = 125;
const MAX_MS: u32 = 3000;
/// MPD's own elapsed time wobbles by up to 0.15 s while music plays.
const SEEK_TOLERANCE: f64 = 0.3;
const TRACK_END_TOLERANCE: f64 = 2.5;
/// While the output buffers fill, MPD's elapsed time runs ahead of the clock.
const FILLED_TOLERANCE: f64 = 0.2;
const FILLED_FOR: Duration = Duration::from_millis(300);
/// Time left in the track when the drawing is realigned; status is read every 500 ms.
const REALIGN_LEFT: f64 = 4.0;
/// The first buffers of a track are being written; the drawing cannot join well yet.
const FIRST_BUFFERS: f64 = 1.5;

/// How far the engine's `elapsed` runs ahead of the sound while music plays: what a lyric
/// line waits for, with or without the drawing. It is the output buffers, so seeking, pausing
/// and changing track leave it as it was (measured by `tools/audio-check/lyrics.py`; the
/// shorter wait of the drawing after a seek through the equalizer is its own alone).
pub(crate) fn sound_delay_ms(direct: bool, equalizer: bool, pid: u32) -> u32 {
    let measured = if equalizer { EQ_MS }
        else if direct { direct_buffered_ms(pid).unwrap_or(DIRECT_FALLBACK_MS) }
        else { SHARED_MS };
    (measured as i32 + adjustment()).clamp(0, MAX_MS as i32) as u32
}

/// Fine adjustment for the closing test and Bluetooth; adds or removes ms.
fn adjustment() -> i32 {
    std::env::var("SONANTE_DRAW_DELAY_MS").ok()
        .and_then(|value| value.trim().parse::<i32>().ok()).unwrap_or(0).clamp(-2000, 2000)
}

/// Delay and generation in one word: a new generation discards waiting frames.
#[derive(Clone, Default)]
pub(crate) struct DrawDelay(Arc<AtomicU64>);

impl DrawDelay {
    fn set(&self, milliseconds: u32) {
        let generation = (self.0.load(Ordering::Acquire) >> 32) as u32;
        let next = u64::from(generation.wrapping_add(1)) << 32 | u64::from(milliseconds);
        self.0.store(next, Ordering::Release);
    }
    /// Changes the delay of the next frames and keeps those already waiting.
    fn extend(&self, milliseconds: u32) {
        let generation = self.0.load(Ordering::Acquire) >> 32 << 32;
        self.0.store(generation | u64::from(milliseconds), Ordering::Release);
    }
    fn get(&self) -> (u32, Duration) {
        let value = self.0.load(Ordering::Acquire);
        ((value >> 32) as u32, Duration::from_millis(value & 0xffff_ffff))
    }
}

/// Frames waiting for their moment on the screen.
#[derive(Default)]
pub(crate) struct WaitingFrames {
    generation: u32,
    frames: VecDeque<(Instant, AudioLevelFrame)>,
}

impl WaitingFrames {
    /// `behind` is the audio read after this frame in the same block.
    pub(crate) fn push(&mut self, mut frame: AudioLevelFrame, read_at: Instant, behind: Duration, delay: &DrawDelay) {
        let wait = self.follow(delay);
        // Freshness on the screen counts from the moment the frame is due.
        let shift = wait.saturating_sub(behind);
        frame.pcm_read_at_ms = frame.pcm_read_at_ms.map(|read| read + shift.as_millis() as u64);
        // The bass window is long, so its middle belongs to a frame before this one.
        // While that frame still waits it receives this bass, and nothing lags.
        if let Some(earlier) = self.frames.len().checked_sub(BASS_LATE_FRAMES) {
            let bass = bass_only_bands().min(frame.spectrum.len());
            let earlier = &mut self.frames[earlier].1.spectrum;
            if earlier.len() >= bass { earlier[..bass].copy_from_slice(&frame.spectrum[..bass]); }
        }
        self.frames.push_back((read_at + shift, frame));
    }
    pub(crate) fn due(&mut self, now: Instant, delay: &DrawDelay) -> Option<AudioLevelFrame> {
        self.follow(delay);
        if self.frames.front()?.0 > now { return None; }
        self.frames.pop_front().map(|(_, frame)| frame)
    }
    fn follow(&mut self, delay: &DrawDelay) -> Duration {
        let (generation, wait) = delay.get();
        if generation != self.generation {
            self.generation = generation;
            self.frames.clear();
        }
        wait
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Route { Direct, Shared, SharedEq }

#[derive(Clone)]
struct Position { song: String, elapsed: f64, duration: Option<f64>, at: Instant }

/// Commands that emptied MPD's outputs. The answers cannot always tell a "next"
/// pressed in the last second from the track ending by itself.
static RESTARTS: AtomicU64 = AtomicU64::new(0);

/// Called after MPD accepted a command from Sonante, wherever it came from.
pub(crate) fn command_accepted(command: &str) {
    if command.lines().any(|line| matches!(line.split_whitespace().next(),
        Some("play" | "playid" | "next" | "previous" | "seek" | "seekid" | "seekcur"))) {
        RESTARTS.fetch_add(1, Ordering::AcqRel);
    }
}

/// Follows what MPD answers to the analyzer and decides the delay.
pub(crate) struct Timeline {
    delay: DrawDelay,
    pid: u32,
    adjust_ms: i32,
    route: Option<Route>,
    playing: bool,
    position: Option<Position>,
    /// Both outputs started together and no track has changed since.
    together: bool,
    lead_ms: u32,
    /// The audio format, whose change reopens both outputs.
    format: Option<String>,
    /// The last of `RESTARTS` already taken into account.
    restarts: u64,
    commands: &'static AtomicU64,
    /// Since when the elapsed time follows the clock.
    steady: Option<Position>,
    aligned: bool,
}

impl Timeline {
    pub(crate) fn new(delay: DrawDelay, pid: u32) -> Self {
        let adjust_ms = adjustment();
        Self { delay, pid, adjust_ms, route: None, playing: false, position: None, together: false, lead_ms: 0,
            format: None, restarts: RESTARTS.load(Ordering::Acquire), commands: &RESTARTS, steady: None, aligned: false }
    }

    /// The track is about to end with the drawing as far behind as the output
    /// buffers. A stream without duration has no next track to protect.
    pub(crate) fn realign_due(&self) -> bool {
        self.playing && self.together && self.route.is_some()
            && self.position.as_ref().is_some_and(|position|
                position.duration.is_some_and(|end| end - position.elapsed < REALIGN_LEFT))
    }
    pub(crate) fn playing(&self) -> bool { self.playing }
    /// The real output has its buffers full again.
    pub(crate) fn filled(&self) -> bool {
        self.steady.as_ref().zip(self.position.as_ref())
            .is_some_and(|(since, now)| now.at.saturating_duration_since(since.at) >= FILLED_FOR)
    }
    /// The next enabling joins an output that is already full. Never due twice for one start.
    pub(crate) fn align(&mut self) {
        self.aligned = true;
        self.together = !self.playing;
    }

    /// Called with every successful answer the analyzer gets from MPD.
    pub(crate) fn follow(&mut self, command: &str, lines: &[String]) {
        let now = Instant::now();
        match command {
            "status" => self.status(lines, now),
            "outputs" => if let Some(route) = route(lines) { self.route = Some(route) },
            _ if command.starts_with("enableoutput ") => {
                let buffered = (self.playing && self.route == Some(Route::Direct))
                    .then(|| direct_buffered_ms(self.pid)).flatten();
                self.enabled(buffered);
            }
            _ => {}
        }
    }

    fn enabled(&mut self, direct_ms: Option<u32>) {
        // Enabled while paused, both outputs open together when music resumes.
        let starting = self.position.as_ref().is_none_or(|position| position.elapsed < FIRST_BUFFERS);
        self.together = !self.playing || (starting && !self.aligned);
        self.aligned = false;
        self.lead(if self.together { 0 } else { match self.route {
            Some(Route::Direct) => direct_ms.unwrap_or(DIRECT_FALLBACK_MS),
            Some(Route::SharedEq) => EQ_MS,
            Some(Route::Shared) | None => SHARED_MS,
        }});
    }

    fn status(&mut self, lines: &[String], now: Instant) {
        let value = |prefix: &str| lines.iter().find_map(|line| line.strip_prefix(prefix));
        let playing = value("state: ") == Some("play");
        let position = value("songid: ").zip(value("elapsed: ").and_then(|v| v.parse().ok()))
            .map(|(song, elapsed)| Position {
                song: song.into(), elapsed, at: now,
                duration: value("duration: ").and_then(|v| v.parse().ok()).filter(|v: &f64| *v > 0.0),
            });
        let resumed = playing && !self.playing;
        let format = value("audio: ").map(str::to_string);
        let reopened = self.format.is_some() && format.is_some() && self.format != format;
        let restarts = self.commands.load(Ordering::Acquire);
        let restarted = std::mem::replace(&mut self.restarts, restarts) != restarts;
        self.steady = position.clone().filter(|_| playing).map(|position| match self.steady.take() {
            Some(since) if since.song == position.song && (since.elapsed + now.saturating_duration_since(since.at).as_secs_f64()
                - position.elapsed).abs() < FILLED_TOLERANCE => since,
            _ => position,
        });
        if self.playing && !playing {
            // The output is closed or emptied: what was waiting will not be heard.
            self.together = true;
            self.lead(0);
        } else if playing && !resumed {
            if let (Some(before), Some(after)) = (&self.position, &position) {
                match movement(before, after) {
                    // A seek too small to see in the times, or a change already seen as natural.
                    Movement::Continuous if restarted && !self.together => {
                        self.together = true;
                        if self.route != Some(Route::SharedEq) { self.lead(0); }
                    }
                    Movement::Continuous => {}
                    // "Next" close to the end, or another format: both outputs start again.
                    Movement::NextTrack if (restarted || reopened) && self.route != Some(Route::SharedEq) => {
                        self.together = true;
                        self.lead(0);
                    }
                    Movement::NextTrack if self.together && self.route != Some(Route::SharedEq) => {
                        self.together = false;
                        self.lead_ms += TRACK_CHANGE_MS;
                        self.delay.extend(self.adjusted());
                    }
                    Movement::NextTrack => {}
                    Movement::Jump => {
                        self.together = true;
                        self.lead(if self.route == Some(Route::SharedEq) { EQ_AFTER_SEEK_MS } else { 0 });
                    }
                }
            }
        }
        self.playing = playing;
        self.position = position;
        self.format = format;
    }

    fn adjusted(&self) -> u32 {
        (self.lead_ms as i32 + self.adjust_ms).clamp(0, MAX_MS as i32) as u32
    }
    fn lead(&mut self, milliseconds: u32) {
        self.lead_ms = milliseconds;
        self.delay.set(self.adjusted());
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Movement { Continuous, NextTrack, Jump }

fn movement(before: &Position, after: &Position) -> Movement {
    let expected = before.elapsed + after.at.saturating_duration_since(before.at).as_secs_f64();
    if before.song == after.song {
        // A repeated track returns to its start without the outputs restarting.
        if before.duration.is_some_and(|end| after.elapsed < TRACK_END_TOLERANCE && expected > end - TRACK_END_TOLERANCE
            && before.elapsed > TRACK_END_TOLERANCE) { return Movement::NextTrack; }
        return if (after.elapsed - expected).abs() < SEEK_TOLERANCE { Movement::Continuous } else { Movement::Jump };
    }
    if before.duration.is_some_and(|end| expected > end - TRACK_END_TOLERANCE) { Movement::NextTrack } else { Movement::Jump }
}

fn route(outputs: &[String]) -> Option<Route> {
    outputs.iter().filter_map(|line| line.strip_prefix("outputname: ")).find_map(|name| match name {
        "Sonante Shared" => Some(Route::Shared),
        "Sonante Output" => Some(Route::Direct),
        name if name == crate::supervisor::MpdSupervisor::SHARED_EQ_OUTPUT_NAME => Some(Route::SharedEq),
        _ => None,
    })
}

/// Music inside MPD's ALSA output now: its ring (four periods), the period
/// being handed over and what the card still holds. Read only.
fn direct_buffered_ms(pid: u32) -> Option<u32> {
    let threads: Vec<String> = std::fs::read_dir(format!("/proc/{pid}/task")).ok()?.flatten()
        .filter_map(|entry| entry.file_name().into_string().ok()).collect();
    for card in std::fs::read_dir("/proc/asound").ok()?.flatten() {
        if !card.file_name().to_string_lossy().starts_with("card") { continue; }
        for pcm in std::fs::read_dir(card.path()).into_iter().flatten().flatten() {
            let name = pcm.file_name().to_string_lossy().into_owned();
            if !name.starts_with("pcm") || !name.ends_with('p') { continue; }
            for sub in std::fs::read_dir(pcm.path()).into_iter().flatten().flatten() {
                let Ok(status) = std::fs::read_to_string(sub.path().join("status")) else { continue };
                if !field(&status, "owner_pid").is_some_and(|owner| threads.iter().any(|thread| thread == owner)) { continue; }
                return buffered_ms(&status, &std::fs::read_to_string(sub.path().join("hw_params")).ok()?);
            }
        }
    }
    None
}

fn field<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    text.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        (key.trim() == name).then(|| value.split_whitespace().next()).flatten()
    })
}

fn buffered_ms(status: &str, hw_params: &str) -> Option<u32> {
    let number = |text, name| field(text, name)?.parse::<u64>().ok();
    let (rate, period) = (number(hw_params, "rate")?, number(hw_params, "period_size")?);
    let buffer = number(hw_params, "buffer_size")?;
    // A USB card also counts its own queue; never trust more than one extra buffer.
    let delay = number(status, "delay")?.min(buffer * 2);
    if rate == 0 { return None; }
    u32::try_from((period * 5 + delay) * 1000 / rate).ok().map(|value| value.min(MAX_MS))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<String> { text.lines().map(str::to_string).collect() }
    fn timeline(output: &str) -> (Timeline, DrawDelay) {
        let delay = DrawDelay::default();
        let mut timeline = Timeline::new(delay.clone(), 0);
        timeline.adjust_ms = 0;
        // Tests that send commands run at the same time as these.
        timeline.commands = Box::leak(Box::new(AtomicU64::new(0)));
        timeline.restarts = 0;
        timeline.follow("outputs", &lines(&format!("outputid: 0\noutputname: {output}\noutputid: 1\noutputname: Sonante Analyzer")));
        (timeline, delay)
    }
    fn status(state: &str, song: u32, elapsed: f64) -> Vec<String> {
        lines(&format!("state: {state}\nsongid: {song}\nelapsed: {elapsed}\nduration: 200.0"))
    }
    fn frame(level: f32) -> AudioLevelFrame {
        AudioLevelFrame { left_rms: level, right_rms: level, left_peak: level, right_peak: level, spectrum: vec![], pcm_read_at_ms: Some(1000) }
    }
    fn wait(delay: &DrawDelay) -> u64 { delay.get().1.as_millis() as u64 }

    #[test]
    fn opening_the_screen_during_the_music_waits_for_the_output_buffers() {
        for (output, expected) in [("Sonante Shared", SHARED_MS), ("Sonante Output", DIRECT_FALLBACK_MS),
            (crate::supervisor::MpdSupervisor::SHARED_EQ_OUTPUT_NAME, EQ_MS)] {
            let (mut timeline, delay) = timeline(output);
            timeline.follow("status", &status("play", 1, 60.0));
            timeline.follow("enableoutput 1", &[]);
            assert_eq!(wait(&delay), u64::from(expected), "{output}");
        }
    }

    #[test]
    fn a_seek_or_another_track_discards_what_was_waiting() {
        let eq = crate::supervisor::MpdSupervisor::SHARED_EQ_OUTPUT_NAME;
        for (output, after) in [("Sonante Shared", 0), ("Sonante Output", 0), (eq, EQ_AFTER_SEEK_MS)] {
            for (song, elapsed) in [(1, 120.0), (1, 61.5), (1, 30.0), (2, 0.0)] {
                let (mut timeline, delay) = timeline(output);
                let start = Instant::now();
                timeline.status(&status("play", 1, 60.0), start);
                timeline.enabled(None);
                let generation = delay.get().0;
                timeline.status(&status("play", 1, 60.45), start + Duration::from_millis(500));
                assert_eq!(delay.get().0, generation, "ordinary playback changes nothing");
                timeline.status(&status("play", song, elapsed), start + Duration::from_secs(1));
                assert_ne!(delay.get().0, generation);
                assert_eq!(wait(&delay), u64::from(after));
            }
        }
    }

    #[test]
    fn the_next_track_by_itself_keeps_the_frames_that_are_waiting() {
        let (mut timeline, delay) = timeline("Sonante Shared");
        let start = Instant::now();
        timeline.status(&status("play", 1, 198.5), start);
        timeline.enabled(None);
        let before = delay.get();
        timeline.status(&status("play", 2, 0.1), start + Duration::from_millis(700));
        assert_eq!(delay.get(), before);

        // Started together: one period of silence at the first change, no more.
        let at = |seconds| start + Duration::from_secs_f64(seconds);
        timeline.status(&status("play", 2, 199.0), at(1.0));
        assert_eq!(wait(&delay), 0);
        let generation = delay.get().0;
        timeline.status(&status("play", 3, 0.1), at(2.1));
        assert_eq!(wait(&delay), u64::from(TRACK_CHANGE_MS));
        timeline.status(&status("play", 3, 199.0), at(201.0));
        timeline.status(&status("play", 4, 0.1), at(202.1));
        assert_eq!(delay.get(), (generation, Duration::from_millis(u64::from(TRACK_CHANGE_MS))));
    }

    #[test]
    fn a_drawing_that_started_with_the_sound_is_realigned_once_and_only_at_the_end_of_the_track() {
        const CD: &str = "44100:16:2";
        type Step<'a> = (&'a str, f64, &'a str, u32, f64, &'a str);
        // (command sent, clock, state, song, elapsed, format), after enabling at 60 s.
        let cases: [(&str, &[Step], bool); 11] = [
            ("nothing happened", &[("", 135.0, "play", 1, 195.0, CD)], false),
            ("a seek", &[("sent", 1.0, "play", 1, 120.0, CD), ("", 76.0, "play", 1, 195.0, CD)], true),
            ("a seek too small to see", &[("sent", 1.0, "play", 1, 61.2, CD), ("", 134.8, "play", 1, 195.0, CD)], true),
            ("a seek into the last seconds", &[("sent", 1.0, "play", 1, 199.4, CD)], true),
            ("a pause", &[("", 1.0, "pause", 1, 61.0, CD), ("", 9.0, "play", 1, 61.0, CD), ("", 143.0, "play", 1, 195.0, CD)], true),
            ("next", &[("sent", 1.0, "play", 2, 0.1, CD), ("", 195.9, "play", 2, 195.0, CD)], true),
            ("next close to the end", &[("", 138.5, "play", 1, 198.5, CD), ("sent", 138.8, "play", 2, 0.1, CD), ("", 333.7, "play", 2, 195.0, CD)], true),
            ("next in the last second", &[("", 139.8, "play", 1, 199.8, CD), ("sent", 139.9, "play", 2, 0.0, CD), ("", 334.9, "play", 2, 195.0, CD)], true),
            ("next seen before its answer", &[("", 139.8, "play", 1, 199.8, CD), ("", 139.9, "play", 2, 0.0, CD), ("sent", 140.4, "play", 2, 0.5, CD), ("", 334.9, "play", 2, 195.0, CD)], true),
            ("the next track by itself", &[("", 139.8, "play", 1, 199.8, CD), ("", 140.1, "play", 2, 0.1, CD), ("", 335.0, "play", 2, 195.0, CD)], false),
            ("another format", &[("", 139.8, "play", 1, 199.8, CD), ("", 140.1, "play", 2, 0.1, "96000:24:2"), ("", 335.0, "play", 2, 195.0, "96000:24:2")], true),
        ];
        for output in ["Sonante Shared", "Sonante Output", crate::supervisor::MpdSupervisor::SHARED_EQ_OUTPUT_NAME] {
            let direct_or_shared = output != crate::supervisor::MpdSupervisor::SHARED_EQ_OUTPUT_NAME;
            for (name, steps, due) in &cases {
                let start = Instant::now();
                let at = |seconds| start + Duration::from_secs_f64(seconds);
                let (mut timeline, _) = timeline(output);
                let status = |state, song, elapsed, audio| { let mut all = status(state, song, elapsed); all.push(format!("audio: {audio}")); all };
                timeline.status(&status("play", 1, 60.0, CD), start);
                timeline.enabled(None);
                let last = steps.last().unwrap();
                for step in *steps {
                    if step.0 == "sent" { timeline.commands.fetch_add(1, Ordering::AcqRel); }
                    timeline.status(&status(step.2, step.3, step.4, step.5), at(step.1));
                    assert!(!timeline.realign_due() || step.1 == last.1, "{output} {name}: too early");
                }
                // The last seconds, where the drawing has to be back in step.
                timeline.status(&status("play", last.3, last.4 + 0.5, last.5), at(last.1 + 0.5));
                timeline.status(&status("play", last.3, 199.5, last.5), at(last.1 + 199.5 - last.4));
                // The equalizer output buffers on its own; only a pause or a seek matters there.
                let due = *due && (direct_or_shared || !matches!(*name, "next close to the end" | "next in the last second" | "another format"));
                assert_eq!(timeline.realign_due(), due, "{output} {name}");
                timeline.align();
                assert!(!timeline.realign_due(), "{output} {name}: a drawing that stays off is not asked for again");
                timeline.enabled(None);
                assert!(!timeline.realign_due(), "{output} {name}: once");
            }
        }
        // Without a duration there is no end to prepare for.
        let (mut timeline, _) = timeline("Sonante Shared");
        let radio = |elapsed: f64| lines(&format!("state: play\nsongid: 1\nelapsed: {elapsed}"));
        timeline.status(&radio(0.0), Instant::now());
        timeline.enabled(None);
        assert!(!timeline.realign_due());
    }

    #[test]
    fn only_commands_that_empty_the_outputs_count() {
        for (command, counts) in [("next", true), ("previous", true), ("play 3", true), ("seekcur 12.0", true),
            ("command_list_begin\nclear\nadd \"a\"\nplay 0\ncommand_list_end", true),
            ("pause 1", false), ("status", false), ("setvol 10", false), ("playlistinfo", false), ("add \"play\"", false)] {
            // Other tests run at the same time and may add to it, never take away.
            let seen = (0..50).any(|_| { let before = RESTARTS.load(Ordering::Acquire); command_accepted(command); RESTARTS.load(Ordering::Acquire) == before });
            assert_eq!(!seen, counts, "{command}");
        }
    }

    #[test]
    fn a_drawing_enabled_with_the_first_buffers_waits_until_they_are_full() {
        let (mut timeline, _) = timeline("Sonante Shared");
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        timeline.status(&status("play", 1, 0.0), start);
        timeline.enabled(None);
        for (ms, elapsed, filled) in [(50, 0.9, false), (100, 1.0, false), (200, 1.1, false), (300, 1.2, false), (360, 1.25, true)] {
            timeline.status(&status("play", 1, elapsed), at(ms));
            assert_eq!(timeline.filled(), filled, "{ms}");
        }
        timeline.align();
        timeline.enabled(None);
        assert!(!timeline.realign_due());
        // A stalled source is not a full output.
        for ms in (500..1500).step_by(50) { timeline.status(&status("play", 1, 1.25), at(ms)); }
        assert!(!timeline.filled());
    }

    #[test]
    fn pause_discards_and_a_drawing_enabled_in_the_pause_starts_together() {
        let (mut timeline, delay) = timeline("Sonante Shared");
        timeline.follow("status", &status("play", 1, 60.0));
        timeline.follow("enableoutput 1", &[]);
        let generation = delay.get().0;
        timeline.follow("status", &status("pause", 1, 60.0));
        assert_ne!(delay.get().0, generation);
        timeline.follow("enableoutput 1", &[]);
        timeline.follow("status", &status("play", 1, 60.0));
        assert_eq!(wait(&delay), 0);
    }

    #[test]
    fn the_fine_adjustment_adds_removes_and_stays_in_range() {
        for (adjust, expected) in [(150, SHARED_MS + 150), (-90, SHARED_MS - 90), (-2000, 0)] {
            let (mut timeline, delay) = timeline("Sonante Shared");
            timeline.adjust_ms = adjust;
            timeline.follow("status", &status("play", 1, 60.0));
            timeline.follow("enableoutput 1", &[]);
            assert_eq!(wait(&delay), u64::from(expected));
        }
    }

    #[test]
    fn the_lyrics_wait_for_the_same_buffers_as_the_drawing() {
        // Without a card to read, Direct takes the measured value.
        assert_eq!([sound_delay_ms(false, false, 0), sound_delay_ms(true, false, 0), sound_delay_ms(false, true, 0)],
            [SHARED_MS, DIRECT_FALLBACK_MS, EQ_MS]);
    }

    #[test]
    fn frames_appear_in_order_when_due_and_never_after_a_seek() {
        let (delay, mut frames, start) = (DrawDelay::default(), WaitingFrames::default(), Instant::now());
        delay.set(1000);
        let at = |ms| start + Duration::from_millis(ms);
        frames.push(frame(0.1), at(33), Duration::from_millis(33), &delay);
        frames.push(frame(0.2), at(33), Duration::ZERO, &delay);
        assert!(frames.due(at(999), &delay).is_none());
        let first = frames.due(at(1000), &delay).unwrap();
        assert_eq!((first.left_rms, first.pcm_read_at_ms), (0.1, Some(1967)), "fresh from the moment it is due");
        assert!(frames.due(at(1032), &delay).is_none());
        assert_eq!(frames.due(at(1033), &delay).unwrap().left_rms, 0.2);

        frames.push(frame(0.3), at(1100), Duration::ZERO, &delay);
        delay.set(0);
        assert!(frames.due(at(5000), &delay).is_none(), "sound that was thrown away is not drawn");
        frames.push(frame(0.4), at(5000), Duration::ZERO, &delay);
        assert_eq!(frames.due(at(5000), &delay).unwrap().left_rms, 0.4);

        frames.push(frame(0.5), at(6000), Duration::ZERO, &delay);
        delay.extend(125);
        assert_eq!(frames.due(at(6000), &delay).unwrap().left_rms, 0.5, "a longer wait keeps the queue");
    }

    #[test]
    fn the_long_bass_window_is_centred_only_while_the_frame_still_waits() {
        let bass = bass_only_bands();
        let frame = |value: f32| AudioLevelFrame { spectrum: vec![value; 48], ..frame(value) };
        let (delay, mut frames, start) = (DrawDelay::default(), WaitingFrames::default(), Instant::now());
        delay.set(1000);
        for index in 1..=4 { frames.push(frame(index as f32), start, Duration::ZERO, &delay); }
        let end = start + Duration::from_secs(2);
        let shown: Vec<_> = std::iter::from_fn(|| frames.due(end, &delay)).map(|f| (f.spectrum[0], f.spectrum[bass], f.left_rms)).collect();
        assert_eq!(shown, [(3.0, 1.0, 1.0), (4.0, 2.0, 2.0), (3.0, 3.0, 3.0), (4.0, 4.0, 4.0)]);
        delay.set(0);
        for index in 1..=3 {
            frames.push(frame(index as f32), start, Duration::ZERO, &delay);
            assert_eq!(frames.due(end, &delay).unwrap().spectrum[0], index as f32);
        }
    }

    #[test]
    fn a_card_in_direct_mode_tells_its_own_buffers() {
        let hw = "access: RW_INTERLEAVED\nformat: S32_LE\nrate: 96000 (96000/1)\nperiod_size: 12000\nbuffer_size: 48000\n";
        let status = |delay| format!("state: RUNNING\nowner_pid   : 4242\ndelay       : {delay}\navail       : 100\n");
        assert_eq!(buffered_ms(&status(48000), hw), Some(1125));
        assert_eq!(buffered_ms(&status(36000), hw), Some(1000));
        assert_eq!(buffered_ms("closed\n", hw), None);
        assert_eq!(field(&status(1), "owner_pid"), Some("4242"));
    }

    /// Follows a real MPD and prints each delay; see docs/VU-ESPECTRO-0.9.3.md.
    #[test]
    #[ignore = "needs an MPD on a silent sink in SONANTE_TEST_MPD_SOCKET"]
    fn follows_a_real_engine() {
        use std::io::{BufRead, BufReader, Write};
        let path = std::env::var("SONANTE_TEST_MPD_SOCKET").unwrap();
        let mut stream = BufReader::new(std::os::unix::net::UnixStream::connect(path).unwrap());
        stream.read_line(&mut String::new()).unwrap();
        let mut send = |command: &str| {
            writeln!(stream.get_mut(), "{command}").unwrap();
            let mut answer = Vec::new();
            loop {
                let mut line = String::new();
                if stream.read_line(&mut line).unwrap() == 0 { return None; }
                let line = line.trim_end().to_string();
                if line == "OK" { return Some(answer); }
                answer.push(line);
            }
        };
        let (delay, mut on, mut shown) = (DrawDelay::default(), false, (0, Duration::ZERO));
        let mut timeline = Timeline::new(delay.clone(), 0);
        while let Some(status) = send("status") {
            timeline.follow("status", &status);
            let Some(outputs) = send("outputs") else { break };
            timeline.follow("outputs", &outputs);
            let enabled = outputs.iter().filter(|line| line.starts_with("outputenabled: ")).nth(1).is_some_and(|line| line.ends_with('1'));
            if enabled && !on { timeline.follow("enableoutput 1", &[]); }
            on = enabled;
            if delay.get() != shown { shown = delay.get(); println!("DELAY {}", shown.1.as_millis()); }
            if send("idle player output").is_none() { break }
        }
    }
}
