//! A small Jellyfin server on the loopback interface. No real server is used.
use super::*;
use std::io::{Read, Write};

static LIVE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
const SERVER: &str = "0123456789abcdef0123456789abcdef";
const USER: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const ALBUM: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const ARTIST: &str = "cccccccccccccccccccccccccccccccc";
const MUSIC: &str = "dddddddddddddddddddddddddddddddd";
const TOKEN: &str = "PRIVATETOKEN123";
fn song_id(n: usize) -> String { format!("{n:032x}") }

struct Request { method: String, path: String, query: std::collections::HashMap<String, String>, authorization: String, range: Option<String>, body: String }
type Reply = (u16, &'static str, Vec<u8>, Vec<String>);
struct Server { url: String, stop: Arc<AtomicBool>, seen: Arc<Mutex<Vec<String>>>, thread: Option<std::thread::JoinHandle<()>> }
impl Server {
    fn start(answer: impl Fn(&Request) -> Reply + Send + 'static) -> Self {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}/jelly/", listener.local_addr().unwrap());
        let (stop, seen) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(Vec::new())));
        let (ended, log) = (stop.clone(), seen.clone());
        let thread = std::thread::spawn(move || while !ended.load(Ordering::Acquire) {
            let Ok((mut stream, _)) = listener.accept() else { std::thread::sleep(std::time::Duration::from_millis(2)); continue; };
            stream.set_nonblocking(false).unwrap();
            stream.set_read_timeout(Some(std::time::Duration::from_secs(3))).unwrap();
            let mut head = Vec::new(); let mut byte = [0];
            while !head.ends_with(b"\r\n\r\n") { if stream.read(&mut byte).unwrap_or(0) != 1 { break; } head.push(byte[0]); }
            let head = String::from_utf8(head).unwrap();
            let header = |name: &str| head.lines().find_map(|line| line.split_once(": ").filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.to_owned()));
            let mut body = vec![0; header("content-length").map_or(0, |v| v.parse().unwrap())];
            stream.read_exact(&mut body).unwrap();
            let mut first = head.split_whitespace();
            let method = first.next().unwrap_or("").to_owned();
            let url = reqwest::Url::parse(&format!("http://fixture{}", first.next().unwrap_or("/"))).unwrap();
            let request = Request { method, path: url.path().to_owned(), query: url.query_pairs().into_owned().collect(),
                authorization: header("authorization").unwrap_or_default(), range: header("range"), body: String::from_utf8(body).unwrap() };
            log.lock().unwrap().push(format!("{} {}?{}", request.method, request.path, url.query().unwrap_or("")));
            let (status, mime, body, headers) = answer(&request);
            let _ = write!(stream, "HTTP/1.1 {status} Fixture\r\nContent-Type: {mime}\r\nContent-Length: {}\r\n{}Connection: close\r\n\r\n", body.len(), headers.iter().map(|h| format!("{h}\r\n")).collect::<String>());
            let _ = stream.write_all(&body);
        });
        Self { url, stop, seen, thread: Some(thread) }
    }
    fn seen(&self) -> Vec<String> { self.seen.lock().unwrap().clone() }
}
impl Drop for Server {
    fn drop(&mut self) { self.stop.store(true, Ordering::Release); let _ = self.thread.take().unwrap().join(); }
}
fn json(value: Value) -> Reply { (200, "application/json", value.to_string().into_bytes(), vec![]) }
fn fail(status: u16) -> Reply { (status, "text/plain", b"Error processing request. PRIVATE".to_vec(), vec![]) }
fn rows(rows: Vec<Value>, total: usize) -> Reply { json(serde_json::json!({"Items": rows, "TotalRecordCount": total, "StartIndex": 0})) }
fn album_row(id: &str, name: &str) -> Value {
    serde_json::json!({"Id": id, "Name": name, "Type": "MusicAlbum", "ProductionYear": 1995, "ChildCount": 13, "RecursiveItemCount": 12,
        "AlbumArtists": [{"Name": "Ana", "Id": ARTIST}, {"Name": "Bia", "Id": USER}], "ImageTags": {"Primary": "a1b2"}, "Path": "/private/music/album"})
}
fn song_row(n: usize, disc: Option<u32>, track: Option<u32>) -> Value {
    let mut row = serde_json::json!({"Id": song_id(n), "Name": format!("Faixa {n}"), "Type": "Audio", "Album": "Outro nome", "AlbumId": ALBUM,
        "AlbumPrimaryImageTag": "a1b2", "Artists": ["Ana", "Convidada"], "AlbumArtists": [{"Name": "Ana", "Id": ARTIST}], "RunTimeTicks": 2_524_133_330u64});
    if let Some(disc) = disc { row["ParentIndexNumber"] = disc.into(); }
    if let Some(track) = track { row["IndexNumber"] = track.into(); }
    row
}
/// The whole server: only `Authorization` opens it, as in version 12.
fn library(r: &Request) -> Reply {
    let path = r.path.strip_prefix("/jelly/").unwrap();
    if path == "System/Info/Public" { return json(serde_json::json!({"Id": SERVER, "Version": "12.4.0", "ProductName": "Jellyfin Server"})); }
    if path == "Users/AuthenticateByName" {
        assert_eq!(r.method, "POST");
        assert!(r.authorization.starts_with("MediaBrowser Client=\"Sonante\"") && !r.authorization.contains("Token"));
        let body: Value = serde_json::from_str(&r.body).unwrap();
        if body["Pw"] != "PRIVATE_PASSWORD" { return fail(401); }
        return json(serde_json::json!({"AccessToken": TOKEN, "ServerId": SERVER, "User": {"Id": USER, "Name": "pessoa"}}));
    }
    if !r.authorization.contains(&format!("Token=\"{TOKEN}\"")) { return fail(401); }
    let q = |key: &str| r.query.get(key).map(String::as_str).unwrap_or("");
    let page = |all: Vec<Value>| { let total = all.len(); let start = q("startIndex").parse().unwrap_or(0); let limit = q("limit").parse().unwrap_or(usize::MAX); rows(all.into_iter().skip(start).take(limit).collect(), total) };
    match path {
        "Sessions/Logout" => (204, "text/plain", vec![], vec![]),
        "UserViews" => rows(vec![serde_json::json!({"Id": MUSIC, "CollectionType": "music"}), serde_json::json!({"Id": SERVER, "CollectionType": "movies"})], 2),
        "Genres" => { assert_eq!(q("parentId"), MUSIC, "genres are empty outside a library"); page(vec![serde_json::json!({"Name": "Samba", "AlbumCount": 3}), serde_json::json!({"Name": "Vazio", "AlbumCount": 0}), serde_json::json!({"Name": "a|b", "AlbumCount": 1}), serde_json::json!({"Name": "Rock"})]) }
        "Years" => rows([2001, 1999, 1995, 1970].iter().map(|y| serde_json::json!({"Name": y.to_string()})).collect(), 478),
        "Artists/AlbumArtists" => page((0..1500).map(|n| serde_json::json!({"Id": song_id(n), "Name": if n == 7 { String::new() } else { format!("Artista {n}") }, "AlbumCount": 2})).collect()),
        "Items" => match q("includeItemTypes") {
            "Audio" if q("parentId") == ALBUM => page(vec![song_row(3, Some(2), Some(1)), song_row(9, None, None), song_row(2, None, Some(2)), song_row(1, Some(1), Some(1))]),
            "Audio" => page(vec![song_row(1, None, Some(1))]),
            "MusicArtist" => page(vec![serde_json::json!({"Id": ARTIST, "Name": "Ana", "Type": "MusicArtist"})]),
            _ => page((0..40).map(|n| {
                let mut row = album_row(&song_id(n + 100), &format!("Álbum {n}"));
                // As the real server does.
                if q("enableUserData") == "false" || !q("fields").contains("RecursiveItemCount") { row.as_object_mut().unwrap().remove("RecursiveItemCount"); }
                row
            }).collect()),
        },
        p if p == format!("Items/{ALBUM}") => json(album_row(ALBUM, "Da lata")),
        p if p == format!("Items/{ARTIST}") => json(serde_json::json!({"Id": ARTIST, "Name": "Ana", "Type": "MusicArtist"})),
        p if p == format!("Items/{}", song_id(1)) => { let mut row = song_row(1, None, Some(1)); row["Path"] = "/private/a.dsf".into();
            row["MediaSources"] = serde_json::json!([{"Container": "dsf", "Path": "/private/a.dsf", "Size": 56_803_685, "MediaStreams": [{"Type": "EmbeddedImage", "Codec": "mjpeg"}, {"Type": "Audio", "Codec": "dsd_lsbf_planar", "BitDepth": 8, "SampleRate": 352_800, "Channels": 2, "BitRate": 5_644_800}]}]); json(row) }
        p if p == format!("Items/{}/File", song_id(1)) => match r.range.as_deref() {
            Some("bytes=2-5") => (206, "audio/dsf", b"2345".to_vec(), vec!["Content-Range: bytes 2-5/10".into()]),
            _ => (200, "audio/dsf", b"0123456789".to_vec(), vec!["Accept-Ranges: bytes".into()]),
        },
        p if p.ends_with("/Images/Primary") => (200, "image/jpeg", b"\xff\xd8\xff\xe0fixture".to_vec(), vec![]),
        _ => fail(404),
    }
}
fn credentials(server: &str, user: &str, session: &str) -> Credentials {
    Credentials { connection_id: session.into(), server: server.into(), server_id: SERVER.into(), user_id: user.into(), username: "pessoa".into(), token: TOKEN.into(), device_id: "device".into() }
}
/// Puts a connection in place with the source turned on, and undoes both.
struct Active { _lock: tokio::sync::MutexGuard<'static, ()>, connection: Arc<Connection> }
impl Active {
    async fn open(c: Credentials) -> Self {
        let lock = LIVE.lock().await;
        crate::music_sources::test_enable_jellyfin(true);
        let connection = Connection::open(c, Some("12.4.0".into())).unwrap();
        *state().current.lock().unwrap() = Some(connection.clone());
        Self { _lock: lock, connection }
    }
}
impl Drop for Active {
    fn drop(&mut self) { *state().current.lock().unwrap() = None; self.connection.retire(); crate::music_sources::test_enable_jellyfin(false); }
}

#[tokio::test]
async fn signing_in_keeps_the_token_and_never_the_password() {
    let server = Server::start(library);
    let client = client().unwrap();
    let (c, version) = sign_in(&client, server.url.trim_end_matches('/'), " pessoa ", "PRIVATE_PASSWORD", "device".into()).await.unwrap();
    assert_eq!((c.token.as_str(), c.user_id.as_str(), c.server_id.as_str(), version.as_str()), (TOKEN, USER, SERVER, "12.4.0"));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("jellyfin.json");
    assert!(store::load(&path).unwrap().is_none());
    store::save(&path, Some(c.clone())).unwrap();
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    assert!(!std::fs::read_to_string(&path).unwrap().contains("PRIVATE_PASSWORD"));
    assert_eq!(store::load(&path).unwrap().unwrap().token, TOKEN);
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(store::load(&path).err().as_deref(), Some(STORAGE));
    let public = serde_json::to_string(&saved_status(Some(&c))).unwrap();
    assert!(!public.contains(TOKEN) && !public.contains(SERVER));
    api::logout(&client, &c).await.unwrap();
    assert!(server.seen().iter().all(|line| !line.contains(TOKEN) && !line.contains("PRIVATE")), "secrets never travel in an address");
}

#[tokio::test]
async fn each_connection_failure_has_its_own_code() {
    let attempt = |answer: fn(&Request) -> Reply| async move {
        let server = Server::start(answer);
        let result = sign_in(&client().unwrap(), &server.url, "pessoa", "errada", "device".into()).await.err().unwrap();
        (result, server.seen())
    };
    assert_eq!(attempt(library).await.0, AUTH);
    for (answer, code) in [
        ((|_| fail(404)) as fn(&Request) -> Reply, NOT_JELLYFIN),
        (|_| (200, "text/html", b"<html>".to_vec(), vec![]), NOT_JELLYFIN),
        (|_| json(serde_json::json!({"Id": SERVER, "Version": "10.8.13"})), UNSUPPORTED),
        (|_| (301, "text/plain", vec![], vec!["Location: https://other.invalid/".into()]), REDIRECT),
        (|_| fail(503), UNAVAILABLE),
        (|_| fail(429), RATE_LIMITED),
    ] {
        let (error, seen) = attempt(answer).await;
        assert_eq!(error, code);
        assert!(seen.iter().all(|line| line.starts_with("GET ")), "no password goes to an unconfirmed address");
    }
    // 403 is what a disabled account gets.
    let blocked = attempt(|r| if r.path.ends_with("ByName") { fail(403) } else { library(r) }).await.0;
    assert_eq!(blocked, PERMISSION);
    let gone = { let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap(); format!("http://{}/", listener.local_addr().unwrap()) };
    assert_eq!(sign_in(&client().unwrap(), &gone, "pessoa", "x", "device".into()).await.err().unwrap(), OFFLINE);
    for (server, user) in [("ftp://host/", "a"), ("host", "a"), ("http://user:pass@host/", "a"), ("http://host/?token=1", "a"), ("http://host/", " ")] {
        assert_eq!(sign_in(&client().unwrap(), server, user, "x", "device".into()).await.err().unwrap(), INVALID);
    }
}

#[tokio::test]
async fn collection_reads_pages_filters_and_orders_from_the_server() {
    let server = Server::start(library);
    let active = Active::open(credentials(&server.url, USER, "session")).await;
    let id = || "session".to_string();
    let first = jellyfin_albums(id(), String::new(), Sort::Recent, 0, None, None).await.unwrap();
    assert_eq!((first.albums.len(), first.more, first.total), (36, true, Some(40)));
    let album = &first.albums[0];
    assert_eq!((album.artist.as_str(), album.year, album.song_count), ("Ana, Bia", Some(1995), Some(12)), "pictures beside the tracks are not counted");
    assert_eq!(album.cover_id.as_deref(), Some(format!("{}.a1b2", song_id(100)).as_str()));
    let last = jellyfin_albums(id(), String::new(), Sort::Name, 36, None, None).await.unwrap();
    assert_eq!((last.albums.len(), last.more), (4, false));
    jellyfin_albums(id(), String::new(), Sort::Year, 0, Some(18), Some(Filter::Genre("R&B".into()))).await.unwrap();
    jellyfin_albums(id(), String::new(), Sort::Artist, 0, Some(18), Some(Filter::Years { from: 1994, to: 1995 })).await.unwrap();
    let seen = server.seen();
    assert!(seen[0].contains("sortBy=DateCreated%2CSortName&sortOrder=Descending%2CAscending"));
    assert!(seen[2].contains("genres=R%26B") && seen[2].contains("ProductionYear"));
    assert!(seen[3].contains("years=1994%2C1995") && seen[3].contains("AlbumArtist"));
    for (query, size, filter) in [("a", Some(36), Some(Filter::Genre("x".into()))), ("", Some(7), None), ("", None, Some(Filter::Genre("a|b".into()))), ("", None, Some(Filter::Years { from: 2, to: 1 }))] {
        assert_eq!(jellyfin_albums(id(), query.into(), Sort::Name, 0, size, filter).await.err().unwrap(), INVALID);
    }
    assert_eq!(jellyfin_artists(id()).await.unwrap().len(), 1499, "every page is read and an entry without a name is left out");
    let genres = jellyfin_genres(id()).await.unwrap().into_iter().map(|g| (g.name, g.album_count)).collect::<Vec<_>>();
    assert_eq!(genres, [("Rock".into(), None), ("Samba".into(), Some(3))]);
    assert_eq!(jellyfin_years(id(), None).await.unwrap(), [2000, 1990, 1970]);
    assert_eq!(jellyfin_years(id(), Some(1990)).await.unwrap(), [1999, 1995]);
    assert_eq!(jellyfin_years(id(), Some(1995)).await.unwrap_err(), INVALID);
    let found = jellyfin_search(id(), "ana".into()).await.unwrap();
    assert_eq!((found.artists.len(), found.albums.len(), found.songs.len()), (1, 21, 1));
    assert!(found.albums.iter().all(|a| a.song_count == Some(12)));
    assert_eq!(found.songs[0].album_id.as_deref(), Some(ALBUM));
    let artist = jellyfin_artist(id(), ARTIST.into()).await.unwrap();
    assert_eq!((artist.artist.name.as_str(), artist.albums.len()), ("Ana", 40));
    let explore = jellyfin_explore(id()).await.unwrap();
    assert!(artist.albums.iter().chain(&explore.suggested).chain(&explore.added).all(|a| a.song_count == Some(12)));
    assert_eq!((explore.suggested.len(), explore.added.len()), (18, 18));
    assert!(server.seen().iter().all(|line| line.starts_with("GET ")), "browsing never writes to the server");
    drop(active);
    assert_eq!(jellyfin_artists(id()).await.unwrap_err(), CHANGED);
}

#[tokio::test]
async fn an_opened_album_plays_the_original_file_through_the_local_address() {
    let server = Server::start(library);
    let active = Active::open(credentials(&server.url, USER, "session")).await;
    let id = || "session".to_string();
    assert_eq!(queue(&active.connection, ALBUM, 0).unwrap_err(), "JELLYFIN_DETAILS_EXPIRED");
    let album = jellyfin_album(id(), ALBUM.into()).await.unwrap();
    let order = album.songs.iter().map(|s| (s.disc, s.track)).collect::<Vec<_>>();
    assert_eq!(order, [(1, 1), (1, 2), (1, 0), (2, 1)], "a track without a number goes last in its disc");
    assert!(album.songs.iter().all(|s| s.album == "Da lata" && s.artist == "Ana, Convidada" && s.duration == Some(252.413333)));
    assert!(!serde_json::to_string(&album).unwrap().contains("/private"));
    let (tracks, uris) = queue(&active.connection, ALBUM, 3).unwrap();
    assert_eq!((tracks.len(), uris.len()), (4, 4));
    assert!(queue(&active.connection, ALBUM, 4).is_err());
    for secret in [TOKEN, server.url.as_str(), "pessoa"] { assert!(uris.iter().all(|uri| !uri.contains(secret)) && !serde_json::to_string(&tracks).unwrap().contains(secret)); }
    let http = client().unwrap();
    let whole = http.get(&uris[0]).send().await.unwrap();
    assert_eq!((whole.status().as_u16(), whole.headers()["content-type"].to_str().unwrap().to_owned()), (200, "audio/dsf".into()));
    assert_eq!(whole.bytes().await.unwrap().as_ref(), b"0123456789");
    let part = http.get(&uris[0]).header("Range", "bytes=2-5").send().await.unwrap();
    assert_eq!((part.status().as_u16(), part.headers()["content-range"].to_str().unwrap().to_owned()), (206, "bytes 2-5/10".into()));
    assert_eq!(part.bytes().await.unwrap().as_ref(), b"2345");
    assert_eq!(http.get(&uris[1]).send().await.unwrap().status().as_u16(), 502, "a file the server does not have is a failed track");
    assert!(server.seen().iter().any(|line| line.starts_with(&format!("GET /jelly/Items/{}/File", song_id(1)))));
    assert!(server.seen().iter().all(|line| !line.contains("/stream") && !line.contains("ranscod")), "nothing may be converted");
    let file = jellyfin_song_file(id(), song_id(1)).await.unwrap();
    assert_eq!((file.container.as_deref(), file.sample_rate, file.bit_depth, file.channels, file.bitrate_kbps, file.size), (Some("DSF"), Some(2_822_400), None, Some(2), Some(5645), Some(56_803_685)));
    let navigation = jellyfin_player_navigation(id(), song_id(1)).await.unwrap();
    assert_eq!((navigation.album_id.as_str(), navigation.artist_id.as_deref()), (ALBUM, Some(ARTIST)));
    let cover = jellyfin_song_cover_id(id(), song_id(1)).await.unwrap().unwrap();
    assert!(jellyfin_cover(id(), cover).await.unwrap().starts_with("data:image/jpeg;base64,"));
    for bad in ["../x.a1", ALBUM, "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb.a1&x=1"] { assert_eq!(jellyfin_cover(id(), bad.into()).await.unwrap_err(), INVALID); }
}

fn track(session: &str, account: &str, song: &str) -> TrackMetadata {
    TrackMetadata { title: "Faixa".into(), artist: "Ana".into(), album: "Álbum".into(), uri: String::new(), thumb: None, plex_image: None, duration: Some(60.),
        media_locator: Some(MediaLocator::Jellyfin { connection_id: session.into(), song_id: song.into(), account_id: Some(account.into()) }) }
}

#[tokio::test]
async fn saved_tracks_follow_the_account_and_a_missing_one_is_told_apart_from_an_offline_server() {
    let server = Server::start(library);
    let active = Active::open(credentials(&server.url, USER, "new")).await;
    let account = scope(&active.connection.credentials);
    assert_eq!(account, scope(&credentials("https://moved.invalid/", USER, "old")), "moving the server keeps the account");
    let other = scope(&credentials(&server.url, ARTIST, "new"));
    assert_ne!(account, other);

    let mut tracks = vec![track("old", &account, &song_id(1)), track("old", &account, &song_id(2))];
    let saved = storage_locator(tracks[0].media_locator.as_ref().unwrap()).unwrap();
    let text = serde_json::to_string(&saved).unwrap();
    assert!(text.contains("\"kind\":\"jellyfin\"") && !text.contains("old") && !text.contains(TOKEN));
    bind_tracks(&mut tracks).unwrap();
    assert!(tracks.iter().all(|t| matches!(&t.media_locator, Some(MediaLocator::Jellyfin { connection_id, .. }) if connection_id == "new")));
    let result = with_bound_tracks(tracks.clone(), |tracks| { assert!(state().current.try_lock().is_err(), "the session is held through the queue effect"); Ok(tracks.len()) });
    assert_eq!(result.unwrap(), 2);
    assert!(with_bound_tracks::<()>(vec![track("old", &account, &song_id(1))], |_| panic!("a retired session reached the queue")).is_err());
    let mut mixed = vec![track("old", &account, &song_id(1)), track("old", &other, &song_id(1))];
    assert_eq!(bind_tracks(&mut mixed).unwrap_err(), CHANGED);
    assert_eq!(mixed[0].media_locator, track("old", &account, &song_id(1)).media_locator, "a refused queue is not half changed");
    assert!(storage_locator(&MediaLocator::Jellyfin { connection_id: String::new(), song_id: "../x".into(), account_id: Some(account.clone()) }).is_none());

    let (uri, locator) = resolve_saved(&saved).await.unwrap();
    assert!(uri.starts_with("http://127.0.0.1:"));
    assert_eq!(resolve("new", &song_id(1)).unwrap(), uri);
    assert!(matches!(locator, MediaLocator::Jellyfin { connection_id, .. } if connection_id == "new"));
    let missing = track("new", &account, &song_id(77)).media_locator.unwrap();
    let error = available(&missing).await.unwrap_err();
    assert_eq!(error, DATA_NOT_FOUND);
    assert!(crate::is_individual_media_unavailable(&error), "it is marked and skipped");
    drop(server);
    let error = available(&saved).await.unwrap_err();
    assert_eq!(error, OFFLINE);
    assert!(!crate::is_individual_media_unavailable(&error), "a server that is off is not a missing track");
}

#[tokio::test]
async fn an_ended_session_is_not_reported_as_a_wrong_password() {
    let server = Server::start(library);
    let mut c = credentials(&server.url, USER, "session");
    c.token = "REVOKED".into();
    let active = Active::open(c).await;
    assert_eq!(jellyfin_artists("session".into()).await.unwrap_err(), SESSION);
    assert_eq!(active.connection.client.get(active.connection.stream(&song_id(1)).unwrap()).send().await.unwrap().status().as_u16(), 502);
}

#[test]
fn sparse_items_are_shown_and_impossible_ones_refused() {
    let album = api::album(&serde_json::json!({"Id": ALBUM, "Name": "Sem nada", "Type": "MusicAlbum", "ProductionYear": 0})).unwrap();
    assert_eq!((album.artist.as_str(), album.artist_id, album.year, album.cover_id, album.song_count), ("", None, None, None, None));
    let song = api::song(&serde_json::json!({"Id": ALBUM, "Name": "Faixa", "Type": "Audio"})).unwrap();
    assert_eq!((song.disc, song.track, song.duration), (1, 0, None));
    for bad in [serde_json::json!({"Id": "x", "Name": "A", "Type": "MusicAlbum"}), serde_json::json!({"Id": ALBUM, "Name": "", "Type": "MusicAlbum"}), serde_json::json!({"Id": ALBUM, "Name": "A", "Type": "Movie"})] {
        assert!(api::album(&bad).is_err());
    }
    assert!(api::page(&serde_json::json!({}), 10).is_err() && api::page(&serde_json::json!({"Items": null, "TotalRecordCount": 0}), 10).is_err());
    assert_eq!(api::song_file(&serde_json::json!({})), SongFile::default());
}

#[test]
fn favorites_are_kept_apart_by_account_and_travel_in_the_portable_backup() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FAVORITES);
    let account = scope(&credentials("http://host/", USER, "a"));
    let album = api::album(&album_row(ALBUM, "Da lata")).unwrap();
    favorites::set(&path, &account, ALBUM, Some(album)).unwrap();
    assert_eq!(favorites::read(&path, &account).unwrap().len(), 1);
    assert!(favorites::read(&path, &scope(&credentials("http://host/", ARTIST, "a"))).unwrap().is_empty());
    let bytes = portable_favorites_snapshot(dir.path()).unwrap().0;
    favorites::validate_portable(&bytes).unwrap();
    std::fs::write(&path, b"{broken").unwrap();
    assert_eq!(portable_favorites_snapshot(dir.path()).unwrap_err(), STORAGE);
}

