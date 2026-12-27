use super::*;
use rusqlite::OptionalExtension;

pub(super) fn stored_origin(connection: &Connection, id: i64) -> Result<Option<String>> {
    connection
        .query_row(
            "SELECT identity FROM trash_origins WHERE source_id=?",
            [id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| error.to_string())
}

#[derive(Debug, PartialEq, Eq)]
pub struct TrashFile {
    pub path: PathBuf,
    pub album_id: Option<AlbumId>,
    pub eligible: bool,
    pub recovered: bool,
}

#[derive(Debug)]
pub struct TrashSource {
    pub source_id: i64,
    pub generation: i64,
    /// Whether this is known to be the same storage that was indexed. It decides
    /// what the confirmation says, never whether an entry may leave the catalog.
    pub origin_status: &'static str,
    /// Why nothing may be removed right now.
    pub blocked: Option<&'static str>,
    pub files: Vec<TrashFile>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct TrashResult {
    pub eligible: usize,
    pub removed: usize,
    pub recovered: usize,
    pub blocked: usize,
    pub reason: Option<&'static str>,
}

/// Historic schema-13 rows contain just the session component. They
/// can be upgraded only while that exact session is still observable.
pub(super) fn matches_origin(recorded: &str, observed: &str) -> bool {
    let (recorded_session, recorded_durable) = recorded
        .split_once('|')
        .map_or((recorded, None), |(session, durable)| {
            (session, Some(durable))
        });
    let (observed_session, observed_durable) = observed
        .split_once('|')
        .map_or((observed, None), |(session, durable)| {
            (session, Some(durable))
        });
    match recorded_durable {
        Some(durable) => observed_durable == Some(durable),
        None => observed_session == recorded_session,
    }
}

fn observe_origin(root: &Path, expected: Option<&str>) -> (&'static str, Option<String>) {
    match (scanner::trash_origin(root), expected) {
        (Err(error), _) if error == "network_origin_unverified" => {
            ("network_origin_unverified", None)
        }
        (Err(_), _) => ("unavailable_or_unconfirmed", None),
        (Ok(_), None) => ("unconfirmed", None),
        (Ok(current), Some(expected)) if matches_origin(expected, &current) => {
            ("confirmed", Some(current))
        }
        (Ok(_), Some(_)) => ("changed", None),
    }
}

/// A folder that does not answer must not hold the catalog, nor the person.
const READ_LIMIT: std::time::Duration = std::time::Duration::from_secs(10);

/// Runs a read-only filesystem check apart; `None` when it does not end in time.
pub(super) fn bounded<T: Send + 'static>(
    limit: std::time::Duration,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("sonante-folder-read".into())
        .spawn(move || {
            let _ = send.send(work());
        })
        .ok()?;
    receive.recv_timeout(limit).ok()
}

struct Looked {
    origin: &'static str,
    /// For each file asked about: whether it is absent now.
    absent: std::result::Result<BTreeMap<PathBuf, bool>, &'static str>,
}

/// The folder has to be there, hold something, and still hold at least one of
/// the files known to it: an empty mount point or another disk at the same path
/// must not look like a library whose files were deleted.
fn look(
    root: &Path,
    targets: &BTreeSet<PathBuf>,
    known: &BTreeSet<PathBuf>,
) -> std::result::Result<BTreeMap<PathBuf, bool>, &'static str> {
    if !mounts::missing(&[root.to_path_buf()]).is_empty() || !mounts::admit(root) {
        return Err("folder_missing");
    }
    match std::fs::canonicalize(root) {
        Ok(canonical) if canonical == root && canonical.is_dir() => {}
        Ok(_) => return Err("folder_missing"),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Err("folder_missing"),
        Err(_) => return Err("read_error"),
    }
    match std::fs::read_dir(root).map_err(|_| "read_error")?.next() {
        None => return Err("folder_empty"),
        Some(Err(_)) => return Err("read_error"),
        Some(Ok(_)) => {}
    }
    let mut absent = BTreeMap::new();
    for path in targets {
        absent.insert(
            path.clone(),
            scanner::trash_file_absent(root, path).map_err(|_| "read_error")?,
        );
    }
    if absent.values().any(|gone| !gone) {
        return Ok(absent);
    }
    for path in known.difference(targets) {
        if !scanner::trash_file_absent(root, path).map_err(|_| "read_error")? {
            return Ok(absent);
        }
    }
    Err("no_known_file")
}

