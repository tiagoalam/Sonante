//! The back of the sleeve of local albums, kept in a file of its own beside the catalog.
//! It can be deleted at any time and is read again. Nothing here changes the catalog,
//! the identity of a file, favorites or dates, and older versions never open it.
use crate::sqlite_library::SqliteLibraryState;
use rusqlite::{params, Connection};
use serde::Serialize;
use sonante_sqlite_catalog::{mounts, Credits, Performer};
use std::{
    collections::{BTreeMap, HashMap},
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::{atomic::{AtomicBool, AtomicUsize, Ordering}, Arc},
    time::UNIX_EPOCH,
};

const FILE: &str = "record-credits.sqlite3";
/// Raised when the reading of the tags changes: everything is read again.
const READER: i64 = 1;
const BATCH: usize = 32;
const FAILED: &str = "CREDITS_UNAVAILABLE";

#[derive(Default)]
pub(crate) struct State(Arc<Progress>);
#[derive(Default)]
struct Progress {
    reading: AtomicBool,
    done: AtomicUsize,
    total: AtomicUsize,
    /// The album on screen, whose files go to the front of the reading.
    first: std::sync::Mutex<Option<String>>,
}

#[derive(Serialize, serde::Deserialize, Default, Clone, Debug, PartialEq, Eq)]
struct Stored {
    #[serde(default, skip_serializing_if = "Vec::is_empty")] labels: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] original_year: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")] conductors: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")] performers: Vec<(String, Option<String>)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")] producers: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")] lyricists: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")] arrangers: Vec<String>,
}
impl From<Credits> for Stored {
    fn from(c: Credits) -> Self {
        Self { labels: c.labels, original_year: c.original_year, conductors: c.conductors,
            performers: c.performers.into_iter().map(|Performer { name, role }| (name, role)).collect(),
            producers: c.producers, lyricists: c.lyricists, arrangers: c.arrangers }
    }
}

fn path(library: &SqliteLibraryState) -> PathBuf { library.database_path().with_file_name(FILE) }

fn create(path: &Path) -> rusqlite::Result<Connection> {
    let db = Connection::open(path)?;
    db.busy_timeout(std::time::Duration::from_secs(5))?;
    db.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE IF NOT EXISTS files(source INTEGER NOT NULL, path BLOB NOT NULL,
        size INTEGER NOT NULL, mtime_ns INTEGER NOT NULL, reader INTEGER NOT NULL, credits TEXT NOT NULL, PRIMARY KEY(source, path));")?;
    Ok(db)
}
/// A damaged copy is thrown away: it holds nothing that cannot be read again.
fn open(path: &Path) -> Result<Connection, String> {
    create(path).or_else(|_| {
        for suffix in ["", "-wal", "-shm"] {
            let mut name = path.as_os_str().to_owned();
            name.push(suffix);
            let _ = std::fs::remove_file(PathBuf::from(name));
        }
        create(path)
    }).map_err(|_| FAILED.to_string())
}

/// One file of the catalog, as the last scan saw it.
struct Member { source: i64, root: PathBuf, relative: PathBuf, size: i64, mtime_ns: i64 }

fn members(library: &SqliteLibraryState) -> Result<Vec<Member>, String> {
    let mut members = Vec::new();
    for (source, tracks) in library.sources_with_tracks()? {
        members.extend(tracks.into_iter().map(|track| Member { source: source.id, root: source.canonical_path.clone(),
            relative: track.relative_path, size: track.size, mtime_ns: track.mtime_ns }));
    }
    Ok(members)
}

/// Reads what is new or changed. A folder that is not mounted is left for another time:
/// asking about it would ask for the mount.
fn read(library: &SqliteLibraryState, progress: &Progress) -> Result<(), String> {
    let members = members(library)?;
    let mut db = open(&path(library))?;
    let mut known: HashMap<(i64, Vec<u8>), (i64, i64, i64)> = {
        let mut statement = db.prepare("SELECT source, path, size, mtime_ns, reader FROM files").map_err(|_| FAILED)?;
        let rows = statement.query_map([], |row| Ok(((row.get(0)?, row.get(1)?), (row.get(2)?, row.get(3)?, row.get(4)?)))).map_err(|_| FAILED)?;
        rows.collect::<rusqlite::Result<_>>().map_err(|_| FAILED)?
    };
    let mut pending: Vec<&Member> = members.iter()
        .filter(|m| known.remove(&(m.source, m.relative.as_os_str().as_bytes().to_vec())) != Some((m.size, m.mtime_ns, READER)))
        .collect();
    // What is left in `known` is no longer in the catalog.
    let write = db.transaction().map_err(|_| FAILED)?;
    for (source, relative) in known.into_keys() {
        write.execute("DELETE FROM files WHERE source=?1 AND path=?2", params![source, relative]).map_err(|_| FAILED)?;
    }
    write.commit().map_err(|_| FAILED)?;
    progress.done.store(0, Ordering::Release);
    progress.total.store(pending.len(), Ordering::Release);
    let mut next = 0;
    while next < pending.len() {
        if let Some(album) = progress.first.lock().ok().and_then(|mut first| first.take()) {
            bring_forward(library, &album, &mut pending[next..])?;
        }
        let batch = &pending[next..pending.len().min(next + BATCH)];
        next += batch.len();
        let mut found = Vec::new();
        let mut here: HashMap<&Path, bool> = HashMap::new();
        for member in batch {
            let mounted = *here.entry(&member.root).or_insert_with(|| mounts::missing(std::slice::from_ref(&member.root)).is_empty());
            if mounted {
                if let Some(credits) = read_member(member) { found.push((member, credits)); }
            }
            progress.done.fetch_add(1, Ordering::AcqRel);
        }
        let write = db.transaction().map_err(|_| FAILED)?;
        for (member, credits) in found {
            let text = serde_json::to_string(&credits).map_err(|_| FAILED)?;
            write.execute("INSERT OR REPLACE INTO files(source, path, size, mtime_ns, reader, credits) VALUES(?1,?2,?3,?4,?5,?6)",
                params![member.source, member.relative.as_os_str().as_bytes(), member.size, member.mtime_ns, READER, text]).map_err(|_| FAILED)?;
        }
        write.commit().map_err(|_| FAILED)?;
    }
    Ok(())
}
/// Puts the files of one album before the others.
fn bring_forward(library: &SqliteLibraryState, album: &str, pending: &mut [&Member]) -> Result<(), String> {
    let files = pending.iter().enumerate().map(|(index, m)| (m.source, m.relative.clone(), index)).collect();
    let wanted: std::collections::HashSet<(i64, PathBuf)> = library.albums_of_files(files)?.into_iter()
        .filter(|(id, _)| id == album)
        .map(|(_, index): (String, usize)| (pending[index].source, pending[index].relative.clone()))
        .collect();
    pending.sort_by_key(|m| !wanted.contains(&(m.source, m.relative.clone())));
    Ok(())
}
/// `None` leaves the file for a later run: gone, changed since the scan, or unreadable.
fn read_member(member: &Member) -> Option<Stored> {
    let extension = member.relative.extension()?.to_str()?;
    let file = std::fs::File::open(member.root.join(&member.relative)).ok()?;
    let meta = file.metadata().ok()?;
    let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_nanos();
    if !meta.is_file() || meta.len() as i64 != member.size || modified as i64 != member.mtime_ns { return None; }
    sonante_sqlite_catalog::read_credits(extension, file).map(Stored::from)
}

