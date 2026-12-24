//! Schema 16: collections of the four sources, bit depth and composers.
use super::tests::{assert_database_integrity, backups_of, downgrade_fixture_to_v15, schema_signature, user_table_snapshot, Fixture};
use super::*;
use crate::collections::{LocalEvidence, LocalEvidenceFile, LocalEvidenceSegment, NewMember};

fn member(source: &str, reference: &str) -> NewMember {
    NewMember { source: source.into(), scope: "v1:server:account".into(), reference: reference.into(), title: reference.into(), artist: Some("Artista".into()) }
}

fn evidence(files: &[&str], cue: Option<&str>) -> LocalEvidence {
    let files = files.iter().map(|path| LocalEvidenceFile { path: path.as_bytes().to_vec(), size: 7, mtime_ns: 8, sample_sha256: vec![9; 32] }).collect::<Vec<_>>();
    let segments = cue.map(|cue| LocalEvidenceSegment {
        cue_path: cue.as_bytes().to_vec(), audio_path: files[0].path.clone(), track: 1, start_frame: 0, end_frame: Some(u64::MAX),
        cue_size: 3, cue_mtime_ns: 4, cue_device: 5, cue_inode: 6, cue_ctime_ns: 7,
    }).into_iter().collect();
    LocalEvidence { album_locator: "sqlite:fixture".into(), files, segments }
}

/// A 0.9.0 catalog with a real source and a collection of every kind of album.
fn v15_with_collections(f: &Fixture) -> i64 {
    let root = f.dir("source/album");
    Fixture::file(&root.join("01.wv"), &metadata::synthetic_wavpack());
    let mut catalog = Catalog::open(f.db()).unwrap();
    catalog.add_source(root.parent().unwrap(), "Source").unwrap();
    let id = catalog.collection_create("Favoritos de sempre").unwrap();
    let local = |reference: &str| NewMember { source: "local".into(), scope: "local1:1".into(), ..member("local", reference) };
    catalog.collection_add_local_evidence(id, local("local2:folder"), &evidence(&["a/01.flac", "a/02.flac"], None), None).unwrap();
    catalog.collection_add_local_evidence(id, local("local2:cue"), &evidence(&["b/disc.flac"], Some("b/disc.cue")), None).unwrap();
    catalog.collection_add_local_evidence(id, local("local2:sacd"), &evidence(&["c/disc.iso"], None), None).unwrap();
    catalog.collection_add(id, member("plex", "plex-album")).unwrap();
    // An id that was used and removed: it must not be given to another album.
    let removed = catalog.collection_add(id, member("subsonic", "gone")).unwrap();
    catalog.collection_remove(id, removed).unwrap();
    drop(catalog);
    downgrade_fixture_to_v15(&f.db());
    removed
}

fn copy_catalog(f: &Fixture, to: &Path) {
    fs::create_dir_all(to).unwrap();
    // The state another process would find after a power cut at this moment.
    for suffix in ["", "-wal"] {
        let from = f.path(&format!("catalog.sqlite3{suffix}"));
        if from.exists() { fs::copy(from, to.join(format!("catalog.sqlite3{suffix}"))).unwrap(); }
    }
}

const STAGES: [&str; 6] = ["started", "members copied", "old members dropped", "members renamed", "details created", "checked"];

