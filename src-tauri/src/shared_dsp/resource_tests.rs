use super::*;

fn setup_fixture() -> (tempfile::TempDir, SetupFiles) {
    let parent = tempfile::tempdir().unwrap();
    let root = parent.path().join("owned");
    fs::create_dir(&root).unwrap();
    fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
    let meta = fs::symlink_metadata(&root).unwrap();
    let pipe = root.join("pcm.s32le");
    let path = std::ffi::CString::new(pipe.as_os_str().as_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
    let pipe_meta = fs::symlink_metadata(&pipe).unwrap();
    fs::write(root.join("camilla.json"), b"fixture").unwrap();
    let config = fs::symlink_metadata(root.join("camilla.json")).unwrap();
    let marker = continuity::Marker::create(&root).unwrap();
    (
        parent,
        SetupFiles {
            root,
            root_id: Some((meta.dev(), meta.ino())),
            pipe: Some((pipe_meta.dev(), pipe_meta.ino())),
            config: Some((config.dev(), config.ino())),
            marker: Some(marker),
            armed: true,
        },
    )
}
pub(super) fn session_fixture() -> (tempfile::TempDir, Session) {
    let (parent, mut setup) = setup_fixture();
    let generation = Arc::new(AtomicU64::new(23));
    let node = Node {
        id: 1,
        serial: 1,
        name: "fixture".into(),
        class: "Stream/Output/Audio".into(),
        pid: None,
        audio_channels: Some(2),
        audio_positions: vec!["FL".into(), "FR".into()],
        usb_playback: None,
        usb_stereo_verified: false,
        usb_stereo_failure: None,
        usb_proof_observation: None,
    };
    let session = Session {
        reference: false,
        comparison: None,
        id: 23,
        current: generation.clone(),
        child: None,
        stderr_summary: Arc::new(Mutex::new(CamillaStderrSummary::default())),
        stderr_reader: None,
        controller: CamillaRuntimeController::new(
            RuntimeEndpoint {
                port: 9,
                title: "fixture".into(),
                generation: 23,
                capture_name: "fixture".into(),
                playback_name: "fixture".into(),
            },
            generation,
            Arc::new(RuntimeShared::default()),
            LocalWebSocketTransport,
        ),
        root: setup.root.clone(),
        marker: setup.marker.take().unwrap(),
        pipe: setup.root.join("pcm.s32le"),
        anchor: None,
        root_identity: setup.root_id.unwrap(),
        pipe_identity: setup.pipe.unwrap(),
        reservation: None,
        config_identity: setup.config,
        artifacts_cleaned: false,
        stream: node.clone(),
        sink: node,
        env: Environment::default(),
        preset: crate::equalizer::flat_preset(),
        level: level::Watch::new(Instant::now()),
        trial: None,
        sounding_since: Instant::now(),
    };
    setup.armed = false;
    (parent, session)
}
fn child() -> Child {
    std::process::Command::new("/bin/sleep")
        .arg("30")
        .spawn()
        .unwrap()
}

#[test]
fn successful_preparation_transfers_the_session_without_cleaning_it() {
    let (_parent, session) = session_fixture();
    let root = session.root.clone();
    let mut prepared = finish_preparation(Ok(()), Some(session), None).unwrap();
    assert!(root.join("pcm.s32le").exists());
    assert_eq!(prepared.id, 23);
    assert!(prepared.cleanup().complete());
    assert!(!root.exists());
}
#[test]
fn preparation_failure_without_acquired_resources_reports_complete_cleanup() {
    let failure = finish_preparation(Err(Error::RuntimeMissing), None, None)
        .err()
        .unwrap();
    assert_eq!(failure.error, Error::RuntimeMissing);
    assert!(failure.cleanup.complete());
    assert!(failure.residual.is_none());
}
#[test]
fn preparation_failure_before_spawn_cleans_identified_files() {
    let (_parent, setup) = setup_fixture();
    let root = setup.root.clone();
    let failure = finish_preparation(Err(Error::RuntimeStartFailed), None, Some(setup))
        .err()
        .unwrap();
    assert!(failure.cleanup.complete());
    assert!(failure.residual.is_none());
    assert!(!root.exists());
}
#[test]
fn preparation_failure_before_spawn_retains_unremoved_artifacts() {
    let (_parent, setup) = setup_fixture();
    let root = setup.root.clone();
    fs::write(root.join("unresolved"), b"fixture").unwrap();
    let mut failure = finish_preparation(Err(Error::RuntimeStartFailed), None, Some(setup))
        .err()
        .unwrap();
    assert!(failure.cleanup.process_stopped);
    assert!(!failure.cleanup.artifacts_removed);
    let Some(PreparationResidual::Setup(mut owner)) = failure.residual.take() else {
        panic!("missing owner")
    };
    assert!(root.join("unresolved").exists());
    assert!(!owner.cleanup());
    fs::remove_file(root.join("unresolved")).unwrap();
    assert!(owner.cleanup());
    assert!(!root.exists());
}
#[test]
fn preparation_failure_after_spawn_reaps_the_owned_child() {
    let (_parent, mut session) = session_fixture();
    session.child = Some(child());
    let pid = session.child.as_ref().unwrap().id();
    let root = session.root.clone();
    let failure = finish_preparation(Err(Error::ControlFailed), Some(session), None)
        .err()
        .unwrap();
    assert_eq!(failure.error, Error::ControlFailed);
    assert!(failure.cleanup.complete());
    assert!(failure.residual.is_none());
    assert!(!std::path::Path::new(&format!("/proc/{pid}")).exists());
    assert!(!root.exists());
}
#[test]
fn unconfirmed_process_stop_keeps_child_and_all_artifacts() {
    let (_parent, mut session) = session_fixture();
    session.child = Some(child());
    let pid = session.child.as_ref().unwrap().id();
    assert_eq!(
        session.stop_with(|_| Err(Error::CleanupFailed)),
        Err(Error::CleanupFailed)
    );
    assert_eq!(session.child.as_ref().unwrap().id(), pid);
    assert!(session
        .child
        .as_mut()
        .unwrap()
        .try_wait()
        .unwrap()
        .is_none());
    assert!(session.pipe.exists());
    assert!(session.root.join("camilla.json").exists());
    assert!(session.cleanup().complete());
}
#[test]
fn stopped_child_with_artifact_failure_keeps_session_until_explicit_retry() {
    let (_parent, mut session) = session_fixture();
    session.child = Some(child());
    let root = session.root.clone();
    fs::write(root.join("unresolved"), b"fixture").unwrap();
    let mut sessions = Some(session);
    let mut setup = None;
    let outcome = cleanup_actor_resources(&mut sessions, &mut setup);
    assert!(outcome.process_stopped);
    assert!(!outcome.artifacts_removed);
    assert!(sessions.as_ref().unwrap().child.is_none());
    let status = Mutex::new(Snapshot::default());
    publish_cleanup(&status, &outcome);
    assert_eq!(snapshot_of(&status).phase, Phase::Error);
    assert_eq!(outcome.result(), Err(Error::CleanupFailed));
    assert!(!cleanup_actor_resources(&mut sessions, &mut setup).complete());
    assert!(sessions.is_some());
    fs::remove_file(root.join("unresolved")).unwrap();
    let outcome = cleanup_actor_resources(&mut sessions, &mut setup);
    publish_cleanup(&status, &outcome);
    assert!(outcome.complete());
    assert!(sessions.is_none());
    assert_eq!(snapshot_of(&status).phase, Phase::Off);
    assert!(!root.exists());
}
#[test]
fn configuration_replacement_is_never_removed_and_original_identity_is_retained() {
    let (_parent, mut session) = session_fixture();
    let config = session.root.join("camilla.json");
    let saved = session.root.join("original");
    fs::rename(&config, &saved).unwrap();
    fs::write(&config, b"replacement").unwrap();
    let identity = session.config_identity;
    assert!(!session.cleanup().complete());
    assert_eq!(session.config_identity, identity);
    assert_eq!(fs::read(&config).unwrap(), b"replacement");
    assert!(!session.cleanup().complete());
    fs::remove_file(&config).unwrap();
    fs::rename(saved, config).unwrap();
    assert!(session.cleanup().complete());
}
#[test]
fn setup_rejects_replaced_root_and_retains_original_ownership() {
    let (parent, mut setup) = setup_fixture();
    let saved = parent.path().join("saved");
    fs::rename(&setup.root, &saved).unwrap();
    fs::create_dir(&setup.root).unwrap();
    fs::write(setup.root.join("pcm.s32le"), b"other").unwrap();
    assert!(!setup.cleanup());
    assert_eq!(fs::read(setup.root.join("pcm.s32le")).unwrap(), b"other");
    fs::remove_file(setup.root.join("pcm.s32le")).unwrap();
    fs::remove_dir(&setup.root).unwrap();
    fs::rename(saved, &setup.root).unwrap();
    assert!(setup.cleanup());
}
#[test]
fn normal_stop_is_complete_and_repeatable() {
    let (_parent, mut session) = session_fixture();
    session.child = Some(child());
    assert_eq!(session.stop(), Ok(()));
    assert!(session.child.is_none());
    assert!(session.artifacts_cleaned);
    assert_eq!(session.stop(), Ok(()));
}
#[test]
fn health_failure_preserves_residual_owner_and_still_emits_session_callback() {
    let (_parent, session) = session_fixture();
    let root = session.root.clone();
    fs::write(root.join("unresolved"), b"fixture").unwrap();
    let mut sessions = Some(session);
    let status = Mutex::new(Snapshot::default());
    let mut committed = true;
    let callbacks = Arc::new(Mutex::new(Vec::new()));
    let observed = callbacks.clone();
    let callback: FailureCallback =
        Arc::new(move |id, error| observed.lock().unwrap().push((id, error)));
    fail_health_check(
        &mut sessions,
        &mut committed,
        &status,
        Error::RollbackFailed,
        Some(&callback),
    );
    assert!(!committed);
    assert!(sessions.is_some());
    assert_eq!(*callbacks.lock().unwrap(), [(23, Error::RollbackFailed)]);
    assert_eq!(snapshot_of(&status).phase, Phase::Error);
    fs::remove_file(root.join("unresolved")).unwrap();
    stop_owned(&mut sessions);
    assert!(sessions.is_none());
}
#[test]
fn finished_actor_residual_can_be_retried_without_starting_an_actor() {
    let (_parent, setup) = setup_fixture();
    let root = setup.root.clone();
    fs::write(root.join("unresolved"), b"fixture").unwrap();
    let state = State::new();
    *state.residual.lock().unwrap() = Some(PreparationResidual::Setup(setup));
    assert_eq!(state.stop(), Err(Error::CleanupFailed));
    assert!(state.residual.lock().unwrap().is_some());
    assert_eq!(state.snapshot().phase, Phase::Error);
    state.record_failure(Error::ControlFailed);
    assert_eq!(state.snapshot().phase, Phase::Error);
    assert!(state.actor.lock().unwrap().is_none());
    fs::remove_file(root.join("unresolved")).unwrap();
    assert_eq!(state.stop(), Ok(()));
    assert!(state.residual.lock().unwrap().is_none());
    assert_eq!(state.snapshot().phase, Phase::Off);
}

#[test]
fn pending_residual_refuses_new_actor_preparation() {
    let (_parent, setup) = setup_fixture();
    let state = State::new();
    *state.residual.lock().unwrap() = Some(PreparationResidual::Setup(setup));
    assert_eq!(
        state
            .prepare(crate::equalizer::flat_preset(), Arc::new(|_, _| {}))
            .err(),
        Some(Error::Busy)
    );
    assert!(state.actor.lock().unwrap().is_none());
    assert!(state.residual.lock().unwrap().is_some());
    state.stop().unwrap();
}

fn seed_actor(state: &State, setup: SetupFiles) {
    let sender = state.sender().unwrap();
    let (reply, result) = Reply::new(request::Kind::Stop, None, None, state.completed_request.clone());
    let record = reply.record.clone();
    sender
        .send(Command::OwnTestSetup(setup, reply))
        .unwrap_or_else(|_| panic!("actor disconnected"));
    result.recv_timeout(Duration::from_secs(2)).unwrap();
    record.result().unwrap().unwrap();
}
#[test]
fn actual_stop_command_reports_artifact_error_and_refuses_prepare_until_retry() {
    let (_parent, setup) = setup_fixture();
    let root = setup.root.clone();
    fs::write(root.join("unresolved"), b"fixture").unwrap();
    let state = State::new();
    seed_actor(&state, setup);
    assert_eq!(state.stop(), Err(Error::CleanupFailed));
    assert_eq!(state.snapshot().phase, Phase::Error);
    assert_eq!(state.commit(), Err(Error::CleanupFailed));
    assert_eq!(
        state.apply(crate::equalizer::flat_preset()),
        Err(Error::CleanupFailed)
    );
    assert_eq!(
        state
            .prepare(crate::equalizer::flat_preset(), Arc::new(|_, _| {}))
            .err(),
        Some(Error::Busy)
    );
    assert!(root.join("unresolved").exists());
    fs::remove_file(root.join("unresolved")).unwrap();
    assert_eq!(state.stop(), Ok(()));
    assert_eq!(state.snapshot().phase, Phase::Off);
    assert!(!root.exists());
}
#[test]
fn worker_exit_retains_failed_cleanup_in_state_until_explicit_retry() {
    let (_parent, setup) = setup_fixture();
    let root = setup.root.clone();
    fs::write(root.join("unresolved"), b"fixture").unwrap();
    let state = State::new();
    seed_actor(&state, setup);
    state.begin_shutdown();
    state.join();
    assert!(state.residual.lock().unwrap().is_some());
    assert_eq!(state.snapshot().phase, Phase::Error);
    assert!(root.join("unresolved").exists());
    fs::remove_file(root.join("unresolved")).unwrap();
    assert_eq!(state.stop(), Ok(()));
    assert!(state.residual.lock().unwrap().is_none());
    assert!(!root.exists());
}
#[test]
fn preparation_failure_can_return_the_still_live_owned_child() {
    let (_parent, mut session) = session_fixture();
    session.child = Some(child());
    let pid = session.child.as_ref().unwrap().id();
    let failure = finish_preparation_with(
        Err(Error::ControlFailed),
        Some(session),
        None,
        |owner, _| {
            assert_eq!(
                owner
                    .as_mut()
                    .unwrap()
                    .stop_with(|_| Err(Error::CleanupFailed)),
                Err(Error::CleanupFailed)
            );
            CleanupOutcome {
                process_stopped: false,
                artifacts_removed: false,
                error: Some(Error::CleanupFailed),
            }
        },
    )
    .err()
    .unwrap();
    assert!(!failure.cleanup.process_stopped);
    let Some(PreparationResidual::Session(mut owner)) = failure.residual else {
        panic!("lost child owner")
    };
    assert_eq!(owner.child.as_ref().unwrap().id(), pid);
    assert!(owner.child.as_mut().unwrap().try_wait().unwrap().is_none());
    assert!(owner.pipe.exists());
    assert!(owner.cleanup().complete());
}

#[test]
fn reader_join_failure_is_reported_separately_from_confirmed_artifact_removal() {
    let (_parent, mut session) = session_fixture();
    session.stderr_reader = Some(thread::spawn(|| panic!("injected reader failure")));
    let outcome = session.cleanup();
    assert!(outcome.process_stopped);
    assert!(outcome.artifacts_removed);
    assert_eq!(outcome.error, Some(Error::CleanupFailed));
    assert!(!outcome.complete());
    assert!(!session.root.exists());
    assert!(session.cleanup().complete());
}
#[test]
fn setup_with_unconfirmed_root_identity_remains_owned_and_does_not_delete() {
    let (_parent, mut setup) = setup_fixture();
    let identity = setup.root_id.take();
    assert!(!setup.cleanup());
    assert!(setup.root.join("pcm.s32le").exists());
    assert!(setup.root.join("camilla.json").exists());
    setup.root_id = identity;
    assert!(setup.cleanup());
}

#[test]
fn a_handle_moved_to_join_is_not_evidence_of_worker_cleanup() {
    let state = State::new();
    let (entered, ready) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    let running = state.worker_running.clone();
    running.store(true, Ordering::Release);
    let worker = thread::spawn(move || {
        let _running = WorkerRunning(running);
        entered.send(()).unwrap();
        wait.recv().unwrap();
    });
    ready.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(state.actor.lock().unwrap().is_none());
    assert_eq!(state.stop(), Err(Error::CleanupFailed));
    assert!(state.worker_running.load(Ordering::Acquire));
    release.send(()).unwrap();
    worker.join().unwrap();
    assert!(!state.worker_running.load(Ordering::Acquire));
    assert_eq!(state.stop(), Ok(()));
}

/// What the supervisor says about a route with no equalizer: confirmed, and no EQ pipe.
pub(super) fn change_from(access: crate::audio_route::AudioAccess, dsp: &State) -> Result<(), String> {
    use crate::audio_route::{AudioDestination, AudioProcessing, AudioRoute, RouteOperationState};
    let route = AudioRoute { access, processing: AudioProcessing::Off, destination: match access {
        crate::audio_route::AudioAccess::Exclusive => AudioDestination::Device("alsa:test".into()),
        _ => AudioDestination::SystemDefault,
    } };
    let observation = crate::supervisor::AudioRouteObservation {
        generation: 4, operation: RouteOperationState::Stable, applied: Some(route.clone()),
        null_output_test: false, eq_pipe_configured: false,
    };
    crate::audio_transition::confirmed_effective_route(&observation, &dsp.snapshot()).map(|confirmed| assert_eq!(confirmed, route))
}
#[test]
fn an_old_failure_does_not_refuse_a_change_once_the_equalizer_is_proven_off_and_clean() {
    use crate::audio_route::AudioAccess::{Exclusive, Shared};
    let changes = |state: &State| [Shared, Exclusive].map(|access| change_from(access, state).is_ok());
    // 24/12: the session was cleaned, Sonante fell back to Shared, and the error stayed for the screen.
    let (_parent, setup) = setup_fixture();
    let state = State::new();
    seed_actor(&state, setup);
    state.stop().unwrap();
    state.record_failure(Error::NodeMissing);
    assert_eq!(changes(&state), [true, true]);
    assert_eq!(state.snapshot().error, Some(Error::NodeMissing), "the screen still says what happened");

    // Anything still in place, or not known to be over, keeps the refusal.
    for change in [
        |s: &mut Snapshot| s.phase = Phase::Error,
        |s: &mut Snapshot| s.phase = Phase::Stopping,
        |s: &mut Snapshot| s.phase = Phase::Preparing,
        |s: &mut Snapshot| s.applied = Some(crate::equalizer::flat_preset()),
        |s: &mut Snapshot| s.verified = true,
        |s: &mut Snapshot| s.in_path = Some(true),
    ] {
        let before = state.snapshot();
        let mut other = before.clone();
        change(&mut other);
        set(&state.snapshot, other);
        assert_eq!(changes(&state), [false, false]);
        set(&state.snapshot, before);
    }
    state.generation.store(31, Ordering::Release);
    assert_eq!(changes(&state), [false, false], "a session is being prepared");
    state.generation.store(0, Ordering::Release);
    assert_eq!(changes(&state), [true, true]);

    // The cleanup did not finish: refused until a stop that does finish.
    let (_parent, setup) = setup_fixture();
    let root = setup.root.clone();
    fs::write(root.join("unresolved"), b"fixture").unwrap();
    let state = State::new();
    seed_actor(&state, setup);
    assert!(state.stop().is_err());
    state.record_failure(Error::NodeMissing);
    assert_eq!(changes(&state), [false, false]);
    // Not even an Off phase replaces the proof.
    set(&state.snapshot, Snapshot { error: Some(Error::NodeMissing), ..Snapshot::default() });
    assert_eq!(changes(&state), [false, false]);
    fs::remove_file(root.join("unresolved")).unwrap();
    state.stop().unwrap();
    state.record_failure(Error::NodeMissing);
    assert_eq!(changes(&state), [true, true]);

    // A failure with no cleanup behind it proves nothing.
    let state = State::new();
    state.record_failure(Error::ControlFailed);
    assert_eq!(changes(&state), [false, false]);
}
