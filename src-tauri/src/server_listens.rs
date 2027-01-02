//! Tells Plex, Subsonic and Jellyfin what was listened to, each one only its own
//! tracks and only with its key on (off from the factory). The listening rule is the one
//! of `scrobbling`. Pending reports are bounded and survive a restart. Neither address
//! nor token is kept or logged here.
use crate::audio::{CurrentMedia, MediaLocator, PlaybackStatus, TrackMetadata};
use crate::scrobbling::{Observation as Listening, Target, Track, Tracker};
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Manager};
use tokio::sync::{mpsc, oneshot, watch};

pub(crate) mod presence;

const UNAVAILABLE: &str = "SERVER_LISTENS_UNAVAILABLE";
const MAX_PENDING: usize = 500;
/// A report that could not be delivered for this long is dropped.
const EXPIRES: u64 = 30 * 24 * 3600;
const CLOSING_WAIT: Duration = Duration::from_millis(1500);
const SOURCES: [Source; 3] = [Source::Plex, Source::Navidrome, Source::Jellyfin];
fn index(source: Source) -> usize { match source { Source::Plex => 0, Source::Navidrome => 1, Source::Jellyfin => 2 } }
fn utc() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) }

#[derive(Clone, Copy, Debug, serde::Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Source {
    Plex,
    Navidrome,
    Jellyfin,
}
impl Source {
    pub(crate) fn code(self, suffix: &str) -> String {
        let prefix = match self { Source::Plex => "PLEX", Source::Navidrome => "NAVIDROME", Source::Jellyfin => "JELLYFIN" };
        format!("{prefix}_{suffix}")
    }
    pub(crate) fn enabled(self) -> bool {
        match self {
            Source::Plex => crate::music_sources::plex(),
            Source::Navidrome => crate::music_sources::navidrome(),
            Source::Jellyfin => crate::music_sources::jellyfin(),
        }
    }
}

