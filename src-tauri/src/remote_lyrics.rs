//! Lyrics of the current track for the phone. Everything is derived here from
//! what the player reports: the phone sends no path, no locator and no search text.
//! The rules are the ones of the PC (`TrackLyrics.tsx`): the version chosen
//! there, then the `.lrc` next to the file, then LRCLIB for Local and Plex.

use crate::audio::{CurrentMedia, PlaybackStatus};
use crate::online_lyrics::{LookupReply, LyricsChoice, LyricsQuery};
use crate::player_source_info::LocalLyricsLookup;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const MAX_REPLY: usize = 600 * 1024;
const REQUESTS_PER_MINUTE: usize = 30;

/// The "search lyrics online" switch lives in the PC screen's storage. It tells
/// this process when it opens; until then nothing is searched for the phone.
static ONLINE: AtomicU8 = AtomicU8::new(0);
static RECENT: Mutex<Vec<Instant>> = Mutex::new(Vec::new());

#[tauri::command]
pub fn set_lyrics_online_preference(enabled: bool) {
    ONLINE.store(if enabled { 2 } else { 1 }, Ordering::Release);
}

pub(crate) fn online_allowed() -> bool {
    ONLINE.load(Ordering::Acquire) == 2
}

pub(crate) fn admit(recent: &mut Vec<Instant>, now: Instant) -> bool {
    recent.retain(|at| now.saturating_duration_since(*at) < Duration::from_secs(60));
    if recent.len() >= REQUESTS_PER_MINUTE {
        return false;
    }
    recent.push(now);
    true
}

pub(crate) fn admit_request() -> bool {
    RECENT.lock().is_ok_and(|mut recent| admit(&mut recent, Instant::now()))
}

/// Same whitelist as `lyricsQuery` on the PC: only musical metadata leaves.
fn metadata(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    let bytes = value.as_bytes();
    value.encode_utf16().count() <= 400
        && !value.chars().any(|c| c.is_ascii_control())
        && !lower.contains("http://")
        && !lower.contains("https://")
        && !lower.contains("file:")
        && !lower.starts_with('/')
        && !lower.starts_with("\\\\")
        && !lower.split_once("://").is_some_and(|(scheme, _)| {
            !scheme.is_empty()
                && scheme.bytes().all(|b| b.is_ascii_alphanumeric() || b"+.-".contains(&b))
        })
        && !(bytes.len() > 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && matches!(bytes[2], b'\\' | b'/'))
        && !["token=", "apikey=", "api_key=", "api-key=", "auth="].iter().any(|key| lower.contains(key))
}

pub(crate) struct Query {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: Option<u32>,
}

impl Query {
    pub(crate) fn of(status: &PlaybackStatus) -> Option<Self> {
        let (title, artist) = (status.title.as_str(), status.artist.as_str());
        if !metadata(title) || !metadata(artist) || title.trim().is_empty() || artist.trim().is_empty() {
            return None;
        }
        let duration = f64::from(status.duration);
        Some(Self {
            title: title.trim().to_owned(),
            artist: artist.trim().to_owned(),
            album: if metadata(&status.album) { status.album.trim().to_owned() } else { String::new() },
            duration: (duration.is_finite() && (1.0..=3600.0).contains(&duration))
                .then(|| duration.round() as u32),
        })
    }

    /// The key the PC uses for its stored results, so that the phone finds them
    /// without a network. (The PC also applies NFKC: a title typed with
    /// compatibility characters only misses the stored copy and searches again.)
    pub(crate) fn cache_key(&self) -> String {
        let normalize = |value: &str| value.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
        json!([normalize(&self.title), normalize(&self.artist), normalize(&self.album), self.duration]).to_string()
    }

    fn value(&self) -> Value {
        json!({"title": self.title, "artist": self.artist, "album": self.album, "duration": self.duration})
    }

    fn lookup(&self) -> LyricsQuery {
        LyricsQuery::new(self.title.clone(), self.artist.clone(), self.album.clone(), self.duration, Some(self.cache_key()))
    }
}

