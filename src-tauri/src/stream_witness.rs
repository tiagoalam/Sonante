//! What the loopback bridge saw of each stream it handed to the engine. The
//! bit-perfect indication of a server track rests on it: the FLAC header is the
//! one in the bytes the engine received, and anything a bad network can do
//! (a stop, a partial request, a short or resized body, silence the engine put in
//! for lack of data) leaves a fault that stays while the track is the current or
//! next one. Nothing here names a server, a track or a credential.
use std::{collections::HashMap, fs, io::{Read, Seek, SeekFrom}, path::{Path, PathBuf},
    sync::{Mutex, MutexGuard}, time::{Duration, Instant, SystemTime}};

/// Waiting this long for the server counts as a stopped stream.
pub(crate) const STALL: Duration = Duration::from_secs(1);
/// What MPD 0.24 writes when it had to play silence for lack of data.
const SILENCE: &[u8] = b"Decoder is too slow; playing silence to avoid xrun";
/// MPD writes it at most once in this long, so a recent one may hide the next.
const SILENCE_THROTTLE: Duration = Duration::from_secs(5);
/// "fLaC", the block header and STREAMINFO.
const HEADER: usize = 42;
const KEPT: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fault { Partial, Status, UnknownLength, LengthChanged, Stalled, Cut, Silence, NoEngineLog }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Flac { pub bits: u8, pub rate: u32, pub channels: u8 }

pub(crate) fn flac_header(bytes: &[u8]) -> Option<Flac> {
    // STREAMINFO is the first block and is 34 bytes; an ID3 tag in front means no.
    if bytes.len() < HEADER || &bytes[..4] != b"fLaC" || bytes[4] & 0x7f != 0 || bytes[5..8] != [0, 0, 34] {
        return None;
    }
    let packed = u32::from_be_bytes(bytes[18..22].try_into().ok()?);
    Some(Flac { rate: packed >> 12, channels: ((packed >> 9) & 7) as u8 + 1, bits: ((packed >> 4) & 31) as u8 + 1 })
}

#[derive(Default)]
struct Entry {
    header: Vec<u8>,
    length: Option<u64>,
    fault: Option<Fault>,
    /// Requests being served, and since when each waits for the server.
    open: HashMap<u64, Option<Instant>>,
    /// Size of the engine log when the latest request began.
    log_mark: Option<u64>,
    seen: u64,
}

#[derive(Default)]
struct Registry { entries: HashMap<String, Entry>, serial: u64, engine_log: Option<PathBuf> }

static REGISTRY: Mutex<Option<Registry>> = Mutex::new(None);

fn registry() -> MutexGuard<'static, Option<Registry>> {
    let mut guard = REGISTRY.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.get_or_insert_with(Registry::default);
    guard
}

fn with<T>(work: impl FnOnce(&mut Registry) -> T) -> T {
    work(registry().as_mut().expect("created above"))
}

/// The log of the engine the app started; `None` when it writes none.
pub(crate) fn set_engine_log(path: Option<PathBuf>) {
    with(|r| r.engine_log = path);
}

pub(crate) fn engine_log() -> Option<PathBuf> { with(|r| r.engine_log.clone()) }

/// Where the log stands now, and whether a warning just written could hide the next.
fn log_mark(path: &Path) -> Option<(u64, bool)> {
    let mut file = fs::File::open(path).ok()?;
    let metadata = file.metadata().ok()?;
    let length = metadata.len();
    let recent = metadata.modified().ok()
        .and_then(|at| SystemTime::now().duration_since(at).ok()).is_none_or(|age| age <= SILENCE_THROTTLE);
    let hidden = recent && {
        let mut tail = Vec::new();
        file.seek(SeekFrom::Start(length.saturating_sub(256))).ok()?;
        file.take(256).read_to_end(&mut tail).ok()?;
        tail.windows(SILENCE.len()).any(|w| w == SILENCE)
    };
    Some((length, hidden))
}

/// Whether the engine reported silence after `mark`. `None`: the log cannot tell.
fn silence_since(path: &Path, mark: u64) -> Option<bool> {
    const MOST: u64 = 1 << 20;
    let mut file = fs::File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    if length < mark || length - mark > MOST { return None; }
    file.seek(SeekFrom::Start(mark)).ok()?;
    let mut added = Vec::new();
    file.take(MOST).read_to_end(&mut added).ok()?;
    Some(added.windows(SILENCE.len()).any(|w| w == SILENCE))
}

/// One request being served. Dropped before `finish`, the stream was cut.
pub(crate) struct Stream { key: String, id: u64, length: u64, delivered: u64, partial: bool, finished: bool }

fn entry<'a>(r: &'a mut Registry, key: &str) -> &'a mut Entry {
    r.serial += 1;
    let serial = r.serial;
    if !r.entries.contains_key(key) && r.entries.len() >= KEPT {
        if let Some(oldest) = r.entries.iter().filter(|(_, e)| e.open.is_empty())
            .min_by_key(|(_, e)| e.seen).map(|(k, _)| k.clone()) {
            r.entries.remove(&oldest);
        }
    }
    let entry = r.entries.entry(key.to_owned()).or_default();
    entry.seen = serial;
    entry
}