/// The live connection a report goes through.
#[derive(Clone)]
pub(crate) enum Reporter {
    Plex { client: crate::plex::PlexClient },
    Navidrome(crate::navidrome::Reporter),
    Jellyfin(crate::jellyfin::Reporter),
}
impl Reporter {
    /// What plays now, for the server's activity screen. Never a count, never kept.
    pub(crate) async fn playing(&self, report: &presence::Report) -> Result<(), String> {
        match self {
            Reporter::Plex { client } => client.timeline(report).await,
            Reporter::Jellyfin(server) => server.playing(report).await,
            // Subsonic's "now playing" is the announcement below.
            Reporter::Navidrome(_) => Ok(()),
        }
    }
    /// The server and person of the live connection.
    pub(crate) fn account(&self) -> Option<String> {
        match self {
            Reporter::Plex { client, .. } => client.owner_mark(),
            Reporter::Navidrome(server) => Some(server.account()),
            Reporter::Jellyfin(server) => Some(server.account()),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Pending {
    id: u64,
    pub(crate) source: Source,
    /// The server and person it belongs to: never sent to another one.
    pub(crate) account: String,
    pub(crate) item: String,
    pub(crate) started_at: u64,
    next_attempt: u64,
    attempts: u8,
}
#[derive(Clone, Serialize, Deserialize)]
struct File { version: u32, next_id: u64, enabled: [bool; 3], pending: Vec<Pending> }
impl Default for File {
    fn default() -> Self { Self { version: 1, next_id: 1, enabled: [false; 3], pending: Vec::new() } }
}
/// The server track that is playing.
pub(crate) struct Playing {
    pub(crate) source: Source,
    pub(crate) account: String,
    pub(crate) item: String,
    pub(crate) queue_index: usize,
}
pub(crate) struct Sample {
    pub(crate) at: Instant,
    pub(crate) utc: u64,
    pub(crate) playing: Option<Playing>,
    pub(crate) running: bool,
    pub(crate) stopped: bool,
    pub(crate) gap: bool,
    pub(crate) elapsed: f64,
    pub(crate) duration: f64,
}
/// The accounting, apart from the disk and the network.
pub(crate) struct Core {
    file: File,
    tracker: Tracker,
    since: [Instant; 3],
}
impl Core {
    fn new(file: File) -> Self { Self { file, tracker: Tracker::default(), since: [Instant::now(); 3] } }
    pub(crate) fn any_enabled(&self) -> bool { self.file.enabled.contains(&true) }
    pub(crate) fn set_enabled(&mut self, source: Source, enabled: bool) {
        let i = index(source);
        if self.file.enabled[i] == enabled { return; }
        self.file.enabled[i] = enabled;
        self.since[i] = Instant::now();
        if !enabled { self.file.pending.retain(|job| job.source != source); }
    }
    /// The track to announce as playing, and whether the pending list changed.
    pub(crate) fn observe(&mut self, sample: Sample) -> (Option<Pending>, bool) {
        let current = sample.playing.as_ref();
        let target = current.filter(|p| self.file.enabled[index(p.source)])
            .map(|p| Target { account: format!("{}:{}", index(p.source), p.account), since: self.since[index(p.source)] });
        // Neither the connection nor a new session is part of the identity: a reconnection
        // must not count the same play again.
        let key = current.map(|p| format!("{}:{}:{}:{}", index(p.source), p.account, p.item, p.queue_index));
        let (now, listens) = self.tracker.observe(Listening {
            at: sample.at, utc: sample.utc, key, playing: sample.running, stopped: sample.stopped, gap: sample.gap,
            elapsed: sample.elapsed,
            // Only the duration matters to a server, which is told the item and nothing else.
            track: Track::new("-", "-", "", sample.duration),
        }, &[target, None]);
        let Some(playing) = sample.playing else { return (None, false); };
        let job = |started_at| Pending { id: 0, source: playing.source, account: playing.account.clone(),
            item: playing.item.clone(), started_at, next_attempt: sample.utc, attempts: 0 };
        let mut changed = false;
        for listen in listens {
            if self.file.pending.len() >= MAX_PENDING { eprintln!("[ServerListens] outcome=queue_full"); continue; }
            let mut job = job(listen.started_at);
            job.id = self.file.next_id;
            self.file.next_id = self.file.next_id.saturating_add(1);
            self.file.pending.push(job);
            changed = true;
        }
        ((!now.is_empty()).then(|| job(sample.utc)), changed)
    }
    /// The oldest report that may be tried now.
    pub(crate) fn due(&self, now: u64) -> Option<Pending> {
        self.file.pending.iter().find(|job| job.next_attempt <= now).cloned()
    }
    fn next_due(&self) -> Option<u64> { self.file.pending.iter().map(|job| job.next_attempt).min() }
    /// What the server said about one report.
    pub(crate) fn settle(&mut self, id: u64, result: &Result<(), String>, now: u64) {
        let refused = matches!(result, Err(error) if error.ends_with("_NOT_FOUND") || error.ends_with("_PERMISSION") || error.ends_with("_INVALID"));
        if result.is_ok() || refused {
            self.file.pending.retain(|job| job.id != id);
        } else if let Some(job) = self.file.pending.iter_mut().find(|job| job.id == id) {
            job.attempts = job.attempts.saturating_add(1);
            job.next_attempt = now.saturating_add((30u64 << job.attempts.min(7)).min(3600));
        }
        self.file.pending.retain(|job| now.saturating_sub(job.started_at) < EXPIRES);
    }
}
/// Sends one report through the live connection, if it is still the same account.
pub(crate) async fn send(reporter: &Reporter, job: &Pending, listened: bool) -> Result<(), String> {
    if reporter.account().as_deref() != Some(job.account.as_str()) { return Err(job.source.code("CONTEXT_CHANGED")); }
    match reporter {
        Reporter::Plex { client, .. } => client.mark_played(&job.item).await,
        Reporter::Navidrome(server) => server.report(&job.item, job.started_at, listened).await,
        Reporter::Jellyfin(server) => server.report(&job.item, job.started_at).await,
    }
}
/// What the background loop needs from the app, so it can run in a test.
trait Env: Send + Sync + 'static {
    fn load(&self) -> Result<File, String>;
    fn save(&self, file: &File) -> Result<(), String>;
    /// Who is signed in, only while that Plex server is the selected one.
    fn plex_account(&self, server: &str) -> Option<String>;
    fn reporter(&self, source: Source) -> impl std::future::Future<Output = Result<Reporter, String>> + Send;
}
fn path() -> PathBuf { crate::persistence::sonante_config_dir().join("server-listens.json") }
impl Env for AppHandle {
    fn load(&self) -> Result<File, String> {
        self.state::<crate::profile_lease::State>().lease().and_then(|lease| { lease.validate()?; load(&path()) })
    }
    fn save(&self, file: &File) -> Result<(), String> {
        self.state::<crate::profile_lease::State>().lease().and_then(|lease| lease.validate())
            .map_err(|_| UNAVAILABLE.to_string()).and_then(|()| write(&path(), file))
    }
    fn plex_account(&self, server: &str) -> Option<String> {
        let client = self.state::<crate::PlexState>().0.lock().ok()?.clone();
        client.navigation_server_is_selected(server).then(|| client.owner_mark())?
    }
    async fn reporter(&self, source: Source) -> Result<Reporter, String> {
        if !source.enabled() { return Err(source.code("UNAVAILABLE")); }
        Ok(match source {
            Source::Plex => Reporter::Plex {
                client: self.state::<crate::PlexState>().0.lock().map_err(|_| source.code("UNAVAILABLE"))?.clone(),
            },
            Source::Navidrome => Reporter::Navidrome(crate::navidrome::reporter(self).await?),
            Source::Jellyfin => Reporter::Jellyfin(crate::jellyfin::reporter(self).await?),
        })
    }
}

/// What the status of the engine and its queue say, before the account of a Plex server.
struct Observed {
    at: Instant,
    utc: u64,
    media: Option<(Source, String, Option<String>, usize)>,
    server: String,
    running: bool,
    stopped: bool,
    gap: bool,
    elapsed: f64,
    duration: f64,
}
fn observed(status: &PlaybackStatus, track: Option<&TrackMetadata>) -> Observed {
    let locator = track.and_then(|track| track.media_locator.as_ref());
    let mut server = String::new();
    let mut known = true;
    let media = match (status.current_media.as_ref(), locator) {
        (Some(CurrentMedia::Plex { server_id, queue_index, .. }), locator) => {
            server = server_id.clone();
            match locator {
                Some(MediaLocator::Plex { rating_key: Some(key), .. }) => Some((Source::Plex, key.clone(), None, *queue_index)),
                _ => { known = locator.is_some(); None }
            }
        }
        (Some(CurrentMedia::Navidrome { song_id, queue_index, .. }), locator) => match locator {
            Some(MediaLocator::Navidrome { account_id: Some(account), .. }) => Some((Source::Navidrome, song_id.clone(), Some(account.clone()), *queue_index)),
            _ => { known = locator.is_some(); None }
        },
        (Some(CurrentMedia::Jellyfin { song_id, queue_index, .. }), locator) => match locator {
            Some(MediaLocator::Jellyfin { account_id: Some(account), .. }) => Some((Source::Jellyfin, song_id.clone(), Some(account.clone()), *queue_index)),
            _ => { known = locator.is_some(); None }
        },
        // Local, radio and UPnP are never told to a server.
        _ => None,
    };
    Observed {
        at: Instant::now(), utc: utc(), media: media.filter(|(source, ..)| source.enabled()), server,
        running: status.state == "play", stopped: status.state == "stop",
        gap: !status.snapshot_consistent || status.playback_error.is_some() || !known,
        elapsed: status.elapsed, duration: status.duration,
    }
}

/// The part of an observation the activity needs.
struct Shown { at: Instant, running: bool, stopped: bool, gap: bool, elapsed: f64, duration: f64 }

#[derive(Default, Clone, Serialize)]
pub struct ServiceStatus { enabled: bool, pending: usize, error: Option<String> }
#[derive(Default, Clone, Serialize)]
pub struct Status { available: bool, plex: ServiceStatus, navidrome: ServiceStatus, jellyfin: ServiceStatus }
enum Command {
    Observe(Observed),
    Set(Source, bool, oneshot::Sender<Result<Status, String>>),
}
#[derive(Default)]
pub struct State {
    sender: Mutex<Option<mpsc::Sender<Command>>>,
    task: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    /// Signalled once the servers were told that nothing plays anymore.
    closed: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
    view: Arc<Mutex<Status>>,
    active: Arc<AtomicBool>,
}
pub(crate) fn start(app: &AppHandle) {
    let Some(state) = app.try_state::<State>() else { return; };
    let Ok(mut sender) = state.sender.lock() else { return; };
    if sender.is_some() { return; }
    let (tx, rx) = mpsc::channel(128);
    *sender = Some(tx);
    let (handle, view, active) = (app.clone(), state.view.clone(), state.active.clone());
    let (closing, closed) = std::sync::mpsc::channel();
    if let Ok(mut slot) = state.closed.lock() { *slot = Some(closed); }
    let task = tauri::async_runtime::spawn(run(handle, view, active, rx, closing));
    if let Ok(mut slot) = state.task.lock() { *slot = Some(task); };
}
pub(crate) fn shutdown(app: &AppHandle) {
    let Some(state) = app.try_state::<State>() else { return; };
    state.active.store(false, Ordering::Release);
    if let Ok(mut slot) = state.task.lock() { if let Some(task) = slot.take() { task.abort(); } }
    if let Ok(mut sender) = state.sender.lock() { sender.take(); };
    // Closing the app removes the activity from the server; a server that is away is not waited for.
    if let Some(closed) = state.closed.lock().ok().and_then(|mut slot| slot.take()) {
        let _ = closed.recv_timeout(CLOSING_WAIT);
    };
}
pub(crate) fn is_enabled(app: &AppHandle) -> bool {
    app.try_state::<State>().is_some_and(|state| state.active.load(Ordering::Acquire))
}
/// Bounded and without waiting: playback never depends on a server.
pub(crate) fn observe(app: &AppHandle, status: &PlaybackStatus, track: Option<TrackMetadata>) {
    let Some(state) = app.try_state::<State>() else { return; };
    let observation = observed(status, track.as_ref());
    if let Ok(sender) = state.sender.try_lock() {
        if let Some(sender) = sender.as_ref() { let _ = sender.try_send(Command::Observe(observation)); }
    };
}
#[tauri::command]
pub fn get_server_listens(state: tauri::State<'_, State>) -> Status {
    state.view.lock().map(|view| view.clone()).unwrap_or_default()
}
#[tauri::command]
pub(crate) async fn set_server_listens(app: AppHandle, source: Source, enabled: bool) -> Result<Status, String> {
    if crate::null_output_test_mode() { return Err("NULL_OUTPUT_TEST_SERVICES_DISABLED".into()); }
    let sender = app.state::<State>().sender.lock().map_err(|_| UNAVAILABLE)?.clone().ok_or(UNAVAILABLE)?;
    let (reply, read) = oneshot::channel();
    sender.send(Command::Set(source, enabled, reply)).await.map_err(|_| UNAVAILABLE)?;
    read.await.map_err(|_| UNAVAILABLE.to_string())?
}

fn load(path: &std::path::Path) -> Result<File, String> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    use std::io::Read;
    let file = match std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(File::default()),
        Err(_) => return Err(UNAVAILABLE.into()),
    };
    let data = file.metadata().map_err(|_| UNAVAILABLE)?;
    if !data.is_file() || data.uid() != unsafe { libc::geteuid() } || data.mode() & 0o077 != 0 || data.len() > 1024 * 1024 {
        return Err(UNAVAILABLE.into());
    }
    let mut bytes = Vec::new();
    file.take(1024 * 1024).read_to_end(&mut bytes).map_err(|_| UNAVAILABLE)?;
    let file: File = serde_json::from_slice(&bytes).map_err(|_| UNAVAILABLE)?;
    if file.version != 1 || file.pending.len() > MAX_PENDING { return Err(UNAVAILABLE.into()); }
    Ok(file)
}
fn write(path: &std::path::Path, file: &File) -> Result<(), String> {
    let bytes = serde_json::to_vec(file).map_err(|_| UNAVAILABLE)?;
    crate::persistence::atomic_write_private_synced(path, &bytes, "server-listens.json").map_err(|_| UNAVAILABLE.into())
}
struct Worker<E: Env> {
    env: Arc<E>,
    /// What plays on a server with its key on, for `presence`.
    now: watch::Sender<Option<presence::Now>>,
    core: Core,
    view: Arc<Mutex<Status>>,
    active: Arc<AtomicBool>,
    errors: [Option<String>; 3],
    usable: bool,
    announce: Option<Pending>,
}
impl<E: Env> Worker<E> {
    fn publish(&self) {
        let service = |source| ServiceStatus {
            enabled: self.core.file.enabled[index(source)],
            pending: self.core.file.pending.iter().filter(|job| job.source == source).count(),
            error: self.errors[index(source)].clone(),
        };
        let [plex, navidrome, jellyfin] = SOURCES.map(service);
        if let Ok(mut view) = self.view.lock() { *view = Status { available: self.usable, plex, navidrome, jellyfin }; }
        self.active.store(self.usable && self.core.any_enabled(), Ordering::Release);
    }
    fn save(&mut self) -> Result<(), String> {
        let result = self.env.save(&self.core.file);
        if result.is_err() { self.usable = false; }
        result
    }
    fn observation(&mut self, o: Observed) {
        let shown = Shown { at: o.at, running: o.running, stopped: o.stopped, gap: o.gap, elapsed: o.elapsed, duration: o.duration };
        let playing = o.media.and_then(|(source, item, account, queue_index)| {
            let account = match account {
                Some(account) => account,
                None => self.env.plex_account(&o.server)?,
            };
            Some(Playing { source, account, item, queue_index })
        });
        self.show(playing.as_ref(), &shown);
        let (announce, changed) = self.core.observe(Sample { at: o.at, utc: o.utc, playing, running: o.running,
            stopped: o.stopped, gap: o.gap, elapsed: o.elapsed, duration: o.duration });
        // Only Subsonic takes "now playing" in a single call that needs no follow-up.
        if let Some(job) = announce.filter(|job| job.source == Source::Navidrome) { self.announce = Some(job); }
        if changed { let _ = self.save(); self.publish(); }
    }
    fn show(&mut self, playing: Option<&Playing>, o: &Shown) {
        // A status that could not be read whole says nothing new.
        if o.gap && !o.stopped { return; }
        let now = playing.filter(|p| !o.stopped && p.source != Source::Navidrome && self.core.file.enabled[index(p.source)])
            .map(|p| presence::Now { source: p.source, account: p.account.clone(), item: p.item.clone(), queue_index: p.queue_index,
                paused: !o.running, position: o.elapsed, duration: o.duration, at: o.at });
        self.now.send_replace(now);
    }
    async fn deliver(&mut self) {
        if let Some(job) = self.announce.take() {
            if self.core.file.enabled[index(job.source)] {
                if let Ok(reporter) = self.env.reporter(job.source).await { let _ = send(&reporter, &job, false).await; }
            }
            return;
        }
        let Some(job) = self.core.due(utc()) else { return; };
        let result = match self.env.reporter(job.source).await {
            Ok(reporter) => send(&reporter, &job, true).await,
            Err(error) => Err(error),
        };
        let source = match job.source { Source::Plex => "plex", Source::Navidrome => "subsonic", Source::Jellyfin => "jellyfin" };
        eprintln!("[ServerListens] source={source} outcome={}", if result.is_ok() { "accepted" } else { "failed" });
        self.core.settle(job.id, &result, utc());
        self.errors[index(job.source)] = result.err();
        let _ = self.save();
        self.publish();
    }
}
async fn run(env: impl Env, view: Arc<Mutex<Status>>, active: Arc<AtomicBool>, mut rx: mpsc::Receiver<Command>,
    closing: std::sync::mpsc::Sender<()>,
) {
    let loaded = env.load();
    let usable = loaded.is_ok();
    let env = Arc::new(env);
    let (now, latest) = watch::channel(None);
    // Apart from this loop, which it must not delay, and outliving it to say that it ended.
    let presence = presence::run(env.clone(), latest);
    tokio::spawn(async move { presence.await; let _ = closing.send(()); });
    let mut worker = Worker { env, now, core: Core::new(loaded.unwrap_or_default()), view, active, errors: Default::default(), usable, announce: None };
    worker.publish();
    loop {
        let delay = match worker.core.next_due() {
            _ if worker.announce.is_some() => Duration::ZERO,
            Some(due) if worker.usable => Duration::from_secs(due.saturating_sub(utc()).min(3600)),
            _ => Duration::from_secs(3600),
        };
        tokio::select! { biased;
            command = rx.recv() => match command {
                Some(Command::Observe(o)) => if worker.usable { worker.observation(o) },
                Some(Command::Set(source, enabled, reply)) => {
                    let result = if worker.usable {
                        worker.core.set_enabled(source, enabled);
                        if !enabled {
                            if worker.now.borrow().as_ref().is_some_and(|now| now.source == source) { worker.now.send_replace(None); }
                            worker.errors[index(source)] = None;
                            if worker.announce.as_ref().is_some_and(|job| job.source == source) { worker.announce = None; }
                        }
                        worker.save()
                    } else { Err(UNAVAILABLE.into()) };
                    worker.publish();
                    let _ = reply.send(result.map(|()| worker.view.lock().map(|view| view.clone()).unwrap_or_default()));
                }
                None => break,
            },
            _ = tokio::time::sleep(delay) => worker.deliver().await,
        }
    }
}

#[cfg(test)]
mod tests;
