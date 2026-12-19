use serde::{Deserialize, Serialize};
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, TryLockError},
    time::{Duration, Instant},
};

use sonante_sqlite_catalog::{Catalog, IndexPhase};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::{
    config::AppConfig,
    recovery_fs::Dir,
    sqlite_library::{index_progress_dto, SqliteIndexProgressDto, SqliteLibraryState},
};

const FILE_NAME: &str = "sqlite-initial-index.json";
const MAX_BYTES: u64 = 256 * 1024;
const UNAVAILABLE: &str = "SQLITE_WIZARD_SOURCE_UNAVAILABLE";
const CHANGED: &str = "SQLITE_WIZARD_SOURCE_CHANGED";

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct PendingRoots {
    version: u8,
    roots: Vec<PendingRoot>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct PendingRoot {
    path: PathBuf,
    dev: u64,
    ino: u64,
    #[serde(default)]
    mount_identity: String,
    #[serde(default)]
    complete: bool,
}

impl PendingRoot {
    fn capture(path: &Path) -> Result<Self, String> {
        let canonical = fs::canonicalize(path).map_err(|_| UNAVAILABLE)?;
        let metadata = fs::metadata(&canonical).map_err(|_| UNAVAILABLE)?;
        if !metadata.is_dir() || canonical.to_str().is_none() {
            return Err(UNAVAILABLE.into());
        }
        let mount_identity = Catalog::capture_index_source_identity(&canonical)?;
        Ok(Self {
            path: canonical,
            dev: metadata.dev(),
            ino: metadata.ino(),
            mount_identity,
            complete: false,
        })
    }
    fn validate(&self) -> Result<(), String> {
        let current = Self::capture(&self.path)?;
        if current.path != self.path || current.mount_identity != self.mount_identity {
            return Err(CHANGED.into());
        }
        Ok(())
    }

    fn authorized(&self, config: &AppConfig) -> bool {
        !config.first_run
            && config.sources.unwrap_or_default().local
            && config
                .local_folders
                .iter()
                .any(|folder| Path::new(folder) == self.path)
    }

    fn index<G>(
        &self,
        library: &SqliteLibraryState,
        progress: impl FnMut(sonante_sqlite_catalog::IndexProgress),
        authorize: impl FnOnce(&Path) -> Result<G, String>,
    ) -> Result<(), String> {
        if library.has_indexed_initial_root(&self.path)? {
            authorize(&self.path)?;
            return Ok(());
        }
        self.validate()?;
        library.index_initial_root(&self.path, &self.mount_identity, progress, authorize)
    }

    fn source_name(&self) -> String {
        self.path
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or("Biblioteca Local")
            .to_owned()
    }
}

impl PendingRoots {
    fn run_pending(
        &mut self,
        directory: &Dir,
        mut index: impl FnMut(usize, &PendingRoot) -> Result<(), String>,
        mut publish: impl FnMut(usize, Result<(), String>) -> Result<(), String>,
    ) -> Result<(), String> {
        for position in 0..self.roots.len() {
            if self.roots[position].complete {
                continue;
            }
            let result = index(position, &self.roots[position]).and_then(|()| {
                self.roots[position].complete = true;
                let persisted = self.write(directory);
                if persisted.is_err() {
                    self.roots[position].complete = false;
                }
                persisted
            });
            publish(position, result)?;
        }
        Ok(())
    }

    pub(crate) fn capture(paths: &[PathBuf]) -> Result<Self, String> {
        if paths.is_empty() {
            return Err("SQLITE_WIZARD_SOURCE_REQUIRED".into());
        }
        let mut roots = Vec::<PendingRoot>::with_capacity(paths.len());
        for path in paths {
            let root = PendingRoot::capture(path)?;
            for existing in &roots {
                if root.path == existing.path
                    || (root.dev, root.ino) == (existing.dev, existing.ino)
                {
                    return Err("SQLITE_WIZARD_SOURCE_DUPLICATE".into());
                }
                if root.path.starts_with(&existing.path) || existing.path.starts_with(&root.path) {
                    return Err("SQLITE_WIZARD_SOURCE_OVERLAP".into());
                }
            }
            roots.push(root);
        }
        Ok(Self { version: 1, roots })
    }

    pub(crate) fn folders(&self) -> Vec<String> {
        self.roots
            .iter()
            .map(|root| root.path.to_string_lossy().into_owned())
            .collect()
    }

    pub(crate) fn read(directory: &Dir) -> Result<Option<Self>, String> {
        let Some(bytes) = directory.read(FILE_NAME, MAX_BYTES, &|| false)? else {
            return Ok(None);
        };
        let pending: Self =
            serde_json::from_slice(&bytes).map_err(|_| "SQLITE_WIZARD_PENDING_INVALID")?;
        if pending.version != 1 || pending.roots.iter().any(|root| !root.path.is_absolute()) {
            return Err("SQLITE_WIZARD_PENDING_INVALID".into());
        }
        Ok(Some(pending))
    }

    pub(crate) fn write_then_publish<T>(
        &self,
        directory: &Dir,
        publish: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        self.write(directory)?;
        publish()
    }

    fn write(&self, directory: &Dir) -> Result<(), String> {
        let bytes = serde_json::to_vec(self).map_err(|_| "SQLITE_WIZARD_PENDING_INVALID")?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err("SQLITE_WIZARD_PENDING_TOO_LARGE".into());
        }
        crate::persistence::atomic_write_private_synced_in(
            &directory.path.join(FILE_NAME),
            &directory.file,
            &bytes,
            FILE_NAME,
        )
        .map_err(|error| error.into_cause())
    }

    fn reauthorize(
        &mut self,
        directory: &Dir,
        position: usize,
        replacement: &PendingRoot,
        config: &AppConfig,
    ) -> Result<(), String> {
        let root = &mut self.roots[position];
        if root.path != replacement.path {
            return Err("SQLITE_WIZARD_SOURCE_SELECTION_DIFFERENT".into());
        }
        if root.complete || !root.authorized(config) {
            return Err("SQLITE_WIZARD_SOURCE_SELECTION_STALE".into());
        }
        *root = replacement.clone();
        self.write(directory)
    }

    pub(crate) fn retire(directory: &Dir, path: &Path) -> Result<(), String> {
        let Some(mut pending) = Self::read(directory)? else {
            return Ok(());
        };
        if let Some(root) = pending
            .roots
            .iter_mut()
            .find(|root| root.path == path && !root.complete)
        {
            root.complete = true;
            pending.write(directory)?;
        }
        Ok(())
    }

    pub(crate) fn exclude_legacy(
        directory: &Dir,
        mut roots: Vec<String>,
    ) -> Result<Vec<String>, String> {
        if let Some(pending) = Self::read(directory)? {
            roots.retain(|path| {
                !pending
                    .roots
                    .iter()
                    .any(|root| root.path == Path::new(path))
            });
        }
        Ok(roots)
    }

    pub(crate) fn admit_manual_add(
        directory: &Dir,
        path: &Path,
        config: &AppConfig,
    ) -> Result<(), String> {
        if let Some(pending) = Self::read(directory)? {
            let active = pending
                .roots
                .iter()
                .filter(|root| !root.complete && root.authorized(config));
            let canonical = fs::canonicalize(path).map_err(|_| UNAVAILABLE)?;
            for root in active {
                if canonical.starts_with(&root.path) || root.path.starts_with(&canonical) {
                    return Err("SQLITE_WIZARD_SOURCE_PENDING".into());
                }
            }
        }
        Ok(())
    }

    pub(crate) fn clear_unconfirmed(directory: &Dir) -> Result<(), String> {
        if directory.exists(FILE_NAME)? {
            Self {
                version: 1,
                roots: Vec::new(),
            }
            .write(directory)?;
        }
        Ok(())
    }
}

