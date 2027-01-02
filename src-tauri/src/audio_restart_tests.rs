use super::*;
use crate::audio::TrackMetadata;
use std::time::{Duration, Instant};

#[test]
fn the_phone_is_offered_another_try_only_when_sonante_is_not_already_at_it() {
    use StartupPlayback::{Ready, RecoveryRequired, Restoring};
    let unavailable = |reason| MpdHealth::Unavailable(reason);
    let running = MpdProcessObservation::Running;
    let gone = |reason| MpdProcessObservation::NotRunning(unavailable(reason));
    let lost = MpdHealth::Unavailable(MpdUnavailableReason::ProtocolUnavailable);
    let case = |startup, busy, process: &MpdProcessObservation, health: &MpdHealth, silent| judge(startup, busy, process, health, silent);
    assert_eq!(case(Ready, false, &running, &MpdHealth::Available, false), None);
    assert_eq!(case(RecoveryRequired, false, &running, &MpdHealth::Available, false), Some(Trouble::Failed));
    assert_eq!(case(Ready, false, &running, &MpdHealth::Available, true), Some(Trouble::NotResponding));
    assert_eq!(case(Ready, false, &running, &lost, false), Some(Trouble::NotResponding));
    for reason in [MpdUnavailableReason::ProcessExited, MpdUnavailableReason::StartupFailed] {
        assert_eq!(case(Ready, false, &gone(reason), &MpdHealth::Available, false), Some(Trouble::Failed));
    }
    assert_eq!(case(Ready, false, &gone(MpdUnavailableReason::WaitingForSource), &lost, false), Some(Trouble::WaitingSource));
    assert_eq!(case(Restoring, true, &gone(MpdUnavailableReason::ProcessExited), &lost, true), Some(Trouble::Starting));
    // A Save stops the engine for a moment: nothing is wrong.
    assert_eq!(case(Ready, true, &gone(MpdUnavailableReason::ProcessExited), &lost, true), None);
    assert_eq!([Trouble::Starting, Trouble::WaitingSource, Trouble::Failed, Trouble::NotResponding].map(Trouble::may_retry), [false, false, true, true]);
}

#[test]
fn only_one_restart_holds_the_playback_and_a_direct_volume_still_waits_for_its_confirmation() {
    let gate = Gate::new(Arc::new(crate::config_save_operation::Coordinator::new()));
    let mut config = AppConfig { first_run: false, audio_output_type: "alsa".into(), alsa_device: "hw:CARD=Fixture,DEV=0".into(), ..AppConfig::default() };
    let sent = std::cell::RefCell::new(Vec::new());
    let volume = std::cell::Cell::new(100);
    let engine = |command: &str| -> Result<Vec<String>, String> {
        sent.borrow_mut().push(command.to_owned());
        for line in command.lines() { if let Some(value) = line.strip_prefix("setvol ") { volume.set(value.parse::<u32>().unwrap()); } }
        Ok(vec![format!("volume: {}", volume.get()), "state: stop".into(), "songid: 7".into(), "playlist: 2".into()])
    };
    let start = |config: &AppConfig, pid| gate.bind(config, pid, Some(crate::direct_volume::Session::initialize(|command| engine(command)).unwrap()));
    let play = || gate.send_with("play", |_, command| engine(command));

    gate.commit_choice(&config);
    start(&config, 7);
    for before in [StartupPlayback::Ready, StartupPlayback::RecoveryRequired] {
        gate.set_startup(before);
        assert_eq!(gate.begin_audio_restart(), Some(before));
        assert_eq!(gate.begin_audio_restart(), None, "one at a time");
        assert_eq!(play().unwrap_err(), "PLAYBACK_STARTUP_PENDING");
        gate.clear();
        start(&config, 8);
        gate.set_startup(StartupPlayback::Ready);
        sent.borrow_mut().clear();
        assert!(play().unwrap_err().contains(crate::direct_volume::CONFIRM));
        assert!(!sent.borrow().iter().any(|command| command == "play" || command.contains("setvol")), "{:?}", sent.borrow());
    }
    // The choice that was confirmed on the desktop holds for the new engine, as at the opening.
    config.direct_volume_choice = config.direct_context();
    gate.commit_choice(&config);
    gate.clear();
    start(&config, 9);
    play().unwrap();
}

/// What the phone sees of the audio, from the same evidence as `observe`.
fn seen(gate: &Gate, supervisor: &Mutex<MpdSupervisor>) -> Option<Trouble> {
    let mut supervisor = supervisor.lock().unwrap();
    let process = supervisor.observe_health().unwrap();
    judge(gate.startup(), false, &process, supervisor.health(), false)
}

