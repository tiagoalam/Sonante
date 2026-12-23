//! Comparing two adjustments, the blind test and "Descobrir meu gosto". The screen only knows
//! "sound 1" and "sound 2": which is which is drawn and kept here until the test ends.
use super::{blocking, calc, data::Library, matching, store::{self, Document, Settings, TasteSetting}, CHANGES};
use crate::equalizer::EqPreset;
use crate::shared_dsp::trial::{Action, Reply};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use tauri::AppHandle;

const ROUNDS: usize = 6;
const MAX_HEARD: usize = 4;
/// Bass and treble in turns, in ever smaller steps.
const TASTE: [(bool, f64); ROUNDS] = [(true, 3.), (false, 3.), (true, 2.), (false, 2.), (true, 1.), (false, 1.)];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Kind { Compare, Blind, Taste }

/// Votes for the open adjustment, for the other one, and "no difference".
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct Outcome { first: usize, second: usize, none: usize, taste: Option<Settings> }

#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct View { token: String, kind: Kind, round: usize, rounds: usize, sound: u8, heard: [bool; 2], outcome: Option<Outcome> }

/// The course of a test, without sound.
#[derive(Clone, Debug)]
struct Course { kind: Kind, round: usize, swapped: bool, heard: [bool; 2], votes: [usize; 3], taste: Option<Settings> }

impl Course {
    fn new(kind: Kind, taste: Option<Settings>, swapped: bool) -> Self {
        Self { kind, round: 0, swapped: swapped && kind != Kind::Compare, heard: [false; 2], votes: [0; 3], taste }
    }
    /// The settings of both sides of a taste round, before the order is drawn.
    fn options(&self) -> Option<[Settings; 2]> {
        let base = self.taste.as_ref()?;
        let (bass, step) = *TASTE.get(self.round)?;
        Some([step, -step].map(|by| {
            let mut s = base.clone();
            if bass { s.taste.bass_db += by } else { s.taste.treble_db += by }
            s
        }))
    }
    /// 0 or 1: the side behind sound 1 or 2.
    fn side(&self, sound: u8) -> usize { usize::from((sound == 2) != self.swapped) }
    /// `choice` is the preferred sound, or 0 for "no difference". True when the test ended.
    fn answer(&mut self, choice: u8, swapped: bool) -> Result<bool, String> {
        if self.kind == Kind::Compare || choice > 2 { return Err("HEADPHONES_TRIAL_INVALID".into()); }
        if self.heard != [true; 2] { return Err("HEADPHONES_TRIAL_INVALID".into()); }
        if choice == 0 { self.votes[2] += 1 } else {
            let side = self.side(choice);
            self.votes[side] += 1;
            if let Some(options) = self.options() { let [a, b] = options; self.taste = Some(if side == 0 { a } else { b }); }
        }
        self.round += 1;
        self.swapped = swapped;
        self.heard = [false; 2];
        Ok(self.round == ROUNDS)
    }
    fn outcome(&self) -> Outcome { Outcome { first: self.votes[0], second: self.votes[1], none: self.votes[2], taste: self.taste.clone() } }
}

struct Running {
    token: String,
    course: Course,
    /// Filters of both sides, in the fixed order, without a common level (`raw`) and with it.
    raw: [EqPreset; 2],
    sides: [EqPreset; 2],
    ear: Option<calc::Curve>,
    heard: Vec<(EqPreset, f64)>,
    sound: u8,
}
static CURRENT: Mutex<Option<Running>> = Mutex::new(None);

impl Running {
    fn view(&self, outcome: Option<Outcome>) -> View {
        let c = &self.course;
        View { token: self.token.clone(), kind: c.kind, round: c.round.min(ROUNDS - 1) + 1, rounds: ROUNDS, sound: self.sound, heard: c.heard, outcome }
    }
}

fn coin() -> Result<bool, String> { getrandom::u32().map(|v| v & 1 == 1).map_err(|_| "HEADPHONES_FAILED".into()) }

fn without_eq(like: &EqPreset) -> EqPreset {
    let mut p = like.clone();
    p.id = format!("{}none", store::PRESET_PREFIX);
    p.preamp_db = 0.;
    for b in &mut p.bands { b.enabled = false; }
    p
}

fn taste_sides(options: &[Settings; 2], library: &Library) -> Result<[EqPreset; 2], String> {
    let make = |s: &Settings| store::preset_for(s, library, &format!("{}trial", store::PRESET_PREFIX), "Trial");
    Ok([make(&options[0])?, make(&options[1])?])
}

