// AUDIO-RELIABILITY-03: an unavailable audio engine must not make the logical
// queue unrecoverable, and must never be read as evidence about the queue.
use super::*;
use super::reliability_tests::fixture;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;

fn track(uri: &str, title: &str) -> TrackMetadata {
    TrackMetadata { title: title.into(), artist: "Fixture".into(), album: "Fixture".into(), thumb: None, plex_image: None,
        media_locator: None, uri: uri.into(), duration: Some(120.0) }
}

/// A destination engine that accepts exactly one queue rebuild batch.
fn destination_mpd(reply: &'static str) -> (String, std::thread::JoinHandle<String>) {
    static ID: AtomicU64 = AtomicU64::new(0);
    let path = std::env::temp_dir().join(format!("sonante-recovery-{}-{}.sock", std::process::id(), ID.fetch_add(1, Ordering::Relaxed)));
    let listener = UnixListener::bind(&path).unwrap();
    let socket = path.to_string_lossy().into_owned();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.write_all(b"OK MPD 0.23.5\n").unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut batch = String::new();
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert!(!line.is_empty(), "closed before the command list ended");
            batch.push_str(&line);
            if line.trim() == "command_list_end" { break; }
        }
        stream.write_all(reply.as_bytes()).unwrap();
        std::fs::remove_file(path).unwrap();
        batch
    });
    (socket, server)
}

fn absent_engine(queue: Vec<TrackMetadata>, started_before: bool) -> AudioEngine {
    let mut engine = fixture();
    engine.socket_path = "/nonexistent/sonante-absent-engine.sock".into();
    engine.queue = queue;
    engine.restored_resume = Some(PlaybackResumeSnapshot { queue_index: 1.min(engine.queue.len().saturating_sub(1)), elapsed: 42.5, state: PlaybackState::Playing });
    if started_before {
        // Normal operation, then the engine is lost.
        assert_eq!(engine.startup_restore, StartupQueueRestore::Ready);
        assert!(engine.declare_engine_unavailable());
    } else {
        // The engine never started: the cached queue is still pending.
        engine.startup_restore = StartupQueueRestore::Pending;
        engine.fail_startup_queue_restore_engine_absent();
    }
    assert!(engine.engine_unavailable());
    engine
}

fn queue_of_three() -> Vec<TrackMetadata> {
    // Order, duplicates and metadata are identity.
    vec![track("a.flac", "A"), track("a.flac", "A again"), track("c.flac", "C")]
}

#[test]
fn engine_that_never_started_with_an_intact_cache_recovers_the_route_without_asking_the_engine() {
    for started_before in [false, true] {
        let mut engine = absent_engine(queue_of_three(), started_before);
        let uris: Vec<String> = engine.queue.iter().map(|t| t.uri.clone()).collect();
        let resolved = engine.capture_device_switch_queue().unwrap().bind_resolved_uris(uris).unwrap();
        // The socket does not exist: any MPD query would fail. The logical cursor is the snapshot.
        let saved = engine.prepare_reserved_route_save(&resolved).unwrap().unwrap();
        assert_eq!((saved.queue_index, saved.elapsed, saved.state, saved.selected_track), (1, 42.5, PlaybackState::Paused, true));
        let (socket, server) = destination_mpd("OK\n");
        engine.socket_path = socket;
        assert_eq!(engine.restore_for_route_save(Some(saved), &resolved).unwrap(), DeviceSwitchRestoreOutcome::Complete);
        let batch = server.join().unwrap();
        // Order and duplicates rebuilt in the new engine; no transport command, hence no autoplay.
        let adds: Vec<&str> = batch.lines().filter(|l| l.starts_with("add ")).collect();
        assert_eq!(adds, vec!["add \"a.flac\"", "add \"a.flac\"", "add \"c.flac\""]);
        assert!(!batch.contains("play ") && !batch.contains("pause ") && !batch.contains("seek"));
        assert_eq!(engine.startup_restore, StartupQueueRestore::Ready);
        assert!(engine.queue_coherent && !engine.engine_unavailable());
        assert_eq!(engine.queue.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["A", "A again", "C"]);
        assert_eq!(engine.restored_resume, Some(PlaybackResumeSnapshot { queue_index: 1, elapsed: 42.5, state: PlaybackState::Paused }));
    }
}

