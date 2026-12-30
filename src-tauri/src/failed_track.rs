//! Notices a track the engine could not play, or gave up on long before its end.
//!
//! Every notice needs the engine's own error line in its log: skipping, stopping,
//! replacing the queue and seeking write none. A wrong notice is worse than none, so
//! anything in doubt is left alone.
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// Errors of a stream or a decoder that name no track; they count only together with
/// an early end of the track being played.
const UNNAMED: [&str; 4] = ["Transferred a partial file", "end of response",
    "FLAC__STREAM_DECODER_ERROR", "Failure when receiving data"];
/// Shorter tracks are never reported for ending early.
const SHORTEST: f64 = 30.0;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum EngineError {
    /// The engine could not play this URI at all.
    Named(String),
    Unnamed,
}

pub(crate) fn parse_line(line: &str) -> Option<EngineError> {
    for start in ["exception: Failed to decode \"", "exception: Failed to open \""] {
        if let Some(at) = line.find(start) {
            let rest = &line[at + start.len()..];
            // The quoted URI ends at the quote that the reason follows.
            let end = rest.find("\": ").or_else(|| rest.find("\"; ")).or_else(|| rest.rfind('"'))?;
            return Some(EngineError::Named(rest[..end].to_string()));
        }
    }
    UNNAMED.iter().any(|sign| line.contains(sign)).then_some(EngineError::Unnamed)
}

fn crc(bytes: &[u8], width: u32, polynomial: u32) -> u32 {
    bytes.iter().fold(0, |mut value, &byte| {
        value ^= u32::from(byte) << (width - 8);
        for _ in 0..8 {
            value = if value & (1 << (width - 1)) != 0 { (value << 1) ^ polynomial } else { value << 1 };
        }
        value & ((1 << width) - 1)
    })
}

/// Whether a FLAC frame header, with its checksum, starts `bytes`.
fn frame_header(bytes: &[u8]) -> bool {
    if bytes.len() < 6 || bytes[0] != 0xFF || bytes[1] & 0xFE != 0xF8 { return false; }
    let (block, rate) = (bytes[2] >> 4, bytes[2] & 0x0F);
    if block == 0 || rate == 15 || bytes[3] >> 4 > 10 || bytes[3] & 1 != 0 { return false; }
    let number = match bytes[4].leading_ones() { 0 => 1, ones @ 2..=7 => ones as usize, _ => return false };
    let length = 4 + number + match block { 6 => 1, 7 => 2, _ => 0 } + match rate { 12 => 1, 13 | 14 => 2, _ => 0 };
    bytes.len() > length && crc(&bytes[..length], 8, 0x07) == u32::from(bytes[length])
}

/// Whether a local FLAC file stops in the middle of a frame. The engine plays such a file
/// without a word; a wrong length in the header alone ends on a whole frame.
pub(crate) fn flac_cut_short(path: &Path) -> bool {
    const TAIL: u64 = 1 << 20;
    let read = || -> std::io::Result<Option<Vec<u8>>> {
        let mut file = fs::File::open(path)?;
        let mut magic = [0; 4];
        file.read_exact(&mut magic)?;
        if &magic != b"fLaC" { return Ok(None); }
        let length = file.metadata()?.len();
        file.seek(SeekFrom::Start(length.saturating_sub(TAIL).max(4)))?;
        let mut tail = Vec::new();
        file.take(TAIL).read_to_end(&mut tail)?;
        Ok(Some(tail))
    };
    let Ok(Some(mut tail)) = read() else { return false };
    // An ID3v1 tag some programs append.
    if tail.len() > 128 && tail[tail.len() - 128..].starts_with(b"TAG") { tail.truncate(tail.len() - 128); }
    // A frame closes with its checksum, so the checksum of a whole one is zero. A few
    // candidates, since the pattern of a header can appear inside the audio.
    let mut headers = (0..tail.len()).rev().filter(|&at| frame_header(&tail[at..])).take(8).peekable();
    headers.peek().is_some() && headers.all(|at| crc(&tail[at..], 16, 0x8005) != 0)
}

/// Follows the engine's log from where it stood when the engine was first seen.
#[derive(Default)]
pub(crate) struct LogTail { path: PathBuf, offset: u64 }

