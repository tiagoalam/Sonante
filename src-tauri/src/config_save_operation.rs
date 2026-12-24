//! Admission and ownership of Settings Save, including the interval between
//! accepting a background operation and starting its worker. No disk state lives here.
use crate::local_import_preview::{PreviewError, Scope};
use crate::audio_route::{AudioRoute, RouteOperationState};
use serde::Serialize;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub(crate) const BUSY: &str = "CONFIG_SAVE_BUSY";
pub(crate) const ADDITION_INDEXING: &str = "LOCAL_ADDITION_INDEXING";
pub(crate) const INITIAL_CATALOG_INDEXING: &str = "FIRST_RUN_CATALOG_INDEXING";
pub(crate) const INTERRUPTED: &str = "LOCAL_FOLDERS_SAVE_INTERRUPTED_FOR_SHUTDOWN";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Phase {
    Preparing,
    Removing,
    Indexing,
    Validating,
    Completed,
    Failed,
    Uncertain,
}

impl Phase {
    fn terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Uncertain)
    }
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct Snapshot {
    pub id: String,
    pub phase: Phase,
    pub error: Option<String>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub coverage: Option<crate::index_coverage::Report>,
    pub confirmed_playback: bool,
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(crate) enum SaveResponse {
    Completed {
        #[serde(skip_serializing_if = "Option::is_none")]
        warning: Option<SaveWarning>,
        #[serde(rename = "confirmedLocalFolders", skip_serializing_if = "Option::is_none")]
        confirmed_local_folders: Option<Vec<String>>,
    },
    Accepted { operation: Snapshot },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SaveWarning { PositionNotRestored }

impl SaveResponse {
    pub(crate) fn completed(outcome: crate::audio::DeviceSwitchRestoreOutcome) -> Self {
        Self::Completed {
            warning: match outcome {
                crate::audio::DeviceSwitchRestoreOutcome::Complete => None,
                crate::audio::DeviceSwitchRestoreOutcome::PositionNotRestored => Some(SaveWarning::PositionNotRestored),
            },
            confirmed_local_folders: None,
        }
    }
}

#[derive(Default, Clone, Copy)]
enum Purpose {
    #[default]
    Save,
    InitialCatalog,
    Addition,
}

#[derive(Default)]
struct Inner {
    busy: bool,
    dsp_pending: Option<Arc<dyn crate::shared_dsp::request::Pending>>,
    shutdown: bool,
    next_id: u64,
    next_audio_transition_id: u64,
    audio_transition: Option<AudioTransitionSnapshot>,
    active_audio_transition_generation: Option<u64>,
    operation: Option<Snapshot>,
    purpose: Purpose,
    preview: Option<Scope>,
    preview_offsets: Vec<usize>,
    preview_source_start: usize,
    preview_busy: bool,
    preview_artwork_busy: bool,
    preview_not_before: Option<Instant>,
    preview_artwork_not_before: Option<Instant>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum BackgroundAdmission { Busy, Blocked }

pub(crate) struct Coordinator {
    inner: Mutex<Inner>,
    idle: Condvar,
    // One per coordinator, shared by command admission and the Check owner.
    pub(crate) manual_check_playback: Arc<crate::manual_check_playback::Gate>,
}

#[derive(Debug)]
pub(crate) struct Transaction<'a> {
    coordinator: &'a Coordinator,
    audio_transition_id: Option<u64>,
}

/// A generation-fenced capability for reporting the result from a blocking
/// route worker while the owning Transaction keeps the shared admission busy.
#[derive(Clone)]
pub(crate) struct AudioTransitionHandle {
    coordinator: Arc<Coordinator>,
    generation: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AudioTransitionSnapshot {
    pub generation: u64,
    pub requested: AudioRoute,
    pub kind: AudioTransitionKind,
    pub state: RouteOperationState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AudioTransitionKind {
    Configuration,
    Equalizer,
}

impl std::fmt::Debug for Coordinator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ConfigSaveCoordinator")
    }
}

/// Owning, Send reservation. Shutdown waits even if the worker has not run yet.
pub(crate) struct Operation {
    coordinator: Arc<Coordinator>,
    id: String,
    finished: bool,
}

/// Read-only reservation, independent of the transaction and AudioState locks.
pub(crate) struct PreviewLease {
    coordinator: Arc<Coordinator>,
    id: String,
    pub(crate) scope: Scope,
    artwork: bool,
}

pub(crate) struct PreviewJob {
    coordinator: Arc<Coordinator>,
    id: String,
    job: u64,
}

impl Drop for PreviewJob {
    fn drop(&mut self) {
        let mut inner = self
            .coordinator
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if inner.operation.as_ref().is_some_and(|op| op.id == self.id) {
            if let Some(scope) = inner
                .preview
                .as_mut()
                .filter(|scope| scope.job == Some(self.job))
            {
                scope.job = None;
                inner.preview_offsets.clear();
            }
        }
    }
}

impl PreviewLease {
    pub(crate) fn source_start(&self) -> Result<usize, PreviewError> {
        let inner = self.coordinator.inner.lock().map_err(|_| PreviewError::Unavailable)?;
        if !self.valid(&inner) { return Err(PreviewError::Unavailable); }
        Ok(inner.preview_source_start)
    }
    fn valid(&self, inner: &Inner) -> bool {
        !inner.shutdown
            && inner
                .operation
                .as_ref()
                .is_some_and(|op| op.id == self.id && op.phase == Phase::Indexing)
            && inner.preview.as_ref() == Some(&self.scope)
    }

    pub(crate) fn ensure_active(&self) -> Result<(), PreviewError> {
        let inner = self
            .coordinator
            .inner
            .lock()
            .map_err(|_| PreviewError::Unavailable)?;
        if self.valid(&inner) {
            Ok(())
        } else {
            Err(PreviewError::Unavailable)
        }
    }

    pub(crate) fn offsets(&self) -> Result<Vec<usize>, PreviewError> {
        let inner = self
            .coordinator
            .inner
            .lock()
            .map_err(|_| PreviewError::Unavailable)?;
        if !self.valid(&inner) || inner.preview_offsets.len() != self.scope.sources.len() {
            return Err(PreviewError::Unavailable);
        }
        Ok(inner.preview_offsets.clone())
    }

    /// Confirm all pages atomically; a failed/obsolete sample moves no cursor.
    pub(crate) fn commit_offsets(
        &self,
        previous: &[usize],
        next: Vec<usize>,
    ) -> Result<(), PreviewError> {
        let mut inner = self
            .coordinator
            .inner
            .lock()
            .map_err(|_| PreviewError::Unavailable)?;
        if !self.valid(&inner)
            || inner.preview_offsets != previous
            || next.len() != self.scope.sources.len()
        {
            return Err(PreviewError::Unavailable);
        }
        inner.preview_offsets = next;
        if self.scope.initial {
            inner.preview_source_start = (inner.preview_source_start + 8) % self.scope.sources.len();
        }
        Ok(())
    }
}

impl Drop for PreviewLease {
    fn drop(&mut self) {
        let mut inner = self.coordinator.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if self.artwork { inner.preview_artwork_busy = false; } else { inner.preview_busy = false; }
    }
}

impl Coordinator {
    pub(crate) fn audio_transition_handle(self: &Arc<Self>, generation: u64) -> AudioTransitionHandle {
        AudioTransitionHandle { coordinator: Arc::clone(self), generation }
    }

    pub(crate) fn shutdown_requested(&self)->bool {
        self.inner.lock().map_or(true,|inner|inner.shutdown)
    }

    pub(crate) fn new() -> Self {
        Self {
            inner: Mutex::new(Inner::default()),
            idle: Condvar::new(),
            manual_check_playback: Arc::new(crate::manual_check_playback::Gate::default()),
        }
    }

    fn dsp_pending(inner: &mut Inner) -> bool {
        if inner.dsp_pending.as_ref().is_some_and(|r| r.resolved()) { inner.dsp_pending = None; }
        inner.dsp_pending.is_some()
    }
    fn admission_error(inner: &mut Inner) -> Option<String> {
        let dsp_pending = Self::dsp_pending(inner);
        if inner.shutdown {
            Some("A aplicação está sendo encerrada; a transação não foi iniciada.".into())
        } else if dsp_pending {
            Some("DSP_REQUEST_PENDING".into())
        } else if inner
            .operation
            .as_ref()
            .is_some_and(|op| op.phase == Phase::Uncertain)
        {
            Some(crate::managed_save_intent::BLOCKED.into())
        } else {
            None
        }
    }

    /// Watcher admission is typed and never waits while holding its event
    /// reader. Busy retains a bounded batch; Uncertain/shutdown never retries.
    pub(crate) fn try_begin_background(&self) -> Result<Transaction<'_>, BackgroundAdmission> {
        let mut inner = self.inner.lock().map_err(|_| BackgroundAdmission::Blocked)?;
        if Self::admission_error(&mut inner).is_some() { return Err(BackgroundAdmission::Blocked); }
        if inner.busy { return Err(BackgroundAdmission::Busy); }
        inner.busy = true;
        Ok(Transaction { coordinator: self, audio_transition_id: None })
    }

    pub(crate) fn begin(&self) -> Result<Transaction<'_>, String> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| "Controle de Save indisponível.")?;
        loop {
            if let Some(error) = Self::admission_error(&mut inner) {
                return Err(error);
            }
            if !inner.busy {
                break;
            }
            if inner
                .operation
                .as_ref()
                .is_some_and(|op| !op.phase.terminal())
            {
                return Err(BUSY.into());
            }
            inner = self
                .idle
                .wait(inner)
                .map_err(|_| "Controle de Save indisponível.")?;
        }
        inner.busy = true;
        Ok(Transaction { coordinator: self, audio_transition_id: None })
    }

    pub(crate) fn reserve(self: &Arc<Self>) -> Result<(Snapshot, Operation), String> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| "Controle de Save indisponível.")?;
        if let Some(error) = Self::admission_error(&mut inner) {
            return Err(error);
        }
        if inner.busy {
            return Err(BUSY.into());
        }
        inner.next_id = inner
            .next_id
            .checked_add(1)
            .ok_or("Identidade de Save esgotada.")?;
        let snapshot = Snapshot {
            id: inner.next_id.to_string(),
            phase: Phase::Preparing,
            error: None,
            coverage: None,
            confirmed_playback: false,
        };
        inner.operation = Some(snapshot.clone());
        inner.purpose = Purpose::Save;
        inner.preview = None;
        inner.preview_offsets.clear();
        inner.busy = true;
        Ok((
            snapshot.clone(),
            Operation {
                coordinator: Arc::clone(self),
                id: snapshot.id,
                finished: false,
            },
        ))
    }

    // Explicit startup recovery may resume its own uncertain operation. The
    // admission capability is issued only for the current analyzed plan.
    pub(crate) fn reserve_recovery(self: &Arc<Self>, _admission: crate::library_recovery::RecoveryAdmission) -> Result<(Snapshot, Operation), String> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| "Controle de Save indisponível.")?;
        if inner.shutdown { return Err(INTERRUPTED.into()); }
        // Library recovery cannot bypass an unrelated DSP request.
        if Self::dsp_pending(&mut inner) { return Err("DSP_REQUEST_PENDING".into()); }
        if inner.busy {
            return Err(BUSY.into());
        }
        inner.next_id = inner
            .next_id
            .checked_add(1)
            .ok_or("Identidade de Save esgotada.")?;
        let snapshot = Snapshot {
            id: inner.next_id.to_string(),
            phase: Phase::Preparing,
            error: None,
            coverage: None,
            confirmed_playback: false,
        };
        inner.operation = Some(snapshot.clone());
        inner.preview = None;
        inner.preview_offsets.clear();
        inner.busy = true;
        Ok((
            snapshot.clone(),
            Operation {
                coordinator: Arc::clone(self),
                id: snapshot.id,
                finished: false,
            },
        ))
    }

    pub(crate) fn snapshot(&self) -> Result<Option<Snapshot>, String> {
        Ok(self
            .inner
            .lock()
            .map_err(|_| "Controle de Save indisponível.")?
            .operation
            .clone())
    }

    pub(crate) fn audio_transition_snapshot(&self) -> Result<Option<AudioTransitionSnapshot>, String> {
        let inner = self.inner.lock()
            .map_err(|_| "Coordenador de áudio indisponível.")?;
        let mut snapshot = inner.audio_transition.clone();
        if let Some(snapshot) = snapshot.as_mut().filter(|snapshot|
            inner.active_audio_transition_generation == Some(snapshot.generation)
                && snapshot.state == RouteOperationState::Uncertain
        ) {
            // The internal uncertainty sentinel is set before touching audio
            // resources so Drop can preserve uncertainty after an interrupted
            // rollback. While its owning transaction is still active, expose
            // the operation as transitioning; only the final result is an
            // error or an uncertain route for the UI.
            snapshot.state = RouteOperationState::Transitioning;
        }
        Ok(snapshot)
    }

    pub(crate) fn reserve_preview(
        self: &Arc<Self>,
        id: &str,
    ) -> Result<PreviewLease, PreviewError> {
        let mut inner = self.inner.lock().map_err(|_| PreviewError::Unavailable)?;
        if inner.shutdown
            || !inner
                .operation
                .as_ref()
                .is_some_and(|op| op.id == id && op.phase == Phase::Indexing)
        {
            return Err(PreviewError::Unavailable);
        }
        let scope = inner
            .preview
            .clone()
            .filter(|scope| scope.job.is_some())
            .ok_or(PreviewError::Unavailable)?;
        if inner.preview_busy
            || inner
                .preview_not_before
                .is_some_and(|at| Instant::now() < at)
        {
            return Err(PreviewError::Busy);
        }
        inner.preview_busy = true;
        inner.preview_not_before = Some(Instant::now() + Duration::from_millis(500));
        Ok(PreviewLease {
            coordinator: Arc::clone(self),
            id: id.to_string(),
            scope,
            artwork: false,
        })
    }
    pub(crate) fn reserve_preview_artwork(
        self: &Arc<Self>,
        id: &str,
    ) -> Result<PreviewLease, PreviewError> {
        let mut inner = self.inner.lock().map_err(|_| PreviewError::Unavailable)?;
        if inner.shutdown
            || !inner
                .operation
                .as_ref()
                .is_some_and(|op| op.id == id && op.phase == Phase::Indexing)
        {
            return Err(PreviewError::Unavailable);
        }
        let scope = inner
            .preview
            .clone()
            .filter(|scope| scope.job.is_some())
            .ok_or(PreviewError::Unavailable)?;
        if inner.preview_artwork_busy
            || inner
                .preview_artwork_not_before
                .is_some_and(|at| Instant::now() < at)
        {
            return Err(PreviewError::Busy);
        }
        inner.preview_artwork_busy = true;
        inner.preview_artwork_not_before = Some(Instant::now() + Duration::from_millis(500));
        Ok(PreviewLease {
            coordinator: Arc::clone(self),
            id: id.to_string(),
            scope,
            artwork: true,
        })
    }

    /// Any operation that owns the audio or the configuration, foreground or background.
    pub(crate) fn busy(&self) -> bool {
        let inner = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        inner.busy || inner.operation.as_ref().is_some_and(|op| !op.phase.terminal())
    }

    pub(crate) fn active(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .operation
            .as_ref()
            .is_some_and(|op| !op.phase.terminal())
    }

    pub(crate) fn reject_active(&self) -> Result<(), String> {
        self.reject_active_with_feedback(false)
    }

    /// Same refusal, with actionable playback feedback only after saved
    /// first-run preferences have handed ownership to the catalog worker.
    pub(crate) fn initial_catalog_id(&self) -> Result<Option<String>, String> {
        let mut inner = self.inner.lock().map_err(|_| "Playback unavailable")?;
        if let Some(error) = Self::admission_error(&mut inner) { return Err(error); }
        Ok(inner.operation.as_ref().filter(|op| !op.phase.terminal()
            && matches!(inner.purpose, Purpose::InitialCatalog)).map(|op| op.id.clone()))
    }

    pub(crate) fn reject_playback(&self) -> Result<(), String> {
        self.reject_active_with_feedback(true)
    }

    fn reject_active_with_feedback(&self, playback: bool) -> Result<(), String> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| "Controle de Save indisponível.")?;
        if let Some(error) = Self::admission_error(&mut inner) {
            return Err(error);
        }
        if inner
            .operation
            .as_ref()
            .is_some_and(|op| !op.phase.terminal())
        {
            Err(if playback && matches!(inner.purpose, Purpose::InitialCatalog) {
                INITIAL_CATALOG_INDEXING
            } else if playback && matches!(inner.purpose, Purpose::Addition)
                && inner.operation.as_ref().is_some_and(|op| op.phase == Phase::Indexing && op.confirmed_playback) {
                ADDITION_INDEXING
            } else { BUSY }.into())
        } else {
            Ok(())
        }
    }

    // Registered before enqueue; lexical admission does not own unresolved effects.
    #[allow(dead_code)]
    pub(crate) fn register_dsp_pending(
        &self, owner: &Transaction<'_>, record: Arc<dyn crate::shared_dsp::request::Pending>,
    ) -> Result<(), String> {
        if !owner.belongs_to(self) { return Err("DSP_PENDING_WRONG_OWNER".into()); }
        if record.transition().is_some() && record.transition() != owner.audio_transition_id {
            return Err("DSP_PENDING_WRONG_TRANSITION".into());
        }
        let mut inner = self.inner.lock().map_err(|_| "DSP_PENDING_UNAVAILABLE")?;
        if inner.shutdown || !inner.busy { return Err("DSP_PENDING_NOT_ADMITTED".into()); }
        if inner.dsp_pending.as_ref().is_some_and(|r| !r.resolved()) { return Err("DSP_REQUEST_PENDING".into()); }
        inner.dsp_pending = Some(record);
        Ok(())
    }
    #[allow(dead_code)]
    pub(crate) fn recover_dsp_pending(&self, id: u64) -> Result<DspRecovery<'_>, String> {
        let mut inner = self.inner.lock().map_err(|_| "DSP_PENDING_UNAVAILABLE")?;
        if inner.shutdown || inner.busy { return Err("DSP_PENDING_RECOVERY_BUSY".into()); }
        if !inner.dsp_pending.as_ref().is_some_and(|r| r.id() == id && !r.resolved()) {
            return Err("DSP_PENDING_STALE".into());
        }
        inner.busy = true;
        Ok(DspRecovery { coordinator: self, id })
    }
    pub(crate) fn begin_dsp_finish(&self)->Result<Transaction<'_>,String>{
        let mut inner=self.inner.lock().map_err(|_|"DSP_PENDING_UNAVAILABLE")?;
        loop {
            if let Some(error)=Self::admission_error(&mut inner){return Err(error)}
            if !inner.busy{inner.busy=true;return Ok(Transaction{coordinator:self,audio_transition_id:None})}
            inner=self.idle.wait(inner).map_err(|_|"DSP_PENDING_UNAVAILABLE")?;
        }
    }
    pub(crate) fn pending_dsp(&self)->Option<Arc<dyn crate::shared_dsp::request::Pending>> {
        self.inner.lock().ok()?.dsp_pending.clone().filter(|r|!r.resolved())
    }
    pub(crate) fn reconcile_dsp_shutdown(
        &self, owner:&Transaction<'_>, evidence:crate::shutdown_attempt::Evidence,
    )->bool {
        if !owner.belongs_to(self)||owner.audio_transition_id.is_some()||!evidence.complete(){return false;}
        let mut inner=self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !inner.shutdown||!inner.busy{return false;}
        if let Some(record)=inner.dsp_pending.as_ref(){record.reconcile_shutdown();}
        inner.dsp_pending=None;
        true
    }
    pub(crate) fn request_shutdown(&self, mark: impl FnOnce()) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        inner.shutdown = true;
        inner.preview = None;
        inner.preview_offsets.clear();
        mark();
        self.idle.notify_all();
    }

    pub(crate) fn wait_for_idle(&self) -> Transaction<'_> {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        while inner.busy {
            inner = self
                .idle
                .wait(inner)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        inner.busy = true;
        Transaction { coordinator: self, audio_transition_id: None }
    }
}

