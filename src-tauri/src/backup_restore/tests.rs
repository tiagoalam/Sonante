//! A whole profile, with the real writers and real files, into a backup and back.
use super::*;
use crate::audio::{MediaLocator, TrackMetadata};
use crate::listening_history::{self, HistoryEntry, HistoryFile};
use crate::playlists::{NewPlaylistItem, PlaylistItemMetadata, PlaylistStore};
use crate::sqlite_library::synthetic_wav_for_tests;
use sonante_sqlite_catalog::Catalog;
use std::os::unix::fs::PermissionsExt;
use tempfile::TempDir;

const CHOICES: &str = r#"{"appearance":"zen","language":"en","interface_mode":"appliance","values":{"sonante.nowPlaying.look.v1":"\"kept\""}}"#;

struct Computer { home: TempDir, catalog: SqliteLibraryState, config: AppConfig }

fn track(uri: &str) -> TrackMetadata {
    TrackMetadata { title: "Track".into(), artist: "Artist".into(), album: "Album".into(), thumb: None, plex_image: None, media_locator: Some(MediaLocator::Local { uri: uri.into() }), uri: String::new(), duration: Some(60.) }
}
fn play(uri: &str, played_at: u64) -> HistoryEntry { let track = track(uri); HistoryEntry { id: listening_history::identity(&track), played_at, track } }

