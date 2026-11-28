//! Internal request evidence. No cancellation action or resource cleanup lives here.
use super::Error;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex,
};
static NEXT_REQUEST: AtomicU64 = AtomicU64::new(1);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Prepare,
    Reserve,
    Commit,
    Apply,
    Compare,
    Stop,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Execution {
    Queued,
    Running,
    Completed,
    NotStarted,
    Uncertain,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Identity {
    pub id: u64,
    pub kind: Kind,
    pub session: Option<u64>,
    pub transition: Option<u64>,
}
struct Inner<T> {
    execution: Execution,
    result: Option<Result<T, Error>>,
    resolved: bool,
    cancel_requested: bool,
    cancel_acknowledged: bool,
}
pub(crate) struct Record<T> {
    pub identity: Identity,
    inner: Mutex<Inner<T>>,
}
// Coordinator holds this same record; it never copies the result into its own state.
pub(crate) trait Pending: Send + Sync {
    #[cfg(test)]
    fn as_any(&self) -> &dyn std::any::Any;
    fn id(&self) -> u64;
    fn identity(&self)->Identity;
    fn transition(&self) -> Option<u64>;
    fn resolved(&self) -> bool;
    fn reconcile(&self) -> bool;
    fn reconcile_shutdown(&self);
}
impl<T: Clone + Send + Sync> Record<T> {
    pub fn new(kind: Kind, session: Option<u64>, transition: Option<u64>) -> Arc<Self> {
        let id = NEXT_REQUEST
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(1))
            .expect("DSP request identity exhausted");
        Arc::new(Self {
            identity: Identity {
                id,
                kind,
                session,
                transition,
            },
            inner: Mutex::new(Inner {
                execution: Execution::Queued,
                result: None,
                resolved: false,
                cancel_requested: false,
                cancel_acknowledged: false,
            }),
        })
    }
    pub fn running(&self) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if inner.execution == Execution::Queued {
            inner.execution = Execution::Running;
        }
    }
    pub fn finish(&self, result: Result<T, Error>, not_started: bool) -> bool {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if inner.result.is_some() {
            return false;
        }
        inner.execution = if not_started {
            Execution::NotStarted
        } else {
            Execution::Completed
        };
        inner.result = Some(result);
        inner.resolved = not_started;
        true
    }
    // Shares the completion lock: a missing notification cannot discard a completed result.
    pub fn expire(&self) -> Option<Result<T, Error>> {
        let mut inner=self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if inner.cancel_requested { return None; }
        if inner.result.is_some() { return inner.result.clone(); }
        inner.cancel_requested=true;
        None
    }
    pub fn cancelled(&self)->bool {
        self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner).cancel_requested
    }
    pub fn complete_publishing(&self, result:Result<T,Error>, publish:impl FnOnce())->bool {
        let mut inner=self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if inner.result.is_some(){return false;}
        let accepted=!inner.cancel_requested;
        if accepted {publish();} else {inner.cancel_acknowledged=true;}
        inner.execution=Execution::Completed;inner.result=Some(result);
        accepted
    }
    pub fn disconnected(&self) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if inner.result.is_none() {
            inner.execution = Execution::Uncertain;
        }
    }
    pub fn result(&self) -> Option<Result<T, Error>> {
        self.inner.lock().ok()?.result.clone()
    }
    #[cfg(test)]
    pub fn request_cancel(&self) -> bool {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if inner.result.is_some() {
            return false;
        }
        inner.cancel_requested = true;
        true
    }
    #[allow(dead_code)]
    pub fn acknowledge_cancel(&self) -> bool {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !inner.cancel_requested {
            return false;
        }
        inner.cancel_acknowledged = true;
        true
    }
    #[cfg(test)]
    pub fn execution(&self) -> Execution {
        self.inner.lock().unwrap().execution
    }
}
impl<T: Clone + Send + Sync + 'static> Pending for Record<T> {
    #[cfg(test)]
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn identity(&self)->Identity{self.identity}
    fn id(&self) -> u64 {
        self.identity.id
    }
    fn transition(&self) -> Option<u64> {
        self.identity.transition
    }
    fn resolved(&self) -> bool {
        self.inner.lock().is_ok_and(|v| v.resolved)
    }
    fn reconcile_shutdown(&self) {
        // Only effects are resolved; an absent/uncertain request result stays absent/uncertain.
        self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner).resolved=true;
    }
    fn reconcile(&self) -> bool {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if inner.result.is_none() {
            return false;
        }
        inner.resolved = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::HashSet, sync::Barrier, thread};
    #[test]
    fn consecutive_and_concurrent_ids_are_unique() {
        let gate = Arc::new(Barrier::new(9));
        let workers: Vec<_> = (0..8)
            .map(|_| {
                let gate = gate.clone();
                thread::spawn(move || {
                    gate.wait();
                    (0..16)
                        .map(|_| Record::<()>::new(Kind::Apply, Some(7), None).identity.id)
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        gate.wait();
        let ids: Vec<_> = workers
            .into_iter()
            .flat_map(|w| w.join().unwrap())
            .collect();
        assert_eq!(ids.len(), ids.iter().copied().collect::<HashSet<_>>().len());
    }
    #[test]
    fn result_is_written_once_and_is_separate_from_reconciliation() {
        let record = Record::new(Kind::Commit, Some(19), Some(3));
        record.running();
        assert_eq!(record.execution(), Execution::Running);
        assert!(record.finish(Ok(17), false));
        assert!(!record.finish(Err(Error::ControlFailed), false));
        record.disconnected();
        assert_eq!(record.result(), Some(Ok(17)));
        assert!(!record.resolved());
        assert!(record.reconcile());
        assert!(record.resolved());
    }
    #[test]
    fn rejected_enqueue_is_not_started_and_already_safe() {
        let record = Record::<()>::new(Kind::Prepare, None, None);
        assert_eq!(record.execution(), Execution::Queued);
        assert!(record.finish(Err(Error::Busy), true));
        record.running();
        assert_eq!(record.execution(), Execution::NotStarted);
        assert!(record.resolved());
    }
    #[test]
    fn disconnection_is_uncertain_and_can_receive_a_late_result() {
        let record = Record::<()>::new(Kind::Stop, Some(19), None);
        record.disconnected();
        assert_eq!(record.execution(), Execution::Uncertain);
        assert!(!record.resolved());
        assert!(!record.reconcile());
        assert!(record.finish(Err(Error::CleanupFailed), false));
        assert!(!record.resolved());
    }
    #[test]
    fn cancellation_metadata_does_not_destroy_or_complete_a_request() {
        let record = Record::<()>::new(Kind::Compare, Some(11), None);
        assert!(!record.acknowledge_cancel());
        assert!(record.request_cancel());
        assert!(record.acknowledge_cancel());
        assert!(record.result().is_none());
        assert!(!record.resolved());
        assert!(record.finish(Ok(()), false));
        assert!(!record.request_cancel());
        assert_eq!(record.identity.session, Some(11));
    }
    #[test]
    fn response_survives_receiver_abandonment_and_completion_cache_is_bounded() {
        let cache = Arc::new(Mutex::new(None));
        let (reply, rx) =
            super::super::Reply::<u64>::new(Kind::Apply, Some(44), None, cache.clone());
        let record = reply.record.clone();
        let weak = Arc::downgrade(&record);
        drop(rx);
        assert!(reply.send(Ok(123)).is_err());
        assert_eq!(record.result(), Some(Ok(123)));
        drop(reply);
        drop(record);
        assert!(weak.upgrade().is_some());
        let (next, _) = super::super::Reply::new(Kind::Commit, Some(44), None, cache.clone());
        next.send(Ok(())).ok();
        assert!(weak.upgrade().is_none());
    }
    #[test]
    fn requests_about_same_session_do_not_invalidate_its_generation() {
        let state = super::super::State::new();
        state.generation.store(44, Ordering::Release);
        let a = Record::<()>::new(Kind::Apply, Some(44), None);
        let b = Record::<()>::new(Kind::Compare, Some(44), None);
        assert_ne!(a.identity.id, b.identity.id);
        assert_eq!(a.identity.session, b.identity.session);
        assert!(state.is_current_session(44));
    }
}

#[cfg(test)]
mod transport_tests {
    use super::*;
    use crate::shared_dsp::{Actor, Command, State};
    use std::{sync::mpsc, thread};
    #[test]
    fn refused_real_enqueue_has_identity_and_retains_not_started_result() {
        let state = State::new();
        let (tx, _rx) = mpsc::sync_channel(1);
        tx.send(Command::Shutdown)
            .unwrap_or_else(|_| panic!("fixture"));
        *state.actor.lock().unwrap() = Some(Actor {
            sender: tx,
            worker: thread::spawn(|| {}),
        });
        assert_eq!(state.commit(), Err(Error::Busy));
        let cache = state.completed_request.lock().unwrap();
        let record = cache
            .as_ref()
            .unwrap()
            .as_any()
            .downcast_ref::<Record<()>>()
            .unwrap();
        assert!(record.identity.id > 0);
        assert_eq!(record.execution(), Execution::NotStarted);
        assert_eq!(record.result(), Some(Err(Error::Busy)));
    }
    #[test]
    fn dropping_worker_reply_keeps_uncertainty_in_completion_cache() {
        let cache = Arc::new(Mutex::new(None));
        let (reply, rx) =
            crate::shared_dsp::Reply::<()>::new(Kind::Apply, Some(11), None, cache.clone());
        let id = reply.record.identity.id;
        drop(reply);
        assert!(rx.recv().is_err());
        let cache = cache.lock().unwrap();
        let record = cache
            .as_ref()
            .unwrap()
            .as_any()
            .downcast_ref::<Record<()>>()
            .unwrap();
        assert_eq!(record.identity.id, id);
        assert_eq!(record.execution(), Execution::Uncertain);
        assert!(!record.resolved());
    }
}

#[cfg(test)]
mod normal_protocol_tests {
    use super::*;
    use crate::shared_dsp::{comparison, Actor, Command, Prepared, Snapshot, State};
    use std::{sync::mpsc, thread};
    #[test]
    fn normal_requests_keep_typed_results_and_distinct_identities() {
        let state = State::new();
        let (tx, rx) = mpsc::sync_channel::<Command>(4);
        let (observed, events) = mpsc::channel();
        let worker = thread::spawn(move || {
            while let Ok(command) = rx.recv() {
                command.mark_running();
                match command {
                    Command::Prepare(_, _, r) => {
                        observed.send(r.record.identity).unwrap();
                        r.send(Ok(Prepared {
                            pipe: "/fixture/pcm.s32le".into(),
                            generation: 77,
                        }))
                        .ok();
                    }
                    Command::Commit(r) | Command::Apply(_, r) | Command::Stop(r) => {
                        observed.send(r.record.identity).unwrap();
                        r.send(Ok(())).ok();
                    }
                    Command::Compare(_, _, _, _, r) => {
                        observed.send(r.record.identity).unwrap();
                        r.send(Ok(Snapshot::default())).ok();
                    }
                    Command::Shutdown => break,
                    _ => panic!("unexpected fixture command"),
                }
            }
        });
        *state.actor.lock().unwrap() = Some(Actor { sender: tx, worker });
        let prepared = state
            .prepare(crate::equalizer::flat_preset(), Arc::new(|_, _| {}))
            .unwrap();
        assert_eq!(prepared.generation, 77);
        state.generation.store(77, Ordering::Release);
        state.commit().unwrap();
        state.apply(crate::equalizer::flat_preset()).unwrap();
        state
            .compare(comparison::Action::Finish, None, None, None)
            .unwrap();
        assert!(state.is_current_session(77));
        state.stop().unwrap();
        let identities: Vec<_> = (0..5).map(|_| events.recv().unwrap()).collect();
        assert_eq!(
            identities.iter().map(|v| v.kind).collect::<Vec<_>>(),
            [
                Kind::Prepare,
                Kind::Commit,
                Kind::Apply,
                Kind::Compare,
                Kind::Stop
            ]
        );
        assert_eq!(identities[0].session, None);
        assert!(identities[1..].iter().all(|v| v.session == Some(77)));
        assert_eq!(
            identities
                .iter()
                .map(|v| v.id)
                .collect::<std::collections::HashSet<_>>()
                .len(),
            5
        );
        state.begin_shutdown();
        state.join();
    }
}

#[cfg(test)]
mod identified_timeout_tests {
 use super::*;
 use crate::shared_dsp::State;
 use std::sync::mpsc;
 #[test]
 fn completed_result_wins_over_missing_notification(){
  let state=State::new();let record=Record::new(Kind::Commit,Some(4),None);
  record.finish(Ok(11),false);let (_tx,rx)=mpsc::channel();
  assert_eq!(state.await_record(&record,rx,std::time::Duration::ZERO),Ok(11));
  assert!(!record.cancelled());
 }
 #[test]
 fn confirmed_expiration_cannot_be_retroactively_successful(){
  let state=State::new();state.generation.store(4,Ordering::Release);
  let record=Record::new(Kind::Apply,Some(4),None);let (_tx,rx)=mpsc::channel();
  assert_eq!(state.await_record(&record,rx,std::time::Duration::ZERO),Err(Error::ControlFailed));
  assert!(record.cancelled());assert!(record.acknowledge_cancel());
  record.finish(Ok(11),false);assert_eq!(record.result(),Some(Ok(11)));assert!(!record.resolved());
  assert_eq!(record.expire(),None);assert!(state.is_current_session(4));
 }
 #[test]
 fn cancellation_and_publication_are_linearized_without_io(){
  for cancel_first in [false,true]{
   let record=Record::new(Kind::Prepare,Some(4),None);let published=std::cell::Cell::new(false);
   if cancel_first{assert!(record.request_cancel());}
   assert_eq!(record.complete_publishing(Ok(11),||published.set(true)),!cancel_first);
   assert_eq!(published.get(),!cancel_first);
   assert!(!record.request_cancel());assert_eq!(record.result(),Some(Ok(11)));
  }
 }
 #[test]
 fn timeout_does_not_enqueue_stop_or_invalidate_another_session(){
  use crate::shared_dsp::{Actor,Command};
  let state=State::new();state.generation.store(9,Ordering::Release);
  let (tx,rx)=mpsc::sync_channel::<Command>(4);
  let (ready,entered)=mpsc::channel();let (release,wait)=mpsc::channel();
  let worker=std::thread::spawn(move||{ready.send(()).unwrap();wait.recv().unwrap();assert!(rx.try_recv().is_err());});
  *state.actor.lock().unwrap()=Some(Actor{sender:tx,worker});entered.recv().unwrap();
  let record=Record::<()>::new(Kind::Commit,Some(4),None);let (_tx,reply)=mpsc::channel();
  assert!(state.await_record(&record,reply,std::time::Duration::ZERO).is_err());
  assert!(state.is_current_session(9));release.send(()).unwrap();
  let actor=state.actor.lock().unwrap().take().unwrap();actor.worker.join().unwrap();
 }
 #[test]
 fn worker_can_complete_while_lexical_owner_holds_admission(){
  let coordinator=crate::config_save_operation::Coordinator::new();let owner=coordinator.begin().unwrap();
  let record=Record::new(Kind::Apply,Some(4),None);owner.register_dsp(record.clone()).unwrap();
  let copy=record.clone();std::thread::spawn(move||{copy.finish(Ok(11),false);}).join().unwrap();
  assert_eq!(record.result(),Some(Ok(11)));drop(owner);assert!(coordinator.begin().is_err());
  assert!(record.reconcile());assert!(coordinator.begin().is_ok());
 }
}

#[cfg(test)]
mod completion_race_tests {
 use super::*;
 #[test]
 fn concurrent_timeout_and_completion_have_one_consistent_winner(){
  for _ in 0..32{
   let record=Record::new(Kind::Commit,Some(23),Some(7));let gate=Arc::new(std::sync::Barrier::new(3));
   let r=record.clone();let g=gate.clone();let timeout=std::thread::spawn(move||{g.wait();r.expire()});
   let r=record.clone();let g=gate.clone();let complete=std::thread::spawn(move||{g.wait();r.complete_publishing(Ok(11),||{})});
   gate.wait();let response=timeout.join().unwrap();let published=complete.join().unwrap();
   assert_eq!(response.is_some(),published);assert_eq!(record.cancelled(),!published);assert_eq!(record.result(),Some(Ok(11)));
  }
 }
}
