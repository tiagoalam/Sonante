//! Explicit, paired LAN remote. No player polling or listening socket when off.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, VecDeque},
    net::Ipv4Addr,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex, RwLock,
    },
    thread,
    time::{Duration, Instant},
};
#[cfg(not(target_os = "linux"))]
use std::net::TcpListener;
pub(crate) type Guard = Arc<dyn Fn() -> bool + Send + Sync>;
// A device revocation and a native mutation have one ordering. Hold this
// only for the native commit, after provider I/O and admission to AudioState.
static EFFECT: Mutex<()> = Mutex::new(());
pub(crate) fn authorized_effect<T>(guard: &Guard, apply: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    let _permit = EFFECT.lock().map_err(|_| "REMOTE_BUSY")?;
    if !guard() { return Err("REMOTE_CHANGED".into()); }
    apply()
}
pub(crate) fn validate_provider_text(value: &serde_json::Value, secrets: &[&str]) -> Result<(), String> {
    match value {
        serde_json::Value::String(text) => {
            let decoded = urlencoding::decode(text).unwrap_or_else(|_| std::borrow::Cow::Borrowed(text));
            if secrets.iter().any(|s| !s.is_empty() && (text.contains(*s) || decoded.contains(*s))) {
                return Err("REMOTE_UNAVAILABLE".into());
            }
        }
        serde_json::Value::Array(items) => for item in items { validate_provider_text(item, secrets)?; },
        serde_json::Value::Object(fields) => for item in fields.values() { validate_provider_text(item, secrets)?; },
        _ => {}
    }
    Ok(())
}

pub(crate) fn opaque(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}
pub(crate) fn valid_track_selection(index: Option<usize>, track: Option<&str>) -> bool {
    match (index,track) {
        (None,None) => true,
        (Some(index),Some(track)) => index < 500 && opaque(track),
        _ => false,
    }
}
fn queue_revision(value: &str) -> bool {
    value.strip_prefix("q1:").is_some_and(opaque)
}
pub(crate) const DEFAULT_PORT: u16 = 8787;
/// Suggested to a new installation. One that already chose a port keeps the saved one.
/// The service is still off by default and a port collision fails closed.
pub(crate) const ISOLATED_PROFILE_DEFAULT_PORT: u16 = DEFAULT_PORT;
pub(crate) use crate::remote_access::LIFETIME as CLIENT_LIFETIME;
pub(crate) const DISCOVERY_PROTOCOL_VERSION: &str = "1";
fn unix_now() -> u64 { crate::remote_access::now().seconds }
pub(crate) fn random_id() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| "REMOTE_RANDOM")?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}
pub(crate) fn valid_id(value: &str) -> bool {
    value.len() == 32
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}
fn migrated_client_id(token_hash: &str) -> String {
    let digest = Sha256::digest(format!("sonante-remote-device-v1:{token_hash}").as_bytes());
    digest[..16].iter().map(|byte| format!("{byte:02x}")).collect()
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Preferences {
    pub enabled: bool,
    pub port: u16,
    #[serde(default)]
    pub instance_id: Option<String>,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            enabled: false,
            port: DEFAULT_PORT,
            instance_id: None,
        }
    }
}
#[derive(Clone, Default, Serialize)]
pub(crate) struct Snapshot {
    pub schema: u8,
    pub available: bool,
    pub state: String,
    pub elapsed: f64,
    pub duration: f64,
    pub media: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub source: String,
    pub audio_format: String,
    pub index: Option<usize>,
    pub volume: u32,
    pub muted: bool,
    pub volume_writable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shared_mute_context: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub playback_error: Option<crate::audio::PlaybackDiagnostic>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub playback_options: Option<crate::playback_options::PlaybackOptions>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_transport: Option<crate::signal_processing::OutputTransport>,
    /// The track is still opening; `elapsed` is where it will play from.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub opening: bool,
    /// How far `elapsed` runs ahead of the sound, and how old this observation of it is.
    /// The phone takes both into account for the lyric line only.
    #[serde(skip_serializing_if = "is_zero")]
    pub sound_delay_ms: u32,
    #[serde(skip_serializing_if = "is_zero")]
    pub age_ms: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notice: Option<crate::playback_notice::PlaybackNotice>,
}
fn is_zero(value: &u32) -> bool { *value == 0 }
/// An older observation of the player is no longer taken as its state.
const SNAPSHOT_LIFE: Duration = Duration::from_secs(6);
#[derive(Serialize)]
pub(crate) struct QueueTrack {
    pub occurrence: String,
    pub index: usize,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: Option<f64>,
    pub artwork: Option<String>,
}
#[derive(Serialize)]
pub(crate) struct QueuePage {
    pub revision: String,
    pub total: usize,
    pub offset: usize,
    pub tracks: Vec<QueueTrack>,
    pub protected_index: Option<usize>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ScreenLayout { Cover, Vu, Spectrum, Technical, Lyrics }

/// The meters and spectrum drawings of the Appliance screen (`src/utils/instrumentModels.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum InstrumentModel {
    VuAmber, VuBlue, VuRadial, VuStudioSilver, VuBroadcastGreen,
    SpectrumNeon, SpectrumSegmented, SpectrumContour, SpectrumOrbit,
}

impl InstrumentModel {
    pub(crate) fn layout(self) -> ScreenLayout {
        match self {
            Self::VuAmber | Self::VuBlue | Self::VuRadial | Self::VuStudioSilver | Self::VuBroadcastGreen => ScreenLayout::Vu,
            Self::SpectrumNeon | Self::SpectrumSegmented | Self::SpectrumContour | Self::SpectrumOrbit => ScreenLayout::Spectrum,
        }
    }
}

