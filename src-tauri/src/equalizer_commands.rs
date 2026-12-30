//! UI/persistence and lifecycle orchestration; a saved EQ request is restored
//! only through the existing confirmed Shared-route lifecycle.
use crate::equalizer::{EquipmentCategory, EqPreset, EqualizerConfig, EqualizerStore, PresetRef};
use crate::config::CoordinatedAudioMode;
use crate::shared_dsp;
use crate::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::Arc;

#[derive(Serialize)]
pub(crate) struct Catalog {
    built_ins: Vec<EqPreset>,
    builtin_groups: Vec<crate::equalizer::BuiltinGroup>,
    builtin_aliases: std::collections::BTreeMap<String, String>,
    config: EqualizerConfig,
    revision: String,
    runtime: shared_dsp::Snapshot,
    shared: bool,
    runtime_available: bool,
    runtime_diagnostic: Option<&'static str>,
    pulse_audio: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ApplyResult {
    runtime: shared_dsp::Snapshot,
    audio_route: Option<crate::audio_route::AudioRouteProjection>,
}

struct ConfirmedRouteTransition {
    generation: u64,
    requested: crate::audio_route::AudioRoute,
    legacy_issues: Vec<crate::audio_route::LegacyRouteIssue>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EqActivationPresetError {
    Invalid,
    UnsafeHeadroom,
}

fn validate_eq_activation_preset(preset: &EqPreset) -> Result<(), EqActivationPresetError> {
    crate::equalizer::validate_v1(preset).map_err(|_| EqActivationPresetError::Invalid)?;
    shared_dsp::safety::assess(preset, 48000)
        .map_err(|_| EqActivationPresetError::UnsafeHeadroom)?;
    Ok(())
}

async fn require_eq_server_supported() -> Result<(), String> {
    let availability_started = std::time::Instant::now();
    let availability = tauri::async_runtime::spawn_blocking(shared_dsp::availability::require_supported)
        .await;
    match availability {
        Ok(Ok(())) => {
            shared_dsp::diagnostics::event("audio.server_admission", "ok", Some(availability_started.elapsed().as_millis()), serde_json::json!({"supported_server": true}));
            Ok(())
        }
        Ok(Err(error)) => {
            shared_dsp::diagnostics::event("audio.server_admission", "error", Some(availability_started.elapsed().as_millis()), serde_json::json!({"code": shared_dsp::diagnostics::failure_cause(&error)}));
            Err(error)
        }
        Err(_) => {
            shared_dsp::diagnostics::event("audio.server_admission", "error", Some(availability_started.elapsed().as_millis()), serde_json::json!({"code": "availability_worker_failed"}));
            Err("EQ_AVAILABILITY_UNCONFIRMED".into())
        }
    }
}

fn camilla_runtime_diagnostic(error: shared_dsp::Error) -> &'static str {
    match error {
        shared_dsp::Error::RuntimeMissing => "EQ_CAMILLA_RUNTIME_MISSING",
        shared_dsp::Error::RuntimeUntrusted => "EQ_CAMILLA_RUNTIME_UNTRUSTED",
        _ => "EQ_CAMILLA_RUNTIME_UNAVAILABLE",
    }
}

fn mpd_eq_runtime_diagnostic(error: &str) -> &'static str {
    if error == "EQ_MPD_RUNTIME_MISSING" {
        "EQ_MPD_RUNTIME_MISSING"
    } else {
        "EQ_MPD_RUNTIME_UNAVAILABLE"
    }
}

fn runtime_diagnostic() -> Option<&'static str> {
    if let Err(error) = shared_dsp::binary_path() {
        return Some(camilla_runtime_diagnostic(error));
    }
    crate::mpd_engine::MpdEngine::resolve_eq()
        .err()
        .map(|error| mpd_eq_runtime_diagnostic(&error))
}

fn route_failure_details(
    stage: &'static str,
    error: &str,
    output_changed: bool,
) -> serde_json::Value {
    serde_json::json!({
        "stage": stage,
        "code": shared_dsp::diagnostics::failure_cause(error),
        "output_changed": output_changed,
    })
}

fn revision(config: &EqualizerConfig) -> Result<String, String> {
    let bytes = serde_json::to_vec(config).map_err(|_| "EQ_STORE_FAILED")?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}
fn load() -> Result<(EqualizerConfig, String), String> {
    let config = EqualizerStore::default()
        .load()
        .map_err(|_| "EQ_STORE_UNAVAILABLE_PRESERVED")?;
    let version = revision(&config)?;
    Ok((config, version))
}
fn shared_config(app: &AppHandle) -> Result<AppConfig, String> {
    let config = app
        .state::<ConfigState>()
        .0
        .lock()
        .map_err(|_| "EQ_CONFIG_UNAVAILABLE")?
        .clone();
    if !crate::is_shared_output(&config) || config.first_run {
        return Err("EQ_SHARED_ONLY".into());
    }
    Ok(config)
}

fn startup_restore_allowed(
    desired: bool,
    shared_configured: bool,
    owned_mpd_running: bool,
    confirmed_shared_route: bool,
    queue_ready: bool,
    null_output_test: bool,
    eq_pipe_present: bool,
    runtime_idle: bool,
    shutdown: bool,
) -> bool {
    desired
        && shared_configured
        && owned_mpd_running
        && confirmed_shared_route
        && queue_ready
        && !null_output_test
        && !eq_pipe_present
        && runtime_idle
        && !shutdown
}

fn startup_restore_confirmed(snapshot: &shared_dsp::Snapshot) -> bool {
    snapshot.verified
        && snapshot.in_path == Some(true)
        && matches!(snapshot.phase, shared_dsp::Phase::Active | shared_dsp::Phase::Ready)
        && (snapshot.applied.is_some() || snapshot.comparison.is_some())
}

fn coordinated_startup_preference_matches(
    mode: CoordinatedAudioMode,
    app_config: &AppConfig,
    eq_enabled: bool,
) -> bool {
    match mode {
        CoordinatedAudioMode::Direct => app_config.audio_output_type == "alsa"
            && !crate::is_shared_output(app_config)
            && !eq_enabled,
        CoordinatedAudioMode::Equalizer => crate::is_shared_output(app_config) && eq_enabled,
    }
}

#[derive(Clone)]
enum PreferenceUpdate {
    SetEnabled(bool),
    RequireEnabledRevision(String),
}

fn update_preference(store: &EqualizerStore, update: &PreferenceUpdate) -> Result<(), String> {
    match update {
        PreferenceUpdate::SetEnabled(enabled) => persist_enabled_preference(store, *enabled),
        PreferenceUpdate::RequireEnabledRevision(expected) => {
            let (config, actual) = load_from_store(store)?;
            if config.enabled && &actual == expected {
                Ok(())
            } else {
                Err("EQ_STARTUP_RESTORE_SUPERSEDED".into())
            }
        }
    }
}

fn validate_preference_before_route(
    store: &EqualizerStore,
    update: &PreferenceUpdate,
) -> Result<(), String> {
    match update {
        PreferenceUpdate::SetEnabled(_) => Ok(()),
        PreferenceUpdate::RequireEnabledRevision(_) => update_preference(store, update),
    }
}

fn persist_preference_after_route(
    store: &EqualizerStore,
    update: &PreferenceUpdate,
) -> Result<(), String> {
    match update {
        PreferenceUpdate::SetEnabled(_) => update_preference(store, update),
        PreferenceUpdate::RequireEnabledRevision(_) => Ok(()),
    }
}

fn load_from_store(store: &EqualizerStore) -> Result<(EqualizerConfig, String), String> {
    let config = store
        .load()
        .map_err(|_| "EQ_STORE_UNAVAILABLE_PRESERVED")?;
    let revision = revision(&config)?;
    Ok((config, revision))
}

/// Filters the Shared EQ should run: the headphone adjustment in use, or the manual preset.
fn desired_preset(config: &EqualizerConfig) -> Result<EqPreset, crate::equalizer::EqError> {
    match crate::headphones::preset_in_use() {
        Some(preset) => Ok(preset),
        None => config.preset(&config.active_preset),
    }
}

/// After a headphone change: updates a running Shared EQ through the same path as the
/// manual equalizer. In any other mode the choice is only kept; the mode never changes here.
pub(crate) async fn apply_desired_if_active(app: AppHandle) -> Result<(), String> {
    let runtime = runtime_snapshot(&app);
    let running = runtime.in_path == Some(true) && (runtime.applied.is_some() || runtime.comparison.is_some());
    if !running || shared_config(&app).is_err() { return Ok(()); }
    let preset = tauri::async_runtime::spawn_blocking(|| load().and_then(|(config, _)| desired_preset(&config).map_err(|_| "EQ_PRESET_INVALID".into())))
        .await.map_err(|_| "EQ_STORE_UNAVAILABLE")??;
    // The engine may have lowered the level since; restoring it is a change too.
    let level = |p: Option<&shared_dsp::safety::Protection>| p.map(|p| (p.effective_preamp_db * 100.).round());
    // The same headphone filters at the level they already have are not a change.
    let same = runtime.applied.as_ref().is_some_and(|applied| applied == &preset
        || shared_dsp::safety::is_headphone(&preset) && EqPreset { preamp_db: preset.preamp_db, ..applied.clone() } == preset);
    if runtime.comparison.is_none() && same
        && level(runtime.protection.as_ref()) == level(shared_dsp::safety::assess(&preset, 48000).ok().as_ref()) { return Ok(()); }
    apply_equalizer_inner(true, Some(preset), None, PreferenceUpdate::SetEnabled(true), app).await.map(|_| ())
}

fn runtime_snapshot(app: &AppHandle) -> shared_dsp::Snapshot {
    let mut s = app.state::<shared_dsp::State>().snapshot();
    s.in_path = app
        .state::<SupervisorState>()
        .0
        .try_lock()
        .ok()
        .map(|v| v.shared_eq_pipe().is_some());
    if s.in_path == Some(true) && s.phase == shared_dsp::Phase::Off {
        s.phase = if s.error.is_some() {
            shared_dsp::Phase::Error
        } else {
            shared_dsp::Phase::Stopping
        };
    }
    s
}

#[tauri::command]
pub(crate) async fn get_equalizer(app: AppHandle) -> Result<Catalog, String> {
    let result = tauri::async_runtime::spawn_blocking(|| {
        load().map(|loaded| {
            // Availability is not activation. Hash resources and query server
            // compatibility without starting audio engines or holding locks.
            let diagnostic = runtime_diagnostic();
            let available = diagnostic.is_none();
            let pulse_audio = shared_dsp::availability::pulse_audio_in_use();
            (loaded, available, diagnostic, pulse_audio)
        })
    })
        .await
        .map_err(|_| "EQ_STORE_UNAVAILABLE")??;
    let ((config, revision), runtime_available, runtime_diagnostic, pulse_audio) = result;
    let shared = app
        .state::<ConfigState>()
        .0
        .lock()
        .map(|c| crate::is_shared_output(&c))
        .unwrap_or(false);
    Ok(Catalog {
        built_ins: crate::equalizer::catalog_built_ins(&config),
        builtin_groups: crate::equalizer::builtin_groups(&config),
        builtin_aliases: crate::equalizer::builtin_aliases(),
        config,
        revision,
        runtime: runtime_snapshot(&app),
        shared,
        runtime_available,
        runtime_diagnostic,
        pulse_audio,
    })
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Edit {
    Import { document: String, name: String },
    ImportAutoEq { document: String, name: String },
    LinkEquipment { id: Option<String>, name: String, reference: PresetRef },
    AddEquipment { id: Option<String>, name: String, category: EquipmentCategory, manufacturer: Option<String>, opra_vendor_id: Option<String>, opra_product_id: Option<String> },
    AddEquipmentPreset { id: String, reference: PresetRef, preferred: bool },
    RemoveEquipmentPreset { id: String, reference: PresetRef },
    SetPreferredEquipmentPreset { id: String, reference: Option<PresetRef> },
    UnlinkEquipment { id: String },
    Create {
        name: String,
        source: Option<PresetRef>,
        preset: Option<EqPreset>,
    },
    Rename {
        id: String,
        name: String,
    },
    Update {
        id: String,
        preset: EqPreset,
    },
    Delete {
        reference: PresetRef,
    },
    Select {
        reference: PresetRef,
    },
}
#[tauri::command]
pub(crate) async fn edit_equalizer(
    expected_revision: String,
    edit: Edit,
    app: AppHandle,
) -> Result<Catalog, String> {
    edit_equalizer_preference(app.clone(), expected_revision, edit, None).await?;
    get_equalizer(app).await
}

async fn edit_equalizer_preference(
    app: AppHandle, expected_revision: String, edit: Edit, current: Option<crate::remote::Guard>,
) -> Result<(), String> {
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let transactions = app2.state::<ConfigTransactionState>();
        let _guard = transactions.begin()?;
        if let Some(guard) = &current {
            if !guard() { return Err("REMOTE_AUDIO_CHANGED".into()); }
            managed_save_intent::check_startup(&MpdSupervisor::sonante_config_dir())?;
            crate::audio_transition_journal::AudioTransitionJournal::ensure_no_recovery_pending()?;
        }
        if matches!(&edit,Edit::Select{..}|Edit::Import{..}|Edit::Create{..}|Edit::Update{..}|Edit::Delete{..}) {
            app2.state::<AudioState>().0.lock().map_err(|_|"EQ_AUDIO_UNAVAILABLE")?.note_eq_intervention();
        }
        if let Some(current) = current {
            return crate::remote::authorized_effect(&current, || {
                edit_store(&EqualizerStore::default(), &expected_revision, edit)
            });
        }
        edit_store(&EqualizerStore::default(), &expected_revision, edit)
    })
    .await
    .map_err(|_| "EQ_STORE_WRITE_UNCONFIRMED")?
}

#[derive(Serialize)]
pub(crate) struct ImportPreview { document: String, preset: EqPreset }
#[tauri::command]
pub(crate) async fn pick_equalizer_preset() -> Result<Option<ImportPreview>,String> {
    tauri::async_runtime::spawn_blocking(|| {
        let Some(path)=rfd::FileDialog::new().add_filter("Sonante EQ JSON", &["json"]).pick_file() else {return Ok(None)};
        let document=crate::equalizer_portable::read_document(&path)?;
        let preset=crate::equalizer_portable::inspect(&document)?;
        Ok(Some(ImportPreview{document,preset}))
    }).await.map_err(|_|"EQ_IMPORT_INVALID")?
}

#[derive(Serialize)]
pub(crate) struct AutoEqImportPreview {
    document: String,
    preset: EqPreset,
    source_filter_count: usize,
    source_name: String,
}

#[tauri::command]
pub(crate) async fn pick_autoeq_preset() -> Result<Option<AutoEqImportPreview>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Parametric EQ text", &["txt"])
            .pick_file()
        else { return Ok(None) };
        let document = crate::equalizer_portable::read_document(&path)
            .map_err(|_| "EQ_AUTOEQ_IMPORT_INVALID")?;
        let imported = crate::equalizer_autoeq::parse(&document)?;
        // Return only a sanitized basename; never expose or persist the selected path.
        let source_name = path.file_name().and_then(|v| v.to_str()).unwrap_or("ParametricEQ.txt")
            .chars().filter(|c| !c.is_control()).take(120).collect::<String>();
        Ok(Some(AutoEqImportPreview {
            document,
            preset: imported.preset,
            source_filter_count: imported.source_filter_count,
            source_name,
        }))
    }).await.map_err(|_| "EQ_AUTOEQ_IMPORT_INVALID")?
}
#[tauri::command]
pub(crate) async fn export_equalizer_preset(preset: EqPreset) -> Result<bool,String> {
    tauri::async_runtime::spawn_blocking(move || {
        let document=crate::equalizer_portable::export(&preset)?;
        let Some(path)=rfd::FileDialog::new().add_filter("Sonante EQ JSON", &["json"])
            .set_file_name("preset.sonante-eq.json").save_file() else {return Ok(false)};
        crate::equalizer_portable::write_new_document(&path,&document)?;Ok(true)
    }).await.map_err(|_|"EQ_EXPORT_FAILED")?
}

fn edit_store(store: &EqualizerStore, expected_revision: &str, edit: Edit) -> Result<(), String> {
    let mut config = store.load().map_err(|_| "EQ_STORE_UNAVAILABLE_PRESERVED")?;
    let current = revision(&config)?;
    if current != expected_revision {
        return Err("EQ_STORE_CHANGED".into());
    }
    let result = match edit {
        Edit::Import { document, name } => {
            let mut value = crate::equalizer_portable::inspect(&document)?;
            let created=config.create_user_preset(&name,None).map_err(|_|"EQ_PRESET_INVALID")?;
            value.id=created.id.clone();value.name=created.name;
            config.update_user_preset(&created.id,value).map_err(|_|"EQ_PRESET_INVALID")?;
            config.set_active_preset(PresetRef::User{id:created.id})
        }
        Edit::ImportAutoEq { document, name } => {
            let mut value = crate::equalizer_autoeq::parse(&document)?.preset;
            let created = config.create_user_preset(&name, None).map_err(|_| "EQ_PRESET_INVALID")?;
            value.id = created.id.clone();
            value.name = created.name;
            // Saving an imported copy must not select it or alter activation state.
            config.update_user_preset(&created.id, value)
        }
        Edit::LinkEquipment { id, name, reference } => config.link_equipment(id,&name,reference),
        Edit::AddEquipment { id, name, category, manufacturer, opra_vendor_id, opra_product_id } => config.add_equipment(id, &name, category, manufacturer, opra_vendor_id, opra_product_id).map(|_| ()),
        Edit::AddEquipmentPreset { id, reference, preferred } => config.add_equipment_preset(&id, reference, preferred),
        Edit::RemoveEquipmentPreset { id, reference } => config.remove_equipment_preset(&id, &reference),
        Edit::SetPreferredEquipmentPreset { id, reference } => config.set_preferred_equipment_preset(&id, reference),
        Edit::UnlinkEquipment { id } => config.unlink_equipment(&id),
        Edit::Create {
            name,
            source,
            preset,
        } => {
            let created = config
                .create_user_preset(&name, source.as_ref())
                .map_err(|_| "EQ_PRESET_INVALID")?;
            if let Some(mut value) = preset {
                value.id = created.id.clone();
                value.name = created.name;
                config
                    .update_user_preset(&created.id, value)
                    .map_err(|_| "EQ_PRESET_INVALID")?;
            }
            config.set_active_preset(PresetRef::User { id: created.id })
        }
        Edit::Rename { id, name } => config.rename_user_preset(&id, &name),
        Edit::Update { id, preset } => config.update_user_preset(&id, preset),
        Edit::Delete { reference } => config.delete_preset(&reference),
        Edit::Select { reference } => config.set_active_preset(reference),
    };
    for p in &config.user_presets {
        crate::equalizer::validate_v1(p).map_err(|_| "EQ_PRESET_INVALID")?;
    }
    result.map_err(|_| "EQ_PRESET_INVALID")?;
    store
        .save(&config)
        .map_err(|_| "EQ_STORE_WRITE_UNCONFIRMED".to_string())
}

fn persist_enabled_preference(store: &EqualizerStore, enabled: bool) -> Result<(), String> {
    let mut config = store.load().map_err(|_| "EQ_STORE_UNAVAILABLE_PRESERVED")?;
    config.set_enabled(enabled).map_err(|_| "EQ_PRESET_INVALID")?;
    store
        .save(&config)
        .map_err(|_| "EQ_STORE_WRITE_UNCONFIRMED".to_string())
}

#[derive(Clone, Copy)]
struct DspFailureEvent {
    session_generation: u64,
    error: shared_dsp::Error,
}

fn dispatch_failure_if_current(
    event: DspFailureEvent,
    current_session: bool,
    runtime: &shared_dsp::Snapshot,
    shutdown_requested: bool,
    config: &AppConfig,
    transition: Option<&config_save_operation::AudioTransitionSnapshot>,
    observation: &supervisor::AudioRouteObservation,
    action: impl FnOnce(shared_dsp::Error),
) -> bool {
    if !current_session
        || shutdown_requested
        || runtime.phase != shared_dsp::Phase::Error
        || runtime.error != Some(event.error)
        || config.first_run
        || !crate::is_shared_output(config)
        || observation.null_output_test
        || observation.operation != crate::audio_route::RouteOperationState::Stable
        || !observation.eq_pipe_configured
    {
        return false;
    }
    let (Some(transition), Ok(requested), Ok(applied)) = (
        transition,
        crate::configured_audio_route(config, crate::audio_route::AudioProcessing::Equalizer),
        crate::configured_audio_route(config, crate::audio_route::AudioProcessing::Off),
    ) else {
        return false;
    };
    if transition.state != crate::audio_route::RouteOperationState::Stable
        || transition.kind != config_save_operation::AudioTransitionKind::Equalizer
        || transition.requested != requested
        || observation.applied.as_ref() != Some(&applied)
    {
        return false;
    }
    action(event.error);
    true
}

fn failure_callback(app: &AppHandle) -> shared_dsp::FailureCallback {
    let app = app.clone();
    Arc::new(move |session_generation, error| {
        let event = DspFailureEvent { session_generation, error };
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            shared_dsp::diagnostics::event("dsp.failure_callback", "started", Some(0), serde_json::json!({"error": event.error, "session_generation": event.session_generation}));
            let tx = app.state::<ConfigTransactionState>();
            loop {
                if tx.shutdown_requested() {
                    shared_dsp::diagnostics::event("dsp.failure_callback", "cancelled", None, serde_json::json!({"reason": "shutdown"}));
                    return;
                }
                match tx.operations.try_begin_background() {
                    Err(config_save_operation::BackgroundAdmission::Busy) => {
                        let _ = tauri::async_runtime::spawn_blocking(|| {
                            std::thread::sleep(Duration::from_secs(1))
                        })
                        .await;
                    }
                    Err(config_save_operation::BackgroundAdmission::Blocked) => {
                        if tx.operations.pending_dsp().is_some_and(|p|p.identity().session==Some(event.session_generation)){
                            let worker=app.clone();
                            let _=tauri::async_runtime::spawn_blocking(move||recover_pending_dsp_inner(&worker,None,Some(event))).await;
                        }
                        shared_dsp::diagnostics::event("dsp.failure_callback", "blocked", None, serde_json::json!({"reason": "background_admission_blocked"}));
                        return;
                    }
                    Ok(mut guard) => {
                        // Admission serializes route changes. Revalidate the
                        // originating DSP generation and applied Shared+EQ
                        // route only after that admission is held.
                        if tx.shutdown_requested() {
                            return;
                        }
                        let dsp = app.state::<shared_dsp::State>();
                        let runtime = dsp.snapshot();
                        let current_session = dsp.is_current_session(event.session_generation);
                        let config = match shared_config(&app) {
                            Ok(config) => config,
                            Err(_) => {
                                shared_dsp::diagnostics::event("dsp.failure_callback", "stale", None, serde_json::json!({"reason": "profile_config_unavailable"}));
                                return;
                            }
                        };
                        let transition = tx.audio_transition_snapshot();
                        let observation = match app.state::<SupervisorState>().0.lock() {
                            Ok(supervisor) => supervisor.audio_route_observation(),
                            Err(_) => {
                                shared_dsp::diagnostics::event("dsp.failure_callback", "stale", None, serde_json::json!({"reason": "route_observation_unavailable"}));
                                return;
                            }
                        };
                        let mut accepted_error = None;
                        if !dispatch_failure_if_current(
                            event,
                            current_session,
                            &runtime,
                            tx.shutdown_requested(),
                            &config,
                            transition.as_ref(),
                            &observation,
                            |failure| accepted_error = Some(failure),
                        ) {
                            shared_dsp::diagnostics::event("dsp.failure_callback", "stale", None, serde_json::json!({"reason": "session_or_route_changed", "session_generation": event.session_generation}));
                            return;
                        }
                        let Some(error) = accepted_error else { return; };
                        let requested = match crate::configured_audio_route(
                            &config,
                            crate::audio_route::AudioProcessing::Off,
                        ) {
                            Ok(route) => route,
                            Err(_) => return,
                        };
                        let generation = match guard.begin_audio_transition(
                            requested,
                            config_save_operation::AudioTransitionKind::Equalizer,
                        ) {
                            Ok(generation) => generation,
                            Err(_) => {
                                shared_dsp::diagnostics::event("dsp.failure_bypass", "error", None, serde_json::json!({"code": "route_admission_failed"}));
                                return;
                            }
                        };
                        let route = tx.operations.audio_transition_handle(generation);
                        let result = set_route_admitted(&app, None, false, route.clone()).await;
                        if result.is_ok() { route.confirm(); } else { route.fail(); }
                        if result.is_err() {
                            shared_dsp::diagnostics::event("dsp.failure_bypass", "error", None, serde_json::json!({"code": result.as_ref().err().map(|error| shared_dsp::diagnostics::failure_cause(error))}));
                            eprintln!("[Equalizer] fallback=unconfirmed");
                        } else {
                            shared_dsp::diagnostics::event("dsp.failure_bypass", "ok", None, serde_json::json!({}));
                        }
                        // Do not let shutdown work resurrect a stale failure
                        // after the route fallback has completed.
                        if !tx.shutdown_requested() {
                            dsp.record_failure(error);
                        }
                        return;
                    }
                }
            }
        });
    })
}

#[tauri::command]
pub(crate) async fn apply_equalizer(
    enabled: bool,
    preset: Option<EqPreset>,
    bypass_expected: Option<EqPreset>,
    app: AppHandle,
) -> Result<ApplyResult, String> {
    let mut attempt = shared_dsp::diagnostics::Attempt::begin();
    let initial = app.state::<shared_dsp::State>().snapshot();
    let selected_mode = app
        .state::<ConfigState>()
        .0
        .lock()
        .map(|config| {
            if crate::is_shared_output(&config) {
                "shared"
            } else if config.audio_output_type == "alsa" {
                "direct"
            } else {
                "other"
            }
        })
        .unwrap_or("configuration_unavailable");
    attempt.event(
        "tauri.command",
        "started",
        Some(0),
        serde_json::json!({
            "enabled": enabled,
            "preset_present": preset.is_some(),
            "selected_output_mode": selected_mode,
            "initial_phase": initial.phase,
            "initial_dsp_verified": initial.verified,
            "initial_preset_present": initial.applied.is_some(),
            "initial_error": initial.error,
        }),
    );
    if shared_dsp::diagnostics::is_enabled() && enabled {
        let validation_started = std::time::Instant::now();
        let diagnostic = runtime_diagnostic();
        attempt.event(
            "runtime.validation",
            if diagnostic.is_none() { "ok" } else { "error" },
            Some(validation_started.elapsed().as_millis()),
            serde_json::json!({
                "code": diagnostic.map(shared_dsp::diagnostics::failure_cause),
                "process_readiness_confirmed": false,
            }),
        );
    }
    let manual = preset.clone().filter(|_| enabled);
    let result = apply_equalizer_inner(
        enabled,
        preset,
        bypass_expected,
        PreferenceUpdate::SetEnabled(enabled),
        app.clone(),
    )
    .await;
    let code = result
        .as_ref()
        .err()
        .map(|error| shared_dsp::diagnostics::failure_cause(error));
    if let Err(error) = &result {
        attempt.failed(
            if enabled { "equalizer" } else { "shared" }, error,
            Some(&app.state::<shared_dsp::State>().snapshot()),
        );
    }
    attempt.finish(if result.is_ok() { "ok" } else { "error" }, code.as_deref().unwrap_or("confirmed"));
    if let (Ok(_), Some(preset)) = (&result, manual) {
        let _ = tauri::async_runtime::spawn_blocking(move || crate::headphones::manual_preset_applied(&preset)).await;
    }
    result
}

fn apply_hot_preset(
    app: &AppHandle,
    transaction: &config_save_operation::Transaction<'_>,
    preset: EqPreset,
) -> Result<(), String> {
    app.state::<shared_dsp::State>()
        .for_transaction(transaction).apply(preset)
        .map_err(|error| error.to_string())
}