#[test]
fn empty_queue_with_an_absent_engine_recovers_with_nothing_to_restore() {
    let mut engine = absent_engine(Vec::new(), true);
    let resolved = engine.capture_device_switch_queue().unwrap().bind_resolved_uris(Vec::new()).unwrap();
    assert_eq!(engine.prepare_reserved_route_save(&resolved).unwrap(), None);
    let (socket, server) = destination_mpd("OK\n");
    engine.socket_path = socket;
    engine.restore_for_route_save(None, &resolved).unwrap();
    assert!(!server.join().unwrap().contains("add "));
    assert_eq!(engine.startup_restore, StartupQueueRestore::Ready);
}

#[test]
fn absence_is_never_declared_for_an_uncertain_reserved_or_failed_queue() {
    // Uncertain after an ambiguous or destructive operation.
    let mut uncertain = fixture();
    uncertain.mark_queue_uncertain();
    assert!(!uncertain.declare_engine_unavailable());
    assert!(uncertain.capture_device_switch_queue().is_err());
    // Restoration already failed: the protection stays.
    let mut failed = fixture();
    failed.startup_restore = StartupQueueRestore::Pending;
    failed.fail_startup_queue_restore();
    assert!(!failed.declare_engine_unavailable());
    assert_eq!(failed.startup_restore, StartupQueueRestore::Failed);
    assert!(failed.capture_device_switch_queue().is_err());
    // Startup failure that is not an absent engine still fails closed.
    let mut present = fixture();
    present.startup_restore = StartupQueueRestore::Pending;
    present.fail_startup_queue_restore();
    assert_eq!(present.startup_restore, StartupQueueRestore::Failed);
    // An uncertain queue cannot be turned into a recoverable one by calling the engine absent.
    let mut engine = fixture();
    engine.startup_restore = StartupQueueRestore::Pending;
    engine.queue_coherent = false;
    engine.fail_startup_queue_restore_engine_absent();
    assert_eq!(engine.startup_restore, StartupQueueRestore::Failed);
}

#[test]
fn concurrent_reservation_is_refused_with_a_distinct_reason_and_pending_restore_is_not_absence() {
    let mut engine = absent_engine(queue_of_three(), true);
    let first = engine.capture_device_switch_queue().unwrap();
    let error = engine.capture_device_switch_queue().err().unwrap();
    assert!(error.starts_with("AUDIO_QUEUE_RESERVED_BY_ANOTHER_OPERATION"), "{error}");
    drop(first);
    let mut restoring = fixture();
    restoring.startup_restore = StartupQueueRestore::Pending;
    let error = restoring.capture_device_switch_queue().err().unwrap();
    assert!(error.starts_with("AUDIO_QUEUE_RESTORE_IN_PROGRESS"), "{error}");
}

#[test]
fn only_route_recovery_may_reserve_the_queue_of_an_absent_engine() {
    let mut engine = absent_engine(queue_of_three(), false);
    // Source removal, queue edits and every other structural owner stay fenced.
    assert!(engine.reserve_queue_structure().is_none());
    assert!(engine.ensure_startup_queue_ready().unwrap_err().starts_with("AUDIO_ENGINE_UNAVAILABLE"));
    assert!(!engine.startup_queue_pending());
}

#[test]
fn failed_destination_restore_preserves_the_queue_and_keeps_the_protection_explicit() {
    let mut engine = absent_engine(queue_of_three(), false);
    let uris: Vec<String> = engine.queue.iter().map(|t| t.uri.clone()).collect();
    let resolved = engine.capture_device_switch_queue().unwrap().bind_resolved_uris(uris).unwrap();
    let saved = engine.prepare_reserved_route_save(&resolved).unwrap();
    let (socket, server) = destination_mpd("ACK [50@0] {add} rejected\n");
    engine.socket_path = socket;
    assert_eq!(engine.restore_for_route_save(saved, &resolved), Err("PLAYBACK_QUEUE_UNCERTAIN".into()));
    server.join().unwrap();
    // Nothing is discarded; the queue is explicitly uncertain, not silently empty or healthy.
    assert_eq!(engine.queue.len(), 3);
    assert!(engine.ensure_queue_coherent().is_err());
    assert_eq!(engine.startup_restore, StartupQueueRestore::Failed);
    // A legitimate new attempt is possible through the existing retry.
    engine.retry_startup_queue_restore();
    assert_eq!(engine.startup_restore, StartupQueueRestore::Pending);
}

