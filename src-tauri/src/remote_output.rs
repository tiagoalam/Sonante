//! Changing the audio output from the phone. Nothing here opens a device or
//! writes a setting by itself: every change is one of the PC's own operations,
//! so consent, resume and the return to the previous mode are the same.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Target {
    Direct,
    Shared,
    Equalizer,
    /// The volume confirmation of a Direct output that was never answered.
    ConfirmDirect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mode {
    Shared,
    Equalizer,
    Direct,
}

/// What the PC confirms right now. The device ids never leave this process.
#[derive(Clone, Debug, Default)]
pub(crate) struct Observed {
    pub mode: Option<Mode>,
    pub device: Option<String>,
    pub devices: Vec<(String, String)>,
    pub playing: bool,
    pub confirm_pending: bool,
    /// Attenuation that leaving the equalizer gives back.
    pub bypass_db: Option<f64>,
    /// Why nothing may change now (first run, another operation).
    pub refusal: Option<&'static str>,
    /// Everything else a warning was based on: settings, equalizer, engine.
    pub material: String,
}

/// The operation of the PC that answers a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Plan {
    Direct { device: String },
    SharedFromDirect,
    SharedFromEqualizer,
    Equalizer,
    ConfirmDirect,
}

pub(crate) trait Driver: Send + Sync + 'static {
    fn observe(&self) -> Result<Observed, String>;
    fn apply(&self, plan: Plan) -> Result<(), String>;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Phase {
    #[default]
    Idle,
    Switching,
    Done,
    Failed(&'static str),
}

/// How long the phone is told how a change ended; after that the message is old news.
const RESULT_SHOWN: Duration = Duration::from_secs(60);

#[derive(Default)]
struct Job {
    phase: Phase,
    ended: Option<Instant>,
}

/// One change at a time, running on the PC whether or not the phone stays.
pub(crate) struct Jobs {
    job: Mutex<Job>,
    now: Box<dyn Fn() -> Instant + Send + Sync>,
}

impl Default for Jobs {
    fn default() -> Self { Self::with_clock(Instant::now) }
}

impl Jobs {
    pub(crate) fn with_clock(now: impl Fn() -> Instant + Send + Sync + 'static) -> Self {
        Self { job: Mutex::default(), now: Box::new(now) }
    }
    pub(crate) fn phase(&self) -> Phase {
        let Ok(job) = self.job.lock() else { return Phase::Failed("failed") };
        match job.ended {
            Some(ended) if (self.now)().saturating_duration_since(ended) >= RESULT_SHOWN => Phase::Idle,
            _ => job.phase,
        }
    }
    fn finish(&self, result: Phase) {
        if let Ok(mut job) = self.job.lock() {
            *job = Job { phase: result, ended: Some((self.now)()) };
        }
    }
}

pub(crate) static JOBS: std::sync::LazyLock<Arc<Jobs>> = std::sync::LazyLock::new(Arc::default);

pub(crate) fn device_key(id: &str) -> String {
    crate::remote::digest(format!("output-device\0{id}").as_bytes())
}

pub(crate) fn revision(observed: &Observed) -> String {
    let devices: Vec<_> = observed.devices.iter().map(|(id, _)| id).collect();
    let value = json!([observed.mode, observed.device, devices, observed.playing, observed.confirm_pending, observed.material]);
    crate::remote::digest(value.to_string().as_bytes())
}

pub(crate) fn view(observed: &Observed, phase: Phase) -> Value {
    let name = |wanted: &str| observed.devices.iter().find(|(id, _)| id == wanted).map(|(_, name)| name.clone());
    let devices: Vec<_> = observed.devices.iter().take(32)
        .map(|(id, name)| json!({"key": device_key(id), "name": name.chars().take(120).collect::<String>()}))
        .collect();
    let (state, reason) = match phase {
        Phase::Idle => ("idle", None),
        Phase::Switching => ("switching", None),
        Phase::Done => ("done", None),
        Phase::Failed(reason) => ("failed", Some(reason)),
    };
    json!({
        "revision": revision(observed),
        "mode": observed.mode,
        "device": observed.device.as_deref().and_then(|id| name(id).map(|name| json!({"key": device_key(id), "name": name}))),
        "devices": devices,
        "playing": observed.playing,
        "confirmPending": observed.confirm_pending,
        "bypassDb": observed.bypass_db,
        "refusal": observed.refusal,
        "phase": state,
        "reason": reason,
    })
}

fn plan(observed: &Observed, target: Target, device: Option<&str>) -> Result<Plan, String> {
    const CHANGED: &str = "REMOTE_CHANGED";
    if target == Target::ConfirmDirect {
        return if observed.confirm_pending && device.is_none() { Ok(Plan::ConfirmDirect) } else { Err(CHANGED.into()) };
    }
    let mode = observed.mode.ok_or(CHANGED)?;
    match target {
        Target::Direct => {
            let wanted = device.ok_or(CHANGED)?;
            // Looked up among the devices present now: an unplugged DAC is refused.
            let (id, _) = observed.devices.iter().find(|(id, _)| device_key(id) == wanted).ok_or(CHANGED)?;
            if mode == Mode::Direct && observed.device.as_deref() == Some(id.as_str()) {
                return Err(CHANGED.into());
            }
            Ok(Plan::Direct { device: id.clone() })
        }
        Target::Shared if device.is_none() => match mode {
            Mode::Direct => Ok(Plan::SharedFromDirect),
            Mode::Equalizer => Ok(Plan::SharedFromEqualizer),
            Mode::Shared => Err(CHANGED.into()),
        },
        Target::Equalizer if device.is_none() && mode != Mode::Equalizer => Ok(Plan::Equalizer),
        _ => Err(CHANGED.into()),
    }
}

/// A short reason for the phone; the previous mode is restored by the operation itself.
fn failure(error: &str) -> &'static str {
    if error.contains("BUSY") && error.contains("ALSA") {
        "device_busy"
    } else if error.contains("ALSA_DIRECT") {
        "device_unavailable"
    } else if error.contains("BUSY") {
        "busy"
    } else if error.contains("EQ_") {
        "equalizer"
    } else {
        "failed"
    }
}