impl Transaction<'_> {
    pub(crate) fn register_dsp(&self,record:Arc<dyn crate::shared_dsp::request::Pending>)->Result<(),String>{self.coordinator.register_dsp_pending(self,record)}
    pub(crate) fn transition_id(&self)->Option<u64>{self.audio_transition_id}
    pub(crate) fn shutdown_requested(&self)->bool{self.coordinator.shutdown_requested()}
    pub(crate) fn belongs_to(&self, coordinator: &Coordinator) -> bool {
        std::ptr::eq(self.coordinator, coordinator)
    }

    /// Attach this already-admitted transaction to the shared audio-route
    /// operation stream. It reuses the existing Save/playback admission gate;
    /// it does not acquire another lock or create another process owner.
    pub(crate) fn begin_audio_transition(&mut self, requested: AudioRoute, kind: AudioTransitionKind) -> Result<u64, String> {
        requested.validate().map_err(|_| "A rota de áudio solicitada é inválida.".to_string())?;
        if self.audio_transition_id.is_some() {
            return Err("Uma transição de áudio já está associada a esta operação.".into());
        }
        let mut inner = self.coordinator.inner.lock()
            .map_err(|_| "Coordenador de áudio indisponível.".to_string())?;
        if inner.shutdown || !inner.busy {
            return Err("A operação de áudio não pode ser admitida.".into());
        }
        if inner.audio_transition.as_ref()
            .is_some_and(|transition| transition.state == RouteOperationState::Uncertain)
        {
            return Err("AUDIO_ROUTE_RECOVERY_REQUIRED".into());
        }
        inner.next_audio_transition_id = inner.next_audio_transition_id.checked_add(1)
            .ok_or_else(|| "Identidade da transição de áudio esgotada.".to_string())?;
        let generation = inner.next_audio_transition_id;
        inner.audio_transition = Some(AudioTransitionSnapshot {
            generation,
            requested,
            kind,
            state: RouteOperationState::Transitioning,
        });
        inner.active_audio_transition_generation = Some(generation);
        self.audio_transition_id = Some(generation);
        Ok(generation)
    }

    pub(crate) fn mark_audio_transition_uncertain(&self) {
        self.set_audio_transition_state(RouteOperationState::Uncertain, false);
    }

    /// Call only when the caller has confirmed the requested route and its
    /// required processing state. The generation check fences stale replies.
    pub(crate) fn confirm_audio_transition(&self) {
        self.set_audio_transition_state(RouteOperationState::Stable, true);
    }

    pub(crate) fn fail_audio_transition_after_rollback(&self) {
        self.set_audio_transition_state(RouteOperationState::Failed, true);
    }

    fn set_audio_transition_state(&self, state: RouteOperationState, refine_uncertain: bool) {
        let Some(generation) = self.audio_transition_id else { return; };
        set_audio_transition_state(self.coordinator, generation, state, refine_uncertain);
    }
}

