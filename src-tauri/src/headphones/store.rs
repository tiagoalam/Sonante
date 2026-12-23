//! `headphones-v1.json`: headphones, their adjustments and which one is in use.
//! Kept apart from the equalizer file, which older versions refuse when it changes.
use super::calc::{self, Curve, Taste};
use super::data::{self, Library};
use crate::equalizer::{EqPreset, EqualizerConfig, EqualizerStore, EquipmentCategory};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub(crate) const FILE_NAME: &str = "headphones-v1.json";
const BACKUP_NAME: &str = "equalizer-shared-v1.before-headphones.json";
const SCHEMA_VERSION: u32 = 1;
const MAX_HEADPHONES: usize = 64;
const MAX_TUNES: usize = 32;
const MAX_NAME: usize = 80;
const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;
pub(crate) const PRESET_PREFIX: &str = crate::shared_dsp::safety::HEADPHONE_PREFIX;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TasteSetting { pub(crate) bass_db: f64, pub(crate) treble_db: f64, pub(crate) tilt_db: f64 }

/// What the user chooses; the filters follow from it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Settings {
    pub(crate) measurement: Option<String>,
    pub(crate) target: Option<String>,
    pub(crate) taste: TasteSetting,
    /// 0 to 100.
    pub(crate) strength: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Tune {
    pub(crate) id: String,
    pub(crate) name: String,
    /// `None` when the filters came from a file.
    pub(crate) settings: Option<Settings>,
    pub(crate) preset: EqPreset,
    /// How much the level came down because the signal saturated; the same filters start there.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub(crate) cut_db: f64,
}

fn is_zero(value: &f64) -> bool { *value == 0. }