impl LogTail {
    pub(crate) fn read(&mut self, path: &Path) -> Vec<EngineError> {
        const MOST: u64 = 1 << 20;
        let Ok(length) = fs::metadata(path).map(|meta| meta.len()) else { return Vec::new() };
        // Another engine, or a log that was cut: what is already there is not news.
        if self.path != path || length < self.offset {
            self.path = path.to_path_buf();
            self.offset = length;
            return Vec::new();
        }
        let mut text = Vec::new();
        let read = fs::File::open(path).and_then(|mut file| {
            file.seek(SeekFrom::Start(self.offset.max(length.saturating_sub(MOST))))?;
            file.take(MOST).read_to_end(&mut text)
        });
        // Only whole lines; the rest is read again.
        let Some(whole) = read.ok().and_then(|_| text.iter().rposition(|&byte| byte == b'\n')) else { return Vec::new() };
        self.offset = length - (text.len() - whole - 1) as u64;
        String::from_utf8_lossy(&text[..whole]).lines().filter_map(parse_line).collect()
    }
}

/// An entry of the engine's queue, as far as a notice needs it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Entry {
    pub(crate) id: u64,
    pub(crate) title: String,
    /// Not a CUE part, SACD, radio or UPnP stream.
    pub(crate) eligible: bool,
    /// The file on this computer, when there is one.
    pub(crate) file: Option<PathBuf>,
}

/// What the engine says at one moment.
#[derive(Debug, Clone, Default)]
pub(crate) struct Observation {
    pub(crate) stopped: bool,
    pub(crate) current: Option<Entry>,
    pub(crate) next_id: Option<u64>,
    pub(crate) elapsed: f64,
    pub(crate) duration: f64,
    /// Changes with every command from the person, from here or another device.
    pub(crate) commands: u64,
    /// The entries the named errors are about.
    pub(crate) named: Vec<Entry>,
    pub(crate) unnamed: bool,
}

struct Playing { entry: Entry, elapsed: f64, duration: f64 }
struct Ahead { entry: Entry, commands: u64 }

#[derive(Default)]
pub(crate) struct Watch {
    playing: Option<Playing>,
    commands: u64,
    /// Failed while being prepared as the next track: told once the playback passes it.
    ahead: BTreeMap<u64, Ahead>,
    told: HashSet<u64>,
    /// Playing or being prepared when an unnamed error was written: the engine decodes
    /// the next track while the one before it is still heard.
    suspects: HashSet<u64>,
}

impl Watch {
    /// The titles of the tracks found to have failed at this moment.
    pub(crate) fn observe(&mut self, now: Observation) -> Vec<String> {
        let mut failed = Vec::new();
        let commanded = now.commands != self.commands;
        self.commands = now.commands;
        let current = now.current.as_ref().map(|entry| entry.id).filter(|_| !now.stopped);

        for entry in now.named {
            if entry.eligible && !self.told.contains(&entry.id) {
                self.ahead.insert(entry.id, Ahead { entry, commands: now.commands });
            }
        }
        // A command may move the position: earlier errors no longer explain an early end.
        if commanded { self.suspects.clear(); }
        if now.unnamed { self.suspects.extend(current.into_iter().chain(now.next_id)); }

        // A command while a failed track was still ahead: it may never be reached.
        self.ahead.retain(|id, ahead| ahead.commands == now.commands || Some(*id) == current);
        let reached: Vec<u64> = self.ahead.keys().copied()
            .filter(|id| Some(*id) == current || now.stopped || Some(*id) != now.next_id).collect();
        for id in reached {
            if let Some(ahead) = self.ahead.remove(&id) { failed.push(ahead.entry); }
        }

        if let Some(playing) = &self.playing {
            if Some(playing.entry.id) != current {
                let early = playing.duration >= SHORTEST
                    && playing.elapsed + (playing.duration * 0.1).max(10.0) < playing.duration;
                if early && !commanded && playing.entry.eligible && (self.suspects.contains(&playing.entry.id)
                    || playing.entry.file.as_deref().is_some_and(flac_cut_short)) {
                    failed.push(playing.entry.clone());
                }
                self.playing = None;
            }
        }
        if let (Some(entry), Some(id)) = (now.current, current) {
            let playing = self.playing.get_or_insert(Playing { entry, elapsed: 0.0, duration: 0.0 });
            debug_assert_eq!(playing.entry.id, id);
            playing.elapsed = now.elapsed;
            if now.duration > 0.0 { playing.duration = now.duration; }
        }

        if self.told.len() > 4096 { self.told.clear(); }
        if self.suspects.len() > 4096 { self.suspects.clear(); }
        failed.into_iter().filter(|entry| self.told.insert(entry.id)).map(|entry| entry.title).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: u64) -> Entry { Entry { id, title: id.to_string(), eligible: true, file: None } }
    fn at(current: u64, next: u64, elapsed: f64) -> Observation {
        Observation { current: Some(entry(current)), next_id: Some(next), elapsed, duration: 200.0, ..Default::default() }
    }