impl AudioTransitionHandle {
    pub(crate) fn register_dsp(&self, record:Arc<dyn crate::shared_dsp::request::Pending>)->Result<(),String>{
        let mut inner=self.coordinator.inner.lock().map_err(|_|"DSP_PENDING_UNAVAILABLE")?;
        if inner.shutdown || !inner.busy || inner.active_audio_transition_generation!=Some(self.generation)
            || record.transition()!=Some(self.generation){return Err("DSP_PENDING_WRONG_OWNER".into())}
        if Coordinator::dsp_pending(&mut inner){return Err("DSP_REQUEST_PENDING".into())}
        inner.dsp_pending=Some(record);Ok(())
    }
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    /// A playback continuation may use this capability while the already-held
    /// route transaction remains active. It does not acquire another admission.
    pub(crate) fn is_current(&self) -> bool {
        self.coordinator.inner.lock().is_ok_and(|inner| {
            !inner.shutdown
                && inner.busy
                && inner.active_audio_transition_generation == Some(self.generation)
                && inner.audio_transition.as_ref().is_some_and(|transition| {
                    transition.generation == self.generation
                        && transition.state == RouteOperationState::Transitioning
                })
        })
    }

    pub(crate) fn belongs_to(&self, coordinator: &Coordinator) -> bool {
        std::ptr::eq(Arc::as_ptr(&self.coordinator), coordinator)
    }

