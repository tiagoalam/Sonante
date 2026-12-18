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
    pub origin_status: &'static str,
    pub files: Vec<TrashFile>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct TrashResult {
    pub eligible: usize,
    pub removed: usize,
    pub recovered: usize,
    pub blocked: usize,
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

fn observe_origin(
    connection: &Connection,
    source: &Source,
) -> Result<(&'static str, Option<String>)> {
    let observed = scanner::trash_origin(&source.canonical_path);
    let expected = stored_origin(connection, source.id)?;
    Ok(match (observed, expected) {
        (Err(error), _) if error == "network_origin_unverified" => {
            ("network_origin_unverified", None)
        }
        (Err(_), _) => ("unavailable_or_unconfirmed", None),
        (Ok(_), None) => ("unconfirmed", None),
        (Ok(current), Some(expected)) if matches_origin(&expected, &current) => {
            ("confirmed", Some(current))
        }
        (Ok(_), Some(_)) => ("changed", None),
    })
}

fn candidates(
    connection: &Connection,
    source: &Source,
) -> Result<(&'static str, BTreeMap<PathBuf, bool>, Option<String>)> {
    let (status, session) = observe_origin(connection, source)?;
    let mut observations = BTreeMap::new();
    if status != "confirmed" || validate_tag_edit_pending(connection, source.id, false).is_err() {
        return Ok((
            if status == "confirmed" {
                "pending_reconciliation"
            } else {
                status
            },
            observations,
            None,
        ));
    }
    for path in unavailable_files(connection, source.id)? {
        match scanner::trash_file_absent(&source.canonical_path, &path) {
            Ok(absent) => {
                observations.insert(path, absent);
            }
            Err(_) => return Ok(("revalidation_failed", BTreeMap::new(), None)),
        }
    }
    let (status, after) = observe_origin(connection, source)?;
    if session != after {
        return Ok((
            if status == "confirmed" {
                "changed"
            } else {
                status
            },
            BTreeMap::new(),
            None,
        ));
    }
    Ok((status, observations, session))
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
        let (origin_status, observations, _) = candidates(connection, &source)?;
        let eligible = eligible_paths(connection, source_id, &observations)?;
        let files = unavailable_files(connection, source_id)?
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
            files,
        })
    }

    pub fn purge_trash_source(&mut self, source_id: i64) -> Result<TrashResult> {
        let tx = Tx::begin(&mut self.db)?;
        let source = source_row(&tx.transaction, source_id)?;
        let total = unavailable_files(&tx.transaction, source_id)?.len();
        let (status, observations, session) = candidates(&tx.transaction, &source)?;
        if status != "confirmed" {
            return Ok(TrashResult {
                blocked: total,
                ..TrashResult::default()
            });
        }
        let eligible = eligible_paths(&tx.transaction, source_id, &observations)?;
        let recovered = observations.values().filter(|absent| !**absent).count();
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
            let same_paths = eligible
                .iter()
                .all(|path| scanner::trash_file_absent(&source.canonical_path, path) == Ok(true));
            if !same_paths || observe_origin(&tx.transaction, &source)?.1 != session {
                return Ok(TrashResult {
                    blocked: total,
                    ..TrashResult::default()
                });
            }
        }
        tx.commit()?;
        Ok(TrashResult {
            eligible: eligible.len(),
            removed: eligible.len(),
            recovered,
            blocked: total - eligible.len() - recovered,
        })
    }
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
                blocked: 0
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
    fn purging_last_unavailable_track_removes_only_the_derived_album_rows() {
        let (fixture, _root, track, id) = one_track_catalog();
        let mut catalog = Catalog::open(fixture.db()).unwrap();
        fs::remove_file(&track).unwrap();
        catalog.verify_source(id).unwrap();
        assert_eq!(catalog.source_library_view(id).unwrap().albums().len(), 1);

        let result = catalog.purge_trash_source(id).unwrap();
        assert_eq!(result.removed, 1);
        assert_eq!(catalog.track_count_for(id).unwrap(), 0);
        assert!(catalog.source_library_view(id).unwrap().albums().is_empty());
        assert!(!track.exists(), "catalog cleanup only removes the stale database row");
    }

    #[test]
    fn offline_changed_and_legacy_sources_are_independently_blocked() {
        let (fixture, root, track, id) = one_track_catalog();
        let mut catalog = Catalog::open(fixture.db()).unwrap();
        let second_root = fixture.dir("second");
        let second_file = second_root.join("second.flac");
        fs::write(&second_file, b"two").unwrap();
        let second = catalog
            .add_source(&second_root, "second")
            .unwrap()
            .source_id;
        fs::remove_file(second_file).unwrap();
        fs::remove_file(track).unwrap();
        catalog.verify_source(id).unwrap();
        catalog.verify_source(second).unwrap();

        let offline = fixture.path("offline");
        fs::rename(&root, &offline).unwrap();
        assert_eq!(catalog.purge_trash_source(id).unwrap().blocked, 1);
        fs::create_dir(&root).unwrap();
        assert_eq!(catalog.trash_source(id).unwrap().origin_status, "changed");
        assert_eq!(catalog.purge_trash_source(id).unwrap().blocked, 1);
        fs::write(root.join("unrelated.flac"), b"other storage").unwrap();
        assert_eq!(catalog.purge_trash_source(id).unwrap().blocked, 1);
        assert_eq!(catalog.purge_trash_source(second).unwrap().removed, 1);
        catalog
            .db
            .connection
            .execute("DELETE FROM trash_origins WHERE source_id=?", [id])
            .unwrap();
        assert_eq!(
            catalog.trash_source(id).unwrap().origin_status,
            "unconfirmed"
        );
        assert_eq!(catalog.track_count_for(id).unwrap(), 1);
    }

    #[test]
    fn unsafe_entry_and_sql_failure_preserve_the_transaction() {
        let (fixture, _root, track, id) = one_track_catalog();
        let mut catalog = Catalog::open(fixture.db()).unwrap();
        fs::remove_file(&track).unwrap();
        catalog.verify_source(id).unwrap();
        fs::create_dir(&track).unwrap();
        assert_eq!(
            catalog.trash_source(id).unwrap().origin_status,
            "revalidation_failed"
        );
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
        assert_eq!(catalog.track_count_for(id).unwrap(), 1);
        catalog
            .db
            .connection
            .execute_batch("DROP TRIGGER fail_purge")
            .unwrap();
        assert_eq!(catalog.purge_trash_source(id).unwrap().removed, 1);
    }
}