/// Read-only check against a real server, run by hand:
/// `SONANTE_JELLYFIN_CHECK=/file cargo test --lib real_server -- --ignored --nocapture`.
/// The file holds the address, the user name and the password, one per line.
/// Nothing is printed but counts, and the session is ended at the end.
#[tokio::test]
#[ignore = "needs a real Jellyfin server"]
async fn real_server_reading_matches_the_files_on_disk() {
    let text = std::fs::read_to_string(std::env::var_os("SONANTE_JELLYFIN_CHECK").unwrap()).unwrap();
    let mut lines = text.lines();
    let (server, username, password) = (lines.next().unwrap(), lines.next().unwrap(), lines.next().unwrap());
    let http = client().unwrap();
    let (c, version) = sign_in(&http, server, username, password, random().unwrap()).await.unwrap();
    let active = Active::open(c.clone()).await;
    let id = || c.connection_id.clone();
    let mut albums = Vec::new();
    loop {
        let page = jellyfin_albums(id(), String::new(), Sort::Recent, albums.len(), Some(72), None).await.unwrap();
        albums.extend(page.albums);
        if !page.more { assert_eq!(page.total, Some(albums.len())); break; }
    }
    assert_eq!(albums.iter().map(|a| &a.id).collect::<std::collections::HashSet<_>>().len(), albums.len());
    let (mut tracks, mut same, mut formats) = (0, 0, std::collections::BTreeMap::<String, usize>::new());
    for album in &albums {
        let detail = jellyfin_album(id(), album.id.clone()).await.unwrap();
        assert_eq!(album.song_count, Some(detail.songs.len() as u32));
        tracks += detail.songs.len();
        let song = &detail.songs[0];
        let raw = active.connection.song(&song.id).await.unwrap();
        let file = api::song_file(&raw);
        let kind = format!("{} {:?} {:?}", file.container.clone().unwrap(), file.bit_depth, file.sample_rate);
        let seen = formats.entry(kind).or_default();
        *seen += 1;
        if *seen > 1 || file.size.unwrap() > 300 * 1024 * 1024 { continue; }
        let sent = http.get(active.connection.stream(&song.id).unwrap()).send().await.unwrap().bytes().await.unwrap();
        let disk = std::fs::read(raw["MediaSources"][0]["Path"].as_str().unwrap()).unwrap();
        assert_eq!(Sha256::digest(&sent), Sha256::digest(&disk));
        same += 1;
    }
    let genres = jellyfin_genres(id()).await.unwrap();
    let genre = jellyfin_albums(id(), String::new(), Sort::Name, 0, None, Some(Filter::Genre(genres[0].name.clone()))).await.unwrap();
    let year = jellyfin_years(id(), Some(jellyfin_years(id(), None).await.unwrap()[0])).await.unwrap()[0];
    let years = jellyfin_albums(id(), String::new(), Sort::Year, 0, None, Some(Filter::Years { from: year, to: year })).await.unwrap();
    assert!(!genre.albums.is_empty() && years.albums.iter().all(|a| a.year == Some(year)) && !years.albums.is_empty());
    let artists = jellyfin_artists(id()).await.unwrap();
    assert!(!jellyfin_artist(id(), artists[0].id.clone()).await.unwrap().albums.is_empty());
    let cover = albums.iter().find_map(|a| a.cover_id.clone()).unwrap();
    assert!(jellyfin_cover(id(), cover).await.unwrap().starts_with("data:image/"));
    assert!(!jellyfin_search(id(), albums[0].title.clone()).await.unwrap().albums.is_empty());
    assert_eq!(jellyfin_explore(id()).await.unwrap().added.len(), 18.min(albums.len()));
    println!("Jellyfin {version}: {} álbuns, {tracks} faixas, {} artistas, {} gêneros; {same} arquivos iguais ao disco; {formats:?}", albums.len(), artists.len(), genres.len());
    drop(active);
    api::logout(&http, &c).await.unwrap();
}
