//! Every source, through the real writers, into a backup and back.
use super::*;
use crate::audio::{MediaLocator, TrackMetadata};
use crate::favorites::FavoriteAlbum;
use crate::listening_history::{self, HistoryEntry, HistoryFile, HistoryStore};
use crate::playlists::{NewPlaylistItem, PlaylistItemMetadata, PlaylistStore};
use std::os::unix::fs::PermissionsExt;
use tempfile::TempDir;

const PREFERENCES: &str = r#"{"appearance":"dark","language":"en","interface_mode":"desktop"}"#;

struct Profile { dir: TempDir, catalog: crate::sqlite_library::SqliteLibraryState, config: crate::config::AppConfig }
impl Profile {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let db = dir.path().join("catalog/catalog.sqlite3");
        std::fs::create_dir_all(db.parent().unwrap()).unwrap();
        let catalog = crate::sqlite_library::SqliteLibraryState::open(db).unwrap();
        Self { dir, catalog, config: crate::config::AppConfig::default() }
    }
    fn path(&self, name: &str) -> std::path::PathBuf { self.dir.path().join(name) }
    fn write(&self, name: &str, bytes: &[u8]) { write_private(&self.path(name), bytes, name).unwrap(); }
    fn playlists(&self) -> PlaylistStore { PlaylistStore::new(self.path("playlists.json")) }
    fn add_playlist(&self, name: &str, locators: Vec<MediaLocator>) {
        let items = locators.into_iter().enumerate().map(|(i, media_locator)| NewPlaylistItem {
            media_locator, metadata: PlaylistItemMetadata { title: format!("Track {i}"), artist: "Artist".into(), album: "Album".into(), duration: Some(60.) },
        }).collect();
        self.playlists().create_with_items(name, items).unwrap();
    }
    fn write_history(&self, locators: Vec<MediaLocator>) {
        self.write("listening-history.json", &serde_json::to_vec(&HistoryFile { version: 1, enabled: true, entries: locators.into_iter().map(entry).collect() }).unwrap());
    }
    fn write_events(&self, locators: Vec<MediaLocator>) {
        for locator in locators { listening_history::record_event_for_test(&self.path("listening-events.sqlite"), &entry(locator)); }
    }
    fn restore(&mut self, archive: &[u8]) {
        let parsed = parse(archive).unwrap();
        validate_components(&parsed).unwrap();
        apply_recovery_components(self.dir.path(), &self.catalog, &mut self.config, &parsed).unwrap();
        verify_active(self.dir.path(), &self.catalog).unwrap();
    }
}
fn entry(locator: MediaLocator) -> HistoryEntry {
    let track = TrackMetadata { title: "Track".into(), artist: "Artist".into(), album: "Album".into(), thumb: None, plex_image: None, media_locator: Some(locator), uri: String::new(), duration: Some(60.) };
    let track = listening_history::sanitize_for_backup(&track).unwrap();
    HistoryEntry { id: listening_history::identity(&track), played_at: 1_700_000_000_000, track }
}
fn sources() -> Vec<(&'static str, MediaLocator)> {
    let account = Some("a".repeat(64));
    vec![
        ("local", MediaLocator::Local { uri: "Artist/Album/01.flac".into() }),
        ("plex", MediaLocator::Plex { server_id: "server-1".into(), part_key: "/library/parts/7/1/file.flac".into(), rating_key: Some("7".into()), file_path: None }),
        ("subsonic", MediaLocator::Navidrome { connection_id: "session".into(), song_id: "song-1".into(), account_id: account.clone() }),
        ("jellyfin", MediaLocator::Jellyfin { connection_id: "session".into(), song_id: "0123456789abcdef".repeat(2), account_id: account }),
    ]
}