    pub(crate) fn mark_uncertain(&self) {
        set_audio_transition_state(&self.coordinator, self.generation, RouteOperationState::Uncertain, false);
    }
    pub(crate) fn confirm(&self) {
        set_audio_transition_state(&self.coordinator, self.generation, RouteOperationState::Stable, true);
    }
    pub(crate) fn fail(&self) {
        set_audio_transition_state(&self.coordinator, self.generation, RouteOperationState::Failed, false);
    }
    pub(crate) fn fail_after_rollback(&self) {
        set_audio_transition_state(&self.coordinator, self.generation, RouteOperationState::Failed, true);
    }
}

fn set_audio_transition_state(
    coordinator: &Coordinator,
    generation: u64,
    state: RouteOperationState,
    refine_uncertain: bool,
) {
    let Ok(mut inner) = coordinator.inner.lock() else { return; };
    if let Some(snapshot) = inner.audio_transition.as_mut().filter(|value| value.generation == generation) {
        let can_update = snapshot.state == RouteOperationState::Transitioning
            || (refine_uncertain && snapshot.state == RouteOperationState::Uncertain);
        if can_update { snapshot.state = state; }
    }
}

/// Restricted recovery has no route-activation or playback admission methods.
#[allow(dead_code)]
pub(crate) struct DspRecovery<'a> { coordinator: &'a Coordinator, id: u64 }
impl DspRecovery<'_> {
    pub(crate) fn cleaned(&self, evidence:crate::shutdown_attempt::Evidence)->bool{
        if !evidence.complete(){return false;}
        let mut inner=self.coordinator.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(record)=inner.dsp_pending.as_ref().filter(|r|r.id()==self.id){record.reconcile_shutdown();inner.dsp_pending=None;true}else{false}
    }
    // The future caller must first reconcile effects/cleanup using FIFO evidence.
    #[allow(dead_code)]
    pub(crate) fn reconciled(&self) -> bool {
        let mut inner = self.coordinator.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if inner.dsp_pending.as_ref().is_some_and(|r| r.id() == self.id && r.reconcile()) {
            inner.dsp_pending = None;
            true
        } else { false }
    }
}
impl Drop for DspRecovery<'_> {
    fn drop(&mut self) {
        let mut inner = self.coordinator.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        inner.busy = false;
        self.coordinator.idle.notify_all();
    }
}

