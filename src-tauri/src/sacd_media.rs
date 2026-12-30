//! Explicit, opt-in SACD index worker and cached DSF reader factory.
//!
//! Nothing in application startup constructs this worker. Callers must first
//! receive an explicit request, and must own/join the returned worker.

use sonante_sqlite_catalog::{
    Catalog, SacdDsfReader, SacdIndexCancellation, SacdIndexManager, SacdIndexProgress,
    SacdIndexState, SacdTrackLocator, MAX_INDEX_STEP_SECTORS,
};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, OnceLock,
    },
    thread::{self, JoinHandle},
};

/// The reader of a track that can start now: exact when the saved index is complete,
/// otherwise provisional. `None` when the image has to be indexed before it plays.
/// `probe` checks that the image offers provisional positions; once per image is enough.
pub(crate) fn open_playback_reader(
    database_path: &Path,
    cache_directory: &Path,
    encoded_locator: &str,
    probe: bool,
) -> Result<Option<SacdDsfReader>, String> {
    let locator = SacdTrackLocator::parse(encoded_locator)?;
    let catalog = Catalog::open(database_path)?;
    let (track, file) = catalog.open_verified_sacd_image(&locator)?;
    let manager = SacdIndexManager::new(cache_directory)?;
    if let Some(indexed) = manager.open_complete(track.clone(), &file, SacdIndexCancellation::default())? {
        return indexed.into_dsf_reader(file).map(Some).map_err(|error| error.to_string());
    }
    // Any failure here leaves the path that indexes first, which reports its own errors.
    Ok(SacdDsfReader::open_provisional(track, file, SacdIndexCancellation::default(), probe, None)
        .unwrap_or(None))
}

static INDEX_WORKER_ACTIVE: OnceLock<AtomicBool> = OnceLock::new();
#[cfg(test)]
pub(crate) static SACD_TEST_LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SacdWorkerStatus {
    NotStarted,
    Indexing(SacdIndexProgress),
    Ready(SacdIndexProgress),
    Failed(String),
    Cancelled,
    Obsolete(String),
}

/// One bounded process-wide index worker. Dropping it requests cooperative
/// cancellation and joins the blocking worker before releasing its state.
pub(crate) struct SacdIndexWorker {
    cancellation: SacdIndexCancellation,
    status: Arc<Mutex<SacdWorkerStatus>>,
    join: Option<JoinHandle<()>>,
}

impl SacdIndexWorker {
    pub(crate) fn start(
        database_path: PathBuf,
        cache_directory: PathBuf,
        encoded_locator: String,
    ) -> Result<Self, String> {
        Self::start_with_cancellation(
            database_path,
            cache_directory,
            encoded_locator,
            SacdIndexCancellation::default(),
        )
    }

    pub(crate) fn start_with_cancellation(
        database_path: PathBuf,
        cache_directory: PathBuf,
        encoded_locator: String,
        cancellation: SacdIndexCancellation,
    ) -> Result<Self, String> {
        let active = INDEX_WORKER_ACTIVE.get_or_init(|| AtomicBool::new(false));
        active
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| "another SACD index worker is already active".to_owned())?;

        let worker_cancellation = cancellation.clone();
        let status = Arc::new(Mutex::new(SacdWorkerStatus::NotStarted));
        let worker_status = status.clone();
        let join = match thread::Builder::new()
            .name("sonante-sacd-index".into())
            .spawn(move || {
                let _lease = ActiveWorkerLease(active);
                set_status(&worker_status, SacdWorkerStatus::Indexing(empty_progress()));
                let result = run_index_worker(
                    &database_path,
                    &cache_directory,
                    &encoded_locator,
                    &worker_cancellation,
                    &worker_status,
                );
                if let Err(error) = result {
                    let status = if worker_cancellation.is_cancelled() {
                        SacdWorkerStatus::Cancelled
                    } else if error.to_ascii_lowercase().contains("changed")
                        || error.to_ascii_lowercase().contains("obsolete")
                        || error.to_ascii_lowercase().contains("stale")
                    {
                        SacdWorkerStatus::Obsolete(error)
                    } else {
                        SacdWorkerStatus::Failed(error)
                    };
                    set_status(&worker_status, status);
                }
            }) {
            Ok(join) => join,
            Err(error) => {
                active.store(false, Ordering::Release);
                return Err(format!("start SACD index worker: {error}"));
            }
        };

