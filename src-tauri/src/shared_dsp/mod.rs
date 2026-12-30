//! Shared-only DSP: an owned MPD PCM pipe, never a system capture or Direct route.
pub(crate) mod availability;
#[cfg(not(feature = "homologation-package"))]
mod binary;
mod continuity;
pub(crate) mod diagnostics;
pub(crate) mod comparison;
mod io;
pub(crate) mod fifo;
pub(crate) mod request;
mod admitted;
mod peq;
mod runtime;
mod level;
pub(crate) mod trial;
pub(crate) mod safety;
use crate::equalizer::{validate_preset, EqPreset};
use io::{Environment, Node};
use runtime::{
    CamillaRuntimeController, LocalWebSocketTransport, RuntimeEndpoint, RuntimeHealth,
    RuntimeShared,
};
use serde::Serialize;
use serde_json::json;
#[cfg(not(feature = "homologation-package"))]
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::{
        fd::AsRawFd,
        unix::{
            ffi::OsStrExt,
            fs::{FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt},
        },
    },
    path::PathBuf,
    process::{Child, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering},
        mpsc::{self, Sender, SyncSender},
        Arc, Mutex, RwLock,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Error {
    Busy,
    RuntimeMissing,
    RuntimeUntrusted,
    RuntimeStartFailed,
    RuntimeExited,
    ControlFailed,
    ApplyFailed,
    RollbackFailed,
    PipeWireUnavailable,
    SinkUnavailable,
    NodeMissing,
    GraphInvalid,
    Cancelled,
    CleanupFailed,
    ContinuityLost,
    ComparisonStale,
    ComparisonInterrupted,
    ComparisonUnavailable,
    TrialEnded,
    TrialNotPlaying,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "EQ_{self:?}")
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Phase {
    Off,
    Preparing,
    Ready,
    Active,
    Updating,
    Stopping,
    Error,
}
#[derive(Clone, Debug, Serialize)]
pub(crate) struct Snapshot {
    pub comparison: Option<comparison::Comparison>,
    /// Temporary filters of a headphone test; `applied` is what comes back afterwards.
    pub trial: Option<trial::Trial>,
    pub protection: Option<safety::Protection>,
    pub transition: Option<String>,
    pub in_path: Option<bool>,
    pub revision: u64,
    pub phase: Phase,
    pub applied: Option<EqPreset>,
    pub error: Option<Error>,
    pub pcm_rate: u32,
    pub pcm_channels: u8,
    pub verified: bool,
    /// No session is current and the last cleanup finished: process stopped, files removed.
    /// Filled in when the state is read, so an `error` kept for the screen can be told from a
    /// live one.
    #[serde(skip)]
    pub cleanup_proven: bool,
}
impl Default for Snapshot {
    fn default() -> Self {
        Self {
            comparison: None,
            trial: None,
            protection: None,
            transition: None,
            in_path: None,
            revision: 0,
            phase: Phase::Off,
            applied: None,
            error: None,
            pcm_rate: 48000,
            pcm_channels: 2,
            verified: false,
            cleanup_proven: false,
        }
    }
}
#[derive(Clone)]
pub(crate) struct Prepared {
    pub pipe: PathBuf,
    pub generation: u64,
}
struct Reply<T: Clone + Send + Sync + 'static> {
    record: Arc<request::Record<T>>,
    notify: Sender<()>,
    completed: Arc<Mutex<Option<Arc<dyn request::Pending>>>>,
}
impl<T: Clone + Send + Sync + 'static> Reply<T> {
    #[cfg(test)]
    fn new(kind: request::Kind, session: Option<u64>, transition: Option<u64>, completed: Arc<Mutex<Option<Arc<dyn request::Pending>>>>)
        -> (Self, mpsc::Receiver<()>) {
        let record = request::Record::new(kind, session, transition);
        let (notify, rx) = mpsc::channel();
        (Self { record, notify, completed }, rx)
    }
    fn send(&self, result: Result<T, Error>) -> Result<(), mpsc::SendError<()>> {
        if self.record.cancelled(){self.record.acknowledge_cancel();}
        let no_effect=matches!(result,Err(Error::ComparisonStale|Error::ComparisonUnavailable|Error::Busy));
        self.record.finish(result, no_effect);
        *self.completed.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(self.record.clone());
        self.notify.send(())
    }
}
impl<T: Clone + Send + Sync + 'static> Drop for Reply<T> {
    fn drop(&mut self) {
        if self.record.result().is_none() {
            self.record.disconnected();
            *self.completed.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(self.record.clone());
        }
    }
}
/// Told when a headphone adjustment had to come down: the preset in the engine and its new level.
pub(crate) type LevelCallback = Arc<dyn Fn(EqPreset, f64) + Send + Sync>;
pub(crate) type FailureCallback = Arc<dyn Fn(u64, Error) + Send + Sync>;
enum Command {
    Prepare(EqPreset, FailureCallback, Reply<Prepared>),
    Commit(Reply<()>),
    Apply(EqPreset, Reply<()>),
    Compare(comparison::Action,Option<String>,Option<EqPreset>,Option<crate::audio::EqTransitionWatch>,Reply<Snapshot>),
    Trial(trial::Action, Reply<trial::Reply>),
    Stop(Reply<()>),
    Reserve(u64, u64, Reply<Arc<fifo::Lease>>),
    Shutdown,
    #[cfg(test)]
    OwnTestSetup(SetupFiles, Reply<()>),
    #[cfg(test)] OwnTestSession(Box<Session>, Reply<()>),
}
impl Command {
    fn refuse(self) {
        macro_rules! refuse {($r:expr)=>{{let r=$r;r.record.acknowledge_cancel();r.record.finish(Err(Error::Cancelled),true);let _=r.send(Err(Error::Cancelled));}}}
        match self {
            Self::Prepare(_,_,r)=>{refuse!(r);},
            Self::Commit(r)|Self::Apply(_,r)|Self::Stop(r)=>{refuse!(r);},
            Self::Compare(_,_,_,_,r)=>{refuse!(r);},
            Self::Trial(_,r)=>{refuse!(r);},
            Self::Reserve(_,_,r)=>{refuse!(r);},
            Self::Shutdown=>{},
            #[cfg(test)] Self::OwnTestSetup(_,r)=>{refuse!(r);},
            #[cfg(test)] Self::OwnTestSession(_,r)=>{refuse!(r);},
        }
    }
    fn expected_session(&self)->Option<u64>{
        match self {
            Self::Commit(r)|Self::Apply(_,r)|Self::Stop(r)=>r.record.identity.session,
            Self::Compare(_,_,_,_,r)=>r.record.identity.session,
            Self::Trial(_,r)=>r.record.identity.session,
            Self::Reserve(_,_,r)=>r.record.identity.session,
            _=>None,
        }
    }
    fn cancelled(&self)->bool {
        match self {
            Self::Prepare(_,_,r)=>r.record.cancelled(),
            Self::Commit(r)|Self::Apply(_,r)=>r.record.cancelled(),
            Self::Compare(_,_,_,_,r)=>r.record.cancelled(),
            Self::Trial(_,r)=>r.record.cancelled(),
            Self::Reserve(_,_,r)=>r.record.cancelled(),
            _=>false, // Stop must finish even after its caller expires.
        }
    }
    fn mark_running(&self) {
        match self {
            Self::Prepare(_, _, r) => r.record.running(),
            Self::Commit(r) | Self::Stop(r) | Self::Apply(_, r) => r.record.running(),
            Self::Compare(_, _, _, _, r) => r.record.running(),
            Self::Trial(_, r) => r.record.running(),
            Self::Reserve(_, _, r) => r.record.running(),
            Self::Shutdown => {},
            #[cfg(test)] Self::OwnTestSetup(_, r) | Self::OwnTestSession(_,r) => r.record.running(),
        }
    }
}
struct Actor {
    sender: SyncSender<Command>,
    worker: JoinHandle<()>,
}
// Join may temporarily own the handle outside State::actor. This witness
// prevents an absent handle from being mistaken for a completed worker.
struct WorkerRunning(Arc<AtomicBool>);
impl Drop for WorkerRunning {
    fn drop(&mut self) { self.0.store(false, Ordering::Release); }
}
#[cfg(test)]
type PreparationFixture=Arc<dyn Fn(u64)->Result<Session,PreparationFailure>+Send+Sync>;
pub(crate) struct State {
    actor: Mutex<Option<Actor>>,
    snapshot: Arc<Mutex<Snapshot>>,
    generation: Arc<AtomicU64>,
    transport: Arc<AtomicU8>,
    shutdown: Arc<AtomicBool>,
    start_gate: Arc<RwLock<()>>,
    residual: Arc<Mutex<Option<PreparationResidual>>>,
    completed_request: Arc<Mutex<Option<Arc<dyn request::Pending>>>>,
    last_cleanup: Arc<Mutex<Option<CleanupOutcome>>>,
    reservation: Arc<Mutex<Option<Arc<fifo::Lease>>>>,
    worker_running: Arc<AtomicBool>,
    level_callback: Arc<std::sync::OnceLock<LevelCallback>>,
    #[cfg(test)] preparation_fixture: Arc<Mutex<Option<PreparationFixture>>>,
}
impl State {
    pub fn new() -> Self {
        Self {
            actor: Mutex::new(None),
            snapshot: Arc::new(Mutex::new(Snapshot::default())),
            generation: Arc::new(AtomicU64::new(0)),
            transport: Arc::new(AtomicU8::new(0)),
            shutdown: Arc::new(AtomicBool::new(false)),
            start_gate: Arc::new(RwLock::new(())),
            residual: Arc::new(Mutex::new(None)),
            completed_request: Arc::new(Mutex::new(None)),
            last_cleanup: Arc::new(Mutex::new(None)),
            reservation: Arc::new(Mutex::new(None)),
            worker_running: Arc::new(AtomicBool::new(false)),
            level_callback: Arc::default(),
            #[cfg(test)] preparation_fixture: Arc::new(Mutex::new(None)),
        }
    }
    pub fn on_level_lowered(&self, callback: LevelCallback) { let _ = self.level_callback.set(callback); }
    pub fn snapshot(&self) -> Snapshot {
        let mut snapshot=self.snapshot.lock().map(|s| s.clone()).unwrap_or(Snapshot {
            phase: Phase::Error,
            error: Some(Error::ControlFailed),
            ..Snapshot::default()
        });
        if self.shutdown.load(Ordering::Acquire) && !matches!(snapshot.phase,Phase::Off|Phase::Error){
            snapshot.phase=Phase::Stopping;snapshot.verified=false;
        }
        snapshot.cleanup_proven = self.generation.load(Ordering::Acquire) == 0
            && !self.shutdown.load(Ordering::Acquire)
            && self.cleanup_observation().is_some_and(CleanupOutcome::complete);
        snapshot
    }
    pub fn record_transition(&self, value: &str) {
        let mut s = self.snapshot();
        s.transition = Some(value.into());
        set(&self.snapshot, s);
    }
    /// Publish a non-active startup restore state before preflight begins.
    /// A persisted preference never sets `verified` or claims an in-path DSP.
    pub fn begin_restore(&self) -> bool {
        if self.shutdown.load(Ordering::Acquire) { return false; }
        let mut current = self.snapshot();
        if current.phase != Phase::Off || current.applied.is_some() || current.comparison.is_some() {
            return false;
        }
        current.phase = Phase::Preparing;
        current.error = None;
        current.verified = false;
        set(&self.snapshot, current);
        true
    }
    /// Return to the idle snapshot when startup restoration loses its
    /// preference revision before touching the route or creating a DSP.
    pub fn cancel_restore(&self) {
        let mut current = self.snapshot();
        if current.phase == Phase::Preparing
            && !current.verified
            && current.applied.is_none()
            && current.comparison.is_none()
        {
            current.phase = Phase::Off;
            current.error = None;
            current.in_path = None;
            set(&self.snapshot, current);
        }
    }
    pub fn record_failure(&self, error: Error) {
        let mut current = self.snapshot();
        current.error = Some(error);
        if current.applied.is_none() {
            // A diagnostic must not turn unresolved preparation/cleanup into Off.
            if !matches!(current.phase, Phase::Error | Phase::Stopping) {
                current.phase = Phase::Off;
            }
            current.verified = false;
        }
        set(&self.snapshot, current);
    }
    pub fn verify_prepared(&self, prepared: &Prepared) -> bool {
        self.generation.load(Ordering::Acquire) == prepared.generation
            && !self.shutdown.load(Ordering::Acquire)
    }
    pub fn observe_playing(&self, playing: bool) {
        self.transport.store(u8::from(playing), Ordering::Release);
    }
    pub fn is_current_session(&self, generation: u64) -> bool {
        generation != 0
            && !self.shutdown.load(Ordering::Acquire)
            && self.generation.load(Ordering::Acquire) == generation
    }
    fn sender(&self) -> Result<SyncSender<Command>, Error> {
        let mut actor = self.actor.lock().map_err(|_| Error::ControlFailed)?;
        if self.shutdown.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        if self.residual.lock().map_err(|_| Error::CleanupFailed)?.is_some() {
            return Err(Error::Busy);
        }
        if let Some(a) = &*actor {
            return Ok(a.sender.clone());
        }
        if self.worker_running.load(Ordering::Acquire) { return Err(Error::Busy); }
        let (tx, rx) = mpsc::sync_channel::<Command>(4);
        let status = self.snapshot.clone();
        let generation = self.generation.clone();
        let transport = self.transport.clone();
        let shutdown = self.shutdown.clone();
        let start_gate = self.start_gate.clone();
        let residual = self.residual.clone();
        let last_cleanup=self.last_cleanup.clone();
        let reservation=self.reservation.clone();
        #[cfg(test)] let preparation_fixture=self.preparation_fixture.clone();
        let level_callback = self.level_callback.clone();
        let running = self.worker_running.clone();
        running.store(true, Ordering::Release);
        let worker = thread::Builder::new()
            .name("sonante-shared-eq".into())
            .spawn(move || {
                let _running = WorkerRunning(running);
                let mut session: Option<Session> = None;
                let mut setup_residual: Option<SetupFiles> = None;
                let mut cleanup_pending = false;
                let mut session_failure: Option<FailureCallback> = None;
                let mut committed = false;
                let mut next_health = Instant::now();
                loop {
                    let command = rx.recv_timeout(Duration::from_millis(500));
                    let command=match command {
                        Ok(command) if shutdown.load(Ordering::Acquire) && !matches!(command,Command::Stop(_)|Command::Shutdown)=>{command.refuse();continue;},
                        value=>value,
                    };
                    let command=match command{
                        Ok(c) if c.cancelled() || c.expected_session().is_some_and(|id|session.as_ref().is_some_and(|s|s.id!=id))=>{c.refuse();continue;},c=>c};
                    if let Ok(command)=&command {command.mark_running();}
                    match command {
                        Ok(Command::Prepare(preset, failure, reply)) => {
                            if session.is_some() || setup_residual.is_some() {
                                let _ = reply.send(Err(Error::Busy));
                                continue;
                            }
                            session_failure = None;
                            set(
                                &status,
                                Snapshot {
                                    phase: Phase::Preparing,
                                    ..Snapshot::default()
                                },
                            );
                            let preparation_started = Instant::now();
                            diagnostics::event("dsp.prepare", "started", Some(0), json!({}));
                            let id=reply.record.identity.session.unwrap_or_else(||NEXT.fetch_add(1,Ordering::Relaxed));
                            let start=||Session::start_identified(
                                id,
                                ||reply.record.cancelled(),
                                preset.clone(),
                                generation.clone(),
                                shutdown.clone(),
                                start_gate.clone(),
                                Environment::default(),
                            );
                            #[cfg(test)] let start=||{
                                let fixture=preparation_fixture.lock().unwrap().clone();
                                if let Some(fixture)=fixture{generation.store(id,Ordering::Release);fixture(id)}else{start()}
                            };
                            match start() {
                                Ok(s) => {
                                    if shutdown.load(Ordering::Acquire)||reply.record.cancelled(){
                                        session=Some(s);cleanup_pending=true;
                                        set(&status,Snapshot{phase:Phase::Stopping,..Snapshot::default()});
                                        let _=reply.send(Err(Error::Cancelled));continue;
                                    }
                                    let prepared = Prepared {
                                        pipe: s.pipe.clone(),
                                        generation: s.id,
                                    };
                                    reply.record.complete_publishing(Ok(prepared.clone()),||set(&status,Snapshot{phase:Phase::Ready,..Snapshot::default()}));
                                    cleanup_pending=reply.record.cancelled();
                                    session = Some(s);
                                    session_failure = Some(failure);
                                    committed = false;
                                    diagnostics::event("dsp.prepare", "ok", Some(preparation_started.elapsed().as_millis()), json!({"generation": prepared.generation}));
                                    let _ = reply.send(Ok(prepared));
                                }
                                Err(failure) => {
                                    let error = failure.error;
                                    cleanup_pending = failure.residual.is_some();
                                    match failure.residual {
                                        Some(PreparationResidual::Session(s)) => session = Some(*s),
                                        Some(PreparationResidual::Setup(files)) => setup_residual = Some(files),
                                        None => {}
                                    }
                                    diagnostics::event("dsp.prepare", "error", Some(preparation_started.elapsed().as_millis()), json!({"error": error}));
                                    set(
                                        &status,
                                        Snapshot {
                                            phase: Phase::Error,
                                            error: Some(error),
                                            ..Snapshot::default()
                                        },
                                    );
                                    let _ = reply.send(Err(error));
                                }
                            }
                        }
                        Ok(Command::Reserve(expected, transition, reply)) => {
                            let _fence=start_gate.read().unwrap_or_else(std::sync::PoisonError::into_inner);
                            let result = if transition==0 || shutdown.load(Ordering::Acquire) || cleanup_pending { Err(Error::Cancelled) }
                            else if let Some(s)=session.as_mut() {
                                if s.id!=expected || s.reservation.is_some() {Err(Error::Busy)} else {
                                    match s.live() {
                                        Err(error)=>Err(error),
                                        Ok(())=>{
                                            let lease=fifo::Lease::new(s.id,transition,s.pipe.clone(),s.pipe_identity,s.root_identity);
                                            // Read from the configuration CamillaDSP was started with.
                                            if let Some(format)=s.capture_format(){let _=lease.capture_format.set(format);}
                                            s.marker.protect(lease.protected.clone());
                                            s.reservation=Some(lease.clone());
                                            *reservation.lock().unwrap_or_else(std::sync::PoisonError::into_inner)=Some(lease.clone());
                                            Ok(lease)
                                        }
                                    }
                                }
                            } else {Err(Error::Cancelled)};
                            reply.record.complete_publishing(result.clone(),||{});
                            let _=reply.send(result);
                        }
                        Ok(Command::Commit(reply)) => {
                            if cleanup_pending {
                                let _ = reply.send(Err(Error::CleanupFailed));
                                continue;
                            }
                            let commit_started = Instant::now();
                            let mut result = session
                                .as_mut()
                                .ok_or(Error::ControlFailed)
                                .and_then(|s| s.health().map(|_| ()));
                            if shutdown.load(Ordering::Acquire)||reply.record.cancelled(){result=Err(Error::Cancelled);reply.record.acknowledge_cancel();}
                            committed = result.is_ok();
                            if committed {
                                committed=reply.record.complete_publishing(result,||set(
                                    &status,
                                    Snapshot {
                                        phase: Phase::Ready,
                                        protection: session
                                            .as_ref()
                                            .and_then(|s| safety::assess(&s.preset, 48000).ok()),
                                        applied: session.as_ref().map(|s| s.preset.clone()),
                                        verified: true,
                                        ..Snapshot::default()
                                    },
                                ));
                            }
                            diagnostics::event("dsp.commit", if result.is_ok() { "ok" } else { "error" }, Some(commit_started.elapsed().as_millis()), json!({"error": result.as_ref().err()}));
                            let _ = reply.send(result);
                        }
                        Ok(Command::Apply(preset, reply)) => {
                            if cleanup_pending {
                                let _ = reply.send(Err(Error::CleanupFailed));
                                continue;
                            }
                            let result = if let Some(s) = session.as_mut() {
                                let old = snapshot_of(&status);
                                set(
                                    &status,
                                    Snapshot {
                                        phase: Phase::Updating,
                                        ..old.clone()
                                    },
                                );
                                match s.controller.apply_preset(s.id, &preset, pcm()) {
                                    Ok(()) => {
                                        s.preset = preset.clone();
                                        s.reference=false;
                                        s.comparison=None;
                                        trial::dropped(Some(s), "another sound was applied");
                                        s.trial=None;
                                        s.sounding_since=Instant::now();
                                        s.level=level::Watch::new(Instant::now());
                                        set(
                                            &status,
                                            Snapshot {
                                                phase: if transport.load(Ordering::Acquire) != 0 {
                                                    Phase::Active
                                                } else {
                                                    Phase::Ready
                                                },
                                                protection: safety::assess(&preset, 48000).ok(),
                                                applied: Some(preset),
                                                error: None,
                                                verified: true,
                                                ..Snapshot::default()
                                            },
                                        );
                                        Ok(())
                                    }
                                    Err(_) => {
                                        if s.controller.health() == RuntimeHealth::Poisoned {
                                            set(
                                                &status,
                                                Snapshot {
                                                    phase: Phase::Error,
                                                    error: Some(Error::RollbackFailed),
                                                    verified: false,
                                                    ..old
                                                },
                                            );
                                            Err(Error::RollbackFailed)
                                        } else {
                                            set(
                                                &status,
                                                Snapshot {
                                                    error: Some(Error::ApplyFailed),
                                                    ..old
                                                },
                                            );
                                            Err(Error::ApplyFailed)
                                        }
                                    }
                                }
                            } else {
                                Err(Error::ControlFailed)
                            };
                            if result == Err(Error::RollbackFailed) {
                                let failed_generation = session.as_ref().map(|s| s.id);
                                stop_owned(&mut session);
                                cleanup_pending = session.is_some();
                                committed = false;
                                if let (Some(generation), Some(failure)) =
                                    (failed_generation, session_failure.as_ref())
                                {
                                    failure(generation, Error::RollbackFailed);
                                }
                                if session.is_none() {
                                    session_failure = None;
                                }
                            }
                            let _ = reply.send(if shutdown.load(Ordering::Acquire){Err(Error::Cancelled)}else{result});
                        }
                        Ok(Command::Compare(action,token,expected,watch,reply)) => {
                            if cleanup_pending {
                                let _ = reply.send(Err(Error::CleanupFailed));
                                continue;
                            }
                            let old=snapshot_of(&status);
                            if session.is_some(){set(&status,Snapshot{phase:Phase::Updating,verified:false,..old.clone()});}
                            let result=if let Some(s)=session.as_mut(){s.compare(&old,action,token,expected,watch)}else{Err(Error::ComparisonUnavailable)};
                            match result {
                                Ok(mut value)=>{value.phase=if transport.load(Ordering::Acquire)!=0{Phase::Active}else{Phase::Ready};set(&status,value);let _=reply.send(if shutdown.load(Ordering::Acquire){Err(Error::Cancelled)}else{Ok(snapshot_of(&status))});}
                                Err(error)=>{
                                    if !matches!(error,Error::ComparisonStale|Error::ComparisonInterrupted|Error::ComparisonUnavailable|Error::ApplyFailed|Error::Cancelled|Error::Busy) {
                                        let failed_generation = session.as_ref().map(|s| s.id);
                                        stop_owned(&mut session);committed=false;
                                        cleanup_pending = session.is_some();
                                        set(&status,Snapshot{phase:Phase::Error,error:Some(error),..Snapshot::default()});
                                        if let (Some(generation), Some(failure)) =
                                            (failed_generation, session_failure.as_ref())
                                        {
                                            failure(generation, error);
                                        }
                                        if session.is_none() { session_failure = None; }
                                    }else{
                                        let mut previous=old;
                                        if error==Error::Cancelled {previous.verified=false;previous.phase=Phase::Stopping;}
                                        previous.comparison=session.as_ref().and_then(|s|s.comparison_view());
                                        set(&status,previous);
                                    }
                                    let _=reply.send(Err(error));
                                }
                            }
                        }
                        Ok(Command::Trial(action, reply)) => {
                            if cleanup_pending { let _ = reply.send(Err(Error::CleanupFailed)); continue; }
                            let old = snapshot_of(&status);
                            let playing = transport.load(Ordering::Acquire) != 0;
                            if session.is_some() && !matches!(action, trial::Action::Listen) { set(&status, Snapshot { phase: Phase::Updating, ..old.clone() }); }
                            let result = session.as_mut().ok_or(Error::TrialEnded).and_then(|s| s.trial(&old, action, playing));
                            let answer = match result {
                                Ok((mut value, answer)) => {
                                    value.phase = if playing { Phase::Active } else { Phase::Ready };
                                    set(&status, value);
                                    if shutdown.load(Ordering::Acquire) { Err(Error::Cancelled) } else { Ok(answer) }
                                }
                                Err(error) if trial::harmless(error) => {
                                    set(&status, Snapshot { trial: session.as_ref().and_then(|s| s.trial_view()), ..old });
                                    Err(error)
                                }
                                Err(error) => {
                                    fail_health_check(&mut session, &mut committed, &status, error, session_failure.as_ref());
                                    cleanup_pending = session.is_some();
                                    if session.is_none() { session_failure = None; }
                                    Err(error)
                                }
                            };
                            let _ = reply.send(answer);
                        }
                        Ok(Command::Stop(reply)) => {
                            let stop_started = Instant::now();
                            trial::dropped(session.as_ref(), "the Shared EQ was stopped (Direct, output change or app closing)");
                            committed = false;
                            set(
                                &status,
                                Snapshot {
                                    phase: Phase::Stopping,
                                    ..snapshot_of(&status)
                                },
                            );
                            let outcome = cleanup_actor_resources(&mut session, &mut setup_residual);
                            *last_cleanup.lock().unwrap_or_else(std::sync::PoisonError::into_inner)=Some(outcome);
                            cleanup_pending = !outcome.complete();
                            if outcome.complete() { session_failure = None; }
                            publish_cleanup(&status, &outcome);
                            diagnostics::event("dsp.stop", if outcome.complete() { "ok" } else { "error" }, Some(stop_started.elapsed().as_millis()), json!({"process_stopped": outcome.process_stopped, "artifacts_removed": outcome.artifacts_removed, "cleanup_error": outcome.error}));
                            let _ = reply.send(outcome.result());
                        }
                        #[cfg(test)]
                        Ok(Command::OwnTestSession(value, reply)) => {session=Some(*value);let _=reply.send(Ok(()));},
                        #[cfg(test)]
                        Ok(Command::OwnTestSetup(files, reply)) => {
                            if session.is_some() || setup_residual.is_some() {
                                let _ = reply.send(Err(Error::Busy));
                            } else {
                                setup_residual = Some(files);
                                let _ = reply.send(Ok(()));
                            }
                        }
                        Ok(Command::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                    }
                    if committed && generation.load(Ordering::Acquire) != 0 {
                        if let Some(s) = session.as_mut() {
                            let result = if Instant::now() >= next_health {
                                next_health = Instant::now() + Duration::from_secs(2);
                                s.health()
                            } else {
                                s.live()
                                    .map(|_| snapshot_of(&status).phase == Phase::Active)
                            };
                            match result {
                                Ok(active) => {
                                    let phase = if active && transport.load(Ordering::Acquire) != 0 {
                                        Phase::Active
                                    } else {
                                        Phase::Ready
                                    };
                                    publish_health(&status, phase, s.comparison_view());
                                    // The A/B holds its level, so both sides stay comparable.
                                    if phase != Phase::Active { s.sounding_since = Instant::now(); }
                                    if let Some(finish) = s.trial.as_ref().filter(|t| t.abandoned(Instant::now())).map(|t| t.finish()) {
                                        trial::dropped(Some(s), "no answer for 15 minutes");
                                        let old = snapshot_of(&status);
                                        match s.trial(&old, finish, false) {
                                            Ok((value, _)) => set(&status, value),
                                            Err(error) if trial::harmless(error) => {}
                                            Err(error) => {
                                                fail_health_check(&mut session, &mut committed, &status, error, session_failure.as_ref());
                                                cleanup_pending = session.is_some();
                                                if session.is_none() { session_failure = None; }
                                                continue;
                                            }
                                        }
                                    }
                                    if phase == Phase::Active && s.comparison.is_none() && s.trial.is_none() {
                                        if let Some(level) = s.level.tick(&s.controller, &s.preset, Instant::now()) {
                                            s.sounding_since = Instant::now();
                                            publish_level(&status, level);
                                            diagnostics::event("dsp.headphone_level", "lowered", None, json!({"level_db": level}));
                                            if let Some(callback) = level_callback.get() { callback(s.preset.clone(), level); }
                                        }
                                    }
                                }
                                Err(error) => {
                                    fail_health_check(
                                        &mut session,
                                        &mut committed,
                                        &status,
                                        error,
                                        session_failure.as_ref(),
                                    );
                                    cleanup_pending = session.is_some();
                                    if session.is_none() {
                                        session_failure = None;
                                    }
                                }
                            }
                        }
                    }
                }
                let outcome = cleanup_actor_resources(&mut session, &mut setup_residual);
                *last_cleanup.lock().unwrap_or_else(std::sync::PoisonError::into_inner)=Some(outcome);
                publish_cleanup(&status, &outcome);
                let remaining = session.map(|s| PreparationResidual::Session(Box::new(s)))
                    .or_else(|| setup_residual.map(PreparationResidual::Setup));
                *residual.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = remaining;
            })
            .map_err(|_| {
                self.worker_running.store(false, Ordering::Release);
                Error::RuntimeStartFailed
            })?;
        *actor = Some(Actor {
            sender: tx.clone(),
            worker,
        });
        Ok(tx)
    }
    #[cfg(test)]
    fn request<T: Clone + Send + Sync + 'static>(
        &self, kind: request::Kind, build: impl FnOnce(Reply<T>) -> Command,
    ) -> Result<T, Error> {
        let session = (kind != request::Kind::Prepare).then(|| self.generation.load(Ordering::Acquire)).filter(|v| *v != 0);
        self.request_context(kind, session, None, build)
    }
    #[cfg(test)]
    fn request_context<T: Clone + Send + Sync + 'static>(
        &self, kind: request::Kind, session: Option<u64>, transition: Option<u64>, build: impl FnOnce(Reply<T>) -> Command,
    ) -> Result<T, Error> {
        self.request_record(request::Record::new(kind, session, transition), build)
    }
    fn request_record<T: Clone + Send + Sync + 'static>(
        &self, record: Arc<request::Record<T>>, build: impl FnOnce(Reply<T>) -> Command,
    ) -> Result<T, Error> {
        let (notify, rx) = mpsc::channel();
        let reply = Reply { record: record.clone(), notify, completed: self.completed_request.clone() };
        let sender = if self.shutdown.load(Ordering::Acquire) && record.identity.kind==request::Kind::Stop {
            self.actor.lock().map_err(|_|Error::ControlFailed)?.as_ref().map(|a|a.sender.clone()).ok_or(Error::Cancelled)
        } else {self.sender()};
        let tx = match sender {
            Ok(tx) => tx,
            Err(error) => {
                record.finish(Err(error), true);
                *self.completed_request.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(record);
                return Err(error);
            }
        };
        if tx.try_send(build(reply)).is_err() {
            record.finish(Err(Error::Busy), true);
            *self.completed_request.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(record);
            return Err(Error::Busy);
        }
        self.await_record(&record, rx, Duration::from_secs(12))
    }
    fn await_record<T:Clone+Send+Sync+'static>(&self,record:&Arc<request::Record<T>>,rx:mpsc::Receiver<()>,deadline:Duration)->Result<T,Error>{
        match rx.recv_timeout(deadline){
            Ok(()) if !record.cancelled()=>record.result().unwrap_or(Err(Error::ControlFailed)),
            Ok(())=>Err(Error::Cancelled),
            Err(mpsc::RecvTimeoutError::Timeout)=>record.expire().unwrap_or(Err(Error::ControlFailed)),
            Err(mpsc::RecvTimeoutError::Disconnected)=>{record.disconnected();Err(Error::ControlFailed)}
        }
    }

    #[cfg(test)]
    pub fn prepare(
        &self,
        preset: EqPreset,
        failure: FailureCallback,
    ) -> Result<Prepared, Error> {
        validate_preset(&preset).map_err(|_| Error::ApplyFailed)?;
        self.request(request::Kind::Prepare, |r| Command::Prepare(preset, failure, r))
    }
    #[cfg(test)]
    pub fn reserve(&self, prepared:&Prepared, transition:u64)->Result<fifo::Reservation,Error>{
        let lease=self.request_context(request::Kind::Reserve,Some(prepared.generation),Some(transition),|r|Command::Reserve(prepared.generation,transition,r))?;
        Ok(fifo::Reservation(lease))
    }
    #[cfg(test)]
    pub fn commit(&self) -> Result<(), Error> {
        self.request(request::Kind::Commit, Command::Commit)
    }
    #[cfg(test)]
    pub fn apply(&self, preset: EqPreset) -> Result<(), Error> {
        validate_preset(&preset).map_err(|_| Error::ApplyFailed)?;
        self.request(request::Kind::Apply, |r| Command::Apply(preset, r))
    }
    #[cfg(test)]
    pub fn trial(&self, action: trial::Action) -> Result<trial::Reply, Error> { self.request(request::Kind::Apply, |r| Command::Trial(action, r)) }
    #[cfg(test)]
    pub fn compare(&self,action:comparison::Action,token:Option<String>,expected:Option<EqPreset>,watch:Option<crate::audio::EqTransitionWatch>)->Result<Snapshot,Error>{
        if self.shutdown.load(Ordering::Acquire){return Err(Error::Cancelled)}
        // Cleanup must not create an actor with an empty failure callback before
        // the first real Prepare installs its lifecycle callback.
        if self.actor.lock().map_err(|_|Error::ControlFailed)?.is_none(){return Err(Error::ComparisonUnavailable)}
        self.request(request::Kind::Compare, |r|Command::Compare(action,token,expected,watch,r))
    }
    pub fn stop(&self) -> Result<(), Error> {
        let expected_session = self.generation.load(Ordering::Acquire);
        let record = request::Record::new(request::Kind::Stop, (expected_session != 0).then_some(expected_session), None);
        record.running();
        let mut delegated = false;
        let result = self.stop_record(record.clone(), &mut delegated);
        if !delegated {
            record.finish(result, false);
            *self.completed_request.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(record);
        }
        result
    }
    fn stop_record(&self, record: Arc<request::Record<()>>, delegated: &mut bool) -> Result<(), Error> {
        self.generation.store(0, Ordering::Release);
        let worker_finished = self.actor.lock().map_err(|_| Error::ControlFailed)?
            .as_ref().is_none_or(|actor| actor.worker.is_finished());
        if worker_finished {
            if self.worker_running.load(Ordering::Acquire) { return Err(Error::CleanupFailed); }
            let mut residual = self.residual.lock().map_err(|_| Error::CleanupFailed)?;
            if let Some(owner) = residual.as_mut() {
                let outcome = match owner {
                    PreparationResidual::Session(session) => session.cleanup(),
                    PreparationResidual::Setup(setup) => CleanupOutcome::without_process(setup.cleanup()),
                };
                *self.last_cleanup.lock().unwrap_or_else(std::sync::PoisonError::into_inner)=Some(outcome);
                if outcome.complete() { residual.take(); }
                publish_cleanup(&self.snapshot, &outcome);
                return outcome.result();
            }
        }
        if self
            .actor
            .lock()
            .map_err(|_| Error::ControlFailed)?
            .is_none()
        {
            *self.last_cleanup.lock().unwrap_or_else(std::sync::PoisonError::into_inner)=Some(CleanupOutcome::without_process(true));
            return Ok(());
        }
        *delegated = true;
        self.request_record(record, Command::Stop)
    }
    pub(crate) fn cleanup_observation(&self)->Option<CleanupOutcome>{self.last_cleanup.lock().ok().and_then(|v|*v)}
    pub fn begin_shutdown(&self) {
        self.shutdown.store(true, Ordering::Release);
        self.generation.store(0, Ordering::Release);
        let _spawn_fence = self
            .start_gate
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(lease)=self.reservation.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref(){
            lease.authorize_cleanup(); // Revoke only an unconsumed grant; never releases a consumed one.
        }
    }
    pub fn join(&self) {
        let actor = self.actor.lock().ok().and_then(|mut a| a.take());
        if let Some(a) = actor {
            let _=a.sender.send(Command::Shutdown);
            let _ = a.worker.join();
        }
    }
}
impl Drop for State {
    fn drop(&mut self) {
        self.begin_shutdown();
        self.join();
    }
}
// Keep the owned handle if termination cannot be confirmed. A later Stop can retry.
fn stop_owned(session: &mut Option<Session>) {
    if session.as_mut().is_some_and(|s| s.cleanup().complete()) {
        session.take();
    }
}

