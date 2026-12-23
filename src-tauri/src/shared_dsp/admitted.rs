//! Request registration under the existing lexical/route capability, never a new admission.
use super::*;
use crate::config_save_operation::{AudioTransitionHandle,Transaction};
use request::Pending;
pub(super) enum Owner<'a>{Transaction(&'a Transaction<'a>),Route(&'a AudioTransitionHandle)}
pub(crate) struct Admitted<'a>{state:&'a State,owner:Owner<'a>}
impl State{
 pub(crate) fn for_route<'a>(&'a self,owner:&'a AudioTransitionHandle)->Admitted<'a>{Admitted{state:self,owner:Owner::Route(owner)}}
 pub(crate) fn for_transaction<'a>(&'a self,owner:&'a Transaction<'a>)->Admitted<'a>{Admitted{state:self,owner:Owner::Transaction(owner)}}
}
impl Admitted<'_>{
 fn register<T:Clone+Send+Sync+'static>(&self,kind:request::Kind)->Result<Arc<request::Record<T>>,Error>{
  let session=if kind==request::Kind::Prepare{Some(NEXT.fetch_add(1,Ordering::Relaxed))}else{Some(self.state.generation.load(Ordering::Acquire)).filter(|v|*v!=0)};
  let transition=match self.owner{Owner::Route(r)=>Some(r.generation()),Owner::Transaction(t)=>t.transition_id()};
  let record=request::Record::new(kind,session,transition);
  match self.owner{Owner::Route(r)=>r.register_dsp(record.clone()),Owner::Transaction(t)=>t.register_dsp(record.clone())}.map_err(|_|Error::Busy)?;
  Ok(record)
 }
 fn request<T:Clone+Send+Sync+'static>(&self,kind:request::Kind,build:impl FnOnce(Reply<T>)->Command)->Result<T,Error>{
  let record=self.register(kind)?;
  let result=self.state.request_record(record.clone(),build);
  if result.is_ok()&&!record.cancelled(){record.reconcile();}
  result
 }
 pub fn prepare(&self,preset:EqPreset,failure:FailureCallback)->Result<Prepared,Error>{
  validate_preset(&preset).map_err(|_|Error::ApplyFailed)?;
  self.request(request::Kind::Prepare,|r|Command::Prepare(preset,failure,r))
 }
 pub fn reserve(&self,prepared:&Prepared,transition:u64)->Result<fifo::Reservation,Error>{
  let titular=match self.owner{Owner::Route(r)=>Some(r.generation()),Owner::Transaction(t)=>t.transition_id()};
  if titular!=Some(transition)||!self.state.is_current_session(prepared.generation){return Err(Error::Cancelled)}
  let lease=self.request(request::Kind::Reserve,|r|Command::Reserve(prepared.generation,transition,r))?;
  if lease.id==0||lease.session!=prepared.generation||lease.transition!=transition||lease.pipe!=prepared.pipe{return Err(Error::Cancelled)}
  Ok(fifo::Reservation(lease))
 }
 pub fn stop(&self)->Result<(),Error>{
  let record=self.register(request::Kind::Stop)?;
  let mut delegated=false;
  let result=self.state.stop_record(record.clone(),&mut delegated);
  if !delegated{record.finish(result,false);}
  if result.is_ok()&&!record.cancelled(){record.reconcile();}
  result
 }
 pub fn commit(&self)->Result<(),Error>{self.request(request::Kind::Commit,Command::Commit)}
 pub fn apply(&self,preset:EqPreset)->Result<(),Error>{
  validate_preset(&preset).map_err(|_|Error::ApplyFailed)?;
  self.request(request::Kind::Apply,|r|Command::Apply(preset,r))
 }
 pub fn trial(&self,action:trial::Action)->Result<trial::Reply,Error>{
  if let trial::Action::Play{preset,..}=&action{validate_preset(preset).map_err(|_|Error::ApplyFailed)?;}
  self.request(request::Kind::Apply,|r|Command::Trial(action,r))
 }
 pub fn compare(&self,action:comparison::Action,token:Option<String>,expected:Option<EqPreset>,watch:Option<crate::audio::EqTransitionWatch>)->Result<Snapshot,Error>{
  self.request(request::Kind::Compare,|r|Command::Compare(action,token,expected,watch,r))
 }
}