/// Accepts or refuses at once; the change itself runs apart from the request.
pub(crate) fn request<D: Driver>(
    jobs: &Arc<Jobs>,
    driver: Arc<D>,
    target: Target,
    device: Option<&str>,
    seen: &str,
    current: crate::remote::Guard,
) -> Result<(), String> {
    let plan = {
        let mut job = jobs.job.lock().map_err(|_| "REMOTE_BUSY")?;
        if job.phase == Phase::Switching {
            return Err("REMOTE_BUSY".into());
        }
        if !current() {
            return Err("REMOTE_CHANGED".into());
        }
        let observed = driver.observe()?;
        if observed.refusal.is_some() {
            return Err("REMOTE_BUSY".into());
        }
        if revision(&observed) != seen {
            return Err("REMOTE_CHANGED".into());
        }
        let plan = plan(&observed, target, device)?;
        *job = Job { phase: Phase::Switching, ended: None };
        plan
    };
    let worker = jobs.clone();
    let spawned = std::thread::Builder::new().name("sonante-output".into()).spawn(move || {
        // Asked again: access may have been revoked since the request arrived.
        let result = if current() { driver.apply(plan) } else { Err("REMOTE_REVOKED".into()) };
        worker.finish(match result {
            Ok(()) => Phase::Done,
            Err(error) if error == "REMOTE_REVOKED" => Phase::Failed("revoked"),
            Err(error) => {
                eprintln!("[RemoteOutput] failed: {}", crate::diagnostics::error_summary(&error));
                Phase::Failed(failure(&error))
            }
        });
    });
    if spawned.is_err() {
        jobs.finish(Phase::Failed("failed"));
        return Err("REMOTE_BUSY".into());
    }
    Ok(())
}

/// The PC itself: each plan is the command its own screen calls.
pub(crate) struct Pc(pub tauri::AppHandle);