/// The union of what the files of one album say. A year only counts when they agree.
fn merge<'a>(files: impl Iterator<Item = &'a Stored>) -> Stored {
    let mut all = Stored::default();
    let mut years = Vec::new();
    fn add<T: Clone + PartialEq>(into: &mut Vec<T>, from: &[T]) {
        for value in from { if into.len() < 128 && !into.contains(value) { into.push(value.clone()); } }
    }
    for file in files {
        add(&mut all.labels, &file.labels);
        add(&mut all.conductors, &file.conductors);
        add(&mut all.performers, &file.performers);
        add(&mut all.producers, &file.producers);
        add(&mut all.lyricists, &file.lyricists);
        add(&mut all.arrangers, &file.arrangers);
        years.extend(file.original_year);
    }
    years.dedup();
    all.original_year = (years.len() == 1).then(|| years[0]);
    all
}

#[derive(Serialize)]
pub(crate) struct View {
    reading: bool,
    done: usize,
    total: usize,
    /// Only the albums with something to show, by their identifier.
    albums: BTreeMap<String, Stored>,
}

fn view(library: &SqliteLibraryState, progress: &Progress) -> Result<View, String> {
    let database = path(library);
    let mut files: HashMap<String, Vec<Stored>> = HashMap::new();
    if database.exists() {
        let db = open(&database)?;
        let mut statement = db.prepare("SELECT source, path, credits FROM files").map_err(|_| FAILED)?;
        let rows = statement.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Vec<u8>>(1)?, row.get::<_, String>(2)?))).map_err(|_| FAILED)?;
        let mut stored = Vec::new();
        for row in rows {
            let (source, relative, text) = row.map_err(|_| FAILED)?;
            let Ok(credits) = serde_json::from_str::<Stored>(&text) else { continue };
            if credits != Stored::default() {
                stored.push((source, PathBuf::from(std::ffi::OsStr::from_bytes(&relative)), credits));
            }
        }
        for (album, credits) in library.albums_of_files(stored)? { files.entry(album).or_default().push(credits); }
    }
    Ok(View {
        reading: progress.reading.load(Ordering::Acquire),
        done: progress.done.load(Ordering::Acquire),
        total: progress.total.load(Ordering::Acquire),
        albums: files.into_iter().map(|(album, files)| (album, merge(files.iter()))).filter(|(_, all)| *all != Stored::default()).collect(),
    })
}

/// Starts the reading when none is going on. Called when something asks for credits,
/// never at the opening of the application.
fn start(library: SqliteLibraryState, progress: Arc<Progress>) {
    if progress.reading.swap(true, Ordering::AcqRel) { return; }
    let worker = progress.clone();
    let spawned = std::thread::Builder::new().name("sonante-record-credits".into()).spawn(move || {
        // Behind the player and the interface.
        unsafe { libc::nice(10) };
        let _ = read(&library, &worker);
        worker.reading.store(false, Ordering::Release);
    });
    if spawned.is_err() { progress.reading.store(false, Ordering::Release); }
}

#[tauri::command]
pub(crate) async fn record_credits(state: tauri::State<'_, State>, library: tauri::State<'_, SqliteLibraryState>, refresh: bool, album: Option<String>) -> Result<View, String> {
    if !crate::music_sources::local() { return Err(FAILED.into()); }
    let (progress, library) = (state.0.clone(), library.inner().clone());
    if let (Some(album), Ok(mut first)) = (album, progress.first.lock()) { *first = Some(album); }
    if refresh { start(library.clone(), progress.clone()); }
    tauri::async_runtime::spawn_blocking(move || view(&library, &progress)).await.map_err(|_| FAILED)?
}

#[cfg(test)]
mod tests;
