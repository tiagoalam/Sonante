use super::*;
use crate::jellyfin::tests::{fail, json, Active, Reply, Request, Server};
use serde_json::json as j;

fn play(core: &mut Core, start: Instant, second: u64, elapsed: f64, running: bool, source: Source, account: &str) -> (Option<Pending>, bool) {
    core.observe(Sample {
        at: start + Duration::from_secs(second), utc: utc() + second, running, stopped: false, gap: false, elapsed, duration: 100.,
        playing: Some(Playing { source, account: account.into(), item: "17".into(), queue_index: 0 }),
    })
}
fn enabled(source: Source) -> Core {
    let mut core = Core::new(File::default());
    core.set_enabled(source, true);
    core
}

#[test]
fn a_play_counts_once_through_pause_seek_and_reconnection_and_only_for_its_source() {
    let mut core = enabled(Source::Navidrome);
    let start = Instant::now();
    let mut announced = 0;
    for second in 0..=49 {
        announced += play(&mut core, start, second, second as f64, true, Source::Navidrome, "a").0.is_some() as usize;
    }
    assert!(core.file.pending.is_empty(), "half of the track was not heard yet");
    // Paused, then a jump ahead: neither gives listening time.
    play(&mut core, start, 60, 49., false, Source::Navidrome, "a");
    play(&mut core, start, 61, 80., true, Source::Navidrome, "a");
    assert!(core.file.pending.is_empty());
    // A reconnection is an uncertain snapshot, then the same track again.
    core.observe(Sample { at: start + Duration::from_secs(62), utc: 0, playing: None, running: false, stopped: false, gap: true, elapsed: 0., duration: 0. });
    for second in 63..=75 {
        announced += play(&mut core, start, second, second as f64 + 20., true, Source::Navidrome, "a").0.is_some() as usize;
    }
    assert_eq!(core.file.pending.len(), 1);
    assert_eq!(announced, 1);
    // The other sources have their key off: nothing is kept for them.
    for second in 0..=70 {
        let (now, changed) = play(&mut core, start, 100 + second, second as f64, true, Source::Plex, "p");
        assert!(now.is_none() && !changed);
    }
    assert_eq!(core.file.pending.len(), 1);
}

#[test]
fn off_from_the_factory_and_turning_off_discards_what_waits() {
    let mut core = Core::new(File::default());
    assert!(!core.any_enabled());
    let start = Instant::now();
    for second in 0..=70 {
        let (now, changed) = play(&mut core, start, second, second as f64, true, Source::Jellyfin, "a");
        assert!(now.is_none() && !changed);
    }
    assert!(core.due(u64::MAX).is_none(), "off: no request");
    core.set_enabled(Source::Jellyfin, true);
    core.file.pending.push(Pending { id: 9, source: Source::Jellyfin, account: "a".into(), item: "17".into(), started_at: utc(), next_attempt: 0, attempts: 0 });
    core.set_enabled(Source::Jellyfin, false);
    assert!(core.file.pending.is_empty());
}

#[test]
fn what_waits_is_kept_on_disk_and_tried_again_later() {
    let mut core = enabled(Source::Plex);
    let start = Instant::now();
    for second in 0..=60 { play(&mut core, start, second, second as f64, true, Source::Plex, "p"); }
    let job = core.due(u64::MAX).unwrap();
    let now = utc() + 100;
    core.settle(job.id, &Err("PLEX_OFFLINE".into()), now);
    assert!(core.due(now).is_none());
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("server-listens.json");
    write(&path, &core.file).unwrap();
    let mut restored = Core::new(load(&path).unwrap());
    let job = restored.due(now + 3600).unwrap();
    assert_eq!((job.item.as_str(), job.attempts), ("17", 1));
    restored.settle(job.id, &Ok(()), now);
    assert!(restored.due(u64::MAX).is_none());
}

