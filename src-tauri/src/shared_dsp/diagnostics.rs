//! Private diagnostics for the audio mode changes and the integrated EQ path.
//! The step-by-step trace is opt-in. A failed change is always recorded, in every
//! build, as one `audio_mode.failed` row, and a Shared EQ that stops by itself as one
//! `audio_mode.dsp_failed` row. Records only fixed stage/reason labels and explicitly
//! sanitized summaries.
use serde_json::{json, Value};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, SyncSender},
        Mutex, OnceLock, RwLock,
    },
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

const LOG_NAME: &str = "eq-activation-diagnostics.jsonl";
const MAX_LOG_BYTES: u64 = 4 * 1024 * 1024;
static NEXT_TRACE: AtomicU64 = AtomicU64::new(1);
static NEXT_EVENT: AtomicU64 = AtomicU64::new(1);
static ACTIVE_TRACE: AtomicU64 = AtomicU64::new(0);
static FORCED_AUDIO_MODE_TRACE: AtomicU64 = AtomicU64::new(0);
static RUN_ID: OnceLock<String> = OnceLock::new();
static ACTIVE_STARTED: OnceLock<Mutex<Option<std::time::Instant>>> = OnceLock::new();
static WRITE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static WRITER: OnceLock<Option<SyncSender<Vec<u8>>>> = OnceLock::new();
static PROFILE_LOG_DIRECTORY: OnceLock<RwLock<Option<std::path::PathBuf>>> = OnceLock::new();
static LAST_GRAPH_EVENT: OnceLock<Mutex<Option<(u64, &'static str, std::time::Instant)>>> =
    OnceLock::new();

/// Where the change in progress is, kept in memory even when no trace is written, so
/// that a failure can say at which step it happened and which node was missing.
#[derive(Default)]
struct Progress {
    stage: Option<&'static str>,
    /// The first step that failed; the rollback that follows must not replace it.
    failed: Option<&'static str>,
    node: Option<Value>,
}
static PROGRESS: Mutex<Progress> = Mutex::new(Progress { stage: None, failed: None, node: None });
/// What the last Shared EQ failure was about. It outlives the attempt: the DSP keeps
/// the error, and later changes can be refused because of it.
static LAST_DSP_FAILURE: Mutex<Option<Value>> = Mutex::new(None);

fn progress() -> std::sync::MutexGuard<'static, Progress> {
    PROGRESS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Marks the step without writing anything.
pub(crate) fn at_stage(stage: &'static str) {
    progress().stage = Some(stage);
}

impl Progress {
    fn note(&mut self, stage: &'static str, outcome: &'static str) {
        match outcome {
            "started" => self.stage = Some(stage),
            "error" | "timeout" if self.failed.is_none() => self.failed = Some(stage),
            _ => {}
        }
    }
}

/// The node a graph reason is about, without its name: the name carries the brand and
/// can carry a serial number or a Bluetooth address.
fn missing_node(reason: &'static str, target: Option<&str>, sinks: usize) -> Option<Value> {
    let role = match reason {
        "default_sink_target_missing" => "default_output",
        "default_sink_missing" => "any_output",
        "selected_sink_missing" | "selected_sink_missing_before_connect" => "output_in_use",
        "owned_stream_missing" | "owned_stream_missing_before_connect"
        | "owned_stream_node_missing" => "equalizer_stream",
        _ => return None,
    };
    let bus = target.map(|name| {
        let name = name.strip_prefix("alsa_output.").unwrap_or(name);
        [("usb-", "usb"), ("pci-", "pci"), ("platform-", "platform"), ("bluez_", "bluetooth"),
            ("raop_", "network"), ("sonante_eq_", "sonante")]
            .iter().find(|(prefix, _)| name.starts_with(prefix)).map_or("other", |(_, bus)| *bus)
    });
    Some(json!({"role": role, "reason": reason, "bus": bus, "outputs_present": sinks}))
}

/// Remembers which node the graph did not have. Written only if the change fails.
pub(crate) fn node_absent(reason: &'static str, target: Option<&str>, sinks: usize) {
    if let Some(node) = missing_node(reason, target, sinks) {
        progress().node = Some(node);
    }
}

fn concerns_a_node(code: &str) -> bool {
    matches!(code, "node_missing" | "sink_unavailable" | "runtime_start_failed")
}

/// The Shared EQ stopped by itself. Always recorded: this is also what makes the next
/// changes fail when the DSP keeps the error.
pub(crate) fn dsp_failed(error: super::Error) {
    let code = safe_error_code(&error.to_string());
    let node = if concerns_a_node(code) { progress().node.take() } else { None };
    let details = json!({"cause": code, "node": node});
    *LAST_DSP_FAILURE.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(details.clone());
    emit_always(ACTIVE_TRACE.load(Ordering::Acquire), "audio_mode.dsp_failed", None, details);
}

/// Fixed messages, in Portuguese, that a mode change can return instead of a code.
const MESSAGES: &[(&str, &str)] = &[
    ("O estado do DSP não corresponde à rota de origem", "dsp_state_does_not_match_route"),
    ("A rota EQ de origem não está confirmada", "eq_route_unconfirmed"),
    ("A rota de áudio atual não está confirmada", "current_route_unconfirmed"),
    ("O supervisor não confirmou a rota de origem", "origin_route_unconfirmed"),
    ("A observação da rota de origem é inválida", "origin_route_invalid"),
    ("A rota de origem não é válida", "origin_route_invalid"),
    ("A rota de destino não é válida", "destination_route_invalid"),
    ("A rota de áudio solicitada é inválida", "destination_route_invalid"),
    ("A reserva de reprodução da transição não está disponível", "playback_reservation_missing"),
    ("A sessão já possui uma reserva de reprodução", "playback_reservation_duplicated"),
    ("A sessão não pertence à admissão da transição", "transition_admission_mismatch"),
    ("A operação de áudio não pode ser admitida", "transition_not_admitted"),
    ("Uma transição de áudio já está associada a esta operação", "transition_already_admitted"),
    ("Coordenador de áudio indisponível", "coordinator_unavailable"),
    ("Controle de Save indisponível", "coordinator_unavailable"),
    ("Playback unavailable", "audio_state_unavailable"),
    ("A aplicação está sendo encerrada", "application_closing"),
    ("A fila ainda está sendo restaurada no MPD", "queue_still_restoring"),
    ("A fila mudou durante a preparação da troca de saída", "queue_changed"),
    ("A fila do MPD mudou durante a captura de rollback", "queue_changed"),
    ("A fila não pôde ser restaurada no MPD", "queue_restore_failed"),
    ("Biblioteca local em atualização no MPD", "library_updating"),
    ("Cursor de retomada inválido para a fila atual", "playback_cursor_invalid"),
    ("Status MPD", "mpd_status_invalid"),
    ("Snapshot do MPD", "mpd_status_invalid"),
    ("Handshake inválido", "mpd_handshake_invalid"),
    ("O caminho do FIFO do analyzer", "analyzer_fifo_path_invalid"),
    ("O MPD recusou o comando", "mpd_command_refused"),
    ("Runtime MPD Direct do pacote não corresponde", "runtime_hash_mismatch"),
    ("O motor MPD EQ não corresponde", "runtime_hash_mismatch"),
    ("O motor MPD experimental não corresponde", "runtime_hash_mismatch"),
    ("Motor MPD experimental indisponível", "mpd_runtime_unavailable"),
    ("Runtime MPD privado não foi selecionado", "mpd_runtime_unavailable"),
    ("Não foi possível conferir a identidade do MPD", "identity_unverified"),
    ("O socket do MPD já está em uso", "socket_in_use_uncontrolled"),
    ("Falha ao executar o processo do MPD", "spawn_failed"),
    ("Falha ao encerrar a instância anterior do MPD", "previous_stop_failed"),
    ("Falha ao consultar término do processo MPD", "previous_stop_failed"),
    ("Falha ao ler config.json", "configuration_unavailable"),
    ("Falha ao persistir configuração", "configuration_not_saved"),
    ("Falha ao iniciar nova saída", "output_start_failed"),
    ("Falha ao restaurar reprodução", "playback_restore_failed"),
    ("Falha ao preparar troca de saída", "output_prepare_failed"),
    ("Falha ao confirmar a aquisição Direct", "direct_acquisition_unconfirmed"),
];

/// The application's own codes, all written in capitals: `AUDIO_TRANSITION_...`.
fn own_code(error: &str) -> Option<String> {
    const FAMILIES: &[&str] = &["EQ", "AUDIO", "DSP", "ALSA", "MPD", "SONANTE", "REMOTE", "PLAYBACK",
        "OUTPUT", "QUEUE", "MANAGED", "LIBRARY", "CONFIG", "DIRECT", "INTERFACE", "LOCAL", "SOURCE",
        "STARTUP", "SQLITE", "SACD", "CUE", "RADIO", "UPNP", "SHARED", "NULL", "FIRST", "HEADPHONES"];
    let words = || error.split([':', ';', ' ', '.']);
    // The DSP writes its own as `EQ_GraphInvalid`.
    if let Some(known) = words().map(safe_error_code).find(|code| *code != "unclassified") {
        return Some(known.to_owned());
    }
    let codes = words().filter(|word| {
        (5..=80).contains(&word.len())
            && word.bytes().all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
            && word.split_once('_').is_some_and(|(family, _)| FAMILIES.contains(&family))
    });
    // The first code is the cause, except for the wrapper that only says "not admitted".
    let code = codes.clone().find(|code| *code != "DIRECT_PLAY_NOT_ADMITTED").or_else(|| codes.clone().next())?;
    Some(code.to_ascii_lowercase())
}

/// The specific cause of a failure. It never returns "unclassified": a message nobody
/// listed becomes `unlisted_<id>`, where the id is a digest that finds the message in
/// the source code without writing its text, which could carry a path or a title.
pub(crate) fn failure_cause(error: &str) -> String {
    let known = safe_error_code(error);
    if known != "unclassified" {
        return known.to_owned();
    }
    if let Some(code) = own_code(error) {
        return code;
    }
    if let Some((_, cause)) = MESSAGES.iter().find(|(text, _)| error.contains(text)) {
        return (*cause).to_owned();
    }
    use sha2::Digest;
    let digest = format!("{:x}", sha2::Sha256::digest(error.as_bytes()));
    format!("unlisted_{}", &digest[..12])
}

fn failure_details(progress: &Progress, requested: &str, error: &str, dsp: Option<&super::Snapshot>, last_dsp: Option<Value>) -> Value {
    let cause = failure_cause(error);
    let node = progress.node.clone().filter(|_| concerns_a_node(&cause));
    let kept = dsp.and_then(|dsp| dsp.error);
    json!({
        "requested_mode": requested,
        "stage": progress.failed.or(progress.stage).unwrap_or("before_first_step"),
        "cause": cause,
        "error_hint": crate::diagnostics::error_summary(error),
        "node": node,
        // The DSP can still hold the error of an earlier failure and refuse this change.
        "dsp_phase": dsp.map(|dsp| dsp.phase),
        "dsp_kept_error": kept.map(|error| safe_error_code(&error.to_string())),
        "dsp_kept_failure": last_dsp.filter(|_| kept.is_some()),
    })
}

fn enabled() -> bool {
    enabled_for(std::env::var("SONANTE_EQ_DIAGNOSTICS").ok().as_deref())
}

fn enabled_for(value: Option<&str>) -> bool {
    value == Some("1")
}

pub(crate) fn is_enabled() -> bool {
    enabled()
}

/// Bind diagnostics to the profile selected by the application bootstrap.
/// The experimental package's XDG environment is intentionally private, but
/// using the resolved root directly also avoids depending on process-global
/// XDG state after startup.
pub(crate) fn set_experimental_profile_root(root: &std::path::Path) {
    let directory = resolve_log_directory(Some(root), || Err("normal profile not requested".to_owned()))
        .expect("experimental profile root always resolves");
    *PROFILE_LOG_DIRECTORY
        .get_or_init(|| RwLock::new(None))
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(directory);
}

pub(crate) fn diagnostic_directory() -> Result<std::path::PathBuf, &'static str> {
    let directory = if let Some(directory) = PROFILE_LOG_DIRECTORY
        .get_or_init(|| RwLock::new(None))
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
    {
        directory
    } else {
        resolve_log_directory(None, crate::persistence::ensure_sonante_config_dir)
            .map_err(|_| "profile_unavailable")?
    };
    ensure_private_log_directory(&directory)?;
    Ok(directory)
}