/// The engine asked for `key` and the server answered.
pub(crate) fn begin(key: &str, partial: bool, status: u16, length: Option<u64>) -> Stream {
    let log = with(|r| r.engine_log.clone());
    // The log is read outside the lock.
    let mark = log.as_deref().and_then(log_mark);
    with(|r| {
        let id = r.serial + 1;
        let entry = entry(r, key);
        let fault = if partial { Some(Fault::Partial) }
            else if status != 200 { Some(Fault::Status) }
            else if length.is_none() { Some(Fault::UnknownLength) }
            else if entry.length.is_some() && entry.length != length { Some(Fault::LengthChanged) }
            else if mark.is_none() { Some(Fault::NoEngineLog) }
            else if mark.is_some_and(|(_, hidden)| hidden) { Some(Fault::Silence) }
            else { None };
        entry.fault = entry.fault.or(fault);
        if !partial {
            entry.length = length;
            entry.header.clear();
            entry.log_mark = mark.map(|(at, _)| at);
        }
        entry.open.insert(id, None);
        Stream { key: key.to_owned(), id, length: length.unwrap_or(0), delivered: 0, partial, finished: false }
    })
}

/// The server did not answer the request, or answered with no file.
pub(crate) fn refused(key: &str) {
    with(|r| { let entry = entry(r, key); entry.fault = entry.fault.or(Some(Fault::Status)); });
}

impl Stream {
    /// Call before each wait for the server.
    pub(crate) fn waiting(&self) {
        with(|r| if let Some(since) = r.entries.get_mut(&self.key).and_then(|e| e.open.get_mut(&self.id)) {
            *since = Some(Instant::now());
        });
    }

    pub(crate) fn received(&mut self, chunk: &[u8]) {
        // A partial request never supplies the header.
        let header = !self.partial && self.delivered < HEADER as u64;
        self.delivered += chunk.len() as u64;
        with(|r| if let Some(entry) = r.entries.get_mut(&self.key) {
            if let Some(since) = entry.open.get_mut(&self.id).and_then(Option::take) {
                if since.elapsed() >= STALL { entry.fault = entry.fault.or(Some(Fault::Stalled)); }
            }
            if header {
                let missing = HEADER.saturating_sub(entry.header.len());
                entry.header.extend_from_slice(&chunk[..chunk.len().min(missing)]);
            }
        });
    }

    /// The connection to the server failed. The stream may be resumed, but the fault
    /// stays.
    pub(crate) fn interrupted(&self) {
        with(|r| if let Some(entry) = r.entries.get_mut(&self.key) {
            entry.fault = entry.fault.or(Some(Fault::Cut));
        });
    }

    /// The server ended the body: whole only when it has the length announced.
    pub(crate) fn finish(&mut self) {
        self.finished = self.partial || self.delivered == self.length;
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        with(|r| if let Some(entry) = r.entries.get_mut(&self.key) {
            entry.open.remove(&self.id);
            if !self.finished { entry.fault = entry.fault.or(Some(Fault::Cut)); }
        });
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict { Unknown, Faulty(Fault), Sound(Flac) }

/// What is known of the stream the engine plays as `key`, judged now.
pub(crate) fn verdict(key: &str) -> Verdict {
    let Some((log, mark)) = with(|r| {
        let log = r.engine_log.clone();
        r.entries.get(key).map(|e| (log, e.log_mark))
    }) else { return Verdict::Unknown };
    let silence = match (log.as_deref(), mark) {
        (Some(log), Some(mark)) => silence_since(log, mark),
        _ => None,
    };
    with(|r| {
        let Some(entry) = r.entries.get_mut(key) else { return Verdict::Unknown };
        match silence {
            Some(true) => entry.fault = entry.fault.or(Some(Fault::Silence)),
            None if mark.is_some() => entry.fault = entry.fault.or(Some(Fault::NoEngineLog)),
            _ => {}
        }
        if entry.open.values().any(|since| since.is_some_and(|at| at.elapsed() >= STALL)) {
            entry.fault = entry.fault.or(Some(Fault::Stalled));
        }
        if let Some(fault) = entry.fault { return Verdict::Faulty(fault); }
        match (entry.length, mark, flac_header(&entry.header)) {
            (Some(_), Some(_), Some(flac)) => Verdict::Sound(flac),
            _ => Verdict::Unknown,
        }
    })
}

pub(crate) fn any() -> bool {
    with(|r| !r.entries.is_empty())
}

/// Forgets every stream but the current and next ones: a later play of the others
/// is judged from its own request.
pub(crate) fn forget_all_but(keep: &[&str]) {
    with(|r| r.entries.retain(|key, entry| !entry.open.is_empty() || keep.contains(&key.as_str())));
}

#[cfg(all(test, target_os = "linux"))]
#[path = "stream_witness_tests.rs"]
mod tests;
