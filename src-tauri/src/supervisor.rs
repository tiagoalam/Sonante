use crate::audio::AudioEngine;
use crate::direct_volume::{Context as VolumeContext, Session as DirectVolumeSession};
use std::sync::Arc;
use crate::audio::VolumeBackend;
use crate::config::AppConfig;
use crate::shared_volume::SharedVolumeBackend;
use serde::Serialize;
use std::collections::HashSet;
use std::ffi::CString;
use std::fs;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{symlink, FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

// MPD creates its own database/log files with ordinary POSIX modes. Apply
// privacy only after fork: changing the application's umask would race other
// threads. Keep this hook allocation-free and async-signal-safe before exec.
pub(crate) fn spawn_private_mpd(command: &mut Command) -> std::io::Result<Child> {
    unsafe {
        command.pre_exec(|| {
            libc::umask(0o077);
            Ok(())
        });
    }
    command.spawn()
}

// Non-daemon MPD requests SIGTERM when its spawning thread exits on Linux.
// Route changes run on temporary blocking workers, so spawn owned engines
// from a thread that lives for the whole application.
fn spawn_owned_mpd(command: Command) -> std::io::Result<Child> {
    use std::sync::{mpsc, Mutex, OnceLock};

    type SpawnRequest = (Command, mpsc::SyncSender<std::io::Result<Child>>);
    static SPAWNER: OnceLock<Mutex<Option<mpsc::Sender<SpawnRequest>>>> = OnceLock::new();
    let (reply, result) = mpsc::sync_channel(1);
    {
        let mut worker = SPAWNER.get_or_init(|| Mutex::new(None)).lock()
            .map_err(|_| std::io::Error::other("MPD spawn worker unavailable"))?;
        if worker.is_none() {
            let (sender, requests) = mpsc::channel::<SpawnRequest>();
            thread::Builder::new().name("sonante-mpd-spawn".into()).spawn(move || {
                for (mut command, reply) in requests {
                    let _ = reply.send(spawn_private_mpd(&mut command));
                }
            })?;
            *worker = Some(sender);
        }
        worker.as_ref().expect("MPD spawn worker initialized").send((command, reply))
            .map_err(|_| std::io::Error::other("MPD spawn worker disconnected"))?;
    }
    result.recv().map_err(|_| std::io::Error::other("MPD spawn reply unavailable"))?
}

// Keep the config inode stable: retirement/recovery bind its identity. Create
// privately and harden an owned legacy file through its descriptor before any
// truncation. Never follow a symlink or write through a shared hard link.
pub(crate) fn write_mpd_config_file(directory: &Path, content: &[u8]) -> Result<(), String> {
    use std::os::unix::fs::OpenOptionsExt;
    let root = crate::recovery_fs::Dir::open(directory)?;
    let path = root.entry("mpd.conf")?;
    let previous = root.file_identity("mpd.conf")?;
    let mut options = fs::OpenOptions::new();
    options.write(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC);
    if previous.is_none() { options.create_new(true).mode(0o600); }
    let mut file = options.open(&path).map_err(|_| "MPD_CONFIG_UNSAFE_FILESYSTEM")?;
    let metadata = file.metadata().map_err(|_| "MPD_CONFIG_UNSAFE_FILESYSTEM")?;
    if !metadata.is_file() || metadata.uid() != unsafe { libc::geteuid() } || metadata.nlink() != 1
        || previous.as_ref().is_some_and(|id| (id.dev,id.ino)!=(metadata.dev(),metadata.ino())) {
        return Err("MPD_CONFIG_UNSAFE_FILESYSTEM".into());
    }
    root.validate()?;
    let current = fs::symlink_metadata(&path).map_err(|_| crate::recovery_fs::CHANGED)?;
    if !current.is_file() || (current.dev(),current.ino()) != (metadata.dev(),metadata.ino()) {
        return Err(crate::recovery_fs::CHANGED.into());
    }
    file.set_permissions(fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
    file.set_len(0).and_then(|_| file.write_all(content)).and_then(|_| file.sync_all())
        .map_err(|e| e.to_string())?;
    let current = fs::symlink_metadata(&path).map_err(|_| crate::recovery_fs::CHANGED)?;
    let written = file.metadata().map_err(|_| crate::recovery_fs::CHANGED)?;
    if !current.is_file() || (current.dev(),current.ino()) != (metadata.dev(),metadata.ino())
        || written.nlink() != 1 || written.mode() & 0o7777 != 0o600 {
        return Err(crate::recovery_fs::CHANGED.into());
    }
    root.validate()
}

const ENGINE_SILENCE_TOLERATED: Duration = Duration::from_secs(3);
const MPD_LOG_MAX_BYTES: u64 = 1024 * 1024;

/// The only certificate bundle that the libcurl shipped with both engines looks for.
const ENGINE_CA_BUNDLE: &str = "/etc/ssl/certs/ca-certificates.crt";
/// Tried in this order when the bundle above is missing, as on a fresh Fedora 44.
const FALLBACK_CA_BUNDLES: [&str; 4] = [
    "/etc/pki/ca-trust/extracted/pem/tls-ca-bundle.pem",
    "/etc/pki/tls/certs/ca-bundle.crt",
    "/etc/ssl/ca-bundle.pem",
    "/etc/ssl/cert.pem",
];
/// A distribution bundle has a few hundred kilobytes.
const CA_BUNDLE_MAX_BYTES: u64 = 16 * 1024 * 1024;

fn prepare_private_mpd_log(directory: &Path) -> Result<PathBuf, String> {
    use std::os::unix::fs::OpenOptionsExt;
    let directory_metadata = fs::symlink_metadata(directory)
        .map_err(|_| "MPD_DIAGNOSTIC_DIRECTORY_UNAVAILABLE")?;
    if !directory_metadata.is_dir()
        || directory_metadata.file_type().is_symlink()
        || directory_metadata.uid() != unsafe { libc::geteuid() }
        || directory_metadata.mode() & 0o777 != 0o700
    {
        return Err("MPD_DIAGNOSTIC_DIRECTORY_UNSAFE".into());
    }
    let path = directory.join("mpd.log");
    let mut options = fs::OpenOptions::new();
    options
        .read(true)
        .write(true)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC);
    let file = options
        .open(&path)
        .map_err(|_| "MPD_DIAGNOSTIC_FILE_UNSAFE")?;
    let metadata = file
        .metadata()
        .map_err(|_| "MPD_DIAGNOSTIC_FILE_UNSAFE")?;
    if !metadata.is_file()
        || metadata.uid() != unsafe { libc::geteuid() }
        || metadata.nlink() != 1
    {
        return Err("MPD_DIAGNOSTIC_FILE_UNSAFE".into());
    }
    file.set_permissions(fs::Permissions::from_mode(0o600))
        .map_err(|_| "MPD_DIAGNOSTIC_FILE_UNSAFE")?;
    if metadata.len() > MPD_LOG_MAX_BYTES {
        file.set_len(0)
            .and_then(|_| file.sync_all())
            .map_err(|_| "MPD_DIAGNOSTIC_FILE_UNAVAILABLE")?;
    }
    let current = fs::symlink_metadata(&path)
        .map_err(|_| "MPD_DIAGNOSTIC_FILE_UNSAFE")?;
    let opened = file
        .metadata()
        .map_err(|_| "MPD_DIAGNOSTIC_FILE_UNSAFE")?;
    if !current.is_file()
        || current.file_type().is_symlink()
        || (current.dev(), current.ino()) != (opened.dev(), opened.ino())
        || opened.mode() & 0o777 != 0o600
        || opened.nlink() != 1
    {
        return Err("MPD_DIAGNOSTIC_FILE_UNSAFE".into());
    }
    Ok(path)
}

pub struct MpdSupervisor {
    process: Option<Child>,
    analyzer_instance: Option<Arc<crate::analyzer::MpdIdentity>>,
    socket_path: String,
    pid_path: PathBuf,
    owns_runtime_files: bool,
    owns_analyzer_fifo: bool,
    health: MpdHealth,
    /// The process that stopped answering the reads of its state, and since when.
    unanswered: Option<(u32, Instant)>,
    shared_volume_backend: Option<SharedVolumeBackend>,
    volume_backend: VolumeBackend,
    pub(crate) shared_mute: crate::shared_mute::Memory,
    shared_mute_generation: u64,
    direct_volume: Option<Arc<DirectVolumeSession>>,
    playback_gate: Option<Arc<crate::direct_playback::Gate>>,
    shared_software_volume: Option<u32>,
    engine_evidence: Option<crate::mpd_engine::EngineEvidence>,
    /// Set only after /proc/PID/exe of the running engine matched.
    verified_engine_sha: Option<String>,
    // The published pipe belongs to an admitted MPD output. Startup requests
    // are staged separately until the existing startup contract succeeds.
    shared_eq_pipe: Option<PathBuf>,
    eq_reservation: Option<crate::shared_dsp::fifo::Consumed>,
    pending_eq_reservation: Option<crate::shared_dsp::fifo::Consumed>,
    reserved_start_in_progress: bool,
    requested_shared_eq_pipe: Option<Option<PathBuf>>,
    // None means the owned child exists but its output identity is unknown;
    // Some(None) proves it was started without the EQ FIFO.
    owned_process_eq_pipe: Option<Option<PathBuf>>,
    output_only_restart: bool,
    partial_library: Option<PartialMpdLibrary>,
    startup_early_exit: bool,
    startup_cleanup_confirmed: bool,
    start_trace: crate::engine_start_diagnostics::StartTrace,
    null_output_test_mode: bool,
    // Read-only route projection state. It records successful supervisor
    // admission and never participates in lifecycle decisions.
    route_generation: u64,
    route_operation: crate::audio_route::RouteOperationState,
    applied_audio_route: Option<crate::audio_route::AudioRoute>,
}

// Its private database must never replace the original managed MPD database.
struct PartialMpdLibrary {
    root: tempfile::TempDir,
    music_dir: PathBuf,
    has_confirmed_sources: bool,
    /// None only when a new scope could not be registered: then nothing starts.
    _quarantine: Option<crate::source_quarantine::Registration>,
}

#[derive(Clone, Debug)]
pub(crate) struct AudioRouteObservation {
    pub generation: u64,
    pub operation: crate::audio_route::RouteOperationState,
    pub applied: Option<crate::audio_route::AudioRoute>,
    pub null_output_test: bool,
    pub eq_pipe_configured: bool,
}

pub struct LibrarySyncResult {
    pub library_dir: PathBuf,
    pub changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LocalLibrarySource {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", content = "reason", rename_all = "snake_case")]
pub enum MpdHealth {
    Starting,
    Available,
    Unavailable(MpdUnavailableReason),
    Stopping,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MpdUnavailableReason {
    ProcessExited,
    SocketUnavailable,
    ProtocolUnavailable,
    StartupFailed,
    /// A configured root did not answer in time; a background retry is pending.
    WaitingForSource,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MpdProcessObservation {
    Running,
    NotRunning(MpdHealth),
}

#[derive(Debug, PartialEq, Eq)]
enum PidFileIdentity {
    Missing,
    Matches,
    Mismatch,
    Invalid,
}

#[derive(Debug)]
struct StartupWaitFailure {
    primary_message: String,
    message: String,
    reason: &'static str,
    last_observation: Option<&'static str>,
    cleanup_outcome: &'static str,
    cleanup_error_summary: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StartupReadiness {
    Ready,
    Waiting(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StartupReadinessError {
    ProcessMissing,
    ProcessExited,
    ProcessQueryFailed,
    PidReadFailed,
    PidInvalid,
    PidMismatch,
    HandshakeFailed,
    GreetingInvalid,
}

impl StartupReadinessError {
    fn code(self) -> &'static str {
        match self {
            Self::ProcessMissing => "process_missing",
            Self::ProcessExited => "process_exited",
            Self::ProcessQueryFailed => "process_query_failed",
            Self::PidReadFailed => "pid_read_failed",
            Self::PidInvalid => "pid_invalid",
            Self::PidMismatch => "pid_mismatch",
            Self::HandshakeFailed => "handshake_failed",
            Self::GreetingInvalid => "greeting_invalid",
        }
    }
}

impl MpdSupervisor {
    pub const ANALYZER_OUTPUT_NAME: &'static str = "Sonante Analyzer";
    pub const SHARED_EQ_OUTPUT_NAME: &'static str = "Sonante Shared EQ";
    pub fn new(socket_path: &str) -> Self {
        let socket_path = PathBuf::from(socket_path);
        let pid_path = socket_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("mpd.pid");
        Self {
            process: None,
            analyzer_instance: None,
            socket_path: socket_path.to_string_lossy().to_string(),
            pid_path,
            owns_runtime_files: false,
            owns_analyzer_fifo: false,
            health: MpdHealth::Starting,
            unanswered: None,
            shared_volume_backend: None,
            volume_backend: VolumeBackend::Unavailable,
            shared_mute: Default::default(),
            shared_mute_generation: 0,
            direct_volume: None,
            playback_gate: None,
            shared_software_volume: None,
            engine_evidence: None,
            verified_engine_sha: None,
            shared_eq_pipe: None,
            eq_reservation: None,
            pending_eq_reservation: None,
            reserved_start_in_progress: false,
            requested_shared_eq_pipe: None,
            owned_process_eq_pipe: None,
            output_only_restart: false,
            partial_library: None,
            startup_early_exit: false,
            startup_cleanup_confirmed: false,
            start_trace: crate::engine_start_diagnostics::StartTrace::new(),
            null_output_test_mode: crate::null_output_test_mode(),
            route_generation: 0,
            route_operation: crate::audio_route::RouteOperationState::Uncertain,
            applied_audio_route: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn new_with_runtime_paths(socket_path: &Path, pid_path: &Path) -> Self {
        Self {
            process: None,
            analyzer_instance: None,
            socket_path: socket_path.to_string_lossy().to_string(),
            pid_path: pid_path.to_path_buf(),
            owns_runtime_files: false,
            owns_analyzer_fifo: false,
            health: MpdHealth::Starting,
            unanswered: None,
            shared_volume_backend: None,
            volume_backend: VolumeBackend::Unavailable,
            shared_mute: Default::default(),
            shared_mute_generation: 0,
            direct_volume: None,
            playback_gate: None,
            shared_software_volume: None,
            engine_evidence: None,
            verified_engine_sha: None,
            shared_eq_pipe: None,
            eq_reservation: None,
            pending_eq_reservation: None,
            reserved_start_in_progress: false,
            requested_shared_eq_pipe: None,
            owned_process_eq_pipe: None,
            output_only_restart: false,
            partial_library: None,
            startup_early_exit: false,
            startup_cleanup_confirmed: false,
            start_trace: crate::engine_start_diagnostics::StartTrace::new(),
            null_output_test_mode: false,
            route_generation: 0,
            route_operation: crate::audio_route::RouteOperationState::Uncertain,
            applied_audio_route: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn set_process_for_test(&mut self, child: Child, owns_runtime_files: bool) {
        self.process = Some(child);
        self.owned_process_eq_pipe = Some(self.requested_eq_pipe().map(Path::to_path_buf));
        self.owns_runtime_files = owns_runtime_files;
        self.health = MpdHealth::Available;
    }

    /// As if the engine had not answered for long already: the next silent read is told.
    #[cfg(test)]
    pub(crate) fn silent_for_long_for_test(&mut self) {
        self.unanswered = self.process.as_ref().map(|child| (child.id(), Instant::now() - ENGINE_SILENCE_TOLERATED));
    }

    #[cfg(test)]
    pub(crate) fn has_process_for_test(&self) -> bool {
        self.process.is_some()
    }

    fn capture_shared_software_volume(&mut self, read: impl FnOnce() -> Result<Vec<String>, String>) -> Result<(), String> {
        // If capture fails, a later rollback must not fall back to MPD's100%.
        // This is memory only: the current process's volume is not changed.
        self.shared_software_volume = Some(0);
        self.shared_software_volume = Some(crate::direct_volume::observed_software_volume(read()?)?);
        Ok(())
    }

    pub(crate) fn attach_playback_gate(&mut self,gate:Arc<crate::direct_playback::Gate>) {self.playback_gate=Some(gate);}

    pub(crate) fn shared_volume_backend(&self) -> Option<SharedVolumeBackend> {
        self.shared_volume_backend
    }

    // Identity only: no probe, open, wait, signal or lifecycle transition.
    pub(crate) fn observed_process_pid(&self) -> Option<u32> {
        if self.health != MpdHealth::Available || !self.owns_runtime_files { return None; }
        self.process.as_ref().map(Child::id)
    }

    pub(crate) fn analyzer_identity(&self) -> Option<Arc<crate::analyzer::MpdIdentity>> {
        self.observed_process_pid()?;
        self.analyzer_instance.clone()
    }

    fn retire_analyzer_identity(&mut self) {
        if let Some(instance) = self.analyzer_instance.take() {
            instance.retire();
        }
    }

    /// Current route evidence from the owned supervisor only. No status probe,
    /// filesystem read or audio operation is performed here.
    pub(crate) fn audio_route_observation(&self) -> AudioRouteObservation {
        let owned_available = self.observed_process_pid().is_some();
        AudioRouteObservation {
            generation: self.route_generation,
            operation: self.route_operation,
            applied: owned_available.then(|| self.applied_audio_route.clone()).flatten(),
            null_output_test: self.null_output_test_mode,
            eq_pipe_configured: self.shared_eq_pipe.is_some(),
        }
    }

    /// A live owned child with unknown output identity may still hold an EQ
    /// FIFO. Callers must preserve the DSP session until that uncertainty ends.
    pub(crate) fn process_may_use_shared_eq_pipe(&self) -> bool {
        if self.process.is_none() {
            return false;
        }
        match self.owned_process_eq_pipe.as_ref() {
            Some(Some(_)) | None => true,
            Some(None) => false,
        }
    }

    fn requested_eq_pipe(&self) -> Option<&Path> {
        self.requested_shared_eq_pipe
            .as_ref()
            .unwrap_or(&self.shared_eq_pipe)
            .as_deref()
    }

    fn clear_stopped_output_association(&mut self) {
        if self.reserved_start_in_progress {
            if self.pending_eq_reservation.is_none(){self.pending_eq_reservation=self.eq_reservation.take();}
        } else {
            if self.eq_reservation.as_ref().is_some_and(|r|r.release().is_ok()){self.eq_reservation.take();}
            if self.pending_eq_reservation.as_ref().is_some_and(|r|r.release().is_ok()){self.pending_eq_reservation.take();}
        }
        self.shared_eq_pipe = None;
        self.owned_process_eq_pipe = None;
        self.applied_audio_route = None;
    }

    /// See `draw_delay::sound_delay_ms`; zero without an engine.
    pub(crate) fn sound_delay_ms(&self) -> u32 {
        let Some(pid) = self.observed_process_pid() else { return 0 };
        let shared = matches!(self.volume_backend, VolumeBackend::PipeWire | VolumeBackend::MpdSoftware);
        crate::draw_delay::sound_delay_ms(!shared, self.shared_eq_pipe.is_some(), pid)
    }

    pub(crate) fn shared_mute_context(&self) -> Option<String> {
        let pid=self.observed_process_pid()?;
        matches!(self.volume_backend,VolumeBackend::PipeWire|VolumeBackend::MpdSoftware)
            .then(||format!("{}:{}:{:?}",self.shared_mute_generation,pid,self.volume_backend))
    }

    pub(crate) fn volume_context(&self) -> VolumeContext {
        if self.observed_process_pid().is_none() { return VolumeContext::new(VolumeBackend::Unavailable, None); }
        VolumeContext::new(self.volume_backend, self.direct_volume.clone())
    }

    pub(crate) fn set_direct_mute(&self, muted: bool, token: &str, cancelled: impl Fn() -> bool) -> Result<(), String> {
        if !muted {self.playback_gate.as_ref().ok_or(crate::direct_volume::STALE)?.require_choice()?;}
        let pid = self.observed_process_pid().ok_or(crate::direct_volume::STALE)?;
        self.direct_volume.as_ref().ok_or(crate::direct_volume::STALE)?
            .set_mute(muted, !muted, token, |cmd| {
                if cancelled() { return Err(crate::config_save_operation::INTERRUPTED.into()); }
                AudioEngine::send_owned_command_to_socket(&self.socket_path, pid, cmd)
            })
    }

    pub(crate) fn volume_backend(&self) -> VolumeBackend {
        self.volume_backend
    }

    pub(crate) fn engine_evidence_for_pid(&self, pid: u32) -> Option<crate::mpd_engine::EngineEvidence> {
        if self.observed_process_pid()? != pid { return None; }
        self.engine_evidence.clone()
    }

    pub(crate) fn verified_engine_sha_for_pid(&self, pid: u32) -> Option<String> {
        if self.observed_process_pid()? != pid { return None; }
        self.verified_engine_sha.clone()
    }

    pub fn sonante_config_dir() -> PathBuf {
        crate::persistence::sonante_config_dir()
    }

    pub fn database_path() -> PathBuf {
        Self::database_path_in(&Self::sonante_config_dir())
    }

    pub(crate) fn database_path_in(config_dir: &Path) -> PathBuf {
        config_dir.join("mpd-v2.db")
    }

    pub fn library_dir() -> PathBuf {
        Self::sonante_config_dir().join("library")
    }

    pub fn runtime_dir() -> PathBuf {
        Self::runtime_dir_from(
            std::env::var_os("SONANTE_064_RUNTIME_DIR").as_deref(),
            std::env::var_os("XDG_RUNTIME_DIR").as_deref(),
            &Self::sonante_config_dir(),
        )
    }

    fn runtime_dir_from(
        profile_runtime: Option<&std::ffi::OsStr>,
        xdg_runtime: Option<&std::ffi::OsStr>,
        config_dir: &Path,
    ) -> PathBuf {
        if let Some(path) = profile_runtime
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
        {
            return path;
        }
        xdg_runtime
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .unwrap_or_else(|| config_dir.join("runtime"))
            .join("sonante")
    }

    pub fn socket_path() -> PathBuf {
        Self::runtime_dir().join("mpd.socket")
    }

    pub fn analyzer_fifo_path() -> PathBuf {
        Self::runtime_dir().join("analyzer.pcm")
    }

    fn analyzer_fifo_path_for_instance(&self) -> PathBuf {
        Path::new(&self.socket_path)
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("analyzer.pcm")
    }

    pub(crate) fn observe_health(&mut self) -> Result<MpdProcessObservation, String> {
        let (child_pid, child_status) = match self.process.as_mut() {
            Some(child) => (child.id(), child.try_wait()),
            None => return Ok(MpdProcessObservation::NotRunning(self.health.clone())),
        };

        match child_status {
            Ok(None) => Ok(MpdProcessObservation::Running),
            Ok(Some(_)) => {
                let pid_was_confirmed = matches!(
                    self.read_pid_identity(child_pid),
                    Ok(PidFileIdentity::Matches)
                );
                self.retire_analyzer_identity();
                self.process.take();
                self.clear_stopped_output_association();
                if let Some(session) = self.direct_volume.take() { session.invalidate(); }
                if let Some(gate)=&self.playback_gate {gate.clear();}
                self.volume_backend = VolumeBackend::Unavailable;
                self.health = MpdHealth::Unavailable(MpdUnavailableReason::ProcessExited);
                self.route_generation = self.route_generation.saturating_add(1);
                self.route_operation = crate::audio_route::RouteOperationState::Uncertain;
                self.applied_audio_route = None;
                if let Err(error) =
                    self.cleanup_owned_runtime_files(Some(child_pid), pid_was_confirmed)
                {
                    eprintln!(
                        "[Supervisor] Failed to clean up runtime after unexpected MPD termination: {}",
                        crate::diagnostics::error_summary(&error)
                    );
                }
                Ok(MpdProcessObservation::NotRunning(self.health.clone()))
            }
            Err(error) => Err(format!(
                "Falha ao consultar o processo MPD controlado: {}",
                error
            )),
        }
    }

    pub(crate) fn health(&self) -> &MpdHealth { &self.health }

    /// The level to give back to a new engine if this one is lost: MPD would start at 100%.
    pub(crate) fn note_software_volume(&mut self, volume: &crate::audio::VolumeStatus) {
        if self.volume_backend == VolumeBackend::MpdSoftware && volume.available {
            self.shared_software_volume = Some(volume.value.min(100));
        }
    }

    /// A read of the state that got no answer, the process alive. The engine answers nothing while
    /// its output closes, at the end of the queue for one, so only a silence that goes on is told.
    pub(crate) fn note_unanswered(&mut self, reason: MpdUnavailableReason, now: Instant) -> MpdHealth {
        if matches!(self.health, MpdHealth::Unavailable(_)) { return self.mark_unavailable(reason); }
        let pid = self.process.as_ref().map(Child::id);
        let since = match self.unanswered {
            Some((silent, since)) if Some(silent) == pid => since,
            _ => now,
        };
        self.unanswered = pid.map(|pid| (pid, since));
        if now.saturating_duration_since(since) >= ENGINE_SILENCE_TOLERATED { return self.mark_unavailable(reason); }
        self.health.clone()
    }

    pub(crate) fn mark_available(&mut self) -> MpdHealth {
        self.unanswered = None;
        if self.process.is_some() {
            self.health = MpdHealth::Available;
            if let Some(gate)=&self.playback_gate {gate.set_available(true);}
        }
        self.health.clone()
    }

    pub(crate) fn mark_unavailable(&mut self, reason: MpdUnavailableReason) -> MpdHealth {
        self.health = MpdHealth::Unavailable(reason);
        if let Some(gate)=&self.playback_gate {gate.set_available(false);}
        self.health.clone()
    }

    pub fn sync_library_symlinks(folders: &[String]) -> Result<LibrarySyncResult, String> {
        crate::persistence::ensure_sonante_config_dir()?;
        let lib_dir = Self::library_dir();
        Self::reconcile_library_symlinks(&lib_dir, folders)
    }

    pub fn local_library_sources(
        folders: &[String],
    ) -> Result<Vec<LocalLibrarySource>, String> {
        Self::local_library_sources_in(&Self::library_dir(), folders)
    }

    fn local_library_sources_in(
        lib_dir: &Path,
        folders: &[String],
    ) -> Result<Vec<LocalLibrarySource>, String> {
        let resolved = crate::local_media::resolve_local_sources(lib_dir, folders)
            .map_err(|error| error.to_string())?;
        Ok(resolved
            .sources()
            .keys()
            .map(|id| LocalLibrarySource {
                id: id.clone(),
                label: id.clone(),
            })
            .collect())
    }

    #[cfg(test)]
    fn valid_source_id(value: &str) -> Option<String> {
        let mut components = Path::new(value).components();
        match (components.next(), components.next()) {
            (Some(std::path::Component::Normal(name)), None) if !name.is_empty() => {
                name.to_str().map(str::to_string)
            }
            _ => None,
        }
    }

    fn reconcile_library_symlinks(
        lib_dir: &Path,
        folders: &[String],
    ) -> Result<LibrarySyncResult, String> {
        match fs::symlink_metadata(lib_dir) {
            Ok(metadata) if metadata.file_type().is_dir() => {}
            Ok(_) => {
                return Err(format!(
                    "A biblioteca virtual não é um diretório real: {}",
                    lib_dir.display()
                ))
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {
                fs::create_dir(lib_dir).map_err(|e| {
                    format!(
                        "Falha ao criar biblioteca virtual ({}): {}",
                        lib_dir.display(),
                        e
                    )
                })?
            }
            Err(error) => {
                return Err(format!(
                    "Falha ao examinar biblioteca virtual ({}): {}",
                    lib_dir.display(),
                    error
                ))
            }
        }
        let managed_marker = lib_dir.join(crate::local_media::mirror::MANIFEST_NAME);
        match fs::symlink_metadata(&managed_marker) {
            Ok(_) => {
                let resolved = crate::local_media::resolve_local_sources(lib_dir, folders)
                    .map_err(|error| error.to_string())?;
                let manifest = crate::diagnostics::startup_stage("managed.manifest", crate::local_media::mirror::read_manifest(lib_dir))?;
                if &manifest.sources != resolved.sources() {
                    return Err(
                        "A geração managed diverge das pastas locais configuradas."
                            .to_string(),
                    );
                }
                let (current, namespace) = crate::diagnostics::startup_stage("managed.identity_sources", crate::local_media::mirror::identity_sources(lib_dir))?;
                let roots = manifest.sources.values().cloned().collect::<Vec<_>>();
                crate::diagnostics::startup_stage("managed.identity_reserve", crate::source_identity::reserve(lib_dir, &roots, &current, namespace.as_deref()))?;
                return Ok(LibrarySyncResult {
                    library_dir: lib_dir.to_path_buf(),
                    changed: false,
                });
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!(
                    "Falha ao examinar marker da biblioteca virtual ({}): {}",
                    managed_marker.display(),
                    error
                ))
            }
        }
        // A configured source going offline is not an authorized removal.
        // Validate all roots before reserving identities or deleting any link,
        // using the same availability policy as the managed path. An explicit
        // new list (including empty) still removes sources deliberately.
        let configured = folders.iter().map(PathBuf::from).collect::<Vec<_>>();
        let unique_folders = crate::local_media::mirror::canonical_configured_roots(&configured)?;
        let desired_targets = unique_folders.iter().cloned().collect::<HashSet<_>>();

        let mut entries = fs::read_dir(lib_dir)
            .map_err(|e| {
                format!(
                    "Falha ao listar a biblioteca virtual ({}): {}",
                    lib_dir.display(),
                    e
                )
            })?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("Falha ao ler item da biblioteca virtual: {}", e))?;
        entries.sort_by_key(|entry| entry.file_name());

        let (mut current, namespace) = crate::local_media::mirror::identity_sources(lib_dir)?;
        // Legacy reconciliation already keeps the first alias for a target.
        // Reserve the remaining names as retired, retaining that behavior.
        let mut seen = HashSet::new();
        for root in current.values_mut() {
            if root.as_ref().is_some_and(|p| !seen.insert(p.clone())) { *root = None; }
        }
        let (desired, _) = crate::source_identity::reserve(lib_dir, &unique_folders, &current, namespace.as_deref())?;
        crate::source_identity::verify_origins(lib_dir, &desired)?;
        let mut preserved_targets = HashSet::new();
        let mut changed = false;
        for entry in entries {
            let path = entry.path();
            let metadata = fs::symlink_metadata(&path).map_err(|e| {
                format!(
                    "Falha ao examinar item da biblioteca virtual ({}): {}",
                    path.display(),
                    e
                )
            })?;
            if !metadata.file_type().is_symlink() {
                continue;
            }
            let keep = match fs::canonicalize(&path) {
                Ok(target) => desired_targets.contains(&target) && preserved_targets.insert(target),
                Err(error) if error.kind() == ErrorKind::NotFound => false,
                Err(error) => {
                    return Err(format!(
                        "Falha ao resolver symlink da biblioteca ({}): {}",
                        path.display(),
                        error
                    ))
                }
            };
            if !keep {
                fs::remove_file(&path).map_err(|e| {
                    format!(
                        "Falha ao remover symlink antigo ({}): {}",
                        path.display(),
                        e
                    )
                })?;
                changed = true;
            }
        }

        for (final_name, target_path) in desired {
            if preserved_targets.contains(&target_path) { continue; }
            let symlink_path = lib_dir.join(&final_name);
            symlink(&target_path, &symlink_path).map_err(|e| {
                format!(
                    "Falha ao adicionar pasta à biblioteca virtual ({}): {}",
                    target_path.display(),
                    e
                )
            })?;
            changed = true;
        }

        Ok(LibrarySyncResult {
            library_dir: lib_dir.to_path_buf(),
            changed,
        })
    }

    fn ensure_config_file(
        &self,
        cfg: &AppConfig,
        shared_volume_backend: Option<SharedVolumeBackend>,
        engine: &crate::mpd_engine::MpdEngine,
        existing: Option<&crate::InitialManagedGeneration<'_>>,
    ) -> Result<(PathBuf, VolumeBackend, LibrarySyncResult), String> {
        let dir = crate::diagnostics::startup_stage("config.profile", crate::persistence::ensure_sonante_config_dir())?;

        if self.null_output_test_mode && self.requested_eq_pipe().is_some() {
            return Err("NULL_OUTPUT_TEST_EQ_DISABLED".into());
        }
        if let Some(admission) = existing { admission.validate(cfg)?; }
        let library_sync = if let Some(partial) = &self.partial_library {
            LibrarySyncResult { library_dir: partial.music_dir.clone(), changed: false }
        } else if self.null_output_test_mode {
            // Never mirror configured Local roots in the disposable test
            // profile; the SQLite queue supplies absolute file URIs directly.
            let library_dir = Self::prepare_null_test_music_directory(&dir)?;
            LibrarySyncResult { library_dir, changed: false }
        } else if existing.is_some() {
            LibrarySyncResult { library_dir: Self::library_dir(), changed: false }
        } else if self.output_only_restart {
            // The caller validated the existing generation before stopping.
            // EQ changes output only; it must not publish mirrors or rescan.
            LibrarySyncResult { library_dir: Self::library_dir(), changed: false }
        } else { crate::diagnostics::startup_stage("library.reconcile", Self::sync_library_symlinks(&cfg.local_folders))? };

        let conf_path = dir.join("mpd.conf");
        let (db_path, playlist_dir) = match &self.partial_library {
            Some(partial) => (partial.root.path().join("mpd.db"), partial.root.path().to_path_buf()),
            None => (Self::database_path(), dir.clone()),
        };
        let lib_dir_value = Self::escape_config_value(&library_sync.library_dir.to_string_lossy())?;
        let playlist_dir_value = Self::escape_config_value(&playlist_dir.to_string_lossy())?;
        let database_section = Self::database_section(&db_path)?;
        let pid_path_value = Self::escape_config_value(&self.pid_path.to_string_lossy())?;
        let socket_path_value = Self::escape_config_value(&self.socket_path)?;
        let analyzer_output_section = if self.null_output_test_mode {
            String::new()
        } else {
            let analyzer_fifo_path = self.analyzer_fifo_path_for_instance();
            if !analyzer_fifo_path.is_absolute() {
                return Err(format!(
                    "O FIFO do analyzer precisa usar um caminho absoluto: {}",
                    analyzer_fifo_path.display()
                ));
            }
            Self::analyzer_output_section(&analyzer_fifo_path)?
        };

        let (is_shared, replay_gain_value, audio_output_section) =
            self.mpd_route_config(cfg, shared_volume_backend, engine)?;
        // Direct never probes or writes the physical mixer. Its owned software
        // gain is controlled exclusively by the session's unity/mute protocol.
        let volume_backend = Self::public_volume_backend(is_shared, shared_volume_backend);
        let application_data_root = if self.null_output_test_mode {
            None
        } else {
            dirs::data_local_dir().map(|data| data.join("sonante"))
        };
        let (log_file, extra_options) =
            Self::mpd_log_settings(self.null_output_test_mode, application_data_root.as_deref(), &dir)?;
        // The bit-perfect indication of a server track needs the engine's own warnings.
        crate::stream_witness::set_engine_log(
            (log_file != "/dev/null" && !log_file.contains('\\')).then(|| PathBuf::from(&log_file)));
        let extra_options = if self.requested_eq_pipe().is_some()
            && cfg.coordinated_audio_mode == Some(crate::config::CoordinatedAudioMode::Equalizer)
            && engine.supports_coordinated_eq()
        {
            // Selecting or restoring this guarded route opts into its PCM processing.
            format!("{extra_options}\nsonante_eq_guard \"yes\"\nsonante_eq_dsd_policy \"allow\"\n")
        } else {
            extra_options.to_string()
        };

        // Chosen again at every engine start: a system update may bring the default bundle back.
        let certificates = Self::curl_certificate_section(
            Path::new(ENGINE_CA_BUNDLE), &FALLBACK_CA_BUNDLES.map(Path::new))?;
        let extra_options = format!("{extra_options}{certificates}");
        let extra_options = format!("{extra_options}{}", Self::mp3_decoder_section(engine.has_mad_decoder()));
        let resampler = Self::equalizer_resampler_section(&audio_output_section, || engine.has_soxr_resampler());
        let extra_options = format!("{extra_options}{resampler}");

        // Sem state_file: o MPD inicia em modo neutro/stop sem tocar sozinho
        let audio_buffer_size = cfg.audio_buffer_size_kb.to_string();
        let conf_content = Self::render_config(
            &lib_dir_value,
            &playlist_dir_value,
            &database_section,
            &pid_path_value,
            &socket_path_value,
            &audio_buffer_size,
            &replay_gain_value,
            &audio_output_section,
            &analyzer_output_section,
            &log_file,
            &extra_options,
        );

        write_mpd_config_file(&dir, conf_content.as_bytes())?;
        Ok((conf_path, volume_backend, library_sync))
    }

    pub(crate) fn shared_eq_pipe(&self) -> Option<PathBuf> { self.shared_eq_pipe.clone() }

    pub(crate) fn start_reserved_eq_output(
        &mut self,
        cfg: &AppConfig,
        reservation: crate::shared_dsp::fifo::Reservation,
        preserve_mute: bool,
    ) -> Result<LibrarySyncResult, String> {
        if self.eq_reservation.is_some() || self.pending_eq_reservation.is_some(){return Err("EQ_FIFO_USE_UNCONFIRMED".into())}
        // Refused before anything is touched: the engine would write one format and
        // CamillaDSP read another.
        if !crate::shared_dsp::formats_match(crate::shared_dsp::ENGINE_FORMAT, reservation.capture_format()) {
            return Err("EQ_PCM_FORMAT_MISMATCH".into());
        }
        let attempt=self.route_generation.checked_add(1).ok_or("EQ_ATTEMPT_EXHAUSTED")?;
        let consumed=reservation.consume(attempt).map_err(|e|e.to_string())?;
        let pipe=consumed.pipe().to_path_buf();
        let (root_id,pipe_id)=consumed.identities();
        self.pending_eq_reservation=Some(consumed);
        self.reserved_start_in_progress=true;
        let result=(||{
            use std::os::unix::fs::MetadataExt;
            let root=fs::symlink_metadata(pipe.parent().ok_or("EQ_FIFO_INVALID")?).map_err(|_|"EQ_FIFO_INVALID")?;
            let file=fs::symlink_metadata(&pipe).map_err(|_|"EQ_FIFO_INVALID")?;
            if (root.dev(),root.ino())!=root_id || (file.dev(),file.ino())!=pipe_id {return Err("EQ_FIFO_INVALID".into())}
            self.start_shared_eq_output(cfg, Some(pipe), preserve_mute)
        })();
        self.reserved_start_in_progress=false;
        if !self.process_may_use_shared_eq_pipe(){
            if self.pending_eq_reservation.as_ref().is_some_and(|r|r.release().is_ok()){self.pending_eq_reservation.take();}
        }
        result
    }
    pub(crate) fn has_eq_reservation(&self)->bool{self.eq_reservation.is_some()||self.pending_eq_reservation.is_some()}
    pub(crate) fn confirm_eq_fifo_release(&mut self)->Result<(),String>{
        if self.reserved_start_in_progress{return Err("EQ_FIFO_START_PENDING".into())}
        if self.process_may_use_shared_eq_pipe(){return Err("EQ_FIFO_USE_UNCONFIRMED".into())}
        if let Some(reservation)=self.eq_reservation.as_ref(){reservation.release().map_err(|e|e.to_string())?;self.eq_reservation.take();}
        if let Some(reservation)=self.pending_eq_reservation.as_ref(){reservation.release().map_err(|e|e.to_string())?;self.pending_eq_reservation.take();}
        Ok(())
    }
    pub(crate) fn start_shared_eq_output(
        &mut self,
        cfg: &AppConfig,
        pipe: Option<PathBuf>,
        preserve_mute: bool,
    ) -> Result<LibrarySyncResult, String> {
        if self.null_output_test_mode { return Err("NULL_OUTPUT_TEST_EQ_DISABLED".into()); }
        if !crate::is_shared_output(cfg) { return Err("EQ_SHARED_ONLY".into()); }
        crate::managed_save_intent::check_startup(&Self::sonante_config_dir())?;
        if self.partial_library.is_none() {
            crate::local_media::resolve_local_sources(&Self::library_dir(), &cfg.local_folders)
                .map_err(|_| "EQ_LIBRARY_UNAVAILABLE")?;
        }
        if let Some(path) = &pipe {
            match Self::validate_eq_pipe(path) {
                Ok(()) => crate::shared_dsp::diagnostics::event(
                    "fifo.mpd_validation",
                    "ok",
                    None,
                    serde_json::json!({"fifo_type_verified": true, "permissions_verified": true}),
                ),
                Err(error) => {
                    crate::shared_dsp::diagnostics::event(
                        "fifo.mpd_validation",
                        "error",
                        None,
                        serde_json::json!({"code": crate::shared_dsp::diagnostics::safe_error_code(&error)}),
                    );
                    return Err(error);
                }
            }
        }
        let previous_output_only_restart = self.output_only_restart;
        self.output_only_restart = true;
        let result = self.start_admitted_with_eq_pipe(cfg, None, pipe, preserve_mute);
        self.output_only_restart = previous_output_only_restart;
        result
    }

    fn validate_eq_pipe(path: &Path) -> Result<(), String> {
        let parent = path.parent().ok_or("EQ_PIPE_UNSAFE")?;
        let m = fs::symlink_metadata(path).map_err(|_| "EQ_PIPE_UNAVAILABLE")?;
        let dir = fs::symlink_metadata(parent).map_err(|_| "EQ_PIPE_UNAVAILABLE")?;
        if !path.is_absolute() || path.file_name().and_then(|s|s.to_str()) != Some("pcm.f32le")
            || parent.parent() != Some(Self::runtime_dir().as_path())
            || !parent.file_name().and_then(|s|s.to_str()).is_some_and(|s|s.starts_with("shared-eq-") && s.len()==42)
            || !m.file_type().is_fifo() || m.uid()!=unsafe{libc::getuid()} || m.nlink()!=1 || m.mode()&0o777!=0o600
            || !dir.is_dir() || dir.file_type().is_symlink() || dir.uid()!=m.uid() || dir.mode()&0o777!=0o700 {
            return Err("EQ_PIPE_UNSAFE".into());
        }
        Ok(())
    }

    fn shared_eq_output_section(is_shared: bool, path: &Path, backend: Option<SharedVolumeBackend>) -> Result<String,String> {
        if !is_shared { return Err("EQ_SHARED_ONLY".into()); }
        Self::validate_eq_pipe(path)?;
        let marker = Self::escape_config_value(&path.with_file_name("continuity.state").to_string_lossy())?;
        let path = Self::escape_config_value(&path.to_string_lossy())?;
        let mixer = if backend == Some(SharedVolumeBackend::PipeWire) { "none" } else { "software" };
        Ok(format!(r#"audio_output {{
    type "fifo"
    name "{}"
    sonante_strict_eq "yes"
    sonante_continuity "{marker}"
    path "{path}"
    format "{}"
    mixer_type "{mixer}"
    always_on "yes"
}}"#, Self::SHARED_EQ_OUTPUT_NAME, crate::shared_dsp::ENGINE_FORMAT))
    }

    /// The engine's mpg123 reader drops the last tens of milliseconds of every MP3;
    /// libmad plays to the end. Without libmad, mpg123 stays.
    fn mp3_decoder_section(has_mad: bool) -> &'static str {
        if has_mad { "\ndecoder {\n    plugin \"mpg123\"\n    enabled \"no\"\n}\n" } else { "" }
    }

    /// The equalizer takes 48 kHz. MPD's default converter (libsamplerate) rolls off the
    /// top of a 44.1 kHz source (-4 dB at 18 kHz); libsoxr is flat to 20 kHz. Only the
    /// engine that feeds the equalizer changes, and only one that has libsoxr.
    fn equalizer_resampler_section(output: &str, has_soxr: impl FnOnce() -> bool) -> &'static str {
        if output.contains(&format!("name \"{}\"", Self::SHARED_EQ_OUTPUT_NAME)) && has_soxr() {
            "\nresampler {\n    plugin \"soxr\"\n    quality \"high\"\n}\n"
        } else {
            ""
        }
    }

    fn render_config(
        library_dir: &str,
        playlist_dir: &str,
        database_section: &str,
        pid_path: &str,
        socket_path: &str,
        audio_buffer_size: &str,
        replay_gain: &str,
        audio_output_section: &str,
        analyzer_output_section: &str,
        log_file: &str,
        extra_options: &str,
    ) -> String {
        format!(
            r#"music_directory "{}"
playlist_directory "{}"
{}
pid_file "{}"
log_file "{}"
bind_to_address "{}"
{}

auto_update "no"
follow_outside_symlinks "yes"
follow_inside_symlinks "yes"

audio_buffer_size "{}"
replaygain "{}"

decoder {{
    plugin "wildmidi"
    enabled "no"
}}

{}

{}
"#,
            library_dir,
            playlist_dir,
            database_section,
            pid_path,
            log_file,
            socket_path,
            extra_options,
            audio_buffer_size,
            replay_gain,
            audio_output_section,
            analyzer_output_section
        )
    }

    fn prepare_null_test_music_directory(config_dir: &Path) -> Result<PathBuf, String> {
        use std::os::unix::fs::DirBuilderExt;
        let path = config_dir.join("null-test-music");
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
            Ok(_) => return Err("NULL_OUTPUT_TEST_MEDIA_DIRECTORY_UNSAFE".into()),
            Err(error) if error.kind() == ErrorKind::NotFound => {
                let mut builder = fs::DirBuilder::new();
                builder.mode(0o700);
                builder
                    .create(&path)
                    .map_err(|_| "NULL_OUTPUT_TEST_MEDIA_DIRECTORY_CREATE_FAILED")?;
            }
            Err(_) => return Err("NULL_OUTPUT_TEST_MEDIA_DIRECTORY_UNAVAILABLE".into()),
        }
        let metadata = fs::symlink_metadata(&path)
            .map_err(|_| "NULL_OUTPUT_TEST_MEDIA_DIRECTORY_UNAVAILABLE")?;
        if !metadata.is_dir()
            || metadata.file_type().is_symlink()
            || metadata.uid() != unsafe { libc::geteuid() }
            || metadata.mode() & 0o7777 != 0o700
        {
            return Err("NULL_OUTPUT_TEST_MEDIA_DIRECTORY_UNSAFE".into());
        }
        let mut entries = fs::read_dir(&path)
            .map_err(|_| "NULL_OUTPUT_TEST_MEDIA_DIRECTORY_UNAVAILABLE")?;
        if entries
            .next()
            .transpose()
            .map_err(|_| "NULL_OUTPUT_TEST_MEDIA_DIRECTORY_UNAVAILABLE")?
            .is_some()
        {
            return Err("NULL_OUTPUT_TEST_MEDIA_DIRECTORY_NOT_EMPTY".into());
        }
        Ok(path)
    }

    fn null_test_output_section() -> String {
        "audio_output {\n    type \"null\"\n    name \"Sonante Isolated Null Test\"\n    mixer_type \"software\"\n}\n".into()
    }

    fn mpd_route_config(
        &self,
        cfg: &AppConfig,
        shared_volume_backend: Option<SharedVolumeBackend>,
        engine: &crate::mpd_engine::MpdEngine,
    ) -> Result<(bool, String, String), String> {
        let is_shared = self.null_output_test_mode || cfg.audio_output_type == "pipewire"
            || cfg.audio_output_type == "shared" || cfg.alsa_device == "default";
        // Derive the global mode for this output without changing the saved
        // preference. Direct also disables the per-output handler below.
        let replay_gain = Self::escape_config_value(if is_shared { &cfg.replay_gain } else { "off" })?;
        let alsa_device = Self::escape_config_value(&cfg.alsa_device)?;
        let dop = if cfg.dop_enabled { "yes" } else { "no" };
        let output = self.selected_audio_output_section(is_shared, &alsa_device, dop, shared_volume_backend)?;
        let output = if self.null_output_test_mode {
            output
        } else {
            engine.configure_output(output, is_shared)?
        };
        Ok((is_shared, replay_gain, output))
    }

    fn selected_audio_output_section(
        &self,
        is_shared: bool,
        alsa_device_value: &str,
        dop_flag: &str,
        shared_volume_backend: Option<SharedVolumeBackend>,
    ) -> Result<String, String> {
        if self.null_output_test_mode {
            return Ok(Self::null_test_output_section());
        }
        if let Some(pipe) = self.requested_eq_pipe() {
            return Self::shared_eq_output_section(is_shared, pipe, shared_volume_backend);
        }
        Self::audio_output_section(is_shared, alsa_device_value, dop_flag, shared_volume_backend)
    }

    fn public_volume_backend(
        is_shared: bool,
        shared_volume_backend: Option<SharedVolumeBackend>,
    ) -> VolumeBackend {
        if is_shared {
            return match shared_volume_backend {
                Some(SharedVolumeBackend::PipeWire) => VolumeBackend::PipeWire,
                Some(SharedVolumeBackend::MpdSoftware) | None => VolumeBackend::MpdSoftware,
            };
        }

        VolumeBackend::DirectEquipment
    }

    fn database_section(database_path: &Path) -> Result<String, String> {
        let database_path = Self::escape_config_value(&database_path.to_string_lossy())?;
        Ok(format!(
            r#"database {{
    plugin "simple"
    path "{}"
    hide_playlist_targets "no"
}}"#,
            database_path
        ))
    }

    /// Empty while the default bundle can be read, so that the configuration stays as it
    /// was. Otherwise points the curl input, and only it, at the first usable PEM bundle.
    /// Peer and host verification are never touched and keep the engine defaults (on).
    fn curl_certificate_section(default: &Path, fallbacks: &[&Path]) -> Result<String, String> {
        if fs::File::open(default).is_ok_and(|file| file.metadata().is_ok_and(|m| m.is_file())) {
            return Ok(String::new());
        }
        let is_pem = |path: &&&Path| {
            // metadata follows links and keeps a FIFO or a device from blocking the open.
            if !fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() > 0 && m.len() <= CA_BUNDLE_MAX_BYTES) {
                return false;
            }
            fs::read(path).is_ok_and(|bytes| {
                bytes.windows(27).any(|window| window == b"-----BEGIN CERTIFICATE-----")
            })
        };
        let Some(bundle) = fallbacks.iter().find(is_pem) else {
            eprintln!("[Supervisor] No usable certificate bundle for the engine: HTTPS sources may not play.");
            return Ok(String::new());
        };
        let bundle = Self::escape_config_value(bundle.to_str().ok_or("MPD_CA_BUNDLE_PATH_INVALID")?)?;
        Ok(format!("\ninput {{\n    plugin \"curl\"\n    cacert \"{bundle}\"\n}}\n"))
    }

    fn mpd_log_settings(
        null_output_test_mode: bool,
        experimental_profile_root: Option<&Path>,
        config_dir: &Path,
    ) -> Result<(String, &'static str), String> {
        let (path, options) = if null_output_test_mode {
            (
                config_dir.join("mpd-test.log"),
                "zeroconf_enabled \"no\"\nlog_level \"warning\"\n",
            )
        } else if let Some(root) = experimental_profile_root {
            (
                prepare_private_mpd_log(&root.join("logs"))?,
                "log_level \"warning\"\n",
            )
        } else {
            return Ok(("/dev/null".to_owned(), ""));
        };
        Ok((Self::escape_config_value(&path.to_string_lossy())?, options))
    }

    fn audio_output_section(
        is_shared: bool,
        alsa_device_value: &str,
        dop_flag: &str,
        shared_volume_backend: Option<SharedVolumeBackend>,
    ) -> Result<String, String> {
        if is_shared {
            let mixer_type = match shared_volume_backend {
                Some(SharedVolumeBackend::PipeWire) => "none",
                Some(SharedVolumeBackend::MpdSoftware) | None => "software",
            };
            return Ok(format!(r#"audio_output {{
    type "alsa"
    name "Sonante Shared"
    device "default"
    mixer_type "{}"
}}"#, mixer_type));
        }

        Ok(format!(
            r#"audio_output {{
    type "alsa"
    name "Sonante Output"
    device "{}"
    dop "{}"
    mixer_type "software"
    replay_gain_handler "none"
}}"#,
            alsa_device_value, dop_flag
        ))
    }

    fn analyzer_output_section(fifo_path: &Path) -> Result<String, String> {
        let fifo_path = Self::escape_config_value(&fifo_path.to_string_lossy())?;
        Ok(format!(
            r#"audio_output {{
    type "fifo"
    name "{}"
    path "{}"
    format "48000:16:2"
    enabled "no"
}}"#,
            Self::ANALYZER_OUTPUT_NAME,
            fifo_path
        ))
    }

    fn analyzer_control_enabled(&self) -> bool {
        !self.null_output_test_mode
    }

    fn escape_config_value(value: &str) -> Result<String, String> {
        if value.contains(['\0', '\r', '\n']) {
            return Err(
                "Valor inválido para mpd.conf: NUL e quebras de linha não são permitidos."
                    .to_string(),
            );
        }
        Ok(value.replace('\\', "\\\\").replace('"', "\\\""))
    }

    pub fn start(&mut self, cfg: &AppConfig) -> Result<LibrarySyncResult, String> {
        self.start_admitted(cfg,None)
    }
    pub(crate) fn start_initial_existing(&mut self,cfg:&AppConfig,admission:&crate::InitialManagedGeneration<'_>)->Result<LibrarySyncResult,String> {
        if self.null_output_test_mode {return Err("NULL_OUTPUT_TEST_INITIAL_ADMISSION_UNSUPPORTED".into());}
        if self.process.is_some() || self.output_only_restart {return Err("SOURCE_STARTUP_UNCONFIRMED".into());}
        self.start_admitted(cfg,Some(admission))
    }
    pub(crate) fn stage_partial_library(
        &mut self,
        admission: &crate::InitialManagedGeneration<'_>,
        confirmed: &std::collections::BTreeSet<String>,
    ) -> Result<(), String> {
        let error = crate::InitialManagedGeneration::ERROR;
        if self.null_output_test_mode || self.process.is_some()
            // A refusal of every folder gives way only to folders that were confirmed again now.
            || self.partial_library.as_ref().is_some_and(|scope| scope.has_confirmed_sources || confirmed.is_empty())
            || admission.origins.iter().any(|(id, observation)|
                confirmed.contains(id) != (*observation == crate::source_identity::ReadonlyOriginObservation::Available))
        {
            return Err(error.into());
        }
        let root = tempfile::Builder::new().prefix("mpd-partial-")
            .tempdir_in(&admission.config_dir).map_err(|_| error)?;
        let music_dir = root.path().join("music");
        fs::create_dir(&music_dir).map_err(|_| error)?;
        admission.mirror.populate_mpd_projection(&music_dir, confirmed, || {
            admission.transactions.shutdown_requested() || admission.transactions.operations.shutdown_requested()
        })?;
        let ledger = admission.pins.iter().find(|(name, _, _)| *name == "local-source-identities.json")
            .map(|(_, _, bytes)| bytes.clone()).ok_or(error)?;
        let manifest = &admission.mirror.manifest;
        // One scope per engine address. The refusal itself stays until the new scope takes its place.
        if let Some(refused) = &mut self.partial_library { refused._quarantine = None; }
        let quarantine = crate::source_quarantine::Policy::register(
            &self.socket_path, admission.library_dir.clone(), manifest.sources.clone(),
            manifest.registry_id.clone().ok_or(error)?, ledger,
            admission.origins.iter().cloned().collect(),
        )?;
        self.partial_library = Some(PartialMpdLibrary {
            root, music_dir, has_confirmed_sources: !confirmed.is_empty(), _quarantine: Some(quarantine),
        });
        eprintln!("[Supervisor] source_admission=partial confirmed={} quarantined={}",
            confirmed.len(), manifest.sources.len() - confirmed.len());
        Ok(())
    }

    /// After a stop: the next start decides again which folders are confirmed.
    pub(crate) fn discard_partial_library(&mut self) {
        if self.process.is_none() { self.partial_library = None; }
    }

    /// No folder could be confirmed at the opening, and this is remembered.
    pub(crate) fn refused_every_folder(&self) -> bool {
        self.partial_library.as_ref().is_some_and(|scope| !scope.has_confirmed_sources)
    }

    /// Only after an admission that confirmed every folder.
    pub(crate) fn forget_refusal(&mut self) {
        if self.process.is_none() && self.refused_every_folder() { self.partial_library = None; }
    }

    pub(crate) fn uses_partial_library(&self) -> bool {
        self.partial_library.is_some()
    }

    fn start_admitted(&mut self,cfg:&AppConfig,existing:Option<&crate::InitialManagedGeneration<'_>>)->Result<LibrarySyncResult,String> {
        let requested_pipe = self.shared_eq_pipe.clone();
        self.start_admitted_with_eq_pipe(cfg, existing, requested_pipe, false)
    }
    fn start_admitted_with_eq_pipe(
        &mut self,
        cfg: &AppConfig,
        existing: Option<&crate::InitialManagedGeneration<'_>>,
        requested_pipe: Option<PathBuf>,
        preserve_mute: bool,
    ) -> Result<LibrarySyncResult, String> {
        self.start_admitted_with(cfg, requested_pipe, |supervisor| {
            supervisor.start_inner(cfg, existing, preserve_mute)
        })
    }
    fn start_admitted_with<F>(&mut self,cfg:&AppConfig,requested_pipe:Option<PathBuf>,start:F)->Result<LibrarySyncResult,String>
    where F: FnOnce(&mut Self)->Result<LibrarySyncResult,String> {
        self.route_generation = self.route_generation.saturating_add(1);
        self.route_operation = crate::audio_route::RouteOperationState::Transitioning;
        self.requested_shared_eq_pipe = Some(requested_pipe.clone());
        self.start_trace = crate::engine_start_diagnostics::StartTrace::new();
        let equalizer = requested_pipe.is_some();
        let result = start(self);
        self.requested_shared_eq_pipe = None;
        self.record_start_diagnostics(cfg, equalizer, result.as_ref().err());
        match result {
            Ok(library_sync) => {
                self.shared_eq_pipe = requested_pipe;
                self.health = MpdHealth::Available;
                self.applied_audio_route = if self.null_output_test_mode {
                    None
                } else {
                    let interpreted = crate::audio_route::interpret_legacy_route(
                        &cfg.audio_output_type,
                        &cfg.alsa_device,
                    );
                    interpreted.route.validate().ok().map(|_| interpreted.route)
                };
                self.route_operation = crate::audio_route::RouteOperationState::Stable;
                Ok(library_sync)
            }
            Err(error) => {
                self.health = MpdHealth::Unavailable(MpdUnavailableReason::StartupFailed);
                self.retire_analyzer_identity();
                self.route_operation = crate::audio_route::RouteOperationState::Failed;
                Err(error)
            }
        }
    }

    /// One diagnostic row per start. Best effort: it only queues a row for a writer
    /// thread and has no way to change the outcome of the start.
    fn record_start_diagnostics(&self, cfg: &AppConfig, equalizer: bool, error: Option<&String>) {
        if self.null_output_test_mode {
            return;
        }
        crate::engine_start_diagnostics::emit(self.start_trace.row(
            self.route_generation,
            crate::is_shared_output(cfg),
            equalizer,
            error.map(String::as_str),
        ));
    }

    fn start_inner(
        &mut self,
        cfg: &AppConfig,
        existing: Option<&crate::InitialManagedGeneration<'_>>,
        preserve_mute: bool,
    ) -> Result<LibrarySyncResult, String> {
        if let Some(admission)=existing {admission.validate(cfg)?;}
        if let Some(scope) = &self.partial_library {
            if !scope.has_confirmed_sources { return Err(crate::InitialManagedGeneration::ERROR.into()); }
            if existing.is_none() {
                // Recheck the already admitted origins before replacing the
                // owned daemon. This plans the scope without sending a command.
                crate::source_quarantine::check_command(&self.socket_path, "rescan", None)?;
            }
        }
        if self.null_output_test_mode && self.requested_eq_pipe().is_some() {
            return Err("NULL_OUTPUT_TEST_EQ_DISABLED".into());
        }
        // Resolve/validate an explicit development engine before stopping
        // the current owned MPD. No override keeps the established path.
        let eq_output = self.requested_eq_pipe().is_some();
        if eq_output && (self.pending_eq_reservation.is_none() || !self.reserved_start_in_progress) {return Err("EQ_FIFO_RESERVATION_REQUIRED".into())}
        self.start_trace.set_initial_admission(existing.is_some());
        self.start_trace.enter(crate::engine_start_diagnostics::Stage::Resolve);
        let resolve_started = Instant::now();
        let engine_result = crate::diagnostics::startup_stage("engine.resolve", crate::local_diagnostics::timed(crate::local_diagnostics::Stage::StartupEngineResolve, || if eq_output { crate::mpd_engine::MpdEngine::resolve_eq() } else { crate::mpd_engine::MpdEngine::resolve() }));
        if eq_output {
            crate::shared_dsp::diagnostics::event(
                "mpd.eq_runtime_validation",
                if engine_result.is_ok() { "ok" } else { "error" },
                Some(resolve_started.elapsed().as_millis()),
                serde_json::json!({"private_engine_selected": engine_result.is_ok(), "integrity_verified": engine_result.is_ok(), "code": engine_result.as_ref().err().map(|error| crate::shared_dsp::diagnostics::safe_error_code(error))}),
            );
        }
        self.start_trace.resolved(resolve_started.elapsed(), if eq_output { "mpd-eq" } else { "mpd-direct" });
        let engine = engine_result?;
        if self.requested_eq_pipe().is_some() && !crate::is_shared_output(cfg) { return Err("EQ_SHARED_ONLY".into()); }
        if self.requested_eq_pipe().is_some()
            && cfg.coordinated_audio_mode == Some(crate::config::CoordinatedAudioMode::Equalizer)
            && !engine.supports_coordinated_eq()
        {
            return Err("EQ_MPD_COORDINATED_MODE_UNSUPPORTED".into());
        }

        let is_shared = self.null_output_test_mode || cfg.audio_output_type == "pipewire"
            || cfg.audio_output_type == "shared"
            || cfg.alsa_device == "default";
        let configured_as_pipewire = !self.null_output_test_mode
            && (cfg.audio_output_type == "pipewire" || cfg.audio_output_type == "shared");
        let shared_volume_backend = (!self.null_output_test_mode && is_shared).then(|| {
            SharedVolumeBackend::detect(is_shared, configured_as_pipewire, preserve_mute)
        });

        if self.volume_backend == VolumeBackend::MpdSoftware && self.health == MpdHealth::Available {
            let pid = self.observed_process_pid().ok_or(crate::direct_volume::STALE)?;
            let socket = self.socket_path.clone();
            self.capture_shared_software_volume(|| AudioEngine::send_owned_command_to_socket(&socket, pid, "status"))?;
        } else if self.volume_backend == VolumeBackend::DirectEquipment && self.shared_software_volume.is_none() {
            // No previous Shared value is known: enter it silently rather than
            // copying Direct's unity gain or assuming a previous listening level.
            self.shared_software_volume = Some(0);
        }
        self.start_trace.enter(crate::engine_start_diagnostics::Stage::PreviousStop);
        crate::diagnostics::startup_stage("previous.stop", self.stop())
            .map_err(|e| format!("Falha ao encerrar a instância anterior do MPD: {}", e))?;
        self.health = MpdHealth::Starting;

        self.start_trace.enter(crate::engine_start_diagnostics::Stage::Config);
        crate::diagnostics::startup_stage("profile.ensure", crate::persistence::ensure_sonante_config_dir())?;

        let dir = Self::sonante_config_dir();
        // Remove arquivos de estado residuais para assegurar inicialização silenciosa
        let legacy_state = dir.join("mpd.state");
        if let Err(e) = fs::remove_file(&legacy_state) {
            if e.kind() != ErrorKind::NotFound {
                return Err(format!(
                    "Falha ao remover estado residual do MPD ({}): {}",
                    legacy_state.display(),
                    e
                ));
            }
        }

        let (conf_path, volume_backend, library_sync) =
            crate::diagnostics::startup_stage("config.ensure", crate::local_diagnostics::timed(crate::local_diagnostics::Stage::StartupEngineConfig, || self.ensure_config_file(cfg, shared_volume_backend, &engine, existing)))?;
        if eq_output {
            crate::shared_dsp::diagnostics::event(
                "mpd.eq_config_generated",
                "ok",
                None,
                serde_json::json!({"private_fifo_output": self.requested_eq_pipe().is_some(), "shared_route": crate::is_shared_output(cfg), "analyzer_control_enabled": self.analyzer_control_enabled()}),
            );
        }
        self.start_trace.enter(crate::engine_start_diagnostics::Stage::RuntimePrepare);
        let runtime_prepare_started = Instant::now();
        let runtime_prepare_result = crate::diagnostics::startup_stage("runtime.prepare", crate::local_diagnostics::timed(crate::local_diagnostics::Stage::StartupEngineRuntime, || self.prepare_runtime_files()));
        self.start_trace.runtime_prepared(runtime_prepare_started.elapsed());
        runtime_prepare_result?;

        if let Some(admission)=existing {
            self.start_trace.enter(crate::engine_start_diagnostics::Stage::Admission);
            if let Err(error)=admission.validate(cfg){return Err(self.cleanup_after_start_failure(error));}
        }

        println!(
            "[Supervisor] Starting MPD: route={}, processing={}, generation={}, buffer={} KB",
            if crate::is_shared_output(cfg) {
                "shared"
            } else {
                "direct"
            },
            if eq_output { "equalizer" } else { "off" },
            self.route_generation,
            cfg.audio_buffer_size_kb
        );

        let mpd_start = Instant::now();
        let mpd_result = self.start_owned_engine(&engine, &conf_path, cfg, existing);
        if eq_output {
            crate::shared_dsp::diagnostics::event(
                "mpd.eq_process_start",
                if mpd_result.is_ok() { "ok" } else { "error" },
                Some(mpd_start.elapsed().as_millis()),
                serde_json::json!({"owned_process_confirmed": mpd_result.is_ok(), "code": mpd_result.as_ref().err().map(|error| crate::shared_dsp::diagnostics::safe_error_code(error))}),
            );
        }
        mpd_result?;
        // The isolated null profile deliberately defines no analyzer output.
        // Do not query a nonexistent physical/FIFO output or suggest fallback.
        let pid = self.process.as_ref().ok_or(crate::direct_volume::STALE)?.id();
        let analyzer_instance = if self.analyzer_control_enabled() {
            match crate::analyzer::MpdIdentity::new(pid, Some(&self.analyzer_fifo_path_for_instance())).and_then(|instance| {
                crate::analyzer::set_output_disabled(&self.socket_path, &instance)?;
                Ok(instance)
            }) {
                Ok(instance) => Some(instance),
                Err(error) => {
                    eprintln!("[Analyzer] Capture unavailable after MPD startup: {}",
                        crate::diagnostics::error_summary(&error));
                    None
                }
            }
        } else { None };
        if volume_backend == VolumeBackend::DirectEquipment {
            match DirectVolumeSession::initialize(|cmd| AudioEngine::send_owned_command_to_socket(&self.socket_path, pid, cmd)) {
                Ok(session) => {
                    if cfg.direct_muted {
                        if let Err(error)=session.set_mute(true,false,&session.token(),|cmd|AudioEngine::send_owned_command_to_socket(&self.socket_path,pid,cmd)) {
                            return Err(self.cleanup_after_start_failure(error));
                        }
                    }
                    self.direct_volume = Some(session);
                },
                Err(error) => return Err(self.cleanup_after_start_failure(error)),
            }
        } else if volume_backend == VolumeBackend::MpdSoftware {
            let initial_volume = if preserve_mute { Some(0) } else { self.shared_software_volume };
            if let Some(value) = initial_volume {
                // The MPD is stopped. Use the required mute or the level observed in
                // the previous Shared software session.
                if let Err(error) = crate::direct_volume::restore_shared_software(value, |cmd| AudioEngine::send_owned_command_to_socket(&self.socket_path, pid, cmd)) {
                    return Err(self.cleanup_after_start_failure(error));
                }
            }
        }
        self.shared_volume_backend = shared_volume_backend;
        self.volume_backend = volume_backend;
        self.shared_mute_generation = self.shared_mute_generation.wrapping_add(1);
        self.shared_mute = Default::default();
        self.engine_evidence = engine.evidence(is_shared);
        if let Some(admission)=existing {
            if let Err(error)=admission.validate(cfg){return Err(self.cleanup_after_start_failure(error));}
        }
        if let Some(gate)=&self.playback_gate {
            if self.null_output_test_mode {
                gate.bind_null_output_test();
            } else {
                gate.bind(cfg,pid,self.direct_volume.clone());
            }
        }
        self.analyzer_instance = analyzer_instance;
        Ok(library_sync)
    }

    // The ordinary launch, environment and stderr remain unchanged. Only a
    // failed, reaped startup can enter the read-only diagnostic probe below.
    fn start_owned_engine(&mut self, engine: &crate::mpd_engine::MpdEngine, conf_path: &Path,
        cfg: &AppConfig, existing: Option<&crate::InitialManagedGeneration<'_>>) -> Result<(), String> {
        self.log_shared_runtime(cfg);
        let mut compatibility = false;
        loop {
            self.startup_early_exit = false;
            self.startup_cleanup_confirmed = false;
            self.health = MpdHealth::Starting;
            let started = Instant::now();
            let mut command = Command::new(engine.program());
            command.arg("--no-daemon").arg(conf_path);
            if compatibility {
                command.env("OPENBLAS_NUM_THREADS", "1").env("OMP_NUM_THREADS", "1");
            }
            self.start_trace.enter(crate::engine_start_diagnostics::Stage::Spawn);
            let child = match spawn_owned_mpd(command) {
                Ok(child) => child,
                Err(error) => {
                    let failure = format!("Falha ao executar o processo do MPD: {}", error);
                    let cleanup = self.cleanup_owned_runtime_files(None, false);
                    self.start_trace.failed("spawn_failed", None, Some(if cleanup.is_ok() { "confirmed" } else { "failed" }));
                    return match cleanup {
                        Ok(()) => Err(failure),
                        Err(cleanup_error) => Err(format!("{}; cleanup: {}", failure, cleanup_error)),
                    };
                }
            };
            self.start_trace.spawned(child.id());
            self.start_trace.enter(crate::engine_start_diagnostics::Stage::Identity);
            let identity = crate::local_diagnostics::timed(crate::local_diagnostics::Stage::StartupEngineVerify,
                || engine.verify_child(&child));
            self.verified_engine_sha = identity.as_ref().ok().and_then(|_| engine.sha256().map(str::to_owned));
            self.owned_process_eq_pipe = identity
                .as_ref()
                .ok()
                .map(|_| self.requested_eq_pipe().map(Path::to_path_buf));
            if self.requested_eq_pipe().is_some(){self.eq_reservation=self.pending_eq_reservation.take();}
            self.process = Some(child);
            let result = match identity {
                Ok(()) => {
                    let wait_started = Instant::now();
                    self.start_trace.enter(crate::engine_start_diagnostics::Stage::WaitSocket);
                    let wait = self.wait_for_startup(50, Duration::from_millis(50));
                    let elapsed = wait_started.elapsed();
                    match wait {
                        Ok(()) => {
                            crate::local_diagnostics::record_startup_wait(
                                elapsed, None, None, None, None, None,
                            );
                            Ok(())
                        }
                        Err(failure) => {
                            self.start_trace.failed(failure.reason, failure.last_observation, Some(failure.cleanup_outcome));
                            crate::local_diagnostics::record_startup_wait(
                                elapsed,
                                Some(&failure.primary_message),
                                Some(failure.reason),
                                failure.last_observation,
                                Some(failure.cleanup_outcome),
                                failure.cleanup_error_summary.as_deref(),
                            );
                            Err(failure.message)
                        }
                    }
                }
                Err(error) => {
                    // A pre-main abort may exit before /proc/PID/exe can be opened.
                    // A hash mismatch or any other identity failure never qualifies.
                    if error == "Não foi possível conferir a identidade do MPD." {
                        self.startup_early_exit = self.process.as_mut().and_then(|child| child.try_wait().ok())
                            .flatten().is_some_and(|status| status.code() == Some(1));
                    }
                    Err(self.cleanup_after_start_failure(error))
                }
            };
            if compatibility {
                crate::local_diagnostics::observe(crate::local_diagnostics::Stage::StartupEngineCompatibilityRetry,
                    started.elapsed(), &result);
            }
            match result {
                Ok(()) => return Ok(()),
                Err(failure) => {
                    self.start_trace.note_early_exit(self.startup_early_exit);
                    if compatibility || !self.startup_early_exit || !self.startup_cleanup_confirmed || self.process.is_some() {
                        return Err(failure);
                    }
                    let confirmed = crate::local_diagnostics::timed(crate::local_diagnostics::Stage::StartupEngineCompatibilityProbe,
                        || self.probe_early_thread_failure(engine.program()));
                    match confirmed {
                        Ok(true) => {},
                        Ok(false) => return Err(failure),
                        Err(probe_error) => return Err(format!("{failure}; {probe_error}")),
                    }
                    // Revalidate the original admission and recreate only the owned
                    // runtime FIFO. Never repeat library publication or change config.
                    if let Some(admission) = existing { admission.validate(cfg)?; }
                    self.prepare_runtime_files()?;
                    eprintln!("[Supervisor] MPD pre-main background-thread failure confirmed; retrying once with child-only compatibility limits.");
                    compatibility = true;
                    self.start_trace.note_compatibility_retry();
                }
            }
        }
    }

    fn log_shared_runtime(&self, cfg: &AppConfig) {
        if self.null_output_test_mode
            || !(cfg.audio_output_type == "shared"
                || cfg.audio_output_type == "pipewire"
                || cfg.alsa_device == "default")
        {
            return;
        }
        let runtime = std::env::var_os("PIPEWIRE_RUNTIME_DIR")
            .or_else(|| std::env::var_os("XDG_RUNTIME_DIR"))
            .map(PathBuf::from);
        let runtime_valid = runtime.as_ref().is_some_and(|path| {
            path.is_absolute()
                && fs::symlink_metadata(path).is_ok_and(|metadata| {
                    metadata.is_dir()
                        && !metadata.file_type().is_symlink()
                        && metadata.uid() == unsafe { libc::geteuid() }
                })
        });
        let socket_present = runtime.as_ref().is_some_and(|path| {
            fs::symlink_metadata(path.join("pipewire-0")).is_ok_and(|metadata| {
                metadata.file_type().is_socket()
                    && metadata.uid() == unsafe { libc::geteuid() }
            })
        });
        eprintln!(
            "[Supervisor] Shared session: runtime_valid={}, pipewire_socket_present={}, runtime_override_present={}, remote_override_present={}",
            runtime_valid,
            socket_present,
            std::env::var_os("PIPEWIRE_RUNTIME_DIR").is_some(),
            std::env::var_os("PIPEWIRE_REMOTE").is_some(),
        );
    }

    // Upstream --version exits before loading configuration or initializing
    // audio/database. This runs only after startup exited(1) AND cleanup succeeded.
    // Capture a bounded stderr exclusively for the short probe, not the player.
    fn probe_early_thread_failure(&mut self, program: &Path) -> Result<bool, String> {
        if self.process.is_some() { return Err("MPD_STARTUP_PROBE_UNCONFIRMED".into()); }
        let mut command = Command::new(program);
        command.arg("--version").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
        let child = spawn_private_mpd(&mut command).map_err(|_| "MPD_STARTUP_PROBE_UNCONFIRMED")?;
        self.owned_process_eq_pipe = Some(None);
        self.process = Some(child);
        let result = (|| {
            let mut stderr = self.process.as_mut().and_then(|child| child.stderr.take())
                .ok_or("MPD_STARTUP_PROBE_UNCONFIRMED")?;
            let fd = stderr.as_raw_fd();
            let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
            if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
                return Err("MPD_STARTUP_PROBE_UNCONFIRMED".into());
            }
            let deadline = Instant::now() + Duration::from_secs(1);
            let mut bytes = Vec::new();
            let mut eof = false;
            loop {
                let mut buffer = [0u8; 512];
                loop {
                    if Instant::now() >= deadline { return Err("MPD_STARTUP_PROBE_TIMEOUT".into()); }
                    match stderr.read(&mut buffer) {
                        Ok(0) => { eof = true; break; },
                        Ok(count) => {
                            if bytes.len() + count > 16 * 1024 { return Err("MPD_STARTUP_PROBE_OUTPUT_LIMIT".into()); }
                            bytes.extend_from_slice(&buffer[..count]);
                        }
                        Err(error) if error.kind() == ErrorKind::WouldBlock => break,
                        Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                        Err(_) => return Err("MPD_STARTUP_PROBE_UNCONFIRMED".into()),
                    }
                }
                let status = self.process.as_mut().ok_or("MPD_STARTUP_PROBE_UNCONFIRMED")?
                    .try_wait().map_err(|_| "MPD_STARTUP_PROBE_UNCONFIRMED")?;
                if let Some(status) = status {
                    if eof { return Ok(status.code() == Some(1) && Self::is_early_thread_failure(&bytes)); }
                }
                if Instant::now() >= deadline { return Err("MPD_STARTUP_PROBE_TIMEOUT".into()); }
                thread::sleep(Duration::from_millis(10));
            }
        })();
        // stop retains the owned Child if termination cannot be confirmed.
        // Never retry or lose ownership when the diagnostic process cannot stop.
        match self.stop() {
            Ok(()) => result,
            Err(_) => Err("MPD_STARTUP_PROBE_CLEANUP_UNCONFIRMED".into()),
        }
    }

    fn is_early_thread_failure(bytes: &[u8]) -> bool {
        const MESSAGE: &str = "Background threads were detected before MPD could initialize.";
        let Ok(text) = std::str::from_utf8(bytes) else { return false; };
        text.lines().any(|line| {
            let message = line.strip_prefix("exception: ").unwrap_or(line);
            message.strip_prefix(MESSAGE).is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
        })
    }

    fn prepare_runtime_files(&mut self) -> Result<(), String> {
        let socket_path = Path::new(&self.socket_path);
        let runtime_dir = socket_path.parent().ok_or_else(|| {
            format!(
                "O socket do MPD não possui diretório pai: {}",
                socket_path.display()
            )
        })?;
        fs::create_dir_all(runtime_dir).map_err(|e| {
            format!(
                "Falha ao criar diretório de runtime do MPD ({}): {}",
                runtime_dir.display(),
                e
            )
        })?;
        fs::set_permissions(runtime_dir, fs::Permissions::from_mode(0o700)).map_err(|e| {
            format!(
                "Falha ao proteger diretório de runtime do MPD ({}): {}",
                runtime_dir.display(),
                e
            )
        })?;

        if socket_path.exists() {
            if UnixStream::connect(socket_path).is_ok() {
                return Err(format!(
                    "O socket do MPD já está em uso por uma instância não controlada: {}",
                    socket_path.display()
                ));
            }
            Self::remove_runtime_file(socket_path, "socket MPD stale")?;
        }

        Self::remove_runtime_file(&self.pid_path, "PID file MPD stale")?;
        let fifo_path = self.analyzer_fifo_path_for_instance();
        Self::prepare_analyzer_fifo_path(&fifo_path)?;
        self.owns_analyzer_fifo = true;
        let inode = fs::metadata(&fifo_path)
            .map_err(|e| format!("Falha ao consultar FIFO preparado: {}", e))?
            .ino();
        println!(
            "[Supervisor] Analyzer FIFO prepared before MPD spawn: inode={}, mode=0600.",
            inode
        );
        Ok(())
    }

    pub(crate) fn prepare_analyzer_fifo_path(path: &Path) -> Result<(), String> {
        match fs::symlink_metadata(path) {
            Ok(metadata) => {
                if !metadata.file_type().is_fifo() {
                    return Err(format!(
                        "O caminho reservado ao analyzer não é um FIFO: {}",
                        path.display()
                    ));
                }
                Self::remove_runtime_file(path, "FIFO antigo do analyzer")?;
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!(
                    "Falha ao inspecionar FIFO do analyzer ({}): {}",
                    path.display(),
                    error
                ));
            }
        }

        let path_bytes = path.as_os_str().as_encoded_bytes();
        let c_path = CString::new(path_bytes)
            .map_err(|_| "O caminho do FIFO do analyzer contém NUL.".to_string())?;
        let result = unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) };
        if result != 0 {
            return Err(format!(
                "Falha ao criar FIFO do analyzer ({}): {}",
                path.display(),
                std::io::Error::last_os_error()
            ));
        }
        if let Err(error) = fs::set_permissions(path, fs::Permissions::from_mode(0o600)) {
            let cleanup = Self::remove_runtime_file(path, "FIFO inseguro do analyzer");
            let failure = format!(
                "Falha ao proteger FIFO do analyzer ({}): {}",
                path.display(),
                error
            );
            return match cleanup {
                Ok(()) => Err(failure),
                Err(cleanup_error) => Err(format!("{}; cleanup: {}", failure, cleanup_error)),
            };
        }
        Ok(())
    }

    fn wait_for_startup(
        &mut self,
        attempts: usize,
        delay: Duration,
    ) -> Result<(), StartupWaitFailure> {
        let mut last_observation = "socket_not_observed";
        for _ in 0..attempts {
            let (child_pid, child_status) = {
                let Some(child) = self.process.as_mut() else {
                    return Err(self.startup_wait_failure(
                        StartupReadinessError::ProcessMissing.code(),
                        None,
                        "Processo MPD ausente durante a inicialização.".to_string(),
                    ));
                };
                (child.id(), child.try_wait())
            };

            match child_status {
                Ok(Some(status)) => {
                    self.startup_early_exit = status.code() == Some(1);
                    let message = format!(
                        "O processo MPD encerrou antes de criar o socket (status: {}).",
                        status
                    );
                    return Err(self.startup_wait_failure(
                        StartupReadinessError::ProcessExited.code(),
                        None,
                        message,
                    ));
                }
                Ok(None) => {}
                Err(e) => {
                    return Err(self.startup_process_query_failure(e));
                }
            }

            if Path::new(&self.socket_path).exists() {
                self.start_trace.socket_seen();
                match self.validate_started_process(child_pid) {
                    Ok(StartupReadiness::Ready) => {
                        self.start_trace.greeting_ok();
                        self.owns_runtime_files = true;
                        println!("[Supervisor] MPD instance started successfully.");
                        return Ok(());
                    }
                    Ok(StartupReadiness::Waiting(observation)) => last_observation = observation,
                    Err((reason, e)) => {
                        return Err(self.startup_wait_failure(reason.code(), None, e));
                    }
                }
            } else {
                last_observation = "socket_not_observed";
            }

            thread::sleep(delay);
        }

        Err(self.startup_wait_failure(
            "startup_timeout",
            Some(last_observation),
            "Tempo esgotado aguardando o socket do MPD inicializar.".to_string(),
        ))
    }

    fn validate_started_process(
        &self,
        expected_pid: u32,
    ) -> Result<StartupReadiness, (StartupReadinessError, String)> {
        match self
            .read_pid_identity(expected_pid)
            .map_err(|error| (StartupReadinessError::PidReadFailed, error))?
        {
            PidFileIdentity::Missing => return Ok(StartupReadiness::Waiting("pid_missing")),
            PidFileIdentity::Matches => {}
            PidFileIdentity::Mismatch => {
                return Err((StartupReadinessError::PidMismatch, format!(
                    "O PID file do MPD não pertence ao processo iniciado (PID esperado: {}).",
                    expected_pid
                )));
            }
            PidFileIdentity::Invalid => {
                return Err((
                    StartupReadinessError::PidInvalid,
                    "O PID file do MPD contém uma identidade inválida.".to_string(),
                ));
            }
        }

        let stream = match UnixStream::connect(&self.socket_path) {
            Ok(stream) => stream,
            Err(_) => return Ok(StartupReadiness::Waiting("socket_connect_failed")),
        };
        stream
            .set_read_timeout(Some(Duration::from_millis(200)))
            .map_err(|e| {
                (
                    StartupReadinessError::HandshakeFailed,
                    format!("Falha ao configurar timeout do handshake MPD: {}", e),
                )
            })?;
        let mut greeting = String::new();
        BufReader::new(stream)
            .read_line(&mut greeting)
            .map_err(|e| {
                (
                    StartupReadinessError::HandshakeFailed,
                    format!("Falha ao ler o handshake do MPD: {}", e),
                )
            })?;
        if !Self::is_valid_greeting(&greeting) {
            return Err((
                StartupReadinessError::GreetingInvalid,
                "O socket criado não respondeu com um handshake MPD válido.".to_string(),
            ));
        }

        Ok(StartupReadiness::Ready)
    }

    fn is_valid_greeting(greeting: &str) -> bool {
        greeting.starts_with("OK MPD ") && greeting.ends_with('\n')
    }

    fn cleanup_after_start_failure(&mut self, failure: String) -> String {
        self.cleanup_after_start_failure_details(failure).0
    }

    fn cleanup_after_start_failure_details(&mut self, failure: String) -> (String, Option<String>) {
        self.startup_cleanup_confirmed = false;
        match self.stop() {
            Ok(()) => {
                self.startup_cleanup_confirmed = true;
                (failure, None)
            }
            Err(cleanup_error) => {
                (
                    format!("{} Falha adicional no cleanup: {}", failure, cleanup_error),
                    Some(cleanup_error),
                )
            }
        }
    }

    fn startup_wait_failure(
        &mut self,
        reason: &'static str,
        last_observation: Option<&'static str>,
        message: String,
    ) -> StartupWaitFailure {
        let primary_message = message.clone();
        let (message, cleanup_error) = self.cleanup_after_start_failure_details(message);
        StartupWaitFailure {
            primary_message,
            message,
            reason,
            last_observation,
            cleanup_outcome: if self.startup_cleanup_confirmed {
                "confirmed"
            } else {
                "failed"
            },
            cleanup_error_summary: cleanup_error
                .as_deref()
                .map(crate::diagnostics::error_summary),
        }
    }

    fn startup_process_query_failure(&mut self, error: std::io::Error) -> StartupWaitFailure {
        let message = format!(
            "Falha ao consultar o processo MPD durante a inicialização: {}",
            error
        );
        self.startup_wait_failure(
            StartupReadinessError::ProcessQueryFailed.code(),
            None,
            message,
        )
    }

    fn read_pid_identity(&self, expected_pid: u32) -> Result<PidFileIdentity, String> {
        match fs::read_to_string(&self.pid_path) {
            Ok(content) => Ok(match content.trim().parse::<u32>() {
                Ok(pid) if pid == expected_pid => PidFileIdentity::Matches,
                Ok(_) => PidFileIdentity::Mismatch,
                Err(_) => PidFileIdentity::Invalid,
            }),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(PidFileIdentity::Missing),
            Err(e) => Err(format!(
                "Falha ao ler PID file do MPD ({}): {}",
                self.pid_path.display(),
                e
            )),
        }
    }

    fn can_request_socket_shutdown(
        has_owned_child: bool,
        owns_runtime_files: bool,
        pid_identity: &PidFileIdentity,
    ) -> bool {
        has_owned_child && owns_runtime_files && matches!(pid_identity, PidFileIdentity::Matches)
    }

    fn request_graceful_shutdown(&self, expected_pid: u32) -> Result<bool, String> {
        if !Path::new(&self.socket_path).exists() {
            return Ok(false);
        }

        let pid_identity = self.read_pid_identity(expected_pid)?;
        if !Self::can_request_socket_shutdown(true, self.owns_runtime_files, &pid_identity) {
            eprintln!(
                "[Supervisor] Inconsistent PID file; shutdown will use the owned Child handle."
            );
            return Ok(false);
        }

        let mut stream = UnixStream::connect(&self.socket_path)
            .map_err(|e| format!("Falha ao conectar ao socket para encerrar o MPD: {}", e))?;
        stream
            .set_read_timeout(Some(Duration::from_millis(200)))
            .map_err(|e| format!("Falha ao configurar timeout de leitura do shutdown: {}", e))?;
        stream
            .set_write_timeout(Some(Duration::from_millis(200)))
            .map_err(|e| format!("Falha ao configurar timeout de shutdown do MPD: {}", e))?;
        let mut reader = BufReader::new(
            stream
                .try_clone()
                .map_err(|e| format!("Falha ao preparar leitura do shutdown MPD: {}", e))?,
        );
        let mut greeting = String::new();
        let greeting_bytes = reader
            .read_line(&mut greeting)
            .map_err(|e| format!("Falha ao ler handshake durante shutdown do MPD: {}", e))?;
        if greeting_bytes == 0 || !Self::is_valid_greeting(&greeting) {
            return Err("Handshake inválido durante shutdown do MPD.".to_string());
        }
        stream
            .write_all(b"stop\n")
            .map_err(|e| format!("Falha ao solicitar parada do MPD: {}", e))?;
        stream
            .flush()
            .map_err(|e| format!("Falha ao concluir solicitação de parada do MPD: {}", e))?;
        Self::read_command_ok(&mut reader, "stop")?;
        stream
            .write_all(b"kill\n")
            .map_err(|e| format!("Falha ao solicitar shutdown gracioso do MPD: {}", e))?;
        stream
            .flush()
            .map_err(|e| format!("Falha ao concluir solicitação de shutdown do MPD: {}", e))?;
        Ok(true)
    }

    fn read_command_ok<R: BufRead>(reader: &mut R, command: &str) -> Result<(), String> {
        loop {
            let mut line = String::new();
            let bytes = reader.read_line(&mut line).map_err(|e| {
                format!("Falha ao ler resposta ao comando {} do MPD: {}", command, e)
            })?;
            if bytes == 0 {
                return Err(format!(
                    "O MPD encerrou a conexão antes de confirmar o comando {}.",
                    command
                ));
            }
            let response = line.trim_end_matches(['\r', '\n']);
            if response == "OK" {
                return Ok(());
            }
            if response.starts_with("ACK") {
                return Err(format!("O MPD recusou o comando {}: {}", command, response));
            }
        }
    }

    fn wait_for_child_exit(
        child: &mut Child,
        attempts: usize,
        delay: Duration,
    ) -> Result<bool, String> {
        for _ in 0..attempts {
            match child.try_wait() {
                Ok(Some(_)) => return Ok(true),
                Ok(None) => thread::sleep(delay),
                Err(e) => return Err(format!("Falha ao consultar término do processo MPD: {}", e)),
            }
        }
        Ok(false)
    }

    fn force_stop_child(child: &mut Child) -> Result<(), String> {
        if let Err(kill_error) = child.kill() {
            match child.try_wait() {
                Ok(Some(_)) => return Ok(()),
                Ok(None) | Err(_) => {
                    return Err(format!(
                        "Falha ao encerrar o processo MPD controlado: {}",
                        kill_error
                    ));
                }
            }
        }

        child
            .wait()
            .map(|_| ())
            .map_err(|e| format!("Falha ao aguardar o processo MPD encerrado: {}", e))
    }

    fn remove_runtime_file(path: &Path, description: &str) -> Result<(), String> {
        match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!(
                "Falha ao remover {} ({}): {}",
                description,
                path.display(),
                e
            )),
        }
    }

    fn cleanup_owned_runtime_files(
        &mut self,
        expected_pid: Option<u32>,
        pid_was_confirmed: bool,
    ) -> Result<(), String> {
        let pid_is_still_owned = match expected_pid {
            Some(pid) => matches!(self.read_pid_identity(pid)?, PidFileIdentity::Matches),
            None => false,
        };
        let ownership_confirmed =
            self.owns_runtime_files || pid_was_confirmed || pid_is_still_owned;
        if !ownership_confirmed && !self.owns_analyzer_fifo {
            return Ok(());
        }

        let socket_result = if ownership_confirmed {
            Self::remove_runtime_file(Path::new(&self.socket_path), "socket MPD")
        } else {
            Ok(())
        };
        let pid_result = if ownership_confirmed && pid_is_still_owned {
            Self::remove_runtime_file(&self.pid_path, "PID file MPD")
        } else {
            Ok(())
        };
        let fifo_path = self.analyzer_fifo_path_for_instance();
        let fifo_result = if self.owns_analyzer_fifo {
            Self::remove_runtime_file(&fifo_path, "FIFO do analyzer após término do MPD")
        } else {
            Ok(())
        };

        let mut failures = Vec::new();
        if let Err(error) = socket_result {
            failures.push(error);
        }
        if let Err(error) = pid_result {
            failures.push(error);
        }
        match fifo_result {
            Ok(()) => {
                if self.owns_analyzer_fifo {
                    println!("[Supervisor] Analyzer FIFO removed after MPD process termination.");
                }
                self.owns_analyzer_fifo = false;
            }
            Err(error) => failures.push(error),
        }
        if failures.is_empty() {
            self.owns_runtime_files = false;
            Ok(())
        } else {
            Err(failures.join("; "))
        }
    }

    pub fn stop(&mut self) -> Result<(), String> {
        self.retire_analyzer_identity();
        if let Some(session) = self.direct_volume.take() { session.invalidate(); }
        if let Some(gate)=&self.playback_gate {gate.clear();}
        self.engine_evidence = None;
        self.verified_engine_sha = None;
        self.health = MpdHealth::Stopping;
        self.volume_backend = VolumeBackend::Unavailable;
        if let Some(mut child) = self.process.take() {
            let child_pid = child.id();
            let pid_was_confirmed = matches!(
                self.read_pid_identity(child_pid),
                Ok(PidFileIdentity::Matches)
            );
            let already_exited = match child.try_wait() {
                Ok(Some(_)) => true,
                Ok(None) => false,
                Err(e) => {
                    eprintln!(
                        "[Supervisor] Failed to query MPD Child before shutdown: {}",
                        crate::diagnostics::error_summary(&e)
                    );
                    false
                }
            };

            if !already_exited {
                if let Err(e) = self.request_graceful_shutdown(child_pid) {
                    eprintln!(
                        "[Supervisor] Graceful shutdown failed: {}. Using the owned Child handle as fallback.",
                        crate::diagnostics::error_summary(&e)
                    );
                }

                let exited =
                    match Self::wait_for_child_exit(&mut child, 8, Duration::from_millis(50)) {
                        Ok(exited) => exited,
                        Err(e) => {
                            eprintln!("[Supervisor] Child exit wait failed: {}. Forcing termination through the owned Child handle.", crate::diagnostics::error_summary(&e));
                            false
                        }
                    };

                if !exited {
                    if let Err(e) = Self::force_stop_child(&mut child) {
                        self.process = Some(child);
                        return Err(e);
                    }
                }
            }

            self.clear_stopped_output_association();
            return self.cleanup_owned_runtime_files(Some(child_pid), pid_was_confirmed);
        }

        self.clear_stopped_output_association();
        self.cleanup_owned_runtime_files(None, false)
    }
}