async fn apply_equalizer_inner(
    enabled: bool,
    preset: Option<EqPreset>,
    bypass_expected: Option<EqPreset>,
    preference: PreferenceUpdate,
    app: AppHandle,
) -> Result<ApplyResult, String> {
    if !enabled && app.state::<ConfigTransactionState>().operations.pending_dsp().is_some(){
        let worker=app.clone();
        tauri::async_runtime::spawn_blocking(move||recover_pending_dsp(&worker,None)).await.map_err(|_|"EQ_RECOVERY_UNCONFIRMED")??;
        return Err("EQ_PENDING_RECOVERED_PAUSED".into());
    }
    if enabled {
        // Recheck the live server; a catalog observation is not authorization
        // to activate after the system audio server changes. Bypass stays usable.
        require_eq_server_supported().await?;
    }
    app.state::<AudioState>().0.lock().map_err(|_|"EQ_AUDIO_UNAVAILABLE")?.note_eq_intervention();
    if enabled {
        let preflight_started = std::time::Instant::now();
        shared_dsp::diagnostics::event("activation.preflight", "started", None, serde_json::json!({"stage": "shared_route_and_preset"}));
        if let Err(error) = shared_config(&app) {
            shared_dsp::diagnostics::event("activation.preflight", "error", Some(preflight_started.elapsed().as_millis()), serde_json::json!({"stage": "shared_route_and_preset", "code": shared_dsp::diagnostics::failure_cause(&error)}));
            return Err(error);
        }
        let preset = preset.as_ref().ok_or("EQ_PRESET_REQUIRED")?;
        if let Err(error) = validate_eq_activation_preset(preset) {
            let (stage, diagnostic, public_error) = match error {
                EqActivationPresetError::Invalid => ("preset_validation", "preset_invalid", "EQ_PRESET_INVALID"),
                EqActivationPresetError::UnsafeHeadroom => ("headroom_validation", "headroom_rejected", "EQ_UNSAFE_HEADROOM"),
            };
            shared_dsp::diagnostics::event("activation.preflight", "error", Some(preflight_started.elapsed().as_millis()), serde_json::json!({"stage": stage, "code": diagnostic}));
            return Err(public_error.into());
        }
        shared_dsp::diagnostics::event("activation.preflight", "ok", Some(preflight_started.elapsed().as_millis()), serde_json::json!({"stage": "shared_route_and_preset"}));
    } else {
        let current = app.state::<shared_dsp::State>().snapshot();
        confirm_level_return(&current, bypass_expected.as_ref())?;
    }

    let confirmed_transition = if enabled {
        let preset = preset.ok_or("EQ_PRESET_REQUIRED")?;
        let state=app.state::<shared_dsp::State>().snapshot();
        if (state.applied.is_some()||state.comparison.is_some())
            && app
                .state::<SupervisorState>()
                .0
                .lock()
                .map_err(|_| "EQ_SUPERVISOR_UNAVAILABLE")?
                .shared_eq_pipe()
                .is_some()
        {
            let worker = app.clone();
            let preference = preference.clone();
            tauri::async_runtime::spawn_blocking(move || {
                let tx = worker.state::<ConfigTransactionState>();
                let _guard = tx.begin()?;
                update_preference(&EqualizerStore::default(), &preference)?;
                shared_config(&worker)?;
                apply_hot_preset(&worker, &_guard, preset)
            })
            .await
            .map_err(|_| "EQ_APPLY_FAILED")??;
            None
        } else {
            Some(set_route(&app, Some(preset), None, preference).await?)
        }
    } else {
        Some(set_route(&app, None, bypass_expected, preference).await?)
    };
    let runtime = runtime_snapshot(&app);
    let audio_route = confirmed_transition
        .and_then(|transition| confirmed_route_projection(&app, transition, &runtime));
    Ok(ApplyResult { runtime, audio_route })
}

/// One-shot startup restoration, invoked only after the already-owned MPD and
/// its cached queue have completed startup restoration. It never starts a
/// playback request or creates another supervisor.
pub(crate) async fn restore_desired_on_startup(app: AppHandle) -> bool {
    let loaded = tauri::async_runtime::spawn_blocking(load).await;
    let (config, saved_revision) = match loaded {
        Ok(Ok(value)) => value,
        Ok(Err(code)) => {
            shared_dsp::diagnostics::event("eq.startup_restore", "unavailable", None, serde_json::json!({"code": code}));
            return false;
        }
        Err(_) => {
            shared_dsp::diagnostics::event("eq.startup_restore", "unavailable", None, serde_json::json!({"code": "EQ_STORE_UNAVAILABLE"}));
            return false;
        }
    };
    let audio_config = match app.state::<ConfigState>().0.lock() {
        Ok(value) => value.clone(),
        Err(_) => {
            app.state::<shared_dsp::State>().record_failure(shared_dsp::Error::ControlFailed);
            return false;
        }
    };
    if let Some(mode) = audio_config.coordinated_audio_mode {
        if coordinated_startup_preference_matches(mode, &audio_config, config.enabled) {
            match mode {
                CoordinatedAudioMode::Direct => {
                    let route_confirmed = confirmed_mode_source(&app)
                        .is_ok_and(|(route, _, _)| current_mode(&route) == Some(CoordinatedAudioMode::Direct));
                    let dsp = runtime_snapshot(&app);
                    let dsp_off = dsp.phase == shared_dsp::Phase::Off
                        && dsp.applied.is_none() && dsp.comparison.is_none();
                    if route_confirmed && dsp_off {
                        shared_dsp::diagnostics::event("audio_mode.startup_restore", "confirmed", None,
                            serde_json::json!({"mode": "direct"}));
                    } else {
                        shared_dsp::diagnostics::event("audio_mode.startup_restore", "unconfirmed", None,
                            serde_json::json!({"mode": "direct"}));
                    }
                    return route_confirmed && dsp_off;
                }
                CoordinatedAudioMode::Equalizer => {
                    if app.state::<ConfigTransactionState>().shutdown_requested() { return false; }
                    shared_dsp::diagnostics::event("audio_mode.startup_restore", "started", None,
                        serde_json::json!({"mode": "equalizer"}));
                    return match coordinate_audio_mode(app.clone(), CoordinatedAudioMode::Equalizer, None).await {
                        Ok(()) => {
                            shared_dsp::diagnostics::event("audio_mode.startup_restore", "confirmed", None,
                                serde_json::json!({"mode": "equalizer", "playback_started": false}));
                            true
                        }
                        Err(error) => {
                            shared_dsp::diagnostics::event("audio_mode.startup_restore", "error", None,
                                serde_json::json!({"mode": "equalizer", "code": shared_dsp::diagnostics::failure_cause(&error)}));
                            false
                        }
                    };
                }
            }
        }
        // A later explicit route or EQ preference supersedes the stored mode.
        // Continue through the legacy restore contract below.
        shared_dsp::diagnostics::event("audio_mode.startup_restore", "superseded", None,
            serde_json::json!({"legacy_restore_preserved": true}));
    }

    if !config.enabled {
        if audio_config.coordinated_audio_mode == Some(CoordinatedAudioMode::Equalizer)
            && confirmed_mode_source(&app).is_ok_and(|(route, _, _)| {
                route.access == crate::audio_route::AudioAccess::Shared
                    && route.processing == crate::audio_route::AudioProcessing::Off
            })
        {
            app.state::<Arc<crate::direct_playback::Gate>>().set_eq_restore_required(false);
        }
        shared_dsp::diagnostics::event("eq.startup_restore", "disabled", None, serde_json::json!({}));
        return startup_bypass_confirmed(&app, &audio_config);
    }

    let shared_configured = app.state::<ConfigState>().0.lock()
        .map(|value| !value.first_run && crate::is_shared_output(&value))
        .unwrap_or(false);
    if !shared_configured {
        // Direct is a supported user choice. Keep the desired preference for a
        // later Shared session, but do not touch its device or claim EQ active.
        shared_dsp::diagnostics::event("eq.startup_restore", "deferred", None, serde_json::json!({"reason": "shared_route_required"}));
        return startup_bypass_confirmed(&app, &audio_config);
    }

    let (owned_mpd_running, confirmed_shared_route, null_output_test, eq_pipe_present) = {
        let supervisor_state = app.state::<SupervisorState>();
        let mut supervisor = match supervisor_state.0.lock() {
            Ok(value) => value,
            Err(_) => {
                app.state::<shared_dsp::State>().record_failure(shared_dsp::Error::ControlFailed);
                return false;
            }
        };
        let running = matches!(supervisor.observe_health(), Ok(MpdProcessObservation::Running))
            && supervisor.observed_process_pid().is_some();
        let route = supervisor.audio_route_observation();
        let shared = route.applied.as_ref().is_some_and(|route| {
            route.access == crate::audio_route::AudioAccess::Shared
                && route.processing == crate::audio_route::AudioProcessing::Off
        });
        (running, shared, route.null_output_test, route.eq_pipe_configured)
    };
    let queue_ready = app.state::<AudioState>().0.lock()
        .map(|audio| audio.ensure_startup_queue_ready().is_ok())
        .unwrap_or(false);
    let current = runtime_snapshot(&app);
    let runtime_active = startup_restore_confirmed(&current);
    let runtime_idle = current.phase == shared_dsp::Phase::Off
        && current.applied.is_none()
        && current.comparison.is_none();
    let shutdown = app.state::<ConfigTransactionState>().shutdown_requested();
    if !startup_restore_allowed(
        config.enabled,
        shared_configured,
        owned_mpd_running,
        confirmed_shared_route,
        queue_ready,
        null_output_test,
        eq_pipe_present || runtime_active,
        runtime_idle,
        shutdown,
    ) {
        shared_dsp::diagnostics::event(
            "eq.startup_restore",
            "deferred",
            None,
            serde_json::json!({
                "owned_mpd_running": owned_mpd_running,
                "confirmed_shared_route": confirmed_shared_route,
                "queue_ready": queue_ready,
                "null_output_test": null_output_test,
                "existing_eq_pipe": eq_pipe_present,
                "runtime_idle": runtime_idle,
                "shutdown": shutdown,
            }),
        );
        if !shutdown && (!owned_mpd_running || !confirmed_shared_route || !queue_ready || eq_pipe_present) {
            app.state::<shared_dsp::State>().record_failure(shared_dsp::Error::ControlFailed);
        }
        return !shutdown && runtime_active && confirmed_mode_source(&app)
            .is_ok_and(|(route, _, _)| route.processing == crate::audio_route::AudioProcessing::Equalizer);
    }

    let preset = match desired_preset(&config) {
        Ok(value) => value,
        Err(_) => {
            app.state::<shared_dsp::State>().record_failure(shared_dsp::Error::ApplyFailed);
            return false;
        }
    };
    if crate::equalizer::validate_v1(&preset).is_err()
        || shared_dsp::safety::assess(&preset, 48000).is_err()
    {
        app.state::<shared_dsp::State>().record_failure(shared_dsp::Error::ApplyFailed);
        return false;
    }
    if !app.state::<shared_dsp::State>().begin_restore() {
        return false;
    }

    let mut attempt = shared_dsp::diagnostics::Attempt::begin();
    shared_dsp::diagnostics::event("eq.startup_restore", "started", None, serde_json::json!({"preset_present": true}));
    let restored = apply_equalizer_inner(
        true,
        Some(preset),
        None,
        PreferenceUpdate::RequireEnabledRevision(saved_revision),
        app.clone(),
    )
    .await;
    if let Err(error) = restored.as_ref().map_err(String::as_str) {
        if error != "EQ_STARTUP_RESTORE_SUPERSEDED" {
            attempt.failed("equalizer", error, Some(&app.state::<shared_dsp::State>().snapshot()));
        }
    }
    attempt.finish(if restored.is_ok() { "ok" } else { "error" }, "startup_restore");
    match restored {
        Ok(result) if startup_restore_confirmed(&result.runtime) => {
            shared_dsp::diagnostics::event("eq.startup_restore", "confirmed", None, serde_json::json!({"revision": result.runtime.revision}));
            true
        }
        Ok(_) => {
            shared_dsp::diagnostics::event("eq.startup_restore", "unconfirmed", None, serde_json::json!({"code": "EQ_RUNTIME_UNCONFIRMED"}));
            app.state::<shared_dsp::State>().record_failure(shared_dsp::Error::ControlFailed);
            false
        }
        Err(error) if error == "EQ_STARTUP_RESTORE_SUPERSEDED" => {
            shared_dsp::diagnostics::event("eq.startup_restore", "cancelled", None, serde_json::json!({"reason": "preference_changed"}));
            app.state::<shared_dsp::State>().cancel_restore();
            false
        }
        Err(error) => {
            shared_dsp::diagnostics::event("eq.startup_restore", "error", None, serde_json::json!({"code": shared_dsp::diagnostics::failure_cause(&error)}));
            app.state::<shared_dsp::State>().record_failure(shared_dsp::Error::ControlFailed);
            false
        }
    }
}

fn startup_bypass_confirmed(app: &AppHandle, config: &AppConfig) -> bool {
    let expected = crate::configured_audio_route(config, crate::audio_route::AudioProcessing::Off);
    expected.is_ok_and(|expected| confirmed_mode_source(app)
        .is_ok_and(|(route, _, _)| route == expected))
}

/// Live DSP configuration only; never calls a queue, playback or output-switch method.
#[tauri::command]
pub(crate) async fn compare_equalizer(action:shared_dsp::comparison::Action,token:Option<String>,expected:Option<EqPreset>,app:AppHandle)->Result<shared_dsp::Snapshot,String>{
    let worker=app.clone();
    tauri::async_runtime::spawn_blocking(move||{
        let tx=worker.state::<ConfigTransactionState>();
        if action==shared_dsp::comparison::Action::Finish && tx.operations.pending_dsp().is_some(){
            recover_pending_dsp(&worker,Some(token.as_deref().ok_or("EQ_COMPARISON_STALE")?))?;
            return Err("EQ_PENDING_RECOVERED_PAUSED".into());
        }
        if action!=shared_dsp::comparison::Action::Finish{shared_dsp::availability::require_supported()?;}
        let _guard=if action==shared_dsp::comparison::Action::Finish{tx.operations.begin_dsp_finish()?}else{tx.begin()?};
        shared_config(&worker)?;
        if worker.state::<SupervisorState>().0.lock().map_err(|_|"EQ_SUPERVISOR_UNAVAILABLE")?.shared_eq_pipe().is_none(){return Err("EQ_COMPARISON_UNAVAILABLE".into())}
        compare_hot_preset(&worker, &_guard, action, token, expected, None)
    }).await.map_err(|_|"EQ_COMPARISON_UNCONFIRMED")??;
    Ok(runtime_snapshot(&app))
}

/// Temporary filters for a headphone test. Needs a running Shared EQ; the mode never changes.
pub(crate) fn headphone_trial(app: &AppHandle, action: shared_dsp::trial::Action) -> Result<shared_dsp::trial::Reply, String> {
    let transactions = app.state::<ConfigTransactionState>();
    let transaction = if matches!(action, shared_dsp::trial::Action::Finish { .. }) { transactions.operations.begin_dsp_finish()? } else { transactions.begin()? };
    shared_config(app).map_err(|_| "HEADPHONES_TRIAL_NOT_SHARED")?;
    if app.state::<SupervisorState>().0.lock().map_err(|_| "EQ_SUPERVISOR_UNAVAILABLE")?.shared_eq_pipe().is_none() { return Err("HEADPHONES_TRIAL_NOT_SHARED".into()); }
    app.state::<shared_dsp::State>().for_transaction(&transaction).trial(action).map_err(|error| match error {
        shared_dsp::Error::TrialEnded => "HEADPHONES_TRIAL_ENDED".into(),
        shared_dsp::Error::TrialNotPlaying => "HEADPHONES_TRIAL_NOT_PLAYING".into(),
        error => error.to_string(),
    })
}

fn compare_hot_preset(
    app: &AppHandle,
    transaction: &config_save_operation::Transaction<'_>,
    action: shared_dsp::comparison::Action,
    token: Option<String>,
    expected: Option<EqPreset>,
    current: Option<&crate::remote::Guard>,
) -> Result<(), String> {
    let watch = app.state::<AudioState>().0.lock()
        .map_err(|_| "EQ_AUDIO_UNAVAILABLE")?.watch_eq_transition();
    let effect = || {
        app.state::<shared_dsp::State>().for_transaction(transaction)
            .compare(action, token, expected, Some(watch))
            .map(|_| ())
            .map_err(|error| error.to_string())
    };
    match current {
        Some(current) => crate::remote::authorized_effect(current, effect),
        None => effect(),
    }
}

fn confirm_level_return(
    current: &shared_dsp::Snapshot,
    expected: Option<&EqPreset>,
) -> Result<(), String> {
    // Shared protection always introduces at least the resampler reserve.
    // Removing it must be an explicit acknowledgement bound to THIS profile,
    // not a stale/global boolean. Automatic error fallback stays paused.
    if current
        .applied
        .as_ref()
        .or_else(||current.comparison.as_ref().map(|c|&c.source))
        .is_some_and(|p| Some(p) != expected)
    {
        return Err("EQ_BYPASS_LEVEL_RETURN_CONFIRMATION_REQUIRED".into());
    }
    Ok(())
}

async fn set_route(
    app: &AppHandle,
    preset: Option<EqPreset>,
    bypass_expected: Option<EqPreset>,
    preference: PreferenceUpdate,
) -> Result<ConfirmedRouteTransition, String> {
    let transactions = app.state::<ConfigTransactionState>();
    let current = app.state::<shared_dsp::State>().snapshot();
    if preset.is_none() {
        confirm_level_return(&current, bypass_expected.as_ref())?;
    }
    let config = shared_config(app)?;
    let processing = if preset.is_some() {
        crate::audio_route::AudioProcessing::Equalizer
    } else {
        crate::audio_route::AudioProcessing::Off
    };
    let requested_mode = if preset.is_some() { "shared_eq" } else { "shared" };
    let requested = crate::configured_audio_route(&config, processing)?;
    let confirmed_route = requested.clone();
    let legacy_issues = crate::audio_route::interpret_legacy_route(
        &config.audio_output_type,
        &config.alsa_device,
    ).issues;
    // Serialize the preference update/check with the route operation. Startup
    // restoration uses a revision check here so a late restore cannot override
    // a newer explicit disable.
    let store = EqualizerStore::default();
    shared_dsp::diagnostics::event("route.transition_admission", "started", None, serde_json::json!({"requested_mode": requested_mode}));
    let transition = transactions.begin_audio_transition(
        requested,
        crate::config_save_operation::AudioTransitionKind::Equalizer,
        || validate_preference_before_route(&store, &preference),
    );
    let (_route_transaction, route) = match transition {
        Ok(value) => {
            shared_dsp::diagnostics::event("route.transition_admission", "ok", None, serde_json::json!({"requested_mode": requested_mode}));
            value
        }
        Err(error) => {
            shared_dsp::diagnostics::event("route.transition_admission", "error", None, serde_json::json!({"requested_mode": requested_mode, "code": shared_dsp::diagnostics::failure_cause(&error)}));
            return Err(error);
        }
    };
    let generation = route.generation();
    // A failed DSP cleanup is not a healthy transition eligible for autoplay.
    let may_resume = preset.is_some() || (current.verified && (current.applied.is_some()||current.comparison.is_some()));
    let result = set_route_admitted(app, preset, may_resume, route.clone()).await;
    if let Err(error) = result {
        // Preflight failures are known failures. Once output mutation begins,
        // switch_output marks the operation uncertain and resolves it only
        // after a verified rollback or a successful transition.
        route.fail();
        shared_dsp::diagnostics::event("route.confirmation", "failed_or_uncertain", None, serde_json::json!({"requested_mode": requested_mode}));
        return Err(error);
    }
    route.confirm();
    shared_dsp::diagnostics::event("route.confirmation", "confirmed", None, serde_json::json!({"requested_mode": requested_mode}));
    match persist_preference_after_route(&store, &preference) {
        Ok(()) => {
            if matches!(preference, PreferenceUpdate::SetEnabled(false)) {
                persist_confirmed_shared_preference(app);
            }
            let enabled = match &preference {
                PreferenceUpdate::SetEnabled(value) => Some(*value),
                _ => None,
            };
            shared_dsp::diagnostics::event(
                "preference.persist",
                "confirmed",
                None,
                serde_json::json!({"enabled": enabled}),
            );
            Ok(ConfirmedRouteTransition {
                generation,
                requested: confirmed_route,
                legacy_issues,
            })
        }
        Err(error) => {
            shared_dsp::diagnostics::event(
                "preference.persist",
                "error",
                None,
                serde_json::json!({"code": shared_dsp::diagnostics::failure_cause(&error)}),
            );
            Err(error)
        }
    }
}

/// Shared is encoded in config.json as the absence of a coordinated preference
/// (`coordinated_audio_mode` omitted or null). A new persisted value would make
/// 0.8.5 refuse to load the profile, so Shared stays additive-compatible. A
/// confirmed Shared route must therefore not leave a stale Equalizer/Direct
/// preference behind. Returns the reconciled config only when a change is needed.
fn reconcile_confirmed_shared_preference(config: &AppConfig) -> Option<AppConfig> {
    if config.coordinated_audio_mode.is_none() || !crate::is_shared_output(config) {
        return None;
    }
    let mut reconciled = config.clone();
    reconciled.coordinated_audio_mode = None;
    Some(reconciled)
}

/// Runs while the route admission guard is still held, so no Save or other
/// route operation can interleave. A failure is benign: startup already treats
/// an Equalizer preference with EQ disabled as superseded and never enables EQ.
fn persist_confirmed_shared_preference(app: &AppHandle) {
    let state = app.state::<ConfigState>();
    let Ok(mut config) = state.0.lock() else { return };
    let Some(reconciled) = reconcile_confirmed_shared_preference(&config) else { return };
    match reconciled.save() {
        Ok(()) => {
            *config = reconciled;
            shared_dsp::diagnostics::event("audio_mode.shared_preference", "confirmed", None, serde_json::json!({}));
        }
        Err(_) => shared_dsp::diagnostics::event("audio_mode.shared_preference", "error", None, serde_json::json!({"code": "AUDIO_MODE_PREFERENCE_NOT_PERSISTED"})),
    }
}

fn confirmed_route_projection(
    app: &AppHandle,
    transition: ConfirmedRouteTransition,
    runtime: &shared_dsp::Snapshot,
) -> Option<crate::audio_route::AudioRouteProjection> {
    let current = app
        .state::<ConfigTransactionState>()
        .audio_transition_snapshot()?;
    if current.generation != transition.generation
        || current.state != crate::audio_route::RouteOperationState::Stable
        || current.requested != transition.requested
    {
        return None;
    }
    let observation = app
        .state::<SupervisorState>()
        .0
        .try_lock()
        .ok()?
        .audio_route_observation();
    confirmed_route_projection_from_observation(
        transition,
        runtime,
        observation,
        crate::next_audio_route_snapshot_generation(),
    )
}

fn confirmed_route_projection_from_observation(
    transition: ConfirmedRouteTransition,
    runtime: &shared_dsp::Snapshot,
    observation: crate::supervisor::AudioRouteObservation,
    snapshot_generation: u64,
) -> Option<crate::audio_route::AudioRouteProjection> {
    use crate::audio_route::{
        AudioAccess, AudioProcessing, AudioRouteSnapshot, RouteEvidence, RouteOperationState,
    };

    let route = transition.requested;
    if route.access != AudioAccess::Shared {
        // A successful DSP bypass does not prove physical Direct PCM ownership.
        return None;
    }
    let mut applied = route.clone();
    applied.processing = AudioProcessing::Off;
    if observation.null_output_test
        || observation.operation != RouteOperationState::Stable
        || observation.applied.as_ref() != Some(&applied)
        || observation.eq_pipe_configured != (route.processing == AudioProcessing::Equalizer)
    {
        return None;
    }
    let mut evidence = vec![
        RouteEvidence::PersistedConfiguration,
        RouteEvidence::SupervisorOutputApplied,
        RouteEvidence::MpdProtocolAvailable,
    ];
    if route.processing == AudioProcessing::Equalizer {
        if !runtime.verified
            || runtime.in_path != Some(true)
            || !matches!(runtime.phase, shared_dsp::Phase::Ready | shared_dsp::Phase::Active)
        {
            return None;
        }
        evidence.push(RouteEvidence::DspGraphVerified);
    }
    Some(crate::audio_route::AudioRouteProjection {
        generation: snapshot_generation,
        operation_id: Some(format!("route:{}", transition.generation)),
        operation: RouteOperationState::Stable,
        route: AudioRouteSnapshot::confirmed(route.clone(), route.clone()).ok(),
        applied: Some(applied),
        evidence,
        diagnostic: None,
        coordinated_mode: None,
        pcm_acquired: None,
        exclusive_access_confirmed: None,
        legacy_issues: transition.legacy_issues,
    })
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CoordinatedFlowOutcome {
    DestinationConfirmed,
    OriginRestored,
    FailedBeforeMutation,
    Uncertain,
}

#[derive(Debug)]
struct CoordinatedFlowFailure {
    stage: &'static str,
    error: String,
}

fn requested_mode_label(mode: CoordinatedAudioMode) -> &'static str {
    match mode {
        CoordinatedAudioMode::Direct => "direct",
        CoordinatedAudioMode::Equalizer => "equalizer",
    }
}

fn coordinated_flow_error(stage: &'static str, error: String) -> CoordinatedFlowFailure {
    shared_dsp::diagnostics::event(
        stage,
        "error",
        None,
        serde_json::json!({
            "code": shared_dsp::diagnostics::failure_cause(&error),
            "error_hint": crate::diagnostics::error_summary(&error),
        }),
    );
    CoordinatedFlowFailure { stage, error }
}

fn coordinated_flow_step<T>(
    stage: &'static str,
    operation: impl FnOnce() -> Result<T, String>,
) -> Result<T, CoordinatedFlowFailure> {
    let started = std::time::Instant::now();
    shared_dsp::diagnostics::event(stage, "started", Some(0), serde_json::json!({}));
    match operation() {
        Ok(value) => {
            shared_dsp::diagnostics::event(
                stage,
                "ok",
                Some(started.elapsed().as_millis()),
                serde_json::json!({}),
            );
            Ok(value)
        }
        Err(error) => Err(coordinated_flow_error(stage, error)),
    }
}

fn coordinated_rollback_result(
    primary: &CoordinatedFlowFailure,
    recovery_errors: &[CoordinatedFlowFailure],
    route_changed: bool,
    playback_suspended: bool,
) {
    let errors = recovery_errors
        .iter()
        .map(|failure| {
            serde_json::json!({
                "stage": failure.stage,
                "code": shared_dsp::diagnostics::failure_cause(&failure.error),
                "error_hint": crate::diagnostics::error_summary(&failure.error),
            })
        })
        .collect::<Vec<_>>();
    shared_dsp::diagnostics::event(
        "audio_mode.rollback.result",
        if errors.is_empty() { "ok" } else { "error" },
        None,
        serde_json::json!({
            "primary_stage": primary.stage,
            "primary_code": shared_dsp::diagnostics::failure_cause(&primary.error),
            "route_changed": route_changed,
            "playback_suspended": playback_suspended,
            "recovery_errors": errors,
        }),
    );
}

trait CoordinatedFlowDriver {
    fn capture_playback(&mut self) -> Result<(), String>;
    fn begin_pending(&mut self) -> Result<(), String>;
    fn suspend_playback(&mut self) -> Result<(), String>;
    fn stop_origin(&mut self) -> Result<(), String>;
    fn start_destination(&mut self) -> Result<(), String>;
    fn confirm_destination(&mut self) -> Result<(), String>;
    fn restore_destination_paused(&mut self) -> Result<(), String>;
    fn persist_targets(&mut self) -> Result<(), String>;
    fn should_resume(&self) -> bool;
    fn resume_if_playing(&mut self) -> Result<(), String>;
    fn finish_pending(&mut self) -> Result<(), String>;
    fn route_may_have_changed(&self) -> bool;
    fn playback_was_suspended(&self) -> bool;
    fn resume_was_attempted(&self) -> bool;
    fn pause_after_failed_resume(&mut self) -> Result<(), String>;
    fn stop_partial_destination(&mut self) -> Result<(), String>;
    fn preserve_pending_for_recovery(&mut self) -> Result<(), String>;
    fn rollback_configuration(&mut self) -> Result<(), String>;
    fn restore_origin(&mut self) -> Result<(), String>;
    fn restore_origin_paused(&mut self) -> Result<(), String>;
    fn confirm_origin(&mut self) -> Result<(), String>;
}

