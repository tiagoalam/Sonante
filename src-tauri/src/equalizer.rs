//! Versioned PEQ product data. Loading it has no effect on audio playback.
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(test)]
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) const FILE_NAME: &str = "equalizer-shared-v1.json";
const SCHEMA_VERSION: u32 = 3;
const FLAT_ID: &str = "flat";
const MAX_USER_PRESETS: usize = 64;
pub(crate) const MAX_BANDS: usize = 10; // Shared V1: bounded ten-band product UI.
const MAX_NAME_CHARS: usize = 80;
const MAX_ID_CHARS: usize = 96;
const MAX_FILE_BYTES: u64 = 1_048_576;
pub(crate) const MIN_FREQUENCY_HZ: f64 = 20.0;
pub(crate) const MAX_FREQUENCY_HZ: f64 = 20_000.0;
pub(crate) const MIN_GAIN_DB: f64 = -15.0;
pub(crate) const MAX_GAIN_DB: f64 = 15.0;
pub(crate) const MIN_PREAMP_DB: f64 = -24.0;
pub(crate) const MAX_PREAMP_DB: f64 = 12.0;
// CamillaDSP 4.1.3 requires Q > 0 and declares no maximum. This is a product bound.
pub(crate) const MIN_Q: f64 = 0.1;
pub(crate) const MAX_Q: f64 = 30.0;
static NEXT_PRESET_ID: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EqError {
    UnsupportedSchemaVersion(u32),
    InvalidJson,
    InvalidPresetName,
    DuplicatePresetName,
    InvalidPresetId,
    DuplicatePresetId,
    InvalidBandId,
    DuplicateBandId,
    UnknownBuiltinPreset,
    MissingActivePreset,
    UserPresetMissing,
    BuiltinReadOnly,
    InvalidFrequency,
    InvalidGain,
    InvalidQ,
    InvalidPreamp,
    InvalidBandCount,
    TooManyPresets,
    InvalidEquipment,
    TooManyEquipmentPresets,
    EquipmentPresetMissing,
    PresetInUse,
    FileTooLarge,
    IdGenerationFailed,
    ReadFailed(String),
    WriteFailed(String),
    UnsafeOverwrite(Box<EqError>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PresetRef {
    BuiltIn { id: String },
    User { id: String },
}

impl PresetRef {
    fn flat() -> Self {
        Self::BuiltIn { id: FLAT_ID.into() }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EqFilterType {
    Peak,
    LowShelf,
    HighShelf,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EqBand {
    pub id: String,
    pub enabled: bool,
    pub filter_type: EqFilterType,
    pub frequency_hz: f64,
    pub gain_db: f64,
    pub q: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EqPreset {
    pub id: String,
    pub name: String,
    pub preamp_db: f64,
    pub bands: Vec<EqBand>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EquipmentCategory {
    #[default]
    Headphones,
    Speakers,
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EquipmentProfile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub category: EquipmentCategory,
    #[serde(default)]
    pub manufacturer: Option<String>,
    #[serde(default)]
    pub opra_vendor_id: Option<String>,
    #[serde(default)]
    pub opra_product_id: Option<String>,
    #[serde(default)]
    pub presets: Vec<PresetRef>,
    // `preset` is the schema-v1 field. Read it as the preferred preset while
    // migrating old files; schema-v2 and later write explicit associations.
    #[serde(default, alias = "preset")]
    pub preferred_preset: Option<PresetRef>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EqualizerConfig {
    pub schema_version: u32,
    pub enabled: bool,
    pub active_preset: PresetRef,
    pub user_presets: Vec<EqPreset>,
    #[serde(default)]
    pub equipment_profiles: Vec<EquipmentProfile>,
}

impl Default for EqualizerConfig {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            enabled: false,
            active_preset: PresetRef::flat(),
            user_presets: Vec::new(),
            equipment_profiles: Vec::new(),
        }
    }
}

pub fn flat_preset() -> EqPreset {
    const FREQUENCIES: [f64; 10] = [
        31.0, 63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
    ];
    EqPreset {
        id: FLAT_ID.into(),
        name: "Flat".into(),
        preamp_db: 0.0,
        bands: FREQUENCIES
            .into_iter()
            .enumerate()
            .map(|(index, frequency_hz)| EqBand {
                id: format!("flat_{:02}", index + 1),
                enabled: true,
                filter_type: EqFilterType::Peak,
                frequency_hz,
                gain_db: 0.0,
                q: 1.0,
            })
            .collect(),
    }
}

/// Generic tonal preferences, never measured hardware correction.
fn builtin_profile(id: &str, name: &str, bands: &[(EqFilterType, f64, f64, f64)]) -> EqPreset {
    let mut preset = flat_preset();
    preset.id = id.into();
    preset.name = name.into();
    preset.preamp_db = 0.0;
    for band in &mut preset.bands {
        band.enabled = false;
    }
    for (index, (band, (filter_type, frequency_hz, gain_db, q)))
        in preset.bands.iter_mut().zip(bands.iter().copied()).enumerate()
    {
        // These older tone_* IDs already used stable, preset-specific band IDs.
        if id.starts_with("tone_") {
            band.id = format!("{id}_{:02}", index + 1);
        }
        band.enabled = true;
        band.filter_type = filter_type;
        band.frequency_hz = frequency_hz;
        band.gain_db = gain_db;
        band.q = q;
    }
    preset
}

/// The single visible native catalog. Retired IDs resolve through explicit aliases below.
pub(crate) fn built_in_presets() -> Vec<EqPreset> {
    let mut flat = flat_preset();
    for band in &mut flat.bands {
        band.enabled = false;
    }
    vec![
        flat,
        builtin_profile("style_rock_v2", "Rock", &[
            (EqFilterType::LowShelf, 58.0, 1.3, 0.707),
            (EqFilterType::Peak, 150.0, 0.6, 0.9),
            (EqFilterType::Peak, 320.0, -1.8, 0.85),
            (EqFilterType::Peak, 1000.0, 0.1, 0.85),
            (EqFilterType::Peak, 2500.0, 1.0, 0.9),
            (EqFilterType::Peak, 4300.0, 1.0, 0.95),
            (EqFilterType::HighShelf, 9000.0, 0.3, 0.707),
        ]),
        builtin_profile("style_metal_v1", "Metal", &[
            (EqFilterType::LowShelf, 82.0, 0.2, 0.707),
            (EqFilterType::Peak, 250.0, -1.3, 0.85),
            (EqFilterType::Peak, 800.0, -1.0, 0.85),
            (EqFilterType::Peak, 1800.0, 1.1, 0.9),
            (EqFilterType::Peak, 3500.0, 1.25, 0.95),
            (EqFilterType::Peak, 6000.0, 0.8, 0.9),
            (EqFilterType::HighShelf, 10000.0, 0.5, 0.707),
        ]),
        builtin_profile("style_jazz_v2", "Jazz", &[
            (EqFilterType::LowShelf, 78.0, 1.0, 0.707),
            (EqFilterType::Peak, 220.0, 1.2, 0.9),
            (EqFilterType::Peak, 420.0, 0.6, 0.85),
            (EqFilterType::Peak, 2300.0, 0.6, 0.9),
            (EqFilterType::Peak, 4800.0, -1.2, 0.95),
            (EqFilterType::HighShelf, 10000.0, -0.5, 0.707),
        ]),
        builtin_profile("style_acoustic_v2", "Acoustic", &[
            (EqFilterType::LowShelf, 95.0, 0.2, 0.707),
            (EqFilterType::Peak, 260.0, -1.0, 0.85),
            (EqFilterType::Peak, 850.0, 0.6, 0.85),
            (EqFilterType::Peak, 2500.0, 1.6, 0.9),
            (EqFilterType::Peak, 5500.0, 0.7, 0.9),
            (EqFilterType::HighShelf, 10000.0, 1.0, 0.707),
        ]),
        builtin_profile("style_pop_v2", "Pop", &[
            (EqFilterType::LowShelf, 75.0, 0.5, 0.707),
            (EqFilterType::Peak, 180.0, 0.3, 0.9),
            (EqFilterType::Peak, 400.0, -0.8, 0.85),
            (EqFilterType::Peak, 2200.0, 1.1, 0.9),
            (EqFilterType::Peak, 3800.0, 0.4, 0.9),
            (EqFilterType::HighShelf, 9000.0, 0.9, 0.707),
        ]),
        builtin_profile("tone_classic_v3", "Classic", &[
            (EqFilterType::LowShelf, 85.0, 0.4, 0.707),
            (EqFilterType::Peak, 280.0, 1.3, 0.85),
            (EqFilterType::Peak, 1000.0, 0.5, 0.85),
            (EqFilterType::Peak, 3200.0, -0.4, 0.9),
            (EqFilterType::HighShelf, 10000.0, 0.2, 0.707),
        ]),
        builtin_profile("style_electronic_v2", "Electronic", &[
            (EqFilterType::LowShelf, 30.0, 1.3, 0.707),
            (EqFilterType::Peak, 70.0, 0.5, 0.9),
            (EqFilterType::Peak, 250.0, -1.6, 0.85),
            (EqFilterType::Peak, 1000.0, -0.7, 0.85),
            (EqFilterType::Peak, 4000.0, 0.7, 0.9),
            (EqFilterType::HighShelf, 12000.0, 1.35, 0.707),
        ]),
        builtin_profile("tone_hip_hop_v3", "Hip-Hop", &[
            (EqFilterType::LowShelf, 32.0, 0.0, 0.707),
            (EqFilterType::Peak, 90.0, 1.6, 0.9),
            (EqFilterType::Peak, 300.0, -1.6, 0.85),
            (EqFilterType::Peak, 800.0, -0.5, 0.85),
            (EqFilterType::Peak, 2500.0, 1.3, 0.9),
            (EqFilterType::HighShelf, 10000.0, 0.1, 0.707),
        ]),
        builtin_profile("style_bass_v1", "Bass", &[
            (EqFilterType::LowShelf, 82.0, 2.2, 0.707),
            (EqFilterType::Peak, 160.0, 1.0, 0.9),
            (EqFilterType::Peak, 350.0, -1.2, 0.85),
            (EqFilterType::Peak, 1500.0, -0.4, 0.9),
        ]),
        builtin_profile("style_deep_bass_v1", "Deep Bass", &[
            (EqFilterType::LowShelf, 28.0, 2.0, 0.707),
            (EqFilterType::Peak, 55.0, 1.4, 0.9),
            (EqFilterType::Peak, 220.0, -1.6, 0.8),
            (EqFilterType::Peak, 1000.0, -0.6, 0.85),
        ]),
        builtin_profile("voices_v2", "Vocal Booster", &[
            (EqFilterType::LowShelf, 115.0, -0.7, 0.707),
            (EqFilterType::Peak, 600.0, 0.1, 0.85),
            (EqFilterType::Peak, 1500.0, 0.8, 0.85),
            (EqFilterType::Peak, 2700.0, 1.8, 0.95),
            (EqFilterType::Peak, 4000.0, 0.9, 0.9),
            (EqFilterType::HighShelf, 8000.0, 0.2, 0.707),
        ]),
        builtin_profile("style_clear_v1", "Clear", &[
            (EqFilterType::LowShelf, 180.0, -0.5, 0.707),
            (EqFilterType::Peak, 350.0, -1.4, 0.85),
            (EqFilterType::Peak, 1200.0, 0.1, 0.85),
            (EqFilterType::Peak, 4000.0, 1.8, 0.9),
            (EqFilterType::HighShelf, 8000.0, 1.1, 0.707),
        ]),
        builtin_profile("smooth_v2", "Smooth", &[
            (EqFilterType::LowShelf, 110.0, 0.2, 0.707),
            (EqFilterType::Peak, 250.0, -0.2, 0.85),
            (EqFilterType::Peak, 2800.0, -1.2, 0.85),
            (EqFilterType::Peak, 4800.0, -0.9, 0.9),
            (EqFilterType::HighShelf, 9000.0, -0.7, 0.707),
        ]),
        builtin_profile("style_movie_v1", "Movie", &[
            (EqFilterType::LowShelf, 78.0, 1.2, 0.707),
            (EqFilterType::Peak, 180.0, 1.0, 0.9),
            (EqFilterType::Peak, 380.0, -0.7, 0.85),
            (EqFilterType::Peak, 1500.0, 1.0, 0.85),
            (EqFilterType::Peak, 3000.0, 0.3, 0.9),
            (EqFilterType::HighShelf, 8000.0, -0.8, 0.707),
        ]),
        builtin_profile("mood_balanced_v2", "Balanced", &[
            (EqFilterType::LowShelf, 70.0, 0.6, 0.707),
            (EqFilterType::Peak, 220.0, -0.3, 0.85),
            (EqFilterType::Peak, 1500.0, 0.5, 0.85),
            (EqFilterType::Peak, 5000.0, 0.4, 0.9),
            (EqFilterType::HighShelf, 11000.0, 0.4, 0.707),
        ]),
        builtin_profile("mood_relaxing_v2", "Relaxing", &[
            (EqFilterType::LowShelf, 100.0, 0.5, 0.707),
            (EqFilterType::Peak, 300.0, 0.3, 0.85),
            (EqFilterType::Peak, 2700.0, -1.0, 0.85),
            (EqFilterType::Peak, 5000.0, -0.8, 0.9),
            (EqFilterType::HighShelf, 10000.0, -0.4, 0.707),
        ]),
        builtin_profile("mood_energetic_v2", "Energetic", &[
            (EqFilterType::LowShelf, 70.0, 2.0, 0.707),
            (EqFilterType::Peak, 180.0, -0.7, 0.85),
            (EqFilterType::Peak, 800.0, 0.3, 0.85),
            (EqFilterType::Peak, 2500.0, 1.3, 0.9),
            (EqFilterType::Peak, 5200.0, 0.5, 0.9),
            (EqFilterType::HighShelf, 10000.0, 0.7, 0.707),
        ]),
        builtin_profile("mood_cozy_v2", "Cozy", &[
            (EqFilterType::LowShelf, 120.0, 1.5, 0.707),
            (EqFilterType::Peak, 280.0, 0.5, 0.85),
            (EqFilterType::Peak, 800.0, -0.5, 0.85),
            (EqFilterType::Peak, 2800.0, -0.8, 0.9),
            (EqFilterType::Peak, 5200.0, -0.6, 0.9),
            (EqFilterType::HighShelf, 8000.0, -0.7, 0.707),
        ]),
    ]
}

/// Presentation metadata only; never persisted or interpreted as stacked DSP.
#[derive(serde::Serialize)]
pub(crate) struct BuiltinGroup {
    id: &'static str,
    preset_ids: Vec<String>,
}
#[cfg(test)]
fn legacy_builtin_presets() -> &'static [EqPreset] {
    static PRESETS: OnceLock<Vec<EqPreset>> = OnceLock::new();
    PRESETS.get_or_init(|| {
        serde_json::from_str(include_str!("equalizer_builtin_legacy_v1.json"))
            .expect("embedded legacy equalizer catalog is valid")
    })
}
// Keep old saved selections resolvable with their original coefficients.
// They are only surfaced in the existing legacy group when already selected.
#[cfg(test)]
fn legacy_tone_preset(id: &str) -> Option<EqPreset> {
    let (name, bands): (&str, &[(EqFilterType, f64, f64, f64)]) = match id {
        "k17_classic_ref_v1" => ("Classic", &[
            (EqFilterType::LowShelf, 88.0, 2.0, 0.707), (EqFilterType::Peak, 170.0, 0.7, 0.9),
            (EqFilterType::Peak, 380.0, -0.6, 0.85), (EqFilterType::Peak, 1500.0, 0.4, 0.9),
            (EqFilterType::Peak, 3600.0, 0.8, 0.95), (EqFilterType::HighShelf, 9200.0, 0.9, 0.707),
        ]),
        "k17_dance_ref_v1" => ("Dance", &[
            (EqFilterType::LowShelf, 54.0, 2.8, 0.707), (EqFilterType::Peak, 105.0, 1.8, 0.9),
            (EqFilterType::Peak, 235.0, 0.8, 0.9), (EqFilterType::Peak, 520.0, -0.5, 0.8),
            (EqFilterType::Peak, 1450.0, 0.3, 0.85), (EqFilterType::Peak, 4100.0, 0.8, 0.9),
            (EqFilterType::HighShelf, 10000.0, 1.1, 0.707),
        ]),
        "k17_pop_ref_v1" => ("Pop", &[
            (EqFilterType::LowShelf, 58.0, 1.0, 0.707), (EqFilterType::Peak, 130.0, 0.4, 0.9),
            (EqFilterType::Peak, 310.0, -0.7, 0.85), (EqFilterType::Peak, 780.0, 0.5, 0.85),
            (EqFilterType::Peak, 2500.0, 1.3, 0.9), (EqFilterType::Peak, 4500.0, 0.5, 0.9),
            (EqFilterType::HighShelf, 9800.0, 0.7, 0.707),
        ]),
        "k17_hip_hop_ref_v1" => ("Hip-Hop", &[
            (EqFilterType::LowShelf, 44.0, 2.7, 0.707), (EqFilterType::Peak, 88.0, 1.2, 0.9),
            (EqFilterType::Peak, 245.0, -0.7, 0.85), (EqFilterType::Peak, 680.0, -0.3, 0.85),
            (EqFilterType::Peak, 1800.0, 0.2, 0.9), (EqFilterType::Peak, 4200.0, 0.6, 0.9),
            (EqFilterType::HighShelf, 9200.0, 0.4, 0.707),
        ]),
        "k17_rnb_ref_v1" => ("R&B", &[
            (EqFilterType::LowShelf, 68.0, 2.4, 0.707), (EqFilterType::Peak, 142.0, 1.4, 0.9),
            (EqFilterType::Peak, 320.0, 0.7, 0.85), (EqFilterType::Peak, 720.0, -0.3, 0.85),
            (EqFilterType::Peak, 1700.0, 0.4, 0.9), (EqFilterType::Peak, 3900.0, 0.4, 0.9),
            (EqFilterType::HighShelf, 9000.0, 0.5, 0.707),
        ]),
        "k17_rock_ref_v1" => ("Rock", &[
            (EqFilterType::LowShelf, 72.0, 1.7, 0.707), (EqFilterType::Peak, 155.0, 0.8, 0.9),
            (EqFilterType::Peak, 430.0, -1.0, 0.85), (EqFilterType::Peak, 1300.0, -0.5, 0.9),
            (EqFilterType::Peak, 2800.0, 1.0, 0.9), (EqFilterType::Peak, 4700.0, 0.8, 0.95),
            (EqFilterType::HighShelf, 8500.0, 0.5, 0.707),
        ]),
        "k17_jazz_ref_v1" => ("Jazz", &[
            (EqFilterType::LowShelf, 68.0, 0.6, 0.707), (EqFilterType::Peak, 220.0, 0.3, 0.85),
            (EqFilterType::Peak, 520.0, -0.3, 0.85), (EqFilterType::Peak, 1450.0, 0.4, 0.85),
            (EqFilterType::Peak, 3200.0, 0.5, 0.9), (EqFilterType::Peak, 6200.0, -0.3, 0.9),
            (EqFilterType::HighShelf, 10000.0, -0.2, 0.707),
        ]),
        _ => return None,
    };
    let mut preset = flat_preset();
    preset.id = id.into(); preset.name = name.into(); preset.preamp_db = 0.0;
    for band in &mut preset.bands { band.enabled = false; }
    for (band, (kind, frequency, gain, q)) in preset.bands.iter_mut().zip(bands.iter().copied()) {
        band.enabled = true; band.filter_type = kind; band.frequency_hz = frequency; band.gain_db = gain; band.q = q;
    }
    Some(preset)
}
#[cfg(test)]
fn retired_generic_tone_preset(id: &str) -> Option<EqPreset> {
    const FREQUENCIES: [f64; 10] = [31.0, 63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
    let gains: [f64; 10] = match id {
        "tone_pop_v3" => [0.5, 0.4, 0.1, -0.1, -0.1, 0.0, 0.4, 0.7, 0.4, 0.2],
        "tone_rock_v3" => [0.8, 0.5, 0.1, -0.3, -0.4, 0.1, 0.6, 0.8, 0.5, 0.2],
        "tone_jazz_v3" => [0.3, 0.2, 0.0, -0.1, 0.0, 0.1, 0.3, 0.3, 0.1, -0.1],
        _ => return None,
    };
    let mut preset = flat_preset();
    preset.id = id.to_owned();
    preset.name = "Previously saved tone".into();
    let positive_gain_cents = gains
        .iter()
        .filter(|gain| **gain > 0.0)
        .map(|gain| (gain * 100.0).round() as i64)
        .sum::<i64>();
    preset.preamp_db = -((positive_gain_cents + 100) as f64 / 100.0);
    for (index, (band, (frequency, gain))) in preset
        .bands
        .iter_mut()
        .zip(FREQUENCIES.into_iter().zip(gains))
        .enumerate()
    {
        band.id = format!("{id}_{:02}", index + 1);
        band.enabled = true;
        band.filter_type = EqFilterType::Peak;
        band.frequency_hz = frequency;
        band.gain_db = gain;
        band.q = 1.0;
    }
    Some(preset)
}
const BUILTIN_ALIAS_PAIRS: &[(&str, &str)] = &[
    // Retired from the 27-item 0.7.3 catalog.
    ("gentle_bass_v2", "style_bass_v1"),
    ("style_reggae_v2", "style_deep_bass_v1"),
    ("light_loudness_v2", "style_bass_v1"),
    ("style_dubstep_v1", "style_deep_bass_v1"),
    ("style_hardstyle_v1", "style_bass_v1"),
    ("style_beats_v1", "voices_v2"),
    ("tone_dance_v3", "style_bass_v1"),
    ("tone_rnb_v3", "style_deep_bass_v1"),
    // Earlier, unversioned factory IDs.
    ("gentle_bass", "style_bass_v1"),
    ("voices", "voices_v2"),
    ("smooth", "smooth_v2"),
    ("light_loudness", "style_bass_v1"),
    ("style_rock", "style_rock_v2"),
    ("style_reggae", "style_deep_bass_v1"),
    ("style_jazz", "style_jazz_v2"),
    ("style_electronic", "style_electronic_v2"),
    ("style_pop", "style_pop_v2"),
    ("style_acoustic", "style_acoustic_v2"),
    ("mood_balanced", "mood_balanced_v2"),
    ("mood_relaxing", "mood_relaxing_v2"),
    ("mood_energetic", "mood_energetic_v2"),
    ("mood_cozy", "mood_cozy_v2"),
    // Destinations for older IDs are selected from 48 kHz normalized-response
    // similarity over the same dense log-frequency grid used by the catalog test.
    // Older reference curves and the retired graphic-tone IDs.
    ("k17_classic_ref_v1", "tone_classic_v3"),
    ("k17_dance_ref_v1", "style_bass_v1"),
    ("k17_pop_ref_v1", "style_pop_v2"),
    ("k17_hip_hop_ref_v1", "tone_hip_hop_v3"),
    ("k17_rnb_ref_v1", "style_deep_bass_v1"),
    ("k17_rock_ref_v1", "style_rock_v2"),
    ("k17_jazz_ref_v1", "style_jazz_v2"),
    ("tone_pop_v3", "style_pop_v2"),
    ("tone_rock_v3", "style_rock_v2"),
    ("tone_jazz_v3", "style_jazz_v2"),
];

fn builtin_alias_target(id: &str) -> Option<&'static str> {
    BUILTIN_ALIAS_PAIRS.iter().find(|(old, _)| *old == id).map(|(_, canonical)| *canonical)
}

pub(crate) fn canonical_builtin_id(id: &str) -> &str {
    builtin_alias_target(id).unwrap_or(id)
}

pub(crate) fn builtin_aliases() -> std::collections::BTreeMap<String, String> {
    BUILTIN_ALIAS_PAIRS.iter().map(|(old, canonical)| ((*old).to_owned(), (*canonical).to_owned())).collect()
}

fn builtin_preset(id: &str) -> Option<EqPreset> {
    let canonical = canonical_builtin_id(id);
    built_in_presets().into_iter().find(|preset| preset.id == canonical)
}

fn equivalent_preset_ref(left: &PresetRef, right: &PresetRef) -> bool {
    match (left, right) {
        (PresetRef::BuiltIn { id: a }, PresetRef::BuiltIn { id: b }) => canonical_builtin_id(a) == canonical_builtin_id(b),
        _ => left == right,
    }
}

pub(crate) fn catalog_built_ins(_config: &EqualizerConfig) -> Vec<EqPreset> {
    built_in_presets()
}

pub(crate) fn builtin_groups(_config: &EqualizerConfig) -> Vec<BuiltinGroup> {
    [
        ("reference", vec!["flat"]),
        ("styles", vec![
            "style_rock_v2", "style_metal_v1", "style_jazz_v2", "style_acoustic_v2",
            "style_pop_v2", "tone_classic_v3", "style_electronic_v2", "tone_hip_hop_v3",
            "style_bass_v1", "style_deep_bass_v1", "voices_v2", "style_clear_v1", "style_movie_v1",
        ]),
        ("moods", vec!["mood_balanced_v2", "mood_relaxing_v2", "mood_energetic_v2", "mood_cozy_v2"]),
        ("tonal", vec!["smooth_v2"]),
    ].into_iter().map(|(id,preset_ids)| BuiltinGroup {
        id,
        preset_ids: preset_ids.into_iter().map(str::to_owned).collect(),
    }).collect()
}

#[cfg(test)]
mod collection_tests {
    use super::*;

    fn response_db(preset: &EqPreset, rate: u32, frequency: f64) -> f64 {
        let omega = 2. * std::f64::consts::PI * frequency / rate as f64;
        let (sin1, cos1) = omega.sin_cos();
        let (sin2, cos2) = (2. * omega).sin_cos();
        let mut magnitude = 1.;
        for band in preset.bands.iter().filter(|band| band.enabled) {
            let [b0, b1, b2, a1, a2] = crate::shared_dsp::safety::coefficients(band, rate);
            let numerator_re = b0 + b1 * cos1 + b2 * cos2;
            let numerator_im = -b1 * sin1 - b2 * sin2;
            let denominator_re = 1. + a1 * cos1 + a2 * cos2;
            let denominator_im = -a1 * sin1 - a2 * sin2;
            magnitude *= numerator_re.hypot(numerator_im) / denominator_re.hypot(denominator_im);
        }
        20. * magnitude.log10()
    }

    fn log_grid() -> Vec<f64> {
        (0..=2048).map(|index| {
            20.0_f64 * (20_000.0_f64 / 20.0_f64).powf(index as f64 / 2048.0)
        }).collect()
    }

    fn centered(curve: &[f64]) -> Vec<f64> {
        let mean = curve.iter().sum::<f64>() / curve.len() as f64;
        curve.iter().map(|value| value - mean).collect()
    }

    fn distance(left: &[f64], right: &[f64]) -> (f64, f64) {
        let differences: Vec<_> = left.iter().zip(right).map(|(a,b)| (a-b).abs()).collect();
        (differences.iter().sum::<f64>() / differences.len() as f64,
         differences.iter().copied().fold(0.0, f64::max))
    }

    #[test]
    fn visible_catalog_is_19_unique_builtins_with_flat_and_restored_mood_group() {
        let defaults = EqualizerConfig::default();
        assert!(!defaults.enabled);
        let presets = catalog_built_ins(&defaults);
        assert_eq!(presets.len(), 19);
        let ids: HashSet<String> = presets.iter().map(|preset| preset.id.clone()).collect();
        let names: HashSet<_> = presets.iter().map(|preset| preset.name.to_lowercase()).collect();
        assert_eq!(ids.len(), 19);
        assert_eq!(names.len(), 19);
        assert!(ids.contains("flat"));
        assert_eq!(presets.iter().filter(|preset| preset.id == "flat").count(), 1);

        let groups = builtin_groups(&defaults);
        assert_eq!(groups.iter().map(|group| group.id).collect::<Vec<_>>(), ["reference", "styles", "moods", "tonal"]);
        let grouped: Vec<_> = groups.iter().flat_map(|group| group.preset_ids.iter().cloned()).collect();
        assert_eq!(grouped.len(), 19);
        assert_eq!(grouped.iter().collect::<HashSet<_>>().len(), 19);
        assert_eq!(grouped.iter().cloned().collect::<HashSet<_>>(), ids);
        assert!(!groups.iter().any(|group| group.id == "legacy"));
    }

    #[test]
    fn restored_moods_keep_original_ids_curves_equipment_links_and_protected_48khz_headroom() {
        let cases: [(&str, &str, &[(EqFilterType, f64, f64, f64)]); 4] = [
            ("mood_balanced_v2", "Balanced", &[
                (EqFilterType::LowShelf, 70.0, 0.6, 0.707),
                (EqFilterType::Peak, 220.0, -0.3, 0.85),
                (EqFilterType::Peak, 1500.0, 0.5, 0.85),
                (EqFilterType::Peak, 5000.0, 0.4, 0.9),
                (EqFilterType::HighShelf, 11000.0, 0.4, 0.707),
            ]),
            ("mood_relaxing_v2", "Relaxing", &[
                (EqFilterType::LowShelf, 100.0, 0.5, 0.707),
                (EqFilterType::Peak, 300.0, 0.3, 0.85),
                (EqFilterType::Peak, 2700.0, -1.0, 0.85),
                (EqFilterType::Peak, 5000.0, -0.8, 0.9),
                (EqFilterType::HighShelf, 10000.0, -0.4, 0.707),
            ]),
            ("mood_energetic_v2", "Energetic", &[
                (EqFilterType::LowShelf, 70.0, 2.0, 0.707),
                (EqFilterType::Peak, 180.0, -0.7, 0.85),
                (EqFilterType::Peak, 800.0, 0.3, 0.85),
                (EqFilterType::Peak, 2500.0, 1.3, 0.9),
                (EqFilterType::Peak, 5200.0, 0.5, 0.9),
                (EqFilterType::HighShelf, 10000.0, 0.7, 0.707),
            ]),
            ("mood_cozy_v2", "Cozy", &[
                (EqFilterType::LowShelf, 120.0, 1.5, 0.707),
                (EqFilterType::Peak, 280.0, 0.5, 0.85),
                (EqFilterType::Peak, 800.0, -0.5, 0.85),
                (EqFilterType::Peak, 2800.0, -0.8, 0.9),
                (EqFilterType::Peak, 5200.0, -0.6, 0.9),
                (EqFilterType::HighShelf, 8000.0, -0.7, 0.707),
            ]),
        ];
        let catalog = catalog_built_ins(&EqualizerConfig::default());
        let groups = builtin_groups(&EqualizerConfig::default());
        let mood_group = groups.iter().find(|group| group.id == "moods").unwrap();
        assert_eq!(mood_group.preset_ids.len(), 4);
        for (id, name, expected_bands) in cases {
            let preset = catalog.iter().find(|preset| preset.id == id).unwrap();
            assert_eq!(catalog.iter().filter(|item| item.id == id).count(), 1);
            assert_eq!(preset.name, name);
            let actual_bands: Vec<_> = preset.bands.iter().filter(|band| band.enabled)
                .map(|band| (band.filter_type, band.frequency_hz, band.gain_db, band.q)).collect();
            assert_eq!(actual_bands, expected_bands, "restored historical curve for {id}");
            assert!(mood_group.preset_ids.iter().filter(|group_id| group_id.as_str() == id).count() == 1);
            assert!(!builtin_aliases().contains_key(id), "{id} resolves directly, without an alias");

            let reference = PresetRef::BuiltIn { id: id.into() };
            let mut config = EqualizerConfig::default();
            config.set_active_preset(reference.clone()).unwrap();
            config.link_equipment(None, "Clima headphones", reference.clone()).unwrap();
            let serialized = serde_json::to_vec(&config).unwrap();
            let restored: EqualizerConfig = serde_json::from_slice(&serialized).unwrap();
            assert_eq!(restored.active_preset, reference);
            assert_eq!(restored.equipment_profiles[0].presets, [reference.clone()]);
            assert_eq!(restored.preset(&reference).unwrap(), *preset);
            assert_eq!(serde_json::to_vec(&restored).unwrap(), serialized, "loading does not rewrite stored IDs");

            let protection = crate::shared_dsp::safety::assess(preset, 48_000).unwrap();
            assert!(protection.effective_preamp_db >= -5.0 - 1e-9, "{id}: {} dB", protection.effective_preamp_db);
            assert!(protection.effective_preamp_db + protection.filter_bound_db <= protection.ceiling_db + 1e-9);
            eprintln!("MOOD_HEADROOM\t{id}\t{:.2}", protection.effective_preamp_db);
        }
        for (legacy, canonical) in [
            ("mood_balanced", "mood_balanced_v2"),
            ("mood_relaxing", "mood_relaxing_v2"),
            ("mood_energetic", "mood_energetic_v2"),
            ("mood_cozy", "mood_cozy_v2"),
        ] {
            assert_eq!(canonical_builtin_id(legacy), canonical);
        }
    }

    #[test]
    fn explicit_aliases_cover_all_retired_ids_without_rewriting_config_or_equipment() {
        let presets = built_in_presets();
        let canonical_ids: HashSet<_> = presets.iter().map(|preset| preset.id.as_str()).collect();
        let aliases = builtin_aliases();
        assert_eq!(aliases.len(), BUILTIN_ALIAS_PAIRS.len());
        assert!(aliases.values().all(|canonical| canonical_ids.contains(canonical.as_str())));
        assert!(aliases.keys().all(|old| !canonical_ids.contains(old.as_str())));
        for (retired, canonical) in [
            ("gentle_bass_v2", "style_bass_v1"),
            ("light_loudness_v2", "style_bass_v1"),
            ("style_reggae_v2", "style_deep_bass_v1"),
            ("style_dubstep_v1", "style_deep_bass_v1"),
            ("style_hardstyle_v1", "style_bass_v1"),
            ("style_beats_v1", "voices_v2"),
            ("tone_dance_v3", "style_bass_v1"),
            ("tone_rnb_v3", "style_deep_bass_v1"),
        ] {
            assert_eq!(aliases.get(retired).map(String::as_str), Some(canonical));
        }

        let mut retired_ids: HashSet<String> = BUILTIN_ALIAS_PAIRS.iter().map(|(old,_)| (*old).to_owned()).collect();
        for preset in legacy_builtin_presets().iter().filter(|preset| preset.id != FLAT_ID) {
            if canonical_ids.contains(preset.id.as_str()) { continue; }
            assert!(aliases.contains_key(&preset.id), "unmapped archive ID {}", preset.id);
            retired_ids.insert(preset.id.clone());
        }
        for id in ["k17_classic_ref_v1", "k17_dance_ref_v1", "k17_pop_ref_v1", "k17_hip_hop_ref_v1", "k17_rnb_ref_v1", "k17_rock_ref_v1", "k17_jazz_ref_v1", "tone_pop_v3", "tone_rock_v3", "tone_jazz_v3"] {
            assert!(aliases.contains_key(id), "unmapped historical ID {id}");
            if id.starts_with("k17_") { assert!(legacy_tone_preset(id).is_some()); }
            else { assert!(retired_generic_tone_preset(id).is_some()); }
            retired_ids.insert(id.to_owned());
        }

        for old_id in retired_ids {
            let target_id = aliases.get(&old_id).unwrap();
            let mut config = EqualizerConfig::default();
            let old_ref = PresetRef::BuiltIn { id: old_id.clone() };
            config.set_active_preset(old_ref.clone()).unwrap();
            config.link_equipment(None, "Saved profile", old_ref.clone()).unwrap();
            let bytes_before = serde_json::to_vec(&config).unwrap();
            config.validate().unwrap();
            let resolved = config.preset(&old_ref).unwrap();
            let canonical = presets.iter().find(|preset| &preset.id == target_id).unwrap();
            assert_eq!(resolved, *canonical, "{old_id} resolves to {target_id}");
            assert_eq!(config.active_preset, old_ref, "the persisted reference is not rewritten");
            assert_eq!(catalog_built_ins(&config).len(), 19, "{old_id} does not add a legacy card");
            assert_eq!(serde_json::to_vec(&config).unwrap(), bytes_before, "lookup is read-only for {old_id}");
            assert!(builtin_groups(&config).iter().all(|group| !group.preset_ids.contains(&old_id)));
            assert_eq!(config.equipment_profiles[0].presets[0], PresetRef::BuiltIn { id: old_id.clone() });
            assert!(!config.enabled);
        }
    }

    #[test]
    fn alias_equivalent_equipment_links_are_presented_as_one_and_removed_as_one_group() {
        let mut config = EqualizerConfig::default();
        let old = PresetRef::BuiltIn { id: "gentle_bass_v2".into() };
        let current = PresetRef::BuiltIn { id: "style_bass_v1".into() };
        config.link_equipment(None, "Headphones", old.clone()).unwrap();
        let equipment_id = config.equipment_profiles[0].id.clone();
        config.add_equipment_preset(&equipment_id, current.clone(), false).unwrap();
        assert_eq!(config.equipment_profiles[0].presets, vec![old.clone()]);

        // Existing files can contain both references; read and validation preserve both.
        config.equipment_profiles[0].presets.push(current.clone());
        config.equipment_profiles[0].preferred_preset = Some(old.clone());
        config.validate().unwrap();
        let saved = config.clone();
        assert_eq!(config.equipment_profiles[0].presets.len(), 2);
        assert!(equivalent_preset_ref(&old, &current));
        assert_eq!(config.equipment_profiles[0].presets, saved.equipment_profiles[0].presets);

        config.remove_equipment_preset(&equipment_id, &current).unwrap();
        assert!(config.equipment_profiles[0].presets.is_empty());
        assert_eq!(config.equipment_profiles[0].preferred_preset, None);
    }

    #[test]
    fn canonical_styles_keep_ids_and_personal_copies_and_refresh_does_not_change_preferences() {
        let reference = PresetRef::BuiltIn { id: "style_rock_v2".into() };
        let mut config = EqualizerConfig::default();
        config.set_active_preset(reference.clone()).unwrap();
        config.link_equipment(None, "Fixture headphones", reference.clone()).unwrap();
        let mut personal = config.create_user_preset("Rock", Some(&reference)).unwrap();
        personal.bands[0].gain_db = -7.25;
        config.update_user_preset(&personal.id, personal.clone()).unwrap();
        let old_user_copy = config.preset(&PresetRef::User { id: personal.id.clone() }).unwrap();
        let old_equipment_links = config.equipment_profiles.clone();
        let old_bytes = serde_json::to_vec(&config).unwrap();

        let canonical = config.preset(&reference).unwrap();
        assert_eq!(canonical.id, "style_rock_v2");
        assert_eq!(canonical.name, "Rock");
        assert_eq!(config.active_preset, reference);
        assert!(!config.enabled);
        assert!(catalog_built_ins(&config).iter().any(|preset| preset.id == "style_rock_v2"));
        assert_eq!(config.preset(&PresetRef::User { id: personal.id.clone() }).unwrap(), old_user_copy);
        assert_eq!(config.equipment_profiles, old_equipment_links);
        assert_eq!(serde_json::to_vec(&config).unwrap(), old_bytes);
        config.validate().unwrap();
    }

    #[test]
    fn catalog_grouping_covers_each_builtin_once_and_personal_copy_export_is_unchanged() {
        let presets = built_in_presets();
        let config = EqualizerConfig::default();
        let grouped: Vec<_> = builtin_groups(&config).into_iter().flat_map(|group| group.preset_ids).collect();
        let unique: HashSet<_> = grouped.iter().cloned().collect();
        assert_eq!(grouped.len(), presets.len());
        assert_eq!(unique.len(), presets.len());
        for preset in presets {
            let text = crate::equalizer_portable::export(&preset).unwrap();
            let imported = crate::equalizer_portable::inspect(&text).unwrap();
            assert_eq!(imported.preamp_db, preset.preamp_db);
            assert_eq!(
                imported.bands.iter().map(|band| (band.enabled, band.filter_type, band.frequency_hz, band.gain_db, band.q)).collect::<Vec<_>>(),
                preset.bands.iter().map(|band| (band.enabled, band.filter_type, band.frequency_hz, band.gain_db, band.q)).collect::<Vec<_>>(),
            );
            let mut config = EqualizerConfig::default();
            let user = config.create_user_preset("Personal copy", Some(&PresetRef::BuiltIn { id:preset.id.clone() })).unwrap();
            config.link_equipment(None, "Test DAC", PresetRef::User { id:user.id.clone() }).unwrap();
            config.set_active_preset(PresetRef::User { id:user.id }).unwrap();
            assert!(!config.enabled);
        }
    }

    #[test]
    fn final_curves_meet_rigorous_headroom_and_remain_tonally_distinct() {
        let presets = built_in_presets();
        let frequencies = log_grid();
        let curves: Vec<_> = presets.iter().map(|preset| frequencies.iter().map(|frequency| response_db(preset,48_000,*frequency)).collect::<Vec<_>>()).collect();
        let normalized: Vec<_> = curves.iter().map(|curve| centered(curve)).collect();
        let flat_index = presets.iter().position(|preset| preset.id == FLAT_ID).unwrap();
        assert!(curves[flat_index].iter().all(|response| response.abs() < 1e-12));

        for preset in &presets {
            validate_v1(preset).unwrap();
            assert_eq!(preset.preamp_db, 0.0, "{} requests zero preamp", preset.id);
            let protection = crate::shared_dsp::safety::assess(preset,48_000).unwrap();
            assert!(protection.effective_preamp_db >= -5.0-1e-9, "{} is {:.2} dB", preset.id, protection.effective_preamp_db);
            assert_eq!(protection.resampler_bound_db, 0.0);
            assert!(protection.effective_preamp_db + protection.filter_bound_db <= protection.ceiling_db+1e-9);
            for band in preset.bands.iter().filter(|band| band.enabled) {
                let [b0,b1,b2,a1,a2]=crate::shared_dsp::safety::coefficients(band,48_000);
                assert!([b0,b1,b2,a1,a2].iter().all(|value| value.is_finite()));
                let discriminant=a1*a1-4.0*a2;
                let radius=if discriminant<0.0{a2.sqrt()}else{let root=discriminant.sqrt();((-a1+root)/2.0).abs().max(((-a1-root)/2.0).abs())};
                assert!(radius<1.0,"unstable pole in {}",preset.id);
            }
            for rate in [44_100,48_000,96_000,192_000] {
                let rate_protection=crate::shared_dsp::safety::assess(preset,rate).unwrap();
                assert!(rate_protection.effective_preamp_db+rate_protection.filter_bound_db+rate_protection.resampler_bound_db<=rate_protection.ceiling_db+1e-9);
                for band in preset.bands.iter().filter(|band|band.enabled) {
                    let [b0,b1,b2,a1,a2]=crate::shared_dsp::safety::coefficients(band,rate);
                    assert!([b0,b1,b2,a1,a2].iter().all(|value|value.is_finite()));
                }
            }
        }

        let mut minimum_distance=f64::INFINITY;
        for left in 0..presets.len() {
            for right in 0..left {
                let (mean_abs,max_abs)=distance(&normalized[left],&normalized[right]);
                minimum_distance=minimum_distance.min(mean_abs);
                let pair = [presets[left].id.as_str(),presets[right].id.as_str()];
                let minimum_mean_distance = if pair.contains(&"mood_relaxing_v2") && pair.contains(&"smooth_v2") {
                    0.05 // The restored historical Relaxing shape is close to Smooth.
                } else { 0.20 };
                assert!(mean_abs>minimum_mean_distance,"{} and {} have near-identical normalized curves ({mean_abs:.3} dB)",presets[left].id,presets[right].id);
                let minimum_peak_distance = if pair.contains(&"mood_balanced_v2") && pair.contains(&"flat") {
                    0.50 // The restored historical Balanced curve is intentionally subtle.
                } else if pair.contains(&"mood_relaxing_v2") && pair.contains(&"smooth_v2") {
                    0.20 // Their historical and current curves are intentionally similar.
                } else { 0.60 };
                assert!(max_abs>minimum_peak_distance,"{} and {} lack any clear band separation ({max_abs:.3} dB)",presets[left].id,presets[right].id);
            }
        }
        assert!(minimum_distance>0.05);
        for (left,right,minimum) in [
            ("style_rock_v2","style_metal_v1",0.30),
            ("style_bass_v1","style_deep_bass_v1",0.40),
            ("style_jazz_v2","style_acoustic_v2",0.30),
            ("style_pop_v2","style_electronic_v2",0.30),
            ("voices_v2","style_clear_v1",0.60),
            ("smooth_v2","flat",0.40),
        ] {
            let i=presets.iter().position(|preset|preset.id==left).unwrap();
            let j=presets.iter().position(|preset|preset.id==right).unwrap();
            let(mean,_)=distance(&normalized[i],&normalized[j]);
            assert!(mean>=minimum,"{left} and {right} should retain separate signatures; got {mean:.3} dB");
        }
    }
}

pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_CHARS
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

fn valid_external_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_.:-".contains(&byte))
}

fn normalized_name(name: &str) -> Result<String, EqError> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > MAX_NAME_CHARS
        || trimmed.chars().any(char::is_control)
    {
        return Err(EqError::InvalidPresetName);
    }
    Ok(trimmed.to_owned())
}

pub(crate) fn validate_preset(preset: &EqPreset) -> Result<(), EqError> {
    if !valid_id(&preset.id) {
        return Err(EqError::InvalidPresetId);
    }
    if normalized_name(&preset.name)? != preset.name {
        return Err(EqError::InvalidPresetName);
    }
    if !preset.preamp_db.is_finite() || !(MIN_PREAMP_DB..=MAX_PREAMP_DB).contains(&preset.preamp_db)
    {
        return Err(EqError::InvalidPreamp);
    }
    if preset.bands.is_empty() || preset.bands.len() > MAX_BANDS {
        return Err(EqError::InvalidBandCount);
    }
    let mut band_ids = HashSet::new();
    for band in &preset.bands {
        if !valid_id(&band.id) {
            return Err(EqError::InvalidBandId);
        }
        if !band_ids.insert(&band.id) {
            return Err(EqError::DuplicateBandId);
        }
        if !band.frequency_hz.is_finite()
            || !(MIN_FREQUENCY_HZ..=MAX_FREQUENCY_HZ).contains(&band.frequency_hz)
        {
            return Err(EqError::InvalidFrequency);
        }
        if !band.gain_db.is_finite() || !(MIN_GAIN_DB..=MAX_GAIN_DB).contains(&band.gain_db) {
            return Err(EqError::InvalidGain);
        }
        if !band.q.is_finite() || !(MIN_Q..=MAX_Q).contains(&band.q) {
            return Err(EqError::InvalidQ);
        }
    }
    Ok(())
}

pub(crate) fn validate_v1(preset: &EqPreset) -> Result<(), EqError> {
    validate_preset(preset)?;
    if preset.bands.len() != 10 {
        return Err(EqError::InvalidBandCount);
    }
    Ok(())
}

fn new_preset_id() -> Result<String, EqError> {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| EqError::IdGenerationFailed)?
        .as_millis();
    let sequence = NEXT_PRESET_ID.fetch_add(1, Ordering::Relaxed);
    Ok(format!(
        "eqp_{millis:x}_{:x}_{sequence:x}",
        std::process::id()
    ))
}

impl EqualizerConfig {
    pub fn validate(&self) -> Result<(), EqError> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(EqError::UnsupportedSchemaVersion(self.schema_version));
        }
        if self.user_presets.len() > MAX_USER_PRESETS {
            return Err(EqError::TooManyPresets);
        }
        let (mut ids, mut names) = (HashSet::new(), HashSet::new());
        for preset in &self.user_presets {
            validate_preset(preset)?;
            if !ids.insert(&preset.id) {
                return Err(EqError::DuplicatePresetId);
            }
            if !names.insert(preset.name.to_lowercase()) {
                return Err(EqError::DuplicatePresetName);
            }
        }
        if self.equipment_profiles.len() > 32 { return Err(EqError::InvalidEquipment); }
        let (mut equipment_ids, mut equipment_names) = (HashSet::new(), HashSet::new());
        let mut total_associations = 0usize;
        for e in &self.equipment_profiles {
            if !valid_id(&e.id) || normalized_name(&e.name)? != e.name ||
                !equipment_ids.insert(&e.id) || !equipment_names.insert(e.name.to_lowercase()) {
                return Err(EqError::InvalidEquipment);
            }
            if e.manufacturer.as_deref().is_some_and(|name| normalized_name(name).as_deref() != Ok(name))
                || e.opra_vendor_id.as_deref().is_some_and(|id| !valid_external_id(id))
                || e.opra_product_id.as_deref().is_some_and(|id| !valid_external_id(id))
                || e.category != EquipmentCategory::Headphones && (e.opra_vendor_id.is_some() || e.opra_product_id.is_some())
            {
                return Err(EqError::InvalidEquipment);
            }
            if e.presets.len() > MAX_USER_PRESETS || e.presets.iter().collect::<HashSet<_>>().len() != e.presets.len() {
                return Err(EqError::InvalidEquipment);
            }
            total_associations = total_associations.saturating_add(e.presets.len());
            if total_associations > 256 { return Err(EqError::TooManyEquipmentPresets); }
            for reference in &e.presets { self.preset(reference)?; }
            if let Some(preferred) = &e.preferred_preset {
                if !e.presets.contains(preferred) { return Err(EqError::InvalidEquipment); }
            }
        }
        match &self.active_preset {
            PresetRef::BuiltIn { id } if builtin_preset(id).is_some() => Ok(()),
            PresetRef::BuiltIn { .. } => Err(EqError::UnknownBuiltinPreset),
            PresetRef::User { id } if !valid_id(id) || !ids.contains(id) => {
                Err(EqError::MissingActivePreset)
            }
            PresetRef::User { .. } => Ok(()),
        }
    }

    #[cfg(test)]
    pub fn list_presets(&self) -> Vec<(PresetRef, EqPreset)> {
        std::iter::once((PresetRef::flat(), flat_preset()))
            .chain(self.user_presets.iter().cloned().map(|preset| {
                (
                    PresetRef::User {
                        id: preset.id.clone(),
                    },
                    preset,
                )
            }))
            .collect()
    }

    pub fn preset(&self, reference: &PresetRef) -> Result<EqPreset, EqError> {
        match reference {
            PresetRef::BuiltIn { id } => builtin_preset(id).ok_or(EqError::UnknownBuiltinPreset),
            PresetRef::User { id } => self
                .user_presets
                .iter()
                .find(|preset| &preset.id == id)
                .cloned()
                .ok_or(EqError::UserPresetMissing),
        }
    }

    #[cfg(test)]
    pub fn active(&self) -> Result<EqPreset, EqError> {
        self.preset(&self.active_preset)
    }

    fn edit<T>(
        &mut self,
        change: impl FnOnce(&mut Self) -> Result<T, EqError>,
    ) -> Result<T, EqError> {
        let mut candidate = self.clone();
        let result = change(&mut candidate)?;
        candidate.validate()?;
        *self = candidate;
        Ok(result)
    }

    pub fn set_enabled(&mut self, enabled: bool) -> Result<(), EqError> {
        self.edit(|config| {
            config.enabled = enabled;
            Ok(())
        })
    }

    pub fn set_active_preset(&mut self, reference: PresetRef) -> Result<(), EqError> {
        self.edit(|config| {
            config.active_preset = reference;
            Ok(())
        })
    }

    pub fn create_user_preset(
        &mut self,
        name: &str,
        source: Option<&PresetRef>,
    ) -> Result<EqPreset, EqError> {
        let name = normalized_name(name)?;
        let source = self.preset(source.unwrap_or(&PresetRef::flat()))?;
        let mut preset = source;
        preset.id = new_preset_id()?;
        while self
            .user_presets
            .iter()
            .any(|existing| existing.id == preset.id)
        {
            preset.id = new_preset_id()?;
        }
        preset.name = name;
        self.edit(|config| {
            config.user_presets.push(preset.clone());
            Ok(preset)
        })
    }

    pub fn rename_user_preset(&mut self, id: &str, name: &str) -> Result<(), EqError> {
        let name = normalized_name(name)?;
        self.edit(|config| {
            let preset = config
                .user_presets
                .iter_mut()
                .find(|preset| preset.id == id)
                .ok_or(EqError::UserPresetMissing)?;
            preset.name = name;
            Ok(())
        })
    }

    pub fn update_user_preset(&mut self, id: &str, updated: EqPreset) -> Result<(), EqError> {
        if updated.id != id {
            return Err(EqError::InvalidPresetId);
        }
        self.edit(|config| {
            let preset = config
                .user_presets
                .iter_mut()
                .find(|preset| preset.id == id)
                .ok_or(EqError::UserPresetMissing)?;
            *preset = updated;
            Ok(())
        })
    }

    #[cfg(test)]
    pub fn duplicate_preset(
        &mut self,
        source: &PresetRef,
        name: &str,
    ) -> Result<EqPreset, EqError> {
        self.create_user_preset(name, Some(source))
    }

    /// Adds or updates a user-managed device label. This never changes the active preset or DSP.
    pub fn add_equipment(
        &mut self,
        id: Option<String>,
        name: &str,
        category: EquipmentCategory,
        manufacturer: Option<String>,
        opra_vendor_id: Option<String>,
        opra_product_id: Option<String>,
    ) -> Result<String, EqError> {
        let name = normalized_name(name)?;
        if category != EquipmentCategory::Headphones
            && (opra_vendor_id.is_some() || opra_product_id.is_some()
                || id.as_ref().and_then(|id| self.equipment_profiles.iter().find(|item| &item.id == id))
                    .is_some_and(|item| item.opra_vendor_id.is_some() || item.opra_product_id.is_some()))
        {
            return Err(EqError::InvalidEquipment);
        }
        let update_existing = id.is_some();
        let id = match id { Some(id) => id, None => new_preset_id()? };
        self.edit(|config| {
            if let Some(existing) = config.equipment_profiles.iter_mut().find(|e| e.id == id) {
                existing.name = name;
                existing.category = category;
                if manufacturer.is_some() { existing.manufacturer = manufacturer; }
                if opra_vendor_id.is_some() { existing.opra_vendor_id = opra_vendor_id; }
                if opra_product_id.is_some() { existing.opra_product_id = opra_product_id; }
            } else {
                if update_existing { return Err(EqError::InvalidEquipment); }
                config.equipment_profiles.push(EquipmentProfile {
                    id: id.clone(), name, category, manufacturer, opra_vendor_id, opra_product_id,
                    presets: Vec::new(), preferred_preset: None,
                });
            }
            Ok(id.clone())
        })
    }

    /// Compatibility entry point for the former one-preset association operation.
    pub fn link_equipment(&mut self, id: Option<String>, name: &str, preset: PresetRef) -> Result<(), EqError> {
        self.preset(&preset)?;
        let name = normalized_name(name)?;
        let supplied_id = id.is_some();
        let id = match id { Some(id) => id, None => new_preset_id()? };
        self.edit(|config| {
            if let Some(equipment) = config.equipment_profiles.iter_mut().find(|item| item.id == id) {
                equipment.name = name;
                if !equipment.presets.iter().any(|item| equivalent_preset_ref(item, &preset)) {
                    if equipment.presets.len() >= MAX_USER_PRESETS { return Err(EqError::TooManyEquipmentPresets); }
                    equipment.presets.push(preset.clone());
                }
                equipment.preferred_preset = Some(preset);
            } else {
                if supplied_id { return Err(EqError::InvalidEquipment); }
                config.equipment_profiles.push(EquipmentProfile {
                    id, name, category: EquipmentCategory::Headphones, manufacturer: None, opra_vendor_id: None, opra_product_id: None,
                    presets: vec![preset.clone()], preferred_preset: Some(preset),
                });
            }
            Ok(())
        })
    }

    pub fn add_equipment_preset(&mut self, id: &str, reference: PresetRef, preferred: bool) -> Result<(), EqError> {
        self.edit(|config| {
            config.preset(&reference)?;
            let equipment = config.equipment_profiles.iter_mut().find(|e| e.id == id).ok_or(EqError::InvalidEquipment)?;
            if !equipment.presets.iter().any(|item| equivalent_preset_ref(item, &reference)) {
                if equipment.presets.len() >= MAX_USER_PRESETS { return Err(EqError::TooManyEquipmentPresets); }
                equipment.presets.push(reference.clone());
            }
            if preferred || equipment.preferred_preset.is_none() { equipment.preferred_preset = Some(reference); }
            Ok(())
        })
    }

    pub fn remove_equipment_preset(&mut self, id: &str, reference: &PresetRef) -> Result<(), EqError> {
        self.edit(|config| {
            let equipment = config.equipment_profiles.iter_mut().find(|e| e.id == id).ok_or(EqError::InvalidEquipment)?;
            let had_match = equipment.presets.iter().any(|item| equivalent_preset_ref(item, reference));
            if !had_match { return Err(EqError::EquipmentPresetMissing); }
            equipment.presets.retain(|item| !equivalent_preset_ref(item, reference));
            if equipment.preferred_preset.as_ref().is_some_and(|item| equivalent_preset_ref(item, reference)) {
                equipment.preferred_preset = equipment.presets.first().cloned();
            }
            Ok(())
        })
    }

    pub fn set_preferred_equipment_preset(&mut self, id: &str, reference: Option<PresetRef>) -> Result<(), EqError> {
        self.edit(|config| {
            let equipment = config.equipment_profiles.iter_mut().find(|e| e.id == id).ok_or(EqError::InvalidEquipment)?;
            if reference.as_ref().is_some_and(|item| !equipment.presets.iter().any(|preset| equivalent_preset_ref(preset,item))) { return Err(EqError::EquipmentPresetMissing); }
            equipment.preferred_preset = reference;
            Ok(())
        })
    }
    pub fn unlink_equipment(&mut self, id: &str) -> Result<(), EqError> {
        self.edit(|config| {
            let index = config.equipment_profiles.iter().position(|e|e.id == id).ok_or(EqError::InvalidEquipment)?;
            config.equipment_profiles.remove(index); Ok(())
        })
    }

    pub fn delete_preset(&mut self, reference: &PresetRef) -> Result<(), EqError> {
        let id = match reference {
            PresetRef::BuiltIn { .. } => return Err(EqError::BuiltinReadOnly),
            PresetRef::User { id } => id,
        };
        self.edit(|config| {
            if config.equipment_profiles.iter().any(|e| e.presets.contains(reference)) { return Err(EqError::PresetInUse); }
            let index = config
                .user_presets
                .iter()
                .position(|preset| &preset.id == id)
                .ok_or(EqError::UserPresetMissing)?;
            config.user_presets.remove(index);
            if config.active_preset == *reference {
                config.active_preset = PresetRef::flat();
            }
            Ok(())
        })
    }
}