#[cfg(test)]
mod tests{
 use super::*;
 use crate::config_save_operation::Coordinator;
 use std::sync::mpsc;
 fn complete()->crate::shutdown_attempt::Evidence{crate::shutdown_attempt::Evidence{mpd_stopped:true,fifo_released:true,dsp_stopped:true,artifacts_removed:true,residual:false,other_confirmed:true}}
 #[test]
 fn actual_admitted_enqueue_is_registered_before_worker_and_normal_success_releases_barrier(){
  let state=State::new();let coordinator=Arc::new(Coordinator::new());let guard=coordinator.begin().unwrap();
  let (tx,rx)=mpsc::sync_channel(4);let observed=coordinator.clone();
  let worker=thread::spawn(move||while let Ok(command)=rx.recv(){match command{
   Command::Prepare(_,_,r)=>{assert_eq!(observed.pending_dsp().unwrap().id(),r.record.identity.id);assert!(r.record.identity.session.is_some());r.send(Ok(Prepared{pipe:"/fixture".into(),generation:r.record.identity.session.unwrap()})).ok();},
   Command::Shutdown=>break,_=>panic!("unexpected command")}});
  *state.actor.lock().unwrap()=Some(Actor{sender:tx,worker});
  assert!(state.for_transaction(&guard).prepare(crate::equalizer::flat_preset(),Arc::new(|_,_|{})).is_ok());
  drop(guard);assert!(coordinator.begin().is_ok());state.begin_shutdown();state.join();
 }
 #[test]
 fn cancelled_record_survives_transaction_receiver_and_late_success_until_exact_cleanup(){
  let coordinator=Coordinator::new();let guard=coordinator.begin().unwrap();
  let record=request::Record::<()>::new(request::Kind::Commit,Some(23),None);
  guard.register_dsp(record.clone()).unwrap();assert!(record.expire().is_none());drop(guard);
  assert!(coordinator.begin().is_err());assert!(coordinator.recover_dsp_pending(record.identity.id+1).is_err());
  record.finish(Ok(()),false);assert!(coordinator.begin().is_err());
  let weak=Arc::downgrade(&record);
  let recovery=coordinator.recover_dsp_pending(record.identity.id).unwrap();
  assert!(!recovery.cleaned(crate::shutdown_attempt::Evidence::default()));assert!(coordinator.begin().is_err());
  assert!(recovery.cleaned(complete()));drop(recovery);drop(record);
  assert!(weak.upgrade().is_none());assert!(coordinator.begin().is_ok());
 }
 #[test]
 fn incomplete_stop_and_disconnection_preserve_barrier_without_new_actor(){
  for disconnected in [false,true]{
   let state=State::new();let coordinator=Coordinator::new();let guard=coordinator.begin().unwrap();
   let record=request::Record::<()>::new(request::Kind::Stop,Some(23),None);guard.register_dsp(record.clone()).unwrap();
   if disconnected{record.disconnected();}else{record.finish(Err(Error::CleanupFailed),false);}
   drop(guard);assert!(coordinator.begin().is_err());let recovery=coordinator.recover_dsp_pending(record.identity.id).unwrap();
   assert!(!recovery.cleaned(crate::shutdown_attempt::Evidence::default()));assert!(state.actor.lock().unwrap().is_none());
  }
 }
 #[test]
 fn shutdown_recovers_uncertain_pending_with_its_own_exclusive_authority(){
  let coordinator=Coordinator::new();let guard=coordinator.begin().unwrap();
  let record=request::Record::<()>::new(request::Kind::Commit,Some(23),None);guard.register_dsp(record.clone()).unwrap();
  record.expire();drop(guard);coordinator.request_shutdown(||{});
  assert!(coordinator.recover_dsp_pending(record.identity.id).is_err());
  let shutdown=coordinator.wait_for_idle();assert!(coordinator.reconcile_dsp_shutdown(&shutdown,complete()));
  assert!(record.resolved());assert!(record.result().is_none());drop(shutdown);assert!(coordinator.begin().is_err());
 }
 #[test]
 fn consecutive_live_requests_do_not_invalidate_the_session(){
  let state=State::new();state.generation.store(23,Ordering::Release);
  let coordinator=Coordinator::new();let guard=coordinator.begin().unwrap();
  let (tx,rx)=mpsc::sync_channel(4);let (send,seen)=mpsc::channel();
  let worker=thread::spawn(move||while let Ok(command)=rx.recv(){match command{
   Command::Apply(_,r)|Command::Commit(r)=>{send.send(r.record.identity).unwrap();r.send(Ok(())).ok();},
   Command::Compare(_,_,_,_,r)=>{send.send(r.record.identity).unwrap();r.send(Ok(Snapshot::default())).ok();},
   Command::Shutdown=>break,_=>panic!("unexpected")}});
  *state.actor.lock().unwrap()=Some(Actor{sender:tx,worker});let bound=state.for_transaction(&guard);
  bound.apply(crate::equalizer::flat_preset()).unwrap();bound.compare(comparison::Action::Finish,None,None,None).unwrap();bound.commit().unwrap();
  let ids:Vec<_>=(0..3).map(|_|seen.recv().unwrap()).collect();assert!(ids.iter().all(|i|i.session==Some(23)));assert!(ids.windows(2).all(|i|i[0].id!=i[1].id));assert!(state.is_current_session(23));
  drop(guard);assert!(coordinator.begin().is_ok());state.begin_shutdown();state.join();
 }
 #[test]
 fn refused_enqueue_releases_admission_without_cancel_or_session_invalidation(){
  let state=State::new();state.generation.store(23,Ordering::Release);state.begin_shutdown();
  let coordinator=Coordinator::new();let guard=coordinator.begin().unwrap();
  assert!(state.for_transaction(&guard).apply(crate::equalizer::flat_preset()).is_err());drop(guard);
  assert!(coordinator.begin().is_ok());assert!(state.actor.lock().unwrap().is_none());
 }
}