fn server(down: Arc<AtomicBool>) -> Server {
    Server::start(move |request: &Request| -> Reply {
        if down.load(Ordering::SeqCst) { return fail(503); }
        if request.path.ends_with("/rest/scrobble.view") { return json(j!({"subsonic-response": {"status": "ok", "version": "1.16.1"}})); }
        if request.path.contains("/UserPlayedItems/") { return json(j!({"Played": true})); }
        fail(404)
    })
}
fn job(source: Source, account: String, item: &str) -> Pending {
    Pending { id: 1, source, account, item: item.into(), started_at: 1_700_000_000, next_attempt: 0, attempts: 0 }
}

#[tokio::test]
async fn subsonic_is_told_with_the_time_and_again_after_it_comes_back() {
    let down = Arc::new(AtomicBool::new(true));
    let server = server(down.clone());
    let reporter = Reporter::Navidrome(crate::navidrome::test_reporter(&server.url));
    let report = job(Source::Navidrome, reporter.account().unwrap(), "song-1");
    assert!(send(&reporter, &report, true).await.is_err());
    down.store(false, Ordering::SeqCst);
    let before = server.seen().len();
    send(&reporter, &report, true).await.unwrap();
    send(&reporter, &report, false).await.unwrap();
    let seen = server.seen().split_off(before);
    assert_eq!(seen.len(), 2);
    for part in ["id=song-1", "time=1700000000000", "submission=true"] { assert!(seen[0].contains(part), "{part}"); }
    assert!(seen[1].contains("submission=false") && !seen[1].contains("time="));
    // Another person's report is never sent.
    assert!(send(&reporter, &job(Source::Navidrome, "other".into(), "song-1"), true).await.is_err());
    assert_eq!(server.seen().len(), before + 2);
}

#[tokio::test]
async fn jellyfin_is_told_once_with_the_date_of_the_play() {
    let server = server(Arc::new(AtomicBool::new(false)));
    let active = Active::session(&server).await;
    let reporter = Reporter::Jellyfin(active.reporter());
    let song = crate::jellyfin::tests::song_id(1);
    send(&reporter, &job(Source::Jellyfin, reporter.account().unwrap(), &song), true).await.unwrap();
    let seen = server.seen();
    assert_eq!(seen.len(), 1);
    assert!(seen[0].starts_with(&format!("POST /jelly/UserPlayedItems/{song}?userId=")), "{}", seen[0]);
    assert!(seen[0].contains("datePlayed=2023-11-14T22%3A13%3A20"), "{}", seen[0]);
}

#[tokio::test]
async fn plex_is_told_to_mark_the_track_as_played_and_nothing_else() {
    let server = Server::start(|request: &Request| -> Reply {
        if request.path.ends_with("/identity") { return json(j!({"MediaContainer": {"machineIdentifier": "fixture-machine-id"}})); }
        if request.path.ends_with("/library/sections") { return json(j!({"MediaContainer": {"Directory": []}})); }
        if request.path.ends_with("/:/scrobble") { return json(j!({})); }
        fail(404)
    });
    let config = crate::config::AppConfig {
        plex_url: server.url.trim_end_matches('/').to_string(), plex_token: "TEST_ACCOUNT_TOKEN".into(),
        plex_server_id: Some("fixture-machine-id".into()), ..Default::default()
    };
    let reporter = Reporter::Plex { client: crate::plex::PlexClient::playback_client_for_test(&config) };
    send(&reporter, &job(Source::Plex, reporter.account().unwrap(), "117"), true).await.unwrap_or_else(|e| panic!("{e}: {:?}", server.seen()));
    let scrobbles = server.seen().into_iter().filter(|line| line.contains("/:/scrobble")).collect::<Vec<_>>();
    assert_eq!(scrobbles.len(), 1);
    assert!(scrobbles[0].starts_with("PUT /jelly/:/scrobble?identifier=com.plexapp.plugins.library&key=117&"), "{}", scrobbles[0]);
    assert!(server.seen().iter().all(|line| line.starts_with("GET ") || line.contains("/:/scrobble")));
}

