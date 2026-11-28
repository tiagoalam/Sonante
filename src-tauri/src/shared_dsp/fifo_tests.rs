use super::*;
fn lease() -> Arc<fifo::Lease> {
    fifo::Lease::new(23, 7, "/fixture/pcm.s32le".into(), (1, 2), (1, 3))
}
#[test]
fn reservation_consumption_and_release_are_single_use() {
    let l = lease();
    let c = fifo::Reservation(l.clone())
        .consume(9)
        .unwrap_or_else(|_| panic!("consume"));
    assert!(!l.authorize_cleanup());
    assert!(fifo::Reservation(l.clone()).consume(10).is_err());
    c.release().unwrap();
    assert!(l.authorize_cleanup());
    assert!(fifo::Reservation(l).consume(9).is_err());
}
#[test]
fn revocation_wins_before_consumption() {
    let l = lease();
    assert!(l.authorize_cleanup());
    assert!(fifo::Reservation(l).consume(1).is_err());
}
#[test]
fn consumption_and_revocation_have_only_one_winner() {
    let l = lease();
    let gate = Arc::new(std::sync::Barrier::new(3));
    let a = l.clone();
    let g = gate.clone();
    let consume = thread::spawn(move || {
        g.wait();
        fifo::Reservation(a).consume(1)
    });
    let b = l.clone();
    let g = gate.clone();
    let revoke = thread::spawn(move || {
        g.wait();
        b.authorize_cleanup()
    });
    gate.wait();
    let consumed = consume.join().unwrap();
    let revoked = revoke.join().unwrap();
    assert_ne!(consumed.is_ok(), revoked);
    if let Ok(c) = consumed {
        c.release().unwrap();
    }
}
pub(super) fn seeded() -> (tempfile::TempDir, State, Prepared) {
    let (parent, mut session) = resource_tests::session_fixture();
    let state = State::new();
    state.generation.store(session.id, Ordering::Release);
    session.current = state.generation.clone();
    session.child = Some(
        std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .unwrap(),
    );
    let prepared = Prepared {
        pipe: session.pipe.clone(),
        generation: session.id,
    };
    let (r, rx) = Reply::new(
        request::Kind::Prepare,
        None,
        Some(7),
        state.completed_request.clone(),
    );
    state
        .sender()
        .unwrap()
        .send(Command::OwnTestSession(Box::new(session), r))
        .unwrap_or_else(|_| panic!("send"));
    rx.recv_timeout(Duration::from_secs(2)).unwrap();
    (parent, state, prepared)
}
#[test]
fn actor_reserves_exact_session_and_refuses_wrong_or_duplicate_session() {
    let (_p, state, prepared) = seeded();
    assert!(state.reserve(&prepared,0).is_err());
    let wrong = Prepared {
        generation: 999,
        ..prepared.clone()
    };
    assert!(state.reserve(&wrong, 7).is_err());
    let r = state.reserve(&prepared, 7).unwrap();
    assert_eq!(r.0.session, prepared.generation);
    assert_eq!(r.0.transition, 7);
    assert!(r.0.id > 0);
    assert!(state.reserve(&prepared, 7).is_err());
    drop(r);
    state.stop().unwrap();
    assert!(!prepared.pipe.exists());
}
#[test]
fn timeout_style_stop_cannot_remove_consumed_fifo_and_explicit_release_recovers() {
    let (_p, state, prepared) = seeded();
    let c = state
        .reserve(&prepared, 7)
        .unwrap()
        .consume(9)
        .unwrap_or_else(|_| panic!("consume"));
    assert_eq!(state.stop(), Err(Error::CleanupFailed));
    assert!(prepared.pipe.exists());
    assert!(prepared
        .pipe
        .parent()
        .unwrap()
        .join("continuity.state")
        .exists());
    assert_eq!(state.snapshot().phase, Phase::Error);
    c.release().unwrap();
    state.stop().unwrap();
    assert!(!prepared.pipe.exists());
    assert_eq!(state.snapshot().phase, Phase::Off);
}
#[test]
fn quiescence_retains_protected_artifacts_until_release() {
    let (_p, state, prepared) = seeded();
    let c = state
        .reserve(&prepared, 7)
        .unwrap()
        .consume(9)
        .unwrap_or_else(|_| panic!("consume"));
    state.begin_shutdown();
    assert!(state.reserve(&prepared, 7).is_err());
    assert!(state
        .prepare(crate::equalizer::flat_preset(), Arc::new(|_, _| {}))
        .is_err());
    assert_eq!(state.stop(), Err(Error::CleanupFailed));
    assert!(prepared.pipe.exists());
    state.join();
    assert!(state.residual.lock().unwrap().is_some());
    assert!(prepared.pipe.exists());
    c.release().unwrap();
    state.stop().unwrap();
    assert!(!prepared.pipe.exists());
}
#[test]
fn dropped_session_never_unlinks_a_consumed_fifo_or_marker() {
    let (_p, mut session) = resource_tests::session_fixture();
    let l = fifo::Lease::new(
        session.id,
        7,
        session.pipe.clone(),
        session.pipe_identity,
        session.root_identity,
    );
    session.marker.protect(l.protected.clone());
    session.reservation = Some(l.clone());
    let c = fifo::Reservation(l)
        .consume(1)
        .unwrap_or_else(|_| panic!("consume"));
    let pipe = session.pipe.clone();
    let marker = session.root.join("continuity.state");
    drop(session);
    assert!(pipe.exists());
    assert!(marker.exists());
    c.release().unwrap();
}
#[test]
fn reservation_response_can_be_lost_without_losing_actor_ownership() {
    let (_p, state, prepared) = seeded();
    let (r, rx) = Reply::new(
        request::Kind::Prepare,
        Some(prepared.generation),
        Some(7),
        state.completed_request.clone(),
    );
    let record = r.record.clone();
    drop(rx);
    state
        .sender()
        .unwrap()
        .send(Command::Reserve(prepared.generation, 7, r))
        .unwrap_or_else(|_| panic!("send"));
    assert!(state.reserve(&prepared, 7).is_err()); // Ordered behind the first grant.
                                                   // Stop queued after Reserve proves the first command finished and revokes its unconsumed grant.
    state.stop().unwrap();
    let l = record.result().unwrap().unwrap();
    assert!(fifo::Reservation(l).consume(1).is_err());
    assert!(!prepared.pipe.exists());
}

