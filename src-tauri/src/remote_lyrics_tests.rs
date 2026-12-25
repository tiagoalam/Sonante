use super::*;
use crate::online_lyrics::LyricsRecord;

fn status(title: &str, artist: &str, album: &str, duration: f64) -> PlaybackStatus {
    serde_json::from_value(json!({"snapshot_consistent":true,"state":"play","elapsed":1.0,"duration":duration,
        "audio_format":"","current_media":{"kind":"local","uri":"sqlite-track://x","queue_index":0},"title":title,"artist":artist,
        "album":album,"thumb":"","plex_image":null,"volume":{"value":34,"muted":false,"writable":true,"available":true,"backend":"pipewire"},"is_updating":false})).unwrap()
}

fn record(id: u64) -> LyricsRecord {
    LyricsRecord {
        id,
        track_name: "Song".into(),
        artist_name: "Artist".into(),
        album_name: "Album".into(),
        duration: 180.0,
        instrumental: false,
        has_word_sync: false,
        plain_lyrics: Some("x".repeat(31_000)),
        synced_lyrics: None,
    }
}

fn kind(step: Step) -> String {
    match step {
        Step::Search => "search".into(),
        Step::Reply(value) => value["kind"].as_str().unwrap().into(),
    }
}

#[test]
fn the_version_chosen_on_the_pc_and_the_local_file_come_before_the_network() {
    let found = || Some(LocalLyricsLookup::Found { content: "[00:01.00]line".into() });
    let missing = || Some(LocalLyricsLookup::NotFound);
    let manual = || Ok(Some(LyricsChoice::Manual { record: record(7) }));
    assert_eq!(kind(decide(manual(), found(), true)), "chosen");
    assert_eq!(kind(decide(manual(), missing(), false)), "chosen", "what was saved needs no network");
    assert_eq!(kind(decide(Ok(None), found(), true)), "local");
    assert_eq!(kind(decide(Ok(None), missing(), true)), "search");
    assert_eq!(kind(decide(Ok(Some(LyricsChoice::Automatic)), None, true)), "search", "Plex has no sidecar");
    assert_eq!(kind(decide(Ok(Some(LyricsChoice::PreferLocal)), missing(), true)), "not_found");
    assert_eq!(kind(decide(Err(()), missing(), true)), "not_found", "an unreadable choice never searches");
    assert_eq!(kind(decide(Ok(None), Some(LocalLyricsLookup::ReadFailed { reason: "read_failed" }), true)), "read_error");
}

#[test]
fn nothing_is_searched_until_the_pc_says_it_may() {
    assert!(!online_allowed(), "unknown is not permission");
    assert_eq!(kind(decide(Ok(None), Some(LocalLyricsLookup::NotFound), online_allowed())), "not_found");
    set_lyrics_online_preference(false);
    assert!(!online_allowed());
    set_lyrics_online_preference(true);
    assert!(online_allowed());
    ONLINE.store(0, Ordering::Release);
}

#[test]
fn only_musical_metadata_reaches_the_search_and_the_key_matches_the_pc() {
    let query = Query::of(&status("  Song  Two ", "ARTIST", "Album", 179.6)).unwrap();
    assert_eq!(query.cache_key(), r#"["song two","artist","album",180]"#);
    for (title, artist) in [("", "a"), ("t", " "), ("/home/me/t.flac", "a"), ("t", "http://x/y"), ("C:\\x", "a"), ("t?token=1", "a")] {
        assert!(Query::of(&status(title, artist, "", 10.0)).is_none(), "{title} {artist}");
    }
    let unsafe_album = Query::of(&status("t", "a", "file:///x", 0.0)).unwrap();
    assert_eq!((unsafe_album.album.as_str(), unsafe_album.duration), ("", None));
}

#[test]
fn the_reply_and_the_number_of_requests_are_limited() {
    let query = Query::of(&status("Song", "Artist", "Album", 180.0)).unwrap();
    let value = online_reply(LookupReply::Records { records: (1..=20).map(record).collect(), persisted: false }, &query);
    assert!(value.to_string().len() <= MAX_REPLY);
    assert!(!value["records"].as_array().unwrap().is_empty() && value["records"].as_array().unwrap().len() < 20);
    assert_eq!(online_reply(LookupReply::Offline, &query)["kind"], "offline");

    let mut recent = Vec::new();
    let start = Instant::now();
    assert!((0..REQUESTS_PER_MINUTE).all(|_| admit(&mut recent, start)));
    assert!(!admit(&mut recent, start));
    assert!(admit(&mut recent, start + Duration::from_secs(61)));
}