struct Fake { path: PathBuf, url: String }
impl Env for Fake {
    fn load(&self) -> Result<File, String> { load(&self.path) }
    fn save(&self, file: &File) -> Result<(), String> { write(&self.path, file) }
    fn plex_account(&self, _: &str) -> Option<String> { None }
    async fn reporter(&self, _: Source) -> Result<Reporter, String> { Ok(Reporter::Navidrome(crate::navidrome::test_reporter(&self.url))) }
}
static CLOCK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
struct Running { sender: mpsc::Sender<Command>, view: Arc<Mutex<Status>>, active: Arc<AtomicBool>, task: tokio::task::JoinHandle<()> }
fn mount(path: &std::path::Path, url: &str) -> Running {
    let (sender, receiver) = mpsc::channel(128);
    let (view, active) = (Arc::new(Mutex::new(Status::default())), Arc::new(AtomicBool::new(false)));
    let task = tokio::spawn(run(Fake { path: path.to_path_buf(), url: url.into() }, view.clone(), active.clone(), receiver, std::sync::mpsc::channel().0));
    Running { sender, view, active, task }
}
impl Running {
    async fn key(&self, enabled: bool) -> Status {
        let (reply, read) = oneshot::channel();
        self.sender.send(Command::Set(Source::Navidrome, enabled, reply)).await.ok().unwrap();
        read.await.unwrap().unwrap()
    }
    /// The engine's status of a server track, as `listening_history` hands it over, once a second.
    async fn listen(&self, account: &str, seconds: u64) {
        let locator = MediaLocator::Navidrome { connection_id: "c".into(), song_id: "song-1".into(), account_id: Some(account.into()) };
        let status: PlaybackStatus = serde_json::from_value(serde_json::json!({
            "snapshot_consistent": true, "state": "play", "elapsed": 0.0, "duration": 40.0, "audio_format": "", "title": "", "artist": "", "album": "",
            "current_media": {"kind": "navidrome", "connection_id": "c", "song_id": "song-1", "queue_index": 0},
            "options": {"repeat": false, "single": "off", "random": false}, "volume": {"value": 0, "muted": false, "writable": false, "available": false, "backend": "unavailable"}, "is_updating": false,
        })).unwrap();
        let track = TrackMetadata { title: "t".into(), artist: "a".into(), album: "b".into(), thumb: None, plex_image: None, media_locator: Some(locator), uri: String::new(), duration: Some(40.) };
        // Each play happens later than the one before.
        let start = Instant::now() + Duration::from_secs(CLOCK.fetch_add(1000, Ordering::SeqCst));
        for second in 0..=seconds {
            let mut seen = observed(&status, Some(&track));
            // `observed` drops a source that is off in this process; the loop is what is tested here.
            seen.media = Some((Source::Navidrome, "song-1".into(), Some(account.into()), 0));
            seen.at = start + Duration::from_secs(second);
            seen.elapsed = second as f64;
            self.sender.send(Command::Observe(seen)).await.ok().unwrap();
        }
    }
    async fn stop(self) { drop(self.sender); self.task.await.unwrap(); }
}
async fn until(what: impl Fn() -> bool) {
    for _ in 0..500 { if what() { return; } tokio::time::sleep(Duration::from_millis(10)).await; }
    panic!("never happened");
}

#[tokio::test]
async fn the_mounted_loop_sends_keeps_through_a_restart_and_stops_when_turned_off() {
    let down = Arc::new(AtomicBool::new(false));
    let server = server(down.clone());
    let account = Reporter::Navidrome(crate::navidrome::test_reporter(&server.url)).account().unwrap();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("server-listens.json");
    let submitted = || server.seen().iter().filter(|line| line.contains("submission=true")).count();

    let running = mount(&path, &server.url);
    running.listen(&account, 30).await;
    until(|| running.view.lock().unwrap().available).await;
    assert!(!running.active.load(Ordering::SeqCst) && server.seen().is_empty(), "off: no request");
    assert!(running.key(true).await.navidrome.enabled);
    assert!(running.active.load(Ordering::SeqCst));
    running.listen(&account, 30).await;
    until(|| submitted() == 1 && running.view.lock().unwrap().navidrome.pending == 0).await;
    assert_eq!(server.seen().iter().filter(|line| line.contains("submission=false")).count(), 1, "announced once");

    // Another person's play waits while the server is away, and survives the restart.
    down.store(true, Ordering::SeqCst);
    running.listen("someone-else", 30).await;
    until(|| running.view.lock().unwrap().navidrome.error.is_some()).await;
    running.stop().await;
    let running = mount(&path, &server.url);
    until(|| running.view.lock().unwrap().navidrome.pending == 1).await;
    assert!(running.view.lock().unwrap().navidrome.enabled);
    assert_eq!(running.key(false).await.navidrome.pending, 0);
    assert!(!running.active.load(Ordering::SeqCst));
    running.stop().await;
    assert_eq!(load(&path).unwrap().pending.len(), 0);
}