fn fail_health_check(
    session: &mut Option<Session>,
    committed: &mut bool,
    status: &Mutex<Snapshot>,
    error: Error,
    failure: Option<&FailureCallback>,
) {
    diagnostics::event("dsp.health", "error", Some(0), json!({"error": error}));
    diagnostics::dsp_failed(error);
    trial::dropped(session.as_ref(), &format!("the Shared EQ failed: {error}"));
    let failed_generation = session.as_ref().map(|s| s.id);
    stop_owned(session);
    *committed = false;
    set(
        status,
        Snapshot {
            phase: Phase::Error,
            error: Some(error),
            ..Snapshot::default()
        },
    );
    if let (Some(generation), Some(failure)) = (failed_generation, failure) {
        failure(generation, error);
    }
}

fn set(status: &Mutex<Snapshot>, mut value: Snapshot) {
    if let Ok(mut s) = status.lock() {
        value.revision = s.revision.saturating_add(1);
        *s = value;
    }
}
fn publish_health(status: &Mutex<Snapshot>, phase: Phase, comparison: Option<comparison::Comparison>) {
    if let Ok(mut current) = status.lock() {
        // A health tick with the same evidence must not invalidate a revision
        // observed by a client between rendering the button and clicking it.
        if current.phase != Phase::Updating
            && (current.phase != phase || !current.verified || current.comparison != comparison)
        {
            current.phase = phase;
            current.verified = true;
            current.comparison = comparison;
            current.revision = current.revision.saturating_add(1);
        }
    }
}

