use super::*;

fn status(state: &str, song: Option<usize>, next: bool, elapsed: f64) -> Vec<String> {
    let mut lines = vec![format!("state: {state}"), "repeat: 0".into(), "single: 0".into(), "playlist: 7".into()];
    if let Some(song) = song {
        lines.extend([format!("song: {song}"), "duration: 100".into(), format!("elapsed: {elapsed}")]);
        if next { lines.push(format!("nextsong: {}", song + 1)); }
    }
    lines
}

/// What the observer says after these looks, one second apart.
fn says(looks: &[Vec<String>], blocked: bool) -> bool {
    let (mut observer, start) = (Observer::default(), Instant::now());
    let mut said = Vec::new();
    for (second, look) in looks.iter().enumerate() {
        said.push(observer.observe(look, blocked, start + Duration::from_secs(second as u64)));
    }
    assert!(said.iter().filter(|said| **said).count() <= 1);
    said.last() == Some(&true)
}

#[test]
fn only_a_queue_that_ran_out_by_itself_continues() {
    let ending = status("play", Some(1), false, 99.0);
    let ended = status("stop", None, false, 0.0);
    assert!(says(&[ending.clone(), ended.clone()], false));
    // Stopped from the start, stopped by hand, paused, in the middle, or the queue changed.
    assert!(!says(&[ended.clone(), ended.clone()], false));
    assert!(!says(&[ending.clone(), status("stop", Some(1), false, 0.0)], false));
    assert!(!says(&[ending.clone(), status("pause", Some(1), false, 99.0), ended.clone()], false));
    assert!(!says(&[status("play", Some(1), false, 30.0), ended.clone()], false));
    assert!(!says(&[status("play", Some(0), true, 99.0), ended.clone()], false));
    assert!(!says(&[ending.clone(), ended.iter().map(|line| line.replace("playlist: 7", "playlist: 8")).collect()], false));
    // Repeat, single, a stop waiting for an end, and a stream without duration.
    for (key, value) in [("repeat: 0", "repeat: 1"), ("single: 0", "single: oneshot"), ("duration: 100", "x: 0")] {
        assert!(!says(&[ending.iter().map(|line| line.replace(key, value)).collect(), ended.clone()], false), "{value}");
    }
    assert!(!says(&[ending, ended], true));
}

fn record(key: &str, genre: &str, year: u32) -> Record {
    Record { key: key.into(), title: key.to_uppercase(), genres: (!genre.is_empty()).then(|| genre.to_owned()).into_iter().collect(), year: (year > 0).then_some(year) }
}

#[test]
fn the_server_suggests_first_and_the_library_answers_by_genre_and_era() {
    let seed = record("seed", "Samba", 1975);
    let library = [record("seed", "Samba", 1975), record("far", "samba", 2015), record("near", "Samba", 1980), record("rock", "Rock", 1975)];
    let offered = [record("offer", "", 0)];
    let none = HashSet::new();
    let pick = |offered: &[Record], queued: &HashSet<String>, heard: &HashSet<String>| {
        (0..8).map(|random| choose(&seed, offered, &library, queued, heard, random).map(|r| r.key.clone()))
            .collect::<HashSet<_>>()
    };
    let only = |key: &str| HashSet::from([Some(key.to_owned())]);
    assert_eq!(pick(&offered, &none, &none), only("offer"));
    // What is in the queue is never added again.
    assert_eq!(pick(&offered, &HashSet::from(["offer".into()]), &none), only("near"));
    assert_eq!(pick(&[], &HashSet::from(["near".into()]), &none), only("far"));
    assert_eq!(pick(&[], &none, &HashSet::from(["near".into()])), only("near"));
    assert_eq!(pick(&[], &HashSet::from(["near".into(), "far".into()]), &none), HashSet::from([None]));
    let untagged = record("seed", "", 1975);
    assert_eq!(choose(&untagged, &[], &library[2..3], &none, &none, 3).map(|r| r.key.as_str()), Some("near"));
    assert!(choose(&record("seed", "", 0), &[], &library, &none, &none, 0).is_none());
}

#[test]
fn the_option_is_off_until_it_is_saved() {
    let directory = std::env::temp_dir().join(format!("sonante-continue-{}", std::process::id()));
    let file = directory.join("continue-similar.json");
    assert!(!load(&file));
    save(&file, true).unwrap();
    assert!(load(&file));
    save(&file, false).unwrap();
    assert!(!load(&file));
    std::fs::remove_dir_all(directory).unwrap();
}

