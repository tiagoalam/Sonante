use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

/// A driver that keeps the mode in memory; a failing change leaves it untouched,
/// as the PC's transaction does when it returns to the previous mode.
struct Fake {
    state: Mutex<Observed>,
    applied: Mutex<Vec<Plan>>,
    error: Mutex<Option<&'static str>>,
    hold: Mutex<Option<mpsc::Receiver<()>>>,
}

impl Driver for Fake {
    fn observe(&self) -> Result<Observed, String> {
        Ok(self.state.lock().unwrap().clone())
    }
    fn apply(&self, plan: Plan) -> Result<(), String> {
        if let Some(hold) = self.hold.lock().unwrap().take() {
            hold.recv().unwrap();
        }
        self.applied.lock().unwrap().push(plan.clone());
        if let Some(error) = *self.error.lock().unwrap() {
            return Err(error.into());
        }
        let mut state = self.state.lock().unwrap();
        match plan {
            Plan::Direct { device } => {
                state.mode = Some(Mode::Direct);
                state.device = Some(device);
            }
            Plan::SharedFromDirect | Plan::SharedFromEqualizer => {
                state.mode = Some(Mode::Shared);
                state.device = None;
            }
            Plan::Equalizer => state.mode = Some(Mode::Equalizer),
            Plan::ConfirmDirect => state.confirm_pending = false,
        }
        Ok(())
    }
}

fn scene() -> (Arc<Jobs>, Arc<Fake>) {
    let observed = Observed {
        mode: Some(Mode::Shared),
        devices: vec![("hw:1,0".into(), "DAC".into()), ("hw:2,0".into(), "Other".into())],
        material: "a".into(),
        ..Observed::default()
    };
    (Arc::default(), Arc::new(Fake { state: Mutex::new(observed), applied: Mutex::default(), error: Mutex::default(), hold: Mutex::default() }))
}

fn allowed() -> crate::remote::Guard {
    Arc::new(|| true)
}

fn seen(fake: &Fake) -> String {
    revision(&fake.observe().unwrap())
}

