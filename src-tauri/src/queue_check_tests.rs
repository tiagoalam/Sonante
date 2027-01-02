//! A permanent check of selections, saved playlists and the saved queue with local files and fake Plex,
//! Subsonic and Jellyfin servers, each answering, slow, silent, off or refusing the
//! password. Nothing is played and nothing leaves this computer.
use super::*;
use crate::audio::{AudioEngine, MediaLocator, PlaybackResumeSnapshot, PlaybackState, TrackMetadata};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Mode {
    /// Answers after this many milliseconds.
    Up(u64),
    /// Accepts the connection and never answers.
    Mute,
    /// Answers 503.
    Broken,
    /// Answers as to a wrong password.
    Refuses,
    /// Something that is not the server answers at its address: a router, a Wi-Fi sign-in page.
    Stranger,
}

pub(crate) struct Fake {
    pub(crate) url: String,
    mode: Arc<Mutex<Mode>>,
    pub(crate) asked: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    _held: Option<tokio::net::TcpSocket>,
}
impl Drop for Fake {
    fn drop(&mut self) { self.stop.store(true, Ordering::SeqCst); }
}
impl Fake {
    fn start(kind: &'static str, mode: Mode) -> Self {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let (mode, asked, stop) = (Arc::new(Mutex::new(mode)), Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
        let (current, count, ended) = (mode.clone(), asked.clone(), stop.clone());
        std::thread::spawn(move || {
            let mut held = Vec::new();
            while !ended.load(Ordering::SeqCst) {
                let Ok((mut stream, _)) = listener.accept() else { std::thread::sleep(Duration::from_millis(1)); continue; };
                let mode = *current.lock().unwrap();
                if mode == Mode::Mute { held.push(stream); continue; }
                let count = count.clone();
                std::thread::spawn(move || {
                    stream.set_nonblocking(false).unwrap();
                    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                    let (mut head, mut byte) = (Vec::new(), [0]);
                    while !head.ends_with(b"\r\n\r\n") { if stream.read(&mut byte).unwrap_or(0) != 1 { return; } head.push(byte[0]); }
                    let target = String::from_utf8_lossy(&head).split_whitespace().nth(1).unwrap_or("/").to_string();
                    let url = reqwest::Url::parse(&format!("http://fixture{target}")).unwrap();
                    let (status, body) = match mode {
                        Mode::Up(delay) => {
                            let (body, track) = answer(kind, &url);
                            if track { count.fetch_add(1, Ordering::SeqCst); std::thread::sleep(Duration::from_millis(delay)); }
                            (200, body)
                        }
                        Mode::Broken => (503, String::new()),
                        Mode::Stranger => (200, "<html>Sign in to the network</html>".to_string()),
                        _ if kind == "subsonic" => (200, r#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":40}}}"#.to_string()),
                        _ => (401, String::new()),
                    };
                    let _ = write!(stream, "HTTP/1.1 {status} Fixture\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                });
            }
        });
        Self { url, mode, asked, stop, _held: None }
    }
    /// A server that is switched off: nothing listens on its address.
    fn off() -> Self {
        // Bound and never listening: connections are refused, and no other server of a test gets the port.
        let held = tokio::net::TcpSocket::new_v4().unwrap();
        held.bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let url = format!("http://{}", held.local_addr().unwrap());
        Self { url, mode: Arc::new(Mutex::new(Mode::Mute)), asked: Default::default(), stop: Default::default(), _held: Some(held) }
    }
}

/// The body, and whether the request was about one track.
fn answer(kind: &str, url: &reqwest::Url) -> (String, bool) {
    let path = url.path();
    let query = |name: &str| url.query_pairs().find(|(key, _)| key == name).map(|(_, value)| value.into_owned()).unwrap_or_default();
    match kind {
        "plex" if path.starts_with("/identity") => (serde_json::json!({"MediaContainer":{"machineIdentifier":PLEX_ID}}).to_string(), false),
        "plex" if path.ends_with("/similar") => (serde_json::json!({"MediaContainer":{"Metadata":[{"ratingKey":"77"},{"ratingKey":"../x"}]}}).to_string(), false),
        "plex" => match path.strip_prefix("/library/metadata/") {
            Some(key) => (serde_json::json!({"MediaContainer":{"size":1,"Metadata":[{"ratingKey":key,
                "Media":[{"Part":[{"key":format!("/library/parts/{key}/file.flac"),"exists":true}]}]}]}}).to_string(), true),
            None => (serde_json::json!({"MediaContainer":{}}).to_string(), false),
        },
        "subsonic" => (serde_json::json!({"subsonic-response":{"status":"ok","version":"1.16.1",
            "song":{"id":query("id"),"title":"T"}}}).to_string(), true),
        _ => {
            let id = path.rsplit('/').next().unwrap_or_default().to_string();
            (serde_json::json!({"Id":id,"Name":"T","Type":"Audio"}).to_string(), true)
        }
    }
}

const PLEX_ID: &str = "fixture-machine-id";

/// The three servers and their sessions; one test at a time.
pub(crate) struct Rig {
    pub(crate) plex: Fake,
    pub(crate) subsonic: Fake,
    pub(crate) jellyfin: Fake,
    client: plex::PlexClient,
    subsonic_account: String,
    jellyfin_account: String,
    library: SqliteLibraryState,
    _dir: tempfile::TempDir,
    _subsonic: navidrome::TestSession,
    _jellyfin: jellyfin::tests::Active,
}

impl Rig {
    /// `None` is a server that is switched off.
    pub(crate) fn new(modes: [Option<Mode>; 3]) -> Self {
        let fake = |kind, mode: Option<Mode>| mode.map_or_else(Fake::off, |mode| Fake::start(kind, mode));
        let (plex, subsonic, jellyfin) = (fake("plex", modes[0]), fake("subsonic", modes[1]), fake("jellyfin", modes[2]));
        let config = AppConfig { plex_url: plex.url.clone(), plex_token: "TEST_ACCOUNT_TOKEN".into(),
            plex_server_id: Some(PLEX_ID.into()), plex_server_name: Some("Fixture".into()), ..AppConfig::default() };
        // Each session holds a lock of its own: Jellyfin first, then Subsonic, as in every test that opens both.
        let jellyfin_session = tauri::async_runtime::block_on(jellyfin::tests::Active::at(&format!("{}/", jellyfin.url)));
        let subsonic_session = navidrome::TestSession::open(&subsonic.url);
        let dir = tempfile::tempdir().unwrap();
        Self {
            client: plex::PlexClient::for_test_server(&config),
            subsonic_account: subsonic_session.account(),
            jellyfin_account: jellyfin_session.account(),
            library: SqliteLibraryState::open(dir.path().join("catalog/catalog.sqlite3")).unwrap(),
            _dir: dir, plex, subsonic, jellyfin, _subsonic: subsonic_session, _jellyfin: jellyfin_session,
        }
    }

    /// One track per letter: l local, p Plex, s Subsonic, j Jellyfin.
    pub(crate) fn tracks(&self, kinds: &str) -> Vec<TrackMetadata> {
        kinds.chars().enumerate().map(|(index, kind)| {
            let locator = match kind {
                'p' => MediaLocator::Plex { server_id: PLEX_ID.into(), part_key: format!("/library/parts/{index}/file.flac"),
                    file_path: None, rating_key: Some(index.to_string()) },
                's' => MediaLocator::Navidrome { connection_id: "session".into(), account_id: Some(self.subsonic_account.clone()), song_id: index.to_string() },
                'j' => MediaLocator::Jellyfin { connection_id: "session".into(), account_id: Some(self.jellyfin_account.clone()), song_id: jellyfin::tests::song_id(index) },
                _ => MediaLocator::Local { uri: format!("Album/{index}.flac") },
            };
            TrackMetadata { title: index.to_string(), artist: "Artist".into(), album: "Album".into(),
                uri: match &locator { MediaLocator::Local { uri } => uri.clone(), _ => String::new() },
                media_locator: Some(locator), duration: Some(100.0), thumb: None, plex_image: None }
        }).collect()
    }

    /// Plays a selection as the screens and the phone do, up to handing it to the engine.
    /// Returns which tracks entered the queue and what each server kept out.
    fn selection(&self, kinds: &str, start: usize, clicked: bool) -> Result<(Vec<usize>, Vec<(String, bool, usize)>), String> {
        let prepared = tauri::async_runtime::block_on(resolve_playback_selection(self.tracks(kinds), start, clicked,
            &self.client, &self.library, &[], || false))?;
        assert_eq!(prepared.tracks.len(), prepared.playback_uris.len());
        Ok((prepared.tracks.iter().map(|track| track.title.parse().unwrap()).collect(), skips(&prepared.server_skips)))
    }

    /// The same for a saved playlist, which must keep every item.
    fn playlist(&self, kinds: &str, clicked: Option<usize>) -> Result<(Vec<usize>, Vec<(String, bool, usize)>), String> {
        let mut playlist = Playlist { id: "list".into(), name: "List".into(), created_at: 0, updated_at: 0,
            items: self.tracks(kinds).into_iter().enumerate().map(|(index, track)| playlists::PlaylistItem {
                id: index.to_string(), media_locator: track.media_locator.unwrap(),
                metadata: playlists::PlaylistItemMetadata { title: track.title, artist: track.artist, album: track.album, duration: track.duration },
                local_proof: None,
            }).collect() };
        let start = clicked.map(|index| index.to_string());
        let (uris, skipped) = tauri::async_runtime::block_on(resolve_saved_items(&mut playlist, start.as_deref(),
            &self.client, &self.library, &[], |_| Ok(true), || false))?;
        assert_eq!(playlist.items.len(), kinds.len(), "nothing leaves the playlist");
        Ok((uris.iter().enumerate().filter_map(|(index, uri)| uri.as_ref().map(|_| index)).collect(), skips(&skipped)))
    }
}

fn skips(skips: &[playback_notice::ServerSkip]) -> Vec<(String, bool, usize)> {
    skips.iter().map(|skip| (skip.server.clone(), skip.sign_in, skip.count)).collect()
}

const MIXED: &str = "lpsjlpsjlpsj";
const UP: Option<Mode> = Some(Mode::Up(0));

fn without(kind: char) -> Vec<usize> {
    MIXED.chars().enumerate().filter(|(_, k)| *k != kind).map(|(index, _)| index).collect()
}

impl Rig {
    /// "Add to queue" and "play next": which tracks enter, and what each server kept out.
    fn insert(&self, kinds: &str, superseded: impl Fn() -> bool) -> Result<(Vec<usize>, Vec<(String, bool, usize)>), String> {
        let prepared = tauri::async_runtime::block_on(resolve_queue_insert(self.tracks(kinds), &self.client, &self.library, &[], superseded))?;
        assert_eq!(prepared.tracks.len(), prepared.playback_uris.len());
        Ok((prepared.tracks.iter().map(|track| track.title.parse().unwrap()).collect(), skips(&prepared.server_skips)))
    }
}

#[test]
fn adding_to_the_queue_leaves_out_only_the_server_that_is_away() {
    for (at, kind, name) in [(0, 'p', "Plex"), (1, 's', "Subsonic"), (2, 'j', "Jellyfin")] {
        for down in [None, Some(Mode::Mute), Some(Mode::Broken), Some(Mode::Refuses)] {
            let mut modes = [UP, UP, UP];
            modes[at] = down;
            let rig = Rig::new(modes);
            let sign_in = down == Some(Mode::Refuses);
            let started = Instant::now();
            assert_eq!(rig.insert(MIXED, || false), Ok((without(kind), vec![(name.to_string(), sign_in, 3)])), "{name} {down:?}");
            assert!(started.elapsed() < Duration::from_secs(8), "{name} {down:?}: {:?}", started.elapsed());
            if down == Some(Mode::Mute) {
                // Asking for something else meanwhile drops the lookups.
                let started = Instant::now();
                assert_eq!(rig.insert(MIXED, || started.elapsed() > Duration::from_millis(200)), Err("PLAYBACK_SUPERSEDED".into()));
                assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
                continue;
            }
            // Nothing of that server alone: nothing enters, and the notice names it without
            // saying that something was going to play.
            let only = kind.to_string().repeat(3);
            assert_eq!(rig.insert(&only, || false), Err(format!("PLAYBACK_SERVER:{name}={}=3", u8::from(sign_in))), "{name} {down:?}");
            assert!(matches!(playback_notice::current().map(|notice| notice.body),
                Some(playback_notice::Body::QueueRefused { .. })), "{name} {down:?}");
        }
    }
}

#[test]
fn what_is_playing_goes_on_while_the_queue_grows() {
    for placement in [audio::QueueInsertPlacement::Next, audio::QueueInsertPlacement::End] {
        let rig = Rig::new([None, UP, Some(Mode::Mute)]);
        let dir = tempfile::tempdir().unwrap();
        let (socket, mpd) = Mpd::start(dir.path());
        AudioEngine::new(&socket, "").save_queue_for_test(rig.tracks("sss"),
            PlaybackResumeSnapshot { queue_index: 1, elapsed: 12.0, state: PlaybackState::Paused });
        let mut engine = open_and_close(&rig, &socket);
        { let mut mpd = mpd.lock().unwrap(); mpd.playing = Some(1); mpd.commands.clear(); }
        let playing = mpd.lock().unwrap().queue[1].clone();
        let prepared = tauri::async_runtime::block_on(resolve_queue_insert(rig.tracks("lllspsjs").split_off(3), &rig.client, &rig.library, &[], || false)).unwrap();
        assert_eq!(engine.enqueue_tracks(prepared.tracks, prepared.playback_uris, placement), Ok(3));
        let mpd = mpd.lock().unwrap();
        assert_eq!((mpd.queue.len(), &mpd.queue[1]), (6, &playing));
        for command in mpd.commands.iter().flat_map(|command| command.lines()) {
            assert!(["status", "playlistinfo", "addid", "currentsong"].contains(&command.split(' ').next().unwrap()), "{command}");
        }
    }
}

#[test]
fn a_server_that_is_away_leaves_only_its_own_tracks_out() {
    for (at, kind, name) in [(0, 'p', "Plex"), (1, 's', "Subsonic"), (2, 'j', "Jellyfin")] {
        for down in [None, Some(Mode::Mute), Some(Mode::Broken), Some(Mode::Stranger)] {
            // Only Plex is reached directly at an address that something else can take.
            if down == Some(Mode::Stranger) && kind != 'p' { continue; }
            let mut modes = [UP, UP, UP];
            modes[at] = down;
            let rig = Rig::new(modes);
            let expected = (without(kind), vec![(name.to_string(), false, 3)]);
            let started = Instant::now();
            assert_eq!(rig.selection(MIXED, 0, false), Ok(expected.clone()), "{name} {down:?}");
            assert!(started.elapsed() < Duration::from_secs(8), "{name} {down:?}: {:?}", started.elapsed());
            let started = Instant::now();
            assert_eq!(rig.playlist(MIXED, None), Ok(expected), "playlist {name} {down:?}");
            assert!(started.elapsed() < Duration::from_secs(8), "{name} {down:?}: {:?}", started.elapsed());
            // Each silent selection costs the whole wait; the rest is the same as when off.
            if down == Some(Mode::Mute) { continue; }
            // The track clicked is that server's: nothing plays in its place.
            let clicked = MIXED.find(kind).unwrap();
            let refused = format!("PLAYBACK_SERVER:{name}=0=1");
            assert_eq!(rig.selection(MIXED, clicked, true), Err(refused.clone()), "{name} {down:?}");
            assert_eq!(rig.playlist(MIXED, Some(clicked)), Err(refused), "{name} {down:?}");
            // A selection of that server alone names it instead of failing generically.
            let only = kind.to_string().repeat(3);
            assert_eq!(rig.selection(&only, 0, false), Err(format!("PLAYBACK_SERVER:{name}=0=3")), "{name} {down:?}");
            assert_eq!(rig.playlist(&only, None), Err(format!("PLAYBACK_SERVER:{name}=0=3")), "{name} {down:?}");
        }
    }
}

#[test]
fn a_refused_password_asks_to_sign_in_and_plays_the_rest() {
    for (at, kind, name) in [(0, 'p', "Plex"), (1, 's', "Subsonic"), (2, 'j', "Jellyfin")] {
        let mut modes = [UP, UP, UP];
        modes[at] = Some(Mode::Refuses);
        let rig = Rig::new(modes);
        let expected = (without(kind), vec![(name.to_string(), true, 3)]);
        assert_eq!(rig.selection(MIXED, 0, false), Ok(expected.clone()), "{name}");
        assert_eq!(rig.playlist(MIXED, None), Ok(expected), "{name}");
    }
}

#[test]
fn all_three_away_still_plays_the_local_files_and_alone_names_them() {
    let rig = Rig::new([None, None, None]);
    assert_eq!(rig.selection(MIXED, 0, false).map(|(queue, _)| queue), Ok(vec![0, 4, 8]));
    assert_eq!(rig.playlist(MIXED, None).map(|(queue, _)| queue), Ok(vec![0, 4, 8]));
    let refused = "PLAYBACK_SERVER:Plex=0=1,Subsonic=0=1,Jellyfin=0=1".to_string();
    assert_eq!(rig.selection("psj", 0, false), Err(refused.clone()));
    assert_eq!(rig.playlist("psj", None), Err(refused));
}

#[test]
fn a_slow_server_is_not_given_up() {
    let rig = Rig::new([Some(Mode::Up(1500)), Some(Mode::Up(1500)), Some(Mode::Up(1500))]);
    let kinds = "lpsj".repeat(20);
    let all: Vec<usize> = (0..kinds.len()).collect();
    assert_eq!(rig.selection(&kinds, 0, false), Ok((all.clone(), vec![])));
    assert_eq!(rig.playlist(&kinds, None), Ok((all, vec![])));
}

#[test]
fn asking_for_something_else_stops_the_lookups() {
    let rig = Rig::new([Some(Mode::Up(50)), Some(Mode::Up(50)), Some(Mode::Up(50))]);
    for kind in ['p', 's', 'j'] {
        let count = || rig.plex.asked.load(Ordering::SeqCst) + rig.subsonic.asked.load(Ordering::SeqCst) + rig.jellyfin.asked.load(Ordering::SeqCst);
        let before = count();
        let started = Instant::now();
        let result = tauri::async_runtime::block_on(resolve_playback_selection(rig.tracks(&kind.to_string().repeat(400)), 0, false,
            &rig.client, &rig.library, &[], || started.elapsed() > Duration::from_millis(200)));
        assert_eq!(result.err().as_deref(), Some("PLAYBACK_SUPERSEDED"), "{kind}");
        assert!(started.elapsed() < Duration::from_millis(600), "{kind}: {:?}", started.elapsed());
        std::thread::sleep(Duration::from_millis(200));
        let stopped = count();
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(count(), stopped, "{kind}: requests went on after the change");
        assert!(stopped - before < 100, "{kind}: {}", stopped - before);
    }
}

/// `cargo test --lib -- --ignored --nocapture queue_check_timing`
#[test]
#[ignore = "a measurement, not a check"]
fn queue_check_timing() {
    let rig = Rig::new([Some(Mode::Up(50)), Some(Mode::Up(50)), Some(Mode::Up(50))]);
    for count in [100, 500] {
        for kind in ["p", "s", "j", "l"] {
            let kinds = kind.repeat(count);
            let started = Instant::now();
            assert_eq!(rig.selection(&kinds, 0, false).map(|(queue, _)| queue.len()), Ok(count));
            let selection = started.elapsed();
            let started = Instant::now();
            assert_eq!(rig.playlist(&kinds, None).map(|(queue, _)| queue.len()), Ok(count));
            println!("{count} x {kind}: selection {selection:?}, playlist {:?}", started.elapsed());
        }
    }
}

/// The part of MPD that a queue needs: it never plays, and records what it was told.
#[derive(Default)]
struct Mpd { queue: Vec<String>, version: u64, commands: Vec<String>, playing: Option<usize> }

impl Mpd {
    fn run(&mut self, command: &str) -> String {
        self.commands.push(command.to_string());
        let (verb, rest) = command.split_once(' ').unwrap_or((command, ""));
        let argument = || rest.split('"').nth(1).unwrap_or_default().to_string();
        match verb {
            "status" => return format!("playlist: {}\nplaylistlength: {}\n", self.version, self.queue.len()) + &match self.playing {
                Some(at) => format!("state: play\nsong: {at}\nsongid: {}\nelapsed: 12.0\nduration: 100.0\n", uri_id(&self.queue[at])),
                None => "state: stop\n".into(),
            },
            "playlistinfo" => return self.queue.iter().enumerate()
                .map(|(at, uri)| format!("file: {uri}\nPos: {at}\nId: {}\n", uri_id(uri))).collect(),
            "clear" => self.queue.clear(),
            "add" => self.queue.push(argument()),
            "addid" => {
                let at = rest.rsplit(' ').next().and_then(|at| at.parse().ok()).unwrap_or(self.queue.len());
                let uri = argument();
                self.queue.insert(at, uri.clone());
                self.version += 1;
                return format!("Id: {}\n", uri_id(&uri));
            }
            _ => return String::new(),
        }
        self.version += 1;
        String::new()
    }

    fn start(dir: &std::path::Path) -> (String, Arc<Mutex<Self>>) {
        let path = dir.join("mpd.sock");
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let state = Arc::new(Mutex::new(Self::default()));
        let shared = state.clone();
        std::thread::spawn(move || for stream in listener.incoming() {
            let (Ok(mut stream), shared) = (stream, shared.clone()) else { break };
            std::thread::spawn(move || {
                let _ = stream.write_all(b"OK MPD 0.23.5\n");
                let mut lines = std::io::BufRead::lines(std::io::BufReader::new(stream.try_clone().unwrap()));
                let (mut list, mut answer) = (false, String::new());
                while let Some(Ok(line)) = lines.next() {
                    match line.as_str() {
                        "command_list_begin" => list = true,
                        "command_list_end" => list = false,
                        command => answer += &shared.lock().unwrap().run(command),
                    }
                    if !list {
                        if stream.write_all(format!("{answer}OK\n").as_bytes()).is_err() { break; }
                        answer.clear();
                    }
                }
            });
        });
        (path.to_string_lossy().into_owned(), state)
    }
}

fn uri_id(uri: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    uri.hash(&mut hasher);
    hasher.finish() >> 1
}

/// Opens the application on the saved queue, restores it and closes it again.
fn open_and_close(rig: &Rig, socket: &str) -> AudioEngine {
    let mut engine = AudioEngine::new(socket, "");
    let saved = engine.startup_queue_references();
    // As the start of the application does, before asking where each track plays from.
    let mut bound = saved.clone();
    navidrome::bind_tracks(&mut bound).unwrap();
    jellyfin::bind_tracks(&mut bound).unwrap();
    let (kept, uris) = tauri::async_runtime::block_on(resolve_startup_playback_uris(&bound, &rig.client, Some(&rig.library), &[]))
        .expect("one server being away never fails the whole queue");
    let rebound = kept.iter().map(|index| bound[*index].clone()).collect();
    engine.restore_startup_queue_subset_with_recovery(&saved, &kept, rebound, &uris, std::process::id(),
        Instant::now() + Duration::from_secs(5), true).unwrap();
    engine.persist_unavailable_queue_occurrences().unwrap();
    engine.persist_shutdown_resume().unwrap();
    engine
}

/// What is on disk: every track in order, and the selected one with its position.
fn saved() -> (Vec<String>, u64, f64) {
    let (json, queue) = AudioEngine::saved_queue_for_test();
    (queue.iter().map(|track| track.title.clone()).collect(),
        json["resume"]["queue_index"].as_u64().expect("a selected track"), json["resume"]["elapsed"].as_f64().unwrap())
}

const QUEUE: &str = "lpsjlp";

#[test]
fn a_saved_queue_returns_whole_with_any_server_away() {
    for (plex, others) in [(Some(Mode::Stranger), UP), (Some(Mode::Broken), UP), (None, UP), (Some(Mode::Refuses), UP), (None, None), (Some(Mode::Mute), UP), (UP, None)] {
        let rig = Rig::new([plex, others, others]);
        let dir = tempfile::tempdir().unwrap();
        let (socket, mpd) = Mpd::start(dir.path());
        // The selected track is a Plex one.
        AudioEngine::new(&socket, "").save_queue_for_test(rig.tracks(QUEUE),
            PlaybackResumeSnapshot { queue_index: 1, elapsed: 42.0, state: PlaybackState::Paused });
        let expected = ((0..QUEUE.len()).map(|at| at.to_string()).collect::<Vec<_>>(), 1, 42.0);
        for _ in 0..if plex == Some(Mode::Mute) { 1 } else { 3 } {
            mpd.lock().unwrap().queue.clear();
            let engine = open_and_close(&rig, &socket);
            let marked: Vec<bool> = engine.queue_preview().iter().map(|entry| entry.is_unavailable()).collect();
            assert_eq!(marked, QUEUE.chars().map(|kind| kind == 'p' && plex != UP).collect::<Vec<_>>(), "{plex:?} {others:?}");
            assert_eq!(saved(), expected, "{plex:?} {others:?}");
        }
        let commands = mpd.lock().unwrap().commands.join("\n");
        assert!(!commands.lines().any(|line| line.starts_with("play ") || line == "play"), "nothing starts by itself");
        assert!(!commands.contains("TEST_ACCOUNT_TOKEN") || plex == UP, "{commands}");
    }
}

/// Every source in every condition, opened and closed twice on the same saved queue.
#[test]
fn a_saved_queue_opens_and_closes_in_every_condition_of_every_source() {
    for at in 0..3 {
        for state in [UP, Some(Mode::Up(1500)), Some(Mode::Mute), None] {
            let mut modes = [UP, UP, UP];
            modes[at] = state;
            let rig = Rig::new(modes);
            let dir = tempfile::tempdir().unwrap();
            let (socket, mpd) = Mpd::start(dir.path());
            AudioEngine::new(&socket, "").save_queue_for_test(rig.tracks(QUEUE),
                PlaybackResumeSnapshot { queue_index: at + 1, elapsed: 42.0, state: PlaybackState::Paused });
            for _ in 0..2 {
                mpd.lock().unwrap().queue.clear();
                let started = Instant::now();
                let engine = open_and_close(&rig, &socket);
                assert!(started.elapsed() < Duration::from_secs(8), "{at} {state:?}: {:?}", started.elapsed());
                // Only Plex is asked at the start; the others play through the application's own address.
                let away = at == 0 && matches!(state, None | Some(Mode::Mute));
                let marked: Vec<bool> = engine.queue_preview().iter().map(|entry| entry.is_unavailable()).collect();
                assert_eq!(marked, QUEUE.chars().map(|kind| kind == 'p' && away).collect::<Vec<_>>(), "{at} {state:?}");
                assert_eq!(saved(), ((0..QUEUE.len()).map(|at| at.to_string()).collect(), at as u64 + 1, 42.0), "{at} {state:?}");
            }
        }
    }
}

#[test]
fn the_plex_tracks_return_to_their_places_when_the_server_answers() {
    let rig = Rig::new([Some(Mode::Broken), UP, UP]);
    let dir = tempfile::tempdir().unwrap();
    let (socket, mpd) = Mpd::start(dir.path());
    AudioEngine::new(&socket, "").save_queue_for_test(rig.tracks(QUEUE),
        PlaybackResumeSnapshot { queue_index: 5, elapsed: 42.0, state: PlaybackState::Paused });
    let mut engine = open_and_close(&rig, &socket);
    assert_eq!(engine.queue_preview().iter().filter(|entry| entry.is_unavailable()).count(), 2);
    let marked = engine.unavailable_plex_occurrences();
    assert!(tauri::async_runtime::block_on(rig.client.saved_track_address(marked[0].1.media_locator.as_ref().unwrap())).is_err());
    *rig.plex.mode.lock().unwrap() = Mode::Up(0);
    for (position, track) in marked {
        let uri = tauri::async_runtime::block_on(rig.client.saved_track_address(track.media_locator.as_ref().unwrap())).unwrap();
        assert_eq!(engine.reinsert_unavailable_occurrence(position, &track, &uri, std::process::id()), Ok(true));
    }
    assert!(engine.queue_preview().iter().all(|entry| !entry.is_unavailable()));
    assert_eq!(saved(), ((0..QUEUE.len()).map(|at| at.to_string()).collect(), 5, 42.0));
    let (json, queue) = AudioEngine::saved_queue_for_test();
    assert!(!json.to_string().contains("TEST_ACCOUNT_TOKEN") && queue.iter().all(|track| !track.uri.contains("http")));
    let mpd = mpd.lock().unwrap();
    assert_eq!(mpd.queue.len(), QUEUE.len());
    assert!(mpd.queue[1].contains("parts/1/") && mpd.queue[5].contains("parts/5/"), "{:?}", mpd.queue);
    assert!(!mpd.commands.iter().any(|line| line == "play" || line.starts_with("play ")));
}

#[test]
fn plex_is_asked_for_albums_similar_to_one() {
    let rig = Rig::new([Some(Mode::Up(0)), None, None]);
    assert_eq!(tauri::async_runtime::block_on(rig.client.similar_keys("5")), Ok(vec!["77".to_string()]));
    assert!(tauri::async_runtime::block_on(rig.client.similar_keys("../5")).is_err());
}