/// A player where `during` is asked for while the record is searched or added.
struct Fake { asked: std::cell::Cell<(u64, u64)>, during: (&'static str, u64, u64), played: std::cell::RefCell<Vec<String>>, wanted: bool, found: bool, busy: std::cell::Cell<u32>, silent: std::cell::Cell<u32> }

impl Fake {
    fn new(during: (&'static str, u64, u64)) -> Self {
        Self { asked: Default::default(), during, played: Default::default(), wanted: true, found: true, busy: Default::default(), silent: Default::default() }
    }
    fn now(&self) -> Look {
        let (asked, transport) = self.asked.get();
        Look { status: status("stop", None, false, 0.0), asked, transport }
    }
    fn meanwhile(&self, step: &str) {
        if self.during.0 == step {
            let (asked, transport) = self.asked.get();
            self.asked.set((asked + self.during.1, transport + self.during.2));
        }
    }
    fn did(&self, what: impl Into<String>) { self.played.borrow_mut().push(what.into()); }
}

impl Host for Fake {
    type Found = ();
    async fn look(&self) -> Result<Look, String> {
        if self.silent.get() > 0 {
            self.silent.set(self.silent.get() - 1);
            self.meanwhile("silent");
            return Err("CONTINUE_SIMILAR_UNAVAILABLE".into());
        }
        Ok(self.now())
    }
    async fn queue(&self) -> Result<Vec<crate::audio::TrackMetadata>, String> {
        Ok(vec![serde_json::from_value(serde_json::json!({"title":"t","artist":"a","album":" Old ","uri":"u","thumb":null,"duration":1.0})).unwrap()])
    }
    async fn find(&self, _: crate::audio::TrackMetadata, queued: HashSet<String>) -> Result<Option<()>, String> {
        assert_eq!(queued, HashSet::from(["old".to_string()]));
        self.meanwhile("find");
        Ok(self.found.then_some(()))
    }
    fn wanted(&self) -> bool { self.wanted }
    async fn add(&self, _: &(), seen: &Look) -> Result<String, String> {
        untouched(&self.now(), seen)?;
        self.did("add");
        self.meanwhile("add");
        Ok("intent".into())
    }
    async fn play(&self, start: usize, _: String, seen: &Look) -> Result<(), String> {
        still_stopped(&self.now(), seen)?;
        if self.busy.get() > 0 {
            self.busy.set(self.busy.get() - 1);
            self.meanwhile("busy");
            return Err(super::NOT_READY.into());
        }
        self.did(format!("play {start}"));
        Ok(())
    }
    fn tell(&self, _: ()) { self.did("notice"); }
}

#[tokio::test]
async fn what_is_asked_meanwhile_wins_over_continuing() {
    async fn run(fake: Fake) -> (bool, Vec<String>) {
        let seen = fake.now();
        let ok = keep_playing(&fake, seen).await.is_ok();
        (ok, fake.played.into_inner())
    }
    assert_eq!(run(Fake::new(("", 0, 0))).await, (true, vec!["add".into(), "play 1".into(), "notice".into()]));
    // Anything asked during the search: nothing is added.
    assert_eq!(run(Fake::new(("find", 1, 0))).await, (false, vec![]));
    // A stop or a pause while the record is added: it stays in the queue, silent.
    assert_eq!(run(Fake::new(("add", 1, 1))).await, (false, vec!["add".into()]));
    assert_eq!(run(Fake { wanted: false, ..Fake::new(("", 0, 0)) }).await, (true, vec![]));
    assert_eq!(run(Fake { found: false, ..Fake::new(("", 0, 0)) }).await, (true, vec![]));
}

#[test]
fn the_watcher_starts_with_the_app_and_not_with_a_network_service() {
    // It is local, and the services are held back with null output and before setup ends.
    assert!(include_str!("../lib.rs").contains("\n            continue_similar::start(app.handle());\n"));
    assert!(!include_str!("../scrobbling/mod.rs").contains("continue_similar"));
}

#[test]
fn a_record_of_the_library_can_be_appended_to_the_queue() {
    // The queue resolves the library locator itself: a track that already carries it as
    // its address is refused, and neither this nor the phone could add a local record.
    let path = "sqlite-track://1/YS5mbGFj";
    let track = crate::local_album_track(crate::audio::LocalItem { item_type: "file".into(), path: path.into(),
        name: "a.flac".into(), title: None, artist: None, album: None, duration: None });
    assert_eq!(track.media_locator, Some(crate::audio::MediaLocator::Local { uri: path.into() }));
    crate::audio::AudioEngine::validate_queue_insert_tracks(&[track]).unwrap();
    // A library read by MPD itself keeps its relative address, which the queue asks for.
    let track = crate::local_album_track(crate::audio::LocalItem { item_type: "file".into(), path: "a/b.flac".into(),
        name: "b.flac".into(), title: None, artist: None, album: None, duration: None });
    assert_eq!(track.uri, "a/b.flac");
}

#[test]
fn the_intent_that_added_the_record_still_plays_it() {
    use std::sync::Mutex;
    let audio = Mutex::new(crate::audio::AudioEngine::new("unused-synthetic-socket", ""));
    let transactions = crate::ConfigTransactionState::new();
    let intent = crate::admit_or_validate_playback(&audio, &transactions, None).unwrap();
    // Admitting another one here would supersede the watcher itself: nothing ever played.
    assert_eq!(super::under(&audio, &transactions, &intent, |_| Ok(1)), Ok(1));
    crate::admit_or_validate_playback(&audio, &transactions, None).unwrap();
    assert_eq!(super::under(&audio, &transactions, &intent, |_| Ok(1)), Err("PLAYBACK_SUPERSEDED".into()));
}

#[tokio::test(start_paused = true)]
async fn an_engine_that_is_slow_to_answer_is_waited_for() {
    // At the end of the queue the engine can take a moment to answer, and is marked
    // unavailable until the next look: the record was added and never started.
    let busy = |times, during| Fake { busy: std::cell::Cell::new(times), ..Fake::new(during) };
    async fn run(fake: Fake) -> (bool, Vec<String>) {
        let seen = fake.now();
        let ok = keep_playing(&fake, seen).await.is_ok();
        (ok, fake.played.into_inner())
    }
    assert_eq!(run(busy(3, ("", 0, 0))).await, (true, vec!["add".into(), "play 1".into(), "notice".into()]));
    // It does not wait for ever, and what is asked while waiting still wins.
    assert_eq!(run(busy(1000, ("", 0, 0))).await, (false, vec!["add".into()]));
    assert_eq!(run(busy(1, ("busy", 1, 1))).await, (false, vec!["add".into()]));
}

#[tokio::test(start_paused = true)]
async fn nothing_is_added_before_the_engine_answers_a_read() {
    // Looks are half a second apart: 4 are an output that takes 2 s to close, 10 are 5 s.
    let silent = |looks, during| Fake { silent: std::cell::Cell::new(looks), ..Fake::new(during) };
    async fn run(fake: Fake) -> (bool, Vec<String>) {
        let seen = fake.now();
        let ok = keep_playing(&fake, seen).await.is_ok();
        (ok, fake.played.into_inner())
    }
    let continued = (true, vec!["add".into(), "play 1".into(), "notice".into()]);
    assert_eq!(run(silent(4, ("", 0, 0))).await, continued);
    assert_eq!(run(silent(10, ("", 0, 0))).await, continued);
    // Something else asked while waiting: nothing is added.
    assert_eq!(run(silent(4, ("silent", 1, 0))).await, (false, vec![]));
    // An engine that does not come back: nothing is written, and it is not waited for ever.
    assert_eq!(run(silent(1000, ("", 0, 0))).await, (false, vec![]));
}

#[test]
fn looking_for_a_server_record_never_blocks_the_runtime() {
    // The watcher runs inside the async runtime: a `block_on` there panics, and the
    // watcher was gone for good, for the local library too. Tried in the real app with a
    // fake Subsonic server; this keeps the blocking helper from coming back.
    let lookup = include_str!("../remote_bridge/similar.rs");
    assert!(!lookup.contains("block_on") && !lookup.contains("server.context(&app)"));
    assert!(lookup.contains("server.context_async(&app).await?"));
}

/// The application's own engine, as the watcher uses it, over a real `mpd-direct`.
struct Real { engine: std::sync::Mutex<crate::audio::AudioEngine>, found: Vec<crate::audio::TrackMetadata> }

fn file_track(path: &str) -> crate::audio::TrackMetadata {
    let mut track: crate::audio::TrackMetadata = serde_json::from_value(
        serde_json::json!({"title":"t","artist":"a","album":path,"uri":path,"thumb":null,"duration":1.0})).unwrap();
    // As a record of the local library: the catalogue's address, and the file for the engine.
    track.media_locator = Some(crate::audio::MediaLocator::Local { uri: "sqlite-track://1/YS5mbGFj".into() });
    track
}

impl Real {
    fn engine(&self) -> std::sync::MutexGuard<'_, crate::audio::AudioEngine> { self.engine.lock().unwrap() }
    fn append(&self) -> Result<(), String> {
        let uris = self.found.iter().map(|track| track.uri.clone()).collect();
        self.engine().enqueue_tracks(self.found.clone(), uris, crate::audio::QueueInsertPlacement::End).map(|_| ())
    }
}

impl Host for Real {
    type Found = ();
    async fn look(&self) -> Result<Look, String> { look_at(&self.engine()) }
    async fn queue(&self) -> Result<Vec<crate::audio::TrackMetadata>, String> { Ok(self.engine().get_queue()) }
    async fn find(&self, _: crate::audio::TrackMetadata, _: HashSet<String>) -> Result<Option<()>, String> { Ok(Some(())) }
    fn wanted(&self) -> bool { true }
    async fn add(&self, _: &(), seen: &Look) -> Result<String, String> {
        untouched(&look_at(&self.engine())?, seen)?;
        self.append()?;
        Ok(String::new())
    }
    async fn play(&self, start: usize, _: String, seen: &Look) -> Result<(), String> {
        still_stopped(&look_at(&self.engine()).map_err(|_| super::NOT_READY)?, seen)?;
        self.engine().play_index(start, false)
    }
    fn tell(&self, _: ()) {}
}

/// As a track of a CUE sheet of the local library: four seconds of one image file.
fn cue_track(image: &str, number: u64) -> crate::audio::TrackMetadata {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    let mut track = file_track(image);
    track.uri = format!("sonante-cue-range://{}/{}/{}", URL_SAFE_NO_PAD.encode(image), 300 * number, 300 * (number + 1));
    track.media_locator = Some(crate::audio::MediaLocator::Local {
        uri: format!("sqlite-cue://1/{}/{}", URL_SAFE_NO_PAD.encode("record.cue"), number + 1) });
    track
}

/// Driven by tools/audio-check/continue.py, which starts the engine and its slow output.
#[tokio::test]
#[ignore = "needs a running engine: tools/audio-check/continue.py"]
async fn continue_similar_audio_check() {
    let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name}"));
    let (socket, music, mode) = (var("SONANTE_CHECK_SOCKET"), var("SONANTE_CHECK_MUSIC"), var("SONANTE_CHECK_MODE"));
    let path = |name: String| format!("{music}/{name}.wav");
    let host = Real {
        engine: std::sync::Mutex::new(crate::audio::AudioEngine::new(&socket, "")),
        found: (0..var("SONANTE_CHECK_TRACKS").parse::<usize>().unwrap()).map(|n| if mode == "cue" {
            cue_track(&path("new0".into()), n as u64) } else { file_track(&path(format!("new{n}"))) }).collect(),
    };
    let first = path("first".into());
    let added = host.engine().command_for_test(None, &format!("addid \"{first}\"")).unwrap();
    // The record being played is itself a stretch of an image file.
    let queued = if mode == "after-cue" {
        let id = added[0].strip_prefix("Id: ").unwrap();
        host.engine().command_for_test(None, &format!("rangeid {id} 0:4")).unwrap();
        cue_track(&first, 0)
    } else { file_track(&first) };
    host.engine().command_for_test(Some(vec![queued]), "play").unwrap();
    let outcome = if mode == "manual" {
        // By hand, in the middle of the silence while the output closes.
        std::thread::sleep(Duration::from_secs(1));
        let end = Instant::now() + Duration::from_secs(30);
        while host.look().await.is_ok() { assert!(Instant::now() < end, "the engine never went silent"); std::thread::sleep(Duration::from_millis(50)); }
        let added = host.append();
        std::thread::sleep(Duration::from_secs(8));
        added
    } else {
        let mut observer = Observer::default();
        let end = Instant::now() + Duration::from_secs(30);
        let seen = loop {
            assert!(Instant::now() < end, "the queue was never seen ending");
            tokio::time::sleep(Duration::from_secs(1)).await;
            let Ok(seen) = host.look().await else { continue };
            if observer.observe(&seen.status, false, Instant::now()) { break seen; }
        };
        let continued = keep_playing(&host, seen).await;
        std::thread::sleep(Duration::from_secs(1));
        continued
    };
    // What the engine has once it answers again, whatever the application believes.
    let end = Instant::now() + Duration::from_secs(20);
    let (status, entries) = loop {
        let engine = host.engine();
        if let (Ok(status), Ok(entries)) = (engine.status_lines(), engine.clone_queue_uris_for_test()) { break (status, entries); }
        assert!(Instant::now() < end, "the engine did not answer again");
    };
    let state = status.iter().find_map(|line| line.strip_prefix("state: ")).unwrap_or("?");
    let (coherent, app) = { let engine = host.engine(); (engine.ensure_queue_coherent_for_test(), engine.get_queue().len()) };
    println!("RESULT outcome={} coherent={coherent} app={app} engine={entries} state={state}",
        outcome.err().unwrap_or_else(|| "ok".into()));
}

#[test]
fn a_record_the_engine_takes_long_to_accept_is_appended_once() {
    use std::io::{BufRead, Write};
    let directory = std::env::temp_dir().join(format!("sonante-slow-add-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let socket = directory.join("mpd.sock");
    let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    let added = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = added.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            stream.write_all(b"OK MPD 0.24.0\n").unwrap();
            let mut lines = std::io::BufReader::new(stream.try_clone().unwrap()).lines();
            let mut command = lines.next().unwrap().unwrap();
            if command == "command_list_begin" { while command != "command_list_end" { command = lines.next().unwrap().unwrap(); } }
            let files = counted.load(Ordering::SeqCst);
            let reply = match command.as_str() {
                "status" => format!("state: stop\nplaylist: {}\nplaylistlength: {files}\n", files + 2),
                "playlistinfo" => (0..files).map(|n| format!("file: /music/new.flac\nPos: {n}\nId: {}\n", n + 1)).collect(),
                // Twice the time of any other command.
                "command_list_end" => { std::thread::sleep(Duration::from_millis(1200)); counted.fetch_add(1, Ordering::SeqCst); "Id: 1\n".into() }
                other => panic!("{other}"),
            };
            let _ = stream.write_all(format!("{reply}OK\n").as_bytes());
        }
    });
    let mut engine = crate::audio::AudioEngine::new(socket.to_str().unwrap(), "");
    let track = file_track("/music/new.flac");
    let result = engine.enqueue_tracks(vec![track], vec!["/music/new.flac".into()], crate::audio::QueueInsertPlacement::End);
    assert!(!matches!(&result, Err(error) if error != "PLAYBACK_PERSISTENCE_FAILED"), "{result:?}");
    assert_eq!((added.load(Ordering::SeqCst), engine.get_queue().len(), engine.ensure_queue_coherent_for_test()), (1, 1, true));
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn a_cue_track_is_appended_as_its_file_and_stretch() {
    use std::io::{BufRead, Write};
    let directory = std::env::temp_dir().join(format!("sonante-cue-add-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let socket = directory.join("mpd.sock");
    let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    // The engine as it answers: it knows files, and no address of the application.
    std::thread::spawn(move || {
        let mut entry: Option<Option<String>> = None;
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            stream.write_all(b"OK MPD 0.24.0\n").unwrap();
            let mut lines = std::io::BufReader::new(stream.try_clone().unwrap()).lines();
            let mut command = lines.next().unwrap().unwrap();
            if command == "command_list_begin" {
                command = lines.next().unwrap().unwrap();
                while lines.next().unwrap().unwrap() != "command_list_end" {}
            }
            let reply = if command == "status" {
                format!("state: stop\nplaylist: {}\nplaylistlength: {}\nOK\n", 2 + entry.iter().count(), entry.iter().count())
            } else if command == "playlistinfo" {
                let range = entry.clone().flatten().map(|range| format!("Range: {range}\n")).unwrap_or_default();
                entry.as_ref().map(|_| format!("file: /music/image.flac\n{range}Pos: 0\nId: 1\n")).unwrap_or_default() + "OK\n"
            } else if command == "addid \"/music/image.flac\" 0" {
                entry = Some(None);
                "Id: 1\nOK\n".into()
            } else if let Some(range) = command.strip_prefix("rangeid 1 ") {
                entry = Some(Some(range.trim_matches('"').replace(':', "-")));
                "OK\n".into()
            } else { "ACK [2@0] {addid} unsupported\n".into() };
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    let mut engine = crate::audio::AudioEngine::new(socket.to_str().unwrap(), "");
    let track = cue_track("/music/image.flac", 1);
    let result = engine.enqueue_tracks(vec![track.clone()], vec![track.uri.clone()], crate::audio::QueueInsertPlacement::End);
    assert!(!matches!(&result, Err(error) if error != "PLAYBACK_PERSISTENCE_FAILED"), "{result:?}");
    assert_eq!((engine.get_queue().len(), engine.ensure_queue_coherent_for_test()), (1, true));
    std::fs::remove_dir_all(directory).unwrap();
}