pub struct EqualizerStore {
    path: PathBuf,
}

impl Default for EqualizerStore {
    fn default() -> Self {
        Self::new(crate::persistence::sonante_config_dir().join(FILE_NAME))
    }
}

impl EqualizerStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn load(&self) -> Result<EqualizerConfig, EqError> {
        crate::persistence::prepare_private_file_for_load(&self.path, FILE_NAME)
            .map_err(EqError::ReadFailed)?;
        let mut file = match File::open(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Ok(EqualizerConfig::default())
            }
            Err(error) => return Err(EqError::ReadFailed(error.to_string())),
        };
        let mut bytes = Vec::new();
        file.by_ref()
            .take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| EqError::ReadFailed(error.to_string()))?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(EqError::FileTooLarge);
        }
        let config: EqualizerConfig =
            serde_json::from_slice(&bytes).map_err(|_| EqError::InvalidJson)?;
        let config = migrate_config(config)?;
        config.validate()?;
        for p in &config.user_presets {
            validate_v1(p)?;
        }
        Ok(config)
    }

    pub fn save(&self, config: &EqualizerConfig) -> Result<(), EqError> {
        config.validate()?;
        for p in &config.user_presets {
            validate_v1(p)?;
        }
        // A present invalid file is evidence to preserve, never a default to replace.
        self.load()
            .map_err(|error| EqError::UnsafeOverwrite(Box::new(error)))?;
        let bytes = serde_json::to_vec_pretty(config)
            .map_err(|_| EqError::WriteFailed("encode equalizer.json".into()))?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(EqError::FileTooLarge);
        }
        crate::persistence::atomic_write_private(&self.path, &bytes, FILE_NAME)
            .map_err(EqError::WriteFailed)
    }

    pub(crate) fn portable_user_presets(&self) -> Result<Vec<u8>, EqError> {
        let config = self.load()?;
        serde_json::to_vec(&config.user_presets)
            .map_err(|_| EqError::WriteFailed("encode portable presets".into()))
    }

    pub(crate) fn restore_portable_user_presets(&self, bytes: &[u8]) -> Result<(), EqError> {
        let mut presets=Self::validate_portable_user_presets(bytes)?;
        let mut config = self.load()?;
        let ids: std::collections::HashSet<_> = presets.iter().map(|p| p.id.as_str()).collect();
        config.equipment_profiles.iter_mut().for_each(|equipment| {
            equipment.presets.retain(|reference| match reference { PresetRef::User { id } => ids.contains(id.as_str()), PresetRef::BuiltIn { .. } => true });
            if equipment.preferred_preset.as_ref().is_some_and(|reference| matches!(reference, PresetRef::User { id } if !ids.contains(id.as_str()))) {
                equipment.preferred_preset = None;
            }
        });
        if matches!(config.active_preset, PresetRef::User { ref id } if !ids.contains(id.as_str())) {
            config.active_preset = PresetRef::flat();
        }
        config.user_presets = std::mem::take(&mut presets);
        self.save(&config)
    }

    pub(crate) fn validate_portable_user_presets(bytes:&[u8])->Result<Vec<EqPreset>,EqError>{
        let presets:Vec<EqPreset>=serde_json::from_slice(bytes).map_err(|_|EqError::InvalidJson)?;
        if presets.len()>MAX_USER_PRESETS{return Err(EqError::TooManyPresets);}
        for preset in &presets { validate_v1(preset)?; }
        Ok(presets)
    }
}