#[cfg(test)]
mod actor_cancellation_tests{
 use super::*;
 use request::Pending;
 #[test]
 fn expired_blocking_prepare_keeps_identity_owner_and_never_publishes_ready(){
  let (parent,mut fixture)=super::super::resource_tests::session_fixture();
  let pipe=fixture.pipe.clone();let state=State::new();fixture.current=state.generation.clone();
  let fixture=Arc::new(Mutex::new(Some(fixture)));
  let (entered,started)=mpsc::channel();let (release,wait)=mpsc::channel();let wait=Mutex::new(wait);
  *state.preparation_fixture.lock().unwrap()=Some(Arc::new(move|id|{
   entered.send(id).unwrap();wait.lock().unwrap().recv().unwrap();
   let mut s=fixture.lock().unwrap().take().unwrap();s.id=id;Ok(s)
  }));
  let coordinator=crate::config_save_operation::Coordinator::new();let guard=coordinator.begin().unwrap();
  let record=request::Record::new(request::Kind::Prepare,Some(900),None);guard.register_dsp(record.clone()).unwrap();
  let (notify,rx)=mpsc::channel();let reply=Reply{record:record.clone(),notify,completed:state.completed_request.clone()};
  state.sender().unwrap().send(Command::Prepare(crate::equalizer::flat_preset(),Arc::new(|_,_|{}),reply)).unwrap_or_else(|_|panic!("send"));
  assert_eq!(started.recv().unwrap(),900);assert!(state.is_current_session(900));
  assert!(state.await_record(&record,rx,Duration::ZERO).is_err());drop(guard);
  assert!(coordinator.begin().is_err());release.send(()).unwrap();
  // Ordered Stop is the recovery fence; no sleep and no second DSP worker.
  state.stop().unwrap();assert!(!pipe.exists());assert_ne!(state.snapshot().phase,Phase::Ready);
  assert!(matches!(record.result(),Some(Err(Error::Cancelled))));assert!(!record.resolved());
  let recovery=coordinator.recover_dsp_pending(record.identity.id).unwrap();
  assert!(recovery.cleaned(crate::shutdown_attempt::Evidence{mpd_stopped:true,fifo_released:true,dsp_stopped:true,artifacts_removed:true,residual:false,other_confirmed:true}));
  drop(recovery);assert!(coordinator.begin().is_ok());drop(parent);
 }
 #[test]
 fn queued_cancelled_commands_are_acknowledged_without_touching_current_session(){
  let state=State::new();state.generation.store(23,Ordering::Release);
  for kind in [request::Kind::Prepare,request::Kind::Commit,request::Kind::Apply,request::Kind::Compare]{
   match kind{
    request::Kind::Compare=>{
     let (r,rx)=Reply::new(kind,Some(99),None,state.completed_request.clone());let record=r.record.clone();record.expire();
     state.sender().unwrap().send(Command::Compare(comparison::Action::Finish,Some("old".into()),None,None,r)).unwrap_or_else(|_|panic!("send"));rx.recv().unwrap();assert!(matches!(record.result(),Some(Err(Error::Cancelled))));
    },
    request::Kind::Prepare=>{
     let (r,rx)=Reply::new(kind,Some(99),None,state.completed_request.clone());let record=r.record.clone();record.expire();
     state.sender().unwrap().send(Command::Prepare(crate::equalizer::flat_preset(),Arc::new(|_,_|{}),r)).unwrap_or_else(|_|panic!("send"));rx.recv().unwrap();assert!(matches!(record.result(),Some(Err(Error::Cancelled))));
    },
    _=>{
     let (r,rx)=Reply::new(kind,Some(99),None,state.completed_request.clone());let record=r.record.clone();record.expire();
     let cmd=if kind==request::Kind::Apply{Command::Apply(crate::equalizer::flat_preset(),r)}else{Command::Commit(r)};
     state.sender().unwrap().send(cmd).unwrap_or_else(|_|panic!("send"));rx.recv().unwrap();assert!(matches!(record.result(),Some(Err(Error::Cancelled))));
    }
   }
   assert!(state.is_current_session(23));assert_eq!(state.snapshot().phase,Phase::Off);
  }
  state.begin_shutdown();state.join();
 }
}