// "Now playing": the mounted loop against a Jellyfin and a Plex that write down what they are told.
struct Screen { path: PathBuf, reporter: Reporter }
impl Env for Screen {
    fn load(&self) -> Result<File, String> { load(&self.path) }
    fn save(&self, file: &File) -> Result<(), String> { write(&self.path, file) }
    fn plex_account(&self, _: &str) -> Option<String> { self.reporter.account() }
    async fn reporter(&self, _: Source) -> Result<Reporter, String> { Ok(self.reporter.clone()) }
}
/// Every request as one line, the body included, and a switch that takes the server down.
fn screen_server() -> (Server, Arc<Mutex<Vec<String>>>, Arc<AtomicBool>) {
    let (lines, down) = (Arc::new(Mutex::new(Vec::new())), Arc::new(AtomicBool::new(false)));
    let (log, off) = (lines.clone(), down.clone());
    let server = Server::start(move |request: &Request| -> Reply {
        if request.path.ends_with("/identity") { return json(j!({"MediaContainer": {"machineIdentifier": "fixture-machine-id"}})); }
        if request.path.ends_with("/library/sections") { return json(j!({"MediaContainer": {"Directory": []}})); }
        let mut query = request.query.iter().filter(|(key, _)| *key != "X-Plex-Token").map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>();
        query.sort();
        log.lock().unwrap().push(format!("{} {} {} {}", request.method, request.path, query.join("&"), request.body()));
        if off.load(Ordering::SeqCst) { return fail(503); }
        json(j!({"Played": true}))
    });
    (server, lines, down)
}
struct Show { running: Running, source: Source, account: Option<String>, start: Instant, lines: Arc<Mutex<Vec<String>>>, second: std::cell::Cell<u64> }
impl Show {
    fn lines(&self) -> Vec<String> { self.lines.lock().unwrap().clone() }
    fn told(&self) -> Vec<String> { self.lines().into_iter().filter(|line| line.contains("Sessions/Playing") || line.contains("/:/timeline")).collect() }
    fn counted(&self) -> Vec<String> { self.lines().into_iter().filter(|line| line.contains("UserPlayedItems") || line.contains("/:/scrobble")).collect() }
    async fn see(&self, item: &str, state: &str, elapsed: f64) {
        self.second.set(self.second.get() + 1);
        let media = (state != "stop").then(|| (self.source, item.to_owned(), self.account.clone(), 0));
        self.running.sender.send(Command::Observe(Observed {
            at: self.start + Duration::from_secs(self.second.get()), utc: utc(), media, server: "fixture-machine-id".into(),
            running: state == "play", stopped: state == "stop", gap: false, elapsed, duration: 40.,
        })).await.ok().unwrap();
    }
    async fn key(&self, enabled: bool) {
        let (reply, read) = oneshot::channel();
        self.running.sender.send(Command::Set(self.source, enabled, reply)).await.ok().unwrap();
        read.await.unwrap().unwrap();
    }
    /// The next report, which has to be the only new one.
    async fn next(&self, before: usize) -> String {
        until(|| self.told().len() > before).await;
        tokio::time::sleep(Duration::from_millis(40)).await;
        let told = self.told();
        assert_eq!(told.len(), before + 1, "{told:#?}");
        told[before].clone()
    }
}
fn show(path: &std::path::Path, source: Source, reporter: Reporter, lines: Arc<Mutex<Vec<String>>>) -> Show {
    // Plex observations carry no account: the selected server gives it.
    let account = (source != Source::Plex).then(|| reporter.account().unwrap());
    let (sender, receiver) = mpsc::channel(128);
    let (view, active) = (Arc::new(Mutex::new(Status::default())), Arc::new(AtomicBool::new(false)));
    let task = tokio::spawn(run(Screen { path: path.to_path_buf(), reporter }, view.clone(), active.clone(), receiver, std::sync::mpsc::channel().0));
    Show { running: Running { sender, view, active, task }, source, account, start: Instant::now(), lines, second: Default::default() }
}