    #[test]
    fn lines_of_the_engine_log() {
        assert_eq!(parse_line("2026-12-29T16:31:06 exception: Failed to decode \"music/a \"b\".flac\": unrecognized file"),
            Some(EngineError::Named("music/a \"b\".flac".into())));
        assert_eq!(parse_line("x exception: Failed to decode \"http://h/r.flac\"; got HTTP status 403"),
            Some(EngineError::Named("http://h/r.flac".into())));
        assert_eq!(parse_line("x exception: end of response with 946918 bytes missing: Transferred a partial file"),
            Some(EngineError::Unnamed));
        assert_eq!(parse_line("x flac: FLAC__STREAM_DECODER_ERROR_STATUS_LOST_SYNC"), Some(EngineError::Unnamed));
        assert_eq!(parse_line("x exception: Failed to open \"Sonante\" (alsa); Device or resource busy").map(|_| ()), Some(()));
        assert_eq!(parse_line("x ffmpeg: Unsupported libavcodec SampleFormat value"), None);
    }

    #[test]
    fn only_a_flac_that_stops_inside_a_frame_is_cut() {
        let mut header = vec![0xFF, 0xF8, 0xC9, 0x18, 0x00];
        header.push(crc(&header, 8, 0x07) as u8);
        let mut frame = header.clone();
        frame.extend((0..300u32).map(|i| (i * 7) as u8));
        let sum = crc(&frame, 16, 0x8005) as u16;
        frame.extend(sum.to_be_bytes());
        let whole = [b"fLaC".as_slice(), &[0; 40], &frame, &frame].concat();
        let dir = tempfile::tempdir().unwrap();
        let check = |bytes: &[u8]| { let path = dir.path().join("a.flac"); fs::write(&path, bytes).unwrap(); flac_cut_short(&path) };
        assert!(!check(&whole));
        assert!(!check(&[whole.as_slice(), b"TAG", &[0; 125]].concat()));
        assert!(check(&whole[..whole.len() - 100]));
        assert!(!check(b"not a flac at all"));
    }

    #[test]
    fn a_failed_next_track_is_told_when_playback_passes_it() {
        let mut watch = Watch::default();
        assert!(watch.observe(at(1, 2, 190.0)).is_empty());
        assert!(watch.observe(Observation { named: vec![entry(2)], ..at(1, 2, 198.0) }).is_empty());
        assert_eq!(watch.observe(at(3, 4, 0.5)), ["2"]);
        assert!(watch.observe(Observation { named: vec![entry(2)], ..at(3, 4, 1.0) }).is_empty(), "told once");
    }

    #[test]
    fn skipping_away_from_a_failed_next_track_says_nothing() {
        let mut watch = Watch::default();
        watch.observe(Observation { named: vec![entry(2)], ..at(1, 2, 50.0) });
        assert!(watch.observe(Observation { commands: 1, ..at(7, 8, 0.0) }).is_empty());
    }

    #[test]
    fn a_failed_track_the_person_asked_for_is_told() {
        let mut watch = Watch::default();
        // Pressed play on track 5, already passed by the time we look.
        assert_eq!(watch.observe(Observation { commands: 1, named: vec![entry(5)], ..at(6, 7, 0.2) }), ["5"]);
        // Nothing left to play.
        let mut watch = Watch::default();
        let stopped = Observation { stopped: true, commands: 1, named: vec![entry(5)], ..Default::default() };
        assert_eq!(watch.observe(stopped), ["5"]);
    }

