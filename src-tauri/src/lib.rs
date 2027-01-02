#[cfg(all(feature = "experimental-package", dev))]
compile_error!("experimental-package must be built with `tauri build` so it embeds the production frontend");
#[cfg(all(feature = "homologation-package", not(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))))]
compile_error!("homologation-package requires x86_64 or aarch64 Linux");
// On x86_64 the homologation Direct engine already is the published one.
#[cfg(all(feature = "homologation-distribution-engines", not(target_arch = "aarch64")))]
compile_error!("homologation-distribution-engines requires aarch64");
#[cfg(all(feature = "arch-runtime-profile", not(all(target_os = "linux", target_arch = "x86_64"))))]
compile_error!("arch-runtime-profile requires x86_64 Linux");

mod ab_commands;
mod ab_comparison;
mod alsa_observation;
mod alsa_preflight;
mod analyzer;
mod artwork_progress;
mod audio;
#[cfg(target_os = "linux")]
mod booklet;
#[allow(dead_code)]
mod audio_transition;
#[allow(dead_code)]
mod audio_transition_journal;
mod catalog_genres;
mod config;
mod direct_playback;
mod direct_volume;
mod equalizer;
mod equalizer_autoeq;
mod equalizer_portable;
mod music_sources;
mod playback_notice;
mod failed_track;
mod server_lookup;
mod collection_play;
mod continue_similar;
mod server_listens;
#[cfg(test)]
mod queue_check_tests;
mod playback_options;
mod signal_processing;
mod bit_perfect;
// The isolated OPRA reader is intentionally not wired to networking or EQ
// application yet; AUTOEQ-071-03 validates its parsing contract only.
mod album_file_sizes;
mod bounded_artwork_io;
mod config_save_operation;
mod diagnostics;
mod queue_trace;
mod draw_delay;
mod engine_start_diagnostics;
#[cfg(target_os = "linux")]
mod energy_inhibition;
#[cfg(target_os = "linux")]
mod screen_awake;
#[cfg(feature = "homologation-package")]
mod homologation_control;
mod equalizer_commands;
mod headphones;
mod favorites;
mod first_run_managed;
mod index_coverage;
#[cfg(test)]
mod initial_background_tests;
mod initial_plex_playback;
mod installed_runtimes;
mod library_doctor;
mod library_recovery;
mod library_details;
mod library_refresh;
#[cfg(target_os = "linux")]
mod linux_webkit_policy;
mod listening_history;
mod local_changes;
mod local_credits;
mod local_diagnostics;
mod diagnostic_environment;
mod local_file_info;
mod local_import_artwork;
mod local_import_preview;
mod local_media;
mod local_own_writes;
mod local_watcher;
mod engine_source_retry;
mod folder_recovery;
mod network_folders;
mod audio_restart;
#[allow(dead_code)]
mod managed_preparation;
mod managed_save_intent;
mod manual_check_playback;
mod mpd_engine;
mod mpris;
mod mpris_shutdown;
mod navidrome;
mod stream_witness;
mod plex_stream;
mod jellyfin;
mod online_artwork;
mod online_lyrics;
mod online_metadata;
#[allow(dead_code)]
mod opra_catalog;
#[allow(dead_code)]
mod opra_compat;
mod opra_online;
mod persistence;
mod backup_restore;
mod portable_backup;
mod player_source_info;
mod m3u;
mod playlists;
mod plex;
mod profile_lease;
mod radio;
mod recovery_catalog;
mod recovery_fs;
mod recovery_sandbox;
mod recovery_set;
#[cfg(target_os = "linux")]
mod autostart;
#[cfg(target_os = "linux")]
mod keep_open;
#[cfg(target_os = "linux")]
pub use keep_open::keep_open;
mod remote_lyrics;
mod remote_output;
mod remote;
mod remote_access;
mod remote_bridge;
mod remote_power;
mod remote_discovery;
mod remote_http;
mod remote_network_policy;
mod usage_mode_migration;
#[cfg(target_os = "linux")]
mod remote_network_runtime;
mod scrobbling;
mod shared_dsp;
mod shared_mute;
mod shared_volume;
mod sleep_timer;
mod stop_after;
mod smart_playlists;
mod record_credits;
mod source_availability;
mod source_identity;
mod source_quarantine;
mod source_retirement;
#[cfg(target_os = "linux")]
mod sqlite_artwork;
mod sqlite_library;
mod sqlite_initial_index;
mod supervisor;
mod catalog_backups;
mod startup_failure;
mod system_tray;
mod tags;
mod update_checker;
mod upnp;
mod upnp_bridge;
mod upnp_protocol;
// SACD is created only for an explicit stereo playback request, never during
// normal app startup.
#[cfg(target_os = "linux")]
#[allow(dead_code)]
mod sacd_http;
#[cfg(target_os = "linux")]
#[allow(dead_code)]
mod sacd_media;
#[cfg(target_os = "linux")]
mod sacd_background;

use analyzer::{AnalyzerState, AudioAnalyzer};

use audio::{
    list_audio_devices, AudioDevice, AudioEngine, AudioState, DeviceSwitchSnapshot,
    MediaLocator, MpdPlaybackSnapshot, MpdProbeFailure, MpdRefreshCompletion, PlaybackStatus,
    ResolvedDeviceSwitchQueue, TargetedLibraryUpdateErrorCode, TrackMetadata, VolumeBackend, VolumeStatus,
    STARTUP_QUEUE_RECOVERY_BUDGET,
};
use config::{AppConfig, ConfigSaveError};
use favorites::FavoriteAlbum;
use local_watcher::LocalWatcherState;
use playlists::{NewPlaylistItem, Playlist, PlaylistState, PlaylistStore};
use plex::{
    PlexAlbum, PlexClient, PlexCollection, PlexImageRef, PlexLibrary, PlexMediaAvailability,
    PlexSearchResults, PlexTrack,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use shared_volume::{PipeWireVolume, SharedVolumeBackend};
use sqlite_library::SqliteLibraryState;
use std::cell::Cell;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant};
use supervisor::{MpdHealth, MpdProcessObservation, MpdSupervisor, MpdUnavailableReason};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, Window, WindowEvent};

pub struct PlexState(pub Mutex<PlexClient>);
pub struct SupervisorState(pub Mutex<MpdSupervisor>);
pub struct ConfigState(pub Mutex<AppConfig>);

#[derive(Default)]
struct ProfileServiceRestoreState {
    attempted: AtomicBool,
    remote_attempted: AtomicBool,
    shutdown_started: AtomicBool,
    lifecycle: Mutex<()>,
}

impl ProfileServiceRestoreState {
    fn run_once_if(&self, eligible: bool, shutdown_requested: bool, restore: impl FnOnce(),
    ) -> bool {
        self.run_once_using(&self.attempted, eligible, shutdown_requested, restore)
    }

    fn run_remote_once_if(&self, eligible: bool, shutdown_requested: bool, restore: impl FnOnce(),
    ) -> bool {
        self.run_once_using(&self.remote_attempted, eligible, shutdown_requested, restore)
    }

    fn run_once_using(
        &self,
        attempted: &AtomicBool,
        eligible: bool,
        shutdown_requested: bool,
        restore: impl FnOnce(),
    ) -> bool {
        if !eligible || shutdown_requested || self.shutdown_started.load(Ordering::Acquire) {
            return false;
        }
        let Ok(_lifecycle) = self.lifecycle.lock() else {
            return false;
        };
        if shutdown_requested
            || self.shutdown_started.load(Ordering::Acquire)
            || attempted
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
        {
            return false;
        }
        restore();
        true
    }

    fn begin_shutdown(&self) {
        if let Ok(_lifecycle) = self.lifecycle.lock() {
            self.shutdown_started.store(true, Ordering::Release);
        }
    }
}

static AUDIO_ROUTE_SNAPSHOT_GENERATION: AtomicU64 = AtomicU64::new(0);
mod shutdown_attempt;
pub struct ConfigTransactionState {
    operations: Arc<config_save_operation::Coordinator>,
    initial_plex: initial_plex_playback::Gate,
    addition_playback: initial_plex_playback::Gate,
    manual_check_playback: Arc<manual_check_playback::Gate>,
    startup_config_read_gate: Mutex<bool>,
    source_mirror_cache: source_availability::MirrorReadCache,
    restart_gate: Mutex<()>,
    preparation: managed_preparation::ManagedPreparationCoordinator,
    lifecycle: AtomicU8,
    shutdown_attempt: Arc<shutdown_attempt::State>,
}

struct RestartPermit<'a> {
    _guard: std::sync::MutexGuard<'a, ()>,
}

// Only a validated, live startup reconciliation or explicit check may own library.next.
// Hold the gate through admission, then let readers check persistent config and
// journal without mistaking this operation's staging for an abandoned Save.
struct StartupConfigReadGuard<'a> {
    state: &'a Mutex<bool>,
    admission: Option<std::sync::MutexGuard<'a, bool>>,
}

impl StartupConfigReadGuard<'_> {
    fn allow_reads(&mut self, config_dir: &Path) -> Result<(), String> {
        managed_save_intent::check_startup(config_dir)?;
        AppConfig::load_from_path(&config_dir.join("config.json"))?;
        if let Some(mut admission) = self.admission.take() {
            *admission = true;
        }
        Ok(())
    }
}

impl Drop for StartupConfigReadGuard<'_> {
    fn drop(&mut self) {
        if let Some(admission) = self.admission.as_mut() {
            **admission = false;
        } else {
            *self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = false;
        }
    }
}

const MAIN_WINDOW_LABEL: &str = "main";
const LOCAL_LIBRARY_RECONCILED_EVENT: &str = "local-library-reconciled";
const SHUTDOWN_REQUESTED: u8 = 1;
const SHUTDOWN_STARTED: u8 = 1 << 1;
const MANUAL_RESCAN_TIMEOUT: Duration = Duration::from_secs(300);
const MANUAL_RESCAN_POLL_INTERVAL: Duration = Duration::from_millis(100);
const ADDED_SOURCE_FULL_RESCAN_REQUIRED: &str = "LOCAL_SOURCE_FULL_RESCAN_REQUIRED";
const ADDED_SOURCE_STAGING_CLEANUP_FAILED: &str = "LOCAL_SOURCE_STAGING_CLEANUP_FAILED";
static MIRROR_GENERATION_SEQUENCE: AtomicU64 = AtomicU64::new(0);

struct SettingsSaveDiagnostics {
    strategy: Cell<&'static str>,
    rejection: Cell<&'static str>,
    mpd_last_confirmed: Cell<&'static str>,
}

impl SettingsSaveDiagnostics {
    fn new() -> Self {
        Self {
            strategy: Cell::new("skip"),
            rejection: Cell::new("not_evaluated"),
            mpd_last_confirmed: Cell::new("unknown"),
        }
    }

    fn stage(&self, stage: &'static str, started: Instant, outcome: &'static str) {
        eprintln!(
            "[MirrorSave] stage={stage} duration_ms={} outcome={outcome}",
            started.elapsed().as_millis()
        );
    }

    fn finish(&self, result: &Result<(), String>) {
        eprintln!("{}", self.summary(result));
    }

    fn summary(&self, result: &Result<(), String>) -> String {
        let (mpd_state, mpd_availability) = match self.mpd_last_confirmed.get() {
            "stopped" => ("stopped", "unavailable"),
            "available_at_audit" | "available_at_restart" | "available_at_recovery_rescan"
            | "available_at_playback_restore" => ("running_last_confirmed", "last_confirmed"),
            _ => ("unknown", "unconfirmed"),
        };
        format!(
            "[MirrorSave] final_strategy={} update_rejection={} outcome={} mpd_state={} mpd_availability={} mpd_last_confirmed={}",
            self.strategy.get(),
            self.rejection.get(),
            if result.is_ok() { "ok" } else { "error" },
            mpd_state,
            mpd_availability,
            self.mpd_last_confirmed.get()
        )
    }
}

fn should_start_mpd_on_startup(config_valid: bool, config: &AppConfig) -> bool {
    config_valid && !config.first_run
}

fn should_start_mpd_for_null_test(
    config_valid: bool,
    config: &AppConfig,
    null_output_test: bool,
) -> bool {
    null_output_test || should_start_mpd_on_startup(config_valid, config)
}

const NULL_OUTPUT_TEST_ENV: &str = "SONANTE_064_TEST_NULL_OUTPUT";

fn parse_null_output_test_mode(value: Option<&std::ffi::OsStr>, debug_build: bool,
) -> Result<bool, String> {
    match value {
        None => Ok(false),
        Some(value) if value == "1" && debug_build => Ok(true),
        Some(value) if value == "1" => Err("NULL_OUTPUT_TEST_REQUIRES_DEVELOPMENT_BUILD".into()),
        Some(_) => Err("NULL_OUTPUT_TEST_VALUE_INVALID".into()),
    }
}

fn requested_null_output_test_mode() -> Result<bool, String> {
    parse_null_output_test_mode(std::env::var_os(NULL_OUTPUT_TEST_ENV).as_deref(), cfg!(debug_assertions),
    )
}

pub(crate) fn null_output_test_mode() -> bool {
    requested_null_output_test_mode().unwrap_or(false)
}

#[cfg(test)]
mod null_output_test_mode_tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn null_output_mode_requires_an_exact_opt_in_and_a_debug_build() {
        assert!(!parse_null_output_test_mode(None, true).unwrap());
        assert!(parse_null_output_test_mode(Some(OsStr::new("1")), true).unwrap());
        assert_eq!(
            parse_null_output_test_mode(Some(OsStr::new("1")), false).unwrap_err(),
            "NULL_OUTPUT_TEST_REQUIRES_DEVELOPMENT_BUILD"
        );
        assert_eq!(
            parse_null_output_test_mode(Some(OsStr::new("true")), true).unwrap_err(),
            "NULL_OUTPUT_TEST_VALUE_INVALID"
        );
    }

    #[test]
    fn null_test_starts_private_supervisor_on_a_fresh_first_run_profile() {
        let config = AppConfig::default();
        assert!(!should_start_mpd_for_null_test(false, &config, false));
        assert!(should_start_mpd_for_null_test(false, &config, true));
    }
}

fn is_shared_output(config: &AppConfig) -> bool {
    null_output_test_mode()
        || crate::audio_route::interpret_legacy_route(&config.audio_output_type, &config.alsa_device,
        )
            .route.access
            == crate::audio_route::AudioAccess::Shared
}

fn is_shared_to_direct_transition(current: &AppConfig, proposed: &AppConfig) -> bool {
    !current.first_run
        && is_shared_output(current)
        && proposed.audio_output_type == "alsa"
        && !is_shared_output(proposed)
}

fn configured_audio_route(
    config: &AppConfig,
    processing: crate::audio_route::AudioProcessing,
) -> Result<crate::audio_route::AudioRoute, String> {
    let mut route = crate::audio_route::interpret_legacy_route(
        &config.audio_output_type,
        &config.alsa_device).route;
    route.processing = processing;
    route.validate().map_err(|_| "A rota de áudio solicitada é inválida.".to_string())?;
    Ok(route)
}

fn validate_config_change_preflight(
    observed: &AppConfig,
    current: &AppConfig,
    proposed: &AppConfig,
    probe: impl FnOnce(&str) -> Result<(), alsa_preflight::PreflightError>,
) -> Result<(), String> {
    if current != observed {
        return Err(
            "A configuração mudou durante a preparação da troca de saída. Tente novamente."
                .to_string(),
        );
    }
    let current_direct = (!is_shared_output(current)).then_some(current.alsa_device.as_str());
    let direct_endpoint_changed = proposed.audio_output_type != current.audio_output_type
        || proposed.alsa_device != current.alsa_device;
    let proposed_direct = proposed.audio_output_type == "alsa" && !is_shared_output(proposed);
    if proposed_direct && direct_endpoint_changed
        && !alsa_preflight::is_physical_address(&proposed.alsa_device)
    {
        return Err("ALSA_DIRECT_ENDPOINT_INVALID".into());
    }
    // A preflight PCM open while Shared is active reports the current
    // PipeWire owner as a conflict. Defer availability to the owned
    // supervisor after it has released its route; identity syntax remains
    // checked above and the post-release path observes the real PCM state.
    if proposed_direct && direct_endpoint_changed
        && !is_shared_to_direct_transition(current, proposed)
        && alsa_preflight::should_probe(&proposed.alsa_device, current_direct)
    {
        probe(&proposed.alsa_device).map_err(|error| error.code().to_string())?;
    }
    Ok(())
}

fn alsa_transition_error(stage: &str, reason: alsa_observation::Reason) -> String {
    let (code, message) = match reason {
        alsa_observation::Reason::Occupied => ("ALSA_DIRECT_DEVICE_BUSY", "o dispositivo continua ocupado por outro cliente",
        ),
        alsa_observation::Reason::Changed => ("ALSA_DIRECT_DEVICE_CHANGED", "a identidade do dispositivo mudou durante a transição",
        ),
        alsa_observation::Reason::Unavailable => ("ALSA_DIRECT_DEVICE_UNAVAILABLE", "o dispositivo selecionado não está disponível",
        ),
        alsa_observation::Reason::NotOwned => ("ALSA_DIRECT_ACQUISITION_UNCONFIRMED", "o MPD não adquiriu o PCM dentro do prazo",
        ),
        alsa_observation::Reason::Busy => ("ALSA_DIRECT_ACQUISITION_UNCONFIRMED", "a observação do PCM permaneceu ocupada até o prazo",
        ),
        _ => ("ALSA_DIRECT_STATE_UNCONFIRMED", "não foi possível comprovar com segurança o estado do dispositivo",
        ),
    };
    format!("{code}: {message} (etapa {stage}).")
}

fn start_direct_after_shared_release<T>(
    stop_owned_route: impl FnOnce() -> Result<(), String>,
    wait_for_physical_release: impl FnOnce() -> Result<(), String>,
    start_direct: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    stop_owned_route()?;
    wait_for_physical_release()?;
    start_direct()
}

fn confirm_playing_direct_route_before_commit(
    required: bool,
    resume_and_confirm_mpd: impl FnOnce() -> Result<(), String>,
    verify_owned_pcm: impl FnOnce() -> Result<(), String>,
) -> Result<bool, String> {
    if !required { return Ok(false); }
    // MPD is the sole PCM acquisition owner. A successful protocol state alone
    // is insufficient; the read-only procfs observation must attribute the
    // selected PCM stream to that exact child before config is persisted.
    resume_and_confirm_mpd()?;
    verify_owned_pcm()?;
    Ok(true)
}

fn verify_direct_pcm_owned(
    supervisor: &Mutex<MpdSupervisor>,
    config: &AppConfig,
    identity: &alsa_observation::DeviceIdentity,
) -> Result<(), String> {
    let expected_route = configured_audio_route(config, crate::audio_route::AudioProcessing::Off)?;
    let (pid, generation) = {
        let supervisor = supervisor.lock().map_err(|_| "ALSA_DIRECT_SUPERVISOR_UNAVAILABLE")?;
        let route = supervisor.audio_route_observation();
        if route.null_output_test || route.eq_pipe_configured
            || route.operation != crate::audio_route::RouteOperationState::Stable
            || route.applied.as_ref() != Some(&expected_route)
        {
            return Err("ALSA_DIRECT_ROUTE_NOT_APPLIED".into());
        }
        (supervisor.observed_process_pid().ok_or("ALSA_DIRECT_SUPERVISOR_UNAVAILABLE")?, route.generation,
        )
    };
    if identity.endpoint() != config.alsa_device {
        return Err("ALSA_DIRECT_DEVICE_CHANGED: identidade do endpoint divergiu da configuração solicitada.".into());
    }
    alsa_observation::wait_for_owned_pcm(identity, pid, Duration::from_secs(1))
        .map_err(|reason| alsa_transition_error("mpd_pcm_acquisition", reason))?;
    let supervisor = supervisor.lock().map_err(|_| "ALSA_DIRECT_SUPERVISOR_UNAVAILABLE")?;
    let route = supervisor.audio_route_observation();
    if supervisor.observed_process_pid() != Some(pid)
        || route.generation != generation
        || route.operation != crate::audio_route::RouteOperationState::Stable
        || route.applied.as_ref() != Some(&expected_route)
        || route.null_output_test || route.eq_pipe_configured
    {
        return Err("ALSA_DIRECT_DEVICE_CHANGED: a instância ou a rota mudou durante a confirmação.".into(),
        );
    }
    Ok(())
}

struct ProvisionalDirectChoice {
    gate: Arc<direct_playback::Gate>,
    previous: AppConfig,
    finalized: bool,
}

impl ProvisionalDirectChoice {
    fn stage(gate: Arc<direct_playback::Gate>, previous: &AppConfig, next: &AppConfig) -> Self {
        gate.commit_choice(next);
        Self { gate, previous: previous.clone(), finalized: false ,
        }
    }
    fn finalize(&mut self) { self.finalized = true; }
}

impl Drop for ProvisionalDirectChoice {
    fn drop(&mut self) {
        if !self.finalized { self.gate.commit_choice(&self.previous); }
    }
}

#[cfg(test)]
mod direct_route_release_tests {
    use super::*;

    fn shared_config() -> AppConfig {
        AppConfig { first_run: false, audio_output_type: "pipewire".into(), alsa_device: "hw:2,0".into(), ..AppConfig::default() }
    }

    fn direct_config() -> AppConfig {
        AppConfig { audio_output_type: "alsa".into(), alsa_device: "hw:2,0".into(), ..shared_config() }
    }

    #[test]
    fn legacy_shared_to_direct_skips_the_pre_release_pcm_probe_but_keeps_endpoint_validation() {
        let current = shared_config();
        let proposed = direct_config();
        let mut called = false;
        validate_config_change_preflight(&current, &current, &proposed, |_| {
            called = true;
            Err(alsa_preflight::PreflightError::Busy)
        }).unwrap();
        assert!(!called, "opening a second PCM before releasing Shared would only report the current route");

        let invalid = AppConfig { alsa_device: "plughw:2,0".into(), ..proposed.clone() };
        assert_eq!(validate_config_change_preflight(&current, &current, &invalid, |_| panic!("invalid endpoint must fail before probing")), Err("ALSA_DIRECT_ENDPOINT_INVALID".into()));

        let mut stale = current.clone();
        stale.alsa_device = "hw:3,0".into();
        assert!(validate_config_change_preflight(&stale, &current, &proposed, |_| panic!("stale config must fail before probing")).is_err());

        let first_run = AppConfig { first_run: true, ..current.clone() };
        let mut called = false;
        validate_config_change_preflight(&first_run, &first_run, &direct_config(), |_| {
            called = true;
            Err(alsa_preflight::PreflightError::Busy)
        }).unwrap_err();
        assert!(called, "first-run has no existing Sonante Shared route to release");
    }

    #[test]
    fn direct_start_is_ordered_after_owned_route_stop_and_observed_release() {
        let steps = std::cell::RefCell::new(Vec::new());
        let result = start_direct_after_shared_release(
            || { steps.borrow_mut().push("stop-owned"); Ok(()) },
            || { steps.borrow_mut().push("wait-released"); Ok(()) },
            || { steps.borrow_mut().push("start-direct"); Ok(17) },
        ).unwrap();
        assert_eq!(result, 17);
        assert_eq!(*steps.borrow(), ["stop-owned", "wait-released", "start-direct"]);

        let steps = std::cell::RefCell::new(Vec::new());
        let result = start_direct_after_shared_release::<()>(
            || { steps.borrow_mut().push("stop-owned"); Ok(()) },
            || { steps.borrow_mut().push("wait-released"); Err("another client still owns the PCM".into()) },
            || { steps.borrow_mut().push("start-direct"); Ok(()) },
        );
        assert_eq!(result, Err("another client still owns the PCM".into()));
        assert_eq!(*steps.borrow(), ["stop-owned", "wait-released"], "a busy device must not start Direct or fall back");
    }

    #[test]
    fn failed_owned_stop_never_waits_or_starts_a_second_supervisor() {
        let steps = std::cell::RefCell::new(Vec::new());
        let result = start_direct_after_shared_release::<()>(
            || { steps.borrow_mut().push("stop-owned"); Err("owned MPD stop failed".into()) },
            || { steps.borrow_mut().push("wait-released"); Ok(()) },
            || { steps.borrow_mut().push("start-direct"); Ok(()) },
        );
        assert_eq!(result, Err("owned MPD stop failed".into()));
        assert_eq!(*steps.borrow(), ["stop-owned"]);
    }

    #[test]
    fn direct_playback_is_confirmed_only_after_mpd_and_pcm_ownership_both_succeed() {
        let steps = std::cell::RefCell::new(Vec::new());
        assert!(confirm_playing_direct_route_before_commit(true,
            || { steps.borrow_mut().push("mpd-playing"); Ok(()) },
            || { steps.borrow_mut().push("owned-pcm"); Ok(()) },
        ).unwrap());
        assert_eq!(*steps.borrow(), ["mpd-playing", "owned-pcm"]);

        let steps = std::cell::RefCell::new(Vec::new());
        assert_eq!(confirm_playing_direct_route_before_commit(false,
            || { steps.borrow_mut().push("unexpected-resume"); Ok(()) },
            || { steps.borrow_mut().push("unexpected-pcm-check"); Ok(()) },
        ), Ok(false));
        assert!(steps.borrow().is_empty(), "paused and stopped route saves must not auto-resume to prove acquisition");

        let steps = std::cell::RefCell::new(Vec::new());
        assert_eq!(confirm_playing_direct_route_before_commit(true,
            || { steps.borrow_mut().push("mpd-playing"); Ok(()) },
            || { steps.borrow_mut().push("owned-pcm"); Err("not owned".into()) },
        ), Err("not owned".into()));
        assert_eq!(*steps.borrow(), ["mpd-playing", "owned-pcm"]);
    }
}

fn should_rescan_library_on_startup(
    config_valid: bool,
    config: &AppConfig,
    database_exists: bool,
) -> bool {
    should_start_mpd_on_startup(config_valid, config)
        && config.sources.unwrap_or_default().local
        && !config.local_folders.is_empty()
        && !database_exists
}

fn local_folders_changed(current: &AppConfig, next: &AppConfig) -> bool {
    current.local_folders != next.local_folders
}

fn is_local_folders_only_change(current: &AppConfig, next: &AppConfig) -> bool {
    if !local_folders_changed(current, next) {
        return false;
    }
    let mut expected = current.clone();
    expected.local_folders = next.local_folders.clone();
    expected.direct_volume_choice = next.direct_volume_choice.clone(); // Explicit route policy metadata does not change folders/output.
    expected == *next
}

fn validate_local_folder_admission(
    current: &AppConfig,
    proposed: &AppConfig,
) -> Result<(), String> {
    if !current.first_run && !local_folders_changed(current, proposed) {
        return Ok(()); // Existing overlaps cannot block unrelated preferences.
    }
    let previous = if current.first_run {
        Vec::new()
    } else {
        current.local_folders.iter().map(PathBuf::from).collect()
    };
    let next = proposed
        .local_folders
        .iter()
        .map(PathBuf::from)
        .collect::<Vec<_>>();
    local_media::mirror::validate_new_source_overlaps(&previous, &next)
}

fn validate_config_save_scope(current: &AppConfig, next: &AppConfig) -> Result<(), String> {
    // Initial setup still applies its complete configuration in one operation.
    // Normal Saves must not route unpublished folders through an output switch.
    if !current.first_run
        && local_folders_changed(current, next)
        && !is_local_folders_only_change(current, next)
    {
        return Err("LOCAL_FOLDERS_MIXED_CONFIG_CHANGE".into());
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LibraryRefresh {
    Update,
    Rescan,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct LocalTagMpdRefresh {
    requested: bool,
    success: bool,
    job_id: Option<u64>,
    error_code: Option<TargetedLibraryUpdateErrorCode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct LocalTrackTagUpdateResult {
    committed: bool,
    tags: tags::LocalTrackTags,
    mpd_refresh: LocalTagMpdRefresh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum LocalAlbumTagMpdRefreshState {
    NotNeeded,
    Accepted,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct LocalAlbumTagMpdRefresh {
    state: LocalAlbumTagMpdRefreshState,
    job_id: Option<u64>,
    error_code: Option<TargetedLibraryUpdateErrorCode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct LocalAlbumTagBatchTrackResult {
    #[serde(flatten)]
    write: tags::LocalAlbumTagBatchTrackOutcome,
    mpd_refresh: LocalAlbumTagMpdRefresh,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct LocalAlbumTagBatchResult {
    album_id: String,
    applicable: bool,
    blocked_reason: Option<tags::LocalAlbumTagBatchBlockedReason>,
    tracks: Vec<LocalAlbumTagBatchTrackResult>,
    committed_count: usize,
    unchanged_count: usize,
    failed_count: usize,
    not_attempted_count: usize,
    partial_commit: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    catalog_reconciled: Option<bool>,
}

fn complete_local_tag_update<F>(
    relative_path: &str,
    write_result: Result<tags::LocalTrackTagWriteResult, tags::LocalTrackTagsError>,
    refresh: F,
) -> Result<LocalTrackTagUpdateResult, tags::LocalTrackTagsError>
where
    F: FnOnce(&str) -> Result<u64, TargetedLibraryUpdateErrorCode>,
{
    let write_result = write_result?;
    if !write_result.committed {
        return Ok(LocalTrackTagUpdateResult {
            committed: false,
            tags: write_result.tags,
            mpd_refresh: LocalTagMpdRefresh {
                requested: false,
                success: false,
                job_id: None,
                error_code: None,
            },
        });
    }

    let mpd_refresh = match refresh(relative_path) {
        Ok(job_id) => LocalTagMpdRefresh {
            requested: true,
            success: true,
            job_id: Some(job_id),
            error_code: None,
        },
        Err(error_code) => LocalTagMpdRefresh {
            requested: true,
            success: false,
            job_id: None,
            error_code: Some(error_code),
        },
    };
    Ok(LocalTrackTagUpdateResult {
        committed: true,
        tags: write_result.tags,
        mpd_refresh,
    })
}

fn complete_local_album_tag_batch<F>(
    mut write_result: tags::LocalAlbumTagBatchApplyResult,
    mut refresh: F,
) -> LocalAlbumTagBatchResult
where
    F: FnMut(&str) -> Result<u64, TargetedLibraryUpdateErrorCode>,
{
    write_result
        .tracks
        .sort_by(|left, right| left.uri.cmp(&right.uri));
    let tracks = write_result
        .tracks
        .into_iter()
        .map(|write| {
            let mpd_refresh = if write.state
                == tags::LocalAlbumTagBatchTrackOutcomeState::Committed
            {
                match refresh(&write.uri) {
                    Ok(job_id) => LocalAlbumTagMpdRefresh {
                        state: LocalAlbumTagMpdRefreshState::Accepted,
                        job_id: Some(job_id),
                        error_code: None,
                    },
                    Err(error_code) => LocalAlbumTagMpdRefresh {
                        state: LocalAlbumTagMpdRefreshState::Failed,
                        job_id: None,
                        error_code: Some(error_code),
                    },
                }
            } else {
                LocalAlbumTagMpdRefresh {
                    state: LocalAlbumTagMpdRefreshState::NotNeeded,
                    job_id: None,
                    error_code: None,
                }
            };
            LocalAlbumTagBatchTrackResult { write, mpd_refresh }
        })
        .collect();

    LocalAlbumTagBatchResult {
        album_id: write_result.album_id,
        applicable: write_result.applicable,
        blocked_reason: write_result.blocked_reason,
        tracks,
        committed_count: write_result.committed_count,
        unchanged_count: write_result.unchanged_count,
        failed_count: write_result.failed_count,
        not_attempted_count: write_result.not_attempted_count,
        partial_commit: write_result.partial_commit,
        catalog_reconciled: None,
    }
}

/// The engine's URI for a file in its virtual library, or `None` when the library does not
/// hold it. The catalog gives absolute paths; the engine's `update` only accepts URIs relative
/// to that library. A managed generation has one directory per source ID, named by its
/// manifest, with one link per file; a legacy library has one link per folder. Only the library
/// is read: a folder on an absent network drive is not touched. A library that cannot be read
/// is a failed refresh, never "nothing to refresh".
fn engine_library_uri(library_dir: &Path, track: &Path) -> Result<Option<String>, TargetedLibraryUpdateErrorCode> {
    let unreadable = |_| TargetedLibraryUpdateErrorCode::RefreshTaskFailed;
    match std::fs::symlink_metadata(library_dir.join(local_media::mirror::MANIFEST_NAME)) {
        Ok(_) => {
            let manifest = local_media::mirror::read_manifest(library_dir)
                .map_err(|_| TargetedLibraryUpdateErrorCode::RefreshTaskFailed)?;
            let Some((id, relative)) = manifest.sources.iter()
                .filter_map(|(id, root)| Some((id, root, track.strip_prefix(root).ok()?)))
                .max_by_key(|(_, root, _)| root.components().count())
                .map(|(id, _, relative)| (id, relative)) else { return Ok(None) };
            let published = Path::new(id).join(relative);
            match std::fs::symlink_metadata(library_dir.join(&published)) {
                Ok(entry) if entry.file_type().is_symlink() => Ok(published.to_str().map(str::to_owned)),
                Ok(_) => Ok(None),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(error) => Err(unreadable(error)),
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(std::fs::read_dir(library_dir)
            .map_err(unreadable)?
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let target = std::fs::read_link(entry.path()).ok()?;
                let relative = track.strip_prefix(&target).ok()?;
                let uri = Path::new(&entry.file_name()).join(relative).to_str()?.to_owned();
                Some((target.components().count(), uri))
            })
            .max_by_key(|(depth, _)| *depth)
            .map(|(_, uri)| uri)),
        Err(error) => Err(unreadable(error)),
    }
}

/// A file in a folder the engine does not hold has nothing to refresh there.
fn complete_catalog_tag_batch<F>(
    write_result: tags::LocalAlbumTagBatchApplyResult,
    paths: &std::collections::HashMap<String, String>,
    library_dir: &Path,
    mut update: F,
) -> LocalAlbumTagBatchResult
where
    F: FnMut(&str) -> Result<u64, TargetedLibraryUpdateErrorCode>,
{
    let mut outside = std::collections::HashSet::new();
    let mut result = complete_local_album_tag_batch(write_result, |uri| {
        let path = paths.get(uri).ok_or(TargetedLibraryUpdateErrorCode::InvalidUri)?;
        match engine_library_uri(library_dir, Path::new(path))? {
            Some(engine_uri) => update(&engine_uri),
            None => {
                outside.insert(uri.to_owned());
                Err(TargetedLibraryUpdateErrorCode::InvalidUri)
            }
        }
    });
    for track in &mut result.tracks {
        if outside.contains(&track.write.uri) {
            track.mpd_refresh = LocalAlbumTagMpdRefresh {
                state: LocalAlbumTagMpdRefreshState::NotNeeded,
                job_id: None,
                error_code: None,
            };
        }
    }
    result
}

fn library_refresh(
    changed: bool,
    database_exists: bool,
    has_folders: bool,
) -> Option<LibraryRefresh> {
    if !changed {
        None
    } else if database_exists {
        Some(LibraryRefresh::Update)
    } else if has_folders {
        Some(LibraryRefresh::Rescan)
    } else {
        None
    }
}

fn library_refresh_after_sync(
    sync_changed: bool,
    start_changed: bool,
    finishing_first_run: bool,
    database_exists: bool,
    has_folders: bool,
) -> Option<LibraryRefresh> {
    library_refresh(
        sync_changed || start_changed || (finishing_first_run && !database_exists && has_folders),
        database_exists,
        has_folders,
    )
}

fn database_exists() -> Result<bool, String> {
    MpdSupervisor::database_path()
        .try_exists()
        .map_err(|e| format!("Falha ao verificar database MPD: {e}"))
}

fn resolve_local_library_path_in(
    library_dir: &Path,
    relative_path: &str,
    local_folders: &[String],
) -> Result<PathBuf, String> {
    let resolved = local_media::resolve_local_path(library_dir, relative_path, local_folders)
        .map_err(|error| error.to_string())?;
    let metadata = std::fs::metadata(&resolved.physical_path)
        .map_err(|error| format!("Falha ao examinar caminho local: {error}"))?;
    if !metadata.is_dir() && !metadata.is_file() {
        return Err("O caminho local não é um arquivo ou diretório regular".to_string());
    }
    Ok(resolved.physical_path)
}

fn request_library_refresh(socket_path: &str, refresh: LibraryRefresh) -> Result<(), String> {
    match refresh {
        LibraryRefresh::Update => AudioEngine::update_library(socket_path),
        LibraryRefresh::Rescan => AudioEngine::rescan_library_at(socket_path),
    }
}

#[cfg(test)]
fn request_rescan_and_wait(socket_path: &str) -> Result<(), String> {
    request_rescan_and_wait_traced(socket_path, None)
}

#[cfg(test)]
fn request_rescan_and_wait_traced(
    socket_path: &str,
    diagnostics: Option<&SettingsSaveDiagnostics>,
) -> Result<(), String> {
    let started = Instant::now();
    let job = AudioEngine::request_mpd_rescan_job(socket_path);
    if let Some(diagnostics) = diagnostics {
        diagnostics.stage("refresh_request", started, if job.is_ok() { "ok" } else { "error" },
        );
    }
    let job_id = job?;
    let started = Instant::now();
    let completion = AudioEngine::wait_for_mpd_update_job(
        socket_path,
        job_id,
        MANUAL_RESCAN_TIMEOUT,
        MANUAL_RESCAN_POLL_INTERVAL,
    );
    if let Some(diagnostics) = diagnostics {
        diagnostics.stage("refresh_wait", started, refresh_completion_code(&completion),
        );
    }
    match completion {
        MpdRefreshCompletion::Completed => {}
        MpdRefreshCompletion::Timeout => {
            return Err("Tempo esgotado aguardando o rescan do MPD.".to_string())
        }
        MpdRefreshCompletion::TransportError(error) => {
            return Err(format!("Falha de transporte durante o rescan do MPD: {error}"))
        }
        MpdRefreshCompletion::ProtocolError(error) => {
            return Err(format!("Resposta inválida durante o rescan do MPD: {error}"))
        }
        MpdRefreshCompletion::Unavailable(error) => {
            return Err(format!("MPD indisponível durante o rescan: {error}"))
        }
    }
    Ok(())
}

fn refresh_completion_code(completion: &MpdRefreshCompletion) -> &'static str {
    match completion {
        MpdRefreshCompletion::Completed => "ok",
        MpdRefreshCompletion::Timeout => "timeout",
        MpdRefreshCompletion::TransportError(_) => "transport_error",
        MpdRefreshCompletion::ProtocolError(_) => "protocol_error",
        MpdRefreshCompletion::Unavailable(_) => "unavailable",
    }
}

fn describe_refresh_failure(completion: MpdRefreshCompletion) -> String {
    match completion {
        MpdRefreshCompletion::Completed => "refresh concluído".to_string(),
        MpdRefreshCompletion::Timeout => "tempo esgotado".to_string(),
        MpdRefreshCompletion::TransportError(error) => {
            format!("falha de transporte: {error}")
        }
        MpdRefreshCompletion::ProtocolError(error) => {
            format!("resposta inválida: {error}")
        }
        MpdRefreshCompletion::Unavailable(error) => format!("MPD indisponível: {error}"),
    }
}

#[cfg(test)]
fn request_rescan_wait_and_audit(socket_path: &str) -> Result<(), String> {
    request_rescan_wait_and_audit_traced(socket_path, None)
}

#[cfg(test)]
fn request_rescan_wait_and_audit_traced(
    socket_path: &str,
    diagnostics: Option<&SettingsSaveDiagnostics>,
) -> Result<(), String> {
    request_rescan_and_wait_traced(socket_path, diagnostics)?;
    let started = Instant::now();
    let audit_result = AudioEngine::audit_mpd_local_catalog_at(socket_path);
    if let Some(diagnostics) = diagnostics {
        let outcome = match &audit_result {
            Ok(audit) if audit.is_clean() => "ok",
            Ok(_) => "invalid_catalog",
            Err(_) => "error",
        };
        diagnostics.stage("audit", started, outcome);
        if outcome == "ok" {
            diagnostics.mpd_last_confirmed.set("available_at_audit");
        }
    }
    let audit = audit_result?;
    if !audit.is_clean() {
        return Err(format!(
            "A auditoria do catálogo encontrou {} URI(s) local(is) inválida(s).",
            audit.invalid_count
        ));
    }
    Ok(())
}

#[cfg(test)]
fn request_startup_refresh_and_audit(
    socket_path: &str,
    refresh_plan: &local_media::mirror::ManagedRefreshPlan,
) -> Result<(), String> {
    request_startup_refresh_and_audit_traced(socket_path, refresh_plan, None)
}

#[cfg(test)]
fn request_startup_refresh_and_audit_traced(
    socket_path: &str,
    refresh_plan: &local_media::mirror::ManagedRefreshPlan,
    diagnostics: Option<&SettingsSaveDiagnostics>,
) -> Result<(), String> {
    request_refresh_and_audit_traced(socket_path, refresh_plan, diagnostics, None)
}

fn wait_saved_folders_job(
    socket_path: &str,
    job_id: u64,
    operation: Option<&config_save_operation::Operation>,
) -> Result<MpdRefreshCompletion, String> {
    if let Some(operation) = operation {
        operation.phase(config_save_operation::Phase::Indexing);
        let _preview_job = operation.preview_job(job_id);
        AudioEngine::wait_for_managed_mpd_update(
            socket_path,
            Some(job_id),
            MANUAL_RESCAN_POLL_INTERVAL,
            || operation.shutdown_requested(),
        )
        .map_err(|_| config_save_operation::INTERRUPTED.to_string())
    } else {
        Ok(AudioEngine::wait_for_mpd_update_job(
            socket_path,
            job_id,
            MANUAL_RESCAN_TIMEOUT,
            MANUAL_RESCAN_POLL_INTERVAL,
        ))
    }
}

#[cfg(test)]
fn request_refresh_and_audit_traced(
    socket_path: &str,
    refresh_plan: &local_media::mirror::ManagedRefreshPlan,
    diagnostics: Option<&SettingsSaveDiagnostics>,
    operation: Option<&config_save_operation::Operation>,
) -> Result<(), String> {
    request_refresh_and_inspect(socket_path, refresh_plan, diagnostics, operation, || {
        let audit = AudioEngine::audit_mpd_local_catalog_at(socket_path)?;
        if !audit.is_clean() { return Err(format!("A auditoria do catálogo encontrou {} URI(s) local(is) inválida(s).", audit.invalid_count)); }
        Ok(())
    })
}

fn request_refresh_and_inspect(
    socket_path: &str,
    refresh_plan: &local_media::mirror::ManagedRefreshPlan,
    diagnostics: Option<&SettingsSaveDiagnostics>,
    operation: Option<&config_save_operation::Operation>,
    inspect: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let mut refresh_duration = Duration::ZERO;
    let mut wait_duration = Duration::ZERO;
    let mut audit_duration = Duration::ZERO;
    let (strategy, directory_count) = match refresh_plan {
        local_media::mirror::ManagedRefreshPlan::MetadataOnly => ("metadata", 0),
        local_media::mirror::ManagedRefreshPlan::Full => ("full", 0),
        local_media::mirror::ManagedRefreshPlan::Targeted { directories, .. } => {
            ("targeted", directories.len())
        }
    };
    let result = (|| {
        if let Some(operation) = operation {
            if operation.shutdown_requested() {
                return Err(config_save_operation::INTERRUPTED.to_string());
            }
        }
        match refresh_plan {
            local_media::mirror::ManagedRefreshPlan::MetadataOnly => return Ok(()),
            local_media::mirror::ManagedRefreshPlan::Full => {
                let started = Instant::now();
                let job_id = AudioEngine::request_mpd_rescan_job(socket_path);
                refresh_duration += started.elapsed();
                if let Some(diagnostics) = diagnostics {
                    diagnostics.stage("refresh_request", started, if job_id.is_ok() { "ok" } else { "error" },
                    );
                }
                let job_id = job_id?;
                let started = Instant::now();
                let completion = wait_saved_folders_job(socket_path, job_id, operation)?;
                wait_duration += started.elapsed();
                if let Some(diagnostics) = diagnostics {
                    diagnostics.stage("refresh_wait", started, refresh_completion_code(&completion),
                    );
                }
                if completion != MpdRefreshCompletion::Completed {
                    return Err(format!(
                        "Falha durante o rescan completo da biblioteca: {}",
                        describe_refresh_failure(completion)
                    ));
                }
            }
            local_media::mirror::ManagedRefreshPlan::Targeted { directories, .. } => {
                for directory in directories {
                    if let Some(operation) = operation {
                        if operation.shutdown_requested() {
                            return Err(config_save_operation::INTERRUPTED.to_string());
                        }
                    }
                    let started = Instant::now();
                    let job_id = AudioEngine::update_library_path(socket_path, directory);
                    refresh_duration += started.elapsed();
                    if let Some(diagnostics) = diagnostics {
                        diagnostics.stage("refresh_request", started, if job_id.is_ok() { "ok" } else { "error" },
                        );
                    }
                    let job_id = job_id.map_err(|error| {
                        format!("Falha ao solicitar update MPD direcionado: {error:?}")
                    })?;
                    let started = Instant::now();
                    let completion = wait_saved_folders_job(socket_path, job_id, operation)?;
                    wait_duration += started.elapsed();
                    if let Some(diagnostics) = diagnostics {
                        diagnostics.stage("refresh_wait", started, refresh_completion_code(&completion),
                        );
                    }
                    if completion != MpdRefreshCompletion::Completed {
                        return Err(format!(
                            "Falha durante update MPD direcionado: {}",
                            describe_refresh_failure(completion)
                        ));
                    }
                }
            }
        }

        if let Some(operation) = operation {
            if operation.shutdown_requested() {
                return Err(config_save_operation::INTERRUPTED.to_string());
            }
            operation.phase(config_save_operation::Phase::Validating);
        }
        let started = Instant::now();
        let audit = inspect();
        audit_duration += started.elapsed();
        if let Some(diagnostics) = diagnostics {
            diagnostics.stage("audit", started, if audit.is_ok() { "ok" } else { "error" });
            if audit.is_ok() { diagnostics.mpd_last_confirmed.set("available_at_audit"); }
        }
        audit?;
        Ok(())
    })();
    eprintln!(
        "[Mirror] managed_refresh={} directories={} refresh_ms={} wait_ms={} audit_ms={} outcome={}",
        strategy,
        directory_count,
        refresh_duration.as_millis(),
        wait_duration.as_millis(),
        audit_duration.as_millis(),
        if result.is_ok() { "ok" } else { "error" }
    );
    result
}

#[cfg(test)]
fn refresh_saved_folders(
    socket_path: &str,
    plan: &local_media::mirror::ManagedRefreshPlan,
    previous_kind: local_media::mirror::ManagedMirrorPreviousKind,
    diagnostics: Option<&SettingsSaveDiagnostics>,
) -> Result<(), String> {
    match (previous_kind, plan) {
        (_, local_media::mirror::ManagedRefreshPlan::MetadataOnly) => Ok(()),
        (local_media::mirror::ManagedMirrorPreviousKind::Legacy, _) => {
            request_rescan_wait_and_audit_traced(socket_path, diagnostics)
        }
        (_, local_media::mirror::ManagedRefreshPlan::Targeted { .. }) => {
            request_startup_refresh_and_audit_traced(socket_path, plan, diagnostics)
        }
        (_, local_media::mirror::ManagedRefreshPlan::Full) => {
            request_rescan_wait_and_audit_traced(socket_path, diagnostics)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum RestorePreviousOutcome {
    Restored,
    PlaybackIncomplete(String),
    SkippedForShutdown,
    CancelledDuringRecovery,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ManagedMirrorRefreshMode {
    Manual,
    Check,
    Startup,
}

fn finish_unchanged_managed_generation(
    mode: ManagedMirrorRefreshMode,
    socket_path: &str,
) -> Result<bool, String> {
    match mode {
        ManagedMirrorRefreshMode::Manual => {
            library_refresh::finish(
                library_refresh::refresh(socket_path, &local_media::mirror::ManagedRefreshPlan::Full, true, || false,
                ),
                |result| result,
            )?;
            Ok(true)
        }
        ManagedMirrorRefreshMode::Check
        | ManagedMirrorRefreshMode::Startup
        => Ok(false),
    }
}

#[cfg(test)]
fn refresh_published_managed_generation(
    mode: ManagedMirrorRefreshMode,
    socket_path: &str,
    refresh_plan: &local_media::mirror::ManagedRefreshPlan,
) -> Result<(), String> {
    match mode {
        ManagedMirrorRefreshMode::Manual => request_rescan_wait_and_audit(socket_path),
        ManagedMirrorRefreshMode::Check
        | ManagedMirrorRefreshMode::Startup
        => {
            request_startup_refresh_and_audit(socket_path, refresh_plan)
        }
    }
}

fn complete_published_mirror_refresh<
    Refresh,
    Capture,
    RecoverySnapshot,
    Stop,
    Rollback,
    Restore,
    CleanupRejected,
    Commit,
    CleanupPrevious,
>(
    mut refresh_and_audit: Refresh,
    mut capture_current_playback: Capture,
    mut stop_controlled_mpd: Stop,
    mut rollback_mirror: Rollback,
    mut restore_previous: Restore,
    mut cleanup_rejected: CleanupRejected,
    mut commit: Commit,
    mut cleanup_previous: CleanupPrevious,
) -> Result<(), String>
where
    Refresh: FnMut() -> Result<(), String>,
    Capture: FnMut() -> Result<RecoverySnapshot, String>,
    Stop: FnMut() -> Result<(), String>,
    Rollback: FnMut() -> Result<(), String>,
    Restore: FnMut(Result<RecoverySnapshot, String>) -> Result<RestorePreviousOutcome, String>,
    CleanupRejected: FnMut() -> Result<(), String>,
    Commit: FnMut() -> Result<(), ConfigSaveError>,
    CleanupPrevious: FnMut() -> Result<(), String>,
{
    let primary_error = match refresh_and_audit() {
        Ok(()) => match commit() {
            Ok(()) => {
                return cleanup_previous().map_err(|error| {
                    format!(
                        "A transação foi confirmada, mas a geração anterior não pôde ser limpa: {error}"
                    )
                })
            }
            Err(error @ ConfigSaveError::AfterRenameUnconfirmed(_)) => {
                return Err(uncertain_config_save_message(&error));
            }
            Err(error @ ConfigSaveError::BeforeRename(_)) => {
                format!(
                    "O catálogo foi atualizado, mas a transação não pôde ser confirmada: {error}"
                )
            }
        },
        Err(error) => error,
    };

    let recovery_snapshot = capture_current_playback();
    if let Err(stop_error) = stop_controlled_mpd() {
        return Err(format!(
            "{primary_error}; recuperação incompleta: não foi possível confirmar o encerramento do MPD controlado ({stop_error}); o mirror não foi revertido."
        ));
    }
    if let Err(rollback_error) = rollback_mirror() {
        return Err(format!(
            "{primary_error}; recuperação falhou: o MPD foi encerrado e está indisponível; o mirror não pôde ser revertido ({rollback_error})."
        ));
    }
    let restore_outcome = match restore_previous(recovery_snapshot) {
        Ok(outcome) => outcome,
        Err(restore_error) => {
            return Err(format!(
                "{primary_error}; o mirror anterior foi revertido, mas a recuperação do MPD, catálogo ou reprodução falhou ({restore_error})."
            ))
        }
    };
    if matches!(restore_outcome, RestorePreviousOutcome::CancelledDuringRecovery) {
        return Err(format!("{primary_error}; {}: recuperação cancelada no encerramento; gerações preservadas e catálogo/reprodução não confirmados.", library_refresh::CANCELLED));
    }
    if let Err(cleanup_error) = cleanup_rejected() {
        return match &restore_outcome {
            RestorePreviousOutcome::PlaybackIncomplete(error) => Err(format!(
                "{primary_error}; mirror revertido, MPD reiniciado e catálogo anterior atualizado (auditado se managed); reprodução não restaurada ({error}); a geração rejeitada não pôde ser limpa ({cleanup_error})."
            )),
            RestorePreviousOutcome::Restored => Err(format!(
                "{primary_error}; mirror revertido, MPD reiniciado e catálogo anterior atualizado (auditado se managed), reprodução restaurada; a geração rejeitada não pôde ser limpa ({cleanup_error})."
            )),
            RestorePreviousOutcome::CancelledDuringRecovery => unreachable!("handled before cleanup"),
            RestorePreviousOutcome::SkippedForShutdown => Err(format!(
                "{primary_error}; mirror revertido, mas o MPD, catálogo e reprodução não foram recuperados devido ao encerramento da aplicação; a geração rejeitada não pôde ser limpa ({cleanup_error})."
            )),
        };
    }
    match restore_outcome {
        RestorePreviousOutcome::Restored => Err(format!(
            "{primary_error}; mirror revertido, MPD reiniciado e catálogo anterior atualizado (auditado se managed), reprodução restaurada."
        )),
        RestorePreviousOutcome::PlaybackIncomplete(error) => Err(format!(
            "{primary_error}; mirror revertido, MPD reiniciado e catálogo anterior atualizado (auditado se managed), mas a reprodução não foi restaurada ({error})."
        )),
        RestorePreviousOutcome::CancelledDuringRecovery => unreachable!("handled before cleanup"),
        RestorePreviousOutcome::SkippedForShutdown => Err(format!(
            "{primary_error}; mirror revertido e geração rejeitada limpa, mas MPD, catálogo e reprodução não foram recuperados porque a aplicação está sendo encerrada."
        )),
    }
}

fn route_save_resume_requested(current:&AppConfig,next:&AppConfig)->bool {
    !current.first_run && !next.first_run
        && (current.alsa_device!=next.alsa_device || is_shared_output(current)!=is_shared_output(next))
}

fn stop_supervisor(supervisor: &Mutex<MpdSupervisor>) -> Result<(), String> {
    supervisor
        .lock()
        .map_err(|error| format!("Falha ao acessar o supervisor MPD: {error}"))?
        .stop()
}

fn report_failed_previous_catalog_refresh(
    error: String,
    stop_result: Result<(), String>,
) -> String {
    match stop_result {
        Ok(()) => format!(
            "MPD reiniciado, mas o catálogo anterior não pôde ser atualizado e validado ({error}); o MPD de recuperação foi encerrado e está indisponível; reprodução não restaurada."
        ),
        Err(stop_error) => format!(
            "MPD reiniciado, mas o catálogo anterior não pôde ser atualizado e validado ({error}); falha ao confirmar o encerramento do MPD de recuperação ({stop_error}); disponibilidade do motor indeterminada e reprodução não restaurada."
        ),
    }
}

/// Holds the Analyzer admission closed across stop, rollback and reconciliation.
struct RescanAnalyzerSuspension<'a> {
    app: &'a AppHandle,
    suspended: bool,
    capture: Option<analyzer::AnalyzerOwner>,
    confirmed: bool,
}

impl<'a> RescanAnalyzerSuspension<'a> {
    fn new(app: &'a AppHandle) -> Self {
        Self { app, suspended: false, capture: None, confirmed: false }
    }

    fn suspend(&mut self) -> Result<(), String> {
        let state = self.app.state::<AnalyzerState>();
        let mut analyzer = state.0.lock().map_err(|_| "Analyzer indisponível na recuperação.")?;
        let (capture, result) = analyzer.suspend_for_recovery(self.app);
        self.suspended = true;
        self.capture = capture;
        if let Err(error) = result {
            // The workers have already been joined. Preserve the existing MPD
            // recovery path, which stops the owned child even if disable failed.
            eprintln!("[Analyzer] Recovery suspension: {}", diagnostics::error_summary(&error));
        }
        Ok(())
    }
}

impl Drop for RescanAnalyzerSuspension<'_> {
    fn drop(&mut self) {
        if !self.suspended { return; }
        let transactions = self.app.state::<ConfigTransactionState>();
        let restart = self.confirmed.then(|| transactions.try_begin_restart()).flatten();
        let state = self.app.state::<AnalyzerState>();
        let Ok(mut analyzer) = state.0.lock() else { return; };
        analyzer.finish_recovery();
        if let (Some(_restart), Some(capture)) = (restart, self.capture.as_ref()) {
            if let Err(error) = analyzer.resume_after_output_switch(capture, self.app, || transactions.shutdown_requested()) {
                eprintln!("[Analyzer] Recovery resume: {}", diagnostics::error_summary(&error));
            }
        };
    }
}

fn restore_previous_after_manual_rescan(
    transaction_state: &ConfigTransactionState,
    supervisor: &Mutex<MpdSupervisor>,
    config: &AppConfig,
    socket_path: &str,
    playback_gate: &direct_playback::Gate,
    snapshot: Result<MpdPlaybackSnapshot, String>,
    previous_kind: local_media::mirror::ManagedMirrorPreviousKind,
    diagnostics: Option<&SettingsSaveDiagnostics>,
) -> Result<RestorePreviousOutcome, String> {
    let Some(_restart_permit) = transaction_state.try_begin_restart() else {
        if let Some(diagnostics) = diagnostics {
            diagnostics.stage("restart", Instant::now(), "skipped_shutdown");
        }
        return Ok(RestorePreviousOutcome::SkippedForShutdown);
    };
    let started = Instant::now();
    let restart = supervisor
        .lock()
        .map_err(|error| {
            format!(
                "Falha de recuperação: MPD indisponível; não foi possível acessar o supervisor para reinício ({error})"
            )
        })?
        .start(config)
        .map_err(|error| {
            format!(
                "Falha de recuperação: MPD anterior não pôde ser reiniciado e validado; motor indisponível ({error})"
            )
        });
    if let Some(diagnostics) = diagnostics {
        diagnostics.stage("restart", started, if restart.is_ok() { "ok" } else { "error" },
        );
        diagnostics.mpd_last_confirmed.set(if restart.is_ok() {
            "available_at_restart"
        } else {
            "unknown_after_restart_error"
        });
    }
    restart?;

    let started = Instant::now();
    let refresh = library_refresh::refresh(
        socket_path, &local_media::mirror::ManagedRefreshPlan::Full,
        previous_kind == local_media::mirror::ManagedMirrorPreviousKind::Managed,
        || transaction_state.shutdown_requested(),
    );
    if matches!(refresh, Ok(library_refresh::Outcome::Cancelled)) {
        return Ok(RestorePreviousOutcome::CancelledDuringRecovery);
    }
    if let Some(diagnostics) = diagnostics {
        diagnostics.stage("recovery_rescan", started, if refresh.is_ok() { "ok" } else { "error" },
        );
        if refresh.is_ok() {
            diagnostics.mpd_last_confirmed.set("available_at_recovery_rescan");
        }
    }
    if let Err(error) = refresh {
        let started = Instant::now();
        let stop_result = stop_supervisor(supervisor);
        if let Some(diagnostics) = diagnostics {
            diagnostics.stage("recovery_stop", started, if stop_result.is_ok() { "ok" } else { "error" },
            );
            diagnostics.mpd_last_confirmed.set(if stop_result.is_ok() {
                "stopped"
            } else {
                "unknown_after_stop_error"
            });
        }
        return Err(report_failed_previous_catalog_refresh(
            error,
            stop_result));
    }
    if transaction_state.shutdown_requested() {
        return Ok(RestorePreviousOutcome::CancelledDuringRecovery);
    }
    match snapshot {
        Ok(snapshot) => {
            let started = Instant::now();
            let restored = AudioEngine::restore_mpd_playback_snapshot_with_gate(
                socket_path,
                &snapshot,
                Some(playback_gate),
            );
            if let Some(diagnostics) = diagnostics {
                diagnostics.stage("playback_restore", started, if restored.is_ok() { "ok" } else { "error" },
                );
                diagnostics.mpd_last_confirmed.set(if restored.is_ok() {
                    "available_at_playback_restore"
                } else {
                    "unknown_after_playback_error"
                });
            }
            restored.map_err(|error| {
                format!("MPD reiniciado e catálogo anterior atualizado (auditado se managed), mas a reprodução não pôde ser restaurada; disponibilidade atual do MPD não confirmada ({error})")
            })?;
            Ok(RestorePreviousOutcome::Restored)
        }
        Err(error) => {
            if let Some(diagnostics) = diagnostics {
                diagnostics.stage("playback_restore", Instant::now(), "skipped_capture_error");
            }
            Ok(RestorePreviousOutcome::PlaybackIncomplete(format!(
                "não foi possível capturar o estado atual antes do stop: {error}"
            )))
        }
    }
}

// This policy never turns a manual check into permission to reread every
// unchanged track. The existing filesystem planner still proves path scope.
fn explicit_incremental_check_plan(
    mut plan: local_media::mirror::ManagedRefreshPlan,
    sources: &std::collections::BTreeMap<String, PathBuf>,
) -> Result<local_media::mirror::ManagedRefreshPlan, String> {
    match &mut plan {
        local_media::mirror::ManagedRefreshPlan::Targeted { directories, .. } if directories.is_empty() => {
            // Same virtual paths may have changed tags/mtime while closed.
            directories.extend(sources.keys().cloned());
        }
        local_media::mirror::ManagedRefreshPlan::Full => {
            return Err("LOCAL_INCREMENTAL_CHECK_UNCONFIRMED".into())}
        _ => {}
    }
    Ok(plan)
}

fn scoped_incremental_check_plan(
    plan: local_media::mirror::ManagedRefreshPlan,
    sources: &std::collections::BTreeMap<String, PathBuf>,
    source_id: Option<&str>,
) -> Result<local_media::mirror::ManagedRefreshPlan, String> {
    let Some(id) = source_id else { return explicit_incremental_check_plan(plan, sources); };
    let root = sources.get(id).ok_or("LOCAL_INCREMENTAL_CHECK_SCOPE_CHANGED")?;
    let selected = [(id.to_owned(), root.clone())].into();
    let plan = explicit_incremental_check_plan(plan, &selected)?;
    if let local_media::mirror::ManagedRefreshPlan::Targeted { directories, .. } = &plan {
        if directories.iter().any(|path| {
            Path::new(path).components().next()
            .and_then(|part| part.as_os_str().to_str()) != Some(id)}) {
            return Err("LOCAL_INCREMENTAL_CHECK_SCOPE_CHANGED".into());
        }
    }
    Ok(plan)
}

fn run_managed_manual_rescan(app: &AppHandle) -> Result<(), String> {
    run_managed_mirror_refresh(app, ManagedMirrorRefreshMode::Manual, None, None).map(|_| ())
}

fn run_managed_mirror_refresh(
    app: &AppHandle,
    mode: ManagedMirrorRefreshMode,
    source_id: Option<&str>,
    expected_folders: Option<&[String]>,
) -> Result<bool, String> {
    let transaction_state = app.state::<ConfigTransactionState>();
    let config_read_guard = transaction_state.lock_startup_config_reads(mode)?;
    let transaction_guard = transaction_state.begin()?;
    // Revoke startup/check read ownership BEFORE releasing transaction admission.
    let mut config_read_guard = config_read_guard;
    let prepared_watch = if mode == ManagedMirrorRefreshMode::Manual {
        let roots = app.state::<ConfigState>().0
            .lock().map_err(|_| "LOCAL_WATCH_CONFIG_UNAVAILABLE")?.local_folders.iter().map(PathBuf::from).collect();
        Some(app.state::<LocalWatcherState>().prepare(roots)?)
    } else { None };
    let result = run_managed_mirror_refresh_admitted(app, mode, None, source_id, expected_folders, &mut config_read_guard, Some(&transaction_guard),
    );
    if mode != ManagedMirrorRefreshMode::Check && matches!(result, Ok(true)) {
        install_committed_local_watcher(app, prepared_watch);
    }
    result
}

fn run_managed_mirror_refresh_admitted(
    app: &AppHandle,
    mode: ManagedMirrorRefreshMode,
    dirty_plan: Option<&local_media::mirror::ManagedRefreshPlan>,
    source_id: Option<&str>,
    expected_folders: Option<&[String]>,
    config_read_guard: &mut Option<StartupConfigReadGuard<'_>>,
    transaction_guard: Option<&config_save_operation::Transaction<'_>>,
) -> Result<bool, String> {
    let transaction_state = app.state::<ConfigTransactionState>();
    managed_save_intent::check_startup(&MpdSupervisor::sonante_config_dir())?;
    let config = app
        .state::<ConfigState>()
        .0
        .lock()
        .map_err(|error| format!("Falha ao acessar pastas locais: {error}"))?
        .clone();
    if let Some(expected) = expected_folders {
        if config.local_folders != expected {
            return Err("LOCAL_INCREMENTAL_CHECK_SCOPE_CHANGED".into());
        }
    }
    if let Some(guard) = config_read_guard.as_mut() {
        guard.allow_reads(&MpdSupervisor::sonante_config_dir())?;
    }
    let socket_path = app
        .state::<AudioState>()
        .0
        .lock()
        .map_err(|error| format!("Falha ao acessar a biblioteca local: {error}"))?
        .local_album_socket_path();
    // Admit Direct commands before the catalog snapshot I/O too. During this
    // initial phase album reads keep their ordinary confirmed-database path.
    let check_session = if mode == ManagedMirrorRefreshMode::Check {
        Some(transaction_state.manual_check_playback.begin_preparing(
            transaction_guard.ok_or(manual_check_playback::BLOCKED)?, transaction_state.operations.as_ref(),
        )?)
    } else { None };
    // Capture the same pre-update catalog used by coverage, before preparation.
    // Only this real Check owner can expose it while MPD updates in the background.
    let previous_catalog = if mode == ManagedMirrorRefreshMode::Check {
        match AudioEngine::wait_for_managed_mpd_update(&socket_path, None, MANUAL_RESCAN_POLL_INTERVAL,
            || transaction_state.shutdown_requested(),
        ) {
            Ok(MpdRefreshCompletion::Completed) => {}_ => return Err("LOCAL_INDEX_PREVIOUS_UNAVAILABLE".into()),
        }
        Some(AudioEngine::read_validated_local_catalog_at(&socket_path)?)
    } else { None };
    if let (Some(session), Some(records)) = (&check_session, &previous_catalog) { session.bind_catalog(records)?; }
    let live_path = MpdSupervisor::library_dir();
    let staging_path = live_path.with_file_name("library.next");
    let roots = config
        .local_folders
        .iter()
        .map(PathBuf::from)
        .collect::<Vec<_>>();
    let generation_id = format!(
        "{}-{}-{}",
        match mode {
            ManagedMirrorRefreshMode::Manual => "manual-rescan",
            ManagedMirrorRefreshMode::Check => "manual-check",
            ManagedMirrorRefreshMode::Startup => "startup-reconcile",
        },
        std::process::id(),
        MIRROR_GENERATION_SEQUENCE.fetch_add(1, Ordering::Relaxed)
    );
    let preparation = if let Some(id) = source_id {
        if mode != ManagedMirrorRefreshMode::Check { return Err("LOCAL_INCREMENTAL_CHECK_SCOPE_CHANGED".into()); }
        local_media::mirror::prepare_managed_generation_for_source_check(&live_path, &staging_path, &roots, &generation_id, id,
        )?
    } else {
        local_media::mirror::prepare_managed_generation_for_refresh(&live_path, &staging_path, &roots,
            &generation_id, mode != ManagedMirrorRefreshMode::Startup || dirty_plan.is_some(),
        )?
    };
    let local_media::mirror::ManagedGenerationPreparation::Prepared(prepared) = preparation else {
        return match dirty_plan {
            Some(_) => Err(index_coverage::INVALID.into()),
            None => finish_unchanged_managed_generation(mode, &socket_path),
        };
    };
    if transaction_state.shutdown_requested() {
        return Err(error_with_rollback(
            "A reconciliação foi cancelada antes da publicação porque a aplicação está sendo encerrada."
                .to_string(),
            local_media::mirror::cleanup_managed_generation(&prepared.staging_path),
        ));
    }
    let structural_plan = if dirty_plan.is_some() || mode != ManagedMirrorRefreshMode::Startup {
        match local_media::mirror::plan_filesystem_refresh(&live_path, &prepared) {
            Ok(plan) => plan,
            Err(error) => {
                return Err(error_with_rollback(error, local_media::mirror::cleanup_prepared_managed_generation(&prepared),
                ))
            }
        }
    } else { prepared.refresh_plan.clone() };
    let combined_plan = dirty_plan.map_or_else(|| structural_plan.clone(), |dirty| local_changes::merge(&structural_plan, dirty),
    );
    let combined_plan = if mode != ManagedMirrorRefreshMode::Startup {
        scoped_incremental_check_plan(combined_plan, &prepared.manifest.sources, source_id)
            .map_err(|error|{
                error_with_rollback(error,
                local_media::mirror::cleanup_prepared_managed_generation(&prepared),
                )
            })?
    } else { combined_plan };
    if mode != ManagedMirrorRefreshMode::Manual
        && combined_plan != local_media::mirror::ManagedRefreshPlan::MetadataOnly
    {
        match AudioEngine::wait_for_managed_mpd_update(
            &socket_path, None, MANUAL_RESCAN_POLL_INTERVAL,
            || transaction_state.shutdown_requested(),
        ) {
            Ok(MpdRefreshCompletion::Completed) => {}
            Err(()) => {
                return Err(error_with_rollback(library_refresh::CANCELLED.into(),
                    local_media::mirror::cleanup_prepared_managed_generation(&prepared),
                ));
            }
            Ok(completion) => {
                return Err(error_with_rollback(
                    format!(
                        "Falha ao aguardar o refresh MPD já em andamento: {}",
                        describe_refresh_failure(completion)
                    ),
                    local_media::mirror::cleanup_managed_generation(&prepared.staging_path),
                ))
            }
        }
    }
    let coverage_token = app.state::<index_coverage::State>().begin()?;
    let coverage_check = if combined_plan == local_media::mirror::ManagedRefreshPlan::MetadataOnly { None } else {
        let previous_ids = match local_media::mirror::read_manifest(&live_path) {
            Ok(manifest) => manifest.sources.keys().cloned().collect(),
            Err(_) => local_media::resolve_local_sources(&live_path, &config.local_folders).map_err(|e|e.to_string())?.sources().keys().cloned().collect(),
        };
        Some(prepare_index_check(&socket_path, prepared.coverage.clone(), previous_ids, ||transaction_state.shutdown_requested(), previous_catalog,
            )
            .map_err(|error|{
                error_with_rollback(error,local_media::mirror::cleanup_prepared_managed_generation(&prepared),
                )
            })?,
        )
    };
    let coverage_report = std::cell::RefCell::new(None);
    let refresh_plan = prepared.refresh_plan.clone();
    let publication_result = local_media::mirror::publish_prepared_managed_generation_fenced(
        &live_path, &prepared, || {
            let guard = check_session.as_ref().map(|session| session.publication()).transpose()?;
            if transaction_state.shutdown_requested() { return Err(library_refresh::CANCELLED.into()); }
            Ok(guard)
        },
    );
    let publication = match publication_result {
        Ok(publication) => publication,
        Err(error) if error.starts_with(local_media::mirror::PUBLICATION_UNCONFIRMED) => {
            return Err(error)}
        Err(error) => {
            if let Some(session) = &check_session { session.confirm(); }
            return Err(error_with_rollback(
                format!("Falha ao publicar o mirror preparado: {error}"),
                local_media::mirror::cleanup_managed_generation(&prepared.staging_path),
            ))
        ;
        }
    };
    if transaction_state.shutdown_requested() {
        if let Some(session) = &check_session { session.revoke(); }
        let rollback = publication
            .rollback()
            .and_then(|_| publication.cleanup_rejected_after_rollback());
        return Err(error_with_rollback(
            "A reconciliação foi cancelada após a publicação porque a aplicação está sendo encerrada."
                .to_string(),
            rollback,
        ));
    }
    let supervisor_state = app.state::<SupervisorState>();
    let previous_kind = publication.previous_kind();
    // Both explicit actions retain the incremental plan admitted above.
    let effective_plan = &combined_plan;
    let result = library_refresh::refresh_inspected(&socket_path, effective_plan, true, || transaction_state.shutdown_requested(), dirty_plan.is_some(), || {
        let (report, _) = coverage_check.as_ref().ok_or(index_coverage::INVALID)?.finish_at(&socket_path, &live_path)?;
        *coverage_report.borrow_mut() = Some(report); Ok(())
    },
    );
    if result != Ok(library_refresh::Outcome::Completed) {
        if let Some(session) = &check_session {
            session.revoke();
            app.state::<AudioState>().0
                .lock().map_err(|_| manual_check_playback::BLOCKED)?.invalidate_playback_intents();
        }
    }
    let mut analyzer_recovery = RescanAnalyzerSuspension::new(app);
    let analyzer_recovered = Cell::new(false);
    let completion = library_refresh::finish(result, |refresh_result| {
        complete_published_mirror_refresh(
        || refresh_result.clone(),
        || AudioEngine::capture_mpd_playback_snapshot(&socket_path),
        || { analyzer_recovery.suspend()?; stop_supervisor(&supervisor_state.0) },
        || publication.rollback(),
        |snapshot| {
            let outcome = match previous_kind {
                Some(previous_kind) => restore_previous_after_manual_rescan(
                    &transaction_state,
                    &supervisor_state.0,
                    &config,
                    &socket_path,
                    app.state::<Arc<direct_playback::Gate>>().inner().as_ref(),
                    snapshot,
                    previous_kind,
                    None,
                ),
                None => Err(
                    "A primeira publicação não possui geração anterior para restaurar."
                        .to_string(),
                ),
            }?;
            let result = covered_index_recovery(outcome, coverage_check.as_ref(), &socket_path);
            analyzer_recovered.set(matches!(&result, Ok(RestorePreviousOutcome::Restored)));
            result
        },
        || {
            publication.cleanup_rejected_after_rollback()?;
            if let Some(session) = &check_session { session.confirm(); }
            Ok(())
        },
        || Ok(()),
        || {
                if refresh_plan == local_media::mirror::ManagedRefreshPlan::MetadataOnly {
            publication.cleanup_previous_durable()
        } else { publication.cleanup_previous() }},
        )
    });
    if completion.is_ok() {
        if let Some(session) = &check_session { session.confirm(); }
        if let Some(report) = coverage_report.into_inner() { publish_index_coverage(app, coverage_token, &config.local_folders, report); } else { inherit_index_coverage(app,coverage_token,&config.local_folders); }
        // Keep Check read/control ownership through final watcher bookkeeping,
        // while the same transaction still excludes competing source writers.
        if mode == ManagedMirrorRefreshMode::Check { install_committed_local_watcher(app, None); }
    }
    analyzer_recovery.confirmed = analyzer_recovered.get();
    completion.map(|_| true)
}

fn persist_experimental_local_folders_config(
    app: &AppHandle,
    expected_current: &AppConfig,
    new_config: &AppConfig,
) -> Result<(), ConfigSaveError> {
    let config_state = app.state::<ConfigState>();
    let plex_state = app.state::<PlexState>();
    let mut config_guard = config_state
        .0
        .lock()
        .map_err(|error| format!("Falha ao publicar a nova configuração: {error}"))?;
    if *config_guard != *expected_current {
        return Err(
            "A configuração mudou durante a transação das pastas locais. Tente novamente."
                .to_string()
                .into(),
        );
    }
    let mut plex_guard = plex_state
        .0
        .lock()
        .map_err(|error| format!("Falha ao atualizar a configuração do Plex: {error}"))?;
    if let Err(error) = new_config.save() {
        return Err(config_save_failure_with_rollback(error, || {
            expected_current.save()
        }));
    }
    app.state::<Arc<direct_playback::Gate>>().commit_choice(new_config);
    plex_guard.update_config(new_config);
    *config_guard = new_config.clone();
    drop(plex_guard);
    drop(config_guard);
    Ok(())
}

fn run_experimental_local_folders_save(
    app: &AppHandle,
    observed_config: &AppConfig,
    new_config: &AppConfig,
    operation: &config_save_operation::Operation,
    queue_clear_authorization: Option<&QueueClearAuthorization>,
) -> (Result<(), String>, bool) {
    let diagnostics = SettingsSaveDiagnostics::new();
    let uncertain = Cell::new(false);
    let result = run_experimental_local_folders_save_inner(
        app,
        observed_config,
        new_config,
        &diagnostics,
        operation,
        &uncertain,
        queue_clear_authorization,
    );
    diagnostics.finish(&result);
    (result, uncertain.get())
}

fn added_source_save_needs_targeted_refresh(
    previous: &local_media::ResolvedLocalSources,
    prepared: &local_media::mirror::MirrorBuildResult,
    refresh_plan: &local_media::mirror::ManagedRefreshPlan,
) -> Result<bool, &'static str> {
    let added = prepared
        .manifest
        .sources
        .values()
        .any(|root| !previous.sources().values().any(|existing| existing == root));
    if added
        && (previous.topology() != local_media::LocalLibraryTopology::Managed
            || !matches!(refresh_plan, local_media::mirror::ManagedRefreshPlan::Targeted { .. }))
    {
        Err(ADDED_SOURCE_FULL_RESCAN_REQUIRED)
    } else {
        Ok(added)
    }
}

fn reject_added_source_save_with_cleanup(
    reason: &'static str,
    cleanup: impl FnOnce() -> Result<(), String>,
) -> String {
    match cleanup() {
        Ok(()) => reason.to_string(),
        Err(_) => format!("{reason};{ADDED_SOURCE_STAGING_CLEANUP_FAILED}"),
    }
}

fn check_managed_save_shutdown(operation: &config_save_operation::Operation) -> Result<(), String> {
    if operation.shutdown_requested() {
        Err(format!(
            "{}; {}: intenção e gerações preservadas.",
            config_save_operation::INTERRUPTED,
            managed_save_intent::BLOCKED
        ))
    } else {
        Ok(())
    }
}

#[derive(Clone)]
struct RemovalCatalogExpectation(std::collections::HashSet<String>);

impl RemovalCatalogExpectation {
    fn from_before(
        plan: &local_media::mirror::PureSourceRemoval,
        before: std::collections::HashSet<String>,
    ) -> Option<Self> {
        let mut remaining = std::collections::HashSet::new();
        for record in before {
            let uri = record.split_once(": ")?.1;
            let id = uri.split('/').next()?;
            if plan.remaining_ids.iter().any(|known| known == id) {
                remaining.insert(record);
            } else if !plan.removed_ids.iter().any(|known| known == id) {
                return None;
            }
        }
        Some(Self(remaining))
    }

    #[cfg(test)]
    fn validate(&self, socket_path: &str) -> Result<(), String> {
        if AudioEngine::read_validated_local_catalog_at(socket_path)? != self.0 {
            return Err("LOCAL_SOURCE_REMOVAL_CATALOG_MISMATCH".to_string());
        }
        Ok(())
    }
}

struct RemovalRefreshExpectation {
    before_catalog: std::collections::HashSet<String>,
    catalog: RemovalCatalogExpectation,
    queue: audio::MpdQueueStructure,
}

/// Backend-only opt-in. The first refused Save supplies a binding in its coded
/// error; resubmission must explicitly confirm that exact queue/source proposal.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct QueueClearAuthorization {
    confirmed: bool,
    binding: String,
}

struct ConfirmedQueueRemoval {
    owner: audio::QueueStructureReservation,
    queue: audio::MpdQueueStructure,
    backup: managed_save_intent::QueueBackup,
    tracks: Vec<TrackMetadata>,
    playback: MpdPlaybackSnapshot,
    logical_resume: Option<audio::ReservedLogicalQueueSnapshot>,
    is_shared: bool,
    catalog_before: std::collections::HashSet<String>,
    catalog_after: RemovalCatalogExpectation,
}

fn queue_references_removed_sources(
    plan: &local_media::mirror::PureSourceRemoval,
    logical: &[TrackMetadata],
    queue: &audio::MpdQueueStructure,
) -> bool {
    queue_references_removed_ids(&plan.removed_ids, logical, queue)
}

fn queue_references_removed_ids(removed_ids: &[String], logical: &[TrackMetadata], queue: &audio::MpdQueueStructure,
) -> bool {
    let affected = |uri: &str| {
        uri.split_once('/')
            .is_some_and(|(id, _)| removed_ids.iter().any(|removed| removed == id))
    };
    logical.iter().any(|track| {
        affected(&track.uri)
            || matches!(&track.media_locator,
        Some(MediaLocator::Local { uri }) if affected(uri))
    }) || queue.entries.iter().any(|entry| affected(&entry.uri))
}

fn queue_clear_binding(
    previous: &AppConfig,
    next: &AppConfig,
    plan: &local_media::mirror::PureSourceRemoval,
    backup: &managed_save_intent::QueueBackup,
) -> Result<String, String> {
    queue_clear_binding_ids(previous, next, &plan.removed_ids, &plan.remaining_ids, backup,
    )
}

fn queue_clear_binding_ids(previous: &AppConfig, next: &AppConfig, removed: &[String], remaining: &[String], backup: &managed_save_intent::QueueBackup,
) -> Result<String, String> {
    // Playback may advance naturally during confirmation. Bind structural state,
    // occurrences/IDs and exact configs/sources, not wall-clock elapsed/cursor.
    let bytes = serde_json::to_vec(&(
        previous,
        next,
        removed,
        remaining,
        &backup.tracks,
        &backup.mpd,
        backup.playlist_version,
    ))
    .map_err(|_| "LOCAL_SOURCE_REMOVAL_QUEUE_CONFIRMATION_UNAVAILABLE")?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

// Ask before recursive watcher registration, physical enumeration and staging.
// This reserves/captures only the current queue. Consent never authorizes a
// clear/publication: the original late admission rechecks catalog, queue and
// exact binding after preparation, including any natural track advancement.
fn audio_socket_for_removal_consent(audio: &Mutex<AudioEngine>) -> Result<String, String> {
    Ok(audio.lock().map_err(|_| "LOCAL_SOURCE_REMOVAL_QUEUE_CONFIRMATION_UNAVAILABLE")?.local_album_socket_path())
}

fn early_removal_queue_consent(audio: &Mutex<AudioEngine>, socket: &str, previous: &AppConfig, next: &AppConfig,
    sources: &local_media::mirror::RemovalConsentSources,
) -> Result<(), String> {
    let (_owner, tracks) = {
        let mut audio = audio.lock().map_err(|_| "LOCAL_SOURCE_REMOVAL_QUEUE_CONFIRMATION_UNAVAILABLE")?;
        // Preserve the established logical-resume policy; no new confirmation
        // or cursor/MPD effect is introduced for an already stopped restore.
        if audio.queue_has_logical_resume() { return Ok(()); }
        let owner = audio.reserve_queue_structure().ok_or("LOCAL_SOURCE_REMOVAL_QUEUE_CONFIRMATION_UNAVAILABLE")?;
        (owner, audio.get_queue())
    };
    early_removal_queue_consent_with(previous, next, sources, &tracks,
        || AudioEngine::capture_mpd_queue_structure(socket).map_err(|e| e.to_string()),
        || AudioEngine::capture_mpd_playback_snapshot(socket),
    )
}

fn early_removal_queue_consent_with(previous: &AppConfig, next: &AppConfig,
    sources: &local_media::mirror::RemovalConsentSources, tracks: &[TrackMetadata],
    capture_queue: impl FnOnce() -> Result<audio::MpdQueueStructure, String>,
    capture_playback: impl FnOnce() -> Result<audio::MpdPlaybackSnapshot, String>,
) -> Result<(), String> {
    let queue = capture_queue()?;
    if !queue_references_removed_ids(&sources.removed_ids, tracks, &queue) { return Ok(()); }
    let playback = capture_playback()?;
    if playback.state == audio::PlaybackState::Stopped
        && (playback.current_index.is_some() || playback.elapsed != 0.0) {
        return Err("LOCAL_SOURCE_REMOVAL_QUEUE_BACKUP_UNSUPPORTED".into());
    }
    let backup = managed_save_intent::QueueBackup::new(tracks, &playback.uris, &queue, &playback)?;
    let binding = queue_clear_binding_ids(previous, next, &sources.removed_ids, &sources.remaining_ids, &backup,
    )?;
    Err(format!("LOCAL_SOURCE_REMOVAL_QUEUE_CONFIRMATION_REQUIRED:{binding}"))
}

fn admit_confirmed_queue_removal(
    audio: &Mutex<AudioEngine>,
    socket_path: &str,
    previous: &AppConfig,
    next: &AppConfig,
    plan: &local_media::mirror::PureSourceRemoval,
    authorization: Option<&QueueClearAuthorization>,
) -> Result<Option<ConfirmedQueueRemoval>, String> {
    let (owner, tracks, had_logical_resume, logical_resume) = {
        let mut audio = audio
            .lock()
            .map_err(|_| "Estado de áudio indisponível na remoção local.")?;
        let Some(owner) = audio.reserve_queue_structure() else {
            // Without ownership, neither queue can be proven unaffected. Do not
            // fall through to publication/rescan with potentially affected items.
            return Err("LOCAL_SOURCE_REMOVAL_QUEUE_CONFIRMATION_UNAVAILABLE".into());
        };
        let tracks = audio.get_queue();
        let had_logical_resume = audio.queue_has_logical_resume();
        // Fence the cursor in the same critical section as the logical capture.
        // Proven unaffected queues keep their existing nonstructural controls.
        let logical_resume = if had_logical_resume
            && queue_references_removed_sources(
                plan,
                &tracks,
                &audio::MpdQueueStructure {
                    entries: Vec::new(),
                    playlist_version: 0,
                },
            ) {
            Some(
                audio
                    .capture_reserved_logical_queue(&owner)
                    .map_err(|_| "LOCAL_SOURCE_REMOVAL_QUEUE_BACKUP_UNSUPPORTED")?,
            )
        } else {
            None
        };
        (owner, tracks, had_logical_resume, logical_resume)
    };
    let queue = AudioEngine::capture_mpd_queue_structure(socket_path).map_err(|e| e.to_string())?;
    if !queue_references_removed_sources(plan, &tracks, &queue) {
        return Ok(None);
    }
    if had_logical_resume {
        let captured = logical_resume
            .as_ref()
            .ok_or("LOCAL_SOURCE_REMOVAL_QUEUE_BACKUP_UNSUPPORTED")?;
        // Do not discard a preserved cursor on a remaining source just because
        // another occurrence in the queue belongs to a removed source.
        let current = captured
            .tracks
            .get(captured.resume.queue_index)
            .ok_or("LOCAL_SOURCE_REMOVAL_QUEUE_BACKUP_UNSUPPORTED")?;
        if !queue_references_removed_sources(
            plan,
            std::slice::from_ref(current),
            &audio::MpdQueueStructure {
                entries: Vec::new(),
                playlist_version: 0,
            },
        ) {
            return Err("LOCAL_SOURCE_REMOVAL_QUEUE_BACKUP_UNSUPPORTED".into());
        }
    }
    let catalog_before = AudioEngine::read_validated_local_catalog_at(socket_path)?;
    let Some(catalog_after) = RemovalCatalogExpectation::from_before(plan, catalog_before.clone())
    else {
        return Err("LOCAL_SOURCE_REMOVAL_QUEUE_BACKUP_UNSUPPORTED".into());
    };
    let mut all = plan.clone();
    all.remaining_ids.extend(plan.removed_ids.iter().cloned());
    if !removal_queue_matches_remaining_sources(
        &all,
        &tracks,
        &queue,
        &RemovalCatalogExpectation(catalog_before.clone()),
    ) {
        return Err("LOCAL_SOURCE_REMOVAL_QUEUE_BACKUP_UNSUPPORTED".into());
    }
    let playback = AudioEngine::capture_mpd_playback_snapshot(socket_path)?;
    if playback.state == audio::PlaybackState::Stopped
        && (playback.current_index.is_some() || playback.elapsed != 0.0)
    {
        // The existing stopped restore cannot prove this cursor without starting
        // audio. Refuse before creating an intention or changing either queue.
        return Err("LOCAL_SOURCE_REMOVAL_QUEUE_BACKUP_UNSUPPORTED".into());
    }
    let backup = if let Some(captured) = &logical_resume {
        managed_save_intent::QueueBackup::new_with_logical_resume(
            &tracks,
            &playback.uris,
            &queue,
            &playback,
            managed_save_intent::BackupLogicalResume {
                queue_index: captured.resume.queue_index,
                elapsed: captured.resume.elapsed,
                state: captured.resume.state,
            },
        )
        .map_err(|_| "LOCAL_SOURCE_REMOVAL_QUEUE_BACKUP_UNSUPPORTED")?
    } else {
        let backup =
            managed_save_intent::QueueBackup::new(&tracks, &playback.uris, &queue, &playback)?;
        let binding = queue_clear_binding(previous, next, plan, &backup)?;
        match authorization {
            None => {
                return Err(format!(
                    "LOCAL_SOURCE_REMOVAL_QUEUE_CONFIRMATION_REQUIRED:{binding}"
                ))
            }
            Some(auth) if !auth.confirmed || auth.binding != binding => {
                return Err("LOCAL_SOURCE_REMOVAL_QUEUE_CONFIRMATION_STALE".into())
            }
            Some(_) => {}
        }
        backup
    };
    if !removal_queue_before_publish(socket_path, &queue)? {
        return Err("LOCAL_SOURCE_REMOVAL_QUEUE_CONFIRMATION_STALE".into());
    }
    Ok(Some(ConfirmedQueueRemoval {
        owner,
        queue,
        backup,
        tracks,
        playback,
        logical_resume,
        is_shared: is_shared_output(previous),
        catalog_before,
        catalog_after,
    }))
}

fn clear_confirmed_removal_queue(
    confirmed: &mut ConfirmedQueueRemoval,
    audio: &Mutex<AudioEngine>,
    intent: &mut managed_save_intent::SaveIntent,
    operation: &config_save_operation::Operation,
) -> Result<(), String> {
    let playback_gate = audio
        .lock()
        .map_err(|_| "Estado de áudio indisponível na recuperação.")?
        .direct_playback_gate();
    let (effect, socket) = {
        let mut audio = audio
            .lock()
            .map_err(|_| "Estado de áudio indisponível na limpeza confirmada.")?;
        if let Some(captured) = &confirmed.logical_resume {
            let current = audio.capture_reserved_logical_queue(&confirmed.owner)?;
            if current.resume != captured.resume || current.tracks != captured.tracks {
                return Err("LOCAL_SOURCE_REMOVAL_QUEUE_CONFIRMATION_STALE".into());
            }
        }
        let socket = audio.local_album_socket_path();
        (
            audio.begin_reserved_queue_effect(&mut confirmed.owner)?,
            socket,
        )
    };
    check_managed_save_shutdown(operation)?;
    intent.before_exchange()?; // Revalidate the durable backup/config/generations before clear.
    if confirmed.logical_resume.is_some()
        && AudioEngine::capture_mpd_playback_snapshot(&socket)
            .map_err(|_| "LOCAL_SOURCE_REMOVAL_QUEUE_CLEAR_UNCONFIRMED")?
            != confirmed.playback
    {
        return Err("LOCAL_SOURCE_REMOVAL_QUEUE_CONFIRMATION_STALE".into());
    }
    let (empty, bytes) = effect.clear_reserved_queue(&confirmed.queue)?;
    audio
        .lock()
        .map_err(|_| "Estado de áudio indisponível na limpeza confirmada.")?
        .apply_verified_reserved_queue(&confirmed.owner, Vec::new())?;
    confirmed.queue = empty;
    if let Err(error) = intent.persist_queue_cache(&bytes) {
        // Publication has not happened. Restore against the proven previous
        // catalog when possible, but a persistence error still retains the
        // intention, both generations and the structural fence as Uncertain.
        let recovery = (|| {
            check_managed_save_shutdown(operation)?;
            intent.before_exchange()?;
            audio
                .lock()
                .map_err(|_| "Estado de áudio indisponível na recuperação.")?
                .begin_reserved_queue_effect(&mut confirmed.owner)?;
            let socket = audio
                .lock()
                .map_err(|_| "Estado de áudio indisponível na recuperação.")?
                .local_album_socket_path();
            if AudioEngine::read_validated_local_catalog_at(&socket)? != confirmed.catalog_before {
                return Err("LOCAL_SOURCE_REMOVAL_PREVIOUS_CATALOG_MISMATCH".into());
            }
            AudioEngine::restore_mpd_playback_snapshot_with_gate(
                &socket,
                &confirmed.playback,
                playback_gate.as_deref(),
            )?;
            // No output changed: use the original configuration's classification.
            confirm_removed_queue_recovery(confirmed, audio, &socket, intent, confirmed.is_shared)?;
            intent.before_exchange()
        })();
        match audio.lock() {
            Ok(mut audio) => audio.retain_uncertain_queue_reservation(&mut confirmed.owner),
            Err(_) => eprintln!("[SettingsSave] queue_recovery=unconfirmed audio_state=unavailable reservation=retained"),
        }
        return Err(match recovery {
            Ok(()) => format!(
                "{error}; fila anterior recuperada e validada; conclusão persistente incerta."
            ),
            Err(recovery_error) => {
                format!("{error}; recuperação da fila não confirmada: {recovery_error}")
            }
        });
    }
    check_managed_save_shutdown(operation)
}

fn confirm_removed_queue_recovery(
    confirmed: &mut ConfirmedQueueRemoval,
    audio: &Mutex<AudioEngine>,
    socket_path: &str,
    intent: &mut managed_save_intent::SaveIntent,
    is_shared: bool,
) -> Result<(), String> {
    let effect = audio
        .lock()
        .map_err(|_| "Estado de áudio indisponível na recuperação.")?
        .begin_reserved_queue_effect(&mut confirmed.owner)?;
    if AudioEngine::read_validated_local_catalog_at(socket_path)? != confirmed.catalog_before {
        return Err("LOCAL_SOURCE_REMOVAL_PREVIOUS_CATALOG_MISMATCH".into());
    }
    let bytes = if let Some(captured) = &confirmed.logical_resume {
        let verified =
            effect.confirm_reserved_logical_queue_restore(captured, &confirmed.playback)?;
        audio
            .lock()
            .map_err(|_| "Estado de áudio indisponível na recuperação.")?
            .apply_verified_reserved_logical_queue(&confirmed.owner, verified)?
    } else {
        let (tracks, bytes) = effect.confirm_reserved_queue_restore(
            confirmed.tracks.clone(),
            &confirmed.playback,
            is_shared,
        )?;
        audio
            .lock()
            .map_err(|_| "Estado de áudio indisponível na recuperação.")?
            .apply_verified_reserved_queue(&confirmed.owner, tracks)?;
        bytes
    };
    intent.persist_queue_cache(&bytes)
}

fn require_confirmed_queue_recovery_for_cleanup(
    recovered: bool,
    persistence_failed: bool,
) -> Result<(), String> {
    if !recovered || persistence_failed {
        return Err(
            "LOCAL_SOURCE_REMOVAL_QUEUE_COMPLETION_UNCONFIRMED: intenção e gerações preservadas."
                .into(),
        );
    }
    Ok(())
}

fn removal_queue_matches_remaining_sources(
    plan: &local_media::mirror::PureSourceRemoval,
    logical: &[TrackMetadata],
    queue: &audio::MpdQueueStructure,
    catalog: &RemovalCatalogExpectation,
) -> bool {
    logical.len() == queue.entries.len() && logical.iter().zip(&queue.entries).all(|(track, entry)| {
        let uri = match &track.media_locator {
            Some(MediaLocator::Local { uri }) if uri == &track.uri => uri.as_str(),
            None => track.uri.as_str(),
            _ => return false, // Plex/contradictory identities are not proven managed sources.
        };
        uri == entry.uri && local_media::is_safe_relative_mpd_uri(uri)
            && uri.split_once('/').is_some_and(|(id, _)| plan.remaining_ids.iter().any(|known| known == id))
            && catalog.0.contains(&format!("file: {uri}"))
    })
}

fn removal_queue_before_publish(
    socket_path: &str,
    expected: &audio::MpdQueueStructure,
) -> Result<bool, String> {
    match AudioEngine::capture_mpd_queue_structure(socket_path) {
        Ok(actual) => Ok(actual == *expected),
        Err(audio::MpdQueueStructureError::Invalid | audio::MpdQueueStructureError::Changed) => {
            Ok(false)}
        Err(error) => Err(error.to_string()),
    }
}

fn admit_removal_refresh(
    audio: &Mutex<AudioEngine>,
    socket_path: &str,
    plan: &local_media::mirror::PureSourceRemoval,
) -> Result<Option<(audio::QueueStructureReservation, RemovalRefreshExpectation)>, String> {
    let (reservation, logical) = {
        let mut guard = audio.lock().map_err(|_| "Estado de áudio indisponível na remoção local.".to_string())?;
        let Some(reservation) = guard.reserve_queue_structure() else { return Ok(None) ;
        };
        (reservation, guard.get_queue())
    };
    let queue = match AudioEngine::capture_mpd_queue_structure(socket_path) {
        Ok(queue) => queue,
        Err(audio::MpdQueueStructureError::Invalid | audio::MpdQueueStructureError::Changed) => {
            return Ok(None)}
        Err(error) => return Err(error.to_string()),
    };
    if logical.len() != queue.entries.len() { return Ok(None); }
    let before = AudioEngine::read_validated_local_catalog_at(socket_path)?;
    let Some(catalog) = RemovalCatalogExpectation::from_before(plan, before.clone()) else { return Ok(None) ;
    };
    if !removal_queue_matches_remaining_sources(plan, &logical, &queue, &catalog)
        || !removal_queue_before_publish(socket_path, &queue)?
    {
        return Ok(None);
    }
    Ok(Some((reservation, RemovalRefreshExpectation { before_catalog: before, catalog, queue ,
        },
    )))
}

#[cfg(test)]
fn request_removal_refresh_and_validate(
    socket_path: &str,
    plan: &local_media::mirror::PureSourceRemoval,
    expected: &RemovalRefreshExpectation,
    diagnostics: Option<&SettingsSaveDiagnostics>,
    operation: Option<&config_save_operation::Operation>,
) -> Result<(), String> {
    request_refresh_and_audit_traced(socket_path, &plan.refresh_plan, diagnostics, operation)?;
    let started = Instant::now();
    let result = expected.catalog.validate(socket_path).and_then(|_| {
        let queue = AudioEngine::capture_mpd_queue_structure(socket_path).map_err(|error| error.to_string())?;
        if queue != expected.queue {
            return Err("LOCAL_SOURCE_REMOVAL_QUEUE_CHANGED".to_string());
        }
        Ok(())
    });
    if let Some(diagnostics) = diagnostics {
        diagnostics.stage("removal_validation", started, if result.is_ok() { "ok" } else { "error" },
        );
    }
    result
}

fn plan_saved_folders_refresh(
    live_path: &Path, prepared: &local_media::mirror::MirrorBuildResult,
    diagnostics: &SettingsSaveDiagnostics,
) -> Result<(local_media::mirror::ManagedRefreshPlan, Option<local_media::mirror::PureSourceRemoval>,
    ), String,
> {
    if prepared.refresh_plan == local_media::mirror::ManagedRefreshPlan::MetadataOnly {
        diagnostics.rejection.set("metadata_only");
        return Ok((local_media::mirror::ManagedRefreshPlan::MetadataOnly, None));
    }
    let mut removal_plan = None;
    let refresh_plan = match local_media::mirror::plan_added_sources_refresh_diagnostic(live_path, prepared) {
        Ok((Some(plan), reason)) => {
            diagnostics.rejection.set(reason);
            plan
        }
        Ok((None, reason)) => {
            diagnostics.rejection.set(reason);
            match local_media::mirror::plan_removed_sources_refresh(live_path, prepared) {
                Ok(Some(plan)) => {
                    let refresh = plan.refresh_plan.clone();
                    removal_plan = Some(plan);
                    diagnostics.rejection.set("none");
                    refresh
                }
                Ok(None) => local_media::mirror::ManagedRefreshPlan::Full,
                Err(error) => {
                        return Err(error_with_rollback(error,
                    local_media::mirror::cleanup_prepared_managed_generation(prepared),
                        ))
                    }
                }
        }
        Err(error) => {
            diagnostics.rejection.set("planning_error");
            return Err(error_with_rollback(
                format!("Falha ao planejar refresh das novas fontes: {error}"),
                local_media::mirror::cleanup_prepared_managed_generation(prepared),
            ))
        ;
            }
    };
    Ok((refresh_plan, removal_plan))
}

fn after_confirmed_local_folders_save<T>(result: Result<T, String>, uncertain: bool, install: impl FnOnce(),
) -> Result<T, String> {
    if result.is_ok() && !uncertain { install(); }
    result
}

fn prepare_initial_preferences(
    app: &AppHandle, observed: &AppConfig, next: &AppConfig,
    operation: &config_save_operation::Operation,
) -> Result<local_watcher::PreparedWatch, String> {
    let transactions = app.state::<ConfigTransactionState>();
    let owner = local_diagnostics::wizard_step(
        local_diagnostics::Stage::WizardPreparationProfile,
        || {
            let owner = app.state::<profile_lease::State>().lease()?;
            owner.validate()?;
            Ok::<_, String>(owner)
        })?;
    let startup_started = Instant::now();
    let startup = transactions.startup_config_read_gate.try_lock()
        .map_err(|_| "SOURCE_AVAILABILITY_BUSY".to_string());
    local_diagnostics::observe(
        local_diagnostics::Stage::WizardPreparationStartupGuard,
        startup_started.elapsed(),
        &startup,
    );
    let _startup = startup?;
    let cancelled = || operation.shutdown_requested() || transactions.shutdown_requested();
    local_diagnostics::wizard_step(
        local_diagnostics::Stage::WizardPreparationStartupGuard,
        || {
            recovery_fs::check(&cancelled)?;
            managed_save_intent::check_startup(&MpdSupervisor::sonante_config_dir())
        },
    )?;
    let current = local_diagnostics::wizard_step(
        local_diagnostics::Stage::WizardPreparationConfig,
        || {
            app.state::<ConfigState>()
                .0
                .lock()
                .map(|config| config.clone())
                .map_err(|_| "Config unavailable".to_string())
        })?;
    local_diagnostics::wizard_step(
        local_diagnostics::Stage::WizardPreparationValidation,
        || {
            validate_config_change_preflight(observed, &current, next, alsa_preflight::probe)?;
            if !is_finishing_first_run(&current, next) {
                return Err("FIRST_RUN_CONFIG_CHANGED".into());
            }
            Ok(())
        },
    )?;
    let watch = local_diagnostics::wizard_step(local_diagnostics::Stage::WizardWatch, ||
        {
        app.state::<LocalWatcherState>().prepare(next.local_folders.iter().map(PathBuf::from).collect())})?;
    let generation = format!("first-run-{}-{}", std::process::id(), MIRROR_GENERATION_SEQUENCE.fetch_add(1, Ordering::Relaxed));
    let mut initial = local_diagnostics::wizard_step(local_diagnostics::Stage::WizardLibraryPrepare, ||
        {
            first_run_managed::InitialPublication::prepare(&owner, &current, next, &generation, &cancelled,
            )
        })?;
    local_diagnostics::wizard_step(local_diagnostics::Stage::WizardLibraryPublish, || {
        initial.publish(&cancelled)})?;
    // Preserve the historical output admission: the owned MPD must accept its
    // configuration before preferences are confirmed. Its auto-index can run;
    // neither first DB completion nor a rescan idle is required for navigation.
    let supervisor = app.state::<SupervisorState>();
    let started = local_diagnostics::wizard_step(local_diagnostics::Stage::WizardEngine, ||
        {
        supervisor.0
            .lock().map_err(|_| "MPD unavailable".to_string())?.start(next)
            .and_then(|_| initial.validate_published())});
    if let Err(error) = started {
        let cleanup = local_diagnostics::wizard_step(
            local_diagnostics::Stage::WizardPreparationCleanup,
            || initial.rollback(|| stop_supervisor(&supervisor.0)),
        );
        return Err(error_with_rollback(error, cleanup));
    }
    let preferences_committed = Cell::new(false);
    let persistence_uncertain = Cell::new(false);
    let result = (|| {
        recovery_fs::check(&cancelled)?;
        let config_state = app.state::<ConfigState>();
        let mut config = config_state.0.lock().map_err(|_| "Config unavailable")?;
        let plex_state = app.state::<PlexState>();
        let mut plex = plex_state.0.lock().map_err(|_| "Plex config unavailable")?;
        if *config != current { return Err("FIRST_RUN_CONFIG_CHANGED".into()); }
        initial.validate_preferences_before_save()?;
        let save_started = Instant::now();
        let saved = next.save();
        let save_error = saved.as_ref().err().map(ToString::to_string);
        local_diagnostics::record(local_diagnostics::Stage::WizardPreferences, save_started.elapsed(),
            save_error.as_deref(),
        );
        match saved {
            Ok(()) => preferences_committed.set(true),
            Err(ConfigSaveError::BeforeRename(error)) => return Err(error),
            Err(error @ ConfigSaveError::AfterRenameUnconfirmed(_)) => {
                persistence_uncertain.set(true);
                return Err(uncertain_config_save_message(&error));
            }
        }
        local_diagnostics::wizard_step(local_diagnostics::Stage::WizardBackground, || {
            initial.prepare_background()})?;
        owner.validate()?;
        plex.update_config(next);
    music_sources::install(next);
        *config = next.clone();
        app.state::<Arc<direct_playback::Gate>>().commit_choice(next);
        Ok(())
    })();
    match result {
        Ok(()) => Ok(watch),
        Err(error) => {
            let cleanup = if !preferences_committed.get() && !persistence_uncertain.get() {
                local_diagnostics::wizard_step(
                    local_diagnostics::Stage::WizardPreparationCleanup,
                    || initial.rollback(|| stop_supervisor(&supervisor.0)),
                )
            } else {
                local_diagnostics::wizard_step(
                    local_diagnostics::Stage::WizardPreparationCleanup,
                    || stop_supervisor(&supervisor.0),
                )
            };
            Err(error_with_rollback(error, cleanup))
        }
    }
}

fn confirm_sqlite_initial_preferences<T>(
    current: &AppConfig,
    next: &AppConfig,
    library: &SqliteLibraryState,
    publish: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    local_diagnostics::wizard_step(
        local_diagnostics::Stage::WizardPreparationSqliteSources,
        || {
            if !is_finishing_first_run(current, next) {
                return Err("FIRST_RUN_CONFIG_CHANGED".into());
            }
            library.with_initial_sources_guard(
                &next.local_folders,
                next.sources.unwrap_or_default().local,
                || {
                    local_diagnostics::wizard_step(
                        local_diagnostics::Stage::WizardPreparationPersist,
                        publish,
                    )
                },
            )
        },
    )
}

fn prepare_initial_sqlite_preferences(
    app: &AppHandle,
    observed: &AppConfig,
    next: &AppConfig,
    selected_folder_tokens: Option<&[String]>,
    operation: &config_save_operation::Operation,
) -> (Result<Option<Vec<String>>, String>, bool) {
    let committed = Cell::new(false);
    let uncertain_save = Cell::new(false);
    let started_here = Cell::new(false);
    let result = (|| {
        let transactions = app.state::<ConfigTransactionState>();
        let owner = local_diagnostics::wizard_step(
            local_diagnostics::Stage::WizardPreparationProfile,
            || {
                let owner = app.state::<profile_lease::State>().lease()?;
                owner.validate()?;
                Ok::<_, String>(owner)
            },
        )?;
        let startup_started = Instant::now();
        let startup = transactions.startup_config_read_gate.try_lock()
            .map_err(|_| "SOURCE_AVAILABILITY_BUSY".to_string());
        local_diagnostics::observe(
            local_diagnostics::Stage::WizardPreparationStartupGuard,
            startup_started.elapsed(),
            &startup,
        );
        let _startup = startup?;
        let cancelled = || operation.shutdown_requested() || transactions.shutdown_requested();
        local_diagnostics::wizard_step(
            local_diagnostics::Stage::WizardPreparationStartupGuard,
            || {
                recovery_fs::check(&cancelled)?;
                managed_save_intent::check_startup(&MpdSupervisor::sonante_config_dir())
            },
        )?;
        let current = local_diagnostics::wizard_step(
            local_diagnostics::Stage::WizardPreparationConfig,
            || {
                app.state::<ConfigState>()
                    .0
                    .lock()
                    .map(|config| config.clone())
                    .map_err(|_| "Config unavailable".to_string())
            },
        )?;
        let library = app.state::<SqliteLibraryState>();
        let pending = selected_folder_tokens
            .map(|tokens| library.initial_folder_selection(tokens))
            .transpose()?;
        let mut next = next.clone();
        if let Some(pending) = &pending {
            library.validate_initial_folder_selection(pending)?;
            next.local_folders = pending.folders();
        }
        let next = &next;
        local_diagnostics::wizard_step(
            local_diagnostics::Stage::WizardPreparationValidation,
            || validate_config_change_preflight(observed, &current, next, alsa_preflight::probe),
        )?;
        if pending.is_none() {
            local_diagnostics::wizard_step(
                local_diagnostics::Stage::WizardPreparationSqliteSources,
                || library.with_initial_sources_guard(
                    &next.local_folders,
                    next.sources.unwrap_or_default().local,
                    || Ok(()),
                ),
            )?;
        }
        // The null-output test already owns its private MPD on first run.
        // Normal first run admits the requested output before committing the
        // completed preferences, as the legacy Wizard does.
        let supervisor = app.state::<SupervisorState>();
        local_diagnostics::wizard_step(
            local_diagnostics::Stage::WizardPreparationMpd,
            || {
                let mut supervisor = supervisor.0.lock().map_err(|_| "MPD unavailable")?;
                if supervisor.observed_process_pid().is_none() {
                    local_diagnostics::wizard_step(local_diagnostics::Stage::WizardEngine, || {
                        supervisor.start(next).map(|_| ())
                    })?;
                    started_here.set(true);
                }
                Ok(())
            })?;
        let publish = || {
            owner.validate()?;
            recovery_fs::check(&cancelled)?;
            match persist_experimental_local_folders_config(app, &current, next) {
                Ok(()) => {
                    committed.set(true);
                    music_sources::install(next);
                    Ok(())
                }
                Err(error) => {
                    uncertain_save.set(matches!(error, ConfigSaveError::AfterRenameUnconfirmed(_)));
                    Err(config_save_error_message(&error))
                }
            }
        };
        match (selected_folder_tokens, pending) {
            (Some(tokens), Some(pending)) => {
                if !is_finishing_first_run(&current, next) {
                    return Err("FIRST_RUN_CONFIG_CHANGED".into());
                }
                let initial_index = app.state::<sqlite_initial_index::InitialIndexState>();
                let _mutation = initial_index.try_source_mutation()?;
                library.with_initial_folder_selection(tokens, &pending, || {
                    owner.validate()?;
                    recovery_fs::check(&cancelled)?;
                    pending.write_then_publish(owner.root(), publish)
                })?;
                Ok(Some(next.local_folders.clone()))
            }
            _ => confirm_sqlite_initial_preferences(&current, next, &library, || {
                owner.validate()?;
                recovery_fs::check(&cancelled)?;
                sqlite_initial_index::PendingRoots::clear_unconfirmed(owner.root())?;
                publish()
            }).map(|()| None),
        }
    })();
    // A confirmed write is terminal success unless a later generation-guard
    // validation fails. Only an unconfirmed rename, or a post-write failure,
    // leaves the caller unable to know whether preferences and catalog agree.
    let uncertain = uncertain_save.get() || (committed.get() && result.is_err());
    let result = if result.is_err() && started_here.get() && !uncertain {
        let supervisor = app.state::<SupervisorState>();
        result.map_err(|error| {
            let cleanup = local_diagnostics::wizard_step(
                local_diagnostics::Stage::WizardPreparationCleanup,
                || stop_supervisor(&supervisor.0),
            );
            error_with_rollback(error, cleanup)
        })
    } else {
        result
    };
    (result, uncertain)
}

fn run_initial_catalog(app: &AppHandle, operation: &config_save_operation::Operation, start_mpd: bool, prepared_watch: Option<local_watcher::PreparedWatch>,
) -> Result<(), String> {
    let transactions = app.state::<ConfigTransactionState>();
    let owner = app.state::<profile_lease::State>().lease()?;
    let pending = first_run_managed::PendingPreparation::open(&owner)?;
    let config = first_run_managed::PendingPreparation::config(&MpdSupervisor::sonante_config_dir())?.ok_or("FIRST_RUN_PREPARATION_INCOMPLETE")?;
    let cancelled = || operation.shutdown_requested() || transactions.shutdown_requested();
    recovery_fs::check(&cancelled)?;
    let snapshot = pending.snapshot()?;
    let mut inventory = snapshot.coverage_inventory()?;
    pending.restore_policy_counts(&mut inventory)?;
    let check = index_coverage::Check::from_catalog(inventory,
        index_coverage::Catalog::from_records(std::collections::HashSet::new())?, std::collections::BTreeSet::new(),
    )?;
    let watch = match prepared_watch {
        Some(watch) => watch,
        None => app.state::<LocalWatcherState>().prepare(config.local_folders.iter().map(PathBuf::from).collect())?,
    };
    let coverage_token = app.state::<index_coverage::State>().begin()?;
    let supervisor = app.state::<SupervisorState>();
    let result: Result<(), String> = (|| {
        if start_mpd { supervisor.0
                .lock().map_err(|_| "MPD unavailable")?.start(&config)?; }
        owner.validate()?;
        pending.snapshot()?;
        let socket = app.state::<AudioState>().0
            .lock().map_err(|_| "Playback unavailable")?.local_album_socket_path();
        if is_shared_output(&config) {
            let pid = supervisor.0
                .lock().map_err(|_| "MPD unavailable")?.observed_process_pid().ok_or("MPD unavailable")?;
            AudioEngine::send_owned_command_to_socket(&socket, pid, "status")?;
            let id = transactions.operations.initial_catalog_id()?.ok_or(initial_plex_playback::WAIT)?;
            if transactions.initial_plex.publish(id, socket.clone(), pid).is_err() {
                // Optional playback concurrency cannot invalidate saved preferences
                // or the catalog. Unsupported pidfd keeps the actionable wait guard.
                eprintln!("[Audio] Initial Plex playback permission unavailable; waiting for catalog completion.");
            }
        }
        if !snapshot.manifest.sources.is_empty() {
            let sources = snapshot.manifest.sources.keys().cloned().collect::<Vec<_>>();
            operation.enable_initial_preview(&socket, &sources).map_err(|_| "FIRST_RUN_PREVIEW_UNAVAILABLE")?;
            operation.enable_preview_artwork(local_import_artwork::ArtworkScope::new(
                &MpdSupervisor::library_dir(), &snapshot.manifest, &sources,
            ));
        }
        request_refresh_and_inspect(&socket, &local_media::mirror::ManagedRefreshPlan::Full, None, Some(operation), || {
            let (report, _) = check.finish_at(&socket, &MpdSupervisor::library_dir())?;
            snapshot.revalidate().map_err(|_| "FIRST_RUN_GENERATION_CHANGED")?;
            recovery_fs::check(&cancelled)?;
            pending.finish(&owner)?;
            publish_index_coverage(app, coverage_token, &config.local_folders, report);
            Ok(())
        },
        )?;
        install_committed_local_watcher(app, Some(watch));
        Ok(())
    })();
    result
}

fn spawn_initial_catalog(
    app: AppHandle,
    operation: config_save_operation::Operation,
    start_mpd: bool,
    watch: Option<local_watcher::PreparedWatch>,
    resume_initial: bool,
) {
    operation.initial_catalog_background();
    tauri::async_runtime::spawn_blocking(move || {
        let result = run_initial_catalog(&app, &operation, start_mpd, watch).map_err(|error| {
            // Includes failures before index admission. Preferences stay saved;
            // stop only the owned child and preserve the generation for reopen.
            let transactions = app.state::<ConfigTransactionState>();
            let cleanup = transactions.initial_plex.revoke_and_stop(|| {
                let audio_state = app.state::<AudioState>();
                let mut audio = audio_state.0
                        .lock().map_err(|_| "Playback unavailable".to_string())?;
                audio.invalidate_playback_intents();
                audio.mark_queue_uncertain();
                Ok(())
            }, || stop_supervisor(&app.state::<SupervisorState>().0),
            );
            format!("FIRST_RUN_CATALOG_PENDING: {}", error_with_rollback(error, cleanup))
        });
        let failed = result.is_err();
        operation.finish(result, failed);
        if !failed {
            let _ = app.emit(LOCAL_LIBRARY_RECONCILED_EVENT, ());
            if resume_initial && start_mpd {
                restore_profile_services_after_resume(&app);
            }
        }
    });
}

fn retirement_consent_for_profile(
    library: &Path,
    current: &AppConfig,
    next: &AppConfig,
) -> Result<Option<local_media::mirror::RemovalConsentSources>, String> {
    let roots = local_media::mirror::canonical_configured_roots(
        &next
            .local_folders
            .iter()
            .map(PathBuf::from)
            .collect::<Vec<_>>(),
    )?
    .into_iter()
    .collect::<std::collections::BTreeSet<_>>();
    match std::fs::symlink_metadata(library.join(local_media::mirror::MANIFEST_NAME)) {
        Ok(_) => {
            let manifest = local_media::mirror::read_manifest(library)?;
            let previous = manifest
                .sources
                .values()
                .cloned()
                .collect::<std::collections::BTreeSet<_>>();
            if roots.is_subset(&previous) && roots.len() < previous.len() {
                if manifest.registry_id.is_none() {
                    return Err("LOCAL_SOURCE_REMOVAL_PLAN_UNCONFIRMED".into());
                }
                return local_media::mirror::source_removal_consent(
                    &manifest.sources,
                    &roots.into_iter().collect::<Vec<_>>(),
                )?
                .map(Some)
                .ok_or_else(|| "LOCAL_SOURCE_REMOVAL_PLAN_UNCONFIRMED".into());
            }
            Ok(None)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            // Preserve legacy addition admission, but never silently rebuild a
            // legacy collection as a side effect of a source-only removal.
            let previous = local_media::mirror::canonical_configured_roots(
                &current
                    .local_folders
                    .iter()
                    .map(PathBuf::from)
                    .collect::<Vec<_>>(),
            )?
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>();
            if roots.is_subset(&previous) && roots.len() < previous.len() {
                return Err("LOCAL_SOURCE_REMOVAL_PLAN_UNCONFIRMED".into());
            }
            Ok(None)
        }
        Err(_) => Err("LOCAL_SOURCE_REMOVAL_PLAN_UNCONFIRMED".into()),
    }
}

// A retirement updates only source IDs which no longer exist in the virtual
// library. There is no complete-generation construction or Full-plan fallback.
fn run_source_retirement_save(
    app: &AppHandle,
    current: &AppConfig,
    next: &AppConfig,
    sources: &local_media::mirror::RemovalConsentSources,
    diagnostics: &SettingsSaveDiagnostics,
    operation: &config_save_operation::Operation,
    uncertain: &Cell<bool>,
    authorization: Option<&QueueClearAuthorization>,
) -> Result<(), String> {
    let owner = app.state::<profile_lease::State>().lease()?;
    let audio_state = app.state::<AudioState>();
    let socket = audio_socket_for_removal_consent(&audio_state.0)?;
    if authorization.is_none() {
        early_removal_queue_consent(&audio_state.0, &socket, current, next, sources)?;
    }
    let plan = local_media::mirror::PureSourceRemoval {
        removed_ids: sources.removed_ids.clone(),
        remaining_ids: sources.remaining_ids.clone(),
        refresh_plan: local_media::mirror::ManagedRefreshPlan::Targeted {
            directories: sources.removed_ids.clone(),
            changed_files: 0,
        },
    };
    // Existing affected-queue admission keeps exact source/config/queue consent.
    // An unaffected Plex or paused logical queue needs no mapping to local URIs:
    // both logical and native structures are kept unchanged and rechecked.
    let mut confirmed = admit_confirmed_queue_removal(
        &audio_state.0,
        &socket,
        current,
        next,
        &plan,
        authorization,
    )?;
    let untouched = if confirmed.is_none() {
        if authorization.is_some() {
            return Err("LOCAL_SOURCE_REMOVAL_QUEUE_CONFIRMATION_STALE".into());
        }
        Some(admit_untouched_retirement_queue(
            &audio_state.0,
            &socket,
            &plan,
        )?)
    } else {
        None
    };
    let before = if let Some(confirmed) = &confirmed {
        confirmed.catalog_before.clone()
    } else {
        untouched
            .as_ref()
            .ok_or("LOCAL_SOURCE_REMOVAL_QUEUE_UNCONFIRMED")?
            .1
            .before_catalog
            .clone()
    };
    let expected = RemovalCatalogExpectation::from_before(&plan, before.clone())
        .ok_or("LOCAL_SOURCE_REMOVAL_CATALOG_UNCONFIRMED")?;
    let cancelled = || operation.shutdown_requested();
    recovery_fs::check(&cancelled)?;
    let captured = audio_state
        .0
        .lock()
        .map_err(|_| "Playback unavailable")?
        .get_queue();
    let cache = owner
        .root()
        .read("queue_cache.json", 16 * 1024 * 1024, &cancelled)?;
    recovery_set::validate_queue_capture(cache.as_deref(), &captured)?;
    diagnostics.strategy.set("retire_sources");
    operation.phase(config_save_operation::Phase::Removing);
    let coverage_token = app.state::<index_coverage::State>().begin()?;
    let started = Instant::now();
    let retirement = match source_retirement::prepare(
        &owner,
        current,
        next,
        before,
        &cancelled,
        &recovery_catalog::inspect,
    ) {
        Ok(tx) => tx,
        Err(error) => {
            if owner
                .root()
                .exists(source_retirement::PENDING)
                .unwrap_or(true)
            {
                uncertain.set(true);
                return Err(error_with_rollback(
                    error,
                    stop_supervisor(&app.state::<SupervisorState>().0),
                ));
            }
            return Err(error);
        }
    };
    diagnostics.stage("retirement_backup", started, "ok");
    let result = (|| -> Result<(), String> {
        if retirement.removed_ids() != plan.removed_ids || retirement.after() != expected.0 {
            return Err("LOCAL_SOURCE_REMOVAL_PLAN_CHANGED".into());
        }
        recovery_fs::check(&cancelled)?;
        if let Some(confirmed) = confirmed.as_mut() {
            clear_retirement_queue(confirmed, &audio_state.0, &retirement, &owner, &cancelled)?;
        }
        let expected_queue = if let Some(confirmed) = &confirmed {
            &confirmed.queue
        } else {
            &untouched
                .as_ref()
                .ok_or("LOCAL_SOURCE_REMOVAL_QUEUE_UNCONFIRMED")?
                .1
                .queue
        };
        if !removal_queue_before_publish(&socket, expected_queue)? {
            return Err("LOCAL_SOURCE_REMOVAL_QUEUE_CHANGED".into());
        }
        if AudioEngine::read_validated_local_catalog_at(&socket)? != retirement.before() {
            return Err("LOCAL_SOURCE_REMOVAL_CATALOG_CHANGED".into());
        }
        let started = Instant::now();
        retirement.publish(&owner, &cancelled, &|_| Ok(()))?;
        diagnostics.stage("retirement_publish", started, "ok");
        operation.phase(config_save_operation::Phase::Removing);
        request_refresh_and_inspect(
            &socket,
            &plan.refresh_plan,
            Some(diagnostics),
            Some(operation),
            || {
                if AudioEngine::read_validated_local_catalog_at(&socket)? != expected.0 {
                    return Err("LOCAL_SOURCE_REMOVAL_CATALOG_MISMATCH".into());
                }
                if !removal_queue_before_publish(&socket, expected_queue)? {
                    return Err("LOCAL_SOURCE_REMOVAL_QUEUE_CHANGED".into());
                }
                Ok(())
            },
        )?;
        recovery_fs::check(&cancelled)?;
        // The transaction slot excludes another writer; refuse an unexpected
        // memory change before exchanging the durable configuration.
        if *app
            .state::<ConfigState>()
            .0
            .lock()
            .map_err(|_| "Config unavailable")?
            != *current
        {
            return Err("LOCAL_SOURCE_REMOVAL_CONFIG_CHANGED".into());
        }
        retirement.commit(&owner, &cancelled, &recovery_catalog::inspect, &|_| Ok(()))?;
        adopt_retired_source_config(app, current, next)?;
        Ok(())
    })();
    if let Err(error) = result {
        uncertain.set(true);
        // No rollback of a live daemon's DB. Stop only the owned runtime and
        // retain the journal/queue fence for the explicit recovery protocol.
        if let Some(confirmed) = confirmed.as_mut() {
            if let Ok(mut audio) = audio_state.0.lock() {
                audio.retain_uncertain_queue_reservation(&mut confirmed.owner);
            }
        }
        let stopped = stop_supervisor(&app.state::<SupervisorState>().0);
        return Err(error_with_rollback(error, stopped));
    }
    if let Some(confirmed) = confirmed.as_mut() {
        confirmed.owner.release_after_confirmed_completion();
    }
    inherit_index_coverage(app, coverage_token, &next.local_folders);
    install_saved_folders_watcher(app, None, true);
    Ok(())
}

fn admit_untouched_retirement_queue(
    audio: &Mutex<AudioEngine>,
    socket: &str,
    plan: &local_media::mirror::PureSourceRemoval,
) -> Result<(audio::QueueStructureReservation, RemovalRefreshExpectation), String> {
    let (reservation, logical) = {
        let mut audio = audio.lock().map_err(|_| "Playback unavailable")?;
        let owner = audio
            .reserve_queue_structure()
            .ok_or("LOCAL_SOURCE_REMOVAL_QUEUE_UNCONFIRMED")?;
        (owner, audio.get_queue())
    };
    let queue = AudioEngine::capture_mpd_queue_structure(socket).map_err(|e| e.to_string())?;
    if queue_references_removed_sources(plan, &logical, &queue) {
        return Err("LOCAL_SOURCE_REMOVAL_QUEUE_CHANGED".into());
    }
    let before = AudioEngine::read_validated_local_catalog_at(socket)?;
    let catalog = RemovalCatalogExpectation::from_before(plan, before.clone())
        .ok_or("LOCAL_SOURCE_REMOVAL_CATALOG_UNCONFIRMED")?;
    if !removal_queue_before_publish(socket, &queue)? {
        return Err("LOCAL_SOURCE_REMOVAL_QUEUE_CHANGED".into());
    }
    Ok((
        reservation,
        RemovalRefreshExpectation {
            before_catalog: before,
            catalog,
            queue,
        },
    ))
}

fn clear_retirement_queue(
    confirmed: &mut ConfirmedQueueRemoval,
    audio: &Mutex<AudioEngine>,
    retirement: &source_retirement::Transaction,
    owner: &profile_lease::Lease,
    cancel: &dyn Fn() -> bool,
) -> Result<(), String> {
    recovery_fs::check(cancel)?;
    let (effect, socket) = {
        let mut audio = audio.lock().map_err(|_| "Playback unavailable")?;
        if let Some(captured) = &confirmed.logical_resume {
            let current = audio.capture_reserved_logical_queue(&confirmed.owner)?;
            if current.resume != captured.resume || current.tracks != captured.tracks {
                return Err("LOCAL_SOURCE_REMOVAL_QUEUE_CONFIRMATION_STALE".into());
            }
        }
        let socket = audio.local_album_socket_path();
        (
            audio.begin_reserved_queue_effect(&mut confirmed.owner)?,
            socket,
        )
    };
    if confirmed.logical_resume.is_some()
        && AudioEngine::capture_mpd_playback_snapshot(&socket)? != confirmed.playback
    {
        return Err("LOCAL_SOURCE_REMOVAL_QUEUE_CONFIRMATION_STALE".into());
    }
    retirement.validate_before_effect(owner, cancel)?;
    let (empty, bytes) = effect.clear_reserved_queue(&confirmed.queue)?;
    audio
        .lock()
        .map_err(|_| "Playback unavailable")?
        .apply_verified_reserved_queue(&confirmed.owner, Vec::new())?;
    confirmed.queue = empty;
    retirement.persist_queue_cache(owner, &bytes)
}

fn adopt_retired_source_config(
    app: &AppHandle,
    previous: &AppConfig,
    next: &AppConfig,
) -> Result<(), String> {
    let state = app.state::<ConfigState>();
    let plex_state = app.state::<PlexState>();
    let mut config = state.0.lock().map_err(|_| "Config unavailable")?;
    let mut plex = plex_state.0.lock().map_err(|_| "Plex unavailable")?;
    if *config != *previous || AppConfig::load()? != *next {
        return Err("LOCAL_SOURCE_REMOVAL_CONFIG_CHANGED".into());
    }
    // The journal already durably exchanged config.json; do not save it again.
    plex.update_config(next);
    *config = next.clone();
    app.state::<Arc<direct_playback::Gate>>()
        .commit_choice(next);
    Ok(())
}
fn run_experimental_local_folders_save_inner(
    app: &AppHandle,
    observed_config: &AppConfig,
    new_config: &AppConfig,
    diagnostics: &SettingsSaveDiagnostics,
    operation: &config_save_operation::Operation,
    uncertain: &Cell<bool>,
    queue_clear_authorization: Option<&QueueClearAuthorization>,
) -> Result<(), String> {
    let transaction_state = app.state::<ConfigTransactionState>();
    let profile_owner = app.state::<profile_lease::State>().lease()?;
    profile_owner.validate()?;
    // The operation owns the transaction slot from admission through durable
    // completion. Reacquiring begin() here would race shutdown or self-deadlock.
    if operation.shutdown_requested() { return Err(config_save_operation::INTERRUPTED.to_string()); }
    managed_save_intent::check_startup(&MpdSupervisor::sonante_config_dir())?;
    let current_config = app
        .state::<ConfigState>()
        .0
        .lock()
        .map_err(|error| format!("Falha ao acessar a configuração atual: {error}"))?
        .clone();
    if current_config != *observed_config {
        return Err(
            "A configuração mudou durante a preparação das pastas locais. Tente novamente."
                .to_string(),
        );
    }
    if !is_local_folders_only_change(&current_config, new_config) {
        return Err("A transação experimental aceita somente alteração de pastas locais.".to_string(),
        );
    }

    if let Some(sources)=retirement_consent_for_profile(&MpdSupervisor::library_dir(),&current_config,new_config)?{
        return run_source_retirement_save(app,&current_config,new_config,&sources,diagnostics,operation,uncertain,queue_clear_authorization,
        );
    }

    let live_path = MpdSupervisor::library_dir();
    let previous_sources = local_media::resolve_local_sources(&live_path, &current_config.local_folders)
        .map_err(|error| format!("A geração local anterior não pôde ser validada: {error}"))?;
    let staging_path = live_path.with_file_name("library.next");
    let roots = new_config
        .local_folders
        .iter()
        .map(PathBuf::from)
        .collect::<Vec<_>>();
    let removal_sources = if previous_sources.topology() == local_media::LocalLibraryTopology::Managed
        && local_media::mirror::read_manifest(&live_path)?.registry_id.is_some() {
        local_media::mirror::source_removal_consent(previous_sources.sources(), &roots)?
    } else { None };
    if queue_clear_authorization.is_none() {
        if let Some(sources) = &removal_sources {
            let socket = audio_socket_for_removal_consent(&app.state::<AudioState>().0)?;
            early_removal_queue_consent(&app.state::<AudioState>().0, &socket, &current_config, new_config, sources,
            )?;
        }
    }
    // A source removal retires existing watches after commit; it neither
    // enumerates surviving physical trees nor starts new recursive monitoring.
    let prepared_watch = if removal_sources.is_some() { None } else {
        Some(app.state::<LocalWatcherState>().prepare(roots.clone())?)
    };
    let generation_id = format!(
        "folders-save-{}-{}",
        std::process::id(),
        MIRROR_GENERATION_SEQUENCE.fetch_add(1, Ordering::Relaxed)
    );
    let preparation = local_media::mirror::prepare_managed_generation(
        &live_path,
        &staging_path,
        &roots,
        &generation_id,
    )?;
    let local_media::mirror::ManagedGenerationPreparation::Prepared(prepared) = preparation else {
        diagnostics.rejection.set("equivalent_generation");
        let result = persist_experimental_local_folders_config(app, &current_config, new_config).map_err(|error| {
            uncertain.set(matches!(&error, ConfigSaveError::AfterRenameUnconfirmed(_)));
            config_save_error_message(&error)
        });
        if result.is_ok() && !uncertain.get() {
            if let Ok(token)=app.state::<index_coverage::State>().begin(){inherit_index_coverage(app,token,&new_config.local_folders);}
        }
        return after_confirmed_local_folders_save(result, uncertain.get(), || {
            install_saved_folders_watcher(app, prepared_watch, removal_sources.is_some())});
    };

    if operation.shutdown_requested() {
        return Err(error_with_rollback(
            config_save_operation::INTERRUPTED.to_string(),
            local_media::mirror::cleanup_prepared_managed_generation(&prepared),
        ));
    }

    let (mut refresh_plan, mut removal_plan) =
        plan_saved_folders_refresh(&live_path, &prepared, diagnostics)?;

    let added_sources = match added_source_save_needs_targeted_refresh(
        &previous_sources,
        &prepared,
        &refresh_plan) {
        Ok(added) => added,
        Err(_) => {
            diagnostics.strategy.set("rejected_before_publish");
            return Err(reject_added_source_save_with_cleanup(ADDED_SOURCE_FULL_RESCAN_REQUIRED, || local_media::mirror::cleanup_prepared_managed_generation(&prepared)
            ,
                ));
        }
    };
    diagnostics.strategy.set(match refresh_plan {
        local_media::mirror::ManagedRefreshPlan::MetadataOnly => "metadata",
        local_media::mirror::ManagedRefreshPlan::Targeted { .. } => "update_targeted",
        local_media::mirror::ManagedRefreshPlan::Full => "rescan",
    });

    let audio_state = app.state::<AudioState>();
    let socket_path = audio_state
        .0
        .lock()
        .map_err(|error| format!("Falha ao acessar a biblioteca local: {error}"))?
        .local_album_socket_path();
    if matches!(refresh_plan, local_media::mirror::ManagedRefreshPlan::Targeted { .. }) {
        let started = Instant::now();
        operation.phase(config_save_operation::Phase::Indexing);
        let completion = match AudioEngine::wait_for_managed_mpd_update(
            &socket_path, None, MANUAL_RESCAN_POLL_INTERVAL, || operation.shutdown_requested(),
        ) {
            Ok(completion) => completion,
            Err(()) => {
                return Err(error_with_rollback(
                config_save_operation::INTERRUPTED.to_string(),
                local_media::mirror::cleanup_prepared_managed_generation(&prepared),
            ))}
        };
        diagnostics.stage("pre_update_idle_wait", started, refresh_completion_code(&completion),
        );
        match completion {
            MpdRefreshCompletion::Completed => {}
            completion => {
                return Err(error_with_rollback(
                    format!(
                        "Falha ao aguardar o refresh MPD antes de adicionar fontes: {}",
                        describe_refresh_failure(completion)
                    ),
                    local_media::mirror::cleanup_prepared_managed_generation(&prepared),
                ))
            }
        }
    }
    if operation.shutdown_requested() {
        return Err(error_with_rollback(
            config_save_operation::INTERRUPTED.to_string(),
            local_media::mirror::cleanup_prepared_managed_generation(&prepared),
        ));
    }
    // Reserve the proven unaffected queue structure through publication
    // and catalog validation, without holding AudioState during I/O or job waits.
    // Release at the same boundary BEFORE commit or recovery.
    let mut confirmed_removal = None;
    let removal_guard = match removal_plan.as_ref() {
        Some(plan) => match admit_removal_refresh(&audio_state.0, &socket_path, plan) {
            Ok(Some(guard)) => Some(guard),
            Ok(None) => {
                match admit_confirmed_queue_removal(
                    &audio_state.0,
                    &socket_path,
                    &current_config,
                    new_config,
                    plan,
                    queue_clear_authorization,
                ) {
                    Ok(Some(confirmed)) => confirmed_removal = Some(confirmed),
                    Ok(None) => {
                        removal_plan = None;
                        refresh_plan = local_media::mirror::ManagedRefreshPlan::Full;
                        diagnostics.rejection.set("removal_queue_or_catalog_unsafe");
                        diagnostics.strategy.set("rescan");
                    }
                    Err(error) => {
                        return Err(error_with_rollback(
                            error,
                            local_media::mirror::cleanup_prepared_managed_generation(&prepared),
                        ))
                    }
                }
                None
            }
            Err(error) => {
                return Err(error_with_rollback(error,
                local_media::mirror::cleanup_prepared_managed_generation(&prepared),
                ))
            }
        },
        None => None,
    };
    if queue_clear_authorization.is_some() && removal_plan.is_none() {
        return Err(error_with_rollback(
            "LOCAL_SOURCE_REMOVAL_QUEUE_CONFIRMATION_STALE".into(),
            local_media::mirror::cleanup_prepared_managed_generation(&prepared),
        ));
    }
    let coverage_token = app.state::<index_coverage::State>().begin()?;
    let coverage_check = if refresh_plan == local_media::mirror::ManagedRefreshPlan::MetadataOnly { None } else {
        let before = confirmed_removal.as_ref().map(|c| c.catalog_before.clone())
            .or_else(|| {
                removal_guard.as_ref().map(|(_,proof)|proof.before_catalog.clone())});
        Some(prepare_index_check(&socket_path, prepared.coverage.clone(), previous_sources.sources().keys().cloned().collect(),
            || operation.shutdown_requested(), before,
            ).map_err(|error|{
                error_with_rollback(error, local_media::mirror::cleanup_prepared_managed_generation(&prepared),
                )
            })?,
        )
    };
    let coverage_report = std::cell::RefCell::new(None);
    let coverage_catalog = std::cell::RefCell::new(None);
    let queue_capture = (|| -> Result<(), String> {
        let queue_tracks = audio_state.0
            .lock().map_err(|_|"LIBRARY_RECOVERY_QUEUE_UNPROVEN")?.durable_queue_tracks();
        let queue_cache = profile_owner.root().read("queue_cache.json",16*1024*1024,&||{
                    operation.shutdown_requested()})?;
        recovery_set::validate_queue_capture(queue_cache.as_deref(),&queue_tracks)
    })();
    queue_capture.map_err(|error|{
        error_with_rollback(error,local_media::mirror::cleanup_prepared_managed_generation(&prepared),
        )
    })?;
    let mut intent = match &confirmed_removal {
        Some(confirmed) => managed_save_intent::SaveIntent::create_with_queue_backup(
            &MpdSupervisor::sonante_config_dir(),
            &current_config,
            new_config,
            &prepared,
            &confirmed.backup,
        ),
        None => managed_save_intent::SaveIntent::create(
            &MpdSupervisor::sonante_config_dir(),
            &current_config,
            new_config,
            &prepared,
        ),
    }?;
    let prior_catalog = coverage_check.as_ref().map(|check|check.previous_records());
    if let Err(error)=recovery_set::capture_before(&profile_owner,prior_catalog.as_ref(),&||operation.shutdown_requested(),&recovery_catalog::inspect,
    ){
        return Err(error_with_rollback(error,intent.abort_unpublished(&prepared),
        ));
    }
    if let Some(confirmed) = confirmed_removal.as_mut() {
        // Arm before any destructive effect; panic/early return keeps the fence.
        clear_confirmed_removal_queue(
            confirmed,
            &audio_state.0,
            &mut intent,
            operation,
        )?;
    }
    // Capture only descriptors/metadata before publication. No image bytes are
    // read until the exact generation and its source identities are revalidated.
    let pending_preview_artwork = if added_sources
        && previous_sources.topology() == local_media::LocalLibraryTopology::Managed
    {
        match &refresh_plan {
            local_media::mirror::ManagedRefreshPlan::Targeted { directories, .. } => {
                local_import_artwork::ArtworkScope::new(&staging_path, &prepared.manifest, directories,
                )
            }
            _ => None,
        }
    } else {
        None
    };
    let started = Instant::now();
    let publication_result = if let Some(plan) = &removal_plan {
        intent.publish_removal(&prepared, plan)
    } else if added_sources {
        intent.publish(&prepared, Some(&refresh_plan))
    } else {
        intent.publish(&prepared, None)
    };
    diagnostics.stage(
        "mirror_publish",
        started,
        if publication_result.is_ok() { "ok" } else { "error" },
    );
    let publication = match publication_result {
        Ok(publication) => publication,
        Err(error) => {
            if added_sources {
                diagnostics.strategy.set("rejected_before_publish");
            }
            if error == local_media::mirror::TARGETED_ADDITION_PLAN_CHANGED {
                diagnostics.rejection.set("plan_changed_before_publish");
            }
            // An intent exists now: preserve both generations even if publication
            // was refused. Startup must not infer recovery from this error text.
            return Err(format!(
                "{error}; {}: intenção e staging preservadas.",
                managed_save_intent::BLOCKED,
            ));
        }
    };
    let Some(previous_kind) = publication.previous_kind() else {
        if confirmed_removal.is_some() {
            return Err("LOCAL_SOURCE_REMOVAL_PREVIOUS_GENERATION_UNCONFIRMED: intenção e gerações preservadas.".into());
        }
        let original =
            "A alteração de pastas locais perdeu a geração anterior durante a publicação."
                .to_string();
        let started = Instant::now();
        let rollback = publication.rollback();
        diagnostics.stage(
            "mirror_rollback",
            started,
            if rollback.is_ok() { "ok" } else { "error" },
        );
        let rollback = rollback.and_then(|_| publication.cleanup_rejected_after_rollback());
        return Err(error_with_rollback(original, rollback));
    };
    let supervisor_state = app.state::<SupervisorState>();
    let recovery_validated = Cell::new(false);
    let completed = Cell::new(None);
    let managed_plan = if previous_kind == local_media::mirror::ManagedMirrorPreviousKind::Legacy {
        &local_media::mirror::ManagedRefreshPlan::Full
    } else { &refresh_plan };
    if added_sources {
        if let local_media::mirror::ManagedRefreshPlan::Targeted { directories, .. } = managed_plan {
            if operation.enable_addition_preview(&socket_path, directories).is_err() {
                // Preview limits never change the admitted Save transaction.
                eprintln!("[MirrorSave] provisional_preview=unavailable");
            } else {
                operation.enable_preview_artwork(pending_preview_artwork.and_then(|scope| {
                    scope.published_at(&live_path, publication.preview_generation_identity())
                }));
            }
        }
    }
    let mut playback_window = AdditionPlaybackWindow::new(&transaction_state.addition_playback, &audio_state.0, operation,
    );
    if added_sources && removal_plan.is_none()
        && previous_kind != local_media::mirror::ManagedMirrorPreviousKind::Legacy
        && matches!(managed_plan, local_media::mirror::ManagedRefreshPlan::Targeted { .. }) {
        if playback_window.open(&previous_sources, coverage_check.as_ref(), &live_path, &socket_path, &supervisor_state.0,
            ).is_err() {
            // Optional concurrency must not change Save admission or recovery.
            playback_window.close()?;
            eprintln!("[Audio] Confirmed playback unavailable during addition; waiting for completion.");
        }
    }
    let refresh_result = request_refresh_and_inspect(&socket_path, managed_plan, Some(diagnostics), Some(operation), || {
        playback_window.close()?;
        let check = coverage_check.as_ref().ok_or(index_coverage::INVALID)?;
        let (report, catalog) = check.finish_at(&socket_path, &live_path)?;
        let expected = removal_guard.as_ref().map(|(_,proof)|proof);
        if let Some(expected) = expected {
            if catalog.records != expected.catalog.0 { return Err("LOCAL_SOURCE_REMOVAL_CATALOG_MISMATCH".into()); }
            if AudioEngine::capture_mpd_queue_structure(&socket_path).map_err(|e|e.to_string())? != expected.queue { return Err("LOCAL_SOURCE_REMOVAL_QUEUE_CHANGED".into()); }
        } else if let Some(confirmed) = confirmed_removal.as_ref() {
            if catalog.records != confirmed.catalog_after.0 { return Err("LOCAL_SOURCE_REMOVAL_CATALOG_MISMATCH".into()); }
            if AudioEngine::capture_mpd_queue_structure(&socket_path).map_err(|e|e.to_string())? != confirmed.queue { return Err("LOCAL_SOURCE_REMOVAL_QUEUE_CHANGED".into()); }
        }
        *coverage_catalog.borrow_mut() = Some(catalog.records.clone());
        *coverage_report.borrow_mut() = Some(report);
        Ok(())
    },
    );
    // Failure to drain is a hard fence: preserve intent/generations, never stop,
    // roll back or commit while an admitted effect could still run.
    if let Err(primary) = &refresh_result {
        playback_window.abort().map_err(|cleanup| format!("{primary}; {cleanup}"))?;
    } else { playback_window.close()?; }
    drop(removal_guard);
    let refresh_result = if confirmed_removal.is_some() {
        refresh_result.and_then(|_| intent.check_queue_cache_completion())
    } else {
        refresh_result
    };
    // A published generation with a pending/unaudited catalog cannot be
    // rolled back or cleaned as though it were recovered. Keep the intent
    // and both generations; coordinated shutdown stops the owned MPD later.
    check_managed_save_shutdown(operation)?;
    let mut refresh_result = Some(refresh_result);
    let destructive = confirmed_removal.is_some();
    let original_snapshot = confirmed_removal
        .as_ref()
        .map(|confirmed| confirmed.playback.clone());
    let mut analyzer_recovery = RescanAnalyzerSuspension::new(app);
    let config_persistence_failed = Cell::new(false);
    let prepared_database = std::cell::RefCell::new(None::<recovery_set::PreparedDatabase>);
    let result = complete_published_mirror_refresh(
        || {
            refresh_result.take().unwrap_or_else(|| Err("Refresh já consumido.".to_string()))?;
            // A validator refusal is a pre-commit refresh failure. Recover the
            // previous library before changing config, rather than declaring
            // config persistence uncertain solely because a validator failed.
            let proof = recovery_set::prepare_database(&profile_owner, coverage_catalog.borrow().as_ref(),
                &||operation.shutdown_requested(), &recovery_catalog::inspect,
            )?;
            *prepared_database.borrow_mut() = Some(proof);
            Ok(())
        },
        || match &original_snapshot {
            Some(snapshot) => Ok(snapshot.clone()),
            None => AudioEngine::capture_mpd_playback_snapshot(&socket_path),
        },
        || {
            let started = Instant::now();
            analyzer_recovery.suspend()?;
            let result = stop_supervisor(&supervisor_state.0);
            diagnostics.stage("stop", started, if result.is_ok() { "ok" } else { "error" });
            diagnostics.mpd_last_confirmed.set(if result.is_ok() {
                "stopped"
            } else {
                "unknown_after_stop_error"
            });
            result
        },
        || {
            let started = Instant::now();
            let result = publication.rollback();
            diagnostics.stage(
                "mirror_rollback",
                started,
                if result.is_ok() { "ok" } else { "error" },
            );
            result
        },
        |snapshot| {
            if let Some(confirmed) = confirmed_removal.as_mut() {
                audio_state
                    .0
                    .lock()
                    .map_err(|_| "Estado de áudio indisponível na recuperação.")?
                    .begin_reserved_queue_effect(&mut confirmed.owner)?;
            }
            let result = restore_previous_after_manual_rescan(
                &transaction_state,
                &supervisor_state.0,
                &current_config,
                &socket_path,
                app.state::<Arc<direct_playback::Gate>>().inner().as_ref(),
                snapshot,
                previous_kind,
                Some(diagnostics),
            );
            let result = result.and_then(|outcome| {
                let outcome = covered_index_recovery(outcome, coverage_check.as_ref(), &socket_path)?;
                if let (RestorePreviousOutcome::Restored, Some(confirmed)) =
                    (&outcome, confirmed_removal.as_mut())
                {
                    confirm_removed_queue_recovery(
                        confirmed,
                        &audio_state.0,
                        &socket_path,
                        &mut intent,
                        is_shared_output(&current_config),
                    )?;
                }
                Ok(outcome)
            });
            recovery_validated.set(matches!(&result, Ok(RestorePreviousOutcome::Restored)));
            result
        },
        || {
            if destructive {
                require_confirmed_queue_recovery_for_cleanup(
                    recovery_validated.get(),
                    config_persistence_failed.get(),
                )?;
            }
            publication.cleanup_rejected_after_rollback()?;
            if recovery_validated.get() {
                completed.set(Some(managed_save_intent::Completed::Recovered));
            }
            Ok(())
        },
        || {
            let result = (|| {
                let proof = prepared_database.borrow();
                let proof = proof.as_ref().ok_or_else(|| {
                    ConfigSaveError::BeforeRename("LIBRARY_RECOVERY_DATABASE_UNCONFIRMED".into())})?;
                proof.validate_current(&profile_owner, &||operation.shutdown_requested()).map_err(ConfigSaveError::BeforeRename)?;
                persist_experimental_local_folders_config(app, &current_config, new_config)?;
                // Keep confirm_next's complete profile/config/generation/scope
                // checks; reuse only the exact already validated DB contents.
                recovery_set::confirm_next(&profile_owner, coverage_catalog.borrow().as_ref(), &||operation.shutdown_requested(),
                    &|bytes, cancel|{
                        proof.validate_bytes(&profile_owner.root().id(), bytes, cancel)},
                )
                    .map_err(ConfigSaveError::AfterRenameUnconfirmed)
            })();
            if result.is_err() {
                config_persistence_failed.set(true);
            }
            result
        },
        || {
            publication.cleanup_previous()?;
            completed.set(Some(managed_save_intent::Completed::Committed));
            Ok(())
        },
    );
    analyzer_recovery.confirmed = recovery_validated.get();
    let (mut result, mut unconfirmed) = intent.conclude_transaction(result, completed.get());
    if !unconfirmed {
        let validate = |bytes: &[u8], cancel: &dyn Fn() -> bool| {
            if matches!(completed.get(), Some(managed_save_intent::Completed::Committed)) {
                let proof = prepared_database.borrow();
                proof.as_ref().ok_or("LIBRARY_RECOVERY_DATABASE_UNCONFIRMED".to_string())?
                    .validate_bytes(&profile_owner.root().id(), bytes, cancel)
            } else {
                // Recovery validates the previous database, never the rejected one.
                recovery_catalog::inspect(bytes, cancel)
            }
        };
        if let Err(error)=recovery_set::finish_save(&profile_owner,&||operation.shutdown_requested(),&validate,
        ){
            result=Err(format!("{error}; {}: conclusão do conjunto de recuperação pendente.",managed_save_intent::BLOCKED));unconfirmed=true;
        }
    }
    uncertain.set(unconfirmed);
    if let Some(confirmed) = confirmed_removal.as_mut() {
        if unconfirmed {
            match audio_state.0.lock() {
                Ok(mut audio) => audio.retain_uncertain_queue_reservation(&mut confirmed.owner),
                Err(_) => eprintln!("[SettingsSave] queue_recovery=unconfirmed audio_state=unavailable reservation=retained"),
            }
        } else {
            confirmed.owner.release_after_confirmed_completion();
        }
    }
    if result.is_ok() && !unconfirmed {
        if let Some(report) = coverage_report.into_inner() {
            operation.coverage(report.clone());
            publish_index_coverage(app, coverage_token, &new_config.local_folders, report);
        } else { inherit_index_coverage(app,coverage_token,&new_config.local_folders); }
    }
    after_confirmed_local_folders_save(result, unconfirmed, || {
        install_saved_folders_watcher(app, prepared_watch, removal_sources.is_some())})
}

/// Owns the addition-only permission; every return/panic revokes it. No
/// Coordinator/Audio/Supervisor mutex is held while draining admitted effects.
struct AdditionPlaybackWindow<'a> {
    gate: &'a initial_plex_playback::Gate,
    audio: &'a Mutex<AudioEngine>,
    operation: &'a config_save_operation::Operation,
    opened: bool,
}
impl<'a> AdditionPlaybackWindow<'a> {
    fn new(gate: &'a initial_plex_playback::Gate, audio: &'a Mutex<AudioEngine>, operation: &'a config_save_operation::Operation,
    ) -> Self {
        Self { gate, audio, operation, opened: false ,
        }
    }
    fn open(&mut self, previous: &local_media::ResolvedLocalSources, check: Option<&index_coverage::Check>,
        library: &Path, socket: &str, supervisor: &Mutex<MpdSupervisor>,
    ) -> Result<(), String> {
        let scope = initial_plex_playback::Addition::capture(library, previous.sources(), check.ok_or(index_coverage::INVALID)?.previous_records(),
        )?;
        let pid = supervisor.lock().map_err(|_| "MPD unavailable")?.observed_process_pid().ok_or("MPD unavailable")?;
        let mut audio = self.audio.lock().map_err(|_| "Playback unavailable")?;
        audio.ensure_queue_coherent()?;
        if audio.startup_queue_pending() { return Err("PLAYBACK_QUEUE_UNCERTAIN".into()); }
        let queue = AudioEngine::capture_mpd_queue_structure(socket).map_err(|_| "PLAYBACK_QUEUE_UNCERTAIN")?;
        let uris = queue.entries.into_iter().map(|entry| entry.uri).collect::<Vec<_>>();
        scope.verify_queue(&audio.get_queue(), &uris)?;
        AudioEngine::send_owned_command_to_socket(socket, pid, "status")?;
        self.gate.publish_addition(self.operation.id().into(), socket.into(), pid, uris, scope)?;
        self.opened = true;
        audio.invalidate_playback_intents();
        drop(audio);
        self.operation.addition_playback(true)
    }
    fn close(&mut self) -> Result<(), String> { self.finish(false) }
    fn abort(&mut self) -> Result<(), String> { self.finish(true) }
    fn finish(&mut self, failed: bool) -> Result<(), String> {
        if !self.opened { return Ok(()); }
        let admission = if self.operation.shutdown_requested() { Ok(()) } else { self.operation.addition_playback(false) };
        if failed { self.gate.invalidate(); self.gate.drain()?; } else { self.gate.retire()?; }
        let mut audio = self.audio.lock().map_err(|_| "Playback unavailable")?;
        audio.invalidate_playback_intents();
        // A partial command or failed cache write must never reach commit or
        // silently restore the pre-intervention cache. Preserve recovery state.
        audio.ensure_queue_persisted()?;
        self.opened = false;
        admission
    }
}
impl Drop for AdditionPlaybackWindow<'_> {
    fn drop(&mut self) {
        if self.abort().is_err() { eprintln!("[Audio] Addition playback revocation unconfirmed; Save remains blocked."); }
    }
}

fn is_finishing_first_run(current_config: &AppConfig, new_config: &AppConfig) -> bool {
    current_config.first_run && !new_config.first_run
}

fn should_prepare_device_switch(audio_hw_changed: bool, finishing_first_run: bool) -> bool {
    audio_hw_changed && !finishing_first_run
}

fn should_exit_application_on_window_close(window_label: &str) -> bool {
    window_label == MAIN_WINDOW_LABEL
}

#[tauri::command]
fn claim_audio_analyzer_host(
    host: String,
    session_id: String,
    window: Window,
    app: AppHandle,
    analyzer_state: State<AnalyzerState>,
) -> Result<analyzer::AnalyzerOwner, String> {
    if window.label() != "main"
        || !analyzer::authorized_analyzer_host(&host)
        || app.get_webview_window(&host).is_none()
    {
        return Err("Transferência do analyzer não autorizada.".into());
    }
    let mut analyzer = analyzer_state
        .0
        .lock()
        .map_err(|e| format!("Falha ao acessar o analyzer: {}", e))?;
    if app.get_webview_window(&host).is_none() {
        return Err("Host do analyzer fechado.".into());
    }
    analyzer.claim_for_host(&host, session_id, &app)
}

#[tauri::command]
fn release_audio_analyzer_host(
    session_id: String,
    generation: u64,
    window: Window,
    app: AppHandle,
    analyzer_state: State<AnalyzerState>,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("Revogação do analyzer não autorizada.".into());
    }
    analyzer_state
        .0
        .lock()
        .map_err(|e| format!("Falha ao acessar o analyzer: {}", e))?
        .release_owner(&session_id, generation, &app)
}

#[tauri::command]
fn start_audio_analyzer(
    session_id: String,
    generation: u64,
    lease_id: String,
    window: Window,
    app: AppHandle,
    analyzer_state: State<AnalyzerState>,
) -> Result<(), String> {
    if !analyzer::authorized_analyzer_host(window.label())
        || app.get_webview_window(window.label()).is_none()
    {
        return Err("Host do analyzer não autorizado ou fechado.".into());
    }
    let config_state = app.state::<ConfigState>();
    let config = config_state.0
        .lock().map_err(|_| "ANALYZER_MODE_UNAVAILABLE")?;
    drop(config);
    let mut analyzer = analyzer_state
        .0
        .lock()
        .map_err(|e| format!("Falha ao acessar o analyzer: {}", e))?;
    if app.get_webview_window(window.label()).is_none() {
        return Err("Host do analyzer fechado.".into());
    }
    analyzer.start_for_host(window.label(), &session_id, generation, lease_id, app)
}

#[tauri::command]
fn stop_audio_analyzer(
    session_id: String,
    generation: u64,
    lease_id: String,
    window: Window,
    app: AppHandle,
    analyzer_state: State<AnalyzerState>,
) -> Result<(), String> {
    if !analyzer::authorized_analyzer_host(window.label()) {
        return Err("Host do analyzer não autorizado.".into());
    }
    analyzer_state
        .0
        .lock()
        .map_err(|e| format!("Falha ao acessar o analyzer: {}", e))?
        .stop_for_host(window.label(), &session_id, generation, &lease_id, &app)
}

#[derive(Debug, Clone, Serialize)]
pub struct MpdStatusSnapshot {
    pub manual_check_playback: bool,
    pub manual_check_artwork: bool,
    pub(crate) startup_playback: direct_playback::StartupPlayback,
    pub(crate) startup_queue: &'static str,
    /// "preserved": the previous queue could not be restored; a copy of its data was kept.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) queue_cache_notice: Option<&'static str>,
    pub health: MpdHealth,
    pub playback: Option<PlaybackStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) output_observation: Option<alsa_observation::Observation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) engine_evidence: Option<mpd_engine::EngineEvidence>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) bit_perfect: Option<bit_perfect::Badge>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) bit_perfect_port: Option<bit_perfect::PortNotice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) shared_dsp: Option<shared_dsp::Snapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) audio_route: Option<crate::audio_route::AudioRouteProjection>,
}

impl ConfigTransactionState {
    fn new() -> Self {
        let operations = Arc::new(config_save_operation::Coordinator::new());
        let manual_check_playback = operations.manual_check_playback.clone();
        Self {
            operations,
            initial_plex: initial_plex_playback::Gate::default(),
            addition_playback: initial_plex_playback::Gate::default(),
            manual_check_playback,
            startup_config_read_gate: Mutex::new(false),
            source_mirror_cache: source_availability::MirrorReadCache::default(),
            restart_gate: Mutex::new(()),
            preparation: managed_preparation::ManagedPreparationCoordinator::new(),
            lifecycle: AtomicU8::new(0),
            shutdown_attempt: Arc::new(shutdown_attempt::State::default()),
        }
    }

    fn begin(&self) -> Result<config_save_operation::Transaction<'_>, String> {
        self.operations.begin()
    }

    fn begin_audio_transition(
        &self,
        requested: crate::audio_route::AudioRoute,
        kind: config_save_operation::AudioTransitionKind,
        before: impl FnOnce() -> Result<(), String>,
    ) -> Result<(
        config_save_operation::Transaction<'_>,
        config_save_operation::AudioTransitionHandle,
    ), String,
    > {
        let mut transaction = self.operations.begin()?;
        before()?;
        let generation = transaction.begin_audio_transition(requested, kind)?;
        Ok((transaction, self.operations.audio_transition_handle(generation),
        ))
    }

    fn audio_transition_snapshot(
        &self) -> Option<config_save_operation::AudioTransitionSnapshot> {
        self.operations.audio_transition_snapshot().ok().flatten()
    }

    fn lock_startup_config_reads(
        &self,
        mode: ManagedMirrorRefreshMode,
    ) -> Result<Option<StartupConfigReadGuard<'_>>, String> {
        if !matches!(mode, ManagedMirrorRefreshMode::Startup | ManagedMirrorRefreshMode::Check) {
            return Ok(None);
        }
        let admission = self
            .startup_config_read_gate
            .lock()
            .map_err(|_| "Controle de leitura da configuração indisponível.".to_string())?;
        if *admission {
            return Err(config_save_operation::BUSY.to_string());
        }
        Ok(Some(StartupConfigReadGuard {
            state: &self.startup_config_read_gate,
            admission: Some(admission),
        }))
    }

    fn shutdown_requested(&self) -> bool {
        self.lifecycle.load(Ordering::SeqCst) & SHUTDOWN_REQUESTED != 0
    }

    fn request_shutdown(&self) {
        self.preparation.begin_shutdown_with(|| {
            self.operations.request_shutdown(|| {
                self.lifecycle.fetch_or(SHUTDOWN_REQUESTED, Ordering::SeqCst);
                self.initial_plex.invalidate();
                self.addition_playback.invalidate();
            });
        });
    }

    fn begin_effective_shutdown(&self) {
        let _restart_gate = self
            .restart_gate
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.lifecycle.fetch_or(SHUTDOWN_STARTED, Ordering::SeqCst);
    }

    fn shutdown_started(&self) -> bool {
        self.lifecycle.load(Ordering::SeqCst) & SHUTDOWN_STARTED != 0
    }

    #[cfg(test)]
    fn start_shutdown_worker(&self)->bool {
        self.shutdown_attempt.start(shutdown_attempt::Intent{code:0,restart:false,
            }).is_some()
    }
    fn wait_for_active_transaction(&self) -> config_save_operation::Transaction<'_> {
        self.operations.wait_for_idle()
    }

    fn try_begin_restart(&self) -> Option<RestartPermit<'_>> {
        let guard = self
            .restart_gate
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if self.shutdown_requested() || self.shutdown_started() {
            None
        } else {
            Some(RestartPermit { _guard: guard })
        }
    }

    fn shutdown_complete(&self) -> bool { self.shutdown_attempt.complete() }

}

#[tauri::command]
async fn get_playback_status(app: AppHandle, diagnostic_id: Option<u64>,
) -> Result<PlaybackStatus, String> {
    let diagnostic = diagnostics::DevSpan::ipc("health.legacy", diagnostic_id);
    diagnostic.phase("executor.queued");
    tauri::async_runtime::spawn_blocking(move || {
        let mut diagnostic = diagnostic;
        let result = (|| {
            let shared_before = app.state::<SupervisorState>().0
                .lock().map_err(|_| "Controle de volume indisponível.")?.shared_mute_context();
            let before = app.state::<SupervisorState>().0
                .lock().map_err(|_| "Controle de volume indisponível.")?.volume_context();
            diagnostic.phase("wait.audio");
            let audio = app.state::<AudioState>();
            let mut audio = audio.0
                .lock().map_err(|_| "Estado de reprodução indisponível.".to_string())?;
            diagnostic.phase("mpd.status");
            let mut playback = audio.get_telemetry_status_with_recovery()?;
            drop(audio);
            diagnostic.phase("wait.supervisor");
            let supervisor = app.state::<SupervisorState>();
            let supervisor = supervisor.0
                .lock().map_err(|_| "Controle de volume indisponível.".to_string())?;
            diagnostic.phase("volume.backend");
            let after = supervisor.volume_context();
            drop(supervisor);
            diagnostic.phase("volume.read");
            apply_volume_context(&mut playback, &before, &after);
            attach_shared_mute(&mut playback,&app.state::<SupervisorState>().0,shared_before,
            )?;
            playback.sound_delay_ms = app.state::<SupervisorState>().0.lock().map(|supervisor| supervisor.sound_delay_ms()).unwrap_or(0);
            listening_history::observe(&app, &playback);
            upnp_bridge::publish(&app, &playback, true);
            Ok(playback)
        })();
        diagnostic.result(&result);
        result
    }).await.map_err(|_| "Consulta de reprodução indisponível.".to_string())?
}

#[tauri::command]
async fn get_mpd_status_snapshot(app: AppHandle, diagnostic_id: Option<u64>,
) -> Result<MpdStatusSnapshot, String> {
    let diagnostic = diagnostics::DevSpan::ipc("health.snapshot", diagnostic_id);
    diagnostic.phase("executor.queued");
    let route_snapshot_generation = next_audio_route_snapshot_generation();
    tauri::async_runtime::spawn_blocking(move || {
        let mut diagnostic = diagnostic;
        let gate = app.state::<Arc<direct_playback::Gate>>();
        let startup = gate.startup();
        let before = output_observation_context(&app);
        let result = collect_mpd_status_snapshot_with_diagnostic(
            &app.state::<SupervisorState>().0, &app.state::<AudioState>().0, &diagnostic,
        )
            .map(|mut snapshot| {
                snapshot.startup_playback = startup;
                snapshot.startup_queue = app.state::<AudioState>().0.lock()
                    .map(|audio| audio.startup_queue_status()).unwrap_or("failed");
                snapshot.manual_check_playback = app.state::<ConfigTransactionState>().manual_check_playback.active();
                snapshot.manual_check_artwork = app.state::<ConfigTransactionState>().manual_check_playback.artwork_ready();
                let playing = snapshot.health == MpdHealth::Available
                    && snapshot.playback.as_ref().is_some_and(|p| p.state == "play" && p.snapshot_consistent);
                snapshot.output_observation = Some(alsa_observation::sample(playing, before.clone(),
                    || output_observation_context(&app), alsa_observation::observe,
            ));
                if playing && matches!(snapshot.output_observation, Some(alsa_observation::Observation::Observed { .. })) {
                    if let Some(context) = before.as_ref().filter(|c| !c.shared) {
                        let socket = {
                            let audio = app.state::<AudioState>();
                            audio.0
                            .try_lock().ok().map(|audio| audio.local_album_socket_path())
                        };
                        let context_valid = output_observation_context(&app).as_ref() == Some(context);
                        // Only DSD needs an additional negotiated-transport query. It is
                        // read-only, bounded and uses this snapshot, without another timer.
                        let transport = if context_valid && snapshot.playback.as_ref().is_some_and(|p| {
                            p.audio_format.starts_with("dsd") || p.audio_format.contains(":dsd:")}) {
                            socket.as_ref().and_then(|socket| {
                            signal_processing::read_output_transport(Path::new(socket), context.pid)})
                        } else { None };
                        if !context_valid || output_observation_context(&app).as_ref() != Some(context) {
                            snapshot.output_observation = Some(alsa_observation::Observation::unverified(alsa_observation::Reason::Changed,
                            ));
                            if let Some(playback) = snapshot.playback.as_mut() { playback.processing = None; }
                        } else if let Some(processing) = snapshot.playback.as_mut().and_then(|p| p.processing.as_mut()) {
                            processing.transport = transport;
                        }
                    }
                }
                if snapshot.playback.as_ref().is_some_and(|p| !p.snapshot_consistent) {
                    snapshot.output_observation = Some(alsa_observation::Observation::unverified(alsa_observation::Reason::Changed,
                ));
                }
                if let Some(dsp) = app.try_state::<shared_dsp::State>() {
                    dsp.observe_playing(playing);
                    let mut state=dsp.snapshot();
                    state.in_path=app.state::<SupervisorState>().0
                    .try_lock().ok().map(|s|s.shared_eq_pipe().is_some());
                    if state.in_path==Some(true)&&state.phase==shared_dsp::Phase::Off {state.phase=if state.error.is_some(){shared_dsp::Phase::Error}else{shared_dsp::Phase::Stopping};}
                    snapshot.shared_dsp = Some(state);
                }
                // Build provenance only: reuse the owned process/route context,
                // without hashing, filesystem reads or extra MPD commands.
                snapshot.engine_evidence = mpd_engine::sample_evidence(
                    playing && matches!(snapshot.output_observation, Some(alsa_observation::Observation::Observed { .. })),
                    before.as_ref(),
                    || output_observation_context(&app),
                    |context| {
                        let supervisor = app.state::<SupervisorState>();
                        let evidence = supervisor.0
                        .try_lock().ok().and_then(|s| s.engine_evidence_for_pid(context.pid));
                        evidence
                    },
                );
                match sample_bit_perfect(&app, before.as_ref(), &snapshot) {
                    Some(bit_perfect::Outcome::Badge(badge)) => snapshot.bit_perfect = Some(badge),
                    Some(bit_perfect::Outcome::OtherPort(notice)) => snapshot.bit_perfect_port = Some(notice),
                    None => {}
                }
                if let Some(playback) = &snapshot.playback { listening_history::observe(&app, playback); upnp_bridge::publish(&app, playback, true); }
                snapshot.audio_route = Some(project_linux_audio_route(
                    &app,
                    &snapshot,
                    route_snapshot_generation,
                ));
                snapshot
            });
        if let Some(inhibition) = app.try_state::<energy_inhibition::EnergyInhibitionState>() {
            let (health_available, playback) = result.as_ref().map_or((false, None), |snapshot| {
                (
                    snapshot.health == MpdHealth::Available,
                    snapshot
                        .playback
                        .as_ref()
                        .map(|playback| (playback.state.as_str(), playback.snapshot_consistent)),
                )
            });
            inhibition.observe_mpd_status(health_available, playback);
        }
        diagnostic.result(&result);
        result
    }).await.map_err(|_| "Consulta de saúde indisponível.".to_string())?
}

fn sample_bit_perfect(app: &AppHandle, before: Option<&alsa_observation::Context>,
    snapshot: &MpdStatusSnapshot,
) -> Option<bit_perfect::Outcome> {
    let context = before?;
    let playback = snapshot.playback.as_ref()?;
    // A busy lock is missing evidence: no badge rather than a wait.
    let socket = app.state::<AudioState>().0.try_lock().ok().map(|audio| audio.local_album_socket_path());
    let engine_sha = app.state::<SupervisorState>().0.try_lock().ok()
        .and_then(|supervisor| supervisor.verified_engine_sha_for_pid(context.pid));
    let outcome = bit_perfect::sample(bit_perfect::Request {
        pid: context.pid,
        direct: !context.shared,
        socket: socket.as_deref().map(Path::new),
        library: &MpdSupervisor::library_dir(),
        engine_sha,
        playing: snapshot.health == MpdHealth::Available && playback.state == "play"
            && playback.snapshot_consistent && playback.playback_error.is_none(),
        output: snapshot.output_observation.as_ref(),
        media: playback.current_media.as_ref(),
        audio_format: &playback.audio_format,
        volume: &playback.volume,
    });
    // A route, device or engine change during the reading discards it.
    outcome.filter(|_| output_observation_context(app).as_ref() == Some(context))
}

// Snapshot only, no I/O under application locks, no new IPC or transport work.
fn output_observation_context(app: &AppHandle) -> Option<alsa_observation::Context> {
    let transactions = app.state::<ConfigTransactionState>();
    if transactions.shutdown_requested() || transactions.shutdown_started() { return None; }
    transactions.operations.reject_active().ok()?;
    let (endpoint, shared) = {
        let config = app.state::<ConfigState>();
        let config = config.0.try_lock().ok()?;
        if config.first_run { return None; }
        (
            config.alsa_device.clone(),
            crate::audio_route::interpret_legacy_route(
                &config.audio_output_type,
                &config.alsa_device,
            )
            .route
            .access
                == crate::audio_route::AudioAccess::Shared,
        )
    };
    let pid = {
        let supervisor = app.state::<SupervisorState>();
        let supervisor = supervisor.0.try_lock().ok()?;
        supervisor.observed_process_pid()?
    };
    Some(alsa_observation::Context { pid, endpoint, shared ,
    })
}

fn observe_mpd_process(supervisor: &Mutex<MpdSupervisor>, diagnostic: &diagnostics::DevSpan,
) -> Result<MpdProcessObservation, String> {
    diagnostic.phase("wait.supervisor");
    let mut supervisor = supervisor.lock().map_err(|e| format!("Falha ao acessar a saúde do MPD: {}", e))?;
    diagnostic.phase("health.process");
    supervisor.observe_health()
}

fn unavailable_snapshot(health: MpdHealth) -> MpdStatusSnapshot {
    MpdStatusSnapshot {
        manual_check_playback: false,
        manual_check_artwork: false,
        startup_playback: direct_playback::StartupPlayback::Ready,
        startup_queue: "ready",
        queue_cache_notice: audio::queue_cache_preserved_notice().then_some("preserved"),
        health,
        playback: None,
        output_observation: None,
        engine_evidence: None,
        bit_perfect: None,
        bit_perfect_port: None,
        shared_dsp: None,
        audio_route: None,
    }
}

fn next_audio_route_snapshot_generation() -> u64 {
    let mut current = AUDIO_ROUTE_SNAPSHOT_GENERATION.load(Ordering::Acquire);
    loop {
        if current == u64::MAX {
            return current;
        }
        match AUDIO_ROUTE_SNAPSHOT_GENERATION.compare_exchange_weak(
            current,
            current + 1,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => return current + 1,
            Err(observed) => current = observed,
        }
    }
}

fn project_linux_audio_route(
    app: &AppHandle,
    snapshot: &MpdStatusSnapshot,
    generation: u64,
) -> crate::audio_route::AudioRouteProjection {
    use crate::audio_route::{
        project_audio_route, RouteDspState, RouteOperationState,
        RoutePlatform, RouteProjectionInput, RouteSupervisorState,
    };
    let persisted = app
        .state::<ConfigState>()
        .0
        .try_lock()
        .ok()
        .filter(|config| !config.first_run)
        .map(|config| {
            crate::audio_route::interpret_legacy_route(
            &config.audio_output_type,
            &config.alsa_device,
        )});
    let runtime = app
        .state::<SupervisorState>()
        .0
        .try_lock()
        .ok()
        .map(|supervisor| supervisor.audio_route_observation());
    let supervisor_state = match (&snapshot.health, runtime.is_some()) {
        (_, false) => RouteSupervisorState::Unknown,
        (MpdHealth::Available, true) => RouteSupervisorState::Available,
        (MpdHealth::Starting, true) => RouteSupervisorState::Starting,
        (MpdHealth::Stopping, true) => RouteSupervisorState::Stopping,
        (MpdHealth::Unavailable(MpdUnavailableReason::StartupFailed), true) => {
            RouteSupervisorState::Failed}
        (MpdHealth::Unavailable(_), true) => RouteSupervisorState::Unavailable,
    };
    let dsp_state = snapshot
        .shared_dsp
        .as_ref()
        .map(route_dsp_state_from_snapshot)
        .unwrap_or_else(|| {
            if runtime.as_ref().is_some_and(|value| value.eq_pipe_configured) {
                RouteDspState::ActiveUnverified
            } else {
                RouteDspState::Unavailable
            }
        });
    let applied = runtime.as_ref().and_then(|value| value.applied.clone());
    let configured = persisted.as_ref().map(|value| &value.route);
    let route_differs = match (configured, applied.as_ref()) {
        (Some(requested), Some(current)) => {
            requested.destination != current.destination || requested.access != current.access
        }
        (Some(_), None) => true,
        _ => false,
    };
    let config_operation = if route_differs {
        app.state::<ConfigTransactionState>()
            .operations
            .snapshot()
            .ok()
            .flatten()
    } else {
        None
    };
    let config_operation_state = config_operation.as_ref().map(|operation| match operation.phase {
        config_save_operation::Phase::Preparing
        | config_save_operation::Phase::Removing
        | config_save_operation::Phase::Indexing
        | config_save_operation::Phase::Validating => RouteOperationState::Transitioning,
        config_save_operation::Phase::Failed => RouteOperationState::Failed,
        config_save_operation::Phase::Uncertain => RouteOperationState::Uncertain,
        config_save_operation::Phase::Completed => RouteOperationState::Stable,
    });
    let operation_diagnostic = config_operation.as_ref().and_then(|operation| match operation.phase {
        config_save_operation::Phase::Failed => {
                    Some(crate::audio_route::RouteDiagnostic::ConfigurationFailed)}
                config_save_operation::Phase::Uncertain => {
                    Some(crate::audio_route::RouteDiagnostic::ConfigurationUncertain)}
                _ => None,
    });
    let mut operation = runtime
        .as_ref()
        .map_or(RouteOperationState::Uncertain, |value| value.operation);
    if let Some(value) = config_operation_state {
        if value != RouteOperationState::Stable {
            operation = value;
        }
    }
    operation = dsp_route_operation(dsp_state, operation);
    let operation_id = config_operation
        .filter(|_| route_differs)
        .map(|value| format!("config:{}", value.id))
        .or_else(|| {
            snapshot.shared_dsp.as_ref().and_then(|dsp| {
                (dsp.revision > 0 && dsp_state != RouteDspState::Off)
                    .then(|| format!("dsp:{}", dsp.revision))
            })
        })
        .or_else(|| {
            runtime.as_ref().and_then(|value| {
                (value.generation > 0).then(|| format!("mpd:{}", value.generation))
            })
        });
    let direct_pcm_observed = matches!(
        snapshot.output_observation,
        Some(alsa_observation::Observation::Observed { .. })
    );
    let mut projection = project_audio_route(RouteProjectionInput {
        persisted,
        applied,
        supervisor: supervisor_state,
        playback_consistent: snapshot
            .playback
            .as_ref()
            .is_some_and(|playback| playback.snapshot_consistent),
        playing: snapshot
            .playback
            .as_ref()
            .is_some_and(|playback| playback.state == "play" && playback.snapshot_consistent),
        direct_pcm_observed,
        dsp: dsp_state,
        operation,
        diagnostic: operation_diagnostic,
        operation_id,
        generation,
        platform: RoutePlatform::Linux,
        null_output_test: runtime.as_ref().is_some_and(|value| value.null_output_test),
    });

    // The route coordinator is backed by the same admission guard used by
    // Config Save and EQ. Overlay only its current generation; stale worker
    // completions are discarded by the coordinator before reaching here.
    let transition = app.state::<ConfigTransactionState>().audio_transition_snapshot();
    if mpd_engine::COORDINATED_MODE_AVAILABLE && !runtime.as_ref().is_some_and(|value| value.null_output_test) {
        use crate::audio_route::{AudioAccess, AudioProcessing, EffectiveAudioMode};
        let may_confirm = projection.operation == RouteOperationState::Stable
            && !transition.as_ref().is_some_and(|value| matches!(
                value.state, RouteOperationState::Transitioning | RouteOperationState::Uncertain
            ));
        let eq_confirmed = projection.route.as_ref()
            .and_then(|route| route.confirmed.as_ref())
            .is_some_and(|route| route.processing == AudioProcessing::Equalizer);
        let confirmed = if may_confirm && eq_confirmed {
            Some(EffectiveAudioMode::Equalizer)
        } else if may_confirm {
            runtime.as_ref().zip(snapshot.shared_dsp.as_ref())
                .and_then(|(output, dsp)| audio_transition::confirmed_effective_route(output, dsp).ok())
                .and_then(|route| match (route.access, route.processing) {
                    (AudioAccess::Exclusive, AudioProcessing::Off) => Some(EffectiveAudioMode::Direct),
                    (AudioAccess::Shared, AudioProcessing::Off) => Some(EffectiveAudioMode::Shared),
                    _ => None,
                })
        } else { None };
        projection.coordinated_mode = Some(crate::audio_route::CoordinatedModeObservation { confirmed });
    }
    if let Some(transition) = transition {
        match transition.state {
            RouteOperationState::Transitioning => {
                projection.operation = RouteOperationState::Transitioning;
                projection.operation_id = Some(format!("route:{}", transition.generation));
                let previously_confirmed = projection.route.as_ref().and_then(|route| route.confirmed.clone());
                projection.route = crate::audio_route::AudioRouteSnapshot::transitioning(
                    transition.requested,
                    previously_confirmed,
                ).ok();
            }
            RouteOperationState::Failed | RouteOperationState::Uncertain => {
                projection.operation = transition.state;
                projection.operation_id = Some(format!("route:{}", transition.generation));
                projection.diagnostic = Some(match (transition.kind, transition.state) {
                    (config_save_operation::AudioTransitionKind::Configuration, RouteOperationState::Failed,
                    ) => crate::audio_route::RouteDiagnostic::ConfigurationFailed,
                    (config_save_operation::AudioTransitionKind::Configuration, RouteOperationState::Uncertain,
                    ) => crate::audio_route::RouteDiagnostic::ConfigurationUncertain,
                    (config_save_operation::AudioTransitionKind::Equalizer, RouteOperationState::Failed,
                    ) => crate::audio_route::RouteDiagnostic::DspFailed,
                    (config_save_operation::AudioTransitionKind::Equalizer, RouteOperationState::Uncertain,
                    ) => crate::audio_route::RouteDiagnostic::DspNotVerified,
                    _ => unreachable!(),
                });
                projection.route = crate::audio_route::AudioRouteSnapshot::uncertain(transition.requested).ok();
            }
            RouteOperationState::Stable => {}
        }
    }
    projection
}

/// What the state of the DSP says about the route.
fn dsp_route_operation(dsp: crate::audio_route::RouteDspState, operation: crate::audio_route::RouteOperationState) -> crate::audio_route::RouteOperationState {
    use crate::audio_route::{RouteDspState, RouteOperationState};
    match dsp {
        RouteDspState::Preparing | RouteDspState::Ready | RouteDspState::Updating | RouteDspState::Stopping => RouteOperationState::Transitioning,
        RouteDspState::Failed => RouteOperationState::Failed,
        RouteDspState::ActiveUnverified => RouteOperationState::Uncertain,
        _ => operation,
    }
}

fn route_dsp_state_from_snapshot(dsp: &shared_dsp::Snapshot) -> crate::audio_route::RouteDspState {
    use crate::audio_route::RouteDspState;
    match dsp.phase {
        shared_dsp::Phase::Off => RouteDspState::Off,
        shared_dsp::Phase::Preparing => RouteDspState::Preparing,
        // Ready is a stable no-playback state after a successful commit. Before
        // commit it remains unverified and is still reported as transitioning.
        shared_dsp::Phase::Ready if dsp.verified && dsp.in_path == Some(true) => {
            RouteDspState::ActiveVerified}
        shared_dsp::Phase::Ready => RouteDspState::Ready,
        shared_dsp::Phase::Active if dsp.verified && dsp.in_path == Some(true) => {
            RouteDspState::ActiveVerified}
        shared_dsp::Phase::Active => RouteDspState::ActiveUnverified,
        shared_dsp::Phase::Updating => RouteDspState::Updating,
        shared_dsp::Phase::Stopping => RouteDspState::Stopping,
        shared_dsp::Phase::Error => RouteDspState::Failed,
    }
}

#[cfg(test)]
mod route_dsp_projection_tests {
    use super::*;

    #[test]
    fn committed_ready_dsp_is_stable_but_unverified_ready_is_still_transitioning() {
        let confirmed = shared_dsp::Snapshot {
            phase: shared_dsp::Phase::Ready,
            verified: true,
            in_path: Some(true),
            applied: Some(equalizer::flat_preset()),
            ..Default::default()
        };
        let mut config = AppConfig::default();
        config.first_run = false;
        config.audio_output_type = "pipewire".into();
        let route = configured_audio_route(&config, crate::audio_route::AudioProcessing::Off).unwrap();
        let project = |dsp| {
            crate::audio_route::project_audio_route(crate::audio_route::RouteProjectionInput {
            persisted: Some(crate::audio_route::interpret_legacy_route(&config.audio_output_type, &config.alsa_device,
                )),
            applied: Some(route.clone()),
            supervisor: crate::audio_route::RouteSupervisorState::Available,
            playback_consistent: true,
            playing: false,
            direct_pcm_observed: false,
            dsp,
            operation: crate::audio_route::RouteOperationState::Stable,
            diagnostic: None,
            operation_id: Some("route:17".into()),
            generation: 42,
            platform: crate::audio_route::RoutePlatform::Linux,
            null_output_test: false,
        })};
        let projection = project(route_dsp_state_from_snapshot(&confirmed));
        assert_eq!(projection.operation, crate::audio_route::RouteOperationState::Stable);
        assert_eq!(projection.route.unwrap().confirmed.unwrap().processing, crate::audio_route::AudioProcessing::Equalizer);

        let mut unverified = confirmed;
        unverified.verified = false;
        let projection = project(route_dsp_state_from_snapshot(&unverified));
        assert_eq!(projection.operation, crate::audio_route::RouteOperationState::Transitioning);
    }
}

fn apply_volume_context(playback: &mut PlaybackStatus, before: &direct_volume::Context, after: &direct_volume::Context,
) {
    if before.backend != after.backend {
        playback.snapshot_consistent = false;
        playback.volume = VolumeStatus::pipewire_unavailable();
    } else if !before.apply(after, playback) {
        apply_volume_backend(playback, after.backend);
    }
}

fn apply_volume_backend(playback: &mut PlaybackStatus, backend: VolumeBackend) {
    if backend==VolumeBackend::PipeWire {
        playback.volume=match shared_volume::read_target().and_then(|target|shared_volume::read_target_volume(&target).map(|v|(target,v))) {
            Ok((target,v))=>{let mut volume=VolumeStatus::pipewire(v.value,v.muted);volume.shared_token=Some(target.token());volume}Err(_)=>VolumeStatus::pipewire_unavailable(),
        };
    } else { apply_volume_backend_with(playback,backend,shared_volume::read_pipewire_volume); }
}
fn attach_shared_mute(playback:&mut PlaybackStatus,supervisor:&Mutex<MpdSupervisor>,before:Option<String>,
)->Result<(),String>{
    if !matches!(playback.volume.backend,VolumeBackend::PipeWire|VolumeBackend::MpdSoftware) {return Ok(());}
    let sup=supervisor.lock().map_err(|_|"SHARED_MUTE_CONTEXT_CHANGED")?;
    let after=sup.shared_mute_context();
    if before.is_none()||before!=after {playback.snapshot_consistent=false;playback.volume=VolumeStatus::pipewire_unavailable();return Ok(());}
    let base=after.ok_or("SHARED_MUTE_CONTEXT_CHANGED")?;
    let token=if playback.volume.backend==VolumeBackend::PipeWire {format!("{}:{}",base,playback.volume.shared_token.as_deref().ok_or("SHARED_MUTE_CONTEXT_CHANGED")?)} else {base};
    // Poll replies may predate a volume gesture. They supply context only;
    // restoration history is captured from a fresh read inside the command.
    playback.volume.shared_token=Some(token);Ok(())
}

fn apply_volume_backend_with<F>(
    playback: &mut PlaybackStatus,
    backend: VolumeBackend,
    read_pipewire: F,
) where
    F: FnOnce() -> Result<PipeWireVolume, String>,
{
    if backend != VolumeBackend::PipeWire {
        playback.volume.identify_backend(backend);
        return;
    }

    playback.volume = match read_pipewire() {
        Ok(volume) => VolumeStatus::pipewire(volume.value, volume.muted),
        Err(_) => VolumeStatus::pipewire_unavailable(),
    };
}

#[cfg(test)]
fn collect_mpd_status_snapshot(supervisor: &Mutex<MpdSupervisor>, audio: &Mutex<AudioEngine>,
) -> Result<MpdStatusSnapshot, String> {
    collect_mpd_status_snapshot_with_diagnostic(supervisor, audio, &diagnostics::DevSpan::new("health.test"),
    )
}

fn collect_mpd_status_snapshot_with_diagnostic(
    supervisor: &Mutex<MpdSupervisor>,
    audio: &Mutex<AudioEngine>,
    diagnostic: &diagnostics::DevSpan,
) -> Result<MpdStatusSnapshot, String> {
    if let MpdProcessObservation::NotRunning(health) = observe_mpd_process(supervisor, diagnostic)? {
        return Ok(unavailable_snapshot(health));
    }

    let shared_before = supervisor.lock().map_err(|_| "Controle de volume indisponível.")?.shared_mute_context();
    let before = supervisor.lock().map_err(|_| "Controle de volume indisponível.")?.volume_context();
    diagnostic.phase("wait.audio");
    let playback_result = {
        let mut audio = audio.lock().map_err(|e| format!("Falha ao acessar o cliente MPD: {}", e))?;
        diagnostic.phase("mpd.status");
        audio.get_telemetry_status_with_recovery()
    };

    match playback_result {
        Ok(mut playback) => {
            let (health, after) = {
                diagnostic.phase("wait.supervisor");
                let mut supervisor = supervisor
                    .lock()
                    .map_err(|e| format!("Falha ao confirmar a saúde do MPD: {}", e))?;
                diagnostic.phase("health.process");
                match supervisor.observe_health()? {
                    MpdProcessObservation::Running => {
                        let health = supervisor.mark_available();
                        supervisor.note_software_volume(&playback.volume);
                        (health, supervisor.volume_context())
                    }
                    MpdProcessObservation::NotRunning(health) => {
                        return Ok(unavailable_snapshot(health));
                    }
                }
            };
            diagnostic.phase("volume.read");
            apply_volume_context(&mut playback, &before, &after);
            attach_shared_mute(&mut playback,supervisor,shared_before)?;
            playback.sound_delay_ms = supervisor.lock().map(|supervisor| supervisor.sound_delay_ms()).unwrap_or(0);
            Ok(MpdStatusSnapshot {
                manual_check_playback: false,
        manual_check_artwork: false,
                startup_playback: direct_playback::StartupPlayback::Ready,
        startup_queue: "ready",
        queue_cache_notice: audio::queue_cache_preserved_notice().then_some("preserved"),
                health,
                playback: Some(playback),
                output_observation: None,
        engine_evidence: None,
        bit_perfect: None,
        bit_perfect_port: None,
        shared_dsp: None,
        audio_route: None,
            })
        }
        Err(_) => {
            if let MpdProcessObservation::NotRunning(health) = observe_mpd_process(supervisor, diagnostic)? {
                return Ok(unavailable_snapshot(health));
            }

            diagnostic.phase("wait.audio");
            let probe = {
                let audio = audio.lock().map_err(|e| format!("Falha ao verificar o protocolo MPD: {}", e))?;
                diagnostic.phase("mpd.probe");
                audio.probe_mpd()
            };
            let reason = match probe {
                Err(MpdProbeFailure::SocketUnavailable) => MpdUnavailableReason::SocketUnavailable
                ,
                Ok(()) | Err(MpdProbeFailure::ProtocolUnavailable) => {
                    MpdUnavailableReason::ProtocolUnavailable
                }
            };

            let health = {
                diagnostic.phase("wait.supervisor");
                let mut supervisor = supervisor
                    .lock()
                    .map_err(|e| format!("Falha ao concluir a saúde do MPD: {}", e))?;
                diagnostic.phase("health.process");
                match supervisor.observe_health()? {
                    MpdProcessObservation::Running => supervisor.note_unanswered(reason, std::time::Instant::now()),
                    MpdProcessObservation::NotRunning(health) => health,
                }
            };
            Ok(unavailable_snapshot(health))
        }
    }
}

#[tauri::command]
fn change_playback_option(
    app: AppHandle,
    audio_state: State<AudioState>,
    transactions: State<ConfigTransactionState>,
    action: playback_options::PlaybackOptionAction,
    expected: playback_options::PlaybackOptions,
) -> Result<playback_options::PlaybackOptions, String> {
    with_playback_control(&audio_state.0, &transactions, |audio| {
        match sleep_timer::cancel_for_repeat(&app, audio, action)? {
            Some(restored) => Ok(restored),
            None => audio.change_playback_option(action, expected),
        }})
}

#[tauri::command]
fn toggle_playback(
    config_state: State<ConfigState>, audio_state: State<AudioState>,
    transactions: State<ConfigTransactionState>, intent: Option<String>, want_play:Option<bool>,
) -> Result<(),String> {
    audio_state.note_transport_intervention();
    let is_shared = {
        let config = config_state
            .0
            .lock()
            .map_err(|e| format!("Falha ao acessar configuração durante Play/Resume: {e}"))?;
        is_shared_output(&config)
    };
    let token=admit_or_validate_playback(&audio_state.0,&transactions,intent)?;
    finish_playback_intent(&audio_state.0,&transactions,&token,|audio|match want_play{Some(true)=>audio.play(is_shared),Some(false)=>audio.pause(),None=>audio.toggle_play_pause(is_shared),
        },
    )
}

#[tauri::command]
fn next_track(
    config_state: State<ConfigState>, audio_state: State<AudioState>,
    transactions: State<ConfigTransactionState>, intent: Option<String>,
) -> Result<(),String> {
    audio_state.note_transport_intervention();
    let is_shared = {
        let config = config_state
            .0
            .lock()
            .map_err(|e| format!("Falha ao acessar configuração durante Next: {}", e))?;
        is_shared_output(&config)
    };
    let token=admit_or_validate_playback(&audio_state.0,&transactions,intent)?;
    finish_playback_intent(&audio_state.0,&transactions,&token,|audio|{
        audio.next(is_shared)})
}

#[tauri::command]
fn previous_track(
    config_state: State<ConfigState>, audio_state: State<AudioState>,
    transactions: State<ConfigTransactionState>, intent: Option<String>,
) -> Result<(),String> {
    audio_state.note_transport_intervention();
    let is_shared = {
        let config = config_state
            .0
            .lock()
            .map_err(|e| format!("Falha ao acessar configuração durante Previous: {}", e))?;
        is_shared_output(&config)
    };
    let token=admit_or_validate_playback(&audio_state.0,&transactions,intent)?;
    finish_playback_intent(&audio_state.0,&transactions,&token,|audio|{
        audio.previous(is_shared)})
}

#[tauri::command]
fn seek_playback(
    seconds: f64,
    transactions: State<ConfigTransactionState>,
    window: Window,
    config_state: State<ConfigState>,
    audio_state: State<AudioState>,
) -> Result<(), String> {
    audio_state.note_transport_intervention();
    let is_shared = {
        let config = config_state
            .0
            .lock()
            .map_err(|e| format!("Falha ao acessar configuração durante seek: {}", e))?;
        is_shared_output(&config)
    };
    let observation = diagnostics::now_playing_seek_begin(window.label(), seconds, is_shared);
    let result = with_playback_control(&audio_state.0, &transactions, |audio| {
        audio.seek(seconds, is_shared)});
    diagnostics::now_playing_seek_finish(observation, &result);
    result
}

// Audio -> short Coordinator snapshot -> session lease. Never a Plex await.
fn initial_playback_context(transactions: &ConfigTransactionState, token: Option<&str>,
) -> Result<Option<Arc<initial_plex_playback::Session>>, String> {
    if transactions.shutdown_requested() || transactions.shutdown_started() { return Err("PLAYBACK_SUPERSEDED".into()); }
    transactions.manual_check_playback.admit()?;
    let bound = match token { Some(token) => transactions.addition_playback.bound(token)?.or(transactions.initial_plex.bound(token)?), None => None ,
    };
    match transactions.operations.reject_playback() {
        Ok(()) => Ok(bound),
        Err(error) if error == config_save_operation::ADDITION_INDEXING => {
            let session = match bound { Some(session) => Some(session), None if token.is_none() => transactions.addition_playback.current()?, None => None ,
            };
            let id = transactions.operations.snapshot()?.filter(|op| {
                    op.confirmed_playback && op.phase == config_save_operation::Phase::Indexing}).map(|op| op.id);
            session.filter(|session| {
                    session.is_addition() && id.as_deref() == Some(session.operation.as_str())}).map(Some).ok_or(error)
        }
        Err(error) if error == initial_plex_playback::WAIT => {
            let session = match bound { Some(session) => Some(session), None if token.is_none() => transactions.initial_plex.current()?, None => None ,
            };
            let id = transactions.operations.initial_catalog_id()?;
            session.filter(|session| id.as_deref() == Some(session.operation.as_str())).map(Some).ok_or(error)
        }
        Err(error) => Err(error),
    }
}

fn admit_or_validate_playback(
    audio: &Mutex<AudioEngine>, transactions: &ConfigTransactionState, token: Option<String>,
) -> Result<String, String> {
    admit_or_validate_playback_checked(audio, transactions, token, |_| Ok(()))
}
fn admit_or_validate_playback_checked(
    audio: &Mutex<AudioEngine>, transactions: &ConfigTransactionState, token: Option<String>,
    check: impl FnOnce(&AudioEngine) -> Result<(), String>,
) -> Result<String, String> {
    let mut audio = audio.lock().map_err(|_| "Playback unavailable")?;
    check(&audio)?;
    if token.is_none() { audio.note_eq_intervention(); }
    let context = initial_playback_context(transactions, token.as_deref())?;
    if let Some(token) = token { audio.validate_playback_intent(&token)?; Ok(token) }
    else {
        let token = audio.admit_playback_intent()?;
        if let Some(context) = context {
            if context.is_addition() { transactions.addition_playback.bind(&token, context)?; }
            else { transactions.initial_plex.bind(&token, context)?; }
        } else { transactions.initial_plex.clear_intent(); transactions.addition_playback.clear_intent(); }
        Ok(token)
    }
}

enum InitialPlaybackEffect { Queue, Clear, VerifiedMedia(Vec<String>) ,
}
fn initial_queue_uris(audio: &AudioEngine, context: &initial_plex_playback::Session, allow_empty: bool,
) -> Result<Vec<String>, String> {
    audio.ensure_queue_coherent()?;
    let queue = audio.get_queue();
    if (!allow_empty && queue.is_empty()) || audio.startup_queue_pending()
        || queue.iter().any(|track| match &track.media_locator {
            Some(MediaLocator::Upnp { .. } | MediaLocator::Radio { .. } | MediaLocator::Navidrome { .. } | MediaLocator::Jellyfin { .. },
            ) => true,
            Some(MediaLocator::Plex { server_id, part_key, .. }) => server_id.is_empty() || part_key.is_empty(),
            Some(MediaLocator::Local { uri }) => !context.accepts_local(uri),
            None => !context.accepts_local(&track.uri),
        }) {
        return Err(initial_plex_playback::WAIT.into());
    }
    let actual = AudioEngine::capture_mpd_queue_structure(&audio.local_album_socket_path()).map_err(|error| match error {
        crate::audio::MpdQueueStructureError::QueryFailed => "MPD_QUEUE_OBSERVATION_UNAVAILABLE",
        crate::audio::MpdQueueStructureError::Invalid | crate::audio::MpdQueueStructureError::Changed => "PLAYBACK_QUEUE_UNCERTAIN",
    })?;
    if actual.entries.len() != queue.len() || queue.iter().zip(&actual.entries)
        .any(|(track, entry)| !crate::audio::queue_entry_matches_track(entry, track))
    { return Err("PLAYBACK_QUEUE_UNCERTAIN".into()); }
    Ok(actual.entries.into_iter().map(|entry| entry.uri).collect())
}
fn finish_playback_effect<T>(
    audio: &Mutex<AudioEngine>, transactions: &ConfigTransactionState, token: &str,
    effect: InitialPlaybackEffect, apply: impl FnOnce(&mut AudioEngine) -> Result<T, String>,
) -> Result<T, String> {
    let mut audio = audio.lock().map_err(|_| "Playback unavailable")?;
    // The attached command gate owns Check fencing at the actual MPD effect.
    // Taking the same read lock here could deadlock when publication is waiting.
    let context = initial_playback_context(transactions, Some(token))?;
    audio.validate_playback_intent(token)?;
    if let Some(context) = context {
        let _lease = context.enter()?;
        let before = initial_queue_uris(&audio, &context, !matches!(effect, InitialPlaybackEffect::Queue),
        );
        let verified = before.and_then(|before| context.accepts_queue(&before));
        if let Err(error) = verified {
            eprintln!("[QueueTrace] op=play stage=check_before {}", queue_trace::kind(&error));
            if error == "PLAYBACK_QUEUE_UNCERTAIN" { audio.mark_queue_uncertain(); }
            return Err(error);
        }
        let result = apply(&mut audio);
        let accepted = result.is_ok() || matches!(&result, Err(error) if error == "PLAYBACK_PERSISTENCE_FAILED");
        // A rejected effect may have left the old queue intact or changed it
        // partially. Verify the appropriate proof without discarding its error.
        // Revocation skips even these read-only commands before owned stop.
        let after = initial_plex_playback::check_effect().and_then(|_| initial_queue_uris(&audio, &context, true)).and_then(|after| {
            if !accepted { return context.accepts_queue(&after); }
            match &effect {
                InitialPlaybackEffect::VerifiedMedia(expected) if expected == &after => {
                        context.confirm_queue(after)}
                    InitialPlaybackEffect::Clear if after.is_empty() => {
                        context.confirm_queue(after)}
                    InitialPlaybackEffect::Queue => context.accepts_queue(&after),
                _ => Err("PLAYBACK_QUEUE_UNCERTAIN".into()),
            }
        });
        if let Err(error) = &after {
            eprintln!("[QueueTrace] op=play stage=check_after {} effect={}", queue_trace::kind(error), result.is_ok());
            audio.mark_queue_uncertain();
            return match result { Err(error) => Err(error), Ok(_) => Err("PLAYBACK_QUEUE_UNCERTAIN".into()) ,
            };
        }
        result
    } else { apply(&mut audio) }
}
fn finish_playback_intent<T>(
    audio: &Mutex<AudioEngine>, transactions: &ConfigTransactionState, token: &str,
    apply: impl FnOnce(&mut AudioEngine) -> Result<T, String>,
) -> Result<T, String> {
    finish_playback_effect(audio, transactions, token, InitialPlaybackEffect::Queue, apply,
    )
}
pub(crate) fn with_playback_control<T>(audio: &Mutex<AudioEngine>, transactions: &ConfigTransactionState,
    apply: impl FnOnce(&mut AudioEngine) -> Result<T, String>,
) -> Result<T, String> {
    let token = admit_or_validate_playback(audio, transactions, None)?;
    finish_playback_intent(audio, transactions, &token, apply)
}

#[cfg(test)]
async fn resolve_and_apply_playback_intent<P, T>(
    audio: &Mutex<AudioEngine>, transactions: &ConfigTransactionState, token: &str,
    prepare: impl std::future::Future<Output = Result<P, String>>,
    apply: impl FnOnce(&mut AudioEngine, P) -> Result<T, String>,
) -> Result<T, String> {
    let prepared = prepare.await;
    // Supersession wins over an old resolver error, too. No stale UI failure.
    finish_playback_intent(audio, transactions, token, |audio| apply(audio, prepared?))
}

#[tauri::command]
fn admit_playback_intent(audio: State<AudioState>, transactions: State<ConfigTransactionState>,
) -> Result<String, String> {
    audio.note_transport_intervention();
    admit_or_validate_playback(&audio.0, &transactions, None)
}

#[tauri::command]
fn playback_intent_current(token: String, audio: State<AudioState>, transactions: State<ConfigTransactionState>,
) -> bool {
    audio.0.lock().is_ok_and(|audio| {
        initial_playback_context(&transactions, Some(&token)).is_ok()
        && audio.validate_playback_intent(&token).is_ok()})
}

#[tauri::command]
fn cancel_playback_intent(token: String, audio: State<AudioState>) -> Result<(), String> {
    audio.0
        .lock().map_err(|_| "Playback unavailable".to_string())?.cancel_playback_intent(&token);
    Ok(())
}

#[tauri::command]
fn play_uris(uris: Vec<String>, start_index: usize, intent: Option<String>, state: State<AudioState>, transactions: State<ConfigTransactionState>,
) -> Result<(), String> {
    let token = admit_or_validate_playback(&state.0, &transactions, intent)?;
    if initial_playback_context(&transactions, Some(&token))?.is_some() { return Err(initial_plex_playback::WAIT.into()); }
    finish_playback_intent(&state.0, &transactions, &token, |audio| {
        audio.play_uris(uris, start_index)})
}

async fn resolve_playback_uris(
    tracks: &[TrackMetadata],
    plex_client: &PlexClient,
    sqlite_library: Option<&SqliteLibraryState>,
    configured_roots: &[String],
) -> Result<Vec<String>, String> {
    let mut uris = Vec::with_capacity(tracks.len());
    for track in tracks {
        let sqlite_locator = match &track.media_locator {
            Some(MediaLocator::Local { uri }) if uri.starts_with("sqlite-track://") || uri.starts_with("sqlite-cue://") => {
                Some(uri)}
            _ => None,
        };
        let sacd_locator = match &track.media_locator {
            Some(MediaLocator::Local { uri }) if uri.starts_with("sqlite-sacd://") => Some(uri),
            _ => None,
        };
        let uri = if let Some(MediaLocator::Radio { station_id }) = &track.media_locator {
            if !radio::valid_id(station_id) { return Err("RADIO_INVALID".into()); }
            radio::stream_url(&track.uri)?
        } else if let Some(locator) = sqlite_locator {
            if !SqliteLibraryState::is_sqlite_track_locator(locator) {
                return Err("SQLITE_TRACK_LOCATOR_INVALID".into());
            }
            let library = sqlite_library.ok_or("SQLITE_LIBRARY_UNAVAILABLE")?;
            library.resolve_playback_locator_with_roots(locator, configured_roots)?
        } else if let Some(locator) = sacd_locator {
            if !SqliteLibraryState::is_sqlite_sacd_locator(locator)
                || !audio::is_sacd_dsf_transport_uri(&track.uri)
            {
                return Err("SACD_PLAYBACK_SESSION_UNAVAILABLE".into());
            }
            track.uri.clone()
        } else if let Some(locator) = &track.media_locator {
            plex_client.resolve_media_locator(locator).await?
        } else {
            if track.uri.trim().is_empty() {
                return Err("Faixa sem referência de mídia válida.".to_string());
            }
            if AudioEngine::contains_plex_token(&track.uri) {
                return Err(
                    "URL Plex autenticada legada não pode ser reutilizada como identidade da faixa."
                        .to_string(),
                );
            }
            track.uri.clone()
        };
        source_quarantine::check_default_uri(&uri)?;
        uris.push(match &track.media_locator {
            Some(locator) => plex_stream::for_engine(locator, uri),
            None => uri,
        });
    }
    Ok(uris)
}

/// Indexes of the queue items to keep after checking every SACD item. An SACD
/// image that is individually unavailable is dropped; any other error is
/// returned so the attempt stays retryable.
fn retain_available_sacd_items(
    tracks: &[TrackMetadata],
    mut verify: impl FnMut(&str) -> Result<(), String>,
) -> Result<Vec<usize>, String> {
    let mut kept = Vec::with_capacity(tracks.len());
    for (index, track) in tracks.iter().enumerate() {
        if let Some(MediaLocator::Local { uri }) = &track.media_locator {
            if SqliteLibraryState::is_sqlite_sacd_locator(uri) {
                match verify(uri) {
                    Ok(()) => {}
                    Err(error) if is_individual_media_unavailable(&error) => continue,
                    Err(error) => return Err(error),
                }
            }
        }
        kept.push(index);
    }
    Ok(kept)
}

/// Folds one resolution result per queue item into the indexes that resolved
/// and their URIs. An individually unavailable item is left out; any other
/// error keeps the whole attempt retryable. Every item unavailable yields an
/// empty queue, not an error.
fn partition_startup_resolutions(results: Vec<Result<String, String>>) -> Result<(Vec<usize>, Vec<String>), String> {
    let mut kept = Vec::with_capacity(results.len());
    let mut uris = Vec::with_capacity(results.len());
    for (index, result) in results.into_iter().enumerate() {
        match result {
            Ok(uri) => { kept.push(index); uris.push(uri); }
            Err(error) if is_individual_media_unavailable(&error)
                || error == server_lookup::PLEX_NO_ANSWER || error == server_lookup::PLEX_SIGN_IN => {}
            Err(error) => return Err(error),
        }
    }
    Ok((kept, uris))
}

const STARTUP_SOURCE_PROBE_LIMIT: usize = 8;
const STARTUP_SOURCE_PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const STARTUP_SOURCE_UNCONFIRMED: &str = "STARTUP_SOURCE_PROBE_UNCONFIRMED";

type StartupProbeResult = (usize, Result<String, String>);

struct StartupSourceProbe {
    positions: Vec<usize>,
    response: tokio::sync::oneshot::Receiver<Vec<StartupProbeResult>>,
}

static STARTUP_SOURCE_PROBES: Mutex<std::collections::BTreeSet<i64>> =
    Mutex::new(std::collections::BTreeSet::new());

struct StartupProbeSlot(i64);

impl Drop for StartupProbeSlot {
    fn drop(&mut self) {
        if let Ok(mut running) = STARTUP_SOURCE_PROBES.lock() {
            running.remove(&self.0);
        }
    }
}

fn spawn_startup_source_probe(
    source_id: i64,
    positions: Vec<usize>,
    work: impl FnOnce() -> Vec<StartupProbeResult> + Send + 'static,
) -> Result<StartupSourceProbe, Vec<usize>> {
    let Ok(mut running) = STARTUP_SOURCE_PROBES.lock() else { return Err(positions) };
    if running.len() >= STARTUP_SOURCE_PROBE_LIMIT || !running.insert(source_id) {
        return Err(positions);
    }
    drop(running);
    let slot = StartupProbeSlot(source_id);
    let (send, response) = tokio::sync::oneshot::channel();
    let worker = std::thread::Builder::new().name("sonante-startup-source".into()).spawn(move || {
        // The kernel can retain a hard-mounted NFS operation after the caller's deadline.
        // Keep this slot reserved until the worker actually exits.
        let results = work();
        drop(slot);
        let _ = send.send(results);
    });
    match worker {
        Ok(_) => Ok(StartupSourceProbe { positions, response }),
        Err(_) => Err(positions),
    }
}

impl StartupSourceProbe {
    async fn collect(self, deadline: tokio::time::Instant) -> Vec<StartupProbeResult> {
        match tokio::time::timeout_at(deadline, self.response).await {
            Ok(Ok(results)) => results,
            _ => unavailable_startup_positions(self.positions),
        }
    }
}

fn unavailable_startup_positions(positions: Vec<usize>) -> Vec<StartupProbeResult> {
    positions.into_iter().map(|index| (index, Err(STARTUP_SOURCE_UNCONFIRMED.into()))).collect()
}

async fn resolve_startup_playback_uris(
    tracks: &[TrackMetadata],
    plex_client: &PlexClient,
    sqlite_library: Option<&SqliteLibraryState>,
    configured_roots: &[String],
) -> Result<(Vec<usize>, Vec<String>), String> {
    let mut results = vec![None; tracks.len()];
    let mut local = std::collections::BTreeMap::<i64, Vec<(usize, String)>>::new();
    let mut other = Vec::new();
    for (index, track) in tracks.iter().enumerate() {
        let local_locator = match &track.media_locator {
            Some(MediaLocator::Local { uri }) => {
                SqliteLibraryState::sqlite_locator_source_id(uri)?.map(|id| (id, uri))
            }
            _ => None,
        };
        if let Some((id, uri)) = local_locator {
            local.entry(id).or_default().push((index, uri.clone()));
        } else {
            other.push((index, track));
        }
    }
    let mut local = local.into_iter().peekable();
    while local.peek().is_some() {
        let deadline = tokio::time::Instant::now() + STARTUP_SOURCE_PROBE_TIMEOUT;
        let mut batch = Vec::new();
        for (id, entries) in local.by_ref().take(STARTUP_SOURCE_PROBE_LIMIT) {
            let library = sqlite_library.ok_or("SQLITE_LIBRARY_UNAVAILABLE")?.clone();
            let roots = configured_roots.to_vec();
            let positions = entries.iter().map(|(index, _)| *index).collect();
            match spawn_startup_source_probe(id, positions, move || {
                entries.into_iter().map(|(index, uri)| {
                    (index, library.resolve_playback_locator_with_roots(&uri, &roots))
                }).collect()
            }) {
                Ok(probe) => batch.push(probe),
                Err(positions) => {
                    for (index, result) in unavailable_startup_positions(positions) {
                        results[index] = Some(result);
                    }
                }
            }
        }
        for probe in batch {
            for (index, result) in probe.collect(deadline).await {
                results[index] = Some(result);
            }
        }
    }
    // A Plex server that is away is asked once; its tracks stay marked in the queue.
    let mut plex_away = None;
    for (index, track) in other {
        if let Some(locator @ MediaLocator::Plex { .. }) = &track.media_locator {
            let result = match &plex_away {
                Some(cause) => Err(String::clone(cause)),
                None => plex_client.saved_track_address(locator).await.map(|uri| plex_stream::for_engine(locator, uri)),
            };
            if let Err(error) = &result {
                if error == server_lookup::PLEX_NO_ANSWER || error == server_lookup::PLEX_SIGN_IN { plex_away = Some(error.clone()); }
            }
            results[index] = Some(result.and_then(|uri| source_quarantine::check_default_uri(&uri).map(|()| uri)));
            continue;
        }
        results[index] = Some(
            resolve_playback_uris(std::slice::from_ref(track), plex_client, sqlite_library, configured_roots)
                .await
                .and_then(|uris| uris.into_iter().next().ok_or_else(|| "SQLITE_TRACK_RESOLUTION_UNCONFIRMED".to_owned())),
        );
    }
    partition_startup_resolutions(results.into_iter().enumerate().map(|(index, result)| {
        let result = result.unwrap_or_else(|| Err("SQLITE_TRACK_RESOLUTION_UNCONFIRMED".into()));
        if let Err(error) = &result {
            eprintln!("[Audio] startup_queue_item_unresolved position={} cause={}", index,
                crate::diagnostics::error_summary(error));
        }
        result
    }).collect())
}

#[cfg(test)]
#[tokio::test]
async fn startup_source_probe_keeps_other_results_and_does_not_duplicate_stuck_worker() {
    let (release, blocked) = std::sync::mpsc::channel();
    let slow = spawn_startup_source_probe(-1, vec![0], move || {
        let _ = blocked.recv_timeout(Duration::from_secs(2));
        vec![(0, Ok("late".into()))]
    }).unwrap();
    let fast = spawn_startup_source_probe(-2, vec![1], || vec![(1, Ok("confirmed".into()))]).unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_millis(150);
    assert_eq!(slow.collect(deadline).await, vec![(0, Err(STARTUP_SOURCE_UNCONFIRMED.into()))]);
    assert!(spawn_startup_source_probe(-1, vec![0], Vec::new).is_err());
    assert_eq!(fast.collect(deadline).await, vec![(1, Ok("confirmed".into()))]);
    release.send(()).unwrap();
}

fn is_individual_media_unavailable(error: &str) -> bool {
    matches!(error,
        STARTUP_SOURCE_UNCONFIRMED | source_quarantine::BLOCKED | "SQLITE_TRACK_UNAVAILABLE_OR_CHANGED" | "SQLITE_TRACK_NOT_INDEXED"
        | "SQLITE_CUE_UNAVAILABLE_OR_CHANGED" | "SQLITE_CUE_AUDIO_UNAVAILABLE_OR_CHANGED"
        | "SQLITE_CUE_TRACK_NOT_INDEXED" | "SQLITE_CUE_AUDIO_NOT_INDEXED"
        | "SACD_IMAGE_UNAVAILABLE_OR_CHANGED" | "PLEX_TRACK_UNAVAILABLE" | "NAVIDROME_DATA_NOT_FOUND" | "JELLYFIN_DATA_NOT_FOUND")
}

async fn resolve_playback_selection(
    tracks: Vec<TrackMetadata>,
    start_index: usize,
    explicit_selection: bool,
    plex_client: &PlexClient,
    sqlite_library: &SqliteLibraryState,
    configured_roots: &[String],
    superseded: impl Fn() -> bool,
) -> Result<PreparedPlaylistPlayback, String> {
    if tracks.is_empty() || start_index >= tracks.len() {
        return Err("PLAYBACK_SELECTION_INVALID".into());
    }
    let servers = server_lookup::Servers::new(tracks.iter()
        .filter_map(|track| server_lookup::Server::of(track.media_locator.as_ref()?)));
    let lookups = tracks.iter().map(|track| {
        let servers = &servers;
        let resolve = async move {
            if let Some(locator @ MediaLocator::Plex { .. }) = &track.media_locator {
                match plex_client.selection_availability(locator).await?.0 {
                    PlexMediaAvailability::Available => {}
                    PlexMediaAvailability::Missing => return Err("PLEX_TRACK_UNAVAILABLE".to_string()),
                    PlexMediaAvailability::Unavailable(_) => return Err("PLEX_SOURCE_UNAVAILABLE".to_string()),
                }
            }
            if let Some(locator @ MediaLocator::Navidrome { .. }) = &track.media_locator {
                match navidrome::available(locator).await {
                    Ok(true) => {}
                    Ok(false) => return Err("NAVIDROME_DATA_NOT_FOUND".to_string()),
                    Err(error) => return Err(error),
                }
            }
            if let Some(locator @ MediaLocator::Jellyfin { .. }) = &track.media_locator { jellyfin::available(locator).await?; }
            if let Some(MediaLocator::Local { uri }) = &track.media_locator {
                if SqliteLibraryState::is_sqlite_sacd_locator(uri) {
                    sqlite_library.verify_sacd_playback_locator(uri)?;
                    return Ok(String::new());
                }
            }
            let uris = resolve_playback_uris(std::slice::from_ref(track), plex_client,
                Some(sqlite_library), configured_roots).await?;
            Ok::<String, String>(uris.into_iter().next().ok_or("PLAYBACK_SELECTION_INVALID")?)
        };
        async move {
            match track.media_locator.as_ref().and_then(server_lookup::Server::of) {
                Some(server) => servers.ask(server, resolve).await,
                None => resolve.await.map(Ok),
            }
        }
    });
    let resolved: Vec<Result<Result<String, server_lookup::Away>, String>> =
        server_lookup::unless_superseded(futures_util::future::join_all(lookups), superseded).await?;
    let mut prepared_tracks = Vec::with_capacity(tracks.len());
    let mut playback_uris = Vec::with_capacity(tracks.len());
    let mut mapped_start = None;
    let mut skipped_count = 0;
    let mut files_missing_count = 0;
    let mut source_unavailable_count = 0;
    for (index, (track, resolved)) in tracks.into_iter().zip(resolved).enumerate() {
        let uri = match resolved {
            Ok(Ok(uri)) => uri,
            Ok(Err(away)) => {
                // The track clicked is never replaced by another.
                if explicit_selection && index == start_index {
                    return Err(server_lookup::refusal(&[away.skip()]));
                }
                continue;
            }
            Err(error) if is_individual_media_unavailable(&error) => {
                if explicit_selection && index == start_index {
                    return Err("PLAYBACK_SELECTED_TRACK_UNAVAILABLE".into());
                }
                skipped_count += 1;
                if error == "SQLITE_TRACK_UNAVAILABLE_OR_CHANGED" {
                    if let Some(MediaLocator::Local { uri }) = &track.media_locator {
                        // A disconnected source is checked first: its files are not "moved".
                        if sqlite_library.playback_locator_source_unavailable(uri) {
                            source_unavailable_count += 1;
                        } else if sqlite_library.playback_locator_file_missing(uri) {
                            files_missing_count += 1;
                        }
                    }
                }
                continue;
            }
            Err(error) => return Err(error),
        };
        if index == start_index { mapped_start = Some(prepared_tracks.len()); }
        prepared_tracks.push(track);
        playback_uris.push(uri);
    }
    let server_skips = servers.skips();
    if prepared_tracks.is_empty() {
        if !server_skips.is_empty() { return Err(server_lookup::refusal(&server_skips)); }
        // Every item was skipped and every one of them is gone from disk (a moved
        // or removed album): a distinct code lets the UI say so. Any other mix of
        // causes keeps the generic code.
        return Err(if skipped_count > 0 && source_unavailable_count == skipped_count { PLAYBACK_SOURCE_UNAVAILABLE }
            else if skipped_count > 0 && files_missing_count == skipped_count { PLAYBACK_FILES_MISSING }
            else { NO_PLAYABLE_PLAYLIST_ITEMS }.into());
    }
    Ok(PreparedPlaylistPlayback {
        tracks: prepared_tracks,
        playback_uris,
        start_index: mapped_start.unwrap_or(0),
        skipped_count,
        server_skips,
    })
}

/// What "add to queue" and "play next" put in the queue: what a play of the same
/// selection would, in the same order.
async fn resolve_queue_insert(
    tracks: Vec<TrackMetadata>,
    plex_client: &PlexClient,
    sqlite_library: &SqliteLibraryState,
    configured_roots: &[String],
    superseded: impl Fn() -> bool,
) -> Result<PreparedPlaylistPlayback, String> {
    resolve_playback_selection(tracks, 0, false, plex_client, sqlite_library, configured_roots, superseded)
        .await.inspect_err(|error| server_lookup::announce_queue_refusal(error))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct StartupMpdBinding {
    pid: u32,
    route_generation: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StartupQueueAttempt {
    Ready,
    Retryable,
    ReconcileOnly,
    Fatal,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StartupAttemptResult {
    Ready,
    Retryable,
    ReconcileOnly,
    Fatal,
    Cancelled,
}

fn capture_startup_mpd_binding(app: &AppHandle) -> Result<StartupMpdBinding, StartupAttemptResult> {
    let state = app.state::<SupervisorState>();
    let Ok(mut supervisor) = state.0.lock() else { return Err(StartupAttemptResult::Fatal) };
    match supervisor.observe_health() {
        Ok(MpdProcessObservation::Running) => {}
        Ok(MpdProcessObservation::NotRunning(_)) | Err(_) => return Err(StartupAttemptResult::Fatal),
    }
    let pid = supervisor.observed_process_pid().ok_or(StartupAttemptResult::Fatal)?;
    Ok(StartupMpdBinding { pid, route_generation: supervisor.audio_route_observation().generation })
}

fn startup_mpd_binding_is_current(supervisor: &mut MpdSupervisor, expected: StartupMpdBinding) -> bool {
    matches!(supervisor.observe_health(), Ok(MpdProcessObservation::Running))
        && supervisor.observed_process_pid() == Some(expected.pid)
        && supervisor.audio_route_observation().generation == expected.route_generation
}

#[cfg(target_os = "linux")]
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SacdPlaybackProgressEvent {
    intent: String,
    state: &'static str,
    sectors_indexed: u64,
    sectors_total: u64,
    source_bytes_read: u64,
    restored_from_cache: bool,
}

#[cfg(target_os = "linux")]
fn emit_sacd_playback_progress(
    app: &AppHandle,
    intent: &str,
    state: &'static str,
    progress: Option<&sonante_sqlite_catalog::SacdIndexProgress>,
) {
    let progress = progress.cloned();
    let _ = app.emit("sacd-playback-progress", SacdPlaybackProgressEvent {
        intent: intent.to_owned(),
        state,
        sectors_indexed: progress.as_ref().map_or(0, |value| value.sectors_indexed),
        sectors_total: progress.as_ref().map_or(0, |value| value.sectors_total),
        source_bytes_read: progress.as_ref().map_or(0, |value| value.source_bytes_read),
        restored_from_cache: progress.as_ref().is_some_and(|value| value.restored_from_cache),
    },
    );
}

#[cfg(target_os = "linux")]
async fn prepare_sacd_playback_session(
    app: &AppHandle,
    tracks: &[TrackMetadata],
    sqlite_library: &SqliteLibraryState,
    intent: &str,
    diagnostic: Option<&diagnostics::DevSpan>,
) -> Result<Option<Arc<sacd_http::SacdPlaybackSession>>, String> {
    if let Some(diagnostic) = diagnostic { diagnostic.phase("sacd.locator_validate"); }
    let mut seen = std::collections::HashSet::new();
    let mut locators = Vec::new();
    for track in tracks {
        let Some(MediaLocator::Local { uri }) = &track.media_locator else { continue ;
        };
        if !uri.starts_with("sqlite-sacd://") { continue; }
        let valid_stereo = sonante_sqlite_catalog::SacdTrackLocator::parse(uri)
            .is_ok_and(|locator| locator.area_slot == sonante_sqlite_catalog::SacdAreaSlot::Stereo);
        if !SqliteLibraryState::is_sqlite_sacd_locator(uri) {
            return Err("SACD_TRACK_LOCATOR_INVALID".into());
        }
        if !valid_stereo { return Err("SACD_MULTICHANNEL_PLAYBACK_UNSUPPORTED".into()); }
        if seen.insert(uri.clone()) { locators.push(uri.clone()); }
    }
    if locators.is_empty() { return Ok(None); }
    // SACD sessions are still explicit playback requests. Production builds
    // may use the qualified stereo path, but only while Local is enabled.
    music_sources::require_local()?;
    if locators.len() > 64 { return Err("SACD_PLAYBACK_SESSION_LIMIT".into()); }
    let (database_path, cache_directory) = sqlite_library.sacd_index_paths()?;
    let mut readers = Vec::with_capacity(locators.len());
    // Images already checked for provisional positions, and those that must be indexed first.
    let mut probed = std::collections::HashSet::new();
    let mut unindexed = std::collections::HashSet::new();
    let mut provisional = Vec::new();

    for locator in locators {
        if !sacd_playback_intent_current(app, intent) {
            emit_sacd_playback_progress(app, intent, "cancelled", None);
            return Err("PLAYBACK_SUPERSEDED".into());
        }
        let library = sqlite_library.clone();
        let locator_for_validation = locator.clone();
        if let Some(diagnostic) = diagnostic { diagnostic.phase("sacd.source_validate"); }
        tauri::async_runtime::spawn_blocking(move || {
            library.verify_sacd_playback_locator(&locator_for_validation)
        }).await.map_err(|_| "SACD_IMAGE_UNAVAILABLE_OR_CHANGED")??;

        let image = sonante_sqlite_catalog::SacdTrackLocator::parse(&locator)
            .map(|parsed| (parsed.source_id, parsed.relative_path))?;
        if !unindexed.contains(&image) {
            if let Some(diagnostic) = diagnostic { diagnostic.phase("sacd.reader_open"); }
            let (database, cache, track) = (database_path.clone(), cache_directory.clone(), locator.clone());
            let probe = probed.insert(image.clone());
            let ready = tauri::async_runtime::spawn_blocking(move || {
                let _reading = sacd_background::ForegroundRead::begin();
                sacd_media::open_playback_reader(&database, &cache, &track, probe)
            }).await.map_err(|_| "SACD_DSF_READER_FAILED")??;
            if let Some(reader) = ready {
                let library = sqlite_library.clone();
                let locator_for_validation = locator.clone();
                if let Some(diagnostic) = diagnostic { diagnostic.phase("sacd.source_revalidate"); }
                tauri::async_runtime::spawn_blocking(move || {
                    library.verify_sacd_playback_locator(&locator_for_validation)
                }).await.map_err(|_| "SACD_IMAGE_UNAVAILABLE_OR_CHANGED")??;
                if reader.is_provisional() { provisional.push(locator.clone()); }
                readers.push((locator, reader));
                continue;
            }
            unindexed.insert(image);
        }

        if let Some(diagnostic) = diagnostic { diagnostic.phase("sacd.index_open"); }
        let _hold = tauri::async_runtime::spawn_blocking(sacd_background::hold)
            .await.map_err(|_| "SACD_INDEX_FAILED")?;
        let mut worker = sacd_media::SacdIndexWorker::start(
            database_path.clone(),
            cache_directory.clone(),
            locator.clone(),
        )?;
        let mut last_progress = None;
        loop {
            if !sacd_playback_intent_current(app, intent) {
                worker.cancel();
                let _ = tauri::async_runtime::spawn_blocking(move || worker.join()).await;
                emit_sacd_playback_progress(app, intent, "cancelled", None);
                return Err("PLAYBACK_SUPERSEDED".into());
            }
            match worker.status() {
                sacd_media::SacdWorkerStatus::Indexing(progress) => {
                    if let Some(diagnostic) = diagnostic { diagnostic.phase("sacd.indexing"); }
                    if last_progress.as_ref() != Some(&progress) {
                        emit_sacd_playback_progress(app, intent, "indexing", Some(&progress));
                        last_progress = Some(progress);
                    }
                }
                sacd_media::SacdWorkerStatus::Ready(progress) => {
                    if let Some(diagnostic) = diagnostic { diagnostic.phase("sacd.index_ready"); }
                    emit_sacd_playback_progress(app, intent, "ready", Some(&progress));
                    let status = tauri::async_runtime::spawn_blocking(move || {
                        worker.join();
                        worker.status()
                    }).await.map_err(|_| "SACD_INDEX_FAILED")?;
                    if !matches!(status, sacd_media::SacdWorkerStatus::Ready(_)) {
                        return Err("SACD_INDEX_FAILED".into());
                    }
                    break;
                }
                sacd_media::SacdWorkerStatus::Failed(_) => {
                    if let Some(diagnostic) = diagnostic { diagnostic.phase("sacd.index_failed"); }
                    return Err("SACD_INDEX_FAILED".into());
                }
                sacd_media::SacdWorkerStatus::Obsolete(_) => {
                    if let Some(diagnostic) = diagnostic { diagnostic.phase("sacd.index_obsolete"); }
                    return Err("SACD_INDEX_OBSOLETE".into());
                }
                sacd_media::SacdWorkerStatus::Cancelled => {
                    if let Some(diagnostic) = diagnostic { diagnostic.phase("sacd.index_cancelled"); }
                    return Err("SACD_INDEX_CANCELLED".into());
                }
                sacd_media::SacdWorkerStatus::NotStarted => {}
            }
            tokio::time::sleep(Duration::from_millis(60)).await;
        }

        if !sacd_playback_intent_current(app, intent) {
            emit_sacd_playback_progress(app, intent, "cancelled", None);
            return Err("PLAYBACK_SUPERSEDED".into());
        }
        let database = database_path.clone();
        let cache = cache_directory.clone();
        let locator_for_reader = locator.clone();
        if let Some(diagnostic) = diagnostic { diagnostic.phase("sacd.reader_open"); }
        let reader = tauri::async_runtime::spawn_blocking(move || {
            sacd_media::open_cached_dsf_reader(
                &database,
                &cache,
                &locator_for_reader,
                sonante_sqlite_catalog::SacdIndexCancellation::default(),
            )
        }).await.map_err(|_| "SACD_DSF_READER_FAILED")??;

        let library = sqlite_library.clone();
        let locator_for_validation = locator.clone();
        if let Some(diagnostic) = diagnostic { diagnostic.phase("sacd.source_revalidate"); }
        tauri::async_runtime::spawn_blocking(move || {
            library.verify_sacd_playback_locator(&locator_for_validation)
        }).await.map_err(|_| "SACD_IMAGE_UNAVAILABLE_OR_CHANGED")??;
        readers.push((locator, reader));
    }

    if !sacd_playback_intent_current(app, intent) {
        emit_sacd_playback_progress(app, intent, "cancelled", None);
        return Err("PLAYBACK_SUPERSEDED".into());
    }
    if let Some(diagnostic) = diagnostic { diagnostic.phase("sacd.server_bind"); }
    let session = tauri::async_runtime::spawn_blocking(move || {
        sacd_http::SacdPlaybackSession::bind(readers)
            .map(Arc::new)
            .map_err(|_| "SACD_HTTP_SESSION_FAILED".to_owned())
    }).await.map_err(|_| "SACD_HTTP_SESSION_FAILED")??;
    if let Some(diagnostic) = diagnostic { diagnostic.phase("sacd.server_ready"); }
    emit_sacd_playback_progress(app, intent, "complete", None);
    for locator in provisional {
        sacd_background::schedule(database_path.clone(), cache_directory.clone(), locator);
    }
    Ok(Some(session))
}

#[cfg(target_os = "linux")]
fn sacd_playback_intent_current(app: &AppHandle, intent: &str) -> bool {
    let transactions = app.state::<ConfigTransactionState>();
    if transactions.shutdown_requested() || transactions.shutdown_started() { return false; }
    app.state::<AudioState>().0
        .lock()
        .is_ok_and(|audio| audio.validate_playback_intent(intent).is_ok())
}

#[cfg(target_os = "linux")]
fn install_sacd_transport_uris(
    tracks: &mut [TrackMetadata],
    session: Option<&Arc<sacd_http::SacdPlaybackSession>>,
) -> Result<(), String> {
    for track in tracks {
        let Some(MediaLocator::Local { uri }) = &track.media_locator else { continue ;
        };
        if !uri.starts_with("sqlite-sacd://") { continue; }
        let url = session.and_then(|session| session.url_for(uri))
            .ok_or_else(|| "SACD_PLAYBACK_SESSION_UNAVAILABLE".to_owned())?;
        track.uri = url.to_owned();
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn publish_sacd_queue_resource<T>(
    audio: &mut AudioEngine,
    session: Option<&Arc<sacd_http::SacdPlaybackSession>>,
    result: &Result<T, String>,
) {
    let Some(session) = session else { return };
    match result {
        Ok(_) => audio.adopt_queue_media_resource(session.clone()),
        Err(error) if error == "PLAYBACK_PERSISTENCE_FAILED" => {
            audio.adopt_queue_media_resource(session.clone())}
        Err(error) if error == "PLAYBACK_QUEUE_UNCERTAIN" => {
            audio.retain_uncertain_queue_media_resource(session.clone())}
        _ => {}
    }
}

fn validate_resolved_queue_length(track_count: usize, uri_count: usize) -> Result<(), String> {
    if track_count != uri_count { return Err("SQLITE_TRACK_RESOLUTION_UNCONFIRMED".into()); }
    Ok(())
}

#[cfg(test)]
mod queue_resolution_contract_tests {
    use super::{partition_startup_resolutions, validate_resolved_queue_length, TrackMetadata, MediaLocator};

    #[test]
    fn startup_resolution_skips_an_individually_unavailable_item() {
        let (kept, uris) = partition_startup_resolutions(vec![
            Ok("a".into()),
            Err("SQLITE_CUE_AUDIO_UNAVAILABLE_OR_CHANGED".into()),
            Ok("c".into()),
        ]).unwrap();
        assert_eq!(kept, vec![0, 2]);
        assert_eq!(uris, vec!["a".to_string(), "c".to_string()]);
    }

    #[test]
    fn startup_resolution_with_every_item_unavailable_is_an_empty_queue() {
        let (kept, uris) = partition_startup_resolutions(vec![
            Err("SQLITE_CUE_UNAVAILABLE_OR_CHANGED".into()),
            Err("SQLITE_TRACK_UNAVAILABLE_OR_CHANGED".into()),
        ]).unwrap();
        assert!(kept.is_empty() && uris.is_empty());
    }

    #[test]
    fn startup_sacd_check_drops_an_unavailable_image_and_keeps_other_items() {
        use super::retain_available_sacd_items;
        let track_with = |uri: String| TrackMetadata {
            title: "t".into(), artist: "a".into(), album: "b".into(), thumb: None, plex_image: None,
            media_locator: Some(MediaLocator::Local { uri }), uri: String::new(), duration: None,
        };
        let sacd = |n: u32| track_with(sonante_sqlite_catalog::SacdTrackLocator {
            source_id: 1, relative_path: format!("image-{n}.iso").into(),
            area_slot: sonante_sqlite_catalog::SacdAreaSlot::Stereo, track_number: 1, toc_fingerprint: 7,
        }.encode().unwrap());
        let plain = track_with("sqlite-track://fixture/a".into());
        let tracks = vec![plain.clone(), sacd(1), sacd(2), plain];
        let hex_of = |name: &str| name.bytes().map(|byte| format!("{byte:02x}")).collect::<String>();
        let kept = retain_available_sacd_items(&tracks, |uri| {
            if uri.contains(&hex_of("image-1.iso")) { Err("SACD_IMAGE_UNAVAILABLE_OR_CHANGED".into()) } else { Ok(()) }
        });
        assert_eq!(kept, Ok(vec![0, 2, 3]));
        let other = retain_available_sacd_items(&tracks, |_| Err("SACD_PLAYBACK_SESSION_UNAVAILABLE".into()));
        assert_eq!(other, Err("SACD_PLAYBACK_SESSION_UNAVAILABLE".to_string()));
    }

    #[test]
    fn startup_resolution_keeps_a_non_individual_error_retryable() {
        for error in ["SQLITE_LIBRARY_UNAVAILABLE", "VIEW_STALE: verify the source", "SACD_PLAYBACK_SESSION_UNAVAILABLE"] {
            let result = partition_startup_resolutions(vec![
                Ok("a".into()), Err("SQLITE_CUE_UNAVAILABLE_OR_CHANGED".into()), Err(error.into()),
            ]);
            assert_eq!(result.unwrap_err(), error);
        }
    }

    #[test]
    fn uri_pairing_check_remains_after_removing_the_intermediate_binding_pass() {
        assert!(validate_resolved_queue_length(0,0).is_ok());
        assert!(validate_resolved_queue_length(3,3).is_ok());
        assert_eq!(validate_resolved_queue_length(3,2).unwrap_err(),"SQLITE_TRACK_RESOLUTION_UNCONFIRMED");
    }
}

fn revalidate_sqlite_playback_bindings(
    tracks: &[TrackMetadata],
    uris: &[String],
    sqlite_library: &SqliteLibraryState,
    configured_roots: &[String],
) -> Result<(), String> {
    validate_resolved_queue_length(tracks.len(),uris.len())?;
    for (track, uri) in tracks.iter().zip(uris) {
        let Some(MediaLocator::Local { uri: locator }) = &track.media_locator else { continue ;
        };
        if locator.starts_with("sqlite-sacd://") {
            if !SqliteLibraryState::is_sqlite_sacd_locator(locator)
                || track.uri != *uri
                || !audio::is_sacd_dsf_transport_uri(uri)
            {
                return Err("SACD_TRACK_RESOLUTION_UNCONFIRMED".into());
            }
            music_sources::require_local()?;
            sqlite_library.verify_sacd_playback_locator(locator)?;
            continue;
        }
        if !locator.starts_with("sqlite-track://") && !locator.starts_with("sqlite-cue://") { continue; }
        if !SqliteLibraryState::is_sqlite_track_locator(locator) {
            return Err("SQLITE_TRACK_LOCATOR_INVALID".into());
        }
        if sqlite_library.resolve_playback_locator_with_roots(locator, configured_roots)? != *uri {
            return Err("SQLITE_TRACK_CHANGED_DURING_RESOLUTION".into());
        }
    }
    Ok(())
}

fn sacd_diagnostic_phase(diagnostic: Option<&diagnostics::DevSpan>, phase: &'static str) {
    if let Some(diagnostic) = diagnostic { diagnostic.phase(phase); }
}

async fn resolve_device_switch_queue(
    audio: &Mutex<AudioEngine>,
    plex_client: &PlexClient,
    sqlite_library: Option<&SqliteLibraryState>,
    configured_roots: &[String],
) -> Result<ResolvedDeviceSwitchQueue, String> {
    let captured = audio
        .lock()
        .map_err(|e| format!("Falha ao acessar a fila antes da troca de saída: {}", e))?
        .capture_device_switch_queue()?;
    let uris = resolve_playback_uris(captured.tracks(), plex_client, sqlite_library, configured_roots,
    ).await?;
    if let Some(library) = sqlite_library { revalidate_sqlite_playback_bindings(captured.tracks(), &uris, library, configured_roots)?; }
    captured.bind_resolved_uris(uris)
}

const PLEX_RETURN_INTERVAL: Duration = Duration::from_secs(30);

/// Puts the marked Plex tracks back, all of them once the server answers; `false` while it
/// does not. Under the same conditions as the tracks of a folder that returned: nothing is
/// playing and nobody asked for anything in the meantime.
#[cfg(target_os = "linux")]
async fn return_plex_queue_items(app: &AppHandle, intent: &str) -> bool {
    let Ok(client) = app.state::<PlexState>().0.lock().map(|client| client.clone()) else { return false };
    let audio = app.state::<AudioState>();
    let Ok(marked) = audio.0.lock().map(|audio| audio.unavailable_plex_occurrences()) else { return false };
    for (position, track) in marked {
        let Some(locator) = &track.media_locator else { continue };
        let Ok(uri) = client.saved_track_address(locator).await else { return false };
        let uri = plex_stream::for_engine(locator, uri);
        if source_quarantine::check_default_uri(&uri).is_err() { continue; }
        let Ok(binding) = capture_startup_mpd_binding(app) else { return false };
        let transactions = app.state::<ConfigTransactionState>();
        let Ok(_operation) = transactions.operations.try_begin_background() else { return false };
        let supervisor = app.state::<SupervisorState>();
        let Ok(mut supervisor) = supervisor.0.lock() else { return false };
        if !startup_mpd_binding_is_current(&mut supervisor, binding) { return false; }
        let Ok(mut audio) = audio.0.lock() else { return false };
        if audio.validate_playback_intent(intent).is_err() { return false; }
        match audio.reinsert_unavailable_occurrence(position, &track, &uri, binding.pid) {
            Ok(true) => eprintln!("[Audio] queue_item_returned position={position}"),
            // Something is playing: the next pass tries again.
            Ok(false) => return false,
            Err(error) => {
                eprintln!("[Audio] queue_item_return_unconfirmed cause={}", diagnostics::error_summary(&error));
                return false;
            }
        }
    }
    true
}

/// Looks at the engine twice a second for tracks it could not play.
#[cfg(target_os = "linux")]
fn watch_failed_tracks(app: AppHandle) {
    let (mut tail, mut watch) = (failed_track::LogTail::default(), failed_track::Watch::default());
    let mut errors = Vec::new();
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let transactions = app.state::<ConfigTransactionState>();
        if transactions.shutdown_requested() || transactions.shutdown_started() { return; }
        let Some(path) = stream_witness::engine_log() else { continue };
        errors.extend(tail.read(&path));
        errors.truncate(64);
        // A busy player is looked at later; the lines wait.
        let Some(now) = app.state::<AudioState>().0.try_lock().ok().and_then(|audio| audio.observe_playback(&errors)) else { continue };
        errors.clear();
        playback_notice::failed(watch.observe(now));
    }
}

// Check one marked occurrence per pass, rotating even if a source stays offline.
#[cfg(target_os = "linux")]
async fn watch_unavailable_sqlite_queue_items(app: AppHandle) {
    let mut previous_position = None;
    let mut plex_asked_at: Option<Instant> = None;
    loop {
        tokio::time::sleep(Duration::from_secs(5)).await;
        let transactions = app.state::<ConfigTransactionState>();
        if transactions.shutdown_requested() || transactions.shutdown_started() { return; }
        if app.state::<Arc<direct_playback::Gate>>().startup() != direct_playback::StartupPlayback::Ready {
            continue;
        }
        let audio = app.state::<AudioState>();
        let Some((position, track, intent)) = audio.0.lock().ok().and_then(|audio| {
            audio.unavailable_occurrence_after(previous_position)
                .map(|(position, track)| (position, track, audio.current_playback_intent()))
        }) else { continue };
        previous_position = Some(position);
        if matches!(track.media_locator, Some(MediaLocator::Plex { .. })) {
            // Less often than a folder: while the server is away each question searches for it.
            if plex_asked_at.is_none_or(|at| at.elapsed() >= PLEX_RETURN_INTERVAL) {
                plex_asked_at = Some(Instant::now());
                if return_plex_queue_items(&app, &intent).await { plex_asked_at = None; }
            }
            continue;
        }
        let Some(MediaLocator::Local { uri }) = &track.media_locator else { continue };
        let Ok(Some(source_id)) = SqliteLibraryState::sqlite_locator_source_id(uri) else { continue };
        let Ok(binding) = capture_startup_mpd_binding(&app) else { continue };
        let catalog = app.state::<SqliteLibraryState>().inner().clone();
        // Pin the generation before resolving. Filesystem work stays outside the
        // playback lock and shares the startup pool's hard-NFS limits.
        let Ok(generations) = catalog.playback_source_generations(std::slice::from_ref(&track)) else { continue };
        let roots = match app.state::<ConfigState>().0.lock() {
            Ok(config) => config.local_folders.clone(),
            Err(_) => continue,
        };
        let locator = uri.clone();
        let source_catalog = catalog.clone();
        let Ok(probe) = spawn_startup_source_probe(source_id, vec![position], move || {
            vec![(position, source_catalog.resolve_playback_locator_with_roots(&locator, &roots))]
        }) else { continue };
        let results = probe.collect(tokio::time::Instant::now() + STARTUP_SOURCE_PROBE_TIMEOUT).await;
        let Some((_, Ok(resolved))) = results.into_iter().next() else { continue };
        let Ok(_operation) = transactions.operations.try_begin_background() else { continue };
        let supervisor = app.state::<SupervisorState>();
        let Ok(mut supervisor) = supervisor.0.lock() else { continue };
        if !startup_mpd_binding_is_current(&mut supervisor, binding) { continue; }
        let Ok(mut audio) = audio.0.lock() else { continue };
        if audio.validate_playback_intent(&intent).is_err()
            || app.state::<Arc<direct_playback::Gate>>().startup() != direct_playback::StartupPlayback::Ready
        {
            continue;
        }
        let result = catalog.with_playback_generation_guard(&generations, || {
            audio.reinsert_unavailable_occurrence(position, &track, &resolved, binding.pid)
        });
        match result {
            Ok(true) => eprintln!("[Audio] queue_item_returned position={position}"),
            Err(error) => eprintln!("[Audio] queue_item_return_unconfirmed cause={}", diagnostics::error_summary(&error)),
            Ok(false) => {}
        }
    }
}

async fn restore_cached_queue_after_ready(
    app: AppHandle,
    expected: StartupMpdBinding,
    total_deadline: Instant,
    allow_mutation: bool,
) -> StartupQueueAttempt {
    let transactions = app.state::<ConfigTransactionState>();
    if transactions.shutdown_requested() || transactions.shutdown_started() {
        return StartupQueueAttempt::Cancelled;
    }
    let supervisor_state = app.state::<SupervisorState>();
    {
        let Ok(mut supervisor) = supervisor_state.0.lock() else { return StartupQueueAttempt::Fatal };
        if !startup_mpd_binding_is_current(&mut supervisor, expected) {
            eprintln!("[Audio] startup_queue_retry=aborted cause=mpd_process_changed_or_exited");
            return StartupQueueAttempt::Fatal;
        }
    }
    let audio_state = app.state::<AudioState>();
    let (queue, restore_intent) = match audio_state.0.lock() {
        Ok(audio) if audio.startup_queue_pending() => {
            (audio.startup_queue_references(), audio.current_playback_intent())
        }
        Ok(_) => return StartupQueueAttempt::Ready,
        Err(_) => return StartupQueueAttempt::Fatal,
    };
    let plex_client = match app.state::<PlexState>().0.lock() {
        Ok(plex) => plex.clone(),
        Err(_) => return StartupQueueAttempt::Fatal,
    };
    let resolve_clock = Instant::now();
    let sqlite_library = app.state::<SqliteLibraryState>().clone();
    let context_clock = Instant::now();
    let configured_roots = match app.state::<ConfigState>().0.lock() {
        Ok(config) => config.local_folders.clone(),
        Err(_) => {
            local_diagnostics::record_unparented_result(
                local_diagnostics::Stage::QueueResolveContext,
                context_clock.elapsed(), Some("QUEUE_CONTEXT_UNAVAILABLE"), None,
            );
            return StartupQueueAttempt::Fatal;
        }
    };
    local_diagnostics::record_unparented_result(local_diagnostics::Stage::QueueResolveContext,
        context_clock.elapsed(), None, None);
    #[cfg(target_os = "linux")]
    let mut sacd_session: Option<Arc<sacd_http::SacdPlaybackSession>> = None;
    let resolve = async {
        let mut rebound = queue.clone();
        if rebound.iter().any(|track| matches!(track.media_locator, Some(MediaLocator::Navidrome { .. }))) {
            music_sources::require_tracks(&rebound)?;
            let started = Instant::now();
            let status = navidrome::navidrome_status(app.clone()).await;
            local_diagnostics::record_unparented_result(local_diagnostics::Stage::QueueResolveNavidromeStatus,
                started.elapsed(), status.as_ref().err().map(String::as_str), None);
            status?;
            local_diagnostics::timed(local_diagnostics::Stage::QueueResolveNavidromeBinding,
                || navidrome::bind_tracks(&mut rebound))?;
        }
        if rebound.iter().any(|track| matches!(track.media_locator, Some(MediaLocator::Jellyfin { .. }))) {
            music_sources::require_tracks(&rebound)?;
            jellyfin::jellyfin_status(app.clone()).await?;
            jellyfin::bind_tracks(&mut rebound)?;
        }
        // An SACD image that is individually unavailable is dropped before the
        // playback session is prepared, like any other individual item.
        let sacd_kept = retain_available_sacd_items(&rebound, |uri| sqlite_library.verify_sacd_playback_locator(uri).map(drop))?;
        if sacd_kept.len() != rebound.len() {
            rebound = sacd_kept.iter().map(|index| rebound[*index].clone()).collect();
        }
        #[cfg(target_os = "linux")]
        {
            let started = Instant::now();
            let prepared = prepare_sacd_playback_session(&app, &rebound, &sqlite_library, &restore_intent, None).await;
            local_diagnostics::record_unparented_result(local_diagnostics::Stage::QueueResolveSacdPreparation,
                started.elapsed(), prepared.as_ref().err().map(String::as_str), None);
            sacd_session = prepared?;
            install_sacd_transport_uris(&mut rebound, sacd_session.as_ref())?;
        }
        #[cfg(not(target_os = "linux"))]
        if rebound.iter().any(|track| matches!(&track.media_locator,
            Some(MediaLocator::Local { uri }) if uri.starts_with("sqlite-sacd://"))) {
            return Err("SACD_PLAYBACK_REQUIRES_LINUX".into());
        }
        let started = Instant::now();
        let resolved_uris = resolve_startup_playback_uris(&rebound, &plex_client, Some(&sqlite_library), &configured_roots).await;
        local_diagnostics::record_unparented_result(local_diagnostics::Stage::QueueResolvePlaybackUris,
            started.elapsed(), resolved_uris.as_ref().err().map(String::as_str), None);
        let (resolved_kept, uris) = resolved_uris?;
        if resolved_kept.len() != rebound.len() {
            rebound = resolved_kept.iter().map(|index| rebound[*index].clone()).collect();
        }
        // Indexes into the saved queue: SACD pre-filter first, then resolution.
        let kept: Vec<usize> = resolved_kept.iter().map(|index| sacd_kept[*index]).collect();
        if kept.len() != queue.len() {
            eprintln!("[Audio] startup_queue_skipped_unavailable={} kept={}", queue.len() - kept.len(), kept.len());
        }
        validate_resolved_queue_length(rebound.len(), uris.len())?;
        for (track, uri) in rebound.iter_mut().zip(&uris) {
            if matches!(&track.media_locator, Some(MediaLocator::Local { uri })
                if SqliteLibraryState::is_sqlite_track_locator(uri) || SqliteLibraryState::is_sqlite_sacd_locator(uri)) {
                track.uri = uri.clone();
            }
        }
        let source_generations = local_diagnostics::timed(local_diagnostics::Stage::QueueResolveSourceGenerations,
            || sqlite_library.playback_source_generations(&rebound))?;
        Ok::<_, String>((rebound, uris, source_generations, kept))
    };
    let resolved = tokio::time::timeout_at(tokio::time::Instant::from_std(total_deadline), resolve).await
        .unwrap_or_else(|_| Err("STARTUP_QUEUE_RECOVERY_DEADLINE".into()));
    local_diagnostics::record(local_diagnostics::Stage::QueueResolve, resolve_clock.elapsed(),
        resolved.as_ref().err().map(String::as_str));

    match resolved {
        Ok((rebound, uris, source_generations, kept)) => {
            let Ok(_operation) = transactions.operations.try_begin_background() else {
                if transactions.shutdown_requested() || transactions.shutdown_started() {
                    return StartupQueueAttempt::Cancelled;
                }
                return StartupQueueAttempt::Retryable;
            };
            let Ok(mut supervisor) = supervisor_state.0.lock() else { return StartupQueueAttempt::Fatal };
            if !startup_mpd_binding_is_current(&mut supervisor, expected) {
                eprintln!("[Audio] startup_queue_retry=aborted cause=mpd_process_changed_or_exited");
                return StartupQueueAttempt::Fatal;
            }
            match audio_state.0.lock() {
                Ok(mut audio) => {
                    let mut disposition = None;
                    let apply = local_diagnostics::timed(local_diagnostics::Stage::QueueApply, || {
                        let result = sqlite_library.with_playback_generation_guard(&source_generations, || {
                            local_diagnostics::timed(local_diagnostics::Stage::QueueApplySqliteValidation,
                                || revalidate_sqlite_playback_bindings(&rebound, &uris, &sqlite_library, &configured_roots))?;
                            music_sources::with_bound_tracks(rebound, |tracks| {
                                audio.restore_startup_queue_subset_with_recovery(
                                    &queue, &kept, tracks, &uris, expected.pid, total_deadline, allow_mutation,
                                ).map_err(|failure| {
                                    disposition = Some(failure.disposition);
                                    failure.cause
                                })
                            })
                        });
                        #[cfg(target_os = "linux")]
                        if result.is_err() {
                            if let Some(session) = sacd_session.as_ref() {
                                audio.retain_uncertain_queue_media_resource(session.clone());
                            }
                        } else {
                            publish_sacd_queue_resource(&mut audio, sacd_session.as_ref(), &result);
                        }
                        result
                    });
                    match apply {
                        Ok(()) => {
                            if let Err(error) = audio.persist_unavailable_queue_occurrences() {
                                eprintln!("[Audio] unavailable_queue_cache_not_saved cause={}",
                                    crate::diagnostics::error_summary(&error));
                            }
                            StartupQueueAttempt::Ready
                        }
                        Err(error) => {
                            eprintln!("[Audio] startup_queue_attempt=retry cause={}", crate::diagnostics::error_summary(&error));
                            match disposition.unwrap_or(audio::StartupQueueRetryDisposition::Fatal) {
                                audio::StartupQueueRetryDisposition::SafeToRetry => StartupQueueAttempt::Retryable,
                                audio::StartupQueueRetryDisposition::ReconcileOnly => StartupQueueAttempt::ReconcileOnly,
                                audio::StartupQueueRetryDisposition::Fatal => StartupQueueAttempt::Fatal,
                            }
                        }
                    }
                }
                Err(_) => StartupQueueAttempt::Fatal,
            }
        }
        Err(error) => {
            eprintln!("[Audio] startup_queue_resolve=retry cause={}", crate::diagnostics::error_summary(&error));
            if error == "STARTUP_QUEUE_RECOVERY_DEADLINE" {
                StartupQueueAttempt::Retryable
            } else {
                StartupQueueAttempt::Retryable
            }
        }
    }
}

const INDEX_COVERAGE_EVENT: &str = "local-library-index-coverage";
#[tauri::command]
fn get_local_index_coverage(app: AppHandle) -> index_coverage::Snapshot {
    let folders = app.state::<ConfigState>().0
        .lock().map(|c| c.local_folders.clone()).unwrap_or_default();
    app.state::<index_coverage::State>().snapshot(&folders)
}
fn publish_index_coverage(app: &AppHandle, token:u64, folders:&[String], report:index_coverage::Report,
) {
    if let Some(snapshot) = app.state::<index_coverage::State>().publish(token, folders, report) {
        if app.emit(INDEX_COVERAGE_EVENT, snapshot).is_err() { eprintln!("[Mirror] coverage_notification=unavailable"); }
    }
}
fn inherit_index_coverage(app:&AppHandle,token:u64,folders:&[String]) {
    if let Some(snapshot)=app.state::<index_coverage::State>().inherit(token,folders){if app.emit(INDEX_COVERAGE_EVENT,snapshot).is_err(){eprintln!("[Mirror] coverage_notification=unavailable");}}
}
fn covered_index_recovery(outcome:RestorePreviousOutcome, check:Option<&index_coverage::Check>,socket:&str,
)->Result<RestorePreviousOutcome,String>{
    match outcome {
        RestorePreviousOutcome::SkippedForShutdown|RestorePreviousOutcome::CancelledDuringRecovery=>{
            Ok(RestorePreviousOutcome::CancelledDuringRecovery)}
        outcome=>{if let Some(check)=check{check.verify_recovered(socket)?;}Ok(outcome)}
    }
}
fn prepare_index_check(socket:&str, inventory:index_coverage::Inventory, ids:std::collections::BTreeSet<String>, mut shutdown:impl FnMut()->bool, before:Option<std::collections::HashSet<String>>,
) -> Result<index_coverage::Check,String> {
    if shutdown() { return Err(library_refresh::CANCELLED.into()); }
    if let Some(before) = before { return index_coverage::Check::from_catalog(inventory, index_coverage::Catalog::from_records(before)?, ids,
        ); }
    match AudioEngine::wait_for_managed_mpd_update(socket, None, MANUAL_RESCAN_POLL_INTERVAL, &mut shutdown,
    ) {
        Ok(MpdRefreshCompletion::Completed) => {}Err(()) => return Err(library_refresh::CANCELLED.into()),
        Ok(_) => return Err("LOCAL_INDEX_PREVIOUS_UNAVAILABLE".into()),
    }
    index_coverage::Check::prepare(inventory, socket, ids)
}

#[tauri::command]
fn get_local_watch_needs_check(watcher: State<LocalWatcherState>) -> bool { watcher.needs_check() }

fn local_watch_needs_check(app: &AppHandle, reason: &'static str) {
    match local_watcher::notice_needs_check(reason) {
        None => {
            eprintln!("[Watcher] changes_pending; external changes await an explicit Check for changes; no automatic catalog update");
            return;
        }
        Some(false) => { let _ = app.emit("local-library-watch-ready", ()); return; }
        Some(true) => {}
    }
    app.state::<LocalWatcherState>().mark_needs_check();
    eprintln!("[Watcher] needs_check={reason}; automatic monitoring stopped or unavailable; manual rescan after writes/sources are stable");
    let _ = app.emit("local-library-watch-needs-check", ());
}

fn current_local_watch_context(app: &AppHandle) -> Result<local_changes::Context, String> {
    let folders = app.state::<ConfigState>().0
        .lock().map_err(|_| "LOCAL_WATCH_CONFIG_UNAVAILABLE")?.local_folders.clone();
    watch_context_for(&MpdSupervisor::library_dir(), &folders, source_quarantine::catalog_check_active()?)
}

// A partial (quarantined) session must not canonicalize or watch recursively
// the configured roots: a doubtful mount can block the syscall indefinitely.
// The caller already maps this error to the "needs check" state.
fn watch_context_for(library: &Path, folders: &[String], partial_session: bool) -> Result<local_changes::Context, String> {
    if partial_session { return Err("LOCAL_WATCH_PARTIAL_SESSION".into()); }
    local_changes::Context::capture(library, folders)
}

#[cfg(test)]
mod partial_watch_tests {
    use super::*;

    #[test]
    fn partial_session_never_touches_configured_roots_for_the_watcher() {
        let temp = tempfile::tempdir().unwrap();
        let missing = temp.path().join("doubtful-mount").to_string_lossy().into_owned();
        let library = temp.path().join("library");
        assert_eq!(watch_context_for(&library, &[missing.clone()], true).err().as_deref(), Some("LOCAL_WATCH_PARTIAL_SESSION"));
        // Full sessions keep the previous behaviour (roots unavailable here).
        assert_ne!(watch_context_for(&library, &[missing], false).err().as_deref(), Some("LOCAL_WATCH_PARTIAL_SESSION"));
    }
}

fn install_saved_folders_watcher(app: &AppHandle, prepared: Option<local_watcher::PreparedWatch>, removal: bool,
) {
    if !removal { install_committed_local_watcher(app, prepared); return; }
    // Match manual-only startup: do not start a recursive reader merely to
    // remove a source. A reader already present keeps its survivor watches.
    let watcher=app.state::<LocalWatcherState>();
    if !watcher.running() { return; }
    let result=current_local_watch_context(app).and_then(|context|watcher.install(context,None));
    if result.is_err() && !app.state::<ConfigTransactionState>().shutdown_requested() {
        local_watch_needs_check(app,"confirmed_removal_subscription_unconfirmed");
    }
}

fn install_committed_local_watcher(app: &AppHandle, prepared: Option<local_watcher::PreparedWatch>,
) {
    if !music_sources::local() { return; }
    let result = current_local_watch_context(app).and_then(|context| app.state::<LocalWatcherState>().install(context, prepared));
    if result.is_err() && !app.state::<ConfigTransactionState>().shutdown_requested() {
        local_watch_needs_check(app, "confirmed_subscription_install_failed");
    } else if result.is_ok() && !app.state::<LocalWatcherState>().running() {
        start_local_watcher(app);
    }
}

#[cfg(test)]
fn run_local_content_coverage(socket:&str,plan:&local_media::mirror::ManagedRefreshPlan,inventory:index_coverage::Inventory,library:&Path,shutdown:impl Fn()->bool,
)->Result<index_coverage::Report,String>{
    let ids=inventory.source_ids();
    let check=prepare_index_check(socket,inventory,ids,&shutdown,None)?;
    let report=std::cell::RefCell::new(None);
    match library_refresh::refresh_inspected(socket,plan,true,&shutdown,true,||{
        let(result,_)=check.finish_at(socket,library)?;*report.borrow_mut()=Some(result);Ok(())
    })? {
        library_refresh::Outcome::Cancelled=>Err(library_refresh::CANCELLED.into()),
        library_refresh::Outcome::Completed=>{
            report.into_inner().ok_or(index_coverage::INVALID.into())}
    }
}
fn start_local_watcher(app: &AppHandle) {
    if !music_sources::local() { return; }
    let notice_app = app.clone();
    let watcher_app = app.clone();
    let result = current_local_watch_context(app).and_then(|context| {
        app.state::<LocalWatcherState>().start_context(context,
        // Normal external changes are informational. Source/context failures
        // remain actionable alarms. Neither path publishes a generation or
        // updates the MPD database without a user action.
        move |batch| {
            use local_watcher::Reconcile;
            let folders = match watcher_app.state::<ConfigState>().0.lock() {
                Ok(config) => config.local_folders.clone(), Err(_) => return Reconcile::Blocked,
            };
            if !batch.context.is_current(&MpdSupervisor::library_dir(), &folders) { return Reconcile::Blocked; }
            local_watcher::reconcile_manual_changes(
                &watcher_app.state::<LocalWatcherState>().own_writes, batch,
            )
        },
        move |reason| local_watch_needs_check(&notice_app, reason),
        )
    });
    if result.is_err() { local_watch_needs_check(app, "start_failed"); }
}

#[tauri::command]
async fn retry_audio_startup(app: AppHandle) -> Result<(), String> {
    let gate = app.state::<Arc<direct_playback::Gate>>();
    if !gate.begin_startup_retry() { return Err("PLAYBACK_STARTUP_PENDING".into()); }
    if complete_startup_after_ready(app, true).await { Ok(()) }
    else { Err("PLAYBACK_STARTUP_RECOVERY_REQUIRED".into()) }
}

const STARTUP_RETRY_BACKOFF: [Duration; 6] = [
    Duration::from_millis(100), Duration::from_millis(250),
    Duration::from_millis(500), Duration::from_secs(1),
    Duration::from_secs(2), Duration::from_secs(2),
];

fn startup_retry_delay(index: usize) -> Duration {
    STARTUP_RETRY_BACKOFF[index.min(STARTUP_RETRY_BACKOFF.len() - 1)]
}

async fn with_startup_recovery<F: std::future::Future<Output = StartupAttemptResult>>(
    manual: bool,
    deadline: Instant,
    mut should_abort: impl FnMut() -> bool,
    mut attempt: impl FnMut(bool, bool, Instant) -> F,
) -> StartupAttemptResult {
    let mut retry = manual;
    let mut allow_mutation = true;
    let mut retry_index = 0usize;
    let mut logged_recovery = false;
    loop {
        if should_abort() { return StartupAttemptResult::Cancelled; }
        if Instant::now() >= deadline { return StartupAttemptResult::Retryable; }
        let result = attempt(retry, allow_mutation, deadline).await;
        match result {
            StartupAttemptResult::Ready | StartupAttemptResult::Fatal | StartupAttemptResult::Cancelled => return result,
            StartupAttemptResult::Retryable => allow_mutation = true,
            StartupAttemptResult::ReconcileOnly => allow_mutation = false,
        }
        if manual { return result; }
        if !logged_recovery {
            eprintln!("[Audio] startup_recovery=automatic_attempt budget_ms={}",
                deadline.saturating_duration_since(Instant::now()).as_millis());
            logged_recovery = true;
        }
        if should_abort() { return StartupAttemptResult::Cancelled; }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() { return result; }
        tokio::time::sleep(startup_retry_delay(retry_index).min(remaining)).await;
        retry_index = retry_index.saturating_add(1);
        retry = true;
    }
}

async fn complete_startup_after_ready(app: AppHandle, manual: bool) -> bool {
    let deadline = Instant::now() + STARTUP_QUEUE_RECOVERY_BUDGET;
    let binding = match capture_startup_mpd_binding(&app) {
        Ok(binding) => binding,
        Err(_) => {
            finish_startup_playback(&app, StartupAttemptResult::Fatal);
            return false;
        }
    };
    let transactions = app.state::<ConfigTransactionState>();
    let result = with_startup_recovery(manual, deadline,
        || transactions.shutdown_requested() || transactions.shutdown_started(),
        |retry, allow_mutation, deadline| run_audio_startup_attempt(app.clone(), binding, retry, allow_mutation, deadline),
    ).await;
    if result != StartupAttemptResult::Ready && result != StartupAttemptResult::Cancelled {
        let saved_queue_failed = app.state::<AudioState>().0.lock()
            .is_ok_and(|audio| audio.ensure_startup_queue_ready().is_err());
        if saved_queue_failed && (null_output_test_mode()
            || equalizer_commands::restore_desired_on_startup(app.clone()).await)
        {
            record_startup_failure(&app.state::<AudioState>().0, false);
            finish_startup_playback(&app, StartupAttemptResult::Ready);
            return true;
        }
    }
    finish_startup_playback(&app, result);
    result == StartupAttemptResult::Ready
}

/// True only when the supervisor owns no engine process at all.
fn supervisor_confirms_engine_absent(app: &AppHandle) -> bool {
    let state = app.state::<SupervisorState>();
    let Ok(mut supervisor) = state.0.lock() else { return false };
    matches!(supervisor.observe_health(), Ok(MpdProcessObservation::NotRunning(_)))
}

fn declare_engine_absence_if_confirmed(app: &AppHandle) {
    settle_engine_absence(&app.state::<AudioState>().0, supervisor_confirms_engine_absent(app));
}

/// The engine-state half of the absence declaration, free of the AppHandle so the
/// route-recovery sequence can be exercised end to end with synthetic engines.
fn settle_engine_absence(audio: &Mutex<AudioEngine>, confirmed_absent: bool) -> bool {
    if !confirmed_absent { return false; }
    audio.lock().map(|mut audio| audio.declare_engine_unavailable()).unwrap_or(false)
}

/// Startup could not reach Ready: record why, without turning an absent engine
/// into a lost queue or an unproven queue into a recoverable one.
fn record_startup_failure(audio: &Mutex<AudioEngine>, engine_absent: bool) {
    if let Ok(mut audio) = audio.lock() {
        if engine_absent {
            audio.fail_startup_queue_restore_engine_absent();
        } else {
            audio.fail_startup_queue_restore();
        }
    }
}

fn finish_startup_playback(app: &AppHandle, result: StartupAttemptResult) {
    if result == StartupAttemptResult::Cancelled { return; }
    use direct_playback::StartupPlayback;
    let ready = result == StartupAttemptResult::Ready;
    if !ready {
        record_startup_failure(&app.state::<AudioState>().0, supervisor_confirms_engine_absent(app));
        eprintln!("[Audio] startup_recovery=exhausted intervention_required=true");
    }
    app.state::<Arc<direct_playback::Gate>>().set_startup(
        if ready { StartupPlayback::Ready } else { StartupPlayback::RecoveryRequired }
    );
    local_diagnostics::set_startup_playback_control(if ready { "available" } else { "recovery_required" });
}

async fn run_audio_startup_attempt(
    app: AppHandle,
    binding: StartupMpdBinding,
    retry: bool,
    allow_mutation: bool,
    deadline: Instant,
) -> StartupAttemptResult {
    let transactions = app.state::<ConfigTransactionState>();
    if transactions.shutdown_requested() || transactions.shutdown_started() { return StartupAttemptResult::Cancelled; }
    if retry {
        let audio_state = app.state::<AudioState>();
        let Ok(mut audio) = audio_state.0.lock() else { return StartupAttemptResult::Fatal };
        audio.retry_startup_queue_restore();
    }
    let process_current = {
        let supervisor_state = app.state::<SupervisorState>();
        let Ok(mut supervisor) = supervisor_state.0.lock() else { return StartupAttemptResult::Fatal };
        startup_mpd_binding_is_current(&mut supervisor, binding)
    };
    if !process_current {
        return StartupAttemptResult::Fatal;
    }
    attempt_audio_startup(app, binding, allow_mutation, deadline).await
}

async fn attempt_audio_startup(
    app: AppHandle,
    binding: StartupMpdBinding,
    allow_mutation: bool,
    deadline: Instant,
) -> StartupAttemptResult {
    // An indexed library opens from its saved database. Restoring the logical
    // queue must not register a recursive watcher, enumerate source contents,
    // rebuild the mirror or schedule an MPD update/rescan.
    let started = std::time::Instant::now();
    let queue_attempt = restore_cached_queue_after_ready(app.clone(), binding, deadline, allow_mutation).await;
    let queue_result = match queue_attempt {
        StartupQueueAttempt::Ready => "restored",
        StartupQueueAttempt::Retryable | StartupQueueAttempt::ReconcileOnly | StartupQueueAttempt::Fatal
            | StartupQueueAttempt::Cancelled => "failed",
    };
    if queue_attempt == StartupQueueAttempt::Cancelled { return StartupAttemptResult::Cancelled; }
    let queue_ready = if queue_attempt == StartupQueueAttempt::Ready {
        app.state::<AudioState>().0.lock().is_ok_and(|audio| audio.ensure_startup_queue_ready().is_ok())
    } else { false };
    let queue_failure = match queue_attempt {
        StartupQueueAttempt::Retryable => Some(StartupAttemptResult::Retryable),
        StartupQueueAttempt::ReconcileOnly => Some(StartupAttemptResult::ReconcileOnly),
        StartupQueueAttempt::Fatal => Some(StartupAttemptResult::Fatal),
        StartupQueueAttempt::Ready | StartupQueueAttempt::Cancelled => None,
    };
    if let Some(failure) = queue_failure {
        local_diagnostics::record_result(local_diagnostics::Stage::QueueRestoreAttempt, started.elapsed(), None, Some(queue_result));
        local_diagnostics::set_startup_queue_restore(queue_result);
        eprintln!("[Audio] startup_attempt queue={queue_result} route_ready=false");
        return failure;
    }
    // A pending or failed queue is not a failed EQ transition. Attempt the
    // desired route only after queue proof, including on an explicit retry.
    let route_ready = queue_ready && (null_output_test_mode()
        || equalizer_commands::restore_desired_on_startup(app.clone()).await);
    local_diagnostics::record_result(
        local_diagnostics::Stage::QueueRestoreAttempt,
        started.elapsed(),
        None,
        Some(queue_result),
    );
    local_diagnostics::set_startup_queue_restore(queue_result);
    eprintln!("[Audio] startup_attempt queue={queue_result} route_ready={route_ready}");
    if route_ready { StartupAttemptResult::Ready }
    else if app.state::<ConfigTransactionState>().shutdown_requested() || app.state::<ConfigTransactionState>().shutdown_started() {
        StartupAttemptResult::Cancelled
    } else if Instant::now() >= deadline { StartupAttemptResult::Retryable }
    else { StartupAttemptResult::Retryable }
}

#[test]
fn startup_recovery_retries_progressively_until_confirmed_or_shutdown() {
    tauri::async_runtime::block_on(async {
        assert_eq!(STARTUP_QUEUE_RECOVERY_BUDGET, Duration::from_secs(30));
        assert_eq!(startup_retry_delay(0), Duration::from_millis(100));
        assert_eq!(startup_retry_delay(1), Duration::from_millis(250));
        assert!(startup_retry_delay(2) < startup_retry_delay(3));

        let deadline = Instant::now() + Duration::from_secs(2);
        let mut attempted = Vec::new();
        let result = with_startup_recovery(false, deadline, || false, |retry, may_mutate, _| {
            attempted.push((retry, may_mutate));
            std::future::ready(if retry { StartupAttemptResult::Ready } else { StartupAttemptResult::Retryable })
        }).await;
        assert_eq!(result, StartupAttemptResult::Ready);
        assert_eq!(attempted, vec![(false, true), (true, true)]);

        let mut attempted = Vec::new();
        let result = with_startup_recovery(false, deadline, || false, |retry, may_mutate, _| {
            attempted.push((retry, may_mutate));
            std::future::ready(if retry { StartupAttemptResult::Ready } else { StartupAttemptResult::ReconcileOnly })
        }).await;
        assert_eq!(result, StartupAttemptResult::Ready);
        assert_eq!(attempted, vec![(false, true), (true, false)]);

        let abort = std::cell::Cell::new(false);
        let mut calls = 0;
        let result = with_startup_recovery(false, deadline, || abort.get(), |_, _, _| {
            calls += 1;
            abort.set(true);
            std::future::ready(StartupAttemptResult::Retryable)
        }).await;
        assert_eq!(result, StartupAttemptResult::Cancelled);
        assert_eq!(calls, 1);

        let start = Instant::now();
        let short_deadline = start + Duration::from_millis(180);
        let mut calls = 0;
        let result = with_startup_recovery(false, short_deadline, || false, |_, _, _| {
            calls += 1;
            std::future::ready(StartupAttemptResult::Retryable)
        }).await;
        assert_eq!(result, StartupAttemptResult::Retryable);
        assert!(calls >= 2);
        assert!(start.elapsed() < Duration::from_millis(350));

        let mut calls = 0;
        let result = with_startup_recovery(true, deadline, || false, |retry, allow_mutation, _| {
            calls += 1;
            assert!(retry && allow_mutation);
            std::future::ready(StartupAttemptResult::Retryable)
        }).await;
        assert_eq!(result, StartupAttemptResult::Retryable);
        assert_eq!(calls, 1);
    });
}

// Queue edits prepare media outside locks, then enter the existing nonblocking
// lifecycle reservation. They never authorize initial/addition playback or gain.
#[tauri::command]
async fn enqueue_tracks(app: AppHandle, tracks: Vec<TrackMetadata>, placement: audio::QueueInsertPlacement, intent: Option<String>,
) -> Result<usize, String> {
    enqueue_tracks_impl(app, tracks, placement, intent, None).await
}

async fn enqueue_tracks_impl(app: AppHandle, mut tracks: Vec<TrackMetadata>, placement: audio::QueueInsertPlacement,
    intent: Option<String>, remote_request: Option<(String, remote::Guard)>,
) -> Result<usize, String> {
    AudioEngine::validate_queue_insert_tracks(&tracks)?;
    let token = admit_or_validate_playback(&app.state::<AudioState>().0, &app.state::<ConfigTransactionState>(), intent,
    )?;
    if initial_playback_context(&app.state::<ConfigTransactionState>(), Some(&token))?.is_some() { return Err(initial_plex_playback::WAIT.into()); }
    music_sources::bind_accounts(&app, &mut tracks).await?;
    let client = app.state::<PlexState>().0
        .lock().map_err(|_| "QUEUE_INSERT_UNAVAILABLE")?.clone();
    let sqlite_library = app.state::<SqliteLibraryState>().inner().clone();
    let configured_roots = app.state::<ConfigState>().0
        .lock().map_err(|_| "QUEUE_INSERT_UNAVAILABLE")?.local_folders.clone();
    let superseded = || remote_request.as_ref().is_some_and(|(_, current)| !current())
        || app.state::<AudioState>().0.try_lock().is_ok_and(|audio| audio.validate_playback_intent(&token).is_err());
    let prepared = resolve_queue_insert(tracks, &client, &sqlite_library, &configured_roots, superseded).await
        .map_err(|error| if error.starts_with("SQLITE_") || error == "PLAYBACK_SUPERSEDED"
            || error.starts_with(server_lookup::REFUSED) { error } else { "QUEUE_INSERT_UNAVAILABLE".to_string() })?;
    let server_skips = prepared.server_skips;
    let mut tracks = prepared.tracks;
    let mut uris = prepared.playback_uris;
    #[cfg(target_os = "linux")]
    let sacd_session = prepare_sacd_playback_session(&app, &tracks, &sqlite_library, &token, None).await?;
    #[cfg(target_os = "linux")]
    {
        install_sacd_transport_uris(&mut tracks, sacd_session.as_ref())?;
        for (track, uri) in tracks.iter().zip(&mut uris) {
            if matches!(&track.media_locator, Some(MediaLocator::Local { uri }) if SqliteLibraryState::is_sqlite_sacd_locator(uri)) {
                *uri = track.uri.clone();
            }
        }
    }
    #[cfg(not(target_os = "linux"))]
    if tracks.iter().any(|track| matches!(&track.media_locator, Some(MediaLocator::Local { uri }) if uri.starts_with("sqlite-sacd://"))) {
        return Err("SACD_PLAYBACK_REQUIRES_LINUX".into());
    }
    let source_generations = sqlite_library.playback_source_generations(&tracks)?;
    tauri::async_runtime::spawn_blocking(move || {
        let transactions = app.state::<ConfigTransactionState>();
        let _permit = begin_volume_transaction(&transactions)?;
        if transactions.shutdown_requested() || transactions.shutdown_started() { return Err("PLAYBACK_SUPERSEDED".into()); }
        transactions.manual_check_playback.admit()?;
        // Check current server selection before taking Audio; no lock crosses HTTP.
        { let plex = app.state::<PlexState>(); let plex = plex.0.lock().map_err(|_| "QUEUE_INSERT_UNAVAILABLE")?;
          if tracks.iter().any(|track| matches!(track.media_locator, Some(MediaLocator::Plex { .. }))
              && !plex.playback_references_match(std::slice::from_ref(track))) { return Err("QUEUE_INSERT_CONTEXT_CHANGED".into()); } }
        for (track, uri) in tracks.iter_mut().zip(&uris) {
            if matches!(&track.media_locator, Some(MediaLocator::Local { uri }) if SqliteLibraryState::is_sqlite_track_locator(uri)) {
                track.uri = uri.clone();
            }
        }
        let state = app.state::<AudioState>();
        let mut audio = state.0.lock().map_err(|_| "QUEUE_INSERT_UNAVAILABLE")?;
        audio.validate_playback_intent(&token)?;
        #[cfg(target_os = "linux")]
        if sacd_session.is_some() { audio.ensure_queue_media_capacity(false)?; }
        let result = sqlite_library.with_playback_generation_guard(&source_generations, || {
            revalidate_sqlite_playback_bindings(&tracks, &uris, &sqlite_library, &configured_roots)?;
            music_sources::with_bound_tracks(tracks, |tracks| {
                if let Some((revision, current)) = remote_request.as_ref() {
                    let snapshot = audio.queue_edit_snapshot()?;
                    if remote_bridge::queue_wire_revision(&snapshot.revision) != *revision { return Err("QUEUE_EDIT_CHANGED".into()); }
                    return remote::authorized_effect(current, || audio.enqueue_tracks(tracks, uris, placement));
                }
                audio.enqueue_tracks(tracks, uris, placement)
            })
        });
        #[cfg(target_os = "linux")]
        publish_sacd_queue_resource(&mut audio, sacd_session.as_ref(), &result);
        if result.is_ok() { playback_notice::skipped(server_skips); }
        result
    }).await.map_err(|_| "QUEUE_INSERT_UNAVAILABLE".to_string())?
}

#[tauri::command]
async fn search_radio(app: AppHandle, search: radio::Search) -> Result<radio::Page, String> {
    let state=app.state::<radio::State>();
    tokio::time::timeout(std::time::Duration::from_secs(14), radio::search(&state, search),
    ).await.map_err(|_| "RADIO_DIRECTORY_UNAVAILABLE".to_string())?
}
#[tauri::command]
async fn radio_filters(app: AppHandle) -> Result<radio::Filters, String> {
    let state=app.state::<radio::State>();
    tokio::time::timeout(std::time::Duration::from_secs(14), radio::filters(&state)).await.map_err(|_| "RADIO_DIRECTORY_UNAVAILABLE".to_string())?
}
#[tauri::command]
async fn radio_favorites(app: AppHandle, id: Option<String>, enabled: Option<bool>, name: Option<String>, url: Option<String>,
) -> Result<Vec<radio::Station>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<radio::State>(); let mut store = state.store.lock().map_err(|_| "RADIO_FAVORITES_UNAVAILABLE")?;
        match (id,enabled,name,url) {
            (Some(id),Some(enabled),None,None) => store.favorite(&id,enabled),
            (None,None,Some(name),Some(url)) => store.manual(&name,&url),
            (Some(id),None,Some(name),Some(url)) => store.edit_manual(&id,&name,&url),
            (None,None,None,None) => store.list(), _ => Err("RADIO_INVALID".into()),
        }
    }).await.map_err(|_| "RADIO_FAVORITES_UNAVAILABLE".to_string())?
}
#[tauri::command]
async fn stop_radio(app: AppHandle, id: String, intent: Option<String>) -> Result<(), String> {
    let token = admit_or_validate_playback(&app.state::<AudioState>().0, &app.state::<ConfigTransactionState>(), intent,
    )?;
    tauri::async_runtime::spawn_blocking(move || {
        finish_playback_intent(&app.state::<AudioState>().0, &app.state::<ConfigTransactionState>(), &token, |audio| audio.stop_radio(&id),
        )
    }).await.map_err(|_| "RADIO_PLAYBACK_UNAVAILABLE".to_string())?
}
#[tauri::command]
async fn play_radio(app: AppHandle, id: String, intent: Option<String>) -> Result<(), String> {
    let token = admit_or_validate_playback(&app.state::<AudioState>().0, &app.state::<ConfigTransactionState>(), intent,
    )?;
    if initial_playback_context(&app.state::<ConfigTransactionState>(), Some(&token))?.is_some() { return Err(initial_plex_playback::WAIT.into()); }
    wait_for_queue_replacement_admission(app.clone(), &token, None, None).await?;
    let notify = app.clone(); let clicked = id.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let track = { let state = app.state::<radio::State>(); let mut store = state.store.lock().map_err(|_| "RADIO_FAVORITES_UNAVAILABLE")?; store.station(&id)?.track()? };
        let uri = track.uri.clone();
        finish_playback_intent(&app.state::<AudioState>().0, &app.state::<ConfigTransactionState>(), &token, |audio| audio.play_tracks(vec![track], vec![uri], 0),
        )
    }).await.map_err(|_| "RADIO_PLAYBACK_UNAVAILABLE".to_string())??;
    tauri::async_runtime::spawn(async move { let state=notify.state::<radio::State>(); let _=tokio::time::timeout(std::time::Duration::from_secs(5), radio::count_click(&state,&clicked),
        ).await; });
    Ok(())
}

#[tauri::command]
async fn listening_history(app: AppHandle, enabled: Option<bool>, clear: Option<bool>,
) -> Result<listening_history::HistoryFile, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<listening_history::HistoryState>();
        let clear = clear.unwrap_or(false);
        let _clearing = clear.then(|| state.activity_clear.lock().map_err(|_| "HISTORY_UNAVAILABLE")).transpose()?;
        let mut store = state.store.lock().map_err(|_| "HISTORY_UNAVAILABLE")?;
        let resumed = enabled == Some(true) && !store.list()?.enabled;
        let result = if enabled.is_some() || clear { store.configure(enabled, clear) } else { store.list() }?;
        drop(store);
        if resumed { listening_history::restart_activity(&app)?; }
        if clear { listening_history::clear_activity(&app)?; }
        Ok(result)
    }).await.map_err(|_| "HISTORY_UNAVAILABLE".to_string())?
}
#[derive(serde::Serialize)]
struct ForgottenHistory { enabled: bool, since: Option<u64>, albums: std::collections::BTreeMap<String, u64> }
/// When each Local album was last played, for Explore. Reads the history only.
#[tauri::command]
async fn forgotten_history(app: AppHandle) -> Result<ForgottenHistory, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let enabled = app.state::<listening_history::HistoryState>().store.lock().map_err(|_| "HISTORY_UNAVAILABLE")?.list()?.enabled;
        if !enabled { return Ok(ForgottenHistory { enabled, since: None, albums: Default::default() }); }
        let plays = listening_history::local_plays(&app)?;
        let library = app.state::<SqliteLibraryState>().inner().clone();
        let albums = library.albums_last_played(plays.last)?;
        Ok(ForgottenHistory { enabled, since: plays.since, albums })
    }).await.map_err(|_| "HISTORY_UNAVAILABLE".to_string())?
}
#[tauri::command]
async fn listening_activity(app: AppHandle, start: u64, end: u64, source: Option<String>) -> Result<listening_history::ActivitySummary, String> {
    if source.as_deref().is_some_and(|value| !matches!(value, "local" | "plex" | "navidrome" | "jellyfin")) { return Err("HISTORY_UNAVAILABLE".into()); }
    tauri::async_runtime::spawn_blocking(move || listening_history::activity_summary(&app, start, end, source.as_deref()))
        .await.map_err(|_| "HISTORY_UNAVAILABLE".to_string())?
}
#[tauri::command]
async fn listening_event_recent(app: AppHandle, limit: usize) -> Result<Vec<listening_history::HistoryEntry>, String> {
    if !(1..=1000).contains(&limit) { return Err("HISTORY_UNAVAILABLE".into()); }
    tauri::async_runtime::spawn_blocking(move || listening_history::recent_events(&app, limit))
        .await.map_err(|_| "HISTORY_UNAVAILABLE".to_string())?
}
#[tauri::command]
async fn history_plex_navigation(app: AppHandle, id: String,
) -> Result<plex::PlexTrackNavigation, String> {
    let locator = {
        let state = app.state::<listening_history::HistoryState>(); let mut store = state.store.lock().map_err(|_| "HISTORY_UNAVAILABLE")?;
        store.list()?.entries.into_iter().find(|entry| entry.id == id).and_then(|entry| entry.track.media_locator).ok_or("HISTORY_UNAVAILABLE")?
    };
    let client = app.state::<PlexState>().0
        .lock().map_err(|_| "HISTORY_UNAVAILABLE")?.clone();
    let navigation = client.resolve_track_navigation(&locator).await?;
    { let state = app.state::<listening_history::HistoryState>(); let mut store = state.store.lock().map_err(|_| "HISTORY_UNAVAILABLE")?;
      if !store.list()?.entries.iter().any(|entry| entry.id == id && entry.track.media_locator.as_ref() == Some(&locator)) { return Err("HISTORY_UNAVAILABLE".into()); } }
    let MediaLocator::Plex { server_id, .. } = &locator else { return Err("HISTORY_UNAVAILABLE".into()); };
    if !app.state::<PlexState>().0
        .lock().map_err(|_| "HISTORY_UNAVAILABLE")?.navigation_server_is_selected(server_id) { return Err("HISTORY_UNAVAILABLE".into()); }
    Ok(navigation)
}

#[tauri::command]
async fn get_queue_edit_snapshot(app: AppHandle) -> Result<audio::QueueEditSnapshot, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let transactions = app.state::<ConfigTransactionState>(); let _permit = begin_volume_transaction(&transactions)?;
        if transactions.shutdown_requested() || transactions.shutdown_started() { return Err("PLAYBACK_SUPERSEDED".into()); }
        transactions.manual_check_playback.admit()?;
        let state = app.state::<AudioState>(); let mut audio = state.0.lock().map_err(|_| "QUEUE_EDIT_UNAVAILABLE")?;
        let mut snapshot = audio.queue_edit_snapshot()?;
        redact_sacd_transport_uris(&mut snapshot.tracks);
        Ok(snapshot)
    }).await.map_err(|_| "QUEUE_EDIT_UNAVAILABLE".to_string())?
}
#[tauri::command]
async fn edit_queue(app: AppHandle, revision: String, action: audio::QueueEditAction, intent: Option<String>,
) -> Result<(), String> {
    let token = admit_or_validate_playback(&app.state::<AudioState>().0, &app.state::<ConfigTransactionState>(), intent,
    )?;
    if initial_playback_context(&app.state::<ConfigTransactionState>(), Some(&token))?.is_some() { return Err(initial_plex_playback::WAIT.into()); }
    tauri::async_runtime::spawn_blocking(move || {
        let transactions = app.state::<ConfigTransactionState>(); let _permit = begin_volume_transaction(&transactions)?;
        if transactions.shutdown_requested() || transactions.shutdown_started() { return Err("PLAYBACK_SUPERSEDED".into()); }
        transactions.manual_check_playback.admit()?;
        let state = app.state::<AudioState>(); let mut audio = state.0.lock().map_err(|_| "QUEUE_EDIT_UNAVAILABLE")?;
        audio.validate_playback_intent(&token)?; audio.edit_queue(&revision, action)
    }).await.map_err(|_| "QUEUE_EDIT_UNAVAILABLE".to_string())?
}

#[tauri::command]
async fn play_tracks(
    app: AppHandle,
    tracks: Vec<TrackMetadata>,
    start_index: usize,
    explicit_selection: Option<bool>,
    intent: Option<String>,
    transactions: State<'_, ConfigTransactionState>,
    audio_state: State<'_, AudioState>,
    plex_state: State<'_, PlexState>,
    diagnostic_id: Option<u64>,
) -> Result<PlaylistPlaybackResult, String> {
    let explicit_selection = explicit_selection.unwrap_or(tracks.len() == 1 || start_index > 0);
    #[cfg(target_os = "linux")]
    let has_sacd = tracks.iter().any(|track|
        matches!(&track.media_locator, Some(MediaLocator::Local { uri }) if uri.starts_with("sqlite-sacd://"))
    );
    #[cfg(not(target_os = "linux"))]
    let has_sacd = false;
    let mut diagnostic = has_sacd.then(|| diagnostics::DevSpan::ipc("sacd.play_tracks", diagnostic_id));
    let result = play_tracks_impl(
        app, tracks, start_index, explicit_selection, intent, transactions, audio_state, plex_state, diagnostic.as_ref(), None,
    ).await;
    if let Some(diagnostic) = diagnostic.as_mut() { diagnostic.result(&result); }
    result
}

async fn play_tracks_impl<'a>(
    app: AppHandle,
    mut tracks: Vec<TrackMetadata>,
    start_index: usize,
    explicit_selection: bool,
    intent: Option<String>,
    transactions: State<'a, ConfigTransactionState>,
    audio_state: State<'a, AudioState>,
    plex_state: State<'a, PlexState>,
    diagnostic: Option<&diagnostics::DevSpan>,
    remote_guard: Option<remote::Guard>,
) -> Result<PlaylistPlaybackResult, String> {
    if remote_guard.as_ref().is_some_and(|current| !current()) { return Err("REMOTE_CHANGED".into()); }
    sacd_diagnostic_phase(diagnostic, "intent.admission");
    let token = admit_or_validate_playback(&audio_state.0, &transactions, intent)?;
    sacd_diagnostic_phase(diagnostic, "playback.context");
    let plex_client = plex_state
        .0
        .lock()
        .map_err(|_| "O estado da conexão Plex está indisponível.".to_string())?
        .clone();
    let context = initial_playback_context(&transactions, Some(&token))?;
    let initial = context.is_some();
    if context.as_ref().is_some_and(|scope| !scope.accepts_tracks(&tracks, &plex_client)) { return Err(initial_plex_playback::WAIT.into()); }
    music_sources::bind_accounts(&app, &mut tracks).await?;
    let sqlite_library = app.state::<SqliteLibraryState>().clone();
    let configured_roots = app.state::<ConfigState>().0
        .lock().map_err(|_| "LOCAL_PLAYBACK_UNAVAILABLE")?.local_folders.clone();
    sacd_diagnostic_phase(diagnostic, "media.resolve");
    let resolved = resolve_playback_selection(tracks, start_index, explicit_selection, &plex_client, &sqlite_library, &configured_roots,
        || remote_guard.as_ref().is_some_and(|current| !current())
            || audio_state.0.try_lock().is_ok_and(|audio| audio.validate_playback_intent(&token).is_err())).await;
    // Supersession/revocation wins even over a resolver error.
    { let audio = audio_state.0.lock().map_err(|_| "Playback unavailable")?;
      if remote_guard.as_ref().is_some_and(|current| !current()) { return Err("REMOTE_CHANGED".into()); }
      initial_playback_context(&transactions, Some(&token))?; audio.validate_playback_intent(&token)?; }
    let mut prepared = resolved.inspect_err(|error| server_lookup::announce_refusal(error))?;
    let skipped_count = prepared.skipped_count;
    let server_skips = std::mem::take(&mut prepared.server_skips);
    tracks = std::mem::take(&mut prepared.tracks);
    let mut uris = std::mem::take(&mut prepared.playback_uris);
    let start_index = prepared.start_index;
    #[cfg(target_os = "linux")]
    let sacd_session = prepare_sacd_playback_session(&app, &tracks, &sqlite_library, &token, diagnostic).await?;
    #[cfg(target_os = "linux")]
    sacd_diagnostic_phase(diagnostic, "sacd.transport_install");
    #[cfg(target_os = "linux")]
    install_sacd_transport_uris(&mut tracks, sacd_session.as_ref())?;
    #[cfg(target_os = "linux")]
    for (track, uri) in tracks.iter().zip(&mut uris) {
        if matches!(&track.media_locator, Some(MediaLocator::Local { uri }) if SqliteLibraryState::is_sqlite_sacd_locator(uri)) {
            *uri = track.uri.clone();
        }
    }
    #[cfg(not(target_os = "linux"))]
    if tracks.iter().any(|track| matches!(&track.media_locator, Some(MediaLocator::Local { uri }) if uri.starts_with("sqlite-sacd://"))) {
        return Err("SACD_PLAYBACK_REQUIRES_LINUX".into());
    }
    sacd_diagnostic_phase(diagnostic, "media.revalidate");
    revalidate_sqlite_playback_bindings(&tracks, &uris, &sqlite_library, &configured_roots)?;
    sacd_diagnostic_phase(diagnostic, "source.generation");
    let source_generations = sqlite_library.playback_source_generations(&tracks)?;
    for (track, uri) in tracks.iter_mut().zip(&uris) {
        if matches!(&track.media_locator, Some(MediaLocator::Local { uri }) if SqliteLibraryState::is_sqlite_track_locator(uri)) {
            track.uri = uri.clone();
        }
    }
    if let Some(scope) = &context {
        let plex = plex_state.0.lock().map_err(|_| "Plex unavailable")?;
        if !scope.accepts_resolved(&tracks, &uris, &plex) { return Err(initial_plex_playback::WAIT.into()); }
    }
    let effect = if initial { InitialPlaybackEffect::VerifiedMedia(uris.clone()) } else { InitialPlaybackEffect::Queue };
    sacd_diagnostic_phase(diagnostic, "mpd.queue_submit");
    wait_for_queue_replacement_admission(app.clone(), &token, context.clone(), remote_guard.clone()).await?;
    finish_playback_effect(&audio_state.0, &transactions, &token, effect,
        |audio| {
            if remote_guard.as_ref().is_some_and(|current| !current()) { return Err("REMOTE_CHANGED".into()); }
            let result = sqlite_library.with_playback_generation_guard(&source_generations, || {
                if remote_guard.as_ref().is_some_and(|current| !current()) { return Err("REMOTE_CHANGED".into()); }
                revalidate_sqlite_playback_bindings(&tracks, &uris, &sqlite_library, &configured_roots,
            )?;
                music_sources::with_bound_tracks(tracks, |tracks| {
                    let play = || audio.play_tracks(tracks, uris, start_index);
                    if let Some(current) = remote_guard.as_ref() {
                        remote::authorized_effect(current, play)
                    } else {
                        play()
                    }
                })
            });
            #[cfg(target_os = "linux")]
            publish_sacd_queue_resource(audio, sacd_session.as_ref(), &result);
            result
        })?;
    playback_notice::skipped(server_skips);
    Ok(PlaylistPlaybackResult { skipped_count })
}

pub(crate) async fn wait_for_queue_replacement_admission(
    app: AppHandle,
    token: &str,
    context: Option<Arc<initial_plex_playback::Session>>,
    remote_guard: Option<remote::Guard>,
) -> Result<(), String> {
    let token = token.to_owned();
    let (socket, gate, owner) = {
        let audio = app.state::<AudioState>();
        let audio = audio.0.lock().map_err(|_| "Playback unavailable")?;
        audio.validate_playback_intent(&token)?;
        audio.queue_replacement_admission_target()?
    };
    tauri::async_runtime::spawn_blocking(move || {
        let admission_app = app.clone();
        let admission_context = context;
        let admission_remote = remote_guard;
        AudioEngine::wait_for_queue_replacement_admission(
            &socket, &gate, owner, crate::audio::MPD_QUEUE_ADMISSION_BUDGET, || {
                if admission_remote.as_ref().is_some_and(|current| !current()) { return Err("REMOTE_CHANGED".into()); }
                let transactions = admission_app.state::<ConfigTransactionState>();
                let current_context = initial_playback_context(&transactions, Some(&token))?;
                if admission_context.as_ref().is_some_and(|session| !session.is_current()) {
                    return Err("PLAYBACK_SUPERSEDED".into());
                }
                let same_context = match (&admission_context, &current_context) {
                    (None, None) => true,
                    (Some(expected), Some(current)) => Arc::ptr_eq(expected, &current),
                    _ => false,
                };
                if !same_context { return Err("PLAYBACK_SUPERSEDED".into()); }
                admission_app.state::<AudioState>().0.lock()
                    .map_err(|_| "Playback unavailable".to_string())?
                    .validate_playback_intent(&token)
            },
        )
    }).await.map_err(|_| "MPD_QUEUE_OBSERVATION_UNAVAILABLE".to_string())?
}

/// A track of a local record, as the queue takes it.
pub(crate) fn local_album_track(item: audio::LocalItem) -> TrackMetadata {
    let path = item.path;
    // The catalog's locator is resolved when it is queued or played, as on the computer.
    let uri = if SqliteLibraryState::is_sqlite_track_locator(&path) || SqliteLibraryState::is_sqlite_sacd_locator(&path) {
        String::new()
    } else {
        path.clone()
    };
    TrackMetadata {
        title: item.title.unwrap_or(item.name),
        artist: item.artist.unwrap_or_default(),
        album: item.album.unwrap_or_default(),
        thumb: None,
        plex_image: None,
        media_locator: Some(MediaLocator::Local { uri: path }),
        uri,
        duration: item.duration,
    }
}

/// Resolve the album through the same SQLite catalog for play, queue and playlist selection.
pub(crate) async fn remote_local_album_tracks(
    app: AppHandle, album_id: String,
) -> Result<Vec<TrackMetadata>, String> {
    let library = app.state::<SqliteLibraryState>().inner().clone();
    let items = tauri::async_runtime::spawn_blocking(move || {
        library.local_browser_album_tracks(&album_id).map(|discs| {
            discs.into_iter().flat_map(|disc| disc.tracks).collect::<Vec<_>>()
        })
    }).await.map_err(|_| "REMOTE_UNAVAILABLE".to_string())??;
    if items.is_empty() || items.len() > 500 { return Err("REMOTE_UNAVAILABLE".into()); }
    let tracks = items.into_iter().map(local_album_track).collect::<Vec<_>>();
    Ok(tracks)
}

pub(crate) async fn remote_play_tracks(
    app: AppHandle,
    tracks: Vec<TrackMetadata>,
    index: usize,
    explicit_selection: bool,
    current: remote::Guard,
) -> Result<(), String> {
    if tracks.is_empty() || tracks.len() > 500 || index >= tracks.len() || !current() {
        return Err("REMOTE_INVALID".into());
    }
    let transactions = app.state::<ConfigTransactionState>();
    let audio_state = app.state::<AudioState>();
    let plex_state = app.state::<PlexState>();
    let explicit_selection = explicit_selection || tracks.len() == 1 || index > 0;
    play_tracks_impl(
        app.clone(),
        tracks,
        index,
        explicit_selection,
        None,
        transactions,
        audio_state,
        plex_state,
        None,
        Some(current),
    ).await.map(|_| ())
}

#[tauri::command]
fn set_volume(
    volume: u32,
    sup_state: State<SupervisorState>,
    audio_state: State<AudioState>,
    transactions: State<ConfigTransactionState>,
) -> Result<(), String> {
    audio_state.note_transport_intervention();
    let admission = begin_volume_transaction(&transactions);
    if admission.is_err() {
        let supervisor = sup_state.0
            .lock().map_err(|_| "Controle de volume indisponível.")?;
        require_gradual_volume(supervisor.volume_backend())?;
        let backend = supervisor.shared_volume_backend();
        drop(supervisor);
        return with_initial_volume(&audio_state.0, &transactions, |audio| {
            set_volume_with_backend(backend, volume, shared_volume::set_pipewire_volume, |value| audio.set_volume(value),
            )
        });
    }
    let _transaction = admission?;
    let supervisor = sup_state.0
        .lock().map_err(|_| "Controle de volume indisponível.")?;
    require_gradual_volume(supervisor.volume_backend())?;
    let backend = supervisor.shared_volume_backend();
    drop(supervisor);
    set_volume_with_backend(backend, volume, shared_volume::set_pipewire_volume, |value| {
        audio_state.0
                .lock().map_err(|_| "Volume do MPD indisponível.")?.set_volume(value)
    },
    )
}

// One idempotent request shared by shortcuts, PlayerBar and both Now Playing hosts.
#[tauri::command]
fn set_shared_mute(muted:bool,token:String,sup_state:State<SupervisorState>,audio_state:State<AudioState>,transactions:State<ConfigTransactionState>,
)->Result<(),String>{
    audio_state.note_transport_intervention();
    let admission = begin_volume_transaction(&transactions);
    let mut supervisor = sup_state.0
        .lock().map_err(|_| "SHARED_MUTE_CONTEXT_CHANGED")?;
    match admission {
        Ok(_permit) => {
            let audio = audio_state.0
                .lock().map_err(|_| "SHARED_MUTE_CONTEXT_CHANGED")?;
            apply_shared_mute(&mut supervisor, &audio, muted, &token)
        }
        Err(_) => with_initial_volume(&audio_state.0, &transactions,
            |audio| {
            apply_shared_mute(&mut supervisor, audio, muted, &token)}),
    }
}
fn apply_shared_mute(supervisor: &mut MpdSupervisor, audio: &AudioEngine, muted: bool, token: &str,
) -> Result<(), String> {
    apply_shared_mute_checked(supervisor, audio, muted, token, None)
}

fn apply_shared_mute_checked(
    supervisor: &mut MpdSupervisor,
    audio: &AudioEngine,
    muted: bool,
    token: &str,
    remote_current: Option<&(dyn Fn() -> bool + Send + Sync)>,
) -> Result<(), String> {
    let check = || {
        if remote_current.is_some_and(|current| !current()) {
            Err("REMOTE_CHANGED".to_string())
        } else {
            Ok(())
        }
    };
    let validate = |context: &str| -> Result<(), String> {
        check()?;
        validate_shared_mute_context(token, context, remote_current.is_some())
    };

    check()?;
    let base=supervisor.shared_mute_context().ok_or("SHARED_MUTE_CONTEXT_CHANGED")?;
    if supervisor.volume_backend()==VolumeBackend::PipeWire {
        let target=shared_volume::read_target()?;
        let context=format!("{}:{}",base,target.token());
        let actual=shared_volume::read_target_volume(&target)?;
        validate(&context)?;
        let action = supervisor.shared_mute.plan(&context, &context, actual.value, actual.muted, true, muted)?;
        if remote_current.is_some() {
            shared_volume::apply_mute_action_guarded(&target, action, check)
        } else {
            shared_volume::apply_mute_action(&target, action)
        }
    } else {
        let value=audio.observed_software_volume()?;
        validate(&base)?;
        let action = supervisor.shared_mute.plan(&base, &base, value, value == 0, false, muted)?;
        match action {
            shared_mute::Action::None => Ok(()),
            shared_mute::Action::Volume(value) => {
                check()?;
                audio.set_volume(value)
            }
            _ => Err("SHARED_MUTE_CONTEXT_CHANGED".into()),
        }
    }
}
fn validate_shared_mute_context(token: &str, context: &str, remote: bool) -> Result<(), String> {
    let valid = if remote {
        remote_bridge::shared_mute_context(context) == token
    } else {
        context == token
    };
    if valid { Ok(()) } else { Err("SHARED_MUTE_CONTEXT_CHANGED".into()) }
}

fn with_initial_volume<T>(audio: &Mutex<AudioEngine>, transactions: &ConfigTransactionState,
    apply: impl FnOnce(&mut AudioEngine) -> Result<T, String>,
) -> Result<T, String> {
    let mut audio = audio.lock().map_err(|_| "Playback unavailable")?;
    let context = initial_playback_context(transactions, None)?.ok_or(config_save_operation::BUSY)?;
    let _lease = context.enter()?;
    let verified = initial_queue_uris(&audio, &context, false).and_then(|queue| context.accepts_queue(&queue));
    if let Err(error) = verified {
        if error == "PLAYBACK_QUEUE_UNCERTAIN" { audio.mark_queue_uncertain(); }
        return Err(error);
    }
    initial_plex_playback::check_effect()?;
    apply(&mut audio)
}

fn require_gradual_volume(backend: VolumeBackend) -> Result<(), String> {
    match backend {
        VolumeBackend::DirectEquipment => Err(direct_volume::GRADUAL.into()),
        VolumeBackend::Unavailable => Err(direct_volume::STALE.into()),
        _ => Ok(()),
    }
}

// First ordinary playback may migrate a legacy Direct choice. This writes
// policy only, under the normal lifecycle and durable config writer; never gain.
#[tauri::command]
async fn confirm_direct_volume_choice(app:AppHandle,expected_config:AppConfig,intent:String,
)->Result<(),String>{
    tauri::async_runtime::spawn_blocking(move||{
        let transactions=app.state::<ConfigTransactionState>();
        let _permit=begin_volume_transaction(&transactions)?;
        let mut config=app.state::<ConfigState>().0
            .lock().map_err(|_|direct_volume::STALE)?.clone();
        managed_save_intent::check_startup(&MpdSupervisor::sonante_config_dir())?;
        if config.first_run || config!=expected_config || AppConfig::load()?!=config{return Err(direct_volume::STALE.into());}
        app.state::<AudioState>().0
            .lock().map_err(|_|direct_volume::STALE)?.validate_playback_intent(&intent)?;
        config.direct_volume_choice=config.direct_context();
        if config.direct_volume_choice.is_none(){return Err(direct_volume::STALE.into());}
        if transactions.shutdown_requested(){return Err(config_save_operation::INTERRUPTED.into());}
        if let Err(error)=config.save(){app.state::<Arc<direct_playback::Gate>>().forget_choice();return Err(error.to_string());}
        *app.state::<ConfigState>().0
            .lock().map_err(|_|direct_volume::STALE)?=config.clone();
        app.state::<Arc<direct_playback::Gate>>().commit_choice(&config);
        if transactions.shutdown_requested(){return Err(config_save_operation::INTERRUPTED.into());}
        app.state::<AudioState>().0
            .lock().map_err(|_|direct_volume::STALE)?.validate_playback_intent(&intent)?;
        Ok(())
    }).await.map_err(|_|direct_volume::STALE.to_string())?
}

// Persists only the interface mode. A save in progress is not waited for: the
// choice is refused and the caller keeps its current mode.
#[tauri::command]
async fn set_interface_mode(app: AppHandle, mode: config::InterfaceMode) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let transactions = app.state::<ConfigTransactionState>();
        let _transaction = begin_volume_transaction(&transactions)?;
        let owner = app.state::<profile_lease::State>().lease()?;
        owner.validate()?;
        managed_save_intent::check_startup(&MpdSupervisor::sonante_config_dir())?;
        let current = app.state::<ConfigState>().0
            .lock().map_err(|_| "CONFIG_UNAVAILABLE")?.clone();
        let saved = current.save_interface_mode_to_path(&config::AppConfig::config_path_for_commands(), mode)?;
        *app.state::<ConfigState>().0.lock().map_err(|_| "CONFIG_UNAVAILABLE")? = saved;
        Ok(())
    }).await.map_err(|_| "CONFIG_UNAVAILABLE".to_string())?
}

// Persists only the album order of one source. When it is refused the screen
// keeps the chosen order until the app closes.
#[tauri::command]
async fn set_library_sort(app: AppHandle, source: String, order: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let transactions = app.state::<ConfigTransactionState>();
        let _transaction = begin_volume_transaction(&transactions)?;
        let owner = app.state::<profile_lease::State>().lease()?;
        owner.validate()?;
        managed_save_intent::check_startup(&MpdSupervisor::sonante_config_dir())?;
        let current = app.state::<ConfigState>().0
            .lock().map_err(|_| "CONFIG_UNAVAILABLE")?.clone();
        let saved = current.save_library_sort_to_path(&config::AppConfig::config_path_for_commands(), &source, &order)?;
        *app.state::<ConfigState>().0.lock().map_err(|_| "CONFIG_UNAVAILABLE")? = saved;
        Ok(())
    }).await.map_err(|_| "CONFIG_UNAVAILABLE".to_string())?
}

#[tauri::command]
async fn set_direct_mute(app: AppHandle, muted: bool, token: String) -> Result<(), String> {
    app.state::<AudioState>().note_transport_intervention();
    tauri::async_runtime::spawn_blocking(move || {
        let transactions = app.state::<ConfigTransactionState>();
        let _transaction = begin_volume_transaction(&transactions)?;
        let state = app.state::<SupervisorState>();
        let context = state.0
            .lock().map_err(|_| "Controle de volume indisponível.")?.volume_context();
        admit_direct_volume_playback(&context, &token, &app.state::<AudioState>().0)?;
        let supervisor = state.0
            .lock().map_err(|_| "Controle de volume indisponível.")?;
        if !muted {
            let current=app.state::<ConfigState>().0
                .lock().map_err(|_|direct_volume::STALE)?.clone();
            managed_save_intent::check_startup(&MpdSupervisor::sonante_config_dir())?;
            if AppConfig::load()?!=current{return Err(direct_volume::STALE.into());}
        }
        supervisor.set_direct_mute(muted, &token, || transactions.shutdown_requested())?;
        drop(supervisor);
        let mut config=app.state::<ConfigState>().0
            .lock().map_err(|_|direct_volume::STALE)?.clone();
        config.direct_muted=muted;
        if let Err(error)=config.save(){app.state::<Arc<direct_playback::Gate>>().forget_choice();return Err(error.to_string());}
        *app.state::<ConfigState>().0
            .lock().map_err(|_|direct_volume::STALE)?=config;
        Ok(())
    }).await.map_err(|_| "Controle de volume indisponível.".to_string())?
}

// A volume gesture must never wait behind a Save and execute minutes later.
// Reuse the existing nonblocking lifecycle reservation, including shutdown.
fn begin_volume_transaction(transactions: &ConfigTransactionState,
) -> Result<config_save_operation::Transaction<'_>, String> {
    transactions.operations.try_begin_background().map_err(|_| {
        transactions.operations.reject_active().err().unwrap_or_else(|| config_save_operation::BUSY.into())
    })
}

fn admit_direct_volume_playback(context: &direct_volume::Context, token: &str, audio: &Mutex<AudioEngine>,
) -> Result<(), String> {
    context.validate_token(token)?;
    invalidate_direct_volume_playback(audio)
}

fn invalidate_direct_volume_playback(audio: &Mutex<AudioEngine>) -> Result<(), String> {
    let mut audio = audio.lock().map_err(|_| "Estado de reprodução indisponível.")?;
    audio.invalidate_playback_intents();
    audio.note_eq_intervention();
    Ok(())
}

fn set_volume_with_backend<P, M>(
    backend: Option<SharedVolumeBackend>,
    volume: u32,
    set_pipewire: P,
    set_mpd: M,
) -> Result<(), String>
where
    P: FnOnce(u32) -> Result<(), String>,
    M: FnOnce(u32) -> Result<(), String>,
{
    match backend {
        Some(SharedVolumeBackend::PipeWire) => set_pipewire(volume),
        Some(SharedVolumeBackend::MpdSoftware) | None => set_mpd(volume),
    }
}

#[tauri::command]
async fn get_queue(app: AppHandle, diagnostic_id: Option<u64>,
) -> Result<Vec<audio::QueuePreviewTrack>, String> {
    let diagnostic = diagnostics::DevSpan::ipc("queue.read", diagnostic_id);
    diagnostic.phase("executor.queued");
    tauri::async_runtime::spawn_blocking(move || {
        let mut diagnostic = diagnostic;
        let result = (|| {
            diagnostic.phase("wait.audio");
            let state = app.state::<AudioState>();
            let audio = state.0.lock().map_err(|_| "Estado de reprodução indisponível.")?;
            audio.ensure_queue_coherent()?;
            let mut preview = audio.queue_preview();
            for entry in &mut preview {
                redact_sacd_transport_uris(std::slice::from_mut(&mut entry.track));
            }
            Ok(preview)
        })();
        diagnostic.result(&result);
        result
    }).await.map_err(|_| "Consulta da fila indisponível.".to_string())?
}

#[cfg(test)]
fn read_queue_from_audio(audio: &Mutex<AudioEngine>, diagnostic: &diagnostics::DevSpan,
) -> Result<Vec<TrackMetadata>, String> {
    diagnostic.phase("wait.audio");
    let audio = audio.lock().map_err(|_| "Estado de reprodução indisponível.".to_string())?;
    diagnostic.phase("queue.read");
    audio.ensure_queue_coherent()?;
    let mut tracks = audio.get_queue();
    redact_sacd_transport_uris(&mut tracks);
    Ok(tracks)
}

fn redact_sacd_transport_uris(tracks: &mut [TrackMetadata]) {
    for track in tracks {
        if matches!(&track.media_locator, Some(MediaLocator::Local { uri }) if SqliteLibraryState::is_sqlite_sacd_locator(uri)) {
            track.uri.clear();
        }
    }
}

#[cfg(test)]
mod sacd_transport_redaction_tests {
    use super::*;

    #[test]
    fn logical_queue_views_do_not_expose_temporary_dsf_capabilities() {
        let locator = sonante_sqlite_catalog::SacdTrackLocator {
            source_id: 4,
            relative_path: PathBuf::from("album.iso"),
            area_slot: sonante_sqlite_catalog::SacdAreaSlot::Stereo,
            track_number: 2,
            toc_fingerprint: 0xabcd,
        }.encode().unwrap();
        let capability = format!("http://127.0.0.1:43123/s/{}/r00.dsf", "b".repeat(64));
        let mut tracks = vec![TrackMetadata {
            title: "Track".into(), artist: "Artist".into(), album: "Album".into(),
            thumb: None, plex_image: None,
            media_locator: Some(MediaLocator::Local { uri: locator.clone() ,
            }),
            uri: capability.clone(), duration: Some(1.0),
        }];
        redact_sacd_transport_uris(&mut tracks);
        assert!(tracks[0].uri.is_empty());
        assert_eq!(tracks[0].media_locator, Some(MediaLocator::Local { uri: locator }));
        assert!(!serde_json::to_string(&tracks).unwrap().contains(&capability));
    }
}

#[tauri::command]
async fn play_queue_index(
    app: AppHandle,
    index: usize,
    intent: Option<String>,
) -> Result<(), String> {
    let audio_state = app.state::<AudioState>();
    let transactions = app.state::<ConfigTransactionState>();
    let token = admit_or_validate_playback(&audio_state.0, &transactions, intent)?;
    let queued_track = {
        let audio = audio_state.0.lock().map_err(|_| "Playback unavailable")?;
        audio.ensure_queue_coherent()?;
        audio.get_queue().get(index).cloned().ok_or("QUEUE_INDEX_INVALID")?
    };
    let sqlite_locator = match &queued_track.media_locator {
        Some(MediaLocator::Local { uri }) if SqliteLibraryState::is_sqlite_track_locator(uri) => {
            Some(uri.clone())
        }
        _ => None,
    };
    let sacd_locator = match &queued_track.media_locator {
        Some(MediaLocator::Local { uri }) if SqliteLibraryState::is_sqlite_sacd_locator(uri) => {
            Some(uri.clone())}
        _ => None,
    };
    if sacd_locator.is_some() {
        music_sources::require_local()?;
    }
    let sacd_uri = sacd_locator.as_ref().map(|_| queued_track.uri.clone());
    let sqlite_uri = if let Some(locator) = &sqlite_locator {
        let library = app.state::<SqliteLibraryState>().inner().clone();
        let locator = locator.clone();
        let configured_roots = app.state::<ConfigState>().0
            .lock().map_err(|_| "SQLITE_TRACK_UNAVAILABLE_OR_CHANGED")?.local_folders.clone();
        Some(tauri::async_runtime::spawn_blocking(move || {
            library.resolve_playback_locator_with_roots(&locator, &configured_roots)
        }).await.map_err(|_| "SQLITE_TRACK_UNAVAILABLE_OR_CHANGED")??,
        )
    } else {
        None
    };
    let is_shared = {
        let config = app.state::<ConfigState>();
        let config = config.0
            .lock().map_err(|e| format!("Falha ao acessar configuração durante seleção da fila: {e}"))?;
        is_shared_output(&config)
    };
    tauri::async_runtime::spawn_blocking(move || {
        let sqlite_library = app.state::<SqliteLibraryState>().inner().clone();
        let configured_roots = app.state::<ConfigState>().0
            .lock().map_err(|_| "SQLITE_TRACK_UNAVAILABLE_OR_CHANGED")?.local_folders.clone();
        let sacd_generations = if sacd_locator.is_some() {
            let track = queued_track.clone();
            Some(sqlite_library.playback_source_generations(std::slice::from_ref(&track))?)
        } else { None };
        let transactions = app.state::<ConfigTransactionState>();
        finish_playback_intent(
            &app.state::<AudioState>().0,
            &transactions,
            &token,
            |audio| {
                if let (Some(locator), Some(uri)) = (&sqlite_locator, &sqlite_uri) {
                    // Serialize the final locator check with source removal.
                    let current = sqlite_library.resolve_playback_locator_with_roots(locator, &configured_roots)?;
                    if current != *uri { return Err("SQLITE_TRACK_CHANGED_DURING_RESOLUTION".into()); }
                    audio.play_sqlite_index(index, locator, uri, is_shared)
                } else if let (Some(locator), Some(uri), Some(generations)) =
                    (&sacd_locator, &sacd_uri, &sacd_generations)
                {
                    sqlite_library.with_playback_generation_guard(generations, || {
                        music_sources::require_local()?;
                        sqlite_library.verify_sacd_playback_locator(locator)?;
                        audio.play_sacd_index(index, locator, uri, is_shared)
                    })
                } else {
                    audio.play_index(index, is_shared)
                }
            },
        )
    }).await.map_err(|_| "Playback unavailable".to_string())?
}

#[tauri::command]
fn clear_queue(intent: Option<String>, state: State<AudioState>, transactions: State<ConfigTransactionState>,
) -> Result<(), String> {
    let token = admit_or_validate_playback(&state.0, &transactions, intent)?;
    finish_playback_effect(&state.0, &transactions, &token, InitialPlaybackEffect::Clear, |audio| audio.clear_queue(),
    )
}

#[tauri::command]
fn set_window_title(title: String, window: Window, diagnostic_id: Option<u64>,
) -> Result<(), String> {
    let mut diagnostic = diagnostics::DevSpan::ipc("window.title", diagnostic_id);
    diagnostic.phase("window.native");
    let result = window.set_title(&title).map_err(|e| e.to_string());
    diagnostic.result(&result);
    result
}

#[tauri::command]
async fn list_local_directory(path: String, app: AppHandle, diagnostic_id: Option<u64>,
) -> Result<Vec<audio::LocalItem>, String> {
    music_sources::require_local()?;
    let diagnostic = diagnostics::DevSpan::ipc("directory.local", diagnostic_id);
    diagnostic.phase("executor.queued");
    tauri::async_runtime::spawn_blocking(move || {
        list_local_directory_blocking(path, &app.state::<AudioState>().0, diagnostic)
    }).await.map_err(|_| "Consulta de diretório indisponível.".to_string())?
}

#[cfg(test)]
async fn list_local_directory_from_audio(path: String, audio: &Mutex<AudioEngine>,
) -> Result<Vec<audio::LocalItem>, String> {
    list_local_directory_blocking(path, audio, diagnostics::DevSpan::new("directory.test"))
}
fn list_local_directory_blocking(path: String, audio: &Mutex<AudioEngine>, mut diagnostic: diagnostics::DevSpan,
) -> Result<Vec<audio::LocalItem>, String> {
    let result = (|| {
        diagnostic.phase("wait.audio");
        let socket_path = audio.lock().map_err(|_| "Conexão da biblioteca local indisponível.".to_string())?.local_album_socket_path();
        diagnostic.phase("mpd.directory");
        AudioEngine::list_directory_at(&socket_path, &path)
    })();
    diagnostic.result(&result);
    result
}

#[tauri::command]
async fn get_local_album_tracks(album_id: String, app: AppHandle, diagnostic_id: Option<u64>,
) -> Result<Vec<audio::LocalAlbumDiscTracks>, String> {
    music_sources::require_local()?;
    let diagnostic = diagnostics::DevSpan::ipc("tracks.local", diagnostic_id);
    diagnostic.phase("executor.queued");
    tauri::async_runtime::spawn_blocking(move || {
        let mut diagnostic = diagnostic;
        let result = (|| {
            diagnostic.phase("wait.audio");
            let socket_path = app.state::<AudioState>().0
                .lock()
                .map_err(|_| "Conexão da biblioteca local indisponível.".to_string())?.local_album_socket_path();
            diagnostic.phase("mpd.tracks");
            let transactions = app.state::<ConfigTransactionState>();
            if let Some(context) = transactions.addition_playback.current()? {
                if initial_playback_context(&transactions, None)?.is_some_and(|scope| scope.is_addition()) {
                    let _lease = context.enter()?;
                    let groups = AudioEngine::get_confirmed_album_tracks_at(&socket_path, &album_id)?
                        .ok_or(config_save_operation::BUSY)?;
                    if groups.iter().flat_map(|group| &group.tracks).any(|track| !context.accepts_local(&track.path)) {
                        return Err(config_save_operation::BUSY.into());
                    }
                    return Ok(groups);
                }
            }
            transactions.manual_check_playback.album(|files| {
                if transactions.shutdown_requested() { return Err(library_refresh::CANCELLED.into()); }
                let groups = match files {
                    Some(files) => {
                        AudioEngine::get_checked_album_tracks_at(&socket_path, &album_id, files)?}
                    None => AudioEngine::get_local_album_tracks_at(&socket_path, &album_id)?,
                };
                if transactions.shutdown_requested() { return Err(library_refresh::CANCELLED.into()); }
                groups.ok_or_else(|| "Álbum local não encontrado no catálogo atual.".to_string())
            })
        })();
        diagnostic.result(&result);
        result
    }).await.map_err(|_| "Consulta de faixas indisponível.".to_string())?
}

// Separates descriptive Editions caches for DEV/installed/custom profiles.
// No directory creation, music/source access or startup work.
#[tauri::command]
fn get_edition_cache_namespace() -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(MpdSupervisor::sonante_config_dir().as_os_str().as_encoded_bytes()))
}

fn require_completed_setup(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<ConfigState>();
    let config = state.0.lock().map_err(|_| "SETUP_REQUIRED")?;
    if !config.first_run { Ok(()) } else { Err("SETUP_REQUIRED".into()) }
}

#[tauri::command]
async fn get_edition_profile(source: album_file_sizes::Request, app: AppHandle,
) -> Result<Option<album_file_sizes::Profile>, String> {
    use album_file_sizes::Request;
    require_completed_setup(&app)?;
    match source {
        Request::Plex {server_id,library_id,album_id,
        } => {
            if !music_sources::plex() {return Err("SOURCE_DISABLED".into());}
            let client=app.state::<PlexState>().0
                .lock().map_err(|_|"EDITIONS_SOURCE")?.clone();
            client.edition_profile(&server_id,&library_id,&album_id).await
        }Request::Navidrome {connection_id,account_id,album_id,
        } => navidrome::edition_profile(&connection_id,&account_id,&album_id).await,
        Request::Jellyfin {connection_id,account_id,album_id,
        } => jellyfin::edition_profile(&connection_id,&account_id,&album_id).await,
        Request::Local {album_id} if album_id.starts_with("sqlite:") => {
            let state = app.state::<SqliteLibraryState>().inner().clone();
            tauri::async_runtime::spawn_blocking(move || state.local_edition_profile(&album_id)
            ).await.map_err(|_| "EDITIONS_SOURCE".to_string())?
        }Request::Local {album_id} => tauri::async_runtime::spawn_blocking(move || {
            let (result,_)=with_local_source_context(&app,|before,recheck,context| {
                if before.observed_conflict {return Err("LOCAL_CATALOG_IDENTITY_CONFLICT".into());}
                let socket=app.state::<AudioState>().0
                    .try_lock().map_err(|_|"EDITIONS_SOURCE")?.local_album_socket_path();
                let expected=MpdSupervisor::socket_path();
                if Path::new(&socket)!=expected.as_path(){return Err("LOCAL_CATALOG_CONTEXT_CHANGED".into());}
                let groups=AudioEngine::get_local_album_tracks_at(&socket,&album_id)?.ok_or("EDITIONS_SOURCE")?;
                let tracks=groups.into_iter().flat_map(|g|g.tracks).filter(|t|t.item_type=="file").collect::<Vec<_>>();
                let uris=tracks.iter().map(|t|t.path.clone()).collect::<Vec<_>>();
                let sizes=album_file_sizes::inspect(context.library,context.configured,&uris);
                let after=recheck()?;
                let actual=app.state::<AudioState>().0
                    .try_lock().map_err(|_|"EDITIONS_SOURCE")?.local_album_socket_path();
                if after.observed_conflict||before.sources!=after.sources||actual!=socket||MpdSupervisor::socket_path()!=expected{return Err("LOCAL_CATALOG_CONTEXT_CHANGED".into());}
                Ok(Some(album_file_sizes::Profile::new(sizes,tracks.into_iter().map(|t|t.title),
                )))
            })?;
            Ok(result)
        }).await.map_err(|_|"EDITIONS_SOURCE".to_string())?,
    }
}

#[tauri::command]
async fn get_local_album_doctor(
    album_id: String,
    config_state: State<'_, ConfigState>,
    audio_state: State<'_, AudioState>,
) -> Result<library_doctor::Report, library_doctor::DoctorError> {
    let local_folders = config_state
        .0
        .lock()
        .map_err(|_| library_doctor::DoctorError::StateUnavailable)?
        .local_folders
        .clone();
    let socket_path = audio_state
        .0
        .lock()
        .map_err(|_| library_doctor::DoctorError::StateUnavailable)?
        .local_album_socket_path();
    // Both shared locks are released before catalog and filesystem I/O.
    tauri::async_runtime::spawn_blocking(move || {
        library_doctor::inspect_album_at(
            &socket_path,
            &MpdSupervisor::library_dir(),
            &album_id,
            &local_folders,
        )
    })
    .await
    .map_err(|_| library_doctor::DoctorError::TaskFailed)?
}

#[tauri::command]
async fn resolve_local_library_path(
    path: String,
    config_state: State<'_, ConfigState>,
) -> Result<String, String> {
    music_sources::require_local()?;
    let local_folders = config_state
        .0
        .lock()
        .map_err(|e| format!("Falha ao acessar pastas locais: {e}"))?
        .local_folders
        .clone();
    let library_dir = MpdSupervisor::library_dir();
    tauri::async_runtime::spawn_blocking(move || {
        resolve_local_library_path_in(&library_dir, &path, &local_folders).and_then(|resolved| {
            resolved
                .into_os_string()
                .into_string()
                .map_err(|_| "Caminho local não pode ser exibido em UTF-8".to_string())
        })
    })
    .await
    .map_err(|e| format!("Falha ao resolver localização local: {e}"))?
}

#[tauri::command]
async fn get_local_file_info(
    path: String,
    config_state: State<'_, ConfigState>,
    library_state: State<'_, SqliteLibraryState>,
) -> Result<local_file_info::LocalFileInfo, local_file_info::InfoError> {
    use local_file_info::InfoError;
    let permit = local_file_info::InspectionPermit::acquire()?;
    // The catalog names its tracks by source; there is no path under the engine's library to open.
    if path.starts_with("sqlite-") {
        let library = library_state.inner().clone();
        return tauri::async_runtime::spawn_blocking(move || {
            let _permit = permit;
            library.sqlite_file_info(&path)
        })
        .await
        .map_err(|_| InfoError::Unavailable)?;
    }
    let folders = config_state
        .0
        .lock()
        .map_err(|_| InfoError::Unavailable)?
        .local_folders
        .clone();
    let expected_folders = folders.clone();
    let library = MpdSupervisor::library_dir();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        tags::inspect_local_file_info(&library, &path, &folders)
    })
    .await
    .map_err(|_| InfoError::Unavailable)??;
    if config_state
        .0
        .lock()
        .map_err(|_| InfoError::Unavailable)?
        .local_folders
        != expected_folders
    {
        return Err(InfoError::Stale);
    }
    Ok(result)
}

#[tauri::command]
async fn get_local_track_tags(
    path: String,
    config_state: State<'_, ConfigState>,
) -> Result<tags::LocalTrackTags, tags::LocalTrackTagsError> {
    music_sources::require_local().map_err(|message| tags::LocalTrackTagsError {code:tags::LocalTrackTagsErrorCode::InvalidLocalPath,message,format:None,editable:false,unsupported_reason:None,committed:false,
    })?;
    let local_folders = config_state
        .0
        .lock()
        .map_err(|_| tags::LocalTrackTagsError::state_unavailable())?
        .local_folders
        .clone();
    let library_dir = MpdSupervisor::library_dir();
    tauri::async_runtime::spawn_blocking(move || {
        tags::inspect_local_track_tags(&library_dir, &path, &local_folders)
    })
    .await
    .map_err(|_| tags::LocalTrackTagsError::task_failed())?
}

#[tauri::command]
async fn get_local_album_tag_inspection(
    album_id: String,
    config_state: State<'_, ConfigState>,
) -> Result<tags::LocalAlbumTagInspection, tags::LocalTrackTagsError> {
    let local_folders = config_state
        .0
        .lock()
        .map_err(|_| tags::LocalTrackTagsError::state_unavailable())?
        .local_folders
        .clone();
    let library_dir = MpdSupervisor::library_dir();
    let socket_path = MpdSupervisor::socket_path().to_string_lossy().into_owned();
    tauri::async_runtime::spawn_blocking(move || {
        let track_uris = AudioEngine::get_local_album_track_uris_at(&socket_path, &album_id)
            .map_err(|error| {
                eprintln!(
                    "[Tags] Failed to resolve local catalog for album metadata inspection: {}",
                    crate::diagnostics::error_summary(&error)
                );
                tags::LocalTrackTagsError::album_catalog_failed()
            })?
            .ok_or_else(tags::LocalTrackTagsError::album_not_found)?;
        Ok(tags::inspect_local_album_tags(
            &library_dir,
            &album_id,
            track_uris,
            &local_folders,
        ))
    })
    .await
    .map_err(|_| tags::LocalTrackTagsError::task_failed())?
}

#[tauri::command]
async fn sqlite_library_tag_album_inspection(
    album_id: String,
    app: AppHandle,
    state: State<'_, SqliteLibraryState>,
) -> Result<tags::LocalAlbumTagInspection, tags::LocalTrackTagsError> {
    require_completed_setup(&app)
        .map_err(|_| tags::LocalTrackTagsError::experimental_features_disabled())?;
    let library = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        library.sqlite_tag_album_inspection(&album_id)
            .map_err(|_| tags::LocalTrackTagsError::album_catalog_failed())
    })
    .await
    .map_err(|_| tags::LocalTrackTagsError::task_failed())?
}

#[tauri::command]
async fn sqlite_library_track_tags(
    uri: String,
    app: AppHandle,
    state: State<'_, SqliteLibraryState>,
) -> Result<tags::LocalTrackTags, tags::LocalTrackTagsError> {
    require_completed_setup(&app)
        .map_err(|_| tags::LocalTrackTagsError::experimental_features_disabled())?;
    let library = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || library.sqlite_track_tags(&uri))
        .await
        .map_err(|_| tags::LocalTrackTagsError::task_failed())?
}

/// The write is done: a folder outside the engine's library has nothing to refresh there,
/// and a catalog left behind the file is reported as a refresh that did not happen.
fn complete_catalog_track_update<F>(
    write_result: tags::LocalTrackTagWriteResult,
    path: &str,
    catalog_reconciled: bool,
    library_dir: &Path,
    update: F,
) -> Result<LocalTrackTagUpdateResult, tags::LocalTrackTagsError>
where
    F: FnOnce(&str) -> Result<u64, TargetedLibraryUpdateErrorCode>,
{
    let engine_uri = engine_library_uri(library_dir, Path::new(path));
    let committed = write_result.committed;
    let outside = matches!(engine_uri, Ok(None));
    let mut result = complete_local_tag_update(path, Ok(write_result), |_| match engine_uri? {
        Some(uri) => update(&uri),
        None => Err(TargetedLibraryUpdateErrorCode::InvalidUri),
    })?;
    if committed && outside {
        result.mpd_refresh = LocalTagMpdRefresh { requested: false, success: true, job_id: None, error_code: None };
    }
    if committed && !catalog_reconciled {
        result.mpd_refresh.success = false;
        result.mpd_refresh.error_code = Some(TargetedLibraryUpdateErrorCode::RefreshTaskFailed);
    }
    Ok(result)
}

#[tauri::command]
async fn sqlite_library_track_tags_update(
    uri: String,
    expected_revision: String,
    patch: tags::LocalTrackTagUpdate,
    app: AppHandle,
    state: State<'_, SqliteLibraryState>,
) -> Result<LocalTrackTagUpdateResult, tags::LocalTrackTagsError> {
    require_completed_setup(&app)
        .map_err(|_| tags::LocalTrackTagsError::experimental_features_disabled())?;
    let library = state.inner().clone();
    let socket_path = MpdSupervisor::socket_path().to_string_lossy().into_owned();
    tauri::async_runtime::spawn_blocking(move || {
        let (written, path, reconciled) = library.update_sqlite_track(&uri, &expected_revision, &patch)?;
        complete_catalog_track_update(written, &path, reconciled, &MpdSupervisor::library_dir(), |engine_uri| {
            AudioEngine::update_library_path(&socket_path, engine_uri)
        })
    })
    .await
    .map_err(|_| tags::LocalTrackTagsError::task_failed())?
}

#[tauri::command]
async fn sqlite_library_tag_album_preflight(
    request: tags::LocalAlbumTagBatchPreflightRequest,
    app: AppHandle,
    state: State<'_, SqliteLibraryState>,
) -> Result<tags::LocalAlbumTagBatchPlan, tags::LocalAlbumTagBatchPreflightError> {
    require_completed_setup(&app)
        .map_err(|_| tags::LocalAlbumTagBatchPreflightError::experimental_features_disabled())?;
    let library = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || library.preflight_sqlite_tag_batch(request)
    )
    .await
    .map_err(|_| tags::LocalAlbumTagBatchPreflightError::task_failed())?
}

#[tauri::command]
async fn sqlite_library_tag_album_apply(
    request: tags::LocalAlbumTagBatchPreflightRequest,
    app: AppHandle,
    state: State<'_, SqliteLibraryState>,
) -> Result<LocalAlbumTagBatchResult, tags::LocalAlbumTagBatchPreflightError> {
    require_completed_setup(&app)
        .map_err(|_| tags::LocalAlbumTagBatchPreflightError::experimental_features_disabled())?;
    let library = state.inner().clone();
    let (write_result, catalog_reconciled, refresh_paths) = tauri::async_runtime::spawn_blocking(move || library.apply_sqlite_tag_batch(request)
    )
    .await
    .map_err(|_| tags::LocalAlbumTagBatchPreflightError::task_failed())??;
    let socket_path = MpdSupervisor::socket_path().to_string_lossy().into_owned();
    let fallback = write_result.clone();
    let refresh_paths_fallback = refresh_paths.clone();
    let mut result = match tauri::async_runtime::spawn_blocking(move || {
        complete_catalog_tag_batch(write_result, &refresh_paths, &MpdSupervisor::library_dir(), |uri| {
            AudioEngine::update_library_path(&socket_path, uri)
        })
    })
    .await
    {
        Ok(result) => result,
        Err(error) => {
            eprintln!("[SQLiteTags] MPD metadata refresh task failed: {}", crate::diagnostics::error_summary(&error));
            complete_local_album_tag_batch(fallback, |uri| {
                if refresh_paths_fallback.contains_key(uri) {
                    Err(TargetedLibraryUpdateErrorCode::RefreshTaskFailed)
                } else {
                    Err(TargetedLibraryUpdateErrorCode::InvalidUri)
                }
            })
        }
    };
    result.catalog_reconciled = Some(catalog_reconciled);
    eprintln!(
        "[SQLiteTags] album_batch_result committed={} unchanged={} failed={} not_attempted={} partial_commit={} catalog_reconciled={}",
        result.committed_count,
        result.unchanged_count,
        result.failed_count,
        result.not_attempted_count,
        result.partial_commit,
        catalog_reconciled,
    );
    Ok(result)
}

#[tauri::command]
async fn preflight_local_album_tag_batch(
    request: tags::LocalAlbumTagBatchPreflightRequest,
    config_state: State<'_, ConfigState>,
) -> Result<tags::LocalAlbumTagBatchPlan, tags::LocalAlbumTagBatchPreflightError> {
    let local_folders = config_state
        .0
        .lock()
        .map_err(|_| tags::LocalAlbumTagBatchPreflightError::state_unavailable())?
        .local_folders
        .clone();
    let library_dir = MpdSupervisor::library_dir();
    let socket_path = MpdSupervisor::socket_path().to_string_lossy().into_owned();
    tauri::async_runtime::spawn_blocking(move || {
        let track_uris = AudioEngine::get_local_album_track_uris_at(
            &socket_path,
            &request.album_id)
        .map_err(|error| {
            eprintln!(
                "[Tags] Failed to resolve local catalog for album metadata preflight: {}",
                crate::diagnostics::error_summary(&error)
            );
            tags::LocalAlbumTagBatchPreflightError::album_catalog_failed()
        })?
        .ok_or_else(tags::LocalAlbumTagBatchPreflightError::album_not_found)?;
        tags::preflight_local_album_tag_batch(
            &library_dir,
            request,
            track_uris,
            &local_folders)
    })
    .await
    .map_err(|_| tags::LocalAlbumTagBatchPreflightError::task_failed())?
}

#[tauri::command]
async fn apply_local_album_tag_batch(
    request: tags::LocalAlbumTagBatchPreflightRequest,
    config_state: State<'_, ConfigState>,
    watcher_state: State<'_, LocalWatcherState>,
) -> Result<LocalAlbumTagBatchResult, tags::LocalAlbumTagBatchPreflightError> {
    let local_folders = config_state
        .0
        .lock()
        .map_err(|_| tags::LocalAlbumTagBatchPreflightError::state_unavailable())?
        .local_folders
        .clone();
    let library_dir = MpdSupervisor::library_dir();
    let socket_path = MpdSupervisor::socket_path().to_string_lossy().into_owned();
    let own_writes = watcher_state.own_writes.clone();
    let (write_result, lease) = tauri::async_runtime::spawn_blocking(move || {
        let track_uris = AudioEngine::get_local_album_track_uris_at(
            &socket_path,
            &request.album_id)
        .map_err(|error| {
            eprintln!(
                "[Tags] Failed to resolve local catalog for album metadata application: {}",
                crate::diagnostics::error_summary(&error)
            );
            tags::LocalAlbumTagBatchPreflightError::album_catalog_failed()
        })?
        .ok_or_else(tags::LocalAlbumTagBatchPreflightError::album_not_found)?;
        let mut leases = Vec::new();
        for uri in &track_uris {
            if !local_media::is_virtual_cue_track_uri(uri) {
                if let Ok(lease) = own_writes.begin(&library_dir, &[uri.clone()]) { leases.push((uri.clone(), lease)); }
            }
        }
        let result = tags::apply_local_album_tag_batch(
            &library_dir,
            request,
            track_uris,
            &local_folders)?;
        Ok::<_, tags::LocalAlbumTagBatchPreflightError>((result, leases))
    })
    .await
    .map_err(|_| tags::LocalAlbumTagBatchPreflightError::task_failed())??;

    let socket_path = MpdSupervisor::socket_path().to_string_lossy().into_owned();
    let fallback = write_result.clone();
    let result = match tauri::async_runtime::spawn_blocking(move || {
        complete_local_album_tag_batch(write_result, |uri| {
            let result = AudioEngine::update_library_path(&socket_path, uri);
            if let Err(error) = result {
                eprintln!("[Tags] Targeted MPD refresh failed after album tag commit: {error:?}");
            }
            result
        })
    })
    .await
    {
        Ok(result) => Ok(result),
        Err(error) => {
            eprintln!(
                "[Tags] Targeted album MPD refresh task failed after commits: {}",
                crate::diagnostics::error_summary(&error)
            );
            Ok(complete_local_album_tag_batch(fallback, |_| {
                Err(TargetedLibraryUpdateErrorCode::RefreshTaskFailed)
            }))
        }
    };
    if let Ok(result) = &result {
        for (uri, lease) in lease {
            if let Some(track) = result.tracks.iter().find(|track| track.write.uri == uri) {
                let revision = track.write.tags.as_ref().map(|tags| tags.revision.as_str()).unwrap_or("");
                lease.complete(track.mpd_refresh.state == LocalAlbumTagMpdRefreshState::Accepted, revision,
                );
            }
        }
    }
    result
}

#[tauri::command]
async fn update_local_track_tags(
    path: String,
    expected_revision: String,
    patch: tags::LocalTrackTagUpdate,
    config_state: State<'_, ConfigState>,
    watcher_state: State<'_, LocalWatcherState>,
) -> Result<LocalTrackTagUpdateResult, tags::LocalTrackTagsError> {
    let local_folders = config_state
        .0
        .lock()
        .map_err(|_| tags::LocalTrackTagsError::state_unavailable())?
        .local_folders
        .clone();
    let library_dir = MpdSupervisor::library_dir();
    let refresh_path = path.clone();
    let own_writes = watcher_state.own_writes.clone();
    let (write_result, lease) = tauri::async_runtime::spawn_blocking(move || {
        let lease = own_writes.begin(&library_dir, &[path.clone()]).ok();
        let result = tags::update_local_track_tags(
            &library_dir,
            &path,
            &local_folders,
            &expected_revision,
            &patch,
        );
        (result, lease)
    })
    .await
    .map_err(|_| tags::LocalTrackTagsError::task_failed())?;

    let socket_path = MpdSupervisor::socket_path().to_string_lossy().into_owned();
    let refresh_result = if write_result
        .as_ref()
        .is_ok_and(|result| result.committed)
    {
        let refresh_uri = refresh_path.clone();
        tauri::async_runtime::spawn_blocking(move || {
            AudioEngine::update_library_path(&socket_path, &refresh_uri)
        })
        .await
        .unwrap_or(Err(TargetedLibraryUpdateErrorCode::RefreshTaskFailed))
    } else {
        Err(TargetedLibraryUpdateErrorCode::RefreshTaskFailed)
    };
    let result = complete_local_tag_update(&refresh_path, write_result, |_| refresh_result);
    if let (Some(lease), Ok(result)) = (lease, &result) { lease.complete(result.mpd_refresh.success, &result.tags.revision); }
    result
}

// A navigation effect reads these even while Local is open. Local favorite
// existence checks can enter NAS syscalls; never run them on the UI thread.
static FAVORITES_READS: bounded_artwork_io::Reads = bounded_artwork_io::Reads::new(1);

#[tauri::command]
async fn get_favorites(diagnostic_id: Option<u64>) -> Result<Vec<FavoriteAlbum>, String> {
    run_favorites_io(&FAVORITES_READS, "favorites.read", diagnostic_id, load_favorites,
    ).await
}

async fn run_favorites_io<T: Send + 'static>(
    reads: &'static bounded_artwork_io::Reads,
    operation: &'static str,
    diagnostic_id: Option<u64>,
    load: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let mut diagnostic = diagnostics::DevSpan::ipc(operation, diagnostic_id);
    diagnostic.phase("admission.try");
    let admission = reads.try_acquire().ok_or_else(|| "favorites_busy".to_string());
    diagnostic.result(&admission);
    let permit = admission?;
    diagnostic.phase("executor.queued");
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        diagnostic.phase("filesystem.favorites");
        let result = load();
        diagnostic.result(&result);
        result
    }).await.map_err(|_| "Consulta dos favoritos indisponível.".to_string())?
}

fn load_favorites() -> Result<Vec<FavoriteAlbum>, String> {
    let config = match AppConfig::load() {
        Ok(config) => Some(config),
        Err(error) => {
            eprintln!(
                "[Favorites] Configuration unavailable; artwork preserved: {}",
                crate::diagnostics::error_summary(&error)
            );
            None
        }
    };
    let mut albums=FavoriteAlbum::load_all(config.as_ref())?;
    albums.retain(|album| match album.source.as_str() { "local" => music_sources::local(), "plex" => music_sources::plex(), _ => true ,
    });
    Ok(albums)
}

#[tauri::command]
async fn toggle_favorite(album: FavoriteAlbum, diagnostic_id: Option<u64>) -> Result<bool, String> {
    run_favorites_io(&FAVORITES_READS, "favorites.toggle", diagnostic_id, move || {
        let config = AppConfig::load()?;
        if (album.source == "local" && !music_sources::local()) || (album.source == "plex" && !music_sources::plex()) { return Err("SOURCE_DISABLED".into()); }
        FavoriteAlbum::toggle(album, &config)
    },
    ).await
}

/// Picks an M3U file and creates a playlist from the entries found in the library.
#[tauri::command]
async fn import_playlist_m3u(app: AppHandle) -> Result<Option<m3u::ImportReport>, String> {
    let library = app.state::<SqliteLibraryState>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = rfd::FileDialog::new().add_filter("M3U", &["m3u", "m3u8"]).pick_file() else { return Ok(None) };
        let bytes = m3u::read(&path)?;
        let folder = path.parent().ok_or("M3U_READ_FAILED")?;
        let found = m3u::matching(&bytes, folder, &library.playlist_files()?);
        let state = app.state::<PlaylistState>();
        let store = state.0.lock().map_err(|_| "PLAYLISTS_UNAVAILABLE")?;
        let matched = found.items.len();
        let playlist = if matched == 0 { None } else {
            let taken = store.list()?.into_iter().map(|playlist| playlist.name).collect::<Vec<_>>();
            Some(store.create_with_items(&m3u::free_name(&path, &taken), found.items)?)
        };
        Ok(Some(m3u::ImportReport { playlist, matched, not_found: found.not_found, urls: found.urls }))
    }).await.map_err(|_| "M3U_READ_FAILED")?
}

/// Writes the local files of a playlist as M3U8 where the user chooses.
#[tauri::command]
async fn export_playlist_m3u(app: AppHandle, id: String) -> Result<Option<m3u::ExportReport>, String> {
    let library = app.state::<SqliteLibraryState>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let playlist = app.state::<PlaylistState>().0.lock().map_err(|_| "PLAYLISTS_UNAVAILABLE")?.get(&id)?;
        let name = playlist.name.replace(['/', '\\', '\0'], "_");
        let Some(path) = rfd::FileDialog::new().add_filter("M3U8", &["m3u8"])
            .set_file_name(format!("{name}.m3u8")).save_file() else { return Ok(None) };
        let folder = path.parent().ok_or("M3U_WRITE_FAILED")?;
        let folder = std::fs::canonicalize(folder).map_err(|_| "M3U_WRITE_FAILED")?;
        let items = playlist.items.into_iter().map(|item| (item.media_locator, item.metadata)).collect::<Vec<_>>();
        let (text, report) = m3u::render(&items, &folder, &library.playlist_files()?);
        // Nothing to write: no empty file replaces what the user chose.
        if report.exported > 0 {
            std::fs::write(&path, text).map_err(|_| "M3U_WRITE_FAILED")?;
        }
        Ok(Some(report))
    }).await.map_err(|_| "M3U_WRITE_FAILED")?
}

#[tauri::command]
fn list_playlists(state: State<PlaylistState>) -> Result<Vec<Playlist>, String> {
    state
        .0
        .lock()
        .map_err(|_| "O estado das playlists está indisponível.".to_string())?
        .list()
}

#[tauri::command]
fn create_playlist(name: String, state: State<PlaylistState>) -> Result<Playlist, String> {
    state
        .0
        .lock()
        .map_err(|_| "O estado das playlists está indisponível.".to_string())?
        .create(&name)
}

#[tauri::command]
fn create_playlist_with_items(
    name: String,
    items: Vec<NewPlaylistItem>,
    state: State<PlaylistState>,
) -> Result<Playlist, String> {
    state
        .0
        .lock()
        .map_err(|_| "O estado das playlists está indisponível.".to_string())?
        .create_with_items(&name, items)
}

#[tauri::command]
fn rename_playlist(
    id: String,
    name: String,
    state: State<PlaylistState>,
) -> Result<Playlist, String> {
    state
        .0
        .lock()
        .map_err(|_| "O estado das playlists está indisponível.".to_string())?
        .rename(&id, &name)
}

#[tauri::command]
fn delete_playlist(id: String, state: State<PlaylistState>) -> Result<(), String> {
    state
        .0
        .lock()
        .map_err(|_| "O estado das playlists está indisponível.".to_string())?
        .delete(&id)
}

#[tauri::command]
fn add_playlist_item(
    playlist_id: String,
    item: NewPlaylistItem,
    state: State<PlaylistState>,
) -> Result<Playlist, String> {
    state
        .0
        .lock()
        .map_err(|_| "O estado das playlists está indisponível.".to_string())?
        .add_item(&playlist_id, item)
}

#[tauri::command]
fn add_playlist_items(
    playlist_id: String,
    items: Vec<NewPlaylistItem>,
    state: State<PlaylistState>,
) -> Result<Playlist, String> {
    state
        .0
        .lock()
        .map_err(|_| "O estado das playlists está indisponível.".to_string())?
        .add_items(&playlist_id, items)
}

#[tauri::command]
fn remove_playlist_item(
    playlist_id: String,
    item_id: String,
    state: State<PlaylistState>,
) -> Result<Playlist, String> {
    state
        .0
        .lock()
        .map_err(|_| "O estado das playlists está indisponível.".to_string())?
        .remove_item(&playlist_id, &item_id)
}

#[tauri::command]
fn reorder_playlist_items(
    playlist_id: String,
    ordered_item_ids: Vec<String>,
    state: State<PlaylistState>,
) -> Result<Playlist, String> {
    state
        .0
        .lock()
        .map_err(|_| "O estado das playlists está indisponível.".to_string())?
        .reorder_items(&playlist_id, &ordered_item_ids)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum PlaylistItemAvailabilityStatus {
    Available,
    Missing,
    Unavailable,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
struct PlaylistItemAvailability {
    item_id: String,
    status: PlaylistItemAvailabilityStatus,
    reason: Option<String>,
}

fn local_playlist_item_availability(
    item_id: String,
    result: Result<bool, String>,
) -> PlaylistItemAvailability {
    match result {
        Ok(true) => PlaylistItemAvailability {
            item_id,
            status: PlaylistItemAvailabilityStatus::Available,
            reason: None,
        },
        Ok(false) => PlaylistItemAvailability {
            item_id,
            status: PlaylistItemAvailabilityStatus::Missing,
            reason: None,
        },
        Err(reason) => PlaylistItemAvailability {
            item_id,
            status: PlaylistItemAvailabilityStatus::Unavailable,
            reason: Some(reason),
        },
    }
}

fn plex_playlist_item_availability(
    item_id: String,
    availability: PlexMediaAvailability,
) -> PlaylistItemAvailability {
    match availability {
        PlexMediaAvailability::Available => PlaylistItemAvailability {
            item_id,
            status: PlaylistItemAvailabilityStatus::Available,
            reason: None,
        },
        PlexMediaAvailability::Missing => PlaylistItemAvailability {
            item_id,
            status: PlaylistItemAvailabilityStatus::Missing,
            reason: None,
        },
        PlexMediaAvailability::Unavailable(reason) => PlaylistItemAvailability {
            item_id,
            status: PlaylistItemAvailabilityStatus::Unavailable,
            reason: Some(reason),
        },
    }
}

#[tauri::command]
async fn resolve_playlist_items(
    app: AppHandle,
    playlist_id: String,
    playlist_state: State<'_, PlaylistState>,
    audio_state: State<'_, AudioState>,
    plex_state: State<'_, PlexState>,
    sqlite_library: State<'_, SqliteLibraryState>,
) -> Result<Vec<PlaylistItemAvailability>, String> {
    let configured_roots = app.state::<ConfigState>().0
        .lock()
        .map_err(|_| "SQLITE_TRACK_UNAVAILABLE_OR_CHANGED")?.local_folders.clone();
    let playlist = playlist_state
        .0
        .lock()
        .map_err(|_| "O estado das playlists está indisponível.".to_string())?
        .get(&playlist_id)?;
    let plex_client = plex_state
        .0
        .lock()
        .map(|client| client.clone())
        .map_err(|_| "O estado da conexão Plex está indisponível.".to_string());
    if music_sources::navidrome() && playlist.items.iter().any(|t|matches!(t.media_locator,MediaLocator::Navidrome{..})) { let _ = navidrome::navidrome_status(app.clone()).await; }
    if music_sources::jellyfin() && playlist.items.iter().any(|t| matches!(t.media_locator, MediaLocator::Jellyfin { .. })) { let _ = jellyfin::jellyfin_status(app).await; }
    let mut statuses = Vec::with_capacity(playlist.items.len());
    for item in playlist.items {
        if music_sources::require_locator(&item.media_locator).is_err() { continue; }
        let status = match &item.media_locator {
            MediaLocator::Upnp { .. } | MediaLocator::Radio { .. } => {
                local_playlist_item_availability(item.id, Err("UPNP_SESSION_EXPIRED".into()))}
            MediaLocator::Navidrome { .. } => local_playlist_item_availability(item.id, navidrome::available(&item.media_locator).await,
            ),
            MediaLocator::Jellyfin { .. } => local_playlist_item_availability(item.id, jellyfin::available(&item.media_locator).await),
            MediaLocator::Local { uri } => {
                let result = if SqliteLibraryState::is_sqlite_track_locator(uri) {
                    sqlite_library.resolve_playback_locator_with_roots(uri, &configured_roots).map(|_| true)
                } else {
                    audio_state
                        .0
                        .lock()
                        .map_err(|_| "O estado da biblioteca local está indisponível.".to_string())
                        .and_then(|audio| audio.local_media_exists(uri))
                };
                local_playlist_item_availability(item.id, result)
            }
            MediaLocator::Plex { .. } => {
                let availability = match &plex_client {
                    Ok(client) => client.media_availability(&item.media_locator).await,
                    Err(reason) => PlexMediaAvailability::Unavailable(reason.clone()),
                };
                plex_playlist_item_availability(item.id, availability)
            }
        };
        statuses.push(status);
    }
    Ok(statuses)
}

const NO_PLAYABLE_PLAYLIST_ITEMS: &str = "playlist_no_playable_items";
const PLAYBACK_FILES_MISSING: &str = "PLAYBACK_FILES_MISSING";
const PLAYBACK_SOURCE_UNAVAILABLE: &str = "PLAYBACK_SOURCE_UNAVAILABLE";
const SELECTED_PLAYLIST_ITEM_UNAVAILABLE: &str = "playlist_selected_item_unavailable";

#[derive(Serialize)]
struct PlaylistPlaybackResult {
    skipped_count: usize,
}

struct PreparedPlaylistPlayback {
    tracks: Vec<TrackMetadata>,
    playback_uris: Vec<String>,
    start_index: usize,
    /// Left out because the track itself is gone.
    skipped_count: usize,
    /// Left out because their server is away or wants a new sign-in.
    server_skips: Vec<playback_notice::ServerSkip>,
}

fn prepare_playlist_playback(
    playlist: &Playlist,
    resolved_uris: Vec<Option<(String, Option<PlexImageRef>)>>,
    start_item_id: Option<&str>,
) -> Result<PreparedPlaylistPlayback, String> {
    if resolved_uris.len() != playlist.items.len() {
        return Err("A resolução da playlist retornou uma quantidade inválida de itens.".into());
    }
    if let Some(id) = start_item_id {
        if !playlist.items.iter().any(|item| item.id == id) {
            return Err("Item da playlist não encontrado.".into());
        }
    }
    let mut tracks = Vec::new();
    let mut playback_uris = Vec::new();
    let mut start_index = None;
    for (item, uri) in playlist.items.iter().zip(resolved_uris) {
        if let Some((uri, artwork)) = uri {
            if start_item_id == Some(item.id.as_str()) {
                start_index = Some(tracks.len());
            }
            tracks.push(TrackMetadata {
                title: item.metadata.title.clone(),
                artist: item.metadata.artist.clone(),
                album: item.metadata.album.clone(),
                thumb: None,
                plex_image: artwork,
                media_locator: Some(item.media_locator.clone()),
                uri: match &item.media_locator {
                    // Resolve Local occurrences afresh for this exact locator.
                    // For SQLite CUE this is the transient range token, not
                    // the persisted opaque locator.
                    MediaLocator::Local { .. } => uri.clone(),
                    MediaLocator::Plex { .. } | MediaLocator::Upnp { .. } | MediaLocator::Radio { .. } | MediaLocator::Navidrome { .. } | MediaLocator::Jellyfin { .. } => String::new(),
                },
                duration: item.metadata.duration,
            });
            playback_uris.push(uri);
        } else if start_item_id == Some(item.id.as_str()) {
            return Err(SELECTED_PLAYLIST_ITEM_UNAVAILABLE.into());
        }
    }
    if tracks.is_empty() {
        return Err(NO_PLAYABLE_PLAYLIST_ITEMS.into());
    }
    Ok(PreparedPlaylistPlayback {
        skipped_count: playlist.items.len() - tracks.len(),
        server_skips: Vec::new(),
        tracks,
        playback_uris,
        start_index: start_index.unwrap_or(0),
    })
}

fn shuffle_prepared_playlist_playback(
    prepared: &mut PreparedPlaylistPlayback,
    mut random_index: impl FnMut(usize) -> Result<usize, String>,
) -> Result<(), String> {
    for end in (1..prepared.tracks.len()).rev() {
        let index = random_index(end + 1)?;
        if index > end {
            return Err("Índice aleatório inválido para a playlist.".into());
        }
        prepared.tracks.swap(index, end);
        prepared.playback_uris.swap(index, end);
    }
    prepared.start_index = 0;
    Ok(())
}

fn random_playlist_index(upper: usize, source: &mut impl Read) -> Result<usize, String> {
    let upper = upper as u64;
    let threshold = upper.wrapping_neg() % upper;
    loop {
        let mut bytes = [0u8; 8];
        source.read_exact(&mut bytes)
            .map_err(|error| format!("Falha ao obter aleatoriedade para a playlist: {error}"))?;
        let value = u64::from_ne_bytes(bytes);
        if value >= threshold {
            return Ok((value % upper) as usize);
        }
    }
}

#[tauri::command]
async fn play_playlist(
    app: AppHandle,
    playlist_id: String,
    intent: Option<String>,
    start_item_id: Option<String>,
    shuffle: Option<bool>,
    playlist_state: State<'_, PlaylistState>,
) -> Result<PlaylistPlaybackResult, String> {
    play_saved_playlist(&app, intent, start_item_id, shuffle == Some(true), None, || {
        playlist_state.0.lock()
            .map_err(|_| "O estado das playlists está indisponível.".to_string())?
            .get(&playlist_id)
    }).await
}

/// Where each item of a saved playlist plays from, in order (`None` leaves it out), and what
/// the servers kept out.
async fn resolve_saved_items(
    playlist: &mut Playlist,
    start_item_id: Option<&str>,
    plex_client: &plex::PlexClient,
    sqlite_library: &SqliteLibraryState,
    configured_roots: &[String],
    local_exists: impl Fn(&str) -> Result<bool, String>,
    superseded: impl Fn() -> bool,
) -> Result<(Vec<Option<(String, Option<plex::PlexImageRef>)>>, Vec<playback_notice::ServerSkip>), String> {
    let servers = server_lookup::Servers::new(playlist.items.iter()
        .filter_map(|item| server_lookup::Server::of(&item.media_locator)));
    let lookups = playlist.items.iter_mut().map(|item| {
        let (servers, plex_client, sqlite_library) = (&servers, plex_client, sqlite_library);
        let local_exists = &local_exists;
        async move {
            let server = server_lookup::Server::of(&item.media_locator);
            let resolve = async move {
                music_sources::require_locator(&item.media_locator)?;
                let uri = match &item.media_locator {
                    MediaLocator::Upnp { .. } | MediaLocator::Radio { .. } => None,
                    MediaLocator::Jellyfin { .. } => {
                        match jellyfin::resolve_saved(&item.media_locator).await {
                            Ok((uri, locator)) => { item.media_locator = locator; Some((uri, None)) },
                            Err(error) if is_individual_media_unavailable(&error) => None,
                            Err(error) => return Err(error),
                        }
                    }
                    MediaLocator::Navidrome { .. } => {
                        match navidrome::resolve_saved(&item.media_locator).await {
                            Ok((uri, locator)) => { item.media_locator=locator; Some((uri,None)) },
                            Err(error) if is_individual_media_unavailable(&error) => None,
                            Err(error) => return Err(error),
                        }
                    }
                    MediaLocator::Local { uri } => {
                        if SqliteLibraryState::is_sqlite_sacd_locator(uri) {
                            let stereo = sonante_sqlite_catalog::SacdTrackLocator::parse(uri)
                                .is_ok_and(|locator| {
                                    locator.area_slot == sonante_sqlite_catalog::SacdAreaSlot::Stereo});
                            if !stereo {
                                eprintln!("[Playlist] SACD item {} is not stereo-playable.", item.id);
                                None
                            } else {
                                match sqlite_library.verify_sacd_playback_locator(uri) {
                                    Ok(_) => Some((String::new(), None)),
                                    Err(error) if is_individual_media_unavailable(&error) => None,
                                    Err(error) => return Err(error),
                                }
                            }
                        } else if SqliteLibraryState::is_sqlite_track_locator(uri) {
                            match sqlite_library.resolve_playback_locator_with_roots(uri, configured_roots) {
                                Ok(path) => Some((path, None)),
                                Err(error) if is_individual_media_unavailable(&error) => {
                                    eprintln!("[Playlist] SQLite item {} is unavailable or no longer current.", item.id);
                                    None
                                }
                                Err(error) => return Err(error),
                            }
                        } else {
                            let exists = local_exists(uri);
                            match exists {
                                Ok(true) => Some((uri.clone(), None)),
                                Ok(false) => None,
                                Err(error) => {
                                    eprintln!("[Playlist] Failed to verify local item {} in MPD.", item.id);
                                    return Err(error)
                                }
                            }
                        }
                    }
                    MediaLocator::Plex { .. } => {
                        let (availability, artwork) = plex_client
                            .selection_availability(&item.media_locator).await?;
                        match availability {
                            PlexMediaAvailability::Available => {
                                match plex_client
                                .resolve_media_locator(&item.media_locator).await {
                                Ok(uri) => Some((plex_stream::for_engine(&item.media_locator, uri), artwork)),
                                Err(error) => {
                                    eprintln!("[Playlist] Failed to resolve Plex item {}.", item.id);
                                    return Err(error)
                                }
                            }}
                            PlexMediaAvailability::Missing => None,
                            PlexMediaAvailability::Unavailable(_) => return Err("PLEX_SOURCE_UNAVAILABLE".into()),
                        }
                    }
                };
                Ok::<_, String>(uri)
            };
            match server {
                Some(server) => servers.ask(server, resolve).await,
                None => resolve.await.map(Ok),
            }
        }
    });
    let results = server_lookup::unless_superseded(futures_util::future::join_all(lookups), superseded).await?;
    let mut resolved_uris = Vec::with_capacity(playlist.items.len());
    let mut clicked_away: Option<server_lookup::Away> = None;
    for (item, result) in playlist.items.iter().zip(results) {
        resolved_uris.push(match result? {
            Ok(uri) => uri,
            Err(away) => {
                if start_item_id == Some(item.id.as_str()) { clicked_away = Some(away); }
                None
            }
        });
    }
    let server_skips = servers.skips();
    if let Some(away) = clicked_away {
        return Err(server_lookup::refusal(&[away.skip()]));
    }
    if !server_skips.is_empty() && resolved_uris.iter().all(Option::is_none) {
        return Err(server_lookup::refusal(&server_skips));
    }
    Ok((resolved_uris, server_skips))
}

async fn play_saved_playlist(
    app: &AppHandle,
    intent: Option<String>,
    start_item_id: Option<String>,
    shuffle: bool,
    remote_guard: Option<remote::Guard>,
    load_playlist: impl FnOnce() -> Result<Playlist, String>,
) -> Result<PlaylistPlaybackResult, String> {
    let transactions = app.state::<ConfigTransactionState>();
    let audio_state = app.state::<AudioState>();
    let plex_state = app.state::<PlexState>();
    let sqlite_library = app.state::<SqliteLibraryState>();
    let check_remote = || {
        if remote_guard.as_ref().is_some_and(|current| !current()) {
            Err("REMOTE_CHANGED".to_string())
        } else {
            Ok(())
        }
    };
    check_remote()?;
    let configured_roots = app.state::<ConfigState>().0
        .lock()
        .map_err(|_| "SQLITE_TRACK_UNAVAILABLE_OR_CHANGED")?.local_folders.clone();
    let token = admit_or_validate_playback_checked(&audio_state.0, &transactions, intent, |_| check_remote())?;
    if shuffle && start_item_id.is_some() {
        return Err("Não é possível combinar embaralhamento com início em uma faixa.".into());
    }
    let mut playlist = load_playlist()?;
    let plex_client = plex_state
        .0
        .lock()
        .map_err(|_| "O estado da conexão Plex está indisponível.".to_string())?
        .clone();
    let context = initial_playback_context(&transactions, Some(&token))?;
    let initial = context.is_some();
    let reference_tracks = playlist.items.iter().map(|item| TrackMetadata {
        title: item.metadata.title.clone(), artist: item.metadata.artist.clone(), album: item.metadata.album.clone(),
        thumb: None, plex_image: None, media_locator: Some(item.media_locator.clone()), uri: String::new(), duration: item.metadata.duration
    ,
        }).collect::<Vec<_>>();
    if context.as_ref().is_some_and(|scope| !scope.accepts_tracks(&reference_tracks, &plex_client)) { return Err(initial_plex_playback::WAIT.into()); }
    if music_sources::navidrome() && playlist.items.iter().any(|t|matches!(t.media_locator,MediaLocator::Navidrome{..})) { navidrome::navidrome_status(app.clone()).await?; }
    if music_sources::jellyfin() && playlist.items.iter().any(|t| matches!(t.media_locator, MediaLocator::Jellyfin { .. })) { jellyfin::jellyfin_status(app.clone()).await?; }
    let looked_up = resolve_saved_items(&mut playlist, start_item_id.as_deref(), &plex_client, &sqlite_library, &configured_roots,
        |uri| audio_state.0.lock().map_err(|_| "O estado de reprodução está indisponível.".to_string())?.local_media_exists(uri),
        || check_remote().is_err()
            || audio_state.0.try_lock().is_ok_and(|audio| audio.validate_playback_intent(&token).is_err())).await;
    check_remote()?;
    let (resolved_uris, server_skips) = looked_up.inspect_err(|error| server_lookup::announce_refusal(error))?;
    { let audio = audio_state.0.lock().map_err(|_| "Playback unavailable")?;
      check_remote()?;
      initial_playback_context(&transactions, Some(&token))?; audio.validate_playback_intent(&token)?; }
    let mut prepared = prepare_playlist_playback(&playlist, resolved_uris, start_item_id.as_deref())?;
    prepared.skipped_count -= server_skips.iter().map(|skip| skip.count).sum::<usize>();
    if shuffle && prepared.tracks.len() > 1 {
        let mut source = std::fs::File::open("/dev/urandom")
            .map_err(|error| format!("Falha ao obter aleatoriedade para a playlist: {error}"))?;
        shuffle_prepared_playlist_playback(&mut prepared, |upper| {
            random_playlist_index(upper, &mut source)})?;
    }
    #[cfg(target_os = "linux")]
    let sacd_session = {
        let session = prepare_sacd_playback_session(app, &prepared.tracks, &sqlite_library, &token, None).await?;
        install_sacd_transport_uris(&mut prepared.tracks, session.as_ref())?;
        for (track, uri) in prepared.tracks.iter().zip(&mut prepared.playback_uris) {
            if matches!(&track.media_locator, Some(MediaLocator::Local { uri }) if SqliteLibraryState::is_sqlite_sacd_locator(uri)) {
                *uri = track.uri.clone();
            }
        }
        session
    };
    #[cfg(not(target_os = "linux"))]
    if prepared.tracks.iter().any(|track| matches!(&track.media_locator, Some(MediaLocator::Local { uri }) if SqliteLibraryState::is_sqlite_sacd_locator(uri))) {
        return Err("SACD_PLAYBACK_REQUIRES_LINUX".into());
    }
    if let Some(scope) = &context {
        let plex = plex_state.0.lock().map_err(|_| "Plex unavailable")?;
        if !scope.accepts_resolved(&prepared.tracks, &prepared.playback_uris, &plex) { return Err(initial_plex_playback::WAIT.into()); }
    }
    let effect = if initial { InitialPlaybackEffect::VerifiedMedia(prepared.playback_uris.clone()) } else { InitialPlaybackEffect::Queue };
    let source_generations = sqlite_library.playback_source_generations(&prepared.tracks)?;
    wait_for_queue_replacement_admission(app.clone(), &token, context.clone(), remote_guard.clone()).await?;
    finish_playback_effect(&audio_state.0, &transactions, &token, effect,
        |audio| {
            check_remote()?;
            #[cfg(target_os = "linux")]
            if sacd_session.is_some() { audio.ensure_queue_media_capacity(true)?; }
            sqlite_library.with_playback_generation_guard(&source_generations, || {
                revalidate_sqlite_playback_bindings(&prepared.tracks, &prepared.playback_uris, &sqlite_library, &configured_roots,
            )?;
                let result = music_sources::with_bound_tracks(prepared.tracks, |tracks| {
                    check_remote()?;
                    audio.play_tracks(tracks, prepared.playback_uris, prepared.start_index)
                });
                #[cfg(target_os = "linux")]
                publish_sacd_queue_resource(audio, sacd_session.as_ref(), &result);
                result
            })
        })?;
    playback_notice::skipped(server_skips);
    Ok(PlaylistPlaybackResult {
        skipped_count: prepared.skipped_count,
    })
}

#[tauri::command]
async fn get_local_cover(path: String, app: AppHandle, diagnostic_id: Option<u64>,
) -> Result<Option<String>, String> {
    music_sources::require_local()?;
    let mut diagnostic = diagnostics::DevSpan::ipc("cover.local", diagnostic_id);
    diagnostic.phase("admission.try");
    let admission = bounded_artwork_io::COVER_READS.acquire();
    diagnostic.result(&admission);
    let permit = admission?;
    diagnostic.phase("executor.queued");
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        diagnostic.phase("wait.config");
        let result = with_local_cover_context(&app, |before, recheck, context| {
            if before.observed_conflict { return Err("LOCAL_COVER_IDENTITY_CONFLICT".into()); }
            let socket_path = MpdSupervisor::socket_path().to_string_lossy().into_owned();
            let verify = || -> Result<(), String> {
                // Retain the real config/Lease/transaction checks at each I/O
                // boundary. SourceCoverTarget separately revalidates source B
                // and held physical FDs. Full original inventories are checked
                // once more below, before any artwork result is published.
                (context.validate_config)()?;
                if MpdSupervisor::socket_path().to_string_lossy().as_ref() != socket_path.as_str() {
                    return Err("LOCAL_COVER_CONTEXT_CHANGED".into());
                }
                Ok(())
            };
            verify()?;
            diagnostic.phase("filesystem");
            let cover = local_media::with_source_cover_target(
                context.owner, context.cover_owner, context.coordinator, context.library, context.configured, &path,
                |target| {
                    AudioEngine::get_local_cover_from_source(&socket_path, &path, target, &verify)},
            )?;
            verify()?;
            let after = recheck()?;
            if after.observed_conflict { return Err("LOCAL_COVER_IDENTITY_CONFLICT".into()); }
            if before.sources != after.sources { return Err("LOCAL_COVER_CONTEXT_CHANGED".into()); }
            verify()?;
            Ok(cover)
        }).map(|(cover, _)| cover);
        diagnostic.result(&result);
        result
    }).await.map_err(|_| "Consulta de capa local indisponível.".to_string())?
}

#[tauri::command]
async fn get_local_covers(paths: Vec<String>, app: AppHandle,
) -> Result<Vec<Result<Option<String>,String>>,String> {
    music_sources::require_local()?;
    if paths.is_empty() || paths.len()>2 || paths.iter().any(|path|path.len()>4096) {
        return Err("LOCAL_COVER_BATCH_BOUND".into());
    }
    let permit=bounded_artwork_io::COVER_READS.acquire()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _permit=permit;
        with_local_cover_context(&app, |before,recheck,context| {
            if before.observed_conflict {return Err("LOCAL_COVER_IDENTITY_CONFLICT".into());}
            let socket=MpdSupervisor::socket_path().to_string_lossy().into_owned();
            let verify=||->Result<(),String> {
                (context.validate_config)()?;
                if MpdSupervisor::socket_path().to_string_lossy().as_ref()!=socket.as_str() {
                    return Err("LOCAL_COVER_CONTEXT_CHANGED".into());
                }
                Ok(())
            };
            verify()?;
            let covers=context.inventory.read_cover_pair_in_context(context.owner,context.cover_owner,context.coordinator,
                context.library,context.configured,&paths,|path,target|
                    {
                    AudioEngine::get_local_cover_from_source(&socket,path,target,&verify)},
            )?;
            verify()?;
            let after=recheck()?;
            if after.observed_conflict {return Err("LOCAL_COVER_IDENTITY_CONFLICT".into());}
            if before.sources!=after.sources {return Err("LOCAL_COVER_CONTEXT_CHANGED".into());}
            verify()?;
            Ok(covers)
        }).map(|(covers,_)|covers)
    }).await.map_err(|_|"Consulta de capas locais indisponível.".to_string())?
}

#[tauri::command]
async fn get_online_album_metadata_details(
    mbid: String,
) -> Result<online_metadata::ReleaseDetails, online_metadata::SearchError> {
    online_metadata::lookup(mbid).await
}

#[tauri::command]
async fn search_online_album_metadata(
    request: online_metadata::SearchRequest,
) -> Result<online_metadata::SearchResult, online_metadata::SearchError> {
    online_metadata::search(request).await
}

#[tauri::command]
async fn get_online_album_cover(
    request: online_artwork::OnlineAlbumCoverRequest,
    config_state: State<'_, ConfigState>,
    cache_only: Option<bool>,
) -> Result<Option<String>, String> {
    let enabled = config_state
        .0
        .lock()
        .map_err(|_| "Configuração indisponível.".to_string())?
        .online_artwork_enabled;
    if cache_only == Some(true) {
        return online_artwork::cached_cover(request, enabled).await;
    }
    online_artwork::get_online_album_cover(request, enabled).await
}

#[tauri::command]
async fn get_online_cover_cache_status(
    request: online_artwork::OnlineAlbumCoverRequest,
) -> Result<String, String> {
    online_artwork::cached_cover_status(request).await
}

#[tauri::command]
async fn get_artwork_enrichment_progress(
) -> Result<std::collections::BTreeMap<String, artwork_progress::Entry>, String> {
    artwork_progress::read().await
}

#[tauri::command]
async fn save_artwork_enrichment_progress(
    changes: Vec<artwork_progress::Change>,
) -> Result<(), String> {
    artwork_progress::write(changes).await
}

#[tauri::command]
async fn pick_directory() -> Option<String> {
    rfd::AsyncFileDialog::new()
        .set_title("Selecionar Pasta de Músicas")
        .pick_folder()
        .await
        .map(|p| p.path().to_string_lossy().to_string())
}

#[tauri::command]
async fn check_local_library(app: AppHandle, source_id: Option<String>, expected_folders: Option<Vec<String>>,
) -> Result<bool, String> {
    music_sources::require_local()?;
    tauri::async_runtime::spawn_blocking(move || {
        run_managed_mirror_refresh(&app, ManagedMirrorRefreshMode::Check, source_id.as_deref(), expected_folders.as_deref(),
        )
    })
    .await
    .map_err(|error| format!("Falha na tarefa de verificação da biblioteca: {error}"))?
}

#[tauri::command]
async fn rescan_library(app: AppHandle) -> Result<(), String> {
    music_sources::require_local()?;
    tauri::async_runtime::spawn_blocking(move || run_managed_manual_rescan(&app))
        .await
        .map_err(|error| format!("Falha na tarefa de rescan da biblioteca: {error}"))?
}

#[tauri::command]
async fn get_config(app: AppHandle) -> Result<AppConfig, String> {
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<profile_lease::State>().lease()?.validate()?;
        read_config_after_startup_reconciliation(
            &app.state::<ConfigState>(),
            &app.state::<ConfigTransactionState>(),
            &MpdSupervisor::sonante_config_dir(),
        )
    })
    .await
    .map_err(|error| format!("Falha na tarefa de leitura da configuração: {error}"))?
}

// Guards stay on this worker's stack through the callback and final validation.
// This context binds a consistent profile/config/ledger/mirror. It never grants
// physical-file or playback access; each caller has its own finite read scope.
// Constructed only by the real guard-owning helper; never serialized.
struct LocalSourceReadContext<'a> {
    owner: &'a profile_lease::Lease,
    cover_owner: local_media::CoverReadOwner<'a>,
    coordinator: &'a config_save_operation::Coordinator,
    library: &'a Path,
    configured: &'a [String],
    validate_config: &'a dyn Fn() -> Result<(), String>,
    inventory: &'a source_availability::PreliminaryInventory,
}
// Read-only variant for the guard-owning local-source context only.
// Existing startup/Save callers retain the original hardening loader.
fn read_local_source_config_with_startup_guard(
    state: &ConfigState,
    transactions: &ConfigTransactionState,
    config_dir: &Path,
    startup_owned: &std::sync::MutexGuard<'_, bool>,
) -> Result<AppConfig, String> {
    if transactions
        .operations
        .snapshot()?
        .is_some_and(|op| op.phase == config_save_operation::Phase::Uncertain)
    {
        return Err(
            "CONFIG_PERSISTENCE_UNCERTAIN: conclusão do Save não confirmada.".to_string());
    }
    if !transactions.operations.active() {
        if **startup_owned {
            managed_save_intent::check_active_startup_reconciliation(config_dir)?;
        } else {
            managed_save_intent::check_startup(config_dir)?;
        }
        // The caller pins, parses and compares persisted bytes immediately
        // below. Do not use the hardening loader here: chmod changes the
        // profile ctime and invalidates the retained D03 snapshot.
    }
    Ok(state
        .0
        .lock()
        .map_err(|_| "Falha ao acessar a configuração atual.".to_string())?
        .clone())
}

fn with_local_source_context<T>(
    app: &AppHandle,
    read: impl FnOnce(
        &source_availability::PreliminaryObservation,
        &dyn Fn() -> Result<source_availability::PreliminaryObservation, String>,
        &LocalSourceReadContext<'_>,
    ) -> Result<T, String>,
) -> Result<(T, source_availability::PreliminaryObservation), String> {
    with_local_source_context_mode(app, false, read)
}

fn with_local_cover_context<T>(
    app: &AppHandle,
    read: impl FnOnce(
        &source_availability::PreliminaryObservation,
        &dyn Fn() -> Result<source_availability::PreliminaryObservation, String>,
        &LocalSourceReadContext<'_>,
    ) -> Result<T, String>,
) -> Result<(T, source_availability::PreliminaryObservation), String> {
    with_local_source_context_mode(app, true, read)
}

fn with_local_source_context_mode<T>(
    app: &AppHandle,
    allow_check_covers: bool,
    read: impl FnOnce(
        &source_availability::PreliminaryObservation,
        &dyn Fn() -> Result<source_availability::PreliminaryObservation, String>,
        &LocalSourceReadContext<'_>,
    ) -> Result<T, String>,
) -> Result<(T, source_availability::PreliminaryObservation), String> {
    music_sources::require_local()?;
    const BUSY: &str = "SOURCE_AVAILABILITY_BUSY";
    const BLOCKED: &str = "SOURCE_AVAILABILITY_BLOCKED";
    const CHANGED: &str = "SOURCE_AVAILABILITY_CHANGED";
    const UNCONFIRMED: &str = "SOURCE_AVAILABILITY_UNCONFIRMED";
    let owner = app.state::<profile_lease::State>().lease().map_err(|_| BLOCKED)?;
    owner.validate().map_err(|_| BLOCKED)?;
    let transactions = app.state::<ConfigTransactionState>();
    // Cover readers hold the actual Check owner's read fence through final validation.
    // Other readers retain startup + exclusive transaction admission unchanged.
    let check_lease = if allow_check_covers { Some(transactions.manual_check_playback.control()?) } else { None };
    let in_check = check_lease.as_ref().is_some_and(|lease| lease.is_check());
    if in_check && !check_lease.as_ref().is_some_and(|lease| lease.cover_ready()) { return Err(BUSY.into()); }
    let startup_owned = if in_check { None } else { Some(transactions.startup_config_read_gate.try_lock().map_err(|error| match error {
            std::sync::TryLockError::WouldBlock => BUSY,
            std::sync::TryLockError::Poisoned(_) => BLOCKED,
        }
    )?,
        ) };
    let transaction = if in_check { None } else { Some(transactions.operations.try_begin_background().map_err(|error| match error {
            config_save_operation::BackgroundAdmission::Busy => BUSY,
            config_save_operation::BackgroundAdmission::Blocked => BLOCKED,
        }
    )?,
        ) };
    let shutdown = || {
        transactions.shutdown_requested()
            || transactions.shutdown_started() || transactions.operations.shutdown_requested()};
    if shutdown() { return Err(BLOCKED.into()); }
    let config_dir = MpdSupervisor::sonante_config_dir();
    let library_dir = MpdSupervisor::library_dir();
    let profile = recovery_fs::Dir::open(&config_dir).map_err(|_| BLOCKED)?;
    let library = recovery_fs::Dir::open(&library_dir).map_err(|_| UNCONFIRMED)?;
    let validate_context = || -> Result<(), String> {
        if shutdown() || (in_check && !check_lease.as_ref().is_some_and(|lease| lease.cover_ready())) { return Err(BLOCKED.into()); }
        owner.validate().map_err(|_| CHANGED)?;
        profile.validate().map_err(|_| CHANGED)?;
        library.validate().map_err(|_| CHANGED)?;
        if profile.id() != owner.root().id()
            || MpdSupervisor::sonante_config_dir() != config_dir
            || MpdSupervisor::library_dir() != library_dir
            || library_dir != config_dir.join("library") {
            return Err(CHANGED.into());
        }
        Ok(())
    };
    validate_context()?;
    let state = app.state::<ConfigState>();
    let read_config = || -> Result<AppConfig,String> {
        if let Some(startup) = &startup_owned {
            return read_local_source_config_with_startup_guard(&state, &transactions, &config_dir, startup,
            ).map_err(|_|BLOCKED.into());
        }
        if !in_check || !check_lease.as_ref().is_some_and(|lease| lease.cover_ready())
            || transactions.operations.snapshot()?.is_some_and(|op| op.phase == config_save_operation::Phase::Uncertain) {
            return Err(BLOCKED.into());
        }
        Ok(state.0.lock().map_err(|_|BLOCKED)?.clone())
    };
    let config = read_config()?;
    // Pin bounded persisted bytes and identity as well as the live config.
    // No raw config, paths, errors, or credentials enter the response.
    let config_id = profile.file_identity("config.json").map_err(|_| CHANGED)?;
    let config_bytes = profile.read("config.json", 16 * 1024 * 1024, &shutdown)
        .map_err(|_| UNCONFIRMED)?.ok_or(UNCONFIRMED)?;
    let mut persisted: AppConfig = serde_json::from_slice(&config_bytes).map_err(|_| UNCONFIRMED)?;
    persisted.apply_legacy_migrations();
    if persisted != config || profile.file_identity("config.json").map_err(|_| CHANGED)? != config_id {
        return Err(CHANGED.into());
    }
    validate_context()?;
    // The callback borrows only finite observations and a readonly recheck.
    // It cannot retain our guards or turn a path into a product capability.
    let validate_config = || -> Result<(), String> {
        let current = read_config()?;
        if current != config
            || profile.file_identity("config.json").map_err(|_| CHANGED)? != config_id
            || profile.read("config.json", 16 * 1024 * 1024, &shutdown).map_err(|_| CHANGED)?.as_deref()
                != Some(config_bytes.as_slice()) {
            return Err(CHANGED.into());
        }
        validate_context()
    };
    let value=source_availability::with_cached_read_inventory(&transactions.source_mirror_cache,&library_dir,&config.local_folders,|before,read_origins,inventory| {
        let recheck=||->Result<source_availability::PreliminaryObservation,String> {
            validate_config()?;
            let current=read_origins()?;
            validate_config()?;
            Ok(current)
        };
        let cover_owner = if let Some(transaction) = &transaction { local_media::CoverReadOwner::Transaction(transaction) }
            else { local_media::CoverReadOwner::Check(check_lease.as_ref().ok_or(BLOCKED)?) };
        let context=LocalSourceReadContext {owner:&owner,cover_owner,
            coordinator:transactions.operations.as_ref(),library:&library_dir,configured:&config.local_folders,
            validate_config:&validate_config,inventory,
            };
        let value=read(before,&recheck,&context)?;
        validate_config()?;
        Ok(value)
    },
    )?;
    // This runs AFTER the read scope's final full original topology check.
    // The ordinary startup/transaction guards or actual Check read fence remain
    // owned through this final config/Lease validation.
    validate_config()?;
    Ok(value)
}

// Informational only: the response may report conflicts, never product admission.
// Abandoning IPC does not cancel the worker or release its retained guards.
#[tauri::command]
async fn get_local_source_availability(
    app: AppHandle,
) -> Result<source_availability::PreliminaryObservation, String> {
    tauri::async_runtime::spawn_blocking(move || {
        with_local_source_context(&app, |_, _, _| Ok(())).map(|(_, observation)| observation)
    }).await.map_err(|_| "SOURCE_AVAILABILITY_UNCONFIRMED".to_string())?
}

// These commands are available before config/bootstrap. Analysis is read-only,
// and the State rejects calls after a normal admitted startup.
#[tauri::command]
async fn analyze_library_recovery(app: AppHandle, request_id: String,
) -> Result<library_recovery::Observation, String> {
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<library_recovery::State>().analyze(
            &MpdSupervisor::sonante_config_dir(), &request_id,
            app.state::<profile_lease::State>().lease().ok(),
            || app.state::<ConfigTransactionState>().shutdown_requested(),
        )
    }).await.map_err(|_| library_recovery::UNAVAILABLE.to_string())?
}

#[tauri::command]
fn cancel_library_recovery_analysis(state: State<library_recovery::State>, request_id: String) {
    state.cancel(&request_id);
}

#[tauri::command]
async fn export_library_recovery_report(app: AppHandle, analysis_id: u64) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<library_recovery::State>();
        let shutdown = || app.state::<ConfigTransactionState>().shutdown_requested();
        state.report(analysis_id, shutdown)?;
        // No state/transaction/audio mutex is held while the native dialog runs.
        let Some(path) = rfd::FileDialog::new().set_file_name("sonante-library-diagnostic.json")
            .add_filter("JSON", &["json"]).save_file() else { return Ok(false); };
        let report = state.report(analysis_id, shutdown)?;
        library_recovery::save_report(&path, report.as_bytes())?;
        Ok(true)
    }).await.map_err(|_| library_recovery::UNAVAILABLE.to_string())?
}

#[tauri::command]
fn get_library_recovery_attempt_diagnostic(app:AppHandle,analysis_key:String,
)->library_recovery::AttemptDiagnosticDto {
    // ConfigTransactionState::shutdown_requested is an atomic lifecycle read.
    // No Coordinator guard is held across State request->last acquisition.
    let Some(transactions)=app.try_state::<ConfigTransactionState>() else {
        return library_recovery::attempt_diagnostic_response(None,analysis_key,false);
    };
    let shutdown=transactions.shutdown_requested();drop(transactions);
    let state=app.try_state::<library_recovery::State>();
    library_recovery::attempt_diagnostic_response(state.as_deref(),analysis_key,shutdown)
}

#[tauri::command]
async fn execute_library_recovery(app:AppHandle,analysis_id:u64,plan_id:String,progress:Option<tauri::ipc::JavaScriptChannelId>,webview:tauri::Webview,
)->Result<recovery_set::ResultDto,String>{
    let owner=app.state::<profile_lease::State>().lease()?;owner.validate()?;
    let admission=app.state::<library_recovery::State>().admission(analysis_id,&plan_id)?;
    let(_,operation)=app.state::<ConfigTransactionState>().operations.reserve_recovery(admission)?;
    let progress=progress.map(|id|id.channel_on::<_,library_recovery::Progress>(webview));
    tauri::async_runtime::spawn_blocking(move||{
        let result=app.state::<library_recovery::State>().execute_with_progress(&owner,analysis_id,&plan_id,||operation.shutdown_requested(),&|stage|{if let Some(channel)=&progress{let _=channel.send(stage);}},
            );
        drop(owner);
        operation.finish(result.as_ref().map(|_|()).map_err(|e|e.clone()),result.is_err(),
        );result
    }).await.map_err(|_|library_recovery::UNAVAILABLE.to_string())?
}
#[tauri::command]
fn reopen_library_after_recovery(app:AppHandle,plan_id:String)->Result<(),String>{
    app.state::<profile_lease::State>().lease()?.validate()?;
    if app.state::<ConfigTransactionState>().shutdown_requested(){return Err(library_recovery::UNAVAILABLE.into());
    }
    app.state::<library_recovery::State>().allow_reopen(&plan_id,&MpdSupervisor::sonante_config_dir())?;
    app.state::<profile_lease::State>().request_reopen();start_coordinated_shutdown(&app,0);Ok(())
}

fn read_config_after_startup_reconciliation(
    state: &ConfigState,
    transactions: &ConfigTransactionState,
    config_dir: &Path,
) -> Result<AppConfig, String> {
    if let Some(config) = first_run_managed::PendingPreparation::config(config_dir)? { return Ok(config); }
    let startup_owned = transactions
        .startup_config_read_gate
        .lock()
        .map_err(|_| "Controle de leitura da configuração indisponível.".to_string())?;
    read_config_with_startup_guard(state, transactions, config_dir, &startup_owned)
}

// The caller retains the actual startup gate; do not relock it here.
// Old readers keep their original locking wrapper and validation semantics.
fn read_config_with_startup_guard(
    state: &ConfigState,
    transactions: &ConfigTransactionState,
    config_dir: &Path,
    startup_owned: &std::sync::MutexGuard<'_, bool>,
) -> Result<AppConfig, String> {
    if transactions
        .operations
        .snapshot()?
        .is_some_and(|op| op.phase == config_save_operation::Phase::Uncertain)
    {
        return Err(
            "CONFIG_PERSISTENCE_UNCERTAIN: conclusão do Save não confirmada.".to_string());
    }
    if !transactions.operations.active() {
        if **startup_owned {
            managed_save_intent::check_active_startup_reconciliation(config_dir)?;
        } else {
            managed_save_intent::check_startup(config_dir)?;
        }
        AppConfig::load_from_path(&config_dir.join("config.json"))?;
    }
    Ok(state
        .0
        .lock()
        .map_err(|_| "Falha ao acessar a configuração atual.".to_string())?
        .clone())
}

#[tauri::command]
fn get_config_save_operation(
    state: State<ConfigTransactionState>,
) -> Result<Option<config_save_operation::Snapshot>, String> {
    state.operations.snapshot()
}

#[tauri::command]
async fn get_local_import_preview(
    operation_id: String,
    state: State<'_, ConfigTransactionState>,
) -> Result<local_import_preview::Discovery, local_import_preview::PreviewError> {
    // No source IDs or socket supplied by the caller. Admission also prevents
    // overlapping reads, including queued spawn_blocking tasks.
    let lease = state.operations.reserve_preview(&operation_id)?;
    tauri::async_runtime::spawn_blocking(move || local_import_preview::read(&operation_id, &lease)
    ).await.map_err(|_| local_import_preview::PreviewError::ReadFailed)?
}

#[tauri::command]
async fn get_local_import_artwork(
    operation_id: String,
    reference: String,
    state: State<'_, ConfigTransactionState>,
) -> Result<Option<String>, local_import_preview::PreviewError> {
    // One cover reader and one page reader, independently throttled: slow
    // filesystem artwork never owns the MPD page slot. Both leases revoke together.
    // No arbitrary socket, physical filename, or general catalog admission.
    let lease = state.operations.reserve_preview_artwork(&operation_id)?;
    tauri::async_runtime::spawn_blocking(move || {
        local_import_preview::read_artwork(&operation_id, &reference, &lease)
    }).await.map_err(|_| local_import_preview::PreviewError::ReadFailed)?
}

#[tauri::command]
fn get_audio_devices() -> Vec<AudioDevice> {
    if null_output_test_mode() {
        Vec::new()
    } else {
        list_audio_devices()
    }
}

#[tauri::command]
fn is_null_output_test_mode() -> bool {
    null_output_test_mode()
}

fn check_direct_device_availability_with(
    device_id: &str,
    transactions: &ConfigTransactionState,
    config_state: &Mutex<AppConfig>,
    enumerate: impl FnOnce() -> Vec<String>,
    probe: impl FnMut(&str) -> Result<(), alsa_preflight::PreflightError>,
) -> Result<Vec<alsa_preflight::DeviceAvailability>, String> {
    // Serialize with Save/shutdown without holding a Mutex across ALSA I/O.
    let _guard = transactions
        .begin()
        .map_err(|_| "ALSA_AVAILABILITY_UNCONFIRMED")?;
    let config = config_state
        .lock()
        .map_err(|_| "ALSA_AVAILABILITY_UNCONFIRMED")?
        .clone();
    let current_direct =
        (!config.first_run && config.audio_output_type == "alsa" && !is_shared_output(&config))
            .then_some(config.alsa_device.as_str());
    // Enumerate server-side: IPC callers cannot request arbitrary PCM names.
    let devices = enumerate();
    if transactions.shutdown_requested() {
        return Err("ALSA_AVAILABILITY_UNCONFIRMED".into());
    }
    let result = alsa_preflight::availability_for_with(device_id, &devices, current_direct, probe)
        .map_err(str::to_string)?;
    if transactions.shutdown_requested() {
        return Err("ALSA_AVAILABILITY_UNCONFIRMED".into());
    }
    Ok(result)
}

#[tauri::command]
async fn check_direct_device_availability(
    device_id: String,
    app: AppHandle,
) -> Result<Vec<alsa_preflight::DeviceAvailability>, String> {
    if null_output_test_mode() {
        return Err("NULL_OUTPUT_TEST_HARDWARE_DISABLED".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        check_direct_device_availability_with(
            &device_id,
            &app.state::<ConfigTransactionState>(),
            &app.state::<ConfigState>().0,
            || list_audio_devices().into_iter().map(|d| d.id).collect(),
            alsa_preflight::probe,
        )
    })
    .await
    .map_err(|_| "ALSA_AVAILABILITY_UNCONFIRMED".to_string())?
}

#[tauri::command]
async fn plex_create_pin() -> Result<plex::PlexPin, String> {
    plex::request_plex_pin().await
}

#[tauri::command]
async fn plex_check_pin(pin_id: u64) -> Result<Option<String>, String> {
    plex::check_plex_pin(pin_id).await
}

#[tauri::command]
async fn plex_get_servers(auth_token: String) -> Result<Vec<plex::PlexServerResource>, String> {
    plex::get_plex_servers(&auth_token).await
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    if !plex::is_valid_auth_url(&url) {
        return Err("PLEX_AUTH_URL_INVALID".into());
    }
    std::process::Command::new("xdg-open")
        .arg(&url)
        .spawn()
        .map_err(|e| format!("Falha ao abrir navegador: {}", e))?;
    Ok(())
}

// Resume on every confirmed exit, including early returns after rollback. This
// guard drops before the Save transaction/queue reservation, after inner locks.
// Unconfirmed/uncertain exits deliberately leave the capture suspended.
struct AnalyzerSwitchResume<F: FnMut(&analyzer::AnalyzerOwner) -> Result<(), String>> {
    capture: Option<analyzer::AnalyzerOwner>,
    confirmed: bool,
    resume: F,
}

impl<F: FnMut(&analyzer::AnalyzerOwner) -> Result<(), String>> AnalyzerSwitchResume<F> {
    fn new(resume: F) -> Self {
        Self {
            capture: None,
            confirmed: false,
            resume,
        }
    }

    fn after_rollback(&mut self, result: Result<(), String>) -> Result<(), String> {
        self.confirmed = result.is_ok();
        result
    }
}

impl<F: FnMut(&analyzer::AnalyzerOwner) -> Result<(), String>> Drop for AnalyzerSwitchResume<F> {
    fn drop(&mut self) {
        if self.confirmed {
            if let Some(capture) = &self.capture {
                if let Err(error) = (self.resume)(capture) {
                    eprintln!(
                        "[Analyzer] Output/configuration confirmed, but capture could not resume: {}",
                        crate::diagnostics::error_summary(&error)
                    );
                }
            }
        }
    }
}

#[tauri::command]
async fn save_config(
    new_config: AppConfig,
    queue_clear_authorization: Option<QueueClearAuthorization>,
    selected_folder_tokens: Option<Vec<String>>,
    app: AppHandle,
    config_state: State<'_, ConfigState>,
    transaction_state: State<'_, ConfigTransactionState>,
    plex_state: State<'_, PlexState>,
    sup_state: State<'_, SupervisorState>,
    audio_state: State<'_, AudioState>,
    analyzer_state: State<'_, AnalyzerState>,
) -> Result<config_save_operation::SaveResponse, String> {
    let started = Instant::now();
    // Direct and Shared are chosen by saving the output: a failure here is a failed mode change.
    let requested_output = config_state.0.lock().ok()
        .and_then(|current| requested_output_change(&current, &new_config));
    let mut attempt = requested_output.map(|_| shared_dsp::diagnostics::Attempt::begin_output());
    let result = save_config_inner(new_config, queue_clear_authorization, selected_folder_tokens, app.clone(), config_state,
        transaction_state, plex_state, sup_state, audio_state, analyzer_state,
    ).await;
    if let (Some(attempt), Some(requested)) = (attempt.as_mut(), requested_output) {
        if let Err(error) = &result {
            let dsp = app.state::<shared_dsp::State>().snapshot();
            attempt.failed(requested, error, Some(&dsp));
        }
        attempt.finish(if result.is_ok() { "ok" } else { "error" }, "output_save");
    }
    local_diagnostics::observe(local_diagnostics::Stage::PreferencesSave, started.elapsed(), &result,
    );
    result
}

/// The output mode a Save asks for, when it asks for another output than the current one.
fn requested_output_change(current: &AppConfig, next: &AppConfig) -> Option<&'static str> {
    let changed = !current.first_run
        && (current.audio_output_type != next.audio_output_type || current.alsa_device != next.alsa_device);
    changed.then(|| if is_shared_output(next) { "shared" } else { "direct" })
}

async fn save_config_inner(
    mut new_config: AppConfig,
    queue_clear_authorization: Option<QueueClearAuthorization>,
    selected_folder_tokens: Option<Vec<String>>,
    app: AppHandle,
    config_state: State<'_, ConfigState>,
    transaction_state: State<'_, ConfigTransactionState>,
    plex_state: State<'_, PlexState>,
    sup_state: State<'_, SupervisorState>,
    audio_state: State<'_, AudioState>,
    analyzer_state: State<'_, AnalyzerState>,
) -> Result<config_save_operation::SaveResponse, String> {
    use shared_dsp::diagnostics::at_stage;
    at_stage("output_save.admission");
    new_config.equipment_name = remote::normalize_equipment_name(new_config.equipment_name.as_deref())?;
    // Refuse unowned/changed profiles before intent invalidation or any Save effects.
    // Keep the actual lease alive across awaits and the synchronous Save branches.
    let profile_owner = app.state::<profile_lease::State>().lease()?;
    profile_owner.validate()?;
    audio_state.0
        .lock().map_err(|_|"Playback unavailable")?.note_eq_intervention();
    transaction_state.operations.reject_active()?;
    audio_state.0
        .lock().map_err(|_| "Playback unavailable".to_string())?.invalidate_playback_intents();
    managed_save_intent::check_startup(&MpdSupervisor::sonante_config_dir())?;
    AppConfig::load()?;
    let observed_cfg = config_state
        .0
        .lock()
        .map_err(|e| format!("Falha ao acessar a configuração atual: {}", e))?
        .clone();

    if selected_folder_tokens.is_some()
        && (!is_finishing_first_run(&observed_cfg, &new_config)
            || app.try_state::<SqliteLibraryState>().is_none()
            || !new_config.sources.unwrap_or_default().local
            || !new_config.local_folders.is_empty())
    {
        return Err("SQLITE_WIZARD_SELECTION_NOT_APPLICABLE".into());
    }

    // Older Desktop serializers may omit fields unknown to them. Preserve the
    // private audio-mode preferences on ordinary Saves; an explicit output or
    // device change supersedes the coordinated selection.
    let output_choice_changed = new_config.audio_output_type != observed_cfg.audio_output_type
        || new_config.alsa_device != observed_cfg.alsa_device;
    new_config.coordinated_audio_mode = if output_choice_changed {
        None
    } else {
        observed_cfg.coordinated_audio_mode
    };
    if new_config.dsd_to_pcm_authorized.is_none() {
        new_config.dsd_to_pcm_authorized = observed_cfg.dsd_to_pcm_authorized;
    }

    // The mode has its own command; an ordinary Save (possibly from a stale
    // Settings draft) never changes it. Only the first-run wizard carries its choice.
    new_config.keep_interface_mode_from(&observed_cfg);
    new_config.keep_library_sort_from(&observed_cfg);
    new_config.validate_direct_choice()?;
    new_config.direct_muted=observed_cfg.direct_muted;
    validate_config_save_scope(&observed_cfg, &new_config)?;

    if observed_cfg.first_run || local_folders_changed(&observed_cfg, &new_config) {
        // Admission precedes operation reservation, staging, MPD commands and commit.
        // Canonicalization/read_dir stay off the async command thread.
        let admission_current = observed_cfg.clone();
        let admission_next = new_config.clone();
        tauri::async_runtime::spawn_blocking(move || {
            if admission_current.first_run {
                local_diagnostics::wizard_step(local_diagnostics::Stage::WizardSourceAdmission, ||
                    validate_local_folder_admission(&admission_current, &admission_next),
                )
            } else { validate_local_folder_admission(&admission_current, &admission_next) }
        })
        .await
        .map_err(|_| "Local folder admission unavailable".to_string())??;
    }

    if is_finishing_first_run(&observed_cfg, &new_config) {
        if queue_clear_authorization.is_some() {
            return Err("LOCAL_SOURCE_REMOVAL_QUEUE_CONFIRMATION_STALE".into());
        }
        if app.try_state::<SqliteLibraryState>().is_some() {
            local_diagnostics::record(
                local_diagnostics::Stage::WizardPreparationSqliteMode,
                Duration::ZERO,
                None,
            );
            let worker_app = app.clone();
            let (_, operation) = transaction_state.operations.reserve()?;
            let prepared = tauri::async_runtime::spawn_blocking(move || {
                let uncertain = Cell::new(false);
                let result = local_diagnostics::wizard_step(
                    local_diagnostics::Stage::WizardPreparation,
                    || {
                        let (result, pending) = prepare_initial_sqlite_preferences(
                            &worker_app,
                            &observed_cfg,
                            &new_config,
                            selected_folder_tokens.as_deref(),
                            &operation,
                        );
                        uncertain.set(pending);
                        result
                    },
                );
                ((result, uncertain.get()), operation)
            }).await.map_err(|_| "FIRST_RUN_PREPARATION_INCOMPLETE".to_string())?;
            let ((result, uncertain), operation) = prepared;
            operation.finish(result.as_ref().map(|_| ()).map_err(Clone::clone), uncertain);
            let confirmed_local_folders = result?;
            if confirmed_local_folders.is_some() {
                sqlite_initial_index::spawn(app.clone());
            }
            // The assistant opened the engine after Ready had already passed over these
            // services. Off the command: they may wait on a lock or on the network.
            let services_app = app.clone();
            tauri::async_runtime::spawn_blocking(move || start_services_after_setup(&services_app));
            return Ok(config_save_operation::SaveResponse::Completed {
                warning: None,
                confirmed_local_folders,
            });
        }
        local_diagnostics::record(
            local_diagnostics::Stage::WizardPreparationManagedMode,
            Duration::ZERO,
            None,
        );
        let worker_app = app.clone();
        let (_, operation) = transaction_state.operations.reserve()?;
        let prepared = tauri::async_runtime::spawn_blocking(move || {
            let result = local_diagnostics::wizard_step(local_diagnostics::Stage::WizardPreparation, ||
                {
                    prepare_initial_preferences(&worker_app, &observed_cfg, &new_config, &operation)});
            (result, operation)
        }).await.map_err(|_| "FIRST_RUN_PREPARATION_INCOMPLETE".to_string())?;
        let (result, operation) = prepared;
        let watch = match result {
            Ok(watch) => watch,
            Err(error) => {
                let pending = managed_save_intent::check_startup(&MpdSupervisor::sonante_config_dir()).is_err();
                operation.finish(Err(error.clone()), pending);
                return Err(if pending { format!("FIRST_RUN_PREPARATION_INCOMPLETE: {error}") } else { error });
            }
        };
        spawn_initial_catalog(app.clone(), operation, false, Some(watch), false);
        return Ok(config_save_operation::SaveResponse::completed(audio::DeviceSwitchRestoreOutcome::Complete,
        ));
    }

    if !observed_cfg.first_run
        && is_local_folders_only_change(&observed_cfg, &new_config)
    {
        let worker_app = app.clone();
        // The owning reservation fences other mutations and shutdown BEFORE
        // spawn/acceptance. Its Drop also closes a panicked/abandoned task as uncertain.
        let (accepted, operation) = transaction_state.operations.reserve()?;
        let task = tauri::async_runtime::spawn_blocking(move || {
            let (result, persistence_uncertain) = run_experimental_local_folders_save(
                &worker_app, &observed_cfg, &new_config, &operation,
                queue_clear_authorization.as_ref(),
            );
            let uncertain = persistence_uncertain || (result.is_err()
                && managed_save_intent::check_startup(&MpdSupervisor::sonante_config_dir()).is_err());
            operation.finish(result, uncertain);
        });
        tauri::async_runtime::spawn(async move {
            if task.await.is_err() {
                eprintln!("[MirrorSave] worker=interrupted outcome=uncertain");
            }
        });
        return Ok(config_save_operation::SaveResponse::Accepted { operation: accepted ,
        });
    }

    if queue_clear_authorization.is_some() {
        return Err("LOCAL_SOURCE_REMOVAL_QUEUE_CONFIRMATION_STALE".into());
    }

    let mut _transaction_guard = transaction_state.begin()?;
    {
        let mut audio=audio_state.0
            .lock().map_err(|_| "Playback unavailable".to_string())?;
        if observed_cfg.sources.unwrap_or_default() != new_config.sources.unwrap_or_default() {
            audio.ensure_queue_persisted()?;
            music_sources::validate_disable(&observed_cfg, &new_config, &audio.get_queue())?;
        }
        audio.invalidate_playback_intents();
    }
    // Admission covers URI resolution as well as effects and rollback.
    let observed_finishing_first_run = is_finishing_first_run(&observed_cfg, &new_config);
    let output_change_expected = !observed_finishing_first_run
        && (observed_cfg.audio_output_type != new_config.audio_output_type
            || observed_cfg.alsa_device != new_config.alsa_device
            || observed_cfg.dop_enabled != new_config.dop_enabled
            || observed_cfg.audio_buffer_size_kb != new_config.audio_buffer_size_kb
            || observed_cfg.replay_gain != new_config.replay_gain);
    // Only explicit device/mode Save may resume; buffer/ReplayGain/DoP-only,
    // folders and startup retain their existing contract.
    let route_save_resume = route_save_resume_requested(&observed_cfg,&new_config);
    let route_save_watch = audio_state.0
        .lock().map_err(|_|"Playback unavailable")?.watch_eq_transition();
    let switch_queue = if output_change_expected {
        let plex_client = plex_state
            .0
            .lock()
            .map_err(|_| "O estado da conexão Plex está indisponível.".to_string())?
            .clone();
        let sqlite_library = app.state::<SqliteLibraryState>().clone();
        // An owned engine that is confirmed absent must not make the queue unrecoverable:
        // the logical queue is then rebuilt in the newly confirmed destination.
        declare_engine_absence_if_confirmed(&app);
        at_stage("output_save.queue_resolve");
        Some(resolve_device_switch_queue(&audio_state.0, &plex_client, Some(&sqlite_library), &observed_cfg.local_folders,
            ).await?,
        )
    } else {
        None
    };
    let mut switch_playback = switch_queue.map(|queue| {
        audio::AudioTransitionPlayback::new(
            queue,
            audio::TransitionPlaybackContract::ConfigurationSave,
            Some(route_save_watch.clone()),
        )
    });

    let current_cfg = config_state
        .0
        .lock()
        .map_err(|e| format!("Falha ao acessar a configuração atual: {}", e))?
        .clone();
    // The transaction is admitted and current config validated before opening.
    // Refusal exits before preparation, analyzer/MPD changes or persistence.
    at_stage("output_save.device_check");
    validate_config_change_preflight(
        &observed_cfg,
        &current_cfg,
        &new_config,
        alsa_preflight::probe,
    )?;

    // Capture the selected physical identity before pausing playback. This is
    // read-only procfs/sysfs validation; it does not compete with MPD for ALSA.
    let direct_device_identity = if route_save_resume
        && new_config.audio_output_type == "alsa"
        && !is_shared_output(&new_config)
    {
        Some(alsa_observation::capture_device_identity(&new_config.alsa_device)
            .map_err(|reason| alsa_transition_error("identity_preflight", reason))?,
        )
    } else { None };
    let release_shared_before_direct = direct_device_identity.is_some()
        && is_shared_to_direct_transition(&current_cfg, &new_config)
        && !current_cfg.first_run;

    if output_change_expected {
        _transaction_guard.begin_audio_transition(
            configured_audio_route(&new_config, crate::audio_route::AudioProcessing::Off)?,
            config_save_operation::AudioTransitionKind::Configuration,
        )?;
    }

    let finishing_first_run = is_finishing_first_run(&current_cfg, &new_config);
    let audio_hw_changed = current_cfg.audio_output_type != new_config.audio_output_type
        || current_cfg.alsa_device != new_config.alsa_device
        || current_cfg.dop_enabled != new_config.dop_enabled
        || current_cfg.audio_buffer_size_kb != new_config.audio_buffer_size_kb
        || current_cfg.replay_gain != new_config.replay_gain;

    let folders_changed = local_folders_changed(&current_cfg, &new_config);
    let database_existed = if folders_changed || finishing_first_run || audio_hw_changed {
        database_exists()?
    } else {
        true
    };
    let mut library_changed_during_start = false;
    let mut restore_outcome = audio::DeviceSwitchRestoreOutcome::Complete;
    let mut playback_snapshot = None;
    let mut provisional_direct_choice: Option<ProvisionalDirectChoice> = None;
    let source_muted = if route_save_resume {
        if is_shared_output(&current_cfg) {
            let backend=sup_state.0
                .lock().map_err(|_|"OUTPUT_SAVE_VOLUME_UNAVAILABLE")?.shared_volume_backend();
            // With the owned engine confirmed absent only the system sink can be observed;
            // if that cannot be read the Save is refused, never assumed audible.
            let engine_absent = audio_state.0
                .lock().map_err(|_|"OUTPUT_SAVE_VOLUME_UNAVAILABLE")?.engine_unavailable();
            if backend==Some(shared_volume::SharedVolumeBackend::PipeWire) || engine_absent {
                let value=shared_volume::read_pipewire_volume()?; value.muted||value.value==0
            } else {
                audio_state.0
                    .lock().map_err(|_|"OUTPUT_SAVE_VOLUME_UNAVAILABLE")?.observed_software_volume()?==0
            }
        } else { current_cfg.direct_muted }
    } else { false };
    // Carry intentional silence into a new Direct process before it can start.
    if route_save_resume && new_config.direct_context().is_some() && source_muted {
        new_config.direct_muted=true;
    }
    let mut resume_analyzer = AnalyzerSwitchResume::new(|capture| {
        let Some(_restart_permit) = transaction_state.try_begin_restart() else {
            return Ok(());
        };
        let mut analyzer = analyzer_state
            .0
            .lock()
            .map_err(|e| format!("Falha ao acessar o analyzer após troca de saída: {e}"))?;
        analyzer
            .resume_after_output_switch(capture, &app, || transaction_state.shutdown_requested())
    });

    if finishing_first_run {
        let start_result = sup_state
            .0
            .lock()
            .map_err(|e| format!("Falha ao acessar MPD na configuração inicial: {}", e))?
            .start(&new_config);
        library_changed_during_start = match start_result {
            Ok(sync) => sync.changed,
            Err(error) => {
                let rollback =
                    rollback_first_run_completion(folders_changed, &current_cfg, &sup_state);
                return Err(error_with_rollback(
                    format!(
                        "Falha ao iniciar MPD ao concluir a configuração inicial: {}",
                        error
                    ),
                    rollback,
                ));
            }
        };
    } else if should_prepare_device_switch(audio_hw_changed, finishing_first_run) {
        // 1. Captura o estado e segundo atual da música sem destruir a fila
        at_stage("output_save.capture_playback");
        let preparation = {
            let mut audio=audio_state.0
                .lock().map_err(|e|format!("Falha ao preparar troca de saída: {e}"))?;
            let playback=switch_playback.as_mut().ok_or("Fila da troca de saída indisponível.")?;
            // All output Saves retain an existing logical cursor without starting MPD.
            playback.capture(&mut audio)
        };
        playback_snapshot = match preparation {
            Ok(snapshot) => snapshot,
            Err(error) => {
                if error.snapshot.is_some() {
                    let rollback = restore_prepared_playback(
                        error.snapshot,
                        switch_playback.as_ref().map(|playback| playback.queue()),
                        &audio_state,
                    );
                    return Err(error_with_rollback(
                        format!("Falha ao preparar troca de saída: {}", error.cause),
                        rollback,
                    ));
                }
                return Err(format!(
                    "Falha ao preparar troca de saída: {}",
                    error.cause
                ));
            }
        };
        let (capture, suspend_result) = {
            let mut analyzer = analyzer_state
                .0
                .lock()
                .map_err(|e| format!("Falha ao acessar o analyzer antes da troca: {}", e))?;
            analyzer.suspend_for_output_switch(&app)
        };
        resume_analyzer.capture = capture;
        if let Err(error) = suspend_result {
            eprintln!(
                "[Analyzer] Failed to suspend analyzer before output switch: {}",
                crate::diagnostics::error_summary(&error)
            );
        }
        // Shared DSP is stopped before Direct/new Shared can open. Returning
        // to Shared never silently reactivates a saved preset.
        // From this point DSP/output resources may change. If any subsequent
        // rollback cannot prove restoration, the shared route snapshot remains
        // explicitly uncertain instead of inferring success from saved config.
        _transaction_guard.mark_audio_transition_uncertain();
        at_stage("output_save.stop_equalizer");
        if let Err(error) = equalizer_commands::stop_for_output_switch(&app) {
            return Err(error_with_rollback(error, resume_analyzer.after_rollback(restore_prepared_playback(playback_snapshot, switch_playback.as_ref().map(|playback| playback.queue()), &audio_state,
                )),
            ));
        }
        // 2. For Shared -> Direct, reap only our owned MPD, observe natural
        // PipeWire/ALSA release for a bounded interval, then start Direct.
        // No second PCM open is used; MPD remains the sole acquisition owner.
        let start_direct = || -> Result<_, String> {
            sup_state.0
                .lock()
                .map_err(|e| format!("Falha ao acessar o supervisor do MPD: {e}"))?
                .start(&new_config)
        };
        at_stage("output_save.start_output");
        let switch_result = if release_shared_before_direct {
            let identity = direct_device_identity.as_ref().ok_or("ALSA_DIRECT_ENDPOINT_IDENTITY_MISSING")?;
            start_direct_after_shared_release(
                || {
                    sup_state.0
                        .lock()
                    .map_err(|e| {
                            format!("Falha ao acessar o supervisor para liberar a rota: {e}")})?
                    .stop()},
                || {
                    alsa_observation::wait_for_pcm_release(identity, Duration::from_secs(10))
                    .map_err(|reason| alsa_transition_error("shared_release", reason))},
                start_direct,
            )
        } else {
            start_direct()
        };
        library_changed_during_start =
            confirm_device_switch_start(switch_result.map(|sync| sync.changed), || {
                resume_analyzer.after_rollback(rollback_audio_switch(
                    &current_cfg,
                    playback_snapshot,
                    switch_playback.as_ref().map(|playback| playback.queue()),
                    &sup_state,
                    &audio_state,
                Some(&_transaction_guard),
                ))
            })?;

        // 3. Restaura fila/faixa/posição quando possível; Playing/Paused terminam pausados e Stopped permanece parado
        at_stage("output_save.restore_playback");
        let restore_result = match audio_state.0.lock() {
            Ok(mut audio) => {
                let playback=switch_playback.as_mut().ok_or("Fila da troca de saída indisponível.")?;
                // No Play/Seek before commit, including buffer/ReplayGain/DoP-only Saves.
                playback.restore_destination_paused(&mut audio)
            }Err(e) => Err(format!("não foi possível acessar a fila após trocar a saída: {e}")),
        };
        restore_outcome = finish_device_switch_restore(restore_result, || {
            let rollback = resume_analyzer.after_rollback(rollback_audio_switch(
                &current_cfg,
                playback_snapshot,
                switch_playback.as_ref().map(|playback| playback.queue()),
                &sup_state,
                &audio_state,
                Some(&_transaction_guard),
            ));
            rollback
        })?;
    }

    at_stage("output_save.confirm_direct");
    let verify_direct_before_commit = direct_device_identity.is_some()
        && route_save_resume
        && restore_outcome == audio::DeviceSwitchRestoreOutcome::Complete
        && playback_snapshot.is_some_and(|snapshot| snapshot.state == audio::PlaybackState::Playing);
    let direct_result = confirm_playing_direct_route_before_commit(
        verify_direct_before_commit,
        || {
            let gate = Arc::clone(app.state::<Arc<direct_playback::Gate>>().inner());
            provisional_direct_choice = Some(ProvisionalDirectChoice::stage(gate, &current_cfg, &new_config,
            ));
            let _restart = transaction_state.try_begin_restart().ok_or("ALSA_DIRECT_TRANSITION_CANCELLED")?;
            let mut audio = audio_state.0
                .lock().map_err(|_| "ALSA_DIRECT_PLAYBACK_UNAVAILABLE")?;
            let playback = switch_playback.as_mut().ok_or("OUTPUT_SAVE_QUEUE_UNAVAILABLE")?;
            match playback.resume_saved_route(&mut audio, &_transaction_guard, |_| Ok(()))? {
                "resumed" => Ok(()),
                _ => Err("ALSA_DIRECT_PLAYBACK_NOT_RESUMED".into()),
            }
        },
        || {
            verify_direct_pcm_owned(
            &sup_state.0,
            &new_config,
            direct_device_identity.as_ref().ok_or("ALSA_DIRECT_ENDPOINT_IDENTITY_MISSING")?,
        )},
    );
    let direct_acquisition_confirmed = match direct_result {
        Ok(confirmed) => confirmed,
        Err(error) => {
            let rollback = resume_analyzer.after_rollback(rollback_applied_config_change(
                finishing_first_run,
                audio_hw_changed,
                folders_changed,
                &current_cfg,
                playback_snapshot,
                switch_playback.as_ref().map(|playback| playback.queue()),
                &sup_state,
                &audio_state,
                &_transaction_guard,
            ));
            return Err(error_with_rollback(
                format!("Falha ao confirmar a aquisição Direct antes de salvar a configuração: {error}"),
                rollback,
            ));
        }
    };

    if folders_changed
        || library_changed_during_start
        || (finishing_first_run && !new_config.local_folders.is_empty())
    {
        let update_library = || -> Result<(), String> {
            let sync = MpdSupervisor::sync_library_symlinks(&new_config.local_folders)?;
            let socket_path = {
                let mut audio = audio_state
                    .0
                    .lock()
                    .map_err(|e| format!("Falha ao acessar a biblioteca local: {}", e))?;
                audio.set_music_dir(&sync.library_dir.to_string_lossy());
                audio.local_album_socket_path()
            };
            if let Some(refresh) = library_refresh_after_sync(
                sync.changed,
                library_changed_during_start,
                finishing_first_run,
                database_existed,
                !new_config.local_folders.is_empty(),
            ) {
                request_library_refresh(&socket_path, refresh)?;
            }
            Ok(())
        };
        if let Err(library_error) = update_library() {
            let rollback = resume_analyzer.after_rollback(rollback_applied_config_change(
                finishing_first_run,
                audio_hw_changed,
                folders_changed,
                &current_cfg,
                playback_snapshot,
                switch_playback.as_ref().map(|playback| playback.queue()),
                &sup_state,
                &audio_state,
                &_transaction_guard,
            ));
            return Err(error_with_rollback(
                format!("Falha ao atualizar a biblioteca local: {}", library_error),
                rollback,
            ));
        }
    }

    at_stage("output_save.persist");
    if route_save_resume && source_muted && is_shared_output(&new_config) {
        // Never mute the system sink as an incidental effect of route Save.
        // An owned software mixer can preserve silence; a PW sink must already
        // be observed muted, otherwise refuse and roll back without any Play.
        let preserved=(||->Result<(),String>{
            let backend=sup_state.0
                .lock().map_err(|_|"OUTPUT_SAVE_MUTE_UNCONFIRMED")?.shared_volume_backend();
            if backend==Some(shared_volume::SharedVolumeBackend::PipeWire) {
                let value=shared_volume::read_pipewire_volume()?;
                if !value.muted&&value.value!=0{return Err("OUTPUT_SAVE_CANNOT_PRESERVE_MUTE_WITHOUT_CHANGING_SYSTEM_VOLUME".into(),
                    );}
            } else {
                let audio=audio_state.0
                    .lock().map_err(|_|"OUTPUT_SAVE_MUTE_UNCONFIRMED")?;
                audio.set_volume(0)?;
                if audio.observed_software_volume()?!=0{return Err("OUTPUT_SAVE_MUTE_UNCONFIRMED".into());}
            }
            Ok(())
        })();
        if let Err(error)=preserved {
            return Err(error_with_rollback(error,resume_analyzer.after_rollback(rollback_applied_config_change(
                finishing_first_run,audio_hw_changed,folders_changed,&current_cfg,playback_snapshot,switch_playback.as_ref().map(|playback| playback.queue()),&sup_state,&audio_state,&_transaction_guard,
            )),
            ));
        }
    }

    let mut config_guard = match config_state.0.lock() {
        Ok(guard) => guard,
        Err(e) => {
            let original = format!("Falha ao publicar a nova configuração: {}", e);
            let rollback = resume_analyzer.after_rollback(rollback_applied_config_change(
                finishing_first_run,
                audio_hw_changed,
                folders_changed,
                &current_cfg,
                playback_snapshot,
                switch_playback.as_ref().map(|playback| playback.queue()),
                &sup_state,
                &audio_state,
                &_transaction_guard,
            ));
            return Err(error_with_rollback(original, rollback));
        }
    };
    let mut plex_guard = match plex_state.0.lock() {
        Ok(guard) => guard,
        Err(e) => {
            drop(config_guard);
            let original = format!("Falha ao atualizar a configuração do Plex: {}", e);
            let rollback = resume_analyzer.after_rollback(rollback_applied_config_change(
                finishing_first_run,
                audio_hw_changed,
                folders_changed,
                &current_cfg,
                playback_snapshot,
                switch_playback.as_ref().map(|playback| playback.queue()),
                &sup_state,
                &audio_state,
                &_transaction_guard,
            ));
            return Err(error_with_rollback(original, rollback));
        }
    };

    if let Err(save_error) = new_config.save() {
        if matches!(save_error,ConfigSaveError::AfterRenameUnconfirmed(_)){app.state::<Arc<direct_playback::Gate>>().forget_choice();}
        drop(plex_guard);
        drop(config_guard);
        let error = config_save_failure_with_rollback(save_error, || {
            resume_analyzer
                .after_rollback(rollback_applied_config_change(
                    finishing_first_run,
                    audio_hw_changed,
                    folders_changed,
                    &current_cfg,
                    playback_snapshot,
                    switch_playback.as_ref().map(|playback| playback.queue()),
                    &sup_state,
                    &audio_state,
                    &_transaction_guard,
                ))
                .map_err(ConfigSaveError::BeforeRename)
        });
        return Err(config_save_error_message(&error));
    }

    app.state::<Arc<direct_playback::Gate>>().commit_choice(&new_config);
    if let Some(choice) = provisional_direct_choice.as_mut() { choice.finalize(); }
    plex_guard.update_config(&new_config);
    music_sources::install(&new_config);
    if !music_sources::navidrome() { navidrome::suspend(); }
    if !music_sources::jellyfin() { jellyfin::suspend(); }
    let target_shared=is_shared_output(&new_config);
    *config_guard = new_config;
    drop(plex_guard);
    drop(config_guard);
    if !music_sources::local() { app.state::<LocalWatcherState>().stop_and_join(); }

    resume_analyzer.confirmed = true;
    if output_change_expected {
        // The supervisor accepted the target and config.json has been
        // published. This confirms software route application only; the
        // snapshot still requires independent PCM/DSP evidence for hardware.
        _transaction_guard.confirm_audio_transition();
    }
    at_stage("output_save.resume_playback");
    if route_save_resume && restore_outcome==audio::DeviceSwitchRestoreOutcome::Complete
        && !direct_acquisition_confirmed
    {
        if let Some(_restart)=transaction_state.try_begin_restart() {
            let backend=sup_state.0
                .lock().map_err(|_|"OUTPUT_SAVE_COMMITTED_PLAYBACK_UNAVAILABLE")?.shared_volume_backend();
            let mut audio=audio_state.0
                .lock().map_err(|_|"OUTPUT_SAVE_COMMITTED_PLAYBACK_UNAVAILABLE")?;
            switch_playback.as_mut().ok_or("OUTPUT_SAVE_QUEUE_UNAVAILABLE")?
                .resume_saved_route(&mut audio,&_transaction_guard,|audio|{
                if source_muted&&target_shared {
                    if backend==Some(shared_volume::SharedVolumeBackend::PipeWire) {
                        let value=shared_volume::read_pipewire_volume()?;
                        if !value.muted&&value.value!=0{return Err("OUTPUT_SAVE_MUTE_UNCONFIRMED".into());}
                    } else if audio.observed_software_volume()?!=0{return Err("OUTPUT_SAVE_MUTE_UNCONFIRMED".into());}
                }
                Ok(())
            })
                .map_err(|error|format!("OUTPUT_SAVE_COMMITTED_RESUME_FAILED: saída salva; reprodução não confirmada. {error}"))?;
        }
    }
    Ok(config_save_operation::SaveResponse::completed(restore_outcome,
    ))
}

fn uncertain_config_save_message(error: &ConfigSaveError) -> String {
    format!(
        "{error} Rollback automático interrompido devido ao estado incerto. A configuração em memória pode divergir do arquivo e dos recursos já aplicados. Verifique a configuração antes de tentar novas alterações."
    )
}

fn config_save_error_message(error: &ConfigSaveError) -> String {
    match error {
        ConfigSaveError::BeforeRename(_) => error.to_string(),
        ConfigSaveError::AfterRenameUnconfirmed(_) => uncertain_config_save_message(error),
    }
}

fn config_save_failure_with_rollback(
    error: ConfigSaveError,
    rollback: impl FnOnce() -> Result<(), ConfigSaveError>,
) -> ConfigSaveError {
    match error {
        ConfigSaveError::BeforeRename(cause) => {
            let original = format!("Falha ao persistir configuração: {cause}");
            match rollback() {
                Ok(()) => ConfigSaveError::BeforeRename(error_with_rollback(original, Ok(()))),
                Err(ConfigSaveError::BeforeRename(cause)) => {
                    ConfigSaveError::BeforeRename(error_with_rollback(original, Err(cause)))
                }
                Err(ConfigSaveError::AfterRenameUnconfirmed(cause)) => {
                    ConfigSaveError::AfterRenameUnconfirmed(format!(
                        "{original}. A tentativa de restaurar config.json falhou após o rename: {cause}"
                    ))
                }
            }
        }
        ConfigSaveError::AfterRenameUnconfirmed(_) => error,
    }
}

// Applied-but-partial is a successful configuration change with an explicit warning.
// Only an actual restoration failure may restart the previous output.
fn finish_device_switch_restore(
    result: Result<audio::DeviceSwitchRestoreOutcome, String>,
    rollback: impl FnOnce() -> Result<(), String>,
) -> Result<audio::DeviceSwitchRestoreOutcome, String> {
    result.map_err(|error| {
        error_with_rollback(format!("Falha ao restaurar reprodução: {}", error), rollback(),
        )
    })
}

fn error_with_rollback(original_error: String, rollback: Result<(), String>) -> String {
    match rollback {
        Ok(()) => format!("{}. Estado anterior restaurado.", original_error),
        Err(rollback_error) => format!(
            "{}. Rollback também falhou: {}",
            original_error, rollback_error
        ),
    }
}

fn confirm_device_switch_start(
    start_result: Result<bool, String>,
    rollback: impl FnOnce() -> Result<(), String>,
) -> Result<bool, String> {
    start_result.map_err(|error| {
        error_with_rollback(format!("Falha ao iniciar nova saída: {}", error), rollback(),
        )
    })
}

fn restore_prepared_playback(
    playback_snapshot: Option<DeviceSwitchSnapshot>,
    switch_queue: Option<&ResolvedDeviceSwitchQueue>,
    audio_state: &State<'_, AudioState>,
) -> Result<(), String> {
    rollback_audio_switch_with(playback_snapshot,
        switch_queue.ok_or("Fila da troca de saída indisponível no rollback.")?,
        &audio_state.0, || Ok(()),
    )
}

fn rollback_audio_switch(
    previous_config: &AppConfig,
    playback_snapshot: Option<DeviceSwitchSnapshot>,
    switch_queue: Option<&ResolvedDeviceSwitchQueue>,
    sup_state: &State<'_, SupervisorState>,
    audio_state: &State<'_, AudioState>,
    route: Option<&config_save_operation::Transaction<'_>>,
) -> Result<(), String> {
    let result = rollback_audio_switch_with(
        playback_snapshot,
        switch_queue.ok_or("Fila da troca de saída indisponível no rollback.")?,
        &audio_state.0,
        || {
            sup_state
                .0
                .lock()
                .map_err(|e| format!("Falha ao acessar o supervisor durante rollback: {}", e))?
                .start(previous_config)
                .map(|_| ())
        },
    );
    if let Some(route) = route {
        if result.is_ok() {
            route.fail_audio_transition_after_rollback();
        } else {
            route.mark_audio_transition_uncertain();
        }
    }
    result
}

fn rollback_audio_switch_with(
    playback_snapshot: Option<DeviceSwitchSnapshot>,
    switch_queue: &ResolvedDeviceSwitchQueue,
    audio: &Mutex<AudioEngine>,
    restart_previous: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let result = (|| {
        audio.lock().map_err(|e| format!("Falha ao acessar a fila durante rollback: {}", e))?
            .validate_device_switch_queue(switch_queue)?;
        restart_previous()?;
        // Error recovery restores a stopped queue and logical paused cursor only.
        // Playback needs a later explicit user action, never a rollback Play/Seek.
        let outcome = audio.lock().map_err(|e| format!("Falha ao acessar a fila durante rollback: {}", e))?
            .restore_for_route_save(playback_snapshot, switch_queue)?;
        match outcome {
            audio::DeviceSwitchRestoreOutcome::Complete => Ok(()),
            audio::DeviceSwitchRestoreOutcome::PositionNotRestored => {
                Err("Fila restaurada e pausada, mas a posição anterior não foi restaurada.".into())}
        }
    })();
    if result.is_err() {
        if let Ok(mut audio) = audio.lock() { audio.mark_queue_uncertain(); }
    }
    result
}

fn rollback_applied_config_change(
    finishing_first_run: bool,
    audio_hw_changed: bool,
    folders_changed: bool,
    previous_config: &AppConfig,
    playback_snapshot: Option<DeviceSwitchSnapshot>,
    switch_queue: Option<&ResolvedDeviceSwitchQueue>,
    sup_state: &State<'_, SupervisorState>,
    audio_state: &State<'_, AudioState>,
    route: &config_save_operation::Transaction<'_>,
) -> Result<(), String> {
    if finishing_first_run {
        return rollback_first_run_completion(folders_changed, previous_config, sup_state);
    }

    let mut failures = Vec::new();
    if folders_changed {
        let library_rollback = MpdSupervisor::sync_library_symlinks(&previous_config.local_folders)
            .and_then(|sync| {
                if let Some(refresh) = library_refresh(
                    sync.changed,
                    database_exists()?,
                    !previous_config.local_folders.is_empty(),
                ) {
                    let socket_path = audio_state
                        .0
                        .lock()
                        .map_err(|e| {
                            format!("Falha ao acessar a biblioteca durante rollback: {}", e)
                        })?
                        .local_album_socket_path();
                    request_library_refresh(&socket_path, refresh)?;
                }
                Ok(())
            });
        if let Err(error) = library_rollback {
            failures.push(format!("biblioteca: {}", error));
        }
    }

    if audio_hw_changed {
        if let Err(error) =
            rollback_audio_switch(
                previous_config,
                playback_snapshot,
                switch_queue,
                sup_state,
                audio_state,
                Some(route),
            )
        {
            failures.push(format!("saída de áudio: {}", error));
        }
    }

    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("; "))
    }
}

fn rollback_first_run_completion(
    folders_changed: bool,
    previous_config: &AppConfig,
    sup_state: &State<'_, SupervisorState>,
) -> Result<(), String> {
    let mut failures = Vec::new();
    if let Err(error) = sup_state
        .0
        .lock()
        .map_err(|e| format!("Falha ao acessar o supervisor durante rollback: {}", e))?
        .stop()
    {
        failures.push(format!("MPD: {}", error));
    }

    if folders_changed {
        if let Err(error) = MpdSupervisor::sync_library_symlinks(&previous_config.local_folders) {
            failures.push(format!("biblioteca: {}", error));
        }
    }

    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("; "))
    }
}

// Names come from the same configured/validated virtual roots exposed by the browser.
// An unresolved source remains unnamed; never fall back to a physical folder path.
fn label_local_album_sources(albums: &mut [audio::LocalAlbum], sources: &[supervisor::LocalLibrarySource],
) {
    for album in albums {
        album.source_label = album.source_id.as_ref().and_then(|id| {
            sources.iter().find(|source| &source.id == id).map(|source| source.label.clone())
        });
    }
}

#[tauri::command]
async fn get_local_albums(app: AppHandle, diagnostic_id: Option<u64>,
) -> Result<Vec<audio::LocalAlbum>, String> {
    music_sources::require_local()?;
    let diagnostic = diagnostics::DevSpan::ipc("catalog.local", diagnostic_id);
    diagnostic.phase("executor.queued");
    tauri::async_runtime::spawn_blocking(move || {
        let mut diagnostic = diagnostic;
        let result = (|| {
            diagnostic.phase("wait.config");
            diagnostic.phase("filesystem.roots");
            let roots = diagnostics::DevSpan::new("catalog.roots");
            let (albums, _) = with_local_source_context(&app, |before, recheck, _context| {
                if before.observed_conflict {
                    return Err("LOCAL_CATALOG_IDENTITY_CONFLICT".into());
                }
                // All bound IDs label indexed metadata, including offline roots.
                // get_local_albums_at uses these IDs for labels, not filtering.
                // Available is not an admission test or a playback capability.
                let sources = before.sources.iter().map(|row| supervisor::LocalLibrarySource {
                    id: row.source_id.clone(), label: row.label.clone(),
                }).collect::<Vec<_>>();
                let source_ids = sources.iter().map(|source| source.id.clone()).collect();
                drop(roots);
                diagnostic.phase("wait.audio");
                // No blocking acquisition of AudioState while owning startup
                // and transaction admission; never hold it during MPD I/O.
                let read_socket = || -> Result<String, String> {
                    let state = app.state::<AudioState>();
                    let audio = state.0
                        .try_lock()
                        .map_err(|_| "Conexão da biblioteca local indisponível.".to_string())?;
                    Ok(audio.local_album_socket_path())
                };
                let socket_path = read_socket()?;
                let expected_socket = MpdSupervisor::socket_path();
                if Path::new(&socket_path) != expected_socket.as_path() {
                    return Err("LOCAL_CATALOG_CONTEXT_CHANGED".into());
                }
                diagnostic.phase("mpd.catalog");
                let mut albums = {
                    let _mpd = diagnostics::DevSpan::new("catalog.mpd");
                    AudioEngine::get_local_albums_at(&socket_path, &source_ids)?
                };
                // Reuse the SAME inventory, which revalidates its original
                // ledger/anchor/mirror snapshots. Never replace it after a fault.
                let after = recheck()?;
                if after.observed_conflict {
                    return Err("LOCAL_CATALOG_IDENTITY_CONFLICT".into());
                }
                if before.sources != after.sources || read_socket()? != socket_path
                    || MpdSupervisor::socket_path() != expected_socket {
                    return Err("LOCAL_CATALOG_CONTEXT_CHANGED".into());
                }
                label_local_album_sources(&mut albums, &sources);
                Ok(albums)
                // Shared context still validates live/persisted config, owner,
                // profile/library and shutdown BEFORE releasing either guard.
            })?;
            Ok(albums)
        })();
        diagnostic.result(&result);
        result
    }).await.map_err(|_| "Consulta da biblioteca local indisponível.".to_string())?
}

#[tauri::command]
async fn search_local_tracks(query: String, app: AppHandle,
) -> Result<audio::LocalSearchTracks, String> {
    music_sources::require_local()?;
    AudioEngine::validate_local_search_query(&query)?;
    tauri::async_runtime::spawn_blocking(move || {
        // The same owner/config/source/transaction admission and final recheck
        // used by get_local_albums; no playback capability is inferred from rows.
        let (result, _) = with_local_source_context(&app, |before, recheck, _context| {
            if before.observed_conflict { return Err("LOCAL_CATALOG_IDENTITY_CONFLICT".into()); }
            let source_ids = before.sources.iter().map(|row| row.source_id.clone()).collect();
            let read_socket = || -> Result<String, String> {
                Ok(app.state::<AudioState>().0
                    .try_lock()
                    .map_err(|_| "LOCAL_SEARCH_UNAVAILABLE")?.local_album_socket_path())
            };
            let socket = read_socket()?;
            let expected = MpdSupervisor::socket_path();
            if Path::new(&socket) != expected.as_path() { return Err("LOCAL_CATALOG_CONTEXT_CHANGED".into()); }
            let result = AudioEngine::search_local_tracks_at(&socket, &query, &source_ids)?;
            let after = recheck()?;
            if after.observed_conflict || before.sources != after.sources || read_socket()? != socket
                || MpdSupervisor::socket_path() != expected { return Err("LOCAL_CATALOG_CONTEXT_CHANGED".into()); }
            Ok(result)
        })?;
        Ok(result)
    }).await.map_err(|_| "LOCAL_SEARCH_UNAVAILABLE".to_string())?
}

#[tauri::command]
async fn get_plex_libraries(state: State<'_, PlexState>) -> Result<Vec<PlexLibrary>, String> {
    let client = state.0.lock().unwrap().clone();
    client.get_music_libraries().await
}

#[derive(Serialize)]
struct PlayerPlexNavigation {
    media: audio::CurrentMedia,
    navigation: plex::PlexTrackNavigation,
}

fn queued_plex_navigation_locator(
    queue: &[audio::TrackMetadata],
    media: &audio::CurrentMedia,
) -> Result<MediaLocator, String> {
    if let audio::CurrentMedia::Plex {
        server_id,
        part_key,
        queue_index,
    } = media
    {
        if let Some(
            locator @ MediaLocator::Plex {
                server_id: queued_server,
                part_key: queued_part,
                ..
            },
        ) = queue
            .get(*queue_index)
            .and_then(|track| track.media_locator.as_ref())
        {
            if queued_server == server_id && queued_part == part_key {
                return Ok(locator.clone());
            }
        }
    }
    Err("PLAYER_NAVIGATION_UNAVAILABLE".to_string())
}

#[cfg(test)]
mod player_navigation_queue_tests {
    use super::*;

    #[test]
    fn queued_navigation_uses_exact_server_part_and_occurrence_without_mutating_queue() {
        let track = audio::TrackMetadata {
            title: "Same title".into(),
            artist: "Same artist".into(),
            album: "Same album".into(),
            thumb: None,
            plex_image: None,
            uri: String::new(),
            duration: None,
            media_locator: Some(MediaLocator::Plex {
                server_id: "server".into(),
                part_key: "/library/parts/1/file.flac".into(),
                rating_key: Some("track-1".into()),
                file_path: None,
            }),
        };
        let queue = vec![track.clone(), track];
        let before = serde_json::to_string(&queue).unwrap();
        let media = audio::CurrentMedia::Plex {
            server_id: "server".into(),
            part_key: "/library/parts/1/file.flac".into(),
            queue_index: 1,
        };
        assert_eq!(
            queued_plex_navigation_locator(&queue, &media).unwrap(),
            queue[1].media_locator.clone().unwrap()
        );
        for media in [
            audio::CurrentMedia::Plex {
                server_id: "other".into(),
                part_key: "/library/parts/1/file.flac".into(),
                queue_index: 1,
            },
            audio::CurrentMedia::Plex {
                server_id: "server".into(),
                part_key: "/library/parts/2/file.flac".into(),
                queue_index: 1,
            },
            audio::CurrentMedia::Plex {
                server_id: "server".into(),
                part_key: "/library/parts/1/file.flac".into(),
                queue_index: 2,
            },
            audio::CurrentMedia::Local {
                uri: "Source/Album/one.flac".into(),
                queue_index: 0,
            },
        ] {
            assert!(queued_plex_navigation_locator(&queue, &media).is_err());
        }
        assert_eq!(serde_json::to_string(&queue).unwrap(), before);
    }
}

#[tauri::command]
async fn resolve_player_plex_navigation(
    media: audio::CurrentMedia,
    audio_state: State<'_, AudioState>,
    state: State<'_, PlexState>,
) -> Result<PlayerPlexNavigation, String> {
    let locator = {
        let audio = audio_state
            .0
            .lock()
            .map_err(|_| "PLAYER_NAVIGATION_UNAVAILABLE")?;
        queued_plex_navigation_locator(&audio.get_queue(), &media)?
    };
    let client = state
        .0
        .lock()
        .map_err(|_| "PLAYER_NAVIGATION_UNAVAILABLE")?
        .clone();
    let navigation = client.resolve_track_navigation(&locator).await?;
    let current = {
        let audio = audio_state
            .0
            .lock()
            .map_err(|_| "PLAYER_NAVIGATION_UNAVAILABLE")?;
        queued_plex_navigation_locator(&audio.get_queue(), &media)?
    };
    if current != locator {
        return Err("PLAYER_NAVIGATION_UNAVAILABLE".to_string());
    }
    if let audio::CurrentMedia::Plex { server_id, .. } = &media {
        if !state
            .0
            .lock()
            .map_err(|_| "PLAYER_NAVIGATION_UNAVAILABLE")?
            .navigation_server_is_selected(server_id)
        {
            return Err("PLAYER_NAVIGATION_UNAVAILABLE".to_string());
        }
    }
    Ok(PlayerPlexNavigation { media, navigation })
}

#[tauri::command]
async fn get_plex_albums(
    section_key: String,
    sort_by: String,
    state: State<'_, PlexState>,
) -> Result<plex::PlexAlbumCatalog, plex::PlexAlbumCatalogError> {
    let client = state.0.lock().unwrap().clone();
    client.get_albums(&section_key, &sort_by).await
}

#[tauri::command]
async fn get_plex_discover(server_id: String, section_key: String, language: String, state: State<'_, PlexState>,
) -> Result<plex::PlexDiscoverPage, String> {
    let client = state.0
        .lock().map_err(|_| "PLEX_DISCOVER_UNAVAILABLE")?.clone();
    client.get_discover(&server_id, &section_key, &language).await
}
#[tauri::command]
async fn get_plex_library_mix(server_id: String, section_key: String, language: String, limit: usize, decade: Option<u32>, style: Option<plex::PlexStyleSelection>, state: State<'_, PlexState>,
) -> Result<plex::PlexLibraryMixPage, String> {
    let client = state.0
        .lock().map_err(|_| "PLEX_DISCOVER_UNAVAILABLE")?.clone();
    if let Some(selection) = style { if decade.is_some() { return Err("PLEX_DISCOVER_INVALID".into()); } return client.get_library_style_mix(&server_id,&section_key,&language,limit,&selection).await; }
    match decade { Some(value) => {
            client.get_library_decade_mix(&server_id, &section_key, &language, limit, value).await}
        None => {
            client.get_library_mix(&server_id, &section_key, &language, limit).await }
    }
}
#[tauri::command]
async fn get_plex_library_mix_styles(server_id: String, section_key: String, language: String, state: State<'_, PlexState>,
) -> Result<plex::PlexMixStyles, String> {
    let client = state.0
        .lock().map_err(|_| "PLEX_DISCOVER_UNAVAILABLE")?.clone();
    client.get_library_mix_styles(&server_id,&section_key,&language).await
}
#[tauri::command]
async fn get_plex_library_mix_years(server_id: String, section_key: String, language: String, state: State<'_, PlexState>,
) -> Result<plex::PlexMixYears, String> {
    let client = state.0
        .lock().map_err(|_| "PLEX_DISCOVER_UNAVAILABLE")?.clone();
    client.get_library_mix_years(&server_id, &section_key, &language).await
}
#[tauri::command]
async fn get_plex_discover_recent(server_id: String, section_key: String, language: String, window_size: usize, state: State<'_, PlexState>,
) -> Result<plex::PlexDiscoverRecent, String> {
    let client = state.0
        .lock().map_err(|_| "PLEX_DISCOVER_UNAVAILABLE")?.clone();
    client.get_discover_recent(&server_id, &section_key, &language, window_size).await
}
#[tauri::command]
async fn get_plex_discover_children(server_id: String, section_key: String, kind: String, rating_key: String, language: String, state: State<'_, PlexState>,
) -> Result<plex::PlexDiscoverHub, String> {
    let client = state.0
        .lock().map_err(|_| "PLEX_DISCOVER_UNAVAILABLE")?.clone();
    client.get_discover_children(&server_id, &section_key, &kind, &rating_key, &language).await
}

#[tauri::command]
async fn get_plex_discover_artist(server_id: String, section_key: String, rating_key: String, language: String, state: State<'_, PlexState>,
) -> Result<plex::PlexDiscoverArtistContent, String> {
    let client = state.0
        .lock().map_err(|_| "PLEX_DISCOVER_UNAVAILABLE")?.clone();
    client.get_discover_artist(&server_id,&section_key,&rating_key,&language).await
}

#[tauri::command]
async fn get_plex_collections(
    section_key: String,
    state: State<'_, PlexState>,
) -> Result<Vec<PlexCollection>, String> {
    let client = state.0.lock().unwrap().clone();
    client.get_collections(&section_key).await
}

#[tauri::command]
async fn get_collection_albums(
    rating_key: String,
    state: State<'_, PlexState>,
) -> Result<Vec<PlexAlbum>, String> {
    let client = state.0.lock().unwrap().clone();
    client.get_collection_albums(&rating_key).await
}

#[tauri::command]
async fn get_artist_portrait(
    server_id: String,
    rating_key: String,
    state: State<'_, PlexState>,
) -> Result<Option<plex::PlexImageRef>, String> {
    let client = state
        .0
        .lock()
        .map_err(|_| "O estado da conexão Plex está indisponível.".to_string())?
        .clone();
    client.get_artist_portrait(&server_id, &rating_key).await
}

#[tauri::command]
async fn get_artist_albums(
    rating_key: String,
    state: State<'_, PlexState>,
) -> Result<Vec<PlexAlbum>, String> {
    let client = state.0.lock().unwrap().clone();
    client.get_artist_albums(&rating_key).await
}

#[tauri::command]
async fn get_artist_top_tracks(
    rating_key: String,
    state: State<'_, PlexState>,
) -> Result<Vec<PlexTrack>, String> {
    let client = state.0.lock().unwrap().clone();
    client.get_artist_top_tracks(&rating_key).await
}

#[tauri::command]
async fn get_album_tracks(
    rating_key: String,
    state: State<'_, PlexState>,
) -> Result<Vec<PlexTrack>, String> {
    let client = state.0.lock().unwrap().clone();
    client.get_album_tracks(&rating_key).await
}

#[tauri::command]
async fn search_plex(
    query: String,
    section_key: Option<String>,
    state: State<'_, PlexState>,
) -> Result<PlexSearchResults, String> {
    let client = state.0.lock().unwrap().clone();
    client.search(&query, section_key.as_deref()).await
}

#[tauri::command]
async fn get_plex_image(
    image: PlexImageRef,
    state: State<'_, PlexState>,
) -> Result<tauri::ipc::Response, String> {
    let client = state
        .0
        .lock()
        .map_err(|_| "PLEX_ARTWORK_UNAVAILABLE".to_string())?
        .clone();
    let bytes = client.get_image(&image).await?;
    Ok(tauri::ipc::Response::new(bytes))
}

fn shutdown_controlled_resources(app_handle: &AppHandle) -> shutdown_attempt::Evidence {
    let mut evidence=shutdown_attempt::Evidence::default();
    let mut failed=false;
    let progress=&app_handle.state::<ConfigTransactionState>().shutdown_attempt;
    if !progress.done(1){
        navidrome::shutdown();
        jellyfin::shutdown();
        app_handle.state::<remote::State>().shutdown();
        app_handle.state::<upnp::State>().shutdown();
        mpris::shutdown(app_handle);
        progress.confirmed(1);
    }
    if !progress.done(2) && app_handle.state::<library_recovery::State>().should_persist_shutdown_queue() {
    if let Some(audio_state) = app_handle.try_state::<AudioState>() {
        match audio_state.0.lock() {
            Ok(mut audio) => {
                if let Err(error) = audio.persist_shutdown_resume() {
                    eprintln!(
                        "[Audio] Failed to save position during shutdown: {}",
                        crate::diagnostics::error_summary(&error)
                    );
                }
            }
            Err(_) => {eprintln!("[Audio] Failed to access position during shutdown.");}}
    }
    }
    progress.confirmed(2); // Resume persistence keeps its existing warning-only contract.
    if !progress.done(4) {
    if let Some(state) = app_handle.try_state::<AnalyzerState>() {
        if let Ok(mut analyzer) = state.0.lock() {
            if let Err(error) = analyzer.stop(Some(app_handle)) {
                failed=true;
                eprintln!(
                    "[Analyzer] Application shutdown failed: {}",
                    crate::diagnostics::error_summary(&error)
                );
            } else {progress.confirmed(4);}
        } else {failed=true;}
    } else {progress.confirmed(4);}
    }
    if let Some(sup_state) = app_handle.try_state::<SupervisorState>() {
        if let Ok(mut supervisor) = sup_state.0.lock() {
            let stopped=if progress.done(8){Ok(())}else{supervisor.stop()};
            if stopped.is_ok(){progress.confirmed(8);}
            evidence.mpd_stopped=stopped.is_ok();
            if let Err(error) = stopped {
                failed=true;
                eprintln!(
                    "[Supervisor] Application shutdown failed: {}",
                    crate::diagnostics::error_summary(&error)
                );
            }
            evidence.fifo_released=supervisor.confirm_eq_fifo_release().is_ok();
            if !evidence.fifo_released{failed=true;}
        } else {failed=true;}
    } else {failed=true;}
    evidence.other_confirmed=!failed;
    evidence
}

fn start_coordinated_shutdown(app_handle: &AppHandle, exit_code: i32) {
    #[cfg(target_os = "linux")]
    keep_open::closing();
    if let Some(watcher_state) = app_handle.try_state::<LocalWatcherState>() {
        watcher_state.begin_shutdown();
    }
    let transaction_state = app_handle.state::<ConfigTransactionState>();
    transaction_state.request_shutdown();
    app_handle
        .state::<ProfileServiceRestoreState>()
        .begin_shutdown();
    scrobbling::shutdown(app_handle);
    app_handle.state::<shared_dsp::State>().begin_shutdown();
    let intent=shutdown_attempt::Intent{code:exit_code,restart:app_handle.state::<profile_lease::State>().reopen_requested(),
    };
    let Some(attempt)=transaction_state.shutdown_attempt.admit(intent) else{return;};
    let shutdown_app=app_handle.clone();
    tauri::async_runtime::spawn_blocking(move || {
        loop {
            let result=(||->Result<shutdown_attempt::Evidence, &'static str>{
                if let Some(watcher)=shutdown_app.try_state::<LocalWatcherState>() {watcher.stop_and_join();}
                let transactions=shutdown_app.state::<ConfigTransactionState>();
                transactions.begin_effective_shutdown();
                let _guard=transactions.wait_for_active_transaction();
                if transactions.initial_plex.drain().is_err()||transactions.addition_playback.drain().is_err(){return Err("SHUTDOWN_DRAIN_UNCONFIRMED");
                }
                sleep_timer::shutdown(&shutdown_app);
                let dsp=shutdown_app.state::<shared_dsp::State>();
                let evidence=shutdown_attempt::coordinate(
                    ||shutdown_controlled_resources(&shutdown_app),
                    ||{
                        if dsp.stop().is_err(){
                            // Settle the actual actor before releasing this attempt or offering Retry.
                            // FIFO release was confirmed above; residual ownership remains in State.
                            dsp.join();
                            return Err("SHUTDOWN_DSP_CLEANUP_UNCONFIRMED");
                        }
                        let outcome=dsp.cleanup_observation().ok_or("SHUTDOWN_DSP_CLEANUP_UNCONFIRMED")?;
                        Ok((outcome.process_stopped,outcome.artifacts_removed,outcome.error.is_some(),
                        ))
                    },
                    ||{dsp.join();dsp.snapshot().phase==shared_dsp::Phase::Off},
                )?;
                if !transactions.operations.reconcile_dsp_shutdown(&_guard,evidence){return Err("SHUTDOWN_PENDING_UNCONFIRMED");
                }
                Ok(evidence)
            })();
            if let Ok(evidence)=result{
                if let Some(intent)=attempt.finish_with(evidence){
                    if intent.restart {shutdown_app.state::<profile_lease::State>().release();shutdown_app.restart();}
                    shutdown_app.exit(intent.code);
                }
                return;
            }
            attempt.failed();
            if let Some(window)=shutdown_app.get_webview_window("main"){let _=window.show();let _=window.unminimize();}
            eprintln!("[Shutdown] {}",result.err().unwrap_or("SHUTDOWN_UNCONFIRMED"));
            let choice=rfd::MessageDialog::new().set_title("Sonante")
                .set_description("Não foi possível confirmar o encerramento dos recursos de áudio. O encerramento permanece pendente; novas operações estão bloqueadas.

Audio resource shutdown could not be confirmed. Shutdown remains pending; new operations are blocked.")
                .set_level(rfd::MessageLevel::Error)
                .set_buttons(rfd::MessageButtons::OkCancelCustom("Tentar novamente / Retry".into(),"Manter aberto / Keep open".into())).show();
            if choice==rfd::MessageDialogResult::Custom("Tentar novamente / Retry".into()){attempt.retry_explicit();continue;}
            #[cfg(target_os = "linux")]
            keep_open::still_open();
            return;
        }
    });
}


fn select_managed_startup_sources(
    origins: &[(String, source_identity::ReadonlyOriginObservation)],
) -> Result<Option<std::collections::BTreeSet<String>>, String> {
    use source_identity::ReadonlyOriginObservation as Observation;
    let confirmed = origins.iter().filter(|(_, observation)| *observation == Observation::Available)
        .map(|(id, _)| id.clone()).collect::<std::collections::BTreeSet<_>>();
    if confirmed.len() == origins.len() {
        return Ok(None);
    }
    if confirmed.is_empty() || origins.iter().map(|(id, _)| id).collect::<std::collections::BTreeSet<_>>().len() != origins.len() {
        return Err(InitialManagedGeneration::ERROR.into());
    }
    Ok(Some(confirmed))
}

#[cfg(test)]
#[test]
fn managed_mpd_admission_uses_only_confirmed_origins() {
    use source_identity::ReadonlyOriginObservation as Observation;
    let origins = [
        ("Good".into(), Observation::Available),
        ("Permission".into(), Observation::PermissionDenied),
        ("Io".into(), Observation::IoError),
        ("Conflict".into(), Observation::Conflict),
        ("Absent".into(), Observation::NotFound),
    ];
    assert_eq!(select_managed_startup_sources(&origins),
        Ok(Some(std::collections::BTreeSet::from(["Good".to_owned()]))));
    assert!(select_managed_startup_sources(&origins[1..]).is_err());
    assert!(select_managed_startup_sources(&origins[4..]).is_err());
    assert_eq!(select_managed_startup_sources(&origins[..1]), Ok(None));
    assert_eq!(select_managed_startup_sources(&[]), Ok(None));
}

// Initial startup only: ownership comes from the actual Lease, retained startup
// mutex and Coordinator transaction, never from a preliminary Available row.
// This bridge cannot enroll/retire IDs, reconcile a mirror, or request a rescan.
struct InitialManagedGeneration<'a> {
    owner: &'a profile_lease::Lease,
    transactions: &'a ConfigTransactionState,
    transaction: &'a config_save_operation::Transaction<'a>,
    _startup_owned: &'a std::sync::MutexGuard<'a,bool>,
    config: &'a AppConfig,
    profile: recovery_fs::Dir,
    library: recovery_fs::Dir,
    mirror: local_media::mirror::ReadonlyMirrorSnapshot,
    pins: Vec<(&'static str,recovery_fs::Identity,Vec<u8>)>,
    database: Option<recovery_fs::Identity>,
    config_dir: PathBuf,
    library_dir: PathBuf,
    origins: Vec<(String,source_identity::ReadonlyOriginObservation)>,
}
impl InitialManagedGeneration<'_> {
    const ERROR: &'static str="SOURCE_STARTUP_UNCONFIRMED";
    fn observe_origins(
        &self,
        ledger_reads:&mut local_diagnostics::LedgerReadMeter,
        origin_meter:Option<&mut local_diagnostics::OriginObservationMeter>,
    )->Result<Vec<(String,source_identity::ReadonlyOriginObservation)>,String> {
        use source_identity::{ReadonlyIdentitySnapshot,ReadonlyOriginObservation as O};
        let mut origin_meter=origin_meter;
        let identity=ReadonlyIdentitySnapshot::open_for_startup(&self.library_dir,ledger_reads).map_err(|_|Self::ERROR)?;
        if !identity.matches_manifest(self.mirror.manifest.registry_id.as_deref().ok_or(Self::ERROR)?,&self.mirror.manifest.sources,
        ) {
            return Err(Self::ERROR.into());
        }
        let mut rows = Vec::new();
        for (id, root) in &self.mirror.manifest.sources {
            if self.transactions.shutdown_requested() || self.transactions.operations.shutdown_requested() {
                return Err(Self::ERROR.into());
            }
            // The first pass establishes the scope. Subsequent checks must
            // prove every admitted root again and must never retry a withheld root.
            if let Some((_, blocked)) = self.origins.iter().find(|(previous, observation)|
                previous == id && *observation != O::Available)
            {
                rows.push((id.clone(), *blocked));
                continue;
            }
            if let Some(meter) = origin_meter.as_deref_mut() { meter.source_observed(); }
            let observation = identity.observe_for_startup(id, ledger_reads, origin_meter.as_deref_mut())
                .map_err(|_| Self::ERROR)?;
            let observation = if observation == O::Available {
                let started = Instant::now();
                let canonical = std::fs::canonicalize(root);
                if let Some(meter) = origin_meter.as_deref_mut() {
                    meter.record(local_diagnostics::OriginObservationOperation::CanonicalPath, started.elapsed());
                }
                match canonical {
                    Ok(path) if path == *root => O::Available,
                    Ok(_) => O::Conflict,
                    Err(error) => match error.kind() {
                        std::io::ErrorKind::NotFound => O::NotFound,
                        std::io::ErrorKind::PermissionDenied => O::PermissionDenied,
                        _ => O::IoError,
                    },
                }
            } else {
                observation
            };
            rows.push((id.clone(), observation));
        }
        identity.revalidate_for_startup(ledger_reads).map_err(|_|Self::ERROR)?;
        Ok(rows)
    }
    fn validate(&self,config:&AppConfig)->Result<(),String> {
        local_diagnostics::timed(local_diagnostics::Stage::StartupSourceAdmission, || {
            self.validate_inner(config)})
    }
    fn validate_inner(&self,config:&AppConfig)->Result<(),String> {
        let mut ledger_reads=local_diagnostics::LedgerReadMeter::new();
        let error=Self::ERROR;
        if config!=self.config || !self.transaction.belongs_to(self.transactions.operations.as_ref())
            || self.transactions.shutdown_requested() || self.transactions.shutdown_started()
            || self.transactions.operations.shutdown_requested() {return Err(error.into());}
        self.owner.validate().map_err(|_|error)?;self.profile.validate().map_err(|_|error)?;self.library.validate().map_err(|_|error)?;
        if self.profile.id()!=self.owner.root().id() || MpdSupervisor::sonante_config_dir()!=self.config_dir
            || MpdSupervisor::library_dir()!=self.library_dir || self.library_dir!=self.config_dir.join("library") {return Err(error.into());}
        managed_save_intent::check_startup(&MpdSupervisor::sonante_config_dir()).map_err(|_|error)?;
        let cancelled=||{
            self.transactions.shutdown_requested() || self.transactions.operations.shutdown_requested()};
        for (name,id,bytes) in &self.pins {
            let limit=if *name=="local-source-identities.lock" {32} else {16*1024*1024};
            if self.profile.file_identity(name).map_err(|_|error)?.as_ref()!=Some(id) {
                return Err(error.into());
            }
            let read_started=Instant::now();
            let read_result=self.profile.read(name,limit,&cancelled);
            if *name=="local-source-identities.json" {
                ledger_reads.record(read_started.elapsed(),read_result.as_ref().ok()
                    .and_then(|value|value.as_ref().map(Vec::len)));
            }
            if read_result.map_err(|_|error)?.as_deref()!=Some(bytes.as_slice())
                || self.profile.file_identity(name).map_err(|_|error)?.as_ref()!=Some(id) {return Err(error.into());}
        }
        if self.profile.file_identity("mpd-v2.db").map_err(|_|error)? != self.database {return Err(error.into());}
        // Keep the ORIGINAL mirror snapshot through startup: library topology,
        // marker, inode and timestamps may not change. Profile directory ctime
        // may legitimately change when Supervisor creates mpd.conf; ledger and
        // config identities/bytes remain pinned, and D03 is rechecked afresh.
        self.mirror.revalidate().map_err(|_|error)?;
        if self.observe_origins(&mut ledger_reads,None)?!=self.origins {return Err(error.into());}
        self.mirror.revalidate().map_err(|_|error)?;
        self.owner.validate().map_err(|_|error)?;
        Ok(())
    }
}
fn start_initial_mpd<S:std::ops::DerefMut<Target=MpdSupervisor>>(
    supervisor:impl FnOnce()->Result<S,String>,config:&AppConfig,owner_state:&profile_lease::State,
    transactions:&ConfigTransactionState,
)->Result<supervisor::LibrarySyncResult,String> {
    let owner=owner_state.lease()?;owner.validate()?;
    // Same order as startup refresh/readers. No AppHandle or fabricated bool is needed.
    // After the opening (see network_folders) a reader may hold the gate for a moment.
    let patience=Instant::now()+Duration::from_secs(5);
    let startup_owned=loop {
        match transactions.startup_config_read_gate.try_lock() {
            Ok(owned)=>break owned,
            Err(std::sync::TryLockError::WouldBlock) if Instant::now()<patience=>std::thread::sleep(Duration::from_millis(20)),
            Err(_)=>return Err(InitialManagedGeneration::ERROR.into()),
        }
    };
    let transaction=transactions.begin()?;
    let mut supervisor=supervisor()?;let supervisor:&mut MpdSupervisor=&mut supervisor;
    let config_dir=MpdSupervisor::sonante_config_dir();let library_dir=MpdSupervisor::library_dir();
    managed_save_intent::check_startup(&config_dir)?;
    let profile=recovery_fs::Dir::open(&config_dir)?;
    if profile.id()!=owner.root().id(){return Err(InitialManagedGeneration::ERROR.into());}
    let database=profile.file_identity("mpd-v2.db")?;
    let marker=library_dir.join(local_media::mirror::MANIFEST_NAME);
    let marker_present=match std::fs::symlink_metadata(&marker) {
        Ok(_)=>true,Err(e) if e.kind()==std::io::ErrorKind::NotFound=>false,
        Err(_)=>return Err(InitialManagedGeneration::ERROR.into()),
    };
    // Unmanaged startup keeps its existing strict reconciliation.
    if !marker_present { return supervisor.start(config); }
    let library=recovery_fs::Dir::open(&library_dir)?;
    let marker_bytes=library.read(local_media::mirror::MANIFEST_NAME,16*1024*1024,&||transactions.shutdown_requested(),
        )?
        .ok_or(InitialManagedGeneration::ERROR)?;
    let header:local_media::mirror::MirrorManifest=source_identity::readonly_unique_json(&marker_bytes)
        .map_err(|_|InitialManagedGeneration::ERROR)?;
    // Legacy managed formats still use their original strict path; they do not
    // acquire this new D03 existing-generation startup admission.
    if header.schema_version!=2 || header.registry_id.is_none(){return supervisor.start(config);}
    let mut pins=Vec::new();
    let mut ledger_reads=local_diagnostics::LedgerReadMeter::new();
    for name in ["config.json","local-source-identities.json","local-source-identities.lock",
    ] {
        let id=profile.file_identity(name)?.ok_or(InitialManagedGeneration::ERROR)?;
        let limit=if name=="local-source-identities.lock" {32} else {16*1024*1024};
        let read_started=Instant::now();
        let read_result=profile.read(name,limit,&||{
                transactions.shutdown_requested() || transactions.operations.shutdown_requested()});
        if name=="local-source-identities.json" {
            ledger_reads.record(read_started.elapsed(),read_result.as_ref().ok()
                .and_then(|value|value.as_ref().map(Vec::len)));
        }
        let bytes=read_result?.ok_or(InitialManagedGeneration::ERROR)?;
        if profile.file_identity(name)?.as_ref()!=Some(&id){return Err(InitialManagedGeneration::ERROR.into());}
        pins.push((name,id,bytes));
    }
    let mut persisted:AppConfig=serde_json::from_slice(&pins[0].2).map_err(|_|InitialManagedGeneration::ERROR)?;
    persisted.apply_legacy_migrations();
    if persisted!=*config{return Err(InitialManagedGeneration::ERROR.into());}
    // This proof lives only through startup. Use the existing watched snapshot
    // to avoid rereading every link at all five admission boundaries. Startup
    // captures once and validates after registration; unsupported notifications
    // retain full revalidation. Origins/config/Lease are still checked afresh.
    let mirror=local_diagnostics::timed(local_diagnostics::Stage::StartupSourceSnapshot, || {
        local_media::mirror::ReadonlyMirrorSnapshot::open_for_startup(&library_dir).map_err(|_|InitialManagedGeneration::ERROR.to_string())})?;
    if !local_media::configured_source_binding_matches(&config.local_folders,&mirror.manifest.sources,
    ) {
        return Err(InitialManagedGeneration::ERROR.into());
    }
    let mut admission=InitialManagedGeneration{owner:&owner,transactions,transaction:&transaction,_startup_owned:&startup_owned,
        config,profile,library,mirror,pins,database,config_dir,library_dir,origins:Vec::new(),
    };
    let origins_clock=Instant::now();
    let mut origin_meter=local_diagnostics::OriginObservationMeter::new();
    admission.origins=admission.observe_origins(&mut ledger_reads,Some(&mut origin_meter))?;
    drop(origin_meter);
    local_diagnostics::record(local_diagnostics::Stage::StartupSourceOrigins, origins_clock.elapsed(), None,
    );
    admission.validate(config)?;
    match select_managed_startup_sources(&admission.origins) {
        Ok(Some(confirmed)) => supervisor.stage_partial_library(&admission, &confirmed)?,
        Ok(None) => {
            supervisor.forget_refusal();
            if admission.database.is_none() { return supervisor.start(config); }
        }
        Err(error) => {
            // Remember this verdict even when there will be no initial child.
            // A later output change must not start the unfiltered engine.
            // One that is already remembered stays as it is.
            if !supervisor.refused_every_folder() { supervisor.stage_partial_library(&admission, &std::collections::BTreeSet::new())?; }
            return Err(error);
        }
    }
    supervisor.start_initial_existing(config,&admission)
}


fn prepare_application_profile(null_output_test: bool) -> Result<(PathBuf, profile_lease::State), String> {
    use std::os::unix::fs::PermissionsExt;
    let home = dirs::home_dir().ok_or_else(|| "HOME_UNAVAILABLE".to_string())?;
    let data_home = dirs::data_local_dir().ok_or_else(|| "DATA_DIRECTORY_UNAVAILABLE".to_string())?;
    let (root, isolated_profile) = application_profile_root(&home, &data_home, null_output_test)?;
    let acquire_profile = || -> Result<profile_lease::State, String> {
        let profile_directory = MpdSupervisor::sonante_config_dir();
        // A profile folder we own but that is open to group or others (775 from
        // umask 002, a copied backup) is tightened to 0700 before admission.
        if profile_lease::tighten_existing_profile_directory(&profile_directory)? {
            eprintln!("[Startup] The profile folder was open to other users; it was set to owner-only (0700).");
        }
        let owner = profile_lease::State::new(&profile_directory);
        owner.lease()?.validate()?;
        Ok(owner)
    };
    // Admit the normal profile before touching its data or recovering audio state.
    // The automated null-output profile needs its private XDG paths set up first.
    let profile_owner = (!isolated_profile).then(acquire_profile).transpose()?;
    if !root.parent().is_some_and(|parent| parent.is_dir()) {
        std::fs::create_dir_all(root.parent().ok_or("PROFILE_PARENT_UNAVAILABLE")?)
            .map_err(|_| "PROFILE_PARENT_CREATE_FAILED")?;
    }
    for path in [
        root.clone(),
        root.join("config"),
        root.join("data"),
        root.join("cache"),
        root.join("state"),
        root.join("runtime"),
        root.join("logs"),
    ] {
        match std::fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
            Ok(_) => return Err("PROFILE_DIRECTORY_UNSAFE".into()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                std::fs::create_dir(&path).map_err(|_| "PROFILE_DIRECTORY_CREATE_FAILED")?;
            }
            Err(_) => return Err("PROFILE_DIRECTORY_UNAVAILABLE".into()),
        }
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))
            .map_err(|_| "PROFILE_DIRECTORY_PROTECTION_FAILED")?;
    }
    if isolated_profile {
        for (name, path) in [
            ("XDG_CONFIG_HOME", root.join("config")),
            ("XDG_DATA_HOME", root.join("data")),
            ("XDG_CACHE_HOME", root.join("cache")),
            ("XDG_STATE_HOME", root.join("state")),
        ] {
            std::env::set_var(name, path);
        }
    }
    let profile_owner = match profile_owner {
        Some(owner) => owner,
        None => acquire_profile()?,
    };
    // XDG_RUNTIME_DIR belongs to the desktop session. PipeWire's ALSA plugin
    // and clients such as pw-cli use it to find the user's session socket.
    // Keep it inherited, and put Sonante's own MPD socket/FIFO in a separate
    // private child directory instead of replacing the session runtime.
    let app_runtime = prepare_application_runtime_dir(
        &root,
        null_output_test,
        std::env::var_os("XDG_RUNTIME_DIR").as_deref(),
    )?;
    std::env::set_var("SONANTE_064_RUNTIME_DIR", app_runtime);
    // Clear ambient engine/socket activation variables so they cannot redirect
    // the verified runtime or attach this instance to an external MPD.
    for key in [
        "MPD_HOST", "MPD_PORT", "LISTEN_PID", "LISTEN_FDS", "LISTEN_FDNAMES",
        "SONANTE_DEV_MPD_PATH", "SONANTE_EQ_MPD_PATH", "SONANTE_EQ_CAMILLA_PATH",
    ] {
        std::env::remove_var(key);
    }
    if let Err(error) = audio_transition_journal::AudioTransitionJournal::recover_startup() {
        eprintln!("[Persistence] Audio transition recovery blocked startup: {error}");
        return Err(error);
    }
    initialize_sqlite_config_if_missing()?;
    Ok((root, profile_owner))
}

fn application_profile_root(
    home: &Path,
    data_home: &Path,
    null_output_test: bool,
) -> Result<(PathBuf, bool), String> {
    if null_output_test {
        let local = home.join(".local");
        let share = local.join("share");
        for parent in [&local, &share] {
            let metadata = std::fs::symlink_metadata(parent)
                .map_err(|_| "PROFILE_PARENT_UNAVAILABLE".to_string())?;
            if !metadata.is_dir() || metadata.file_type().is_symlink() {
                return Err("PROFILE_PARENT_UNSAFE".into());
            }
        }
        return Ok((share.join("sonante-null-output-test"), true));
    }
    Ok((data_home.join("sonante"), false))
}

fn prepare_application_runtime_dir(
    profile_root: &std::path::Path,
    null_output_test: bool,
    session_runtime: Option<&std::ffi::OsStr>,
) -> Result<PathBuf, String> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let suffix = if null_output_test {
        "sonante-null-output-test"
    } else {
        "sonante"
    };
    let parent = if let Some(raw) = session_runtime {
        let path = PathBuf::from(raw);
        if !path.is_absolute() {
            return Err("SESSION_RUNTIME_INVALID".into());
        }
        let metadata = std::fs::symlink_metadata(&path)
            .map_err(|_| "SESSION_RUNTIME_UNAVAILABLE")?;
        if !metadata.is_dir()
            || metadata.file_type().is_symlink()
            || metadata.uid() != unsafe { libc::geteuid() }
            || metadata.mode() & 0o077 != 0
        {
            return Err("SESSION_RUNTIME_UNSAFE".into());
        }
        path
    } else {
        profile_root.join("runtime")
    };
    let runtime = parent.join(suffix);
    match std::fs::symlink_metadata(&runtime) {
        Ok(metadata)
            if metadata.is_dir()
                && !metadata.file_type().is_symlink()
                && metadata.uid() == unsafe { libc::geteuid() } => {}
        Ok(_) => return Err("PROFILE_RUNTIME_UNSAFE".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir(&runtime).map_err(|_| "PROFILE_RUNTIME_CREATE_FAILED")?;
        }
        Err(_) => return Err("PROFILE_RUNTIME_UNAVAILABLE".into()),
    }
    std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o700))
        .map_err(|_| "PROFILE_RUNTIME_PROTECTION_FAILED")?;
    let metadata = std::fs::symlink_metadata(&runtime)
        .map_err(|_| "PROFILE_RUNTIME_UNAVAILABLE")?;
    if !metadata.is_dir()
        || metadata.file_type().is_symlink()
        || metadata.uid() != unsafe { libc::geteuid() }
        || metadata.mode() & 0o777 != 0o700
        || runtime.join("mpd.socket").as_os_str().as_encoded_bytes().len() >= 104
    {
        return Err("PROFILE_RUNTIME_UNSAFE".into());
    }
    Ok(runtime)
}

fn initialize_sqlite_config_if_missing() -> Result<(), String> {
    let config_path = MpdSupervisor::sonante_config_dir().join("config.json");
    initialize_sqlite_config_at(&config_path)
}

fn initialize_sqlite_config_at(config_path: &Path) -> Result<(), String> {
    match std::fs::symlink_metadata(config_path) {
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            // Give a new public SQLite profile the normal setup-wizard state.
            // Existing config files are never rewritten here.
            let config = AppConfig::default();
            let bytes = serde_json::to_vec_pretty(&config)
                .map_err(|_| "SQLITE_PROFILE_CONFIG_ENCODE_FAILED".to_owned())?;
            persistence::atomic_write_private_synced(config_path, &bytes, "config.json")
                .map_err(|_| "SQLITE_PROFILE_CONFIG_WRITE_FAILED".to_owned())
        }
        Err(_) => Err("SQLITE_PROFILE_CONFIG_UNAVAILABLE".into()),
    }
}

#[cfg(test)]
mod sqlite_profile_initialization_tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);

    fn temp_config() -> (PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!(
            "sonante-064-first-run-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&root).unwrap();
        (root.join("sonante"), root)
    }

    #[test]
    fn empty_sqlite_profile_shows_first_run_and_preserves_completed_config_on_restart() {
        let (config_dir, root) = temp_config();
        let config_path = config_dir.join("config.json");
        initialize_sqlite_config_at(&config_path).unwrap();
        let seeded = AppConfig::load_from_path(&config_path).unwrap();
        assert!(seeded.first_run);
        assert!(seeded.sources.unwrap_or_default().local);

        let mut configured = seeded;
        configured.first_run = false;
        configured.sources = Some(config::EnabledSources {
            local: true,
            plex: false,
            navidrome: false,
            jellyfin: false,
        });
        configured.local_folders = vec!["/synthetic/music".into()];
        let configured_bytes = serde_json::to_vec_pretty(&configured).unwrap();
        persistence::atomic_write_private_synced(&config_path, &configured_bytes, "config.json")
            .unwrap();
        initialize_sqlite_config_at(&config_path).unwrap();
        let restarted = AppConfig::load_from_path(&config_path).unwrap();
        assert!(!restarted.first_run);
        assert_eq!(restarted.sources, configured.sources);
        assert_eq!(restarted.local_folders, configured.local_folders);
        assert_eq!(std::fs::read(&config_path).unwrap(), configured_bytes);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn every_interactive_build_uses_the_same_user_data_profile() {
        let (_unused, home) = temp_config();
        let data_home = home.join("xdg-data");
        let (profile, isolated) = application_profile_root(&home, &data_home, false).unwrap();
        assert_eq!(profile, data_home.join("sonante"));
        assert!(!isolated);
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn null_output_automation_keeps_an_isolated_test_profile() {
        let (_unused, home) = temp_config();
        let data_home = home.join("xdg-data");
        let share = home.join(".local/share");
        std::fs::create_dir_all(&share).unwrap();
        let (profile, isolated) = application_profile_root(&home, &data_home, true).unwrap();
        assert_eq!(profile, share.join("sonante-null-output-test"));
        assert!(isolated);
        assert_ne!(profile, data_home.join("sonante"));
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn application_runtime_preserves_session_pipewire_runtime_and_isolates_null_tests() {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt};
        // The engine's socket goes below this folder and its path has a system limit:
        // a long TMPDIR must not decide the test.
        let short = tempfile::Builder::new().prefix("sn").tempdir_in("/tmp").unwrap();
        let root = short.path().to_path_buf();
        let session = root.join("session-runtime");
        std::fs::DirBuilder::new().mode(0o700).create(&session).unwrap();
        let regular = prepare_application_runtime_dir(&root, false, Some(session.as_os_str())).unwrap();
        let null_test = prepare_application_runtime_dir(&root, true, Some(session.as_os_str())).unwrap();
        assert_eq!(regular.parent(), Some(session.as_path()));
        assert_eq!(null_test.parent(), Some(session.as_path()));
        assert_ne!(regular, null_test);
        assert_eq!(std::fs::metadata(&regular).unwrap().mode() & 0o777, 0o700);
        assert_eq!(std::fs::metadata(&regular).unwrap().uid(), unsafe { libc::geteuid() });
        assert!(!session.join("mpd.socket").exists());
        std::fs::remove_dir_all(&regular).unwrap();
        std::fs::remove_dir_all(&null_test).unwrap();
    }

    #[test]
    fn application_runtime_rejects_unsafe_session_runtime_without_fallback() {
        const UMASK: &str = "SONANTE_TEST_UNSAFE_RUNTIME_UMASK";
        if let Ok(mask) = std::env::var(UMASK) {
            use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
            assert!(["0022", "0077"].contains(&mask.as_str()));
            // This branch runs only in a dedicated child test process, so the
            // process-global umask cannot interfere with parallel tests.
            unsafe { libc::umask(u32::from_str_radix(&mask, 8).unwrap()); }
            let short = tempfile::Builder::new().prefix("sn").tempdir_in("/tmp").unwrap();
            let root = short.path().to_path_buf();
            let profile_root = root.join("sonante");
            let unsafe_session = root.join("unsafe-runtime");
            std::fs::DirBuilder::new().mode(0o755).create(&unsafe_session).unwrap();
            std::fs::set_permissions(&unsafe_session, std::fs::Permissions::from_mode(0o755)).unwrap();
            assert_eq!(std::fs::metadata(&unsafe_session).unwrap().mode() & 0o777, 0o755);
            assert_eq!(
                prepare_application_runtime_dir(&profile_root, false, Some(unsafe_session.as_os_str())).unwrap_err(),
                "SESSION_RUNTIME_UNSAFE"
            );

            let safe_session = root.join("safe-runtime");
            std::fs::DirBuilder::new().mode(0o700).create(&safe_session).unwrap();
            std::fs::set_permissions(&safe_session, std::fs::Permissions::from_mode(0o700)).unwrap();
            assert_eq!(std::fs::metadata(&safe_session).unwrap().mode() & 0o777, 0o700);
            assert!(prepare_application_runtime_dir(&profile_root, false, Some(safe_session.as_os_str())).is_ok());
            return;
        }

        for mask in ["0022", "0077"] {
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "sqlite_profile_initialization_tests::application_runtime_rejects_unsafe_session_runtime_without_fallback",
                    "--test-threads=1",
                ])
                .env(UMASK, mask)
                .output()
                .unwrap();
            assert!(result.status.success(), "umask {mask}: {}{}",
                String::from_utf8_lossy(&result.stdout), String::from_utf8_lossy(&result.stderr));
        }
    }
}

/// Starts the native startup timeline before entering the application setup.
#[doc(hidden)]
pub fn initialize_process_diagnostics() {
    local_diagnostics::initialize_process_clock();
}

/// The window system does these two first, in this order (tao's event loop): connect to the
/// display (with the accessibility bridge) and to the session bus. Doing them here, a moment
/// earlier, tells the two waits apart; GTK and GIO then reuse both, and a failure is left
/// for Tauri to meet and report as before.
#[cfg(target_os = "linux")]
fn time_window_system_parts(mark: &mut dyn FnMut(&'static str)) {
    if gtk::init().is_ok() { mark("display_connected"); }
    if gtk::gio::bus_get_sync(gtk::gio::BusType::Session, gtk::gio::Cancellable::NONE).is_ok() {
        mark("session_bus_connected");
    }
}

/// Says in the journal when the window system, the window, the web view and the page became
/// ready. The first plugin starts right after the window system does.
fn startup_moments<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    use tauri::webview::PageLoadEvent;
    let seen = Mutex::new(std::collections::HashSet::new());
    let once = Arc::new(move |step: &'static str| {
        if seen.lock().is_ok_and(|mut seen| seen.insert(step)) { local_diagnostics::startup_moment(step); }
    });
    let (window, view, page) = (once.clone(), once.clone(), once.clone());
    tauri::plugin::Builder::new("startup-moments")
        .setup(move |_, _| { once("window_system_ready"); Ok(()) })
        .on_window_ready(move |_| window("window_created"))
        .on_webview_ready(move |_| view("web_view_created"))
        .on_page_load(move |_, load| page(match load.event() {
            PageLoadEvent::Started => "page_started",
            PageLoadEvent::Finished => "page_loaded",
        }))
        .build()
}

/// Shows the failure in a native window (skipped in the automated null-output
/// mode) and exits with its code. The full text is already on stderr.
fn exit_startup_failure(
    failure: startup_failure::StartupFailure,
    null_output_test: bool,
    level: rfd::MessageLevel,
    owner: Option<&profile_lease::State>,
) -> ! {
    // The profile is given back first: a window waiting for a click must not make a
    // second Sonante answer "another instance is using this profile".
    profile_lease::show_failure_after_release(owner, || {
        if !null_output_test {
            rfd::MessageDialog::new()
                .set_title("Sonante")
                .set_description(failure.message.as_str())
                .set_level(level)
                .show();
        }
    });
    std::process::exit(failure.exit_code)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    local_diagnostics::initialize_process_clock();
    // Keep this first: the selective policy updates the process environment,
    // which must happen before this entrypoint starts any worker threads and
    // before Tauri can initialize WebKitGTK.
    #[cfg(target_os = "linux")]
    linux_webkit_policy::apply_before_webkit_startup();
    let null_output_test = requested_null_output_test_mode()
        .expect("invalid Sonante null-output test mode");
    // Nothing has been started yet. Without a graphical session no window is
    // possible, so the reason goes to stderr and the process exits with code 1.
    #[cfg(target_os = "linux")]
    if !startup_failure::display_available(|name| std::env::var(name).ok()) {
        let failure = startup_failure::describe_display_failure(startup_failure::Language::from_environment());
        std::process::exit(failure.exit_code);
    }
    let (profile_root, profile_owner) = match local_diagnostics::timed(
        local_diagnostics::Stage::StartupProfilePreparation,
        || prepare_application_profile(null_output_test),
    ) {
        Ok(profile) => profile,
        // Opened by the session, or again after a crash, while Sonante is already open: nothing to say.
        #[cfg(target_os = "linux")]
        Err(error) if error == profile_lease::BUSY && (autostart::requested() || keep_open::reopened()) => std::process::exit(0),
        Err(error) if error == profile_lease::BUSY => exit_startup_failure(
            startup_failure::describe_busy_failure(startup_failure::Language::from_environment()),
            null_output_test,
            rfd::MessageLevel::Warning,
            None,
        ),
        Err(error) => exit_startup_failure(
            startup_failure::describe_profile_failure(&error, startup_failure::Language::from_environment()),
            null_output_test,
            rfd::MessageLevel::Error,
            None,
        ),
    };
    if cfg!(feature = "experimental-package") {
        shared_dsp::diagnostics::set_experimental_profile_root(&profile_root);
    }
    // SQLite backs Local in public and development profiles. Desktop
    // integrations are admitted only after the private MPD and profile
    // configuration are ready; each service still requires an explicit opt-in.
    let sqlite_mode = true;
    let sqlite_database = match startup_failure::prepare_catalog_storage(&profile_root) {
        Ok(database) => database,
        Err(error) => exit_startup_failure(
            startup_failure::describe_profile_failure(&error, startup_failure::Language::from_environment()),
            null_output_test,
            rfd::MessageLevel::Error,
            Some(&profile_owner),
        ),
    };
    // A catalog that cannot be opened (newer than this app, no room for the
    // pre-migration backup, unreadable) is reported in a native window and the
    // process exits with a code; the open itself changed nothing.
    let sqlite_library = match local_diagnostics::timed(local_diagnostics::Stage::StartupCatalogOpen,
        || SqliteLibraryState::open(&sqlite_database)) {
        Ok(library) => library,
        Err(error) => exit_startup_failure(
            startup_failure::describe_failure(&error, startup_failure::Language::from_environment()),
            null_output_test,
            rfd::MessageLevel::Error,
            Some(&profile_owner),
        ),
    };
    #[cfg(target_os = "linux")]
    let artwork_store_path = profile_root
        .join("data")
        .join("artwork")
        .join("artwork.sqlite3");
    #[cfg(target_os = "linux")]
    let artwork_started = Instant::now();
    let sqlite_artwork = sqlite_artwork::SqliteArtworkState::open(&artwork_store_path);
    let artwork_available = sqlite_artwork.is_available();
    local_diagnostics::record_result(
        local_diagnostics::Stage::StartupArtworkStore,
        artwork_started.elapsed(),
        (!artwork_available).then_some("ARTWORK_STORE_UNAVAILABLE"),
        Some(if artwork_available { "available" } else { "unavailable" }),
    );
    #[cfg(target_os = "linux")]
    if !artwork_available {
        eprintln!("[Artwork] Persistent thumbnail cache is unavailable; album cards will use placeholders.");
    }
    #[cfg(target_os = "linux")]
    let artwork_worker_library = sqlite_library.clone();
    #[cfg(target_os = "linux")]
    let energy_inhibition = energy_inhibition::EnergyInhibitionState::new();
    let lyrics_root = profile_root.join("data").join("lyrics");
    // Lyrics persistence is optional storage. A full or read-only disk must
    // not prevent playback or application startup; commands return a sanitized
    // store error while the current fetched lyric remains available in-session.
    let lyrics_started = Instant::now();
    let lyrics_result = online_lyrics::LyricsStore::open(lyrics_root.clone());
    local_diagnostics::record_result(
        local_diagnostics::Stage::StartupLyricsStore,
        lyrics_started.elapsed(),
        lyrics_result.as_ref().err().map(|_| "LYRICS_STORE_UNAVAILABLE"),
        Some(if lyrics_result.is_ok() { "available" } else { "unavailable" }),
    );
    let lyrics_store = lyrics_result
        .unwrap_or_else(|_| online_lyrics::LyricsStore::unavailable(lyrics_root));
    if let Err(error) = startup_failure::protect_catalog_database(&sqlite_database) {
        exit_startup_failure(
            startup_failure::describe_profile_failure(&error, startup_failure::Language::from_environment()),
            null_output_test,
            rfd::MessageLevel::Error,
            Some(&profile_owner),
        );
    }
    let startup_clock = std::time::Instant::now();
    let config_clock = std::time::Instant::now();
    let socket_path = MpdSupervisor::socket_path().to_string_lossy().to_string();
    // Read the stop marker before loading configuration or starting the supervisor.
    // A pending/invalid record must never trigger rescan, reconcile or rollback.
    let mut managed_startup_allowed = false;
    let pending_config = profile_owner.lease().and_then(|owner| {
        owner.validate()?;
        let config = first_run_managed::PendingPreparation::config(&MpdSupervisor::sonante_config_dir())?;
        if config.is_some() { first_run_managed::PendingPreparation::open(&owner)?; }
        Ok(config)
    });
    let resume_initial = matches!(&pending_config, Ok(Some(_)));
    let (mut initial_config, config_valid) = match pending_config.and_then(|pending| match pending {
        Some(config) => Ok(config),
        None => managed_save_intent::guard_startup(
        &MpdSupervisor::sonante_config_dir(),
        || {
            profile_owner.lease()?.validate()?;
            managed_startup_allowed = true;
            AppConfig::load()
        }),
    }) {
        Ok(config) => (config, true),
        Err(error) => {
            local_diagnostics::record(local_diagnostics::Stage::StartupConfig, config_clock.elapsed(), Some(&error),
            );
            eprintln!(
                "[Persistence] Failed to load configuration: {}",
                crate::diagnostics::error_summary(&error)
            );
            (AppConfig::default(), false)
        }
    };

    if config_valid && !resume_initial {
        match portable_backup::startup_restore(&MpdSupervisor::sonante_config_dir(), &sqlite_library, &mut initial_config)
            .and_then(|()| backup_restore::at_startup(&MpdSupervisor::sonante_config_dir(), &sqlite_library, &mut initial_config)) {
            Ok(_) => {}
            Err(error) if error == "BACKUP_RESTORE_RECOVERY_REQUIRED" => exit_startup_failure(
                startup_failure::describe_backup_failure(&error, startup_failure::Language::from_environment()),
                null_output_test,
                rfd::MessageLevel::Error,
                Some(&profile_owner),
            ),
            Err(error) => eprintln!("[Backup] {}", crate::diagnostics::error_summary(&error)),
        }
    }

    music_sources::install(&initial_config);
    if config_valid { local_diagnostics::record(local_diagnostics::Stage::StartupConfig, config_clock.elapsed(), None,
        ); }
    let should_start_mpd = !resume_initial
        && should_start_mpd_for_null_test(config_valid, &initial_config, null_output_test);
    let startup_rescan = if should_start_mpd && !null_output_test {
        match MpdSupervisor::database_path().try_exists() {
            Ok(database_exists) => {
                should_rescan_library_on_startup(config_valid, &initial_config, database_exists)
            }
            Err(error) => {
                eprintln!(
                    "[Audio] Failed to check MPD database at startup: {}",
                    crate::diagnostics::error_summary(&error)
                );
                false
            }
        }
    } else {
        false
    };

    let transactions=ConfigTransactionState::new();
    let mut initial_catalog_operation = if resume_initial {
        Some(transactions.operations.reserve().expect("fresh initial catalogue reservation").1,
        )
    } else { None };
    let playback_gate=Arc::new(direct_playback::Gate::new(transactions.operations.clone()));
    playback_gate.commit_choice(&initial_config);
    if mpd_engine::COORDINATED_MODE_AVAILABLE
        && initial_config.coordinated_audio_mode == Some(config::CoordinatedAudioMode::Equalizer)
    {
        playback_gate.set_eq_restore_required(true);
    }
    let mut supervisor = MpdSupervisor::new(&socket_path);
    supervisor.attach_playback_gate(playback_gate.clone());
    let mut engine_source_wait = false;
    let mut refused_folders = false;
    // Opened by the session, before the network: the engine, the queue and the readers wait for
    // the network folders in the background. Opened by hand, everything goes on as always.
    let network_folders = (should_start_mpd && !null_output_test && autostart::requested() && music_sources::local())
        .then(|| music_folders(&initial_config, &sqlite_library)).filter(|folders| network_folders::away(folders));
    let network_wait = network_folders.is_some();
    let mut network_folders = network_folders;
    let mpd_started = if network_wait {
        supervisor.mark_unavailable(MpdUnavailableReason::WaitingForSource);
        eprintln!("[Startup] network_folders=waiting");
        false
    } else if should_start_mpd {
        match local_diagnostics::timed(local_diagnostics::Stage::StartupEngine, || {
            if null_output_test {
                supervisor.start(&initial_config)
            } else {
                start_initial_mpd(|| Ok(&mut supervisor),&initial_config,&profile_owner,&transactions,
                )
            }
        }) {
            Ok(_) => true,
            Err(error) => {
                eprintln!(
                    "[Supervisor] Audio supervisor error: {}",
                    crate::diagnostics::error_summary(&error)
                );
                refused_folders = !null_output_test && supervisor.refused_every_folder();
                if !null_output_test && engine_source_retry::waits_for_source(&error) {
                    engine_source_wait = true;
                    supervisor.mark_unavailable(MpdUnavailableReason::WaitingForSource);
                    eprintln!("[Supervisor] engine_waiting_for_source: a configured root is not there yet; retrying in the background until it is");
                }
                false
            }
        }
    } else {
        supervisor.mark_unavailable(MpdUnavailableReason::StartupFailed);
        false
    };
    let playback_control_result = if mpd_started {
        playback_gate.set_startup(direct_playback::StartupPlayback::Restoring);
        "restoring"
    } else if should_start_mpd && !network_wait {
        "failed"
    } else {
        "not_started"
    };
    local_diagnostics::set_startup_playback_control(playback_control_result);
    local_diagnostics::record_result(
        local_diagnostics::Stage::StartupPlaybackControl,
        Duration::ZERO,
        None,
        Some(playback_control_result),
    );
    let start_scrobbling = should_start_scrobbling_for_profile(
        sqlite_mode,
        config_valid,
        mpd_started,
        null_output_test,
    );

    let mut audio_engine = AudioEngine::new(
        &socket_path,
        &MpdSupervisor::library_dir().to_string_lossy(),
    );
    audio_engine.attach_direct_playback(playback_gate.clone());
    let audio_analyzer = AudioAnalyzer::new(
        socket_path.clone(),
        MpdSupervisor::analyzer_fifo_path());
    if mpd_started && (startup_rescan || supervisor.uses_partial_library()) {
        if let Err(e) = audio_engine.rescan_library() {
            eprintln!(
                "[Audio] Failed to request initial library rescan: {}",
                crate::diagnostics::error_summary(&e)
            );
        }
    }

    let plex_client = PlexClient::from_config(&initial_config);
    let remote_state = if sqlite_mode {
        remote::State::isolated_profile()
    } else {
        remote::State::default()
    };

    let update_checker = update_checker::UpdateChecker::new(
        MpdSupervisor::sonante_config_dir().join("update-check.json"),
    );
    local_diagnostics::startup_moment("window_system_begin");
    #[cfg(target_os = "linux")]
    time_window_system_parts(&mut |step| local_diagnostics::startup_moment(step));
    let tauri_build_span = local_diagnostics::begin_span(local_diagnostics::Stage::StartupTauriBuild);
    let app_result = tauri::Builder::default()
        .plugin(startup_moments())
        .plugin(tauri_plugin_opener::Builder::new().open_js_links_on_click(false).build(),
        )
        .setup(move |app| {
            spawn_position_restore_steps(app.handle().clone());
            let level_app = app.handle().clone();
            app.state::<shared_dsp::State>().on_level_lowered(Arc::new(move |preset, level| headphones::remember_level(level_app.clone(), preset, level)));
            let setup_span = local_diagnostics::begin_span(local_diagnostics::Stage::StartupTauriSetup);
            #[cfg(feature = "homologation-package")]
            if let Err(error) = homologation_control::start(app.handle().clone()) {
                eprintln!("[Homologation] Local mode control is unavailable: {error}");
            }
            if app.get_webview_window("main").is_some() {
                local_diagnostics::record(
                    local_diagnostics::Stage::StartupWindowAvailable,
                    Duration::ZERO,
                    None,
                );
            }
            #[cfg(target_os = "linux")]
            if !app
                .state::<energy_inhibition::EnergyInhibitionState>()
                .start_worker()
            {
                eprintln!("[Power] Automatic-idle inhibition worker is unavailable.");
            }
            #[cfg(target_os = "linux")]
            if !app
                .state::<sqlite_artwork::SqliteArtworkState>()
                .start_worker(app.handle().clone(), artwork_worker_library.clone())
            {
                eprintln!(
                    "[Artwork] Thumbnail worker is unavailable; album cards will use placeholders."
                );
            }
            if start_scrobbling {
                scrobbling::start(app.handle());
            }
            // Local: it does not wait for the network services, which may be held back.
            continue_similar::start(app.handle());
            local_diagnostics::startup_moment("workers_started");
            if let Err(reason) = system_tray::install(app.handle()) {
                eprintln!("[Tray] Optional system tray disabled: {reason}.");
            }
            local_diagnostics::startup_moment("tray_done");
            if config_valid {
                if !network_wait {
                    sqlite_initial_index::spawn(app.handle().clone());
                    library_details::spawn(app.handle().clone());
                }
                backup_restore::spawn_search(app.handle().clone());
                #[cfg(target_os = "linux")]
                tauri::async_runtime::spawn(watch_unavailable_sqlite_queue_items(app.handle().clone()));
                #[cfg(target_os = "linux")]
                {
                    let handle = app.handle().clone();
                    std::thread::spawn(move || watch_failed_tracks(handle));
                }
                // The screens reload the folder views, as after a change to the folders.
                let handle = app.handle().clone();
                app.state::<SqliteLibraryState>().on_track_refreshed(move || { let _ = handle.emit("local-folders-changed", ()); });
            }
            setup_span.finish(None, None);
            Ok(())
        })
        .manage(AudioState::new(audio_engine))
        .manage(AnalyzerState(Mutex::new(audio_analyzer)))
        .manage(PlexState(Mutex::new(plex_client)))
        .manage(SupervisorState(Mutex::new(supervisor)))
        .manage(ConfigState(Mutex::new(initial_config)))
        .manage(update_checker)
        .manage(transactions)
        .manage(ProfileServiceRestoreState::default())
        .manage(playback_gate)
        .manage(library_recovery::State::new(!config_valid))
        .manage(profile_owner)
        .manage(LocalWatcherState::new())
        .manage(index_coverage::State::default())
        .manage(shared_dsp::State::new())
        .manage(listening_history::HistoryState::default())
        .manage(radio::State::default())
        .manage(sleep_timer::State::default())
        .manage(continue_similar::State::default())
        .manage({
            let power = remote_power::State::new(Box::new(remote_power::Logind));
            power.load(&MpdSupervisor::sonante_config_dir());
            power
        })
        .manage(scrobbling::State::default())
        .manage(server_listens::State::default())
        .manage(smart_playlists::State::default())
        .manage(record_credits::State::default())
        .manage(PlaylistState(Mutex::new(PlaylistStore::default())))
        .manage(mpris::MprisState::default())
        .manage(upnp::State::default())
        .manage(remote_state)
        .manage(remote_bridge::MediaState::default())
        .manage(sqlite_library)
        .manage(sqlite_initial_index::InitialIndexState::default())
        .manage(library_details::State::default())
        .manage(network_folders::State::default())
        .manage(sqlite_artwork)
        .manage(energy_inhibition)
        .manage(lyrics_store)
        .invoke_handler(tauri::generate_handler![
            backup_restore::create_personal_backup,
            backup_restore::inspect_personal_backup,
            backup_restore::confirm_personal_restore,
            backup_restore::undo_personal_restore,
            backup_restore::cancel_personal_restore,
            backup_restore::acknowledge_personal_restore,
            backup_restore::personal_backup_status,
            backup_restore::find_restored_music,
            backup_restore::restored_preferences,
            backup_restore::keep_interface_preferences,
            backup_restore::restored_preferences_done,
            local_diagnostics::get_local_diagnostics,
            diagnostic_environment::get_diagnostic_environment,
            retry_audio_startup,
            analyze_library_recovery,
            cancel_library_recovery_analysis,
            get_library_recovery_attempt_diagnostic,
            export_library_recovery_report,
            execute_library_recovery,
            reopen_library_after_recovery,
            get_playback_status,
            get_mpd_status_snapshot,
            claim_audio_analyzer_host,
            release_audio_analyzer_host,
            start_audio_analyzer,
            stop_audio_analyzer,
            toggle_playback,
            change_playback_option,
            next_track,
            previous_track,
            seek_playback,
            play_uris,
            remote_bridge::get_remote_control,
            remote_bridge::publish_appliance_screen,
            remote_bridge::publish_remote_interface,
            remote_bridge::publish_remote_badge,
            #[cfg(target_os = "linux")]
            energy_inhibition::set_keep_screen_on,
            set_interface_mode,
            set_library_sort,
            remote_bridge::set_remote_control,
            remote_bridge::get_remote_power,
            #[cfg(target_os = "linux")]
            autostart::get_autostart,
            #[cfg(target_os = "linux")]
            autostart::set_autostart,
            remote_bridge::set_remote_power,
            remote_bridge::pair_remote_control,
            remote_bridge::revoke_remote_control,
            remote_bridge::revoke_remote_client,
            remote_bridge::remote_control_qr,
            upnp_bridge::get_upnp_receiver,
            upnp_bridge::set_upnp_receiver,
            play_tracks,
            enqueue_tracks,
            get_queue_edit_snapshot,
            listening_history,
            listening_activity,
            listening_event_recent,
            navidrome::navidrome_status,
            jellyfin::jellyfin_status,
            jellyfin::jellyfin_configuration,
            jellyfin::jellyfin_connect,
            jellyfin::jellyfin_disconnect,
            jellyfin::jellyfin_albums,
            jellyfin::jellyfin_artists,
            jellyfin::jellyfin_artist,
            jellyfin::jellyfin_genres,
            jellyfin::jellyfin_years,
            jellyfin::jellyfin_search,
            jellyfin::jellyfin_explore,
            jellyfin::jellyfin_favorites,
            jellyfin::jellyfin_set_favorite,
            jellyfin::jellyfin_album,
            jellyfin::jellyfin_song_file,
            jellyfin::jellyfin_player_navigation,
            jellyfin::jellyfin_song_navigation,
            jellyfin::jellyfin_song_cover_id,
            jellyfin::jellyfin_cover,
            jellyfin::jellyfin_play_album,
            navidrome::navidrome_configuration,
            navidrome::navidrome_search,
            navidrome::navidrome_artist,
            navidrome::navidrome_artists,
            navidrome::navidrome_genres,
            navidrome::navidrome_years,
            navidrome::navidrome_explore,
            navidrome::navidrome_song_navigation,
            navidrome::navidrome_player_navigation,
            navidrome::navidrome_song_file,
            navidrome::navidrome_favorites,
            navidrome::navidrome_set_favorite,
            navidrome::navidrome_connect,
            navidrome::navidrome_disconnect,
            navidrome::navidrome_albums,
            navidrome::navidrome_edition_catalog,
            jellyfin::jellyfin_edition_catalog,
            navidrome::navidrome_album,
            navidrome::navidrome_cover,
            navidrome::navidrome_song_cover_id,
            navidrome::navidrome_play_album,
            search_radio,
            radio_filters,
            radio_favorites,
            play_radio,
            stop_radio,
            scrobbling::get_scrobbling,
            scrobbling::set_scrobbling,
            server_listens::get_server_listens,
            server_listens::set_server_listens,
            continue_similar::get_continue_similar,
            continue_similar::set_continue_similar,
            remote_bridge::play_personal_collection,
            sleep_timer::get_sleep_timer,
            sleep_timer::set_sleep_timer,
            history_plex_navigation,
            edit_queue,
            admit_playback_intent,
            cancel_playback_intent,
            playback_intent_current,
            set_volume,
            set_shared_mute,
            set_direct_mute,
            confirm_direct_volume_choice,
            get_queue,
            play_queue_index,
            clear_queue,
            set_window_title,
            list_local_directory,
            get_local_album_tracks,
            get_edition_profile,
            ab_commands::ab_tracks,
            ab_commands::ab_begin,
            ab_commands::ab_load,
            ab_commands::ab_decode,
            ab_commands::ab_start,
            ab_commands::ab_alive,
            ab_commands::ab_end,
            ab_commands::ab_cancel,
            get_edition_cache_namespace,
            get_local_album_doctor,
            search_online_album_metadata,
            online_lyrics::search_lrclib,
            online_lyrics::get_lyrics_choice,
            online_lyrics::set_lyrics_choice,
            online_lyrics::migrate_legacy_lyrics_cache,
            remote_lyrics::set_lyrics_online_preference,
            get_online_album_metadata_details,
            resolve_local_library_path,
            get_local_track_tags,
            get_local_file_info,
            player_source_info::get_player_source_info,
            player_source_info::get_current_local_lyrics,
            player_source_info::get_album_source_info,
            get_local_album_tag_inspection,
            preflight_local_album_tag_batch,
            apply_local_album_tag_batch,
            update_local_track_tags,
            get_local_cover,
            get_local_covers,
            get_online_album_cover,
            get_online_cover_cache_status,
            get_artwork_enrichment_progress,
            save_artwork_enrichment_progress,
            get_local_albums,
            search_local_tracks,
            get_favorites,
            toggle_favorite,
            smart_playlists::smart_playlist_store,
            smart_playlists::smart_playlist_sources,
            smart_playlists::smart_playlist_catalog,
            smart_playlists::smart_playlist_preview,
            list_playlists,
            create_playlist,
            create_playlist_with_items,
            rename_playlist,
            delete_playlist,
            add_playlist_item,
            add_playlist_items,
            remove_playlist_item,
            reorder_playlist_items,
            resolve_playlist_items,
            import_playlist_m3u,
            export_playlist_m3u,
            play_playlist,
            pick_directory,
            check_local_library,
            rescan_library,
            get_local_watch_needs_check,
            get_local_index_coverage,
            get_config,
            update_checker::get_app_version,
            update_checker::get_update_check_settings,
            update_checker::set_update_check_enabled,
            update_checker::check_for_updates,
            update_checker::dismiss_update_version,
            get_local_source_availability,
            equalizer_commands::get_equalizer,
            equalizer_commands::pick_equalizer_preset,
            equalizer_commands::pick_autoeq_preset,
            opra_online::search_opra_profiles,
            equalizer_commands::export_equalizer_preset,
            equalizer_commands::edit_equalizer,
            equalizer_commands::apply_equalizer,
            equalizer_commands::coordinate_audio_mode,
            equalizer_commands::compare_equalizer,
            headphones::get_headphones,
            headphones::search_headphones,
            headphones::edit_headphones,
            headphones::fetch_headphone_measurements,
            headphones::headphone_graph,
            headphones::pick_headphone_file,
            headphones::trial::start_headphone_trial,
            headphones::trial::headphone_trial,
            save_config,
            get_config_save_operation,
            get_local_import_preview,
            get_local_import_artwork,
            get_audio_devices,
            is_null_output_test_mode,
            check_direct_device_availability,
            get_plex_libraries,
            resolve_player_plex_navigation,
            get_plex_albums,
            get_plex_collections,
            get_plex_discover,
            get_plex_discover_recent,
            get_plex_library_mix,
            get_plex_library_mix_years,
            get_plex_library_mix_styles,
            get_plex_discover_children,
            get_plex_discover_artist,
            get_collection_albums,
            get_artist_portrait,
            get_artist_albums,
            get_artist_top_tracks,
            get_album_tracks,
            search_plex,
            get_plex_image,
            plex_create_pin,
            plex_check_pin,
            plex_get_servers,
            open_external_url,
            sqlite_library::sqlite_library_choose_folder,
            sqlite_library::sqlite_library_cancel_folder_selection,
            local_folder_problems,
            local_folder_use_current,
            local_folder_remove,
            sqlite_library::sqlite_library_sources,
            sqlite_library::sqlite_library_migration_backups,
            sqlite_initial_index::sqlite_library_initial_index_status,
            sqlite_initial_index::sqlite_library_retry_initial_index,
            sqlite_initial_index::sqlite_library_reauthorize_initial_index,
            sqlite_library::sqlite_library_artwork_cache_namespace,
            sqlite_library::personal_collection_add_subsonic,
            sqlite_library::personal_collection_add_jellyfin,
            sqlite_library::personal_collection_move,
            sqlite_library::personal_collection_add_plex,
            sqlite_library::personal_collection_add_local,
            sqlite_library::personal_collection_resolve,
            sqlite_library::personal_collection_create,
            sqlite_library::personal_collection_rename,
            sqlite_library::personal_collection_delete,
            sqlite_library::personal_collections_list,
            sqlite_library::personal_collection_add,
            sqlite_library::personal_collection_remove,
            sqlite_library::personal_collection_members,
            sqlite_library::sqlite_library_legacy_source_migration_status,
            sqlite_library::sqlite_library_import_legacy_sources,
            sqlite_library::sqlite_library_local_albums,
            sqlite_library::sqlite_library_local_album_tracks,
            sqlite_library::sqlite_library_album_booklet,
            sqlite_library::sqlite_library_booklet_image,
            sqlite_library::sqlite_library_open_booklet_pdf,
            sqlite_library::sqlite_library_search_tracks,
            sqlite_library::sqlite_library_track_composers,
            record_credits::record_credits,
            forgotten_history,
            network_folders::network_folders_missing,
            library_details::sqlite_library_details,
            library_details::sqlite_library_details_pause,
            sqlite_library::sqlite_library_album_cover,
            sqlite_artwork::sqlite_library_artwork_thumbnail,
            sqlite_artwork::sqlite_library_artwork_thumbnail_cached,
            sqlite_artwork::sqlite_library_artwork_cancel,
            sqlite_artwork::sqlite_library_store_online_artwork_thumbnail,
            sqlite_artwork::sqlite_library_artwork_diagnostics,
            sqlite_library::sqlite_library_album_for_track,
            sqlite_library::sqlite_library_add_and_index,
            sqlite_library::sqlite_library_verify_source,
            sqlite_library::sqlite_library_trash,
            sqlite_library::sqlite_library_purge_trash,
            sqlite_library::sqlite_library_removal_effects,
            sqlite_library::sqlite_library_missing_folders,
            sqlite_library::sqlite_library_relocation_matches,
            sqlite_library::sqlite_library_relocate_source,
            sqlite_library::sqlite_library_reindex_source,
            sqlite_library::sqlite_library_remove_source,
            sqlite_library::sqlite_library_open_view,
            sqlite_library::sqlite_library_albums,
            sqlite_library::sqlite_library_artists,
            sqlite_library::sqlite_library_albums_for_artist,
            sqlite_library::sqlite_library_tracks_for_album,
            sqlite_library::sqlite_library_album_doctor,
            sqlite_library_tag_album_inspection,
            sqlite_library_tag_album_preflight,
            sqlite_library_tag_album_apply,
            sqlite_library_track_tags,
            sqlite_library_track_tags_update,
        ])
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "now-playing" {
                    if let Some(state) = window.app_handle().try_state::<AnalyzerState>() {
                        if let Ok(mut analyzer) = state.0.lock() {
                            if let Err(error) = analyzer.stop_for_host_close(window.label(), window.app_handle()) {
                                eprintln!(
                                    "[Analyzer] Window cleanup failed: {}",
                                    crate::diagnostics::error_summary(&error)
                                );
                            }
                        }
                    }
                } else if should_exit_application_on_window_close(window.label()) {
                    if !window.app_handle().state::<ConfigTransactionState>().shutdown_complete(){api.prevent_close();}
                    window.app_handle().exit(0);
                }
            }
        })
        .build(tauri::generate_context!());
    tauri_build_span.finish(app_result.as_ref().err().map(|_| "TAURI_BUILD_FAILED"), None);
    let app = match app_result {
        Ok(app) => app,
        Err(error) => exit_startup_failure(
            startup_failure::describe_window_failure(&error.to_string(), startup_failure::Language::from_environment()),
            null_output_test,
            rfd::MessageLevel::Error,
            None,
        ),
    };

    diagnostics::install_main_thread_probe(app.handle().clone());
    let restore_started = AtomicBool::new(false);
    app.run(move |app_handle, event| match event {
            RunEvent::Ready => {
                local_diagnostics::record(local_diagnostics::Stage::StartupReady, startup_clock.elapsed(), None,
            );
                if let Some(operation) = initial_catalog_operation.take() {
                    spawn_initial_catalog(
                        app_handle.clone(),
                        operation,
                        true,
                        None,
                        resume_initial);
                }
                if should_start_mpris_for_profile(
                    sqlite_mode,
                    managed_startup_allowed,
                    resume_initial,
                    mpd_started,
                    null_output_test,
                ) {
                    mpris::start(app_handle.clone());
                }
                let restore_services = should_restore_profile_services(
                    sqlite_mode,
                    config_valid,
                    mpd_started,
                    null_output_test,
                    managed_startup_allowed || resume_initial,
                );
                let restore_remote = should_restore_remote_profile_services(
                    sqlite_mode,
                    config_valid,
                    null_output_test,
                    managed_startup_allowed || resume_initial,
                    resume_initial,
                );
                let transactions = app_handle.state::<ConfigTransactionState>();
                let restore_state = app_handle.state::<ProfileServiceRestoreState>();
                restore_state.run_once_if(
                    restore_services,
                    transactions.shutdown_requested() || transactions.shutdown_started(),
                    || {
                        if !transactions.shutdown_requested()
                            && !transactions.shutdown_started()
                        {
                            upnp_bridge::restore(app_handle);
                        }
                    },
                );
                restore_state.run_remote_once_if(
                    restore_remote,
                    transactions.shutdown_requested() || transactions.shutdown_started(),
                    || {
                        if !transactions.shutdown_requested()
                            && !transactions.shutdown_started()
                        {
                            remote_bridge::restore(app_handle);
                        }
                    },
                );
                app_handle.manage(post_retry_services(
                    sqlite_mode, config_valid, managed_startup_allowed, resume_initial, null_output_test));
                if std::mem::take(&mut engine_source_wait) { spawn_engine_source_retry(app_handle.clone()); }
                if std::mem::take(&mut refused_folders) { spawn_refused_folders_retry(app_handle.clone()); }
                if let Some(folders) = network_folders.take() { spawn_network_folder_wait(app_handle.clone(), folders, startup_rescan); }
                if mpd_started && !restore_started.swap(true, Ordering::SeqCst) {
                    let app = app_handle.clone();
                    tauri::async_runtime::spawn(complete_startup_after_ready(app, false));
                }
            }
            RunEvent::ExitRequested { api, code, .. } => {
                app_handle.state::<update_checker::UpdateChecker>().shutdown();
                let transaction_state = app_handle.state::<ConfigTransactionState>();
                if !transaction_state.shutdown_complete() {
                    api.prevent_exit();
                    start_coordinated_shutdown(app_handle, code.unwrap_or(0));
                }
            }
            #[cfg(target_os = "linux")]
        RunEvent::Exit => {
            sacd_background::stop();
            #[cfg(feature = "homologation-package")]
            homologation_control::remove_socket();
            app_handle
                .state::<energy_inhibition::EnergyInhibitionState>()
                .shutdown();
            app_handle
                .state::<sqlite_artwork::SqliteArtworkState>()
                .shutdown();
        }
        _ => {}
    });
}

/// Finishes a saved position whose track was still opening. It only ever takes the audio
/// lock when it is free, and holds it for one step.
fn spawn_position_restore_steps(app: AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(100));
        if let Some(state) = app.try_state::<AudioState>() {
            if let Ok(mut audio) = state.0.try_lock() {
                if audio.is_restoring_position() {
                    audio.continue_position_restore();
                }
            }
        }
    });
}

// Strict/legacy startup could not start the engine because a root stayed silent.
// Re-evaluate the roots off the UI thread; when they confirm, start the engine and
// restore the saved queue stopped (same path as a normal startup, no play).
#[derive(Debug, PartialEq, Eq)]
struct PostRetryServices { mpris: bool, upnp_restore: bool, scrobbling: bool }

// The same predicates as the normal startup, evaluated as if the engine had started.
// Remote restore does not depend on the engine and already ran at Ready.
fn post_retry_services(sqlite_mode: bool, config_valid: bool, managed_startup_allowed: bool,
    resume_initial: bool, null_output_test: bool) -> PostRetryServices {
    PostRetryServices {
        mpris: should_start_mpris_for_profile(sqlite_mode, managed_startup_allowed, resume_initial, true, null_output_test),
        upnp_restore: should_restore_profile_services(sqlite_mode, config_valid, true, null_output_test,
            managed_startup_allowed || resume_initial),
        scrobbling: should_start_scrobbling_for_profile(sqlite_mode, config_valid, true, null_output_test),
    }
}

/// The services that wait for an engine, when it only starts after the opening. Each starts once.
fn start_engine_services(app: &AppHandle) {
    let Some(services) = app.try_state::<PostRetryServices>() else { return };
    if services.mpris { mpris::start(app.clone()); }
    let transactions = app.state::<ConfigTransactionState>();
    app.state::<ProfileServiceRestoreState>().run_once_if(
        services.upnp_restore,
        transactions.shutdown_requested() || transactions.shutdown_started(),
        || upnp_bridge::restore(app),
    );
    if services.scrobbling { scrobbling::start(app); }
}

/// What the first-run assistant still owes once it has an engine: the services that the
/// opening held back because setup was not complete. Null output starts none of them.
fn services_after_setup(engine_ready: bool, config_admitted: bool, null_output_test: bool) -> PostRetryServices {
    if !engine_ready {
        return PostRetryServices { mpris: false, upnp_restore: false, scrobbling: false };
    }
    post_retry_services(true, config_admitted, config_admitted, false, null_output_test)
}

/// MPRIS and scrobbling keep their own guard against a second start.
fn start_services_after_setup(app: &AppHandle) {
    let transactions = app.state::<ConfigTransactionState>();
    let closing = || transactions.shutdown_requested() || transactions.shutdown_started();
    if closing() { return; }
    let config_admitted = profile_configuration_is_admitted(app);
    let null_output_test = null_output_test_mode();
    let services = services_after_setup(supervised_mpd_is_ready(app), config_admitted, null_output_test);
    if services.mpris { mpris::start(app.clone()); }
    if services.scrobbling { scrobbling::start(app); }
    app.state::<ProfileServiceRestoreState>().run_once_if(
        services.upnp_restore, closing(), || upnp_bridge::restore(app));
    // Ready refused Remote while setup was incomplete; a kept profile may have it on.
    if config_admitted && !null_output_test && !closing() { remote_bridge::restore(app); }
}

/// Every folder that the opening may read: the ones of the engine and the ones of the library.
fn music_folders(config: &AppConfig, library: &SqliteLibraryState) -> Vec<PathBuf> {
    let mut folders = config.local_folders.iter().map(PathBuf::from).collect::<Vec<_>>();
    folders.extend(library.source_roots().unwrap_or_default());
    folders.sort();
    folders.dedup();
    folders
}

/// Waits for the network folders, then does what the opening left for later. The queue comes back
/// stopped. After the limit the opening goes on without the folders, as it always did.
fn spawn_network_folder_wait(app: AppHandle, folders: Vec<PathBuf>, rescan: bool) {
    let spawned = std::thread::Builder::new().name("sonante-network-folders".into()).spawn(move || {
        let transactions = app.state::<ConfigTransactionState>();
        let closing = || transactions.shutdown_requested() || transactions.shutdown_started();
        let started = Instant::now();
        let outcome = network_folders::wait(network_folders::LIMIT, || started.elapsed(), closing,
            || network_folders::away(&folders), || network_folders::ask(&folders), std::thread::sleep);
        eprintln!("[Startup] network_folders={} seconds={}", match outcome {
            network_folders::Outcome::Arrived => "arrived", network_folders::Outcome::Expired => "expired",
            network_folders::Outcome::Cancelled => return,
        }, started.elapsed().as_secs());
        if outcome == network_folders::Outcome::Expired { network_folders::tell(&app, true); }
        start_engine_after_wait(&app, rescan);
        if closing() { return; }
        sqlite_initial_index::spawn(app.clone());
        library_details::spawn(app.clone());
        if outcome != network_folders::Outcome::Expired { return; }
        // The library reads a folder that comes later by itself. An engine that was opened
        // without it does not: then the notice stays, because only reopening helps.
        let settled = network_folders::settle(closing, || network_folders::away(&folders), || {
            let state = app.state::<SupervisorState>();
            let supervisor = state.0.lock().ok()?;
            supervisor.observed_process_pid().map(|_| !supervisor.uses_partial_library())
        }, std::thread::sleep);
        if settled { network_folders::tell(&app, false); }
    });
    if spawned.is_err() { eprintln!("[Startup] network_folders could not wait"); }
}

/// The same start as at the opening, with the same admission of the folders.
fn start_engine_after_wait(app: &AppHandle, rescan: bool) {
    start_engine_again(app, rescan);
    if app.state::<SupervisorState>().0.lock().is_ok_and(|supervisor| supervisor.refused_every_folder()) {
        spawn_refused_folders_retry(app.clone());
    }
}

/// A managed profile opened with no folder there. Nothing plays and no queue is at stake, so when a
/// folder comes back the whole opening admission runs again. An engine that opened with part of
/// the folders is left alone: that takes a new opening of Sonante.
fn spawn_refused_folders_retry(app: AppHandle) {
    static RUNNING: AtomicBool = AtomicBool::new(false);
    if RUNNING.swap(true, Ordering::AcqRel) { return; }
    let waiting = |app: &AppHandle| if let Ok(mut supervisor) = app.state::<SupervisorState>().0.lock() {
        if supervisor.refused_every_folder() { supervisor.mark_unavailable(MpdUnavailableReason::WaitingForSource); }
    };
    waiting(&app);
    let spawned = std::thread::Builder::new().name("sonante-refused-folders".into()).spawn(move || {
        let transactions = app.state::<ConfigTransactionState>();
        let folder_actions = FOLDER_ACTIONS.load(Ordering::SeqCst);
        let refused = || app.state::<SupervisorState>().0.lock().is_ok_and(|supervisor| supervisor.refused_every_folder());
        let outcome = engine_source_retry::run_refused(engine_source_retry::schedule(),
            || transactions.shutdown_requested() || transactions.shutdown_started()
                || FOLDER_ACTIONS.load(Ordering::SeqCst) != folder_actions || !refused(),
            std::thread::sleep,
            || {
                use std::os::unix::fs::MetadataExt;
                let folders = app.state::<ConfigState>().0.lock().map(|config| config.local_folders.clone()).unwrap_or_default();
                folders.into_iter().map(PathBuf::from).map(|folder| {
                    let one = std::slice::from_ref(&folder);
                    if network_folders::away(one) || local_media::mirror::probe_configured_roots_again(one).is_err() { return None; }
                    std::fs::metadata(&folder).ok().map(|now| (now.dev(), now.ino(), now.mtime()))
                }).collect::<Vec<_>>()
            },
            || {
                start_engine_again(&app, true);
                let refused = refused();
                if refused { waiting(&app); }
                !refused
            });
        RUNNING.store(false, Ordering::Release);
        eprintln!("[Startup] refused_folders={outcome:?}");
    });
    if spawned.is_err() { RUNNING.store(false, Ordering::Release); }
}

fn start_engine_again(app: &AppHandle, rescan: bool) {
    let transactions = app.state::<ConfigTransactionState>();
    let gate = app.state::<Arc<direct_playback::Gate>>();
    let running = || app.state::<SupervisorState>().0.lock().is_ok_and(|supervisor| supervisor.observed_process_pid().is_some());
    let mut attempts = 0;
    let result = loop {
        if transactions.shutdown_requested() || transactions.shutdown_started() { return; }
        // A Save made meanwhile may have started it, with the queue still to come back.
        if running() { break Ok(None); }
        // Another start is going on: the next turn sees what it did.
        let Some(previous) = gate.begin_audio_restart() else {
            attempts += 1;
            if attempts >= 60 { return; }
            std::thread::sleep(Duration::from_secs(1));
            continue;
        };
        let config = match app.state::<ConfigState>().0.lock() { Ok(config) => config.clone(), Err(_) => { gate.set_startup(previous); return; } };
        let started = start_initial_mpd(|| app.state::<SupervisorState>().inner().0.lock().map_err(|_| "supervisor unavailable".into()),
            &config, &app.state::<profile_lease::State>(), &transactions);
        match started {
            Ok(_) => break Ok(Some(())),
            Err(error) => {
                gate.set_startup(previous);
                // Started by a Save in between: the next turn sees what it did.
                if running() { continue; }
                attempts += 1;
                if error == config_save_operation::BUSY && attempts < 60 { std::thread::sleep(Duration::from_secs(1)); continue; }
                break Err(error);
            }
        }
    };
    match result {
        Ok(started) => {
            if started.is_none() && !app.state::<AudioState>().0.lock().is_ok_and(|audio| audio.startup_queue_pending()) { return; }
            let partial = app.state::<SupervisorState>().0.lock().is_ok_and(|supervisor| supervisor.uses_partial_library());
            if rescan || partial {
                if let Some(Err(error)) = app.state::<AudioState>().0.lock().ok().map(|audio| audio.rescan_library()) {
                    eprintln!("[Audio] Failed to request initial library rescan: {}", crate::diagnostics::error_summary(&error));
                }
            }
            gate.set_startup(direct_playback::StartupPlayback::Restoring);
            start_engine_services(app);
            tauri::async_runtime::spawn(complete_startup_after_ready(app.clone(), false));
        }
        Err(error) => {
            eprintln!("[Supervisor] Audio supervisor error: {}", crate::diagnostics::error_summary(&error));
            let waits = engine_source_retry::waits_for_source(&error);
            if let Ok(mut supervisor) = app.state::<SupervisorState>().0.lock() {
                if supervisor.observed_process_pid().is_none() {
                    supervisor.mark_unavailable(if waits { MpdUnavailableReason::WaitingForSource } else { MpdUnavailableReason::StartupFailed });
                }
            }
            if waits { spawn_engine_source_retry(app.clone()); }
        }
    }
}

/// Counts the folder actions taken, so that a background retry from before one gives up.
static FOLDER_ACTIONS: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FolderAction { UseCurrent, Remove }

fn folder_refusal(reason: &str) -> String { format!("{}:{reason}", folder_recovery::REFUSED) }

/// Folders that keep the engine, or part of the library, from starting. Reads only.
pub(crate) fn local_folder_problems_now(app: &AppHandle) -> Result<Vec<folder_recovery::FolderProblem>, String> {
    let config = app.state::<ConfigState>().0.lock().map_err(|_| "Config unavailable")?.clone();
    if config.first_run || !config.sources.unwrap_or_default().local { return Ok(Vec::new()); }
    let working = app.state::<SupervisorState>().0.lock()
        .is_ok_and(|supervisor| supervisor.observed_process_pid().is_some() && !supervisor.uses_partial_library());
    if working { return Ok(Vec::new()); }
    let library = app.state::<SqliteLibraryState>();
    Ok(folder_recovery::diagnose(&MpdSupervisor::library_dir(), &config.local_folders,
        &|root| library.known_files(root), &folder_recovery::mounted))
}

/// One of the two answers the person confirmed, on the computer or on the phone. The engine
/// starts again afterwards, with the saved queue back and stopped.
pub(crate) fn run_local_folder_action(app: &AppHandle, folder: &str, action: FolderAction) -> Result<(), String> {
    let config = app.state::<ConfigState>().0.lock().map_err(|_| "Config unavailable")?.clone();
    if config.first_run { return Err(folder_refusal("setup")); }
    if !local_folder_problems_now(app)?.iter().any(|problem| problem.folder == folder
        && (action == FolderAction::Remove || problem.can_use_current)) {
        return Err(folder_refusal("no_problem"));
    }
    with_engine_stopped(app, |owner| {
        let library = app.state::<SqliteLibraryState>();
        match action {
            FolderAction::UseCurrent => {
                folder_recovery::use_current(&MpdSupervisor::library_dir(), folder,
                    &|root| library.known_files(root), &folder_recovery::mounted)?;
                // An unreadable saved queue stays as it is; it does not hold the folder back.
                if let Err(error) = app.state::<AudioState>().0.lock().map_err(|_| "Playback unavailable")?.drop_saved_tracks(|_| false) {
                    eprintln!("[Folders] saved_queue_kept cause={}", crate::diagnostics::error_summary(&error));
                }
                Ok(())
            }
            FolderAction::Remove => remove_local_folder(app, owner, &config, folder, false),
        }
    })
}

/// A change to the folders the engine serves: nothing else is saving, the engine is
/// stopped for it and starts again afterwards, done or not.
fn with_engine_stopped(app: &AppHandle,
    change: impl FnOnce(&profile_lease::Lease) -> Result<(), String>) -> Result<(), String> {
    let transactions = app.state::<ConfigTransactionState>();
    if transactions.shutdown_requested() || transactions.shutdown_started() { return Err(folder_refusal("closing")); }
    transactions.operations.reject_active()?;
    let owner = app.state::<profile_lease::State>().lease()?;
    owner.validate()?;
    managed_save_intent::check_startup(&MpdSupervisor::sonante_config_dir())?;
    if owner.root().exists(source_retirement::PENDING)? { return Err(folder_refusal("recovery_pending")); }
    let gate = app.state::<Arc<direct_playback::Gate>>();
    // Held so that no retry starts the engine over a half-made change.
    let previous = gate.begin_audio_restart().ok_or_else(|| folder_refusal("busy"))?;
    let mut stopped = false;
    let result = (|| -> Result<(), String> {
        let _transaction = transactions.begin()?;
        {
            let state = app.state::<SupervisorState>();
            let mut supervisor = state.0.lock().map_err(|_| "supervisor unavailable")?;
            supervisor.stop()?;
            supervisor.discard_partial_library();
            supervisor.mark_unavailable(MpdUnavailableReason::StartupFailed);
            stopped = true;
        }
        FOLDER_ACTIONS.fetch_add(1, Ordering::SeqCst);
        change(&owner)?;
        app.state::<SqliteLibraryState>().forget_views();
        Ok(())
    })();
    gate.set_startup(previous);
    if stopped { start_engine_after_wait(app, true); }
    // Asked on the computer or on the phone, done or not: what the phone was told is old.
    folder_recovery::WATCH.acted();
    let _ = app.emit("local-folders-changed", ());
    result
}

/// `keep_source` takes the folder away from the engine and leaves the library's source,
/// which is about to be pointed at where the folder is now.
fn remove_local_folder(app: &AppHandle, owner: &profile_lease::Lease, config: &AppConfig, folder: &str, keep_source: bool) -> Result<(), String> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let library_dir = MpdSupervisor::library_dir();
    let library = app.state::<SqliteLibraryState>();
    let mut next = config.clone();
    next.local_folders.retain(|configured| configured != folder);
    let root = folder_recovery::recorded_root(&library_dir, folder, &next.local_folders, &folder_recovery::mounted)?;
    let source = library.folder_source(&root)?;
    let removed = folder_recovery::RemovedFolder {
        root: root.clone(), catalog_source: source,
        engine_id: folder_recovery::registered_id(&library_dir, &root)?,
        remaining: next.local_folders.iter().map(PathBuf::from).collect(),
    };
    // A saved queue that cannot be rewritten refuses the removal before anything changes.
    app.state::<AudioState>().0.lock().map_err(|_| "Playback unavailable")?.drop_saved_tracks(|_| false)?;
    let generation = format!("folder-removal-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::SeqCst));
    let staging = library_dir.with_file_name(format!("library.{generation}"));
    let publication = local_media::mirror::remove_source_offline(&library_dir, &staging, &root, &generation)?;
    if let Err(error) = persist_experimental_local_folders_config(app, config, &next) {
        if let Some(publication) = &publication { publication.rollback()?; }
        return Err(config_save_error_message(&error));
    }
    if let Some(Err(error)) = publication.map(|publication| publication.cleanup_previous()) {
        eprintln!("[Folders] previous_generation_kept cause={}", crate::diagnostics::error_summary(&error));
    }
    // Only once the folder is gone from the settings: a failed save keeps the whole queue.
    app.state::<AudioState>().0.lock().map_err(|_| "Playback unavailable")?.drop_saved_tracks(|track| !keep_source && removed.owns(track))?;
    music_sources::install(&next);
    if let Some(source_id) = source.filter(|_| !keep_source) {
        library.retire_folder_source(source_id, |path| {
            owner.validate()?;
            sqlite_initial_index::PendingRoots::retire(owner.root(), path)
        })?;
        let _ = app.state::<sqlite_artwork::SqliteArtworkState>().remove_source(source_id);
    }
    install_saved_folders_watcher(app, None, true);
    Ok(())
}

/// The setting that names the folder of a library source, if one does.
fn configured_folder(config: &AppConfig, root: &Path) -> Option<String> {
    let library = MpdSupervisor::library_dir();
    config.local_folders.iter().find(|folder| Path::new(folder.as_str()) == root || {
        let others = config.local_folders.iter().filter(|other| other != folder).cloned().collect::<Vec<_>>();
        folder_recovery::recorded_root(&library, folder, &others, &folder_recovery::mounted).is_ok_and(|path| path == root)
    }).cloned()
}

/// Takes a folder that no longer exists out of the engine's settings. `keep_source`
/// leaves the library source to be relocated; without it the source goes too.
/// False when no setting names this folder, and nothing was done.
pub(crate) fn forget_missing_folder(app: &AppHandle, root: &Path, keep_source: bool) -> Result<bool, String> {
    let config = app.state::<ConfigState>().0.lock().map_err(|_| "Config unavailable")?.clone();
    if config.first_run { return Ok(false); }
    let Some(folder) = configured_folder(&config, root) else { return Ok(false) };
    with_engine_stopped(app, |owner| remove_local_folder(app, owner, &config, &folder, keep_source))?;
    Ok(true)
}

#[tauri::command]
async fn local_folder_problems(app: AppHandle) -> Result<Vec<folder_recovery::FolderProblem>, String> {
    tauri::async_runtime::spawn_blocking(move || local_folder_problems_now(&app)).await.map_err(|_| "Folder check unavailable".to_string())?
}

#[tauri::command]
async fn local_folder_use_current(app: AppHandle, folder: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || run_local_folder_action(&app, &folder, FolderAction::UseCurrent))
        .await.map_err(|_| "Folder action unavailable".to_string())?
}

#[tauri::command]
async fn local_folder_remove(app: AppHandle, folder: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || run_local_folder_action(&app, &folder, FolderAction::Remove))
        .await.map_err(|_| "Folder action unavailable".to_string())?
}

fn spawn_engine_source_retry(app: AppHandle) {
    let spawned = std::thread::Builder::new().name("sonante-engine-source-retry".into()).spawn(move || {
        let transactions = app.state::<ConfigTransactionState>();
        let current_config = || app.state::<ConfigState>().0.lock().map(|config| config.clone()).map_err(|_| "config unavailable".to_string());
        let restored_elsewhere = std::cell::Cell::new(false);
        let folder_actions = FOLDER_ACTIONS.load(Ordering::SeqCst);
        let outcome = engine_source_retry::run(
            engine_source_retry::schedule(),
            || transactions.shutdown_requested() || transactions.shutdown_started()
                || FOLDER_ACTIONS.load(Ordering::SeqCst) != folder_actions,
            std::thread::sleep,
            || {
                let roots = current_config()?.local_folders.iter().map(PathBuf::from).collect::<Vec<_>>();
                local_media::mirror::probe_configured_roots_again(&roots).map(|_| ())
            },
            || {
                let config = current_config()?;
                if transactions.operations.busy() { return Err("another operation is using the audio".into()); }
                let state = app.state::<SupervisorState>();
                if state.0.lock().map_err(|_| "supervisor unavailable".to_string())?.observed_process_pid().is_some() {
                    // Started by a Save or by the phone, which put the queue back unless it is still pending.
                    restored_elsewhere.set(!app.state::<AudioState>().0.lock().is_ok_and(|audio| audio.startup_queue_pending()));
                    return Ok(());
                }
                let mut supervisor = state.0.lock().map_err(|_| "supervisor unavailable".to_string())?;
                // Held from before the start, because the queue is not back yet. If the phone's retry holds
                // it, that one is at it, and the next turn sees what it did.
                let gate = app.state::<Arc<direct_playback::Gate>>();
                let previous = gate.begin_audio_restart().ok_or("another start is going on")?;
                if supervisor.observed_process_pid().is_some() { gate.set_startup(previous); return Err("another start is going on".into()); }
                supervisor.start(&config).map(|_| ()).inspect_err(|error| {
                    gate.set_startup(previous);
                    if engine_source_retry::waits_for_source(error) { supervisor.mark_unavailable(MpdUnavailableReason::WaitingForSource); }
                })
            },
            |line| eprintln!("[Supervisor] {line}"),
        );
        if matches!(outcome, engine_source_retry::Outcome::Started { .. }) && !restored_elsewhere.get() {
            app.state::<Arc<direct_playback::Gate>>().set_startup(direct_playback::StartupPlayback::Restoring);
            start_engine_services(&app);
            tauri::async_runtime::spawn(complete_startup_after_ready(app.clone(), false));
        }
    });
    if spawned.is_err() { eprintln!("[Supervisor] engine_source_retry could not start"); }
}

fn should_start_mpris_for_profile(
    sqlite_mode: bool,
    config_admitted: bool,
    resume_initial: bool,
    mpd_started: bool,
    null_output_test: bool,
) -> bool {
    if null_output_test {
        return false;
    }
    if sqlite_mode {
        config_admitted && mpd_started
    } else {
        config_admitted || resume_initial
    }
}

fn should_start_scrobbling_for_profile(
    sqlite_mode: bool,
    config_admitted: bool,
    mpd_started: bool,
    null_output_test: bool,
) -> bool {
    !null_output_test && (!sqlite_mode || (config_admitted && mpd_started))
}

fn should_restore_profile_services(
    sqlite_mode: bool,
    config_admitted: bool,
    mpd_started: bool,
    null_output_test: bool,
    startup_admitted: bool,
) -> bool {
    if null_output_test {
        return false;
    }
    if sqlite_mode {
        config_admitted && mpd_started && startup_admitted
    } else {
        startup_admitted
    }
}

fn should_restore_remote_profile_services(
    sqlite_mode: bool,
    config_admitted: bool,
    null_output_test: bool,
    startup_admitted: bool,
    resume_pending: bool,
) -> bool {
    if null_output_test {
        return false;
    }
    if sqlite_mode {
        // Remote HTTP binds local interfaces and does not need a live MPD.
        // A pending profile-resume transaction still waits for its own gate.
        config_admitted && startup_admitted && !resume_pending
    } else {
        startup_admitted
    }
}

fn should_restore_after_resume(
    resume_initial: bool,
    preparation_succeeded: bool,
    mpd_ready: bool,
    config_admitted: bool,
    null_output_test: bool,
    startup_admitted: bool,
    shutdown_requested: bool,
) -> bool {
    resume_initial
        && preparation_succeeded
        && !shutdown_requested
        && should_restore_profile_services(
            true,
            config_admitted,
            mpd_ready,
            null_output_test,
            startup_admitted,
        )
}

// Keep migration failures isolated from playback and retry on later admission.
fn admit_network_preferences(app: &AppHandle) -> Result<(), String> {
    static MIGRATION: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = MIGRATION.lock().map_err(|_| "NETWORK_PREFERENCES_UNAVAILABLE")?;
    if !profile_configuration_is_admitted(app) {
        return Err("NETWORK_PROFILE_UNAVAILABLE".into());
    }
    usage_mode_migration::migrate(&MpdSupervisor::sonante_config_dir())
}

fn profile_configuration_is_admitted(app: &AppHandle) -> bool {
    app.state::<profile_lease::State>()
        .lease()
        .and_then(|owner| {
            owner.validate()?;
            managed_save_intent::check_startup(&MpdSupervisor::sonante_config_dir())?;
            AppConfig::load().map(|_| ())
        })
        .is_ok()
}

fn supervised_mpd_is_ready(app: &AppHandle) -> bool {
    let state = app.state::<SupervisorState>();
    let Ok(mut supervisor) = state.0.lock() else {
        return false;
    };
    matches!(
        supervisor.observe_health(),
        Ok(MpdProcessObservation::Running)
    ) && supervisor.observed_process_pid().is_some()
}

fn restore_profile_services_after_resume(app: &AppHandle) {
    let transactions = app.state::<ConfigTransactionState>();
    let Some(_restart_permit) = transactions.try_begin_restart() else {
        return;
    };
    let shutting_down = || transactions.shutdown_requested() || transactions.shutdown_started()
    ;
    if shutting_down() {
        return;
    }

    // The successful resume path already started MPD through MpdSupervisor.
    // Re-observe that owned child here so a scan result alone cannot authorize
    // restoring any listener or observer.
    let mpd_ready = supervised_mpd_is_ready(app);
    let config_admitted = profile_configuration_is_admitted(app);
    let null_output_test = null_output_test_mode();
    let eligible = should_restore_after_resume(
        true,
        true,
        mpd_ready,
        config_admitted,
        null_output_test,
        true,
        shutting_down(),
    );
    let state = app.state::<ProfileServiceRestoreState>();
    state.run_once_if(eligible, shutting_down(), || {
        if !shutting_down() {
            upnp_bridge::restore(app);
        }
        if !shutting_down() && should_start_mpris_for_profile(
            true, config_admitted, false, mpd_ready, null_output_test) {
            mpris::start(app.clone());
        }
        if !shutting_down()
            && should_start_scrobbling_for_profile(
                true,
                config_admitted,
                mpd_ready,
                null_output_test,
            )
        {
            scrobbling::start(app);
        }
    });
    state.run_remote_once_if(eligible, shutting_down(), || {
        if !shutting_down() {
            remote_bridge::restore(app);
        }
    });
}

#[cfg(test)]
mod setup_completion_service_tests {
    use super::{services_after_setup, PostRetryServices};

    #[test]
    fn a_completed_setup_owes_the_media_services_once_its_engine_is_ready() {
        let all = PostRetryServices { mpris: true, upnp_restore: true, scrobbling: true };
        let none = PostRetryServices { mpris: false, upnp_restore: false, scrobbling: false };
        assert_eq!(services_after_setup(true, true, false), all);
        assert_eq!(services_after_setup(false, true, false), none);
        assert_eq!(services_after_setup(true, false, false), none);
        assert_eq!(services_after_setup(true, true, true), none, "null output starts no service");
    }

    #[test]
    fn both_ways_of_finishing_setup_start_the_media_services() {
        let source = include_str!("lib.rs");
        // The Linux assistant, with a local folder or without one.
        let assistant = source.split("let confirmed_local_folders = result?;").nth(1).unwrap();
        let assistant = &assistant[..assistant.find("return Ok(config_save_operation::SaveResponse::Completed").unwrap()];
        assert!(assistant.contains("start_services_after_setup(&services_app)"));
        // Reopening with the first indexing unfinished.
        let resume = source.split("fn restore_profile_services_after_resume(").nth(1).unwrap();
        let resume = &resume[..resume.find("state.run_remote_once_if(").unwrap()];
        assert!(resume.contains("mpris::start(app.clone())"));
        assert!(resume.contains("scrobbling::start(app)"));
    }
}

#[cfg(test)]
mod profile_mpris_startup_tests {
    use super::should_start_mpris_for_profile;

    #[test]
    fn sqlite_mpris_requires_admitted_profile_and_its_supervised_mpd() {
        assert!(should_start_mpris_for_profile(true, true, false, true, false));
        assert!(!should_start_mpris_for_profile(true, false, false, true, false));
        assert!(!should_start_mpris_for_profile(true, true, false, false, false));
        assert!(!should_start_mpris_for_profile(true, true, false, true, true));
    }

    #[test]
    fn standard_profile_keeps_its_existing_managed_startup_policy() {
        assert!(should_start_mpris_for_profile(false, true, false, false, false));
        assert!(should_start_mpris_for_profile(false, false, true, false, false));
        assert!(!should_start_mpris_for_profile(false, false, false, false, false));
    }
}

#[cfg(test)]
mod profile_service_startup_tests {
    use super::{
        should_restore_profile_services, should_restore_remote_profile_services,
        should_start_scrobbling_for_profile,
    };

    #[test]
    fn sqlite_scrobbling_waits_for_valid_profile_and_private_mpd_and_never_starts_in_null_mode() {
        assert!(should_start_scrobbling_for_profile(true, true, true, false));
        assert!(!should_start_scrobbling_for_profile(true, false, true, false));
        assert!(!should_start_scrobbling_for_profile(true, true, false, false));
        assert!(!should_start_scrobbling_for_profile(true, true, true, true));
        // Preserve the original profile's actor policy outside the SQLite build.
        assert!(should_start_scrobbling_for_profile(false, false, false, false));
        assert!(!should_start_scrobbling_for_profile(false, true, true, true));
    }

    #[test]
    fn upnp_services_restore_only_after_admitted_non_null_mpd_startup() {
        assert!(should_restore_profile_services(true, true, true, false, true));
        assert!(!should_restore_profile_services(true, false, true, false, true));
        assert!(!should_restore_profile_services(true, true, false, false, true));
        assert!(!should_restore_profile_services(true, true, true, true, true));
        assert!(!should_restore_profile_services(true, true, true, false, false));
        // Preserve the original admission rule outside this SQLite profile.
        assert!(should_restore_profile_services(false, false, false, false, true));
    }

    #[test]
    fn remote_restore_needs_an_admitted_profile_but_not_a_running_mpd() {
        assert!(should_restore_remote_profile_services(true, true, false, true, false));
        assert!(!should_restore_remote_profile_services(true, false, false, true, false));
        assert!(!should_restore_remote_profile_services(true, true, true, true, false));
        assert!(!should_restore_remote_profile_services(true, true, false, false, false));
        assert!(!should_restore_remote_profile_services(true, true, false, true, true));
        // Preserve the standard-profile gate.
        assert!(should_restore_remote_profile_services(false, false, false, true, false));
    }
}

#[cfg(test)]
mod resume_profile_service_restore_tests {
    use super::{
        should_restore_after_resume, should_restore_profile_services,
        ProfileServiceRestoreState,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn ready_without_mpd_does_not_restore_but_successful_resume_restores_once() {
        let state = ProfileServiceRestoreState::default();
        let restores = AtomicUsize::new(0);

        // The existing Ready decision sees no MPD during resume_initial.
        let initial_ready = should_restore_profile_services(true, true, false, false, true);
        assert!(!initial_ready);
        assert!(!state.run_once_if(initial_ready, false, || {
            restores.fetch_add(1, Ordering::SeqCst);
        }));

        // After successful preparation, the supervised MPD is checked again.
        let resumed = should_restore_after_resume(true, true, true, true, false, true, false);
        assert!(resumed);
        assert!(state.run_once_if(resumed, false, || {
            restores.fetch_add(1, Ordering::SeqCst);
        }));
        assert!(!state.run_once_if(resumed, false, || {
            restores.fetch_add(1, Ordering::SeqCst);
        }));
        assert_eq!(restores.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn failed_resume_shutdown_invalid_profile_and_null_output_do_not_restore() {
        let state = ProfileServiceRestoreState::default();
        let restores = AtomicUsize::new(0);
        for allowed in [
            should_restore_after_resume(false, true, true, true, false, true, false),
            should_restore_after_resume(true, false, true, true, false, true, false),
            should_restore_after_resume(true, true, false, true, false, true, false),
            should_restore_after_resume(true, true, true, false, false, true, false),
            should_restore_after_resume(true, true, true, true, true, true, false),
            should_restore_after_resume(true, true, true, true, false, false, false),
            should_restore_after_resume(true, true, true, true, false, true, true),
        ] {
            assert!(!state.run_once_if(allowed, false, || {
                restores.fetch_add(1, Ordering::SeqCst);
            }));
        }
        assert_eq!(restores.load(Ordering::SeqCst), 0);

        state.begin_shutdown();
        assert!(!state.run_once_if(true, false, || {
            restores.fetch_add(1, Ordering::SeqCst);
        }));
        assert_eq!(restores.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn service_restore_uses_latest_preferences_and_respects_each_service_gate() {
        let state = ProfileServiceRestoreState::default();
        let eligible = should_restore_after_resume(true, true, true, true, false, true, false);
        let mut current = [true, true, true];
        current[1] = false; // Remote control was disabled while preparation ran.
        let started = [AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0),
        ];

        assert!(state.run_once_if(eligible, false, || {
            for (enabled, counter) in current.into_iter().zip(&started) {
                if enabled {
                    counter.fetch_add(1, Ordering::SeqCst);
                }
            }
        }));
        assert_eq!(started[0].load(Ordering::SeqCst), 1);
        assert_eq!(started[1].load(Ordering::SeqCst), 0);
        assert_eq!(started[2].load(Ordering::SeqCst), 1);
    }

    #[test]
    fn normal_ready_restore_is_once_and_does_not_require_resume_preparation() {
        let state = ProfileServiceRestoreState::default();
        let restores = AtomicUsize::new(0);
        let eligible = should_restore_profile_services(true, true, true, false, true);
        assert!(state.run_once_if(eligible, false, || {
            restores.fetch_add(1, Ordering::SeqCst);
        }));
        assert!(!state.run_once_if(eligible, false, || {
            restores.fetch_add(1, Ordering::SeqCst);
        }));
        assert_eq!(restores.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn remote_and_upnp_restore_gates_are_independent() {
        let state = ProfileServiceRestoreState::default();
        let remote_restores = AtomicUsize::new(0);
        let upnp_restores = AtomicUsize::new(0);

        assert!(state.run_remote_once_if(true, false, || {
            remote_restores.fetch_add(1, Ordering::SeqCst);
        }));
        assert!(!state.run_once_if(false, false, || {
            upnp_restores.fetch_add(1, Ordering::SeqCst);
        }));

        // MPD later becoming ready can restore UPnP without duplicating Remote.
        assert!(state.run_once_if(true, false, || {
            upnp_restores.fetch_add(1, Ordering::SeqCst);
        }));
        assert!(!state.run_remote_once_if(true, false, || {
            remote_restores.fetch_add(1, Ordering::SeqCst);
        }));
        assert_eq!(remote_restores.load(Ordering::SeqCst), 1);
        assert_eq!(upnp_restores.load(Ordering::SeqCst), 1);
    }
}

#[cfg(test)]
include!("app_tests.rs");

#[cfg(test)]
mod playback_intent_regressions {
    use super::*;
    #[test]
    fn manual_check_allows_latest_playback_but_failure_and_shutdown_reject_effects() {
        for closing in [false, true] {
            let audio = Mutex::new(audio::reliability_tests::fixture());
            let tx = ConfigTransactionState::new();
            let owner = tx.begin().unwrap();
            let session = tx.manual_check_playback.begin(&owner, tx.operations.as_ref(), &Default::default()).unwrap();
            let old = admit_or_validate_playback(&audio, &tx, None).unwrap();
            let latest = admit_or_validate_playback(&audio, &tx, None).unwrap();
            assert_eq!(finish_playback_intent(&audio, &tx, &old, |_| -> Result<(),String> { panic!("superseded effect") }).unwrap_err(), "PLAYBACK_SUPERSEDED");
            let mut applied = false;
            finish_playback_intent(&audio, &tx, &latest, |_| { applied = true; Ok(()) }).unwrap();
            assert!(applied);
            if closing { tx.request_shutdown(); } else { session.revoke(); }
            assert!(finish_playback_intent(&audio, &tx, &latest, |_| -> Result<(),String> { panic!("effect after revoke/shutdown") }).is_err());
            assert!(admit_or_validate_playback(&audio, &tx, None).is_err());
        }
    }

    #[test]
    fn delayed_backend_resolution_cannot_override_newer_local_or_playlist_or_error() {
        for resolver_failed in [false,true] {
            let audio=Mutex::new(audio::reliability_tests::fixture());
            let transactions=ConfigTransactionState::new();
            let old=admit_or_validate_playback(&audio,&transactions,None).unwrap();
            let effects=std::cell::Cell::new(0);
            let prepare=async {
                let new=admit_or_validate_playback(&audio,&transactions,None).unwrap();
                finish_playback_intent(&audio,&transactions,&new, |_| {effects.set(effects.get()+1);Ok(())}).unwrap();
                if resolver_failed {Err("old Plex resolver failure".into())} else {Ok(())}
            };
            let result=tauri::async_runtime::block_on(resolve_and_apply_playback_intent(&audio,&transactions,&old,prepare,|_,_|{effects.set(99);Ok(())},
            ));
            assert_eq!(result.unwrap_err(),"PLAYBACK_SUPERSEDED");assert_eq!(effects.get(),1);
        }
    }
    #[test]
    fn direct_volume_intervention_supersedes_delayed_local_and_plex_play_without_queue_changes() {
        for resolver_failed in [false, true] {
            let audio = Mutex::new(audio::reliability_tests::fixture());
            let transactions = ConfigTransactionState::new();
            let token = admit_or_validate_playback(&audio, &transactions, None).unwrap();
            let queue = audio.lock().unwrap().get_queue();
            let prepare = async {
                let _transaction = transactions.begin().unwrap();
                invalidate_direct_volume_playback(&audio).unwrap();
                if resolver_failed { Err("old resolver failed".into()) } else { Ok(()) }
            };
            let result = tauri::async_runtime::block_on(resolve_and_apply_playback_intent(&audio, &transactions, &token, prepare,
                |_, _| -> Result<(), String> { panic!("late playback must never run at prepared unity gain") },
            ));
            assert_eq!(result.unwrap_err(), "PLAYBACK_SUPERSEDED");
            assert_eq!(audio.lock().unwrap().get_queue(), queue);
        }
    }

    #[test]
    fn direct_volume_admission_refuses_busy_and_shutdown_instead_of_queueing_a_gesture() {
        let transactions = ConfigTransactionState::new();
        let active = transactions.begin().unwrap();
        assert!(matches!(begin_volume_transaction(&transactions), Err(ref error) if error == config_save_operation::BUSY));
        drop(active);
        assert!(begin_volume_transaction(&transactions).is_ok());
        transactions.request_shutdown();
        assert!(begin_volume_transaction(&transactions).is_err());
    }

    #[test]
    fn stale_direct_volume_dialog_does_not_cancel_a_current_playback_intent() {
        let audio = Mutex::new(audio::reliability_tests::fixture());
        let transactions = ConfigTransactionState::new();
        let play = admit_or_validate_playback(&audio, &transactions, None).unwrap();
        let session = direct_volume::Session::initialize(|command| {
            Ok(if command=="status" {vec!["state: stop".into(), "volume: 0".into()]} else {vec![]})}).unwrap();
        let context = direct_volume::Context::new(VolumeBackend::DirectEquipment, Some(session.clone()));
        assert!(admit_direct_volume_playback(&context, "stale:token", &audio).is_err());
        assert!(audio.lock().unwrap().validate_playback_intent(&play).is_ok());
        admit_direct_volume_playback(&context, &session.token(), &audio).unwrap();
        assert!(audio.lock().unwrap().validate_playback_intent(&play).is_err());
    }

    #[test]
    fn shutdown_or_configuration_invalidation_stops_prepared_effect_without_stopping_music() {
        for shutdown in [false,true] {
            let audio=Mutex::new(audio::reliability_tests::fixture());
            let transactions=ConfigTransactionState::new();
            let token=admit_or_validate_playback(&audio,&transactions,None).unwrap();
            if shutdown { transactions.request_shutdown(); } else {audio.lock().unwrap().invalidate_playback_intents();}
            assert_eq!(finish_playback_intent(&audio,&transactions,&token, |_| -> Result<(),String> {panic!("must not execute prepared effect")}).unwrap_err(),"PLAYBACK_SUPERSEDED");
        }
    }
}

#[cfg(test)]
#[test]
fn accepted_intent_keeps_error_feedback_current_after_mpd_failure() {
    let audio=Mutex::new(audio::reliability_tests::fixture());
    let transactions=ConfigTransactionState::new();
    let token=admit_or_validate_playback(&audio,&transactions,None).unwrap();
    let tracks=audio.lock().unwrap().get_queue();
    let result=finish_playback_intent(&audio,&transactions,&token, |audio| {
        audio.play_tracks(tracks,vec!["fixture.flac".into()],0)});
    assert_eq!(result.unwrap_err(),"PLAYBACK_QUEUE_UNCERTAIN");
    assert!(audio.lock().unwrap().validate_playback_intent(&token).is_ok(),"own failure must remain visible until a new intent/context");
}


#[cfg(test)]
mod local_updates_tests;

#[cfg(test)]
#[test]
fn eq_resume_new_play_caller_revokes_during_eq_queue_reservation(){
    let audio=Mutex::new(audio::reliability_tests::fixture());let tx=ConfigTransactionState::new();let watch=audio.lock().unwrap().watch_eq_transition();let _operation=tx.begin().unwrap();let _reservation=audio.lock().unwrap().capture_device_switch_queue().unwrap();
    assert!(admit_or_validate_playback(&audio,&tx,None).is_err());assert!(!watch.current());
}

#[cfg(test)]
mod explicit_incremental_check_tests {
    use super::*;
    use local_media::mirror::ManagedRefreshPlan as Plan;
    fn sources() -> std::collections::BTreeMap<String,PathBuf> {
        [("Music".into(),PathBuf::from("/fixture/music")),("Other".into(),PathBuf::from("/fixture/other")),
        ].into()
    }
    #[test]
    fn scoped_incremental_check_same_path_update_never_expands_to_other_sources() {
        assert_eq!(scoped_incremental_check_plan(Plan::Targeted {directories:vec![],changed_files:0},&sources(),Some("Music")).unwrap(),
            Plan::Targeted {directories:vec!["Music".into()],changed_files:0});
        for plan in [Plan::Full,Plan::Targeted {directories:vec!["Other/Album".into()],changed_files:1,
            },
            Plan::Targeted {directories:vec!["Musicology".into()],changed_files:1,
            },
        ] {
            assert!(scoped_incremental_check_plan(plan,&sources(),Some("Music")).is_err());
        }
        assert!(scoped_incremental_check_plan(Plan::MetadataOnly,&sources(),Some("missing")).is_err());
    }
    #[test]
    fn explicit_incremental_check_preserves_scoped_large_and_cue_updates() {
        let plan=Plan::Targeted {directories:vec!["Music/Album".into()],changed_files:40,
        };
        assert_eq!(explicit_incremental_check_plan(plan.clone(),&sources()).unwrap(),plan);
    }
    #[test]
    fn explicit_incremental_check_checks_same_path_changes_by_source() {
        assert_eq!(explicit_incremental_check_plan(Plan::Targeted {directories:vec![],changed_files:0},&sources()).unwrap(),
            Plan::Targeted {directories:vec!["Music".into(),"Other".into()],changed_files:0});
    }
    #[test]
    fn explicit_incremental_check_refuses_global_rescan_without_relabeling_it() {
        assert_eq!(explicit_incremental_check_plan(Plan::Full,&sources()).unwrap_err(),"LOCAL_INCREMENTAL_CHECK_UNCONFIRMED");
        assert_eq!(explicit_incremental_check_plan(Plan::MetadataOnly,&sources()).unwrap(),Plan::MetadataOnly);
    }
}

#[cfg(test)]
mod post_retry_services_tests {
    use super::{post_retry_services, PostRetryServices};

    // Simulated layer: pure predicate plan, no AppHandle, MPD or services.
    #[test]
    fn retry_restores_the_services_a_normal_startup_would_have_started() {
        assert_eq!(post_retry_services(true, true, true, false, false),
            PostRetryServices { mpris: true, upnp_restore: true, scrobbling: true });
        // An unadmitted profile or the null-output test gets none of them, as at startup.
        assert_eq!(post_retry_services(true, false, false, false, false),
            PostRetryServices { mpris: false, upnp_restore: false, scrobbling: false });
        assert_eq!(post_retry_services(true, true, true, false, true),
            PostRetryServices { mpris: false, upnp_restore: false, scrobbling: false });
    }
}

#[cfg(test)]
mod folder_removal_order_tests {
    #[test]
    fn the_saved_queue_is_trimmed_only_after_the_settings_are_saved() {
        let source = include_str!("lib.rs");
        let body = source.split("fn remove_local_folder(").nth(1).unwrap();
        let body = &body[..body.find("async fn local_folder_problems(").unwrap()];
        let saved = body.find("persist_experimental_local_folders_config").unwrap();
        assert!(body.find("drop_saved_tracks(|_| false)").unwrap() < saved);
        assert!(body.find("removed.owns(track)").unwrap() > saved);
    }
}

#[cfg(all(test, target_os = "linux"))]
mod refused_folders_tests {
    use super::*;

    /// Runs alone in a process with its own XDG folders; nothing when run with the other tests.
    #[test]
    fn scene() {
        let Some(root) = std::env::var_os("SONANTE_REFUSED_FOLDERS_SCENE").map(PathBuf::from) else { return };
        use std::os::unix::fs::PermissionsExt;
        let profile = MpdSupervisor::sonante_config_dir();
        assert_eq!(profile, root.join("config/sonante"));
        std::fs::create_dir_all(&profile).unwrap();
        std::fs::set_permissions(&profile, std::fs::Permissions::from_mode(0o700)).unwrap();
        let (a, b) = (root.join("A"), root.join("B"));
        for folder in [&a, &b] { std::fs::create_dir(folder).unwrap(); std::fs::write(folder.join("one.flac"), b"fixture").unwrap(); }
        let owner = profile_lease::State::new(&profile);
        owner.lease().unwrap();
        let library = MpdSupervisor::library_dir();
        let staging = profile.join("staging");
        local_media::mirror::build_filtered_staging(&staging, &library, &[a.clone(), b.clone()], "refused-folders").unwrap();
        std::fs::rename(&staging, &library).unwrap();
        let config = AppConfig { local_folders: vec![a.to_string_lossy().into(), b.to_string_lossy().into()], first_run: false, ..AppConfig::default() };
        config.save_to_path(&profile.join("config.json")).unwrap();
        let transactions = ConfigTransactionState::new();
        let mut supervisor = MpdSupervisor::new(&root.join("never-started.socket").to_string_lossy());
        let open = |supervisor: &mut MpdSupervisor| start_initial_mpd(|| Ok(supervisor), &config, &owner, &transactions).err().expect("no engine can start here");
        let away = |folder: &PathBuf| folder.with_extension("away");
        let leave = |folder: &PathBuf| std::fs::rename(folder, away(folder)).unwrap();
        let come_back = |folder: &PathBuf| std::fs::rename(away(folder), folder).unwrap();

        leave(&a); leave(&b);
        for _ in 0..2 {
            assert_eq!(open(&mut supervisor), InitialManagedGeneration::ERROR);
            assert!(supervisor.refused_every_folder(), "asking again does not lift the refusal");
        }
        assert_eq!(supervisor.start(&config).err().unwrap(), InitialManagedGeneration::ERROR, "no other start goes around it");

        // Another folder in the same place is not the registered one.
        std::fs::create_dir(&a).unwrap(); std::fs::write(a.join("other.flac"), b"other").unwrap();
        assert_eq!(open(&mut supervisor), InitialManagedGeneration::ERROR);
        assert!(supervisor.refused_every_folder());
        std::fs::remove_dir_all(&a).unwrap();

        // One is back: only that one is admitted, and the other stays in quarantine.
        come_back(&a);
        assert_ne!(open(&mut supervisor), InitialManagedGeneration::ERROR, "it gets as far as the engine, which this test does not have");
        assert!(supervisor.uses_partial_library() && !supervisor.refused_every_folder());

        // From the start again, with both back: the ordinary library, with nothing left out.
        supervisor.discard_partial_library();
        leave(&a);
        assert_eq!(open(&mut supervisor), InitialManagedGeneration::ERROR);
        come_back(&a); come_back(&b);
        assert_ne!(open(&mut supervisor), InitialManagedGeneration::ERROR);
        assert!(!supervisor.uses_partial_library());
        std::fs::write(root.join("done"), b"").unwrap();
    }

    #[test]
    fn a_managed_profile_opened_without_its_folders_is_admitted_again_only_with_the_registered_ones() {
        let root = tempfile::tempdir().unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "refused_folders_tests::scene", "--test-threads=1", "--nocapture"])
            .env("SONANTE_REFUSED_FOLDERS_SCENE", root.path())
            .env("HOME", root.path()).env("XDG_CONFIG_HOME", root.path().join("config")).env("XDG_DATA_HOME", root.path().join("data"))
            .env("XDG_CACHE_HOME", root.path().join("cache")).env("XDG_STATE_HOME", root.path().join("state"))
            // No engine can start here.
            .env("SONANTE_DEV_MPD_PATH", "/nonexistent/sonante-mpd").env_remove(installed_runtimes::QUALIFIED_DEV_RUNTIME_ROOT_ENV)
            .output().unwrap();
        assert!(output.status.success() && root.path().join("done").exists(), "{}", String::from_utf8_lossy(&output.stdout));
    }
}