fn settle(jobs: &Jobs) -> Phase {
    for _ in 0..2000 {
        if jobs.phase() != Phase::Switching {
            return jobs.phase();
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    jobs.phase()
}

fn ask(jobs: &Arc<Jobs>, fake: &Arc<Fake>, target: Target, device: Option<&str>, revision: &str) -> Result<(), String> {
    request(jobs, fake.clone(), target, device.map(device_key).as_deref(), revision, allowed())
}

#[test]
fn each_change_uses_the_operation_of_the_pc_and_a_repeat_does_nothing() {
    let (jobs, fake) = scene();
    let first = seen(&fake);
    ask(&jobs, &fake, Target::Direct, Some("hw:1,0"), &first).unwrap();
    assert_eq!(settle(&jobs), Phase::Done);
    assert_eq!(ask(&jobs, &fake, Target::Direct, Some("hw:1,0"), &first), Err("REMOTE_CHANGED".into()));
    ask(&jobs, &fake, Target::Direct, Some("hw:2,0"), &seen(&fake)).unwrap();
    settle(&jobs);
    ask(&jobs, &fake, Target::Shared, None, &seen(&fake)).unwrap();
    settle(&jobs);
    ask(&jobs, &fake, Target::Equalizer, None, &seen(&fake)).unwrap();
    settle(&jobs);
    ask(&jobs, &fake, Target::Shared, None, &seen(&fake)).unwrap();
    settle(&jobs);
    assert_eq!(*fake.applied.lock().unwrap(), vec![
        Plan::Direct { device: "hw:1,0".into() },
        Plan::Direct { device: "hw:2,0".into() },
        Plan::SharedFromDirect,
        Plan::Equalizer,
        Plan::SharedFromEqualizer,
    ]);
}

#[test]
fn a_failure_keeps_the_previous_mode_and_tells_why() {
    let (jobs, fake) = scene();
    *fake.error.lock().unwrap() = Some("ALSA_DIRECT_DEVICE_BUSY: ocupado");
    ask(&jobs, &fake, Target::Direct, Some("hw:1,0"), &seen(&fake)).unwrap();
    assert_eq!(settle(&jobs), Phase::Failed("device_busy"));
    let shown = view(&fake.observe().unwrap(), jobs.phase());
    assert_eq!((shown["mode"].as_str(), shown["reason"].as_str()), (Some("shared"), Some("device_busy")));
}

#[test]
fn removed_dac_old_state_busy_and_setup_are_refused_without_effect() {
    let (jobs, fake) = scene();
    let shown = seen(&fake);
    fake.state.lock().unwrap().devices.remove(0);
    assert!(ask(&jobs, &fake, Target::Direct, Some("hw:1,0"), &shown).is_err(), "the list changed");
    assert!(ask(&jobs, &fake, Target::Direct, Some("hw:1,0"), &seen(&fake)).is_err(), "the DAC is gone");
    for change in [|o: &mut Observed| o.playing = true, |o: &mut Observed| o.material = "b".into(),
        |o: &mut Observed| o.mode = Some(Mode::Equalizer)] {
        let shown = seen(&fake);
        change(&mut fake.state.lock().unwrap());
        assert_eq!(ask(&jobs, &fake, Target::Direct, Some("hw:2,0"), &shown), Err("REMOTE_CHANGED".into()));
    }
    fake.state.lock().unwrap().refusal = Some("setup");
    assert_eq!(ask(&jobs, &fake, Target::Direct, Some("hw:2,0"), &seen(&fake)), Err("REMOTE_BUSY".into()));
    fake.state.lock().unwrap().refusal = None;
    fake.state.lock().unwrap().mode = None;
    assert!(ask(&jobs, &fake, Target::Shared, None, &seen(&fake)).is_err(), "an unconfirmed mode changes nothing");
    assert!(fake.applied.lock().unwrap().is_empty());
    assert_eq!(jobs.phase(), Phase::Idle);
}

#[test]
fn revoked_access_stops_before_the_change() {
    let (jobs, fake) = scene();
    assert!(request(&jobs, fake.clone(), Target::Equalizer, None, &seen(&fake), Arc::new(|| false)).is_err());
    // Revoked between the acceptance and the change.
    let once = Arc::new(AtomicBool::new(true));
    request(&jobs, fake.clone(), Target::Equalizer, None, &seen(&fake), Arc::new(move || once.swap(false, Ordering::SeqCst))).unwrap();
    assert_eq!(settle(&jobs), Phase::Failed("revoked"));
    assert!(fake.applied.lock().unwrap().is_empty());
}

#[test]
fn the_change_ends_without_the_phone_and_only_one_runs_at_a_time() {
    let (jobs, fake) = scene();
    let (release, hold) = mpsc::channel();
    *fake.hold.lock().unwrap() = Some(hold);
    let shown = seen(&fake);
    // Returning from the request is the phone leaving: nothing waits for it.
    ask(&jobs, &fake, Target::Equalizer, None, &shown).unwrap();
    assert_eq!(view(&fake.observe().unwrap(), jobs.phase())["phase"], "switching");
    assert_eq!(ask(&jobs, &fake, Target::Equalizer, None, &shown), Err("REMOTE_BUSY".into()));
    release.send(()).unwrap();
    assert_eq!(settle(&jobs), Phase::Done);
    assert_eq!(view(&fake.observe().unwrap(), jobs.phase())["mode"], "equalizer");
    assert_eq!(fake.applied.lock().unwrap().len(), 1);
}

#[test]
fn the_pending_volume_confirmation_and_the_device_keys() {
    let (jobs, fake) = scene();
    assert!(ask(&jobs, &fake, Target::ConfirmDirect, None, &seen(&fake)).is_err(), "nothing is pending");
    {
        let mut state = fake.state.lock().unwrap();
        state.mode = None;
        state.confirm_pending = true;
        state.device = Some("hw:1,0".into());
    }
    let shown = view(&fake.observe().unwrap(), jobs.phase());
    assert!(!shown.to_string().contains("hw:"), "the address of the device stays on the PC");
    assert_eq!(shown["device"]["name"], "DAC");
    ask(&jobs, &fake, Target::ConfirmDirect, None, &seen(&fake)).unwrap();
    assert_eq!(settle(&jobs), Phase::Done);
    assert_eq!(*fake.applied.lock().unwrap(), vec![Plan::ConfirmDirect]);
}

#[test]
fn a_finished_change_is_reported_for_a_minute_and_a_running_one_never_expires() {
    use std::time::{Duration, Instant};
    let start = Instant::now();
    let passed = Arc::new(Mutex::new(Duration::ZERO));
    let clock = passed.clone();
    let after = |seconds| *passed.lock().unwrap() = Duration::from_secs(seconds);
    let (_, fake) = scene();
    let jobs = Arc::new(Jobs::with_clock(move || start + *clock.lock().unwrap()));
    for (error, result) in [(None, Phase::Done), (Some("boom"), Phase::Failed("failed"))] {
        *fake.error.lock().unwrap() = error;
        let (release, hold) = mpsc::channel();
        *fake.hold.lock().unwrap() = Some(hold);
        after(0);
        ask(&jobs, &fake, Target::Equalizer, None, &seen(&fake)).unwrap();
        after(3_600);
        assert_eq!(jobs.phase(), Phase::Switching);
        release.send(()).unwrap();
        assert_eq!(settle(&jobs), result);
        // The minute counts from the end of the change, not from the request.
        after(3_659);
        assert_eq!(jobs.phase(), result);
        after(3_660);
        assert_eq!(jobs.phase(), Phase::Idle);
        fake.state.lock().unwrap().mode = Some(Mode::Shared);
    }
}