        Ok(Self {
            cancellation,
            status,
            join: Some(join),
        })
    }

    pub(crate) fn status(&self) -> SacdWorkerStatus {
        self.status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub(crate) fn cancel(&self) {
        self.cancellation.cancel();
    }

    /// Join only from a non-UI/non-audio worker. Cancellation is cooperative
    /// between bounded index steps, so the current step may finish first.
    pub(crate) fn join(&mut self) {
        if let Some(join) = self.join.take() {
            if join.join().is_err() {
                set_status(
                    &self.status,
                    SacdWorkerStatus::Failed("SACD index worker terminated unexpectedly".into()),
                );
            }
        }
    }
}

impl Drop for SacdIndexWorker {
    fn drop(&mut self) {
        self.cancel();
        self.join();
    }
}

struct ActiveWorkerLease(&'static AtomicBool);

impl Drop for ActiveWorkerLease {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

fn set_status(status: &Mutex<SacdWorkerStatus>, value: SacdWorkerStatus) {
    *status
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = value;
}

fn empty_progress() -> SacdIndexProgress {
    SacdIndexProgress {
        state: SacdIndexState::Indexing,
        sectors_indexed: 0,
        sectors_total: 0,
        serialized_index_bytes: 0,
        source_bytes_read: 0,
        elapsed_micros: 0,
        restored_from_cache: false,
        rejected_cache: false,
    }
}

fn run_index_worker(
    database_path: &Path,
    cache_directory: &Path,
    encoded_locator: &str,
    cancellation: &SacdIndexCancellation,
    status: &Mutex<SacdWorkerStatus>,
) -> Result<(), String> {
    if cancellation.is_cancelled() {
        set_status(status, SacdWorkerStatus::Cancelled);
        return Ok(());
    }
    let locator = SacdTrackLocator::parse(encoded_locator)?;
    let catalog = Catalog::open(database_path)?;
    let (track, file) = catalog.open_verified_sacd_image(&locator)?;
    let manager = SacdIndexManager::new(cache_directory)?;
    let mut job = manager.begin(track, &file, cancellation.clone())?;
    loop {
        let progress = job.progress();
        publish_progress(status, progress.clone());
        match progress.state {
            SacdIndexState::Ready => {
                let indexed = job.into_indexed_area().map_err(|progress| {
                    format!("SACD index changed before readiness: {:?}", progress.state)
                })?;
                drop(indexed);
                return Ok(());
            }
            SacdIndexState::Cancelled => {
                set_status(status, SacdWorkerStatus::Cancelled);
                return Ok(());
            }
            SacdIndexState::Obsolete => {
                set_status(
                    status,
                    SacdWorkerStatus::Obsolete("SACD image identity is obsolete".into()),
                );
                return Ok(());
            }
            SacdIndexState::Failed => return Err("SACD index job failed".into()),
            SacdIndexState::NotStarted | SacdIndexState::Indexing => {}
        }
        if cancellation.is_cancelled() {
            set_status(status, SacdWorkerStatus::Cancelled);
            return Ok(());
        }
        let progress = job.advance(MAX_INDEX_STEP_SECTORS)?;
        publish_progress(status, progress.clone());
        match progress.state {
            SacdIndexState::Ready => {
                let indexed = job.into_indexed_area().map_err(|progress| {
                    format!("SACD index changed before readiness: {:?}", progress.state)
                })?;
                drop(indexed);
                return Ok(());
            }
            SacdIndexState::Cancelled => {
                set_status(status, SacdWorkerStatus::Cancelled);
                return Ok(());
            }
            SacdIndexState::Obsolete => {
                set_status(
                    status,
                    SacdWorkerStatus::Obsolete("SACD image identity is obsolete".into()),
                );
                return Ok(());
            }
            SacdIndexState::Failed => return Err("SACD index job failed".into()),
            SacdIndexState::NotStarted | SacdIndexState::Indexing => {}
        }
    }
}

fn publish_progress(status: &Mutex<SacdWorkerStatus>, progress: SacdIndexProgress) {
    match progress.state {
        SacdIndexState::Ready => set_status(status, SacdWorkerStatus::Ready(progress)),
        SacdIndexState::Cancelled => set_status(status, SacdWorkerStatus::Cancelled),
        SacdIndexState::Obsolete => set_status(
            status,
            SacdWorkerStatus::Obsolete("SACD image identity is obsolete".into()),
        ),
        _ => set_status(status, SacdWorkerStatus::Indexing(progress)),
    }
}

/// Open a reader only when a complete persisted index is already available.
/// This function does not build an index and should itself run off the UI.
pub(crate) fn open_cached_dsf_reader(
    database_path: &Path,
    cache_directory: &Path,
    encoded_locator: &str,
    cancellation: SacdIndexCancellation,
) -> Result<SacdDsfReader, String> {
    let locator = SacdTrackLocator::parse(encoded_locator)?;
    let catalog = Catalog::open(database_path)?;
    let (track, file) = catalog.open_verified_sacd_image(&locator)?;
    let manager = SacdIndexManager::new(cache_directory)?;
    let job = manager.begin(track, &file, cancellation)?;
    if job.progress().state != SacdIndexState::Ready {
        return Err("SACD exact seek index is not ready".into());
    }
    let indexed = job
        .into_indexed_area()
        .map_err(|progress| format!("SACD exact seek index is {:?}", progress.state))?;
    indexed
        .into_dsf_reader(file)
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        sync::atomic::{AtomicU64, Ordering},
        time::{Duration, Instant},
    };

    static NEXT: AtomicU64 = AtomicU64::new(1);
    const FIXTURE: &[u8] =
        include_bytes!("../../experiments/sacd-iso/tests/fixtures/dst-features-2ch-6ch.iso");

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "sonante-sacd-worker-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn add_fixture(root: &Path, database: &Path) -> String {
        fs::create_dir_all(root).unwrap();
        fs::write(root.join("disc.iso"), FIXTURE).unwrap();
        let mut catalog = Catalog::open(database).unwrap();
        let source = catalog.add_source(root, "fixture").unwrap();
        catalog
            .sacd_albums_for_source(source.source_id)
            .unwrap()
            .into_iter()
            .find(|album| album.area_slot == sonante_sqlite_catalog::SacdAreaSlot::Stereo)
            .unwrap()
            .tracks[0]
            .locator
            .encode()
            .unwrap()
    }

    #[test]
    fn worker_builds_index_once_and_reader_factory_requires_cached_index() {
        let _serial = SACD_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let temp = TempDir::new();
        let root = temp.0.join("library");
        let database = temp.0.join("catalog.sqlite3");
        let cache = temp.0.join("app-data");
        let locator = add_fixture(&root, &database);
        let mut worker =
            SacdIndexWorker::start(database.clone(), cache.clone(), locator.clone()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            match worker.status() {
                SacdWorkerStatus::Ready(progress) => {
                    assert!(progress.sectors_total > 0);
                    assert_eq!(progress.state, SacdIndexState::Ready);
                    assert!(progress.serialized_index_bytes > 0);
                    break;
                }
                SacdWorkerStatus::Failed(error) | SacdWorkerStatus::Obsolete(error) => {
                    panic!("worker failed: {error}")
                }
                SacdWorkerStatus::Cancelled => panic!("worker was cancelled unexpectedly"),
                SacdWorkerStatus::NotStarted | SacdWorkerStatus::Indexing(_) => {
                    assert!(Instant::now() < deadline, "worker did not finish in time");
                    thread::sleep(std::time::Duration::from_millis(5));
                }
            }
        }
        worker.join();
        let mut reader = open_cached_dsf_reader(
            &database,
            &cache,
            &locator,
            SacdIndexCancellation::default(),
        )
        .unwrap();
        let mut header = [0u8; 28];
        assert_eq!(reader.read_at(0, &mut header).unwrap(), header.len());
        assert_eq!(&header[..4], b"DSD ");
    }

    #[test]
    fn pre_cancelled_worker_exits_without_creating_index_cache() {
        let _serial = SACD_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let temp = TempDir::new();
        let root = temp.0.join("library");
        let database = temp.0.join("catalog.sqlite3");
        let cache = temp.0.join("app-data");
        let locator = add_fixture(&root, &database);
        let cancellation = SacdIndexCancellation::default();
        cancellation.cancel();

        let mut worker = SacdIndexWorker::start_with_cancellation(
            database,
            cache.clone(),
            locator,
            cancellation,
        )
        .unwrap();
        worker.join();

        assert_eq!(worker.status(), SacdWorkerStatus::Cancelled);
        assert!(!cache.exists());
    }
}