const STATUS_EVENT: &str = "sqlite-library-initial-index-status";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum InitialRootStatus {
    Pending,
    Indexing,
    Complete,
    Failed,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct InitialRootSnapshot {
    operation_id: String,
    source_name: String,
    status: InitialRootStatus,
    needs_selection: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    progress: Option<SqliteIndexProgressDto>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct InitialIndexSnapshot {
    sequence: u64,
    roots: Vec<InitialRootSnapshot>,
    retry_required: bool,
}

#[derive(Default)]
pub(crate) struct InitialIndexState {
    source_mutations: Mutex<()>,
    snapshot: Mutex<InitialIndexSnapshot>,
}

impl InitialIndexState {
    pub(crate) fn try_source_mutation(&self) -> Result<MutexGuard<'_, ()>, String> {
        self.source_mutations
            .try_lock()
            .map_err(|error| match error {
                TryLockError::WouldBlock => "SQLITE_WIZARD_INDEX_BUSY".into(),
                TryLockError::Poisoned(_) => "SQLITE_WIZARD_INDEX_UNAVAILABLE".into(),
            })
    }

    fn snapshot(&self) -> Result<InitialIndexSnapshot, String> {
        Ok(self
            .snapshot
            .lock()
            .map_err(|_| "SQLITE_WIZARD_STATUS_UNAVAILABLE")?
            .clone())
    }

    fn update(
        &self,
        app: &AppHandle,
        update: impl FnOnce(&mut InitialIndexSnapshot),
    ) -> Result<(), String> {
        let snapshot = {
            let mut snapshot = self
                .snapshot
                .lock()
                .map_err(|_| "SQLITE_WIZARD_STATUS_UNAVAILABLE")?;
            update(&mut snapshot);
            snapshot.sequence += 1;
            snapshot.clone()
        };
        let _ = app.emit(STATUS_EVENT, snapshot);
        Ok(())
    }
}

#[tauri::command]
pub(crate) fn sqlite_library_initial_index_status(
    state: State<'_, InitialIndexState>,
) -> Result<InitialIndexSnapshot, String> {
    state.snapshot()
}

#[tauri::command]
pub(crate) fn sqlite_library_retry_initial_index(app: AppHandle) {
    spawn(app);
}

#[tauri::command]
pub(crate) async fn sqlite_library_reauthorize_initial_index(
    app: AppHandle,
    operation_id: String,
    selected_folder_token: String,
) -> Result<(), String> {
    let worker_app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let app = worker_app;
        let state = app.state::<InitialIndexState>();
        let _mutation = state.try_source_mutation()?;
        let owner = app.state::<crate::profile_lease::State>().lease()?;
        owner.validate()?;
        let Some(mut pending) = PendingRoots::read(owner.root())? else {
            return Err("SQLITE_WIZARD_SOURCE_SELECTION_STALE".into());
        };
        let config = app
            .state::<crate::ConfigState>()
            .0
            .lock()
            .map_err(|_| "CONFIG_UNAVAILABLE")?
            .clone();
        let position = pending
            .roots
            .iter()
            .enumerate()
            .position(|(position, root)| {
                operation_id == root_operation_id(position)
                    && !root.complete
                    && root.authorized(&config)
            })
            .ok_or("SQLITE_WIZARD_SOURCE_SELECTION_STALE")?;
        let library = app.state::<SqliteLibraryState>();
        let tokens = [selected_folder_token];
        let replacement = library.initial_folder_selection(&tokens)?;
        let config_state = app.state::<crate::ConfigState>();
        library.with_initial_folder_selection(&tokens, &replacement, || {
            owner.validate()?;
            let current = config_state.0.lock().map_err(|_| "CONFIG_UNAVAILABLE")?;
            pending.reauthorize(owner.root(), position, &replacement.roots[0], &current)
        })
    })
    .await
    .map_err(|_| "SQLITE_WIZARD_INDEX_UNAVAILABLE")??;
    spawn(app);
    Ok(())
}

