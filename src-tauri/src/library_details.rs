//! Fills bit depth and composers of a library that was indexed before the
//! catalog kept them. One quiet thread reads a few files at a time; it can be
//! paused, and what it already read is never read again.
use crate::sqlite_library::SqliteLibraryState;
use serde::Serialize;
use sonante_sqlite_catalog::{Catalog, PendingDetails};
use std::{
    path::Path,
    sync::{atomic::{AtomicBool, Ordering}, Condvar, Mutex},
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager};

const EVENT: &str = "sqlite-library-details";
const BATCH: usize = 16;
/// Between two batches, so that playback from the same disk comes first.
const REST: Duration = Duration::from_millis(150);
/// The library is indexing or the catalog is busy; nothing is lost by waiting.
const RETRY: Duration = Duration::from_secs(60);
const BUSY_ATTEMPTS: usize = 30;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase { #[default] Idle, Reading, Paused, Waiting }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Snapshot { phase: Phase, done: usize, total: usize }

#[derive(Default)]
struct Inner { snapshot: Snapshot, paused: bool, running: bool }

#[derive(Default)]
pub struct State { inner: Mutex<Inner>, changed: Condvar, waiting: AtomicBool }

impl State {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> { self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) }
    pub fn snapshot(&self) -> Snapshot { self.lock().snapshot }
    fn paused(&self) -> bool { self.lock().paused }
    fn set_paused(&self, paused: bool) -> Snapshot {
        let mut inner = self.lock();
        inner.paused = paused;
        if inner.running { inner.snapshot.phase = if paused { Phase::Paused } else { Phase::Reading }; }
        self.changed.notify_all();
        inner.snapshot
    }
    fn publish(&self, phase: Phase, done: usize, total: usize) -> Snapshot {
        let mut inner = self.lock();
        inner.snapshot = Snapshot { phase: if inner.paused && phase == Phase::Reading { Phase::Paused } else { phase }, done, total };
        inner.snapshot
    }
    /// One reader at a time.
    fn begin(&self) -> bool { !std::mem::replace(&mut self.lock().running, true) }
    fn end(&self) { self.lock().running = false; }
    fn wait_while_paused(&self) {
        let mut inner = self.lock();
        while inner.paused { inner = self.changed.wait(inner).unwrap_or_else(|poisoned| poisoned.into_inner()); }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Filled {
    changed: bool,
    /// Sources whose folder is not there. None of their files is tried until it is.
    away: Vec<i64>,
}

/// Reads everything that is pending once. Files that cannot be opened now are
/// left for the next time Sonante opens.
fn fill(database: &Path, state: &State, rest: Duration, retry: Duration, published: &dyn Fn(Snapshot)) -> Result<Filled, String> {
    let mut catalog = Catalog::open(database)?;
    let progress = catalog.details_progress()?;
    let mut pending: Vec<PendingDetails> = catalog.pending_details()?;
    let mut away = Vec::new();
    if pending.is_empty() { state.publish(Phase::Idle, progress.done, progress.total); return Ok(Filled::default()); }
    let (mut done, total, mut next, mut busy) = (progress.done, progress.total, 0, 0);
    published(state.publish(Phase::Reading, done, total));
    while next < pending.len() {
        if state.paused() { published(state.snapshot()); }
        state.wait_while_paused();
        let batch = &pending[next..(next + BATCH).min(pending.len())];
        let asked = std::cell::Cell::new(0);
        let read = catalog.read_pending_details(batch, &|| { let go = !state.paused(); if go { asked.set(asked.get() + 1); } go });
        match read {
            Ok(read) => {
                busy = 0; next += asked.get(); done += read.written;
                if !read.away.is_empty() {
                    let rest = pending.split_off(next);
                    pending.extend(rest.into_iter().filter(|item| !read.away.contains(&item.source_id)));
                    away.extend(read.away);
                }
                published(state.publish(Phase::Reading, done, total));
                std::thread::sleep(rest);
            }
            // Another writer, such as a scan, is using the catalog.
            Err(error) if busy < BUSY_ATTEMPTS => {
                if busy == 0 { eprintln!("[Library] Track details wait for the catalog: {error}"); }
                busy += 1;
                published(state.publish(Phase::Waiting, done, total));
                std::thread::sleep(retry);
            }
            Err(error) => { state.publish(Phase::Idle, done, total); return Err(error); }
        }
    }
    state.publish(Phase::Idle, done, total);
    Ok(Filled { changed: done > progress.done, away })
}

/// Waits for a folder that was not there, without ever asking for its mount.
fn come_back(database: &Path, away: &[i64], every: Duration) -> Result<(), String> {
    let catalog = Catalog::open(database)?;
    loop {
        std::thread::sleep(every);
        for source in away { if catalog.details_source_back(*source)? { return Ok(()); } }
    }
}

/// Does nothing when a reader is already working.
pub fn spawn(app: AppHandle) {
    if !app.state::<State>().begin() { return; }
    let worker = app.clone();
    let started = std::thread::Builder::new().name("library-details".into()).spawn(move || {
        let app = worker;
        let state = app.state::<State>();
        let library = app.state::<SqliteLibraryState>().inner().clone();
        loop {
            let result = fill(library.database_path(), &state, REST, RETRY, &|snapshot| { let _ = app.emit(EVENT, snapshot); });
            state.end();
            let away = match result {
                Ok(filled) => {
                    if filled.changed { library.forget_views(); }
                    let _ = app.emit(EVENT, state.snapshot());
                    filled.away
                }
                Err(error) => { eprintln!("[Library] Track details stopped: {error}"); return; }
            };
            // One waiter is enough, and it gives way to a reader that started meanwhile.
            if away.is_empty() || state.waiting.swap(true, Ordering::AcqRel) { return; }
            eprintln!("[Library] Track details wait for {} music folder(s) that are not there.", away.len());
            let back = come_back(library.database_path(), &away, RETRY);
            state.waiting.store(false, Ordering::Release);
            if back.is_err() || !state.begin() { return; }
        }
    });
    if let Err(error) = started { app.state::<State>().end(); eprintln!("[Library] Track details did not start: {error}"); }
}

#[tauri::command]
pub fn sqlite_library_details(state: tauri::State<'_, State>) -> Snapshot { state.snapshot() }

#[tauri::command]
pub fn sqlite_library_details_pause(app: AppHandle, state: tauri::State<'_, State>, paused: bool) -> Snapshot {
    let snapshot = state.set_paused(paused);
    if !paused { spawn(app.clone()); }
    let _ = app.emit(EVENT, snapshot);
    snapshot
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// A library indexed by 0.9.0: the tags are known, the details are not.
    fn library(directory: &Path, files: usize) -> std::path::PathBuf {
        let album = directory.join("music/album");
        std::fs::create_dir_all(&album).unwrap();
        for index in 0..files {
            std::fs::write(album.join(format!("{index:02}.wav")), crate::sqlite_library::synthetic_wav_for_tests(&format!("T{index}"))).unwrap();
        }
        let database = directory.join("catalog.sqlite3");
        Catalog::open(&database).unwrap().add_source(directory.join("music"), "Music").unwrap();
        rusqlite::Connection::open(&database).unwrap().execute_batch("DELETE FROM track_details").unwrap();
        database
    }

    #[test]
    fn it_can_be_paused_and_continued_without_reading_a_file_twice() {
        let directory = tempfile::tempdir().unwrap();
        let database = library(directory.path(), 40);
        let state = Arc::new(State::default());
        let (sender, receiver) = std::sync::mpsc::channel();
        assert!(state.begin() && !state.begin(), "one reader at a time");
        let worker = std::thread::spawn({
            let (state, database) = (state.clone(), database.clone());
            move || fill(&database, &state, Duration::from_millis(30), Duration::ZERO, &|snapshot| { let _ = sender.send(snapshot); })
        });
        let mut seen = receiver.recv().unwrap();
        while seen.done == 0 { seen = receiver.recv().unwrap(); }
        state.set_paused(true);
        while seen.phase != Phase::Paused { seen = receiver.recv().unwrap(); }
        std::thread::sleep(Duration::from_millis(80));
        let held = state.snapshot();
        assert!(held.done > 0 && held.done < 40 && held.phase == Phase::Paused, "{held:?}");
        assert_eq!(Catalog::open(&database).unwrap().details_progress().unwrap().done, held.done, "what was read is kept");
        state.set_paused(false);
        assert_eq!(worker.join().unwrap().unwrap(), Filled { changed: true, away: Vec::new() });
        assert_eq!(state.snapshot(), Snapshot { phase: Phase::Idle, done: 40, total: 40 });
        assert!(!fill(&database, &state, Duration::ZERO, Duration::ZERO, &|_| panic!("nothing is pending")).unwrap().changed);
    }

    #[test]
    fn a_missing_file_does_not_stop_the_others() {
        let directory = tempfile::tempdir().unwrap();
        let database = library(directory.path(), 3);
        std::fs::remove_file(directory.path().join("music/album/00.wav")).unwrap();
        let state = State::default();
        assert_eq!(fill(&database, &state, Duration::ZERO, Duration::ZERO, &|_| {}).unwrap(), Filled { changed: true, away: Vec::new() });
        assert_eq!(state.snapshot(), Snapshot { phase: Phase::Idle, done: 2, total: 3 });
    }

    #[test]
    fn a_network_folder_that_is_not_mounted_is_skipped_and_read_when_it_is() {
        let directory = tempfile::tempdir().unwrap();
        let database = library(directory.path(), 40);
        let music = directory.path().join("music").canonicalize().unwrap();
        let state = State::default();
        let sleeping = sonante_sqlite_catalog::mounts::SleepingFolder::new(&music, false);
        let turns = std::cell::Cell::new(0);
        let filled = fill(&database, &state, Duration::ZERO, Duration::ZERO, &|_| turns.set(turns.get() + 1)).unwrap();
        assert_eq!((filled.changed, filled.away.len()), (false, 1));
        assert!(turns.get() <= 2, "the other files of the folder are not tried");
        assert_eq!(state.snapshot(), Snapshot { phase: Phase::Idle, done: 0, total: 40 });
        let waiter = std::thread::spawn({ let database = database.clone(); move || come_back(&database, &filled.away, Duration::from_millis(10)) });
        std::thread::sleep(Duration::from_millis(60));
        assert!(!waiter.is_finished());
        drop(sleeping);
        waiter.join().unwrap().unwrap();
        assert!(fill(&database, &state, Duration::ZERO, Duration::ZERO, &|_| {}).unwrap().changed);
        assert_eq!(state.snapshot(), Snapshot { phase: Phase::Idle, done: 40, total: 40 });
    }
}