#[derive(Clone, Serialize)]
pub(crate) struct Screen {
    pub layout: Option<ScreenLayout>,
    pub confirmation: Option<String>,
    pub revision: String,
    /// The drawing each view uses, also while another view is open.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vu: Option<InstrumentModel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spectrum: Option<InstrumentModel>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum EquipmentPresetEdit {
    Add,
    Remove,
    Prefer,
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MusicFolderOperation { Use, Remove }

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Command {
    AudioEqualizer { revision: String },
    /// Back to the headphone adjustment that a preset took out of use.
    AudioHeadphone { revision: String },
    AudioApplyPreset { revision: String },
    AudioApplyDraft { revision: String, preset: crate::equalizer::EqPreset },
    AudioCompare {
        revision: String,
        side: crate::shared_dsp::comparison::Action,
        token: Option<String>,
    },
    AudioEquipmentPreset {
        revision: String,
        id: String,
        edit: EquipmentPresetEdit,
        reference: Option<crate::equalizer::PresetRef>,
    },
    AudioPreset { revision: String, reference: crate::equalizer::PresetRef },
    AudioPresetCreate { revision: String, name: String, source: Option<crate::equalizer::PresetRef>, preset: crate::equalizer::EqPreset },
    AudioPresetUpdate { revision: String, id: String, preset: crate::equalizer::EqPreset },
    ScreenLayout {
        layout: ScreenLayout,
        revision: String,
        intent: String,
        /// Also choose the drawing of that view; an older phone page never sends it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<InstrumentModel>,
    },
    Play { media: String },
    Pause { media: String },
    Next { media: String },
    Previous { media: String },
    Seek { media: String, seconds: f64 },
    Volume { value: u32 },
    SharedMute { muted: bool, context: String },
    QueuePlay { index: usize, revision: String },
    QueueRemove { occurrence: String, revision: String },
    /// Asked again on the phone first. `revision` is the queue the person was looking at.
    QueueClear { revision: String },
    QueueNext { occurrence: String, revision: String },
    QueueMove { occurrence: String, target: String, revision: String },
    QueueAdd { album: String, track: Option<String>, index: Option<usize>, placement: crate::audio::QueueInsertPlacement, revision: String },
    ToggleRandom { expected: crate::playback_options::PlaybackOptions },
    CycleRepeat { expected: crate::playback_options::PlaybackOptions },
    /// `minutes: null` cancels. `revision` is the timer on the phone.
    SleepTimer { minutes: Option<u32>, #[serde(default)] until: Option<crate::stop_after::Scope>, revision: u64 },
    /// Restarts the audio engine of Sonante, while the state says that the audio needs it.
    AudioRetry {},
    /// Asked again on the phone first. `key` comes from the state; the phone never sends a path.
    MusicFolder { key: String, operation: MusicFolderOperation },
    /// Sent only after the warning was accepted on the phone. `device` is the
    /// opaque key from the output state; `revision` is what the person saw.
    Output { target: crate::remote_output::Target, device: Option<String>, revision: String },
    /// `ticket` comes from the state and is good for one command.
    Power { operation: crate::remote_power::Action, ticket: String },
}
impl Command {
    pub(crate) fn valid(&self) -> bool {
        let media = |v: &str| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit());
        let valid_reference = |reference: &crate::equalizer::PresetRef| match reference {
            crate::equalizer::PresetRef::BuiltIn { id } | crate::equalizer::PresetRef::User { id } => crate::equalizer::valid_id(id),
        };
        match self {
            Self::Play { media: m }
            | Self::Pause { media: m }
            | Self::Next { media: m }
            | Self::Previous { media: m } => media(m),
            Self::Seek { media: m, seconds } => {
                media(m) && seconds.is_finite() && (0.0..=86400.0).contains(seconds)
            }
            Self::AudioEqualizer { revision } | Self::AudioHeadphone { revision } | Self::AudioApplyPreset { revision } => media(revision),
            Self::AudioApplyDraft { revision, preset } =>
                media(revision) && crate::equalizer::validate_v1(preset).is_ok(),
            Self::AudioCompare { revision, side, token } => {
                let valid_token = token.as_deref().is_some_and(|token| {
                    token.len() <= 45 && token.strip_prefix("cmp_")
                        .and_then(|parts| parts.split_once('_'))
                        .is_some_and(|(session, comparison)| {
                            [session, comparison].iter().all(|part| {
                                !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit())
                            })
                        })
                });
                media(revision) && (valid_token
                    || (*side == crate::shared_dsp::comparison::Action::Reference && token.is_none()))
            }
            Self::AudioEquipmentPreset { revision, id, edit, reference } =>
                media(revision) && crate::equalizer::valid_id(id) && match edit {
                    EquipmentPresetEdit::Add | EquipmentPresetEdit::Remove =>
                        reference.as_ref().is_some_and(valid_reference),
                    EquipmentPresetEdit::Prefer => reference.as_ref().is_none_or(valid_reference),
                },
            Self::AudioPreset { revision, reference } => media(revision) && valid_reference(reference),
            Self::AudioPresetCreate { revision, name, source, preset } => {
                media(revision)
                    && !name.trim().is_empty()
                    && name.trim() == name
                    && name.chars().count() <= 80
                    && !name.chars().any(char::is_control)
                    && source.as_ref().is_none_or(valid_reference)
                    && crate::equalizer::validate_v1(preset).is_ok()
            }
            Self::AudioPresetUpdate { revision, id, preset } => {
                media(revision) && crate::equalizer::valid_id(id) && preset.id == *id
                    && crate::equalizer::validate_v1(preset).is_ok()
            }
            Self::ScreenLayout { layout, revision, intent, model } => valid_screen_revision(revision) && valid_screen_revision(intent)
                && model.is_none_or(|model| model.layout() == *layout),
            Self::Volume { value } => *value <= 100,
            Self::SharedMute { context, .. } => opaque(context),
            Self::QueueRemove { occurrence, revision } | Self::QueueNext { occurrence, revision } =>
                opaque(occurrence) && queue_revision(revision),
            Self::QueueClear { revision } => queue_revision(revision),
            Self::QueueMove { occurrence, target, revision } =>
                opaque(occurrence) && opaque(target) && occurrence != target && queue_revision(revision),
            Self::QueueAdd { album, track, index, revision, .. } =>
                opaque(album) && valid_track_selection(*index, track.as_deref()) && queue_revision(revision),
            Self::ToggleRandom { .. } | Self::CycleRepeat { .. } | Self::AudioRetry {} => true,
            Self::SleepTimer { minutes, until, .. } => minutes.is_none_or(|minutes| until.is_none() && [15, 30, 60].contains(&minutes)),
            Self::Power { ticket, .. } => valid_id(ticket),
            Self::MusicFolder { key, .. } => opaque(key),
            Self::Output { revision, device, .. } => media(revision) && device.as_deref().is_none_or(media),
            Self::QueuePlay { index, revision } => {
                *index < 100_000
                    && revision.len() == 67
                    && revision.starts_with("q1:")
                    && revision[3..].bytes().all(|b| b.is_ascii_hexdigit())
            }
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Control {
    pub request_id: String,
    pub command: Command,
}
impl Control {
    pub(crate) fn valid(&self) -> bool {
        (8..=64).contains(&self.request_id.len())
            && self
                .request_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            && self.command.valid()
    }
}
pub(crate) fn valid_screen_revision(value: &str) -> bool {
    value.len() == 32 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Equipment {
    pub name: Option<String>,
    pub mode: Option<InterfaceMode>,
}

#[derive(Clone, Copy, Debug, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum InterfaceMode { Desktop, Appliance }

impl Equipment {
    /// Changes with the name, the mode or anything in `sources`. Small enough for a browser number.
    pub(crate) fn revision(&self, sources: impl std::hash::Hash) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        (self.name.as_deref(), self.mode_key(), sources).hash(&mut hash);
        hash.finish() >> 11
    }

    pub(crate) fn mode_key(&self) -> &'static str {
        match self.mode {
            Some(InterfaceMode::Appliance) => "appliance",
            Some(InterfaceMode::Desktop) => "desktop",
            None => "unknown",
        }
    }
    /// Name shown to people and advertised on the network. A name configured
    /// by the user is used as typed. Otherwise the default tells two Sonantes
    /// apart without any setup: `Sonante · <computer name> · <6 characters of
    /// the instance id>`.
    pub(crate) fn display_name_for(&self, instance_id: &str) -> String {
        self.display_name_for_host(instance_id, local_host_label().as_deref())
    }

    pub(crate) fn display_name_for_host(&self, instance_id: &str, host: Option<&str>) -> String {
        match self.name.as_deref() {
            Some(name) => name.to_owned(),
            None => default_equipment_name(self.base_name(), host, instance_id),
        }
    }

    fn base_name(&self) -> &'static str {
        match self.mode {
            Some(InterfaceMode::Appliance) => "Sonante Appliance",
            Some(InterfaceMode::Desktop) => "Sonante Desktop",
            None => "Sonante",
        }
    }
}

const EQUIPMENT_NAME_LIMIT: usize = 48;

/// Computer name made safe to advertise: first DNS label only, ASCII letters,
/// digits, `-` and `_`. Dropped when it contains the login name of the user
/// running Sonante, so a name such as `ana-notebook` never leaks it. No user
/// name and no path is ever added.
pub(crate) fn sanitize_host_label(raw: &str, login: Option<&str>) -> Option<String> {
    let first = raw.trim().split('.').next().unwrap_or("");
    let label: String = first
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .collect();
    if label.is_empty() {
        return None;
    }
    if let Some(login) = login.map(str::trim).filter(|login| login.chars().count() >= 3) {
        if label.to_lowercase().contains(&login.to_lowercase()) {
            return None;
        }
    }
    Some(label)
}

#[cfg(unix)]
fn local_host_label() -> Option<String> {
    let mut buffer = [0u8; 256];
    // SAFETY: the buffer is writable for its whole length.
    if unsafe { libc::gethostname(buffer.as_mut_ptr().cast(), buffer.len()) } != 0 {
        return None;
    }
    let end = buffer.iter().position(|byte| *byte == 0).unwrap_or(buffer.len());
    let login = std::env::var("USER").ok().or_else(|| std::env::var("LOGNAME").ok());
    sanitize_host_label(std::str::from_utf8(&buffer[..end]).ok()?, login.as_deref())
}

#[cfg(not(unix))]
fn local_host_label() -> Option<String> {
    None
}

/// `<base> · <host> · <id6>` (base: `Sonante`, `Sonante Desktop` or `Sonante
/// Appliance`), `<base> · <id6>` without a host, and plain `<base>` when the
/// instance id is not a valid identifier. At most 48
/// characters; the host is shortened first, the id suffix never is.
pub(crate) fn default_equipment_name(base: &str, host: Option<&str>, instance_id: &str) -> String {
    if !valid_id(instance_id) {
        return base.to_owned();
    }
    let suffix = &instance_id[..6];
    let fixed = base.chars().count() + 3 + suffix.chars().count();
    let host_room = EQUIPMENT_NAME_LIMIT.saturating_sub(fixed + 3);
    match host.map(|host| host.chars().take(host_room).collect::<String>()).filter(|host| !host.is_empty()) {
        Some(host) => format!("{base} \u{b7} {host} \u{b7} {suffix}"),
        None => format!("{base} \u{b7} {suffix}"),
    }
}

pub(crate) fn normalize_equipment_name(name: Option<&str>) -> Result<Option<String>, String> {
    let Some(name) = name.map(str::trim).filter(|name| !name.is_empty()) else { return Ok(None); };
    if name.chars().count() > 48 || name.chars().any(char::is_control) {
        return Err("REMOTE_EQUIPMENT_NAME_INVALID".into());
    }
    Ok(Some(name.to_owned()))
}

pub(crate) trait Backend: Send + Sync + 'static {
    fn active(&self) -> bool;
    fn equipment(&self) -> Equipment { Equipment::default() }
    fn screen(&self) -> Option<Screen> { None }
    /// The badge of the computer's screen, when it belongs to this frame.
    fn bit_perfect(&self, _: &Snapshot) -> Option<serde_json::Value> { None }
    fn sleep_timer(&self) -> Option<serde_json::Value> { None }
    fn power(&self) -> Option<serde_json::Value> { None }
    fn audio(&self) -> Option<serde_json::Value> { None }
    /// A network folder of music did not come after the opening.
    fn folders_missing(&self) -> bool { false }
    /// Music folders that cannot be used, named without their path.
    fn music_folders(&self) -> Option<serde_json::Value> { None }
    /// Changes when what the phone reads once, on connecting, is no longer the same: how the screen
    /// is used, the name of the device and its sources. The phone then reads it again.
    fn capabilities_revision(&self) -> Option<u64> { None }
    fn output(&self) -> Result<serde_json::Value, String> { Err("REMOTE_UNAVAILABLE".into()) }
    fn lyrics(&self) -> Result<serde_json::Value, String> { Err("REMOTE_UNAVAILABLE".into()) }
    /// Whether the interface in use is the appliance one.
    fn keeps_idle_devices(&self) -> bool { false }
    fn credential_path(&self) -> Option<PathBuf> {
        None
    }
    fn queue(&self, offset: usize) -> Result<QueuePage, String>;
    fn control(&self, command: Command, current: Guard) -> Result<(), String>;
    fn artwork(&self, key: &str, current: Guard) -> Result<Option<(String, Vec<u8>)>, String>;
    fn queue_artwork(&self, key: &str, current: Guard) -> Result<Option<(String, Vec<u8>)>, String>;
    fn library(&self, _path: &str, _current: Guard) -> Result<serde_json::Value, String> {
        Err("REMOTE_UNAVAILABLE".into())
    }
    fn library_artwork(&self, _key: &str, _current: Guard) -> Result<Option<(String, Vec<u8>)>, String> {
        Err("REMOTE_UNAVAILABLE".into())
    }
    fn library_play(&self, _album: &str, _index: Option<usize>, _track: Option<&str>, _current: Guard) -> Result<Option<String>, String> {
        Err("REMOTE_UNAVAILABLE".into())
    }
    fn library_action(&self, _path: &str, _body: &[u8], _current: Guard) -> Result<serde_json::Value, String> {
        Err("REMOTE_UNAVAILABLE".into())
    }
}
/// Playing an album, a playlist or a radio replaces the queue, and so repairs one that could not be
/// confirmed. Every other command needs to know the queue.
pub(crate) fn may_start_music(snapshot: &Snapshot) -> bool {
    snapshot.available || snapshot.playback_error == Some(crate::audio::PlaybackDiagnostic::QueueUncertain)
}
pub(crate) fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn secret() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| "REMOTE_RANDOM")?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
fn constant(a: &str, b: &str) -> bool {
    let x = Sha256::digest(a.as_bytes());
    let y = Sha256::digest(b.as_bytes());
    x.iter().zip(y).fold(0u8, |v, (a, b)| v | (a ^ b)) == 0
}
pub(crate) fn public_error(error: &str) -> String {
    if matches!(error, "REMOTE_AUDIO_CHANGED" | "EQ_STORE_CHANGED" | "EQ_ComparisonStale" | "EQ_ComparisonInterrupted") {
        "audio_changed"
    } else if matches!(error, "EQ_PRESET_INVALID" | "EQ_UNSAFE_HEADROOM" | "EQ_PULSEAUDIO_UNSUPPORTED"
        | "EQ_CAMILLA_RUNTIME_MISSING" | "EQ_CAMILLA_RUNTIME_UNTRUSTED" | "EQ_MPD_RUNTIME_MISSING"
        | "EQ_ApplyFailed") {
        "audio_rejected"
    } else if error == "REMOTE_AUDIO_PLAYING" {
        "audio_playing"
    } else if error == "EQ_DSD_CONVERSION_REQUIRES_AUTHORIZATION" {
        "desktop_required"
    } else if error == crate::NO_PLAYABLE_PLAYLIST_ITEMS {
        "nothing_playable"
    } else if matches!(error, crate::SELECTED_PLAYLIST_ITEM_UNAVAILABLE | "PLAYBACK_SELECTED_TRACK_UNAVAILABLE") {
        "track_unavailable"
    } else if matches!(error, crate::jellyfin::SESSION | crate::jellyfin::AUTH) {
        "source_session"
    } else if matches!(error, crate::jellyfin::OFFLINE | crate::jellyfin::UNAVAILABLE | crate::jellyfin::TLS | crate::jellyfin::REDIRECT
        | crate::jellyfin::RATE_LIMITED | crate::jellyfin::NOT_JELLYFIN) {
        "source_offline"
    } else if error == crate::jellyfin::CHANGED {
        "changed"
    } else if error == "REMOTE_SCREEN_CHANGED" {
        "screen_changed"
    } else if error.contains("QUEUE_EDIT_CHANGED") || error.contains("REMOTE_CHANGED") || error == "SHARED_MUTE_CONTEXT_CHANGED" {
        "changed"
    } else if error.contains("DIRECT")
        || error.contains("VOLUME_POLICY")
        || error.contains("VolumeEquipment")
    {
        "desktop_required"
    } else if error.contains("SUPERSEDED")
        || error.contains("INDEXING")
        || error.contains("BUSY")
        || error.contains("TRANSACTION")
    {
        "busy"
    } else {
        "unavailable"
    }
    .into()
}
#[derive(Clone)]
struct Pairing {
    code: String,
    until: Instant,
    /// Wrong codes in this window, all origins together.
    attempts: u8,
    /// Wrong codes per origin. An origin that reaches `PAIR_ORIGIN_ATTEMPTS`
    /// is refused for the rest of the window, even with the right code, and
    /// the others are not affected.
    origins: BTreeMap<std::net::IpAddr, u8>,
}
/// Wrong codes one origin may try per pairing window.
const PAIR_ORIGIN_ATTEMPTS: u8 = 5;
/// Wrong codes from all origins together that close the window. Higher than
/// the per-origin limit, so one host cannot close it alone, but a spread-out
/// guess still stops (about 20 tries in 1,000,000).
const PAIR_GLOBAL_ATTEMPTS: u8 = 20;
#[derive(Clone)]
struct Remembered {
    id: String,
    digest: String,
    result: Option<Result<(), String>>,
}
#[derive(Clone)]
struct Client {
    id: String,
    name: String,
    until: u64,
    /// The last attempt to write a renewal that failed.
    renewal_failed: Option<Instant>,
    requests: VecDeque<Remembered>,
}
#[derive(Clone, Default)]
pub(crate) struct Auth {
    pair: Option<Pairing>,
    clients: BTreeMap<String, Client>,
    /// On an appliance the phone may be the only control: a paired device keeps its access until it is
    /// revoked, however long it is not used. The file is the same, with the same dates.
    keep_idle: bool,
}
impl Auth {
    fn prune(&mut self, now: Instant) {
        if self.pair.as_ref().is_some_and(|p| p.until <= now) {
            self.pair = None;
        }
    }
    pub(crate) fn begin(&mut self) -> Result<(), String> {
        let bytes = secret()?;
        let value = u64::from_str_radix(&bytes[..12], 16).map_err(|_| "REMOTE_RANDOM")? % 1_000_000;
        self.pair = Some(Pairing {
            code: format!("{value:06}"),
            until: Instant::now() + Duration::from_secs(120),
            attempts: 0,
            origins: BTreeMap::new(),
        });
        Ok(())
    }
    pub(crate) fn pair(&mut self, code: &str, name: &str, origin: Option<std::net::IpAddr>) -> Result<String, String> {
        let now = Instant::now();
        self.prune(now);
        let pair = self.pair.as_mut().ok_or("pairing_closed")?;
        if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
            return Err("invalid".into());
        }
        // Unknown origin (tests, non-network callers) counts as one origin.
        let origin = origin.unwrap_or(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));
        if pair.origins.get(&origin).copied().unwrap_or(0) >= PAIR_ORIGIN_ATTEMPTS {
            return Err("pairing_failed".into());
        }
        let matches = constant(&pair.code, code);
        if !matches {
            pair.attempts = pair.attempts.saturating_add(1);
            if !pair.origins.contains_key(&origin) && pair.origins.len() >= 64 {
                // Never grow without bound; a flood of origins ends the window.
                self.pair = None;
                return Err("pairing_failed".into());
            }
            let count = pair.origins.entry(origin).or_insert(0);
            *count = count.saturating_add(1);
            if pair.attempts >= PAIR_GLOBAL_ATTEMPTS {
                self.pair = None;
            }
            return Err("pairing_failed".into());
        }
        if self.clients.len() >= 8 {
            // Expired devices are kept, because the clock may be wrong, until
            // another device needs the place. The longest unused goes first.
            let now = unix_now();
            let expired = self.clients.iter().filter(|(_, v)| !self.keep_idle && v.until <= now)
                .min_by_key(|(_, v)| v.until).map(|(hash, _)| hash.clone());
            self.clients.remove(&expired.ok_or("device_limit")?);
        }
        let token = secret()?;
        let id = random_id()?;
        let name = name
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(48)
            .collect::<String>();
        self.clients.insert(
            digest(token.as_bytes()),
            Client {
                id,
                name: if name.is_empty() {
                    "Browser".into()
                } else {
                    name
                },
                until: unix_now() + CLIENT_LIFETIME,
                renewal_failed: None,
                requests: VecDeque::new(),
            },
        );
        self.pair = None;
        Ok(token)
    }
    pub(crate) fn allowed(&self, token: &str) -> bool {
        token.len() == 64
            && token.bytes().all(|b| b.is_ascii_hexdigit())
            && self
                .clients
                .get(&digest(token.as_bytes()))
                .is_some_and(|v| self.keep_idle || v.until > unix_now())
    }
    pub(crate) fn claim(
        &mut self,
        token: &str,
        control: &Control,
    ) -> Result<Option<Result<(), String>>, String> {
        if !self.allowed(token) {
            return Err("unauthorized".into());
        }
        let signature = digest(&serde_json::to_vec(&control.command).map_err(|_| "invalid")?);
        let client = self
            .clients
            .get_mut(&digest(token.as_bytes()))
            .ok_or("unauthorized")?;
        if let Some(previous) = client.requests.iter().find(|p| p.id == control.request_id) {
            if previous.digest != signature {
                return Err("invalid".into());
            }
            return previous.result.clone().map(Some).ok_or("busy".into());
        }
        while client.requests.len() >= 32 {
            client.requests.pop_front();
        }
        client.requests.push_back(Remembered {
            id: control.request_id.clone(),
            digest: signature,
            result: None,
        });
        Ok(None)
    }
    pub(crate) fn finish(&mut self, token: &str, id: &str, result: Result<(), String>) {
        if let Some(client) = self.clients.get_mut(&digest(token.as_bytes())) {
            if let Some(request) = client.requests.iter_mut().find(|r| r.id == id) {
                request.result = Some(result);
            }
        }
    }
}
pub(crate) struct Stamped {
    pub snapshot: Snapshot,
    pub at: Instant,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedClient {
    #[serde(default)]
    client_id: String,
    token_hash: String,
    name: String,
    expires_at: u64,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedClients {
    schema: u8,
    clients: Vec<SavedClient>,
}
// Validate the durable format with the same rules as normal admission.
pub(crate) fn migration_client_replacement(bytes: &[u8], revoke: bool) -> Result<Option<Vec<u8>>, String> {
    let saved: SavedClients = serde_json::from_slice(bytes).map_err(|_| "REMOTE_PREFERENCES")?;
    let was_empty = saved.clients.is_empty();
    Auth::restore(saved)?;
    if !revoke || was_empty {
        return Ok(None);
    }
    serde_json::to_vec(&SavedClients { schema: 1, clients: Vec::new() })
        .map(Some)
        .map_err(|_| "REMOTE_PREFERENCES".into())
}

impl Auth {
    fn saved(&self) -> SavedClients {
        SavedClients {
            schema: 1,
            clients: self
                .clients
                .iter()
                .map(|(hash, v)| SavedClient {
                    client_id: v.id.clone(),
                    token_hash: hash.clone(),
                    name: v.name.clone(),
                    expires_at: v.until,
                })
                .collect(),
        }
    }
    fn restore(saved: SavedClients) -> Result<Self, String> {
        if saved.schema != 1 || saved.clients.len() > 8 {
            return Err("REMOTE_PREFERENCES".into());
        }
        let mut auth = Self::default();
        let mut ids = std::collections::BTreeSet::new();
        for record in saved.clients {
            if record.token_hash.len() != 64
                || !record
                    .token_hash
                    .bytes()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
                || record.name.chars().count() > 48
                || record.name.chars().any(|c| c.is_control())
                || record.expires_at > crate::remote_access::LATEST
            {
                return Err("REMOTE_PREFERENCES".into());
            }
            let id = if record.client_id.is_empty() {
                migrated_client_id(&record.token_hash)
            } else {
                record.client_id
            };
            if !valid_id(&id) || !ids.insert(id.clone()) {
                return Err("REMOTE_PREFERENCES".into());
            }
            if auth
                .clients
                .insert(
                    record.token_hash,
                    Client {
                        id,
                        name: record.name,
                        until: record.expires_at,
                        renewal_failed: None,
                        requests: VecDeque::new(),
                    },
                )
                .is_some()
            {
                return Err("REMOTE_PREFERENCES".into());
            }
        }
        Ok(auth)
    }
}
pub(crate) struct Shared {
    searches: Mutex<BTreeMap<(String, String), std::sync::Weak<AtomicBool>>>,
    pub snapshot: Mutex<Option<Stamped>>,
    pub auth: Mutex<Auth>,
    auth_write: Mutex<()>,
    credential_path: Option<PathBuf>,
}
impl Default for Shared {
    fn default() -> Self {
        Self {
            snapshot: Mutex::new(None),
            searches: Mutex::new(BTreeMap::new()),
            auth: Mutex::new(Auth::default()),
            auth_write: Mutex::new(()),
            credential_path: None,
        }
    }
}
impl Shared {
    /// A later query supersedes just this device's preceding lookup on the
    /// same source. Only in-flight searches occupy entries in the registry.
    pub(crate) fn search_guard(&self, token: &str, source: &str, authorized: Guard) -> Result<Guard, String> {
        let active = Arc::new(AtomicBool::new(true));
        let mut searches = self.searches.lock().map_err(|_| "REMOTE_BUSY")?;
        searches.retain(|_, entry| entry.strong_count() > 0);
        if let Some(previous) = searches.insert((digest(token.as_bytes()), source.to_owned()), Arc::downgrade(&active))
            .and_then(|entry| entry.upgrade()) {
            previous.store(false, Ordering::Release);
        }
        let deadline = Instant::now() + Duration::from_secs(12);
        Ok(Arc::new(move || active.load(Ordering::Acquire) && Instant::now() < deadline && authorized()))
    }

    fn with_store(path: Option<PathBuf>) -> Result<Self, String> {
        let mut value = Self {
            credential_path: path,
            ..Self::default()
        };
        if let Some(path) = &value.credential_path {
            use std::io::Read;
            use std::os::unix::fs::OpenOptionsExt;
            if path.try_exists().map_err(|_| "REMOTE_PREFERENCES")? {
                crate::persistence::prepare_private_file_for_load(path, "remote-clients.json")
                    .map_err(|_| "REMOTE_PREFERENCES")?;
                let mut data = Vec::new();
                std::fs::OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
                    .open(path)
                    .map_err(|_| "REMOTE_PREFERENCES")?
                    .take(16385)
                    .read_to_end(&mut data)
                    .map_err(|_| "REMOTE_PREFERENCES")?;
                if data.len() > 16384 {
                    return Err("REMOTE_PREFERENCES".into());
                }
                value.auth = Mutex::new(Auth::restore(
                    serde_json::from_slice(&data).map_err(|_| "REMOTE_PREFERENCES")?,
                )?);
            }
        }
        Ok(value)
    }
    fn save(&self, saved: &SavedClients) -> Result<(), String> {
        if let Some(path) = &self.credential_path {
            crate::persistence::atomic_write_private(
                path,
                &serde_json::to_vec(saved).map_err(|_| "REMOTE_PREFERENCES")?,
                "remote-clients.json",
            )
            .map_err(|_| "REMOTE_PREFERENCES")?;
        }
        Ok(())
    }
    pub(crate) fn pair(&self, code: &str, name: &str, origin: Option<std::net::IpAddr>) -> Result<String, String> {
        let _serial = self.auth_write.lock().map_err(|_| "busy")?;
        let (token, hash, client, saved, replaced) = {
            let mut auth = self.auth.lock().map_err(|_| "busy")?;
            let mut candidate = auth.clone();
            let result = candidate.pair(code, name, origin);
            // Consume the code/attempt even if persistence fails, but never expose
            // a new credential until its private durable write is confirmed.
            auth.pair = candidate.pair.take();
            let token = result?;
            let hash = digest(token.as_bytes());
            let saved = candidate.saved();
            let replaced = auth.clients.keys().find(|key| !candidate.clients.contains_key(*key)).cloned();
            let client = candidate.clients.remove(&hash).ok_or("unavailable")?;
            (token, hash, client, saved, replaced)
        };
        self.save(&saved).map_err(|_| "unavailable")?;
        let mut auth = self.auth.lock().map_err(|_| "busy")?;
        if let Some(expired) = replaced { auth.clients.remove(&expired); }
        auth.clients.insert(hash, client);
        Ok(token)
    }
    pub(crate) fn keep_idle(&self, keep: bool) {
        if let Ok(mut auth) = self.auth.lock() { auth.keep_idle = keep; }
    }
    /// An authorized request counts as use. The date is written before it counts.
    pub(crate) fn note_use(&self, token: &str) { self.note_use_at(token, crate::remote_access::now()); }
    fn note_use_at(&self, token: &str, now: crate::remote_access::Now) {
        use crate::remote_access::{corrected, renewed};
        let hash = digest(token.as_bytes());
        let due = |auth: &Auth| {
            let mut next = Vec::new();
            for (key, client) in &auth.clients {
                if client.renewal_failed.is_some_and(|at| at.elapsed() < Duration::from_secs(3600)) { continue; }
                let until = corrected(client.until, now).or_else(|| (*key == hash).then(|| renewed(client.until, now, auth.keep_idle)).flatten());
                if let Some(until) = until { next.push((key.clone(), until)); }
            }
            next
        };
        if !self.auth.lock().is_ok_and(|auth| !due(&auth).is_empty()) { return; }
        // Same order as a revocation, which is never undone by this write.
        let Ok(_serial) = self.auth_write.lock() else { return; };
        let Ok(mut auth) = self.auth.lock() else { return; };
        let next = due(&auth);
        if next.is_empty() { return; }
        let mut candidate = auth.clone();
        for (key, until) in &next {
            if let Some(client) = candidate.clients.get_mut(key) { client.until = *until; client.renewal_failed = None; }
        }
        if self.save(&candidate.saved()).is_ok() {
            *auth = candidate;
        } else {
            for (key, _) in &next {
                if let Some(client) = auth.clients.get_mut(key) { client.renewal_failed = Some(Instant::now()); }
            }
            eprintln!("[Remote] access_renewal=unavailable");
        }
    }
    pub(crate) fn revoke(&self) -> Result<(), String> {
        let _effects = EFFECT.lock().map_err(|_| "REMOTE_BUSY")?;
        let _serial = self.auth_write.lock().map_err(|_| "REMOTE_BUSY")?;
        let mut auth = self.auth.lock().map_err(|_| "REMOTE_BUSY")?;
        self.save(&SavedClients {
            schema: 1,
            clients: Vec::new(),
        })?;
        *auth = Auth::default();
        Ok(())
    }
    pub(crate) fn revoke_client(&self, client_id: &str) -> Result<(), String> {
        let _effects = EFFECT.lock().map_err(|_| "REMOTE_BUSY")?;
        if !valid_id(client_id) {
            return Err("REMOTE_DEVICE_NOT_FOUND".into());
        }
        let _serial = self.auth_write.lock().map_err(|_| "REMOTE_BUSY")?;
        let mut auth = self.auth.lock().map_err(|_| "REMOTE_BUSY")?;
        let Some(token_hash) = auth
            .clients
            .iter()
            .find_map(|(hash, client)| (client.id == client_id).then(|| hash.clone()))
        else {
            return Err("REMOTE_DEVICE_NOT_FOUND".into());
        };
        let mut candidate = auth.clone();
        candidate.clients.remove(&token_hash);
        self.save(&candidate.saved())?;
        *auth = candidate;
        Ok(())
    }
    pub(crate) fn snapshot(&self) -> Snapshot {
        self.snapshot
            .lock()
            .ok()
            .and_then(|s| {
                s.as_ref().map(|s| {
                    let mut v = s.snapshot.clone();
                    v.age_ms = s.at.elapsed().as_millis().min(SNAPSHOT_LIFE.as_millis()) as u32;
                    if s.at.elapsed() > SNAPSHOT_LIFE {
                        v.available = false;
                        v.volume_writable = false;
                        v.shared_mute_context = None;
                        // A stale observation authorizes nothing and does not tell what is wrong now.
                        v.playback_error = None;
                    }
                    v
                })
            })
            .unwrap_or(Snapshot {
                schema: 1,
                ..Snapshot::default()
            })
    }

    #[cfg(test)]
    pub(crate) fn client_id_for_token(&self, token: &str) -> Option<String> {
        self.auth
            .lock()
            .ok()?
            .clients
            .get(&digest(token.as_bytes()))
            .map(|client| client.id.clone())
    }

    #[cfg(test)]
    pub(crate) fn has_pending_pairing(&self) -> bool {
        self.auth.lock().is_ok_and(|auth| auth.pair.is_some())
    }
    /// Opens a pairing window and returns its code, for tests of the HTTP layer.
    #[cfg(test)]
    pub(crate) fn test_open_pairing(&self) -> String {
        let mut auth = self.auth.lock().unwrap();
        auth.begin().unwrap();
        auth.pair.as_ref().unwrap().code.clone()
    }
}
struct Worker {
    stop: Arc<AtomicBool>,
    join: thread::JoinHandle<()>,
    port: u16,
    shared: Arc<Shared>,
    discovery: Option<crate::remote_discovery::Advertiser>,
    active_addresses: Arc<RwLock<Vec<Ipv4Addr>>>,
    serving: Arc<AtomicBool>,
    generation: Arc<AtomicU64>,
}
impl Worker {
    fn shutdown(self) {
        self.stop.store(true, Ordering::Release);
        self.serving.store(false, Ordering::Release);
        self.generation.fetch_add(1, Ordering::AcqRel);
        if let Ok(mut addresses) = self.active_addresses.write() {
            addresses.clear();
        }
        if let Some(discovery) = self.discovery {
            discovery.shutdown();
        }
        if self.join.join().is_err() {
            eprintln!("[Remote] worker=interrupted");
        }
    }
}
#[derive(Default)]
struct Runtime {
    preferences: Preferences,
    worker: Option<Worker>,
}
#[derive(Default)]
pub(crate) struct State {
    pub operation: Mutex<()>,
    runtime: Mutex<Runtime>,
    pub enabled: Arc<AtomicBool>,
}
#[derive(Serialize)]
pub(crate) struct Status {
    pub enabled: bool,
    pub requested_enabled: bool,
    pub port: u16,
    pub urls: Vec<String>,
    pub public_address_detected: Option<bool>,
    pub code: Option<String>,
    pub expires_in: u64,
    pub idle_devices_expire: bool,
    pub devices: Vec<Device>,
}
#[derive(Clone, Serialize)]
pub(crate) struct Device {
    pub id: String,
    pub name: String,
    pub expires_at: u64,
    pub last_used_at: u64,
    pub expired: bool,
}
impl State {
    pub(crate) fn isolated_profile() -> Self {
        Self {
            operation: Mutex::new(()),
            runtime: Mutex::new(Runtime {
                preferences: Preferences {
                    enabled: false,
                    port: ISOLATED_PROFILE_DEFAULT_PORT,
                    instance_id: None,
                },
                worker: None,
            }),
            enabled: Arc::new(AtomicBool::new(false)),
        }
    }

    // Called under the operation lock. Loading an inactive service is not
    // an explicit disable and does not change its durable grants.
    pub(crate) fn load_inactive_preferences(&self, prefs: Preferences) -> Result<(), String> {
        if prefs.enabled || prefs.port < 1024 {
            return Err("REMOTE_PREFERENCES".into());
        }
        self.suspend_under_operation();
        self.runtime.lock().map_err(|_| "REMOTE_BUSY")?.preferences = prefs;
        Ok(())
    }

    pub(crate) fn configure(
        &self,
        mut prefs: Preferences,
        backend: Arc<dyn Backend>,
    ) -> Result<(), String> {
        if prefs.port < 1024 {
            return Err("REMOTE_INVALID_PORT".into());
        }
        if prefs.enabled {
            match prefs.instance_id.as_deref() {
                Some(value) if valid_id(value) => {}
                Some(_) => return Err("REMOTE_PREFERENCES".into()),
                None => prefs.instance_id = Some(random_id()?),
            }
        }
        let previous = {
            let mut runtime = self.runtime.lock().map_err(|_| "REMOTE_BUSY")?;
            if runtime.preferences.enabled == prefs.enabled
                && runtime.preferences.port == prefs.port
                && runtime
                    .worker
                    .as_ref()
                    .is_some_and(|w| !w.stop.load(Ordering::Acquire) && !w.join.is_finished())
            {
                return Ok(());
            }
            self.enabled.store(false, Ordering::Release);
            runtime.preferences = prefs.clone();
            runtime.worker.take()
        };
        let previous_shared = previous.as_ref().map(|w| w.shared.clone());
        if let Some(worker) = previous {
            worker.shutdown();
        }
        if !prefs.enabled {
            let shared = previous_shared.unwrap_or_else(|| {
                Arc::new(Shared {
                    credential_path: backend.credential_path(),
                    ..Shared::default()
                })
            });
            shared.revoke()?;
            return Ok(());
        }
        let stop = Arc::new(AtomicBool::new(false));
        let shared = Arc::new(Shared::with_store(backend.credential_path())?);
        let shutdown = stop.clone();
        let data = shared.clone();
        let remote_available = backend.active();
        let worker_backend = backend.clone();
        let active_addresses = Arc::new(RwLock::new(Vec::new()));
        let serving = Arc::new(AtomicBool::new(false));
        #[cfg(target_os = "linux")]
        let generation = Arc::new(AtomicU64::new(crate::remote_network_runtime::next_generation()));
        #[cfg(not(target_os = "linux"))]
        let generation = Arc::new(AtomicU64::new(1));

        #[cfg(target_os = "linux")]
        let (join, discovery) = {
            let monitor = crate::remote_network_runtime::NetworkMonitor::start(stop.clone())
                .map_err(|_| "REMOTE_NETWORK")?;
            let instance_id = prefs.instance_id.as_deref().ok_or("REMOTE_PREFERENCES")?;
            let network_generation = generation.load(Ordering::Acquire);
            let bindings = crate::remote_network_runtime::Bindings::build(
                prefs.port,
                instance_id,
                remote_available,
                &backend.equipment(),
                network_generation,
            )
            .map_err(|error| {
                eprintln!("[Remote] listener setup failed kind={:?} errno={:?}", error.kind(), error.raw_os_error());
                match error.kind() {
                    std::io::ErrorKind::AddrInUse => "REMOTE_PORT_UNAVAILABLE",
                    std::io::ErrorKind::AddrNotAvailable => "REMOTE_NETWORK_ADDRESS",
                    std::io::ErrorKind::PermissionDenied => "REMOTE_NETWORK_PERMISSION",
                    _ => "REMOTE_NETWORK",
                }
            })?;
            *active_addresses.write().map_err(|_| "REMOTE_BUSY")? = bindings.addresses.clone();
            serving.store(!bindings.listeners.is_empty(), Ordering::Release);
            let worker_generation = generation.clone();
            let worker_addresses = active_addresses.clone();
            let worker_serving = serving.clone();
            let effective_enabled = self.enabled.clone();
            self.enabled.store(true, Ordering::Release);
            let join = thread::Builder::new()
                .name("sonante-remote".into())
                .spawn(move || {
                    crate::remote_http::serve_network(
                        bindings,
                        monitor,
                        prefs.port,
                        shutdown,
                        data,
                        worker_backend,
                        worker_generation,
                        worker_addresses,
                        worker_serving,
                        effective_enabled,
                    )
                })
                .map_err(|_| {
                    self.enabled.store(false, Ordering::Release);
                    "REMOTE_NETWORK"
                })?;
            // Discovery has the same lifetime as the active listener set.
            (join, None)
        };

        #[cfg(not(target_os = "linux"))]
        let (join, discovery) = {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, prefs.port))
                .map_err(|_| "REMOTE_PORT_UNAVAILABLE")?;
            listener.set_nonblocking(true).map_err(|_| "REMOTE_NETWORK")?;
            let port = listener.local_addr().map_err(|_| "REMOTE_NETWORK")?.port();
            *active_addresses.write().map_err(|_| "REMOTE_BUSY")? = vec![Ipv4Addr::LOCALHOST];
            serving.store(true, Ordering::Release);
            let join = thread::Builder::new()
                .name("sonante-remote".into())
                .spawn(move || crate::remote_http::serve(listener, shutdown, data, worker_backend))
                .map_err(|_| "REMOTE_NETWORK")?;
            (join, None)
        };
        let worker = Worker {
            stop,
            join,
            port: prefs.port,
            shared,
            discovery,
            active_addresses,
            serving,
            generation,
        };
        match self.runtime.lock() {
            Ok(mut runtime) => runtime.worker = Some(worker),
            Err(_) => {
                worker.shutdown();
                self.enabled.store(false, Ordering::Release);
                return Err("REMOTE_BUSY".into());
            }
        }
        #[cfg(not(target_os = "linux"))]
        self.enabled.store(true, Ordering::Release);
        Ok(())
    }
    pub(crate) fn preferences(&self) -> Result<Preferences, String> {
        Ok(self
            .runtime
            .lock()
            .map_err(|_| "REMOTE_BUSY")?
            .preferences
            .clone())
    }
    pub(crate) fn shared(&self) -> Option<Arc<Shared>> {
        self.runtime
            .lock()
            .ok()?
            .worker
            .as_ref()
            .map(|w| w.shared.clone())
    }
    /// The player was observed before and is not any more.
    pub(crate) fn silent(&self) -> bool {
        self.shared().is_some_and(|shared| shared.snapshot.lock()
            .is_ok_and(|value| value.as_ref().is_some_and(|value| value.at.elapsed() > SNAPSHOT_LIFE)))
    }
    /// The last observation, however old.
    pub(crate) fn last(&self) -> Option<Snapshot> {
        self.shared()?.snapshot.lock().ok()?.as_ref().map(|value| value.snapshot.clone())
    }
    pub(crate) fn publish(&self, snapshot: Snapshot) {
        if !self.enabled.load(Ordering::Acquire) {
            return;
        }
        if let Some(shared) = self.shared() {
            if let Ok(mut value) = shared.snapshot.lock() {
                *value = Some(Stamped {
                    snapshot,
                    at: Instant::now(),
                });
            }
        }
    }
    pub(crate) fn keep_idle_devices(&self, keep: bool) {
        if let Some(shared) = self.shared() { shared.keep_idle(keep); }
    }
    pub(crate) fn status(&self) -> Result<Status, String> {
        let runtime = self.runtime.lock().map_err(|_| "REMOTE_BUSY")?;
        let running = runtime
            .worker
            .as_ref()
            .filter(|w| !w.stop.load(Ordering::Acquire) && !w.join.is_finished());
        let port = running.map(|w| w.port).unwrap_or(runtime.preferences.port);
        let active_addresses = running
            .and_then(|worker| worker.active_addresses.read().ok().map(|value| value.clone()))
            .unwrap_or_default();
        let enabled = running.is_some_and(|worker| worker.serving.load(Ordering::Acquire));
        #[cfg(target_os = "linux")]
        let public_address_detected = crate::remote_network_runtime::public_address_detected();
        #[cfg(not(target_os = "linux"))]
        let public_address_detected = None;
        let mut status = Status {
            enabled,
            requested_enabled: runtime.preferences.enabled,
            port,
            urls: if enabled {
                active_addresses
                    .iter()
                    .map(|ip| format!("http://{ip}:{port}"))
                    .collect()
            } else {
                Vec::new()
            },
            public_address_detected,
            code: None,
            expires_in: 0,
            idle_devices_expire: true,
            devices: Vec::new(),
        };
        if let Some(worker) = running {
            let mut auth = worker.shared.auth.lock().map_err(|_| "REMOTE_BUSY")?;
            let now = Instant::now();
            auth.prune(now);
            status.idle_devices_expire = !auth.keep_idle;
            let today = unix_now();
            status.devices = auth
                .clients
                .values()
                .map(|client| Device {
                    id: client.id.clone(),
                    name: client.name.clone(),
                    expires_at: client.until,
                    last_used_at: crate::remote_access::last_use(client.until),
                    expired: !auth.keep_idle && client.until <= today,
                })
                .collect();
            if status.enabled {
                if let Some(pair) = &auth.pair {
                    status.code = Some(pair.code.clone());
                    status.expires_in = pair.until.saturating_duration_since(now).as_secs();
                }
            }
        }
        Ok(status)
    }
    pub(crate) fn shutdown(&self) {
        let Ok(_serial) = self.operation.lock() else {
            return;
        };
        self.suspend_under_operation();
    }
    // Caller must hold operation. Unlike configure(enabled=false), this never revokes clients.
    pub(crate) fn suspend_under_operation(&self) {
        self.enabled.store(false, Ordering::Release);
        let worker = self
            .runtime
            .lock()
            .ok()
            .and_then(|mut runtime| runtime.worker.take());
        if let Some(worker) = worker {
            worker.shutdown();
        }
    }
}