/// Log line for a root that did not finish indexing. Only the position and the safe
/// summary appear: never the folder path or name, nor the raw error text.
fn failure_log_line(position: usize, outcome: &Result<(), String>) -> Option<String> {
    let error = outcome.as_ref().err()?;
    Some(format!(
        "[SQLite] Initial Local indexing failed for root {}: {}",
        position + 1,
        crate::diagnostics::error_summary(error)
    ))
}

fn root_operation_id(position: usize) -> String {
    format!("initial-local-{}", position + 1)
}

pub(crate) fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<InitialIndexState>();
        let mutations = state
            .source_mutations
            .lock()
            .map_err(|_| "SQLITE_WIZARD_INDEX_UNAVAILABLE".to_owned());
        let result = match &mutations {
            Ok(_mutations) => run(&app),
            Err(error) => Err(error.clone()),
        };
        if let Err(error) = result {
            eprintln!(
                "[SQLite] Initial Local indexing was deferred: {}",
                crate::diagnostics::error_summary(&error)
            );
            let _ = state.update(&app, |snapshot| snapshot.retry_required = true);
        }
    });
}

fn run(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<InitialIndexState>();
    let owner = app.state::<crate::profile_lease::State>().lease()?;
    owner.validate()?;
    let config = app
        .state::<crate::ConfigState>()
        .0
        .lock()
        .map_err(|_| "CONFIG_UNAVAILABLE")?
        .clone();
    if config.first_run || !config.sources.unwrap_or_default().local {
        return Ok(());
    }
    let Some(mut pending) = PendingRoots::read(owner.root())? else {
        return Ok(());
    };
    let mut retired = false;
    for root in &mut pending.roots {
        if !root.complete && !root.authorized(&config) {
            root.complete = true;
            retired = true;
        }
    }
    if retired {
        pending.write(owner.root())?;
    }
    state.update(app, |snapshot| {
        let previous = std::mem::take(&mut snapshot.roots);
        snapshot.retry_required = false;
        snapshot.roots = pending
            .roots
            .iter()
            .enumerate()
            .map(|(position, root)| InitialRootSnapshot {
                operation_id: root_operation_id(position),
                source_name: root.source_name(),
                status: if root.complete {
                    InitialRootStatus::Complete
                } else {
                    InitialRootStatus::Pending
                },
                needs_selection: false,
                progress: previous
                    .get(position)
                    .filter(|old| root.complete && old.status == InitialRootStatus::Complete)
                    .and_then(|old| old.progress.clone()),
            })
            .collect();
    })?;
    let library = app.state::<SqliteLibraryState>();
    let transactions = app.state::<crate::ConfigTransactionState>();
    let config_state = app.state::<crate::ConfigState>();
    pending.run_pending(
        owner.root(),
        |position, root| {
            owner.validate()?;
            crate::recovery_fs::check(&|| transactions.shutdown_requested())?;
            state.update(app, |snapshot| {
                snapshot.roots[position].status = InitialRootStatus::Indexing;
                snapshot.roots[position].progress = None;
            })?;
            let operation_id = root_operation_id(position);
            let source_name = root.source_name();
            let mut last_update = None::<(IndexPhase, Instant)>;
            root.index(
                &library,
                |progress| {
                    let now = Instant::now();
                    if last_update.is_some_and(|(phase, at)| {
                        phase == progress.phase
                            && now.duration_since(at) < Duration::from_millis(120)
                    }) {
                        return;
                    }
                    last_update = Some((progress.phase, now));
                    let payload = index_progress_dto(&operation_id, "add", &source_name, progress);
                    let _ = app.emit("sqlite-library-index-progress", &payload);
                    let _ = state.update(app, |snapshot| {
                        snapshot.roots[position].progress = Some(payload)
                    });
                },
                |scanned_path| {
                    owner.validate()?;
                    crate::recovery_fs::check(&|| transactions.shutdown_requested())?;
                    let config = config_state.0.lock().map_err(|_| "CONFIG_UNAVAILABLE")?;
                    if scanned_path != root.path || !root.authorized(&config) {
                        return Err("SQLITE_WIZARD_SOURCE_NOT_AUTHORIZED".into());
                    }
                    Ok(config)
                },
            )
        },
        |position, outcome| {
            if let Some(line) = failure_log_line(position, &outcome) {
                eprintln!("{line}");
            }
            let status = if outcome.is_ok() {
                InitialRootStatus::Complete
            } else {
                InitialRootStatus::Failed
            };
            state.update(app, |snapshot| {
                snapshot.roots[position].status = status;
                snapshot.roots[position].needs_selection =
                    outcome.as_ref().err().is_some_and(|error| error == CHANGED);
            })
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn root_failure_log_is_safe_and_only_emitted_for_failures() {
        assert_eq!(failure_log_line(0, &Ok(())), None);
        let personal = "/home/maria/Música/Meus Álbuns Secretos";
        for error in [
            format!("LOCAL_SOURCE_UNAVAILABLE: {personal} cannot be opened (os error 2)"),
            format!("SQLITE_WIZARD_SOURCE_UNAVAILABLE {personal}"),
            format!("database error while indexing {personal}: Permission denied"),
            "SQLITE_WIZARD_SOURCE_CHANGED".to_owned(),
            "SQLITE_WIZARD_SOURCE_NOT_AUTHORIZED".to_owned(),
        ] {
            let line = failure_log_line(1, &Err(error.clone())).unwrap();
            assert!(line.starts_with("[SQLite] Initial Local indexing failed for root 2: error_hint="));
            for secret in ["/home", "maria", "Música", "Álbuns", "Secretos", personal] {
                assert!(!line.contains(secret), "{line}");
            }
        }
        let changed = failure_log_line(0, &Err(CHANGED.into())).unwrap();
        assert!(changed.contains("code=SQLITE_WIZARD_SOURCE_CHANGED"), "{changed}");
        let denied = failure_log_line(0, &Err("SQLITE_WIZARD_SOURCE_NOT_AUTHORIZED".into())).unwrap();
        assert!(denied.contains("code=SQLITE_WIZARD_SOURCE_NOT_AUTHORIZED"), "{denied}");
        let missing = failure_log_line(0, &Err(format!("LOCAL_SOURCE_UNAVAILABLE: {personal}"))).unwrap();
        assert!(missing.contains("error_hint=unavailable"), "{missing}");
    }

    #[test]
    fn pending_roots_require_access_and_reject_duplicates_and_overlap() {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path().join("source");
        let child = root.join("nested");
        fs::create_dir_all(&child).unwrap();

        assert!(PendingRoots::capture(&[]).is_err());
        assert!(PendingRoots::capture(&[root.clone(), root.clone()]).is_err());
        assert!(PendingRoots::capture(&[root.clone(), child]).is_err());
        assert!(PendingRoots::capture(&[fixture.path().join("missing")]).is_err());
        assert!(PendingRoots::capture(&[root]).is_ok());
    }

    #[test]
    fn pending_roots_survive_reopening_as_private_state() {
        use std::os::unix::fs::PermissionsExt;

        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path().join("source");
        fs::create_dir(&root).unwrap();
        let directory = crate::recovery_fs::Dir::open(fixture.path()).unwrap();
        let pending = PendingRoots::capture(&[root]).unwrap();
        pending.write(&directory).unwrap();
        let mode = fs::metadata(fixture.path().join(FILE_NAME))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(PendingRoots::read(&directory).unwrap(), Some(pending));
    }

    #[test]
    fn pending_write_precedes_config_and_a_failed_config_write_leaves_it_intact() {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path().join("source");
        fs::create_dir(&root).unwrap();
        let directory = Dir::open(fixture.path()).unwrap();
        let pending = PendingRoots::capture(&[root]).unwrap();

        let result = pending.write_then_publish(&directory, || {
            assert_eq!(
                PendingRoots::read(&directory).unwrap().as_ref(),
                Some(&pending)
            );
            Err::<(), _>("simulated preferences write failure".into())
        });
        assert_eq!(result.unwrap_err(), "simulated preferences write failure");

        PendingRoots::clear_unconfirmed(&directory).unwrap();
        fs::remove_file(fixture.path().join(FILE_NAME)).unwrap();
        fs::create_dir(fixture.path().join(FILE_NAME)).unwrap();
        assert!(pending
            .write_then_publish(&directory, || -> Result<(), String> {
                panic!("preferences must not be written if pending state cannot be staged")
            })
            .is_err());
    }

    #[test]
    fn pending_roots_run_sequentially_and_clear_durably_only_after_success() {
        let fixture = tempfile::tempdir().unwrap();
        let directory = Dir::open(fixture.path()).unwrap();
        let roots = ["first", "unavailable", "last"].map(|name| fixture.path().join(name));
        for root in &roots {
            fs::create_dir(root).unwrap();
        }
        let mut pending = PendingRoots::capture(&roots).unwrap();
        pending.write(&directory).unwrap();

        let mut scanned = Vec::new();
        let mut outcomes = Vec::new();
        pending
            .run_pending(
                &directory,
                |position, root| {
                    let persisted = PendingRoots::read(&directory).unwrap().unwrap();
                    assert!(!persisted.roots[position].complete);
                    assert_eq!(root.path, roots[position]);
                    scanned.push(position);
                    if position == 1 {
                        return Err("synthetic source unavailable".into());
                    }
                    Ok(())
                },
                |position, outcome| {
                    let completed =
                        PendingRoots::read(&directory).unwrap().unwrap().roots[position].complete;
                    assert_eq!(completed, outcome.is_ok());
                    outcomes.push((position, completed));
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(scanned, [0, 1, 2]);
        assert_eq!(outcomes, [(0, true), (1, false), (2, true)]);
    }

    #[test]
    fn startup_only_activates_roots_authorized_by_the_completed_local_config() {
        let fixture = tempfile::tempdir().unwrap();
        let pending = PendingRoots::capture(&[fixture.path().to_owned()]).unwrap();
        let mut config = crate::config::AppConfig::default();
        config.local_folders = pending.folders();
        config.first_run = true;
        assert!(!pending.roots[0].authorized(&config));
        config.first_run = false;
        config.sources = Some(crate::config::EnabledSources {
            local: true,
            ..Default::default()
        });
        assert!(pending.roots[0].authorized(&config));
        config.local_folders.clear();
        assert!(!pending.roots[0].authorized(&config));
    }

    #[test]
    fn retired_roots_stay_out_of_both_pending_indexing_and_legacy_migration() {
        let fixture = tempfile::tempdir().unwrap();
        let directory = Dir::open(fixture.path()).unwrap();
        let pending = PendingRoots::capture(&[fixture.path().to_owned()]).unwrap();
        pending.write(&directory).unwrap();

        PendingRoots::retire(&directory, fixture.path()).unwrap();
        let resumed = PendingRoots::read(&directory).unwrap().unwrap();
        assert!(resumed.roots[0].complete);
        assert!(PendingRoots::exclude_legacy(&directory, pending.folders())
            .unwrap()
            .is_empty());
    }

    #[test]
    fn replacement_during_scanning_is_rejected_before_sqlite_commit() {
        use sonante_sqlite_catalog::Catalog;

        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path().join("source");
        fs::create_dir(&root).unwrap();
        let pending = PendingRoot::capture(&root).unwrap();
        let mut catalog = Catalog::open(fixture.path().join("catalog.sqlite")).unwrap();

        let result = catalog.add_source_with_publication_guard(
            &root,
            "Source",
            |progress| {
                if progress.phase == IndexPhase::Persisting {
                    fs::rename(&root, fixture.path().join("original")).unwrap();
                    fs::create_dir(&root).unwrap();
                }
            },
            Some(&pending.mount_identity),
            |_| pending.validate(),
        );
        assert!(result.is_err());
        assert!(catalog.sources().unwrap().is_empty());
    }

    #[test]
    fn reauthorization_only_replaces_the_same_configured_root() {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path().join("source");
        let wrong = fixture.path().join("other");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&wrong).unwrap();
        let directory = Dir::open(fixture.path()).unwrap();
        let mut pending = PendingRoots::capture(&[root.clone()]).unwrap();
        pending.write(&directory).unwrap();
        let config = AppConfig {
            first_run: false,
            local_folders: pending.folders(),
            ..AppConfig::default()
        };

        let different = PendingRoot::capture(&wrong).unwrap();
        assert_eq!(
            pending
                .reauthorize(&directory, 0, &different, &config)
                .unwrap_err(),
            "SQLITE_WIZARD_SOURCE_SELECTION_DIFFERENT"
        );
        assert_eq!(
            PendingRoots::read(&directory).unwrap().as_ref(),
            Some(&pending)
        );

        fs::rename(&root, fixture.path().join("original")).unwrap();
        fs::create_dir(&root).unwrap();
        assert_eq!(pending.roots[0].validate().unwrap_err(), CHANGED);
        let replacement = PendingRoot::capture(&root).unwrap();
        pending
            .reauthorize(&directory, 0, &replacement, &config)
            .unwrap();
        let reopened = PendingRoots::read(&directory).unwrap().unwrap();
        assert_eq!(reopened.roots[0], replacement);
        assert!(reopened.roots[0].validate().is_ok());
    }

    #[test]
    fn reconciliation_recognizes_an_offline_commit_and_keeps_a_removed_root_retired() {
        let fixture = tempfile::tempdir().unwrap();
        let directory = Dir::open(fixture.path()).unwrap();
        let offline = fixture.path().join("offline");
        let removed = fixture.path().join("removed");
        fs::create_dir(&offline).unwrap();
        fs::create_dir(&removed).unwrap();
        let initial = PendingRoots::capture(&[offline.clone(), removed.clone()]).unwrap();
        initial.write(&directory).unwrap();
        let db = fixture.path().join("catalog.sqlite");
        let mut catalog = Catalog::open(&db).unwrap();
        catalog.add_source(&offline, "Offline").unwrap();
        let removed_id = catalog.add_source(&removed, "Removed").unwrap().source_id;
        fs::rename(&offline, fixture.path().join("detached")).unwrap();
        PendingRoots::retire(&directory, &removed).unwrap();
        catalog.remove_source(removed_id).unwrap();

        let mut restarted = PendingRoots::read(&directory).unwrap().unwrap();
        let library = SqliteLibraryState::open(&db).unwrap();
        restarted
            .run_pending(
                &directory,
                |position, root| {
                    assert_eq!(position, 0);
                    root.index(
                        &library,
                        |_| panic!("committed root must be recognized without scanning"),
                        |_| Ok(()),
                    )
                },
                |_, outcome| outcome,
            )
            .unwrap();

        let sources = catalog.sources().unwrap();
        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].canonical_path, offline);
        assert!(PendingRoots::read(&directory)
            .unwrap()
            .unwrap()
            .roots
            .iter()
            .all(|root| root.complete));
        assert!(PendingRoots::exclude_legacy(&directory, initial.folders())
            .unwrap()
            .is_empty());
    }

    #[test]
    fn source_mutations_are_fenced_while_the_worker_owns_the_catalog() {
        let state = InitialIndexState::default();
        let scan = state.source_mutations.lock().unwrap();
        assert_eq!(
            state.try_source_mutation().unwrap_err(),
            "SQLITE_WIZARD_INDEX_BUSY"
        );
        drop(scan);
        assert!(state.try_source_mutation().is_ok());
    }
}
