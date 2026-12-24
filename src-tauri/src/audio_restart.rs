//! Another try at the audio, asked from the phone when it may be the only control: only the engine
//! that Sonante owns is restarted, never the device. It repeats the opening of Sonante, so the queue
//! comes back stopped, the volume is the one that was there, and a Direct output whose volume policy
//! was not confirmed on the desktop still refuses to play.
use crate::{
    audio::{AudioEngine, CurrentMedia}, config::{AppConfig, CoordinatedAudioMode}, direct_playback::{Gate, StartupPlayback},
    remote::{self, Guard}, shared_dsp, supervisor::{MpdHealth, MpdProcessObservation, MpdSupervisor, MpdUnavailableReason},
    AudioState, ConfigState, ConfigTransactionState, SupervisorState,
};
use std::sync::{mpsc, Arc, Mutex};
use tauri::{AppHandle, Manager};

/// What the phone is told; nothing while the audio works.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Trouble { Starting, WaitingSource, Failed, NotResponding }

impl Trouble {
    /// Sonante itself is still trying in the other two.
    fn may_retry(self) -> bool { matches!(self, Self::Failed | Self::NotResponding) }
}

/// `busy`: a Save, or another operation that owns the audio, is going on and may stop the engine for
/// a moment. `silent`: the phone was fed before and has not been for some seconds.
fn judge(startup: StartupPlayback, busy: bool, process: &MpdProcessObservation, health: &MpdHealth, silent: bool) -> Option<Trouble> {
    if startup == StartupPlayback::Restoring { return Some(Trouble::Starting); }
    if busy { return None; }
    match process {
        MpdProcessObservation::NotRunning(MpdHealth::Unavailable(MpdUnavailableReason::WaitingForSource)) => Some(Trouble::WaitingSource),
        MpdProcessObservation::NotRunning(_) => Some(Trouble::Failed),
        MpdProcessObservation::Running if startup == StartupPlayback::RecoveryRequired => Some(Trouble::Failed),
        MpdProcessObservation::Running => (silent || matches!(health, MpdHealth::Unavailable(_))).then_some(Trouble::NotResponding),
    }
}

pub(crate) fn observe(app: &AppHandle) -> Option<Trouble> {
    let startup = app.state::<Arc<Gate>>().startup();
    let busy = app.state::<ConfigTransactionState>().operations.busy();
    if startup == StartupPlayback::Restoring || busy {
        return judge(startup, busy, &MpdProcessObservation::Running, &MpdHealth::Starting, false);
    }
    let silent = app.try_state::<remote::State>().is_some_and(|state| state.silent());
    let state = app.state::<SupervisorState>();
    let mut supervisor = state.0.lock().ok()?;
    let process = supervisor.observe_health().ok()?;
    judge(startup, busy, &process, supervisor.health(), silent)
}

/// Answers as soon as the restart was admitted; the rest shows in the state the phone reads.
pub(crate) fn retry(app: &AppHandle, current: &Guard) -> Result<(), String> {
    match observe(app) {
        Some(trouble) if trouble.may_retry() => {}
        Some(_) => return Err("PLAYBACK_STARTUP_BUSY".into()),
        None => return Err("REMOTE_CHANGED".into()),
    }
    let previous = remote::authorized_effect(current, || {
        app.state::<Arc<Gate>>().begin_audio_restart().ok_or_else(|| "PLAYBACK_STARTUP_BUSY".into())
    })?;
    let (admitted, admission) = mpsc::channel();
    let worker = app.clone();
    let spawned = std::thread::Builder::new().name("sonante-audio-restart".into()).spawn(move || run(worker, previous, admitted));
    let result = if spawned.is_ok() { admission.recv().unwrap_or_else(|_| Err("REMOTE_UNAVAILABLE".into())) } else { Err("REMOTE_UNAVAILABLE".into()) };
    // Nothing was touched: the audio is as it was.
    if result.is_err() { app.state::<Arc<Gate>>().set_startup(previous); }
    result
}

enum Step { Answers, Restore, Relaunched(Option<crate::analyzer::AnalyzerOwner>) }