#[test]
fn collections_of_v15_keep_every_member_and_the_evidence_of_local_cue_and_sacd_albums() {
    let f = Fixture::new();
    let removed = v15_with_collections(&f);
    let before = user_table_snapshot(&f.db());
    let rows = |name: &str| before.iter().find(|(table, _)| table == name).unwrap().1.len();
    assert_eq!((rows("collection_local_snapshots"), rows("collection_local_files"), rows("collection_cue_segments")), (3, 4, 1));
    {
        let mut old = Connection::open(f.db()).unwrap();
        let tx = old.transaction().unwrap();
        assert!(tx.execute("INSERT INTO personal_collection_members(collection_id,source,scope,reference,title,position) VALUES(1,'jellyfin','s','r','t',90)", []).is_err(), "0.9.0 refuses Jellyfin");
    }

    let mut catalog = Catalog::open(f.db()).unwrap();
    let on: i64 = catalog.db.connection.query_row("PRAGMA foreign_keys", [], |row| row.get(0)).unwrap();
    assert_eq!(on, 1, "foreign keys are back on");
    let id = catalog.collections().unwrap()[0].id;
    let added = catalog.collection_add(id, member("jellyfin", "jellyfin-album")).unwrap();
    assert!(added > removed, "a removed member id never comes back");
    catalog.collection_remove(id, added).unwrap();
    drop(catalog);

    let without_dates = |rows: Vec<(String, Vec<String>)>| rows.into_iter().filter(|(name, _)| name != "personal_collections").collect::<Vec<_>>();
    assert_eq!(without_dates(user_table_snapshot(&f.db())), without_dates(before));
    assert_database_integrity(&f.db());
    assert_eq!(backups_of(&f, 15).len(), 1);
    // The cascade still works for what it is meant for.
    let mut catalog = Catalog::open(f.db()).unwrap();
    catalog.collection_delete(id).unwrap();
    let left: i64 = catalog.db.connection.query_row("SELECT (SELECT count(*) FROM personal_collection_members)+(SELECT count(*) FROM collection_local_files)+(SELECT count(*) FROM collection_cue_segments)", [], |row| row.get(0)).unwrap();
    assert_eq!(left, 0);
}

#[test]
fn the_members_table_is_never_rebuilt_with_foreign_keys_on() {
    let f = Fixture::new();
    v15_with_collections(&f);
    let mut connection = Connection::open(f.db()).unwrap();
    connection.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
    let transaction = connection.transaction().unwrap();
    assert!(collections::rebuild_members(&transaction, &mut |_| Ok(())).unwrap_err().contains("foreign keys on"));
}

#[test]
fn a_failure_or_a_power_cut_at_any_stage_leaves_v15_whole() {
    for stage in STAGES {
        let f = Fixture::new();
        v15_with_collections(&f);
        let before = user_table_snapshot(&f.db());
        let signature = schema_signature(&Connection::open(f.db()).unwrap());
        let cut = f.path("power-cut");
        let mut connection = Connection::open(f.db()).unwrap();
        connection.execute_batch("PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL;").unwrap();
        // A small cache makes SQLite write uncommitted pages before the commit.
        connection.execute_batch("PRAGMA cache_size=1; PRAGMA cache_spill=1;").unwrap();
        let mut reached = false;
        let error = migrate_v15_to_v16_with_hook(&mut connection, &mut |now| {
            if now != stage { return Ok(()); }
            reached = true;
            copy_catalog(&f, &cut);
            Err("injected".into())
        }).unwrap_err();
        assert!(reached && error.contains("injected"), "{stage}: {error}");
        let on: i64 = connection.query_row("PRAGMA foreign_keys", [], |row| row.get(0)).unwrap();
        assert_eq!(on, 1, "{stage}: foreign keys come back after a failure");
        drop(connection);
        for database in [f.db(), cut.join("catalog.sqlite3")] {
            assert_eq!(schema_version(&Connection::open(&database).unwrap()).unwrap(), 15, "{stage}");
            assert_eq!(schema_signature(&Connection::open(&database).unwrap()), signature, "{stage}");
            assert_eq!(user_table_snapshot(&database), before, "{stage}");
            assert_database_integrity(&database);
            // And the next opening finishes the work.
            drop(Catalog::open(&database).unwrap());
            assert_eq!(schema_version(&Connection::open(&database).unwrap()).unwrap(), 16, "{stage}");
            assert_eq!(user_table_snapshot(&database), before, "{stage}");
        }
    }
    // A cut right after the commit, before anything reaches the main file.
    let f = Fixture::new();
    v15_with_collections(&f);
    let before = user_table_snapshot(&f.db());
    let mut connection = Connection::open(f.db()).unwrap();
    connection.execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;").unwrap();
    migrate_v15_to_v16(&mut connection).unwrap();
    let cut = f.path("power-cut");
    copy_catalog(&f, &cut);
    drop(Catalog::open(cut.join("catalog.sqlite3")).unwrap());
    assert_eq!(user_table_snapshot(&cut.join("catalog.sqlite3")), before);
}