impl Computer {
    /// `folder` is where this computer keeps its music.
    fn new() -> Self { Self::new_in(&std::env::temp_dir()) }
    fn new_in(folder: &Path) -> Self {
        let home = tempfile::tempdir_in(folder).unwrap();
        let dir = home.path().join("profile");
        std::fs::create_dir(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::create_dir(home.path().join("catalog")).unwrap();
        let catalog = SqliteLibraryState::open(home.path().join("catalog/catalog.sqlite3")).unwrap();
        let config = AppConfig { first_run: false, ..AppConfig::default() };
        config.save_to_path(&dir.join("config.json")).unwrap();
        Self { home, catalog, config }
    }
    fn dir(&self) -> PathBuf { self.home.path().join("profile") }
    fn write(&self, name: &str, value: serde_json::Value) { archive::write_private(&self.dir().join(name), value.to_string().as_bytes(), name).unwrap(); }
    fn json(&self, name: &str) -> serde_json::Value { serde_json::from_slice(&std::fs::read(self.dir().join(name)).unwrap()).unwrap() }
    /// Puts an album of three files in a music folder and indexes it.
    fn add_music(&self, folder: &str, album: &str) -> i64 {
        let root = self.home.path().join(folder);
        std::fs::create_dir_all(root.join(album)).unwrap();
        for index in 1..=3 { std::fs::write(root.join(album).join(format!("0{index}.wav")), synthetic_wav_for_tests(&format!("{album} {index}"))).unwrap(); }
        Catalog::open(self.catalog.database_path()).unwrap().add_source(&root, "Music").unwrap().source_id
    }
    fn album(&self, source: i64) -> String { self.catalog.mark().unwrap(); backup_links::first_album(self.catalog.database_path(), source) }
    fn uri(&self, source: i64, album: &str, index: u8) -> String { backup_links::track_reference(source, &format!("{album}/0{index}.wav")) }
    /// Something of every kind.
    fn fill(&mut self, source: i64, album: &str) {
        let id = self.album(source);
        let account = "a".repeat(64);
        self.write("favorites.json", serde_json::json!([
            { "id": id, "source": "local", "title": "Album", "artist": "Artist", "path_or_key": format!("sqlite-album://{id}") },
            { "id": "42", "source": "plex", "title": "Plex", "artist": "Artist", "path_or_key": "42" },
        ]));
        let item = |locator| NewPlaylistItem { media_locator: locator, metadata: PlaylistItemMetadata { title: "Track".into(), artist: "Artist".into(), album: "Album".into(), duration: Some(60.) } };
        PlaylistStore::new(self.dir().join("playlists.json")).create_with_items("Mine", vec![
            item(MediaLocator::Local { uri: self.uri(source, album, 1) }),
            item(MediaLocator::Navidrome { connection_id: "session".into(), song_id: "song-1".into(), account_id: Some(account.clone()) }),
        ]).unwrap();
        self.write("smart-playlists.json", serde_json::json!({ "version": 1, "playlists": [{ "id": "smart-1", "name": "Rules", "created_at": 1, "updated_at": 1, "rules": {
            "source": { "kind": "local" }, "genre": null, "track_mode": "album", "artist": null, "year_from": 1990, "year_to": null, "added_days": null, "favorites_only": false, "sort": "album", "limit": 20 } }] }));
        self.write("smart-playlists-jellyfin.json", serde_json::json!({ "version": 1, "playlists": [{ "id": "smart-2", "name": "Jelly rules", "created_at": 1, "updated_at": 1, "rules": {
            "source": { "kind": "jellyfin", "account_id": account }, "genre": null, "track_mode": "album", "artist": null, "year_from": null, "year_to": null, "added_days": null, "favorites_only": false, "sort": "album", "limit": 20 } }] }));
        self.write("listening-history.json", serde_json::to_value(HistoryFile { version: 1, enabled: true, entries: vec![play(&self.uri(source, album, 2), 1_700_000_000_000)] }).unwrap());
        for at in [1, 2] { listening_history::record_event_for_test(&self.dir().join(EVENTS), &play(&self.uri(source, album, 3), 1_700_000_000_000 + at)); }
        self.write("navidrome-favorites.json", serde_json::json!({ "version": 1, "accounts": { account.clone(): [{ "id": "0123456789abcdef0123456789abcdef", "title": "Sub", "artist": "Artist", "year": 1999, "cover_id": null, "song_count": 9 }] } }));
        self.write("jellyfin-favorites.json", serde_json::json!({ "version": 1, "accounts": { account: [{ "id": "0123456789abcdef0123456789abcdef", "title": "Jelly", "artist": "Artist", "year": 1999, "cover_id": null, "song_count": 9 }] } }));
        self.write("radio-favorites.json", serde_json::json!({ "version": 1, "stations": [{ "id": format!("manual:{}", "b".repeat(64)), "name": "Radio", "country_code": "BR", "tags": [], "codec": "MP3", "bitrate": 128, "favicon": null, "stream_url": "https://radio.example/stream", "manual": true }] }));
        let mut headphones = crate::headphones::store::Document::default();
        headphones.apply(crate::headphones::store::Edit::AddNamed { name: "Travel".into(), tune_name: "Mine".into(), document: None }, &crate::headphones::data::Library::new().unwrap()).unwrap();
        self.write("headphones-v1.json", serde_json::to_value(&headphones).unwrap());
        let mut catalog = Catalog::open(self.catalog.database_path()).unwrap();
        let collection = catalog.collection_create("Shelf").unwrap();
        backup_links::add_to_collection(&mut catalog, collection, &id);
        self.config.library_sort = serde_json::from_value(serde_json::json!({ "local": "year-oldest" })).unwrap();
        self.config.plex_server_id = Some("server-1".into());
        self.config.plex_token = "PLEX_SECRET".into();
        self.config.save_to_path(&self.dir().join("config.json")).unwrap();
    }
    fn backup(&self) -> Vec<u8> {
        let created = archive::create_archive(&self.dir(), &self.catalog, &self.config, CHOICES, &|_, _| {}).unwrap();
        assert_eq!((created.omitted, created.local_without_proof), (vec![], 0));
        created.archive
    }
    fn confirm(&self, bytes: &[u8]) -> Inspection {
        let inspection = stage(&self.dir(), &self.catalog, bytes).unwrap();
        arm(&self.dir(), &inspection.summary.digest).unwrap();
        inspection
    }
    fn start(&mut self) -> Result<Option<Journal>, String> { self.start_with(&mut |_| Ok(())) }
    fn start_with(&mut self, step: Step) -> Result<Option<Journal>, String> {
        let dir = self.dir();
        self.config = AppConfig::load_from_path(&dir.join("config.json")).unwrap();
        at_startup_with(&Profile { dir: &dir, catalog: &self.catalog }, &mut self.config, step)
    }
    /// Every personal thing, as bytes. The events are compared by their rows, because SQLite rewrites its pages.
    fn everything(&self) -> BTreeMap<String, String> {
        let mut all: BTreeMap<String, String> = FILES.iter().filter(|name| !name.starts_with(EVENTS)).filter_map(|name| Some(((*name).to_owned(), std::fs::read_to_string(self.dir().join(name)).ok()?))).collect();
        all.insert("config".into(), std::fs::read_to_string(self.dir().join("config.json")).unwrap());
        all.insert("collections".into(), String::from_utf8(self.catalog.export_personal_collections().unwrap()).unwrap());
        if self.dir().join(EVENTS).exists() {
            let events = rusqlite::Connection::open_with_flags(self.dir().join(EVENTS), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
            let rows: Vec<String> = events.prepare("SELECT played_at||track_json||coalesce(album_id,'')||coalesce(library_id,'') FROM play_events JOIN track_snapshots USING(track_id) ORDER BY id").unwrap()
                .query_map([], |row| row.get(0)).unwrap().map(Result::unwrap).collect();
            all.insert("events".into(), rows.join("\n"));
        }
        all
    }
    fn uris(&self) -> Vec<String> {
        let playlist = self.json("playlists.json")["playlists"][0]["items"][0]["media_locator"]["uri"].as_str().unwrap().to_owned();
        let recent = self.json("listening-history.json")["entries"][0]["track"]["media_locator"]["uri"].as_str().unwrap().to_owned();
        let events = listening_history::event_references(&self.dir().join(EVENTS)).unwrap();
        assert_eq!(events.1, 2, "no play is lost");
        vec![self.json("favorites.json")[0]["path_or_key"].as_str().unwrap().into(), playlist, recent, events.0[0].clone()]
    }
    fn shelf(&self) -> Result<String, &'static str> {
        backup_links::resolve_first_member(self.catalog.database_path())
    }
}

/// The same person, later: everything is different.
fn changed(computer: &mut Computer) {
    let dir = computer.dir();
    PlaylistStore::new(dir.join("playlists.json")).create("Newer").unwrap();
    for name in ["favorites.json", "radio-favorites.json", "smart-playlists.json", "smart-playlists-jellyfin.json"] { let _ = std::fs::remove_file(dir.join(name)); }
    listening_history::record_event_for_test(&dir.join(EVENTS), &play("Other/x.flac", 1_800_000_000_000));
    Catalog::open(computer.catalog.database_path()).unwrap().collection_create("Newer").unwrap();
    computer.config.library_sort = serde_json::from_value(serde_json::json!({ "local": "album-asc" })).unwrap();
    computer.config.save_to_path(&dir.join("config.json")).unwrap();
}

#[test]
fn on_the_same_computer_everything_comes_back_as_it_was_and_can_be_undone() {
    let mut computer = Computer::new();
    let source = computer.add_music("music", "Album");
    computer.fill(source, "Album");
    let bytes = computer.backup();
    assert!(!bytes.windows(11).any(|part| part == b"PLEX_SECRET"));
    let (shelf, uris) = (computer.shelf().unwrap(), computer.uris());
    let sort = computer.config.library_sort.clone();
    changed(&mut computer);
    let later = computer.everything();
    let inspection = computer.confirm(&bytes);
    assert!(inspection.same_library && inspection.absent.is_empty(), "{inspection:?}");
    assert_eq!((inspection.local_references, inspection.local_with_proof), (5, 5));
    assert_eq!(computer.everything(), later, "nothing changes while Sonante is open");
    let journal = computer.start().unwrap().unwrap();
    assert_eq!((journal.phase, journal.reason.as_deref()), (Phase::Committed, None));
    assert_eq!((computer.shelf().unwrap(), computer.uris()), (shelf, uris));
    assert_eq!((computer.config.library_sort.clone(), computer.config.interface_mode), (sort, Some(crate::config::InterfaceMode::Appliance)));
    assert_eq!(computer.config.plex_token, "PLEX_SECRET", "the connection is not part of a backup and stays");
    assert_eq!(computer.json("smart-playlists.json")["playlists"][0]["name"], "Rules");
    assert_eq!(computer.json("smart-playlists-jellyfin.json")["playlists"][0]["name"], "Jelly rules");
    assert_eq!(computer.json("radio-favorites.json")["stations"][0]["name"], "Radio");
    assert_eq!(status(&computer.dir(), &computer.catalog).unwrap().waiting, 0);
    // A second backup says the same as the first.
    assert_eq!(stage(&computer.dir(), &computer.catalog, &computer.backup()).unwrap().local_with_proof, 5);

    // The interface keeps what it had before taking the restored choices, and only once.
    let current = r#"{"appearance":"dark","language":"pt-BR","interface_mode":"desktop","values":{}}"#;
    keep_preferences(&computer.dir(), current).unwrap();
    keep_preferences(&computer.dir(), CHOICES).unwrap();
    preferences_done(&computer.dir()).unwrap();
    arm_undo(&computer.dir()).unwrap();
    let journal = computer.start().unwrap().unwrap();
    assert_eq!((journal.phase, journal.kind, journal.undo.is_none(), journal.preferences), (Phase::Committed, Kind::Undo, true, true));
    assert_eq!(computer.everything(), later);
    let back: serde_json::Value = read_json(&computer.dir().join(STATE_DIR).join(PREFERENCES)).unwrap().unwrap();
    assert_eq!(back["appearance"], "dark");
    assert_eq!(arm_undo(&computer.dir()).unwrap_err(), "BACKUP_UNDO_MISSING");
    // Nothing runs again.
    preferences_done(&computer.dir()).unwrap();
    assert!(computer.start().unwrap().is_none());
    assert_eq!(computer.everything(), later);
}

#[test]
fn a_failure_or_a_power_cut_at_any_step_leaves_exactly_what_there_was() {
    let mut origin = Computer::new();
    let source = origin.add_music("music", "Album");
    origin.fill(source, "Album");
    let bytes = origin.backup();
    let mut steps = Vec::new();
    {
        let mut computer = Computer::new();
        computer.confirm(&bytes);
        computer.start_with(&mut |step| { steps.push(step.to_owned()); Ok(()) }).unwrap();
    }
    assert!(steps.len() > 30 && ["copy", "copy list", "applying", EVENTS, "collections", "settings", "verify", "preferences", "commit"].iter().all(|step| steps.iter().any(|seen| seen == step)), "{steps:?}");
    for (index, name) in steps.iter().enumerate() {
        for power_cut in [false, true] {
            let mut computer = Computer::new();
            let source = computer.add_music("elsewhere", "Mine");
            computer.fill(source, "Mine");
            let before = computer.everything();
            computer.confirm(&bytes);
            let mut seen = 0;
            let error = if power_cut { POWER_CUT } else { "BACKUP_WRITE_FAILED" };
            let result = computer.start_with(&mut |_| { seen += 1; if seen == index + 1 { Err(error.into()) } else { Ok(()) } });
            if power_cut {
                assert_eq!(result.unwrap_err(), POWER_CUT);
                let journal = computer.start().unwrap().unwrap();
                // Cut before anything was replaced: the restore simply runs now.
                let started = index > steps.iter().position(|step| step == "applying").unwrap();
                assert_eq!(journal.phase, if started { Phase::RolledBack } else { Phase::Committed }, "{name}");
                if !started { continue; }
                assert_eq!(journal.reason.as_deref(), Some("BACKUP_INTERRUPTED"));
            } else {
                let journal = result.unwrap().unwrap();
                assert!(matches!(journal.phase, Phase::Refused | Phase::RolledBack), "{name}");
                assert_eq!(journal.reason.as_deref(), Some("BACKUP_WRITE_FAILED"));
            }
            assert_eq!(computer.everything(), before, "step {index} {name}, power cut {power_cut}");
            assert!(computer.start().unwrap().is_none(), "it is not tried again by itself");
            // And it can be asked again.
            computer.confirm(&bytes);
            assert_eq!(computer.start().unwrap().unwrap().phase, Phase::Committed);
        }
    }
}

#[test]
fn a_cut_while_undoing_goes_back_to_the_restored_data() {
    let mut origin = Computer::new();
    let source = origin.add_music("music", "Album");
    origin.fill(source, "Album");
    let mut computer = Computer::new();
    computer.confirm(&origin.backup());
    computer.start().unwrap();
    let restored = computer.everything();
    arm_undo(&computer.dir()).unwrap();
    assert_eq!(computer.start_with(&mut |step| if step == "collections" { Err(POWER_CUT.into()) } else { Ok(()) }).unwrap_err(), POWER_CUT);
    assert_eq!(computer.start().unwrap().unwrap().phase, Phase::RolledBack);
    assert_eq!(computer.everything(), restored);
    // Still possible.
    arm_undo(&computer.dir()).unwrap();
    assert_eq!(computer.start().unwrap().unwrap().phase, Phase::Committed);
    assert!(!computer.dir().join("favorites.json").exists());
}

#[test]
fn a_damaged_copy_of_the_previous_data_never_opens_the_profile() {
    let mut computer = Computer::new();
    let source = computer.add_music("music", "Album");
    computer.fill(source, "Album");
    computer.confirm(&computer.backup());
    assert!(computer.start_with(&mut |step| if step == "verify" { Err(POWER_CUT.into()) } else { Ok(()) }).is_err());
    let generation = read_journal(&computer.dir()).unwrap().unwrap().generation.unwrap();
    std::fs::write(computer.dir().join(STATE_DIR).join(generation).join("playlists.json"), "{}").unwrap();
    let mut config = computer.config.clone();
    assert_eq!(at_startup(&computer.dir(), &computer.catalog, &mut config).unwrap_err(), RECOVERY_REQUIRED);
}

#[test]
fn an_empty_profile_receives_everything_and_recognizes_the_music_only_with_proof() {
    let mut origin = Computer::new();
    let source = origin.add_music("music", "Album");
    origin.fill(source, "Album");
    let bytes = origin.backup();

    let mut other = Computer::new();
    // The numbers of the other library mean something else here.
    let decoy = other.add_music("decoy", "Decoy");
    assert_eq!(decoy, source);
    let inspection = other.confirm(&bytes);
    assert!(!inspection.same_library);
    assert_eq!(inspection.summary.components.iter().find(|part| part.id == "ListeningEvents").unwrap().items, Some(2));
    assert_eq!(other.start().unwrap().unwrap().phase, Phase::Committed);
    assert!(other.uris().iter().all(|uri| uri.starts_with(UNRESOLVED_LOCAL)), "{:?}", other.uris());
    assert_eq!(other.shelf(), Err("unresolved"));
    let favorites = other.json("favorites.json");
    assert_eq!((favorites[0]["exists"].as_bool(), favorites[1]["exists"].as_bool()), (Some(false), Some(false)));
    assert!(favorites[1]["path_or_key"].as_str().unwrap().starts_with(UNRESOLVED_PLEX), "a number of another server");
    // The sources with an account of their own need nothing.
    assert_eq!(other.json("playlists.json")["playlists"][0]["items"][1]["media_locator"]["song_id"], "song-1");
    let now = || status(&other.dir(), &other.catalog).unwrap();
    assert_eq!((now().waiting, now().found), (6, 0));
    search(&other.dir(), &other.catalog).unwrap();
    assert_eq!(now().found, 0, "nothing here has a proof");

    // The same paths and sizes with another content prove nothing.
    let fake = other.add_music("fake", "Album");
    let path = other.home.path().join("fake/Album");
    for file in std::fs::read_dir(&path).unwrap().flatten() {
        let mut content = std::fs::read(file.path()).unwrap();
        let last = content.len() - 1; content[last] ^= 1;
        std::fs::write(file.path(), content).unwrap();
    }
    Catalog::open(other.catalog.database_path()).unwrap().rebuild_source(fake).unwrap();
    search(&other.dir(), &other.catalog).unwrap();
    assert_eq!(status(&other.dir(), &other.catalog).unwrap().found, 0);

    // The real music, in a folder with another name.
    let real = other.add_music("another/place", "Album");
    search(&other.dir(), &other.catalog).unwrap();
    assert_eq!(status(&other.dir(), &other.catalog).unwrap().found, 5);
    assert!(other.uris()[0].starts_with(UNRESOLVED_LOCAL), "only at the next start");
    other.config.plex_server_id = Some("server-1".into());
    other.config.save_to_path(&other.dir().join("config.json")).unwrap();
    // A cut in the middle changes nothing.
    let before = other.everything();
    assert!(other.start_with(&mut |step| if step == "collections" { Err(POWER_CUT.into()) } else { Ok(()) }).is_err());
    assert_eq!(other.start().unwrap().unwrap().phase, Phase::RolledBack);
    assert_eq!(other.everything(), before);
    search(&other.dir(), &other.catalog).unwrap();
    let journal = other.start().unwrap().unwrap();
    assert_eq!((journal.kind, journal.phase, journal.relinked), (Kind::Relink, Phase::Committed, 6));
    let id = other.album(real);
    assert_eq!(other.uris(), [format!("sqlite-album://{id}"), other.uri(real, "Album", 1), other.uri(real, "Album", 2), other.uri(real, "Album", 3)]);
    assert_eq!(other.shelf(), Ok(id));
    assert_eq!(other.json("favorites.json")[1]["path_or_key"], "42");
    assert_eq!(status(&other.dir(), &other.catalog).unwrap().waiting, 0);
    // The restore can still be undone.
    arm_undo(&other.dir()).unwrap();
    other.start().unwrap();
    assert!(!other.dir().join("playlists.json").exists() && other.shelf().is_err());
}

#[test]
fn two_copies_of_the_same_music_are_not_chosen_between() {
    let mut origin = Computer::new();
    let source = origin.add_music("music", "Album");
    origin.fill(source, "Album");
    let mut other = Computer::new();
    other.add_music("first", "Album");
    other.add_music("second", "Album");
    other.confirm(&origin.backup());
    other.start().unwrap();
    search(&other.dir(), &other.catalog).unwrap();
    assert_eq!(status(&other.dir(), &other.catalog).unwrap().found, 0);
}

#[test]
fn a_source_number_that_now_means_another_folder_is_not_trusted() {
    let mut computer = Computer::new();
    let source = computer.add_music("music", "Album");
    computer.fill(source, "Album");
    let bytes = computer.backup();
    // As after going back to an older copy of the catalog: the same catalog, another folder with the same number.
    rusqlite::Connection::open(computer.catalog.database_path()).unwrap().execute("UPDATE sources SET canonical_path=?1", [b"/somewhere/else".as_slice()]).unwrap();
    computer.confirm(&bytes);
    computer.start().unwrap();
    assert!(computer.uris().iter().all(|uri| uri.starts_with(UNRESOLVED_LOCAL)));
}

#[test]
fn an_unresolved_reference_keeps_its_proof_in_the_next_backup() {
    let mut origin = Computer::new();
    let source = origin.add_music("music", "Album");
    origin.fill(source, "Album");
    let mut middle = Computer::new();
    middle.confirm(&origin.backup());
    middle.start().unwrap();
    let mut last = Computer::new();
    let real = last.add_music("place", "Album");
    last.confirm(&middle.backup());
    last.start().unwrap();
    search(&last.dir(), &last.catalog).unwrap();
    assert_eq!(last.start().unwrap().unwrap().relinked, 5);
    assert_eq!(last.uris()[1], last.uri(real, "Album", 1));
}

#[test]
fn damaged_files_are_refused_before_anything_changes() {
    let mut computer = Computer::new();
    let source = computer.add_music("music", "Album");
    computer.fill(source, "Album");
    let bytes = computer.backup();
    let before = computer.everything();
    for cut in [0, 10, bytes.len() / 2, bytes.len() - 1] { assert!(stage(&computer.dir(), &computer.catalog, &bytes[..cut]).is_err()); }
    for position in [20, 60, bytes.len() / 2, bytes.len() - 5] {
        let mut damaged = bytes.clone(); damaged[position] ^= 0x20;
        assert!(stage(&computer.dir(), &computer.catalog, &damaged).is_err(), "{position}");
    }
    assert!(read_journal(&computer.dir()).unwrap().is_none());
    // The file waiting for the next start was changed.
    computer.confirm(&bytes);
    assert_eq!(stage(&computer.dir(), &computer.catalog, &bytes).unwrap_err(), "BACKUP_RESTORE_PENDING");
    let staged = computer.dir().join(STATE_DIR).join(STAGED);
    let mut damaged = bytes.clone(); *damaged.last_mut().unwrap() ^= 1;
    archive::write_private(&staged, &damaged, "staged").unwrap();
    let journal = computer.start().unwrap().unwrap();
    assert_eq!((journal.phase, journal.reason.as_deref()), (Phase::Refused, Some("BACKUP_STAGE_CHANGED")));
    assert_eq!(computer.everything(), before);
    // Given up before closing.
    computer.confirm(&bytes);
    cancel(&computer.dir()).unwrap();
    assert!(computer.start().unwrap().is_none());
    assert_eq!(computer.everything(), before);
}

#[test]
fn a_backup_of_the_first_format_replaces_only_what_it_has() {
    let mut old = Computer::new();
    let source = old.add_music("music", "Album");
    old.fill(source, "Album");
    for name in ["smart-playlists.json", "smart-playlists-jellyfin.json", "radio-favorites.json", "jellyfin-favorites.json", "headphones-v1.json"] { std::fs::remove_file(old.dir().join(name)).unwrap(); }
    let choices = r#"{"appearance":"dark","language":"en","interface_mode":"appliance"}"#;
    let bytes = archive::first_format_for_tests(&old.dir(), &old.catalog, &old.config, choices);
    let mut computer = Computer::new();
    let mine = computer.add_music("mine", "Mine");
    computer.fill(mine, "Mine");
    let kept = computer.json("radio-favorites.json");
    let kept_jellyfin = computer.json("smart-playlists-jellyfin.json");
    let inspection = computer.confirm(&bytes);
    assert_eq!(inspection.absent, [ComponentId::JellyfinFavorites, ComponentId::Headphones, ComponentId::SmartPlaylists, ComponentId::JellyfinSmartPlaylists, ComponentId::RadioFavorites]);
    assert_eq!(computer.start().unwrap().unwrap().phase, Phase::Committed);
    assert_eq!(computer.json("radio-favorites.json"), kept);
    assert_eq!(computer.json("smart-playlists-jellyfin.json"), kept_jellyfin);
    assert_eq!(computer.config.interface_mode, Some(crate::config::InterfaceMode::Appliance));
    // It says nothing about the library that wrote it: nothing is assumed.
    assert!(computer.uris().iter().all(|uri| uri.starts_with(UNRESOLVED_LOCAL)));
}

#[test]
fn a_file_that_this_computer_cannot_read_refuses_the_restore_and_stays() {
    let mut computer = Computer::new();
    let source = computer.add_music("music", "Album");
    computer.fill(source, "Album");
    let bytes = computer.backup();
    computer.write("headphones-v1.json", serde_json::json!({ "schema_version": 99 }));
    let before = computer.everything();
    computer.confirm(&bytes);
    let journal = computer.start().unwrap().unwrap();
    assert_eq!((journal.phase, journal.reason.as_deref()), (Phase::Refused, Some("BACKUP_HEADPHONES_RESTORE_FAILED")));
    assert_eq!(computer.everything(), before);
}

#[test]
fn saved_sessions_change_only_the_local_keys() {
    let raw = r#"{"version":1,"sessions":[{"albums":[{"keys":["[\"local\",\"sqlite-track://1/YQ\"]","[\"plex\",\"s\",\"k\"]","text"]}]}]}"#;
    let changed = quarantine_sessions(raw, &|uri| Some(format!("new:{uri}")));
    let value: serde_json::Value = serde_json::from_str(&changed).unwrap();
    assert_eq!(value["sessions"][0]["albums"][0]["keys"], serde_json::json!([r#"["local","new:sqlite-track://1/YQ"]"#, r#"["plex","s","k"]"#, "text"]));
    assert_eq!(quarantine_sessions("not json", &|_| None), "not json");
}

/// SONANTE_SMALL_DISK is a file system of a few hundred megabytes, such as a tmpfs in a user namespace.
#[test]
#[ignore = "needs a small file system"]
fn a_full_disk_refuses_the_restore_and_nothing_changes() {
    let Some(root) = std::env::var_os("SONANTE_SMALL_DISK").map(PathBuf::from) else { return };
    let mut computer = Computer::new_in(&root);
    let source = computer.add_music("music", "Album");
    computer.fill(source, "Album");
    let bytes = computer.backup();
    let before = computer.everything();
    computer.confirm(&bytes);
    let mut ballast = std::fs::File::create(root.join("ballast")).unwrap();
    let block = vec![7_u8; 1 << 20];
    while std::io::Write::write_all(&mut ballast, &block).is_ok() {}
    assert_eq!(computer.start().unwrap().unwrap().reason.as_deref(), Some("BACKUP_SPACE_INSUFFICIENT"));
    assert_eq!(computer.everything(), before);
    // The refusal was written, so the old request does not run by itself when there is room.
    assert_eq!(read_journal(&computer.dir()).unwrap().unwrap().phase, Phase::Refused);
    drop(ballast);
    std::fs::remove_file(root.join("ballast")).unwrap();
    assert!(computer.start().unwrap().is_none());
    assert_eq!(computer.everything(), before);
    computer.confirm(&bytes);
    assert_eq!(computer.start().unwrap().unwrap().phase, Phase::Committed);
}

/// With a copy of a real profile: SONANTE_REHEARSAL holds `profile/` and `catalog/catalog.sqlite3`. It prints counts only.
#[test]
#[ignore = "needs a copy of a real profile"]
fn rehearsal() {
    let Some(root) = std::env::var_os("SONANTE_REHEARSAL").map(PathBuf::from) else { return };
    let started = std::time::Instant::now();
    let mut lap = started;
    let mut say = |what: &str| { println!("{what}: {:?}", lap.elapsed()); lap = std::time::Instant::now(); };
    let open = |folder: &Path| Computer { home: tempfile::tempdir_in(folder).unwrap(), catalog: SqliteLibraryState::open(folder.join("catalog.sqlite3")).unwrap(), config: AppConfig { first_run: false, ..AppConfig::default() } };
    let fill = |computer: &Computer, from: Option<&Path>| {
        std::fs::create_dir(computer.dir()).unwrap();
        std::fs::set_permissions(computer.dir(), std::fs::Permissions::from_mode(0o700)).unwrap();
        for file in from.map(|from| std::fs::read_dir(from).unwrap()).into_iter().flatten().flatten() { if file.path().is_file() { std::fs::copy(file.path(), computer.dir().join(file.file_name())).unwrap(); } }
        computer.config.save_to_path(&computer.dir().join("config.json")).unwrap();
    };
    let mut same = open(&root.join("catalog"));
    fill(&same, Some(&root.join("profile")));
    say("open");
    let created = archive::create_archive(&same.dir(), &same.catalog, &same.config, CHOICES, &|_, _| {}).unwrap();
    println!("size {}, omitted {:?}, without proof {}", created.archive.len(), created.omitted, created.local_without_proof);
    say("create");
    let before = same.everything();
    changed(&mut same);
    let later = same.everything();
    let inspection = same.confirm(&created.archive);
    println!("{:?}\nabsent {:?}, same library {}, local {} proved {}", inspection.summary.components.iter().map(|part| (part.id.as_str(), part.items)).collect::<Vec<_>>(), inspection.absent, inspection.same_library, inspection.local_references, inspection.local_with_proof);
    say("inspect");
    println!("{:?}", same.start().unwrap().map(|journal| (journal.phase, journal.reason)));
    say("restore");
    let restored = same.everything();
    for (name, value) in &before { if !["config", "smart-playlists.json"].contains(&name.as_str()) && restored.get(name) != Some(value) { println!("different as bytes: {name} {} -> {}", value.len(), restored.get(name).map_or(0, String::len)); } }
    for (folder, data) in [("before", &before), ("after", &restored)] { std::fs::create_dir_all(root.join(folder)).unwrap(); for (name, value) in data { std::fs::write(root.join(folder).join(name), value).unwrap(); } }
    println!("waiting {}", status(&same.dir(), &same.catalog).unwrap().waiting);
    arm_undo(&same.dir()).unwrap();
    same.start().unwrap();
    assert_eq!(same.everything(), later);
    say("undo");
    // Another library that has the same music.
    let mut other = open(&root.join("other"));
    fill(&other, None);
    let inspection = other.confirm(&created.archive);
    assert!(!inspection.same_library);
    println!("{:?}", other.start().unwrap().map(|journal| (journal.phase, journal.reason)));
    println!("other: waiting {}", status(&other.dir(), &other.catalog).unwrap().waiting);
    say("other restore");
    search(&other.dir(), &other.catalog).unwrap();
    println!("other: found {}", status(&other.dir(), &other.catalog).unwrap().found);
    say("search");
    println!("{:?}", other.start().unwrap().map(|journal| (journal.phase, journal.relinked)));
    println!("other: waiting {}", status(&other.dir(), &other.catalog).unwrap().waiting);
    say("relink");
}