#[test]
fn poisoned_health_path_stops_child_but_keeps_consumed_fifo_and_session_identity() {
    let (_p, mut session) = resource_tests::session_fixture();
    session.child = Some(
        std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .unwrap(),
    );
    let pid = session.child.as_ref().unwrap().id();
    let l = fifo::Lease::new(
        session.id,
        7,
        session.pipe.clone(),
        session.pipe_identity,
        session.root_identity,
    );
    session.marker.protect(l.protected.clone());
    session.reservation = Some(l.clone());
    let c = fifo::Reservation(l)
        .consume(1)
        .unwrap_or_else(|_| panic!("consume"));
    let pipe = session.pipe.clone();
    let mut owner = Some(session);
    let mut committed = true;
    let status = Mutex::new(Snapshot::default());
    let observed = Arc::new(Mutex::new(None));
    let copy = observed.clone();
    let failure: FailureCallback = Arc::new(move |id, e| *copy.lock().unwrap() = Some((id, e)));
    fail_health_check(
        &mut owner,
        &mut committed,
        &status,
        Error::RollbackFailed,
        Some(&failure),
    );
    assert!(!committed);
    assert!(owner.as_ref().unwrap().child.is_none());
    assert!(!std::path::Path::new(&format!("/proc/{pid}")).exists());
    assert!(pipe.exists());
    assert_eq!(*observed.lock().unwrap(), Some((23, Error::RollbackFailed)));
    c.release().unwrap();
    stop_owned(&mut owner);
    assert!(owner.is_none());
    assert!(!pipe.exists());
}
#[test]
fn release_does_not_mask_artifact_failure_and_explicit_retry_keeps_owner() {
    let (_p, mut session) = resource_tests::session_fixture();
    let l = fifo::Lease::new(
        session.id,
        7,
        session.pipe.clone(),
        session.pipe_identity,
        session.root_identity,
    );
    session.marker.protect(l.protected.clone());
    session.reservation = Some(l.clone());
    let c = fifo::Reservation(l)
        .consume(1)
        .unwrap_or_else(|_| panic!("consume"));
    let root = session.root.clone();
    fs::write(root.join("unresolved"), b"fixture").unwrap();
    assert!(!session.cleanup().complete());
    c.release().unwrap();
    assert!(!session.cleanup().complete());
    assert!(root.exists());
    fs::remove_file(root.join("unresolved")).unwrap();
    assert!(session.cleanup().complete());
}

#[test]
fn quiescence_revokes_unconsumed_grant_before_late_mpd_start() {
    let (_p, state, prepared) = seeded();
    let reservation = state.reserve(&prepared, 7).unwrap();
    state.begin_shutdown();
    assert!(reservation.consume(1).is_err());
    state.stop().unwrap();
    state.join();
    assert!(!prepared.pipe.exists());
}