#[test]
fn the_backup_taken_before_v16_is_the_way_back_to_0_9_0() {
    let f = Fixture::new();
    v15_with_collections(&f);
    let before = user_table_snapshot(&f.db());
    let signature = schema_signature(&Connection::open(f.db()).unwrap());
    let mut catalog = Catalog::open(f.db()).unwrap();
    let id = catalog.collections().unwrap()[0].id;
    catalog.collection_add(id, member("jellyfin", "later")).unwrap();
    drop(catalog);
    assert!(refuse_future_schema(16, SCHEMA_V15_VERSION).is_err(), "0.9.0 refuses the new catalog instead of changing it");
    fs::copy(&backups_of(&f, 15)[0], f.db()).unwrap();
    for suffix in ["-wal", "-shm"] { let _ = fs::remove_file(f.path(&format!("catalog.sqlite3{suffix}"))); }
    assert_eq!(schema_version(&Connection::open(f.db()).unwrap()).unwrap(), 15);
    assert_eq!(schema_signature(&Connection::open(f.db()).unwrap()), signature);
    assert_eq!(user_table_snapshot(&f.db()), before);
}

#[test]
fn members_move_before_another_or_to_the_end() {
    let f = Fixture::new();
    let mut catalog = Catalog::open(f.db()).unwrap();
    let id = catalog.collection_create("Ordem").unwrap();
    let ids = ["a", "b", "c", "d"].map(|name| catalog.collection_add(id, member("jellyfin", name)).unwrap());
    let order = |catalog: &Catalog| catalog.collection_members(id).unwrap().into_iter().map(|item| item.title).collect::<String>();
    catalog.collection_move(id, ids[3], Some(ids[0])).unwrap();
    assert_eq!(order(&catalog), "dabc");
    catalog.collection_move(id, ids[0], None).unwrap();
    assert_eq!(order(&catalog), "dbca");
    catalog.collection_move(id, ids[2], Some(ids[2])).unwrap();
    assert_eq!(catalog.collection_move(id, 9999, None).unwrap_err(), "COLLECTION_MEMBER_NOT_FOUND");
    assert_eq!(catalog.collection_move(id, ids[0], Some(9999)).unwrap_err(), "COLLECTION_MEMBER_NOT_FOUND");
    assert_eq!(order(&catalog), "dbca");
    catalog.collection_add(id, member("plex", "e")).unwrap();
    assert_eq!(order(&catalog), "dbcae");
}

/// A library indexed by 0.9.0: tracks and tags, but no details.
#[cfg(target_os = "linux")]
fn v15_library(f: &Fixture) -> i64 {
    use lofty::tag::ItemKey;
    let root = f.dir("source/album");
    Fixture::file(&root.join("01.flac"), &metadata::synthetic_flac(&[("TITLE", "Um"), ("ALBUM", "Obra"), ("ARTIST", "Intérprete"), ("COMPOSER", "Clara Nunes"), ("COMPOSER", "João/Maria"), ("COMPOSER", "Clara Nunes")]));
    Fixture::file(&root.join("02.m4a"), &metadata::synthetic_mp4(include_bytes!("fixtures/synthetic-alac.m4a"), &[(ItemKey::AlbumTitle, "Obra"), (ItemKey::Composer, "Villa-Lobos")]));
    Fixture::file(&root.join("03.m4a"), &metadata::synthetic_mp4(include_bytes!("fixtures/synthetic-aac.m4a"), &[(ItemKey::AlbumTitle, "Obra")]));
    Fixture::file(&root.join("04.wv"), &metadata::synthetic_wavpack());
    Fixture::file(&root.join("05.flac"), b"not audio");
    let mut catalog = Catalog::open(f.db()).unwrap();
    let id = catalog.add_source(root.parent().unwrap(), "Source").unwrap().source_id;
    drop(catalog);
    downgrade_fixture_to_v15(&f.db());
    id
}