#[test]
fn manual_retry_reopens_the_restore_of_an_absent_engine_and_the_reservation_is_released() {
    let mut engine = absent_engine(queue_of_three(), false);
    drop(engine.capture_device_switch_queue().unwrap());
    // A refused or abandoned route change leaves no reservation behind.
    assert!(engine.capture_device_switch_queue().is_ok());
    let mut engine = absent_engine(queue_of_three(), false);
    engine.retry_startup_queue_restore();
    assert_eq!(engine.startup_restore, StartupQueueRestore::Pending);
    assert!(engine.startup_queue_pending());
}

// ---------------------------------------------------------------------------
// AUDIO-RELIABILITY-04B: the lib.rs wiring of a route recovery, end to end and
// without an AppHandle. The sequence under test is the one the route Save runs:
// supervisor observation -> absence declaration -> queue reservation/resolution
// -> cursor snapshot -> destination restore -> confirmation, and every way it fails.
// ---------------------------------------------------------------------------

mod wiring {
    use super::*;
    use std::sync::Mutex;

    fn client() -> crate::plex::PlexClient { crate::plex::PlexClient::from_config(&crate::config::AppConfig::default()) }

    fn resolve(audio: &Mutex<AudioEngine>) -> Result<ResolvedDeviceSwitchQueue, String> {
        tauri::async_runtime::block_on(crate::resolve_device_switch_queue(audio, &client(), None, &[]))
    }

    /// Engine whose cache is a real file in the per-test profile, so the whole
    /// classification path (absent / damaged / valid) feeds the recovery.
    struct Cache(PathBuf);
    impl Cache {
        fn new() -> Self {
            let dir = get_queue_cache_path().unwrap().parent().unwrap().to_path_buf();
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        fn write(&self, bytes: &[u8]) { crate::persistence::atomic_write_private(&self.0.join("queue_cache.json"), bytes, "queue_cache.json").unwrap(); }
        fn read(&self) -> Option<Vec<u8>> { std::fs::read(self.0.join("queue_cache.json")).ok() }
    }
    impl Drop for Cache { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

    fn cached_queue_bytes() -> Vec<u8> {
        AudioEngine::encode_queue_cache_with_resume(&queue_of_three(), Some(&PlaybackResumeSnapshot { queue_index: 2, elapsed: 7.0, state: PlaybackState::Playing })).unwrap()
    }

    #[test]
    fn a_route_recovery_runs_through_every_step_for_an_engine_that_never_started() {
        let cache = Cache::new();
        let bytes = cached_queue_bytes();
        cache.write(&bytes);
        let audio = Mutex::new(AudioEngine::new("/nonexistent/sonante-absent-engine.sock", ""));
        // The queue is pending; the startup attempt fails with the engine confirmed absent.
        crate::record_startup_failure(&audio, true);
        assert!(audio.lock().unwrap().engine_unavailable());
        // The route request: observation says absent, the declaration is idempotent.
        assert!(crate::settle_engine_absence(&audio, true));
        let resolved = resolve(&audio).unwrap();
        let (socket, server) = destination_mpd("OK\n");
        let saved = {
            let mut engine = audio.lock().unwrap();
            let saved = engine.prepare_reserved_route_save(&resolved).unwrap();
            engine.socket_path = socket;
            saved
        };
        // Cursor from the cache, not from the dead engine; playing is resumed as paused.
        assert_eq!(saved.as_ref().map(|s| (s.queue_index, s.state)), Some((2, PlaybackState::Paused)));
        let outcome = audio.lock().unwrap().restore_for_route_save(saved, &resolved).unwrap();
        assert_eq!(outcome, DeviceSwitchRestoreOutcome::Complete);
        let batch = server.join().unwrap();
        assert_eq!(batch.lines().filter(|l| l.starts_with("add ")).count(), 3);
        assert!(!batch.contains("play ") && !batch.contains("seek"), "recovery never starts playback");
        let engine = audio.lock().unwrap();
        assert_eq!(engine.startup_restore, StartupQueueRestore::Ready);
        assert_eq!(engine.queue.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["A", "A again", "C"]);
        // The cache was only read: persisted bytes are untouched until a confirmed edit.
        assert_eq!(cache.read().unwrap(), bytes);
    }