/// What will be heard, from saved data only.
fn prepare(document: &Document, library: &Library, headphone: &str, tune: &str, other: Option<&str>, kind: Kind, heard: Vec<(EqPreset, f64)>, swapped: bool) -> Result<Running, String> {
    let h = document.headphone(headphone)?;
    let open = h.tune(tune)?;
    let ear = open.settings.as_ref().and_then(|s| Some((s.measurement.as_deref()?, s.target.as_deref()?))).and_then(|(m, t)| store::error(library, m, t).ok());
    let course = match kind {
        Kind::Taste => {
            let mut start = open.settings.clone().ok_or("HEADPHONES_IMPORTED_FIXED")?;
            start.taste = TasteSetting::default();
            Course::new(kind, Some(start), swapped)
        }
        _ => Course::new(kind, None, swapped),
    };
    let raw = match course.options() {
        Some(options) => taste_sides(&options, library)?,
        None if other == Some(tune) => return Err("HEADPHONES_TRIAL_INVALID".into()),
        None => [open.sounding(), match other { Some(id) => h.tune(id)?.sounding(), None => without_eq(&open.preset) }],
    };
    let sides = matching::matched([&raw[0], &raw[1]], ear.as_ref(), &heard)?;
    Ok(Running { token: String::new(), course, raw, sides, ear, heard, sound: 1 })
}

fn engine(app: &AppHandle, action: Action) -> Result<Reply, String> { crate::equalizer_commands::headphone_trial(app, action) }

fn play(app: &AppHandle, running: &mut Running, sound: u8) -> Result<(), String> {
    let preset = running.sides[running.course.side(sound)].clone();
    let token = (!running.token.is_empty()).then(|| running.token.clone());
    running.token = engine(app, Action::Play { token, preset, sound, blind: running.course.kind != Kind::Compare })?.token.ok_or("HEADPHONES_TRIAL_ENDED")?;
    running.sound = sound;
    running.course.heard[usize::from(sound - 1)] = true;
    Ok(())
}

/// Ends a running test, if any, and what was in use sounds again.
pub(super) async fn stop(app: &AppHandle, why: &str) {
    let Some(running) = CURRENT.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take() else { return };
    ended(why);
    let app = app.clone();
    let _ = blocking(move || engine(&app, Action::Finish { token: running.token }).map(|_| ())).await;
}

