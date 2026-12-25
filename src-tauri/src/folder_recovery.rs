//! What keeps a configured music folder from being used, and the two answers the person can
//! give: use what is there now, or remove the folder. See docs/PASTA-RECRIADA-0.9.2.md.
//! Nothing here creates, changes or deletes a music file.

use crate::{AudioEngine, MediaLocator, TrackMetadata};
use serde::Serialize;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

pub(crate) const REFUSED: &str = "FOLDER_ACTION_REFUSED";

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Cause { NotMounted, Missing, Unreadable, Changed }

/// Why "use the current folder" is not offered for a folder that was replaced.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Refusal { Empty, NoKnownFiles }

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FolderProblem {
    pub folder: String,
    pub cause: Cause,
    pub refusal: Option<Refusal>,
    pub can_use_current: bool,
}

/// The files the catalog knows below a folder, relative to it.
pub(crate) type Known<'a> = &'a dyn Fn(&Path) -> Vec<PathBuf>;
pub(crate) type Mounted<'a> = &'a dyn Fn(&Path) -> bool;

/// False for a network folder that is not mounted: its empty mount point looks like a new folder.
pub(crate) fn mounted(path: &Path) -> bool {
    let paths = [path.to_path_buf()];
    sonante_sqlite_catalog::mounts::missing(&paths).is_empty() && sonante_sqlite_catalog::mounts::admit(path)
}

/// The ID the engine library holds for this path.
pub(crate) fn registered_id(library: &Path, root: &Path) -> Result<Option<String>, String> {
    let (current, _) = crate::local_media::mirror::identity_sources(library)?;
    Ok(current.into_iter().find(|(_, path)| path.as_deref() == Some(root)).map(|(id, _)| id))
}

fn inspect(library: &Path, folder: &str, known: Known, mounted: Mounted) -> Option<FolderProblem> {
    let problem = |cause, refusal: Option<Refusal>| Some(FolderProblem {
        folder: folder.to_string(), cause, refusal, can_use_current: cause == Cause::Changed && refusal.is_none(),
    });
    let configured = PathBuf::from(folder);
    if !mounted(&configured) { return problem(Cause::NotMounted, None); }
    // Bounded by the same deadline as the opening: a server that does not answer is not waited for.
    let root = match crate::local_media::mirror::canonical_configured_roots(std::slice::from_ref(&configured)) {
        Ok(roots) => roots.into_iter().next()?,
        Err(error) if error.contains(crate::engine_source_retry::ROOT_TIMEOUT_MARK) => return problem(Cause::Unreadable, None),
        Err(_) => return match std::fs::metadata(&configured) {
            Ok(meta) if meta.is_dir() => problem(Cause::Unreadable, None),
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => problem(Cause::Unreadable, None),
            _ => problem(Cause::Missing, None),
        },
    };
    let Ok(mut entries) = std::fs::read_dir(&root) else { return problem(Cause::Unreadable, None) };
    let empty = entries.next().is_none();
    // An unreadable ledger is not something these two actions can repair.
    let id = registered_id(library, &root).ok().flatten()?;
    if crate::source_identity::matches_registered(library, &id, &root).unwrap_or(true) { return None; }
    let refusal = if empty {
        Some(Refusal::Empty)
    } else if !known(&root).iter().any(|relative| std::fs::metadata(root.join(relative)).is_ok_and(|meta| meta.is_file())) {
        Some(Refusal::NoKnownFiles)
    } else {
        None
    };
    problem(Cause::Changed, refusal)
}

pub(crate) fn diagnose(library: &Path, folders: &[String], known: Known, mounted: Mounted) -> Vec<FolderProblem> {
    folders.iter().filter_map(|folder| inspect(library, folder, known, mounted)).collect()
}

/// From the end of one check to the start of the next, while the phone keeps asking.
const RECHECK_AFTER: Duration = Duration::from_secs(30);

#[derive(Default)]
struct Watched {
    found: Vec<FolderProblem>,
    finished: Option<Instant>,
    running: bool,
    /// Grows with each action; a check that started before one is discarded.
    actions: u64,
}

/// The last thing known about the folders. A check can take long on a network folder, so it
/// runs apart, one at a time, and whoever asks is answered at once.
pub(crate) struct Watch {
    watched: Mutex<Watched>,
    now: Box<dyn Fn() -> Instant + Send + Sync>,
}

impl Watch {
    pub(crate) fn with_clock(now: impl Fn() -> Instant + Send + Sync + 'static) -> Self {
        Self { watched: Mutex::default(), now: Box::new(now) }
    }