    #[test]
    fn a_present_engine_is_never_declared_absent_and_its_queue_is_not_reservable_while_restoring() {
        let audio = Mutex::new(fixture());
        assert!(!crate::settle_engine_absence(&audio, false));
        assert!(!audio.lock().unwrap().engine_unavailable());
        audio.lock().unwrap().startup_restore = StartupQueueRestore::Pending;
        let error = resolve(&audio).err().unwrap();
        assert!(error.starts_with("AUDIO_QUEUE_RESTORE_IN_PROGRESS"), "{error}");
        // A failed startup with a live engine keeps the queue failed, not recoverable.
        crate::record_startup_failure(&audio, false);
        assert_eq!(audio.lock().unwrap().startup_restore, StartupQueueRestore::Failed);
        assert!(resolve(&audio).is_err());
    }

    #[test]
    fn a_damaged_cache_never_becomes_a_recoverable_queue_and_its_bytes_survive_the_recovery() {
        let cache = Cache::new();
        let damaged = cached_queue_bytes()[..30].to_vec();
        cache.write(&damaged);
        let audio = Mutex::new(AudioEngine::new("/nonexistent/sonante-absent-engine.sock", ""));
        // Nothing to restore: the route is recovered with an empty queue and the bytes are secured.
        assert!(audio.lock().unwrap().queue.is_empty());
        assert!(crate::settle_engine_absence(&audio, true));
        let resolved = resolve(&audio).unwrap();
        let (socket, server) = destination_mpd("OK\n");
        let mut engine = audio.lock().unwrap();
        assert_eq!(engine.prepare_reserved_route_save(&resolved).unwrap(), None);
        engine.socket_path = socket;
        engine.restore_for_route_save(None, &resolved).unwrap();
        assert!(!server.join().unwrap().contains("add "));
        assert_eq!(engine.startup_restore, StartupQueueRestore::Ready);
        let preserved = std::fs::read(cache.0.join("queue_cache.json.invalid-1")).unwrap();
        assert_eq!(preserved, damaged);
    }

    #[test]
    fn an_unprovable_cache_fences_the_whole_recovery_until_it_can_be_proven() {
        let cache = Cache::new();
        std::fs::create_dir_all(cache.0.join("queue_cache.json")).unwrap();
        let audio = Mutex::new(AudioEngine::new("/nonexistent/sonante-absent-engine.sock", ""));
        assert_eq!(audio.lock().unwrap().startup_restore, StartupQueueRestore::CacheUnreadable);
        // Neither a failed startup nor an absence confirmation turns it into a recoverable queue.
        crate::record_startup_failure(&audio, true);
        assert!(!crate::settle_engine_absence(&audio, true));
        let error = resolve(&audio).err().unwrap();
        assert!(!error.is_empty());
        assert_eq!(audio.lock().unwrap().startup_restore, StartupQueueRestore::CacheUnreadable);
        assert!(audio.lock().unwrap().reserve_queue_structure().is_none());
        // Once the cause is gone the legitimate retry proves the queue and recovery proceeds.
        std::fs::remove_dir_all(cache.0.join("queue_cache.json")).unwrap();
        cache.write(&cached_queue_bytes());
        audio.lock().unwrap().retry_startup_queue_restore();
        assert!(audio.lock().unwrap().startup_queue_pending());
        crate::record_startup_failure(&audio, true);
        assert!(crate::settle_engine_absence(&audio, true));
        assert!(resolve(&audio).is_ok());
    }