fn resolve_log_directory<F>(
    experimental_root: Option<&std::path::Path>,
    normal_directory: F,
) -> Result<std::path::PathBuf, String>
where
    F: FnOnce() -> Result<std::path::PathBuf, String>,
{
    let profile = match experimental_root {
        Some(root) => root.to_path_buf(),
        None => normal_directory()?,
    };
    Ok(profile.join("logs"))
}

fn ensure_private_log_directory(directory: &std::path::Path) -> Result<(), &'static str> {
    let profile = directory.parent().ok_or("profile_path_invalid")?;
    let profile_metadata = fs::symlink_metadata(profile).map_err(|_| "profile_unavailable")?;
    if !profile_metadata.is_dir()
        || profile_metadata.file_type().is_symlink()
        || profile_metadata.uid() != unsafe { libc::geteuid() }
        || profile_metadata.mode() & 0o077 != 0
    {
        return Err("profile_not_private");
    }

    let mut created = false;
    match fs::symlink_metadata(directory) {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let mut builder = fs::DirBuilder::new();
            builder.mode(0o700);
            match builder.create(directory) {
                Ok(()) => created = true,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(_) => return Err("log_directory_create_failed"),
            }
        }
        Err(_) => return Err("log_directory_unavailable"),
    }

    if created {
        fs::set_permissions(directory, fs::Permissions::from_mode(0o700))
            .map_err(|_| "log_directory_permissions_failed")?;
    }
    let metadata = fs::symlink_metadata(directory).map_err(|_| "log_directory_unavailable")?;
    if !metadata.is_dir()
        || metadata.file_type().is_symlink()
        || metadata.uid() != unsafe { libc::geteuid() }
        || metadata.mode() & 0o777 != 0o700
    {
        return Err("log_directory_not_private");
    }
    Ok(())
}