#[test]
fn every_source_goes_into_the_backup_and_comes_back() {
    let mut failures = Vec::new();
    for (name, locator) in sources() {
        for store in ["playlists", "recent", "events"] {
            let source = Profile::new();
            match store {
                "playlists" => source.add_playlist("Mine", vec![locator.clone()]),
                "recent" => source.write_history(vec![locator.clone()]),
                _ => source.write_events(vec![locator.clone()]),
            }
            match create_archive(source.dir.path(), &source.catalog, &source.config, PREFERENCES) {
                Err(error) => failures.push(format!("{name}/{store}: {error}")),
                Ok(backup) => {
                    assert_eq!(backup.omitted, []);
                    let mut target = Profile::new();
                    target.restore(&backup.archive);
                    let expected = entry(locator.clone()).track.media_locator.unwrap();
                    let back = match store {
                        "playlists" => target.playlists().list().unwrap()[0].items[0].media_locator.clone(),
                        "recent" => serde_json::from_slice::<HistoryFile>(&HistoryStore::portable_snapshot(&target.path("listening-history.json")).unwrap().0).unwrap().entries[0].track.media_locator.clone().unwrap(),
                        _ => listening_history::recent_events_for_test(&target.path("listening-events.sqlite"))[0].track.media_locator.clone().unwrap(),
                    };
                    if back != expected { failures.push(format!("{name}/{store}: came back as {back:?}")); }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

fn favorites_json(rows: &[(&str, &str, &str)]) -> Vec<u8> {
    serde_json::to_vec(&rows.iter().map(|(id, source, path)| serde_json::json!({ "id": id, "source": source, "title": "Album", "artist": "Artist", "path_or_key": path })).collect::<Vec<_>>()).unwrap()
}
fn account_favorites(title: &str) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({ "version": 1, "accounts": { "a".repeat(64): [
        { "id": "0123456789abcdef".repeat(2), "title": title, "artist": "Artist", "year": 1999, "cover_id": null, "song_count": 9 }] } })).unwrap()
}
fn headphones_json() -> Vec<u8> {
    let mut document = crate::headphones::store::Document::default();
    let library = crate::headphones::data::Library::new().unwrap();
    document.apply(crate::headphones::store::Edit::AddNamed { name: "Travel".into(), tune_name: "Mine".into(), document: None }, &library).unwrap();
    serde_json::to_vec(&document).unwrap()
}
fn create(profile: &Profile) -> CreatedBackup { create_archive(profile.dir.path(), &profile.catalog, &profile.config, PREFERENCES).unwrap() }
fn omitted(backup: &CreatedBackup) -> Vec<(ComponentId, OmissionReason, Option<u64>)> { backup.omitted.iter().map(|o| (o.id, o.reason, o.items)).collect() }

#[test]
fn favorites_of_every_source_and_the_headphones_come_back() {
    let source = Profile::new();
    source.write("favorites.json", &favorites_json(&[("album-1", "local", "Artist/What is this? #1"), ("42", "plex", "/library/metadata/42")]));
    source.write("navidrome-favorites.json", &account_favorites("Subsonic album"));
    source.write("jellyfin-favorites.json", &account_favorites("Jellyfin album"));
    source.write("headphones-v1.json", &headphones_json());
    let backup = create(&source);
    assert_eq!(backup.omitted, []);
    let mut target = Profile::new();
    target.restore(&backup.archive);
    let favorites: Vec<FavoriteAlbum> = serde_json::from_slice(&FavoriteAlbum::portable_snapshot(&target.path("favorites.json")).unwrap().0).unwrap();
    assert_eq!(favorites.iter().map(|f| f.path_or_key.as_str()).collect::<Vec<_>>(), ["Artist/What is this? #1", "/library/metadata/42"]);
    for (name, title) in [("navidrome-favorites.json", "Subsonic album"), ("jellyfin-favorites.json", "Jellyfin album"), ("headphones-v1.json", "Travel")] {
        assert!(std::fs::read_to_string(target.path(name)).unwrap().contains(title), "{name}");
    }
    // The same archive holds again, so nothing was lost on the way.
    assert_eq!(create(&target).omitted, []);
}

#[test]
fn an_item_that_cannot_go_in_stays_out_alone_and_is_reported() {
    let source = Profile::new();
    let good = MediaLocator::Local { uri: "Artist/Album/Who? #2.flac".into() };
    let address = MediaLocator::Local { uri: "http://host/stream".into() };
    source.add_playlist("Mine", vec![good.clone(), address, sources()[2].1.clone()]);
    source.write_history(vec![sources()[1].1.clone(), sources()[3].1.clone()]);
    let mut history: HistoryFile = serde_json::from_slice(&std::fs::read(source.path("listening-history.json")).unwrap()).unwrap();
    history.entries[0].track.title = "x?token=PRIVATE_VALUE".into();
    source.write("listening-history.json", &serde_json::to_vec(&history).unwrap());
    let events = source.path("listening-events.sqlite");
    source.write_events(vec![sources()[2].1.clone(), sources()[3].1.clone()]);
    let mut bad = entry(sources()[1].1.clone());
    bad.track.title = "x?token=PRIVATE_VALUE".into();
    for _ in 0..2 { listening_history::record_event_for_test(&events, &bad); }
    source.write("favorites.json", &favorites_json(&[("album-1", "local", "Artist/Album"), ("42", "plex", "/library/metadata/42?X-Plex-Token=PRIVATE_VALUE")]));

    let backup = create(&source);
    assert_eq!(omitted(&backup), [
        (ComponentId::Favorites, OmissionReason::Unsafe, Some(1)), (ComponentId::Playlists, OmissionReason::Unsafe, Some(1)),
        (ComponentId::RecentTracks, OmissionReason::Unsafe, Some(1)), (ComponentId::ListeningEvents, OmissionReason::Unsafe, Some(2)),
    ]);
    assert!(!backup.archive.windows(13).any(|part| part == b"PRIVATE_VALUE"));
    let mut target = Profile::new();
    target.restore(&backup.archive);
    let items = target.playlists().list().unwrap().remove(0).items;
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].media_locator, good);
    assert_eq!(listening_history::recent_events_for_test(&target.path("listening-events.sqlite")).len(), 2);
    // What is on this computer was only read.
    assert_eq!(source.playlists().list().unwrap()[0].items.len(), 3);
    assert_eq!(listening_history::recent_events_for_test(&events).len(), 4);
}

#[test]
fn a_part_that_cannot_be_read_does_not_take_the_others_and_blocks_only_a_replacement() {
    let source = Profile::new();
    source.add_playlist("Mine", vec![sources()[2].1.clone()]);
    source.write("jellyfin-favorites.json", b"{broken");
    source.write("headphones-v1.json", br#"{"schema_version":99}"#);
    source.write("listening-events.sqlite", b"not a database");
    let backup = create(&source);
    assert_eq!(omitted(&backup), [
        (ComponentId::ListeningEvents, OmissionReason::Unreadable, None), (ComponentId::JellyfinFavorites, OmissionReason::Unreadable, None),
        (ComponentId::Headphones, OmissionReason::Unreadable, None),
    ]);
    assert_eq!(serde_json::to_value(&backup.omitted[2]).unwrap(), serde_json::json!({ "id": "headphones", "title": "Meus fones", "reason": "unreadable", "items": null }));
    assert!(component(&parse(&backup.archive).unwrap(), ComponentId::Playlists).is_some());
    // Replacing this profile would need a complete way back.
    let digest = stage_archive(source.dir.path(), &backup.archive).unwrap().digest;
    assert_eq!(arm_restore(source.dir.path(), &source.catalog, &source.config, PREFERENCES, &digest).unwrap_err(), "BACKUP_RECOVERY_INCOMPLETE");
    assert!(!source.path("backup-restore-v1/restore-journal.json").exists());
}

#[test]
fn passwords_and_tokens_of_the_sources_never_enter() {
    let mut source = Profile::new();
    source.config.plex_token = "PLEX_SECRET_VALUE".into();
    source.config.plex_url = "http://192.0.2.9:32400".into();
    for name in ["jellyfin.json", "navidrome.json", "navidrome-credentials.json", "config.json"] {
        source.write(name, br#"{"server":"http://host.example","username":"account-login","password":"SOURCE_SECRET_VALUE","token":"SOURCE_SECRET_VALUE"}"#);
    }
    for (index, (_, locator)) in sources().into_iter().enumerate() {
        source.add_playlist(&format!("P{index}"), vec![locator.clone()]);
        source.write_events(vec![locator]);
    }
    source.write("headphones-v1.json", &headphones_json());
    let backup = create(&source);
    assert_eq!(backup.omitted, []);
    for secret in ["PLEX_SECRET_VALUE", "SOURCE_SECRET_VALUE", "192.0.2.9", "host.example", "account-login"] {
        assert!(!backup.archive.windows(secret.len()).any(|part| part == secret.as_bytes()), "{secret}");
    }
}

#[test]
fn a_backup_of_an_earlier_version_still_comes_back() {
    let source = Profile::new();
    source.add_playlist("Mine", vec![sources()[0].1.clone(), sources()[1].1.clone()]);
    source.write_events(vec![sources()[1].1.clone(), sources()[2].1.clone()]);
    // Before 0.9.0 the reader only knew the Subsonic plays as "subsonic".
    rusqlite::Connection::open(source.path("listening-events.sqlite")).unwrap().execute("UPDATE track_snapshots SET source='subsonic' WHERE source='navidrome'", []).unwrap();
    let (components, _) = create_components(source.dir.path(), &source.catalog, &source.config, PREFERENCES).unwrap();
    assert_eq!(components.iter().map(|c| c.id).collect::<HashSet<_>>(), ALWAYS_PRESENT.into_iter().collect());
    let archive = encode_as(components, "0.8.9").unwrap();
    let mut target = Profile::new();
    target.restore(&archive);
    assert_eq!(target.playlists().list().unwrap()[0].items.len(), 2);
    assert_eq!(listening_history::recent_events_for_test(&target.path("listening-events.sqlite")).len(), 2);
}

#[test]
fn an_interrupted_restore_goes_back_even_with_headphones_and_jellyfin_favorites() {
    let mut profile = Profile::new();
    profile.config.save_to_path(&profile.path("config.json")).unwrap();
    profile.add_playlist("Before", vec![sources()[2].1.clone()]);
    profile.write("jellyfin-favorites.json", &account_favorites("Kept"));
    profile.write("headphones-v1.json", &headphones_json());
    let other = Profile::new();
    other.add_playlist("Other", vec![sources()[0].1.clone()]);
    let digest = stage_archive(profile.dir.path(), &create(&other).archive).unwrap().digest;
    arm_restore(profile.dir.path(), &profile.catalog, &profile.config, PREFERENCES, &digest).unwrap();
    let journal = profile.path("backup-restore-v1/restore-journal.json");
    let mut state: RestoreJournal = serde_json::from_slice(&std::fs::read(&journal).unwrap()).unwrap();
    state.state = "applying".into();
    write_private(&journal, &serde_json::to_vec(&state).unwrap(), "journal").unwrap();
    std::fs::copy(other.path("playlists.json"), profile.path("playlists.json")).unwrap();
    startup_restore(profile.dir.path(), &profile.catalog, &mut profile.config).unwrap();
    assert_eq!(profile.playlists().list().unwrap()[0].name, "Before");
    assert!(std::fs::read_to_string(profile.path("jellyfin-favorites.json")).unwrap().contains("Kept"));
}