/// Upgrade only the in-memory representation while loading. The next normal
/// successful save writes the current schema atomically; a read never rewrites user data.
fn migrate_config(mut config: EqualizerConfig) -> Result<EqualizerConfig, EqError> {
    match config.schema_version {
        1 | 2 => {
            let legacy_single_preset = config.schema_version == 1;
            for equipment in &mut config.equipment_profiles {
                if legacy_single_preset {
                    if let Some(legacy_preferred) = equipment.preferred_preset.clone() {
                        if !equipment.presets.contains(&legacy_preferred) {
                            equipment.presets.push(legacy_preferred);
                        }
                    }
                }
            }
            config.schema_version = SCHEMA_VERSION;
            Ok(config)
        }
        SCHEMA_VERSION => Ok(config),
        version => Err(EqError::UnsupportedSchemaVersion(version)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEST_ID: AtomicU64 = AtomicU64::new(0);

    struct TestStore {
        dir: PathBuf,
        store: EqualizerStore,
    }

    impl TestStore {
        fn new() -> Self {
            let id = NEXT_TEST_ID.fetch_add(1, Ordering::Relaxed);
            let dir =
                std::env::temp_dir().join(format!("sonante-equalizer-{}-{id}", std::process::id()));
            fs::create_dir(&dir).unwrap();
            let store = EqualizerStore::new(dir.join(FILE_NAME));
            Self { dir, store }
        }
    }

    impl Drop for TestStore {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    fn user(config: &mut EqualizerConfig, name: &str) -> EqPreset {
        config.create_user_preset(name, None).unwrap()
    }

    #[test]
    fn absent_file_defaults_disabled_with_flat_builtin_ten_bands() {
        let fixture = TestStore::new();
        let config = fixture.store.load().unwrap();
        assert_eq!(config, EqualizerConfig::default());
        assert!(!config.enabled);
        assert_eq!(config.active_preset, PresetRef::flat());
        assert!(config.user_presets.is_empty());
        let flat = config.active().unwrap();
        assert_eq!(flat.name, "Flat");
        assert_eq!(flat.bands.len(), 10);
        assert_eq!(
            flat.bands
                .iter()
                .map(|band| band.frequency_hz)
                .collect::<Vec<_>>(),
            vec![31.0, 63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0]
        );
        assert!(flat.bands.iter().all(|band| !band.enabled
            && band.filter_type == EqFilterType::Peak
            && band.gain_db == 0.0
            && band.q == 1.0));
        assert_eq!(flat.preamp_db, 0.0);
        assert!(!fixture.store.path.exists());
    }

    #[test]
    fn json_schema_is_explicit_and_builtin_is_not_copied() {
        let fixture = TestStore::new();
        fixture.store.save(&EqualizerConfig::default()).unwrap();
        let json: serde_json::Value =
            serde_json::from_slice(&fs::read(&fixture.store.path).unwrap()).unwrap();
        assert_eq!(json["schema_version"], 3);
        assert_eq!(
            json["active_preset"],
            serde_json::json!({"kind":"built_in","id":"flat"})
        );
        assert_eq!(json["user_presets"], serde_json::json!([]));
        let mut config = EqualizerConfig::default();
        let mut preset = user(&mut config, "Shelf");
        preset.bands[0].filter_type = EqFilterType::LowShelf;
        preset.bands[1].filter_type = EqFilterType::HighShelf;
        let id = preset.id.clone();
        config.update_user_preset(&id, preset).unwrap();
        let json = serde_json::to_value(&config).unwrap();
        assert_eq!(
            json["user_presets"][0]["bands"][0]["filter_type"],
            "low_shelf"
        );
        assert_eq!(
            json["user_presets"][0]["bands"][1]["filter_type"],
            "high_shelf"
        );
    }

    #[test]
    fn user_presets_roundtrip_and_band_order_is_preserved() {
        let fixture = TestStore::new();
        let mut config = EqualizerConfig::default();
        let first = user(&mut config, "Personal");
        let second = user(&mut config, "Headphones");
        let mut updated = first.clone();
        updated.bands.swap(0, 9);

        config
            .update_user_preset(&first.id, updated.clone())
            .unwrap();
        config
            .set_active_preset(PresetRef::User {
                id: second.id.clone(),
            })
            .unwrap();
        config.set_enabled(true).unwrap();
        fixture.store.save(&config).unwrap();
        assert_eq!(fixture.store.load().unwrap(), config);
        assert_eq!(
            fixture.store.load().unwrap().user_presets[0].bands,
            updated.bands
        );
        assert_eq!(config.list_presets().len(), 3);
    }

    #[test]
    fn schema_v1_equipment_association_migrates_in_memory_and_writes_v3_on_next_save() {
        let fixture = TestStore::new();
        let mut config = EqualizerConfig::default();
        let saved = user(&mut config, "Measured correction");
        let reference = PresetRef::User { id: saved.id.clone() };
        config.link_equipment(None, "Studio headphones", reference.clone()).unwrap();
        let mut legacy = serde_json::to_value(&config).unwrap();
        legacy["schema_version"] = serde_json::json!(1);
        let equipment = &mut legacy["equipment_profiles"][0];
        equipment["preset"] = equipment["preferred_preset"].clone();
        for key in ["preferred_preset", "presets", "manufacturer", "opra_vendor_id", "opra_product_id"] {
            equipment.as_object_mut().unwrap().remove(key);
        }
        fs::write(&fixture.store.path, serde_json::to_vec(&legacy).unwrap()).unwrap();

        let migrated = fixture.store.load().unwrap();
        assert_eq!(migrated.schema_version, 3);
        assert_eq!(migrated.equipment_profiles[0].category, EquipmentCategory::Headphones);
        assert_eq!(migrated.equipment_profiles[0].presets, vec![reference.clone()]);
        assert_eq!(migrated.equipment_profiles[0].preferred_preset, Some(reference));
        assert_eq!(migrated.user_presets[0], saved);
        assert_eq!(fs::read(&fixture.store.path).unwrap(), serde_json::to_vec(&legacy).unwrap(), "read migration must not rewrite the old file");

        fixture.store.save(&migrated).unwrap();
        let reopened = fixture.store.load().unwrap();
        assert_eq!(reopened, migrated);
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&fs::read(&fixture.store.path).unwrap()).unwrap()["schema_version"], 3);
    }

    #[test]
    fn schema_v2_equipment_migrates_to_headphones_without_rewriting_until_save() {
        let fixture = TestStore::new();
        let mut config = EqualizerConfig::default();
        let saved = user(&mut config, "Monitor correction");
        let reference = PresetRef::User { id: saved.id.clone() };
        config.link_equipment(None, "Legacy monitors", reference.clone()).unwrap();
        let mut legacy = serde_json::to_value(&config).unwrap();
        legacy["schema_version"] = serde_json::json!(2);
        let equipment = &mut legacy["equipment_profiles"][0];
        equipment.as_object_mut().unwrap().remove("category");
        fs::write(&fixture.store.path, serde_json::to_vec(&legacy).unwrap()).unwrap();

        let migrated = fixture.store.load().unwrap();
        assert_eq!(migrated.schema_version, 3);
        assert_eq!(migrated.equipment_profiles[0].category, EquipmentCategory::Headphones);
        assert_eq!(migrated.equipment_profiles[0].presets, vec![reference.clone()]);
        assert_eq!(migrated.equipment_profiles[0].preferred_preset, Some(reference));
        assert_eq!(migrated.user_presets, vec![saved]);
        assert_eq!(fs::read(&fixture.store.path).unwrap(), serde_json::to_vec(&legacy).unwrap());

        fixture.store.save(&migrated).unwrap();
        assert_eq!(fixture.store.load().unwrap(), migrated);
    }

    #[test]
    fn opra_identity_is_rejected_for_non_headphone_equipment() {
        let fixture = TestStore::new();
        let mut config = EqualizerConfig::default();
        assert_eq!(
            config.add_equipment(None, "Studio monitors", EquipmentCategory::Speakers, None, Some("vendor".into()), Some("product".into())),
            Err(EqError::InvalidEquipment)
        );
        config.add_equipment(None, "Studio monitors", EquipmentCategory::Speakers, Some("Maker".into()), None, None).unwrap();
        config.add_equipment(None, "Other device", EquipmentCategory::Other, None, None, None).unwrap();
        config.add_equipment(None, "Headphones", EquipmentCategory::Headphones, None, None, None).unwrap();
        config.validate().unwrap();
        fixture.store.save(&config).unwrap();
        let reopened = fixture.store.load().unwrap();
        assert_eq!(reopened.equipment_profiles.iter().map(|item| item.category).collect::<Vec<_>>(), vec![EquipmentCategory::Speakers, EquipmentCategory::Other, EquipmentCategory::Headphones]);
        assert!(reopened.equipment_profiles.iter().all(|item| item.opra_product_id.is_none()));
    }

    #[test]
    fn equipment_can_reference_multiple_shared_presets_and_removal_never_deletes_them() {
        let mut config = EqualizerConfig::default();
        let first = user(&mut config, "Warm");
        let second = user(&mut config, "Neutral");
        let id = config.add_equipment(None, "Planar headphones", EquipmentCategory::Headphones, Some("Maker".into()), Some("maker".into()), Some("maker::planar".into())).unwrap();
        let first_ref = PresetRef::User { id: first.id.clone() };
        let second_ref = PresetRef::User { id: second.id.clone() };
        config.add_equipment_preset(&id, first_ref.clone(), true).unwrap();
        config.add_equipment_preset(&id, second_ref.clone(), false).unwrap();
        assert_eq!(config.equipment_profiles[0].presets, vec![first_ref.clone(), second_ref.clone()]);
        assert_eq!(config.equipment_profiles[0].preferred_preset, Some(first_ref.clone()));
        assert_eq!(config.user_presets.len(), 2);
        assert!(!config.enabled);

        config.set_preferred_equipment_preset(&id, Some(second_ref.clone())).unwrap();
        config.remove_equipment_preset(&id, &second_ref).unwrap();
        assert_eq!(config.equipment_profiles[0].preferred_preset, Some(first_ref.clone()));
        assert_eq!(config.user_presets.len(), 2);
        assert_eq!(config.delete_preset(&first_ref), Err(EqError::PresetInUse));
        config.unlink_equipment(&id).unwrap();
        assert_eq!(config.user_presets.len(), 2, "removing equipment preserves shared presets");
    }

    #[test]
    fn all_builtins_are_readonly_generic_copies_and_never_enable_dsp() {
        let presets = built_in_presets();
        assert_eq!(presets.len(), 19);
        let mut config = EqualizerConfig::default();
        for p in presets {
            validate_v1(&p).unwrap();
            assert!(crate::shared_dsp::safety::assess(&p, 48000).is_ok());
            let reference = PresetRef::BuiltIn { id: p.id.clone() };
            config.set_active_preset(reference.clone()).unwrap();
            assert_eq!(config.preset(&reference).unwrap(), p);
            assert!(!config.enabled);
            assert_eq!(
                config.delete_preset(&reference),
                Err(EqError::BuiltinReadOnly)
            );
            let copy = config
                .create_user_preset(&format!("Copy {}", p.id), Some(&reference))
                .unwrap();
            assert_eq!(copy.bands, p.bands);
            assert_eq!(copy.preamp_db, p.preamp_db);
            assert_ne!(copy.id, p.id);
        }
    }

    #[test]
    fn numeric_bounds_are_inclusive_and_non_finite_values_are_rejected() {
        let mut config = EqualizerConfig::default();
        let preset = user(&mut config, "Numbers");
        let index = config
            .user_presets
            .iter()
            .position(|item| item.id == preset.id)
            .unwrap();
        let band = &mut config.user_presets[index].bands[0];
        band.frequency_hz = MIN_FREQUENCY_HZ;
        band.gain_db = MIN_GAIN_DB;
        band.q = MIN_Q;
        config.user_presets[index].preamp_db = MIN_PREAMP_DB;
        assert_eq!(config.validate(), Ok(()));
        let band = &mut config.user_presets[index].bands[0];
        band.frequency_hz = MAX_FREQUENCY_HZ;
        band.gain_db = MAX_GAIN_DB;
        band.q = MAX_Q;
        config.user_presets[index].preamp_db = MAX_PREAMP_DB;
        assert_eq!(config.validate(), Ok(()));
        for value in [19.99, 20_000.01, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            config.user_presets[index].bands[0].frequency_hz = value;
            assert_eq!(config.validate(), Err(EqError::InvalidFrequency));
        }
        config.user_presets[index].bands[0].frequency_hz = 1000.0;
        for value in [-16.0, -15.01, 15.01, 16.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            config.user_presets[index].bands[0].gain_db = value;
            assert_eq!(config.validate(), Err(EqError::InvalidGain));
        }
        config.user_presets[index].bands[0].gain_db = 0.0;
        for value in [
            0.0,
            0.099,
            30.001,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ] {
            config.user_presets[index].bands[0].q = value;
            assert_eq!(config.validate(), Err(EqError::InvalidQ));
        }
        config.user_presets[index].bands[0].q = 1.0;
        for value in [-24.01, 12.01, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            config.user_presets[index].preamp_db = value;
            assert_eq!(config.validate(), Err(EqError::InvalidPreamp));
        }
    }

    #[test]
    fn variable_band_count_and_duplicate_ids_are_validated() {
        let mut config = EqualizerConfig::default();
        let preset = user(&mut config, "Bands");
        let bands = &mut config.user_presets[0].bands;
        bands.clear();
        assert_eq!(config.validate(), Err(EqError::InvalidBandCount));
        config.user_presets[0].bands = preset.bands.clone();
        config.user_presets[0].bands.truncate(1);
        assert_eq!(config.validate(), Ok(()));
        let one = config.user_presets[0].bands[0].clone();
        for index in 1..MAX_BANDS {
            let mut band = one.clone();
            band.id = format!("band_{index}");
            config.user_presets[0].bands.push(band);
        }
        assert_eq!(config.validate(), Ok(()));
        config.user_presets[0].bands.push(one.clone());
        assert_eq!(config.validate(), Err(EqError::InvalidBandCount));
        config.user_presets[0].bands.pop();
        config.user_presets[0].bands[1].id = one.id.clone();
        assert_eq!(config.validate(), Err(EqError::DuplicateBandId));
        config.user_presets[0].bands[1].id.clear();
        assert_eq!(config.validate(), Err(EqError::InvalidBandId));
        config.user_presets[0].bands[1].id = "band_1".into();
        config.user_presets.push(config.user_presets[0].clone());
        assert_eq!(config.validate(), Err(EqError::DuplicatePresetId));
    }

    #[test]
    fn names_ids_references_and_preset_quota_are_validated() {
        let mut config = EqualizerConfig::default();
        let first = user(&mut config, "Rock");
        assert_eq!(
            config.create_user_preset(" rock ", None),
            Err(EqError::DuplicatePresetName)
        );
        assert_eq!(
            config.create_user_preset("ROCK", None),
            Err(EqError::DuplicatePresetName)
        );
        assert_eq!(
            config.create_user_preset(" ", None),
            Err(EqError::InvalidPresetName)
        );
        assert_eq!(
            config.create_user_preset(&"x".repeat(MAX_NAME_CHARS + 1), None),
            Err(EqError::InvalidPresetName)
        );
        let flat_named = user(&mut config, " Flat ");
        assert_eq!(flat_named.name, "Flat");
        assert_ne!(flat_named.id, FLAT_ID);
        config.user_presets[0].id.clear();
        assert_eq!(config.validate(), Err(EqError::InvalidPresetId));
        config.user_presets[0].id = first.id;
        config.active_preset = PresetRef::BuiltIn {
            id: "unknown".into(),
        };
        assert_eq!(config.validate(), Err(EqError::UnknownBuiltinPreset));
        config.active_preset = PresetRef::User {
            id: "missing".into(),
        };
        assert_eq!(config.validate(), Err(EqError::MissingActivePreset));
        config.active_preset = PresetRef::flat();
        for index in config.user_presets.len()..MAX_USER_PRESETS {
            let mut copy = flat_preset();
            copy.id = format!("user_{index}");
            copy.name = format!("User {index}");
            config.user_presets.push(copy);
        }
        assert_eq!(config.validate(), Ok(()));
        let mut excess = flat_preset();
        excess.id = "excess".into();
        excess.name = "Excess".into();
        config.user_presets.push(excess);
        assert_eq!(config.validate(), Err(EqError::TooManyPresets));
    }

    #[test]
    fn crud_is_transactional_and_builtins_are_read_only() {
        let mut config = EqualizerConfig::default();
        let first = config.create_user_preset(" First ", None).unwrap();
        assert_eq!(first.name, "First");
        config.rename_user_preset(&first.id, " Renamed ").unwrap();
        assert_eq!(config.user_presets[0].name, "Renamed");
        let mut updated = config.user_presets[0].clone();
        updated.bands[0].gain_db = -3.0;
        config
            .update_user_preset(&first.id, updated.clone())
            .unwrap();
        assert_eq!(config.user_presets[0], updated);
        let copy_flat = config
            .duplicate_preset(&PresetRef::flat(), "Flat copy")
            .unwrap();
        assert_ne!(copy_flat.id, FLAT_ID);
        let copy_user = config
            .duplicate_preset(
                &PresetRef::User {
                    id: first.id.clone(),
                },
                "User copy",
            )
            .unwrap();
        assert_ne!(copy_user.id, first.id);
        assert_eq!(copy_user.bands[0].gain_db, -3.0);
        assert_eq!(
            config.delete_preset(&PresetRef::flat()),
            Err(EqError::BuiltinReadOnly)
        );
        assert_eq!(
            config.rename_user_preset(FLAT_ID, "Changed"),
            Err(EqError::UserPresetMissing)
        );
        assert_eq!(
            config.update_user_preset(FLAT_ID, flat_preset()),
            Err(EqError::UserPresetMissing)
        );
        let before = config.clone();
        assert_eq!(
            config.set_active_preset(PresetRef::User {
                id: "missing".into()
            }),
            Err(EqError::MissingActivePreset)
        );
        assert_eq!(config, before);
        config
            .set_active_preset(PresetRef::User {
                id: first.id.clone(),
            })
            .unwrap();
        config.set_enabled(true).unwrap();
        config
            .delete_preset(&PresetRef::User { id: first.id })
            .unwrap();
        assert_eq!(config.active_preset, PresetRef::flat());
        assert!(config.enabled);
    }

    #[test]
    fn corrupt_and_future_schema_files_are_never_overwritten() {
        let fixture = TestStore::new();
        for (bytes, expected) in [
            (b"{bad json".to_vec(), EqError::InvalidJson),
            (br#"{"schema_version":999,"enabled":false,"active_preset":{"kind":"built_in","id":"flat"},"user_presets":[]}"#.to_vec(), EqError::UnsupportedSchemaVersion(999)),
        ] {
            fs::write(&fixture.store.path, &bytes).unwrap();
            assert_eq!(fixture.store.load(), Err(expected.clone()));
            assert_eq!(fixture.store.save(&EqualizerConfig::default()), Err(EqError::UnsafeOverwrite(Box::new(expected))));
            assert_eq!(fs::read(&fixture.store.path).unwrap(), bytes);
        }
    }

    #[test]
    fn dangling_reference_and_duplicate_names_on_disk_are_errors() {
        let fixture = TestStore::new();
        let mut config = EqualizerConfig::default();
        user(&mut config, "Rock");
        user(&mut config, "Jazz");
        config.user_presets[1].name = " rock ".into();
        fs::write(&fixture.store.path, serde_json::to_vec(&config).unwrap()).unwrap();
        assert_eq!(fixture.store.load(), Err(EqError::InvalidPresetName));
        config.user_presets[1].name = "ROCK".into();
        fs::write(&fixture.store.path, serde_json::to_vec(&config).unwrap()).unwrap();
        assert_eq!(fixture.store.load(), Err(EqError::DuplicatePresetName));
        config.user_presets[1].name = "Jazz".into();
        config.active_preset = PresetRef::User { id: "gone".into() };
        let invalid = serde_json::to_vec(&config).unwrap();
        fs::write(&fixture.store.path, &invalid).unwrap();
        assert_eq!(fixture.store.load(), Err(EqError::MissingActivePreset));
        assert_eq!(
            fixture.store.save(&EqualizerConfig::default()),
            Err(EqError::UnsafeOverwrite(Box::new(
                EqError::MissingActivePreset
            )))
        );
        assert_eq!(fs::read(&fixture.store.path).unwrap(), invalid);
    }

    #[test]
    fn true_absence_allows_atomic_private_initial_save_and_roundtrip() {
        let fixture = TestStore::new();
        let config = EqualizerConfig::default();
        fixture.store.save(&config).unwrap();
        assert_eq!(fixture.store.load().unwrap(), config);
        assert_eq!(fs::read_dir(&fixture.dir).unwrap().count(), 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&fixture.store.path)
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
            assert_eq!(
                fs::metadata(&fixture.dir).unwrap().permissions().mode() & 0o777,
                0o700
            );
        }
    }

    #[test]
    fn unknown_fields_are_rejected_and_size_is_bounded() {
        let fixture = TestStore::new();
        let mut json = serde_json::to_value(EqualizerConfig::default()).unwrap();
        json["future_optional"] = serde_json::json!(true);
        fs::write(&fixture.store.path, serde_json::to_vec(&json).unwrap()).unwrap();
        assert_eq!(fixture.store.load(), Err(EqError::InvalidJson));
        json.as_object_mut().unwrap().remove("future_optional");
        json["schema_version"] = serde_json::json!(4);
        fs::write(&fixture.store.path, serde_json::to_vec(&json).unwrap()).unwrap();
        assert_eq!(
            fixture.store.load(),
            Err(EqError::UnsupportedSchemaVersion(4))
        );
        fs::write(&fixture.store.path, vec![b' '; MAX_FILE_BYTES as usize + 1]).unwrap();
        assert_eq!(fixture.store.load(), Err(EqError::FileTooLarge));
    }
}