    fn watched(&self) -> MutexGuard<'_, Watched> {
        self.watched.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn read(self: &Arc<Self>, check: impl FnOnce() -> Vec<FolderProblem> + Send + 'static) -> Vec<FolderProblem> {
        let mut watched = self.watched();
        let due = watched.finished.is_none_or(|at| (self.now)().saturating_duration_since(at) >= RECHECK_AFTER);
        if due && !watched.running {
            let (watch, actions) = (self.clone(), watched.actions);
            watched.running = std::thread::Builder::new().name("sonante-folder-check".into()).spawn(move || {
                let found = check();
                let mut watched = watch.watched();
                watched.running = false;
                if watched.actions == actions {
                    watched.found = found;
                    watched.finished = Some((watch.now)());
                }
            }).is_ok();
        }
        watched.found.clone()
    }

    /// A folder action ended: what was known is from before it.
    pub(crate) fn acted(&self) {
        let mut watched = self.watched();
        watched.actions += 1;
        watched.found.clear();
        watched.finished = None;
    }

    #[cfg(test)]
    fn busy(&self) -> bool { self.watched().running }
}

pub(crate) static WATCH: LazyLock<Arc<Watch>> = LazyLock::new(|| Arc::new(Watch::with_clock(Instant::now)));

/// Looks again at the moment of the request: nothing is taken from what the screen showed.
pub(crate) fn use_current(library: &Path, folder: &str, known: Known, mounted: Mounted) -> Result<(), String> {
    let problem = inspect(library, folder, known, mounted).ok_or_else(|| format!("{REFUSED}:no_problem"))?;
    if !problem.can_use_current { return Err(format!("{REFUSED}:not_eligible")); }
    let root = std::fs::canonicalize(folder).map_err(|_| format!("{REFUSED}:not_eligible"))?;
    let id = registered_id(library, &root)?.ok_or_else(|| format!("{REFUSED}:no_problem"))?;
    crate::source_identity::adopt_current_origin(library, &id, &root)
}

/// The path the library recorded for a configured folder that may no longer resolve.
pub(crate) fn recorded_root(library: &Path, folder: &str, remaining: &[String], mounted: Mounted) -> Result<PathBuf, String> {
    let resolve = |folder: &str| {
        let path = PathBuf::from(folder);
        if mounted(&path) { std::fs::canonicalize(&path).unwrap_or(path) } else { path }
    };
    let root = resolve(folder);
    let (current, _) = crate::local_media::mirror::identity_sources(library)?;
    let recorded = current.into_values().flatten().collect::<Vec<_>>();
    if recorded.contains(&root) { return Ok(root); }
    // Configured through a link that no longer resolves: the one record nothing else claims.
    let kept = remaining.iter().map(|folder| resolve(folder)).collect::<Vec<_>>();
    let mut unclaimed = recorded.into_iter().filter(|path| !kept.contains(path));
    Ok(match (unclaimed.next(), unclaimed.next()) { (Some(only), None) => only, _ => root })
}

/// Which saved queue entries came from a folder that is being removed.
pub(crate) struct RemovedFolder {
    pub root: PathBuf,
    pub catalog_source: Option<i64>,
    pub engine_id: Option<String>,
    /// The folders that stay, so that one inside the removed folder keeps its tracks.
    pub remaining: Vec<PathBuf>,
}

impl RemovedFolder {
    pub(crate) fn owns(&self, track: &TrackMetadata) -> bool {
        let uri = match &track.media_locator {
            Some(MediaLocator::Local { uri }) => uri.as_str(),
            None => track.uri.as_str(),
            Some(_) => return false,
        };
        if uri.starts_with("sqlite-") {
            return self.catalog_source.is_some()
                && AudioEngine::sqlite_source_id_from_track(track).ok().flatten() == self.catalog_source;
        }
        if uri.contains("://") && !uri.starts_with("file://") { return false; }
        let path = Path::new(uri.strip_prefix("file://").unwrap_or(uri));
        if path.is_absolute() {
            return path.starts_with(&self.root)
                && !self.remaining.iter().any(|kept| kept.starts_with(&self.root) && path.starts_with(kept));
        }
        matches!((path.components().next(), &self.engine_id), (Some(Component::Normal(first)), Some(id)) if first == id.as_str())
    }
}

#[cfg(test)]
#[path = "folder_recovery_tests.rs"]
mod tests;