pub(crate) struct Attempt {
    id: u64,
    started: std::time::Instant,
    active: bool,
    operation: &'static str,
    forced: bool,
}

impl Attempt {
    pub(crate) fn begin() -> Self {
        Self::begin_named("activation", "activation.received", false)
    }

    /// Coordinated mode transitions are initiated only by the local
    /// homologation control in the experimental package. Keep their
    /// stage trace available in that package without requiring an extra
    /// environment variable from the maintainer. The normal build remains
    /// opt-in through SONANTE_EQ_DIAGNOSTICS.
    pub(crate) fn begin_audio_mode() -> Self {
        Self::begin_named("audio_mode", "audio_mode.received", true)
    }

    /// Direct or Shared chosen by saving the output.
    pub(crate) fn begin_output() -> Self {
        Self::begin_named("output", "output.received", false)
    }

    fn begin_named(
        operation: &'static str,
        start_stage: &'static str,
        force_for_homologation: bool,
    ) -> Self {
        let id = NEXT_TRACE.fetch_add(1, Ordering::Relaxed).max(1);
        *progress() = Progress::default();
        let forced = force_for_homologation && cfg!(feature = "homologation-package");
        let active = enabled() || forced;
        if active {
            ACTIVE_TRACE.store(id, Ordering::Release);
            if forced {
                FORCED_AUDIO_MODE_TRACE.store(id, Ordering::Release);
            }
            *ACTIVE_STARTED
                .get_or_init(|| Mutex::new(None))
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                Some(std::time::Instant::now());
            emit_for(id, start_stage, "ok", Some(0), json!({}));
        }
        Self {
            id,
            started: std::time::Instant::now(),
            active,
            operation,
            forced,
        }
    }

    pub(crate) fn event(
        &self,
        stage: &'static str,
        outcome: &'static str,
        elapsed_ms: Option<u128>,
        details: Value,
    ) {
        if self.active {
            emit_for(self.id, stage, outcome, elapsed_ms, details);
        }
    }

    /// Writes why the change failed. Always, with or without a trace.
    pub(crate) fn failed(&self, requested: &str, error: &str, dsp: Option<&super::Snapshot>) {
        let last_dsp = LAST_DSP_FAILURE.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let details = failure_details(&progress(), requested, error, dsp, last_dsp);
        emit_always(self.id, "audio_mode.failed", Some(self.started.elapsed().as_millis()), details);
    }

