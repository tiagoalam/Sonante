//! "Meus fones": saved headphones, each with named adjustments. The sound only
//! changes through the manual equalizer's own path in `equalizer_commands`.
pub(crate) mod calc;
pub(crate) mod data;
pub(crate) mod matching;
pub(crate) mod store;
pub(crate) mod trial;

use crate::equalizer::EqPreset;
use crate::shared_dsp::safety::Protection;
use data::Library;
use serde::{Deserialize, Serialize};
use store::{Document, Edit, Settings, Store, Tune};
use tauri::{AppHandle, Emitter};

/// One change at a time: save and, when needed, apply.
static CHANGES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
const POINTS_STEP: f64 = 1.04;
const MAX_COMPARED: usize = 16;

fn store() -> Store { Store::new(crate::persistence::sonante_config_dir()) }

/// Filters of the adjustment in use. A file that cannot be read never blocks the sound.
pub(crate) fn preset_in_use() -> Option<EqPreset> {
    match store().load() {
        Ok(document) => document.preset_in_use(),
        Err(code) => {
            crate::shared_dsp::diagnostics::event("headphones.load", "error", None, serde_json::json!({"code": code}));
            None
        }
    }
}

/// The manual equalizer took over: no headphone is in use any more.
pub(crate) fn manual_preset_applied(preset: &EqPreset) {
    if preset.id.starts_with(store::PRESET_PREFIX) { return; }
    let store = store();
    let Ok(mut document) = store.load() else { return };
    if document.in_use.take().is_some() {
        if let Err(code) = store.save(&document) {
            crate::shared_dsp::diagnostics::event("headphones.release", "error", None, serde_json::json!({"code": code}));
        }
    }
}