    #[test]
    fn a_failed_destination_keeps_the_queue_and_the_attempt_can_be_repeated() {
        let cache = Cache::new();
        cache.write(&cached_queue_bytes());
        let audio = Mutex::new(AudioEngine::new("/nonexistent/sonante-absent-engine.sock", ""));
        crate::record_startup_failure(&audio, true);
        let first = resolve(&audio).unwrap();
        let (refusing, server) = destination_mpd("ACK [50@0] {add} rejected\n");
        {
            let mut engine = audio.lock().unwrap();
            let saved = engine.prepare_reserved_route_save(&first).unwrap();
            engine.socket_path = refusing;
            assert_eq!(engine.restore_for_route_save(saved, &first), Err("PLAYBACK_QUEUE_UNCERTAIN".into()));
        }
        server.join().unwrap();
        drop(first);
        {
            let engine = audio.lock().unwrap();
            assert_eq!(engine.queue.len(), 3, "nothing is discarded");
            assert!(engine.ensure_queue_coherent().is_err(), "and nothing is declared coherent");
        }
        assert_eq!(cache.read().unwrap(), cached_queue_bytes(), "the cache is not rewritten by a failed attempt");
        // Not permanent: a new attempt is possible through the existing retry and the same path.
        audio.lock().unwrap().retry_startup_queue_restore();
        assert!(audio.lock().unwrap().startup_queue_pending());
    }

    #[test]
    fn concurrent_requests_cannot_own_the_queue_twice_and_a_released_owner_does_not_leak() {
        let audio = Mutex::new(absent_engine(queue_of_three(), true));
        let first = resolve(&audio).unwrap();
        let error = resolve(&audio).err().unwrap();
        assert!(error.starts_with("AUDIO_QUEUE_RESERVED_BY_ANOTHER_OPERATION"), "{error}");
        drop(first);
        assert!(resolve(&audio).is_ok(), "an abandoned attempt leaves no reservation behind");
    }

    #[test]
    fn a_proven_empty_queue_and_a_fresh_installation_recover_without_inventing_tracks() {
        for write_empty in [false, true] {
            let cache = Cache::new();
            if write_empty { cache.write(br#"{"version":2,"tracks":[]}"#); }
            let audio = Mutex::new(AudioEngine::new("/nonexistent/sonante-absent-engine.sock", ""));
            assert_eq!(audio.lock().unwrap().startup_restore, StartupQueueRestore::Ready);
            assert!(crate::settle_engine_absence(&audio, true));
            let resolved = resolve(&audio).unwrap();
            let (socket, server) = destination_mpd("OK\n");
            let mut engine = audio.lock().unwrap();
            assert_eq!(engine.prepare_reserved_route_save(&resolved).unwrap(), None);
            engine.socket_path = socket;
            engine.restore_for_route_save(None, &resolved).unwrap();
            assert!(!server.join().unwrap().contains("add "));
            assert_eq!(engine.startup_restore, StartupQueueRestore::Ready);
        }
    }
}


// ---------------------------------------------------------------------------
// AUDIO-RELIABILITY-04B2: Shared EQ recovery with a proven-absent origin, driven
// through the real coordinator policy with the real queue, cache and journal.
// Only the destination process and the audio server are simulated.
// ---------------------------------------------------------------------------

mod eq_recovery {
    use super::*;
    use crate::audio_transition_journal::{AudioModeTarget, AudioTransitionJournal};
    use crate::equalizer_commands::{run_absent_origin_flow, AbsentOriginEffects};
    use std::sync::Mutex;

    const CONFIG: &[u8] = b"{\"config\":\"before\"}";
    const EQ: &[u8] = b"{\"eq\":\"before\"}";
    const CONFIG_TARGET: &[u8] = b"{\"config\":\"shared-eq\"}";
    const EQ_TARGET: &[u8] = b"{\"eq\":\"enabled\"}";

    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Fail { Nothing, Start, Confirm, Restore, Persist, StopDestination }

    struct Effects<'a> {
        engine: &'a Mutex<AudioEngine>,
        playback: AudioTransitionPlayback,
        dir: PathBuf,
        journal: Option<AudioTransitionJournal>,
        fail: Fail,
        running: bool,
        snapshots: Vec<&'static str>,
    }

    impl AbsentOriginEffects for Effects<'_> {
        fn capture_logical_playback(&mut self) -> Result<(), String> {
            self.snapshots.push("capture");
            self.playback.capture(&mut self.engine.lock().unwrap()).map(|_| ()).map_err(|e| e.cause)
        }
        fn verify_origin_absent(&mut self) -> Result<(), String> { Ok(()) }
        fn confirm_engine_unavailable(&mut self) -> Result<(), String> {
            if self.running { Err("AUDIO_RECOVERY_ENGINE_STATE_UNCONFIRMED".into()) } else { Ok(()) }
        }
        fn begin_pending(&mut self) -> Result<(), String> {
            let snapshot = AudioTransitionJournal::capture_configuration_snapshot_at(&self.dir)?;
            self.journal = Some(AudioTransitionJournal::begin_expected_absent_origin_at(
                &self.dir, 1, AudioModeTarget::Equalizer, &snapshot, CONFIG_TARGET, EQ_TARGET)?);
            Ok(())
        }
        fn start_destination(&mut self) -> Result<(), String> {
            self.running = true;
            if self.fail == Fail::Start { Err("EQ_CAMILLA_START_FAILED".into()) } else { Ok(()) }
        }
        fn confirm_destination(&mut self) -> Result<(), String> {
            if self.fail == Fail::Confirm { Err("AUDIO_TRANSITION_ROUTE_CONFIRMATION_FAILED".into()) } else { Ok(()) }
        }
        fn restore_destination_paused(&mut self) -> Result<(), String> {
            if self.fail == Fail::Restore { /* the destination refuses, see the engine socket */ }
            self.playback.restore_destination_paused(&mut self.engine.lock().unwrap()).map(|_| ())
        }
        fn persist_targets(&mut self) -> Result<(), String> {
            if self.fail == Fail::Persist { return Err("CONFIG_PERSISTENCE_FAILED".into()); }
            let journal = self.journal.as_mut().unwrap();
            journal.persist_config_target(CONFIG_TARGET)?;
            journal.persist_equalizer_target(EQ_TARGET)?;
            journal.commit()
        }
        fn finish_pending(&mut self) -> Result<(), String> {
            self.journal.as_mut().unwrap().finish()?;
            self.journal = None;
            Ok(())
        }
        fn stop_partial_destination(&mut self) -> Result<(), String> {
            if self.fail == Fail::StopDestination { return Err("EQ_FIFO_USE_UNCONFIRMED".into()); }
            self.running = false;
            Ok(())
        }
        fn preserve_pending_for_recovery(&mut self) -> Result<(), String> {
            self.journal.as_mut().ok_or("AUDIO_TRANSITION_JOURNAL_UNAVAILABLE")?.preserve_pending_for_recovery()
        }
        fn rollback_configuration(&mut self) -> Result<(), String> {
            if let Some(journal) = self.journal.as_ref() { journal.rollback_configuration()?; }
            self.journal = None;
            Ok(())
        }
    }

