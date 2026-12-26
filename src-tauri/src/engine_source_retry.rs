//! Background retry of the engine start while a configured root is not there yet: it did not answer
//! in time, or it is not mounted. It goes on until the source is back or Sonante closes.
//! The core is free of Tauri, filesystem and clock so it can be exercised with fakes.
use std::time::Duration;

pub(crate) const ROOT_TIMEOUT_MARK: &str = "não respondeu a tempo";
const FIRST_DELAY: Duration = Duration::from_secs(5);
const MAX_DELAY: Duration = Duration::from_secs(30);

/// The errors of `probe_root_blocking`, and of a folder that is there but is not the one that was
/// registered: the empty one under a mount, for example.
const ROOT_MARKS: [&str; 6] = [ROOT_TIMEOUT_MARK, "Falha ao resolver root local", "Falha ao examinar root local",
    "A root local não está acessível", "não foi possível confirmar a origem da pasta", "diverge dos sinais registrados"];

pub(crate) fn waits_for_source(error: &str) -> bool { ROOT_MARKS.iter().any(|mark| error.contains(mark)) }

/// 5 s doubling up to 30 s, without end: a server may take a night to come back.
pub(crate) fn schedule() -> impl Iterator<Item = Duration> {
    std::iter::successors(Some(FIRST_DELAY), |delay| Some((*delay * 2).min(MAX_DELAY)))
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Outcome { Started { attempts: usize }, Cancelled }

/// `probe` re-checks the roots (already bounded by a deadline); `start` runs only after
/// the probe confirmed. Neither starts playback: the caller restores the queue stopped.
pub(crate) fn run(
    delays: impl Iterator<Item = Duration>,
    mut cancelled: impl FnMut() -> bool,
    mut sleep: impl FnMut(Duration),
    mut probe: impl FnMut() -> Result<(), String>,
    mut start: impl FnMut() -> Result<(), String>,
    mut log: impl FnMut(&str),
) -> Outcome {
    let mut said = String::new();
    // The same trouble is told once, not every 30 seconds of a night.
    let mut tell = |attempt: usize, what: String, log: &mut dyn FnMut(&str)| {
        if what != said { log(&format!("engine_waiting_for_source attempt={attempt} {what}")); said = what; }
    };
    for (index, delay) in delays.enumerate() {
        let attempt = index + 1;
        sleep(delay);
        if cancelled() { return Outcome::Cancelled; }
        match probe() {
            Err(error) => { tell(attempt, format!("probe_unconfirmed={error}"), &mut log); continue }
            Ok(()) => {}
        }
        match start() {
            Ok(()) => { log(&format!("engine_started_after_source attempt={attempt}")); return Outcome::Started { attempts: attempt } }
            Err(error) => tell(attempt, format!("start_failed={error}"), &mut log),
        }
    }
    Outcome::Cancelled
}

/// How many turns the first folder that is back waits for the others, and how many times the same
/// folders are tried when they are refused: they are then not the ones that were registered.
const COMPANY: usize = 2;
const REFUSALS: usize = 3;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Refused { Admitted, Cancelled }

/// For an opening that no folder could be admitted to. `there` tells, for each folder, which
/// directory answers now, or None; `admit` runs the admission of the opening from the start. A
/// refused set is asked again only when it changes: the empty folder of a mount gives way to the mount.
pub(crate) fn run_refused<T: PartialEq>(delays: impl Iterator<Item = Duration>, mut cancelled: impl FnMut() -> bool,
    mut sleep: impl FnMut(Duration), mut there: impl FnMut() -> Vec<Option<T>>, mut admit: impl FnMut() -> bool) -> Refused {
    let (mut alone, mut refusals, mut tried) = (0, 0, Vec::new());
    for delay in delays {
        sleep(delay);
        if cancelled() { return Refused::Cancelled; }
        let now = there();
        if now.iter().all(Option::is_none) { alone = 0; continue; }
        if now.iter().any(Option::is_none) && alone < COMPANY { alone += 1; continue; }
        if now != tried { refusals = 0; }
        if refusals >= REFUSALS { continue; }
        if cancelled() { return Refused::Cancelled; }
        if admit() { return Refused::Admitted; }
        refusals += 1;
        tried = now;
    }
    Refused::Cancelled
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn an_opening_without_any_folder_is_admitted_when_they_are_back() {
        // Each step is one turn: the directory that answers for each of the two folders. 1 and 2 are the registered ones.
        let case = |steps: &[[Option<u64>; 2]], closes: usize| {
            let (turn, admissions) = (std::cell::Cell::new(0), std::cell::Cell::new(0));
            let now = || steps.get(turn.get() - 1).unwrap_or(steps.last().unwrap()).to_vec();
            let outcome = run_refused(schedule().take(40), || turn.get() > closes, |_| turn.set(turn.get() + 1), now,
                || { admissions.set(admissions.get() + 1); now().iter().flatten().any(|id| *id < 9) });
            (outcome, turn.get(), admissions.get())
        };
        let (no, a, b, other) = (None, Some(1), Some(2), Some(9));
        assert_eq!(case(&[[no, no], [no, no], [a, b]], 99), (Refused::Admitted, 3, 1));
        assert_eq!(case(&[[no, no], [a, no], [a, b]], 99), (Refused::Admitted, 3, 1), "both, when the second one follows");
        assert_eq!(case(&[[no, no], [a, no]], 99), (Refused::Admitted, 4, 1), "the first one does not wait for ever");
        assert_eq!(case(&[[other, other]], 99), (Refused::Cancelled, 40, 3), "the same wrong folders are not asked for ever");
        let mut late = vec![[other, other]; 20];
        late.push([a, b]);
        assert_eq!(case(&late, 99), (Refused::Admitted, 21, 4), "an empty mount folder gives way to the mount, however late");
        assert_eq!(case(&[[no, no]], 99), (Refused::Cancelled, 40, 0), "nothing is asked of the engine meanwhile");
        assert_eq!(case(&[[no, no], [no, no], [a, b]], 1), (Refused::Cancelled, 2, 0));
    }

    // Simulated layer: fake probe/start/clock closures; no filesystem, NFS, MPD or Tauri.
    #[test]
    fn schedule_grows_from_five_to_thirty_seconds_and_never_ends() {
        let s = schedule().take(3_000).collect::<Vec<_>>();
        assert_eq!(&s[..5], &[5, 10, 20, 30, 30].map(Duration::from_secs));
        assert_eq!(s.len(), 3_000);
        assert!(s.iter().all(|d| *d <= MAX_DELAY));
    }

    #[test]
    fn engine_starts_once_after_the_roots_confirm_and_never_before() {
        let (probes, starts, sleeps, logs) = (RefCell::new(0), RefCell::new(0), RefCell::new(Vec::new()), RefCell::new(Vec::new()));
        let outcome = run(
            schedule(), || false, |d| sleeps.borrow_mut().push(d),
            || { *probes.borrow_mut() += 1; if *probes.borrow() < 3 { Err("A root local não respondeu a tempo".into()) } else { Ok(()) } },
            || { assert_eq!(*probes.borrow(), 3, "start before the roots were confirmed"); *starts.borrow_mut() += 1; Ok(()) },
            |l| logs.borrow_mut().push(l.to_string()),
        );
        assert_eq!(outcome, Outcome::Started { attempts: 3 });
        assert_eq!(*starts.borrow(), 1);
        assert_eq!(*sleeps.borrow(), [5, 10, 20].map(Duration::from_secs));
        assert!(logs.borrow().iter().any(|l| l.starts_with("engine_waiting_for_source attempt=1")));
        assert!(logs.borrow().last().unwrap().starts_with("engine_started_after_source attempt=3"));
    }

    #[test]
    fn a_source_that_comes_back_after_a_night_still_starts_the_engine() {
        let (probes, waited, logs) = (RefCell::new(0), RefCell::new(Duration::ZERO), RefCell::new(0));
        let night = Duration::from_secs(10 * 3600);
        let outcome = run(
            schedule(), || false, |d| *waited.borrow_mut() += d,
            || { *probes.borrow_mut() += 1; if *waited.borrow() < night { Err("A root local não respondeu a tempo".into()) } else { Ok(()) } },
            || Ok(()), |_| *logs.borrow_mut() += 1,
        );
        assert!(matches!(outcome, Outcome::Started { .. }), "{outcome:?}");
        assert!(*waited.borrow() < night + 2 * MAX_DELAY);
        assert_eq!(*logs.borrow(), 2, "one line for the wait and one for the start");
    }

    #[test]
    fn unconfirmed_roots_never_start_the_engine_and_shutdown_cancels() {
        let started = RefCell::new(false);
        let turns = RefCell::new(0);
        let closing = || { *turns.borrow_mut() += 1; *turns.borrow() > 500 };
        let outcome = run(schedule(), closing, |_| {}, || Err("x".into()), || { *started.borrow_mut() = true; Ok(()) }, |_| {});
        assert_eq!(outcome, Outcome::Cancelled);
        assert!(!*started.borrow());
        assert_eq!(run(schedule(), || true, |_| {}, || Ok(()), || { *started.borrow_mut() = true; Ok(()) }, |_| {}), Outcome::Cancelled);
        assert!(!*started.borrow());
    }

    #[test]
    fn the_bounded_root_probe_error_is_classified_as_a_root_timeout() {
        fn never(_: &std::path::Path) -> Result<std::path::PathBuf, String> {
            std::thread::sleep(Duration::from_millis(400)); Err("late".into())
        }
        let error = crate::local_media::mirror::canonical_configured_roots_with(
            &[std::path::PathBuf::from("/mnt/hung")], Duration::from_millis(50), never).unwrap_err();
        assert!(waits_for_source(&error), "{error}");
        // A managed v2 profile refuses its own way, and only a new opening admits its sources again.
        assert!(!waits_for_source(crate::InitialManagedGeneration::ERROR));
    }

    #[test]
    fn health_reports_waiting_for_source_and_keeps_the_gate_closed() {
        let mut supervisor = crate::MpdSupervisor::new("/nonexistent/sonante-test.sock");
        let health = supervisor.mark_unavailable(crate::supervisor::MpdUnavailableReason::WaitingForSource);
        assert!(serde_json::to_string(&health).unwrap().contains("waiting_for_source"));
    }
}