fn publish_level(status: &Mutex<Snapshot>, level: f64) {
    if let Ok(mut current) = status.lock() {
        if let Some(protection) = current.protection.as_mut() {
            protection.attenuation_db += protection.effective_preamp_db - level;
            protection.effective_preamp_db = level;
            current.revision = current.revision.saturating_add(1);
        }
    }
}

fn snapshot_of(status: &Mutex<Snapshot>) -> Snapshot {
    status.lock().map(|s| s.clone()).unwrap_or_default()
}
/// What the engine writes into the equalizer's pipe and what CamillaDSP reads from
/// it. Floating point, so that a converter's peaks above full scale reach the
/// equalizer. The two only ever change together: a crossed pair is loud noise.
pub(crate) const ENGINE_FORMAT: &str = "48000:f:2";
pub(crate) const CAPTURE_FORMAT: &str = "F32_LE";

/// The only pair the route starts with.
pub(crate) fn formats_match(engine: &str, capture: &str) -> bool {
    (engine, capture) == (ENGINE_FORMAT, CAPTURE_FORMAT)
}

/// The configuration CamillaDSP is started with.
fn runtime_config(title: &str, pipe: &std::path::Path, stream_name: &str, token: &str,
    filters: &peq::CamillaPeqConfig) -> serde_json::Value {
    json!({"title":title,"devices":{"samplerate":48000,"chunksize":1024,"target_level":4096,"volume_ramp_time":runtime::VOLUME_RAMP_MS,"capture":{"type":"RawFile","channels":2,"filename":pipe,"format":CAPTURE_FORMAT},"playback":{"type":"PipeWire","channels":2,"node_name":stream_name,"node_description":"Sonante Equalizer · Shared","node_group_name":format!("sonante_eq_{token}"),"autoconnect_to":null},"enable_rate_adjust":false},"filters":filters.filters,"pipeline":filters.pipeline})
}