#[cfg(test)]
impl Auth {
    pub(crate) fn test_token(&mut self) -> String {
        self.begin().unwrap();
        let code = self.pair.as_ref().unwrap().code.clone();
        self.pair(&code, "Fixture", None).unwrap()
    }
    pub(crate) fn test_idle_for(&mut self, days: u64) {
        let until = unix_now() + CLIENT_LIFETIME - days * 24 * 3600;
        self.clients.values_mut().for_each(|client| client.until = until);
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn capabilities_revision_follows_the_mode_the_name_and_the_sources() {
        let desktop = Equipment { name: None, mode: Some(InterfaceMode::Desktop) };
        let appliance = Equipment { name: None, mode: Some(InterfaceMode::Appliance) };
        let named = Equipment { name: Some("Sala".into()), mode: Some(InterfaceMode::Desktop) };
        let now = desktop.revision((1u64, 7u8));
        assert_eq!(now, desktop.revision((1u64, 7u8)));
        for other in [appliance.revision((1u64, 7u8)), named.revision((1u64, 7u8)), desktop.revision((2u64, 7u8)), desktop.revision((1u64, 3u8))] {
            assert_ne!(now, other);
        }
        assert!(now < 1 << 53, "the phone reads it as a number");
    }

    use super::*;
    #[test]
    fn a_screen_model_is_optional_and_belongs_to_its_view() {
        let command = |extra: &str| serde_json::from_str::<Command>(&format!(
            r#"{{"action":"screen_layout","layout":"vu","revision":"{0}","intent":"{0}"{extra}}}"#, "a".repeat(32)));
        // What an older phone page sends.
        assert!(command("").unwrap().valid());
        assert!(command(r#","model":"vu-broadcast-green""#).unwrap().valid());
        assert!(!command(r#","model":"spectrum-orbit""#).unwrap().valid());
        assert!(command(r#","model":"vu-unknown""#).is_err());
        assert_eq!(serde_json::to_string(&InstrumentModel::VuStudioSilver).unwrap(), "\"vu-studio-silver\"");
    }

    #[test]
    fn lyrics_is_a_mechanical_screen_layout_value() {
        assert_eq!(serde_json::to_string(&ScreenLayout::Lyrics).unwrap(), "\"lyrics\"");
        assert_eq!(serde_json::from_str::<ScreenLayout>("\"lyrics\"").unwrap(), ScreenLayout::Lyrics);
    }

    #[test]
    fn mode_suspension_keeps_saved_grants_and_requested_preferences() {
        let dir = Scratch::new(); let file = dir.0.join("clients.json");
        let clients = Shared::with_store(Some(file.clone())).unwrap();
        let token = paired(&clients); let original = std::fs::read(&file).unwrap();
        let state = State::default();
        state.runtime.lock().unwrap().preferences = Preferences {
            enabled: true,
            port: 8787,
            instance_id: Some("0123456789abcdef0123456789abcdef".into()),
        };
        let serial = state.operation.lock().unwrap();
        state.suspend_under_operation();
        assert!(!state.enabled.load(Ordering::Acquire));
        assert!(state.preferences().unwrap().enabled);
        assert_eq!(std::fs::read(&file).unwrap(), original);
        assert!(Shared::with_store(Some(file)).unwrap().auth.lock().unwrap().allowed(&token));
        drop(serial);
    }

    #[test]
    fn remote_defaults_never_enable_a_listener() {
        let state = State::default();
        assert!(!state.enabled.load(Ordering::Acquire));
        let status = state.status().unwrap();
        assert!(!status.enabled);
        assert!(!status.requested_enabled);
        assert_eq!(status.port, 8787);
        assert!(state.shared().is_none());
    }
    #[test]
    #[cfg(not(target_os = "linux"))]
    fn remote_discovery_is_optional_and_worker_shutdown_releases_listener_resources() {
        struct AvailableBackend;
        impl Backend for AvailableBackend {
            fn active(&self) -> bool { true }
            fn credential_path(&self) -> Option<PathBuf> { None }
            fn queue(&self, _: usize) -> Result<QueuePage, String> { panic!("no player work") }
            fn control(&self, _: Command, _: Guard) -> Result<(), String> { panic!("no player work") }
            fn artwork(&self, _: &str, _: Guard) -> Result<Option<(String, Vec<u8>)>, String> { panic!("no player work") }
            fn queue_artwork(&self, _: &str, _: Guard) -> Result<Option<(String, Vec<u8>)>, String> { panic!("no player work") }
        }
        let reservation = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = reservation.local_addr().unwrap().port();
        drop(reservation);
        let state = State::default();
        state
            .configure(
                Preferences {
                    enabled: true,
                    port,
                    instance_id: Some("0123456789abcdef0123456789abcdef".into()),
                },
                Arc::new(AvailableBackend),
            )
            .unwrap();
        assert!(state.enabled.load(Ordering::Acquire));
        // Discovery may be unavailable on a constrained host, but must never
        // make the explicit HTTP remote unavailable.
        assert!(state.status().unwrap().enabled);
        state.shutdown();
        assert!(!state.enabled.load(Ordering::Acquire));
        assert!(TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).is_ok());
    }

    #[test]
    fn a_remote_saved_on_the_old_port_keeps_port_pairing_and_automatic_start() {
        let dir = Scratch::new();
        let file = dir.0.join("clients.json");
        let clients = Shared::with_store(Some(file.clone())).unwrap();
        let token = paired(&clients);
        drop(clients);
        let id = "0123456789abcdef0123456789abcdef";
        // What a 0.9.1 that had the Remote on wrote: the port is always in the file, and the
        // opening configures exactly what it reads, whatever a new installation would suggest.
        let on: Preferences = serde_json::from_str(&format!(r#"{{"enabled":true,"port":8788,"instance_id":"{id}"}}"#)).unwrap();
        assert!(on.enabled);
        assert_eq!((on.port, on.instance_id.as_deref()), (8788, Some(id)));
        assert!(Shared::with_store(Some(file)).unwrap().auth.lock().unwrap().allowed(&token));
        // Turned off on that port, it also stays there.
        let off: Preferences = serde_json::from_str(r#"{"enabled":false,"port":8788}"#).unwrap();
        let state = State::isolated_profile();
        state.load_inactive_preferences(off).unwrap();
        assert_eq!(state.status().unwrap().port, 8788);
    }

    #[test]
    fn a_new_installation_is_offered_the_usual_remote_port_and_stays_off() {
        let state = State::isolated_profile();
        let status = state.status().unwrap();
        assert!(!status.enabled);
        assert!(!status.requested_enabled);
        assert_eq!(status.port, ISOLATED_PROFILE_DEFAULT_PORT);
        assert_eq!(status.port, 8787);
        assert!(state.shared().is_none());
    }
    #[test]
    fn remote_pairing_is_short_lived_single_use_and_stops_after_five_failures() {
        let mut auth = Auth::default();
        auth.begin().unwrap();
        let code = auth.pair.as_ref().unwrap().code.clone();
        let wrong = if code == "000000" { "999999" } else { "000000" };
        for _ in 0..5 {
            assert!(auth.pair(wrong, "Fixture", None).is_err());
        }
        assert!(auth.pair(&code, "Fixture", None).is_err());
        auth.begin().unwrap();
        auth.pair.as_mut().unwrap().until = Instant::now() - Duration::from_secs(1);
        assert!(auth.pair("123456", "Fixture", None).is_err());
        let token = auth.test_token();
        assert!(auth.allowed(&token));
        assert!(auth.pair("123456", "Fixture", None).is_err());
        assert!(!auth.clients.contains_key(&token));
    }
    fn origin(last: u8) -> Option<std::net::IpAddr> {
        Some(std::net::IpAddr::V4(std::net::Ipv4Addr::new(192, 168, 1, last)))
    }
    fn wrong_code(code: &str) -> &'static str {
        if code == "000000" { "999999" } else { "000000" }
    }
    #[test]
    fn pairing_failures_of_one_origin_do_not_close_the_window_for_others() {
        let mut auth = Auth::default();
        auth.begin().unwrap();
        let code = auth.pair.as_ref().unwrap().code.clone();
        for _ in 0..PAIR_ORIGIN_ATTEMPTS {
            assert_eq!(auth.pair(wrong_code(&code), "Bad", origin(50)).unwrap_err(), "pairing_failed");
        }
        // The noisy origin is locked out, even with the right code.
        assert_eq!(auth.pair(&code, "Bad", origin(50)).unwrap_err(), "pairing_failed");
        assert!(auth.pair.is_some(), "one origin must not close the window");
        // Another origin still pairs with the right code.
        let token = auth.pair(&code, "Phone", origin(51)).unwrap();
        assert!(auth.allowed(&token));
        assert!(auth.pair.is_none(), "the code is single use");
    }
    #[test]
    fn pairing_global_limit_is_higher_than_the_origin_limit_and_closes_the_window() {
        assert!(PAIR_GLOBAL_ATTEMPTS > PAIR_ORIGIN_ATTEMPTS);
        let mut auth = Auth::default();
        auth.begin().unwrap();
        let code = auth.pair.as_ref().unwrap().code.clone();
        let wrong = wrong_code(&code);
        // Spread over many origins, each below its own limit.
        let mut tries = 0u8;
        'outer: for host in 10u8.. {
            for _ in 0..PAIR_ORIGIN_ATTEMPTS {
                if auth.pair.is_none() {
                    break 'outer;
                }
                assert!(auth.pair(wrong, "Guess", origin(host)).is_err());
                tries += 1;
            }
        }
        assert_eq!(tries, PAIR_GLOBAL_ATTEMPTS);
        assert!(auth.pair.is_none());
        assert_eq!(auth.pair(&code, "Late", origin(200)).unwrap_err(), "pairing_closed");
    }
    #[test]
    fn default_name_tells_two_profiles_apart_without_leaking_user_or_paths() {
        let first = "0123456789abcdef0123456789abcdef";
        let second = "fedcba9876543210fedcba9876543210";
        let equipment = Equipment::default();
        let a = equipment.display_name_for_host(first, Some("salanuc"));
        let b = equipment.display_name_for_host(second, Some("salanuc"));
        assert_ne!(a, b, "same computer name, two profiles");
        assert_eq!(a, "Sonante \u{b7} salanuc \u{b7} 012345");
        let desktop = Equipment { name: None, mode: Some(InterfaceMode::Desktop) };
        assert_eq!(desktop.display_name_for_host(first, Some("salanuc")), "Sonante Desktop \u{b7} salanuc \u{b7} 012345");
        assert_eq!(equipment.display_name_for_host(first, None), "Sonante \u{b7} 012345");
        assert_eq!(equipment.display_name_for_host("", Some("salanuc")), "Sonante");
        assert!(a.chars().count() <= 48);
        let long = default_equipment_name("Sonante", Some(&"h".repeat(100)), first);
        assert_eq!(long.chars().count(), 48);
        assert!(long.ends_with("\u{b7} 012345"));
        for name in [&a, &b, &long] {
            assert_eq!(normalize_equipment_name(Some(name)).unwrap().as_deref(), Some(name.as_str()));
        }
    }
    #[test]
    fn a_configured_name_is_never_replaced_by_the_default() {
        let equipment = Equipment { name: Some("Sala".into()), mode: None };
        let id = "0123456789abcdef0123456789abcdef";
        assert_eq!(equipment.display_name_for_host(id, Some("salanuc")), "Sala");
        assert_eq!(equipment.display_name_for_host("", None), "Sala");
    }
    #[test]
    fn host_label_drops_domain_symbols_and_the_login_name() {
        assert_eq!(sanitize_host_label("sala.local", Some("tiago")).as_deref(), Some("sala"));
        assert_eq!(sanitize_host_label("  pc de/casa ", None).as_deref(), Some("pcdecasa"));
        assert_eq!(sanitize_host_label("tiago-notebook", Some("tiago")), None);
        assert_eq!(sanitize_host_label("TIAGO-PC", Some("tiago")), None);
        assert_eq!(sanitize_host_label("/home/x", None).as_deref(), Some("homex"));
        assert_eq!(sanitize_host_label("..", None), None);
        // Very short logins are not matched (too many false positives).
        assert_eq!(sanitize_host_label("ab-pc", Some("ab")).as_deref(), Some("ab-pc"));
    }
    #[test]
    fn remote_expiration_revocation_and_device_limits_are_enforced() {
        let mut auth = Auth::default();
        let mut tokens = Vec::new();
        for _ in 0..8 {
            tokens.push(auth.test_token());
        }
        auth.begin().unwrap();
        let code = auth.pair.as_ref().unwrap().code.clone();
        assert!(auth.pair(&code, "Ninth", None).is_err());
        auth.clients
            .get_mut(&digest(tokens[0].as_bytes()))
            .unwrap()
            .until = unix_now() - 1;
        assert!(!auth.allowed(&tokens[0]));
        assert!(auth.allowed(&tokens[1]));
        auth = Auth::default();
        assert!(!auth.allowed(&tokens[1]));
    }

    #[test]
    fn legacy_client_records_migrate_ids_without_losing_authorizations() {
        let token = "a".repeat(64);
        let hash = digest(token.as_bytes());
        let saved = serde_json::json!({
            "schema": 1,
            "clients": [{
                "token_hash": hash,
                "name": "Old phone",
                "expires_at": unix_now() + 3600
            }]
        });
        let auth = Auth::restore(serde_json::from_value(saved).unwrap()).unwrap();
        assert!(auth.allowed(&token));
        let migrated = auth.clients.values().next().unwrap();
        assert!(valid_id(&migrated.id));
        let next = serde_json::to_value(auth.saved()).unwrap();
        assert!(next["clients"][0]["client_id"].as_str().is_some());
        let restored = Auth::restore(serde_json::from_value(next).unwrap()).unwrap();
        assert!(restored.allowed(&token));
        assert_eq!(restored.clients.values().next().unwrap().id, migrated.id);
    }

    #[test]
    fn individual_revocation_persists_and_global_revocation_still_clears_every_device() {
        let dir = Scratch::new();
        let file = dir.0.join("clients.json");
        let shared = Shared::with_store(Some(file.clone())).unwrap();
        let first = paired(&shared);
        let second = paired(&shared);
        let first_id = shared
            .auth
            .lock()
            .unwrap()
            .clients
            .get(&digest(first.as_bytes()))
            .unwrap()
            .id
            .clone();

        shared.revoke_client(&first_id).unwrap();
        assert!(!shared.auth.lock().unwrap().allowed(&first));
        assert!(shared.auth.lock().unwrap().allowed(&second));
        let restored = Shared::with_store(Some(file)).unwrap();
        assert!(!restored.auth.lock().unwrap().allowed(&first));
        assert!(restored.auth.lock().unwrap().allowed(&second));

        restored.revoke().unwrap();
        assert!(!restored.auth.lock().unwrap().allowed(&second));
    }

    #[test]
    fn remote_control_preferences_migrate_without_an_instance_id() {
        let old = br#"{"enabled":false,"port":8787}"#;
        let preferences: Preferences = serde_json::from_slice(old).unwrap();
        assert!(!preferences.enabled);
        assert_eq!(preferences.port, 8787);
        assert_eq!(preferences.instance_id, None);
    }
    #[test]
    fn remote_request_replay_returns_the_original_ack_without_reapplying_a_command() {
        let mut auth = Auth::default();
        let token = auth.test_token();
        let control = Control {
            request_id: "fixture-command".into(),
            command: Command::Next {
                media: "a".repeat(64),
            },
        };
        assert!(auth.claim(&token, &control).unwrap().is_none());
        assert_eq!(auth.claim(&token, &control).unwrap_err(), "busy");
        auth.finish(&token, &control.request_id, Ok(()));
        assert!(matches!(
            auth.claim(&token, &control).unwrap(),
            Some(Ok(()))
        ));
        let other = Control {
            request_id: control.request_id,
            command: Command::Previous {
                media: "a".repeat(64),
            },
        };
        assert_eq!(auth.claim(&token, &other).unwrap_err(), "invalid");
    }
    #[test]
    fn remote_effect_and_revocation_are_ordered_at_commit() {
        let shared = Arc::new(Shared::default());
        let token = shared.auth.lock().unwrap().test_token();
        let id = shared.client_id_for_token(&token).unwrap();
        let auth = shared.clone();
        let guard: Guard = Arc::new(move || auth.auth.lock().unwrap().allowed(&token));
        let (entered, ready) = std::sync::mpsc::channel();
        let (release, work) = std::sync::mpsc::channel();
        let (start_revoke, started) = std::sync::mpsc::channel();
        let applied = AtomicBool::new(false);
        thread::scope(|scope| {
            let granted = guard.clone();
            let applied_ref = &applied;
            scope.spawn(move || authorized_effect(&granted, || {
                entered.send(()).unwrap();
                work.recv().unwrap();
                applied_ref.store(true, Ordering::Release);
                Ok(())
            }).unwrap());
            ready.recv().unwrap();
            scope.spawn(|| {
                start_revoke.send(()).unwrap();
                shared.revoke_client(&id).unwrap();
                assert!(applied.load(Ordering::Acquire));
            });
            started.recv().unwrap();
            release.send(()).unwrap();
        });
        assert!(authorized_effect::<()>(&guard, || panic!("revoked commit")).is_err());
    }

    #[test]
    fn remote_searches_supersede_only_the_same_device_and_source() {
        let shared = Shared::default();
        let granted: Guard = Arc::new(|| true);
        let local = shared.search_guard("device-a","sqlite-1",granted.clone()).unwrap();
        let plex = shared.search_guard("device-a","plex-1",granted.clone()).unwrap();
        let other = shared.search_guard("device-b","sqlite-1",granted.clone()).unwrap();
        let newer = shared.search_guard("device-a","sqlite-1",granted).unwrap();
        assert!(!local() && newer() && plex() && other());
    }
    #[test]
    fn remote_command_schema_rejects_paths_unknown_actions_invalid_ranges_and_extra_fields() {
        for json in [
            r#"{"action":"seek","media":"x","seconds":1}"#,
            r#"{"action":"volume","value":101}"#,
            r#"{"action":"volume","value":10,"uri":"private/path"}"#,
            r#"{"action":"exec","command":"anything"}"#,
            r#"{"action":"queue_play","index":0,"revision":"obsolete"}"#,
        ] {
            assert!(!serde_json::from_str::<Command>(json).is_ok_and(|v| v.valid()));
        }
        assert!(!Command::Seek {
            media: "a".repeat(64),
            seconds: f64::NAN
        }
        .valid());
        assert!(!Command::Seek {
            media: "a".repeat(64),
            seconds: -1.
        }
        .valid());
        assert!(Command::QueuePlay {
            index: 0,
            revision: format!("q1:{}", "f".repeat(64))
        }
        .valid());
        assert_eq!(public_error("/private/path?token=secret"), "unavailable");
    }
    #[test]
    fn remote_equalizer_draft_commands_validate_bounded_presets_and_revision_tokens() {
        let revision = "a".repeat(64);
        let mut preset = crate::equalizer::flat_preset();
        preset.id = "remote_draft".into();
        preset.name = "Remote draft".into();
        let create = Command::AudioPresetCreate {
            revision: revision.clone(),
            name: "Remote draft".into(),
            source: Some(crate::equalizer::PresetRef::BuiltIn { id: "flat".into() }),
            preset: preset.clone(),
        };
        assert!(create.valid());
        let update = Command::AudioPresetUpdate {
            revision: revision.clone(),
            id: preset.id.clone(),
            preset: preset.clone(),
        };
        assert!(update.valid());

        let mut invalid = preset.clone();
        invalid.bands[0].gain_db = f64::NAN;
        assert!(!Command::AudioPresetCreate {
            revision: revision.clone(), name: "Remote draft".into(), source: None, preset: invalid.clone(),
        }.valid());
        assert!(!Command::AudioPresetUpdate {
            revision: revision.clone(), id: preset.id.clone(), preset: invalid,
        }.valid());
        assert!(!Command::AudioPresetCreate {
            revision: revision.clone(), name: "  ".into(), source: None, preset: preset.clone(),
        }.valid());
        assert!(!Command::AudioPresetCreate {
            revision: "stale".into(), name: "Remote draft".into(), source: None, preset: preset.clone(),
        }.valid());
        assert!(!Command::AudioPresetUpdate {
            revision, id: "different".into(), preset,
        }.valid());
    }

    #[test]
    fn remote_cached_telemetry_becomes_unavailable_without_background_player_reads() {
        let shared = Shared::default();
        assert!(!shared.snapshot().available);
        *shared.snapshot.lock().unwrap() = Some(Stamped {
            snapshot: Snapshot {
                schema: 1,
                available: true,
                volume_writable: true,
                ..Snapshot::default()
            },
            at: Instant::now() - Duration::from_secs(7),
        });
        assert!(!shared.snapshot().available);
        assert!(!shared.snapshot().volume_writable);
    }
    struct Scratch(std::path::PathBuf);
    impl Scratch {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!(
                "sonante-remote-auth-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn paired(shared: &Shared) -> String {
        let code = {
            let mut auth = shared.auth.lock().unwrap();
            auth.begin().unwrap();
            auth.pair.as_ref().unwrap().code.clone()
        };
        shared.pair(&code, "Firefox on Linux", None).unwrap()
    }
    #[test]
    fn remote_saved_grant_survives_restart_without_storing_bearer_and_revocation_survives_restart()
    {
        let dir = Scratch::new();
        let file = dir.0.join("clients.json");
        let first = Shared::with_store(Some(file.clone())).unwrap();
        let token = paired(&first);
        let bytes = std::fs::read_to_string(&file).unwrap();
        assert!(!bytes.contains(&token));
        assert!(bytes.contains(&digest(token.as_bytes())));
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        drop(first);
        let restored = Shared::with_store(Some(file.clone())).unwrap();
        assert!(restored.auth.lock().unwrap().allowed(&token));
        assert!(restored.auth.lock().unwrap().pair.is_none());
        restored.revoke().unwrap();
        assert!(!restored.auth.lock().unwrap().allowed(&token));
        drop(restored);
        assert!(!Shared::with_store(Some(file))
            .unwrap()
            .auth
            .lock()
            .unwrap()
            .allowed(&token));
    }
    #[test]
    fn equipment_name_persists_without_touching_instance_or_grants() {
        let dir = Scratch::new();
        let config_path = dir.0.join("config.json");
        let clients_path = dir.0.join("remote-clients.json");
        let prefs_path = dir.0.join("remote-control.json");
        let shared = Shared::with_store(Some(clients_path.clone())).unwrap();
        let token = paired(&shared);
        let clients = std::fs::read(&clients_path).unwrap();
        let prefs = serde_json::to_vec(&Preferences {
            enabled: true, port: 8222, instance_id: Some("a".repeat(32)),
        }).unwrap();
        std::fs::write(&prefs_path, &prefs).unwrap();

        let mut config = crate::config::AppConfig::default();
        config.equipment_name = normalize_equipment_name(Some("  Sonante — Sala  ")).unwrap();
        config.save_to_path(&config_path).unwrap();
        assert_eq!(crate::config::AppConfig::load_from_path(&config_path).unwrap().equipment_name, Some("Sonante — Sala".into()));
        assert!(normalize_equipment_name(Some("line\nbreak")).is_err());
        assert!(normalize_equipment_name(Some(&"x".repeat(49))).is_err());
        assert_eq!(normalize_equipment_name(Some(" ")).unwrap(), None);
        assert_eq!(std::fs::read(prefs_path).unwrap(), prefs);
        assert_eq!(std::fs::read(&clients_path).unwrap(), clients);
        assert!(Shared::with_store(Some(clients_path)).unwrap().auth.lock().unwrap().allowed(&token));
    }

    #[test]
    fn migrated_inactive_remote_load_and_explicit_reactivation_keep_admitted_grants() {
        let dir = Scratch::new();
        let clients = dir.0.join("remote-clients.json");
        let prefs = dir.0.join("remote-control.json");
        let config = crate::config::AppConfig {
            first_run: false,
            usage_mode: crate::config::UsageMode::Simple,
            experimental_features: true,
            ..Default::default()
        };
        config.save_to_path(&dir.0.join("config.json")).unwrap();
        let enabled = Preferences { enabled: true, port: 8222, instance_id: Some("a".repeat(32)) };
        let shared = Shared::with_store(Some(clients.clone())).unwrap();
        let token = paired(&shared);
        let bytes = std::fs::read(&clients).unwrap();
        std::fs::write(&prefs, serde_json::to_vec(&enabled).unwrap()).unwrap();

        crate::usage_mode_migration::migrate(&dir.0).unwrap();
        let migrated: Preferences = serde_json::from_slice(&std::fs::read(&prefs).unwrap()).unwrap();
        let restored = State::default();
        restored.load_inactive_preferences(migrated).unwrap();
        assert!(!restored.enabled.load(Ordering::Acquire));
        let inactive = restored.preferences().unwrap();
        assert!(!inactive.enabled);
        assert_eq!(inactive.port, enabled.port);
        assert_eq!(inactive.instance_id, enabled.instance_id);
        assert_eq!(std::fs::read(&clients).unwrap(), bytes);

        // Simulate a successful explicit enable at the persistence boundary.
        std::fs::write(&prefs, serde_json::to_vec(&enabled).unwrap()).unwrap();
        crate::usage_mode_migration::migrate(&dir.0).unwrap();
        assert!(serde_json::from_slice::<Preferences>(&std::fs::read(prefs).unwrap()).unwrap().enabled);
        assert!(Shared::with_store(Some(clients)).unwrap().auth.lock().unwrap().allowed(&token));
    }
    #[test]
    fn remote_expired_or_malformed_saved_grants_never_authorize_a_device() {
        let dir = Scratch::new();
        let file = dir.0.join("clients.json");
        let shared = Shared::with_store(Some(file.clone())).unwrap();
        let token = paired(&shared);
        let mut records = shared.auth.lock().unwrap().saved();
        records.clients[0].expires_at = unix_now() - 1;
        shared.save(&records).unwrap();
        assert!(!Shared::with_store(Some(file.clone()))
            .unwrap()
            .auth
            .lock()
            .unwrap()
            .allowed(&token));
        for bad in [
            serde_json::json!({"schema":2,"clients":[]}),
            serde_json::json!({"schema":1,"clients":[{"token_hash":"not-a-hash","name":"Fixture","expires_at":unix_now()+10}]}),
            serde_json::json!({"schema":1,"clients":[{"token_hash":"a".repeat(64),"name":"Fixture","expires_at":u64::MAX}]}),
        ] {
            std::fs::write(&file, serde_json::to_vec(&bad).unwrap()).unwrap();
            assert!(Shared::with_store(Some(file.clone())).is_err());
        }
    }
    #[test]
    fn use_renews_the_access_in_the_file_and_never_undoes_a_revocation() {
        use crate::remote_access::Now;
        const DAY: u64 = 24 * 3600;
        let dir = Scratch::new();
        let file = dir.0.join("clients.json");
        let shared = Shared::with_store(Some(file.clone())).unwrap();
        let (used, idle) = (paired(&shared), paired(&shared));
        let start = unix_now();
        let until = |shared: &Shared, token: &str| shared.auth.lock().unwrap().clients.get(&digest(token.as_bytes())).map(|c| c.until);
        let written = || std::fs::read(&file).unwrap();
        let first = written();
        shared.note_use_at(&used, Now { seconds: start + DAY / 2, confirmed: true });
        assert_eq!(written(), first, "the first day writes nothing");
        shared.note_use_at(&used, Now { seconds: start + 2 * DAY, confirmed: true });
        let renewed = written();
        shared.note_use_at(&used, Now { seconds: start + 2 * DAY + 60, confirmed: true });
        assert_eq!(written(), renewed, "one write a day");
        assert_eq!(until(&shared, &used), Some(start + 2 * DAY + CLIENT_LIFETIME));
        assert!(until(&shared, &idle).unwrap() <= start + CLIENT_LIFETIME + 1, "only the device in use is renewed");
        // Survives a restart, and a clock that starts in the past does not lose anyone.
        let again = Shared::with_store(Some(file.clone())).unwrap();
        assert_eq!(until(&again, &used), until(&shared, &used));
        again.note_use_at(&used, Now { seconds: 1_000, confirmed: false });
        assert_eq!(written(), renewed);
        // Written while the date was a year ahead: back to 30 days once it is confirmed.
        again.note_use_at(&used, Now { seconds: start + 20 * DAY, confirmed: true });
        again.auth.lock().unwrap().clients.values_mut().for_each(|c| c.until = start + 365 * DAY + CLIENT_LIFETIME);
        again.note_use_at(&used, Now { seconds: start, confirmed: true });
        assert_eq!((until(&again, &used), until(&again, &idle)), (Some(start + CLIENT_LIFETIME), Some(start + CLIENT_LIFETIME)));
        // Revoked in one instance: the next use does not bring it back.
        let id = again.client_id_for_token(&used).unwrap();
        again.revoke_client(&id).unwrap();
        again.note_use_at(&used, Now { seconds: start + 5 * DAY, confirmed: true });
        assert_eq!(until(&again, &used), None);
        assert!(!String::from_utf8(written()).unwrap().contains(&digest(used.as_bytes())));
    }
    #[test]
    fn on_an_appliance_only_a_revocation_ends_an_idle_access_and_the_file_keeps_its_dates() {
        use crate::remote_access::Now;
        const DAY: u64 = 24 * 3600;
        let dir = Scratch::new();
        let file = dir.0.join("clients.json");
        let start = unix_now();
        let tokens = {
            let shared = Shared::with_store(Some(file.clone())).unwrap();
            let tokens = (0..8).map(|_| paired(&shared)).collect::<Vec<_>>();
            // Two of them were last used 400 and 31 days ago.
            for (n, days) in [(0, 400), (1, 31)] {
                shared.auth.lock().unwrap().clients.get_mut(&digest(tokens[n].as_bytes())).unwrap().until = start - days * DAY + CLIENT_LIFETIME;
            }
            let saved = shared.auth.lock().unwrap().saved();
            shared.save(&saved).unwrap();
            tokens
        };
        let written = std::fs::read(&file).unwrap();
        let shared = Shared::with_store(Some(file.clone())).unwrap();
        let allowed = |n: usize| shared.auth.lock().unwrap().allowed(&tokens[n]);
        assert_eq!((allowed(0), allowed(1), allowed(2)), (false, false, true), "Desktop: 30 days");
        shared.keep_idle(true);
        assert!((0..8).all(allowed), "Appliance: idle for more than a year and still allowed");
        assert_eq!(std::fs::read(&file).unwrap(), written, "changing the interface writes nothing");

        // The device that is used counts as used today, also for the Desktop and for 0.9.0, which
        // refuses the whole file if one date is more than 30 days ahead.
        shared.note_use_at(&tokens[0], Now { seconds: start, confirmed: true });
        shared.keep_idle(false);
        assert_eq!((allowed(0), allowed(1)), (true, false), "back on the Desktop: only the one used in the last 30 days");
        let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert!(saved["clients"].as_array().unwrap().iter().all(|c| c["expires_at"].as_u64().unwrap() <= unix_now() + CLIENT_LIFETIME
            && c.as_object().unwrap().len() == 4));

        // Nobody loses the place for not being used, and a revocation still ends the access.
        shared.keep_idle(true);
        let pair = |shared: &Shared| {
            let code = { let mut auth = shared.auth.lock().unwrap(); auth.begin().unwrap(); auth.pair.as_ref().unwrap().code.clone() };
            shared.pair(&code, "New", None)
        };
        assert_eq!(pair(&shared).unwrap_err(), "device_limit");
        let id = shared.client_id_for_token(&tokens[1]).unwrap();
        shared.revoke_client(&id).unwrap();
        assert!(!allowed(1));
        shared.note_use_at(&tokens[1], Now { seconds: start, confirmed: true });
        assert!(!allowed(1) && pair(&shared).is_ok());
        shared.revoke().unwrap();
        assert!(!(0..8).any(allowed));
    }
    #[test]
    fn an_expired_device_stays_in_the_file_and_gives_its_place_to_a_new_one() {
        let dir = Scratch::new();
        let file = dir.0.join("clients.json");
        let shared = Shared::with_store(Some(file.clone())).unwrap();
        let tokens = (0..8).map(|_| paired(&shared)).collect::<Vec<_>>();
        shared.auth.lock().unwrap().clients.get_mut(&digest(tokens[3].as_bytes())).unwrap().until = unix_now() - 1;
        let saved = shared.auth.lock().unwrap().saved();
        shared.save(&saved).unwrap();
        let shared = Shared::with_store(Some(file)).unwrap();
        assert_eq!(shared.auth.lock().unwrap().clients.len(), 8);
        assert!(!shared.auth.lock().unwrap().allowed(&tokens[3]));
        let new = paired(&shared);
        let auth = shared.auth.lock().unwrap();
        assert!(auth.allowed(&new) && !auth.clients.contains_key(&digest(tokens[3].as_bytes())));
        assert!(tokens.iter().enumerate().filter(|(n, _)| *n != 3).all(|(_, t)| auth.allowed(t)));
    }
    #[test]
    fn remote_failed_credential_write_never_authorizes_or_returns_a_new_grant() {
        let dir = Scratch::new();
        let parent = dir.0.join("not-a-directory");
        std::fs::write(&parent, b"fixture").unwrap();
        let shared = Shared {
            credential_path: Some(parent.join("clients.json")),
            ..Shared::default()
        };
        let code = {
            let mut auth = shared.auth.lock().unwrap();
            auth.begin().unwrap();
            auth.pair.as_ref().unwrap().code.clone()
        };
        assert!(shared.pair(&code, "Fixture", None).is_err());
        assert!(shared.auth.lock().unwrap().clients.is_empty());
    }
    #[test]
    fn remote_disabling_an_inactive_listener_also_revokes_saved_devices() {
        struct SavedBackend(std::path::PathBuf);
        impl Backend for SavedBackend {
            fn active(&self) -> bool {
                false
            }
            fn credential_path(&self) -> Option<std::path::PathBuf> {
                Some(self.0.clone())
            }
            fn queue(&self, _: usize) -> Result<QueuePage, String> {
                panic!("no player work")
            }
            fn control(&self, _: Command, _: Guard) -> Result<(), String> {
                panic!("no player work")
            }
            fn artwork(&self, _: &str, _: Guard) -> Result<Option<(String, Vec<u8>)>, String> {
                panic!("no player work")
            }
            fn queue_artwork(&self, _: &str, _: Guard) -> Result<Option<(String, Vec<u8>)>, String> {
                panic!("no player work")
            }
        }
        let dir = Scratch::new();
        let file = dir.0.join("clients.json");
        let shared = Shared::with_store(Some(file.clone())).unwrap();
        let token = paired(&shared);
        drop(shared);
        let state = State::default();
        state
            .configure(
                Preferences {
                    enabled: false,
                    port: DEFAULT_PORT,
                    instance_id: None,
                },
                Arc::new(SavedBackend(file.clone())),
            )
            .unwrap();
        assert!(state.shared().is_none());
        assert!(!state.enabled.load(Ordering::Acquire));
        assert!(!Shared::with_store(Some(file))
            .unwrap()
            .auth
            .lock()
            .unwrap()
            .allowed(&token));
    }
}