fn execute_coordinated_flow(
    driver: &mut impl CoordinatedFlowDriver,
) -> (CoordinatedFlowOutcome, Option<CoordinatedFlowFailure>) {
    if let Err(error) = coordinated_flow_step(
        "audio_mode.capture_playback",
        || driver.capture_playback(),
    ) {
        return (CoordinatedFlowOutcome::FailedBeforeMutation, Some(error));
    }
    if let Err(error) = coordinated_flow_step(
        "audio_mode.begin_pending",
        || driver.begin_pending(),
    ) {
        return (CoordinatedFlowOutcome::FailedBeforeMutation, Some(error));
    }
    let forward = (|| -> Result<(), CoordinatedFlowFailure> {
        coordinated_flow_step("audio_mode.suspend_playback", || driver.suspend_playback())?;
        coordinated_flow_step("audio_mode.stop_origin", || driver.stop_origin())?;
        coordinated_flow_step("audio_mode.start_destination", || driver.start_destination())?;
        coordinated_flow_step("audio_mode.confirm_destination", || driver.confirm_destination())?;
        coordinated_flow_step("audio_mode.restore_destination_paused", || driver.restore_destination_paused())?;
        coordinated_flow_step("audio_mode.persist_targets", || driver.persist_targets())?;
        if driver.should_resume() {
            coordinated_flow_step("audio_mode.resume_playback", || driver.resume_if_playing())?;
        }
        coordinated_flow_step("audio_mode.finish_pending", || driver.finish_pending())?;
        Ok(())
    })();
    let primary = match forward {
        Ok(()) => return (CoordinatedFlowOutcome::DestinationConfirmed, None),
        Err(primary) => primary,
    };

    shared_dsp::diagnostics::event(
        "audio_mode.primary_failure",
        "error",
        None,
        serde_json::json!({
            "stage": primary.stage,
            "code": shared_dsp::diagnostics::failure_cause(&primary.error),
            "error_hint": crate::diagnostics::error_summary(&primary.error),
        }),
    );
    shared_dsp::diagnostics::event(
        "audio_mode.rollback",
        "started",
        None,
        serde_json::json!({
            "primary_stage": primary.stage,
            "primary_code": shared_dsp::diagnostics::failure_cause(&primary.error),
            "route_changed": driver.route_may_have_changed(),
            "playback_suspended": driver.playback_was_suspended(),
        }),
    );
    let mut recovery_errors = Vec::new();
    let pause_error = if driver.resume_was_attempted() {
        coordinated_flow_step(
            "audio_mode.rollback.pause_after_failed_resume",
            || driver.pause_after_failed_resume(),
        ).err()
    } else { None };
    let destination_stopped = if driver.route_may_have_changed() {
        match coordinated_flow_step(
            "audio_mode.rollback.stop_destination",
            || driver.stop_partial_destination(),
        ) {
            Ok(()) => true,
            Err(error) => {
                recovery_errors.push(error);
                false
            }
        }
    } else { false };
    if driver.route_may_have_changed() && !destination_stopped {
        if let Err(error) = coordinated_flow_step(
            "audio_mode.rollback.preserve_pending",
            || driver.preserve_pending_for_recovery(),
        ) {
            recovery_errors.push(error);
        }
        if let Some(error) = pause_error {
            recovery_errors.push(error);
        }
        coordinated_rollback_result(
            &primary,
            &recovery_errors,
            driver.route_may_have_changed(),
            driver.playback_was_suspended(),
        );
        return (CoordinatedFlowOutcome::Uncertain, Some(primary));
    }
    if let Some(error) = pause_error.filter(|_| !destination_stopped) {
        recovery_errors.push(error);
    }
    if let Err(error) = coordinated_flow_step(
        "audio_mode.rollback.configuration",
        || driver.rollback_configuration(),
    ) {
        recovery_errors.push(error);
    }
    if recovery_errors.is_empty() && driver.route_may_have_changed() {
        if let Err(error) = coordinated_flow_step(
            "audio_mode.rollback.restore_origin",
            || driver.restore_origin(),
        ) {
            recovery_errors.push(error);
        }
    }
    if recovery_errors.is_empty() && (driver.route_may_have_changed() || driver.playback_was_suspended()) {
        if let Err(error) = coordinated_flow_step(
            "audio_mode.rollback.restore_origin_paused",
            || driver.restore_origin_paused(),
        ) {
            recovery_errors.push(error);
        }
    }
    if recovery_errors.is_empty() {
        if let Err(error) = coordinated_flow_step(
            "audio_mode.rollback.confirm_origin",
            || driver.confirm_origin(),
        ) {
            recovery_errors.push(error);
        }
    }
    coordinated_rollback_result(
        &primary,
        &recovery_errors,
        driver.route_may_have_changed(),
        driver.playback_was_suspended(),
    );
    if recovery_errors.is_empty() {
        if driver.route_may_have_changed() || driver.playback_was_suspended() {
            (CoordinatedFlowOutcome::OriginRestored, Some(primary))
        } else {
            (CoordinatedFlowOutcome::FailedBeforeMutation, Some(primary))
        }
    } else {
        (CoordinatedFlowOutcome::Uncertain, Some(primary))
    }
}

fn same_dsp_observation(a: &shared_dsp::Snapshot, b: &shared_dsp::Snapshot) -> bool {
    let same_comparison = match (&a.comparison, &b.comparison) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            a.token == b.token
                && a.side == b.side
                && a.source == b.source
                && a.effective_gain_db == b.effective_gain_db
                && a.interrupted == b.interrupted
        }
        _ => false,
    };
    a.revision == b.revision
        && a.phase == b.phase
        && a.in_path == b.in_path
        && a.applied == b.applied
        && same_comparison
        && a.error == b.error
        && a.pcm_rate == b.pcm_rate
        && a.pcm_channels == b.pcm_channels
        && a.verified == b.verified
}

fn observe_mode_source(
    app: &AppHandle,
) -> Result<(u32, crate::supervisor::AudioRouteObservation, shared_dsp::Snapshot), String> {
    let supervisor_state = app.state::<SupervisorState>();
    let (before, pid) = {
        let supervisor = supervisor_state.0.lock().map_err(|_| "AUDIO_TRANSITION_SUPERVISOR_UNAVAILABLE")?;
        (supervisor.audio_route_observation(), supervisor.observed_process_pid().ok_or("AUDIO_TRANSITION_MPD_UNAVAILABLE")?)
    };
    let dsp_before = app.state::<shared_dsp::State>().snapshot();
    let (after, after_pid) = {
        let supervisor = supervisor_state.0.lock().map_err(|_| "AUDIO_TRANSITION_SUPERVISOR_UNAVAILABLE")?;
        (supervisor.audio_route_observation(), supervisor.observed_process_pid().ok_or("AUDIO_TRANSITION_MPD_UNAVAILABLE")?)
    };
    let dsp_after = app.state::<shared_dsp::State>().snapshot();
    if pid != after_pid
        || before.generation != after.generation
        || before.operation != after.operation
        || before.applied != after.applied
        || before.eq_pipe_configured != after.eq_pipe_configured
        || !same_dsp_observation(&dsp_before, &dsp_after)
    {
        return Err("AUDIO_TRANSITION_SOURCE_CHANGED".into());
    }
    Ok((pid, after, dsp_after))
}

fn confirmed_mode_source(
    app: &AppHandle,
) -> Result<(crate::audio_route::AudioRoute, u32, crate::supervisor::AudioRouteObservation), String> {
    let (pid, observation, runtime) = observe_mode_source(app)?;
    let route = crate::audio_transition::confirmed_effective_route(&observation, &runtime)?;
    Ok((route, pid, observation))
}

fn route_without_processing(route: &crate::audio_route::AudioRoute) -> crate::audio_route::AudioRoute {
    let mut route = route.clone();
    route.processing = crate::audio_route::AudioProcessing::Off;
    route
}

fn playback_state(value: &str) -> Result<audio::PlaybackState, String> {
    match value {
        "play" => Ok(audio::PlaybackState::Playing),
        "pause" => Ok(audio::PlaybackState::Paused),
        "stop" => Ok(audio::PlaybackState::Stopped),
        _ => Err("AUDIO_TRANSITION_PLAYBACK_STATE_UNKNOWN".into()),
    }
}

fn live_eq_playback_snapshot_is_usable(state: &str, consistent: bool) -> bool {
    consistent && playback_state(state).is_ok()
}

fn playback_queue_index(status: &audio::PlaybackStatus) -> Option<usize> {
    match status.current_media.as_ref()? {
        audio::CurrentMedia::Navidrome { queue_index, .. }
        | audio::CurrentMedia::Jellyfin { queue_index, .. }
        | audio::CurrentMedia::Radio { queue_index, .. }
        | audio::CurrentMedia::Upnp { queue_index, .. }
        | audio::CurrentMedia::Local { queue_index, .. }
        | audio::CurrentMedia::Plex { queue_index, .. } => Some(*queue_index),
    }
}

fn validate_selected_eq_input(
    status: &audio::PlaybackStatus,
    transport: Option<&crate::signal_processing::OutputTransport>,
) -> Result<(), String> {
    if !status.snapshot_consistent {
        return Err("AUDIO_TRANSITION_PLAYBACK_CONTEXT_UNCONFIRMED".into());
    }
    let state = playback_state(&status.state)?;
    if state != audio::PlaybackState::Playing {
        // No samples are in flight. The EQ motor rechecks the decoder format
        // before converting or forwarding a later track, including MPD's
        // autonomous queue advances.
        return Ok(());
    }
    let selected = status.current_media.is_some();
    use crate::audio_transition::EqInputCompatibility as Input;
    match crate::audio_transition::classify_eq_input(state, selected, &status.audio_format, transport) {
        Input::Pcm | Input::NoSelectedTrack | Input::Unknown => Ok(()),
        Input::NativeDsd => Ok(()),
        Input::Dop => Err("EQ_DOP_REQUIRES_DIRECT".into()),
    }
}

fn observe_mode_preflight(
    app: &AppHandle,
    route: &crate::audio_route::AudioRoute,
    pid: u32,
    entering_eq: bool,
) -> Result<audio::PlaybackStatus, String> {
    let audio_state = app.state::<AudioState>();
    let audio = audio_state.0.lock().map_err(|_| "EQ_AUDIO_UNAVAILABLE")?;
    audio.ensure_queue_persisted()?;
    audio.ensure_startup_queue_ready()?;
    let status = audio.get_telemetry_status()?;
    if !status.snapshot_consistent || !status.elapsed.is_finite() || status.elapsed < 0.0 {
        return Err("AUDIO_TRANSITION_PLAYBACK_CONTEXT_UNCONFIRMED".into());
    }
    let state = playback_state(&status.state)?;
    if state != audio::PlaybackState::Stopped && status.current_media.is_none() {
        return Err("AUDIO_TRANSITION_TRACK_SELECTION_UNCONFIRMED".into());
    }
    let tracks = audio.get_queue();
    let actual = audio::AudioEngine::capture_mpd_queue_structure(&audio.local_album_socket_path())
        .map_err(|_| "AUDIO_TRANSITION_QUEUE_UNCONFIRMED")?;
    if actual.entries.len() != tracks.len()
        || tracks.iter().zip(&actual.entries).any(|(track, entry)| !audio::queue_entry_matches_track(entry, track))
    {
        return Err("AUDIO_TRANSITION_QUEUE_CHANGED".into());
    }
    if status.current_media.as_ref().is_some_and(|_| playback_queue_index(&status).is_none_or(|index| index >= tracks.len())) {
        return Err("AUDIO_TRANSITION_QUEUE_CONTEXT_UNCONFIRMED".into());
    }
    let socket = audio.local_album_socket_path();
    drop(audio);

    if entering_eq && route.processing != crate::audio_route::AudioProcessing::Equalizer && status.current_media.is_some() {
        let transport = crate::signal_processing::read_output_transport(std::path::Path::new(&socket), pid);
        validate_selected_eq_input(&status, transport.as_ref())?;
    }
    Ok(status)
}

fn observe_source_mute(
    app: &AppHandle,
    route: &crate::audio_route::AudioRoute,
    config: &AppConfig,
) -> Result<bool, String> {
    if route.access == crate::audio_route::AudioAccess::Exclusive {
        return Ok(config.direct_muted);
    }
    let backend = app.state::<SupervisorState>().0.lock()
        .map_err(|_| "AUDIO_TRANSITION_VOLUME_UNAVAILABLE")?
        .shared_volume_backend();
    if backend == Some(crate::shared_volume::SharedVolumeBackend::PipeWire) {
        let status = crate::shared_volume::read_pipewire_volume()?;
        Ok(status.muted || status.value == 0)
    } else {
        let audio_state = app.state::<AudioState>();
        let audio = audio_state.0.lock().map_err(|_| "AUDIO_TRANSITION_VOLUME_UNAVAILABLE")?;
        Ok(audio.observed_software_volume()? == 0)
    }
}

fn target_mode_configuration(
    mode: CoordinatedAudioMode,
    origin_config: &AppConfig,
    mut equalizer: EqualizerConfig,
) -> Result<(AppConfig, EqualizerConfig, crate::audio_route::AudioRoute), String> {
    let mut config = origin_config.clone();
    config.coordinated_audio_mode = Some(mode);
    let processing = match mode {
        CoordinatedAudioMode::Direct => {
            // Direct is a configuration Save because selecting it must pass
            // through the volume-consent prompt and the editable ALSA device
            // selector. A coordinated mode IPC has neither piece of evidence.
            return Err("AUDIO_DIRECT_REQUIRES_CONFIGURATION_SAVE".into());
        }
        CoordinatedAudioMode::Equalizer => {
            config.audio_output_type = "pipewire".into();
            // Keep the selected Direct endpoint, while clearing its active authorization on Shared.
            config.direct_volume_choice = None;
            config.validate_direct_choice()?;
            equalizer.set_enabled(true).map_err(|_| "EQ_PRESET_INVALID")?;
            crate::audio_route::AudioProcessing::Equalizer
        }
    };
    let route = crate::configured_audio_route(&config, processing)?;
    Ok((config, equalizer, route))
}

fn current_mode(route: &crate::audio_route::AudioRoute) -> Option<CoordinatedAudioMode> {
    match (route.access, route.processing) {
        (crate::audio_route::AudioAccess::Exclusive, crate::audio_route::AudioProcessing::Off) => Some(CoordinatedAudioMode::Direct),
        (crate::audio_route::AudioAccess::Shared, crate::audio_route::AudioProcessing::Equalizer) => Some(CoordinatedAudioMode::Equalizer),
        _ => None,
    }
}

fn persist_idempotent_mode(
    app: &AppHandle,
    route: &config_save_operation::AudioTransitionHandle,
    mode: CoordinatedAudioMode,
    origin_config: &AppConfig,
    target_config: &AppConfig,
    target_eq: &EqualizerConfig,
    expected_files: &crate::audio_transition_journal::ConfigurationSnapshot,
) -> Result<(), String> {
    crate::audio_transition_journal::AudioTransitionJournal::ensure_no_recovery_pending()?;
    let config_bytes = serde_json::to_vec_pretty(target_config)
        .map_err(|_| "AUDIO_TRANSITION_CONFIG_SERIALIZE_FAILED")?;
    let equalizer_bytes = serde_json::to_vec_pretty(target_eq)
        .map_err(|_| "AUDIO_TRANSITION_EQ_SERIALIZE_FAILED")?;
    let target = match mode {
        CoordinatedAudioMode::Direct => crate::audio_transition_journal::AudioModeTarget::Direct,
        CoordinatedAudioMode::Equalizer => crate::audio_transition_journal::AudioModeTarget::Equalizer,
    };
    let mut journal = crate::audio_transition_journal::AudioTransitionJournal::begin_expected(
        route.generation(), target, expected_files, &config_bytes, &equalizer_bytes,
    )?;
    let mut published = false;
    let result = (|| {
        journal.persist_config_target(&config_bytes)?;
        journal.persist_equalizer_target(&equalizer_bytes)?;
        journal.commit()?;
        let config_state = app.state::<ConfigState>();
        let mut config = config_state.0.lock().map_err(|_| "EQ_CONFIG_UNAVAILABLE")?;
        if *config != *origin_config { return Err("AUDIO_TRANSITION_CONFIG_DIVERGED".into()); }
        *config = target_config.clone();
        published = true;
        app.state::<Arc<direct_playback::Gate>>().commit_choice(target_config);
        journal.finish()
    })();
    match result {
        Ok(()) => Ok(()),
        Err(primary) => {
            match journal.rollback_configuration() {
                Ok(()) => {
                    if published {
                        if let Ok(mut config) = app.state::<ConfigState>().0.lock() {
                            *config = origin_config.clone();
                        }
                        app.state::<Arc<direct_playback::Gate>>().commit_choice(origin_config);
                    }
                    Err(primary)
                }
                Err(recovery) => {
                    route.mark_uncertain();
                    Err(format!("{primary}; recuperação da configuração não confirmada: {recovery}"))
                }
            }
        }
    }
}

pub(crate) fn resume_mode_analyzer(app: AppHandle, capture: Option<analyzer::AnalyzerOwner>) {
    let Some(capture) = capture else { return; };
    let transactions = app.state::<ConfigTransactionState>();
    let Some(_restart) = transactions.try_begin_restart() else { return; };
    let result = app.state::<AnalyzerState>().0.lock()
        .map_err(|_| "EQ_ANALYZER_UNAVAILABLE".to_string())
        .and_then(|mut analyzer| analyzer.resume_after_output_switch(
            &capture, &app, || transactions.shutdown_requested(),
        ));
    if let Err(error) = result {
        eprintln!("[Analyzer] Confirmed audio mode, but capture could not resume: {}", crate::diagnostics::error_summary(&error));
    }
}

/// Internal operation for future Appliance, Desktop and Remote callers. It is
/// Uses the same lifecycle admission as the other audio mutations.
#[tauri::command]
pub(crate) async fn coordinate_audio_mode(
    app: AppHandle,
    mode: CoordinatedAudioMode,
    dsd_to_pcm_authorized: Option<bool>,
) -> Result<(), String> {
    // Retain the legacy command argument for callers. The route determines policy.
    let _ = dsd_to_pcm_authorized;
    coordinate_audio_mode_request(app, mode, None).await
}

fn remote_mode_revision(config: &AppConfig, eq: &EqualizerConfig, pid: u32, generation: u64) -> Result<String, String> {
    let inputs = (&config.audio_output_type, &config.alsa_device, config.dop_enabled,
        config.direct_muted, config.dsd_to_pcm_authorized, revision(eq)?, pid, generation);
    serde_json::to_vec(&inputs).map(|bytes| crate::remote::digest(&bytes))
        .map_err(|_| "EQ_CONFIG_UNAVAILABLE".into())
}

fn remote_apply_revision(mode_revision: &str, runtime: &shared_dsp::Snapshot) -> String {
    crate::remote::digest(format!("{mode_revision}:{}", runtime.revision).as_bytes())
}

fn remote_live_eq_confirmed(
    config: &AppConfig,
    eq: &EqualizerConfig,
    observation: &crate::supervisor::AudioRouteObservation,
    runtime: &shared_dsp::Snapshot,
) -> bool {
    use crate::audio_route::{AudioAccess, AudioProcessing, RouteOperationState};
    if config.first_run || !eq.enabled || observation.null_output_test
        || observation.operation != RouteOperationState::Stable || !observation.eq_pipe_configured
        || !runtime.verified || !matches!(runtime.phase, shared_dsp::Phase::Ready | shared_dsp::Phase::Active)
        || !matches!(runtime.error, None | Some(shared_dsp::Error::ApplyFailed))
    {
        return false;
    }
    let route_confirmed = observation.applied.as_ref().is_some_and(|route| {
        route.access == AudioAccess::Shared && route.validate().is_ok()
            && crate::configured_audio_route(config, AudioProcessing::Off)
                .is_ok_and(|configured| route_without_processing(route) == configured)
    });
    // During A/B the reference profile deliberately has no applied preset,
    // but its verified filters still run within the same supervisor-owned FIFO.
    let preset_confirmed = match &runtime.comparison {
        Some(comparison) if comparison.side == shared_dsp::comparison::Side::Reference => runtime.applied.is_none(),
        Some(comparison) => runtime.applied.as_ref() == Some(&comparison.source),
        None => runtime.applied.is_some(),
    };
    route_confirmed && preset_confirmed
}

fn remote_live_eq_revisions(
    config: &AppConfig,
    eq: &EqualizerConfig,
    pid: u32,
    observation: &crate::supervisor::AudioRouteObservation,
    runtime: &shared_dsp::Snapshot,
) -> Result<(Option<String>, Option<String>), String> {
    if !remote_live_eq_confirmed(config, eq, observation, runtime) {
        return Ok((None, None));
    }
    let revision = remote_apply_revision(
        &remote_mode_revision(config, eq, pid, observation.generation)?, runtime,
    );
    let interrupted = runtime.comparison.as_ref().is_some_and(|value| value.interrupted);
    let apply = (runtime.comparison.is_none() || interrupted).then(|| revision.clone());
    let compare = (!interrupted && runtime.error.is_none()).then_some(revision);
    Ok((apply, compare))
}

/// The phone's revision also covers the headphone in use; the store only knows its own.
fn stored_preset_revision(expected: &str) -> Result<String, String> {
    let (_, revision) = load()?;
    if crate::headphones::phone_view(&revision).revision != expected { return Err("EQ_STORE_CHANGED".into()); }
    Ok(revision)
}

pub(crate) fn remote_audio_controls(app: &AppHandle) -> Result<serde_json::Value, String> {
    let (eq, preset_revision) = load()?;
    let phone = crate::headphones::phone_view(&preset_revision);
    let mut mode_revision = None;
    let mut apply_revision = None;
    let mut compare_revision = None;
    let runtime = if let Ok((pid, observation, mut runtime)) = observe_mode_source(app) {
        if crate::mpd_engine::COORDINATED_MODE_AVAILABLE {
            let state = app.state::<ConfigState>();
            let config = state.0.lock().map_err(|_| "EQ_CONFIG_UNAVAILABLE")?;
            if !config.first_run && !observation.null_output_test {
                (apply_revision, compare_revision) =
                    remote_live_eq_revisions(&config, &eq, pid, &observation, &runtime)?;
                if crate::audio_transition::confirmed_effective_route(&observation, &runtime)
                    .is_ok_and(|route| current_mode(&route) != Some(CoordinatedAudioMode::Equalizer))
                {
                    mode_revision = Some(remote_mode_revision(&config, &eq, pid, observation.generation)?);
                }
            }
        }
        if observation.operation == crate::audio_route::RouteOperationState::Stable {
            runtime.in_path = Some(observation.eq_pipe_configured);
        }
        runtime
    } else {
        // A racing or unconfirmed supervisor observation cannot advertise the
        // previous DSP snapshot as being in the current signal path.
        app.state::<shared_dsp::State>().snapshot()
    };
    let verified = runtime.verified && matches!(runtime.phase, shared_dsp::Phase::Ready | shared_dsp::Phase::Active);
    let applied_selected = eq.preset(&eq.active_preset).ok().is_some_and(|preset| {
        verified && runtime.in_path == Some(true) && runtime.applied.as_ref() == Some(&preset)
    });
    let presets: Vec<_> = crate::equalizer::catalog_built_ins(&eq).iter().map(|preset| {
        (PresetRef::BuiltIn { id: preset.id.clone() }, preset.name.clone())
    }).chain(eq.user_presets.iter().map(|preset| {
        (PresetRef::User { id: preset.id.clone() }, preset.name.clone())
    })).map(|(reference, name)| serde_json::json!({"reference": reference, "name": name})).collect();
    let built_ins = crate::equalizer::catalog_built_ins(&eq);
    Ok(serde_json::json!({
        "modeRevision": mode_revision, "applyRevision": apply_revision, "compareRevision": compare_revision,
        "appliedSelected": applied_selected, "presetRevision": phone.revision,
        "headphone": phone.in_use, "lastHeadphone": phone.last,
        "selectedPreset": eq.active_preset, "presets": presets,
        "builtIns": built_ins,
        "userPresets": eq.user_presets,
        "equipmentProfiles": eq.equipment_profiles,
        "runtime": {
            "applied": runtime.applied,
            "verified": verified,
            "inPath": runtime.in_path,
            "protection": runtime.protection,
            "comparison": runtime.comparison
        }
    }))
}

pub(crate) struct RemoteOutputState {
    pub mode: Option<crate::remote_output::Mode>,
    pub material: String,
    pub bypass_db: Option<f64>,
}

/// The confirmed mode, for the phone. Without a confirmation there is none, and
/// the phone is offered no change.
pub(crate) fn remote_output_state(app: &AppHandle) -> Result<RemoteOutputState, String> {
    use crate::remote_output::Mode;
    let (eq, preset_revision) = load()?;
    let Ok((route, pid, observation)) = confirmed_mode_source(app) else {
        return Ok(RemoteOutputState { mode: None, material: preset_revision, bypass_db: None });
    };
    let mode = match current_mode(&route) {
        Some(CoordinatedAudioMode::Direct) => Some(Mode::Direct),
        Some(CoordinatedAudioMode::Equalizer) => Some(Mode::Equalizer),
        None => (route.access == crate::audio_route::AudioAccess::Shared).then_some(Mode::Shared),
    };
    let dsp = app.state::<shared_dsp::State>().snapshot();
    let bypass_db = (mode == Some(Mode::Equalizer))
        .then(|| dsp.protection.as_ref().map(|protection| f64::from(protection.effective_preamp_db).abs()))
        .flatten();
    Ok(RemoteOutputState {
        mode,
        material: format!("{}:{preset_revision}:{pid}:{}", revision(&eq)?, observation.generation),
        bypass_db,
    })
}

pub(crate) async fn remote_enable_equalizer(app: AppHandle, revision: String, current: crate::remote::Guard) -> Result<(), String> {
    if !crate::mpd_engine::COORDINATED_MODE_AVAILABLE || crate::null_output_test_mode() {
        return Err("REMOTE_UNAVAILABLE".into());
    }
    coordinate_audio_mode_request(app, CoordinatedAudioMode::Equalizer, Some(RemoteModeRequest { revision, current })).await
}

pub(crate) async fn remote_select_preset(app: AppHandle, revision: String, reference: PresetRef, current: crate::remote::Guard) -> Result<(), String> {
    let owner = app.state::<profile_lease::State>().lease()?;
    owner.validate()?;
    managed_save_intent::check_startup(&MpdSupervisor::sonante_config_dir())?;
    crate::audio_transition_journal::AudioTransitionJournal::ensure_no_recovery_pending()?;
    require_completed_setup(&app)?;
    let revision = stored_preset_revision(&revision)?;
    edit_equalizer_preference(app.clone(), revision, Edit::Select { reference }, Some(current)).await?;
    // While the equalizer runs, the headphone leaves with the sound, when the preset is applied.
    if runtime_snapshot(&app).in_path != Some(true) { crate::headphones::manual_preset_chosen(&app).await?; }
    let _ = app.emit_to("main", "remote-eq-preset-selected", ());
    Ok(())
}

/// The headphone that a preset took out of use comes back, through the main app's own path.
pub(crate) async fn remote_use_last_headphone(app: AppHandle, revision: String, current: crate::remote::Guard) -> Result<(), String> {
    let owner = app.state::<profile_lease::State>().lease()?;
    owner.validate()?;
    managed_save_intent::check_startup(&MpdSupervisor::sonante_config_dir())?;
    crate::audio_transition_journal::AudioTransitionJournal::ensure_no_recovery_pending()?;
    require_completed_setup(&app)?;
    stored_preset_revision(&revision)?;
    crate::headphones::use_last(app, current).await
}

pub(crate) async fn remote_create_preset(
    app: AppHandle,
    revision: String,
    name: String,
    source: Option<PresetRef>,
    preset: EqPreset,
    current: crate::remote::Guard,
) -> Result<(), String> {
    let owner = app.state::<profile_lease::State>().lease()?;
    owner.validate()?;
    managed_save_intent::check_startup(&MpdSupervisor::sonante_config_dir())?;
    crate::audio_transition_journal::AudioTransitionJournal::ensure_no_recovery_pending()?;
    require_completed_setup(&app)?;
    let revision = stored_preset_revision(&revision)?;
    edit_equalizer_preference(app.clone(), revision, Edit::Create { name, source, preset: Some(preset) }, Some(current)).await?;
    let _ = app.emit_to("main", "remote-eq-preset-selected", ());
    Ok(())
}