#[cfg(test)]
mod protected_recovery_tests{
 use super::*;
 #[test]
 fn stale_stop_and_cancelled_commit_never_release_the_current_consumed_fifo(){
  let (_parent,state,prepared)=super::super::fifo_tests::seeded();
  let consumed=state.reserve(&prepared,7).unwrap().consume(55).unwrap_or_else(|_|panic!("consume"));
  let lease=state.reservation.lock().unwrap().as_ref().unwrap().clone();
  for old_stop in [true,false]{
   let (r,rx)=Reply::new(if old_stop{request::Kind::Stop}else{request::Kind::Commit},Some(if old_stop{999}else{prepared.generation}),Some(7),state.completed_request.clone());
   let record=r.record.clone();
   let command=if old_stop{Command::Stop(r)}else{record.expire();Command::Commit(r)};
   state.sender().unwrap().send(command).unwrap_or_else(|_|panic!("send"));rx.recv().unwrap();
   assert!(matches!(record.result(),Some(Err(Error::Cancelled))));assert!(prepared.pipe.exists());assert!(!lease.authorize_cleanup());
   assert!(state.is_current_session(prepared.generation));
  }
  assert_eq!(state.stop(),Err(Error::CleanupFailed));assert!(prepared.pipe.exists());
  consumed.release().unwrap();state.stop().unwrap();assert!(!prepared.pipe.exists());
 }
 #[test]
 fn shutdown_with_cancelled_commit_keeps_the_consumed_fifo_until_supervisor_evidence(){
  let (_parent,state,prepared)=super::super::fifo_tests::seeded();
  let consumed=state.reserve(&prepared,7).unwrap().consume(55).unwrap_or_else(|_|panic!("consume"));
  let (r,rx)=Reply::new(request::Kind::Commit,Some(prepared.generation),Some(7),state.completed_request.clone());
  let record=r.record.clone();record.expire();
  state.begin_shutdown();state.actor.lock().unwrap().as_ref().unwrap().sender.send(Command::Commit(r)).unwrap_or_else(|_|panic!("send"));rx.recv().unwrap();
  assert!(matches!(record.result(),Some(Err(Error::Cancelled))));assert_eq!(state.stop(),Err(Error::CleanupFailed));state.join();assert!(prepared.pipe.exists());
  consumed.release().unwrap();state.stop().unwrap();assert!(!prepared.pipe.exists());
 }
}