impl Driver for Pc {
    fn observe(&self) -> Result<Observed, String> {
        use tauri::Manager;
        let app = &self.0;
        let config = app.state::<crate::ConfigState>().0.lock().map_err(|_| "REMOTE_BUSY")?.clone();
        let transactions = app.state::<crate::ConfigTransactionState>();
        let refusal = if config.first_run {
            Some("setup")
        } else if crate::null_output_test_mode() || !crate::mpd_engine::COORDINATED_MODE_AVAILABLE {
            Some("unavailable")
        } else if transactions.shutdown_requested() || transactions.shutdown_started()
            || transactions.operations.reject_active().is_err()
        {
            Some("busy")
        } else {
            None
        };
        let playing = {
            let audio = app.state::<crate::AudioState>();
            let audio = audio.0.lock().map_err(|_| "REMOTE_BUSY")?;
            audio.get_telemetry_status().is_ok_and(|status| status.state == "play")
        };
        let output = crate::equalizer_commands::remote_output_state(app)?;
        let confirm_pending = config.direct_context().is_some() && config.confirmed_direct_choice().is_none();
        let direct = output.mode == Some(Mode::Direct) || confirm_pending;
        let material = serde_json::to_string(&(&config.audio_output_type, &config.alsa_device, config.dop_enabled,
            config.direct_muted, &config.direct_volume_choice, config.coordinated_audio_mode, config.dsd_to_pcm_authorized,
            &output.material)).map_err(|_| "REMOTE_UNAVAILABLE")?;
        Ok(Observed {
            mode: output.mode,
            device: direct.then(|| config.alsa_device.clone()),
            devices: crate::get_audio_devices().into_iter().map(|device| (device.id, device.name)).collect(),
            playing,
            confirm_pending,
            bypass_db: output.bypass_db,
            refusal,
            material,
        })
    }

    fn apply(&self, plan: Plan) -> Result<(), String> {
        use tauri::{Emitter, Manager};
        let app = self.0.clone();
        let save = |change: &dyn Fn(&mut crate::config::AppConfig)| -> Result<(), String> {
            let mut next = app.state::<crate::ConfigState>().0.lock().map_err(|_| "REMOTE_BUSY")?.clone();
            change(&mut next);
            tauri::async_runtime::block_on(crate::save_config(
                next, None, None, app.clone(), app.state(), app.state(), app.state(), app.state(), app.state(), app.state(),
            )).map(|_| ())
        };
        let result = match plan {
            // The phone only sends this after the warning of the PC was accepted
            // there, so the choice is recorded exactly as the PC records it.
            Plan::Direct { device } => save(&|next| {
                next.audio_output_type = "alsa".into();
                next.alsa_device = device.clone();
                next.direct_volume_choice = next.direct_context();
            }),
            Plan::SharedFromDirect => save(&|next| {
                next.audio_output_type = "pipewire".into();
                next.direct_volume_choice = None;
            }),
            Plan::SharedFromEqualizer => {
                let applied = app.state::<crate::shared_dsp::State>().snapshot().applied;
                tauri::async_runtime::block_on(crate::equalizer_commands::apply_equalizer(false, None, applied, app.clone()))
                    .map(|_| ())
            }
            Plan::Equalizer => tauri::async_runtime::block_on(crate::equalizer_commands::coordinate_audio_mode(
                app.clone(), crate::config::CoordinatedAudioMode::Equalizer, None,
            )),
            Plan::ConfirmDirect => {
                let expected = app.state::<crate::ConfigState>().0.lock().map_err(|_| "REMOTE_BUSY")?.clone();
                let intent = app.state::<crate::AudioState>().0.lock().map_err(|_| "REMOTE_BUSY")?.current_playback_intent();
                tauri::async_runtime::block_on(crate::confirm_direct_volume_choice(app.clone(), expected, intent))
            }
        };
        // Success or not, the screen of the PC reads the real output again.
        let _ = app.emit_to("main", "output-changed-remotely", ());
        result
    }
}

#[cfg(test)]
#[path = "remote_output_tests.rs"]
mod tests;