/// The same story for both servers; `has` says how each one spells a report.
async fn a_listen_as_the_server_sees_it(show: Show, down: Arc<AtomicBool>, items: [&str; 2], has: impl Fn(&str, &str, &str, u64)) {
    let [first, second] = items;
    for elapsed in 0..30 { show.see(first, "play", elapsed as f64).await; }
    until(|| show.running.view.lock().unwrap().available).await;
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(show.lines().is_empty(), "off: no request at all, {:?}", show.lines());
    show.key(true).await;

    show.see(first, "play", 0.).await;
    has(&show.next(0).await, "start", first, 0);
    show.see(first, "play", 1.).await;
    show.see(first, "pause", 1.5).await;
    has(&show.next(1).await, "paused", first, 1);
    show.see(first, "play", 1.5).await;
    has(&show.next(2).await, "playing", first, 1);
    // A seek, then a quiet stretch with one report every ten seconds.
    show.see(first, "play", 12.).await;
    has(&show.next(3).await, "playing", first, 12);
    for elapsed in 13..=21 { show.see(first, "play", elapsed as f64).await; }
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert_eq!(show.told().len(), 4, "nothing to say yet: {:#?}", show.told());
    show.see(first, "play", 22.).await;
    has(&show.next(4).await, "playing", first, 22);
    for elapsed in 23..=31 { show.see(first, "play", elapsed as f64).await; }
    until(|| show.counted().len() == 1).await;

    // The next track: the old activity ends and another starts.
    show.see(second, "play", 0.).await;
    until(|| show.told().len() >= 7).await;
    let told = show.told();
    // The stop says where the last report was, moved on by the clock; these observations run ahead of it.
    has(&told[told.len() - 2], "stopped", first, 22);
    has(&told[told.len() - 1], "start", second, 0);
    // The end of the queue.
    show.see(second, "stop", 0.).await;
    has(&show.next(told.len()).await, "stopped", second, 0);
    assert_eq!(show.counted().len(), 1, "one play, counted once: {:#?}", show.counted());

    // A server that is away: the reports are lost, not kept.
    down.store(true, Ordering::SeqCst);
    let before = show.told().len();
    show.see(first, "play", 0.).await;
    until(|| show.told().len() == before + 1).await;
    show.see(first, "stop", 0.).await;
    until(|| show.told().len() == before + 2).await;
    down.store(false, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert_eq!(show.told().len(), before + 2, "nothing is sent again");
    let waiting = { let view = show.running.view.lock().unwrap(); view.jellyfin.pending + view.plex.pending };
    assert_eq!(waiting, 0);

    // Turning the key off removes the activity, and then nothing more is asked.
    show.see(first, "play", 2.).await;
    has(&show.next(before + 2).await, "start", first, 2);
    show.key(false).await;
    has(&show.next(before + 3).await, "stopped", first, 2);
    let all = show.lines().len();
    show.see(second, "play", 0.).await;
    show.see(second, "play", 30.).await;
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert_eq!(show.lines().len(), all);

    // Closing the app while something plays removes it too.
    show.key(true).await;
    show.see(second, "play", 3.).await;
    has(&show.next(before + 4).await, "start", second, 3);
    let lines = show.lines.clone();
    show.running.stop().await;
    let told = || lines.lock().unwrap().iter().filter(|line| line.contains("Sessions/Playing") || line.contains("/:/timeline")).cloned().collect::<Vec<_>>();
    until(|| told().len() == before + 6).await;
    has(told().last().unwrap(), "stopped", second, 3);
}

#[tokio::test]
async fn jellyfin_shows_what_plays_and_counts_it_once() {
    let (server, lines, down) = screen_server();
    let active = Active::session(&server).await;
    let directory = tempfile::tempdir().unwrap();
    let show = show(&directory.path().join("server-listens.json"), Source::Jellyfin, Reporter::Jellyfin(active.reporter()), lines);
    let songs = [crate::jellyfin::tests::song_id(1), crate::jellyfin::tests::song_id(2)];
    a_listen_as_the_server_sees_it(show, down, [&songs[0], &songs[1]], |line, what, item, second| {
        let (path, body) = line.split_once(" {").unwrap();
        let body: serde_json::Value = serde_json::from_str(&format!("{{{body}")).unwrap();
        let route = match what { "start" => "/jelly/Sessions/Playing ", "stopped" => "/jelly/Sessions/Playing/Stopped ", _ => "/jelly/Sessions/Playing/Progress " };
        assert!(path.starts_with(&format!("POST {route}")), "{what}: {line}");
        assert_eq!(body["ItemId"], *item, "{line}");
        let at = body["PositionTicks"].as_u64().unwrap() / 10_000_000;
        assert!(at >= second && at <= second + 1, "{what} at {second}: {line}");
        assert!(body["PlaySessionId"].as_str().is_some_and(|id| id.starts_with("sonante-")));
        match what {
            // Closed as failed: the server drops the activity and counts nothing by itself.
            "stopped" => assert_eq!(body["Failed"], true, "{line}"),
            _ => assert_eq!(body["IsPaused"], what == "paused", "{line}"),
        }
    }).await;
}

#[tokio::test]
async fn plex_shows_what_plays_and_counts_it_once() {
    let (server, lines, down) = screen_server();
    let config = crate::config::AppConfig {
        plex_url: server.url.trim_end_matches('/').to_string(), plex_token: "TEST_ACCOUNT_TOKEN".into(),
        plex_server_id: Some("fixture-machine-id".into()), ..Default::default()
    };
    let directory = tempfile::tempdir().unwrap();
    let reporter = Reporter::Plex { client: crate::plex::PlexClient::playback_client_for_test(&config) };
    let show = show(&directory.path().join("server-listens.json"), Source::Plex, reporter, lines);
    a_listen_as_the_server_sees_it(show, down, ["117", "118"], |line, what, item, second| {
        assert!(line.starts_with("GET /jelly/:/timeline "), "{line}");
        let state = match what { "start" => "playing", other => other };
        for part in [format!("ratingKey={item}&"), format!("key=/library/metadata/{item}&"), format!("state={state}&"), "duration=40000".into()] {
            assert!(line.contains(&part), "{what}: {part} in {line}");
        }
        let time: u64 = line.split("time=").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
        assert!(time / 1000 >= second && time / 1000 <= second + 1, "{what} at {second}: {line}");
    }).await;
}

#[test]
fn the_plex_timeline_never_reaches_where_the_server_would_count_by_itself() {
    let (server, lines, _) = screen_server();
    let config = crate::config::AppConfig {
        plex_url: server.url.trim_end_matches('/').to_string(), plex_token: "TEST_ACCOUNT_TOKEN".into(),
        plex_server_id: Some("fixture-machine-id".into()), ..Default::default()
    };
    let reporter = Reporter::Plex { client: crate::plex::PlexClient::playback_client_for_test(&config) };
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    for phase in [presence::Phase::Progress, presence::Phase::Stop] {
        runtime.block_on(reporter.playing(&presence::Report { phase, item: "117".into(), session: "s".into(), paused: false, position: 40., duration: 40. })).unwrap();
    }
    let seen = lines.lock().unwrap().clone();
    assert!(seen.len() == 2 && seen.iter().all(|line| line.contains("time=35600")), "{seen:#?}");
}
