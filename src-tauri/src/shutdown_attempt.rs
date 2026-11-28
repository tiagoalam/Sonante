//! Sequential explicit shutdown attempts. No process, audio or UI operations.
use std::sync::{Arc, Mutex};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Intent {
    pub code: i32,
    pub restart: bool,
}
#[derive(Default)]
struct Inner {
    intent: Option<Intent>,
    active: Option<u64>,
    next: u64,
    complete: bool,
    failed: bool,
    progress: u8,
}
#[derive(Default)]
pub(crate) struct State(Mutex<Inner>);
pub(crate) struct Attempt {
    state: Arc<State>,
    id: u64,
}
impl State {
    pub fn start(&self, intent: Intent) -> Option<u64> {
        let mut s = self.0.lock().ok()?;
        if s.active.is_some() || s.complete {
            return None;
        }
        if s.intent.is_none() {
            s.intent = Some(intent)
        }
        s.next = s.next.checked_add(1)?;
        let id = s.next;
        s.active = Some(id);
        s.failed = false;
        Some(id)
    }
    pub fn admit(self: &Arc<Self>, intent: Intent) -> Option<Attempt> {
        self.start(intent).map(|id| Attempt {
            state: self.clone(),
            id,
        })
    }
    pub fn done(&self, stage: u8) -> bool {
        self.0.lock().is_ok_and(|s| s.progress & stage != 0)
    }
    pub fn confirmed(&self, stage: u8) {
        if let Ok(mut s) = self.0.lock() {
            s.progress |= stage;
        }
    }
    pub fn complete(&self) -> bool {
        self.0.lock().is_ok_and(|s| s.complete)
    }
}
impl Attempt {
    pub fn failed(&self) {
        if let Ok(mut s) = self.state.0.lock() {
            if s.active == Some(self.id) {
                s.failed = true;
            }
        }
    }
    fn finish(&self) -> Option<Intent> {
        let mut s = self.state.0.lock().ok()?;
        if s.active != Some(self.id) || s.complete || s.failed {
            return None;
        }
        s.complete = true;
        s.intent
    }
    pub fn finish_with(&self, evidence: Evidence) -> Option<Intent> {
        if evidence.complete() {
            self.finish()
        } else {
            None
        }
    }
    pub fn retry_explicit(&self) {
        if let Ok(mut s) = self.state.0.lock() {
            if s.active == Some(self.id) {
                s.failed = false;
            }
        }
    }
}
impl Drop for Attempt {
    fn drop(&mut self) {
        if let Ok(mut s) = self.state.0.lock() {
            if s.active == Some(self.id) {
                s.active = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn intent(restart: bool) -> Intent {
        Intent { code: 9, restart }
    }
    #[test]
    fn success_authorizes_exit_once() {
        let state = Arc::new(State::default());
        let a = state.admit(intent(false)).unwrap();
        assert_eq!(a.finish(), Some(intent(false)));
        assert!(a.finish().is_none());
        assert!(state.complete());
        assert!(state.admit(intent(false)).is_none());
    }
    #[test]
    fn failure_prevents_success_and_retry_preserves_restart() {
        let state = Arc::new(State::default());
        let a = state.admit(intent(true)).unwrap();
        a.failed();
        assert!(a.finish().is_none());
        assert!(state.admit(intent(false)).is_none());
        drop(a);
        let b = state.admit(intent(false)).unwrap();
        assert_eq!(b.finish(), Some(intent(true)));
    }
    #[test]
    fn repeated_failures_preserve_incomplete_state() {
        let state = Arc::new(State::default());
        for _ in 0..2 {
            let a = state.admit(intent(false)).unwrap();
            a.failed();
            assert!(!state.complete());
            drop(a);
        }
        assert!(!state.complete());
    }
    #[test]
    fn explicit_retry_in_same_worker_does_not_admit_another_worker() {
        let state = Arc::new(State::default());
        let a = state.admit(intent(false)).unwrap();
        a.failed();
        a.retry_explicit();
        assert!(state.admit(intent(false)).is_none());
        assert_eq!(a.finish(), Some(intent(false)));
    }
    #[test]
    fn concurrent_requests_have_a_single_worker() {
        let state = Arc::new(State::default());
        let a = state.admit(intent(true)).unwrap();
        let copy = state.clone();
        assert!(
            std::thread::spawn(move || copy.admit(intent(false)).is_none())
                .join()
                .unwrap()
        );
        drop(a);
        assert!(state.admit(intent(false)).is_some());
    }
    #[test]
    fn lexical_attempt_end_does_not_remove_shutdown_requested() {
        let transactions = crate::ConfigTransactionState::new();
        transactions.request_shutdown();
        let a = transactions.shutdown_attempt.admit(intent(false)).unwrap();
        a.failed();
        drop(a);
        assert!(transactions.shutdown_requested());
        assert!(transactions.begin().is_err());
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Evidence {
    pub mpd_stopped: bool,
    pub fifo_released: bool,
    pub dsp_stopped: bool,
    pub artifacts_removed: bool,
    pub residual: bool,
    pub other_confirmed: bool,
}
impl Evidence {
    pub fn complete(self) -> bool {
        self.mpd_stopped
            && self.fifo_released
            && self.dsp_stopped
            && self.artifacts_removed
            && !self.residual
            && self.other_confirmed
    }
}

#[cfg(test)]
mod evidence_tests {
    use super::*;
    fn complete() -> Evidence {
        Evidence {
            mpd_stopped: true,
            fifo_released: true,
            dsp_stopped: true,
            artifacts_removed: true,
            residual: false,
            other_confirmed: true,
        }
    }
    #[test]
    fn every_unresolved_component_blocks_exit_and_restart() {
        for restart in [false, true] {
            for fault in 0..6 {
                let state = Arc::new(State::default());
                let a = state.admit(Intent { code: 0, restart }).unwrap();
                let mut e = complete();
                match fault {
                    0 => e.mpd_stopped = false,
                    1 => e.fifo_released = false,
                    2 => e.dsp_stopped = false,
                    3 => e.artifacts_removed = false,
                    4 => e.residual = true,
                    _ => e.other_confirmed = false,
                }
                assert!(a.finish_with(e).is_none());
                assert!(!state.complete());
                a.failed();
                drop(a);
                let retry = state
                    .admit(Intent {
                        code: 8,
                        restart: !restart,
                    })
                    .unwrap();
                assert_eq!(
                    retry.finish_with(complete()),
                    Some(Intent { code: 0, restart })
                );
            }
        }
    }
    #[test]
    fn confirmed_stages_survive_failed_attempt_without_reactivation() {
        let state = Arc::new(State::default());
        let a = state
            .admit(Intent {
                code: 0,
                restart: false,
            })
            .unwrap();
        state.confirmed(1);
        a.failed();
        drop(a);
        let b = state
            .admit(Intent {
                code: 0,
                restart: false,
            })
            .unwrap();
        assert!(state.done(1));
        assert!(!state.done(8));
        b.failed();
    }
}

// The caller owns shutdown admission; none of these callbacks acquire it.
pub(crate) fn coordinate(
    resources: impl FnOnce() -> Evidence,
    cleanup: impl FnOnce() -> Result<(bool, bool, bool), &'static str>,
    finish_actor: impl FnOnce() -> bool,
) -> Result<Evidence, &'static str> {
    let mut e = resources();
    if !e.mpd_stopped || !e.fifo_released || !e.other_confirmed {
        return Err("SHUTDOWN_RESOURCES_UNCONFIRMED");
    }
    let (stopped, removed, residual) = cleanup()?;
    e.dsp_stopped = stopped;
    e.artifacts_removed = removed;
    e.residual = residual;
    if !e.complete() {
        return Err("SHUTDOWN_DSP_RESIDUAL");
    }
    if !finish_actor() {
        return Err("SHUTDOWN_ACTOR_UNCONFIRMED");
    }
    Ok(e)
}
#[cfg(test)]
mod coordination_tests {
    use super::*;
    use std::cell::RefCell;
    #[test]
    fn release_precedes_cleanup_and_join_and_any_failure_prevents_success() {
        for fault in 0..5 {
            let order = RefCell::new(Vec::new());
            let result = coordinate(
                || {
                    order.borrow_mut().push("mpd-and-release");
                    Evidence {
                        mpd_stopped: fault != 1,
                        fifo_released: fault != 2,
                        other_confirmed: true,
                        ..Evidence::default()
                    }
                },
                || {
                    order.borrow_mut().push("cleanup");
                    Ok((true, fault != 3, fault == 3))
                },
                || {
                    order.borrow_mut().push("join");
                    fault != 4
                },
            );
            if fault == 0 {
                assert!(result.unwrap().complete());
                assert_eq!(*order.borrow(), ["mpd-and-release", "cleanup", "join"]);
            } else {
                assert!(result.is_err());
                if fault <= 2 {
                    assert_eq!(*order.borrow(), ["mpd-and-release"]);
                }
                if fault == 3 {
                    assert_eq!(*order.borrow(), ["mpd-and-release", "cleanup"]);
                }
            }
        }
    }
    #[test]
    fn cleanup_timeout_is_not_an_authorization_to_finish_actor() {
        let called = std::cell::Cell::new(false);
        assert!(coordinate(
            || Evidence {
                mpd_stopped: true,
                fifo_released: true,
                other_confirmed: true,
                ..Evidence::default()
            },
            || Err("SHUTDOWN_DSP_CLEANUP_UNCONFIRMED"),
            || {
                called.set(true);
                true
            }
        )
        .is_err());
        assert!(!called.get());
    }
}

#[cfg(test)]
mod blocked_tests {
    use super::*;
    #[test]
    fn failure_observation_does_not_release_worker_while_it_still_owns_the_attempt() {
        let state = Arc::new(State::default());
        let a = state
            .admit(Intent {
                code: 0,
                restart: false,
            })
            .unwrap();
        let (ready, wait) = std::sync::mpsc::channel();
        let (release, exit) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            a.failed();
            ready.send(()).unwrap();
            exit.recv().unwrap();
            drop(a);
        });
        wait.recv().unwrap();
        assert!(state
            .admit(Intent {
                code: 0,
                restart: true
            })
            .is_none());
        assert!(!state.complete());
        release.send(()).unwrap();
        worker.join().unwrap();
        assert!(state
            .admit(Intent {
                code: 0,
                restart: true
            })
            .is_some());
    }
}
