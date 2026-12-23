//! Listening to other filters for a while: headphone comparisons and blind tests.
//! Only the running engine changes. The adjustment in use stays published and saved, and
//! whatever ends the session (Direct, a lost DAC, closing the app) ends this with it.
use super::*;

/// Nobody touched the test for this long: what was in use comes back by itself.
const IDLE: Duration = Duration::from_secs(15 * 60);
/// A song needs a moment before its level says something.
const HEARD: (Duration, Duration) = (Duration::from_secs(4), Duration::from_secs(10));

#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct Trial { pub token: String, pub sound: u8, pub blind: bool }

pub(crate) enum Action {
    /// How much the filters playing now changed the power of the song.
    Listen,
    Play { token: Option<String>, preset: EqPreset, sound: u8, blind: bool },
    Finish { token: String },
}
#[derive(Clone, Debug, Default)]
pub(crate) struct Reply { pub token: Option<String>, pub heard: Option<(EqPreset, f64)> }

/// Written when the engine itself drops a test.
pub(super) fn dropped(session: Option<&Session>, why: &str) {
    if session.is_some_and(|s| s.trial.is_some()) { eprintln!("Sonante headphones: test ended: {why}"); }
}

pub(super) struct Active { view: Trial, preset: EqPreset, rest: f64, used: Instant }

impl Active {
    pub(super) fn abandoned(&self, now: Instant) -> bool { now.saturating_duration_since(self.used) > IDLE }
    pub(super) fn finish(&self) -> Action { Action::Finish { token: self.view.token.clone() } }
}

impl Session {
    /// The filters the engine must have now.
    pub(super) fn sounding(&self) -> &EqPreset { self.trial.as_ref().map_or(&self.preset, |t| &t.preset) }
    pub(super) fn trial_view(&self) -> Option<Trial> { self.trial.as_ref().map(|t| t.view.clone()) }

    pub(super) fn trial(&mut self, old: &Snapshot, action: Action, playing: bool) -> Result<(Snapshot, Reply), Error> {
        if !old.verified || old.error.is_some() || self.current.load(Ordering::Acquire) != self.id { return Err(Error::TrialEnded); }
        let own = |token: &str| self.trial.as_ref().is_some_and(|t| t.view.token == token);
        let now = Instant::now();
        let mut reply = Reply::default();
        match action {
            Action::Listen => {
                let heard = now.saturating_duration_since(self.sounding_since);
                if playing && !self.reference && heard >= HEARD.0 {
                    let level = safety::assess(self.sounding(), 48_000).map_err(|_| Error::ApplyFailed)?.effective_preamp_db + self.controller.rest();
                    reply.heard = self.controller.power_change(heard.min(HEARD.1).as_secs_f64()).ok().flatten().map(|db| (self.sounding().clone(), db - level));
                }
                return Ok((old.clone(), reply));
            }
            Action::Play { token, preset, sound, blind } => {
                if token.as_deref().is_some_and(|t| !own(t)) { return Err(Error::TrialEnded); }
                if !playing { return Err(Error::TrialNotPlaying); }
                self.health()?;
                let rest = self.trial.as_ref().map_or_else(|| self.controller.rest(), |t| t.rest);
                self.controller.apply_trial(self.id, &preset, pcm(), 0.).map_err(trial_error)?;
                static NEXT_TRIAL: AtomicU64 = AtomicU64::new(1);
                let token = token.unwrap_or_else(|| format!("trial_{}_{}", self.id, NEXT_TRIAL.fetch_add(1, Ordering::Relaxed)));
                reply.token = Some(token.clone());
                self.trial = Some(Active { view: Trial { token, sound, blind }, preset, rest, used: now });
            }
            Action::Finish { token } => {
                if !own(&token) { return Err(Error::TrialEnded); }
                self.health()?;
                let rest = self.trial.as_ref().map_or(0., |t| t.rest);
                self.controller.apply_trial(self.id, &self.preset, pcm(), rest).map_err(trial_error)?;
                self.trial = None;
            }
        }
        self.reference = false;
        self.comparison = None;
        self.level = level::Watch::new(Instant::now());
        self.sounding_since = Instant::now();
        self.health()?;
        Ok((Snapshot { applied: Some(self.preset.clone()), comparison: None, trial: self.trial_view(), transition: None, error: None, verified: true, ..old.clone() }, reply))
    }
}

fn trial_error(error: runtime::RuntimeError) -> Error {
    match error {
        runtime::RuntimeError::SessionStale => Error::Cancelled,
        runtime::RuntimeError::RollbackFailed | runtime::RuntimeError::RuntimePoisoned => Error::RollbackFailed,
        _ => Error::ApplyFailed,
    }
}

/// The session survives these; anything else means the route is not what it should be.
pub(super) fn harmless(error: Error) -> bool { matches!(error, Error::TrialEnded | Error::TrialNotPlaying | Error::ApplyFailed | Error::Cancelled | Error::Busy) }

#[cfg(test)]
mod tests {
    use super::*;

    fn running() -> (tempfile::TempDir, Session, Snapshot) {
        let (root, mut session) = resource_tests::session_fixture();
        let preset = crate::equalizer::flat_preset();
        session.trial = Some(Active { view: Trial { token: "mine".into(), sound: 2, blind: true }, preset: EqPreset { id: "hp-test".into(), ..preset.clone() }, rest: -1., used: Instant::now() });
        let old = Snapshot { applied: Some(preset), trial: session.trial_view(), verified: true, ..Snapshot::default() };
        (root, session, old)
    }

    #[test]
    fn refusals_leave_the_test_and_the_adjustment_in_use_alone() {
        let (_root, mut session, old) = running();
        let play = |token: &str| Action::Play { token: Some(token.into()), preset: crate::equalizer::flat_preset(), sound: 1, blind: true };
        assert_eq!(session.trial(&old, play("mine"), false).unwrap_err(), Error::TrialNotPlaying);
        assert_eq!(session.trial(&old, play("other"), true).unwrap_err(), Error::TrialEnded);
        assert_eq!(session.trial(&old, Action::Finish { token: "other".into() }, true).unwrap_err(), Error::TrialEnded);
        assert_eq!((session.trial_view(), session.sounding().id.as_str()), (old.trial.clone(), "hp-test"));
        let lost = Snapshot { verified: false, ..old };
        assert_eq!(session.trial(&lost, play("mine"), true).unwrap_err(), Error::TrialEnded);
        // The manual A/B never runs on top of a test.
        assert!(matches!(session.compare(&lost, comparison::Action::Reference, None, None, None), Err(Error::ComparisonUnavailable)));
    }

    #[test]
    fn a_forgotten_test_ends_by_itself() {
        let (_root, session, _) = running();
        let trial = session.trial.as_ref().unwrap();
        assert!(!trial.abandoned(trial.used + IDLE));
        assert!(trial.abandoned(trial.used + IDLE + Duration::from_secs(1)));
        assert!(matches!(trial.finish(), Action::Finish { token } if token == "mine"));
    }

    #[test]
    fn listening_needs_a_song_that_has_played_for_a_while() {
        let (_root, mut session, old) = running();
        for playing in [false, true] { assert!(session.trial(&old, Action::Listen, playing).unwrap().1.heard.is_none()); }
    }
}