#[derive(Serialize)]
struct MeasurementView { id: &'static str, source: &'static str, rig: Option<&'static str>, sample: Option<&'static str>, targets: Vec<&'static str>, saved: bool }
#[derive(Serialize)]
struct HeadphoneView { id: String, name: String, form: Option<&'static str>, measurements: Vec<MeasurementView>, tunes: Vec<Tune> }
#[derive(Serialize)]
pub(crate) struct Listing { revision: String, downloads_allowed: bool, in_use: Option<store::InUse>, headphones: Vec<HeadphoneView> }

fn listing(document: Document, library: &Library) -> Listing {
    Listing {
        revision: document.revision(), downloads_allowed: document.downloads_allowed, in_use: document.in_use,
        headphones: document.headphones.into_iter().map(|h| {
            let found = h.key.as_deref().map(data::measurements).unwrap_or_default();
            HeadphoneView {
                form: found.first().map(|m| m.form),
                measurements: found.into_iter().map(|m| MeasurementView {
                    id: &m.id, source: m.source, rig: m.rig, sample: m.sample.as_deref(), targets: m.targets.clone(), saved: library.has(&m.id),
                }).collect(),
                id: h.id, name: h.name, tunes: h.tunes,
            }
        }).collect(),
    }
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|_| "HEADPHONES_FAILED")?
}

#[tauri::command]
pub(crate) async fn get_headphones() -> Result<Listing, String> {
    blocking(|| Ok(listing(store().load()?, &Library::new()?))).await
}

#[tauri::command]
pub(crate) async fn search_headphones(query: String) -> Result<Vec<data::Model>, String> {
    blocking(move || Ok(data::search(&query))).await
}

/// Saves the change and, when the adjustment in use changed, applies it once.
#[tauri::command]
pub(crate) async fn edit_headphones(expected_revision: String, edit: Edit, app: AppHandle) -> Result<Listing, String> {
    let _changes = CHANGES.lock().await;
    // A change is heard or not by its own rules, never on top of a test.
    trial::stop(&app, "the headphones were changed").await;
    let before = blocking(|| store().load()).await?;
    if before.revision() != expected_revision { return Err("HEADPHONES_CHANGED".into()); }
    let library = Library::new()?;
    if let Some(id) = before.needs(&edit).filter(|id| !library.has(id)) {
        if !before.downloads_allowed { return Err("HEADPHONES_DOWNLOAD_NOT_ALLOWED".into()); }
        library.fetch(&id).await?;
    }
    let mut after = before.clone();
    let after = blocking(move || {
        let calculates = matches!(edit, Edit::AddModel { .. } | Edit::ChangeTune { .. } | Edit::AddTune { .. });
        let started = std::time::Instant::now();
        after.apply(edit, &library)?;
        if calculates { eprintln!("Sonante headphones: filters calculated in {} ms", started.elapsed().as_millis()); }
        store().save(&after)?;
        Ok(after)
    }).await?;
    if sound(&before) != sound(&after) {
        if let Err(error) = crate::equalizer_commands::apply_desired_if_active(app).await {
            // The sound did not change, so neither does the saved choice.
            blocking(move || store().save(&before)).await?;
            return Err(error);
        }
    }
    blocking(move || Ok(listing(after, &Library::new()?))).await
}

/// What reaches the engine: which preset and its filters, not its name.
fn sound(document: &Document) -> Option<(String, f64, Vec<crate::equalizer::EqBand>)> {
    document.preset_in_use().map(|p| (p.id, p.preamp_db, p.bands))
}

/// Keeps a level that the engine had to lower and tells the screens.
pub(crate) fn remember_level(app: AppHandle, sounding: EqPreset, level: f64) {
    tauri::async_runtime::spawn(async move {
        let _changes = CHANGES.lock().await;
        let saved = blocking(move || {
            let mut document = store().load()?;
            if document.lowered(&sounding, level) { store().save(&document)?; }
            Ok(())
        }).await;
        if let Err(code) = saved {
            crate::shared_dsp::diagnostics::event("headphones.level", "error", None, serde_json::json!({"code": code}));
        }
        let _ = app.emit("headphones-level-changed", ());
    });
}

/// Curves of the other measurements, for the disagreement band. Failures leave them out.
#[tauri::command]
pub(crate) async fn fetch_headphone_measurements(headphone: String) -> Result<usize, String> {
    let document = blocking(|| store().load()).await?;
    if !document.downloads_allowed { return Err("HEADPHONES_DOWNLOAD_NOT_ALLOWED".into()); }
    let library = Library::new()?;
    let key = document.headphone(&headphone)?.key.clone();
    let mut failure = None;
    let mut saved = 0;
    for m in key.as_deref().map(data::measurements).unwrap_or_default().into_iter().take(MAX_COMPARED) {
        match library.fetch(&m.id).await {
            Ok(()) => saved += 1,
            Err(code) if ["HEADPHONES_OFFLINE", "HEADPHONES_TIMEOUT"].contains(&code.as_str()) => { failure = Some(code); break; }
            Err(code) => failure = Some(code),
        }
    }
    failure.filter(|_| saved == 0).map_or(Ok(saved), Err)
}

#[derive(Serialize)]
pub(crate) struct Graph {
    hz: Vec<f64>,
    without: Option<Vec<f64>>,
    with: Vec<f64>,
    low: Option<Vec<f64>>,
    high: Option<Vec<f64>>,
    compared: usize,
    protection: Option<Protection>,
    treble_from_hz: f64,
}

fn graph(document: &Document, library: &Library, headphone: &str, tune: &str, draft: Option<Settings>) -> Result<Graph, String> {
    let h = document.headphone(headphone)?;
    let tune = h.tune(tune)?;
    let settings = draft.or_else(|| tune.settings.clone());
    let preset = match &settings {
        Some(s) if tune.settings.as_ref() != Some(s) => store::preset_for(s, library, &tune.preset.id, &tune.preset.name)?,
        _ => tune.sounding(),
    };
    let hz = calc::grid(POINTS_STEP);
    let drawn = |curve: &calc::Curve| calc::interpolate(&calc::Curve { hz: curve.hz.clone(), db: calc::display(curve) }, &hz);
    let chosen = settings.as_ref().and_then(|s| Some((s.measurement.as_deref()?, s.target.as_deref()?)));
    let without = chosen.and_then(|(m, t)| store::error(library, m, t).ok()).map(|c| drawn(&c));
    let response = calc::response(&preset.bands, &hz);
    let with = match &without { Some(w) => w.iter().zip(&response).map(|(a, b)| a + b).collect(), None => response };
    let mut others: Vec<Vec<f64>> = Vec::new();
    if let Some((_, target)) = chosen {
        for m in h.key.as_deref().map(data::measurements).unwrap_or_default().into_iter().take(MAX_COMPARED) {
            // The chosen target when it suits this rig; otherwise the one recommended for it.
            let own = m.targets.iter().find(|t| **t == target).or(m.targets.first());
            if let Some(curve) = own.and_then(|t| store::error(library, &m.id, t).ok()) { others.push(drawn(&curve)); }
        }
    }
    let edge = |pick: fn(f64, f64) -> f64, start: f64| (others.len() > 1).then(|| (0..hz.len())
        .map(|i| others.iter().fold(start, |v, c| pick(v, c[i]))).collect());
    Ok(Graph {
        without, with, low: edge(f64::min, f64::INFINITY), high: edge(f64::max, f64::NEG_INFINITY), compared: others.len(),
        protection: crate::shared_dsp::safety::assess(&preset, calc::RATE).ok(), treble_from_hz: calc::TREBLE_FROM_HZ, hz,
    })
}

/// Only draws; neither saves nor touches the sound.
#[tauri::command]
pub(crate) async fn headphone_graph(headphone: String, tune: String, draft: Option<Settings>) -> Result<Graph, String> {
    blocking(move || graph(&store().load()?, &Library::new()?, &headphone, &tune, draft)).await
}

#[derive(Serialize, Deserialize)]
pub(crate) struct PickedFile { document: String, name: String }

#[tauri::command]
pub(crate) async fn pick_headphone_file() -> Result<Option<PickedFile>, String> {
    blocking(|| {
        let Some(path) = rfd::FileDialog::new().add_filter("ParametricEQ.txt, Sonante EQ JSON", &["txt", "json"]).pick_file() else { return Ok(None) };
        let document = crate::equalizer_portable::read_document(&path).map_err(|_| "HEADPHONES_IMPORT_INVALID")?;
        store::read_file(&document).map_err(|_| "HEADPHONES_IMPORT_INVALID")?;
        let name = path.file_stem().and_then(|v| v.to_str()).unwrap_or_default().chars().filter(|c| !c.is_control()).take(60).collect();
        Ok(Some(PickedFile { document, name }))
    }).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use store::TasteSetting;

    const KEY: &str = "over-ear/sennheiser hd 650";
    fn setup(curves: usize) -> (tempfile::TempDir, Document, Library) {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::fixture(dir.path().join("cache"), String::new(), &data::tests::synthetic_targets());
        let ids: Vec<&str> = data::measurements(KEY).iter().take(curves).map(|m| m.id.as_str()).collect();
        data::tests::fill(&library, &ids);
        let mut document = Document::default();
        document.apply(Edit::AddModel { key: KEY.into(), tune_name: "Referência".into() }, &library).unwrap();
        (dir, document, library)
    }

    #[test]
    fn the_graph_shows_the_difference_to_the_target_and_where_measurements_disagree() {
        let (_dir, d, library) = setup(3);
        let (h, t) = (d.headphones[0].id.clone(), d.headphones[0].tunes[0].id.clone());
        let g = graph(&d, &library, &h, &t, None).unwrap();
        assert_eq!((g.compared, g.hz.len()), (3, g.with.len()));
        let peak = |v: &[f64]| v.iter().fold(0f64, |m, v| m.max(v.abs()));
        assert!(peak(&g.with) < peak(g.without.as_ref().unwrap()) / 2.);
        let (low, high, without) = (g.low.unwrap(), g.high.unwrap(), g.without.unwrap());
        assert!((0..low.len()).all(|i| low[i] <= without[i] + 1e-9 && without[i] <= high[i] + 1e-9));
        assert!((0..low.len()).any(|i| high[i] - low[i] > 0.5));
        // The level shown follows the peak of these filters: 3 dB above it, never above 0 dB.
        let level = g.protection.unwrap();
        assert!(level.filter_bound_db > 0. && (level.effective_preamp_db - (3. - level.filter_bound_db).min(0.)).abs() < 1e-9);
    }

    #[test]
    fn one_measurement_has_no_band_and_taste_alone_has_no_measured_line() {
        let (_dir, mut d, library) = setup(1);
        let (h, t) = (d.headphones[0].id.clone(), d.headphones[0].tunes[0].id.clone());
        let g = graph(&d, &library, &h, &t, None).unwrap();
        assert!(g.compared == 1 && g.low.is_none() && g.high.is_none());
        d.apply(Edit::AddNamed { name: "Raro".into(), tune_name: "Gosto".into(), document: None }, &library).unwrap();
        let (h, t) = (d.headphones[1].id.clone(), d.headphones[1].tunes[0].id.clone());
        let g = graph(&d, &library, &h, &t, None).unwrap();
        assert!(g.without.is_none() && g.with.iter().all(|v| *v == 0.));
    }

    #[test]
    fn moving_a_control_only_draws() {
        let (_dir, d, library) = setup(1);
        let (h, t) = (d.headphones[0].id.clone(), d.headphones[0].tunes[0].clone());
        let before = d.clone();
        let draft = Settings { taste: TasteSetting { bass_db: 5., ..Default::default() }, ..t.settings.unwrap() };
        let saved = graph(&d, &library, &h, &t.id, None).unwrap();
        let moved = graph(&d, &library, &h, &t.id, Some(draft)).unwrap();
        assert!(moved.with[0] > saved.with[0] + 3.);
        assert_eq!(d, before);
    }

    #[test]
    fn renaming_is_not_a_change_in_sound() {
        let (_dir, mut d, library) = setup(1);
        let (headphone, tune) = (d.headphones[0].id.clone(), d.headphones[0].tunes[0].id.clone());
        assert!(sound(&d).is_none());
        d.apply(Edit::Use { headphone: headphone.clone(), tune: tune.clone() }, &library).unwrap();
        let used = d.clone();
        d.apply(Edit::RenameHeadphone { headphone: headphone.clone(), name: "Outro".into() }, &library).unwrap();
        assert_eq!(sound(&used), sound(&d));
        d.apply(Edit::CopyTune { headphone, tune, name: "B".into() }, &library).unwrap();
        assert_eq!(sound(&used), sound(&d));
    }
}
