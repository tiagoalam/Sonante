//! One bounded diagnostic row per audio-engine start attempt.
//!
//! Purpose: prove, after the fact, how long each phase of an MPD start took and why
//! it failed, without changing the start itself. Only fixed labels, numbers and the
//! engine PID are recorded: no paths, library names, URLs or free-form error text.
//! Writing is best effort and asynchronous. A full queue, an unavailable profile or
//! a write error drops the row and can never block, delay or fail an engine start.
use serde_json::{json, Value};
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::Path,
    sync::OnceLock,
    thread,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

const LOG_NAME: &str = "engine-start-diagnostics.jsonl";
const ROTATED_SUFFIX: &str = ".1";
/// A file never grows past this; one rotated generation is kept (about 1 MiB in all).
#[cfg(not(test))]
const MAX_LOG_BYTES: u64 = 512 * 1024;
const SCHEMA: u32 = 1;
/// Package version only. No commit is embedded by the build today; none is invented.
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
#[cfg(not(test))]
static NEXT_ROW: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
static RUN_ID: OnceLock<String> = OnceLock::new();
#[cfg(not(test))]
static WRITER: OnceLock<Option<std::sync::mpsc::SyncSender<Vec<u8>>>> = OnceLock::new();

/// Phase being executed; on failure it names where the start stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    Admission,
    Resolve,
    PreviousStop,
    Config,
    RuntimePrepare,
    Spawn,
    Identity,
    WaitSocket,
    WaitGreeting,
}

impl Stage {
    fn label(self) -> &'static str {
        match self {
            Stage::Admission => "admission",
            Stage::Resolve => "engine.resolve",
            Stage::PreviousStop => "previous.stop",
            Stage::Config => "config.ensure",
            Stage::RuntimePrepare => "runtime.prepare",
            Stage::Spawn => "spawn",
            Stage::Identity => "identity",
            Stage::WaitSocket => "wait.socket",
            Stage::WaitGreeting => "wait.greeting",
        }
    }
}

/// Facts collected while one start runs. Every duration is `None` until reached.
#[derive(Debug, Clone)]
pub(crate) struct StartTrace {
    started: Instant,
    stage: Stage,
    resolve_ms: Option<u64>,
    runtime_prepare_ms: Option<u64>,
    spawn_at: Option<Instant>,
    spawn_to_socket_ms: Option<u64>,
    socket_to_greeting_ms: Option<u64>,
    socket_seen_at: Option<Instant>,
    attempts: u32,
    pid: Option<u32>,
    reason: Option<&'static str>,
    last_observation: Option<&'static str>,
    cleanup_outcome: Option<&'static str>,
    early_exit: bool,
    compatibility_retry: bool,
    engine: Option<&'static str>,
    initial_admission: bool,
}

impl Default for StartTrace {
    fn default() -> Self {
        Self::new()
    }
}

/// Fixed label for a failure that did not come from the readiness wait. Known error
/// codes and fixed messages come first, then the phase that failed; `unclassified`
/// is only for a failure that matches neither. The error text is never stored.
pub(crate) fn classify_failure(stage: Stage, error: &str) -> &'static str {
    let known = crate::shared_dsp::diagnostics::safe_error_code(error);
    if known != "unclassified" {
        return known;
    }
    const FIXED: &[(&str, &str)] = &[
        ("Runtime MPD Direct do pacote não corresponde ao manifesto validado.", "runtime_hash_mismatch"),
        ("O motor MPD experimental não corresponde à compilação privada validada.", "runtime_hash_mismatch"),
        ("Não foi possível conferir a identidade do MPD.", "identity_unverified"),
        ("Tamanho inválido para o motor MPD.", "runtime_size_invalid"),
        ("SONANTE_RUNTIME_OVERRIDE_FORBIDDEN", "runtime_override_forbidden"),
        ("O socket do MPD já está em uso", "socket_in_use_uncontrolled"),
        ("Falha ao executar o processo do MPD", "spawn_failed"),
        ("Falha ao encerrar a instância anterior do MPD", "previous_stop_failed"),
    ];
    if let Some((_, label)) = FIXED.iter().find(|(text, _)| error.contains(text)) {
        return label;
    }
    match stage {
        Stage::Admission => "admission_failed",
        Stage::Resolve => "engine_resolve_failed",
        Stage::PreviousStop => "previous_stop_failed",
        Stage::Config => "config_failed",
        Stage::RuntimePrepare => "runtime_prepare_failed",
        Stage::Spawn => "spawn_failed",
        Stage::Identity => "identity_failed",
        Stage::WaitSocket | Stage::WaitGreeting => "unclassified",
    }
}