#[cfg(test)]
mod late_effect_tests{
 use super::*;
 #[test]
 fn late_apply_compare_and_stop_keep_observed_results_without_retroactive_success(){
  for kind in [request::Kind::Apply,request::Kind::Compare,request::Kind::Stop]{
   let state=State::new();state.generation.store(23,Ordering::Release);
   let coordinator=crate::config_save_operation::Coordinator::new();let guard=coordinator.begin().unwrap();
   let (tx,rx)=mpsc::sync_channel(4);let (entered,started)=mpsc::channel();let (release,wait)=mpsc::channel();let status=state.snapshot.clone();
   let worker=thread::spawn(move||while let Ok(c)=rx.recv(){
    match c{
     Command::Apply(preset,r)=>{entered.send(()).unwrap();wait.recv().unwrap();let mut snapshot=Snapshot::default();snapshot.phase=Phase::Ready;snapshot.applied=Some(preset);snapshot.verified=true;set(&status,snapshot);r.send(Ok(())).ok();},
     Command::Compare(_,_,_,_,r)=>{entered.send(()).unwrap();wait.recv().unwrap();let mut snapshot=Snapshot::default();snapshot.phase=Phase::Ready;snapshot.verified=true;set(&status,snapshot.clone());r.send(Ok(snapshot)).ok();},
     Command::Stop(r)=>{entered.send(()).unwrap();wait.recv().unwrap();set(&status,Snapshot::default());r.send(Ok(())).ok();},
     Command::Shutdown=>break,_=>panic!("unexpected")
    }
   });
   *state.actor.lock().unwrap()=Some(Actor{sender:tx,worker});
   thread::scope(|scope|{
    let caller=scope.spawn(||{
     let bound=state.for_transaction(&guard);
     match kind{request::Kind::Apply=>bound.apply(crate::equalizer::flat_preset()),request::Kind::Compare=>bound.compare(comparison::Action::Finish,None,None,None).map(|_|()),_=>bound.stop()}
    });
    started.recv().unwrap();let pending=coordinator.pending_dsp().unwrap();assert_eq!(pending.identity().kind,kind);
    if kind==request::Kind::Compare{assert!(pending.as_any().downcast_ref::<request::Record<Snapshot>>().unwrap().expire().is_none());}
    else{assert!(pending.as_any().downcast_ref::<request::Record<()>>().unwrap().expire().is_none());}
    release.send(()).unwrap();assert_eq!(caller.join().unwrap(),Err(Error::Cancelled));assert!(!pending.resolved());
    if kind==request::Kind::Compare{assert!(matches!(pending.as_any().downcast_ref::<request::Record<Snapshot>>().unwrap().result(),Some(Ok(_))));}
    else{assert_eq!(pending.as_any().downcast_ref::<request::Record<()>>().unwrap().result(),Some(Ok(())));}
   });
   assert_eq!(state.snapshot().phase,if kind==request::Kind::Stop{Phase::Off}else{Phase::Ready});
   drop(guard);assert!(coordinator.begin().is_err());state.begin_shutdown();state.join();
  }
 }
}