/// The same configuration for tools/audio-check, with a file in the place of PipeWire.
#[cfg(test)]
pub(crate) fn audio_check_config(preset_id: &str, pipe: &std::path::Path, output: &str) -> serde_json::Value {
    let preset = crate::equalizer::EqualizerConfig::default()
        .preset(&crate::equalizer::PresetRef::BuiltIn { id: preset_id.into() })
        .expect("built-in preset");
    let filters = peq::convert_preset(&preset, pcm()).expect("preset conversion");
    let mut config = runtime_config("audio-check", pipe, "audio-check", "audio-check", &filters);
    config["devices"]["playback"] = serde_json::json!(
        {"type":"File","channels":2,"filename":output,"format":CAPTURE_FORMAT});
    config
}

fn pcm() -> peq::PcmFormat {
    peq::PcmFormat {
        sample_rate_hz: 48000,
        channels: 2,
    }
}

pub(crate) fn binary_path() -> Result<PathBuf, Error> {
    #[cfg(feature = "homologation-package")]
    {
        return crate::installed_runtimes::resolve_homologation(crate::installed_runtimes::Kind::Camilla)
            .map_err(|e| if e == "SONANTE_RUNTIME_MISSING" { Error::RuntimeMissing } else { Error::RuntimeUntrusted });
    }
    #[cfg(not(feature = "homologation-package"))]
    {
        if !cfg!(debug_assertions) {
            return crate::installed_runtimes::release(crate::installed_runtimes::Kind::Camilla,"SONANTE_EQ_CAMILLA_PATH")
                .map_err(|e| if e == "SONANTE_RUNTIME_MISSING" { Error::RuntimeMissing } else { Error::RuntimeUntrusted });
        }
        #[cfg(all(debug_assertions, target_os = "linux"))]
        if let Some(runtime_root) = std::env::var_os(crate::installed_runtimes::QUALIFIED_DEV_RUNTIME_ROOT_ENV) {
            return crate::installed_runtimes::resolve_development_root(
                crate::installed_runtimes::Kind::Camilla,
                runtime_root.as_os_str(),
            ).map_err(|error| if error == "SONANTE_RUNTIME_MISSING" { Error::RuntimeMissing } else { Error::RuntimeUntrusted });
        }
        let path = std::env::var_os("SONANTE_EQ_CAMILLA_PATH")
            .map(PathBuf::from)
            .ok_or(Error::RuntimeMissing)?;
        let m = fs::symlink_metadata(&path).map_err(|_| Error::RuntimeMissing)?;
        if !path.is_absolute()
            || !m.is_file()
            || m.file_type().is_symlink()
            || m.uid() != unsafe { libc::getuid() }
            || m.mode() & 0o111 == 0
            || m.len() > 128 * 1024 * 1024
        {
            return Err(Error::RuntimeUntrusted);
        }
        let mut file = File::open(&path).map_err(|_| Error::RuntimeUntrusted)?;
        let mut hash = Sha256::new();
        let mut buf = [0u8; 65536];
        loop {
            let n = file.read(&mut buf).map_err(|_| Error::RuntimeUntrusted)?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
        }
        if format!("{:x}", hash.finalize()) != binary::CAMILLA_SHA256 {
            return Err(Error::RuntimeUntrusted);
        }
        Ok(path)
    }
}

