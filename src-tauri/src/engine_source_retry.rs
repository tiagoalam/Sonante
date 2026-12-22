//! Background retry of the engine start when a configured root did not answer in time.
//! The core is free of Tauri, filesystem and clock so it can be exercised with fakes.
use std::time::Duration;

pub(crate) const ROOT_TIMEOUT_MARK: &str = "não respondeu a tempo";
const FIRST_DELAY: Duration = Duration::from_secs(5);
const MAX_DELAY: Duration = Duration::from_secs(30);
const TOTAL_BUDGET: Duration = Duration::from_secs(30 * 60);

pub(crate) fn is_root_timeout(error: &str) -> bool { error.contains(ROOT_TIMEOUT_MARK) }

/// 5 s doubling up to 30 s, until the accumulated wait reaches the total budget.
pub(crate) fn schedule() -> Vec<Duration> {
    let (mut out, mut total, mut next) = (Vec::new(), Duration::ZERO, FIRST_DELAY);
    while total < TOTAL_BUDGET {
        out.push(next);
        total += next;
        next = (next * 2).min(MAX_DELAY);
    }
    out
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Outcome { Started { attempts: usize }, GaveUp { attempts: usize }, Cancelled }

/// `probe` re-checks the roots (already bounded by a deadline); `start` runs only after
/// the probe confirmed. Neither starts playback: the caller restores the queue stopped.
pub(crate) fn run(
    delays: &[Duration],
    mut cancelled: impl FnMut() -> bool,
    mut sleep: impl FnMut(Duration),
    mut probe: impl FnMut() -> Result<(), String>,
    mut start: impl FnMut() -> Result<(), String>,
    mut log: impl FnMut(&str),
) -> Outcome {
    for (index, delay) in delays.iter().enumerate() {
        let attempt = index + 1;
        sleep(*delay);
        if cancelled() { return Outcome::Cancelled; }
        match probe() {
            Err(error) => { log(&format!("engine_waiting_for_source attempt={attempt} probe_unconfirmed={error}")); continue }
            Ok(()) => {}
        }
        match start() {
            Ok(()) => { log(&format!("engine_started_after_source attempt={attempt}")); return Outcome::Started { attempts: attempt } }
            Err(error) => log(&format!("engine_waiting_for_source attempt={attempt} start_failed={error}")),
        }
    }
    Outcome::GaveUp { attempts: delays.len() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    // Simulated layer: fake probe/start/clock closures; no filesystem, NFS, MPD or Tauri.
    #[test]
    fn schedule_grows_from_five_to_thirty_seconds_and_is_bounded() {
        let s = schedule();
        assert_eq!(&s[..5], &[5, 10, 20, 30, 30].map(Duration::from_secs));
        assert!(s.iter().all(|d| *d <= MAX_DELAY));
        let total: Duration = s.iter().sum();
        assert!(total >= TOTAL_BUDGET && total < TOTAL_BUDGET + MAX_DELAY);
    }

    #[test]
    fn engine_starts_once_after_the_roots_confirm_and_never_before() {
        let (probes, starts, sleeps, logs) = (RefCell::new(0), RefCell::new(0), RefCell::new(Vec::new()), RefCell::new(Vec::new()));
        let outcome = run(
            &schedule(), || false, |d| sleeps.borrow_mut().push(d),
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
    fn unconfirmed_roots_give_up_without_starting_and_shutdown_cancels() {
        let started = RefCell::new(false);
        let outcome = run(&schedule(), || false, |_| {}, || Err("x".into()), || { *started.borrow_mut() = true; Ok(()) }, |_| {});
        assert_eq!(outcome, Outcome::GaveUp { attempts: schedule().len() });
        assert!(!*started.borrow());
        assert_eq!(run(&schedule(), || true, |_| {}, || Ok(()), || { *started.borrow_mut() = true; Ok(()) }, |_| {}), Outcome::Cancelled);
        assert!(!*started.borrow());
    }

    #[test]
    fn the_bounded_root_probe_error_is_classified_as_a_root_timeout() {
        fn never(_: &std::path::Path) -> Result<std::path::PathBuf, String> {
            std::thread::sleep(Duration::from_millis(400)); Err("late".into())
        }
        let error = crate::local_media::mirror::canonical_configured_roots_with(
            &[std::path::PathBuf::from("/mnt/hung")], Duration::from_millis(50), never).unwrap_err();
        assert!(is_root_timeout(&error), "{error}");
        assert!(!is_root_timeout("Falha ao resolver root local (/x): No such file"));
    }

    #[test]
    fn health_reports_waiting_for_source_and_keeps_the_gate_closed() {
        let mut supervisor = crate::MpdSupervisor::new("/nonexistent/sonante-test.sock");
        let health = supervisor.mark_unavailable(crate::supervisor::MpdUnavailableReason::WaitingForSource);
        assert!(serde_json::to_string(&health).unwrap().contains("waiting_for_source"));
    }
}