impl Drop for MpdSupervisor {
    fn drop(&mut self) {
        if let Err(e) = self.stop() {
            eprintln!(
                "[Supervisor] Final MPD cleanup failed: {}",
                crate::diagnostics::error_summary(&e)
            );
        }
        let _=self.confirm_eq_fifo_release();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEST_ID: AtomicU64 = AtomicU64::new(0);

    /// Writes the engine configuration the application would write, for tools/audio-check.
    /// Refuses to run unless the whole profile lives under the directory given to it.
    #[test]
    #[ignore = "writes the engine configuration for tools/audio-check"]
    fn export_engine_config_for_audio_check() {
        let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} is required"));
        let root = PathBuf::from(var("SONANTE_AUDIO_CHECK_ROOT"));
        for path in [MpdSupervisor::sonante_config_dir(), MpdSupervisor::runtime_dir(), dirs::data_local_dir().unwrap()] {
            assert!(path.starts_with(&root), "profile outside the check directory: {}", path.display());
        }
        let engine = crate::mpd_engine::MpdEngine::startup_fixture(
            PathBuf::from(var("SONANTE_AUDIO_CHECK_ENGINE")), Some(var("SONANTE_AUDIO_CHECK_ENGINE_SHA256")));
        let mut cfg = AppConfig {
            audio_output_type: "alsa".into(),
            alsa_device: var("SONANTE_AUDIO_CHECK_DEVICE"),
            dop_enabled: var("SONANTE_AUDIO_CHECK_DOP") == "yes",
            local_folders: vec![var("SONANTE_AUDIO_CHECK_MUSIC")],
            ..AppConfig::default()
        };
        let mut supervisor = MpdSupervisor::new_with_runtime_paths(&root.join("mpd.socket"), &root.join("mpd.pid"));
        // The equalizer route: the engine writes into a pipe that stands for CamillaDSP.
        if std::env::var_os("SONANTE_AUDIO_CHECK_EQ").is_some() {
            use std::os::unix::fs::DirBuilderExt;
            let directory = MpdSupervisor::runtime_dir().join(format!("shared-eq-{}", "0".repeat(32)));
            fs::DirBuilder::new().recursive(true).mode(0o700).create(&directory).unwrap();
            // The engine reports a stalled pipe into this file; empty means none.
            let marker = directory.join("continuity.state");
            fs::write(&marker, b"").unwrap();
            fs::set_permissions(&marker, fs::Permissions::from_mode(0o600)).unwrap();
            let pipe = directory.join("pcm.f32le");
            let path = std::ffi::CString::new(pipe.as_os_str().as_encoded_bytes()).unwrap();
            // SAFETY: a path that lives through the call.
            assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
            fs::set_permissions(&pipe, fs::Permissions::from_mode(0o600)).unwrap();
            cfg.audio_output_type = "pipewire".into();
            cfg.alsa_device = "default".into();
            cfg.coordinated_audio_mode = Some(crate::config::CoordinatedAudioMode::Equalizer);
            if let Ok(preset) = std::env::var("SONANTE_AUDIO_CHECK_PRESET") {
                let output = root.join("dsp-out.raw").to_string_lossy().into_owned();
                let camilla = crate::shared_dsp::audio_check_config(&preset, &pipe, &output);
                fs::write(root.join("camilla.json"), camilla.to_string()).unwrap();
            }
            supervisor.shared_eq_pipe = Some(pipe);
        }
        let (conf, _, _) = supervisor.ensure_config_file(&cfg, None, &engine, None).unwrap();
        fs::copy(conf, root.join("app-mpd.conf")).unwrap();
    }