#[cfg(target_os = "linux")]
fn details(catalog: &Catalog, id: i64) -> Vec<(Option<i64>, Vec<String>)> {
    let single = ["01.flac", "02.m4a", "03.m4a", "04.wv"].map(|name| {
        let values = catalog.metadata_for_track(id, Path::new("album").join(name)).unwrap().unwrap().last_success.unwrap();
        (values.bit_depth, values.composers)
    }).to_vec();
    let batch = catalog.browse_batch(id).unwrap().tracks.into_iter()
        .filter_map(|track| track.metadata.and_then(|metadata| metadata.last_success)).map(|values| (values.bit_depth, values.composers)).collect::<Vec<_>>();
    assert_eq!(batch, single, "the list and one track read the same details");
    single
}

#[test]
#[cfg(target_os = "linux")]
fn details_of_an_indexed_library_are_filled_in_the_background_without_touching_its_tracks() {
    let f = Fixture::new();
    let id = v15_library(&f);
    let mut catalog = Catalog::open(f.db()).unwrap();
    let empty = vec![(None, vec![]); 4];
    assert_eq!(details(&catalog, id), empty, "nothing is read while the catalog opens");
    assert_eq!(catalog.details_progress().unwrap(), DetailsProgress { done: 0, total: 4 }, "the broken file is not offered");
    let before = user_table_snapshot(&f.db());

    // Stopped after one file; what was read is kept, and the rest continues later.
    let pending = catalog.pending_details().unwrap();
    let asked = std::cell::Cell::new(0);
    let read = catalog.read_pending_details(&pending, &|| { asked.set(asked.get() + 1); asked.get() <= 1 }).unwrap();
    assert_eq!(read, DetailsRead { written: 1, ..Default::default() });
    drop(catalog);
    let mut catalog = Catalog::open(f.db()).unwrap();
    assert_eq!(catalog.details_progress().unwrap(), DetailsProgress { done: 1, total: 4 });
    let pending = catalog.pending_details().unwrap();
    assert_eq!(pending.len(), 3);
    assert_eq!(catalog.read_pending_details(&pending, &|| true).unwrap().written, 3);
    assert_eq!(details(&catalog, id), vec![
        (Some(16), vec!["Clara Nunes".to_owned(), "João/Maria".to_owned()]),
        (Some(16), vec!["Villa-Lobos".to_owned()]),
        (None, vec![]),
        (Some(16), vec![]),
    ]);
    assert!(catalog.pending_details().unwrap().is_empty());
    drop(catalog);
    assert_eq!(user_table_snapshot(&f.db()), before, "tracks, generation, dates and tags stay as they were");
}

#[test]
#[cfg(target_os = "linux")]
fn a_new_scan_reads_the_details_itself_and_a_changed_or_missing_file_never_shows_old_ones() {
    let f = Fixture::new();
    let root = f.dir("source/album");
    let file = root.join("01.flac");
    Fixture::file(&file, &metadata::synthetic_flac(&[("ALBUM", "Obra"), ("COMPOSER", "Um")]));
    let mut catalog = Catalog::open(f.db()).unwrap();
    let id = catalog.add_source(root.parent().unwrap(), "Source").unwrap().source_id;
    assert!(catalog.pending_details().unwrap().is_empty());
    let composers = |catalog: &Catalog| catalog.metadata_for_track(id, "album/01.flac").unwrap().unwrap().last_success.unwrap().composers;
    assert_eq!(composers(&catalog), ["Um"]);

    Connection::open(f.db()).unwrap().execute_batch("DELETE FROM track_details").unwrap();
    let pending = catalog.pending_details().unwrap();
    fs::rename(&file, root.join("moved")).unwrap();
    assert_eq!(catalog.read_pending_details(&pending, &|| true).unwrap(), DetailsRead { unreadable: 1, ..Default::default() });
    assert_eq!(catalog.pending_details().unwrap(), pending, "an unreachable file is tried again later");
    fs::remove_file(root.join("moved")).unwrap();
    Fixture::file(&file, &metadata::synthetic_flac(&[("ALBUM", "Obra"), ("COMPOSER", "Outro compositor")]));
    assert_eq!(catalog.read_pending_details(&pending, &|| true).unwrap().written, 0, "a changed file waits for the scan");
    catalog.verify_source(id).unwrap();
    assert_eq!(composers(&catalog), ["Outro compositor"]);
    Connection::open(f.db()).unwrap().execute_batch("UPDATE tracks SET mtime_ns=mtime_ns+1").unwrap();
    assert!(composers(&catalog).is_empty(), "details belong to one exact version of the file");
}