fn ms(duration: std::time::Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

impl StartTrace {
    pub(crate) fn new() -> Self {
        Self {
            started: Instant::now(),
            stage: Stage::Admission,
            resolve_ms: None,
            runtime_prepare_ms: None,
            spawn_at: None,
            spawn_to_socket_ms: None,
            socket_to_greeting_ms: None,
            socket_seen_at: None,
            attempts: 0,
            pid: None,
            reason: None,
            last_observation: None,
            cleanup_outcome: None,
            early_exit: false,
            compatibility_retry: false,
            engine: None,
            initial_admission: false,
        }
    }

    pub(crate) fn enter(&mut self, stage: Stage) {
        self.stage = stage;
    }

    pub(crate) fn resolved(&mut self, elapsed: std::time::Duration, engine: &'static str) {
        self.resolve_ms = Some(ms(elapsed));
        self.engine = Some(engine);
    }

    pub(crate) fn runtime_prepared(&mut self, elapsed: std::time::Duration) {
        self.runtime_prepare_ms = Some(ms(elapsed));
    }

    /// A new spawn attempt (the compatibility retry counts as a second one).
    pub(crate) fn spawned(&mut self, pid: u32) {
        self.attempts = self.attempts.saturating_add(1);
        self.pid = Some(pid);
        self.spawn_at = Some(Instant::now());
        self.socket_seen_at = None;
        self.spawn_to_socket_ms = None;
        self.socket_to_greeting_ms = None;
    }

    pub(crate) fn socket_seen(&mut self) {
        if self.socket_seen_at.is_none() {
            let now = Instant::now();
            self.socket_seen_at = Some(now);
            self.spawn_to_socket_ms = self.spawn_at.map(|at| ms(now.duration_since(at)));
            self.stage = Stage::WaitGreeting;
        }
    }

    pub(crate) fn greeting_ok(&mut self) {
        if let Some(seen) = self.socket_seen_at {
            self.socket_to_greeting_ms = Some(ms(seen.elapsed()));
        }
    }

    pub(crate) fn failed(
        &mut self,
        reason: &'static str,
        last_observation: Option<&'static str>,
        cleanup_outcome: Option<&'static str>,
    ) {
        self.reason = Some(reason);
        self.last_observation = last_observation;
        self.cleanup_outcome = cleanup_outcome;
    }

    pub(crate) fn note_early_exit(&mut self, early_exit: bool) {
        self.early_exit = early_exit;
    }

    pub(crate) fn note_compatibility_retry(&mut self) {
        self.compatibility_retry = true;
    }

    pub(crate) fn set_initial_admission(&mut self, initial: bool) {
        self.initial_admission = initial;
    }

    /// Render one row. `error` is the failure of a start that did not succeed; it is
    /// only classified into a fixed label and never copied into the row.
    pub(crate) fn row(
        &self,
        generation: u64,
        shared: bool,
        equalizer: bool,
        error: Option<&str>,
    ) -> Value {
        let ok = error.is_none();
        let reason = if ok {
            "ok"
        } else {
            self.reason.unwrap_or_else(|| classify_failure(self.stage, error.unwrap_or_default()))
        };
        json!({
            "schema": SCHEMA,
            "app_version": APP_VERSION,
            "kind": "engine_start",
            "generation": generation,
            "route": if shared { "shared" } else { "direct" },
            "processing": if equalizer { "equalizer" } else { "off" },
            "engine": self.engine,
            "initial_admission": self.initial_admission,
            "result": if ok { "ok" } else { "error" },
            "reason": reason,
            "failed_stage": if ok { Value::Null } else { json!(self.stage.label()) },
            "last_observation": self.last_observation,
            "cleanup_outcome": self.cleanup_outcome,
            "early_exit": self.early_exit,
            "compatibility_retry": self.compatibility_retry,
            "attempts": self.attempts,
            "pid": self.pid,
            "resolve_ms": self.resolve_ms,
            "runtime_prepare_ms": self.runtime_prepare_ms,
            "spawn_to_socket_ms": self.spawn_to_socket_ms,
            "socket_to_greeting_ms": self.socket_to_greeting_ms,
            "total_ms": ms(self.started.elapsed()),
        })
    }
}

/// Add the envelope that identifies the process and orders the rows.
fn envelope(mut row: Value, run: &str, timestamp_ms: u128, sequence: u64) -> Vec<u8> {
    if let Value::Object(map) = &mut row {
        map.insert("run".into(), json!(run));
        map.insert("timestamp_ms".into(), json!(timestamp_ms as u64));
        map.insert("event".into(), json!(sequence));
    }
    let mut bytes = serde_json::to_vec(&row).unwrap_or_default();
    bytes.push(b'\n');
    bytes
}

fn run_id() -> &'static str {
    RUN_ID.get_or_init(|| {
        format!(
            "{}-{}",
            unsafe { libc::getpid() },
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis()
        )
    })
}