    #[test]
    fn an_early_end_needs_the_error_the_distance_and_no_command() {
        let ends = |first: Observation, then: Observation| {
            let mut watch = Watch::default();
            watch.observe(first);
            watch.observe(then)
        };
        let broken = |elapsed| Observation { unnamed: true, ..at(1, 2, elapsed) };
        assert_eq!(ends(broken(60.0), at(2, 3, 0.1)), ["1"]);
        assert_eq!(ends(broken(60.0), Observation { stopped: true, ..Default::default() }), ["1"]);
        assert!(ends(at(1, 2, 60.0), at(2, 3, 0.1)).is_empty(), "no error: the tags may be wrong");
        assert!(ends(broken(185.0), at(2, 3, 0.1)).is_empty(), "near the end");
        assert!(ends(broken(60.0), Observation { commands: 1, ..at(2, 3, 0.1) }).is_empty(), "skipped");
        assert!(ends(Observation { duration: 20.0, ..broken(2.0) }, at(2, 3, 0.1)).is_empty(), "very short");
        assert!(ends(Observation { current: Some(Entry { eligible: false, ..entry(1) }), ..broken(60.0) }, at(2, 3, 0.1)).is_empty());
        // The next track was decoded, and failed, while the one before still played.
        let mut watch = Watch::default();
        watch.observe(broken(190.0));
        assert!(watch.observe(at(2, 3, 60.0)).is_empty());
        assert_eq!(watch.observe(at(3, 4, 0.1)), ["2"]);
        // The stream came back by itself and played to the end.
        let mut watch = Watch::default();
        watch.observe(broken(60.0));
        watch.observe(at(1, 2, 199.5));
        assert!(watch.observe(at(2, 3, 0.1)).is_empty());
    }