pub(crate) async fn remote_update_preset(
    app: AppHandle,
    revision: String,
    id: String,
    preset: EqPreset,
    current: crate::remote::Guard,
) -> Result<(), String> {
    let owner = app.state::<profile_lease::State>().lease()?;
    owner.validate()?;
    managed_save_intent::check_startup(&MpdSupervisor::sonante_config_dir())?;
    crate::audio_transition_journal::AudioTransitionJournal::ensure_no_recovery_pending()?;
    require_completed_setup(&app)?;
    let revision = stored_preset_revision(&revision)?;
    edit_equalizer_preference(app.clone(), revision, Edit::Update { id, preset }, Some(current)).await?;
    let _ = app.emit_to("main", "remote-eq-preset-selected", ());
    Ok(())
}

pub(crate) async fn remote_edit_equipment_preset(
    app: AppHandle,
    revision: String,
    id: String,
    edit: crate::remote::EquipmentPresetEdit,
    reference: Option<PresetRef>,
    current: crate::remote::Guard,
) -> Result<(), String> {
    use crate::remote::EquipmentPresetEdit;
    let owner = app.state::<profile_lease::State>().lease()?;
    owner.validate()?;
    require_completed_setup(&app)?;
    let edit = match (edit, reference) {
        (EquipmentPresetEdit::Add, Some(reference)) =>
            Edit::AddEquipmentPreset { id, reference, preferred: false },
        (EquipmentPresetEdit::Remove, Some(reference)) =>
            Edit::RemoveEquipmentPreset { id, reference },
        (EquipmentPresetEdit::Prefer, reference) =>
            Edit::SetPreferredEquipmentPreset { id, reference },
        _ => return Err("EQ_PRESET_INVALID".into()),
    };
    let revision = stored_preset_revision(&revision)?;
    edit_equalizer_preference(app.clone(), revision, edit, Some(current)).await?;
    let _ = app.emit_to("main", "remote-eq-preset-selected", ());
    Ok(())
}

pub(crate) enum RemoteLiveEqEdit {
    Apply(Option<EqPreset>),
    Compare { action: shared_dsp::comparison::Action, token: Option<String> },
}

// These operations share the local DSP transaction and do not activate or
// replace an audio route. The revision binds the catalog, owned route and DSP.
pub(crate) async fn remote_edit_live_equalizer(
    app: AppHandle,
    expected: String,
    edit: RemoteLiveEqEdit,
    current: crate::remote::Guard,
) -> Result<(), String> {
    use shared_dsp::comparison::Action;
    if !crate::mpd_engine::COORDINATED_MODE_AVAILABLE || crate::null_output_test_mode() {
        return Err("REMOTE_UNAVAILABLE".into());
    }
    let owner = app.state::<profile_lease::State>().lease()?;
    owner.validate()?;
    let finish = matches!(&edit, RemoteLiveEqEdit::Compare { action: Action::Finish, .. });
    if !finish {
        require_eq_server_supported().await?;
    }
    tauri::async_runtime::spawn_blocking(move || {
        let transactions = app.state::<ConfigTransactionState>();
        // A pending operation stays fenced. Local recovery can stop the owned
        // engine after an uncertain request, which is not a live Remote effect.
        let transaction = if finish { transactions.operations.begin_dsp_finish()? }
            else { transactions.begin()? };
        owner.validate()?;
        managed_save_intent::check_startup(&MpdSupervisor::sonante_config_dir())?;
        crate::audio_transition_journal::AudioTransitionJournal::ensure_no_recovery_pending()?;
        let config = shared_config(&app)?;
        let (eq, _) = load()?;
        if matches!(&edit, RemoteLiveEqEdit::Apply(_)) {
            let state = app.state::<AudioState>();
            let audio = state.0.lock().map_err(|_| "EQ_AUDIO_UNAVAILABLE")?;
            let status = audio.get_telemetry_status()?;
            if !live_eq_playback_snapshot_is_usable(&status.state, status.snapshot_consistent) {
                return Err("REMOTE_AUDIO_CHANGED".into());
            }
        }
        let (pid, observation, runtime) = observe_mode_source(&app)
            .map_err(|_| "REMOTE_AUDIO_CHANGED")?;
        let (apply_revision, compare_revision) =
            remote_live_eq_revisions(&config, &eq, pid, &observation, &runtime)?;
        match edit {
            RemoteLiveEqEdit::Apply(draft) if apply_revision.as_deref() == Some(expected.as_str()) => {
                let preset = match draft {
                    Some(draft) => draft,
                    None => eq.preset(&eq.active_preset).map_err(|_| "EQ_PRESET_INVALID")?,
                };
                validate_eq_activation_preset(&preset).map_err(|error| match error {
                    EqActivationPresetError::Invalid => "EQ_PRESET_INVALID",
                    EqActivationPresetError::UnsafeHeadroom => "EQ_UNSAFE_HEADROOM",
                })?;
                let manual = preset.clone();
                crate::remote::authorized_effect(&current, || apply_hot_preset(&app, &transaction, preset))?;
                crate::headphones::manual_preset_applied(&manual);
                let _ = app.emit("headphones-level-changed", ());
                Ok(())
            }
            RemoteLiveEqEdit::Compare { action, token }
                if compare_revision.as_deref() == Some(expected.as_str()) =>
            {
                let source = if runtime.comparison.is_none() { runtime.applied } else { None };
                compare_hot_preset(&app, &transaction, action, token, source, Some(&current))
            }
            _ => Err("REMOTE_AUDIO_CHANGED".into()),
        }
    }).await.map_err(|_| "EQ_LIVE_UPDATE_UNCONFIRMED")?
}

struct RemoteModeRequest {
    revision: String,
    current: crate::remote::Guard,
}

async fn coordinate_audio_mode_request(
    app: AppHandle, mode: CoordinatedAudioMode,
    remote: Option<RemoteModeRequest>,
) -> Result<(), String> {
    let mut trace = shared_dsp::diagnostics::Attempt::begin_audio_mode();
    let started = std::time::Instant::now();
    let requested_mode = match mode {
        CoordinatedAudioMode::Direct => "direct",
        CoordinatedAudioMode::Equalizer => "equalizer",
    };
    shared_dsp::diagnostics::event(
        "audio_mode.requested",
        "started",
        Some(0),
        serde_json::json!({"requested_mode": requested_mode}),
    );
    let result = coordinate_audio_mode_inner(app.clone(), mode, remote).await;
    if result.is_ok() {
        let _ = app.emit_to("main", "audio-mode-changed", ());
    }
    let code = result
        .as_ref()
        .err()
        .map(|error| shared_dsp::diagnostics::failure_cause(error));
    let hint = result
        .as_ref()
        .err()
        .map(crate::diagnostics::error_summary);
    shared_dsp::diagnostics::event(
        "audio_mode.result",
        if result.is_ok() { "ok" } else { "error" },
        Some(started.elapsed().as_millis()),
        serde_json::json!({"requested_mode": requested_mode, "code": &code, "error_hint": hint}),
    );
    if let Err(error) = &result {
        trace.failed(requested_mode, error, Some(&app.state::<shared_dsp::State>().snapshot()));
    }
    trace.finish(
        if result.is_ok() { "ok" } else { "error" },
        code.as_deref().unwrap_or("ok"),
    );
    result
}

async fn coordinate_audio_mode_inner(
    app: AppHandle,
    mode: CoordinatedAudioMode,
    remote: Option<RemoteModeRequest>,
) -> Result<(), String> {
    // Each `at_stage` only says, if this fails, at which check it stopped.
    use shared_dsp::diagnostics::at_stage;
    at_stage("audio_mode.admission");
    let profile_owner = app.state::<profile_lease::State>().lease()?;
    profile_owner.validate()?;
    let transactions = app.state::<ConfigTransactionState>();
    let mut transaction = transactions.operations.try_begin_background().map_err(|admission| match admission {
        config_save_operation::BackgroundAdmission::Busy => config_save_operation::BUSY.to_owned(),
        config_save_operation::BackgroundAdmission::Blocked => transactions.operations.reject_active()
            .err().unwrap_or_else(|| "AUDIO_TRANSITION_UNAVAILABLE".into()),
    })?;
    if transaction.shutdown_requested() { return Err("AUDIO_TRANSITION_CANCELLED".into()); }
    app.state::<AudioState>().0.lock().map_err(|_| "EQ_AUDIO_UNAVAILABLE")?.note_eq_intervention();
    managed_save_intent::check_startup(&MpdSupervisor::sonante_config_dir())?;
    crate::audio_transition_journal::AudioTransitionJournal::ensure_no_recovery_pending()?;

    at_stage("audio_mode.configuration_check");
    let origin_config = app.state::<ConfigState>().0.lock()
        .map_err(|_| "EQ_CONFIG_UNAVAILABLE")?.clone();
    if origin_config.first_run || AppConfig::load()? != origin_config {
        return Err("AUDIO_TRANSITION_CONFIG_DIVERGED".into());
    }
    origin_config.validate_direct_choice()?;
    let equalizer_store = EqualizerStore::default();
    let origin_eq = equalizer_store.load().map_err(|_| "EQ_STORE_UNAVAILABLE_PRESERVED")?;
    let expected_files = crate::audio_transition_journal::AudioTransitionJournal::capture_configuration_snapshot()?;
    // Bind the model snapshots to those exact file bytes. begin_expected
    // repeats the hash check while capturing Pending, closing edits made
    // during preflight without copying configuration contents into the token.
    if AppConfig::load()? != origin_config
        || equalizer_store.load().map_err(|_| "EQ_STORE_UNAVAILABLE_PRESERVED")? != origin_eq
    {
        return Err("AUDIO_TRANSITION_CONFIG_DIVERGED".into());
    }
    at_stage("audio_mode.origin_route_check");
    let (origin, source_pid, observation) = match confirmed_mode_source(&app) {
        Ok(confirmed) => confirmed,
        // Only a local request, for Shared EQ, with the absence of the engine proven by the
        // supervisor, the FIFO, the DSP and the logical queue. Anything else keeps its error:
        // a communication failure or an unproven identity is not an absent engine.
        Err(error) => {
            if mode == CoordinatedAudioMode::Equalizer && remote.is_none()
                && collect_origin_absence_evidence(&app).proven()
            {
                return recover_equalizer_without_origin(
                    app.clone(), &mut transaction, origin_config, origin_eq, expected_files,
                ).await;
            }
            return Err(error);
        }
    };
    if let Some(request) = &remote {
        if !(request.current)() || request.revision != remote_mode_revision(
            &origin_config, &origin_eq, source_pid, observation.generation,
        )? {
            return Err("REMOTE_AUDIO_CHANGED".into());
        }
        if current_mode(&origin) == Some(mode) {
            return Ok(());
        }
    }
    // The selected library preset can differ from the sound currently in use.
    // Rollback restores the confirmed live preset and the original preference.
    let origin_preset = if origin.processing == crate::audio_route::AudioProcessing::Equalizer {
        Some(app.state::<shared_dsp::State>().snapshot().applied
            .ok_or("AUDIO_TRANSITION_EQ_CONFIGURATION_DIVERGED")?)
    } else {
        None
    };
    if route_without_processing(&origin) != crate::configured_audio_route(
        &origin_config, crate::audio_route::AudioProcessing::Off,
    )? {
        return Err("AUDIO_TRANSITION_EFFECTIVE_CONFIG_DIVERGED".into());
    }
    let currently_active = current_mode(&origin);
    if mode == CoordinatedAudioMode::Equalizer {
        at_stage("audio_mode.server_check");
        require_eq_server_supported().await?;
        at_stage("audio_mode.runtime_check");
        if let Some(error) = runtime_diagnostic() { return Err(error.into()); }
        let engine = crate::mpd_engine::MpdEngine::resolve_eq().map_err(|_| "EQ_MPD_RUNTIME_UNAVAILABLE")?;
        if !engine.supports_coordinated_eq() {
            return Err("EQ_MPD_COORDINATED_MODE_UNSUPPORTED".into());
        }
    }
    at_stage("audio_mode.target_configuration");
    let (mut target_config, target_eq, destination) =
        target_mode_configuration(mode, &origin_config, origin_eq.clone())?;
    let target_preset = if mode == CoordinatedAudioMode::Equalizer {
        let preset = desired_preset(&target_eq).map_err(|_| "EQ_PRESET_INVALID")?;
        validate_eq_activation_preset(&preset).map_err(|error| match error {
            EqActivationPresetError::Invalid => "EQ_PRESET_INVALID",
            EqActivationPresetError::UnsafeHeadroom => "EQ_UNSAFE_HEADROOM",
        })?;
        Some(preset)
    } else {
        if currently_active != Some(CoordinatedAudioMode::Direct) {
            crate::mpd_engine::MpdEngine::resolve().map_err(|_| "AUDIO_TRANSITION_MPD_RUNTIME_UNAVAILABLE")?;
        }
        None
    };

    at_stage("audio_mode.playback_check");
    let preflight_status = observe_mode_preflight(
        &app, &origin, source_pid, mode == CoordinatedAudioMode::Equalizer,
    )?;
    if remote.is_some() && preflight_status.state == "play" {
        return Err("REMOTE_AUDIO_PLAYING".into());
    }
    let source_muted = observe_source_mute(&app, &origin, &origin_config)?;
    if mode == CoordinatedAudioMode::Direct {
        target_config.direct_muted = source_muted;
    }
    at_stage("audio_mode.direct_device_check");
    let origin_identity = if origin.access == crate::audio_route::AudioAccess::Exclusive {
        Some(crate::alsa_observation::capture_device_identity(&origin_config.alsa_device)
            .map_err(|reason| crate::alsa_transition_error("coordinated_origin_identity", reason))?)
    } else { None };
    let destination_identity = if mode == CoordinatedAudioMode::Direct {
        Some(crate::alsa_observation::capture_device_identity(&target_config.alsa_device)
            .map_err(|reason| crate::alsa_transition_error("coordinated_destination_identity", reason))?)
    } else { None };
    if origin.access == crate::audio_route::AudioAccess::Exclusive
        && playback_state(&preflight_status.state)? == audio::PlaybackState::Playing
    {
        crate::verify_direct_pcm_owned(
            &app.state::<SupervisorState>().0,
            &origin_config,
            origin_identity.as_ref().ok_or("ALSA_DIRECT_ENDPOINT_IDENTITY_MISSING")?,
        )?;
    }

    at_stage("audio_mode.transition_admission");
    let generation = transaction.begin_audio_transition(
        destination.clone(), config_save_operation::AudioTransitionKind::Equalizer,
    )?;
    let route = transactions.operations.audio_transition_handle(generation);
    if currently_active == Some(mode) {
        let result = persist_idempotent_mode(
            &app, &route, mode, &origin_config, &target_config, &target_eq, &expected_files,
        );
        if result.is_ok() {
            transaction.confirm_audio_transition();
            app.state::<Arc<crate::direct_playback::Gate>>().set_eq_restore_required(false);
        } else if !route.is_current() {
            route.mark_uncertain();
        } else {
            route.fail();
        }
        return result;
    }

    let plex = app.state::<PlexState>().0.lock()
        .map_err(|_| "EQ_QUEUE_UNAVAILABLE")?.clone();
    let sqlite_library = app.state::<SqliteLibraryState>().clone();
    let roots = origin_config.local_folders.clone();
    at_stage("audio_mode.queue_resolve");
    let resolved = resolve_device_switch_queue(
        &app.state::<AudioState>().0, &plex, Some(&sqlite_library), &roots,
    ).await?;
    let watch = app.state::<AudioState>().0.lock()
        .map_err(|_| "EQ_AUDIO_UNAVAILABLE")?.watch_eq_transition();
    let playback = audio::AudioTransitionPlayback::new(
        resolved, audio::TransitionPlaybackContract::CoordinatedMode, Some(watch),
    );
    let mut session = crate::audio_transition::AudioTransitionSession::new(
        &mut transaction, route.clone(), origin.clone(), destination.clone(),
    )?;
    session.attach_playback(playback)?;
    let playback = session.take_playback()?;
    shared_dsp::diagnostics::event(
        "audio_mode.preflight",
        "ok",
        None,
        serde_json::json!({"requested_mode": requested_mode_label(mode)}),
    );
    let app_worker = app.clone();
    let origin_config_worker = origin_config.clone();
    let target_config_worker = target_config.clone();
    let target_eq_worker = target_eq.clone();
    let expected_files_worker = expected_files.clone();
    let route_worker = route.clone();
    let origin_worker = origin.clone();
    let destination_worker = destination.clone();
    let mode_worker = mode;
    let worker = tauri::async_runtime::spawn_blocking(move || {
        let transactions = app_worker.state::<ConfigTransactionState>();
        let Some(_restart) = transactions.try_begin_restart() else {
            let failure = coordinated_flow_error(
                "audio_mode.restart_admission",
                "AUDIO_TRANSITION_CANCELLED".into(),
            );
            return (CoordinatedFlowOutcome::FailedBeforeMutation,
                Some(failure), None, playback);
        };
        // Order the admission of the already validated transaction against
        // revocation. Once admitted, the coordinator owns completion/rollback.
        if remote.as_ref().is_some_and(|request| crate::remote::authorized_effect(&request.current, || Ok(())).is_err()) {
            let failure = coordinated_flow_error("audio_mode.remote_admission", "REMOTE_AUDIO_CHANGED".into());
            return (CoordinatedFlowOutcome::FailedBeforeMutation, Some(failure), None, playback);
        }
        let mut driver = CoordinatedAudioModeDriver {
            app: app_worker.clone(),
            mode: mode_worker,
            remote_request: remote.is_some(),
            origin: Some(origin_worker),
            destination: destination_worker,
            origin_config: origin_config_worker,
            target_config: target_config_worker,
            origin_preset,
            target_preset,
            target_eq: target_eq_worker,
            expected_files: expected_files_worker,
            source_muted,
            route: route_worker,
            playback,
            origin_identity,
            destination_identity,
            journal: None,
            analyzer_capture: None,
            route_changed: false,
            playback_suspended: false,
            resume_attempted: false,
        };
        let (outcome, primary_error) = execute_coordinated_flow(&mut driver);
        let capture = driver.analyzer_capture.take();
        let playback = driver.playback;
        (outcome, primary_error, capture, playback)
    }).await;

    let worker_result = match worker {
        Ok(result) => result,
        Err(_) => {
            session.mark_uncertain();
            return Err("AUDIO_TRANSITION_WORKER_INTERRUPTED".into());
        }
    };
    match worker_result {
        (CoordinatedFlowOutcome::DestinationConfirmed, None, capture, playback) => {
            app.state::<Arc<crate::direct_playback::Gate>>().set_eq_restore_required(false);
            session.restore_playback(playback)?;
            session.confirm_destination();
            resume_mode_analyzer(app.clone(), capture);
            Ok(())
        }
        (flow_outcome, primary_error, capture, playback) => {
            let primary_error = primary_error.unwrap_or_else(|| {
                coordinated_flow_error("audio_mode.result", "AUDIO_TRANSITION_FAILED".into())
            });
            let restore_required = flow_outcome == CoordinatedFlowOutcome::Uncertain
                || (mode == CoordinatedAudioMode::Equalizer
                    && flow_outcome == CoordinatedFlowOutcome::OriginRestored
                    && origin.access == crate::audio_route::AudioAccess::Shared
                    && origin.processing == crate::audio_route::AudioProcessing::Off);
            if restore_required {
                app.state::<Arc<crate::direct_playback::Gate>>().set_eq_restore_required(true);
            }
            let saved_state = playback.saved().map(|saved| saved.state)
                .unwrap_or_else(|| playback_state(&preflight_status.state).unwrap_or(audio::PlaybackState::Stopped));
            session.restore_playback(playback)?;
            match flow_outcome {
                CoordinatedFlowOutcome::FailedBeforeMutation => {
                    session.fail_before_mutation();
                }
                CoordinatedFlowOutcome::OriginRestored => {
                    session.confirm_origin_restored(saved_state);
                    resume_mode_analyzer(app.clone(), capture);
                }
                CoordinatedFlowOutcome::Uncertain => {
                    session.mark_partial_recovery();
                }
                CoordinatedFlowOutcome::DestinationConfirmed => unreachable!("handled above"),
            }
            Err(primary_error.error)
        }
    }
}

/// Direct recovery of Shared EQ while the previous engine is proven absent. Same journal,
/// same destination start, confirmation, queue restore and persistence as a normal
/// transition; there is no origin to capture, suspend, stop or restore.
async fn recover_equalizer_without_origin(
    app: AppHandle,
    transaction: &mut config_save_operation::Transaction<'_>,
    origin_config: AppConfig,
    origin_eq: EqualizerConfig,
    expected_files: crate::audio_transition_journal::ConfigurationSnapshot,
) -> Result<(), String> {
    require_eq_server_supported().await?;
    if let Some(error) = runtime_diagnostic() { return Err(error.into()); }
    let engine = crate::mpd_engine::MpdEngine::resolve_eq().map_err(|_| "EQ_MPD_RUNTIME_UNAVAILABLE")?;
    if !engine.supports_coordinated_eq() { return Err("EQ_MPD_COORDINATED_MODE_UNSUPPORTED".into()); }
    let (target_config, target_eq, destination) =
        target_mode_configuration(CoordinatedAudioMode::Equalizer, &origin_config, origin_eq)?;
    let target_preset = desired_preset(&target_eq).map_err(|_| "EQ_PRESET_INVALID")?;
    validate_eq_activation_preset(&target_preset).map_err(|error| match error {
        EqActivationPresetError::Invalid => "EQ_PRESET_INVALID",
        EqActivationPresetError::UnsafeHeadroom => "EQ_UNSAFE_HEADROOM",
    })?;
    // Intentional silence is carried into the new engine; if it cannot be read the
    // request is refused rather than assumed audible.
    let source_muted = if crate::is_shared_output(&origin_config) {
        let value = crate::shared_volume::read_pipewire_volume()?;
        value.muted || value.value == 0
    } else {
        origin_config.direct_muted
    };
    let transactions = app.state::<ConfigTransactionState>();
    let generation = transaction.begin_audio_transition(
        destination.clone(), config_save_operation::AudioTransitionKind::Equalizer,
    )?;
    let route = transactions.operations.audio_transition_handle(generation);
    let plex = app.state::<PlexState>().0.lock().map_err(|_| "EQ_QUEUE_UNAVAILABLE")?.clone();
    let sqlite_library = app.state::<SqliteLibraryState>().clone();
    let roots = origin_config.local_folders.clone();
    let resolved = match resolve_device_switch_queue(
        &app.state::<AudioState>().0, &plex, Some(&sqlite_library), &roots,
    ).await {
        Ok(resolved) => resolved,
        Err(error) => { route.fail(); return Err(error); }
    };
    let watch = app.state::<AudioState>().0.lock()
        .map_err(|_| "EQ_AUDIO_UNAVAILABLE")?.watch_eq_transition();
    let playback = audio::AudioTransitionPlayback::new(
        resolved, audio::TransitionPlaybackContract::ConfigurationSave, Some(watch),
    );
    let app_worker = app.clone();
    let route_worker = route.clone();
    let worker = tauri::async_runtime::spawn_blocking(move || {
        let transactions = app_worker.state::<ConfigTransactionState>();
        let Some(_restart) = transactions.try_begin_restart() else {
            let failure = coordinated_flow_error("audio_mode.restart_admission", "AUDIO_TRANSITION_CANCELLED".into());
            return (CoordinatedFlowOutcome::FailedBeforeMutation, Some(failure), None, playback);
        };
        let driver = CoordinatedAudioModeDriver {
            app: app_worker.clone(),
            mode: CoordinatedAudioMode::Equalizer,
            remote_request: false,
            origin: None,
            destination,
            origin_config,
            target_config,
            origin_preset: None,
            target_preset: Some(target_preset),
            target_eq,
            expected_files,
            source_muted,
            route: route_worker,
            playback,
            origin_identity: None,
            destination_identity: None,
            journal: None,
            analyzer_capture: None,
            route_changed: false,
            playback_suspended: false,
            resume_attempted: false,
        };
        let mut flow = AbsentOriginFlow::new(driver);
        let (outcome, error) = execute_coordinated_flow(&mut flow);
        let mut driver = flow.effects;
        (outcome, error, driver.analyzer_capture.take(), driver.playback)
    }).await;
    let (outcome, error, capture, mut playback) = match worker {
        Ok(result) => result,
        Err(_) => {
            transaction.mark_audio_transition_uncertain();
            return Err("AUDIO_TRANSITION_WORKER_INTERRUPTED".into());
        }
    };
    match outcome {
        CoordinatedFlowOutcome::DestinationConfirmed => {
            app.state::<Arc<crate::direct_playback::Gate>>().set_eq_restore_required(false);
            transaction.confirm_audio_transition();
            playback.release_queue_after_confirmed_state();
            drop(playback);
            resume_mode_analyzer(app.clone(), capture);
            Ok(())
        }
        CoordinatedFlowOutcome::Uncertain => {
            app.state::<Arc<crate::direct_playback::Gate>>().set_eq_restore_required(true);
            playback.mark_resources_mutating();
            transaction.mark_audio_transition_uncertain();
            Err(error.map(|failure| failure.error).unwrap_or_else(|| "AUDIO_TRANSITION_FAILED".into()))
        }
        CoordinatedFlowOutcome::OriginRestored | CoordinatedFlowOutcome::FailedBeforeMutation => {
            // Safe end state: files rolled back, no engine, queue recoverable again.
            if outcome == CoordinatedFlowOutcome::OriginRestored {
                transaction.fail_audio_transition_after_rollback();
            } else {
                route.fail();
            }
            playback.release_queue_after_confirmed_state();
            drop(playback);
            crate::declare_engine_absence_if_confirmed(&app);
            resume_mode_analyzer(app.clone(), capture);
            Err(error.map(|failure| failure.error).unwrap_or_else(|| "AUDIO_TRANSITION_FAILED".into()))
        }
    }
}

/// Evidence that the engine being left is gone, as opposed to merely not answering.
/// A failed observation (lock, communication, identity) is never absence: only the
/// supervisor owning no process at all, no FIFO in use, an idle DSP and a logical
/// queue that is coherent and declared recoverable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct OriginAbsenceEvidence {
    process_absent: bool,
    eq_pipe_free: bool,
    dsp_idle: bool,
    queue_recoverable: bool,
}

impl OriginAbsenceEvidence {
    fn proven(&self) -> bool {
        self.engine_gone() && self.queue_recoverable
    }

    /// The engine facts alone; after a rollback the queue state is settled by the caller
    /// once its reservation is released.
    fn engine_gone(&self) -> bool {
        self.process_absent && self.eq_pipe_free && self.dsp_idle
    }
}

fn collect_origin_absence_evidence(app: &AppHandle) -> OriginAbsenceEvidence {
    let process_absent = crate::supervisor_confirms_engine_absent(app);
    let eq_pipe_free = app.state::<SupervisorState>().0.lock()
        .map(|supervisor| supervisor.shared_eq_pipe().is_none() && !supervisor.process_may_use_shared_eq_pipe())
        .unwrap_or(false);
    let dsp_idle = matches!(
        app.state::<shared_dsp::State>().snapshot().phase,
        shared_dsp::Phase::Off | shared_dsp::Phase::Error
    );
    crate::declare_engine_absence_if_confirmed(app);
    let queue_recoverable = app.state::<AudioState>().0.lock()
        .map(|audio| audio.engine_unavailable())
        .unwrap_or(false);
    OriginAbsenceEvidence { process_absent, eq_pipe_free, dsp_idle, queue_recoverable }
}

/// The effects a recovery needs from the real driver. Policy (what is skipped, what is
/// never done, what rollback means) lives in `AbsentOriginFlow` and is tested with fakes.
pub(crate) trait AbsentOriginEffects {
    fn capture_logical_playback(&mut self) -> Result<(), String>;
    fn verify_origin_absent(&mut self) -> Result<(), String>;
    fn confirm_engine_unavailable(&mut self) -> Result<(), String>;
    fn begin_pending(&mut self) -> Result<(), String>;
    fn start_destination(&mut self) -> Result<(), String>;
    fn confirm_destination(&mut self) -> Result<(), String>;
    fn restore_destination_paused(&mut self) -> Result<(), String>;
    fn persist_targets(&mut self) -> Result<(), String>;
    fn finish_pending(&mut self) -> Result<(), String>;
    fn stop_partial_destination(&mut self) -> Result<(), String>;
    fn preserve_pending_for_recovery(&mut self) -> Result<(), String>;
    fn rollback_configuration(&mut self) -> Result<(), String>;
}