impl Drop for Transaction<'_> {
    fn drop(&mut self) {
        let mut inner = self
            .coordinator
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(generation) = self.audio_transition_id {
            if let Some(snapshot) = inner.audio_transition.as_mut()
                .filter(|value| value.generation == generation && value.state == RouteOperationState::Transitioning)
            {
                // Mutation sites mark uncertainty before touching resources.
                // If still transitioning at drop, the operation failed in
                // preflight and did not alter the route.
                snapshot.state = RouteOperationState::Failed;
            }
            if inner.active_audio_transition_generation == Some(generation) {
                inner.active_audio_transition_generation = None;
            }
        }
        inner.busy = false;
        self.coordinator.idle.notify_all();
    }
}

impl Operation {
    pub(crate) fn addition_playback(&self, enabled: bool) -> Result<(), String> {
        let mut inner = self.coordinator.inner.lock().map_err(|_| BUSY)?;
        if inner.shutdown { return Err(INTERRUPTED.into()); }
        let op = inner.operation.as_mut().filter(|op| op.id == self.id && !op.phase.terminal()).ok_or(BUSY)?;
        op.confirmed_playback = enabled && op.phase == Phase::Indexing;
        inner.purpose = Purpose::Addition;
        Ok(())
    }
    pub(crate) fn id(&self) -> &str { &self.id }

    pub(crate) fn initial_catalog_background(&self) {
        let mut inner = self.coordinator.inner.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if inner.operation.as_ref().is_some_and(|op| op.id == self.id && !op.phase.terminal()) {
            inner.purpose = Purpose::InitialCatalog;
        }
    }

    /// Only the owned initial-generation worker can enable this scope. Each
    /// read still has at most eight source windows and 128 tracks total.
    pub(crate) fn enable_initial_preview(&self, socket: &str, sources: &[String]) -> Result<(), PreviewError> {
        let scope = Scope::initial(socket, sources)?;
        let mut inner = self.coordinator.inner.lock().map_err(|_| PreviewError::Unavailable)?;
        if inner.shutdown || !inner.operation.as_ref().is_some_and(|op| op.id == self.id && !op.phase.terminal()) {
            return Err(PreviewError::Unavailable);
        }
        inner.preview = Some(scope);
        inner.preview_offsets.clear();
        inner.preview_source_start = 0;
        Ok(())
    }
    /// Called only after a proven targeted addition has been published.
    pub(crate) fn enable_addition_preview(
        &self,
        socket: &str,
        sources: &[String],
    ) -> Result<(), PreviewError> {
        let scope = Scope::new(socket, sources)?;
        let mut inner = self
            .coordinator
            .inner
            .lock()
            .map_err(|_| PreviewError::Unavailable)?;
        if inner.shutdown
            || !inner
                .operation
                .as_ref()
                .is_some_and(|op| op.id == self.id && !op.phase.terminal())
        {
            return Err(PreviewError::Unavailable);
        }
        inner.preview = Some(scope);
        inner.preview_offsets.clear();
        inner.preview_source_start = 0;
        Ok(())
    }

    pub(crate) fn enable_preview_artwork(
        &self,
        artwork: Option<crate::local_import_artwork::ArtworkScope>,
    ) {
        let Ok(mut inner) = self.coordinator.inner.lock() else {
            return;
        };
        if !inner.shutdown
            && inner
                .operation
                .as_ref()
                .is_some_and(|op| op.id == self.id && !op.phase.terminal())
        {
            if let Some(scope) = inner.preview.as_mut() {
                scope.artwork = artwork.filter(|artwork| artwork.matches_sources(&scope.sources));
            }
        }
    }

    pub(crate) fn preview_job(&self, job: u64) -> PreviewJob {
        let mut inner = self
            .coordinator
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !inner.shutdown
            && inner
                .operation
                .as_ref()
                .is_some_and(|op| op.id == self.id && op.phase == Phase::Indexing)
        {
            if let Some(scope) = inner.preview.as_mut() {
                scope.job = Some(job);
                inner.preview_offsets = vec![0; scope.sources.len()];
            }
        }
        PreviewJob {
            coordinator: Arc::clone(&self.coordinator),
            id: self.id.clone(),
            job,
        }
    }

    pub(crate) fn coverage(&self, report: crate::index_coverage::Report) {
        if let Ok(mut inner) = self.coordinator.inner.lock() {
            if let Some(op) = inner.operation.as_mut().filter(|op| op.id == self.id && !op.phase.terminal()) { op.coverage = Some(report); }
        }
    }

    pub(crate) fn phase(&self, phase: Phase) {
        let mut inner = self
            .coordinator
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(op) = inner.operation.as_mut().filter(|op| op.id == self.id) {
            if !op.phase.terminal() && !phase.terminal() {
                op.phase = phase;
                if phase != Phase::Indexing { op.confirmed_playback = false; }
                if phase == Phase::Validating {
                    inner.preview = None;
                    inner.preview_offsets.clear();
                }
            }
        }
    }

    pub(crate) fn shutdown_requested(&self) -> bool {
        self.coordinator
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .shutdown
    }

    pub(crate) fn finish(mut self, result: Result<(), String>, uncertain: bool) {
        self.finish_inner(result, uncertain);
        self.finished = true;
    }

    fn finish_inner(&self, result: Result<(), String>, uncertain: bool) {
        let mut inner = self
            .coordinator
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(op) = inner.operation.as_mut().filter(|op| op.id == self.id) {
            op.phase = if uncertain {
                Phase::Uncertain
            } else if result.is_ok() {
                Phase::Completed
            } else {
                Phase::Failed
            };
            op.confirmed_playback = false;
            op.error = result.err();
            inner.preview = None;
            inner.preview_offsets.clear();
            inner.busy = false;
            self.coordinator.idle.notify_all();
        }
    }
}