    pub(crate) fn finish(&mut self, outcome: &'static str, code: &str) {
        if !self.active {
            return;
        }
        let stage = match self.operation {
            "audio_mode" => "audio_mode.finished",
            "output" => "output.finished",
            _ => "activation.finished",
        };
        self.event(
            stage,
            outcome,
            Some(self.started.elapsed().as_millis()),
            json!({"code": code}),
        );
        if self.forced {
            let _ = FORCED_AUDIO_MODE_TRACE.compare_exchange(
                self.id,
                0,
                Ordering::AcqRel,
                Ordering::Acquire,
            );
        }
        // Keep the trace active after the command returns so later health,
        // rollback, and owned-process cleanup events remain correlated.
        self.active = false;
    }
}

impl Drop for Attempt {
    fn drop(&mut self) {
        if self.active {
            self.finish("interrupted", "activation_returned_early");
        }
    }
}

pub(crate) fn event(
    stage: &'static str,
    outcome: &'static str,
    elapsed_ms: Option<u128>,
    details: Value,
) {
    progress().note(stage, outcome);
    let trace = ACTIVE_TRACE.load(Ordering::Acquire);
    let forced_audio_mode_event = FORCED_AUDIO_MODE_TRACE.load(Ordering::Acquire) == trace
        && (stage.starts_with("audio_mode.")
            || matches!(
            stage,
            "audio_mode.received"
                | "mpd.eq_runtime_validation"
                | "mpd.eq_config_generated"
                | "mpd.eq_process_start"
                | "mpd.eq_output_start"
                | "fifo.mpd_validation"
                | "fifo.camilla_prepare"
                | "camilla.runtime_validation"
        ));
    if trace != 0 && (enabled() || forced_audio_mode_event) {
        emit_for(trace, stage, outcome, elapsed_ms, details);
    }
}

pub(crate) fn safe_error_code(error: &str) -> &'static str {
    match error {
        "EQ_GraphInvalid" => "graph_invalid",
        "EQ_NodeMissing" => "node_missing",
        "EQ_SinkUnavailable" => "sink_unavailable",
        "EQ_Busy" => "dsp_busy",
        "EQ_RollbackFailed" => "dsp_rollback_failed",
        "EQ_ComparisonStale" => "comparison_stale",
        "EQ_ComparisonInterrupted" => "comparison_interrupted",
        "EQ_ComparisonUnavailable" => "comparison_unavailable",
        "EQ_TrialEnded" => "headphone_trial_ended",
        "EQ_TrialNotPlaying" => "headphone_trial_not_playing",
        "EQ_RuntimeMissing" | "SONANTE_RUNTIME_MISSING" => "runtime_missing",
        "EQ_RuntimeUntrusted" | "SONANTE_RUNTIME_UNTRUSTED" => "runtime_untrusted",
        "EQ_CAMILLA_RUNTIME_MISSING" => "camilla_runtime_missing",
        "EQ_CAMILLA_RUNTIME_UNTRUSTED" => "camilla_runtime_untrusted",
        "EQ_CAMILLA_RUNTIME_UNAVAILABLE" => "camilla_runtime_unavailable",
        "EQ_MPD_RUNTIME_MISSING" => "mpd_runtime_missing",
        "EQ_MPD_RUNTIME_UNAVAILABLE" => "mpd_runtime_unavailable",
        "EQ_RuntimeStartFailed" => "runtime_start_failed",
        "EQ_RuntimeExited" => "runtime_exited",
        "EQ_ControlFailed" => "control_failed",
        "EQ_ApplyFailed" => "apply_failed",
        "EQ_APPLY_FAILED" => "apply_failed",
        "EQ_PipeWireUnavailable" => "pipewire_unavailable",
        "EQ_PULSEAUDIO_UNSUPPORTED" => "pulseaudio_unsupported",
        "EQ_Cancelled" | "EQ_CANCELLED" => "cancelled",
        "EQ_SUPERSEDED" | "EQ_STARTUP_RESTORE_SUPERSEDED" => "superseded",
        "EQ_CleanupFailed" => "cleanup_failed",
        "EQ_STOP_FAILED" => "dsp_stop_failed",
        "EQ_SWITCH_FAILED" => "switch_failed",
        "EQ_POSITION_NOT_RESTORED" => "playback_position_unconfirmed",
        "EQ_RESUME_UNCONFIRMED" | "AUDIO_TRANSITION_RESUME_NOT_CONFIRMED" => "playback_resume_unconfirmed",
        "EQ_RESTORE_REQUIRED" => "eq_restore_required",
        "EQ_RUNTIME_UNCONFIRMED" => "runtime_unconfirmed",
        "EQ_BYPASS_LEVEL_RETURN_CONFIRMATION_REQUIRED" => "bypass_confirmation_required",
        "EQ_ContinuityLost" => "continuity_lost",
        "EQ_SHARED_ONLY" => "not_shared_route",
        "EQ_AVAILABILITY_UNCONFIRMED" => "availability_unconfirmed",
        "EQ_RUNTIME_UNAVAILABLE" => "runtime_unavailable",
        "EQ_CONFIG_UNAVAILABLE" => "configuration_unavailable",
        "EQ_QUEUE_UNAVAILABLE" => "queue_unavailable",
        "EQ_ANALYZER_UNAVAILABLE" => "analyzer_unavailable",
        "EQ_PRESET_REQUIRED" => "preset_required",
        "EQ_PRESET_INVALID" => "preset_invalid",
        "EQ_UNSAFE_HEADROOM" => "headroom_rejected",
        "EQ_STORE_UNAVAILABLE" | "EQ_STORE_UNAVAILABLE_PRESERVED" => "eq_store_unavailable",
        "EQ_STORE_WRITE_UNCONFIRMED" => "store_write_unconfirmed",
        "EQ_LIBRARY_UNAVAILABLE" => "library_unavailable",
        "EQ_PIPE_UNSAFE" => "pipe_unsafe",
        "EQ_PIPE_UNAVAILABLE" => "pipe_unavailable",
        "MPD_STARTUP_PROBE_TIMEOUT" => "mpd_probe_timeout",
        "MPD_STARTUP_PROBE_UNCONFIRMED" => "mpd_probe_unconfirmed",
        "MPD_STARTUP_PROBE_CLEANUP_UNCONFIRMED" => "mpd_cleanup_unconfirmed",
        "AUDIO_TRANSITION_CANNOT_PRESERVE_MUTE_ON_SHARED_OUTPUT"
        | "AUDIO_TRANSITION_MUTE_UNCONFIRMED" => "playback_mute_unconfirmed",
        "AUDIO_TRANSITION_RESUME_INVALID" => "playback_cursor_invalid",
        "AUDIO_TRANSITION_QUEUE_RESTORE_UNCONFIRMED" => "queue_restore_unconfirmed",
        "AUDIO_TRANSITION_QUEUE_NOT_STOPPED" => "queue_restore_not_stopped",
        "PLAYBACK_QUEUE_UNCERTAIN" => "queue_uncertain",
        "EQ_AUDIO_UNAVAILABLE" => "audio_state_unavailable",
        "EQ_SUPERVISOR_UNAVAILABLE" => "supervisor_unavailable",
        _ => "unclassified",
    }
}