pub(super) fn known_paths(connection: &Connection, id: i64) -> Result<BTreeSet<PathBuf>> {
    let mut known: BTreeSet<PathBuf> = existing_tracks(connection, id)?.into_keys().collect();
    known.extend(existing_cue_sheets(connection, id)?.into_keys());
    known.extend(sacd::indexed_paths(connection, id)?);
    Ok(known)
}

fn inspect(connection: &Connection, source: &Source) -> Result<(Looked, Option<String>)> {
    let targets = unavailable_files(connection, source.id)?;
    let known = known_paths(connection, source.id)?;
    let expected = stored_origin(connection, source.id)?;
    let pending = validate_tag_edit_pending(connection, source.id, false).is_err();
    let root = source.canonical_path.clone();
    let looked = bounded(READ_LIMIT, move || {
        let (origin, session) = observe_origin(&root, expected.as_deref());
        let absent = if pending {
            Err("tag_edit_pending")
        } else {
            look(&root, &targets, &known)
        };
        // The storage must not change while its files are being looked at.
        let absent = if observe_origin(&root, expected.as_deref()).1 != session {
            Err("read_error")
        } else {
            absent
        };
        (Looked { origin, absent }, session)
    });
    Ok(looked.unwrap_or_else(|| {
        (
            Looked { origin: "unavailable_or_unconfirmed", absent: Err("timeout") },
            None,
        )
    }))
}

fn eligible_paths(
    connection: &Connection,
    id: i64,
    observations: &BTreeMap<PathBuf, bool>,
) -> Result<BTreeSet<PathBuf>> {
    let mut eligible: BTreeSet<_> = observations
        .iter()
        .filter(|(_, absent)| **absent)
        .map(|(path, _)| path.clone())
        .collect();
    // Keep an audio row if deleting it would alter a sheet that survives
    // this purge. Deleting the sheet itself cascades its virtual segments.
    let mut statement = connection
        .prepare("SELECT cue_path,audio_path FROM cue_tracks WHERE source_id=?")
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map([id], |row| {
            Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, Vec<u8>>(1)?))
        })
        .map_err(|error| error.to_string())?;
    let format = path_codec::native_format()?;
    for row in rows {
        let (sheet, audio) = row.map_err(|error| error.to_string())?;
        if !eligible.contains(&path_codec::decode_relative(format, &sheet)?) {
            eligible.remove(&path_codec::decode_relative(format, &audio)?);
        }
    }
    Ok(eligible)
}

impl Catalog {
    pub fn trash_source(&self, source_id: i64) -> Result<TrashSource> {
        let connection = &self.db.connection;
        let source = source_row(connection, source_id)?;
        let view = self.source_library_view(source_id)?;
        let unavailable = unavailable_files(connection, source_id)?;
        let (origin_status, blocked, observations) = if unavailable.is_empty() {
            ("unconfirmed", None, BTreeMap::new())
        } else {
            let (looked, _) = inspect(connection, &source)?;
            match looked.absent {
                Ok(absent) => (looked.origin, None, absent),
                Err(reason) => (looked.origin, Some(reason), BTreeMap::new()),
            }
        };
        let eligible = eligible_paths(connection, source_id, &observations)?;
        let files = unavailable
            .into_iter()
            .map(|path| TrashFile {
                album_id: view.album_for_track(&path).map(|album| album.id.clone()),
                eligible: eligible.contains(&path),
                recovered: observations.get(&path) == Some(&false),
                path,
            })
            .collect();
        validate_observed_generation(connection, source_id, source.generation)?;
        Ok(TrashSource {
            source_id,
            generation: source.generation,
            origin_status,
            blocked,
            files,
        })
    }

    pub fn purge_trash_source(&mut self, source_id: i64) -> Result<TrashResult> {
        self.purge_trash_paths(source_id, None)
    }