#[cfg(all(test, debug_assertions, target_os = "linux", not(feature = "homologation-package")))]
mod qualified_runtime_tests {
    use super::*;

    #[test]
    #[ignore = "run with SONANTE_064_QUALIFIED_MPD_RUNTIME_ROOT set to the qualified bundle"]
    fn qualified_development_root_selects_manifest_admitted_camilla_and_resources() {
        let root = std::env::var_os(crate::installed_runtimes::QUALIFIED_DEV_RUNTIME_ROOT_ENV)
            .expect("the qualified DEV runtime root is explicit");
        let root = PathBuf::from(root);
        assert_eq!(binary_path().unwrap(), root.join("camilladsp"));

        let mut command = std::process::Command::new("true");
        crate::installed_runtimes::configure_camilla(&mut command, &root);
        let env = command.get_envs().filter_map(|(key, value)| {
            Some((key.to_string_lossy().into_owned(), value?.to_string_lossy().into_owned()))
        }).collect::<std::collections::HashMap<_, _>>();
        assert_eq!(env.get("LD_LIBRARY_PATH").map(String::as_str), Some(root.join("lib/camilla").to_str().unwrap()));
        assert_eq!(env.get("PIPEWIRE_MODULE_DIR").map(String::as_str), Some(root.join("lib/pipewire-0.3").to_str().unwrap()));
        assert_eq!(env.get("SPA_PLUGIN_DIR").map(String::as_str), Some(root.join("lib/spa-0.2").to_str().unwrap()));
        assert_eq!(env.get("PIPEWIRE_CONFIG_DIR").map(String::as_str), Some(root.join("share/pipewire").to_str().unwrap()));
    }
}