/// Graph checks can run every few milliseconds while PipeWire publishes links.
/// Keep the first failure and periodic snapshots, without flooding the profile.
pub(crate) fn graph_event(reason: &'static str, details: Value) {
    if !enabled() {
        return;
    }
    let trace = ACTIVE_TRACE.load(Ordering::Acquire);
    if trace == 0 {
        return;
    }
    let lock = LAST_GRAPH_EVENT.get_or_init(|| Mutex::new(None));
    let now = std::time::Instant::now();
    let mut last = lock
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let should_emit = last.as_ref().is_none_or(|(old_trace, old_reason, at)| {
        *old_trace != trace || *old_reason != reason || now.duration_since(*at).as_millis() >= 500
    });
    if should_emit {
        *last = Some((trace, reason, now));
        emit_for(
            trace,
            "pipewire.graph_check",
            "error",
            None,
            json!({"reason": reason, "snapshot": details}),
        );
    }
}

fn emit_for(trace: u64, stage: &'static str, outcome: &'static str, elapsed_ms: Option<u128>, details: Value) {
    write_row(trace, stage, outcome, elapsed_ms, details, false);
}

fn emit_always(trace: u64, stage: &'static str, elapsed_ms: Option<u128>, details: Value) {
    write_row(trace, stage, "error", elapsed_ms, details, true);
}

fn write_row(
    trace: u64,
    stage: &'static str,
    outcome: &'static str,
    elapsed_ms: Option<u128>,
    details: Value,
    must_be_kept: bool,
) {
    // Tests that make the DSP fail must never write in the profile of who runs them.
    #[cfg(test)]
    if PROFILE_LOG_DIRECTORY.get().is_none() { return; }
    let lock = WRITE_LOCK.get_or_init(|| Mutex::new(()));
    let _guard = lock
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let since_start_ms = if ACTIVE_TRACE.load(Ordering::Acquire) == trace {
        ACTIVE_STARTED
            .get_or_init(|| Mutex::new(None))
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .map(|started| started.elapsed().as_millis())
    } else {
        None
    };
    let row = json!({
        "run": RUN_ID.get_or_init(|| format!("{}-{}", unsafe { libc::getpid() }, SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis())),
        "timestamp_ms": SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis(),
        "event": NEXT_EVENT.fetch_add(1, Ordering::Relaxed),
        "trace": trace,
        "stage": stage,
        "outcome": outcome,
        "elapsed_ms": elapsed_ms,
        "since_start_ms": since_start_ms,
        "details": details,
    });
    let Ok(mut bytes) = serde_json::to_vec(&row) else {
        return;
    };
    bytes.push(b'\n');

    let Some(writer) = WRITER.get_or_init(start_writer).as_ref() else {
        return;
    };
    // A full or disconnected writer drops a trace row; neither condition can
    // block the caller or change the audio operation. A failure row waits for its
    // place on another thread instead.
    if let Err(mpsc::TrySendError::Full(bytes)) = writer.try_send(bytes) {
        if must_be_kept {
            let writer = writer.clone();
            let _ = thread::Builder::new().name("sonante-eq-diagnostics-late".into())
                .spawn(move || { let _ = writer.send(bytes); });
        }
    }
}