/// Recovery with a proven-absent origin, expressed over the existing flow contract:
/// nothing is captured from or suspended in an engine that does not exist, nothing
/// is ever resumed, and a failed attempt is not "restored" to a route that cannot be
/// proven. It returns to the safe unavailable state with the files rolled back.
struct AbsentOriginFlow<E: AbsentOriginEffects> {
    effects: E,
    route_changed: bool,
}

/// Test entry point: run the recovery policy over caller-provided effects and report the
/// outcome by name, so integration tests outside this module need no private types.
#[cfg(test)]
pub(crate) fn run_absent_origin_flow(effects: impl AbsentOriginEffects) -> (&'static str, Option<String>) {
    let mut flow = AbsentOriginFlow::new(effects);
    let (outcome, error) = execute_coordinated_flow(&mut flow);
    let name = match outcome {
        CoordinatedFlowOutcome::DestinationConfirmed => "confirmed",
        CoordinatedFlowOutcome::OriginRestored => "rolled_back",
        CoordinatedFlowOutcome::FailedBeforeMutation => "failed_before_mutation",
        CoordinatedFlowOutcome::Uncertain => "uncertain",
    };
    (name, error.map(|failure| failure.error))
}

impl<E: AbsentOriginEffects> AbsentOriginFlow<E> {
    fn new(effects: E) -> Self { Self { effects, route_changed: false } }
}

impl<E: AbsentOriginEffects> CoordinatedFlowDriver for AbsentOriginFlow<E> {
    fn capture_playback(&mut self) -> Result<(), String> { self.effects.capture_logical_playback() }
    fn begin_pending(&mut self) -> Result<(), String> { self.effects.begin_pending() }
    fn suspend_playback(&mut self) -> Result<(), String> { Ok(()) }
    fn stop_origin(&mut self) -> Result<(), String> { self.effects.verify_origin_absent() }
    fn start_destination(&mut self) -> Result<(), String> {
        self.route_changed = true; // start may take effect before returning an error
        self.effects.start_destination()
    }
    fn confirm_destination(&mut self) -> Result<(), String> { self.effects.confirm_destination() }
    fn restore_destination_paused(&mut self) -> Result<(), String> { self.effects.restore_destination_paused() }
    fn persist_targets(&mut self) -> Result<(), String> { self.effects.persist_targets() }
    fn should_resume(&self) -> bool { false }
    fn resume_if_playing(&mut self) -> Result<(), String> { Ok(()) }
    fn finish_pending(&mut self) -> Result<(), String> { self.effects.finish_pending() }
    fn route_may_have_changed(&self) -> bool { self.route_changed }
    fn playback_was_suspended(&self) -> bool { false }
    fn resume_was_attempted(&self) -> bool { false }
    fn pause_after_failed_resume(&mut self) -> Result<(), String> { Ok(()) }
    fn stop_partial_destination(&mut self) -> Result<(), String> { self.effects.stop_partial_destination() }
    fn preserve_pending_for_recovery(&mut self) -> Result<(), String> { self.effects.preserve_pending_for_recovery() }
    fn rollback_configuration(&mut self) -> Result<(), String> { self.effects.rollback_configuration() }
    // There is no origin route to restore. The safe end state is "engine unavailable",
    // confirmed by proving again that nothing owns the engine.
    fn restore_origin(&mut self) -> Result<(), String> { Ok(()) }
    fn restore_origin_paused(&mut self) -> Result<(), String> { Ok(()) }
    fn confirm_origin(&mut self) -> Result<(), String> { self.effects.confirm_engine_unavailable() }
}

impl AbsentOriginEffects for CoordinatedAudioModeDriver {
    fn capture_logical_playback(&mut self) -> Result<(), String> {
        self.check_current()?;
        let audio_state = self.app.state::<AudioState>();
        let mut audio = audio_state.0.lock().map_err(|_| "EQ_AUDIO_UNAVAILABLE")?;
        // Logical cursor and queue only: no query reaches the absent engine.
        if let Err(error) = self.playback.capture(&mut audio) { return Err(error.cause); }
        drop(audio);
        self.capture_analyzer()?;
        self.check_current()
    }

    fn verify_origin_absent(&mut self) -> Result<(), String> {
        self.check_current()?;
        if !collect_origin_absence_evidence(&self.app).proven() {
            return Err("AUDIO_RECOVERY_ORIGIN_NOT_PROVEN_ABSENT".into());
        }
        Ok(())
    }

    fn confirm_engine_unavailable(&mut self) -> Result<(), String> {
        if !collect_origin_absence_evidence(&self.app).engine_gone() {
            return Err("AUDIO_RECOVERY_ENGINE_STATE_UNCONFIRMED".into());
        }
        Ok(())
    }

    fn begin_pending(&mut self) -> Result<(), String> { CoordinatedFlowDriver::begin_pending(self) }
    fn start_destination(&mut self) -> Result<(), String> { CoordinatedFlowDriver::start_destination(self) }
    fn confirm_destination(&mut self) -> Result<(), String> { CoordinatedFlowDriver::confirm_destination(self) }
    fn restore_destination_paused(&mut self) -> Result<(), String> { CoordinatedFlowDriver::restore_destination_paused(self) }
    fn persist_targets(&mut self) -> Result<(), String> { CoordinatedFlowDriver::persist_targets(self) }
    fn finish_pending(&mut self) -> Result<(), String> { CoordinatedFlowDriver::finish_pending(self) }
    fn stop_partial_destination(&mut self) -> Result<(), String> { CoordinatedFlowDriver::stop_partial_destination(self) }
    fn preserve_pending_for_recovery(&mut self) -> Result<(), String> { CoordinatedFlowDriver::preserve_pending_for_recovery(self) }
    fn rollback_configuration(&mut self) -> Result<(), String> { CoordinatedFlowDriver::rollback_configuration(self) }
}

struct CoordinatedAudioModeDriver {
    remote_request: bool,
    app: AppHandle,
    mode: CoordinatedAudioMode,
    /// None only for a recovery whose origin engine is proven absent: no origin is fabricated.
    origin: Option<crate::audio_route::AudioRoute>,
    destination: crate::audio_route::AudioRoute,
    origin_config: AppConfig,
    target_config: AppConfig,
    origin_preset: Option<EqPreset>,
    target_preset: Option<EqPreset>,
    target_eq: EqualizerConfig,
    expected_files: crate::audio_transition_journal::ConfigurationSnapshot,
    source_muted: bool,
    route: config_save_operation::AudioTransitionHandle,
    playback: audio::AudioTransitionPlayback,
    origin_identity: Option<crate::alsa_observation::DeviceIdentity>,
    destination_identity: Option<crate::alsa_observation::DeviceIdentity>,
    journal: Option<crate::audio_transition_journal::AudioTransitionJournal>,
    analyzer_capture: Option<analyzer::AnalyzerOwner>,
    route_changed: bool,
    playback_suspended: bool,
    resume_attempted: bool,
}

impl CoordinatedAudioModeDriver {
    fn origin_is_exclusive(&self) -> bool {
        self.origin.as_ref().is_some_and(|origin| origin.access == crate::audio_route::AudioAccess::Exclusive)
    }

    fn check_current(&self) -> Result<(), String> {
        let tx = self.app.state::<ConfigTransactionState>();
        if tx.shutdown_requested() { return Err("AUDIO_TRANSITION_CANCELLED".into()); }
        if self.playback.watch().is_some_and(|watch| !watch.current()) {
            return Err("AUDIO_TRANSITION_SUPERSEDED".into());
        }
        Ok(())
    }

    fn stop_supervisor_and_dsp(&self) -> Result<(), String> {
        let supervisor_state = self.app.state::<SupervisorState>();
        {
            let mut supervisor = supervisor_state.0.lock().map_err(|_| "EQ_SUPERVISOR_UNAVAILABLE")?;
            supervisor.stop()?;
            supervisor.confirm_eq_fifo_release()?;
            if supervisor.process_may_use_shared_eq_pipe() {
                return Err("EQ_FIFO_USE_UNCONFIRMED".into());
            }
        }
        self.app.state::<shared_dsp::State>()
            .for_route(&self.route)
            .stop()
            .map_err(|error| error.to_string())
    }

    fn wait_for_released_direct_device(&self, identity: Option<&crate::alsa_observation::DeviceIdentity>) -> Result<(), String> {
        if let Some(identity) = identity {
            crate::alsa_observation::wait_for_pcm_release(identity, std::time::Duration::from_secs(10))
                .map_err(|reason| crate::alsa_transition_error("coordinated_pcm_release", reason))?;
        }
        Ok(())
    }

    fn start_eq_pipeline(&self, config: &AppConfig, preset: &EqPreset) -> Result<(), String> {
        if !crate::is_shared_output(config) { return Err("EQ_SHARED_ONLY".into()); }
        validate_eq_activation_preset(preset).map_err(|error| match error {
            EqActivationPresetError::Invalid => "EQ_PRESET_INVALID",
            EqActivationPresetError::UnsafeHeadroom => "EQ_UNSAFE_HEADROOM",
        })?;
        let dsp = self.app.state::<shared_dsp::State>();
        let admitted = dsp.for_route(&self.route);
        let prepared = coordinated_flow_step("audio_mode.eq_dsp_prepare", || {
            admitted.prepare(preset.clone(), failure_callback(&self.app))
                .map_err(|error| error.to_string())
        }).map_err(|failure| failure.error)?;
        coordinated_flow_step("audio_mode.eq_dsp_prepared_verify", || {
            if dsp.verify_prepared(&prepared) && self.route.is_current() {
                Ok(())
            } else {
                Err("EQ_CANCELLED".into())
            }
        }).map_err(|failure| failure.error)?;
        let reservation = coordinated_flow_step("audio_mode.eq_fifo_reserve", || {
            admitted.reserve(&prepared, self.route.generation())
                .map_err(|error| error.to_string())
        }).map_err(|failure| failure.error)?;
        coordinated_flow_step("audio_mode.eq_check_before_mpd_start", || self.check_current())
            .map_err(|failure| failure.error)?;
        coordinated_flow_step("audio_mode.eq_mpd_start", || {
            self.app.state::<SupervisorState>().0
                .lock().map_err(|_| "EQ_SUPERVISOR_UNAVAILABLE".to_string())?
                .start_reserved_eq_output(config, reservation, self.source_muted)
                .map(|_| ())
        }).map_err(|failure| failure.error)?;
        coordinated_flow_step("audio_mode.eq_check_after_mpd_start", || self.check_current())
            .map_err(|failure| failure.error)?;
        coordinated_flow_step("audio_mode.eq_dsp_commit", || {
            admitted.commit().map_err(|error| error.to_string())
        }).map_err(|failure| failure.error)?;
        coordinated_flow_step("audio_mode.eq_route_confirm", || {
            let expected = if config == &self.target_config {
                &self.destination
            } else {
                self.origin.as_ref().ok_or("AUDIO_TRANSITION_ORIGIN_ABSENT")?
            };
            self.confirm_route(expected)
        }).map_err(|failure| failure.error)
    }

    fn confirm_route(&self, expected: &crate::audio_route::AudioRoute) -> Result<(), String> {
        let (route, _, _) = confirmed_mode_source(&self.app)?;
        if &route != expected {
            return Err("AUDIO_TRANSITION_ROUTE_CONFIRMATION_FAILED".into());
        }
        Ok(())
    }

    fn capture_analyzer(&mut self) -> Result<(), String> {
        let analyzer_state = self.app.state::<AnalyzerState>();
        let (capture, result) = analyzer_state.0.lock()
            .map_err(|_| "EQ_ANALYZER_UNAVAILABLE")?
            .suspend_for_output_switch(&self.app);
        self.analyzer_capture = capture;
        result.map_err(|_| "EQ_ANALYZER_UNAVAILABLE".into())
    }

    fn current_status_and_input(&self) -> Result<audio::PlaybackStatus, String> {
        self.check_current()?;
        let (route, pid, observation) = confirmed_mode_source(&self.app)?;
        let origin = self.origin.as_ref().ok_or("AUDIO_TRANSITION_ORIGIN_ABSENT")?;
        if &route != origin { return Err("AUDIO_TRANSITION_SOURCE_CHANGED".into()); }
        if self.origin_preset.is_some()
            && self.app.state::<shared_dsp::State>().snapshot().applied != self.origin_preset
        {
            return Err("AUDIO_TRANSITION_EQ_CONFIGURATION_DIVERGED".into());
        }
        let audio_state = self.app.state::<AudioState>();
        let audio = audio_state.0.lock().map_err(|_| "EQ_AUDIO_UNAVAILABLE")?;
        audio.ensure_queue_persisted()?;
        audio.ensure_startup_queue_ready()?;
        let status = audio.get_telemetry_status()?;
        let tracks = audio.get_queue();
        let actual = audio::AudioEngine::capture_mpd_queue_structure(&audio.local_album_socket_path())
            .map_err(|_| "AUDIO_TRANSITION_QUEUE_UNCONFIRMED")?;
        if actual.entries.len() != tracks.len()
            || tracks.iter().zip(&actual.entries).any(|(track, entry)| !audio::queue_entry_matches_track(entry, track))
        {
            return Err("AUDIO_TRANSITION_QUEUE_CHANGED".into());
        }
        if status.current_media.as_ref().is_some_and(|_| playback_queue_index(&status).is_none_or(|index| index >= tracks.len())) {
            return Err("AUDIO_TRANSITION_QUEUE_CONTEXT_UNCONFIRMED".into());
        }
        let socket = audio.local_album_socket_path();
        drop(audio);
        if self.destination.processing == crate::audio_route::AudioProcessing::Equalizer
            && origin.processing != crate::audio_route::AudioProcessing::Equalizer
            && status.current_media.is_some()
        {
            let transport = crate::signal_processing::read_output_transport(std::path::Path::new(&socket), pid);
            validate_selected_eq_input(&status, transport.as_ref())?;
        }
        if observation.operation != crate::audio_route::RouteOperationState::Stable {
            return Err("AUDIO_TRANSITION_SOURCE_CHANGED".into());
        }
        Ok(status)
    }

    fn publish_target_configuration(&self) -> Result<(), String> {
        let config_state = self.app.state::<ConfigState>();
        let mut config = config_state.0.lock()
            .map_err(|_| "EQ_CONFIG_UNAVAILABLE")?;
        if *config != self.origin_config {
            return Err("AUDIO_TRANSITION_CONFIG_DIVERGED".into());
        }
        *config = self.target_config.clone();
        self.app.state::<Arc<direct_playback::Gate>>().commit_choice(&self.target_config);
        Ok(())
    }

    fn restore_published_origin_configuration(&self) {
        if let Ok(mut config) = self.app.state::<ConfigState>().0.lock() {
            *config = self.origin_config.clone();
        }
        self.app.state::<Arc<direct_playback::Gate>>().commit_choice(&self.origin_config);
    }

    fn preserve_mute_on_route(&self, route: &crate::audio_route::AudioRoute) -> Result<(), String> {
        if !self.source_muted || route.access != crate::audio_route::AudioAccess::Shared {
            return Ok(());
        }
        let backend = self.app.state::<SupervisorState>().0.lock()
            .map_err(|_| "AUDIO_TRANSITION_VOLUME_UNAVAILABLE")?
            .shared_volume_backend();
        if backend == Some(crate::shared_volume::SharedVolumeBackend::PipeWire) {
            let status = crate::shared_volume::read_pipewire_volume()?;
            if !status.muted && status.value != 0 {
                return Err("AUDIO_TRANSITION_CANNOT_PRESERVE_MUTE_ON_SHARED_OUTPUT".into());
            }
        } else {
            let audio_state = self.app.state::<AudioState>();
            let audio = audio_state.0.lock().map_err(|_| "AUDIO_TRANSITION_VOLUME_UNAVAILABLE")?;
            audio.set_volume(0)?;
            if audio.observed_software_volume()? != 0 {
                return Err("AUDIO_TRANSITION_MUTE_UNCONFIRMED".into());
            }
        }
        Ok(())
    }
}

impl CoordinatedFlowDriver for CoordinatedAudioModeDriver {
    fn begin_pending(&mut self) -> Result<(), String> {
        self.check_current()?;
        crate::audio_transition_journal::AudioTransitionJournal::ensure_no_recovery_pending()?;
        let config_bytes = serde_json::to_vec_pretty(&self.target_config)
            .map_err(|_| "AUDIO_TRANSITION_CONFIG_SERIALIZE_FAILED")?;
        let equalizer_bytes = serde_json::to_vec_pretty(&self.target_eq)
            .map_err(|_| "AUDIO_TRANSITION_EQ_SERIALIZE_FAILED")?;
        let target = match self.mode {
            CoordinatedAudioMode::Direct => crate::audio_transition_journal::AudioModeTarget::Direct,
            CoordinatedAudioMode::Equalizer => crate::audio_transition_journal::AudioModeTarget::Equalizer,
        };
        self.journal = Some(if self.origin.is_none() {
            crate::audio_transition_journal::AudioTransitionJournal::begin_expected_absent_origin(
                self.route.generation(), target, &self.expected_files, &config_bytes, &equalizer_bytes,
            )?
        } else {
            crate::audio_transition_journal::AudioTransitionJournal::begin_expected(
                self.route.generation(), target, &self.expected_files, &config_bytes, &equalizer_bytes,
            )?
        });
        Ok(())
    }

    fn capture_playback(&mut self) -> Result<(), String> {
        self.check_current()?;
        let status = self.current_status_and_input()?;
        if self.remote_request && status.state == "play" {
            return Err("REMOTE_AUDIO_PLAYING".into());
        }
        let audio_state = self.app.state::<AudioState>();
        let mut audio = audio_state.0.lock().map_err(|_| "EQ_AUDIO_UNAVAILABLE")?;
        let captured = self.playback.capture(&mut audio);
        if let Err(error) = captured { return Err(error.cause); }
        if let Some(saved) = self.playback.saved() {
            if playback_state(&status.state)? != saved.state {
                return Err("AUDIO_TRANSITION_PLAYBACK_CHANGED".into());
            }
            if status.current_media.is_some() != saved.selected_track {
                return Err("AUDIO_TRANSITION_TRACK_SELECTION_CHANGED".into());
            }
            if status.current_media.is_some()
                && playback_queue_index(&status) != Some(saved.queue_index)
            {
                return Err("AUDIO_TRANSITION_TRACK_CHANGED".into());
            }
            if status.current_media.is_some() && saved.elapsed + 0.25 < status.elapsed {
                return Err("AUDIO_TRANSITION_TRACK_CHANGED".into());
            }
        } else if playback_state(&status.state)? != audio::PlaybackState::Stopped {
            return Err("AUDIO_TRANSITION_PLAYBACK_CONTEXT_UNAVAILABLE".into());
        }
        drop(audio);
        self.check_current()
    }

    fn suspend_playback(&mut self) -> Result<(), String> {
        self.check_current()?;
        // Pending is durable now. Revalidate the selected track and refresh
        // elapsed immediately before the stop, since MPD may advance naturally
        // while the journal write is synced.
        let status = self.current_status_and_input()?;
        if let Some(mut saved) = self.playback.saved() {
            if playback_state(&status.state)? != saved.state {
                return Err("AUDIO_TRANSITION_PLAYBACK_CHANGED".into());
            }
            if status.current_media.is_some() != saved.selected_track {
                return Err("AUDIO_TRANSITION_TRACK_SELECTION_CHANGED".into());
            }
            if status.current_media.is_some()
                && playback_queue_index(&status) != Some(saved.queue_index)
            {
                return Err("AUDIO_TRANSITION_TRACK_CHANGED".into());
            }
            if saved.state == audio::PlaybackState::Playing {
                if status.elapsed + 0.25 < saved.elapsed {
                    return Err("AUDIO_TRANSITION_TRACK_CHANGED".into());
                }
            } else if (saved.elapsed - status.elapsed).abs() > 0.25 {
                return Err("AUDIO_TRANSITION_PLAYBACK_CHANGED".into());
            }
            saved.elapsed = status.elapsed;
            self.playback.update_coordinated_snapshot(saved)?;
        } else if playback_state(&status.state)? != audio::PlaybackState::Stopped {
            return Err("AUDIO_TRANSITION_PLAYBACK_CONTEXT_UNAVAILABLE".into());
        }

        let audio_state = self.app.state::<AudioState>();
        let mut audio = audio_state.0.lock().map_err(|_| "EQ_AUDIO_UNAVAILABLE")?;
        self.playback.mark_resources_mutating();
        match self.playback.suspend_coordinated_mode(&mut audio) {
            Ok(attempted) => self.playback_suspended = attempted,
            Err(error) => {
                self.playback_suspended = error.suspend_attempted;
                return Err(error.cause);
            }
        }
        drop(audio);
        self.capture_analyzer()?;
        self.check_current()
    }

    fn stop_origin(&mut self) -> Result<(), String> {
        self.check_current()?;
        self.route_changed = true; // start/stop may take effect before returning an error.
        self.stop_supervisor_and_dsp()?;
        let release_identity = if self.origin_is_exclusive() {
            self.origin_identity.as_ref()
        } else {
            self.destination_identity.as_ref()
        };
        self.wait_for_released_direct_device(release_identity)
    }

    fn start_destination(&mut self) -> Result<(), String> {
        self.check_current()?;
        match self.mode {
            CoordinatedAudioMode::Direct => {
                self.app.state::<SupervisorState>().0
                    .lock().map_err(|_| "AUDIO_TRANSITION_SUPERVISOR_UNAVAILABLE")?
                    .start(&self.target_config)?;
            }
            CoordinatedAudioMode::Equalizer => {
                self.start_eq_pipeline(&self.target_config, self.target_preset.as_ref().ok_or("EQ_PRESET_INVALID")?)?;
            }
        }
        self.check_current()
    }

    fn confirm_destination(&mut self) -> Result<(), String> {
        self.check_current()?;
        self.confirm_route(&self.destination)
    }

    fn restore_destination_paused(&mut self) -> Result<(), String> {
        self.check_current()?;
        let audio_state = self.app.state::<AudioState>();
        let mut audio = audio_state.0.lock().map_err(|_| "EQ_AUDIO_UNAVAILABLE")?;
        match self.playback.restore_destination_paused(&mut audio)? {
            audio::DeviceSwitchRestoreOutcome::Complete => {
                drop(audio);
                self.preserve_mute_on_route(&self.destination)
            }
            audio::DeviceSwitchRestoreOutcome::PositionNotRestored => Err("EQ_POSITION_NOT_RESTORED".into()),
        }
    }

    fn persist_targets(&mut self) -> Result<(), String> {
        self.check_current()?;
        let journal = self.journal.as_mut().ok_or("AUDIO_TRANSITION_JOURNAL_UNAVAILABLE")?;
        let config_bytes = serde_json::to_vec_pretty(&self.target_config)
            .map_err(|_| "AUDIO_TRANSITION_CONFIG_SERIALIZE_FAILED")?;
        let equalizer_bytes = serde_json::to_vec_pretty(&self.target_eq)
            .map_err(|_| "AUDIO_TRANSITION_EQ_SERIALIZE_FAILED")?;
        journal.persist_config_target(&config_bytes)?;
        journal.persist_equalizer_target(&equalizer_bytes)?;
        journal.commit()?;
        self.publish_target_configuration()
    }

    fn should_resume(&self) -> bool {
        self.playback.saved().is_some_and(|saved| saved.state == audio::PlaybackState::Playing)
    }

    fn resume_if_playing(&mut self) -> Result<(), String> {
        self.check_current()?;
        self.resume_attempted = true;
        let result = {
            let audio_state = self.app.state::<AudioState>();
            let mut audio = audio_state.0.lock().map_err(|_| "EQ_AUDIO_UNAVAILABLE")?;
            self.playback.resume_coordinated_route(&mut audio, &self.route)?
        };
        if result != "resumed" { return Err("AUDIO_TRANSITION_RESUME_NOT_CONFIRMED".into()); }
        match self.mode {
            CoordinatedAudioMode::Direct => {
                crate::verify_direct_pcm_owned(
                    &self.app.state::<SupervisorState>().0,
                    &self.target_config,
                    self.destination_identity.as_ref().ok_or("ALSA_DIRECT_ENDPOINT_IDENTITY_MISSING")?,
                )?;
            }
            CoordinatedAudioMode::Equalizer => self.confirm_route(&self.destination)?,
        }
        self.check_current()
    }

    fn finish_pending(&mut self) -> Result<(), String> {
        self.check_current()?;
        self.journal.as_mut().ok_or("AUDIO_TRANSITION_JOURNAL_UNAVAILABLE")?.finish()?;
        self.journal = None;
        Ok(())
    }

    fn route_may_have_changed(&self) -> bool { self.route_changed }
    fn playback_was_suspended(&self) -> bool { self.playback_suspended }
    fn resume_was_attempted(&self) -> bool { self.resume_attempted }

    fn pause_after_failed_resume(&mut self) -> Result<(), String> {
        let audio_state = self.app.state::<AudioState>();
        let mut audio = audio_state.0.lock().map_err(|_| "EQ_AUDIO_UNAVAILABLE")?;
        audio.pause_coordinated_route(&self.route)
    }

    fn stop_partial_destination(&mut self) -> Result<(), String> {
        self.stop_supervisor_and_dsp()?;
        let identity = if self.destination.access == crate::audio_route::AudioAccess::Exclusive {
            self.destination_identity.as_ref()
        } else if self.origin_is_exclusive() {
            self.origin_identity.as_ref()
        } else {
            None
        };
        self.wait_for_released_direct_device(identity)?;
        Ok(())
    }

    fn preserve_pending_for_recovery(&mut self) -> Result<(), String> {
        self.journal.as_mut()
            .ok_or("AUDIO_TRANSITION_JOURNAL_UNAVAILABLE")?
            .preserve_pending_for_recovery()
    }

    fn rollback_configuration(&mut self) -> Result<(), String> {
        let Some(journal) = self.journal.as_ref() else { return Ok(()); };
        journal.rollback_configuration()?;
        self.restore_published_origin_configuration();
        self.journal = None;
        Ok(())
    }

    fn restore_origin(&mut self) -> Result<(), String> {
        self.check_current()?;
        let origin = self.origin.clone().ok_or("AUDIO_TRANSITION_ORIGIN_ABSENT")?;
        match origin.access {
            crate::audio_route::AudioAccess::Exclusive => {
                self.wait_for_released_direct_device(self.origin_identity.as_ref())?;
                self.app.state::<Arc<direct_playback::Gate>>().commit_choice(&self.origin_config);
                self.app.state::<SupervisorState>().0
                    .lock().map_err(|_| "AUDIO_TRANSITION_SUPERVISOR_UNAVAILABLE")?
                    .start(&self.origin_config)?;
            }
            crate::audio_route::AudioAccess::Shared
                if origin.processing == crate::audio_route::AudioProcessing::Equalizer =>
            {
                self.start_eq_pipeline(&self.origin_config, self.origin_preset.as_ref().ok_or("EQ_PRESET_INVALID")?)?;
            }
            crate::audio_route::AudioAccess::Shared => {
                self.app.state::<SupervisorState>().0
                    .lock().map_err(|_| "AUDIO_TRANSITION_SUPERVISOR_UNAVAILABLE")?
                    .start_shared_eq_output(&self.origin_config, None, false)?;
            }
        }
        self.confirm_route(&origin)?;
        self.preserve_mute_on_route(&origin)
    }

    fn restore_origin_paused(&mut self) -> Result<(), String> {
        let audio_state = self.app.state::<AudioState>();
        let mut audio = audio_state.0.lock().map_err(|_| "EQ_AUDIO_UNAVAILABLE")?;
        match self.playback.restore_origin_paused(&mut audio)? {
            audio::DeviceSwitchRestoreOutcome::Complete => Ok(()),
            audio::DeviceSwitchRestoreOutcome::PositionNotRestored => Err("EQ_POSITION_NOT_RESTORED".into()),
        }
    }

    fn confirm_origin(&mut self) -> Result<(), String> {
        self.confirm_route(self.origin.as_ref().ok_or("AUDIO_TRANSITION_ORIGIN_ABSENT")?)
    }
}