/// The engine of the app, on its null output: no sound device is opened. Run it alone, with a private
/// profile (XDG_CONFIG_HOME, XDG_RUNTIME_DIR and HOME), because the engine keeps its files there.
#[test]
#[ignore = "SONANTE_064_TEST_NULL_OUTPUT=1 SONANTE_064_QUALIFIED_MPD_RUNTIME_ROOT=<private runtime> and a private profile"]
fn a_lost_or_silent_engine_is_replaced_and_the_queue_waits_stopped_where_it_was() {
    assert!(crate::null_output_test_mode());
    let profile = crate::persistence::ensure_sonante_config_dir().unwrap();
    assert!(profile.starts_with("/tmp"), "never the profile in use");
    let files: Vec<_> = (0..3).map(|n| {
        let path = profile.join(format!("faixa-{n}.wav"));
        std::fs::write(&path, crate::jellyfin::tests::wav(30)).unwrap();
        path.to_str().unwrap().to_owned()
    }).collect();
    let track = |uri: &String| TrackMetadata { title: uri.clone(), artist: String::new(), album: String::new(), thumb: None, plex_image: None,
        media_locator: None, uri: uri.clone(), duration: Some(30.) };
    let config = AppConfig { first_run: false, audio_output_type: "shared".into(), ..AppConfig::default() };
    let gate = Arc::new(Gate::new(Arc::new(crate::config_save_operation::Coordinator::new())));
    std::fs::create_dir_all(MpdSupervisor::runtime_dir()).unwrap();
    let socket = MpdSupervisor::runtime_dir().join("mpd.socket").to_str().unwrap().to_owned();
    let mut owned = MpdSupervisor::new(&socket);
    owned.attach_playback_gate(gate.clone());
    // Nothing could be started at the opening.
    owned.mark_unavailable(MpdUnavailableReason::StartupFailed);
    let supervisor = Mutex::new(owned);
    let mut engine = AudioEngine::new(&socket, profile.to_str().unwrap());
    engine.attach_direct_playback(gate.clone());
    let audio = Mutex::new(engine);
    let raw = |command: &str| AudioEngine::send_command_to_socket(&socket, command).unwrap();
    let volume = || raw("status").iter().find_map(|line| line.strip_prefix("volume: ").map(str::to_owned));
    let pid = || supervisor.lock().unwrap().observed_process_pid().unwrap();
    let restore = || {
        // The null output binds no process to the gate; a shared output does.
        gate.bind(&config, pid(), None);
        gate.set_startup(StartupPlayback::Restoring);
        let mut audio = audio.lock().unwrap();
        let queue = audio.startup_queue_references();
        let uris: Vec<_> = queue.iter().map(|track| track.uri.clone()).collect();
        audio.restore_startup_queue_references_with_recovery(&queue, queue.clone(), &uris, pid(), Instant::now() + Duration::from_secs(10), true).map_err(|failure| failure.cause).unwrap();
        gate.set_startup(StartupPlayback::Ready);
    };

    assert_eq!(seen(&gate, &supervisor), Some(Trouble::Failed));
    assert!(!gate.begin_startup_retry(), "the retry of the desktop does not start an engine");
    gate.begin_audio_restart().unwrap();
    relaunch(&supervisor, &audio, &config, None, || Ok(())).unwrap();
    restore();
    assert_eq!(seen(&gate, &supervisor), None);

    for silent in [false, true] {
        audio.lock().unwrap().play_tracks(files.iter().map(&track).collect(), files.clone(), 1).unwrap();
        raw("setvol 37");
        for _ in 0..50 { if audio.lock().unwrap().get_status().unwrap().elapsed > 0.5 { break; } std::thread::sleep(Duration::from_millis(100)); }
        let playing = audio.lock().unwrap().get_status().unwrap();
        assert_eq!(playing.state, "play");
        supervisor.lock().unwrap().note_software_volume(&playing.volume);
        let lost = pid();
        assert_eq!(unsafe { libc::kill(lost as i32, if silent { libc::SIGSTOP } else { libc::SIGKILL }) }, 0);
        std::thread::sleep(Duration::from_millis(200));
        assert!(audio.lock().unwrap().probe_mpd().is_err());
        if silent { supervisor.lock().unwrap().mark_unavailable(MpdUnavailableReason::ProtocolUnavailable); }
        assert_eq!(seen(&gate, &supervisor), Some(if silent { Trouble::NotResponding } else { Trouble::Failed }));

        gate.begin_audio_restart().unwrap();
        let place = playing.current_media.clone().map(|media| (media, 12.5));
        relaunch(&supervisor, &audio, &config, place, || Ok(())).unwrap();
        assert_ne!(pid(), lost);
        assert_ne!(unsafe { libc::kill(lost as i32, 0) }, 0, "the old engine is gone");
        assert!(raw("playlistinfo").is_empty());
        restore();
        assert_eq!(seen(&gate, &supervisor), None);
        std::thread::sleep(Duration::from_millis(500));
        let raw_state = raw("status");
        assert!(raw_state.iter().any(|line| line == "state: stop"), "nothing plays by itself: {raw_state:?}");
        assert_eq!(volume().as_deref(), Some("37"), "the level is the one that was there");
        let phone = crate::remote_bridge::phone_snapshot(&audio.lock().unwrap().get_status().unwrap());
        assert_eq!((phone.available, phone.state.as_str(), phone.index, phone.elapsed), (true, "pause", Some(1), 12.5));
        assert_eq!(raw("playlistinfo").iter().filter(|line| line.starts_with("file: ")).count(), 3);
        audio.lock().unwrap().play(false).unwrap();
        let back = audio.lock().unwrap().get_status().unwrap();
        assert!(back.state == "play" && back.elapsed >= 12.0, "{} {}", back.state, back.elapsed);
    }

    supervisor.lock().unwrap().stop().unwrap();
}

