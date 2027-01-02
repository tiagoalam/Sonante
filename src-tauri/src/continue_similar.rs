//! "Keep playing something similar": when the queue has played to its end, one whole record
//! of the same source is appended and started. Off unless asked for.
//!
//! It never wakes a stopped player: only a queue seen playing its last track, and then
//! stopped by itself, counts. Repeat, `single`, radio, UPnP and a stop that is waiting for
//! an end leave things as they are, and so does anything asked while the record is found.
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

const UNAVAILABLE: &str = "CONTINUE_SIMILAR_UNAVAILABLE";
/// The look before the stop is at most a second old; this is the slack over that.
const SLACK: f64 = 2.5;
const NOT_READY: &str = "CONTINUE_SIMILAR_ENGINE_NOT_READY";

#[derive(Default)]
pub(crate) struct State { enabled: AtomicBool }

fn path() -> std::path::PathBuf { crate::persistence::sonante_config_dir().join("continue-similar.json") }
fn load(path: &std::path::Path) -> bool {
    std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .is_some_and(|value| value["enabled"] == true)
}
fn save(path: &std::path::Path, enabled: bool) -> Result<(), String> {
    if let Some(parent) = path.parent() { std::fs::create_dir_all(parent).map_err(|_| UNAVAILABLE)?; }
    let bytes = serde_json::to_vec(&serde_json::json!({ "enabled": enabled })).map_err(|_| UNAVAILABLE)?;
    crate::persistence::atomic_write_private_synced(path, &bytes, "continue-similar.json").map_err(|_| UNAVAILABLE.into())
}

#[tauri::command]
pub(crate) fn get_continue_similar(app: AppHandle) -> bool { app.state::<State>().enabled.load(Ordering::Acquire) }

#[tauri::command]
pub(crate) fn set_continue_similar(app: AppHandle, enabled: bool) -> Result<bool, String> {
    save(&path(), enabled)?;
    app.state::<State>().enabled.store(enabled, Ordering::Release);
    Ok(enabled)
}

struct Last { queue: String, remaining: f64, seen: Instant }

/// Tells a queue that ran out from every other way of being stopped.
#[derive(Default)]
pub(crate) struct Observer(Option<Last>);

impl Observer {
    /// One look at MPD's `status`. True once, when the queue has just played to its end.
    pub(crate) fn observe(&mut self, status: &[String], blocked: bool, now: Instant) -> bool {
        let field = |key: &str| status.iter().filter_map(|line| line.split_once(": ")).find(|(k, _)| *k == key).map(|(_, v)| v);
        let number = |key: &str| field(key).and_then(|v| v.parse::<f64>().ok());
        let last = self.0.take();
        let queue = field("playlist").unwrap_or_default();
        match field("state") {
            Some("play") if !blocked && field("repeat") == Some("0") && field("single") == Some("0")
                && field("song").is_some() && field("nextsong").is_none() => {
                // A stream without an end has no duration, and is not a record to continue.
                if let (Some(duration), Some(elapsed)) = (number("duration").filter(|d| *d > 0.0), number("elapsed")) {
                    self.0 = Some(Last { queue: queue.into(), remaining: duration - elapsed, seen: now });
                }
                false
            }
            // At the end MPD forgets the current song; a "stop" of the person keeps it.
            Some("stop") => field("song").is_none() && last.is_some_and(|last| !blocked && last.queue == queue
                && now.duration_since(last.seen).as_secs_f64() + SLACK >= last.remaining),
            _ => false,
        }
    }
}

/// What is known about a record, to look for another like it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Record {
    pub(crate) key: String,
    pub(crate) title: String,
    pub(crate) genres: Vec<String>,
    pub(crate) year: Option<u32>,
}

/// What a server has to say about one record.
pub(crate) struct Similar { pub(crate) seed: Record, pub(crate) offered: Vec<Record>, pub(crate) library: Vec<Record> }

/// How a title is compared: with the queue and with the history.
pub(crate) fn named(title: &str) -> String { title.trim().to_lowercase() }

fn any<'a>(pool: &[&'a Record], heard: &HashSet<String>, random: u64) -> Option<&'a Record> {
    // Something not heard lately, while there is.
    let fresh: Vec<&Record> = pool.iter().copied().filter(|record| !heard.contains(&named(&record.title))).collect();
    let pool = if fresh.is_empty() { pool } else { &fresh };
    (!pool.is_empty()).then(|| pool[(random % pool.len() as u64) as usize])
}