async fn set_route_admitted(
    app: &AppHandle,
    preset: Option<EqPreset>,
    resume_requested: bool,
    route: config_save_operation::AudioTransitionHandle,
) -> Result<(), String> {
    let preflight_started = std::time::Instant::now();
    let watch = if resume_requested {
        Some(
            app.state::<AudioState>()
                .0
                .lock()
                .map_err(|_| "EQ_AUDIO_UNAVAILABLE")?
                .watch_eq_transition(),
        )
    } else {
        None
    };
    let transactions = app.state::<ConfigTransactionState>();
    if transactions.shutdown_requested() {
        return Err("EQ_CANCELLED".into());
    }
    let config = shared_config(app)?;
    shared_dsp::diagnostics::event(
        "audio.route_selected",
        "info",
        Some(preflight_started.elapsed().as_millis()),
        serde_json::json!({
            "route": match config.audio_output_type.as_str() { "pipewire" => "pipewire_shared", "shared" => "shared", "alsa" => "alsa_direct", _ => "other" },
            "eq_route_supported": crate::is_shared_output(&config),
        }),
    );
    managed_save_intent::check_startup(&MpdSupervisor::sonante_config_dir())?;
    let supervisor_state = app.state::<SupervisorState>();
    let (current_pipe, mpd_may_use_eq_pipe) = {
        let supervisor = supervisor_state
            .0
            .lock()
            .map_err(|_| "EQ_SUPERVISOR_UNAVAILABLE")?;
        (
            supervisor.shared_eq_pipe(),
            supervisor.process_may_use_shared_eq_pipe(),
        )
    };
    if preset.is_none() && current_pipe.is_none() && !mpd_may_use_eq_pipe {
        let worker = app.clone();
        return tauri::async_runtime::spawn_blocking(move || {
            worker
                .state::<shared_dsp::State>()
                .for_route(&route).stop()
                .map_err(|e| e.to_string())
        })
        .await
        .map_err(|_| "EQ_STOP_FAILED")?;
    }
    shared_dsp::diagnostics::event(
        "route.preflight",
        "ok",
        Some(preflight_started.elapsed().as_millis()),
        serde_json::json!({"enabling": preset.is_some(), "existing_eq_pipe": current_pipe.is_some() || mpd_may_use_eq_pipe}),
    );
    let plex = app
        .state::<PlexState>()
        .0
        .lock()
        .map_err(|_| "EQ_QUEUE_UNAVAILABLE")?
        .clone();
    let sqlite_library = app.state::<SqliteLibraryState>().clone();
    let queue_started = std::time::Instant::now();
    let resolved = match resolve_device_switch_queue(&app.state::<AudioState>().0, &plex, Some(&sqlite_library), &config.local_folders).await {
        Ok(q) => {
            shared_dsp::diagnostics::event("route.queue_resolved", "ok", Some(queue_started.elapsed().as_millis()), serde_json::json!({"resolved": true}));
            q
        },
        Err(e) => {
            shared_dsp::diagnostics::event("route.queue_resolved", "error", Some(queue_started.elapsed().as_millis()), serde_json::json!({"code": shared_dsp::diagnostics::failure_cause(&e)}));
            return Err(e);
        }
    };
    let worker = app.clone();
    let switch_started = std::time::Instant::now();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut playback = audio::AudioTransitionPlayback::new(
            resolved,
            audio::TransitionPlaybackContract::Equalizer,
            watch,
        );
        let result = switch_output(&worker, &config, &mut playback, preset, &route);
        if result.is_ok() {
            route.confirm();
        } else {
            route.fail();
        }
        result
    })
    .await
    .map_err(|_| "EQ_SWITCH_FAILED")?;
    shared_dsp::diagnostics::event(
        "route.switch",
        if result.is_ok() { "ok" } else { "error" },
        Some(switch_started.elapsed().as_millis()),
        serde_json::json!({"code": if result.is_ok() { "confirmed" } else { "switch_failed" }}),
    );
    let final_state = app.state::<shared_dsp::State>().snapshot();
    shared_dsp::diagnostics::event(
        "dsp.final_state",
        if result.is_ok() && final_state.verified { "confirmed" } else { "unconfirmed" },
        Some(switch_started.elapsed().as_millis()),
        serde_json::json!({
            "phase": final_state.phase,
            "verified": final_state.verified,
            "preset_present": final_state.applied.is_some(),
            "error": final_state.error,
        }),
    );
    result
}

fn prepare_eq_after_playback_suspension<T>(
    snapshot: Option<audio::DeviceSwitchSnapshot>,
    prepare: impl FnOnce() -> Result<T, String>,
    restore_paused: impl FnOnce(Option<audio::DeviceSwitchSnapshot>) -> Result<(), String>,
) -> Result<T, (String, Result<(), String>)> {
    match prepare() {
        Ok(prepared) => Ok(prepared),
        Err(cause) => Err((cause, restore_paused(snapshot))),
    }
}

fn restore_transition_destination_paused(
    app: &AppHandle,
    playback: &mut audio::AudioTransitionPlayback,
) -> Result<(), String> {
    let state = app.state::<AudioState>();
    let mut audio = state.0.lock().map_err(|_| "EQ_AUDIO_UNAVAILABLE")?;
    let outcome = playback.restore_destination_paused(&mut audio)?;
    match outcome {
        audio::DeviceSwitchRestoreOutcome::Complete => Ok(()),
        audio::DeviceSwitchRestoreOutcome::PositionNotRestored => Err("EQ_POSITION_NOT_RESTORED".into()),
    }
}

fn restore_transition_origin_paused(
    app: &AppHandle,
    playback: &mut audio::AudioTransitionPlayback,
) -> Result<(), String> {
    let state = app.state::<AudioState>();
    let mut audio = state.0.lock().map_err(|_| "EQ_AUDIO_UNAVAILABLE")?;
    let outcome = playback.restore_origin_paused(&mut audio)?;
    match outcome {
        audio::DeviceSwitchRestoreOutcome::Complete => Ok(()),
        audio::DeviceSwitchRestoreOutcome::PositionNotRestored => Err("EQ_POSITION_NOT_RESTORED".into()),
    }
}

fn switch_output(
    app: &AppHandle,
    config: &AppConfig,
    playback: &mut audio::AudioTransitionPlayback,
    preset: Option<EqPreset>,
    route: &config_save_operation::AudioTransitionHandle,
) -> Result<(), String> {
    let switch_started = std::time::Instant::now();
    let tx = app.state::<ConfigTransactionState>();
    let supervisor = app.state::<SupervisorState>();
    let dsp = app.state::<shared_dsp::State>();
    let is_enabling = preset.is_some();
    let failure_stage = Cell::new("transition_admission");
    let failure_logged = Cell::new(false);
    let result = (|| {
        failure_stage.set("restart_admission");
        let _restart = tx.try_begin_restart().ok_or("EQ_CANCELLED")?;
        failure_stage.set("shared_route_validation");
        shared_config(app)?;
        failure_stage.set("transition_superseded_check");
        if playback.watch().is_some_and(|watch| !watch.current()) {
            return Err("EQ_SUPERSEDED".into());
        }
        let audio = app.state::<AudioState>();
        let supervisor = app.state::<SupervisorState>();
        audio
            .0
            .lock()
            .map_err(|_| "EQ_AUDIO_UNAVAILABLE")?
            .invalidate_playback_intents();
        let preparation = {
            failure_stage.set("playback_suspension");
            let mut audio = audio
                .0
                .lock()
                .map_err(|_| "EQ_AUDIO_UNAVAILABLE")?;
            playback.capture(&mut audio)
        };
        let snapshot = match preparation {
            Ok(s) => {
                shared_dsp::diagnostics::event("playback.suspended", "ok", Some(switch_started.elapsed().as_millis()), serde_json::json!({}));
                s
            }
            Err(error) => {
                shared_dsp::diagnostics::event("playback.suspended", "error", Some(switch_started.elapsed().as_millis()), serde_json::json!({"code": shared_dsp::diagnostics::failure_cause(&error.cause)}));
                if error.snapshot.is_some() {
                    return Err(error_with_rollback(
                        error.cause,
                        restore_prepared_playback(error.snapshot, Some(playback.queue()), &audio),
                    ));
                }
                return Err(error.cause);
            }
        };
        let analyzer_state = app.state::<AnalyzerState>();
        let suspended = {
            failure_stage.set("analyzer_suspension");
            let mut analyzer = analyzer_state
                .0
                .lock()
                .map_err(|_| "EQ_ANALYZER_UNAVAILABLE");
            analyzer
                .as_mut()
                .map(|a| a.suspend_for_output_switch(app))
                .map_err(|e| *e)
        };
        let (capture, _) = match suspended {
            Ok(value) => value,
            Err(_) => {
                return Err(error_with_rollback(
                    "EQ_ANALYZER_UNAVAILABLE".into(),
                    restore_transition_origin_paused(app, playback),
                ))
            }
        };
        shared_dsp::diagnostics::event("analyzer.suspended", "ok", Some(switch_started.elapsed().as_millis()), serde_json::json!({}));
        let mut resume = AnalyzerSwitchResume::new(|capture| {
            app.state::<AnalyzerState>()
                .0
                .lock()
                .map_err(|_| "EQ_ANALYZER_UNAVAILABLE".to_string())?
                .resume_after_output_switch(capture, app, || tx.shutdown_requested())
        });
        resume.capture = capture;

        // The PipeWire/ALSA admission must observe a quiescent Sonante stream.
        // Starting Camilla while the previous MPD output is still playing can
        // expose an incomplete `/proc/asound/.../streamN` report and falsely
        // reject the selected AUX stereo sink. The queue has already been
        // captured and stopped above; prepare only after that point.
        let prepared = if let Some(preset) = preset {
            failure_stage.set("dsp_prepare");
            let prepare_started = std::time::Instant::now();
            shared_dsp::diagnostics::event(
                "route.dsp_prepare",
                "started",
                Some(switch_started.elapsed().as_millis()),
                serde_json::json!({"playback_suspended": true}),
            );
            let worker = app.clone();
            let callback = failure_callback(app);
            match prepare_eq_after_playback_suspension(
                snapshot,
                || {
                    worker
                        .state::<shared_dsp::State>()
                        .for_route(route).prepare(preset, callback)
                        .map_err(|error| error.to_string())
                },
                |_| restore_transition_origin_paused(app, playback),
            ) {
                Ok(prepared) => {
                    shared_dsp::diagnostics::event(
                        "route.dsp_prepare",
                        "ok",
                        Some(prepare_started.elapsed().as_millis()),
                        serde_json::json!({"generation": prepared.generation}),
                    );
                    Some(prepared)
                }
                Err((cause, rollback)) => {
                    shared_dsp::diagnostics::event(
                        "route.dsp_prepare",
                        "error",
                        Some(prepare_started.elapsed().as_millis()),
                        serde_json::json!({
                            "code": shared_dsp::diagnostics::failure_cause(&cause),
                            "queue_restored_paused": rollback.is_ok(),
                        }),
                    );
                    return Err(error_with_rollback(cause, resume.after_rollback(rollback)));
                }
            }
        } else {
            None
        };
        let pipe = prepared.as_ref().map(|p| p.pipe.clone());
        let mut reservation = None;
        let changed = Cell::new(false);
        let applied = (|| {
            failure_stage.set("transition_cancellation_check");
            if tx.shutdown_requested() {
                return Err("EQ_CANCELLED".into());
            }
            failure_stage.set("dsp_prepared_validation");
            if prepared.as_ref().is_some_and(|p| !dsp.verify_prepared(p)) {
                shared_dsp::diagnostics::event(
                    "dsp.prepared_validation",
                    "error",
                    Some(switch_started.elapsed().as_millis()),
                    serde_json::json!({"code": "prepared_generation_unconfirmed"}),
                );
                return Err("EQ_CANCELLED".into());
            }
            if prepared.is_some() {
                shared_dsp::diagnostics::event(
                    "dsp.prepared_validation",
                    "ok",
                    Some(switch_started.elapsed().as_millis()),
                    serde_json::json!({"generation_bound": true}),
                );
            }
            // Reservation refusal follows the existing paused queue rollback path.
            if let Some(prepared)=prepared.as_ref(){
                failure_stage.set("dsp_fifo_reserve");
                reservation=Some(dsp.for_route(route).reserve(prepared,route.generation()).map_err(|e|e.to_string())?);
            }
            // Mark before the first process/output mutation (including DSP
            // stop); successful rollback can later refine this to Failed.
            route.mark_uncertain();
            changed.set(true); // start may stop the old process before failing.
            failure_stage.set("mpd_eq_output_start");
            let mpd_started = std::time::Instant::now();
            let output_result = {
                let mut supervisor=supervisor.0.lock().map_err(|_| "EQ_SUPERVISOR_UNAVAILABLE")?;
                if let Some(reservation)=reservation.take(){supervisor.start_reserved_eq_output(config,reservation,false)}
                else {supervisor.start_shared_eq_output(config,None,false)}
            };
            if let Err(error) = output_result {
                shared_dsp::diagnostics::event("mpd.eq_output_start", "error", Some(mpd_started.elapsed().as_millis()), serde_json::json!({"code": shared_dsp::diagnostics::failure_cause(&error), "enabling": is_enabling}));
                return Err(error);
            }
            shared_dsp::diagnostics::event("mpd.eq_output_start", "ok", Some(mpd_started.elapsed().as_millis()), serde_json::json!({"enabling": is_enabling}));
            if pipe.is_none() {
                failure_stage.set("dsp_stop_after_mpd_release");
                {supervisor.0.lock().map_err(|_|"EQ_SUPERVISOR_UNAVAILABLE")?.confirm_eq_fifo_release()?;}
                dsp.for_route(route).stop().map_err(|e|e.to_string())?;
            }
            if tx.shutdown_requested() {
                return Err("EQ_CANCELLED".into());
            }
            failure_stage.set("playback_position_restore");
            let restore_started = std::time::Instant::now();
            restore_transition_destination_paused(app, playback)?;
            shared_dsp::diagnostics::event("playback.position_restored", "ok", Some(restore_started.elapsed().as_millis()), serde_json::json!({}));
            if is_enabling {
                failure_stage.set("dsp_commit");
                dsp.for_route(route).commit().map_err(|e| e.to_string())?;
                shared_dsp::diagnostics::event("dsp.route_committed", "ok", Some(switch_started.elapsed().as_millis()), serde_json::json!({}));
            }
            if playback.watch().is_some() {
                failure_stage.set("playback_resume");
                if tx.shutdown_requested() {
                    return Err("EQ_CANCELLED".into());
                }
                let result = {
                    let mut audio = audio.0.lock().map_err(|_| "EQ_AUDIO_UNAVAILABLE")?;
                    playback.resume_eq(&mut audio)
                };
                match result {
                    Ok(outcome) => {
                        dsp.record_transition(outcome);
                        shared_dsp::diagnostics::event("playback.resumed", "ok", Some(switch_started.elapsed().as_millis()), serde_json::json!({"transition": outcome}));
                    },
                    Err(e) => {
                        dsp.record_transition("unconfirmed");
                        shared_dsp::diagnostics::event("playback.resumed", "error", Some(switch_started.elapsed().as_millis()), serde_json::json!({"code": "transition_unconfirmed"}));
                        return Err(e);
                    }
                }
            }
            Ok(())
        })();
        if let Err(original) = applied {
            failure_logged.set(true);
            shared_dsp::diagnostics::event(
                "route.apply_stage",
                "error",
                Some(switch_started.elapsed().as_millis()),
                route_failure_details(failure_stage.get(), &original, changed.get()),
            );
            if tx.shutdown_requested() {
                return Err(format!("{original};EQ_CANCELLED"));
            }
            let rollback = (|| {
                shared_dsp::diagnostics::event("route.rollback", "started", Some(switch_started.elapsed().as_millis()), serde_json::json!({"changed_output": changed.get()}));
                if changed.get() {
                    let output_rollback = supervisor
                        .0
                        .lock()
                        .map_err(|_| "EQ_SUPERVISOR_UNAVAILABLE")?
                        .start_shared_eq_output(config, None, false);
                    let cleanup = stop_dsp_after_mpd_release(&dsp, &supervisor.0);
                    if let Err(cleanup_error) = cleanup {
                        return Err(match output_rollback {
                            Ok(_) => cleanup_error,
                            Err(output_error) => format!("{output_error};{cleanup_error}"),
                        });
                    }
                    output_rollback?;
                }
                restore_transition_origin_paused(app, playback)
            })();
            if changed.get() {
                if rollback.is_ok() {
                    route.fail_after_rollback();
                } else {
                    route.mark_uncertain();
                }
            }
            shared_dsp::diagnostics::event(
                "route.rollback",
                if rollback.is_ok() { "ok" } else { "error" },
                Some(switch_started.elapsed().as_millis()),
                serde_json::json!({"code": rollback.as_ref().err().map(|error| shared_dsp::diagnostics::failure_cause(error))}),
            );
            return Err(error_with_rollback(
                original,
                resume.after_rollback(rollback),
            ));
        }
        resume.confirmed = true;
        Ok(())
    })();
    if let Err(error) = &result {
        if !failure_logged.get() {
            shared_dsp::diagnostics::event(
                "route.pre_apply_failure",
                "error",
                Some(switch_started.elapsed().as_millis()),
                route_failure_details(failure_stage.get(), error, false),
            );
        }
    }
    // A dependency prepared before a refused queue/suspension cannot stay
    // published as applied. Do not stop an existing DSP on a preflight refusal.
    if result.is_err() && is_enabling {
        let stop_result = stop_dsp_after_mpd_release(&dsp, &supervisor.0);
        shared_dsp::diagnostics::event("dsp.cleanup_after_error", if stop_result.is_ok() { "ok" } else { "error" }, Some(switch_started.elapsed().as_millis()), serde_json::json!({"code": if stop_result.is_ok() { "stopped" } else { "stop_failed" }}));
    }
    shared_dsp::diagnostics::event("audio.switch_result", if result.is_ok() { "ok" } else { "error" }, Some(switch_started.elapsed().as_millis()), serde_json::json!({"code": result.as_ref().err().map(|error| shared_dsp::diagnostics::failure_cause(error))}));
    result
}

fn recover_pending_dsp(app:&AppHandle,comparison_token:Option<&str>)->Result<(),String>{recover_pending_dsp_inner(app,comparison_token,None)}
fn recover_pending_dsp_inner(app:&AppHandle,comparison_token:Option<&str>,failure:Option<DspFailureEvent>)->Result<(),String>{
    let tx=app.state::<ConfigTransactionState>();
    let pending=tx.operations.pending_dsp().ok_or("DSP_PENDING_STALE")?;
    let recovery=tx.operations.recover_dsp_pending(pending.id())?;
    if let Some(event)=failure{
        let dsp=app.state::<shared_dsp::State>();let runtime=dsp.snapshot();let config=shared_config(app)?;
        let observation=app.state::<SupervisorState>().0.lock().map_err(|_|"EQ_SUPERVISOR_UNAVAILABLE")?.audio_route_observation();
        if pending.identity().session!=Some(event.session_generation)||!dispatch_failure_if_current(event,dsp.is_current_session(event.session_generation),&runtime,tx.shutdown_requested(),&config,tx.audio_transition_snapshot().as_ref(),&observation,|_|{}){
            return Err("DSP_PENDING_STALE".into())
        }
    }
    if let Some(token)=comparison_token{
        let dsp=app.state::<shared_dsp::State>();
        let identity=pending.identity();
        if identity.kind!=shared_dsp::request::Kind::Compare || !identity.session.is_some_and(|id|dsp.is_current_session(id))
            || dsp.snapshot().comparison.as_ref().map(|c|c.token.as_str())!=Some(token){return Err("EQ_COMPARISON_STALE".into())}
    }
    {
        let state=app.state::<SupervisorState>();
        let mut supervisor=state.0.lock().map_err(|_|"EQ_SUPERVISOR_UNAVAILABLE")?;
        supervisor.stop()?;
        supervisor.confirm_eq_fifo_release()?;
    }
    let dsp=app.state::<shared_dsp::State>();
    // Serialized behind any still-running request; timeout retains pending admission.
    dsp.stop().map_err(|e|e.to_string())?;
    let cleanup=dsp.cleanup_observation().ok_or("EQ_RECOVERY_UNCONFIRMED")?;
    let evidence=crate::shutdown_attempt::Evidence{mpd_stopped:true,fifo_released:true,
        dsp_stopped:cleanup.process_stopped,artifacts_removed:cleanup.artifacts_removed,
        residual:cleanup.error.is_some(),other_confirmed:true};
    if !recovery.cleaned(evidence){return Err("EQ_RECOVERY_UNCONFIRMED".into())}
    if let Some(event)=failure{if !tx.shutdown_requested(){dsp.record_failure(event.error);}}
    Ok(())
}

fn stop_dsp_after_mpd_release(
    dsp: &shared_dsp::State,
    supervisor: &std::sync::Mutex<crate::supervisor::MpdSupervisor>,
) -> Result<(), String> {
    let mpd_may_use_pipe = {
        let mut supervisor=supervisor.lock().map_err(|_| "EQ_SUPERVISOR_UNAVAILABLE")?;
        supervisor.confirm_eq_fifo_release()?;
        supervisor.process_may_use_shared_eq_pipe()
    };
    stop_dsp_if_mpd_released(mpd_may_use_pipe, || {
        dsp.stop().map_err(|error| error.to_string())
    })
}

fn stop_dsp_if_mpd_released<T>(
    mpd_may_use_pipe: bool,
    stop: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    if mpd_may_use_pipe {
        return Err("EQ_FIFO_USE_UNCONFIRMED".into());
    }
    stop()
}