/// The limit stays the same. A full log loses its older half, so that it can keep
/// recording; `append_private` has just checked that the file is ours and private.
fn append_within_limit(path: &std::path::Path, bytes: &[u8], limit: u64) -> Result<(), &'static str> {
    match append_limited(path, bytes, limit) {
        Err("size_limit") => {}
        result => return result,
    }
    let log = fs::read(path).map_err(|_| "compact_read_failed")?;
    let half = log.len().saturating_sub(usize::try_from(limit / 2).unwrap_or(usize::MAX));
    let keep = log[half..].iter().position(|byte| *byte == b'\n').map_or(&[][..], |end| &log[half + end + 1..]);
    let parent = path.parent().ok_or("profile_path_invalid")?;
    let mut fresh = tempfile::Builder::new().prefix(".eq-diagnostics-").tempfile_in(parent)
        .map_err(|_| "compact_create_failed")?;
    fresh.write_all(keep).and_then(|_| fresh.as_file().sync_data()).map_err(|_| "compact_write_failed")?;
    fresh.persist(path).map_err(|_| "compact_replace_failed")?;
    append_limited(path, bytes, limit)
}

fn start_writer() -> Option<SyncSender<Vec<u8>>> {
    let (sender, receiver) = mpsc::sync_channel::<Vec<u8>>(128);
    let writer = thread::Builder::new()
        .name("sonante-eq-diagnostics".into())
        .spawn(move || {
            while let Ok(bytes) = receiver.recv() {
                let result = diagnostic_directory()
                    .map(|directory| directory.join(LOG_NAME))
                    .and_then(|path| append_within_limit(&path, &bytes, MAX_LOG_BYTES));
                if let Err(reason) = result {
                    eprintln!("[EQ-Diagnostics] log_write={reason}");
                }
            }
        });
    match writer {
        Ok(_) => Some(sender),
        Err(_) => {
            eprintln!("[EQ-Diagnostics] writer_start=failed");
            None
        }
    }
}

pub(crate) fn append_private(path: &std::path::Path, bytes: &[u8]) -> Result<(), &'static str> {
    append_limited(path, bytes, MAX_LOG_BYTES)
}