impl Tune {
    /// The filters with the level they should have now.
    pub(crate) fn sounding(&self) -> EqPreset {
        let mut preset = self.preset.clone();
        if self.cut_db > 0. {
            if let Ok(start) = crate::shared_dsp::safety::assess(&preset, calc::RATE) {
                preset.preamp_db = (start.effective_preamp_db - self.cut_db)
                    .max(crate::shared_dsp::safety::headphone_floor(&preset)).max(crate::equalizer::MIN_PREAMP_DB);
            }
        }
        preset
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Headphone {
    pub(crate) id: String,
    pub(crate) name: String,
    /// Model in the index; `None` when registered by name.
    pub(crate) key: Option<String>,
    pub(crate) tunes: Vec<Tune>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct InUse { pub(crate) headphone: String, pub(crate) tune: String }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Document {
    schema_version: u32,
    pub(crate) downloads_allowed: bool,
    pub(crate) in_use: Option<InUse>,
    pub(crate) headphones: Vec<Headphone>,
}

impl Default for Document {
    fn default() -> Self { Self { schema_version: SCHEMA_VERSION, downloads_allowed: false, in_use: None, headphones: Vec::new() } }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Edit {
    AllowDownloads,
    AddModel { key: String, tune_name: String },
    AddNamed { name: String, tune_name: String, document: Option<String> },
    RenameHeadphone { headphone: String, name: String },
    RemoveHeadphone { headphone: String },
    ImportTune { headphone: String, name: String, document: String },
    /// A new adjustment from settings of its own: what a test found.
    AddTune { headphone: String, name: String, settings: Settings },
    CopyTune { headphone: String, tune: String, name: String },
    RenameTune { headphone: String, tune: String, name: String },
    RemoveTune { headphone: String, tune: String },
    ChangeTune { headphone: String, tune: String, settings: Settings },
    RestoreLevel { headphone: String, tune: String },
    Use { headphone: String, tune: String },
    Release,
}

fn new_id() -> String {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let millis = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    format!("{millis:x}_{:x}_{:x}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
}

fn clean_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME || name.chars().any(char::is_control) { return Err("HEADPHONES_NAME_INVALID".into()); }
    Ok(name.to_owned())
}

/// "Referência", "Referência 2", "Referência 3"...
fn free_name(name: &str, taken: &[&str]) -> String {
    let used = |n: &str| taken.iter().any(|t| t.to_lowercase() == n.to_lowercase());
    if !used(name) { return name.to_owned(); }
    (2..).map(|i| {
        let suffix = format!(" {i}");
        name.chars().take(MAX_NAME - suffix.len()).collect::<String>() + &suffix
    }).find(|n| !used(n)).unwrap_or_default()
}

fn preset_name(headphone: &str, tune: &str) -> String {
    format!("{headphone} · {tune}").chars().take(MAX_NAME).collect::<String>().trim_end().to_owned()
}

fn valid_settings(s: &Settings, key: Option<&str>) -> Result<(), String> {
    let within = |v: f64, limit: f64| v.is_finite() && v.abs() <= limit;
    if !within(s.taste.bass_db, 8.) || !within(s.taste.treble_db, 6.) || !within(s.taste.tilt_db, 1.) || !(0. ..=100.).contains(&s.strength) {
        return Err("HEADPHONES_SETTINGS_INVALID".into());
    }
    match (&s.measurement, &s.target) {
        (None, None) => Ok(()),
        (Some(id), Some(target)) => {
            let m = data::measurement(id).ok_or("HEADPHONES_MEASUREMENT_UNKNOWN")?;
            if Some(m.key.as_str()) != key || !m.targets.contains(&target.as_str()) { return Err("HEADPHONES_TARGET_INCOMPATIBLE".into()); }
            Ok(())
        }
        _ => Err("HEADPHONES_SETTINGS_INVALID".into()),
    }
}

/// Difference between the measurement and the target it is compared with.
pub(crate) fn error(library: &Library, measurement: &str, target: &str) -> Result<Curve, String> {
    let target = library.target(target)?;
    Ok(calc::error_db(&library.curve(measurement)?, &target.curve, target.bass_db))
}

pub(crate) fn preset_for(settings: &Settings, library: &Library, id: &str, name: &str) -> Result<EqPreset, String> {
    let error = match (&settings.measurement, &settings.target) {
        (Some(m), Some(t)) => Some(error(library, m, t)?),
        _ => None,
    };
    let taste = Taste { bass_db: settings.taste.bass_db, treble_db: settings.taste.treble_db, tilt_db: settings.taste.tilt_db };
    let bands = calc::fit(&calc::wanted(error.as_ref(), settings.strength / 100., taste));
    checked(EqPreset { id: id.into(), name: name.into(), preamp_db: 0., bands })
}

fn checked(preset: EqPreset) -> Result<EqPreset, String> {
    crate::equalizer::validate_v1(&preset).map_err(|_| "HEADPHONES_FILTERS_INVALID")?;
    crate::shared_dsp::safety::assess(&preset, calc::RATE).map_err(|_| "EQ_UNSAFE_HEADROOM")?;
    Ok(preset)
}

pub(crate) fn read_file(document: &str) -> Result<EqPreset, String> {
    if document.trim_start().starts_with('{') { return crate::equalizer_portable::inspect(document); }
    crate::equalizer_autoeq::parse(document).map(|i| i.preset).map_err(Into::into)
}

fn new_tune(headphone: &str, name: &str, settings: Option<Settings>, mut make: impl FnMut(&str, &str) -> Result<EqPreset, String>) -> Result<Tune, String> {
    let id = new_id();
    let mut preset = make(&format!("{PRESET_PREFIX}{id}"), &preset_name(headphone, name))?;
    preset.id = format!("{PRESET_PREFIX}{id}");
    preset.name = preset_name(headphone, name);
    Ok(Tune { preset: checked(preset)?, id, name: name.to_owned(), settings, cut_db: 0. })
}

impl Document {
    pub(crate) fn headphone(&self, id: &str) -> Result<&Headphone, String> {
        self.headphones.iter().find(|h| h.id == id).ok_or_else(|| "HEADPHONES_NOT_FOUND".into())
    }
    fn headphone_mut(&mut self, id: &str) -> Result<&mut Headphone, String> {
        self.headphones.iter_mut().find(|h| h.id == id).ok_or_else(|| "HEADPHONES_NOT_FOUND".into())
    }
    pub(crate) fn preset_in_use(&self) -> Option<EqPreset> {
        let used = self.in_use.as_ref()?;
        self.headphone(&used.headphone).ok()?.tune(&used.tune).ok().map(Tune::sounding)
    }

    /// Measurement that must be in the cache before the edit can be made.
    pub(crate) fn needs(&self, edit: &Edit) -> Option<String> {
        match edit {
            Edit::AddModel { key, .. } => data::measurements(key).first().map(|m| m.id.clone()),
            Edit::ChangeTune { settings, .. } | Edit::AddTune { settings, .. } => settings.measurement.clone(),
            _ => None,
        }
    }

    pub(crate) fn apply(&mut self, edit: Edit, library: &Library) -> Result<(), String> {
        match edit {
            Edit::AllowDownloads => self.downloads_allowed = true,
            Edit::AddModel { key, tune_name } => {
                let first = *data::measurements(&key).first().ok_or("HEADPHONES_MEASUREMENT_UNKNOWN")?;
                if self.headphones.iter().any(|h| h.key.as_deref() == Some(&key)) { return Err("HEADPHONES_ALREADY_ADDED".into()); }
                let settings = Settings { measurement: Some(first.id.clone()), target: first.targets.first().map(|t| (*t).to_owned()), taste: TasteSetting::default(), strength: 100. };
                let tune = new_tune(&first.name, &clean_name(&tune_name)?, Some(settings.clone()), |id, name| preset_for(&settings, library, id, name))?;
                self.add(first.name.clone(), Some(key), tune)?;
            }
            Edit::AddNamed { name, tune_name, document } => {
                let (name, tune_name) = (clean_name(&name)?, clean_name(&tune_name)?);
                let settings = document.is_none().then(|| Settings { measurement: None, target: None, taste: TasteSetting::default(), strength: 100. });
                let tune = new_tune(&name, &tune_name, settings.clone(), |id, name| match (&document, &settings) {
                    (Some(document), _) => read_file(document),
                    (None, Some(settings)) => preset_for(settings, library, id, name),
                    _ => Err("HEADPHONES_SETTINGS_INVALID".into()),
                })?;
                self.add(name, None, tune)?;
            }
            Edit::RenameHeadphone { headphone, name } => {
                let name = clean_name(&name)?;
                let h = self.headphone_mut(&headphone)?;
                for t in &mut h.tunes { t.preset.name = preset_name(&name, &t.name); }
                h.name = name;
            }
            Edit::RemoveHeadphone { headphone } => {
                self.headphone(&headphone)?;
                self.headphones.retain(|h| h.id != headphone);
                if self.in_use.as_ref().is_some_and(|u| u.headphone == headphone) { self.in_use = None; }
            }
            Edit::ImportTune { headphone, name, document } => {
                let name = clean_name(&name)?;
                let h = self.headphone_mut(&headphone)?;
                h.push(&name, None, |_, _| read_file(&document))?;
            }
            Edit::AddTune { headphone, name, settings } => {
                let name = clean_name(&name)?;
                let h = self.headphone_mut(&headphone)?;
                valid_settings(&settings, h.key.as_deref())?;
                h.push(&name, Some(settings.clone()), |id, name| preset_for(&settings, library, id, name))?;
            }
            Edit::CopyTune { headphone, tune, name } => {
                let name = clean_name(&name)?;
                let h = self.headphone_mut(&headphone)?;
                let source = h.tune(&tune)?.clone();
                h.push(&name, source.settings, |_, _| Ok(source.preset.clone()))?;
                // The same filters saturate at the same level.
                if let Some(copy) = h.tunes.last_mut() { copy.cut_db = source.cut_db; }
            }
            Edit::RenameTune { headphone, tune, name } => {
                let name = clean_name(&name)?;
                let h = self.headphone_mut(&headphone)?;
                h.tune(&tune)?;
                if h.tunes.iter().any(|t| t.id != tune && t.name.to_lowercase() == name.to_lowercase()) { return Err("HEADPHONES_NAME_TAKEN".into()); }
                let full = preset_name(&h.name, &name);
                for t in h.tunes.iter_mut().filter(|t| t.id == tune) { t.name = name.clone(); t.preset.name = full.clone(); }
            }
            Edit::RemoveTune { headphone, tune } => {
                let h = self.headphone_mut(&headphone)?;
                h.tune(&tune)?;
                if h.tunes.len() == 1 { return Err("HEADPHONES_LAST_TUNE".into()); }
                h.tunes.retain(|t| t.id != tune);
                if self.in_use.as_ref().is_some_and(|u| u.tune == tune) { self.in_use = None; }
            }
            Edit::ChangeTune { headphone, tune, settings } => {
                let h = self.headphone_mut(&headphone)?;
                valid_settings(&settings, h.key.as_deref())?;
                let t = h.tunes.iter_mut().find(|t| t.id == tune).ok_or("HEADPHONES_NOT_FOUND")?;
                if t.settings.is_none() { return Err("HEADPHONES_IMPORTED_FIXED".into()); }
                t.preset = preset_for(&settings, library, &t.preset.id, &t.preset.name)?;
                t.settings = Some(settings);
                t.cut_db = 0.;
            }
            Edit::RestoreLevel { headphone, tune } => {
                self.headphone_mut(&headphone)?.tunes.iter_mut().find(|t| t.id == tune).ok_or("HEADPHONES_NOT_FOUND")?.cut_db = 0.;
            }
            Edit::Use { headphone, tune } => {
                self.headphone(&headphone)?.tune(&tune)?;
                self.in_use = Some(InUse { headphone, tune });
            }
            Edit::Release => self.in_use = None,
        }
        Ok(())
    }

    fn add(&mut self, name: String, key: Option<String>, tune: Tune) -> Result<(), String> {
        if self.headphones.len() >= MAX_HEADPHONES { return Err("HEADPHONES_TOO_MANY".into()); }
        self.headphones.push(Headphone { id: new_id(), name, key, tunes: vec![tune] });
        Ok(())
    }

    fn validate(&self) -> Result<(), String> {
        const BAD: &str = "HEADPHONES_FILE_INVALID";
        if self.schema_version != SCHEMA_VERSION { return Err("HEADPHONES_FILE_NEWER".into()); }
        let mut ids = std::collections::HashSet::new();
        let id_ok = |id: &str| !id.is_empty() && id.len() <= 80 && id.chars().all(|c| c.is_ascii_alphanumeric() || "_-".contains(c));
        if self.headphones.len() > MAX_HEADPHONES { return Err(BAD.into()); }
        for h in &self.headphones {
            if !id_ok(&h.id) || !ids.insert(&h.id) || h.tunes.is_empty() || h.tunes.len() > MAX_TUNES { return Err(BAD.into()); }
            clean_name(&h.name).map_err(|_| BAD)?;
            for t in &h.tunes {
                if !id_ok(&t.id) || !ids.insert(&t.id) || t.preset.id != format!("{PRESET_PREFIX}{}", t.id) { return Err(BAD.into()); }
                clean_name(&t.name).map_err(|_| BAD)?;
                checked(t.preset.clone()).map_err(|_| BAD)?;
                if !(0. ..=48.).contains(&t.cut_db) { return Err(BAD.into()); }
                if let Some(s) = &t.settings { valid_settings(s, h.key.as_deref()).map_err(|_| BAD)?; }
            }
        }
        if self.in_use.is_some() && self.preset_in_use().is_none() { return Err(BAD.into()); }
        Ok(())
    }

    /// Remembers a level that had to come down. False when the filters are no longer these.
    pub(crate) fn lowered(&mut self, sounding: &EqPreset, level: f64) -> bool {
        let Some(tune) = self.headphones.iter_mut().flat_map(|h| &mut h.tunes).find(|t| t.preset.id == sounding.id && t.preset.bands == sounding.bands) else { return false };
        let Ok(start) = crate::shared_dsp::safety::assess(&tune.preset, calc::RATE) else { return false };
        let cut = ((start.effective_preamp_db - level) * 100.).round() / 100.;
        if cut <= tune.cut_db { return false; }
        tune.cut_db = cut;
        true
    }

    /// A level that came down by itself is not a change made elsewhere.
    pub(crate) fn revision(&self) -> String {
        let mut chosen = self.clone();
        for tune in chosen.headphones.iter_mut().flat_map(|h| &mut h.tunes) { tune.cut_db = 0.; }
        format!("{:x}", Sha256::digest(serde_json::to_vec(&chosen).unwrap_or_default()))
    }
}

impl Headphone {
    pub(crate) fn tune(&self, id: &str) -> Result<&Tune, String> { self.tunes.iter().find(|t| t.id == id).ok_or_else(|| "HEADPHONES_NOT_FOUND".into()) }
    fn push(&mut self, name: &str, settings: Option<Settings>, make: impl FnMut(&str, &str) -> Result<EqPreset, String>) -> Result<(), String> {
        if self.tunes.len() >= MAX_TUNES { return Err("HEADPHONES_TOO_MANY_TUNES".into()); }
        let name = free_name(name, &self.tunes.iter().map(|t| t.name.as_str()).collect::<Vec<_>>());
        self.tunes.push(new_tune(&self.name, &name, settings, make)?);
        Ok(())
    }
}

/// Headphones registered in the equalizer file by earlier versions, with copies of their presets.
fn from_equalizer(config: &EqualizerConfig) -> Document {
    let mut document = Document::default();
    for profile in config.equipment_profiles.iter().filter(|p| p.category == EquipmentCategory::Headphones).take(MAX_HEADPHONES) {
        let Ok(name) = clean_name(&profile.name) else { continue };
        let mut tunes: Vec<Tune> = Vec::new();
        for (i, reference) in profile.presets.iter().take(MAX_TUNES).enumerate() {
            let Ok(mut preset) = config.preset(reference) else { continue };
            let taken: Vec<&str> = tunes.iter().map(|t| t.name.as_str()).collect();
            let Ok(tune) = clean_name(&preset.name).map(|n| free_name(&n, &taken)) else { continue };
            // The same identifiers on every read, until the first save.
            let id = format!("old_{}_{i}", profile.id);
            preset.id = format!("{PRESET_PREFIX}{id}");
            preset.name = preset_name(&name, &tune);
            if let Ok(preset) = checked(preset) { tunes.push(Tune { id, name: tune, settings: None, preset, cut_db: 0. }); }
        }
        if !tunes.is_empty() { document.headphones.push(Headphone { id: format!("old_{}", profile.id), name, key: None, tunes }); }
    }
    if document.validate().is_err() { return Document::default(); }
    document
}

pub(crate) struct Store { dir: PathBuf }

impl Store {
    pub(crate) fn new(dir: impl Into<PathBuf>) -> Self { Self { dir: dir.into() } }
    fn path(&self) -> PathBuf { self.dir.join(FILE_NAME) }
    fn exists(&self) -> bool { self.path().symlink_metadata().is_ok() }

    pub(crate) fn load(&self) -> Result<Document, String> {
        if !self.exists() {
            let equalizer = EqualizerStore::new(self.dir.join("equalizer-shared-v1.json"));
            return Ok(equalizer.load().map(|c| from_equalizer(&c)).unwrap_or_default());
        }
        crate::persistence::prepare_private_file_for_load(&self.path(), FILE_NAME).map_err(|_| "HEADPHONES_FILE_UNREADABLE")?;
        if self.path().metadata().map_or(true, |m| m.len() > MAX_FILE_BYTES) { return Err("HEADPHONES_FILE_INVALID".into()); }
        parse(&std::fs::read(self.path()).map_err(|_| "HEADPHONES_FILE_UNREADABLE")?)
    }

    pub(crate) fn save(&self, document: &Document) -> Result<(), String> {
        document.validate()?;
        // An unreadable file is kept as it is, never replaced.
        self.load()?;
        if !self.exists() { self.keep_equalizer_copy()?; }
        let bytes = serde_json::to_vec_pretty(document).map_err(|_| "HEADPHONES_SAVE_FAILED")?;
        if bytes.len() as u64 > MAX_FILE_BYTES { return Err("HEADPHONES_SAVE_FAILED".into()); }
        crate::persistence::prepare_private_file_for_load(&self.path(), FILE_NAME).map_err(|_| "HEADPHONES_SAVE_FAILED")?;
        crate::persistence::atomic_write_private(&self.path(), &bytes, FILE_NAME).map_err(|_| "HEADPHONES_SAVE_FAILED".into())
    }

    fn keep_equalizer_copy(&self) -> Result<(), String> {
        let (from, to) = (self.dir.join("equalizer-shared-v1.json"), self.dir.join(BACKUP_NAME));
        if to.symlink_metadata().is_ok() || !from.is_file() { return Ok(()); }
        let bytes = std::fs::read(from).map_err(|_| "HEADPHONES_SAVE_FAILED")?;
        crate::persistence::atomic_write_private(&to, &bytes, BACKUP_NAME).map_err(|_| "HEADPHONES_SAVE_FAILED".into())
    }
}

fn parse(bytes: &[u8]) -> Result<Document, String> {
    #[derive(Deserialize)]
    struct Version { schema_version: u32 }
    let version: Version = serde_json::from_slice(bytes).map_err(|_| "HEADPHONES_FILE_INVALID")?;
    if version.schema_version != SCHEMA_VERSION { return Err("HEADPHONES_FILE_NEWER".into()); }
    let document: Document = serde_json::from_slice(bytes).map_err(|_| "HEADPHONES_FILE_INVALID")?;
    document.validate()?;
    Ok(document)
}

/// Headphones for the portable backup; nothing when there is none. What is in use and the
/// download permission belong to this computer and are left out. Also says how many
/// headphones could not go in.
pub(crate) fn portable_snapshot(dir: &Path) -> Result<Option<(Vec<u8>, u64)>, String> {
    let store = Store::new(dir);
    if !store.exists() { return Ok(None); }
    let mut document = Document { headphones: store.load()?.headphones, ..Document::default() };
    if document.headphones.is_empty() { return Ok(None); }
    let before = document.headphones.len();
    document.headphones.retain(|headphone| !crate::portable_backup::is_sensitive(headphone));
    let omitted = (before - document.headphones.len()) as u64;
    serde_json::to_vec(&document).map(|bytes| Some((bytes, omitted))).map_err(|_| "BACKUP_HEADPHONES_INVALID".into())
}

pub(crate) fn validate_portable(bytes: &[u8]) -> Result<Document, String> {
    let document = parse(bytes)?;
    if document.in_use.is_some() || document.downloads_allowed { return Err("HEADPHONES_FILE_INVALID".into()); }
    Ok(document)
}

pub(crate) fn restore_portable(dir: &Path, bytes: &[u8]) -> Result<(), String> {
    let restored = validate_portable(bytes)?;
    let store = Store::new(dir);
    let mut document = store.load()?;
    document.headphones = restored.headphones;
    if document.preset_in_use().is_none() { document.in_use = None; }
    store.save(&document)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::equalizer::PresetRef;

    const KEY: &str = "over-ear/sennheiser hd 650";
    fn setup() -> (tempfile::TempDir, Store, Library) {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::fixture(dir.path().join("cache"), String::new(), &data::tests::synthetic_targets());
        let ids: Vec<&str> = data::measurements(KEY).iter().map(|m| m.id.as_str()).collect();
        data::tests::fill(&library, &ids);
        let store = Store::new(dir.path().join("config"));
        (dir, store, library)
    }
    fn added(library: &Library) -> Document {
        let mut d = Document::default();
        d.apply(Edit::AddModel { key: KEY.into(), tune_name: "Referência".into() }, library).unwrap();
        d
    }
    fn ids(d: &Document) -> (String, String) { (d.headphones[0].id.clone(), d.headphones[0].tunes[0].id.clone()) }

    #[test]
    fn a_new_headphone_starts_with_the_recommended_measurement_and_no_taste() {
        let (_dir, store, library) = setup();
        let d = added(&library);
        let t = &d.headphones[0].tunes[0];
        let s = t.settings.as_ref().unwrap();
        assert_eq!((t.name.as_str(), s.measurement.as_deref(), s.strength), ("Referência", Some("oratory1990/data/over-ear/Sennheiser HD 650.csv"), 100.));
        assert_eq!(t.preset.name, "Sennheiser HD 650 · Referência");
        assert!(t.preset.bands.iter().any(|b| b.enabled));
        store.save(&d).unwrap();
        assert_eq!(store.load().unwrap(), d);
        let mut again = d;
        assert_eq!(again.apply(Edit::AddModel { key: KEY.into(), tune_name: "X".into() }, &library).unwrap_err(), "HEADPHONES_ALREADY_ADDED");
    }

    /// Prints the level of real headphones under the manual rule and under this one.
    #[tokio::test]
    #[ignore = "uses the network"]
    async fn development_levels_before_and_after() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::in_dir(dir.path().join("cache")).unwrap();
        let tastes = [("neutral", 0., 0., 0.), ("warm", 2., -2., -0.3), ("body", 5., 0., 0.)];
        println!("headphone|taste|peak|before|after|floor|gain");
        for key in ["over-ear/sennheiser hd 650", "over-ear/sennheiser hd 800 s", "over-ear/hifiman edition xs", "over-ear/akg k371",
            "over-ear/beyerdynamic dt 990 pro 250 ohm", "over-ear/audio-technica ath-m50x", "over-ear/sony wh-1000xm4", "over-ear/focal clear", "in-ear/moondrop blessing 2", "in-ear/etymotic er4sr"] {
            let Some(m) = data::measurements(key).first().copied() else { println!("{key}|missing"); continue };
            library.fetch(&m.id).await.unwrap();
            for (name, bass_db, treble_db, tilt_db) in tastes {
                let settings = Settings { measurement: Some(m.id.clone()), target: Some(m.targets[0].into()), taste: TasteSetting { bass_db, treble_db, tilt_db }, strength: 100. };
                let after = preset_for(&settings, &library, "hp-x", "X").unwrap();
                let before = EqPreset { id: "user_x".into(), ..after.clone() };
                let level = |p: &EqPreset| crate::shared_dsp::safety::assess(p, calc::RATE).unwrap();
                let (b, a) = (level(&before), level(&after));
                println!("{}|{name}|{:.2}|{:.2}|{:.2}|{:.2}|{:.2}", m.name, a.filter_bound_db, b.effective_preamp_db, a.effective_preamp_db,
                    crate::shared_dsp::safety::headphone_floor(&after), a.effective_preamp_db - b.effective_preamp_db);
            }
        }
    }

    #[test]
    fn a_level_that_came_down_is_remembered_until_restored_or_recalculated() {
        let (_dir, store, library) = setup();
        let mut d = added(&library);
        let (headphone, tune) = ids(&d);
        d.apply(Edit::Use { headphone: headphone.clone(), tune: tune.clone() }, &library).unwrap();
        let (start, revision) = (d.preset_in_use().unwrap(), d.revision());
        let level = crate::shared_dsp::safety::assess(&start, calc::RATE).unwrap().effective_preamp_db;
        assert!(d.lowered(&start, level - 1.) && !d.lowered(&start, level - 1.));
        assert!(d.lowered(&start, level - 2.));
        assert_eq!(d.revision(), revision);
        store.save(&d).unwrap();
        let mut d = store.load().unwrap();
        assert!((d.preset_in_use().unwrap().preamp_db - (level - 2.)).abs() < 0.01);
        // The same filters, copied, keep it; restoring or changing the taste starts again.
        d.apply(Edit::CopyTune { headphone: headphone.clone(), tune: tune.clone(), name: "B".into() }, &library).unwrap();
        assert_eq!(d.headphones[0].tunes[1].cut_db, 2.);
        d.apply(Edit::RestoreLevel { headphone: headphone.clone(), tune: tune.clone() }, &library).unwrap();
        assert_eq!(d.preset_in_use().unwrap(), start);
        let copy = d.headphones[0].tunes[1].clone();
        let mut settings = copy.settings.unwrap();
        settings.taste.bass_db = 5.;
        d.apply(Edit::ChangeTune { headphone, tune: copy.id, settings }, &library).unwrap();
        assert_eq!(d.headphones[0].tunes[1].cut_db, 0.);
        let mut other = start.clone();
        other.bands[0].gain_db += 1.;
        assert!(!d.lowered(&other, level - 1.));
        assert!(!serde_json::to_string(&added(&library)).unwrap().contains("cut_db"));
    }

    #[test]
    fn adjustments_are_copied_renamed_changed_and_removed() {
        let (_dir, _store, library) = setup();
        let mut d = added(&library);
        let (headphone, tune) = ids(&d);
        d.apply(Edit::CopyTune { headphone: headphone.clone(), tune: tune.clone(), name: "Referência".into() }, &library).unwrap();
        let copy = d.headphones[0].tunes[1].clone();
        assert_eq!(copy.name, "Referência 2");
        assert_eq!(copy.preset.bands, d.headphones[0].tunes[0].preset.bands);
        let mut settings = copy.settings.clone().unwrap();
        settings.taste.bass_db = 5.;
        d.apply(Edit::ChangeTune { headphone: headphone.clone(), tune: copy.id.clone(), settings: settings.clone() }, &library).unwrap();
        assert_ne!(d.headphones[0].tunes[1].preset.bands, copy.preset.bands);
        assert_eq!(d.headphones[0].tunes[1].preset.id, copy.preset.id);
        assert_eq!(d.apply(Edit::RenameTune { headphone: headphone.clone(), tune: copy.id.clone(), name: "REFERÊNCIA".into() }, &library).unwrap_err(), "HEADPHONES_NAME_TAKEN");
        d.apply(Edit::RenameTune { headphone: headphone.clone(), tune: copy.id.clone(), name: "Noite".into() }, &library).unwrap();
        d.apply(Edit::RenameHeadphone { headphone: headphone.clone(), name: "Meu HD".into() }, &library).unwrap();
        assert_eq!(d.headphones[0].tunes[1].preset.name, "Meu HD · Noite");
        settings.target = Some("Harman in-ear 2019".into());
        assert_eq!(d.apply(Edit::ChangeTune { headphone: headphone.clone(), tune: copy.id.clone(), settings: settings.clone() }, &library).unwrap_err(), "HEADPHONES_TARGET_INCOMPATIBLE");
        settings.target = Some("Harman over-ear 2018".into());
        settings.taste.bass_db = 8.5;
        assert_eq!(d.apply(Edit::ChangeTune { headphone: headphone.clone(), tune: copy.id.clone(), settings }, &library).unwrap_err(), "HEADPHONES_SETTINGS_INVALID");
        d.apply(Edit::RemoveTune { headphone: headphone.clone(), tune }, &library).unwrap();
        assert_eq!(d.apply(Edit::RemoveTune { headphone, tune: copy.id }, &library).unwrap_err(), "HEADPHONES_LAST_TUNE");
        d.validate().unwrap();
    }

    #[test]
    fn removing_what_is_in_use_returns_to_the_manual_preset() {
        let (_dir, _store, library) = setup();
        let mut d = added(&library);
        let (headphone, tune) = ids(&d);
        d.apply(Edit::Use { headphone: headphone.clone(), tune: tune.clone() }, &library).unwrap();
        assert_eq!(d.preset_in_use().unwrap().id, format!("hp-{tune}"));
        d.apply(Edit::RemoveHeadphone { headphone }, &library).unwrap();
        assert!(d.in_use.is_none() && d.preset_in_use().is_none());
    }

    #[test]
    fn an_unlisted_headphone_works_with_taste_or_with_a_file() {
        let (_dir, store, library) = setup();
        let mut d = Document::default();
        d.apply(Edit::AddNamed { name: "Fone raro".into(), tune_name: "Meu gosto".into(), document: None }, &library).unwrap();
        let (headphone, tune) = ids(&d);
        assert!(d.headphones[0].tunes[0].preset.bands.iter().all(|b| !b.enabled));
        let settings = Settings { measurement: None, target: None, taste: TasteSetting { bass_db: 4., treble_db: 0., tilt_db: 0. }, strength: 100. };
        d.apply(Edit::ChangeTune { headphone: headphone.clone(), tune, settings: settings.clone() }, &library).unwrap();
        assert!(d.headphones[0].tunes[0].preset.bands[0].gain_db > 3.5);
        let document = "Preamp: -3.0 dB\nFilter 1: ON PK Fc 100 Hz Gain 3.0 dB Q 1.00\n";
        d.apply(Edit::AddNamed { name: "Outro".into(), tune_name: "Arquivo".into(), document: Some(document.into()) }, &library).unwrap();
        let imported = d.headphones[1].clone();
        assert_eq!((imported.tunes[0].preset.preamp_db, imported.tunes[0].settings.is_none()), (-3., true));
        assert_eq!(d.apply(Edit::ChangeTune { headphone: imported.id, tune: imported.tunes[0].id.clone(), settings }, &library).unwrap_err(), "HEADPHONES_IMPORTED_FIXED");
        assert!(d.apply(Edit::AddNamed { name: "X".into(), tune_name: "Y".into(), document: Some("nada".into()) }, &library).is_err());
        store.save(&d).unwrap();
        assert_eq!(store.load().unwrap(), d);
    }

    #[test]
    fn a_missing_curve_keeps_the_saved_filters() {
        let (dir, _store, library) = setup();
        let mut d = added(&library);
        let (headphone, tune) = ids(&d);
        let before = d.clone();
        std::fs::remove_dir_all(dir.path().join("cache")).unwrap();
        let settings = before.headphones[0].tunes[0].settings.clone().unwrap();
        assert_eq!(d.apply(Edit::ChangeTune { headphone, tune, settings }, &library).unwrap_err(), "HEADPHONES_CURVE_MISSING");
        assert_eq!(d, before);
    }

    #[test]
    fn unreadable_and_newer_files_are_refused_and_never_replaced() {
        let (_dir, store, _library) = setup();
        store.save(&Document::default()).unwrap();
        for (text, code) in [("{", "HEADPHONES_FILE_INVALID"), (r#"{"schema_version":2,"new_field":1}"#, "HEADPHONES_FILE_NEWER")] {
            std::fs::write(store.path(), text).unwrap();
            assert_eq!(store.load().unwrap_err(), code);
            assert_eq!(store.save(&Document::default()).unwrap_err(), code);
            assert_eq!(std::fs::read_to_string(store.path()).unwrap(), text);
        }
    }

    #[test]
    fn earlier_headphones_are_brought_in_and_the_equalizer_file_stays_untouched() {
        let (_dir, store, library) = setup();
        let equalizer = EqualizerStore::new(store.dir.join("equalizer-shared-v1.json"));
        let mut config = EqualizerConfig::default();
        let preset = config.create_user_preset("Antigo", None).unwrap();
        config.link_equipment(None, "Fone antigo", PresetRef::User { id: preset.id }).unwrap();
        equalizer.save(&config).unwrap();
        let before = std::fs::read(store.dir.join("equalizer-shared-v1.json")).unwrap();
        let mut d = store.load().unwrap();
        assert_eq!((d.headphones[0].name.as_str(), d.headphones[0].tunes[0].name.as_str()), ("Fone antigo", "Antigo"));
        assert_eq!(store.load().unwrap(), d);
        assert!(!store.exists());
        d.apply(Edit::AllowDownloads, &library).unwrap();
        store.save(&d).unwrap();
        assert_eq!(store.load().unwrap(), d);
        assert_eq!(std::fs::read(store.dir.join("equalizer-shared-v1.json")).unwrap(), before);
        assert_eq!(std::fs::read(store.dir.join(BACKUP_NAME)).unwrap(), before);
        // What an older version sees: its own file, unchanged and readable.
        assert_eq!(equalizer.load().unwrap(), config);
        // Removing the headphone is final: it is not brought in again.
        let headphone = d.headphones[0].id.clone();
        d.apply(Edit::RemoveHeadphone { headphone }, &library).unwrap();
        store.save(&d).unwrap();
        assert!(store.load().unwrap().headphones.is_empty());
    }

    #[test]
    fn more_than_sixty_four_adjustments_do_not_touch_the_user_presets() {
        let (_dir, store, library) = setup();
        let mut d = Document::default();
        for h in 0..3 {
            d.apply(Edit::AddNamed { name: format!("Fone {h}"), tune_name: "A".into(), document: None }, &library).unwrap();
            let (headphone, tune) = (d.headphones[h].id.clone(), d.headphones[h].tunes[0].id.clone());
            for _ in 1..MAX_TUNES { d.apply(Edit::CopyTune { headphone: headphone.clone(), tune: tune.clone(), name: "A".into() }, &library).unwrap(); }
            assert_eq!(d.apply(Edit::CopyTune { headphone, tune, name: "A".into() }, &library).unwrap_err(), "HEADPHONES_TOO_MANY_TUNES");
        }
        store.save(&d).unwrap();
        assert_eq!(store.load().unwrap().headphones.iter().map(|h| h.tunes.len()).sum::<usize>(), 96);
        assert!(!store.dir.join("equalizer-shared-v1.json").exists());
    }

    #[test]
    fn the_portable_copy_leaves_out_what_belongs_to_this_computer() {
        let (_dir, store, library) = setup();
        assert!(portable_snapshot(&store.dir).unwrap().is_none());
        let mut d = added(&library);
        let (headphone, tune) = ids(&d);
        d.apply(Edit::Use { headphone, tune }, &library).unwrap();
        d.apply(Edit::AllowDownloads, &library).unwrap();
        store.save(&d).unwrap();
        let (bytes, omitted) = portable_snapshot(&store.dir).unwrap().unwrap();
        assert_eq!(omitted, 0);
        assert!(!String::from_utf8_lossy(&bytes).contains("frequency\":["));
        let other = tempfile::tempdir().unwrap();
        restore_portable(other.path(), &bytes).unwrap();
        let restored = Store::new(other.path()).load().unwrap();
        assert_eq!(restored.headphones, d.headphones);
        assert!(restored.in_use.is_none() && !restored.downloads_allowed);
        restore_portable(&store.dir, &bytes).unwrap();
        assert_eq!(store.load().unwrap(), d);
        assert!(validate_portable(&serde_json::to_vec(&d).unwrap()).is_err());
    }
}