/// What the phone is shown, decided before any network access.
pub(crate) enum Step {
    Reply(Value),
    Search,
}

/// `choice` is what was saved on the PC (`Err` when it cannot be read) and
/// `local` the sidecar of the current file, absent when the source has none.
pub(crate) fn decide(
    choice: Result<Option<LyricsChoice>, ()>,
    local: Option<LocalLyricsLookup>,
    online: bool,
) -> Step {
    let reply = |kind: &str| Step::Reply(json!({ "kind": kind }));
    if let Ok(Some(LyricsChoice::Manual { record })) = &choice {
        return Step::Reply(json!({"kind": "chosen", "record": record}));
    }
    let search = online && matches!(choice, Ok(None) | Ok(Some(LyricsChoice::Automatic)));
    match local {
        Some(LocalLyricsLookup::Found { content }) => Step::Reply(json!({"kind": "local", "content": content})),
        Some(LocalLyricsLookup::InvalidContent { .. }) => reply("read_error"),
        Some(LocalLyricsLookup::ReadFailed { reason: "stale_track" }) => reply("changed"),
        Some(LocalLyricsLookup::ReadFailed { .. }) => reply("read_error"),
        Some(LocalLyricsLookup::NotFound) | Some(LocalLyricsLookup::NotEligible { .. }) | None => {
            if search { Step::Search } else { reply("not_found") }
        }
    }
}

pub(crate) fn online_reply(reply: LookupReply, query: &Query) -> Value {
    match reply {
        LookupReply::Records { mut records, .. } => loop {
            let value = json!({"kind": "online", "records": records, "query": query.value()});
            if value.to_string().len() <= MAX_REPLY {
                break value;
            }
            if records.pop().is_none() {
                break json!({"kind": "not_found"});
            }
        },
        LookupReply::NotFound => json!({"kind": "not_found"}),
        LookupReply::Offline => json!({"kind": "offline"}),
        LookupReply::Timeout
        | LookupReply::RateLimited
        | LookupReply::ServiceUnavailable
        | LookupReply::InvalidResponse => json!({"kind": "service"}),
    }
}

/// The lyrics of what is playing now. Blocking: the network may take seconds.
pub(crate) fn current(app: &tauri::AppHandle) -> Result<Value, String> {
    use tauri::Manager;
    let status = || -> Result<PlaybackStatus, String> {
        let audio = app.state::<crate::AudioState>();
        let audio = audio.0.lock().map_err(|_| "REMOTE_BUSY")?;
        audio.get_telemetry_status()
    };
    let before = status()?;
    if !before.snapshot_consistent {
        return Ok(json!({"kind": "changed"}));
    }
    let Some(media) = before.current_media.clone() else { return Ok(json!({"kind": "none"})) };
    if !matches!(media, CurrentMedia::Local { .. } | CurrentMedia::Plex { .. }) {
        return Ok(json!({"kind": "unsupported"}));
    }
    let store = app.state::<crate::online_lyrics::LyricsStore>().inner().clone();
    let choice = store.load_choice(&media).map_err(|_| ());
    let local = match &media {
        CurrentMedia::Local { .. } => Some(
            tauri::async_runtime::block_on(crate::player_source_info::get_current_local_lyrics(
                media.clone(), app.state(), app.state(), app.state(),
            )).map_err(|_| "REMOTE_BUSY")?,
        ),
        _ => None,
    };
    let value = match decide(choice, local, online_allowed()) {
        Step::Reply(value) => value,
        Step::Search => match Query::of(&before) {
            Some(query) => {
                let reply = tauri::async_runtime::block_on(crate::online_lyrics::search_lrclib(
                    query.lookup(), None, app.state(),
                ))?;
                online_reply(reply, &query)
            }
            None => json!({"kind": "not_found"}),
        },
    };
    // A slow answer must not be shown over the next track.
    if status()?.current_media.as_ref() != Some(&media) {
        return Ok(json!({"kind": "changed"}));
    }
    Ok(value)
}

#[cfg(test)]
#[path = "remote_lyrics_tests.rs"]
mod tests;