    /// Takes unavailable entries out of the catalog, all of them or `only` these.
    /// No file is opened for writing, moved or removed.
    pub fn purge_trash_paths(
        &mut self,
        source_id: i64,
        only: Option<&BTreeSet<PathBuf>>,
    ) -> Result<TrashResult> {
        let tx = Tx::begin(&mut self.db)?;
        let source = source_row(&tx.transaction, source_id)?;
        let unavailable = unavailable_files(&tx.transaction, source_id)?;
        let total = unavailable
            .iter()
            .filter(|path| only.is_none_or(|only| only.contains(*path)))
            .count();
        let refused = |reason| TrashResult {
            blocked: total,
            reason: Some(reason),
            ..TrashResult::default()
        };
        if total == 0 {
            return Ok(TrashResult::default());
        }
        let (looked, session) = inspect(&tx.transaction, &source)?;
        let mut observations = match looked.absent {
            Ok(absent) => absent,
            Err(reason) => return Ok(refused(reason)),
        };
        observations.retain(|path, _| only.is_none_or(|only| only.contains(path)));
        let eligible = eligible_paths(&tx.transaction, source_id, &observations)?;
        let recovered = observations.values().filter(|absent| !**absent).count();
        let known = known_paths(&tx.transaction, source_id)?;
        for path in &eligible {
            let encoded = path_codec::encode_relative(path)?;
            for sql in [
                "DELETE FROM cue_sheets WHERE source_id=? AND relative_path=?",
                "DELETE FROM sacd_images WHERE source_id=? AND relative_path=?",
                "DELETE FROM tracks WHERE source_id=? AND relative_path=?",
                "DELETE FROM unavailable_files WHERE source_id=? AND relative_path=?",
            ] {
                tx.execute(sql, &[val_i(source_id), val_b(encoded.clone())])?;
            }
        }
        if !eligible.is_empty() {
            let generation = source
                .generation
                .checked_add(1)
                .ok_or("generation overflow")?;
            tx.execute(
                "UPDATE sources SET generation=? WHERE id=?",
                &[val_i(generation), val_i(source_id)],
            )?;
            // Compare the exact observations after writes, before committing.
            // Any disagreement rolls back the transaction.
            let (root, targets) = (source.canonical_path.clone(), eligible.clone());
            let expected = stored_origin(&tx.transaction, source_id)?;
            let again = bounded(READ_LIMIT, move || {
                (look(&root, &targets, &known), observe_origin(&root, expected.as_deref()).1)
            });
            match again {
                None => return Ok(refused("timeout")),
                Some((Ok(absent), after)) if after == session && absent.values().all(|gone| *gone) => {}
                Some((Err(reason), _)) => return Ok(refused(reason)),
                Some(_) => return Ok(refused("read_error")),
            }
        }
        tx.commit()?;
        Ok(TrashResult {
            eligible: eligible.len(),
            removed: eligible.len(),
            recovered,
            blocked: total - eligible.len() - recovered,
            reason: (total > eligible.len() + recovered).then_some("cue_in_use"),
        })
    }


    /// How many of the files known to a source are found, by the same relative
    /// path, below another folder: `(found, known)`.
    pub fn relocation_matches(&self, source_id: i64, folder: impl AsRef<Path>) -> Result<(usize, usize)> {
        relocation(&self.db.connection, source_id, folder.as_ref()).map(|found| (found.1, found.2))
    }

    /// Points a source whose folder is gone at where it is now. The source keeps
    /// its number and relative paths, so favourites, playlists and the queue
    /// still name the same tracks.
    pub fn relocate_source(&mut self, source_id: i64, folder: impl AsRef<Path>) -> Result<usize> {
        let tx = Tx::begin(&mut self.db)?;
        validate_tag_edit_pending(&tx.transaction, source_id, false)?;
        let (root, found, _) = relocation(&tx.transaction, source_id, folder.as_ref())?;
        if found == 0 {
            return Err("SQLITE_RELOCATE_NO_MATCH".into());
        }
        let name = root
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| "Local music".into());
        let generation = source_row(&tx.transaction, source_id)?
            .generation
            .checked_add(1)
            .ok_or("generation overflow")?;
        tx.execute(
            "UPDATE sources SET path_format=?,canonical_path=?,display_name=?,generation=? WHERE id=?",
            &[
                val_i(path_codec::native_format()?),
                val_b(path_codec::encode_root(&root)?),
                val_t(name),
                val_i(generation),
                val_i(source_id),
            ],
        )?;
        tx.commit()?;
        Ok(found)
    }
}