/// At the end of the queue the engine answers nothing while its output closes. With the process
/// alive, only a silence that goes on is told, to the computer, the Appliance and the phone.
#[test]
fn a_short_silence_of_the_engine_is_not_told_and_a_dead_process_is_at_once() {
    use std::io::{BufRead, BufReader, Write};
    use std::sync::atomic::{AtomicBool, Ordering};
    let folder = tempfile::tempdir().unwrap();
    let socket = folder.path().join("mpd.socket").to_str().unwrap().to_owned();
    let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    let mute = Arc::new(AtomicBool::new(false));
    let silenced = mute.clone();
    std::thread::spawn(move || {
        let mut held = Vec::new();
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            if silenced.load(Ordering::SeqCst) { held.push(stream); continue; }
            let _ = stream.write_all(b"OK MPD 0.24.0\n");
            let mut line = String::new();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            if reader.read_line(&mut line).unwrap_or(0) == 0 { continue; }
            let answer: &[u8] = if line.starts_with("status") { b"volume: 100\nstate: stop\nplaylistlength: 0\nOK\n" } else { b"OK\n" };
            let _ = stream.write_all(answer);
        }
    });
    let mut supervisor = MpdSupervisor::new_with_runtime_paths(std::path::Path::new(&socket), &folder.path().join("mpd.pid"));
    let child = std::process::Command::new("sleep").arg("60").spawn().unwrap();
    let pid = child.id();
    supervisor.set_process_for_test(child, false);
    let supervisor = Mutex::new(supervisor);
    let audio = Mutex::new(AudioEngine::new(&socket, ""));
    let gate = Gate::new(Arc::new(crate::config_save_operation::Coordinator::new()));
    // What the computer and the Appliance read, and what the phone is told.
    let read = || {
        let snapshot = crate::collect_mpd_status_snapshot(&supervisor, &audio).unwrap();
        let mut supervisor = supervisor.lock().unwrap();
        let process = supervisor.observe_health().unwrap();
        let phone = judge(gate.startup(), false, &process, supervisor.health(), false);
        (snapshot.health, snapshot.playback.is_some(), phone)
    };
    let told = |reason| (MpdHealth::Unavailable(reason), false, Some(Trouble::NotResponding));
    assert_eq!(read(), (MpdHealth::Available, true, None));
    for _ in 0..2 {
        mute.store(true, Ordering::SeqCst);
        let since = Instant::now();
        while since.elapsed() < Duration::from_millis(1500) {
            assert_eq!(read(), (MpdHealth::Available, false, None));
        }
        mute.store(false, Ordering::SeqCst);
        assert_eq!(read(), (MpdHealth::Available, true, None), "an answer starts the count again");
    }
    mute.store(true, Ordering::SeqCst);
    let since = Instant::now();
    let seen = loop {
        let seen = read();
        if seen.0 != MpdHealth::Available { break seen; }
        assert!(since.elapsed() < Duration::from_secs(6), "a silence that goes on is told");
    };
    assert!(since.elapsed() >= Duration::from_secs(3), "{:?}", since.elapsed());
    assert_eq!(seen, told(MpdUnavailableReason::ProtocolUnavailable));
    mute.store(false, Ordering::SeqCst);
    assert_eq!(read(), (MpdHealth::Available, true, None));
    mute.store(true, Ordering::SeqCst);
    assert_eq!(unsafe { libc::kill(pid as i32, libc::SIGKILL) }, 0);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(read(), (MpdHealth::Unavailable(MpdUnavailableReason::ProcessExited), false, Some(Trouble::Failed)));
}
