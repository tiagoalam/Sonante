//! A short notice for whoever is looking: the application and the phone read it with the
//! playback status, show it once and let it go by itself.
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// How long a notice stays in the status; long enough for a phone that polls slowly.
pub(crate) const LIFE: Duration = Duration::from_secs(10);

/// What one server kept out of a selection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerSkip {
    /// "Plex", "Subsonic" or "Jellyfin".
    pub server: String,
    /// The server refused the saved password or session; otherwise it did not answer.
    pub sign_in: bool,
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Body {
    /// The rest of the selection is playing.
    ServerSkipped { servers: Vec<ServerSkip> },
    /// Nothing was played.
    ServerRefused { servers: Vec<ServerSkip> },
    /// Nothing was added to the queue.
    QueueRefused { servers: Vec<ServerSkip> },
    /// Tracks the engine could not play; the title is the first of them.
    TracksFailed { title: String, count: usize },
    /// The queue ran out and a similar record was added.
    Continued { album: String, artist: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaybackNotice {
    pub id: u64,
    #[serde(flatten)]
    pub body: Body,
}

static NEXT: AtomicU64 = AtomicU64::new(1);
static CURRENT: Mutex<Option<(PlaybackNotice, Instant)>> = Mutex::new(None);

pub(crate) fn post(body: Body) {
    if let Ok(mut current) = CURRENT.lock() {
        *current = Some((PlaybackNotice { id: NEXT.fetch_add(1, Ordering::Relaxed), body }, Instant::now()));
    }
}

/// The notice of a selection that is playing without these tracks.
pub(crate) fn skipped(servers: Vec<ServerSkip>) {
    if !servers.is_empty() { post(Body::ServerSkipped { servers }); }
}

/// Several in a row make one notice, with the count.
pub(crate) fn failed(titles: Vec<String>) {
    let count = titles.len();
    let Some(title) = titles.into_iter().next() else { return };
    let before = current().and_then(|notice| match notice.body {
        Body::TracksFailed { title, count } => Some((title, count)),
        _ => None,
    });
    post(match before {
        Some((title, before)) => Body::TracksFailed { title, count: before + count },
        None => Body::TracksFailed { title, count },
    });
}

pub(crate) fn current() -> Option<PlaybackNotice> {
    CURRENT.lock().ok()?.as_ref()
        .filter(|(_, posted)| posted.elapsed() < LIFE)
        .map(|(notice, _)| notice.clone())
}