    /// Driven by tools/audio-check/failed.py, which starts the engine and the server.
    #[test]
    #[ignore = "needs a running engine: tools/audio-check/failed.py"]
    fn failed_track_audio_check() {
        use crate::audio::{AudioEngine, MediaLocator, TrackMetadata};
        use std::time::{Duration, Instant};
        let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name}"));
        let (socket, log, server) = (var("SONANTE_CHECK_SOCKET"), PathBuf::from(var("SONANTE_CHECK_LOG")), var("SONANTE_CHECK_SERVER"));
        let mut engine = AudioEngine::new(&socket, "");
        let uri = |name: &str| match name {
            "refuse" => format!("{server}/refuse.flac"),
            "dies" => format!("{server}/dies.flac"),
            "slow" => format!("{server}/slow.flac"),
            "off" => "http://127.0.0.1:9/off.flac".to_string(),
            // Through the application's own bridge, which resumes a dropped connection.
            "resumes" => crate::plex_stream::for_engine(&MediaLocator::Plex { server_id: "s".into(),
                part_key: "/resumes.flac".into(), file_path: None, rating_key: None }, format!("{server}/resumes.flac")),
            file => format!("music/{file}.flac"),
        };
        let music = var("SONANTE_CHECK_MUSIC");
        let track = |name: &str| TrackMetadata { title: name.into(), artist: String::new(), album: String::new(),
            uri: match uri(name) { file if file.starts_with("music/") => format!("{music}/{name}.flac"), stream => stream },
            media_locator: None, duration: None, thumb: None, plex_image: None };
        // Each step: seconds to wait, then a command. The queue ends by itself.
        let scenarios: &[(&str, &[&str], &[&str], &[(f64, &str)], &[&str])] = &[
            ("a cut FLAC", &[], &["a", "cut", "b"], &[(0.0, "play")], &["cut"]),
            ("a text file named .flac", &[], &["a", "text", "b"], &[(0.0, "play")], &["text"]),
            ("play pressed on the text file", &[], &["a", "text", "b"], &[(0.0, "play 1")], &["text"]),
            ("the server refuses", &[], &["a", "refuse", "b"], &[(0.0, "play")], &["refuse"]),
            ("the server drops and does not return", &[], &["a", "dies", "b"], &[(0.0, "play")], &["dies"]),
            ("nothing listens", &[], &["a", "off", "b"], &[(0.0, "play")], &["off"]),
            ("two in a row", &[], &["a", "refuse", "off", "b"], &[(0.0, "play")], &["refuse", "off"]),
            ("skips forwards and back", &[], &["a", "b", "c"], &[(0.0, "play"), (1.0, "next"), (1.0, "next"), (1.0, "previous")], &[]),
            ("seek to the end", &[], &["a", "b"], &[(0.0, "play"), (1.0, "seekcur 39")], &[]),
            ("stop in the middle", &[], &["a", "b"], &[(0.0, "play"), (1.5, "stop")], &[]),
            ("another queue in the middle", &[], &["a", "b"], &[(0.0, "play"), (1.5, "clear"), (0.0, "add \"music/c.flac\""), (0.0, "play")], &[]),
            ("next while a track is opening", &[], &["slow", "a"], &[(0.0, "play"), (1.0, "next")], &[]),
            ("stop while a track is opening", &[], &["slow", "a"], &[(0.0, "play"), (1.0, "stop")], &[]),
            ("skip before reaching a text file", &[], &["a", "text", "b"], &[(0.0, "play 0"), (1.0, "play 2")], &[]),
            ("very short tracks", &[], &["short", "short2", "a"], &[(0.0, "play")], &[]),
            ("a header longer than the audio", &[], &["a", "longheader", "b"], &[(0.0, "play")], &[]),
            ("an ID3 tag after the audio", &[], &["a", "id3tail", "b"], &[(0.0, "play")], &[]),
            ("the bridge resumes by itself", &[], &["a", "resumes", "b"], &[(0.0, "play")], &[]),
            ("a broken track on repeat", &["single 1", "repeat 1"], &["text"], &[(0.0, "play"), (4.0, "stop")], &["text"]),
        ];
        let mut wrong = Vec::new();
        let only = std::env::var("SONANTE_CHECK_ONLY").unwrap_or_default();
        for &(name, setup, queue, steps, expected) in scenarios.iter().filter(|scenario| scenario.0.contains(&only)) {
            for command in ["stop", "clear", "single 0", "repeat 0"].iter().chain(setup) {
                engine.command_for_test(None, command).unwrap();
            }
            for item in queue { engine.command_for_test(None, &format!("add \"{}\"", uri(item))).unwrap(); }
            let (mut tail, mut watch, mut told) = (LogTail::default(), Watch::default(), Vec::new());
            engine.command_for_test(Some(queue.iter().map(|item| track(item)).collect()), "status").unwrap();
            tail.read(&log);
            watch.observe(engine.observe_playback(&[]).expect("status"));
            let (mut steps, mut due, started) = (steps.iter().peekable(), Instant::now(), Instant::now());
            loop {
                while steps.peek().is_some_and(|(wait, _)| due.elapsed() >= Duration::from_secs_f64(*wait)) {
                    let (_, command) = steps.next().unwrap();
                    // A queue replaced by the person, as the application records it.
                    let replaced = command.starts_with("add ").then(|| vec![track("c")]);
                    let _ = engine.command_for_test(replaced, command);
                    due = Instant::now();
                }
                std::thread::sleep(Duration::from_millis(500));
                let errors = tail.read(&log);
                let now = engine.observe_playback(&errors).expect("status");
                if !only.is_empty() { eprintln!("{:.1} {errors:?} current={:?} next={:?} elapsed={} duration={} commands={}",
                    started.elapsed().as_secs_f64(), now.current.as_ref().map(|e| &e.title), now.next_id, now.elapsed, now.duration, now.commands); }
                let stopped = now.stopped;
                told.extend(watch.observe(now));
                if (stopped && steps.peek().is_none() && started.elapsed() > Duration::from_secs(2))
                    || started.elapsed() > Duration::from_secs(60) { break; }
            }
            told.sort();
            let mut expected: Vec<String> = expected.iter().map(|title| title.to_string()).collect();
            expected.sort();
            println!("{} {name}: told {told:?}", if told == expected { "ok  " } else { "FAIL" });
            if told != expected { wrong.push(name); }
        }
        assert!(wrong.is_empty(), "{wrong:?}");
    }
}