/// The server's own suggestions first. Without any: the same genre, near in time when
/// possible; without a genre, the same years; without either, nothing.
pub(crate) fn choose<'a>(seed: &Record, offered: &'a [Record], library: &'a [Record],
    queued: &HashSet<String>, heard: &HashSet<String>, random: u64) -> Option<&'a Record> {
    let allowed = |record: &&Record| record.key != seed.key && !queued.contains(&named(&record.title));
    let offered: Vec<&Record> = offered.iter().filter(allowed).collect();
    if let Some(record) = any(&offered, heard, random) { return Some(record); }
    let near = |record: &&Record, years: u32| matches!((seed.year, record.year), (Some(a), Some(b)) if a.abs_diff(b) <= years);
    let genres: HashSet<String> = seed.genres.iter().map(|genre| named(genre)).collect();
    let library: Vec<&Record> = library.iter().filter(allowed).collect();
    if genres.is_empty() {
        let era: Vec<&Record> = library.into_iter().filter(|record| near(record, 5)).collect();
        return any(&era, heard, random);
    }
    let same: Vec<&Record> = library.into_iter().filter(|record| record.genres.iter().any(|genre| genres.contains(&named(genre)))).collect();
    let close: Vec<&Record> = same.iter().copied().filter(|record| near(record, 10)).collect();
    any(if close.is_empty() { &same } else { &close }, heard, random)
}

/// The player at one moment.
#[derive(Clone, Debug, Default)]
pub(crate) struct Look {
    pub(crate) status: Vec<String>,
    /// Anything a person asked for, and the part of it that moves the playback.
    pub(crate) asked: u64,
    pub(crate) transport: u64,
}

impl Look {
    fn stopped_at_the_end(&self) -> bool {
        self.status.iter().any(|line| line == "state: stop") && !self.status.iter().any(|line| line.starts_with("song: "))
    }
}

/// What continuing needs of the app, so that the order of its checks can be tried.
pub(crate) trait Host {
    type Found;
    async fn look(&self) -> Result<Look, String>;
    async fn queue(&self) -> Result<Vec<crate::audio::TrackMetadata>, String>;
    async fn find(&self, last: crate::audio::TrackMetadata, queued: HashSet<String>) -> Result<Option<Self::Found>, String>;
    fn wanted(&self) -> bool;
    /// Admits an intent only if `seen` still holds, appends, and gives the intent back.
    async fn add(&self, found: &Self::Found, seen: &Look) -> Result<String, String>;
    /// Plays position `start` unless something was asked for since `seen`.
    async fn play(&self, start: usize, intent: String, seen: &Look) -> Result<(), String>;
    fn tell(&self, found: Self::Found);
}

fn superseded() -> String { "PLAYBACK_SUPERSEDED".into() }

/// Still the stop that was seen: nothing was asked for since, by anyone.
pub(crate) fn untouched(now: &Look, seen: &Look) -> Result<(), String> {
    if now.asked != seen.asked || !now.stopped_at_the_end() { return Err(superseded()); }
    Ok(())
}

/// After the record was added: the queue edits are ours, a pause or a stop is not.
pub(crate) fn still_stopped(now: &Look, seen: &Look) -> Result<(), String> {
    if now.transport != seen.transport || !now.stopped_at_the_end() { return Err(superseded()); }
    Ok(())
}

/// Says which step gave up, after how long and why, in fixed words only.
pub(crate) async fn keep_playing<H: Host>(host: &H, seen: Look) -> Result<(), String> {
    let (mut step, started) = (("queue", Instant::now()), Instant::now());
    let result = continue_queue(host, seen, &mut step).await;
    if let Err(error) = &result {
        eprintln!("[ContinueSimilar] not_continued step={} step_ms={} total_ms={} {}", step.0, step.1.elapsed().as_millis(),
            started.elapsed().as_millis(), crate::queue_trace::kind(error));
    }
    result
}