/// Tells whether a folder is listed or opened to be read, by anyone. Descriptors that only name a
/// path (O_PATH) are not seen; scripts/dev/automount_vm.sh counts those with a real automount.
struct Opened(fs::File);
impl Opened {
    fn of(folder: &Path) -> Self {
        use std::os::{fd::FromRawFd, unix::ffi::OsStrExt};
        let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK) };
        assert!(fd >= 0);
        let name = std::ffi::CString::new(folder.as_os_str().as_bytes()).unwrap();
        assert!(unsafe { libc::inotify_add_watch(fd, name.as_ptr(), libc::IN_OPEN | libc::IN_ACCESS) } >= 0);
        Self(unsafe { fs::File::from_raw_fd(fd) })
    }
    fn times(&mut self) -> usize {
        use std::io::Read;
        let mut bytes = vec![0; 1 << 16];
        self.0.read(&mut bytes).unwrap_or(0)
    }
}

/// On the test board every file asked the automount for the folder again, before the network
/// was there, and systemd turned the automount off until the next boot.
#[test]
fn details_of_a_sleeping_network_folder_are_left_without_touching_it() {
    let f = Fixture::new();
    let (nas, disk) = (f.dir("nas"), f.dir("disk"));
    let mut catalog = Catalog::open(f.db()).unwrap();
    for (folder, count) in [(&nas, 12), (&disk, 3)] {
        for index in 0..count { Fixture::file(&folder.join(format!("{index:02}.wv")), &metadata::synthetic_wavpack()); }
        catalog.add_source(folder, folder.file_name().unwrap().to_str().unwrap()).unwrap();
    }
    catalog.db.connection.execute_batch("DELETE FROM track_details").unwrap();
    let pending = catalog.pending_details().unwrap();
    assert_eq!(pending.len(), 15);
    // An empty folder below: this is what is there while nothing is mounted.
    for entry in fs::read_dir(&nas).unwrap() { fs::remove_file(entry.unwrap().path()).unwrap(); }
    let mut opened = Opened::of(&nas);
    {
        let _sleeping = crate::mounts::SleepingFolder::new(&nas, false);
        let read = catalog.read_pending_details(&pending, &|| true).unwrap();
        assert_eq!(opened.times(), 0, "the folder was touched");
        assert_eq!(read, DetailsRead { written: 3, unreadable: 0, away: vec![pending[0].source_id] });
        assert!(!catalog.details_source_back(pending[0].source_id).unwrap());
        assert_eq!(opened.times(), 0, "the folder was touched");
    }
    // The same without an automount: the first file tells that the folder is not mounted.
    let pending = catalog.pending_details().unwrap();
    let read = catalog.read_pending_details(&pending, &|| true).unwrap();
    assert_eq!((read.written, read.unreadable, read.away.len()), (0, 0, 1));
    assert!(!catalog.details_source_back(pending[0].source_id).unwrap(), "an empty folder is not back");
    Fixture::file(&nas.join("00.wv"), &metadata::synthetic_wavpack());
    assert!(catalog.details_source_back(pending[0].source_id).unwrap());
    // A file that was deleted from a folder that is there does not stop the others.
    let read = catalog.read_pending_details(&pending, &|| true).unwrap();
    assert!(read.away.is_empty() && read.unreadable >= 11, "{read:?}");
}