fn run(app: AppHandle, previous: StartupPlayback, admitted: mpsc::Sender<Result<(), String>>) {
    let step = {
        let transactions = app.state::<ConfigTransactionState>();
        let Some(_restart) = transactions.try_begin_restart() else { let _ = admitted.send(Err("REMOTE_BUSY".into())); return; };
        let Ok(_operation) = transactions.operations.try_begin_background() else { let _ = admitted.send(Err("REMOTE_BUSY".into())); return; };
        let config = match saved_config(&app) {
            Ok(config) => config,
            Err(error) => { let _ = admitted.send(Err(error)); return; }
        };
        let _ = admitted.send(Ok(()));
        if engine_answers(&app) {
            Ok(if previous == StartupPlayback::RecoveryRequired { Step::Restore } else { Step::Answers })
        } else {
            let capture = app.state::<crate::AnalyzerState>().0.lock().ok().and_then(|mut analyzer| analyzer.suspend_for_output_switch(&app).0);
            let place = crate::remote_bridge::last_place(&app);
            if config.coordinated_audio_mode == Some(CoordinatedAudioMode::Equalizer) {
                // As at the opening: nothing plays without the Equalizer that was chosen.
                app.state::<Arc<Gate>>().set_eq_restore_required(true);
            }
            relaunch(&app.state::<SupervisorState>().0, &app.state::<AudioState>().0, &config, place, || {
                app.state::<shared_dsp::State>().stop().map_err(|error| error.to_string())
            }).map(|()| Step::Relaunched(capture))
        }
    };
    eprintln!("[Audio] phone_audio_restart={}", match &step {
        Ok(Step::Answers) => "already_answering", Ok(Step::Restore) => "restore", Ok(Step::Relaunched(_)) => "relaunched",
        Err(_) => "engine_start_failed",
    });
    match step {
        Ok(Step::Answers) => app.state::<Arc<Gate>>().set_startup(StartupPlayback::Ready),
        Ok(Step::Restore) => { tauri::async_runtime::block_on(crate::complete_startup_after_ready(app.clone(), true)); }
        Ok(Step::Relaunched(capture)) => {
            crate::start_engine_services(&app);
            if tauri::async_runtime::block_on(crate::complete_startup_after_ready(app.clone(), false)) {
                crate::equalizer_commands::resume_mode_analyzer(app.clone(), capture);
            }
        }
        Err(error) => {
            eprintln!("[Audio] phone_audio_restart_cause={}", crate::diagnostics::error_summary(&error));
            crate::finish_startup_playback(&app, crate::StartupAttemptResult::Fatal);
        }
    }
    let _ = tauri::async_runtime::block_on(crate::get_playback_status(app, None));
}

/// The configuration in use, only while it is also the saved one and no change of it is pending.
fn saved_config(app: &AppHandle) -> Result<AppConfig, String> {
    crate::audio_transition_journal::AudioTransitionJournal::ensure_no_recovery_pending()?;
    let config = app.state::<ConfigState>().0.lock().map_err(|_| "REMOTE_BUSY")?.clone();
    if config.first_run || AppConfig::load()? != config { return Err("REMOTE_UNAVAILABLE".into()); }
    Ok(config)
}

fn engine_answers(app: &AppHandle) -> bool {
    app.state::<SupervisorState>().0.lock().is_ok_and(|mut supervisor| matches!(supervisor.observe_health(), Ok(MpdProcessObservation::Running)))
        && app.state::<AudioState>().0.lock().is_ok_and(|audio| audio.probe_mpd().is_ok() && audio.get_telemetry_status().is_ok())
}

/// Ends the engine that Sonante owns, if there is still one, and starts another. The queue in memory
/// waits to be put back by the same step that puts it back at the opening.
fn relaunch(supervisor: &Mutex<MpdSupervisor>, audio: &Mutex<AudioEngine>, config: &AppConfig, place: Option<(CurrentMedia, f64)>,
    release_dsp: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    audio.lock().map_err(|_| "Playback unavailable")?.expect_new_engine(place)?;
    let mut supervisor = supervisor.lock().map_err(|_| "supervisor unavailable")?;
    supervisor.stop()?;
    supervisor.confirm_eq_fifo_release()?;
    release_dsp()?;
    supervisor.start(config).map(|_| ())
}

#[cfg(test)]
#[path = "audio_restart_tests.rs"]
mod tests;