    fn test_runtime_paths(test_name: &str) -> (PathBuf, PathBuf, PathBuf) {
        let id = NEXT_TEST_ID.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir()
            .join("sonante-supervisor-tests")
            .join(format!("{}-{}-{}", std::process::id(), test_name, id));
        fs::create_dir_all(&dir).expect("deve criar diretório temporário do teste");
        // Fixture identity must survive a symlinked Cargo target/cache directory.
        let dir = fs::canonicalize(dir).unwrap();
        let socket_path = dir.join("mpd.socket");
        let pid_path = dir.join("mpd.pid");
        (dir, socket_path, pid_path)
    }

    #[test]
    fn the_equalizer_route_refuses_to_start_with_a_crossed_sample_format() {
        use crate::shared_dsp::{formats_match, CAPTURE_FORMAT, ENGINE_FORMAT};
        assert!(formats_match(ENGINE_FORMAT, CAPTURE_FORMAT));
        for (engine, capture) in [("48000:32:2", CAPTURE_FORMAT), (ENGINE_FORMAT, "S32_LE"),
            ("48000:32:2", "S32_LE"), (ENGINE_FORMAT, ""), ("44100:f:2", CAPTURE_FORMAT)] {
            assert!(!formats_match(engine, capture), "{engine} with {capture:?}");
        }
        let (root, socket, pid) = test_runtime_paths("eq-format");
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let pipe = root.join("pcm.f32le");
        let path = std::ffi::CString::new(pipe.as_os_str().as_encoded_bytes()).unwrap();
        // SAFETY: a path that lives through the call.
        assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
        let mut supervisor = MpdSupervisor::new_with_runtime_paths(&socket, &pid);
        for stale in ["", "S32_LE"] {
            let reservation = crate::shared_dsp::fifo::test_reservation_reading(pipe.clone(), stale);
            let refused = supervisor.start_reserved_eq_output(&AppConfig::default(), reservation, false);
            assert_eq!(refused.err().as_deref(), Some("EQ_PCM_FORMAT_MISMATCH"), "{stale:?}");
            assert!(!supervisor.has_eq_reservation());
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn mpg123_is_disabled_only_for_an_engine_with_libmad() {
        let (root, _, _) = test_runtime_paths("mad-probe");
        for (name, decoders, expected) in [("with", " [mpg123] mp3\n [mad] mp3 mp2", true), ("without", " [mpg123] mp3", false)] {
            let program = root.join(name);
            fs::write(&program, format!("#!/bin/sh\nprintf 'Decoder plugins:\\n{}\\n'\n", decoders.replace('\n', "\\n"))).unwrap();
            fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
            let engine = crate::mpd_engine::MpdEngine::startup_fixture(program, None);
            let section = MpdSupervisor::mp3_decoder_section(engine.has_mad_decoder());
            assert_eq!(section.contains("plugin \"mpg123\"") && section.contains("enabled \"no\""), expected, "{name}");
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_the_equalizer_engine_with_soxr_gets_the_soxr_resampler() {
        let eq = format!("audio_output {{\n    type \"fifo\"\n    name \"{}\"\n}}", MpdSupervisor::SHARED_EQ_OUTPUT_NAME);
        let other = MpdSupervisor::audio_output_section(true, "default", "no", None).unwrap();
        let section = MpdSupervisor::equalizer_resampler_section(&eq, || true);
        assert!(section.contains("resampler {") && section.contains("plugin \"soxr\"") && section.contains("quality \"high\""));
        assert_eq!(MpdSupervisor::equalizer_resampler_section(&eq, || false), "");
        assert_eq!(MpdSupervisor::equalizer_resampler_section(&other, || true), "");

        // What the engine declares decides it.
        let (root, _, _) = test_runtime_paths("soxr-probe");
        for (name, filters, expected) in [("with", " libsamplerate soxr", true), ("without", " libsamplerate", false)] {
            let program = root.join(name);
            fs::write(&program, format!("#!/bin/sh\necho 'Filters:'\necho '{filters}'\necho\necho 'Tag plugins: soxr'\n")).unwrap();
            fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
            let engine = crate::mpd_engine::MpdEngine::startup_fixture(program, None);
            assert_eq!(engine.has_soxr_resampler(), expected, "{name}");
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn private_mpd_spawn_preserves_explicit_session_runtime_environment() {
        let (root, _, _) = test_runtime_paths("mpd-session-runtime-env");
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let session_runtime = root.join("session-runtime");
        fs::create_dir(&session_runtime).unwrap();
        fs::set_permissions(&session_runtime, fs::Permissions::from_mode(0o700)).unwrap();
        let observed = root.join("child-runtime.txt");
        let mut command = Command::new("sh");
        command
            .arg("-c")
            .arg("printf '%s' \"$XDG_RUNTIME_DIR\" > \"$1\"")
            .arg("sh")
            .arg(&observed)
            .env("XDG_RUNTIME_DIR", &session_runtime);
        let status = spawn_private_mpd(&mut command).unwrap().wait().unwrap();
        assert!(status.success());
        assert_eq!(
            fs::read_to_string(&observed).unwrap(),
            session_runtime.to_string_lossy()
        );
        fs::remove_dir_all(root).unwrap();
    }

    fn library_test_paths(test_name: &str) -> (PathBuf, PathBuf) {
        let (root, _, _) = test_runtime_paths(test_name);
        let library = root.join("library");
        fs::create_dir(&library).unwrap();
        (root, library)
    }

    fn reconcile_library_symlinks_for_test(
        library: &Path,
        folders: &[String],
    ) -> Result<LibrarySyncResult, String> {
        // Source identity reservations deliberately refuse a busy lock. Test
        // fixtures may briefly contend while parallel tests exercise the same
        // filesystem; retry only that coded transient result, never other errors.
        const BUSY: &str =
            "LOCAL_SOURCE_IDENTITY_UNCONFIRMED: registro de identidades ocupado; tente novamente";
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
        loop {
            match MpdSupervisor::reconcile_library_symlinks(library, folders) {
                Err(error) if error == BUSY && std::time::Instant::now() < deadline => {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                result => return result,
            }
        }
    }

    #[test]
    fn mpd_config_private_writer_repairs_664_and_preserves_inode_and_exact_rendering() {
        let (root, _, _) = test_runtime_paths("mpd-config-legacy-permissions");
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let path = root.join("mpd.conf");
        fs::write(&path, b"old configuration with a longer tail").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o664)).unwrap();
        let before = fs::metadata(&path).unwrap();
        let profile = crate::recovery_fs::Dir::open(&root).unwrap();
        assert_eq!(profile.read("mpd.conf", 4096, &||false), Err(crate::recovery_fs::UNSAFE.into()));
        let content = b"music_directory \"fixture\"\n";
        write_mpd_config_file(&root, content).unwrap();
        let after = fs::metadata(&path).unwrap();
        assert_eq!((after.dev(),after.ino()), (before.dev(),before.ino()));
        assert_eq!(after.mode() & 0o7777, 0o600);
        assert_eq!(profile.read("mpd.conf", 4096, &||false).unwrap().unwrap(), content);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn experimental_mpd_log_is_private_and_capped_before_start() {
        let (root, _, _) = test_runtime_paths("experimental-mpd-log");
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let logs = root.join("logs");
        fs::create_dir(&logs).unwrap();
        fs::set_permissions(&logs, fs::Permissions::from_mode(0o700)).unwrap();
        let log = logs.join("mpd.log");
        fs::write(&log, vec![b'x'; MPD_LOG_MAX_BYTES as usize + 1]).unwrap();
        fs::set_permissions(&log, fs::Permissions::from_mode(0o664)).unwrap();

        assert_eq!(prepare_private_mpd_log(&logs).unwrap(), log);
        let metadata = fs::metadata(&log).unwrap();
        assert_eq!(metadata.len(), 0);
        assert_eq!(metadata.mode() & 0o777, 0o600);
        assert_eq!(metadata.nlink(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn experimental_mpd_log_rejects_symlink_without_touching_target() {
        use std::os::unix::fs::symlink;
        let (root, _, _) = test_runtime_paths("experimental-mpd-log-symlink");
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let logs = root.join("logs");
        fs::create_dir(&logs).unwrap();
        fs::set_permissions(&logs, fs::Permissions::from_mode(0o700)).unwrap();
        let target = root.join("target");
        fs::write(&target, b"preserve").unwrap();
        symlink(&target, logs.join("mpd.log")).unwrap();
        assert_eq!(
            prepare_private_mpd_log(&logs).unwrap_err(),
            "MPD_DIAGNOSTIC_FILE_UNSAFE"
        );
        assert_eq!(fs::read(&target).unwrap(), b"preserve");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn experimental_profile_log_config_is_limited_and_other_modes_are_preserved() {
        let (root, socket, pid) = test_runtime_paths("experimental-mpd-log-config");
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let logs = root.join("logs");
        fs::create_dir(&logs).unwrap();
        fs::set_permissions(&logs, fs::Permissions::from_mode(0o700)).unwrap();
        let (log_file, options) = MpdSupervisor::mpd_log_settings(false, Some(&root), &root).unwrap();
        assert_eq!(log_file, logs.join("mpd.log").to_string_lossy());
        assert_eq!(options, "log_level \"warning\"\n");
        let output = MpdSupervisor::audio_output_section(true, "default", "no", None).unwrap();
        let config = MpdSupervisor::render_config(
            root.to_str().unwrap(), root.to_str().unwrap(),
            &MpdSupervisor::database_section(&root.join("db")).unwrap(),
            pid.to_str().unwrap(), socket.to_str().unwrap(), "4096", "off", &output,
            "", &log_file, options,
        );
        assert!(config.contains(&format!("log_file \"{}\"", logs.join("mpd.log").display())));
        assert!(config.contains("log_level \"warning\""));
        assert!(config.contains("device \"default\""));
        assert!(config.contains("mixer_type \"software\""));
        assert!(!config.contains("port "));

        let (null_log, null_options) = MpdSupervisor::mpd_log_settings(true, None, &root).unwrap();
        assert_eq!(null_log, root.join("mpd-test.log").to_string_lossy());
        assert!(null_options.contains("zeroconf_enabled \"no\""));
        assert!(null_options.contains("log_level \"warning\""));
        assert_eq!(MpdSupervisor::mpd_log_settings(false, None, &root).unwrap(), ("/dev/null".into(), ""));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn application_runtime_uses_the_user_session_location() {
        let xdg = std::ffi::OsStr::new("/run/user/1000");
        let app = std::ffi::OsStr::new("/run/user/1000/sonante");
        assert_eq!(
            MpdSupervisor::runtime_dir_from(Some(app), Some(xdg), Path::new("/profile/config")),
            PathBuf::from(app),
        );
        assert_eq!(
            MpdSupervisor::runtime_dir_from(None, Some(xdg), Path::new("/profile/config")),
            PathBuf::from("/run/user/1000/sonante"),
        );
        assert_eq!(
            MpdSupervisor::runtime_dir_from(None, None, Path::new("/profile/config")),
            PathBuf::from("/profile/config/runtime/sonante"),
        );
    }
    #[test]
    fn mpd_config_private_writer_creates_private_file_without_a_global_umask_change() {
        let (root, _, _) = test_runtime_paths("mpd-config-new-permissions");
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        write_mpd_config_file(&root, b"fixture").unwrap();
        let profile = crate::recovery_fs::Dir::open(&root).unwrap();
        assert_eq!(fs::metadata(root.join("mpd.conf")).unwrap().mode() & 0o7777, 0o600);
        assert_eq!(profile.read("mpd.conf", 4096, &||false).unwrap(), Some(b"fixture".to_vec()));
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn mpd_config_private_writer_refuses_symlink_hardlink_and_directory_without_touching_target() {
        let (root, _, _) = test_runtime_paths("mpd-config-unsafe-destination");
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let target = root.join("preserved"); let path = root.join("mpd.conf");
        fs::write(&target, b"preserved bytes").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o664)).unwrap();
        symlink(&target, &path).unwrap();
        assert!(write_mpd_config_file(&root,b"refused").is_err());
        assert!(fs::symlink_metadata(&path).unwrap().file_type().is_symlink());
        fs::remove_file(&path).unwrap();fs::hard_link(&target,&path).unwrap();
        assert!(write_mpd_config_file(&root,b"refused").is_err());
        assert_eq!(fs::metadata(&target).unwrap().nlink(),2);
        assert_eq!(fs::read(&target).unwrap(),b"preserved bytes");
        assert_eq!(fs::metadata(&target).unwrap().mode()&0o777,0o664);
        fs::remove_file(&path).unwrap();fs::create_dir(&path).unwrap();
        assert!(write_mpd_config_file(&root,b"refused").is_err());assert!(path.is_dir());
        assert_eq!(fs::read(&target).unwrap(),b"preserved bytes");
        fs::remove_dir_all(root).unwrap();
    }

    fn configured_folder(path: &Path) -> String {
        path.to_string_lossy().into_owned()
    }

    fn tree_snapshot(root: &Path) -> Vec<(PathBuf, String, u64, Vec<u8>)> {
        fn visit(
            root: &Path,
            current: &Path,
            snapshot: &mut Vec<(PathBuf, String, u64, Vec<u8>)>,
        ) {
            let mut entries = fs::read_dir(current)
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap();
            entries.sort_by_key(|entry| entry.file_name());
            for entry in entries {
                let path = entry.path();
                let relative = path.strip_prefix(root).unwrap().to_path_buf();
                let metadata = fs::symlink_metadata(&path).unwrap();
                if metadata.file_type().is_symlink() {
                    snapshot.push((
                        relative,
                        "symlink".to_string(),
                        metadata.ino(),
                        fs::read_link(&path)
                            .unwrap()
                            .to_string_lossy()
                            .as_bytes()
                            .to_vec(),
                    ));
                } else if metadata.is_dir() {
                    snapshot.push((
                        relative,
                        "directory".to_string(),
                        metadata.ino(),
                        Vec::new(),
                    ));
                    visit(root, &path, snapshot);
                } else {
                    snapshot.push((
                        relative,
                        "file".to_string(),
                        metadata.ino(),
                        fs::read(&path).unwrap(),
                    ));
                }
            }
        }

        let root_metadata = fs::symlink_metadata(root).unwrap();
        let mut snapshot = vec![(
            PathBuf::new(),
            "directory".to_string(),
            root_metadata.ino(),
            Vec::new(),
        )];
        visit(root, root, &mut snapshot);
        snapshot
    }

    fn publish_managed_library(root: &Path, library: &Path, physical_root: &Path) {
        let staging = root.join("library.next");
        crate::local_media::mirror::build_filtered_staging(
            &staging,
            library,
            &[physical_root.to_path_buf()],
            "supervisor-managed-sync",
        )
        .unwrap();
        fs::remove_dir(library).unwrap();
        fs::rename(staging, library).unwrap();
    }

    #[test]
    fn legacy_offline_root_keeps_alias_ledger_and_references_until_restored_or_explicitly_removed()
    {
        let (root, library) = library_test_paths("legacy-offline-preservation");
        let music = root.join("Music");
        fs::create_dir_all(music.join("Album")).unwrap();
        fs::write(music.join("Album/track.flac"), b"synthetic-path-fixture").unwrap();
        let folders = vec![configured_folder(&music)];
        MpdSupervisor::reconcile_library_symlinks(&library, &folders).unwrap();
        let before = tree_snapshot(&library);
        let ledger = fs::read(root.join("local-source-identities.json")).unwrap();
        for file in ["favorites.json", "playlists.json", "queue_cache.json"] {
            fs::write(root.join(file), br#"{"uri":"Music/Album/track.flac"}"#).unwrap();
        }
        let offline = root.join("Music.offline");
        fs::rename(&music, &offline).unwrap();
        let result = MpdSupervisor::reconcile_library_symlinks(&library, &folders);
        eprintln!(
            "[SupervisorTest] legacy offline: result={:?}, alias_retained={}",
            result.as_ref().map(|v| v.changed),
            library.join("Music").is_symlink()
        );
        assert!(
            result.is_err(),
            "Unavailable configured source is not an authorized removal"
        );
        assert_eq!(tree_snapshot(&library), before);
        assert_eq!(
            fs::read(root.join("local-source-identities.json")).unwrap(),
            ledger
        );
        assert!(crate::local_media::resolve_local_sources(&library, &folders).is_err());
        for file in ["favorites.json", "playlists.json", "queue_cache.json"] {
            assert_eq!(
                fs::read(root.join(file)).unwrap(),
                br#"{"uri":"Music/Album/track.flac"}"#
            );
        }
        fs::rename(&offline, &music).unwrap();
        assert!(
            !MpdSupervisor::reconcile_library_symlinks(&library, &folders)
                .unwrap()
                .changed
        );
        assert_eq!(tree_snapshot(&library), before);
        assert_eq!(
            fs::read(root.join("local-source-identities.json")).unwrap(),
            ledger
        );
        assert!(crate::local_media::resolve_local_path(
            &library,
            "Music/Album/track.flac",
            &folders
        )
        .is_ok());
        // Explicit Preferences removal is represented by a new desired list.
        assert!(
            MpdSupervisor::reconcile_library_symlinks(&library, &[])
                .unwrap()
                .changed
        );
        assert!(!library.join("Music").is_symlink());
        assert!(music.join("Album/track.flac").is_file());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn legacy_offline_one_root_blocks_partial_reconciliation_but_explicit_removal_still_works() {
        let (root, library) = library_test_paths("legacy-offline-two-sources");
        let a = root.join("A");
        let b = root.join("B");
        fs::create_dir(&a).unwrap();
        fs::create_dir(&b).unwrap();
        let folders = vec![configured_folder(&a), configured_folder(&b)];
        MpdSupervisor::reconcile_library_symlinks(&library, &folders).unwrap();
        let before = tree_snapshot(&library);
        let ledger = fs::read(root.join("local-source-identities.json")).unwrap();
        fs::rename(&b, root.join("B.offline")).unwrap();
        assert!(MpdSupervisor::reconcile_library_symlinks(&library, &folders).is_err());
        assert_eq!(tree_snapshot(&library), before);
        assert_eq!(
            fs::read(root.join("local-source-identities.json")).unwrap(),
            ledger
        );
        assert!(
            MpdSupervisor::reconcile_library_symlinks(&library, &[configured_folder(&a)])
                .unwrap()
                .changed
        );
        assert!(library.join("A").is_symlink());
        assert!(!library.join("B").is_symlink());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn legacy_offline_replaced_by_regular_file_is_not_a_removal() {
        let (root, library) = library_test_paths("legacy-offline-not-directory");
        let music = root.join("Music");
        fs::create_dir(&music).unwrap();
        let folders = vec![configured_folder(&music)];
        MpdSupervisor::reconcile_library_symlinks(&library, &folders).unwrap();
        let before = tree_snapshot(&library);
        let ledger = fs::read(root.join("local-source-identities.json")).unwrap();
        fs::rename(&music, root.join("Music.offline")).unwrap();
        fs::write(&music, b"not a directory").unwrap();
        assert!(MpdSupervisor::reconcile_library_symlinks(&library, &folders).is_err());
        assert_eq!(tree_snapshot(&library), before);
        assert_eq!(
            fs::read(root.join("local-source-identities.json")).unwrap(),
            ledger
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn legacy_reconcile_behavior_remains_unchanged_without_manifest() {
        let (root, library) = library_test_paths("legacy-managed-aware-sync");
        let music = root.join("Music");
        fs::create_dir(&music).unwrap();

        let first = MpdSupervisor::reconcile_library_symlinks(
            &library,
            &[configured_folder(&music)],
        )
        .unwrap();
        assert!(first.changed);
        assert_eq!(fs::canonicalize(library.join("Music")).unwrap(), music);

        let second = MpdSupervisor::reconcile_library_symlinks(
            &library,
            &[configured_folder(&music)],
        )
        .unwrap();
        assert!(!second.changed);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn managed_reconcile_preserves_a_valid_compatible_generation() {
        let (root, library) = library_test_paths("managed-sync-valid");
        let music = root.join("Music");
        fs::create_dir_all(music.join("Album")).unwrap();
        fs::write(music.join("Album/track.flac"), b"audio").unwrap();
        publish_managed_library(&root, &library, &music);
        let before = tree_snapshot(&library);

        let result = MpdSupervisor::reconcile_library_symlinks(
            &library,
            &[configured_folder(&music)],
        )
        .unwrap();

        assert!(!result.changed);
        assert_eq!(result.library_dir, library);
        assert_eq!(tree_snapshot(&library), before);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn managed_reconcile_rejects_corruption_without_mutation() {
        let (root, library) = library_test_paths("managed-sync-invalid");
        let music = root.join("Music");
        fs::create_dir_all(music.join("Album")).unwrap();
        fs::write(music.join("Album/track.flac"), b"audio").unwrap();
        publish_managed_library(&root, &library, &music);
        fs::write(
            library.join(crate::local_media::mirror::MANIFEST_NAME),
            b"invalid json",
        )
        .unwrap();
        let before = tree_snapshot(&library);

        assert!(MpdSupervisor::reconcile_library_symlinks(
            &library,
            &[configured_folder(&music)],
        )
        .is_err());
        assert_eq!(tree_snapshot(&library), before);

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn managed_reconcile_rejects_incompatible_topology_without_mutation() {
        let (root, library) = library_test_paths("managed-sync-topology-invalid");
        let music = root.join("Music");
        fs::create_dir_all(music.join("Album")).unwrap();
        fs::write(music.join("Album/track.flac"), b"audio").unwrap();
        publish_managed_library(&root, &library, &music);
        fs::write(library.join("unexpected-file"), b"unexpected").unwrap();
        let before = tree_snapshot(&library);

        assert!(MpdSupervisor::reconcile_library_symlinks(
            &library,
            &[configured_folder(&music)],
        )
        .is_err());
        assert_eq!(tree_snapshot(&library), before);

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn managed_reconcile_rejects_incompatible_config_without_mutation() {
        let (root, library) = library_test_paths("managed-sync-config-mismatch");
        let music = root.join("Music");
        let other = root.join("Other");
        fs::create_dir_all(music.join("Album")).unwrap();
        fs::create_dir_all(other.join("Album")).unwrap();
        fs::write(music.join("Album/track.flac"), b"audio").unwrap();
        fs::write(other.join("Album/other.flac"), b"audio").unwrap();
        let staging = root.join("library.next");
        crate::local_media::mirror::build_filtered_staging(
            &staging,
            &library,
            &[music.clone(), other],
            "supervisor-managed-sync-mismatch",
        )
        .unwrap();
        fs::remove_dir(&library).unwrap();
        fs::rename(staging, &library).unwrap();
        let before = tree_snapshot(&library);

        assert!(MpdSupervisor::reconcile_library_symlinks(
            &library,
            &[configured_folder(&music)],
        )
        .is_err());
        assert_eq!(tree_snapshot(&library), before);

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn library_links_are_added_reused_and_removed_incrementally() {
        let (root, library) = library_test_paths("library-incremental");
        let a = root.join("A");
        let b = root.join("B");
        let c = root.join("C");
        for folder in [&a, &b, &c] {
            fs::create_dir(folder).unwrap();
        }

        let first =
            MpdSupervisor::reconcile_library_symlinks(&library, &[configured_folder(&a)]).unwrap();
        assert!(first.changed);
        assert_eq!(first.library_dir, library);
        let a_inode = fs::symlink_metadata(library.join("A")).unwrap().ino();

        let same =
            MpdSupervisor::reconcile_library_symlinks(&library, &[configured_folder(&a)]).unwrap();
        assert!(!same.changed);
        assert_eq!(
            fs::symlink_metadata(library.join("A")).unwrap().ino(),
            a_inode
        );

        let added = MpdSupervisor::reconcile_library_symlinks(
            &library,
            &[configured_folder(&a), configured_folder(&b)],
        )
        .unwrap();
        assert!(added.changed);
        assert_eq!(
            fs::symlink_metadata(library.join("A")).unwrap().ino(),
            a_inode
        );
        assert!(library.join("B").is_symlink());

        let removed =
            MpdSupervisor::reconcile_library_symlinks(&library, &[configured_folder(&a)]).unwrap();
        assert!(removed.changed);
        assert_eq!(
            fs::symlink_metadata(library.join("A")).unwrap().ino(),
            a_inode
        );
        assert!(!library.join("B").exists());

        let rollback = MpdSupervisor::reconcile_library_symlinks(
            &library,
            &[configured_folder(&a), configured_folder(&b)],
        )
        .unwrap();
        assert!(rollback.changed);
        assert_eq!(
            fs::symlink_metadata(library.join("A")).unwrap().ino(),
            a_inode
        );
        assert!(library.join("B").is_symlink());
        MpdSupervisor::reconcile_library_symlinks(&library, &[configured_folder(&a)]).unwrap();

        let added_c = MpdSupervisor::reconcile_library_symlinks(
            &library,
            &[configured_folder(&a), configured_folder(&c)],
        )
        .unwrap();
        assert!(added_c.changed);
        assert_eq!(
            fs::symlink_metadata(library.join("A")).unwrap().ino(),
            a_inode
        );
        assert!(library.join("C").is_symlink());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn duplicate_basenames_keep_their_link_names_when_reordered_or_removed() {
        let (root, library) = library_test_paths("library-names");
        let first = root.join("one").join("Music");
        let second = root.join("two").join("Music");
        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(&second).unwrap();
        let folders = [configured_folder(&first), configured_folder(&second)];
        assert!(
            reconcile_library_symlinks_for_test(&library, &folders)
                .unwrap()
                .changed
        );
        assert_eq!(fs::canonicalize(library.join("Music")).unwrap(), first);
        assert_eq!(fs::canonicalize(library.join("Music (2)")).unwrap(), second);
        let second_inode = fs::symlink_metadata(library.join("Music (2)"))
            .unwrap()
            .ino();

        let reordered = reconcile_library_symlinks_for_test(
            &library,
            &[configured_folder(&second), configured_folder(&first)],
        )
        .unwrap();
        assert!(!reordered.changed);
        assert_eq!(
            fs::symlink_metadata(library.join("Music (2)"))
                .unwrap()
                .ino(),
            second_inode
        );

        let removed = reconcile_library_symlinks_for_test(
            &library,
            &[configured_folder(&second)],
        )
        .unwrap();
        assert!(removed.changed);
        assert!(!library.join("Music").exists());
        assert_eq!(fs::canonicalize(library.join("Music (2)")).unwrap(), second);
        assert_eq!(
            fs::symlink_metadata(library.join("Music (2)"))
                .unwrap()
                .ino(),
            second_inode
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn local_library_sources_include_only_configured_symlinks() {
        let (root, library) = library_test_paths("library-sources");
        let reggae = root.join("Reggae");
        let other = root.join("Other");
        fs::create_dir(&reggae).unwrap();
        fs::create_dir(&other).unwrap();
        symlink(&reggae, library.join("Reggae")).unwrap();
        symlink(&other, library.join("Unconfigured")).unwrap();
        symlink(root.join("Missing"), library.join("Broken")).unwrap();

        let sources = MpdSupervisor::local_library_sources_in(
            &library,
            &[configured_folder(&reggae)],
        )
        .unwrap();
        assert_eq!(
            sources,
            vec![LocalLibrarySource {
                id: "Reggae".to_string(),
                label: "Reggae".to_string(),
            }]
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn local_library_sources_support_managed_generations() {
        let (root, library) = library_test_paths("library-sources-managed");
        let first = root.join("one/Music");
        let second = root.join("two/Music");
        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(&second).unwrap();
        let staging = root.join("library.next");
        crate::local_media::mirror::build_filtered_staging(
            &staging,
            &library,
            &[first.clone(), second.clone()],
            "source-discovery-managed",
        )
        .unwrap();
        fs::remove_dir(&library).unwrap();
        fs::rename(staging, &library).unwrap();
        let folders = [configured_folder(&second), configured_folder(&first)];

        let sources = MpdSupervisor::local_library_sources_in(&library, &folders).unwrap();
        assert_eq!(
            sources.iter().map(|source| source.id.as_str()).collect::<Vec<_>>(),
            vec!["Music", "Music (2)"]
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn local_library_sources_fail_closed_on_unexpected_legacy_entry() {
        let (root, library) = library_test_paths("library-sources-unexpected");
        let music = root.join("Music");
        fs::create_dir(&music).unwrap();
        fs::create_dir(library.join("UnexpectedDirectory")).unwrap();
        symlink(&music, library.join("Music")).unwrap();

        assert!(MpdSupervisor::local_library_sources_in(
            &library,
            &[configured_folder(&music)],
        )
        .is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn local_library_sources_preserve_duplicate_basename_names_without_targets() {
        let (root, library) = library_test_paths("library-source-names");
        let first = root.join("one/Music");
        let second = root.join("two/Music");
        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(&second).unwrap();
        let folders = [configured_folder(&first), configured_folder(&second)];
        MpdSupervisor::reconcile_library_symlinks(&library, &folders).unwrap();

        let sources = MpdSupervisor::local_library_sources_in(&library, &folders).unwrap();
        assert_eq!(
            sources.iter().map(|source| source.id.as_str()).collect::<Vec<_>>(),
            vec!["Music", "Music (2)"]
        );
        let serialized = serde_json::to_string(&sources).unwrap();
        assert!(!serialized.contains(&root.to_string_lossy().to_string()));
        assert!(!serialized.contains("one/Music"));
        assert!(!serialized.contains("two/Music"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn local_library_source_ids_are_single_safe_components() {
        assert_eq!(MpdSupervisor::valid_source_id("Music (2)").as_deref(), Some("Music (2)"));
        for invalid in ["", ".", "..", "Music/Other", "/Music"] {
            assert_eq!(MpdSupervisor::valid_source_id(invalid), None, "{invalid:?}");
        }
    }

    #[test]
    fn a_folder_that_is_not_mounted_yet_makes_the_engine_wait_for_it() {
        let scratch = tempfile::tempdir().unwrap();
        let library = scratch.path().join("library");
        let music = scratch.path().join("music");
        fs::create_dir(&music).unwrap();
        let folders = [music.to_str().unwrap().to_owned()];
        MpdSupervisor::reconcile_library_symlinks(&library, &folders).unwrap();
        let mounted = scratch.path().join("mounted");
        fs::rename(&music, &mounted).unwrap();
        // The folder is not there, or it is the empty one under the mount.
        let absent = MpdSupervisor::reconcile_library_symlinks(&library, &folders).map(|_| ()).unwrap_err();
        fs::create_dir(&music).unwrap();
        let empty = MpdSupervisor::reconcile_library_symlinks(&library, &folders).map(|_| ()).unwrap_err();
        for error in [&absent, &empty] { assert!(crate::engine_source_retry::waits_for_source(error), "{error}"); }
        // It is mounted: the same library, with the same identity.
        fs::remove_dir(&music).unwrap();
        fs::rename(&mounted, &music).unwrap();
        assert!(!MpdSupervisor::reconcile_library_symlinks(&library, &folders).unwrap().changed);
        assert!(!crate::engine_source_retry::waits_for_source("Falha ao iniciar o MPD: No such file or directory"));
    }

    #[test]
    fn duplicate_targets_and_broken_links_are_reconciled_without_removing_regular_entries() {
        if isolated_startup_fixture_case("duplicate_targets_and_broken_links_are_reconciled_without_removing_regular_entries") { return; }
        let (root, library) = library_test_paths("library-broken");
        let folder = root.join("Music");
        fs::create_dir(&folder).unwrap();
        let alias = root.join("alias");
        symlink(&folder, &alias).unwrap();
        symlink(root.join("missing"), library.join("Broken")).unwrap();
        fs::write(library.join("Notes"), "keep").unwrap();

        let result = MpdSupervisor::reconcile_library_symlinks(
            &library,
            &[configured_folder(&folder), configured_folder(&alias)],
        )
        .unwrap();
        assert!(result.changed);
        assert!(!library.join("Broken").is_symlink());
        assert_eq!(fs::read_to_string(library.join("Notes")).unwrap(), "keep");
        assert!(library.join("Music").is_symlink());
        assert!(!library.join("Music (2)").exists());
        assert!(
            !MpdSupervisor::reconcile_library_symlinks(&library, &[configured_folder(&folder)])
                .unwrap()
                .changed
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn library_root_symlink_is_rejected_without_touching_its_target() {
        let (root, _, _) = test_runtime_paths("library-root-link");
        let outside = root.join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("keep"), "untouched").unwrap();
        let library = root.join("library");
        symlink(&outside, &library).unwrap();
        assert!(MpdSupervisor::reconcile_library_symlinks(&library, &[]).is_err());
        assert_eq!(
            fs::read_to_string(outside.join("keep")).unwrap(),
            "untouched"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn regular_entry_collision_is_preserved_and_new_link_gets_a_suffix() {
        let (root, library) = library_test_paths("library-regular-collision");
        let folder = root.join("Music");
        fs::create_dir(&folder).unwrap();
        fs::write(library.join("Music"), "keep").unwrap();

        let sync =
            MpdSupervisor::reconcile_library_symlinks(&library, &[configured_folder(&folder)])
                .unwrap();
        assert!(sync.changed);
        assert_eq!(fs::read_to_string(library.join("Music")).unwrap(), "keep");
        assert_eq!(fs::canonicalize(library.join("Music (2)")).unwrap(), folder);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn engine_evidence_requires_the_owned_available_pid_and_is_cleared_on_stop() {
        let (dir,socket,pidfile)=test_runtime_paths("engine-evidence");
        let mut supervisor=MpdSupervisor::new_with_runtime_paths(&socket,&pidfile);
        let child=spawn_sleeping_child();let pid=child.id();
        supervisor.set_process_for_test(child,true);
        supervisor.engine_evidence=Some(crate::mpd_engine::EngineEvidence::Identified {
            evidence_id:"mpd-pcm-eof-20261017",scope:"pcm24_96000_stereo_gapless",pcm_eof_flush:true,
        });
        supervisor.verified_engine_sha=Some("synthetic".into());
        supervisor.health=MpdHealth::Starting;
        assert!(supervisor.engine_evidence_for_pid(pid).is_none());
        assert!(supervisor.verified_engine_sha_for_pid(pid).is_none());
        supervisor.mark_available();
        assert!(supervisor.engine_evidence_for_pid(pid).is_some());
        assert_eq!(supervisor.verified_engine_sha_for_pid(pid).as_deref(),Some("synthetic"));
        assert!(supervisor.verified_engine_sha_for_pid(pid+1).is_none());
        assert!(supervisor.engine_evidence_for_pid(pid+1).is_none());
        supervisor.owns_runtime_files=false;
        assert!(supervisor.engine_evidence_for_pid(pid).is_none());
        supervisor.stop().unwrap();
        assert!(supervisor.engine_evidence.is_none());
        assert!(supervisor.verified_engine_sha.is_none());
        assert!(supervisor.engine_evidence_for_pid(pid).is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn owned_mpd_survives_the_route_workers_exit() {
        use std::os::unix::process::ExitStatusExt;

        fn mpd_like_child() -> Command {
            let mut command = Command::new("/bin/sleep");
            command.arg("30");
            unsafe {
                command.pre_exec(|| {
                    if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) == 0 {
                        Ok(())
                    } else {
                        Err(std::io::Error::last_os_error())
                    }
                });
            }
            command
        }

        let mut before = thread::spawn(|| spawn_private_mpd(&mut mpd_like_child()).unwrap())
            .join().unwrap();
        assert!(MpdSupervisor::wait_for_child_exit(&mut before, 40, Duration::from_millis(25)).unwrap());
        assert_eq!(before.wait().unwrap().signal(), Some(libc::SIGTERM));

        let mut after = thread::spawn(|| spawn_owned_mpd(mpd_like_child()).unwrap())
            .join().unwrap();
        let exited = MpdSupervisor::wait_for_child_exit(&mut after, 8, Duration::from_millis(25)).unwrap();
        if !exited {
            after.kill().unwrap();
            after.wait().unwrap();
        }
        assert!(!exited);
    }

    fn spawn_sleeping_child() -> Child {
        Command::new("sleep")
            .arg("30")
            .spawn()
            .expect("deve iniciar processo auxiliar")
    }

    fn spawn_exiting_child() -> Child {
        Command::new("sh")
            .arg("-c")
            .arg("exit 7")
            .spawn()
            .expect("deve iniciar processo auxiliar")
    }

    fn observe_until_not_running(supervisor: &mut MpdSupervisor) -> MpdHealth {
        for _ in 0..50 {
            match supervisor.observe_health().unwrap() {
                MpdProcessObservation::Running => thread::sleep(Duration::from_millis(10)),
                MpdProcessObservation::NotRunning(health) => return health,
            }
        }
        panic!("processo auxiliar não encerrou a tempo");
    }

    #[test]
    fn health_observation_keeps_live_child_running() {
        let (dir, socket_path, pid_path) = test_runtime_paths("health-live-child");
        let child = spawn_sleeping_child();
        let mut supervisor = MpdSupervisor::new_with_runtime_paths(&socket_path, &pid_path);
        supervisor.set_process_for_test(child, false);

        assert_eq!(
            supervisor.observe_health().unwrap(),
            MpdProcessObservation::Running
        );
        assert!(supervisor.has_process_for_test());

        supervisor.stop().unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn health_observation_reaps_exited_child_and_is_idempotent() {
        let (dir, socket_path, pid_path) = test_runtime_paths("health-exited-child");
        let child = spawn_exiting_child();
        let child_pid = child.id();
        let mut supervisor = MpdSupervisor::new_with_runtime_paths(&socket_path, &pid_path);
        supervisor.set_process_for_test(child, false);

        let expected = MpdHealth::Unavailable(MpdUnavailableReason::ProcessExited);
        assert_eq!(observe_until_not_running(&mut supervisor), expected);
        assert!(!supervisor.has_process_for_test());
        assert!(!Path::new(&format!("/proc/{}", child_pid)).exists());
        assert_eq!(
            supervisor.observe_health().unwrap(),
            MpdProcessObservation::NotRunning(expected)
        );

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unexpected_exit_cleans_only_owned_runtime_files() {
        let (dir, socket_path, pid_path) = test_runtime_paths("health-runtime-cleanup");
        let child = spawn_exiting_child();
        let child_pid = child.id();
        fs::write(&socket_path, "socket stale").unwrap();
        fs::write(&pid_path, child_pid.to_string()).unwrap();
        let mut supervisor = MpdSupervisor::new_with_runtime_paths(&socket_path, &pid_path);
        supervisor.set_process_for_test(child, true);

        assert_eq!(
            observe_until_not_running(&mut supervisor),
            MpdHealth::Unavailable(MpdUnavailableReason::ProcessExited)
        );
        assert!(!socket_path.exists());
        assert!(!pid_path.exists());

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unexpected_exit_preserves_mismatched_pid_without_signalling_it() {
        let (dir, socket_path, pid_path) = test_runtime_paths("health-pid-mismatch");
        let child = spawn_exiting_child();
        let mut unrelated_child = spawn_sleeping_child();
        fs::write(&socket_path, "socket stale").unwrap();
        fs::write(&pid_path, unrelated_child.id().to_string()).unwrap();
        let mut supervisor = MpdSupervisor::new_with_runtime_paths(&socket_path, &pid_path);
        supervisor.set_process_for_test(child, true);

        assert_eq!(
            observe_until_not_running(&mut supervisor),
            MpdHealth::Unavailable(MpdUnavailableReason::ProcessExited)
        );
        assert!(!socket_path.exists());
        assert!(pid_path.exists());
        assert!(unrelated_child.try_wait().unwrap().is_none());

        unrelated_child.kill().unwrap();
        unrelated_child.wait().unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn serialized_health_contains_only_state_and_reason_codes() {
        assert_eq!(
            serde_json::to_string(&MpdHealth::Starting).unwrap(),
            r#"{"state":"starting"}"#
        );
        assert_eq!(
            serde_json::to_string(&MpdHealth::Available).unwrap(),
            r#"{"state":"available"}"#
        );
        assert_eq!(
            serde_json::to_string(&MpdHealth::Stopping).unwrap(),
            r#"{"state":"stopping"}"#
        );
        assert_eq!(
            serde_json::to_string(&MpdHealth::Unavailable(
                MpdUnavailableReason::ProcessExited
            ))
            .unwrap(),
            r#"{"state":"unavailable","reason":"process_exited"}"#
        );
        assert_eq!(
            serde_json::to_string(&MpdHealth::Unavailable(
                MpdUnavailableReason::SocketUnavailable
            ))
            .unwrap(),
            r#"{"state":"unavailable","reason":"socket_unavailable"}"#
        );
        assert_eq!(
            serde_json::to_string(&MpdHealth::Unavailable(
                MpdUnavailableReason::ProtocolUnavailable
            ))
            .unwrap(),
            r#"{"state":"unavailable","reason":"protocol_unavailable"}"#
        );
        assert_eq!(
            serde_json::to_string(&MpdHealth::Unavailable(
                MpdUnavailableReason::StartupFailed
            ))
            .unwrap(),
            r#"{"state":"unavailable","reason":"startup_failed"}"#
        );
    }

    #[test]
    fn socket_shutdown_requires_owned_child_runtime_and_matching_pid() {
        assert!(!MpdSupervisor::can_request_socket_shutdown(
            true,
            true,
            &PidFileIdentity::Missing
        ));
        assert!(MpdSupervisor::can_request_socket_shutdown(
            true,
            true,
            &PidFileIdentity::Matches
        ));
        assert!(!MpdSupervisor::can_request_socket_shutdown(
            false,
            true,
            &PidFileIdentity::Matches
        ));
        assert!(!MpdSupervisor::can_request_socket_shutdown(
            true,
            false,
            &PidFileIdentity::Matches
        ));
        assert!(!MpdSupervisor::can_request_socket_shutdown(
            true,
            true,
            &PidFileIdentity::Mismatch
        ));
        assert!(!MpdSupervisor::can_request_socket_shutdown(
            true,
            true,
            &PidFileIdentity::Invalid
        ));
    }

    #[test]
    fn pid_file_identity_distinguishes_match_mismatch_invalid_and_missing() {
        let (dir, socket_path, pid_path) = test_runtime_paths("pid-identity");
        let supervisor = MpdSupervisor::new_with_runtime_paths(&socket_path, &pid_path);

        assert_eq!(
            supervisor.read_pid_identity(42).unwrap(),
            PidFileIdentity::Missing
        );
        fs::write(&pid_path, " 42\n").unwrap();
        assert_eq!(
            supervisor.read_pid_identity(42).unwrap(),
            PidFileIdentity::Matches
        );
        assert_eq!(
            supervisor.read_pid_identity(43).unwrap(),
            PidFileIdentity::Mismatch
        );
        fs::write(&pid_path, "não-é-pid").unwrap();
        assert_eq!(
            supervisor.read_pid_identity(42).unwrap(),
            PidFileIdentity::Invalid
        );

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn mpd_greeting_requires_protocol_prefix_and_complete_line() {
        assert!(MpdSupervisor::is_valid_greeting("OK MPD 0.23.15\n"));
        assert!(!MpdSupervisor::is_valid_greeting("OK MPD 0.23.15"));
        assert!(!MpdSupervisor::is_valid_greeting("not an MPD server\n"));
        assert!(!MpdSupervisor::is_valid_greeting(""));
    }

    #[test]
    fn config_values_escape_quotes_and_backslashes_and_reject_line_breaks() {
        assert_eq!(
            MpdSupervisor::escape_config_value("hw:USB\\DAC\"").unwrap(),
            "hw:USB\\\\DAC\\\""
        );
        assert!(MpdSupervisor::escape_config_value("default\nlog_file bad").is_err());
        assert!(MpdSupervisor::escape_config_value("default\rkill").is_err());
        assert!(MpdSupervisor::escape_config_value("default\0kill").is_err());
    }

    #[test]
    fn curl_certificate_block_appears_only_without_the_default_bundle() {
        let root = tempfile::tempdir().unwrap();
        let pem = "-----BEGIN CERTIFICATE-----\nfixture\n-----END CERTIFICATE-----\n";
        let at = |name: &str| root.path().join(name);
        let (default, empty, text, directory) = (at("ca-certificates.crt"), at("empty.pem"), at("text.pem"), at("folder.pem"));
        let (good, later) = (at("good \"quoted\\.pem"), at("later.pem"));
        fs::write(&empty, "").unwrap();
        fs::write(&text, "not a certificate").unwrap();
        fs::create_dir(&directory).unwrap();
        fs::write(&good, pem).unwrap();
        fs::write(&later, pem).unwrap();
        let missing = at("missing.pem");
        let fallbacks = [missing.as_path(), &empty, &text, &directory, &good, &later];

        // Default bundle present and readable, whatever it holds: nothing changes.
        fs::write(&default, "anything").unwrap();
        assert_eq!(MpdSupervisor::curl_certificate_section(&default, &fallbacks).unwrap(), "");

        fs::remove_file(&default).unwrap();
        let section = MpdSupervisor::curl_certificate_section(&default, &fallbacks).unwrap();
        assert_eq!(section, format!(
            "\ninput {{\n    plugin \"curl\"\n    cacert \"{}/good \\\"quoted\\\\.pem\"\n}}\n",
            root.path().display()));
        assert!(!section.contains("verify_"));

        // Unreadable default counts as missing.
        fs::write(&default, pem).unwrap();
        fs::set_permissions(&default, fs::Permissions::from_mode(0o000)).unwrap();
        if unsafe { libc::geteuid() } != 0 {
            assert!(MpdSupervisor::curl_certificate_section(&default, &fallbacks).unwrap().contains("cacert"));
        }
        fs::remove_file(&default).unwrap();

        // Nothing usable: as today.
        assert_eq!(MpdSupervisor::curl_certificate_section(&default, &[missing.as_path(), &empty, &text]).unwrap(), "");
    }

    #[test]
    fn simple_database_is_versioned_and_exposes_playlist_targets() {
        let config_dir = Path::new("/tmp/sonante config\\with-quote\"");
        let database_path = MpdSupervisor::database_path_in(config_dir);
        assert_eq!(database_path, config_dir.join("mpd-v2.db"));

        let section = MpdSupervisor::database_section(&database_path).unwrap();
        assert!(section.contains("database {"));
        assert!(section.contains("plugin \"simple\""));
        assert!(section.contains("path \"/tmp/sonante config\\\\with-quote\\\"/mpd-v2.db\""));
        assert!(section.contains("hide_playlist_targets \"no\""));
        assert!(!section.contains("db_file"));

        let config = MpdSupervisor::render_config(
            "/tmp/library",
            "/tmp/playlists",
            &section,
            "/tmp/mpd.pid",
            "/tmp/mpd.socket",
            "4096",
            "off",
            "audio_output {}",
            "audio_output {}",
            "/dev/null",
            "",
        );
        assert!(config.contains(&section));
        assert!(!config.contains("db_file"));
        assert!(!config.contains("state_file"));
    }

    #[test]
    fn rendered_mpd_config_applies_direct_replaygain_policy_without_mutating_preferences() {
        use std::os::unix::fs::DirBuilderExt;

        // The EQ validator requires a FIFO inside the process runtime root.
        // Isolate that environment in the test subprocess.
        const FIXTURE_ROOT: &str = "SONANTE_REPLAYGAIN_TEST_RUNTIME";
        let Some(root) = std::env::var_os(FIXTURE_ROOT).map(PathBuf::from) else {
            let root = tempfile::tempdir().unwrap();
            let result = Command::new(std::env::current_exe().unwrap())
                .args([std::thread::current().name().unwrap(), "--exact", "--nocapture"])
                .env(FIXTURE_ROOT, root.path())
                .env("SONANTE_064_RUNTIME_DIR", root.path())
                .output()
                .unwrap();
            assert!(result.status.success(), "{}{}", String::from_utf8_lossy(&result.stdout), String::from_utf8_lossy(&result.stderr));
            assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed"));
            return;
        };
        let eq_dir = root.join(format!("shared-eq-{}", "a".repeat(32)));
        fs::DirBuilder::new().mode(0o700).create(&eq_dir).unwrap();
        let pipe = eq_dir.join("pcm.f32le");
        let c_path = std::ffi::CString::new(pipe.as_os_str().as_encoded_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) }, 0);
        let mut supervisor = MpdSupervisor::new("/fixture/mpd.sock");
        let engine = crate::mpd_engine::MpdEngine::startup_fixture(
            "/not-executed/mpd-direct".into(), Some("fixture-identity".into()),
        );
        for preference in ["off", "track", "album"] {
            // Reuse the saved preference across a round trip and a rollback
            // render. No runtime, real profile or audio device is opened.
            for (direct, eq) in [(false, false), (true, false), (false, true), (true, false), (false, false)] {
                supervisor.shared_eq_pipe = eq.then(|| pipe.clone());
                let mut cfg = AppConfig::default();
                cfg.replay_gain = preference.into();
                cfg.audio_output_type = if direct { "alsa" } else { "pipewire" }.into();
                cfg.alsa_device = if direct { "hw:Fixture,0" } else { "default" }.into();
                cfg.dop_enabled = true;
                let (shared, gain, output) = supervisor.mpd_route_config(&cfg, None, &engine).unwrap();
                let config = MpdSupervisor::render_config(
                    "/fixture/media", "/fixture/playlists", "", "/fixture/mpd.pid",
                    "/fixture/mpd.sock", "4096", &gain, &output, "", "/dev/null", "",
                );
                assert_eq!(shared, !direct);
                assert_eq!(cfg.replay_gain, preference);
                assert_eq!(config.lines().filter(|line| line.starts_with("replaygain ")).count(), 1);
                let expected = if direct { "off" } else { preference };
                assert!(config.lines().any(|line| line == format!("replaygain \"{expected}\"")));
                assert_eq!(config.matches("replay_gain_handler").count(), usize::from(direct));
                if direct {
                    assert!(output.contains("replay_gain_handler \"none\""));
                    assert!(output.contains("mixer_type \"software\""));
                    assert!(output.contains("device \"hw:Fixture,0\""));
                    assert!(output.contains("dop \"yes\""));
                    assert!(output.contains("pcm_eof_flush \"yes\""));
                    assert!(output.contains("sonante_direct_strict \"no\""));
                } else if eq {
                    assert!(output.contains("type \"fifo\""));
                    assert!(output.contains("format \"48000:f:2\""));
                } else {
                    assert!(output.contains("device \"default\""));
                }
            }
        }
        assert_eq!(engine.program(), Path::new("/not-executed/mpd-direct"));
    }

    #[test]
    fn null_output_test_config_is_private_socket_only_and_has_no_hardware_fallback() {
        let (root, socket, pid) = test_runtime_paths("null-output-test");
        let media = MpdSupervisor::prepare_null_test_music_directory(&root).unwrap();
        assert_eq!(media, root.join("null-test-music"));
        let mut cfg = AppConfig::default();
        cfg.audio_output_type = "alsa".into();
        cfg.alsa_device = "hw:CARD=MustNeverOpen,DEV=0".into();
        let mut supervisor = MpdSupervisor::new_with_runtime_paths(&socket, &pid);
        supervisor.null_output_test_mode = true;
        assert!(!supervisor.analyzer_control_enabled());
        let section = supervisor
            .selected_audio_output_section(false, &cfg.alsa_device, "yes", None)
            .unwrap();
        assert!(section.contains("type \"null\""));
        assert!(!section.contains("MustNeverOpen"));
        let config = MpdSupervisor::render_config(
            media.to_str().unwrap(),
            root.to_str().unwrap(),
            &MpdSupervisor::database_section(&root.join("mpd-v2.db")).unwrap(),
            pid.to_str().unwrap(),
            socket.to_str().unwrap(),
            "4096",
            "off",
            &section,
            "",
            root.join("mpd-test.log").to_str().unwrap(),
            "zeroconf_enabled \"no\"\n",
        );
        assert!(config.contains(&format!("bind_to_address \"{}\"", socket.display())));
        assert!(config.contains(&format!("log_file \"{}\"", root.join("mpd-test.log").display())));
        assert!(config.contains("type \"null\""));
        assert!(config.contains("zeroconf_enabled \"no\""));
        assert!(!config.contains("type \"alsa\""));
        assert!(!config.contains("type \"fifo\""));
        assert!(!config.contains("port "));
        assert!(!config.contains("state_file"));
        assert!(!config.contains("/dev/null"));
        assert_eq!(config.matches("audio_output {").count(), 1);

        let unexpected = media.join("should-not-be-reused.wav");
        fs::write(&unexpected, b"synthetic placeholder").unwrap();
        assert_eq!(
            MpdSupervisor::prepare_null_test_music_directory(&root).unwrap_err(),
            "NULL_OUTPUT_TEST_MEDIA_DIRECTORY_NOT_EMPTY"
        );
        fs::remove_file(unexpected).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn null_test_supervisor_refuses_shared_eq_instead_of_falling_back() {
        let (_root, socket, pid) = test_runtime_paths("null-output-eq");
        let mut supervisor = MpdSupervisor::new_with_runtime_paths(&socket, &pid);
        supervisor.null_output_test_mode = true;
        supervisor.shared_eq_pipe = Some(PathBuf::from("/tmp/unused-shared-eq/pcm.f32le"));
        let cfg = AppConfig::default();
        let result = supervisor.start_inner(&cfg, None, false);
        assert!(matches!(result, Err(error) if error == "NULL_OUTPUT_TEST_EQ_DISABLED"));
    }

    #[test]
    fn null_test_output_cannot_be_replaced_by_a_saved_direct_device() {
        let (_root, socket, pid) = test_runtime_paths("null-output-forced-direct-config");
        let mut supervisor = MpdSupervisor::new_with_runtime_paths(&socket, &pid);
        supervisor.null_output_test_mode = true;
        let section = supervisor
            .selected_audio_output_section(false, "hw:CARD=Fixture,DEV=0", "yes", None)
            .unwrap();
        assert!(section.contains("type \"null\""));
        assert!(!section.contains("type \"alsa\""));
        assert!(!section.contains("hw:CARD=Fixture"));
        assert!(!section.contains("dop \"yes\""));
    }

    #[test]
    fn analyzer_output_is_separate_disabled_and_fixed_to_pcm() {
        let (_root, socket, pid) = test_runtime_paths("analyzer-control-normal");
        let supervisor = MpdSupervisor::new_with_runtime_paths(&socket, &pid);
        assert!(supervisor.analyzer_control_enabled());
        let section = MpdSupervisor::analyzer_output_section(Path::new(
            "/run/user/1000/sonante/analyzer.pcm",
        ))
        .unwrap();

        assert!(section.contains("type \"fifo\""));
        assert!(section.contains("name \"Sonante Analyzer\""));
        assert!(section.contains("format \"48000:16:2\""));
        assert!(section.contains("enabled \"no\""));
        assert!(!section.contains("type \"alsa\""));
        assert!(!section.contains("dop"));
    }

    #[test]
    fn shared_output_with_software_backend_keeps_software_mixer() {
        let section = MpdSupervisor::audio_output_section(
            true,
            "ignored",
            "yes",
            Some(SharedVolumeBackend::MpdSoftware),
        )
        .unwrap();

        assert!(section.contains("device \"default\""));
        assert!(section.contains("mixer_type \"software\""));
        assert!(!section.contains("mixer_control"));
        assert!(!section.contains("mixer_device"));
    }

    #[test]
    fn eq_rejects_direct_before_paths_process_or_format_changes() {
        let mut sup=MpdSupervisor::new("/no-such-eq-test/mpd.sock");
        let mut cfg=AppConfig::default();cfg.audio_output_type="alsa".into();cfg.alsa_device="hw:CARD=Fixture,DEV=0".into();
        for dop in [false,true] {cfg.dop_enabled=dop;
            assert_eq!(sup.start_shared_eq_output(&cfg,Some(PathBuf::from("/not-a-fifo")),false).err().as_deref(),Some("EQ_SHARED_ONLY"));
            assert!(sup.shared_eq_pipe().is_none());assert!(!sup.output_only_restart);
        }
        assert_eq!(MpdSupervisor::shared_eq_output_section(false,Path::new("/no-path"),None),Err("EQ_SHARED_ONLY".into()));
    }

    fn test_library_sync(root: &Path) -> LibrarySyncResult {
        LibrarySyncResult {
            library_dir: root.to_path_buf(),
            changed: false,
        }
    }

    #[test]
    fn shared_eq_pipe_is_published_only_after_start_confirmation() {
        let (root, socket, pid) = test_runtime_paths("eq-pipe-publish-after-start");
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let requested = root.join("shared-eq-new/pcm.f32le");
        let cfg = AppConfig::default();
        let mut supervisor = MpdSupervisor::new_with_runtime_paths(&socket, &pid);

        supervisor
            .start_admitted_with(&cfg, Some(requested.clone()), |supervisor| {
                assert!(supervisor.shared_eq_pipe().is_none());
                assert_eq!(supervisor.requested_eq_pipe(), Some(requested.as_path()));
                supervisor.set_process_for_test(spawn_sleeping_child(), false);
                Ok(test_library_sync(&root))
            })
            .unwrap();

        assert_eq!(supervisor.shared_eq_pipe(), Some(requested));
        assert!(supervisor.process_may_use_shared_eq_pipe());
        assert_eq!(supervisor.route_operation, crate::audio_route::RouteOperationState::Stable);
        supervisor.stop().unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failed_start_before_previous_stop_preserves_live_process_and_effective_pipe() {
        let (root, socket, pid) = test_runtime_paths("eq-pipe-before-stop-failure");
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let previous = root.join("shared-eq-previous/pcm.f32le");
        let requested = root.join("shared-eq-requested/pcm.f32le");
        let cfg = AppConfig::default();
        let mut supervisor = MpdSupervisor::new_with_runtime_paths(&socket, &pid);
        supervisor.shared_eq_pipe = Some(previous.clone());
        supervisor.set_process_for_test(spawn_sleeping_child(), false);
        let previous_pid = supervisor.process.as_ref().unwrap().id();

        let result = supervisor.start_admitted_with(&cfg, Some(requested), |_| {
            Err("fixture: engine resolution failed".into())
        });

        assert_eq!(result.err().as_deref(), Some("fixture: engine resolution failed"));
        assert_eq!(supervisor.shared_eq_pipe(), Some(previous));
        assert!(supervisor.process_may_use_shared_eq_pipe());
        assert!(supervisor.process.as_mut().unwrap().try_wait().unwrap().is_none());
        assert_eq!(supervisor.process.as_ref().unwrap().id(), previous_pid);
        assert!(supervisor.audio_route_observation().applied.is_none());
        assert_eq!(supervisor.route_operation, crate::audio_route::RouteOperationState::Failed);
        supervisor.stop().unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn confirmed_previous_process_stop_clears_effective_pipe_before_new_start() {
        let (root, socket, pid) = test_runtime_paths("eq-pipe-cleared-after-stop");
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let previous = root.join("shared-eq-previous/pcm.f32le");
        let requested = root.join("shared-eq-requested/pcm.f32le");
        let cfg = AppConfig::default();
        let mut supervisor = MpdSupervisor::new_with_runtime_paths(&socket, &pid);
        supervisor.shared_eq_pipe = Some(previous);
        supervisor.set_process_for_test(spawn_sleeping_child(), false);

        let result = supervisor.start_admitted_with(&cfg, Some(requested), |supervisor| {
            supervisor.stop()?;
            assert!(supervisor.shared_eq_pipe().is_none());
            Err("fixture: new start did not begin".into())
        });

        assert_eq!(result.err().as_deref(), Some("fixture: new start did not begin"));
        assert!(supervisor.shared_eq_pipe().is_none());
        assert!(!supervisor.process_may_use_shared_eq_pipe());
        assert!(supervisor.process.is_none());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failed_new_start_does_not_publish_requested_pipe() {
        let (root, socket, pid) = test_runtime_paths("eq-pipe-new-start-failure");
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let requested = root.join("shared-eq-requested/pcm.f32le");
        let cfg = AppConfig::default();
        let mut supervisor = MpdSupervisor::new_with_runtime_paths(&socket, &pid);

        let result = supervisor.start_admitted_with(&cfg, Some(requested), |supervisor| {
            supervisor.stop()?;
            Err("fixture: MPD spawn failed".into())
        });

        assert_eq!(result.err().as_deref(), Some("fixture: MPD spawn failed"));
        assert!(supervisor.shared_eq_pipe().is_none());
        assert!(!supervisor.process_may_use_shared_eq_pipe());
        assert_eq!(supervisor.route_operation, crate::audio_route::RouteOperationState::Failed);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failed_cleanup_retains_unconfirmed_child_fifo_without_publishing_it() {
        let (root, socket, pid) = test_runtime_paths("eq-pipe-cleanup-uncertain");
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let requested = root.join("shared-eq-requested/pcm.f32le");
        let cfg = AppConfig::default();
        let mut supervisor = MpdSupervisor::new_with_runtime_paths(&socket, &pid);

        let result = supervisor.start_admitted_with(&cfg, Some(requested.clone()), |supervisor| {
            supervisor.set_process_for_test(spawn_sleeping_child(), false);
            Err("fixture: cleanup could not be confirmed".into())
        });

        assert!(result.is_err());
        assert!(supervisor.shared_eq_pipe().is_none());
        assert_eq!(supervisor.owned_process_eq_pipe, Some(Some(requested)));
        assert!(supervisor.process_may_use_shared_eq_pipe());
        assert!(supervisor.process.as_mut().unwrap().try_wait().unwrap().is_none());
        assert!(supervisor.audio_route_observation().applied.is_none());
        supervisor.stop().unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn shutdown_cancellation_clears_request_but_retains_live_child_identity() {
        let (root, socket, pid) = test_runtime_paths("eq-pipe-shutdown-cancelled-start");
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let requested = root.join("shared-eq-requested/pcm.f32le");
        let cfg = AppConfig::default();
        let mut supervisor = MpdSupervisor::new_with_runtime_paths(&socket, &pid);

        let result = supervisor.start_admitted_with(&cfg, Some(requested.clone()), |supervisor| {
            supervisor.set_process_for_test(spawn_sleeping_child(), false);
            Err("EQ_CANCELLED".into())
        });

        assert_eq!(result.err().as_deref(), Some("EQ_CANCELLED"));
        assert!(supervisor.requested_shared_eq_pipe.is_none());
        assert!(supervisor.shared_eq_pipe().is_none());
        assert_eq!(supervisor.owned_process_eq_pipe, Some(Some(requested)));
        assert!(supervisor.process_may_use_shared_eq_pipe());
        assert_eq!(supervisor.route_operation, crate::audio_route::RouteOperationState::Failed);
        supervisor.stop().unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unknown_live_process_output_identity_preserves_fifo_and_route_uncertainty() {
        let (root, socket, pid) = test_runtime_paths("eq-pipe-process-identity-unknown");
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let mut supervisor = MpdSupervisor::new_with_runtime_paths(&socket, &pid);
        supervisor.process = Some(spawn_sleeping_child());
        supervisor.owned_process_eq_pipe = None;
        supervisor.health = MpdHealth::Unavailable(MpdUnavailableReason::StartupFailed);
        supervisor.route_operation = crate::audio_route::RouteOperationState::Uncertain;

        assert!(supervisor.shared_eq_pipe().is_none());
        assert!(supervisor.process_may_use_shared_eq_pipe());
        let observation = supervisor.audio_route_observation();
        assert!(observation.applied.is_none());
        assert!(!observation.eq_pipe_configured);
        assert_eq!(observation.operation, crate::audio_route::RouteOperationState::Uncertain);
        supervisor.stop().unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn next_output_transition_reaps_uncertain_eq_child_before_using_no_eq_output() {
        let (root, socket, pid) = test_runtime_paths("eq-pipe-subsequent-transition");
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let old_request = root.join("shared-eq-obsolete/pcm.f32le");
        let cfg = AppConfig::default();
        let mut supervisor = MpdSupervisor::new_with_runtime_paths(&socket, &pid);
        let failed = supervisor.start_admitted_with(&cfg, Some(old_request.clone()), |supervisor| {
            supervisor.set_process_for_test(spawn_sleeping_child(), false);
            Err("fixture: post-spawn startup failure".into())
        });
        assert!(failed.is_err());
        assert!(supervisor.process_may_use_shared_eq_pipe());
        assert!(supervisor.shared_eq_pipe().is_none());

        supervisor
            .start_admitted_with(&cfg, None, |supervisor| {
                assert!(supervisor.process_may_use_shared_eq_pipe());
                supervisor.stop()?;
                assert!(!supervisor.process_may_use_shared_eq_pipe());
                supervisor.set_process_for_test(spawn_sleeping_child(), false);
                Ok(test_library_sync(&root))
            })
            .unwrap();

        assert!(supervisor.shared_eq_pipe().is_none());
        assert!(!supervisor.process_may_use_shared_eq_pipe());
        assert_eq!(supervisor.route_operation, crate::audio_route::RouteOperationState::Stable);
        supervisor.stop().unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn shared_output_with_pipewire_backend_disables_mpd_mixer() {
        let section = MpdSupervisor::audio_output_section(
            true,
            "ignored",
            "no",
            Some(SharedVolumeBackend::PipeWire),
        )
        .unwrap();

        assert!(section.contains("device \"default\""));
        assert!(section.contains("mixer_type \"none\""));
        assert!(!section.contains("mixer_type \"software\""));
        assert!(!section.contains("mixer_control"));
    }

    #[test]
    fn direct_pcm_and_dop_always_use_software_mixer_without_hardware_controls() {
        for device in ["hw:CARD=SoundBar,DEV=0", "hw:2,0"] {
            for dop in ["no", "yes"] {
                let section = MpdSupervisor::audio_output_section(false, device, dop, None).unwrap();
                assert!(section.contains(&format!("device \"{}\"", device)));
                assert!(section.contains(&format!("dop \"{}\"", dop)));
                assert!(section.contains("mixer_type \"software\""));
                for hardware in ["mixer_device", "mixer_control", "mixer_index", "mixer_type \"hardware\""] {
                    assert!(!section.contains(hardware));
                }
            }
        }
    }

    #[test]
    fn shared_volume_capture_failure_keeps_rollback_silent_instead_of_assuming_unity() {
        let mut supervisor=MpdSupervisor::new("/unused/owned-shared-volume.socket");
        supervisor.capture_shared_software_volume(||Ok(vec!["volume: 43".into(),"state: play".into()])).unwrap();
        assert_eq!(supervisor.shared_software_volume,Some(43));
        assert!(supervisor.capture_shared_software_volume(||Err("timeout".into())).is_err());
        assert_eq!(supervisor.shared_software_volume,Some(0));
        assert!(supervisor.capture_shared_software_volume(||Ok(vec!["state: stop".into()])).is_err());
        assert_eq!(supervisor.shared_software_volume,Some(0));
    }

    #[test]
    fn public_volume_backend_matches_direct_policy_and_shared_backend() {
        for shared in [None, Some(SharedVolumeBackend::PipeWire), Some(SharedVolumeBackend::MpdSoftware)] {
            assert_eq!(MpdSupervisor::public_volume_backend(false, shared), VolumeBackend::DirectEquipment);
        }
        assert_eq!(MpdSupervisor::public_volume_backend(true, None), VolumeBackend::MpdSoftware);
        assert_eq!(MpdSupervisor::public_volume_backend(true, Some(SharedVolumeBackend::PipeWire)), VolumeBackend::PipeWire);
        assert_eq!(MpdSupervisor::public_volume_backend(true, Some(SharedVolumeBackend::MpdSoftware)), VolumeBackend::MpdSoftware);
    }

    #[test]
    fn shutdown_response_distinguishes_ok_ack_and_early_eof() {
        let mut ok = std::io::Cursor::new(b"OK\n");
        assert!(MpdSupervisor::read_command_ok(&mut ok, "stop").is_ok());

        let mut ack = std::io::Cursor::new(b"ACK [5@0] {stop} unknown command\n");
        assert!(MpdSupervisor::read_command_ok(&mut ack, "stop")
            .unwrap_err()
            .contains("recusou"));

        let mut eof = std::io::Cursor::new(Vec::<u8>::new());
        assert!(MpdSupervisor::read_command_ok(&mut eof, "stop")
            .unwrap_err()
            .contains("antes de confirmar"));
    }

    #[test]
    fn stale_pid_file_is_removed_without_signalling_its_process() {
        let (dir, socket_path, pid_path) = test_runtime_paths("stale-pid");
        let mut unrelated_child = spawn_sleeping_child();
        fs::write(&pid_path, unrelated_child.id().to_string()).unwrap();

        let mut supervisor = MpdSupervisor::new_with_runtime_paths(&socket_path, &pid_path);
        supervisor.prepare_runtime_files().unwrap();

        assert!(unrelated_child.try_wait().unwrap().is_none());
        assert!(!pid_path.exists());

        unrelated_child.kill().unwrap();
        unrelated_child.wait().unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn stop_reaps_owned_child_without_pid_file_or_socket() {
        let (dir, socket_path, pid_path) = test_runtime_paths("child-without-pid");
        let child = spawn_sleeping_child();
        let child_pid = child.id();

        let mut supervisor = MpdSupervisor::new_with_runtime_paths(&socket_path, &pid_path);
        supervisor.process = Some(child);
        supervisor.owns_runtime_files = true;

        supervisor.stop().unwrap();

        assert!(supervisor.process.is_none());
        assert!(!Path::new(&format!("/proc/{}", child_pid)).exists());

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn early_child_exit_is_reported_and_runtime_files_are_cleaned() {
        let (dir, socket_path, pid_path) = test_runtime_paths("early-exit");
        let mut child = Command::new("sh")
            .arg("-c")
            .arg("exit 7")
            .spawn()
            .expect("deve iniciar processo auxiliar");
        child.wait().expect("processo auxiliar deve encerrar");
        fs::write(&pid_path, child.id().to_string()).unwrap();

        let mut supervisor = MpdSupervisor::new_with_runtime_paths(&socket_path, &pid_path);
        supervisor.process = Some(child);
        supervisor.owns_runtime_files = true;

        let error = supervisor
            .wait_for_startup(1, Duration::ZERO)
            .expect_err("processo já encerrado deve falhar");

        assert!(error.message.contains("encerrou antes de criar o socket"));
        assert_eq!(error.reason, "process_exited");
        assert_eq!(error.cleanup_outcome, "confirmed");
        assert!(supervisor.process.is_none());
        assert!(!pid_path.exists());

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn startup_timeout_reaps_owned_child_and_cleans_runtime_files() {
        let (dir, socket_path, pid_path) = test_runtime_paths("startup-timeout");
        let child = spawn_sleeping_child();
        let child_pid = child.id();
        fs::write(&pid_path, child_pid.to_string()).unwrap();

        let mut supervisor = MpdSupervisor::new_with_runtime_paths(&socket_path, &pid_path);
        supervisor.process = Some(child);
        supervisor.owns_runtime_files = true;

        let error = supervisor
            .wait_for_startup(1, Duration::ZERO)
            .expect_err("socket ausente deve falhar");

        assert!(error.message.contains("Tempo esgotado"));
        assert_eq!(error.reason, "startup_timeout");
        assert_eq!(error.last_observation, Some("socket_not_observed"));
        assert!(supervisor.process.is_none());
        assert!(!pid_path.exists());
        assert!(!Path::new(&format!("/proc/{}", child_pid)).exists());

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn startup_wait_classifies_missing_process_and_query_error_without_raw_telemetry() {
        let (dir, socket_path, pid_path) = test_runtime_paths("startup-process-missing");
        let mut supervisor = MpdSupervisor::new_with_runtime_paths(&socket_path, &pid_path);
        let failure = supervisor.wait_for_startup(1, Duration::ZERO).unwrap_err();
        assert_eq!(failure.reason, "process_missing");
        assert_eq!(failure.cleanup_outcome, "confirmed");
        fs::remove_dir_all(dir).unwrap();

        let (dir, socket_path, pid_path) = test_runtime_paths("startup-process-query-failed");
        let mut supervisor = MpdSupervisor::new_with_runtime_paths(&socket_path, &pid_path);
        let failure = supervisor.startup_process_query_failure(std::io::Error::other("private detail"));
        assert_eq!(failure.reason, "process_query_failed");
        assert_eq!(failure.cleanup_outcome, "confirmed");
        assert!(failure.message.contains("private detail"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn startup_readiness_distinguishes_pid_and_socket_observations() {
        let (dir, socket_path, pid_path) = test_runtime_paths("startup-pid-observations");
        let supervisor = MpdSupervisor::new_with_runtime_paths(&socket_path, &pid_path);
        assert_eq!(
            supervisor.validate_started_process(10).unwrap(),
            StartupReadiness::Waiting("pid_missing")
        );

        fs::write(&pid_path, "not-a-pid").unwrap();
        assert_eq!(
            supervisor.validate_started_process(10).unwrap_err().0,
            StartupReadinessError::PidInvalid
        );

        fs::write(&pid_path, "11").unwrap();
        assert_eq!(
            supervisor.validate_started_process(10).unwrap_err().0,
            StartupReadinessError::PidMismatch
        );

        fs::remove_file(&pid_path).unwrap();
        fs::create_dir(&pid_path).unwrap();
        assert_eq!(
            supervisor.validate_started_process(10).unwrap_err().0,
            StartupReadinessError::PidReadFailed
        );
        fs::remove_dir(&pid_path).unwrap();

        fs::write(&pid_path, "10").unwrap();
        fs::write(&socket_path, "not a unix socket").unwrap();
        assert_eq!(
            supervisor.validate_started_process(10).unwrap(),
            StartupReadiness::Waiting("socket_connect_failed")
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn startup_readiness_rejects_non_mpd_greeting() {
        use std::io::Write as _;
        use std::os::unix::net::UnixListener;

        let (dir, socket_path, pid_path) = test_runtime_paths("startup-invalid-greeting");
        let listener = UnixListener::bind(&socket_path).unwrap();
        fs::write(&pid_path, std::process::id().to_string()).unwrap();
        let peer = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.write_all(b"NOT MPD\n").unwrap();
        });
        let supervisor = MpdSupervisor::new_with_runtime_paths(&socket_path, &pid_path);
        let failure = supervisor.validate_started_process(std::process::id()).unwrap_err();
        assert_eq!(failure.0, StartupReadinessError::GreetingInvalid);
        peer.join().unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn startup_wait_preserves_primary_reason_when_cleanup_fails() {
        let (dir, socket_path, pid_path) = test_runtime_paths("startup-cleanup-failure");
        let mut supervisor = MpdSupervisor::new_with_runtime_paths(&socket_path, &pid_path);
        let fifo = supervisor.analyzer_fifo_path_for_instance();
        fs::create_dir(&fifo).unwrap();
        supervisor.owns_analyzer_fifo = true;

        let failure = supervisor.startup_wait_failure(
            "greeting_invalid",
            None,
            "synthetic failure".into(),
        );
        assert_eq!(failure.reason, "greeting_invalid");
        assert_eq!(failure.cleanup_outcome, "failed");
        let cleanup_summary = failure.cleanup_error_summary.as_deref().unwrap();
        assert!(cleanup_summary.starts_with("error_hint="));
        assert!(!cleanup_summary.contains(&dir.display().to_string()));
        assert!(failure.message.contains("synthetic failure"));
        assert!(failure.message.contains("cleanup"));

        fs::remove_dir(&fifo).unwrap();
        supervisor.owns_analyzer_fifo = false;
        supervisor.stop().unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn cleanup_removes_owned_runtime_files_and_is_idempotent() {
        let (dir, socket_path, pid_path) = test_runtime_paths("runtime-cleanup");
        fs::write(&socket_path, "stale socket").unwrap();
        fs::write(&pid_path, "1234").unwrap();
        let fifo_path = dir.join("analyzer.pcm");
        MpdSupervisor::prepare_analyzer_fifo_path(&fifo_path).unwrap();

        let mut supervisor = MpdSupervisor::new_with_runtime_paths(&socket_path, &pid_path);
        supervisor.owns_runtime_files = true;
        supervisor.owns_analyzer_fifo = true;

        supervisor
            .cleanup_owned_runtime_files(Some(1234), true)
            .unwrap();
        supervisor.cleanup_owned_runtime_files(None, false).unwrap();

        assert!(!socket_path.exists());
        assert!(!pid_path.exists());
        assert!(!fifo_path.exists());
        assert!(!supervisor.owns_runtime_files);

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn analyzer_fifo_is_private_and_prepared_before_process_start() {
        let (dir, socket_path, pid_path) = test_runtime_paths("analyzer-fifo-prepare");
        let mut supervisor = MpdSupervisor::new_with_runtime_paths(&socket_path, &pid_path);

        supervisor.prepare_runtime_files().unwrap();

        let fifo_path = dir.join("analyzer.pcm");
        let metadata = fs::metadata(&fifo_path).unwrap();
        assert!(metadata.file_type().is_fifo());
        assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
        assert!(supervisor.process.is_none());
        assert!(supervisor.owns_analyzer_fifo);

        supervisor.cleanup_owned_runtime_files(None, false).unwrap();
        assert!(!fifo_path.exists());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn legacy_retired_ids_are_not_reused_after_empty_startup_reconciliation() {
        let (root, library) = library_test_paths("legacy-durable-identities");
        let a = root.join("old/Music");
        let b = root.join("new/Music");
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(&b).unwrap();
        MpdSupervisor::reconcile_library_symlinks(&library, &[configured_folder(&a)]).unwrap();
        MpdSupervisor::reconcile_library_symlinks(&library, &[]).unwrap();
        MpdSupervisor::reconcile_library_symlinks(&library, &[configured_folder(&b)]).unwrap();
        assert!(!library.join("Music").exists());
        assert_eq!(fs::canonicalize(library.join("Music (2)")).unwrap(), b);
        let sources =
            MpdSupervisor::local_library_sources_in(&library, &[configured_folder(&b)]).unwrap();
        assert_eq!(sources[0].id, "Music (2)");
        fs::remove_dir_all(root).unwrap();
    }

    include!("supervisor_startup_tests.rs");

}

#[cfg(test)]
mod fifo_reservation_tests {
 use super::*;
 use std::os::unix::ffi::OsStrExt;
 fn pipe(parent:&std::path::Path)->PathBuf{let path=parent.join("pcm.f32le");let c=std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();assert_eq!(unsafe{libc::mkfifo(c.as_ptr(),0o600)},0);path}
 #[test]fn failed_validation_releases_new_reservation_without_stopping_old_shared_child(){
  let root=tempfile::tempdir().unwrap();let path=pipe(root.path());let lease=crate::shared_dsp::fifo::test_reservation(path.clone());
  let mut supervisor=MpdSupervisor::new_with_runtime_paths(&root.path().join("socket"),&root.path().join("pid"));
  let child=std::process::Command::new("/bin/sleep").arg("30").spawn().unwrap();let pid=child.id();supervisor.set_process_for_test(child,false);
  let mut cfg=AppConfig::default();cfg.audio_output_type="alsa".into();cfg.alsa_device="hw:CARD=fixture,DEV=0".into();
  assert!(supervisor.start_reserved_eq_output(&cfg,lease,false).is_err());assert_eq!(supervisor.process.as_ref().unwrap().id(),pid);assert!(!supervisor.has_eq_reservation());assert!(path.exists());supervisor.stop().unwrap();
 }
 #[test]fn uncertain_child_blocks_release_and_second_start_until_stop_confirmed(){
  let root=tempfile::tempdir().unwrap();let path=pipe(root.path());
  let mut supervisor=MpdSupervisor::new_with_runtime_paths(&root.path().join("socket"),&root.path().join("pid"));
  supervisor.process=Some(std::process::Command::new("/bin/sleep").arg("30").spawn().unwrap());supervisor.owned_process_eq_pipe=None;
  let mut cfg=AppConfig::default();cfg.audio_output_type="alsa".into();cfg.alsa_device="hw:CARD=fixture,DEV=0".into();
  assert!(supervisor.start_reserved_eq_output(&cfg,crate::shared_dsp::fifo::test_reservation(path.clone()),false).is_err());
  assert!(supervisor.has_eq_reservation());assert!(supervisor.confirm_eq_fifo_release().is_err());
  assert!(supervisor.start_reserved_eq_output(&cfg,crate::shared_dsp::fifo::test_reservation(path),false).is_err());
  supervisor.stop().unwrap();supervisor.confirm_eq_fifo_release().unwrap();assert!(!supervisor.has_eq_reservation());
 }
}

#[cfg(test)]
mod fifo_retry_tests {
 use super::*;
 use std::os::unix::ffi::OsStrExt;
 #[test]
 fn intermediate_startup_cleanup_keeps_reservation_for_compatibility_retry(){
  let root=tempfile::tempdir().unwrap();let path=root.path().join("pcm.f32le");let c=std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();assert_eq!(unsafe{libc::mkfifo(c.as_ptr(),0o600)},0);
  let consumed=crate::shared_dsp::fifo::test_reservation(path.clone()).consume(1).unwrap_or_else(|_|panic!("consume"));
  let mut supervisor=MpdSupervisor::new_with_runtime_paths(&root.path().join("socket"),&root.path().join("pid"));
  supervisor.eq_reservation=Some(consumed);supervisor.reserved_start_in_progress=true;
  supervisor.set_process_for_test(std::process::Command::new("/bin/sleep").arg("30").spawn().unwrap(),false);
  supervisor.owned_process_eq_pipe=Some(Some(path));supervisor.stop().unwrap();
  assert!(supervisor.eq_reservation.is_none());assert!(supervisor.pending_eq_reservation.is_some());assert!(supervisor.confirm_eq_fifo_release().is_err());
  // A retry transfers the same consumed grant; it does not consume a released grant.
  supervisor.eq_reservation=supervisor.pending_eq_reservation.take();
  supervisor.set_process_for_test(std::process::Command::new("/bin/sleep").arg("30").spawn().unwrap(),false);
  supervisor.stop().unwrap();assert!(supervisor.pending_eq_reservation.is_some());
  supervisor.reserved_start_in_progress=false;supervisor.confirm_eq_fifo_release().unwrap();assert!(!supervisor.has_eq_reservation());
 }
}

#[cfg(test)]
mod fifo_new_child_tests {
 use super::*;use std::os::unix::ffi::OsStrExt;
 #[test]fn spawned_unconfirmed_child_keeps_consumed_reservation_without_published_pipe(){
  let root=tempfile::tempdir().unwrap();let path=root.path().join("pcm.f32le");let c=std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();assert_eq!(unsafe{libc::mkfifo(c.as_ptr(),0o600)},0);
  let mut supervisor=MpdSupervisor::new_with_runtime_paths(&root.path().join("socket"),&root.path().join("pid"));
  supervisor.eq_reservation=Some(crate::shared_dsp::fifo::test_reservation(path.clone()).consume(1).unwrap_or_else(|_|panic!("consume")));
  supervisor.process=Some(std::process::Command::new("/bin/sleep").arg("30").spawn().unwrap());let pid=supervisor.process.as_ref().unwrap().id();
  supervisor.owned_process_eq_pipe=None;assert!(supervisor.shared_eq_pipe().is_none());assert!(supervisor.confirm_eq_fifo_release().is_err());assert_eq!(supervisor.process.as_ref().unwrap().id(),pid);assert!(path.exists());
  supervisor.stop().unwrap();supervisor.confirm_eq_fifo_release().unwrap();assert!(!supervisor.has_eq_reservation());assert!(!std::path::Path::new(&format!("/proc/{pid}")).exists());
 }
}

#[cfg(test)]
mod fifo_pending_restart_tests {
 use super::*;use std::os::unix::ffi::OsStrExt;
 #[test]fn raw_eq_restart_cannot_reuse_an_old_pending_reservation(){
  let root=tempfile::tempdir().unwrap();let path=root.path().join("pcm.f32le");let c=std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();assert_eq!(unsafe{libc::mkfifo(c.as_ptr(),0o600)},0);
  let mut supervisor=MpdSupervisor::new_with_runtime_paths(&root.path().join("socket"),&root.path().join("pid"));
  supervisor.pending_eq_reservation=Some(crate::shared_dsp::fifo::test_reservation(path.clone()).consume(1).unwrap_or_else(|_|panic!("consume")));
  assert_eq!(supervisor.start_admitted_with_eq_pipe(&AppConfig::default(),None,Some(path),false).err().as_deref(),Some("EQ_FIFO_RESERVATION_REQUIRED"));
  assert!(supervisor.process.is_none());supervisor.confirm_eq_fifo_release().unwrap();assert!(!supervisor.has_eq_reservation());
 }
}