impl Drop for Operation {
    fn drop(&mut self) {
        if !self.finished {
            self.finish_inner(
                Err("A tarefa de Save foi interrompida; conclusão não confirmada.".into()),
                true,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    fn test_route(access: crate::audio_route::AudioAccess, processing: crate::audio_route::AudioProcessing) -> AudioRoute {
        use crate::audio_route::{AudioDestination, AudioRoute};
        AudioRoute {
            destination: if access == crate::audio_route::AudioAccess::Shared {
                AudioDestination::SystemDefault
            } else {
                AudioDestination::Device("alsa:hw:CARD=Test,DEV=0".into())
            },
            access,
            processing,
        }
    }

    #[test]
    fn audio_route_transitions_share_admission_and_cover_shared_direct_and_eq() {
        let shared = test_route(crate::audio_route::AudioAccess::Shared, crate::audio_route::AudioProcessing::Off);
        let direct = test_route(crate::audio_route::AudioAccess::Exclusive, crate::audio_route::AudioProcessing::Off);
        let eq = test_route(crate::audio_route::AudioAccess::Shared, crate::audio_route::AudioProcessing::Equalizer);
        for (from, target, kind) in [
            (shared.clone(), direct.clone(), AudioTransitionKind::Configuration),
            (direct, shared.clone(), AudioTransitionKind::Configuration),
            (shared, eq.clone(), AudioTransitionKind::Equalizer),
            (eq, test_route(crate::audio_route::AudioAccess::Shared, crate::audio_route::AudioProcessing::Off), AudioTransitionKind::Equalizer),
        ] {
            let state = Arc::new(Coordinator::new());
            // The shared admission records the requested target while the
            // existing route projection retains the previously confirmed one.
            assert!(from.validate().is_ok());
            let mut transaction = state.begin().unwrap();
            let generation = transaction.begin_audio_transition(target.clone(), kind).unwrap();
            let route = state.audio_transition_snapshot().unwrap().unwrap();
            assert_eq!(route.generation, generation);
            assert_eq!(route.requested, target);
            assert_eq!(route.state, RouteOperationState::Transitioning);
            assert_eq!(route.kind, kind);
            assert!(matches!(state.try_begin_background(), Err(BackgroundAdmission::Busy)));
            let handle = state.audio_transition_handle(generation);
            handle.confirm();
            assert_eq!(state.audio_transition_snapshot().unwrap().unwrap().state, RouteOperationState::Stable);
            drop(transaction);
        }
    }

    #[test]
    fn audio_transition_failure_and_rollback_outcomes_are_distinct() {
        let state = Arc::new(Coordinator::new());
        let mut transaction = state.begin().unwrap();
        let generation = transaction.begin_audio_transition(
            test_route(crate::audio_route::AudioAccess::Exclusive, crate::audio_route::AudioProcessing::Off),
            AudioTransitionKind::Configuration,
        ).unwrap();
        let route = state.audio_transition_handle(generation);

        // A failed preflight has no resource mutation.
        route.fail();
        assert_eq!(state.audio_transition_snapshot().unwrap().unwrap().state, RouteOperationState::Failed);
        drop(transaction);

        let mut transaction = state.begin().unwrap();
        let generation = transaction.begin_audio_transition(
            test_route(crate::audio_route::AudioAccess::Shared, crate::audio_route::AudioProcessing::Equalizer),
            AudioTransitionKind::Equalizer,
        ).unwrap();
        let route = state.audio_transition_handle(generation);
        route.mark_uncertain();
        assert_eq!(state.audio_transition_snapshot().unwrap().unwrap().state, RouteOperationState::Transitioning,
            "resource mutation is still in progress, so the public snapshot must not report a terminal uncertainty");
        route.fail_after_rollback();
        assert_eq!(state.audio_transition_snapshot().unwrap().unwrap().state, RouteOperationState::Failed);
        drop(transaction);

        let mut transaction = state.begin().unwrap();
        let generation = transaction.begin_audio_transition(
            test_route(crate::audio_route::AudioAccess::Shared, crate::audio_route::AudioProcessing::Equalizer),
            AudioTransitionKind::Equalizer,
        ).unwrap();
        let route = state.audio_transition_handle(generation);
        route.mark_uncertain();
        drop(transaction); // inconclusive rollback remains uncertain
        assert_eq!(state.audio_transition_snapshot().unwrap().unwrap().state, RouteOperationState::Uncertain);
        let mut unrelated_transaction = state.begin().unwrap();
        assert_eq!(
            unrelated_transaction
                .begin_audio_transition(
                    test_route(
                        crate::audio_route::AudioAccess::Shared,
                        crate::audio_route::AudioProcessing::Equalizer,
                    ),
                    AudioTransitionKind::Equalizer,
                )
                .unwrap_err(),
            "AUDIO_ROUTE_RECOVERY_REQUIRED",
        );
        assert_eq!(state.audio_transition_snapshot().unwrap().unwrap().state, RouteOperationState::Uncertain,
            "an unrelated transaction cannot make the old uncertain route look active");
    }

    #[test]
    fn stale_audio_transition_reply_cannot_confirm_a_newer_generation() {
        let state = Arc::new(Coordinator::new());
        let mut old_transaction = state.begin().unwrap();
        let old_generation = old_transaction.begin_audio_transition(
            test_route(crate::audio_route::AudioAccess::Shared, crate::audio_route::AudioProcessing::Equalizer),
            AudioTransitionKind::Equalizer,
        ).unwrap();
        let stale = state.audio_transition_handle(old_generation);
        drop(old_transaction); // abandoned work is uncertain and releases admission

        let mut current_transaction = state.begin().unwrap();
        let current_generation = current_transaction.begin_audio_transition(
            test_route(crate::audio_route::AudioAccess::Exclusive, crate::audio_route::AudioProcessing::Off),
            AudioTransitionKind::Configuration,
        ).unwrap();
        assert!(current_generation > old_generation);
        stale.confirm();
        let current = state.audio_transition_snapshot().unwrap().unwrap();
        assert_eq!(current.generation, current_generation);
        assert_eq!(current.state, RouteOperationState::Transitioning);
        current_transaction.confirm_audio_transition();
    }

    #[test]
    fn addition_permission_is_explicit_and_ends_before_validation() {
        let state = Arc::new(Coordinator::new());
        let (_, op) = state.reserve().unwrap();
        assert_eq!(state.reject_playback().unwrap_err(), BUSY);
        op.phase(Phase::Indexing);
        assert_eq!(state.reject_playback().unwrap_err(), BUSY);
        op.addition_playback(true).unwrap();
        assert_eq!(state.reject_playback().unwrap_err(), ADDITION_INDEXING);
        assert!(state.snapshot().unwrap().unwrap().confirmed_playback);
        assert!(state.reject_active().is_err()); assert!(state.reserve().is_err());
        assert!(state.try_begin_background().is_err());
        op.phase(Phase::Validating);
        assert!(!state.snapshot().unwrap().unwrap().confirmed_playback);
        assert_eq!(state.reject_playback().unwrap_err(), BUSY);
        op.finish(Err("uncertain".into()), true);
        assert_eq!(state.reject_playback().unwrap_err(), crate::managed_save_intent::BLOCKED);
    }

    #[test]
    fn initial_catalog_feedback_preserves_all_admission_barriers() {
        let state = Arc::new(Coordinator::new());
        let (_, operation) = state.reserve().unwrap();
        assert_eq!(state.reject_playback().unwrap_err(), BUSY);
        operation.initial_catalog_background();
        for phase in [Phase::Preparing, Phase::Indexing, Phase::Validating] {
            operation.phase(phase);
            assert_eq!(state.reject_playback().unwrap_err(), INITIAL_CATALOG_INDEXING);
            assert_eq!(state.reject_active().unwrap_err(), BUSY);
            assert!(state.try_begin_background().is_err());
            assert!(state.reserve().is_err());
        }
        operation.finish(Ok(()), false);
        assert!(state.reject_playback().is_ok());
        let (_, operation) = state.reserve().unwrap();
        assert_eq!(state.reject_playback().unwrap_err(), BUSY);
        operation.initial_catalog_background();
        operation.finish(Err("fixture".into()), true);
        assert_eq!(state.reject_playback().unwrap_err(), crate::managed_save_intent::BLOCKED);
    }

    #[test]
    fn preview_offsets_are_discarded_at_terminal_validation_and_shutdown_boundaries() {
        for ending in 0..5 {
            let state = Arc::new(Coordinator::new());
            let (accepted, op) = state.reserve().unwrap();
            op.enable_addition_preview("unused", &["Nova".into()])
                .unwrap();
            op.phase(Phase::Indexing);
            let _job = op.preview_job(7);
            let lease = state.reserve_preview(&accepted.id).unwrap();
            lease.commit_offsets(&[0], vec![128]).unwrap();
            match ending {
                0 => op.finish(Ok(()), false),
                1 => op.finish(Err("failed".into()), false),
                2 => op.finish(Err("uncertain".into()), true),
                3 => op.phase(Phase::Validating),
                _ => state.request_shutdown(|| {}),
            }
            assert!(state.inner.lock().unwrap().preview_offsets.is_empty());
            assert_eq!(
                lease.commit_offsets(&[128], vec![256]),
                Err(PreviewError::Unavailable)
            );
            if ending < 2 {
                let (_, next) = state.reserve().unwrap();
                next.enable_addition_preview("unused", &["Nova".into(), "Outra".into()])
                    .unwrap();
                next.phase(Phase::Indexing);
                let _next_job = next.preview_job(8);
                assert_eq!(state.inner.lock().unwrap().preview_offsets, [0, 0]);
                assert_eq!(
                    lease.commit_offsets(&[128], vec![256]),
                    Err(PreviewError::Unavailable)
                );
                assert_eq!(state.inner.lock().unwrap().preview_offsets, [0, 0]);
            }
        }
    }

    #[test]
    fn acceptance_owns_transaction_before_worker_starts_and_keeps_pending_phases() {
        let state = Arc::new(Coordinator::new());
        let (accepted, worker) = state.reserve().unwrap();
        assert_eq!(accepted.phase, Phase::Preparing);
        assert_eq!(state.reserve().err().unwrap(), BUSY);
        assert_eq!(state.begin().unwrap_err(), BUSY);
        for phase in [Phase::Indexing, Phase::Validating] {
            worker.phase(phase);
            assert_eq!(state.snapshot().unwrap().unwrap().phase, phase);
            assert!(state.active());
        }
        worker.finish(Ok(()), false);
        assert_eq!(state.snapshot().unwrap().unwrap().phase, Phase::Completed);
        assert!(!state.active());
        assert!(state.begin().is_ok());
    }

    #[test]
    fn ordinary_transaction_cannot_race_background_admission() {
        let state = Arc::new(Coordinator::new());
        let guard = state.begin().unwrap();
        assert_eq!(state.reserve().err().unwrap(), BUSY);
        drop(guard);
        let (_, worker) = state.reserve().unwrap();
        worker.finish(Err("falha recuperada".into()), false);
        assert_eq!(state.snapshot().unwrap().unwrap().phase, Phase::Failed);
        assert!(state.begin().is_ok());
    }

    #[test]
    fn shutdown_waits_for_accepted_not_yet_started_worker_and_rejects_saves() {
        let state = Arc::new(Coordinator::new());
        let (_, worker) = state.reserve().unwrap();
        state.request_shutdown(|| {});
        assert!(worker.shutdown_requested());
        assert!(state.reserve().is_err());
        let (tx, rx) = mpsc::channel();
        let shutdown_state = Arc::clone(&state);
        let shutdown = thread::spawn(move || {
            let _guard = shutdown_state.wait_for_idle();
            tx.send(()).unwrap();
        });
        assert!(rx.recv_timeout(Duration::from_millis(50)).is_err());
        worker.finish(Err(INTERRUPTED.into()), true);
        rx.recv_timeout(Duration::from_secs(1)).unwrap();
        shutdown.join().unwrap();
        assert_eq!(state.snapshot().unwrap().unwrap().phase, Phase::Uncertain);
    }

    #[test]
    fn abandoned_or_panicked_worker_is_uncertain_and_cannot_authorize_next_save() {
        let state = Arc::new(Coordinator::new());
        let (_, worker) = state.reserve().unwrap();
        let _ = std::panic::catch_unwind(|| {
            let _worker = worker;
            panic!("fixture");
        });
        assert_eq!(state.snapshot().unwrap().unwrap().phase, Phase::Uncertain);
        assert!(!state.active());
        assert!(state.reserve().is_err());
        assert!(state.begin().is_err());
    }

    #[test]
    fn concurrent_acceptance_has_one_owner_and_shutdown_orders_against_admission() {
        use std::sync::Barrier;
        let state = Arc::new(Coordinator::new());
        let barrier = Arc::new(Barrier::new(3));
        let workers = (0..2)
            .map(|_| {
                let state = Arc::clone(&state);
                let barrier = Arc::clone(&barrier);
                thread::spawn(move || {
                    barrier.wait();
                    state.reserve()
                })
            })
            .collect::<Vec<_>>();
        barrier.wait();
        let results = workers
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
        drop(results);

        let state = Arc::new(Coordinator::new());
        let barrier = Arc::new(Barrier::new(2));
        let reserve_state = Arc::clone(&state);
        let reserve_barrier = Arc::clone(&barrier);
        let admission = thread::spawn(move || {
            reserve_barrier.wait();
            reserve_state.reserve()
        });
        barrier.wait();
        state.request_shutdown(|| {});
        if let Ok((_, operation)) = admission.join().unwrap() {
            assert!(operation.shutdown_requested());
            operation.finish(Err(INTERRUPTED.into()), false);
        }
        assert!(state.reserve().is_err());
    }
}

#[cfg(test)]
mod dsp_pending_tests {
    use super::*;
    use crate::shared_dsp::{request::{Record, Kind, Pending}, Error};
    #[test]
    fn pending_survives_transaction_drop_and_blocks_normal_admission() {
        let coordinator = Coordinator::new();
        let record = Record::<()>::new(Kind::Commit, Some(7), None);
        let transaction = coordinator.begin().unwrap();
        coordinator.register_dsp_pending(&transaction, record.clone()).unwrap();
        drop(transaction);
        assert!(coordinator.begin().is_err());
        assert!(matches!(coordinator.try_begin_background(), Err(BackgroundAdmission::Blocked)));
        assert!(coordinator.recover_dsp_pending(record.identity.id + 1).is_err());
        record.finish(Ok(()), false);
        assert!(coordinator.begin().is_err());
        let recovery = coordinator.recover_dsp_pending(record.identity.id).unwrap();
        assert!(coordinator.try_begin_background().is_err());
        assert!(recovery.reconciled());
        drop(recovery);
        drop(coordinator.begin().unwrap());
        assert!(coordinator.recover_dsp_pending(record.identity.id).is_err());
    }
    #[test]
    fn unresolved_recovery_drop_does_not_clear_the_pending_request() {
        let coordinator = Coordinator::new();
        let record = Record::<()>::new(Kind::Prepare, None, None);
        let tx = coordinator.begin().unwrap();
        coordinator.register_dsp_pending(&tx, record.clone()).unwrap();
        drop(tx);
        record.disconnected();
        let recovery = coordinator.recover_dsp_pending(record.identity.id).unwrap();
        assert!(!recovery.reconciled());
        drop(recovery);
        assert!(coordinator.begin().is_err());
        assert!(coordinator.recover_dsp_pending(record.identity.id).is_ok());
    }
    #[test]
    fn record_can_complete_while_lexical_transaction_is_owned_elsewhere() {
        let coordinator = Coordinator::new();
        let record = Record::<()>::new(Kind::Apply, Some(7), None);
        let tx = coordinator.begin().unwrap();
        coordinator.register_dsp_pending(&tx, record.clone()).unwrap();
        let worker_record = record.clone();
        std::thread::spawn(move || { worker_record.running(); worker_record.finish(Ok(()), false); }).join().unwrap();
        assert_eq!(record.result(), Some(Ok(())));
        drop(tx);
        let recovery = coordinator.recover_dsp_pending(record.identity.id).unwrap();
        assert!(recovery.reconciled());
    }
    #[test]
    fn wrong_coordinator_and_shutdown_cannot_obtain_recovery_admission() {
        let coordinator = Coordinator::new();
        let other = Coordinator::new();
        let tx = other.begin().unwrap();
        let record = Record::<()>::new(Kind::Stop, Some(7), None);
        assert!(coordinator.register_dsp_pending(&tx, record.clone()).is_err());
        drop(tx);
        let tx = coordinator.begin().unwrap();
        coordinator.register_dsp_pending(&tx, record.clone()).unwrap();
        drop(tx);
        coordinator.request_shutdown(|| {});
        assert!(coordinator.recover_dsp_pending(record.identity.id).is_err());
    }
    #[test]
    fn mismatched_transition_identity_cannot_register_a_pending_request() {
        let coordinator = Coordinator::new();
        let tx = coordinator.begin().unwrap();
        let record = Record::<()>::new(Kind::Commit, Some(7), Some(999));
        assert!(coordinator.register_dsp_pending(&tx, record).is_err());
    }
    #[test]
    fn safely_not_started_records_release_the_barrier_and_references() {
        let coordinator = Coordinator::new();
        let tx = coordinator.begin().unwrap();
        let record = Record::<()>::new(Kind::Prepare, None, None);
        let weak = Arc::downgrade(&record);
        coordinator.register_dsp_pending(&tx, record.clone()).unwrap();
        record.finish(Err(Error::Busy), true);
        assert!(record.resolved());
        drop(record); drop(tx);
        drop(coordinator.begin().unwrap());
        assert!(weak.upgrade().is_none());
    }
}

#[cfg(test)]
mod dsp_shutdown_tests {
 use super::*;
 use crate::shared_dsp::request::{Record,Kind,Pending};
 #[test]fn shutdown_resolves_effects_only_after_full_cleanup_without_ordinary_recovery(){
  let state=Coordinator::new();let record=Record::<()>::new(Kind::Commit,Some(1),None);
  let tx=state.begin().unwrap();state.register_dsp_pending(&tx,record.clone()).unwrap();drop(tx);record.disconnected();
  state.request_shutdown(||{});assert!(state.recover_dsp_pending(record.identity.id).is_err());
  let shutdown=state.wait_for_idle();assert!(!state.reconcile_dsp_shutdown(&shutdown,crate::shutdown_attempt::Evidence::default()));assert!(!record.resolved());
  let proof=crate::shutdown_attempt::Evidence{mpd_stopped:true,fifo_released:true,dsp_stopped:true,artifacts_removed:true,residual:false,other_confirmed:true};
  assert!(state.reconcile_dsp_shutdown(&shutdown,proof));assert!(record.resolved());assert!(record.result().is_none());
  drop(shutdown);assert!(state.begin().is_err());
 }
}

#[cfg(test)]
mod dsp_route_owner_tests{
 use super::*;
 use crate::shared_dsp::request::{Record,Kind};
 #[test]
 fn old_route_handle_cannot_register_under_a_new_lexical_transaction(){
  let coordinator=Arc::new(Coordinator::new());let mut owner=coordinator.begin().unwrap();
  let route=AudioRoute{destination:crate::audio_route::AudioDestination::SystemDefault,access:crate::audio_route::AudioAccess::Shared,processing:crate::audio_route::AudioProcessing::Equalizer};
  let id=owner.begin_audio_transition(route,AudioTransitionKind::Equalizer).unwrap();
  let handle=coordinator.audio_transition_handle(id);owner.mark_audio_transition_uncertain();drop(owner);
  let _new_owner=coordinator.begin().unwrap();
  assert!(handle.register_dsp(Record::<()>::new(Kind::Commit,Some(23),Some(id))).is_err());
  assert!(coordinator.pending_dsp().is_none());
 }
 #[test]
 fn exact_live_route_owner_registers_before_enqueue_and_rejects_wrong_transition(){
  let coordinator=Arc::new(Coordinator::new());let mut owner=coordinator.begin().unwrap();
  let route=AudioRoute{destination:crate::audio_route::AudioDestination::SystemDefault,access:crate::audio_route::AudioAccess::Shared,processing:crate::audio_route::AudioProcessing::Equalizer};
  let id=owner.begin_audio_transition(route,AudioTransitionKind::Equalizer).unwrap();let handle=coordinator.audio_transition_handle(id);
  assert!(handle.register_dsp(Record::<()>::new(Kind::Commit,Some(23),Some(id+1))).is_err());
  let record=Record::<()>::new(Kind::Commit,Some(23),Some(id));handle.register_dsp(record.clone()).unwrap();
  assert_eq!(coordinator.pending_dsp().unwrap().id(),record.identity.id);drop(owner);assert!(coordinator.begin().is_err());
 }
}