fn relocation(connection: &Connection, id: i64, folder: &Path) -> Result<(PathBuf, usize, usize)> {
    let old = source_row(connection, id)?.canonical_path;
    let known = known_paths(connection, id)?;
    let folder = folder.to_path_buf();
    let total = known.len();
    let (root, found) = bounded(READ_LIMIT, move || -> Result<(PathBuf, usize)> {
        // A network folder that is only unmounted has not moved.
        let gone = mounts::missing(&[old.clone()]).is_empty()
            && matches!(std::fs::metadata(&old), Err(error)
                if matches!(error.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory));
        if !gone {
            return Err("SQLITE_RELOCATE_FOLDER_PRESENT".into());
        }
        let root = canonical_dir(&folder)?;
        let mut found = 0;
        for path in &known {
            if !scanner::trash_file_absent(&root, path)? {
                found += 1;
            }
        }
        Ok((root, found))
    })
    .ok_or("SQLITE_RELOCATE_TIMEOUT")??;
    validate_non_overlap_except(connection, &root, Some(id))?;
    Ok((root, found, total))
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use crate::tests::{one_track_catalog, Fixture};
    use std::fs;

    #[test]
    fn simulated_reboot_and_remount_require_the_same_durable_volume_and_root() {
        let recorded = "boot-a:42:100:123:6|ext4:1111:100:123:6";
        assert!(matches_origin(
            recorded,
            "boot-b:88:100:123:6|ext4:1111:100:123:6"
        ));
        assert!(matches_origin(
            recorded,
            "boot-a:99:100:123:6|ext4:1111:100:123:6"
        ));
        assert!(!matches_origin(
            recorded,
            "boot-a:99:100:123:6|ext4:2222:100:123:6"
        ));
        assert!(!matches_origin(recorded, "boot-b:88:100:123:6"));
        assert!(!matches_origin(
            recorded,
            "boot-b:88:200:123:6|ext4:1111:200:123:6"
        ));
        assert!(!matches_origin(
            "boot-a:42:100:123:6",
            "boot-b:88:100:123:6|ext4:1111:100:123:6"
        ));
        assert!(matches_origin("boot-a:42:100:123:6", recorded));
    }

    #[test]
    fn empty_and_legacy_roots_never_acquire_proof_from_incremental_scan() {
        let fixture = Fixture::new();
        let root = fixture.dir("empty");
        let mut catalog = Catalog::open(fixture.db()).unwrap();
        let id = catalog.add_source(&root, "empty").unwrap().source_id;
        assert!(stored_origin(&catalog.db.connection, id).unwrap().is_none());
        fs::write(root.join("one.flac"), b"track").unwrap();
        catalog.verify_source(id).unwrap();
        assert_eq!(catalog.track_count_for(id).unwrap(), 1);
        assert!(stored_origin(&catalog.db.connection, id).unwrap().is_none());
        fs::remove_file(root.join("one.flac")).unwrap();
        catalog.verify_source(id).unwrap();
        assert_eq!(catalog.purge_trash_source(id).unwrap().blocked, 1);
    }

    #[test]
    fn purge_rechecks_recovered_files_and_preserves_references_on_reopen() {
        let (fixture, root, track, id) = one_track_catalog();
        let mut catalog = Catalog::open(fixture.db()).unwrap();
        let collection = catalog.collection_create("Favorites").unwrap();
        let member = catalog
            .collection_add(
                collection,
                collections::NewMember {
                    source: "local".into(),
                    scope: "album".into(),
                    reference: "sqlite:1:fixture".into(),
                    title: "One".into(),
                    artist: None,
                },
            )
            .unwrap();
        let saved = catalog.collection_member(collection, member).unwrap();
        let other = root.join("two.flac");
        fs::write(&other, b"new").unwrap();
        catalog.verify_source(id).unwrap();
        fs::remove_file(&track).unwrap();
        fs::remove_file(&other).unwrap();
        catalog.verify_source(id).unwrap();
        fs::write(&other, b"new").unwrap();
        let result = catalog.purge_trash_source(id).unwrap();
        assert_eq!(
            result,
            TrashResult {
                eligible: 1,
                removed: 1,
                recovered: 1,
                blocked: 0,
                reason: None
            }
        );
        drop(catalog);
        let catalog = Catalog::open(fixture.db()).unwrap();
        assert_eq!(catalog.track_count_for(id).unwrap(), 1);
        assert_eq!(
            catalog.collection_member(collection, member).unwrap(),
            saved
        );
        assert!(other.is_file());
    }

    #[test]
    fn purging_an_album_removes_only_the_derived_rows_and_no_file() {
        let (fixture, root, track, id) = one_track_catalog();
        let kept = root.join("kept.flac");
        fs::write(&kept, b"kept").unwrap();
        let mut catalog = Catalog::open(fixture.db()).unwrap();
        catalog.verify_source(id).unwrap();
        fs::remove_file(&track).unwrap();
        catalog.verify_source(id).unwrap();

        let result = catalog.purge_trash_source(id).unwrap();
        assert_eq!(result.removed, 1);
        assert_eq!(catalog.track_count_for(id).unwrap(), 1);
        assert!(!track.exists() && kept.is_file());
    }

    #[test]
    fn an_empty_folder_a_swapped_disk_and_a_missing_folder_remove_nothing() {
        let (fixture, root, track, id) = one_track_catalog();
        let kept = root.join("kept.flac");
        fs::write(&kept, b"kept").unwrap();
        let mut catalog = Catalog::open(fixture.db()).unwrap();
        catalog.verify_source(id).unwrap();
        fs::remove_file(&track).unwrap();
        catalog.verify_source(id).unwrap();
        let refused = |catalog: &mut Catalog, reason| {
            assert_eq!(catalog.trash_source(id).unwrap().blocked, Some(reason));
            let result = catalog.purge_trash_source(id).unwrap();
            assert_eq!((result.removed, result.blocked, result.reason), (0, 1, Some(reason)));
        };

        let away = fixture.path("away");
        fs::rename(&root, &away).unwrap();
        refused(&mut catalog, "folder_missing");
        fs::create_dir(&root).unwrap();
        refused(&mut catalog, "folder_empty");
        fs::write(root.join("unrelated.flac"), b"other storage").unwrap();
        refused(&mut catalog, "no_known_file");
        fs::remove_file(root.join("unrelated.flac")).unwrap();
        fs::remove_dir(&root).unwrap();
        fs::rename(&away, &root).unwrap();
        assert_eq!(catalog.purge_trash_source(id).unwrap().removed, 1);
    }

    #[test]
    fn another_or_unproven_storage_still_removes_what_is_confirmed() {
        let (fixture, root, track, id) = one_track_catalog();
        fs::write(root.join("kept.flac"), b"kept").unwrap();
        fs::write(root.join("also.flac"), b"also").unwrap();
        let mut catalog = Catalog::open(fixture.db()).unwrap();
        catalog.verify_source(id).unwrap();
        fs::remove_file(&track).unwrap();
        fs::remove_file(root.join("also.flac")).unwrap();
        catalog.verify_source(id).unwrap();
        catalog
            .db
            .connection
            .execute("DELETE FROM trash_origins WHERE source_id=?", [id])
            .unwrap();
        let listed = catalog.trash_source(id).unwrap();
        assert_eq!((listed.origin_status, listed.blocked), ("unconfirmed", None));

        let one = std::collections::BTreeSet::from([PathBuf::from("also.flac")]);
        assert_eq!(catalog.purge_trash_paths(id, Some(&one)).unwrap().removed, 1);
        assert_eq!(catalog.unavailable_file_count(id).unwrap(), 1);
        assert_eq!(catalog.purge_trash_source(id).unwrap().removed, 1);
        assert_eq!(catalog.track_count_for(id).unwrap(), 1);
    }

    #[test]
    fn a_read_that_does_not_end_in_time_gives_no_answer() {
        let limit = std::time::Duration::from_millis(20);
        assert_eq!(bounded(limit, || 1), Some(1));
        assert_eq!(
            bounded(limit, || std::thread::sleep(std::time::Duration::from_millis(500))),
            None
        );
    }

    #[test]
    fn a_renamed_folder_is_located_with_the_same_source_and_paths() {
        let (fixture, root, _track, id) = one_track_catalog();
        let mut catalog = Catalog::open(fixture.db()).unwrap();
        let before = catalog.source_library_view(id).unwrap();
        let renamed = fixture.path("renamed");
        assert_eq!(
            catalog.relocate_source(id, &root).unwrap_err(),
            "SQLITE_RELOCATE_FOLDER_PRESENT"
        );
        fs::rename(&root, &renamed).unwrap();
        let unrelated = fixture.dir("unrelated");
        fs::write(unrelated.join("other.flac"), b"other").unwrap();
        assert_eq!(catalog.relocation_matches(id, &unrelated).unwrap(), (0, 1));
        assert_eq!(
            catalog.relocate_source(id, &unrelated).unwrap_err(),
            "SQLITE_RELOCATE_NO_MATCH"
        );
        assert_eq!(catalog.relocation_matches(id, &renamed).unwrap(), (1, 1));
        assert_eq!(catalog.relocate_source(id, &renamed).unwrap(), 1);
        catalog.verify_source(id).unwrap();
        assert_eq!(catalog.unavailable_file_count(id).unwrap(), 0);
        let after = catalog.source_library_view(id).unwrap();
        assert_eq!(before.albums()[0].id, after.albums()[0].id);
        assert_eq!(catalog.sources().unwrap()[0].display_name, "renamed");
        assert_eq!(catalog.trash_source(id).unwrap().source_id, id);
    }

    #[test]
    fn a_folder_of_another_source_cannot_be_taken() {
        let (fixture, root, _track, id) = one_track_catalog();
        let mut catalog = Catalog::open(fixture.db()).unwrap();
        let second = fixture.dir("second");
        fs::copy(root.join("one.flac"), second.join("one.flac")).unwrap();
        catalog.add_source(&second, "second").unwrap();
        fs::remove_dir_all(&root).unwrap();
        assert!(catalog
            .relocate_source(id, &second)
            .unwrap_err()
            .starts_with("SQLITE_SOURCE_OVERLAP"));
    }

    #[test]
    fn an_emptied_source_is_not_marked_without_being_asked_for() {
        let (fixture, root, track, id) = one_track_catalog();
        let mut guarded = Catalog::open(fixture.db()).unwrap();
        guarded.refuse_emptied_sources();
        fs::remove_file(&track).unwrap();
        assert_eq!(
            guarded.verify_source(id).unwrap_err(),
            "SQLITE_SOURCE_NOW_EMPTY: 1"
        );
        assert!(guarded.rebuild_source_with_progress(id, |_| {}).is_err());
        assert_eq!(guarded.unavailable_file_count(id).unwrap(), 0);
        let mut confirmed = Catalog::open(fixture.db()).unwrap();
        confirmed.verify_source(id).unwrap();
        assert_eq!(confirmed.unavailable_file_count(id).unwrap(), 1);
        // Already marked: nothing left to ask about.
        guarded.verify_source(id).unwrap();
        assert!(root.is_dir());
    }

    #[test]
    fn unsafe_entry_and_sql_failure_preserve_the_transaction() {
        let (fixture, root, track, id) = one_track_catalog();
        fs::write(root.join("kept.flac"), b"kept").unwrap();
        let mut catalog = Catalog::open(fixture.db()).unwrap();
        catalog.verify_source(id).unwrap();
        fs::remove_file(&track).unwrap();
        catalog.verify_source(id).unwrap();
        fs::create_dir(&track).unwrap();
        assert_eq!(catalog.trash_source(id).unwrap().blocked, Some("read_error"));
        assert_eq!(catalog.purge_trash_source(id).unwrap().blocked, 1);
        fs::remove_dir(&track).unwrap();
        catalog
            .db
            .connection
            .execute_batch(
                "CREATE TEMP TRIGGER fail_purge BEFORE UPDATE OF generation ON sources
             BEGIN SELECT RAISE(ABORT, 'injected failure'); END;",
            )
            .unwrap();
        assert!(catalog.purge_trash_source(id).is_err());
        assert_eq!(catalog.unavailable_file_count(id).unwrap(), 1);
        assert_eq!(catalog.track_count_for(id).unwrap(), 2);
        catalog
            .db
            .connection
            .execute_batch("DROP TRIGGER fail_purge")
            .unwrap();
        assert_eq!(catalog.purge_trash_source(id).unwrap().removed, 1);
    }
}