    fn profile_dir() -> PathBuf {
        static ID: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!("sonante-eq-recovery-{}-{}", std::process::id(), ID.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        { use std::os::unix::fs::PermissionsExt; std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap(); }
        std::fs::write(dir.join("config.json"), CONFIG).unwrap();
        std::fs::write(dir.join(crate::equalizer::FILE_NAME), EQ).unwrap();
        dir
    }

    /// An engine rebuilt from a real cache file, its engine confirmed absent.
    fn absent_from_cache(cache: Option<Vec<u8>>, socket: &str) -> Mutex<AudioEngine> {
        let path = get_queue_cache_path().unwrap();
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        if let Some(bytes) = cache { crate::persistence::atomic_write_private(&path, &bytes, "queue_cache.json").unwrap(); }
        let mut engine = AudioEngine::new(socket, "");
        engine.fail_startup_queue_restore_engine_absent();
        Mutex::new(engine)
    }

    fn cache_bytes() -> Vec<u8> {
        AudioEngine::encode_queue_cache_with_resume(&queue_of_three(), Some(&PlaybackResumeSnapshot { queue_index: 1, elapsed: 42.5, state: PlaybackState::Playing })).unwrap()
    }

    fn effects<'a>(engine: &'a Mutex<AudioEngine>, dir: &PathBuf, fail: Fail) -> Effects<'a> {
        let resolved = tauri::async_runtime::block_on(crate::resolve_device_switch_queue(
            engine, &crate::plex::PlexClient::from_config(&crate::config::AppConfig::default()), None, &[])).unwrap();
        Effects { engine, playback: AudioTransitionPlayback::new(resolved, TransitionPlaybackContract::ConfigurationSave, None),
            dir: dir.clone(), journal: None, fail, running: false, snapshots: Vec::new() }
    }

    fn files(dir: &PathBuf) -> (Vec<u8>, Vec<u8>) {
        (std::fs::read(dir.join("config.json")).unwrap(), std::fs::read(dir.join(crate::equalizer::FILE_NAME)).unwrap())
    }

