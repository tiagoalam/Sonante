//! The exact seek index, built behind the music.
//!
//! A track starts without the index (provisional reading), and this one worker then reads
//! the stereo area once, for the sessions that come after. The disc it reads is usually the
//! one that is playing, so it works at the lowest priority and stands aside whenever
//! playback wants the disk. An index half built is saved and resumed later.

use sonante_sqlite_catalog::{
    Catalog, SacdIndexCancellation, SacdIndexManager, SacdIndexState, SacdTrackLocator,
};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, AtomicUsize, Ordering},
        Condvar, Mutex, MutexGuard,
    },
    thread,
    time::{Duration, Instant},
};

/// 2 MiB, so that standing aside never takes long.
const STEP_SECTORS: u64 = 1024;
/// Steps between saves (64 MiB); each save is a disk sync.
const STEPS_PER_SAVE: u32 = 32;
const DEMAND_HOLD: Duration = Duration::from_millis(500);

static FOREGROUND_READS: AtomicUsize = AtomicUsize::new(0);
static DEMAND_UNTIL: AtomicU64 = AtomicU64::new(0);

fn now_millis() -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Held while playback reads the image.
pub(crate) struct ForegroundRead;

impl ForegroundRead {
    pub(crate) fn begin() -> Self {
        FOREGROUND_READS.fetch_add(1, Ordering::AcqRel);
        Self
    }
}

impl Drop for ForegroundRead {
    fn drop(&mut self) {
        FOREGROUND_READS.fetch_sub(1, Ordering::AcqRel);
    }
}

/// The engine took a block as fast as it was offered: it is filling its buffer.
pub(crate) fn engine_is_hungry() {
    DEMAND_UNTIL.fetch_max(now_millis() + DEMAND_HOLD.as_millis() as u64, Ordering::AcqRel);
}

fn playback_needs_disk() -> bool {
    FOREGROUND_READS.load(Ordering::Acquire) > 0 || now_millis() < DEMAND_UNTIL.load(Ordering::Acquire)
}

#[derive(Clone)]
struct Job {
    database: PathBuf,
    cache: PathBuf,
    locator: String,
    image: (i64, PathBuf),
}

struct State {
    jobs: VecDeque<Job>,
    running: Option<(i64, PathBuf)>,
    /// Foreground indexing holds the worker off the index.
    holds: usize,
    stopped: bool,
    started: bool,
}

static STATE: Mutex<State> = Mutex::new(State {
    jobs: VecDeque::new(), running: None, holds: 0, stopped: false, started: false,
});
static CHANGED: Condvar = Condvar::new();

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Queues the image of a track for indexing, once however many of its tracks ask.
pub(crate) fn schedule(database: PathBuf, cache: PathBuf, locator: String) {
    let Ok(parsed) = SacdTrackLocator::parse(&locator) else { return };
    let image = (parsed.source_id, parsed.relative_path);
    let mut state = state();
    if state.stopped || state.running.as_ref() == Some(&image) || state.jobs.iter().any(|job| job.image == image) {
        return;
    }
    state.jobs.push_back(Job { database, cache, locator, image });
    if !state.started {
        state.started = thread::Builder::new().name("sonante-sacd-background".into()).spawn(work).is_ok();
    }
    CHANGED.notify_all();
}

/// While held, the worker has saved and let go of its index, and takes no other.
pub(crate) struct Hold;

pub(crate) fn hold() -> Hold {
    let mut state = state();
    state.holds += 1;
    CHANGED.notify_all();
    let deadline = Instant::now() + Duration::from_secs(10);
    while state.running.is_some() && Instant::now() < deadline {
        state = CHANGED.wait_timeout(state, Duration::from_millis(50))
            .unwrap_or_else(std::sync::PoisonError::into_inner).0;
    }
    Hold
}

impl Drop for Hold {
    fn drop(&mut self) {
        state().holds -= 1;
        CHANGED.notify_all();
    }
}

/// The application is closing.
pub(crate) fn stop() {
    let mut state = state();
    state.stopped = true;
    state.jobs.clear();
    CHANGED.notify_all();
    let deadline = Instant::now() + Duration::from_secs(2);
    while state.running.is_some() && Instant::now() < deadline {
        state = CHANGED.wait_timeout(state, Duration::from_millis(50))
            .unwrap_or_else(std::sync::PoisonError::into_inner).0;
    }
}

fn interrupted() -> bool {
    let state = state();
    state.stopped || state.holds > 0
}

fn lower_priority() {
    // Both act on the calling thread. The idle I/O class is "3 << 13".
    // SAFETY: plain system calls with no memory arguments.
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 19);
        libc::syscall(libc::SYS_ioprio_set, 1, 0, 3 << 13);
    }
}