/// Queue one row for the writer thread. Never blocks, never fails the caller.
/// Disabled in unit tests so they cannot write into a real user profile.
pub(crate) fn emit(row: Value) {
    #[cfg(not(test))]
    {
        let timestamp_ms = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
        let bytes = envelope(row, run_id(), timestamp_ms, NEXT_ROW.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        if bytes.len() <= 1 {
            return;
        }
        let Some(writer) = WRITER.get_or_init(start_writer).as_ref() else { return };
        // A full or disconnected queue drops the row.
        let _ = writer.try_send(bytes);
    }
    #[cfg(test)]
    let _ = row;
}

#[cfg(not(test))]
fn start_writer() -> Option<std::sync::mpsc::SyncSender<Vec<u8>>> {
    let (sender, receiver) = std::sync::mpsc::sync_channel::<Vec<u8>>(64);
    let spawned = thread::Builder::new().name("sonante-engine-start-diagnostics".into()).spawn(move || {
        while let Ok(bytes) = receiver.recv() {
            let result = crate::shared_dsp::diagnostics::diagnostic_directory()
                .map(|directory| directory.join(LOG_NAME))
                .and_then(|path| append_rotating(&path, &bytes, MAX_LOG_BYTES));
            if let Err(reason) = result {
                eprintln!("[EngineStart-Diagnostics] log_write={reason}");
            }
        }
    });
    match spawned {
        Ok(_) => Some(sender),
        Err(_) => {
            eprintln!("[EngineStart-Diagnostics] writer_start=failed");
            None
        }
    }
}

/// Append with the EQ log's private-file checks; keep one rotated generation.
/// A symlink, foreign owner or hard-linked file is never rotated or written.
pub(crate) fn append_rotating(path: &Path, bytes: &[u8], max_bytes: u64) -> Result<(), &'static str> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if !meta.is_file()
                || meta.file_type().is_symlink()
                || meta.uid() != unsafe { libc::geteuid() }
                || meta.nlink() != 1
            {
                return Err("unsafe_file");
            }
            if meta.len().saturating_add(bytes.len() as u64) > max_bytes {
                let mut rotated = path.as_os_str().to_owned();
                rotated.push(ROTATED_SUFFIX);
                let rotated = std::path::PathBuf::from(rotated);
                match fs::symlink_metadata(&rotated) {
                    Ok(old) if !old.is_file() || old.file_type().is_symlink() => return Err("unsafe_rotated_file"),
                    Ok(_) | Err(_) => {}
                }
                fs::rename(path, &rotated).map_err(|_| "rotate_failed")?;
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err("profile_unavailable"),
    }
    crate::shared_dsp::diagnostics::append_private(path, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn private_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("sonante-engine-start-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        dir
    }

    #[test]
    fn row_has_fixed_fields_and_no_free_text() {
        let mut trace = StartTrace::new();
        trace.enter(Stage::Resolve);
        trace.resolved(std::time::Duration::from_millis(135), "mpd-eq");
        trace.runtime_prepared(std::time::Duration::from_millis(3));
        trace.spawned(4242);
        trace.socket_seen();
        trace.greeting_ok();
        let row = trace.row(2, true, true, None);
        let object = row.as_object().unwrap();
        let mut keys: Vec<_> = object.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, [
            "app_version", "attempts", "cleanup_outcome", "compatibility_retry", "early_exit", "engine", "failed_stage",
            "generation", "initial_admission", "kind", "last_observation", "pid", "processing", "reason",
            "resolve_ms", "result", "route", "runtime_prepare_ms", "schema", "socket_to_greeting_ms",
            "spawn_to_socket_ms", "total_ms",
        ]);
        assert_eq!(object["result"], "ok");
        assert_eq!(object["app_version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(object["reason"], "ok");
        assert_eq!(object["failed_stage"], Value::Null);
        assert_eq!(object["route"], "shared");
        assert_eq!(object["processing"], "equalizer");
        assert_eq!(object["engine"], "mpd-eq");
        assert_eq!(object["pid"], 4242);
        assert_eq!(object["attempts"], 1);
        assert_eq!(object["resolve_ms"], 135);
        assert!(object["spawn_to_socket_ms"].is_u64() && object["socket_to_greeting_ms"].is_u64());
        // Only labels and numbers: every string value comes from a fixed vocabulary.
        for value in object.values().filter_map(Value::as_str) {
            assert!(!value.contains('/') && !value.contains(' '), "{value}");
        }
    }

    #[test]
    fn failure_row_names_stage_reason_and_unreached_phases_are_null() {
        let mut trace = StartTrace::new();
        trace.enter(Stage::Resolve);
        trace.set_initial_admission(true);
        let row = trace.row(1, false, false, Some("SONANTE_RUNTIME_MISSING"));
        assert_eq!(row["result"], "error");
        assert_eq!(row["reason"], "runtime_missing");
        assert_eq!(row["failed_stage"], "engine.resolve");
        assert_eq!(row["route"], "direct");
        assert_eq!(row["processing"], "off");
        assert_eq!(row["initial_admission"], true);
        assert_eq!(row["resolve_ms"], Value::Null);
        assert_eq!(row["spawn_to_socket_ms"], Value::Null);
        assert_eq!(row["pid"], Value::Null);

        let mut wait = StartTrace::new();
        wait.spawned(7);
        wait.enter(Stage::WaitSocket);
        wait.failed("startup_timeout", Some("socket_not_observed"), Some("confirmed"));
        wait.note_early_exit(true);
        wait.note_compatibility_retry();
        let row = wait.row(3, true, false, Some("qualquer texto"));
        assert_eq!(row["reason"], "startup_timeout");
        assert_eq!(row["last_observation"], "socket_not_observed");
        assert_eq!(row["cleanup_outcome"], "confirmed");
        assert_eq!(row["failed_stage"], "wait.socket");
        assert_eq!(row["early_exit"], true);
        assert_eq!(row["compatibility_retry"], true);
    }

    #[test]
    fn app_version_is_the_package_version_without_personal_data() {
        let row = StartTrace::new().row(1, true, false, None);
        let version = row["app_version"].as_str().unwrap();
        assert_eq!(version, env!("CARGO_PKG_VERSION"));
        assert!(version.chars().all(|c| c.is_ascii_digit() || c == '.' || c == '-' || c.is_ascii_alphabetic()));
        assert!(!version.contains('/'));
    }

    #[test]
    fn failures_outside_the_wait_get_specific_fixed_labels() {
        let cases = [
            (Stage::Resolve, "SONANTE_RUNTIME_MISSING", "runtime_missing"),
            (Stage::Resolve, "SONANTE_RUNTIME_UNTRUSTED", "runtime_untrusted"),
            (Stage::Resolve, "SONANTE_RUNTIME_OVERRIDE_FORBIDDEN", "runtime_override_forbidden"),
            (Stage::Resolve, "EQ_MPD_RUNTIME_MISSING", "mpd_runtime_missing"),
            (Stage::Resolve, "Runtime MPD Direct do pacote não corresponde ao manifesto validado.", "runtime_hash_mismatch"),
            (Stage::Resolve, "Tamanho inválido para o motor MPD.", "runtime_size_invalid"),
            (Stage::Resolve, "/home/pessoa/algo: Permission denied", "engine_resolve_failed"),
            (Stage::Admission, "ERRO_DE_ADMISSAO_QUALQUER", "admission_failed"),
            (Stage::PreviousStop, "Falha ao encerrar a instância anterior do MPD: x", "previous_stop_failed"),
            (Stage::Config, "/home/pessoa/.config/sonante: erro", "config_failed"),
            (Stage::RuntimePrepare, "O socket do MPD já está em uso por uma instância não controlada: /run/x", "socket_in_use_uncontrolled"),
            (Stage::RuntimePrepare, "erro qualquer", "runtime_prepare_failed"),
            (Stage::Spawn, "Falha ao executar o processo do MPD: x", "spawn_failed"),
            (Stage::Identity, "Não foi possível conferir a identidade do MPD.; cleanup: y", "identity_unverified"),
            (Stage::Identity, "outro erro", "identity_failed"),
            (Stage::WaitSocket, "erro sem classificação", "unclassified"),
        ];
        for (stage, error, expected) in cases {
            assert_eq!(classify_failure(stage, error), expected, "{error}");
            let mut trace = StartTrace::new();
            trace.enter(stage);
            let row = trace.row(1, false, false, Some(error));
            assert_eq!(row["reason"], expected);
            // Neither the error text nor any path reaches the row.
            assert!(!row.to_string().contains("pessoa") && !row.to_string().contains("/run/x"));
        }
        // A reason recorded by the readiness wait keeps priority.
        let mut trace = StartTrace::new();
        trace.enter(Stage::WaitSocket);
        trace.failed("startup_timeout", Some("socket_not_observed"), Some("confirmed"));
        assert_eq!(trace.row(1, true, false, Some("erro livre"))["reason"], "startup_timeout");
    }

    #[test]
    fn socket_and_greeting_durations_are_measured_from_spawn_and_socket() {
        let mut trace = StartTrace::new();
        trace.spawned(1);
        thread::sleep(std::time::Duration::from_millis(30));
        trace.socket_seen();
        thread::sleep(std::time::Duration::from_millis(20));
        trace.greeting_ok();
        let row = trace.row(1, true, false, None);
        assert!(row["spawn_to_socket_ms"].as_u64().unwrap() >= 30);
        assert!(row["socket_to_greeting_ms"].as_u64().unwrap() >= 20);
        // The first sighting is kept; a later one does not move it.
        let before = row["spawn_to_socket_ms"].clone();
        trace.socket_seen();
        assert_eq!(trace.row(1, true, false, None)["spawn_to_socket_ms"], before);
    }

    #[test]
    fn envelope_is_one_json_line_with_run_time_and_sequence() {
        let bytes = envelope(json!({"kind": "engine_start"}), "123-456", 789, 5);
        assert_eq!(bytes.last(), Some(&b'\n'));
        assert_eq!(bytes.iter().filter(|b| **b == b'\n').count(), 1);
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["run"], "123-456");
        assert_eq!(value["timestamp_ms"], 789);
        assert_eq!(value["event"], 5);
        assert_eq!(value["kind"], "engine_start");
        assert!(run_id().contains('-'));
    }

    #[test]
    fn append_creates_a_private_file_and_rotates_at_the_limit() {
        let dir = private_dir("rotate");
        let path = dir.join(LOG_NAME);
        let line = [vec![b'x'; 99], b"\n".to_vec()].concat();
        for _ in 0..3 {
            append_rotating(&path, &line, 350).unwrap();
        }
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(fs::metadata(&path).unwrap().len(), 300);
        // The fourth row would pass the limit: the file rotates and a new one starts.
        append_rotating(&path, &line, 350).unwrap();
        let rotated = dir.join(format!("{LOG_NAME}{ROTATED_SUFFIX}"));
        assert_eq!(fs::metadata(&rotated).unwrap().len(), 300);
        assert_eq!(fs::metadata(&path).unwrap().len(), 100);
        // Further rotations replace the old generation, so the total stays bounded.
        for _ in 0..20 {
            append_rotating(&path, &line, 350).unwrap();
        }
        assert!(fs::metadata(&path).unwrap().len() <= 350);
        assert!(fs::metadata(&rotated).unwrap().len() <= 350);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn write_failures_return_an_error_and_never_panic() {
        let dir = private_dir("failures");
        // Missing parent directory.
        assert!(append_rotating(&dir.join("missing").join(LOG_NAME), b"x\n", 1024).is_err());
        // A symlink at the log path is refused, not followed or rotated.
        let target = dir.join("target");
        fs::write(&target, b"keep\n").unwrap();
        let link = dir.join(LOG_NAME);
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert_eq!(append_rotating(&link, b"x\n", 1024), Err("unsafe_file"));
        assert_eq!(fs::read(&target).unwrap(), b"keep\n");
        fs::remove_file(&link).unwrap();
        // A hard-linked file is refused.
        let original = dir.join("original");
        fs::write(&original, b"a\n").unwrap();
        fs::hard_link(&original, &link).unwrap();
        assert_eq!(append_rotating(&link, b"x\n", 1024), Err("unsafe_file"));
        fs::remove_file(&link).unwrap();
        // A non-private parent is refused by the shared private-file check.
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(append_rotating(&dir.join(LOG_NAME), b"x\n", 1024).is_err());
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        // A read-only directory fails the write instead of panicking.
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o500)).unwrap();
        let result = append_rotating(&dir.join(LOG_NAME), b"x\n", 1024);
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(result.is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn emit_is_inert_in_tests_and_cannot_fail_the_caller() {
        // `emit` returns unit and has no error path: it cannot affect a start.
        emit(json!({"kind": "engine_start"}));
    }
}