/// Called only AFTER playback has been snapshotted and suspended. Stop the
/// owned MPD first so its FIFO cannot outlive the DSP session that owns it.
pub(crate) fn stop_for_output_switch(app: &AppHandle) -> Result<(), String> {
    let supervisor = app.state::<SupervisorState>();
    let should_stop = {
        let mut supervisor = supervisor
            .0
            .lock()
            .map_err(|_| "EQ_SUPERVISOR_UNAVAILABLE")?;
        let needs_stop = supervisor.shared_eq_pipe().is_some()
            || supervisor.process_may_use_shared_eq_pipe() || supervisor.has_eq_reservation();
        if !needs_stop {
            return Ok(());
        }
        let stop_result = supervisor.stop();
        if supervisor.process_may_use_shared_eq_pipe() {
            return Err(stop_result.err().unwrap_or_else(|| "EQ_FIFO_USE_UNCONFIRMED".into()));
        }
        supervisor.confirm_eq_fifo_release()?;
        stop_result
    };
    let tx=app.state::<ConfigTransactionState>();
    let transition=tx.audio_transition_snapshot().ok_or("EQ_ROUTE_UNAVAILABLE")?;
    let route=tx.operations.audio_transition_handle(transition.generation);
    let dsp_result = app.state::<shared_dsp::State>().for_route(&route).stop().map_err(|error|error.to_string());
    match (should_stop, dsp_result) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(supervisor_error), Ok(())) => Err(supervisor_error),
        (Ok(()), Err(dsp_error)) => Err(dsp_error),
        (Err(supervisor_error), Err(dsp_error)) => {
            Err(format!("{supervisor_error};{dsp_error}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eq_input_accepts_native_dsd_and_pcm() {
        let mut status = audio::PlaybackStatus { sound_delay_ms: 0,
            snapshot_consistent: true,
            processing: None,
            options: None,
            state: "play".into(),
            elapsed: 0.0,
            duration: 180.0,
            audio_format: "2822400:dsd:2".into(),
            current_media: Some(audio::CurrentMedia::Local { uri: "fixture.dsf".into(), queue_index: 0 }),
            title: "Fixture".into(), artist: String::new(), album: String::new(), thumb: None, plex_image: None,
            volume: audio::VolumeStatus { value: 20, muted: false, writable: true, available: true,
                backend: audio::VolumeBackend::MpdSoftware, direct_gain: None, direct_token: None, shared_token: None },
            is_updating: false,
            playback_error: None, opening: false, notice: None
        };
        assert!(validate_selected_eq_input(&status, None).is_ok(), "selecting Equalizer permits native DSD conversion");

        let dop = crate::signal_processing::OutputTransport {
            kind: crate::signal_processing::TransportKind::Dop,
            source_rate: 2_822_400,
            output_rate: 176_400,
            channels: 2,
            epoch: 1,
        };
        assert_eq!(validate_selected_eq_input(&status, Some(&dop)), Err("EQ_DOP_REQUIRES_DIRECT".into()));
        status.audio_format = "44100:16:2".into();
        assert!(validate_selected_eq_input(&status, None).is_ok(), "PCM remains supported");
        status.audio_format = "2822400:dsd:2".into();
        status.state = "pause".into();
        assert!(validate_selected_eq_input(&status, None).is_ok(), "a paused queue is not converted until the decoder later opens under policy");
        status.state = "stop".into();
        status.current_media = None;
        assert!(validate_selected_eq_input(&status, None).is_ok());
    }

    #[test]
    fn coordinated_mode_targets_change_only_route_and_explicit_eq_intent() {
        let mut source = AppConfig::default();
        source.first_run = false;
        source.audio_output_type = "pipewire".into();
        source.alsa_device = "hw:CARD=Fixture,DEV=0".into();
        source.dop_enabled = false;
        source.dsd_to_pcm_authorized = Some(true);
        let mut origin_eq = EqualizerConfig::default();
        let mut saved_preset = crate::equalizer::flat_preset();
        saved_preset.id = "fixture".into();
        saved_preset.name = "Fixture".into();
        saved_preset.bands[0].enabled = true;
        saved_preset.bands[0].gain_db = 1.5;
        origin_eq.active_preset = PresetRef::User { id: saved_preset.id.clone() };
        origin_eq.user_presets.push(saved_preset);

        assert_eq!(
            target_mode_configuration(CoordinatedAudioMode::Direct, &source, origin_eq.clone())
                .unwrap_err(),
            "AUDIO_DIRECT_REQUIRES_CONFIGURATION_SAVE",
            "coordinated transitions must not grant Direct volume consent implicitly"
        );

        let (shared, eq, eq_route) = target_mode_configuration(
            CoordinatedAudioMode::Equalizer, &source, origin_eq.clone(),
        ).unwrap();
        assert_eq!(shared.audio_output_type, "pipewire");
        assert_eq!(shared.coordinated_audio_mode, Some(CoordinatedAudioMode::Equalizer));
        assert_eq!(shared.dsd_to_pcm_authorized, Some(true));
        assert!(shared.direct_volume_choice.is_none());
        assert_eq!(eq_route.access, crate::audio_route::AudioAccess::Shared);
        assert_eq!(eq_route.processing, crate::audio_route::AudioProcessing::Equalizer);
        assert_eq!(current_mode(&eq_route), Some(CoordinatedAudioMode::Equalizer));
        assert!(eq.enabled);
        assert_eq!(eq.active_preset, origin_eq.active_preset);
        assert_eq!(eq.user_presets, origin_eq.user_presets);
        assert_eq!(eq.equipment_profiles, origin_eq.equipment_profiles);

        let shared_off = crate::configured_audio_route(&source, crate::audio_route::AudioProcessing::Off).unwrap();
        assert_eq!(current_mode(&shared_off), None, "Shared without EQ stays a distinct state");
    }

    #[test]
    fn target_equalizer_route_preserves_legacy_dsd_preferences() {
        for legacy in [None, Some(false), Some(true)] {
            let mut source = AppConfig::default();
            source.first_run = false;
            source.audio_output_type = "pipewire".into();
            source.alsa_device = "hw:CARD=Fixture,DEV=0".into();
            source.dsd_to_pcm_authorized = legacy;
            let (target, _, route) = target_mode_configuration(
                CoordinatedAudioMode::Equalizer, &source, EqualizerConfig::default(),
            ).unwrap();
            assert_eq!(target.dsd_to_pcm_authorized, legacy);
            assert_eq!(current_mode(&route), Some(CoordinatedAudioMode::Equalizer));
        }
    }

    #[test]
    fn coordinated_startup_marker_is_used_only_while_route_and_eq_intent_match() {
        let mut config = AppConfig::default();
        config.first_run = false;
        config.audio_output_type = "alsa".into();
        config.alsa_device = "hw:CARD=Fixture,DEV=0".into();
        assert!(coordinated_startup_preference_matches(CoordinatedAudioMode::Direct, &config, false));
        assert!(!coordinated_startup_preference_matches(CoordinatedAudioMode::Direct, &config, true));
        config.audio_output_type = "pipewire".into();
        assert!(coordinated_startup_preference_matches(CoordinatedAudioMode::Equalizer, &config, true));
        assert!(!coordinated_startup_preference_matches(CoordinatedAudioMode::Equalizer, &config, false));
        config.audio_output_type = "alsa".into();
        assert!(!coordinated_startup_preference_matches(CoordinatedAudioMode::Equalizer, &config, true));
    }

    #[test]
    fn confirmed_shared_bypass_clears_the_stale_coordinated_preference_only() {
        let mut config = AppConfig::default();
        config.first_run = false;
        config.audio_output_type = "pipewire".into();
        config.alsa_device = "hw:CARD=Gone,DEV=0".into();
        // Contradiction found on the Orange Pi: Equalizer persisted, EQ off, MPD Shared.
        config.coordinated_audio_mode = Some(CoordinatedAudioMode::Equalizer);
        let reconciled = reconcile_confirmed_shared_preference(&config).unwrap();
        assert_eq!(reconciled.coordinated_audio_mode, None);
        assert_eq!(reconciled.alsa_device, config.alsa_device, "the previous Direct endpoint is kept, never replaced");
        assert_eq!(reconciled.audio_output_type, "pipewire");
        assert!(!coordinated_startup_preference_matches(CoordinatedAudioMode::Equalizer, &config, false));
        // Legacy 0.8.5 encodings of Shared are already canonical.
        assert!(reconcile_confirmed_shared_preference(&reconciled).is_none());
        // Never reconcile a Direct profile as if it were Shared.
        config.audio_output_type = "alsa".into();
        config.coordinated_audio_mode = Some(CoordinatedAudioMode::Direct);
        assert!(reconcile_confirmed_shared_preference(&config).is_none());
    }

    // --- AUDIO-RELIABILITY-04B2: recovery with a proven-absent origin ---

    #[derive(Default)]
    struct FakeEffects {
        events: Vec<&'static str>,
        fail_at: Option<&'static str>,
        fail_rollback_at: Option<&'static str>,
    }

    impl FakeEffects {
        fn step(&mut self, name: &'static str) -> Result<(), String> {
            self.events.push(name);
            if self.fail_at == Some(name) || self.fail_rollback_at == Some(name) { Err(format!("injected {name}")) } else { Ok(()) }
        }
    }

    impl AbsentOriginEffects for FakeEffects {
        fn capture_logical_playback(&mut self) -> Result<(), String> { self.step("capture_logical") }
        fn verify_origin_absent(&mut self) -> Result<(), String> { self.step("verify_absent") }
        fn confirm_engine_unavailable(&mut self) -> Result<(), String> { self.step("confirm_unavailable") }
        fn begin_pending(&mut self) -> Result<(), String> { self.step("pending") }
        fn start_destination(&mut self) -> Result<(), String> { self.step("start_destination") }
        fn confirm_destination(&mut self) -> Result<(), String> { self.step("confirm_destination") }
        fn restore_destination_paused(&mut self) -> Result<(), String> { self.step("restore_queue") }
        fn persist_targets(&mut self) -> Result<(), String> { self.step("persist") }
        fn finish_pending(&mut self) -> Result<(), String> { self.step("finish") }
        fn stop_partial_destination(&mut self) -> Result<(), String> { self.step("stop_destination") }
        fn preserve_pending_for_recovery(&mut self) -> Result<(), String> { self.step("preserve_pending") }
        fn rollback_configuration(&mut self) -> Result<(), String> { self.step("rollback_config") }
    }

    fn run_absent(effects: FakeEffects) -> (CoordinatedFlowOutcome, Option<CoordinatedFlowFailure>, Vec<&'static str>) {
        let mut flow = AbsentOriginFlow::new(effects);
        let (outcome, error) = execute_coordinated_flow(&mut flow);
        (outcome, error, flow.effects.events)
    }

    #[test]
    fn absence_requires_every_proof_and_a_failed_observation_is_never_one() {
        let proven = OriginAbsenceEvidence { process_absent: true, eq_pipe_free: true, dsp_idle: true, queue_recoverable: true };
        assert!(proven.proven());
        for broken in 0..4 {
            let mut e = proven;
            match broken { 0 => e.process_absent = false, 1 => e.eq_pipe_free = false, 2 => e.dsp_idle = false, _ => e.queue_recoverable = false }
            assert!(!e.proven(), "missing proof {broken}");
        }
        // The queue is settled by the caller after a rollback: only engine facts are asked then.
        let mut e = proven; e.queue_recoverable = false;
        assert!(e.engine_gone());
    }

    #[test]
    fn a_recovery_runs_the_destination_steps_only_and_never_touches_an_origin_or_playback() {
        let (outcome, error, events) = run_absent(FakeEffects::default());
        assert_eq!(outcome, CoordinatedFlowOutcome::DestinationConfirmed);
        assert!(error.is_none());
        assert_eq!(events, ["capture_logical", "pending", "verify_absent", "start_destination", "confirm_destination", "restore_queue", "persist", "finish"]);
        // Nothing is resumed (no autoplay) and nothing is "restored" on success.
        let flow = AbsentOriginFlow::new(FakeEffects::default());
        assert!(!flow.should_resume() && !flow.playback_was_suspended() && !flow.resume_was_attempted());
    }

    #[test]
    fn every_failure_rolls_the_files_back_to_a_confirmed_unavailable_state_without_restoring_an_origin() {
        // MPD start, CamillaDSP start and confirmation all fail inside the destination start/confirm.
        for failing in ["start_destination", "confirm_destination", "restore_queue", "persist", "finish"] {
            let (outcome, error, events) = run_absent(FakeEffects { fail_at: Some(failing), ..Default::default() });
            assert_eq!(outcome, CoordinatedFlowOutcome::OriginRestored, "{failing}");
            assert!(error.is_some());
            let tail: Vec<_> = events.iter().skip_while(|e| **e != failing).skip(1).collect();
            assert_eq!(tail, [&"stop_destination", &"rollback_config", &"confirm_unavailable"], "{failing}");
            assert!(!events.contains(&"verify_absent") || events.iter().position(|e| *e == "verify_absent") < events.iter().position(|e| *e == failing));
        }
    }

    #[test]
    fn a_failure_before_any_engine_is_started_changes_nothing_and_skips_the_destination_rollback() {
        for failing in ["capture_logical", "pending", "verify_absent"] {
            let (outcome, _, events) = run_absent(FakeEffects { fail_at: Some(failing), ..Default::default() });
            assert_eq!(outcome, CoordinatedFlowOutcome::FailedBeforeMutation, "{failing}");
            assert!(!events.contains(&"start_destination") && !events.contains(&"stop_destination"), "{failing}");
        }
        // A nothing-started failure after the journal still rolls the files back.
        let (_, _, events) = run_absent(FakeEffects { fail_at: Some("verify_absent"), ..Default::default() });
        assert!(events.contains(&"rollback_config"));
    }

    #[test]
    fn a_destination_that_cannot_be_stopped_or_a_failed_rollback_is_uncertain_not_restored() {
        let (outcome, _, events) = run_absent(FakeEffects { fail_at: Some("persist"), fail_rollback_at: Some("stop_destination"), ..Default::default() });
        assert_eq!(outcome, CoordinatedFlowOutcome::Uncertain);
        assert!(events.contains(&"preserve_pending"), "the journal stays pending for the startup recovery");
        assert!(!events.contains(&"rollback_config"));
        let (outcome, _, _) = run_absent(FakeEffects { fail_at: Some("persist"), fail_rollback_at: Some("rollback_config"), ..Default::default() });
        assert_eq!(outcome, CoordinatedFlowOutcome::Uncertain);
        let (outcome, _, _) = run_absent(FakeEffects { fail_at: Some("persist"), fail_rollback_at: Some("confirm_unavailable"), ..Default::default() });
        assert_eq!(outcome, CoordinatedFlowOutcome::Uncertain, "an unavailable state that cannot be confirmed is not declared safe");
    }

    #[test]
    fn a_repeated_attempt_after_a_failure_starts_from_the_same_clean_sequence() {
        let first = run_absent(FakeEffects { fail_at: Some("start_destination"), ..Default::default() });
        assert_eq!(first.0, CoordinatedFlowOutcome::OriginRestored);
        let second = run_absent(FakeEffects::default());
        assert_eq!(second.0, CoordinatedFlowOutcome::DestinationConfirmed);
    }

    struct FakeCoordinatedFlow {
        events: Vec<&'static str>,
        fail_at: Option<&'static str>,
        fail_recovery: bool,
        fail_recovery_at: Option<&'static str>,
        fail_pause: bool,
        state: audio::PlaybackState,
        route_changed: bool,
        playback_suspended: bool,
        resume_attempted: bool,
    }

    impl Default for FakeCoordinatedFlow {
        fn default() -> Self {
            Self {
                events: Vec::new(),
                fail_at: None,
                fail_recovery: false,
                fail_recovery_at: None,
                fail_pause: false,
                state: audio::PlaybackState::Stopped,
                route_changed: false,
                playback_suspended: false,
                resume_attempted: false,
            }
        }
    }

    impl FakeCoordinatedFlow {
        fn phase(&mut self, phase: &'static str) -> Result<(), String> {
            self.events.push(phase);
            if self.fail_at == Some(phase) { Err(format!("injected {phase}")) } else { Ok(()) }
        }
        fn recovery(&mut self, phase: &'static str) -> Result<(), String> {
            self.events.push(phase);
            if self.fail_recovery || self.fail_recovery_at == Some(phase) {
                Err(format!("injected {phase}"))
            } else { Ok(()) }
        }
    }

    impl CoordinatedFlowDriver for FakeCoordinatedFlow {
        fn capture_playback(&mut self) -> Result<(), String> { self.phase("capture") }
        fn begin_pending(&mut self) -> Result<(), String> { self.phase("pending") }
        fn suspend_playback(&mut self) -> Result<(), String> {
            self.playback_suspended = self.state != audio::PlaybackState::Stopped;
            self.phase("suspend")
        }
        fn stop_origin(&mut self) -> Result<(), String> {
            self.route_changed = true;
            self.phase("stop_origin")
        }
        fn start_destination(&mut self) -> Result<(), String> { self.phase("start_destination") }
        fn confirm_destination(&mut self) -> Result<(), String> { self.phase("confirm_destination") }
        fn restore_destination_paused(&mut self) -> Result<(), String> { self.phase("restore_queue") }
        fn persist_targets(&mut self) -> Result<(), String> { self.phase("persist") }
        fn should_resume(&self) -> bool { self.state == audio::PlaybackState::Playing }
        fn resume_if_playing(&mut self) -> Result<(), String> {
            self.resume_attempted = true;
            self.phase("resume")
        }
        fn finish_pending(&mut self) -> Result<(), String> { self.phase("finish") }
        fn route_may_have_changed(&self) -> bool { self.route_changed }
        fn playback_was_suspended(&self) -> bool { self.playback_suspended }
        fn resume_was_attempted(&self) -> bool { self.resume_attempted }
        fn pause_after_failed_resume(&mut self) -> Result<(), String> {
            self.events.push("pause_after_resume_error");
            if self.fail_pause { Err("injected pause_after_resume_error".into()) } else { Ok(()) }
        }
        fn stop_partial_destination(&mut self) -> Result<(), String> { self.recovery("stop_partial_destination") }
        fn preserve_pending_for_recovery(&mut self) -> Result<(), String> { self.recovery("preserve_pending") }
        fn rollback_configuration(&mut self) -> Result<(), String> { self.recovery("rollback_config") }
        fn restore_origin(&mut self) -> Result<(), String> { self.recovery("restore_origin") }
        fn restore_origin_paused(&mut self) -> Result<(), String> { self.recovery("restore_origin_queue") }
        fn confirm_origin(&mut self) -> Result<(), String> { self.recovery("confirm_origin") }
    }

    #[test]
    fn remote_audio_revisions_reject_earlier_route_preset_and_dsp_state() {
        let config = AppConfig::default();
        let mut eq = EqualizerConfig::default();
        let baseline = remote_mode_revision(&config, &eq, 45, 1).unwrap();
        assert_ne!(baseline, remote_mode_revision(&config, &eq, 46, 1).unwrap());
        assert_ne!(baseline, remote_mode_revision(&config, &eq, 45, 2).unwrap());
        eq.set_enabled(true).unwrap();
        assert_ne!(baseline, remote_mode_revision(&config, &eq, 45, 1).unwrap());
        let mut dsp = shared_dsp::Snapshot::default();
        let apply = remote_apply_revision(&baseline, &dsp);
        dsp.revision += 1;
        assert_ne!(apply, remote_apply_revision(&baseline, &dsp));
    }

    #[test]
    fn remote_live_eq_requires_the_confirmed_owned_route_and_dsp() {
        use crate::audio_route::{AudioProcessing, RouteOperationState};
        use shared_dsp::{Phase, Snapshot};
        let config = AppConfig { first_run: false, audio_output_type: "pipewire".into(), ..Default::default() };
        let mut eq = EqualizerConfig::default();
        eq.set_enabled(true).unwrap();
        let mut observation = crate::supervisor::AudioRouteObservation {
            generation: 3,
            operation: RouteOperationState::Stable,
            applied: Some(crate::configured_audio_route(&config, AudioProcessing::Off).unwrap()),
            null_output_test: false,
            eq_pipe_configured: true,
        };
        let mut dsp = Snapshot {
            phase: Phase::Active,
            applied: Some(crate::equalizer::flat_preset()),
            verified: true,
            revision: 7,
            ..Default::default()
        };
        let revisions = remote_live_eq_revisions(&config, &eq, 45, &observation, &dsp).unwrap();
        assert!(revisions.0.is_some(), "a running DSP can be updated");
        assert_eq!(revisions.0, revisions.1);
        // In-path evidence comes from the owned MPD FIFO, not the raw DSP snapshot.
        assert_eq!(dsp.in_path, None);
        dsp.phase = Phase::Ready;
        assert!(remote_live_eq_confirmed(&config, &eq, &observation, &dsp));
        dsp.verified = false;
        assert!(!remote_live_eq_confirmed(&config, &eq, &observation, &dsp));
        dsp.verified = true;
        observation.operation = RouteOperationState::Transitioning;
        assert!(!remote_live_eq_confirmed(&config, &eq, &observation, &dsp));
        observation.operation = RouteOperationState::Stable;
        observation.eq_pipe_configured = false;
        assert!(!remote_live_eq_confirmed(&config, &eq, &observation, &dsp));
        observation.eq_pipe_configured = true;
        dsp.error = Some(shared_dsp::Error::RollbackFailed);
        assert_eq!(remote_live_eq_revisions(&config, &eq, 45, &observation, &dsp).unwrap(), (None, None));
        dsp.error = Some(shared_dsp::Error::ApplyFailed);
        assert!(remote_live_eq_revisions(&config, &eq, 45, &observation, &dsp).unwrap().0.is_some());
    }

    #[test]
    fn remote_live_eq_accepts_consistent_playing_snapshots_but_rejects_unknown_or_stale_state() {
        assert!(live_eq_playback_snapshot_is_usable("play", true));
        assert!(live_eq_playback_snapshot_is_usable("pause", true));
        assert!(live_eq_playback_snapshot_is_usable("stop", true));
        assert!(!live_eq_playback_snapshot_is_usable("unknown", true));
        assert!(!live_eq_playback_snapshot_is_usable("play", false));
    }

    #[test]
    fn remote_live_eq_comparison_keeps_reference_in_path_and_advances_revisions() {
        use crate::audio_route::{AudioProcessing, RouteOperationState};
        use shared_dsp::{comparison::{Comparison, Side}, Phase, Snapshot};
        let config = AppConfig { first_run: false, audio_output_type: "pipewire".into(), ..Default::default() };
        let mut eq = EqualizerConfig::default();
        eq.set_enabled(true).unwrap();
        let observation = crate::supervisor::AudioRouteObservation {
            generation: 3,
            operation: RouteOperationState::Stable,
            applied: Some(crate::configured_audio_route(&config, AudioProcessing::Off).unwrap()),
            null_output_test: false,
            eq_pipe_configured: true,
        };
        let preset = crate::equalizer::flat_preset();
        let mut dsp = Snapshot {
            phase: Phase::Active,
            applied: Some(preset.clone()),
            verified: true,
            revision: 7,
            ..Default::default()
        };
        let (_, original) = remote_live_eq_revisions(&config, &eq, 45, &observation, &dsp).unwrap();
        dsp.revision += 1;
        dsp.applied = None;
        dsp.comparison = Some(Comparison {
            token: "cmp_1_1".into(), side: Side::Reference, source: preset,
            effective_gain_db: -1.0, interrupted: false,
        });
        let (apply, compare) = remote_live_eq_revisions(&config, &eq, 45, &observation, &dsp).unwrap();
        assert!(apply.is_none(), "an active comparison cannot be overwritten by Apply");
        assert!(compare.is_some(), "A remains in the verified Equalizer route");
        assert_ne!(compare, original);
        dsp.revision += 1;
        dsp.comparison.as_mut().unwrap().interrupted = true;
        let (apply, compare) = remote_live_eq_revisions(&config, &eq, 45, &observation, &dsp).unwrap();
        assert!(apply.is_some(), "an explicit Apply can end an interrupted comparison");
        assert!(compare.is_none(), "an interrupted watch cannot be reused for A/B");
    }

    #[test]
    fn remote_live_eq_draft_preflight_rejects_invalid_parameters_and_unsafe_headroom() {
        let mut draft = crate::equalizer::flat_preset();
        draft.preamp_db = -3.0;
        draft.bands[0].gain_db = 3.0;
        assert_eq!(validate_eq_activation_preset(&draft), Ok(()));
        for band in &mut draft.bands {
            band.enabled = true;
            band.frequency_hz = 1000.0;
            band.gain_db = 15.0;
        }
        assert_eq!(validate_eq_activation_preset(&draft), Err(EqActivationPresetError::UnsafeHeadroom));
        draft.bands[0].q = f64::NAN;
        assert_eq!(validate_eq_activation_preset(&draft), Err(EqActivationPresetError::Invalid));
    }

    #[test]
    fn coordinated_flow_orders_play_after_confirmed_route_and_persisted_context() {
        let mut driver = FakeCoordinatedFlow { state: audio::PlaybackState::Playing, ..Default::default() };
        let (outcome, error) = execute_coordinated_flow(&mut driver);
        assert_eq!(outcome, CoordinatedFlowOutcome::DestinationConfirmed);
        assert!(error.is_none());
        assert_eq!(driver.events, [
            "capture", "pending", "suspend", "stop_origin", "start_destination", "confirm_destination",
            "restore_queue", "persist", "resume", "finish",
        ]);
    }

    #[test]
    fn coordinated_flow_capture_failure_precedes_journal_and_audio_effects() {
        let mut driver = FakeCoordinatedFlow {
            fail_at: Some("capture"),
            ..Default::default()
        };
        let (outcome, error) = execute_coordinated_flow(&mut driver);
        assert_eq!(outcome, CoordinatedFlowOutcome::FailedBeforeMutation);
        let error = error.unwrap();
        assert_eq!(error.stage, "audio_mode.capture_playback");
        assert!(error.error.contains("capture"));
        assert_eq!(driver.events, ["capture"]);
    }

    #[test]
    fn coordinated_flow_pending_failure_has_no_audio_effects() {
        let mut driver = FakeCoordinatedFlow {
            fail_at: Some("pending"),
            ..Default::default()
        };
        let (outcome, error) = execute_coordinated_flow(&mut driver);
        assert_eq!(outcome, CoordinatedFlowOutcome::FailedBeforeMutation);
        let error = error.unwrap();
        assert_eq!(error.stage, "audio_mode.begin_pending");
        assert!(error.error.contains("pending"));
        assert_eq!(driver.events, ["capture", "pending"]);
    }

    #[test]
    fn coordinated_flow_keeps_paused_and_stopped_origins_from_resuming() {
        for state in [audio::PlaybackState::Paused, audio::PlaybackState::Stopped] {
            let mut driver = FakeCoordinatedFlow { state, ..Default::default() };
            let (outcome, _) = execute_coordinated_flow(&mut driver);
            assert_eq!(outcome, CoordinatedFlowOutcome::DestinationConfirmed);
            assert!(!driver.events.contains(&"resume"));
            assert_eq!(driver.events.last(), Some(&"finish"));
        }
    }

    #[test]
    fn coordinated_flow_faults_restore_the_origin_without_replaying_it() {
        for phase in ["suspend", "stop_origin", "start_destination", "confirm_destination", "restore_queue", "persist", "resume", "finish"] {
            let mut driver = FakeCoordinatedFlow { state: audio::PlaybackState::Playing, fail_at: Some(phase), ..Default::default() };
            let (outcome, error) = execute_coordinated_flow(&mut driver);
            assert_eq!(outcome, CoordinatedFlowOutcome::OriginRestored, "failed at {phase}: {error:?}");
            assert!(error.is_some());
            assert!(driver.events.contains(&"rollback_config"), "failed at {phase}: {:?}", driver.events);
            assert!(driver.events.contains(&"restore_origin_queue"), "failed at {phase}: {:?}", driver.events);
            assert_eq!(driver.events.last(), Some(&"confirm_origin"));
            if phase == "resume" || phase == "finish" {
                assert!(driver.events.contains(&"pause_after_resume_error"));
            }
            assert_eq!(driver.events.iter().filter(|event| **event == "resume").count(), usize::from(phase == "resume" || phase == "finish"));
        }
    }

    #[test]
    fn coordinated_flow_restores_stopped_queue_after_origin_motor_was_stopped() {
        let mut driver = FakeCoordinatedFlow {
            state: audio::PlaybackState::Stopped,
            fail_at: Some("start_destination"),
            ..Default::default()
        };
        let (outcome, _) = execute_coordinated_flow(&mut driver);
        assert_eq!(outcome, CoordinatedFlowOutcome::OriginRestored);
        assert!(driver.events.contains(&"restore_origin_queue"));
        assert!(!driver.events.contains(&"resume"));
    }

    #[test]
    fn coordinated_flow_retains_uncertainty_when_origin_recovery_cannot_be_confirmed() {
        let mut driver = FakeCoordinatedFlow {
            state: audio::PlaybackState::Playing,
            fail_at: Some("start_destination"),
            fail_recovery: true,
            ..Default::default()
        };
        let (outcome, error) = execute_coordinated_flow(&mut driver);
        assert_eq!(outcome, CoordinatedFlowOutcome::Uncertain);
        let error = error.unwrap();
        assert_eq!(error.stage, "audio_mode.start_destination");
        assert_eq!(error.error, "injected start_destination");
        assert!(!driver.events.contains(&"restore_origin_queue"));
    }

    #[test]
    fn coordinated_flow_never_starts_origin_when_destination_release_is_unconfirmed() {
        let mut driver = FakeCoordinatedFlow {
            state: audio::PlaybackState::Playing,
            fail_at: Some("start_destination"),
            fail_recovery_at: Some("stop_partial_destination"),
            ..Default::default()
        };
        let (outcome, error) = execute_coordinated_flow(&mut driver);
        assert_eq!(outcome, CoordinatedFlowOutcome::Uncertain);
        let error = error.unwrap();
        assert_eq!(error.stage, "audio_mode.start_destination");
        assert_eq!(error.error, "injected start_destination");
        assert!(driver.events.contains(&"preserve_pending"));
        assert!(!driver.events.contains(&"rollback_config"));
        assert!(!driver.events.contains(&"restore_origin"));
        assert!(!driver.events.contains(&"restore_origin_queue"));
    }

    #[test]
    fn coordinated_flow_marks_uncertain_for_each_recovery_failure() {
        for phase in ["rollback_config", "restore_origin", "restore_origin_queue", "confirm_origin"] {
            let mut driver = FakeCoordinatedFlow {
                state: audio::PlaybackState::Paused,
                fail_at: Some("start_destination"),
                fail_recovery_at: Some(phase),
                ..Default::default()
            };
            let (outcome, error) = execute_coordinated_flow(&mut driver);
            assert_eq!(outcome, CoordinatedFlowOutcome::Uncertain, "{phase}: {error:?}");
            assert_eq!(error.unwrap().stage, "audio_mode.start_destination");
            assert!(!driver.events.contains(&"resume"));
            assert_eq!(driver.events.last(), Some(&phase));
        }
    }

    #[test]
    fn confirmed_destination_shutdown_allows_origin_recovery_after_pause_command_failure() {
        let mut driver = FakeCoordinatedFlow {
            state: audio::PlaybackState::Playing,
            fail_at: Some("resume"),
            fail_pause: true,
            ..Default::default()
        };
        let (outcome, error) = execute_coordinated_flow(&mut driver);
        assert_eq!(outcome, CoordinatedFlowOutcome::OriginRestored, "{error:?}");
        assert_eq!(error.unwrap().stage, "audio_mode.resume_playback");
        assert!(driver.events.contains(&"stop_partial_destination"));
        assert!(driver.events.contains(&"restore_origin"));
    }

    #[test]
    fn dsp_cleanup_is_deferred_while_an_owned_mpd_may_use_the_fifo() {
        let stopped = std::sync::atomic::AtomicBool::new(false);
        let result = stop_dsp_if_mpd_released(true, || {
            stopped.store(true, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        });
        assert_eq!(result.unwrap_err(), "EQ_FIFO_USE_UNCONFIRMED");
        assert!(!stopped.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[test]
    fn dsp_cleanup_runs_after_mpd_fifo_release_is_confirmed() {
        let stopped = std::sync::atomic::AtomicBool::new(false);
        stop_dsp_if_mpd_released(false, || {
            stopped.store(true, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        })
        .unwrap();
        assert!(stopped.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[test]
    fn dsp_cleanup_error_after_mpd_fifo_release_is_propagated() {
        let result = stop_dsp_if_mpd_released(false, || Err::<(), _>("DSP_STOP_FAILED".into()));
        assert_eq!(result.err().as_deref(), Some("DSP_STOP_FAILED"));
    }

    #[test]
    fn my_headphones_edits_persist_offline_without_changing_active_preset_or_eq_state() {
        let dir = std::env::temp_dir().join(format!("sonante-my-headphones-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let store = EqualizerStore::new(dir.join("eq.json"));
        let mut initial = EqualizerConfig::default();
        let saved = initial.create_user_preset("Travel", None).unwrap();
        initial.set_enabled(true).unwrap();
        let active = initial.active_preset.clone();
        store.save(&initial).unwrap();

        let current = store.load().unwrap();
        edit_store(&store, &revision(&current).unwrap(), Edit::AddEquipment {
            id: None, name: "Edition XS".into(), category: EquipmentCategory::Headphones, manufacturer: Some("HIFIMAN".into()),
            opra_vendor_id: Some("hifiman".into()), opra_product_id: Some("hifiman_edition_xs".into()),
        }).unwrap();
        let current = store.load().unwrap();
        let equipment = current.equipment_profiles[0].clone();
        assert_eq!(equipment.category, EquipmentCategory::Headphones);
        assert!(equipment.presets.is_empty());
        assert_eq!(equipment.opra_product_id.as_deref(), Some("hifiman_edition_xs"));
        assert!(current.enabled);
        assert_eq!(current.active_preset, active);
        assert_eq!(current.user_presets, vec![saved.clone()]);

        let reference = PresetRef::User { id: saved.id.clone() };
        edit_store(&store, &revision(&current).unwrap(), Edit::AddEquipmentPreset { id: equipment.id.clone(), reference: reference.clone(), preferred: true }).unwrap();
        let current = store.load().unwrap();
        assert_eq!(current.equipment_profiles[0].presets, vec![reference.clone()]);
        assert_eq!(current.equipment_profiles[0].preferred_preset, Some(reference.clone()));
        edit_store(&store, &revision(&current).unwrap(), Edit::UnlinkEquipment { id: equipment.id }).unwrap();
        let current = store.load().unwrap();
        assert!(current.equipment_profiles.is_empty());
        assert_eq!(current.user_presets, vec![saved]);
        assert!(current.enabled);
        assert_eq!(current.active_preset, active);
        std::fs::remove_dir_all(dir).unwrap();
    }
    use std::sync::{atomic::{AtomicUsize, Ordering}, Arc, Mutex};

    fn route_confirmation_fixture(processing: crate::audio_route::AudioProcessing) -> ConfirmedRouteTransition {
        ConfirmedRouteTransition {
            generation: 17,
            requested: crate::audio_route::AudioRoute {
                destination: crate::audio_route::AudioDestination::SystemDefault,
                access: crate::audio_route::AudioAccess::Shared,
                processing,
            },
            legacy_issues: Vec::new(),
        }
    }

    fn supervisor_route_fixture(eq_pipe_configured: bool) -> crate::supervisor::AudioRouteObservation {
        crate::supervisor::AudioRouteObservation {
            generation: 9,
            operation: crate::audio_route::RouteOperationState::Stable,
            applied: Some(crate::audio_route::AudioRoute {
                destination: crate::audio_route::AudioDestination::SystemDefault,
                access: crate::audio_route::AudioAccess::Shared,
                processing: crate::audio_route::AudioProcessing::Off,
            }),
            null_output_test: false,
            eq_pipe_configured,
        }
    }

    fn failure_route_fixture() -> (
        AppConfig,
        shared_dsp::Snapshot,
        config_save_operation::AudioTransitionSnapshot,
        crate::supervisor::AudioRouteObservation,
    ) {
        let mut config = AppConfig::default();
        config.first_run = false;
        config.audio_output_type = "pipewire".into();
        config.alsa_device = "default".into();
        let requested = crate::configured_audio_route(
            &config,
            crate::audio_route::AudioProcessing::Equalizer,
        ).unwrap();
        let applied = crate::configured_audio_route(
            &config,
            crate::audio_route::AudioProcessing::Off,
        ).unwrap();
        let runtime = shared_dsp::Snapshot {
            phase: shared_dsp::Phase::Error,
            error: Some(shared_dsp::Error::GraphInvalid),
            verified: false,
            ..Default::default()
        };
        let transition = config_save_operation::AudioTransitionSnapshot {
            generation: 17,
            requested,
            kind: config_save_operation::AudioTransitionKind::Equalizer,
            state: crate::audio_route::RouteOperationState::Stable,
        };
        let observation = crate::supervisor::AudioRouteObservation {
            generation: 9,
            operation: crate::audio_route::RouteOperationState::Stable,
            applied: Some(applied),
            null_output_test: false,
            eq_pipe_configured: true,
        };
        (config, runtime, transition, observation)
    }

    fn dispatch_failure_fixture(
        event: DspFailureEvent,
        current_session: bool,
        shutdown_requested: bool,
        config: &AppConfig,
        runtime: &shared_dsp::Snapshot,
        transition: Option<&config_save_operation::AudioTransitionSnapshot>,
        observation: &crate::supervisor::AudioRouteObservation,
        effects: &AtomicUsize,
    ) -> bool {
        dispatch_failure_if_current(
            event,
            current_session,
            runtime,
            shutdown_requested,
            config,
            transition,
            observation,
            |_| { effects.fetch_add(1, Ordering::SeqCst); },
        )
    }

    #[test]
    fn current_session_failure_still_dispatches_fail_closed_action() {
        let (config, runtime, transition, observation) = failure_route_fixture();
        let effects = AtomicUsize::new(0);
        assert!(dispatch_failure_fixture(
            DspFailureEvent { session_generation: 41, error: shared_dsp::Error::GraphInvalid },
            true, false, &config, &runtime, Some(&transition), &observation, &effects,
        ));
        assert_eq!(effects.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn old_session_failure_cannot_touch_replacement_eq_session() {
        let (config, runtime, mut transition, observation) = failure_route_fixture();
        transition.generation = 18;
        let effects = AtomicUsize::new(0);
        assert!(!dispatch_failure_fixture(
            DspFailureEvent { session_generation: 41, error: shared_dsp::Error::GraphInvalid },
            false, false, &config, &runtime, Some(&transition), &observation, &effects,
        ));
        assert_eq!(effects.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn old_session_failure_is_ignored_after_shared_eq_is_removed() {
        let (config, runtime, mut transition, mut observation) = failure_route_fixture();
        transition.requested = crate::configured_audio_route(
            &config,
            crate::audio_route::AudioProcessing::Off,
        ).unwrap();
        observation.eq_pipe_configured = false;
        let effects = AtomicUsize::new(0);
        assert!(!dispatch_failure_fixture(
            DspFailureEvent { session_generation: 41, error: shared_dsp::Error::GraphInvalid },
            false, false, &config, &runtime, Some(&transition), &observation, &effects,
        ));
        assert_eq!(effects.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn old_session_failure_is_ignored_after_direct_route_is_applied() {
        let (mut config, runtime, mut transition, mut observation) = failure_route_fixture();
        config.audio_output_type = "alsa".into();
        config.alsa_device = "hw:0,0".into();
        transition.requested = crate::configured_audio_route(
            &config,
            crate::audio_route::AudioProcessing::Off,
        ).unwrap();
        observation.applied = Some(transition.requested.clone());
        observation.eq_pipe_configured = false;
        let effects = AtomicUsize::new(0);
        assert!(!dispatch_failure_fixture(
            DspFailureEvent { session_generation: 41, error: shared_dsp::Error::GraphInvalid },
            false, false, &config, &runtime, Some(&transition), &observation, &effects,
        ));
        assert_eq!(effects.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn failure_event_is_revalidated_after_waiting_for_route_admission() {
        let tx = ConfigTransactionState::new();
        let (config, runtime, _, observation) = failure_route_fixture();
        let mut setup = tx.operations.begin().unwrap();
        let route_a = crate::configured_audio_route(
            &config,
            crate::audio_route::AudioProcessing::Equalizer,
        ).unwrap();
        setup.begin_audio_transition(route_a, config_save_operation::AudioTransitionKind::Equalizer).unwrap();
        setup.confirm_audio_transition();
        drop(setup);
        let transition_a = tx.audio_transition_snapshot().unwrap();
        let event = DspFailureEvent { session_generation: 41, error: shared_dsp::Error::GraphInvalid };
        let effects = AtomicUsize::new(0);
        assert!(dispatch_failure_fixture(
            event, true, false, &config, &runtime, Some(&transition_a), &observation, &effects,
        ));
        assert_eq!(effects.load(Ordering::SeqCst), 1);

        let mut holder = tx.operations.begin().unwrap();
        assert!(matches!(tx.operations.try_begin_background(), Err(config_save_operation::BackgroundAdmission::Busy)));
        let route_b = crate::configured_audio_route(
            &config,
            crate::audio_route::AudioProcessing::Equalizer,
        ).unwrap();
        holder.begin_audio_transition(route_b, config_save_operation::AudioTransitionKind::Equalizer).unwrap();
        holder.confirm_audio_transition();
        drop(holder);

        let _admission = tx.operations.try_begin_background().unwrap();
        let transition_b = tx.audio_transition_snapshot().unwrap();
        let effects_before = effects.load(Ordering::SeqCst);
        assert!(!dispatch_failure_fixture(
            event, false, false, &config, &runtime, Some(&transition_b), &observation, &effects,
        ));
        assert_eq!(effects.load(Ordering::SeqCst), effects_before);
    }

    #[test]
    fn shutdown_failure_event_never_dispatches_route_reactivation() {
        let (config, runtime, transition, observation) = failure_route_fixture();
        let effects = AtomicUsize::new(0);
        assert!(!dispatch_failure_fixture(
            DspFailureEvent { session_generation: 41, error: shared_dsp::Error::GraphInvalid },
            false, true, &config, &runtime, Some(&transition), &observation, &effects,
        ));
        assert_eq!(effects.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn confirmed_eq_command_returns_a_generation_fenced_route_projection() {
        let mut runtime = shared_dsp::Snapshot {
            phase: shared_dsp::Phase::Ready,
            verified: true,
            in_path: Some(true),
            applied: Some(crate::equalizer::flat_preset()),
            ..Default::default()
        };
        let projection = confirmed_route_projection_from_observation(
            route_confirmation_fixture(crate::audio_route::AudioProcessing::Equalizer),
            &runtime,
            supervisor_route_fixture(true),
            42,
        ).unwrap();
        assert_eq!(projection.generation, 42);
        assert_eq!(projection.operation_id.as_deref(), Some("route:17"));
        assert_eq!(projection.operation, crate::audio_route::RouteOperationState::Stable);
        let route = projection.route.unwrap();
        assert_eq!(route.state, crate::audio_route::AudioRouteState::Confirmed);
        assert_eq!(route.confirmed.unwrap().processing, crate::audio_route::AudioProcessing::Equalizer);
        assert!(projection.evidence.contains(&crate::audio_route::RouteEvidence::DspGraphVerified));
        assert_eq!(projection.pcm_acquired, None, "Shared+EQ confirmation is not Direct PCM ownership");

        runtime.verified = false;
        assert!(confirmed_route_projection_from_observation(
            route_confirmation_fixture(crate::audio_route::AudioProcessing::Equalizer),
            &runtime,
            supervisor_route_fixture(true),
            43,
        ).is_none(), "unverified DSP state cannot confirm the UI route");
    }

    #[test]
    fn unavailable_or_null_route_observations_are_not_reported_as_confirmed() {
        let runtime = shared_dsp::Snapshot::default();
        assert!(confirmed_route_projection_from_observation(
            route_confirmation_fixture(crate::audio_route::AudioProcessing::Off),
            &runtime,
            supervisor_route_fixture(true),
            1,
        ).is_none(), "EQ pipe must be absent after a confirmed bypass");
        let mut unavailable = supervisor_route_fixture(false);
        unavailable.null_output_test = true;
        assert!(confirmed_route_projection_from_observation(
            route_confirmation_fixture(crate::audio_route::AudioProcessing::Off),
            &runtime,
            unavailable,
            2,
        ).is_none(), "null output never claims a physical output route");
    }

    #[test]
    fn failed_eq_prepare_restores_queue_without_autoplay_for_playing_paused_and_stopped_origins() {
        for origin in [audio::PlaybackState::Playing, audio::PlaybackState::Paused, audio::PlaybackState::Stopped] {
            // `prepare_reserved_device_switch` has already stopped an active
            // MPD stream before this helper is called.
            let playback = Arc::new(Mutex::new(audio::PlaybackState::Stopped));
            let effects = Arc::new(Mutex::new(Vec::<&'static str>::new()));
            let snapshot = Some(audio::DeviceSwitchSnapshot {
                queue_index: 2,
                elapsed: 31.25,
                state: origin,
                selected_track: true,
            });
            let prepare_playback = playback.clone();
            let prepare_effects = effects.clone();
            let restore_playback = playback.clone();
            let restore_effects = effects.clone();

            let result = prepare_eq_after_playback_suspension(
                snapshot,
                move || {
                    assert_eq!(
                        *prepare_playback.lock().unwrap(),
                        audio::PlaybackState::Stopped
                    );
                    prepare_effects.lock().unwrap().push("prepare_dsp");
                    Err::<(), _>("graph_invalid".into())
                },
                move |saved| {
                    assert_eq!(saved, snapshot);
                    restore_effects.lock().unwrap().push("restore_queue_paused");
                    *restore_playback.lock().unwrap() = match origin {
                        audio::PlaybackState::Playing | audio::PlaybackState::Paused => audio::PlaybackState::Paused,
                        audio::PlaybackState::Stopped => audio::PlaybackState::Stopped,
                    };
                    Ok(())
                },
            );

            let (cause, rollback) = result.unwrap_err();
            assert_eq!(cause, "graph_invalid");
            assert!(rollback.is_ok());
            assert_eq!(
                *effects.lock().unwrap(),
                ["prepare_dsp", "restore_queue_paused"]
            );
            assert_eq!(
                *playback.lock().unwrap(),
                match origin {
                    audio::PlaybackState::Playing | audio::PlaybackState::Paused => audio::PlaybackState::Paused,
                    audio::PlaybackState::Stopped => audio::PlaybackState::Stopped,
                }
            );
            assert!(!effects.lock().unwrap().contains(&"resume_playback"));
        }
    }

    #[test]
    fn runtime_admission_errors_are_distinct_and_sanitized() {
        assert_eq!(
            camilla_runtime_diagnostic(shared_dsp::Error::RuntimeMissing),
            "EQ_CAMILLA_RUNTIME_MISSING"
        );
        assert_eq!(
            camilla_runtime_diagnostic(shared_dsp::Error::RuntimeUntrusted),
            "EQ_CAMILLA_RUNTIME_UNTRUSTED"
        );
        assert_eq!(
            mpd_eq_runtime_diagnostic("EQ_MPD_RUNTIME_MISSING"),
            "EQ_MPD_RUNTIME_MISSING"
        );
        assert_eq!(
            mpd_eq_runtime_diagnostic("private path /home/user/runtime"),
            "EQ_MPD_RUNTIME_UNAVAILABLE"
        );
    }

    #[test]
    fn route_failure_diagnostic_keeps_the_exact_stage_and_never_logs_raw_error_text() {
        let details = route_failure_details(
            "dsp_prepared_validation",
            "EQ_GraphInvalid; private path /home/user/music",
            true,
        );
        assert_eq!(details["stage"], "dsp_prepared_validation");
        assert_eq!(details["code"], "graph_invalid");
        assert_eq!(details["output_changed"], true);
        assert!(!details.to_string().contains("/home/user/music"));

        let known = route_failure_details("mpd_eq_output_start", "EQ_GraphInvalid", false);
        assert_eq!(known["code"], "graph_invalid");
    }

    fn private_equalizer_store(label: &str) -> (std::path::PathBuf, EqualizerStore) {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "sonante-eq-{label}-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir(&root).unwrap();
        let store = EqualizerStore::new(root.join("eq.json"));
        (root, store)
    }

    #[test]
    fn enabled_intent_and_selected_preset_survive_edits_and_restart_load() {
        let (root, store) = private_equalizer_store("intent");
        let initial = store.load().unwrap();
        let mut tuned = crate::equalizer::flat_preset();
        tuned.bands[0].enabled = true;
        tuned.bands[0].gain_db = 3.5;
        edit_store(
            &store,
            &revision(&initial).unwrap(),
            Edit::Create { name: "Desk".into(), source: None, preset: Some(tuned.clone()) },
        )
        .unwrap();
        let created = store.load().unwrap();
        let selected = created.active_preset.clone();
        let selected_id = match &selected { PresetRef::User { id } => id.clone(), _ => panic!("user preset expected") };
        assert_eq!(created.preset(&selected).unwrap().bands[0].gain_db, 3.5);

        assert!(!created.enabled, "a newly created EQ remains explicitly disabled");
        assert!(!startup_restore_allowed(created.enabled, true, true, true, true, false, false, true, false));

        update_preference(&store, &PreferenceUpdate::SetEnabled(true)).unwrap();
        let enabled = store.load().unwrap();
        edit_store(
            &store,
            &revision(&enabled).unwrap(),
            Edit::Rename { id: selected_id, name: "Desk revised".into() },
        )
        .unwrap();
        // A fresh load models the next application launch: the desired bit and
        // complete preset data are restored from the private store.
        let restarted = store.load().unwrap();
        assert!(restarted.enabled);
        assert_eq!(restarted.active_preset, selected);
        let restored_preset = restarted.preset(&restarted.active_preset).unwrap();
        assert_eq!(restored_preset.bands, tuned.bands);
        assert_eq!(restored_preset.name, "Desk revised");
        let (_, saved_revision) = load_from_store(&store).unwrap();
        update_preference(
            &store,
            &PreferenceUpdate::RequireEnabledRevision(saved_revision.clone()),
        )
        .unwrap();
        assert!(startup_restore_allowed(true, true, true, true, true, false, false, true, false));

        update_preference(&store, &PreferenceUpdate::SetEnabled(false)).unwrap();
        assert!(!store.load().unwrap().enabled);
        assert_eq!(
            update_preference(
                &store,
                &PreferenceUpdate::RequireEnabledRevision(saved_revision)
            ),
            Err("EQ_STARTUP_RESTORE_SUPERSEDED".into()),
            "a stale startup request cannot re-enable an explicitly disabled EQ"
        );
        assert_eq!(store.load().unwrap().active_preset, selected);
        std::fs::remove_file(root.join("eq.json")).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn explicit_enable_preference_is_persisted_only_after_route_confirmation() {
        let (root, store) = private_equalizer_store("confirmed-intent");
        let enabling = PreferenceUpdate::SetEnabled(true);
        validate_preference_before_route(&store, &enabling).unwrap();
        assert!(
            !store.load().unwrap().enabled,
            "failed activation leaves the last confirmed preference unchanged"
        );
        // The caller invokes this only after set_route_admitted returns success
        // and the route handle has been confirmed.
        persist_preference_after_route(&store, &enabling).unwrap();
        assert!(store.load().unwrap().enabled);

        let disabling = PreferenceUpdate::SetEnabled(false);
        validate_preference_before_route(&store, &disabling).unwrap();
        assert!(
            store.load().unwrap().enabled,
            "a pending bypass does not rewrite the saved state"
        );
        persist_preference_after_route(&store, &disabling).unwrap();
        assert!(!store.load().unwrap().enabled);

        std::fs::remove_file(root.join("eq.json")).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn startup_restore_requires_owned_shared_ready_and_idle_audio() {
        let safe = (true, true, true, true, true, false, false, true, false);
        assert!(startup_restore_allowed(safe.0, safe.1, safe.2, safe.3, safe.4, safe.5, safe.6, safe.7, safe.8));
        for index in 0..9 {
            let mut conditions = safe;
            match index {
                0 => conditions.0 = false, // Explicitly disabled.
                1 => conditions.1 = false, // Direct or first-run route.
                2 => conditions.2 = false, // No owned MPD process.
                3 => conditions.3 = false, // Shared route not confirmed.
                4 => conditions.4 = false, // Startup queue not ready.
                5 => conditions.5 = true,  // Isolated null output test.
                6 => conditions.6 = true,  // Existing EQ pipe.
                7 => conditions.7 = false, // Runtime is not idle.
                _ => conditions.8 = true,   // Shutdown requested.
            }
            assert!(
                !startup_restore_allowed(
                    conditions.0, conditions.1, conditions.2, conditions.3,
                    conditions.4, conditions.5, conditions.6, conditions.7, conditions.8
                ),
                "unsafe startup condition {index} must defer restoration"
            );
        }

        let state = shared_dsp::State::new();
        assert!(state.begin_restore());
        let preparing = state.snapshot();
        assert_eq!(preparing.phase, shared_dsp::Phase::Preparing);
        assert!(!preparing.verified);
        assert!(!startup_restore_confirmed(&preparing));
        state.cancel_restore();
        assert_eq!(state.snapshot().phase, shared_dsp::Phase::Off);
        state.begin_shutdown();
        assert!(!state.begin_restore());
        state.join();

        let confirmed = shared_dsp::Snapshot {
            phase: shared_dsp::Phase::Ready,
            applied: Some(crate::equalizer::flat_preset()),
            in_path: Some(true),
            verified: true,
            ..Default::default()
        };
        assert!(startup_restore_confirmed(&confirmed));
        assert!(!startup_restore_confirmed(&shared_dsp::Snapshot {
            in_path: Some(false),
            ..confirmed
        }));
        assert!(!startup_restore_confirmed(&shared_dsp::Snapshot {
            phase: shared_dsp::Phase::Error,
            error: Some(shared_dsp::Error::ApplyFailed),
            ..Default::default()
        }));
    }

    #[test]
    fn normal_dsp_shutdown_does_not_change_saved_eq_intent() {
        let (root, store) = private_equalizer_store("shutdown");
        update_preference(&store, &PreferenceUpdate::SetEnabled(true)).unwrap();
        let dsp = shared_dsp::State::new();
        dsp.begin_shutdown();
        dsp.join();
        assert!(store.load().unwrap().enabled);
        std::fs::remove_file(root.join("eq.json")).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn autoeq_copy_persists_without_changing_selected_preset_or_enable_intent() {
        let (root, store) = private_equalizer_store("autoeq-copy");
        let initial = store.load().unwrap();
        edit_store(
            &store,
            &revision(&initial).unwrap(),
            Edit::Create { name: "Current".into(), source: None, preset: Some(equalizer::flat_preset()) },
        ).unwrap();
        update_preference(&store, &PreferenceUpdate::SetEnabled(true)).unwrap();
        let before = store.load().unwrap();
        let selected = before.active_preset.clone();
        let document = "Preamp: 2 dB\nFilter 1: ON LSC Fc 105 Hz Gain 3 dB Q 0.7\n".to_string();
        edit_store(&store, &revision(&before).unwrap(), Edit::ImportAutoEq { document, name: "Imported profile".into() }).unwrap();

        // Reload from disk: import persists the full copy but does not select,
        // enable, apply, or otherwise change the current EQ intent.
        let after = store.load().unwrap();
        assert_eq!(after.active_preset, selected);
        assert!(after.enabled);
        assert_eq!(after.user_presets.len(), before.user_presets.len() + 1);
        let imported = after.user_presets.iter().find(|p| p.name == "Imported profile").unwrap();
        assert_eq!(imported.preamp_db, 2.0);
        assert_eq!(imported.bands[0].frequency_hz, 105.0);
        assert_eq!(imported.bands[0].filter_type, equalizer::EqFilterType::LowShelf);
        std::fs::remove_file(root.join("eq.json")).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn private_crud_cas_does_not_activate_and_preserves_corruption() {
        let dir = std::env::temp_dir().join(format!("sonante-eq-crud-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("equalizer-shared-v1.json");
        let store = EqualizerStore::new(path.clone());
        let base = store.load().unwrap();
        let initial = revision(&base).unwrap();
        let mut preset = equalizer::flat_preset();
        preset.preamp_db = -4.;
        edit_store(
            &store,
            &initial,
            Edit::Create {
                name: "Desk".into(),
                source: None,
                preset: Some(preset.clone()),
            },
        )
        .unwrap();
        let saved = store.load().unwrap();
        assert!(!saved.enabled);
        assert_eq!(saved.active().unwrap().preamp_db, -4.);
        let protection = shared_dsp::safety::assess(&saved.active().unwrap(), 48_000).unwrap();
        assert!((protection.effective_preamp_db - (-4.)).abs() < 1e-10);
        assert!(protection.attenuation_db.abs() < 1e-10);
        let id = saved.active().unwrap().id;
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(
            edit_store(
                &store,
                &initial,
                Edit::Rename {
                    id: id.clone(),
                    name: "Changed".into()
                }
            ),
            Err("EQ_STORE_CHANGED".into())
        );
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        edit_store(
            &store,
            &revision(&saved).unwrap(),
            Edit::Rename {
                id: id.clone(),
                name: "Office".into(),
            },
        )
        .unwrap();
        let saved = store.load().unwrap();
        assert_eq!(saved.active().unwrap().name, "Office");
        preset.bands.pop();
        assert_eq!(
            edit_store(
                &store,
                &revision(&saved).unwrap(),
                Edit::Update {
                    id: id.clone(),
                    preset
                }
            ),
            Err("EQ_PRESET_INVALID".into())
        );
        edit_store(
            &store,
            &revision(&saved).unwrap(),
            Edit::Delete {
                reference: PresetRef::User { id },
            },
        )
        .unwrap();
        assert_eq!(store.load().unwrap().active().unwrap().id, "flat");
        std::fs::write(&path, b"broken").unwrap();
        assert!(edit_store(
            &store,
            "",
            Edit::Select {
                reference: PresetRef::BuiltIn { id: "flat".into() }
            }
        )
        .is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"broken");
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}

#[cfg(test)]
#[test]
fn bypass_level_return_ack_is_bound_to_current_profile_before_any_effect() {
    let p = crate::equalizer::flat_preset();
    let current = shared_dsp::Snapshot {
        applied: Some(p.clone()),
        verified: true,
        ..Default::default()
    };
    assert!(confirm_level_return(&current, None).is_err());
    assert!(confirm_level_return(&current, Some(&p)).is_ok());
    let mut different = p.clone();
    different.preamp_db = -6.;
    assert!(confirm_level_return(&current, Some(&different)).is_err());
    assert!(confirm_level_return(&Default::default(), None).is_ok());
}

#[cfg(test)]
mod daily_tests {
 use super::*;
 #[test]
 fn imported_copy_and_equipment_use_cas_without_activation_or_lost_references() {
  let root=std::env::temp_dir().join(format!("seq-daily-cas-{}",std::process::id()));std::fs::create_dir(&root).unwrap();let store=EqualizerStore::new(root.join("eq.json"));
  let document=crate::equalizer_portable::export(&crate::equalizer::built_in_presets()[2]).unwrap();let initial=store.load().unwrap();let rev=revision(&initial).unwrap();
  edit_store(&store,&rev,Edit::Import{document:document.clone(),name:"Travel".into()}).unwrap();let c=store.load().unwrap();assert!(!c.enabled);assert_eq!(c.user_presets.len(),1);assert_ne!(c.user_presets[0].id,"import_preview");let selected=c.active_preset.clone();
  let bytes=std::fs::read(root.join("eq.json")).unwrap();assert_eq!(edit_store(&store,&rev,Edit::Import{document:document.clone(),name:"Stale".into()}),Err("EQ_STORE_CHANGED".into()));assert_eq!(std::fs::read(root.join("eq.json")).unwrap(),bytes);
  assert!(edit_store(&store,&revision(&c).unwrap(),Edit::Import{document,name:"Travel".into()}).is_err());assert_eq!(std::fs::read(root.join("eq.json")).unwrap(),bytes);
  edit_store(&store,&revision(&c).unwrap(),Edit::LinkEquipment{id:None,name:"DAC and headphones".into(),reference:selected.clone()}).unwrap();let c=store.load().unwrap();assert!(!c.enabled);let equipment=c.equipment_profiles[0].clone();
  assert!(edit_store(&store,&revision(&c).unwrap(),Edit::Delete{reference:selected.clone()}).is_err());assert_eq!(store.load().unwrap(),c);
  edit_store(&store,&revision(&c).unwrap(),Edit::Rename{id:c.user_presets[0].id.clone(),name:"Renamed".into()}).unwrap();let c=store.load().unwrap();assert_eq!(c.equipment_profiles[0].preferred_preset,Some(selected.clone()));
  edit_store(&store,&revision(&c).unwrap(),Edit::UnlinkEquipment{id:equipment.id}).unwrap();let c=store.load().unwrap();assert_eq!(c.user_presets.len(),1);
  edit_store(&store,&revision(&c).unwrap(),Edit::Delete{reference:selected}).unwrap();assert!(store.load().unwrap().user_presets.is_empty());std::fs::remove_file(root.join("eq.json")).unwrap();std::fs::remove_dir(root).unwrap();
 }
 #[test]
 fn equipment_is_optional_in_legacy_schema_and_references_names_and_limits_are_validated() {
  let c=EqualizerConfig::default();let mut v=serde_json::to_value(&c).unwrap();v.as_object_mut().unwrap().remove("equipment_profiles");let mut c:EqualizerConfig=serde_json::from_value(v).unwrap();assert!(c.equipment_profiles.is_empty());
  let flat=PresetRef::BuiltIn{id:"flat".into()};c.link_equipment(None,"Desk",flat.clone()).unwrap();let saved=c.clone();assert!(c.link_equipment(None,"desk",flat.clone()).is_err());assert_eq!(c,saved);
  assert!(c.link_equipment(Some("missing".into()),"Unknown",flat.clone()).is_err());assert!(c.link_equipment(None,"Bad",PresetRef::User{id:"missing".into()}).is_err());assert_eq!(c,saved);
  for i in 1..32 {c.link_equipment(None,&format!("equipment {i}"),flat.clone()).unwrap();}let saved=c.clone();assert!(c.link_equipment(None,"Overflow",flat).is_err());assert_eq!(c,saved);assert!(!c.enabled);
 }
}

#[cfg(test)]
#[test]
fn reference_bypass_confirmation_remains_bound_to_the_actual_negative_gain_source() {
    let p=crate::equalizer::built_in_presets()[2].clone();
    let snapshot=shared_dsp::Snapshot{comparison:Some(shared_dsp::comparison::Comparison{token:"owned".into(),side:shared_dsp::comparison::Side::Reference,source:p.clone(),effective_gain_db:shared_dsp::safety::assess(&p,48000).unwrap().effective_preamp_db,interrupted:false}),applied:None,verified:true,..Default::default()};
    assert!(confirm_level_return(&snapshot,None).is_err());assert!(confirm_level_return(&snapshot,Some(&p)).is_ok());let mut different=p.clone();different.preamp_db-=1.;assert!(confirm_level_return(&snapshot,Some(&different)).is_err());
}
