//! "Stop at the end of the track / of the record", with MPD's own `single oneshot`:
//! MPD pauses at the start of the following track and the queue stays as it is.
//!
//! - Skipping, reordering or shuffling: the stop applies to whatever is playing.
//! - The record ends when the track that would play next belongs to another one
//!   (or there is none). With shuffle on that is usually the current track.
//! - Repeat would replay the track forever, so it is suspended while armed and
//!   comes back when the stop happens or is cancelled.
use crate::playback_options::{PlaybackOptions, SingleMode};
use serde::{Deserialize, Serialize};

pub(crate) const NOTHING_PLAYING: &str = "SLEEP_TIMER_NOTHING_PLAYING";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope { Track, Disc }

#[derive(Clone, Debug)]
pub(crate) struct Armed {
    scope: Scope,
    repeat: bool,
    single: bool,
    /// Whether `single oneshot` is ours and still waiting.
    set: bool,
    /// The last thing seen playing had nothing after it.
    last: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Step { Waiting, Done }

type Lines = Result<Vec<String>, String>;

fn field<'a>(lines: &'a [String], key: &str) -> Option<&'a str> {
    lines.iter().filter_map(|line| line.split_once(": ")).find(|(k, _)| *k == key).map(|(_, v)| v)
}

/// Only something with an end can be waited for: a radio stream has no duration.
pub(crate) fn arm(scope: Scope, send: &mut impl FnMut(&str) -> Lines) -> Result<Armed, String> {
    let status = send("status")?;
    let playing = matches!(field(&status, "state"), Some("play" | "pause"));
    let ends = field(&status, "duration").and_then(|d| d.parse::<f64>().ok()).is_some_and(|d| d > 0.0);
    if !playing || !ends { return Err(NOTHING_PLAYING.into()); }
    let options = PlaybackOptions::from_status(&status).ok_or("SLEEP_TIMER_UNAVAILABLE")?;
    if options.repeat { send("repeat 0")?; }
    if options.single != SingleMode::Off { send("single 0")?; }
    Ok(Armed { scope, repeat: options.repeat, single: options.single == SingleMode::On, set: false, last: false })
}

/// Looked at a couple of times a second. `record_ends(current, next)` compares two queue positions.
pub(crate) fn tick(
    armed: &mut Armed,
    send: &mut impl FnMut(&str) -> Lines,
    record_ends: impl FnOnce(usize, usize) -> bool,
) -> Result<Step, String> {
    let status = send("status")?;
    let single = field(&status, "single").ok_or("SLEEP_TIMER_UNAVAILABLE")?;
    // MPD turns `single oneshot` off when it has paused.
    if armed.set && single == "0" { return Ok(Step::Done); }
    let number = |key| field(&status, key).and_then(|v| v.parse::<usize>().ok());
    if field(&status, "state") == Some("stop") {
        // The queue ran out. A "stop" of the person keeps the song and the timer.
        return Ok(if armed.last && number("song").is_none() { Step::Done } else { Step::Waiting });
    }
    let Some(song) = number("song") else { return Ok(Step::Waiting) };
    let next = number("nextsong");
    armed.last = next.is_none();
    let wanted = match armed.scope {
        Scope::Track => true,
        Scope::Disc => next.is_none_or(|next| record_ends(song, next)),
    };
    if wanted && single != "oneshot" {
        send("single oneshot")?;
        armed.set = true;
    } else if !wanted && single != "0" {
        send("single 0")?;
        armed.set = false;
    } else {
        armed.set = wanted;
    }
    Ok(Step::Waiting)
}

/// Gives repeat back as it was.
pub(crate) fn disarm(armed: &Armed, send: &mut impl FnMut(&str) -> Lines) -> Result<(), String> {
    send(if armed.single { "single 1" } else { "single 0" })?;
    if armed.repeat { send("repeat 1")?; }
    Ok(())
}

#[cfg(test)]
#[path = "stop_after/tests.rs"]
mod tests;