async fn continue_queue<H: Host>(host: &H, seen: Look, step: &mut (&'static str, Instant)) -> Result<(), String> {
    let queue = host.queue().await?;
    let Some(last) = queue.last().cloned() else { return Ok(()) };
    let queued: HashSet<String> = queue.iter().map(|track| named(&track.album)).collect();
    *step = ("find", Instant::now());
    let Some(found) = tokio::time::timeout(Duration::from_secs(30), host.find(last, queued))
        .await.map_err(|_| "CONTINUE_SIMILAR_TIMEOUT")?? else { return Ok(()) };
    // The end of the queue can keep the engine from answering for a moment: nothing is
    // written to it before it answers, and what was asked meanwhile wins.
    *step = ("wait", Instant::now());
    let mut tries = 0;
    loop {
        if !host.wanted() { return Ok(()) }
        match host.look().await {
            Ok(now) => break untouched(&now, &seen)?,
            Err(_) if tries < 20 => {
                tries += 1;
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            Err(error) => return Err(error),
        }
    }
    *step = ("add", Instant::now());
    let intent = host.add(&found, &seen).await?;
    *step = ("play", Instant::now());
    // Closing the output at the end of the queue can keep the engine from answering for a
    // moment. Each try checks again that nothing was asked for meanwhile.
    let mut tries = 0;
    loop {
        match host.play(queue.len(), intent.clone(), &seen).await {
            Err(error) if error == NOT_READY && tries < 20 => {
                tries += 1;
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            played => break played?,
        }
    }
    host.tell(found);
    Ok(())
}

/// Acts under the intent that added the record, so that anything asked meanwhile wins.
pub(crate) fn under<T>(audio: &std::sync::Mutex<crate::audio::AudioEngine>, transactions: &crate::ConfigTransactionState,
    intent: &str, apply: impl FnOnce(&mut crate::audio::AudioEngine) -> Result<T, String>) -> Result<T, String> {
    crate::finish_playback_intent(audio, transactions, intent, apply)
}

fn look(app: &AppHandle) -> Option<Look> {
    let audio = app.state::<crate::AudioState>();
    let engine = audio.0.try_lock().ok()?;
    look_at(&engine).ok()
}

fn look_at(engine: &crate::audio::AudioEngine) -> Result<Look, String> {
    Ok(Look { status: engine.status_lines()?, asked: engine.commands_seen(), transport: engine.transport_seen() })
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|_| UNAVAILABLE)?
}

struct App(AppHandle);

impl Host for App {
    type Found = crate::remote_bridge::Found;

    async fn look(&self) -> Result<Look, String> {
        let app = self.0.clone();
        blocking(move || look(&app).ok_or_else(|| UNAVAILABLE.into())).await
    }
    async fn queue(&self) -> Result<Vec<crate::audio::TrackMetadata>, String> {
        let app = self.0.clone();
        blocking(move || app.state::<crate::AudioState>().0.lock().map(|engine| engine.get_queue()).map_err(|_| UNAVAILABLE.into())).await
    }
    async fn find(&self, last: crate::audio::TrackMetadata, queued: HashSet<String>) -> Result<Option<Self::Found>, String> {
        crate::remote_bridge::similar_record(self.0.clone(), last, queued).await
    }
    fn wanted(&self) -> bool { get_continue_similar(self.0.clone()) }
    async fn add(&self, found: &Self::Found, seen: &Look) -> Result<String, String> {
        let (app, seen) = (self.0.clone(), seen.clone());
        let intent = blocking(move || {
            let audio = app.state::<crate::AudioState>();
            let transactions = app.state::<crate::ConfigTransactionState>();
            crate::admit_or_validate_playback_checked(&audio.0, &transactions, None, |engine| untouched(&look_at(engine)?, &seen))
        }).await?;
        crate::enqueue_tracks_impl(self.0.clone(), found.tracks.clone(), crate::audio::QueueInsertPlacement::End, Some(intent.clone()), None).await?;
        Ok(intent)
    }
    async fn play(&self, start: usize, intent: String, seen: &Look) -> Result<(), String> {
        let (app, seen) = (self.0.clone(), seen.clone());
        blocking(move || {
            let shared = app.state::<crate::ConfigState>().0.lock().map(|config| crate::is_shared_output(&config)).map_err(|_| UNAVAILABLE)?;
            let audio = app.state::<crate::AudioState>();
            let transactions = app.state::<crate::ConfigTransactionState>();
            under(&audio.0, &transactions, &intent, |engine| {
                still_stopped(&look_at(engine).map_err(|_| NOT_READY)?, &seen)?;
                // Asked before the command: a refused one would count as someone's.
                if !engine.accepts_commands() { return Err(NOT_READY.into()); }
                if engine.get_queue().len() <= start { return Err(superseded()); }
                let position = engine.playable_queue_position(start).ok_or(UNAVAILABLE)?;
                engine.play_index(position, shared)
            })
        }).await
    }
    fn tell(&self, found: Self::Found) {
        crate::playback_notice::post(crate::playback_notice::Body::Continued { album: found.album, artist: found.artist });
    }
}

pub(crate) fn start(app: &AppHandle) {
    let state = app.state::<State>();
    state.enabled.store(load(&path()), Ordering::Release);
    let host = App(app.clone());
    tauri::async_runtime::spawn(async move {
        let mut observer = Observer::default();
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            if !host.wanted() { observer = Observer::default(); continue; }
            let Ok(seen) = host.look().await else { continue };
            if !observer.observe(&seen.status, crate::sleep_timer::waiting_for_an_end(&host.0), Instant::now()) { continue; }
            // The music stops as it always did; the reason is already in the log.
            let _ = keep_playing(&host, seen).await;
        }
    });
}

#[cfg(test)]
#[path = "continue_similar/tests.rs"]
mod tests;