struct Session {
    reference: bool,
    comparison: Option<comparison::Active>,
    id: u64,
    current: Arc<AtomicU64>,
    child: Option<Child>,
    stderr_summary: Arc<Mutex<CamillaStderrSummary>>,
    stderr_reader: Option<JoinHandle<()>>,
    controller: CamillaRuntimeController,
    root: PathBuf,
    marker: continuity::Marker,
    pipe: PathBuf,
    anchor: Option<File>,
    root_identity: (u64, u64),
    pipe_identity: (u64, u64),
    reservation: Option<Arc<fifo::Lease>>,
    config_identity: Option<(u64, u64)>,
    artifacts_cleaned: bool,
    stream: Node,
    sink: Node,
    env: Environment,
    preset: EqPreset,
    level: level::Watch,
    trial: Option<trial::Active>,
    sounding_since: Instant,
}
#[derive(Clone, Default)]
struct CamillaStderrSummary {
    bytes: u64,
    error_marker: bool,
    pipewire_marker: bool,
    fifo_marker: bool,
    config_marker: bool,
    permission_marker: bool,
}
impl CamillaStderrSummary {
    fn observe(&mut self, bytes: &[u8]) {
        let text = String::from_utf8_lossy(bytes).to_ascii_lowercase();
        self.bytes = self.bytes.saturating_add(bytes.len() as u64);
        self.error_marker |= text.contains("error") || text.contains("failed");
        self.pipewire_marker |= text.contains("pipewire");
        self.fifo_marker |= text.contains("fifo") || text.contains("rawfile");
        self.config_marker |= text.contains("config") || text.contains("unknown option");
        self.permission_marker |= text.contains("permission denied") || text.contains("operation not permitted");
    }
    fn json(&self) -> serde_json::Value {
        json!({
            "bytes": self.bytes,
            "error_marker": self.error_marker,
            "pipewire_marker": self.pipewire_marker,
            "fifo_marker": self.fifo_marker,
            "config_marker": self.config_marker,
            "permission_marker": self.permission_marker,
        })
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CleanupOutcome {
    pub(crate) process_stopped: bool,
    pub(crate) artifacts_removed: bool,
    pub(crate) error: Option<Error>,
}
impl CleanupOutcome {
    fn without_process(artifacts_removed: bool) -> Self {
        Self { process_stopped: true, artifacts_removed, error: (!artifacts_removed).then_some(Error::CleanupFailed) }
    }
    fn complete(self) -> bool { self.process_stopped && self.artifacts_removed && self.error.is_none() }
    fn result(self) -> Result<(), Error> {
        if self.complete() { Ok(()) } else { Err(Error::CleanupFailed) }
    }
}
struct PreparationFailure {
    error: Error,
    cleanup: CleanupOutcome,
    residual: Option<PreparationResidual>,
}
impl std::fmt::Debug for PreparationFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparationFailure").field("error", &self.error)
            .field("cleanup", &self.cleanup).field("residual", &self.residual.is_some()).finish()
    }
}
enum PreparationResidual {
    Setup(SetupFiles),
    Session(Box<Session>),
}
struct SetupFiles {
    root: PathBuf,
    root_id: Option<(u64, u64)>,
    pipe: Option<(u64, u64)>,
    config: Option<(u64, u64)>,
    marker: Option<continuity::Marker>,
    armed: bool,
}
fn remove_identified(path: &std::path::Path, identity: (u64, u64)) -> bool {
    match fs::symlink_metadata(path) {
        Ok(m) if !m.file_type().is_symlink() && (m.dev(), m.ino()) == identity => fs::remove_file(path).is_ok(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => true,
        _ => false,
    }
}
impl SetupFiles {
    fn cleanup(&mut self) -> bool {
        if !self.armed { return true; }
        let metadata = match fs::symlink_metadata(&self.root) {
            Ok(m) => m,
            Err(_) => return false,
        };
        if !metadata.is_dir() || metadata.file_type().is_symlink()
            || Some((metadata.dev(), metadata.ino())) != self.root_id { return false; }
        let mut complete = true;
        for (name, identity) in [("pcm.f32le", &mut self.pipe), ("camilla.json", &mut self.config)] {
            if let Some(id) = *identity {
                if remove_identified(&self.root.join(name), id) { *identity = None; }
                else { complete = false; }
            }
        }
        if let Some(marker) = self.marker.as_mut() {
            if marker.remove().is_ok() { self.marker.take(); } else { complete = false; }
        }
        if complete && fs::remove_dir(&self.root).is_ok() { self.armed = false; true } else { false }
    }
}
impl Drop for SetupFiles {
    fn drop(&mut self) { let _ = self.cleanup(); }
}
fn cleanup_actor_resources(session: &mut Option<Session>, setup: &mut Option<SetupFiles>) -> CleanupOutcome {
    let outcome = if let Some(s) = session.as_mut() {
        s.cleanup()
    } else {
        CleanupOutcome::without_process(setup.as_mut().is_none_or(SetupFiles::cleanup))
    };
    if outcome.complete() { session.take(); setup.take(); }
    outcome
}
fn publish_cleanup(status: &Mutex<Snapshot>, outcome: &CleanupOutcome) {
    set(status, Snapshot {
        phase: if outcome.complete() { Phase::Off } else { Phase::Error },
        error: outcome.result().err(),
        ..Snapshot::default()
    });
}
fn finish_preparation(
    result: Result<(), Error>, session: Option<Session>, setup: Option<SetupFiles>,
) -> Result<Session, PreparationFailure> {
    finish_preparation_with(result, session, setup, cleanup_actor_resources)
}
fn finish_preparation_with(
    result: Result<(), Error>, mut session: Option<Session>, mut setup: Option<SetupFiles>,
    cleanup: impl FnOnce(&mut Option<Session>, &mut Option<SetupFiles>) -> CleanupOutcome,
) -> Result<Session, PreparationFailure> {
    match result {
        Ok(()) => Ok(session.take().expect("prepared session owns its resources")),
        Err(error) => {
            let cleanup = cleanup(&mut session, &mut setup);
            let residual = session.map(|s| PreparationResidual::Session(Box::new(s)))
                .or_else(|| setup.map(PreparationResidual::Setup));
            Err(PreparationFailure { error, cleanup, residual })
        }
    }
}
static NEXT: AtomicU64 = AtomicU64::new(1);
impl Session {
    #[cfg(test)]
    fn start(
        preset: EqPreset,
        generation: Arc<AtomicU64>,
        shutdown: Arc<AtomicBool>,
        gate: Arc<RwLock<()>>,
        env: Environment,
    ) -> Result<Self, PreparationFailure> {
        Self::start_identified(NEXT.fetch_add(1,Ordering::Relaxed),||false,preset,generation,shutdown,gate,env)
    }
    fn start_identified(id:u64,cancelled:impl Fn()->bool,preset:EqPreset,generation:Arc<AtomicU64>,shutdown:Arc<AtomicBool>,gate:Arc<RwLock<()>>,env:Environment)->Result<Self,PreparationFailure>{
        let mut setup_owner = None;
        let mut session_owner = None;
        let result = (|| -> Result<(), Error> {
        if shutdown.load(Ordering::Acquire)||cancelled() {return Err(Error::Cancelled);}
        generation.store(id,Ordering::Release);
        let start_started = Instant::now();
        diagnostics::event("dsp.session_start", "started", Some(0), json!({}));
        diagnostics::event(
            "pipewire.environment",
            "info",
            Some(start_started.elapsed().as_millis()),
            json!({
                "xdg_runtime_dir_present": std::env::var_os("XDG_RUNTIME_DIR").is_some(),
                "pipewire_remote_present": std::env::var_os("PIPEWIRE_REMOTE").is_some(),
                "pipewire_remote_override_count": env.vars.iter().filter(|(key, _)| key == "PIPEWIRE_REMOTE" || key == "PIPEWIRE_REMOTE_NAME").count(),
                "camilla_autoconnect_forced_off": true,
            }),
        );
        let runtime_started = Instant::now();
        let binary = match binary_path() {
            Ok(binary) => binary,
            Err(error) => {
                diagnostics::event("camilla.runtime_validation", "error", Some(runtime_started.elapsed().as_millis()), json!({"code": error}));
                return Err(error);
            }
        };
        diagnostics::event("camilla.runtime_validation", "ok", Some(runtime_started.elapsed().as_millis()), json!({"sha256_pinned": true, "private_runtime": true}));
        if cancelled(){return Err(Error::Cancelled);}
        let graph_started = Instant::now();
        let initial_graph = env.graph()?;
        let sink = initial_graph.default_sink()?;
        diagnostics::event("pipewire.default_sink_selected", "ok", Some(graph_started.elapsed().as_millis()), json!({"node_id": sink.id, "serial": sink.serial, "class": sink.class}));
        if cancelled(){return Err(Error::Cancelled);}
        let mut random = [0u8; 16];
        File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(&mut random))
            .map_err(|_| Error::RuntimeStartFailed)?;
        let token = random
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        let parent = crate::supervisor::MpdSupervisor::runtime_dir();
        let root = parent.join(format!("shared-eq-{token}"));
        fs::create_dir_all(&parent).map_err(|_| Error::RuntimeStartFailed)?;
        fs::create_dir(&root).map_err(|_| Error::RuntimeStartFailed)?;
        setup_owner = Some(SetupFiles {
            root: root.clone(), root_id: None, pipe: None, config: None, marker: None, armed: true,
        });
        let setup = setup_owner.as_mut().unwrap();
        let meta = fs::symlink_metadata(&root).map_err(|_| Error::RuntimeStartFailed)?;
        let root_identity = (meta.dev(), meta.ino());
        setup.root_id = Some(root_identity);
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700))
            .map_err(|_| Error::RuntimeStartFailed)?;
        setup.marker = Some(continuity::Marker::create(&root)?);
        let pipe = root.join("pcm.f32le");
        let fifo_started = Instant::now();
        diagnostics::event("fifo.camilla_prepare", "started", Some(0), json!({}));
        let c = std::ffi::CString::new(pipe.as_os_str().as_bytes())
            .map_err(|_| {
                diagnostics::event("fifo.camilla_prepare", "error", Some(fifo_started.elapsed().as_millis()), json!({"code": "fifo_path_invalid"}));
                Error::RuntimeStartFailed
            })?;
        if unsafe { libc::mkfifo(c.as_ptr(), 0o600) } != 0 {
            diagnostics::event("fifo.camilla_prepare", "error", Some(fifo_started.elapsed().as_millis()), json!({"code": "fifo_create_failed"}));
            return Err(Error::RuntimeStartFailed);
        }
        let created_pipe = fs::symlink_metadata(&pipe).map_err(|_| {
            diagnostics::event("fifo.camilla_prepare", "error", Some(fifo_started.elapsed().as_millis()), json!({"code": "fifo_metadata_unavailable"}));
            Error::RuntimeStartFailed
        })?;
        setup.pipe = Some((created_pipe.dev(), created_pipe.ino()));
        let anchor = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
            .open(&pipe)
            .map_err(|_| {
                diagnostics::event("fifo.camilla_prepare", "error", Some(fifo_started.elapsed().as_millis()), json!({"code": "fifo_anchor_open_failed"}));
                Error::RuntimeStartFailed
            })?;
        unsafe { libc::fcntl(anchor.as_raw_fd(), libc::F_SETPIPE_SZ, 65536) }; // best effort, this private pipe only
        let m = anchor.metadata().map_err(|_| {
            diagnostics::event("fifo.camilla_prepare", "error", Some(fifo_started.elapsed().as_millis()), json!({"code": "fifo_anchor_metadata_unavailable"}));
            Error::RuntimeStartFailed
        })?;
        if !m.file_type().is_fifo() {
            diagnostics::event("fifo.camilla_prepare", "error", Some(fifo_started.elapsed().as_millis()), json!({"code": "fifo_type_mismatch"}));
            return Err(Error::RuntimeStartFailed);
        }
        let pipe_identity = (m.dev(), m.ino());
        diagnostics::event("fifo.camilla_prepare", "ok", Some(fifo_started.elapsed().as_millis()), json!({"fifo_type_verified": true, "mode_verified": m.mode() & 0o777 == 0o600, "owner_verified": m.uid() == unsafe { libc::getuid() }}));
        let stream_name = format!("sonante_eq_{token}");
        let endpoint =
            RuntimeEndpoint::reserve(id, pipe.to_string_lossy().into_owned(), stream_name.clone())
                .map_err(|_| Error::RuntimeStartFailed)?;
        let filters = peq::convert_preset(&preset, pcm()).map_err(|_| Error::ApplyFailed)?;
        let config = runtime_config(&endpoint.title, &pipe, &stream_name, &token, &filters);
        let config_path = root.join("camilla.json");
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&config_path)
            .map_err(|_| Error::RuntimeStartFailed)?;
        let config_meta = file.metadata().map_err(|_| Error::RuntimeStartFailed)?;
        setup.config = Some((config_meta.dev(), config_meta.ino()));
        file.write_all(config.to_string().as_bytes())
            .and_then(|_| file.sync_all())
            .map_err(|_| Error::RuntimeStartFailed)?;
        diagnostics::event("camilla.private_config_ready", "ok", Some(start_started.elapsed().as_millis()), json!({"sample_rate": 48000, "channels": 2, "capture": "private_fifo", "playback": "pipewire", "autoconnect": false}));
        let spawn_fence = gate.read().map_err(|_| Error::Cancelled)?;
        if shutdown.load(Ordering::Acquire) || cancelled() || generation.load(Ordering::Acquire) != id {
            return Err(Error::Cancelled);
        }
        let mut command = env.command(binary.to_str().ok_or(Error::RuntimeUntrusted)?);
        crate::installed_runtimes::configure_camilla(
            &mut command,
            binary.parent().ok_or(Error::RuntimeUntrusted)?,
        );
        command
            .args(["--address", "127.0.0.1", "--port"])
            .arg(endpoint.port.to_string())
            .arg(&config_path)
            .env("PIPEWIRE_AUTOCONNECT", "0")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(if diagnostics::is_enabled() { Stdio::piped() } else { Stdio::null() });
        #[cfg(test)]
        if let Some(test_root) = std::env::var_os("SONANTE_EQ_TEST_ROOT").map(PathBuf::from) {
            if test_root.parent() == Some(std::path::Path::new("/tmp"))
                && test_root
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with("seq-"))
            {
                let _ = fs::copy(&config_path, test_root.join(format!("camilla-{id}.json")));
                if let Ok(log) = File::create(test_root.join(format!("camilla-{id}.log"))) {
                    command.stderr(Stdio::from(log));
                }
            }
        }
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::process::CommandExt;
            let parent = std::process::id();
            unsafe {
                command.pre_exec(move || {
                    if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                    if libc::getppid() != parent as libc::pid_t {
                        libc::_exit(125);
                    }
                    Ok(())
                });
            }
        }
        let mut child = command.spawn().map_err(|_| {
            diagnostics::event("camilla.spawn", "error", Some(start_started.elapsed().as_millis()), json!({"code": "spawn_failed"}));
            Error::RuntimeStartFailed
        })?;
        let stderr_summary = Arc::new(Mutex::new(CamillaStderrSummary::default()));
        let stderr_reader = child.stderr.take().map(|mut stderr| {
            let summary = stderr_summary.clone();
            thread::Builder::new().name("sonante-eq-stderr".into()).spawn(move || {
                let mut buffer = [0u8; 2048];
                loop {
                    let Ok(read) = stderr.read(&mut buffer) else { break };
                    if read == 0 { break; }
                    if let Ok(mut state) = summary.lock() {
                        state.observe(&buffer[..read]);
                    }
                }
            }).ok()
        }).flatten();
        diagnostics::event("camilla.spawn", "ok", Some(start_started.elapsed().as_millis()), json!({"pid": child.id(), "control_bind": "loopback_reserved_port", "pipewire_autoconnect": false, "runtime_integrity_verified": true}));
        drop(spawn_fence);
        let controller = CamillaRuntimeController::new(
            endpoint,
            generation.clone(),
            Arc::new(RuntimeShared::default()),
            LocalWebSocketTransport,
        );
        // Transfer resources to the retained session before any readiness checks.
        let dummy = Node {
            id: 0,
            serial: 0,
            name: stream_name.clone(),
            class: "Stream/Output/Audio".into(),
            pid: Some(child.id()),
            audio_channels: Some(2),
            audio_positions: vec!["FL".into(), "FR".into()],
            usb_playback: None,
            usb_stereo_verified: false,
            usb_stereo_failure: None,
            usb_proof_observation: None,
        };
        let s = Self {
            reference:false,comparison:None,
            id,
            current: generation,
            child: Some(child),
            stderr_summary,
            stderr_reader,
            controller,
            root,
            marker: setup.marker.take().unwrap(),
            pipe,
            anchor: Some(anchor),
            root_identity,
            pipe_identity,
            reservation: None,
            config_identity: setup.config,
            artifacts_cleaned: false,
            stream: dummy,
            sink,
            env,
            preset,
            level: level::Watch::new(Instant::now()),
            trial: None,
            sounding_since: Instant::now(),
        };
        setup.armed = false;
        setup_owner.take();
        session_owner = Some(s);
        let s = session_owner.as_mut().unwrap();
        let deadline = Instant::now() + Duration::from_secs(4);
        let mut last_readiness: &'static str;
        loop {
            if cancelled(){return Err(Error::Cancelled);}
            s.live()?;
            let control_reachable = s.controller.probe_owned().is_ok();
            let initial_config_verified = control_reachable && s.controller.confirm_initial(&s.preset, pcm()).is_ok();
            if !control_reachable {
                last_readiness = "control_probe_not_ready";
            } else if !initial_config_verified {
                last_readiness = "initial_config_not_confirmed";
            } else {
                diagnostics::event("camilla.control_confirmation", "ok", Some(start_started.elapsed().as_millis()), json!({"control_reachable": true, "initial_config_verified": true}));
                match s.env.graph_for_session_sink(&s.sink) {
                    Ok(g) => match g.node(&stream_name, "Stream/Output/Audio") {
                        Ok(node) => {
                            if node.pid != s.child.as_ref().map(Child::id) {
                                diagnostics::graph_event("owned_stream_pid_mismatch", json!({"expected_pid_matches": false, "graph": g.sanitized_summary(Some(node), Some(&s.sink))}));
                                return Err(Error::GraphInvalid);
                            }
                            match g.stereo(node, true) {
                                Ok(_) => {
                                    s.stream = node.clone();
                                    diagnostics::event("pipewire.owned_stream_found", "ok", Some(start_started.elapsed().as_millis()), json!({"node_id": node.id, "serial": node.serial, "pid_matches_child": true, "stereo_output_ports": true}));
                                    g.connect(&s.env, &s.stream, &s.sink)?;
                                    diagnostics::event("pipewire.connection_apply", "ok", Some(start_started.elapsed().as_millis()), g.sanitized_summary(Some(&s.stream), Some(&s.sink)));
                                    break;
                                }
                                Err(_) => last_readiness = "owned_stream_ports_not_ready",
                            }
                            #[cfg(test)]
                            if std::env::var("PIPEWIRE_REMOTE").ok().as_deref()
                                == Some("sonante-eq-isolated")
                                && std::env::var_os("SONANTE_EQ_TEST_ROOT").is_some()
                            {
                                s.env.run("pw-cli",&["set-param",&node.id.to_string(),"PortConfig","{ direction = Output mode = dsp format = { mediaType = audio mediaSubtype = raw format = F32P rate = 48000 channels = 2 position = [ FL FR ] } }"])?;
                            }
                        }
                        Err(Error::NodeMissing) => last_readiness = "owned_stream_node_missing",
                        Err(Error::GraphInvalid) => last_readiness = "owned_stream_node_ambiguous",
                        Err(_) => last_readiness = "owned_stream_node_unavailable",
                    },
                    Err(_) => last_readiness = "pipewire_graph_unavailable",
                }
            }
            if Instant::now() >= deadline {
                if last_readiness == "owned_stream_node_missing" {
                    diagnostics::node_absent(last_readiness, Some(&s.stream.name), 1);
                }
                let child_running = s.child.as_mut().is_some_and(|child| child.try_wait().is_ok_and(|status| status.is_none()));
                let graph = s.env.graph_for_session_sink(&s.sink).map(|graph| graph.sanitized_summary(Some(&s.stream), Some(&s.sink))).unwrap_or_else(|_| json!({"available": false}));
                diagnostics::event("camilla.control_confirmation", "error", Some(start_started.elapsed().as_millis()), json!({"last_stage": last_readiness, "control_reachable": control_reachable, "initial_config_verified": initial_config_verified}));
                diagnostics::event("camilla.pipewire_readiness", "timeout", Some(start_started.elapsed().as_millis()), json!({
                    "last_stage": last_readiness,
                    "child_running": child_running,
                    "child_pid": s.child.as_ref().map(Child::id),
                    "control_probe_ok": control_reachable,
                    "initial_config_confirmed": initial_config_verified,
                    "stderr": s.stderr_summary.lock().map(|state| state.clone().json()).unwrap_or_else(|_| json!({"available": false})),
                    "graph": graph,
                }));
                #[cfg(test)]
                {
                    eprintln!(
                        "private_probe_control={:?} preset={:?}",
                        s.controller.probe_owned(),
                        s.controller.confirm_initial(&s.preset, pcm())
                    );
                    if let Ok(g) = s.env.graph_for_session_sink(&s.sink) {
                        eprintln!("private_probe_nodes={:?} ports={}", g.nodes, g.ports.len());
                    }
                }
                return Err(Error::RuntimeStartFailed);
            }
            thread::sleep(Duration::from_millis(40));
        }
        diagnostics::event("camilla.pipewire_readiness", "ok", Some(start_started.elapsed().as_millis()), json!({"stream_node_id": s.stream.id, "sink_node_id": s.sink.id, "child_pid_matches_stream": true}));
        let linked_deadline = Instant::now() + Duration::from_secs(2);
        let mut last_graph_error = None;
        let mut last_graph_state: &'static str;
        loop {
            if cancelled(){return Err(Error::Cancelled);}
            s.live()?;
            match s.health() {
                Ok(true) => break,
                Ok(false) => last_graph_state = "links_not_active",
                // PipeWire may publish a just-created link on the next graph
                // cycle. Retry only this graph-transition condition; preserve
                // all other failures instead of rewriting them as graph_invalid.
                Err(Error::GraphInvalid) => {
                    last_graph_state = "graph_invalid";
                    last_graph_error = Some(Error::GraphInvalid)
                },
                Err(error) => return Err(error),
            }
            if Instant::now() >= linked_deadline {
                diagnostics::event("pipewire.graph_confirmation", "timeout", Some(start_started.elapsed().as_millis()), json!({"last_state": last_graph_state, "graph": s.env.graph_for_session_sink(&s.sink).map(|graph| graph.sanitized_summary(Some(&s.stream), Some(&s.sink))).unwrap_or_else(|_| json!({"available": false}))}));
                return Err(last_graph_error.unwrap_or(Error::GraphInvalid));
            }
            thread::sleep(Duration::from_millis(20));
        }
        diagnostics::event("dsp.session_start", "ok", Some(start_started.elapsed().as_millis()), json!({"graph_verified": true, "stream_node_id": s.stream.id, "sink_node_id": s.sink.id}));
        Ok(())
        })();
        finish_preparation(result, session_owner, setup_owner)
    }
    fn capture_format(&self) -> Option<String> {
        let config: serde_json::Value = serde_json::from_slice(&fs::read(self.root.join("camilla.json")).ok()?).ok()?;
        Some(config.pointer("/devices/capture/format")?.as_str()?.to_owned())
    }

    fn live(&mut self) -> Result<(), Error> {
        self.marker.verify()?;
        if self.current.load(Ordering::Acquire) != self.id {
            return Err(Error::Cancelled);
        }
        match self.child.as_mut().ok_or(Error::RuntimeExited)?.try_wait() {
            Ok(None) => Ok(()),
            Ok(Some(status)) => {
                diagnostics::event("camilla.process_exit", "error", None, json!({
                    "exit_code": status.code(),
                    "stderr": self.stderr_summary.lock().map(|state| state.clone().json()).unwrap_or_else(|_| json!({"available": false})),
                }));
                Err(Error::RuntimeExited)
            }
            Err(_) => {
                diagnostics::event("camilla.process_status", "error", None, json!({"code": "wait_failed"}));
                Err(Error::RuntimeExited)
            }
        }
    }
    fn health(&mut self) -> Result<bool, Error> {
        self.live()?;
        let control_started = Instant::now();
        if self.controller.confirm_rendered(self.sounding(), pcm(), self.reference).is_err() {
            diagnostics::event("camilla.rendered_config_confirmation", "error", Some(control_started.elapsed().as_millis()), json!({"controller_health": format!("{:?}", self.controller.health())}));
            return Err(Error::ControlFailed);
        }
        // This is a periodic health check (every two seconds while committed),
        // not a route transition. Recording every success grows the opt-in log
        // without adding useful evidence; failures remain recorded above.
        self.env
            .graph_for_session_sink(&self.sink)?
            .validate(&self.stream, &self.sink)
    }
    fn cleanup(&mut self) -> CleanupOutcome {
        let result = self.stop();
        CleanupOutcome { process_stopped: self.child.is_none(), artifacts_removed: self.artifacts_cleaned, error: result.err() }
    }
    fn stop(&mut self) -> Result<(), Error> {
        self.stop_with(Self::stop_child)
    }
    fn stop_child(child: &mut Child) -> Result<(), Error> {
            if child.try_wait().map_err(|_| Error::CleanupFailed)?.is_none() {
                if child.kill().is_err() && child.try_wait().map_err(|_| Error::CleanupFailed)?.is_none() {
                    return Err(Error::CleanupFailed);
                }
            }
            child.wait().map_err(|_| Error::CleanupFailed)?;
            Ok(())
    }
    fn stop_with(&mut self, stop_process: impl FnOnce(&mut Child) -> Result<(), Error>) -> Result<(), Error> {
        let stop_started = Instant::now();
        let mut failed = false;
        let mut reader_failed = false;
        if let Some(child) = self.child.as_mut() {
            stop_process(child)?;
        }
        self.child.take();
        if let Some(reader) = self.stderr_reader.take() {
            if reader.join().is_err() {
                reader_failed = true;
            }
        }
        if self.reservation.as_ref().is_some_and(|r|!r.authorize_cleanup()) { return Err(Error::CleanupFailed); }
        self.anchor.take();
        if self.artifacts_cleaned { return Ok(()); }
        let valid = fs::symlink_metadata(&self.root).is_ok_and(|m| {
            m.is_dir() && !m.file_type().is_symlink() && (m.dev(), m.ino()) == self.root_identity
        });
        if valid {
            match fs::symlink_metadata(&self.pipe) {
                Ok(m) if m.file_type().is_fifo() && (m.dev(), m.ino()) == self.pipe_identity => {
                    failed |= fs::remove_file(&self.pipe).is_err()
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                _ => failed = true,
            }
            let config = self.root.join("camilla.json");
            if let Some(identity) = self.config_identity {
                if remove_identified(&config, identity) { self.config_identity = None; }
                else { failed = true; }
            }
            failed |= self.marker.remove().is_err();
            failed |= fs::remove_dir(&self.root).is_err();
        } else {
            failed = true
        }
        self.artifacts_cleaned = !failed;
        if failed || reader_failed {
            diagnostics::event("camilla.cleanup", "error", Some(stop_started.elapsed().as_millis()), json!({"child_reaped": self.child.is_none(), "private_artifact_cleanup_failed": true}));
            Err(Error::CleanupFailed)
        } else {
            diagnostics::event("camilla.cleanup", "ok", Some(stop_started.elapsed().as_millis()), json!({"child_reaped": self.child.is_none(), "private_artifacts_removed": true}));
            Ok(())
        }
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        if self.child.is_some() {
            let _ = self.stop();
        }
    }
}