fn append_limited(path: &std::path::Path, bytes: &[u8], limit: u64) -> Result<(), &'static str> {
    let parent = path.parent().ok_or("profile_path_invalid")?;
    let parent_meta = fs::symlink_metadata(parent).map_err(|_| "profile_unavailable")?;
    if !parent_meta.is_dir()
        || parent_meta.file_type().is_symlink()
        || parent_meta.uid() != unsafe { libc::geteuid() }
        || parent_meta.mode() & 0o077 != 0
    {
        return Err("profile_not_private");
    }
    let mut options = OpenOptions::new();
    options
        .create(true)
        .append(true)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK);
    let mut file = options.open(path).map_err(|_| "open_failed")?;
    let metadata = file.metadata().map_err(|_| "metadata_failed")?;
    if !metadata.is_file() || metadata.uid() != unsafe { libc::geteuid() } || metadata.nlink() != 1
    {
        return Err("unsafe_file");
    }
    if metadata.len().saturating_add(bytes.len() as u64) > limit {
        return Err("size_limit");
    }
    if metadata.mode() & 0o777 != 0o600 {
        file.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|_| "permissions_failed")?;
    }
    let path_meta = fs::symlink_metadata(path).map_err(|_| "path_recheck_failed")?;
    let file_meta = file.metadata().map_err(|_| "metadata_recheck_failed")?;
    if path_meta.file_type().is_symlink()
        || !path_meta.is_file()
        || (path_meta.dev(), path_meta.ino()) != (file_meta.dev(), file_meta.ino())
        || file_meta.uid() != unsafe { libc::geteuid() }
        || file_meta.nlink() != 1
        || file_meta.mode() & 0o777 != 0o600
    {
        return Err("file_changed");
    }
    file.write_all(&bytes)
        .and_then(|_| file.sync_data())
        .map_err(|_| "write_failed")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outcome_labels_and_trace_are_fixed_and_drop_finishes_attempt() {
        assert_eq!(LOG_NAME, "eq-activation-diagnostics.jsonl");
        let first = NEXT_TRACE.fetch_add(1, Ordering::Relaxed);
        let second = NEXT_TRACE.fetch_add(1, Ordering::Relaxed);
        assert!(second > first);
        assert_eq!(safe_error_code("EQ_GraphInvalid"), "graph_invalid");
        assert_eq!(safe_error_code("EQ_AVAILABILITY_UNCONFIRMED"), "availability_unconfirmed");
        assert_eq!(safe_error_code("EQ_RUNTIME_UNAVAILABLE"), "runtime_unavailable");
        assert_eq!(safe_error_code("EQ_CAMILLA_RUNTIME_UNAVAILABLE"), "camilla_runtime_unavailable");
        assert_eq!(safe_error_code("EQ_POSITION_NOT_RESTORED"), "playback_position_unconfirmed");
        assert_eq!(safe_error_code("EQ_RESUME_UNCONFIRMED"), "playback_resume_unconfirmed");
        assert_eq!(safe_error_code("EQ_PULSEAUDIO_UNSUPPORTED"), "pulseaudio_unsupported");
        assert_eq!(
            safe_error_code("private path /home/user/runtime"),
            "unclassified"
        );
    }

    #[test]
    fn opt_in_policy_is_independent_of_debug_assertions() {
        assert!(!enabled_for(None));
        assert!(!enabled_for(Some("0")));
        assert!(!enabled_for(Some("true")));
        assert!(enabled_for(Some("1")));
    }

    #[test]
    fn a_failed_change_is_recorded_without_the_environment_variable() {
        assert!(!enabled());
        let temporary = tempfile::tempdir().unwrap();
        let profile = temporary.path().join("profile");
        fs::create_dir(&profile).unwrap();
        fs::set_permissions(&profile, fs::Permissions::from_mode(0o700)).unwrap();
        set_experimental_profile_root(&profile);
        let mut attempt = Attempt::begin_output();
        attempt.failed("direct", "ALSA_DIRECT_DEVICE_BUSY: o dispositivo /dev/private continua ocupado", None);
        attempt.finish("error", "output_save");
        let log = profile.join("logs").join(LOG_NAME);
        let mine = || fs::read_to_string(&log).unwrap_or_default().lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .filter(|row| row["trace"] == attempt.id).collect::<Vec<_>>();
        for _ in 0..200 {
            if !mine().is_empty() { break; }
            thread::sleep(std::time::Duration::from_millis(20));
        }
        let rows = mine();
        assert_eq!(rows.len(), 1, "one row for the failure, no step-by-step trace");
        assert_eq!((rows[0]["stage"].as_str(), rows[0]["outcome"].as_str()), (Some("audio_mode.failed"), Some("error")));
        assert_eq!(rows[0]["details"]["cause"], "alsa_direct_device_busy");
        assert_eq!(rows[0]["details"]["requested_mode"], "direct");
        assert!(!rows[0].to_string().contains("private"));
        assert_eq!(fs::symlink_metadata(&log).unwrap().mode() & 0o777, 0o600);
    }

    #[test]
    fn a_failure_says_the_first_failed_step_the_cause_and_the_missing_node_without_its_name() {
        let mut progress = Progress::default();
        progress.note("audio_mode.start_destination", "started");
        progress.note("audio_mode.eq_dsp_prepare", "started");
        progress.node = missing_node("default_sink_target_missing", Some("alsa_output.usb-Brand_DAC_SERIAL0042-00.analog-stereo"), 2);
        progress.note("audio_mode.eq_dsp_prepare", "error");
        progress.note("audio_mode.rollback.restore_origin", "started");
        progress.note("audio_mode.rollback.restore_origin", "error");
        let row = failure_details(&progress, "equalizer", "EQ_NodeMissing", None, None);
        assert_eq!(row["stage"], "audio_mode.eq_dsp_prepare");
        assert_eq!(row["cause"], "node_missing");
        assert_eq!(row["node"], json!({"role": "default_output", "reason": "default_sink_target_missing", "bus": "usb", "outputs_present": 2}));
        assert!(!row.to_string().contains("SERIAL0042") && !row.to_string().contains("Brand"));
        // A node seen missing on the way does not explain a failure about something else.
        assert_eq!(failure_details(&progress, "equalizer", "EQ_PIPE_UNSAFE", None, None)["node"], Value::Null);
        assert_eq!(missing_node("owned_stream_missing", Some("sonante_eq_0011"), 1).unwrap()["bus"], "sonante");
        assert_eq!(missing_node("default_sink_target_missing", Some("bluez_output.AA_BB_CC.1"), 0).unwrap()["bus"], "bluetooth");
        assert!(missing_node("links_present_but_inactive", None, 1).is_none());
    }

    #[test]
    fn a_change_refused_because_of_an_earlier_dsp_failure_says_so() {
        // 24/12: the DAC went away while the EQ played, and every later change was refused at once.
        let dsp = super::super::Snapshot { error: Some(super::super::Error::NodeMissing), ..Default::default() };
        let earlier = json!({"cause": "node_missing", "node": missing_node("selected_sink_missing", Some("alsa_output.usb-x"), 1)});
        let progress = Progress { stage: Some("audio_mode.origin_route_check"), ..Default::default() };
        let error = "O estado do DSP não corresponde à rota de origem.";
        let row = failure_details(&progress, "equalizer", error, Some(&dsp), Some(earlier.clone()));
        assert_eq!(row["stage"], "audio_mode.origin_route_check");
        assert_eq!(row["cause"], "dsp_state_does_not_match_route");
        assert_eq!(row["dsp_kept_error"], "node_missing");
        assert_eq!(row["dsp_kept_failure"]["node"]["role"], "output_in_use");
        // With a DSP that holds nothing, the old failure is not blamed.
        let row = failure_details(&progress, "equalizer", error, Some(&Default::default()), Some(earlier));
        assert_eq!((&row["dsp_kept_error"], &row["dsp_kept_failure"]), (&Value::Null, &Value::Null));
    }

    #[test]
    fn every_fixed_error_of_a_mode_change_has_a_specific_cause() {
        for (name, source) in [
            ("equalizer_commands", include_str!("../equalizer_commands.rs")),
            ("audio_transition", include_str!("../audio_transition.rs")),
            ("audio_transition_journal", include_str!("../audio_transition_journal.rs")),
            ("supervisor", include_str!("../supervisor.rs")),
        ] {
            let source = source.split("#[cfg(test)]\nmod ").next().unwrap();
            let mut seen = 0;
            for start in ["Err(\"", "ok_or(\"", "map_err(|_| \"", "map_err(|_|\"", "ok_or_else(|| \""] {
                for found in source.split(start).skip(1) {
                    let text = found.split('"').next().unwrap();
                    seen += 1;
                    let cause = failure_cause(text);
                    assert!(!cause.starts_with("unlisted_") && cause != "unclassified", "{name}: {text}");
                }
            }
            assert!(seen > 0, "{name}");
        }
        for error in ["EQ_Busy", "EQ_RollbackFailed", "EQ_CleanupFailed", "EQ_NodeMissing", "AUDIO_TRANSITION_MPD_UNAVAILABLE"] {
            assert!(!failure_cause(error).starts_with("unlisted_"), "{error}");
        }
        assert_eq!(failure_cause("Falha ao iniciar nova saída: ALSA_DIRECT_DEVICE_BUSY: ocupado. Estado anterior restaurado."), "alsa_direct_device_busy");
        assert_eq!(failure_cause("DIRECT_PLAY_NOT_ADMITTED:PLAYBACK_SUPERSEDED"), "playback_superseded");
        let unknown = failure_cause("Could not open /home/someone/Music/Title.flac");
        assert!(unknown.starts_with("unlisted_") && unknown.len() == 21 && !unknown.contains("someone"), "{unknown}");
    }

    #[test]
    fn a_full_log_loses_its_oldest_rows_and_never_passes_the_limit() {
        let directory = tempfile::tempdir().unwrap();
        fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let path = directory.path().join(LOG_NAME);
        let limit = 1000;
        for number in 0..200 {
            append_within_limit(&path, format!("{{\"row\":{number}}}\n").as_bytes(), limit).unwrap();
            assert!(fs::metadata(&path).unwrap().len() <= limit);
        }
        let rows = fs::read_to_string(&path).unwrap().lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap()["row"].as_u64().unwrap()).collect::<Vec<_>>();
        assert_eq!(rows, (rows[0]..200).collect::<Vec<_>>(), "whole rows, in order, up to the newest");
        assert!(rows.len() > 30);
        assert_eq!(fs::symlink_metadata(&path).unwrap().mode() & 0o777, 0o600);
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
    }

    #[test]
    fn full_diagnostic_queue_drops_events_without_waiting() {
        let (sender, _receiver) = mpsc::sync_channel(1);
        sender.try_send(vec![1]).unwrap();
        assert!(matches!(sender.try_send(vec![2]), Err(mpsc::TrySendError::Full(_))));
    }

    #[test]
    fn diagnostic_append_uses_private_mode_and_rejects_symlink_target() {
        let directory = tempfile::tempdir().unwrap();
        fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let path = directory.path().join(LOG_NAME);
        append_private(&path, b"first\n").unwrap();
        append_private(&path, b"second\n").unwrap();
        let metadata = fs::symlink_metadata(&path).unwrap();
        assert_eq!(metadata.mode() & 0o777, 0o600);
        assert_eq!(fs::read(&path).unwrap(), b"first\nsecond\n");

        let target = directory.path().join("target");
        fs::write(&target, b"do not touch").unwrap();
        let link = directory.path().join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert_eq!(append_private(&link, b"unsafe\n"), Err("open_failed"));
        assert_eq!(fs::read(target).unwrap(), b"do not touch");
    }

    #[test]
    fn normal_diagnostics_use_a_private_logs_subdirectory() {
        let temporary = tempfile::tempdir().unwrap();
        let profile = temporary.path().join("sonante");
        fs::create_dir(&profile).unwrap();
        fs::set_permissions(&profile, fs::Permissions::from_mode(0o700)).unwrap();
        let logs = resolve_log_directory(None, || Ok(profile.clone())).unwrap();
        assert_eq!(logs, profile.join("logs"));
        ensure_private_log_directory(&logs).unwrap();
        assert_eq!(fs::symlink_metadata(&logs).unwrap().mode() & 0o777, 0o700);
        append_private(&logs.join(LOG_NAME), b"fixture\n").unwrap();
        assert_eq!(fs::read(logs.join(LOG_NAME)).unwrap(), b"fixture\n");
    }

    #[test]
    fn diagnostic_log_directory_rejects_symlinks_and_group_access() {
        let temporary = tempfile::tempdir().unwrap();
        let profile = temporary.path().join("sonante");
        fs::create_dir(&profile).unwrap();
        fs::set_permissions(&profile, fs::Permissions::from_mode(0o700)).unwrap();

        let logs = profile.join("logs");
        fs::create_dir(&logs).unwrap();
        fs::set_permissions(&logs, fs::Permissions::from_mode(0o750)).unwrap();
        assert_eq!(
            ensure_private_log_directory(&logs),
            Err("log_directory_not_private")
        );
        fs::remove_dir(&logs).unwrap();

        let outside = temporary.path().join("outside");
        fs::create_dir(&outside).unwrap();
        fs::set_permissions(&outside, fs::Permissions::from_mode(0o700)).unwrap();
        std::os::unix::fs::symlink(&outside, &logs).unwrap();
        assert_eq!(
            ensure_private_log_directory(&logs),
            Err("log_directory_not_private")
        );
    }

    #[test]
    fn profile_resolution_uses_bootstrap_root_for_experimental_and_default_config_for_normal() {
        let temporary = tempfile::tempdir().unwrap();
        let experimental = temporary.path().join("sonante-experimental");
        let stable = temporary.path().join("stable-config/sonante");
        fs::create_dir_all(experimental.join("logs")).unwrap();
        fs::create_dir_all(&stable).unwrap();
        fs::set_permissions(experimental.join("logs"), fs::Permissions::from_mode(0o700)).unwrap();
        fs::set_permissions(&stable, fs::Permissions::from_mode(0o700)).unwrap();

        let resolved = resolve_log_directory(Some(&experimental), || Ok(stable.clone())).unwrap();
        assert_eq!(resolved, experimental.join("logs"));
        let selected = resolved.join(LOG_NAME);
        append_private(&selected, b"experimental\n").unwrap();
        assert_eq!(fs::read(&selected).unwrap(), b"experimental\n");
        assert!(!stable.join(LOG_NAME).exists());

        let normal_directory = resolve_log_directory(None, || Ok(stable.clone())).unwrap();
        assert_eq!(normal_directory, stable.join("logs"));
        ensure_private_log_directory(&normal_directory).unwrap();
        let normal = normal_directory.join(LOG_NAME);
        append_private(&normal, b"normal\n").unwrap();
        assert_eq!(fs::read(normal).unwrap(), b"normal\n");
    }
}
