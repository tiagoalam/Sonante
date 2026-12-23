//! Level of the headphone adjustments. It starts close to full scale and comes down 1 dB
//! at a time, only when the processed signal really passed full scale.
//!
//! CamillaDSP's `GetClippedSamples` stays at zero here: its PipeWire output is floating
//! point and that conversion never clips. `GetSignalPeaksSinceStart` gives the exact peak
//! of the processed signal, which is what is compared with full scale.
use super::runtime::{CamillaRuntimeController, RuntimeTransport};
use super::safety;
use crate::equalizer::EqPreset;
use std::time::{Duration, Instant};

/// 0.001 dB above full scale: rounding of a full-scale track is not saturation.
const FULL_SCALE: f64 = 1.0001;
const STEP_DB: f64 = 1.;
const CHECK_EVERY: Duration = Duration::from_secs(1);
/// Blocks computed before a change still reach the meter for a moment.
const SETTLE: Duration = Duration::from_millis(500);
/// A dense passage costs one step at a time, never a burst.
const BETWEEN_STEPS: Duration = Duration::from_secs(5);

pub(super) struct Watch { armed: bool, floor: bool, changed: Instant, checked: Option<Instant>, stepped: Option<Instant> }

impl Watch {
    pub(super) fn new(now: Instant) -> Self { Self { armed: false, floor: false, changed: now, checked: None, stepped: None } }

    /// The new level when it had to come down.
    pub(super) fn tick<T: RuntimeTransport>(&mut self, controller: &CamillaRuntimeController<T>, preset: &EqPreset, now: Instant) -> Option<f64> {
        if self.floor || !safety::is_headphone(preset)
            || self.checked.is_some_and(|at| now.saturating_duration_since(at) < CHECK_EVERY)
            || now.saturating_duration_since(self.changed) < SETTLE { return None; }
        self.checked = Some(now);
        if !self.armed {
            self.armed = controller.reset_peaks().is_ok();
            return None;
        }
        if self.stepped.is_some_and(|at| now.saturating_duration_since(at) < BETWEEN_STEPS)
            || controller.playback_peak().ok()? <= FULL_SCALE { return None; }
        let level = safety::assess(preset, 48_000).ok()?.effective_preamp_db + controller.rest();
        let step = (level - safety::headphone_floor(preset)).min(STEP_DB);
        if step < 0.01 { self.floor = true; return None; }
        controller.set_rest(controller.rest() - step).ok()?;
        *self = Self { stepped: Some(now), ..Self::new(now) };
        Some(level - step)
    }
}