#[cfg(test)]
#[test]
fn camilla_stderr_diagnostic_keeps_only_allowlisted_markers() {
    let mut summary = CamillaStderrSummary::default();
    summary.observe(b"Failed to open PipeWire config at /home/private/profile/audio.conf: permission denied");
    let output = summary.json().to_string();
    assert!(output.contains("\"pipewire_marker\":true"));
    assert!(output.contains("\"config_marker\":true"));
    assert!(output.contains("\"permission_marker\":true"));
    assert!(!output.contains("/home/private"));
    assert!(!output.contains("audio.conf"));
}

#[cfg(test)]
mod probe_tests;

#[cfg(test)]
#[test]
fn dsp_health_ticks_only_change_revision_when_observed_state_changes() {
    let status = Mutex::new(Snapshot {
        phase: Phase::Active,
        revision: 13,
        verified: true,
        ..Snapshot::default()
    });
    publish_health(&status, Phase::Active, None);
    assert_eq!(snapshot_of(&status).revision, 13);
    publish_health(&status, Phase::Ready, None);
    assert_eq!(snapshot_of(&status).revision, 14);
    let mut comparison = comparison::Comparison {
        token: "cmp_1_1".into(),
        side: comparison::Side::Reference,
        source: crate::equalizer::flat_preset(),
        effective_gain_db: -1.0,
        interrupted: false,
    };
    publish_health(&status, Phase::Ready, Some(comparison.clone()));
    publish_health(&status, Phase::Ready, Some(comparison.clone()));
    assert_eq!(snapshot_of(&status).revision, 15);
    comparison.interrupted = true;
    publish_health(&status, Phase::Ready, Some(comparison));
    assert_eq!(snapshot_of(&status).revision, 16);
}