#[tauri::command]
pub(crate) async fn start_headphone_trial(headphone: String, tune: String, other: Option<String>, kind: Kind, sound: u8, app: AppHandle) -> Result<View, String> {
    if !(1..=2).contains(&sound) || sound == 2 && kind != Kind::Compare { return Err("HEADPHONES_TRIAL_INVALID".into()); }
    let _changes = CHANGES.lock().await;
    let heard = { let app = app.clone(); blocking(move || engine(&app, Action::Listen)).await?.heard };
    stop(&app, "another test or comparison was started").await;
    blocking(move || {
        let document = super::store().load()?;
        let mut running = prepare(&document, &Library::new()?, &headphone, &tune, other.as_deref(), kind, heard.into_iter().collect(), coin()?)?;
        play(&app, &mut running, sound).inspect_err(|code| eprintln!("Sonante headphones: test not started: {code}"))?;
        let view = running.view(None);
        *CURRENT.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(running);
        Ok(view)
    }).await
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case", tag = "action", deny_unknown_fields)]
pub(crate) enum Step { Hear { sound: u8 }, Answer { choice: u8 }, Finish { why: Why } }

/// Why the screen let a test go.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Why { Button, Closed, EngineStopped, EngineDropped }

/// The only trace of a test: what ended it, never which headphone or song.
fn ended(why: &str) { eprintln!("Sonante headphones: test ended: {why}"); }

#[tauri::command]
pub(crate) async fn headphone_trial(token: String, step: Step, app: AppHandle) -> Result<Option<View>, String> {
    let _changes = CHANGES.lock().await;
    if let Step::Finish { why } = step { ended(&format!("screen, {why:?}")); }
    let mut current = CURRENT.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take().ok_or("HEADPHONES_TRIAL_ENDED")?;
    if current.token != token {
        *CURRENT.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(current);
        return Err("HEADPHONES_TRIAL_ENDED".into());
    }
    blocking(move || {
        let result = advance(&app, &mut current, step);
        // It goes on after a refusal that changed nothing; it is over when the engine says so.
        if !matches!(&result, Ok((_, true))) && !matches!(&result, Err(code) if ["HEADPHONES_TRIAL_ENDED", "HEADPHONES_TRIAL_NOT_SHARED"].contains(&code.as_str())) {
            *CURRENT.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(current);
        }
        match &result {
            Err(code) => eprintln!("Sonante headphones: test step refused: {code}"),
            Ok((Some(view), true)) if view.outcome.is_some() => ended("all rounds answered"),
            Ok(_) => {}
        }
        result.map(|(view, _)| view)
    }).await
}

/// The new state of the screen and whether the test is over.
fn advance(app: &AppHandle, running: &mut Running, step: Step) -> Result<(Option<View>, bool), String> {
    match step {
        Step::Finish { .. } => { engine(app, Action::Finish { token: running.token.clone() })?; Ok((None, true)) }
        Step::Hear { sound } => {
            if !(1..=2).contains(&sound) { return Err("HEADPHONES_TRIAL_INVALID".into()); }
            play(app, running, sound)?;
            Ok((Some(running.view(None)), false))
        }
        Step::Answer { choice } => {
            let mut next = running.course.clone();
            if next.answer(choice, coin()?)? {
                engine(app, Action::Finish { token: running.token.clone() })?;
                let outcome = next.outcome();
                running.course = next;
                return Ok((Some(running.view(Some(outcome))), true));
            }
            // The song is known better with each round; the level only changes between rounds.
            let mut heard = running.heard.clone();
            if let Some(seen) = engine(app, Action::Listen)?.heard { heard.push(seen); }
            if heard.len() > MAX_HEARD { heard.remove(0); }
            let raw = match next.options() { Some(options) => taste_sides(&options, &Library::new()?)?, None => running.raw.clone() };
            let sides = matching::matched([&raw[0], &raw[1]], running.ear.as_ref(), &heard)?;
            let mut new = Running { token: running.token.clone(), course: next, raw, sides, ear: running.ear.clone(), heard, sound: 1 };
            play(app, &mut new, 1)?;
            *running = new;
            Ok((Some(running.view(None)), false))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(kind: Kind, swaps: [bool; ROUNDS], choose: impl Fn(&Course) -> u8) -> Outcome {
        let mut c = Course::new(kind, (kind == Kind::Taste).then(|| Settings { measurement: None, target: None, taste: TasteSetting::default(), strength: 80. }), swaps[0]);
        for i in 0..ROUNDS {
            assert_eq!(c.answer(1, false), Err("HEADPHONES_TRIAL_INVALID".into()));
            c.heard = [true; 2];
            let choice = choose(&c);
            assert_eq!(c.answer(choice, swaps.get(i + 1).copied().unwrap_or_default()), Ok(i + 1 == ROUNDS));
        }
        c.outcome()
    }
    const SWAPS: [[bool; ROUNDS]; 3] = [[false; ROUNDS], [true; ROUNDS], [true, false, false, true, false, true]];

    #[test]
    fn votes_go_to_the_adjustment_whatever_the_order_was() {
        for swaps in SWAPS {
            let second = run(Kind::Blind, swaps, |c| if c.side(1) == 1 { 1 } else { 2 });
            assert_eq!((second.first, second.second, second.none), (0, 6, 0));
            let none = run(Kind::Blind, swaps, |_| 0);
            assert_eq!((none.first, none.second, none.none), (0, 0, 6));
        }
        // Always choosing the same button says nothing about the adjustments.
        let button = run(Kind::Blind, SWAPS[2], |_| 1);
        assert_eq!((button.first, button.second), (3, 3));
    }

    #[test]
    fn taste_follows_the_answers_in_smaller_steps_inside_the_limits() {
        for swaps in SWAPS {
            let more = |c: &Course| if c.side(1) == 0 { 1u8 } else { 2 };
            let less = |c: &Course| if c.side(1) == 1 { 1u8 } else { 2 };
            for (choose, db) in [(&more as &dyn Fn(&Course) -> u8, 6.), (&less, -6.), (&|_: &Course| 0u8, 0.)] {
                let taste = run(Kind::Taste, swaps, choose).taste.unwrap();
                assert_eq!((taste.taste.bass_db, taste.taste.treble_db, taste.strength), (db, db, 80.));
            }
        }
    }

    #[test]
    fn a_comparison_never_swaps_and_a_blind_screen_gets_no_hint() {
        let c = Course::new(Kind::Compare, None, true);
        assert_eq!((c.side(1), c.side(2)), (0, 1));
        let p = crate::equalizer::flat_preset();
        let view = |swapped| {
            let course = Course::new(Kind::Blind, None, swapped);
            serde_json::to_string(&Running { token: "t".into(), course, raw: [p.clone(), p.clone()], sides: [p.clone(), p.clone()], ear: None, heard: vec![], sound: 1 }.view(None)).unwrap()
        };
        assert_eq!(view(false), view(true));
    }
}