    #[test]
    fn a_valid_queue_is_rebuilt_paused_in_shared_eq_and_both_files_reach_the_target() {
        let dir = profile_dir();
        let (socket, server) = destination_mpd("OK\n");
        let engine = absent_from_cache(Some(cache_bytes()), &socket);
        let fx = effects(&engine, &dir, Fail::Nothing);
        let (outcome, error) = run_absent_origin_flow(fx);
        assert_eq!((outcome, error), ("confirmed", None));
        let batch = server.join().unwrap();
        assert_eq!(batch.lines().filter(|l| l.starts_with("add ")).count(), 3, "order and duplicates");
        assert!(!batch.contains("play ") && !batch.contains("seek"), "no autoplay");
        assert_eq!(files(&dir), (CONFIG_TARGET.to_vec(), EQ_TARGET.to_vec()));
        assert!(!dir.join("audio-transition-journal.json").exists());
        let engine = engine.lock().unwrap();
        assert_eq!(engine.startup_restore, StartupQueueRestore::Ready);
        assert_eq!(engine.restored_resume, Some(PlaybackResumeSnapshot { queue_index: 1, elapsed: 42.5, state: PlaybackState::Paused }));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_proven_empty_queue_recovers_without_adding_anything() {
        let dir = profile_dir();
        let (socket, server) = destination_mpd("OK\n");
        let engine = absent_from_cache(Some(br#"{"version":2,"tracks":[]}"#.to_vec()), &socket);
        engine.lock().unwrap().declare_engine_unavailable();
        let (outcome, _) = run_absent_origin_flow(effects(&engine, &dir, Fail::Nothing));
        assert_eq!(outcome, "confirmed");
        assert!(!server.join().unwrap().contains("add "));
        assert_eq!(files(&dir), (CONFIG_TARGET.to_vec(), EQ_TARGET.to_vec()));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn every_failure_returns_to_the_unavailable_state_with_the_exact_files_and_the_queue() {
        for fail in [Fail::Start, Fail::Confirm, Fail::Persist] {
            let dir = profile_dir();
            let (socket, server) = destination_mpd("OK\n");
            let engine = absent_from_cache(Some(cache_bytes()), &socket);
            let (outcome, error) = run_absent_origin_flow(effects(&engine, &dir, fail));
            assert_eq!(outcome, "rolled_back", "{fail:?}: {error:?}");
            assert_eq!(files(&dir), (CONFIG.to_vec(), EQ.to_vec()), "{fail:?}: files are the originals");
            assert!(!dir.join("audio-transition-journal.json").exists(), "{fail:?}");
            // The reservation is gone with the playback; the engine is declared unavailable again.
            let mut guard = engine.lock().unwrap();
            assert_eq!(guard.queue.len(), 3, "{fail:?}: nothing discarded");
            assert!(guard.declare_engine_unavailable() || guard.engine_unavailable(), "{fail:?}");
            assert!(guard.engine_unavailable(), "{fail:?}");
            assert!(guard.ensure_queue_coherent().is_ok());
            drop(guard);
            drop(server); // listener thread may still wait for a connection that never came
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn a_refused_queue_restore_keeps_the_queue_protected_and_rolls_the_files_back() {
        let dir = profile_dir();
        let (socket, server) = destination_mpd("ACK [50@0] {add} rejected\n");
        let engine = absent_from_cache(Some(cache_bytes()), &socket);
        let (outcome, _) = run_absent_origin_flow(effects(&engine, &dir, Fail::Restore));
        assert_eq!(outcome, "rolled_back");
        server.join().unwrap();
        assert_eq!(files(&dir), (CONFIG.to_vec(), EQ.to_vec()));
        let mut guard = engine.lock().unwrap();
        assert_eq!(guard.queue.len(), 3);
        assert!(guard.ensure_queue_coherent().is_err(), "uncertain, never declared coherent");
        // Not a permanent block: the existing retry reopens the restore.
        guard.retry_startup_queue_restore();
        assert!(guard.startup_queue_pending());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_destination_that_cannot_be_stopped_keeps_the_journal_for_the_startup_recovery() {
        // A forward failure with a destination that cannot be stopped is uncertain, never "restored".
        let dir = profile_dir();
        let engine = absent_from_cache(Some(cache_bytes()), "/nonexistent/sonante-absent-engine.sock");
        struct Both<'a>(Effects<'a>);
        impl AbsentOriginEffects for Both<'_> {
            fn capture_logical_playback(&mut self) -> Result<(), String> { self.0.capture_logical_playback() }
            fn verify_origin_absent(&mut self) -> Result<(), String> { Ok(()) }
            fn confirm_engine_unavailable(&mut self) -> Result<(), String> { self.0.confirm_engine_unavailable() }
            fn begin_pending(&mut self) -> Result<(), String> { self.0.begin_pending() }
            fn start_destination(&mut self) -> Result<(), String> { self.0.running = true; Err("EQ_MPD_START_FAILED".into()) }
            fn confirm_destination(&mut self) -> Result<(), String> { Ok(()) }
            fn restore_destination_paused(&mut self) -> Result<(), String> { Ok(()) }
            fn persist_targets(&mut self) -> Result<(), String> { Ok(()) }
            fn finish_pending(&mut self) -> Result<(), String> { Ok(()) }
            fn stop_partial_destination(&mut self) -> Result<(), String> { Err("EQ_FIFO_USE_UNCONFIRMED".into()) }
            fn preserve_pending_for_recovery(&mut self) -> Result<(), String> { self.0.preserve_pending_for_recovery() }
            fn rollback_configuration(&mut self) -> Result<(), String> { self.0.rollback_configuration() }
        }
        let fx = Both(effects(&engine, &dir, Fail::Nothing));
        let (outcome, _) = run_absent_origin_flow(fx);
        assert_eq!(outcome, "uncertain");
        // The journal survives, explicitly an absent-origin operation, and the startup restores the pair.
        assert!(dir.join("audio-transition-journal.json").exists());
        std::fs::write(dir.join("config.json"), CONFIG_TARGET).unwrap(); // the interrupted run had written the target
        assert_eq!(AudioTransitionJournal::recover_startup_at(&dir).unwrap(), crate::audio_transition_journal::RecoveryOutcome::PendingRestored);
        assert_eq!(files(&dir), (CONFIG.to_vec(), EQ.to_vec()));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_damaged_or_unprovable_cache_never_reaches_the_destination() {
        // Damaged: preserved copy, empty queue, recovery proceeds with nothing to rebuild.
        let dir = profile_dir();
        let (socket, server) = destination_mpd("OK\n");
        let engine = absent_from_cache(Some(cache_bytes()[..25].to_vec()), &socket);
        engine.lock().unwrap().declare_engine_unavailable();
        let (outcome, _) = run_absent_origin_flow(effects(&engine, &dir, Fail::Nothing));
        assert_eq!(outcome, "confirmed");
        assert!(!server.join().unwrap().contains("add "));
        assert!(get_queue_cache_path().unwrap().with_file_name("queue_cache.json.invalid-1").exists());
        std::fs::remove_dir_all(dir).unwrap();
        // Unprovable: the queue cannot even be reserved, so nothing starts.
        let path = get_queue_cache_path().unwrap();
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
        std::fs::create_dir_all(&path).unwrap();
        let mut unprovable = AudioEngine::new("/nonexistent/sonante-absent-engine.sock", "");
        assert!(!unprovable.declare_engine_unavailable());
        assert!(unprovable.capture_device_switch_queue().is_err());
    }

    #[test]
    fn concurrent_recoveries_cannot_own_the_queue_twice() {
        let dir = profile_dir();
        let engine = absent_from_cache(Some(cache_bytes()), "/nonexistent/sonante-absent-engine.sock");
        let first = effects(&engine, &dir, Fail::Nothing);
        let second = tauri::async_runtime::block_on(crate::resolve_device_switch_queue(
            &engine, &crate::plex::PlexClient::from_config(&crate::config::AppConfig::default()), None, &[]));
        assert!(second.err().unwrap().starts_with("AUDIO_QUEUE_RESERVED_BY_ANOTHER_OPERATION"));
        drop(first);
        assert!(tauri::async_runtime::block_on(crate::resolve_device_switch_queue(
            &engine, &crate::plex::PlexClient::from_config(&crate::config::AppConfig::default()), None, &[])).is_ok());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