fn work() {
    lower_priority();
    loop {
        let job = {
            let mut state = state();
            loop {
                if state.stopped {
                    return;
                }
                if state.holds == 0 {
                    if let Some(job) = state.jobs.pop_front() {
                        state.running = Some(job.image.clone());
                        break job;
                    }
                }
                state = CHANGED.wait(state).unwrap_or_else(std::sync::PoisonError::into_inner);
            }
        };
        let again = build(&job);
        let mut state = state();
        state.running = None;
        if again && !state.stopped {
            state.jobs.push_front(job);
        }
        CHANGED.notify_all();
    }
}

/// Indexes one image. True when it was interrupted and should run again; a source that is
/// gone, disabled or changed drops the job.
fn build(job: &Job) -> bool {
    let Ok(locator) = SacdTrackLocator::parse(&job.locator) else { return false };
    let Ok(catalog) = Catalog::open(&job.database) else { return false };
    let Ok((track, file)) = catalog.open_verified_sacd_image(&locator) else { return false };
    let Ok(manager) = SacdIndexManager::new(&job.cache) else { return false };
    let mut index = match manager.begin(track, &file, SacdIndexCancellation::default()) {
        Ok(index) => index,
        // Another job holds the index; any other failure would only repeat.
        Err(error) if error.contains("another SACD index job") => {
            thread::sleep(Duration::from_millis(200));
            return true;
        }
        Err(_) => return false,
    };
    let mut steps = 0u32;
    let mut checked = Instant::now();
    while index.progress().state == SacdIndexState::Indexing {
        if interrupted() {
            let _ = index.save();
            return true;
        }
        if checked.elapsed() >= Duration::from_secs(2) {
            if crate::music_sources::require_local().is_err() || catalog.resolve_sacd_locator(&locator).is_err() {
                return false;
            }
            checked = Instant::now();
        }
        if playback_needs_disk() {
            thread::sleep(Duration::from_millis(50));
            continue;
        }
        if index.advance_unsaved(STEP_SECTORS).is_err() {
            return false;
        }
        steps += 1;
        if steps.is_multiple_of(STEPS_PER_SAVE) {
            let _ = index.save();
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use sonante_sqlite_catalog::SacdAreaSlot;
    use std::fs;

    const FIXTURE: &[u8] =
        include_bytes!("../../experiments/sacd-iso/tests/fixtures/dst-features-2ch-6ch.iso");

    fn idle() -> bool {
        let state = state();
        state.jobs.is_empty() && state.running.is_none()
    }

    fn wait_until_idle() {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !idle() {
            assert!(Instant::now() < deadline, "the background index did not finish");
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// The worker is one per process, so its behaviour is checked in one sequence.
    #[test]
    fn the_background_index_gives_way_and_ends_when_it_must() {
        let _serial = crate::sacd_media::SACD_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("library");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("disc.iso"), FIXTURE).unwrap();
        let database = temp.path().join("catalog.sqlite3");
        let locator = {
            let mut catalog = Catalog::open(&database).unwrap();
            let source = catalog.add_source(&root, "fixture").unwrap();
            catalog.sacd_albums_for_source(source.source_id).unwrap().into_iter()
                .find(|album| album.area_slot == SacdAreaSlot::Stereo).unwrap()
                .tracks[0].locator.encode().unwrap()
        };
        let indexed = |cache: &std::path::Path| {
            !crate::sacd_media::open_playback_reader(&database, cache, &locator, true)
                .unwrap().unwrap().is_provisional()
        };
        let queue = |cache: &std::path::Path| schedule(database.clone(), cache.to_owned(), locator.clone());

        // While the foreground holds it, nothing runs, and one image is queued once.
        let cache = temp.path().join("first");
        assert!(!indexed(&cache), "starts without the index");
        let held = hold();
        queue(&cache);
        queue(&cache);
        thread::sleep(Duration::from_millis(200));
        assert_eq!(state().jobs.len(), 1);
        assert!(!indexed(&cache));
        drop(held);
        wait_until_idle();
        assert!(indexed(&cache), "the next session starts exactly");

        // Playback reading the disk comes first.
        let cache = temp.path().join("second");
        let reading = ForegroundRead::begin();
        queue(&cache);
        thread::sleep(Duration::from_millis(300));
        assert!(!idle() && !indexed(&cache));
        drop(reading);
        wait_until_idle();
        assert!(indexed(&cache));

        // A source that went away takes its job with it.
        let cache = temp.path().join("third");
        let held = hold();
        queue(&cache);
        fs::rename(root.join("disc.iso"), temp.path().join("gone.iso")).unwrap();
        drop(held);
        wait_until_idle();
        fs::rename(temp.path().join("gone.iso"), root.join("disc.iso")).unwrap();
        assert!(fs::read_dir(cache.join("sacd-index-v1")).map_or(true, |mut files| files.next().is_none()));

        // Closing the application ends the work and takes no more.
        let reading = ForegroundRead::begin();
        queue(&temp.path().join("fourth"));
        stop();
        assert!(idle());
        queue(&temp.path().join("fifth"));
        assert!(idle());
        drop(reading);
    }
}