#[cfg(test)]
#[test]
fn comparison_cleanup_cannot_initialize_an_actor_or_lose_future_failure_callback() {
 let state=State::new();assert_eq!(state.compare(comparison::Action::Finish,Some("stale".into()),None,None).unwrap_err(),Error::ComparisonUnavailable);assert!(state.actor.lock().unwrap().is_none());state.begin_shutdown();assert_eq!(state.compare(comparison::Action::Finish,Some("stale".into()),None,None).unwrap_err(),Error::Cancelled);assert!(state.actor.lock().unwrap().is_none());
}

#[cfg(test)]
#[test]
fn session_generation_guard_rejects_replaced_stopped_and_shutdown_sessions() {
    let state = State::new();
    state.generation.store(41, Ordering::Release);
    assert!(state.is_current_session(41));
    assert!(!state.is_current_session(42));

    state.stop().unwrap();
    assert!(!state.is_current_session(41));

    state.generation.store(43, Ordering::Release);
    assert!(state.is_current_session(43));
    state.begin_shutdown();
    assert!(!state.is_current_session(43));
}

#[cfg(test)]
#[test]
fn graph_health_failure_uncommits_eq_and_reaps_only_the_owned_camilla_child() {
    let parent = tempfile::tempdir().unwrap();
    let root = parent.path().join("owned-eq-test");
    fs::create_dir(&root).unwrap();
    fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
    let root_metadata = fs::symlink_metadata(&root).unwrap();
    let root_identity = (root_metadata.dev(), root_metadata.ino());

    let marker = continuity::Marker::create(&root).unwrap();
    let pipe = root.join("pcm.f32le");
    let pipe_c = std::ffi::CString::new(pipe.as_os_str().as_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(pipe_c.as_ptr(), 0o600) }, 0);
    let pipe_metadata = fs::symlink_metadata(&pipe).unwrap();
    assert!(pipe_metadata.file_type().is_fifo());
    let pipe_identity = (pipe_metadata.dev(), pipe_metadata.ino());

    let child = std::process::Command::new("/bin/sleep")
        .arg("30")
        .spawn()
        .unwrap();
    let child_pid = child.id();
    let generation = Arc::new(AtomicU64::new(1));
    let controller = CamillaRuntimeController::new(
        RuntimeEndpoint {
            port: 9,
            title: "sonante-health-test".into(),
            generation: 1,
            capture_name: "private-capture".into(),
            playback_name: "private-playback".into(),
        },
        generation.clone(),
        Arc::new(RuntimeShared::default()),
        LocalWebSocketTransport,
    );
    let node = Node {
        id: 1,
        serial: 1,
        name: "test-node".into(),
        class: "Stream/Output/Audio".into(),
        pid: Some(child_pid),
        audio_channels: Some(2),
        audio_positions: vec!["FL".into(), "FR".into()],
        usb_playback: None,
        usb_stereo_verified: false,
        usb_stereo_failure: None,
        usb_proof_observation: None,
    };
    let mut session = Some(Session {
        reference: false,
        comparison: None,
        id: 1,
        current: generation,
        child: Some(child),
        stderr_summary: Arc::new(Mutex::new(CamillaStderrSummary::default())),
        stderr_reader: None,
        controller,
        root: root.clone(),
        marker,
        pipe,
        anchor: None,
        root_identity,
        pipe_identity,
        reservation: None,
        config_identity: None,
        artifacts_cleaned: false,
        stream: node.clone(),
        sink: Node {
            id: 2,
            serial: 2,
            name: "test-sink".into(),
            class: "Audio/Sink".into(),
            pid: None,
            audio_channels: Some(2),
            audio_positions: vec!["FL".into(), "FR".into()],
            usb_playback: None,
            usb_stereo_verified: false,
            usb_stereo_failure: None,
            usb_proof_observation: None,
        },
        env: Environment::default(),
        preset: crate::equalizer::flat_preset(),
        level: level::Watch::new(Instant::now()),
            trial: None,
            sounding_since: Instant::now(),
    });
    let status = Mutex::new(Snapshot {
        phase: Phase::Active,
        verified: true,
        ..Snapshot::default()
    });
    let mut committed = true;
    let callbacks = Arc::new(AtomicU64::new(0));
    let callback_count = callbacks.clone();
    let callback_event = Arc::new(Mutex::new(None));
    let observed_event = callback_event.clone();
    let failure: FailureCallback = Arc::new(move |generation, error| {
        callback_count.fetch_add(1, Ordering::SeqCst);
        *observed_event.lock().unwrap() = Some((generation, error));
    });

    fail_health_check(
        &mut session,
        &mut committed,
        &status,
        Error::GraphInvalid,
        Some(&failure),
    );

    let snapshot = status.lock().unwrap().clone();
    assert!(!committed);
    assert_eq!(snapshot.phase, Phase::Error);
    assert_eq!(snapshot.error, Some(Error::GraphInvalid));
    assert!(!snapshot.verified);
    assert_eq!(callbacks.load(Ordering::SeqCst), 1);
    assert_eq!(*callback_event.lock().unwrap(), Some((1, Error::GraphInvalid)));
    assert!(session.is_none());
    assert!(!root.exists());
    assert!(!std::path::Path::new(&format!("/proc/{child_pid}")).exists());
}

#[cfg(test)]
mod resource_tests;

#[cfg(test)]
mod fifo_tests;
