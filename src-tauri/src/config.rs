use serde::{Deserialize, Serialize};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq, Eq)]
pub enum ConfigSaveError {
    BeforeRename(String),
    AfterRenameUnconfirmed(String),
}

impl ConfigSaveError {
    pub(crate) fn into_cause(self) -> String {
        match self {
            Self::BeforeRename(cause) | Self::AfterRenameUnconfirmed(cause) => cause,
        }
    }
}

impl From<String> for ConfigSaveError {
    fn from(cause: String) -> Self {
        Self::BeforeRename(cause)
    }
}

impl std::fmt::Display for ConfigSaveError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BeforeRename(cause) => {
                write!(formatter, "config.json não foi substituído: {cause}")
            }
            Self::AfterRenameUnconfirmed(cause) => write!(
                formatter,
                "CONFIG_PERSISTENCE_UNCERTAIN: Estado incerto de config.json: a substituição pode ter ocorrido, mas a validação ou sincronização pós-rename falhou; commit e durabilidade não confirmados. {cause}"
            ),
        }
    }
}

impl std::error::Error for ConfigSaveError {}

// A declared volume policy for this configured route, never evidence of DAC
// identity, physical volume, or a new process's observed software gain.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct DirectVolumeChoice {
    pub version: u8,
    pub endpoint: String,
    pub dop_enabled: bool,
}

fn is_false(value: &bool) -> bool { !*value }

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CoordinatedAudioMode {
    Direct,
    Equalizer,
}

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
pub struct EnabledSources {
    pub local: bool, pub plex: bool, pub navidrome: bool,
    /// Off until chosen; while off the file keeps the shape older versions wrote.
    #[serde(default, skip_serializing_if = "is_false")]
    pub jellyfin: bool,
}
impl Default for EnabledSources {
    fn default() -> Self { Self { local: true, plex: true, navidrome: true, jellyfin: false } }
}
#[derive(Debug, Default, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UsageMode { #[default] Full, Simple }
fn is_full_mode(value: &UsageMode) -> bool { *value == UsageMode::Full }

/// Which layout the user chose. Absent in `config.json` means the historical
/// default (Desktop) or a profile that has not migrated its old browser-side choice yet.
#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InterfaceMode { Desktop, Appliance }

/// Order of the albums last chosen in each source. An absent, unknown or
/// malformed value means the default order and never refuses the configuration.
#[derive(Debug, Serialize, Clone, Default, PartialEq, Eq)]
pub struct LibrarySort {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plex: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub navidrome: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub jellyfin: Option<String>,
}

impl LibrarySort {
    /// The same lists as `albumSorts` in src/utils/sourceCapabilities.ts.
    fn accepted(source: &str) -> &'static [&'static str] {
        match source {
            "local" => &["added-newest", "added-oldest", "album-asc", "album-desc", "artist-asc", "artist-desc", "year-newest", "year-oldest"],
            "plex" => &["added_recent", "album_asc", "album_desc", "artist_asc", "artist_desc", "year_desc", "year_asc"],
            "navidrome" => &["recent", "name"],
            "jellyfin" => &["recent", "name", "artist", "year"],
            _ => &[],
        }
    }

    fn is_empty(&self) -> bool { *self == Self::default() }

    fn set(&mut self, source: &str, order: &str) -> Result<(), String> {
        if !Self::accepted(source).contains(&order) {
            return Err("LIBRARY_SORT_INVALID".into());
        }
        let field = match source { "local" => &mut self.local, "plex" => &mut self.plex, "jellyfin" => &mut self.jellyfin, _ => &mut self.navidrome };
        *field = Some(order.into());
        Ok(())
    }
}

impl<'de> Deserialize<'de> for LibrarySort {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        let mut sort = Self::default();
        for source in ["local", "plex", "navidrome", "jellyfin"] {
            if let Some(order) = value.get(source).and_then(serde_json::Value::as_str) {
                let _ = sort.set(source, order);
            }
        }
        Ok(sort)
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct AppConfig {
    #[serde(default, skip_serializing_if = "is_full_mode")]
    pub usage_mode: UsageMode,
    // Omitted when absent so legacy recovery fingerprints keep their shape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interface_mode: Option<InterfaceMode>,
    #[serde(default, skip_serializing_if = "LibrarySort::is_empty")]
    pub library_sort: LibrarySort,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub equipment_name: Option<String>,
    // Omission preserves the serialized shape of legacy recovery fingerprints.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sources: Option<EnabledSources>,
    // False is omitted to preserve legacy recovery configuration fingerprints.
    #[serde(default, skip_serializing_if = "is_false")]
    pub experimental_features: bool,
    #[serde(default = "default_first_run")]
    pub first_run: bool,
    pub alsa_device: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direct_volume_choice: Option<DirectVolumeChoice>,
    // Preserve the serialized shape used by legacy durable recovery fingerprints.
    #[serde(default, skip_serializing_if = "is_false")]
    pub direct_muted: bool,
    // Missing means this profile still follows the historical Desktop restore
    // rules. Only the coordinated mode operation writes this preference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coordinated_audio_mode: Option<CoordinatedAudioMode>,
    // Explicit consent for DSD-to-PCM conversion while coordinated EQ is active.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dsd_to_pcm_authorized: Option<bool>,
    
    // Múltiplas pastas locais
    #[serde(default)]
    pub local_folders: Vec<String>,
    #[serde(default = "default_online_artwork_enabled")]
    pub online_artwork_enabled: bool,

    // Plex
    #[serde(default)]
    pub plex_server_id: Option<String>,
    #[serde(default)]
    pub plex_server_name: Option<String>,
    // Rota legada mantida para compatibilidade; não representa a identidade do servidor.
    pub plex_url: String,
    pub plex_token: String,
    pub playback_mode: String,      // "http" ou "local"
    pub local_mount_path: String,   // Legado / montagem Plex
    pub remote_share_path: String,  // Caminho no servidor Plex
    
    // Audiófilo
    #[serde(default = "default_audio_output_type")]
    pub audio_output_type: String,
    #[serde(default = "default_dop")]
    pub dop_enabled: bool,
    #[serde(default = "default_buffer_size")]
    pub audio_buffer_size_kb: u32,
    #[serde(default = "default_replay_gain")]
    pub replay_gain: String,
}

fn default_first_run() -> bool {
    true
}

fn default_online_artwork_enabled() -> bool {
    true
}

fn default_audio_output_type() -> String {
    "alsa".to_string()
}

fn default_dop() -> bool {
    true
}

fn default_buffer_size() -> u32 {
    16384
}

fn default_replay_gain() -> String {
    "off".to_string()
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            usage_mode: UsageMode::Full,
            interface_mode: None,
            library_sort: LibrarySort::default(),
            equipment_name: None,
            first_run: true,
            sources: None,
            experimental_features: false,
            alsa_device: "default".to_string(),
            direct_volume_choice: None, direct_muted:false,
            coordinated_audio_mode: None,
            dsd_to_pcm_authorized: None,
            audio_output_type: "pipewire".to_string(),
            local_folders: Vec::new(),
            online_artwork_enabled: true,
            plex_server_id: None,
            plex_server_name: None,
            plex_url: "".to_string(),
            plex_token: "".to_string(),
            playback_mode: "http".to_string(),
            local_mount_path: "".to_string(),
            remote_share_path: "".to_string(),
            dop_enabled: true,
            audio_buffer_size_kb: 16384,
            replay_gain: "off".to_string(),
        }
    }
}

impl AppConfig {
    pub(crate) fn full_mode(&self) -> bool { self.usage_mode == UsageMode::Full }

    pub(crate) fn direct_context(&self) -> Option<DirectVolumeChoice> {
        (crate::audio_route::interpret_legacy_route(&self.audio_output_type, &self.alsa_device).route.access
            == crate::audio_route::AudioAccess::Exclusive)
            .then(||DirectVolumeChoice {version:1,endpoint:self.alsa_device.clone(),dop_enabled:self.dop_enabled})
    }
    pub(crate) fn confirmed_direct_choice(&self) -> Option<DirectVolumeChoice> {
        self.direct_context().filter(|context| self.direct_volume_choice.as_ref()==Some(context))
    }
    pub(crate) fn validate_direct_choice(&self) -> Result<(),String> {
        if self.direct_volume_choice.is_some() && self.confirmed_direct_choice().is_none() {
            Err("DIRECT_VOLUME_CONTEXT_CHANGED".into())
        } else {Ok(())}
    }
    pub(crate) fn config_path_for_commands() -> PathBuf { Self::config_path() }

    fn config_path() -> PathBuf {
        crate::persistence::sonante_config_dir().join("config.json")
    }

    pub fn load() -> Result<Self, String> {
        Self::load_from_path(&Self::config_path())
    }

    pub(crate) fn load_from_path(path: &Path) -> Result<Self, String> {
        crate::persistence::prepare_private_file_for_load(path, "config.json")?;
        let content = match fs::read(path) {
            Ok(content) => content,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(format!("Falha ao ler config.json: {error}")),
        };
        let mut cfg: Self = serde_json::from_slice(&content)
            .map_err(|error| format!("config.json contém dados inválidos e foi preservado: {error}"))?;
        cfg.apply_legacy_migrations();
        Ok(cfg)
    }

    /// Read only roots explicitly stored in the public config file. In
    /// particular, do not treat `local_mount_path` as a Local library root:
    /// older profiles also used it as a Plex mount point.
    pub(crate) fn load_stored_local_folders() -> Result<Vec<String>, String> {
        Self::load_stored_local_folders_from_path(&Self::config_path())
    }

    fn load_stored_local_folders_from_path(path: &Path) -> Result<Vec<String>, String> {
        crate::persistence::prepare_private_file_for_load(path, "config.json")?;
        let content = match fs::read(path) {
            Ok(content) => content,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(format!("Falha ao ler config.json: {error}")),
        };
        #[derive(Deserialize)]
        struct StoredLocalFolders {
            #[serde(default)]
            local_folders: Vec<String>,
        }
        serde_json::from_slice::<StoredLocalFolders>(&content)
            .map(|stored| stored.local_folders)
            .map_err(|error| format!("config.json contém dados inválidos e foi preservado: {error}"))
    }

    pub fn save(&self) -> Result<(), ConfigSaveError> {
        self.save_to_path(&Self::config_path())
    }

    pub(crate) fn save_to_path(&self, path: &Path) -> Result<(), ConfigSaveError> {
        // Nunca substitua um arquivo existente que não pôde ser carregado.
        Self::load_from_path(path)?;
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        crate::persistence::atomic_write_private_synced(path, json.as_bytes(), "config.json")
    }

    /// Writes only the interface mode. The file must still equal `self` (nobody
    /// else saved meanwhile) and the profile must have finished first run: the
    /// first-run wizard sends its choice inside its own atomic save instead.
    pub(crate) fn save_interface_mode_to_path(&self, path: &Path, mode: InterfaceMode) -> Result<AppConfig, String> {
        if self.first_run {
            return Err("INTERFACE_MODE_FIRST_RUN".into());
        }
        if &Self::load_from_path(path)? != self {
            return Err("INTERFACE_MODE_CONFIG_CHANGED".into());
        }
        let mut next = self.clone();
        next.interface_mode = Some(mode);
        if next != *self {
            next.save_to_path(path).map_err(ConfigSaveError::into_cause)?;
        }
        Ok(next)
    }

    /// Writes only the album order of one source, under the same conditions as
    /// the interface mode.
    pub(crate) fn save_library_sort_to_path(&self, path: &Path, source: &str, order: &str) -> Result<AppConfig, String> {
        if self.first_run {
            return Err("LIBRARY_SORT_FIRST_RUN".into());
        }
        let mut next = self.clone();
        next.library_sort.set(source, order)?;
        if &Self::load_from_path(path)? != self {
            return Err("LIBRARY_SORT_CONFIG_CHANGED".into());
        }
        if next != *self {
            next.save_to_path(path).map_err(ConfigSaveError::into_cause)?;
        }
        Ok(next)
    }

    /// The order has its own command; an ordinary Save never changes it.
    pub(crate) fn keep_library_sort_from(&mut self, observed: &AppConfig) {
        self.library_sort = observed.library_sort.clone();
    }

    pub(crate) fn keep_interface_mode_from(&mut self, observed: &AppConfig) {
        if !observed.first_run {
            self.interface_mode = observed.interface_mode;
        }
    }

    pub(crate) fn apply_legacy_migrations(&mut self) {
        // Migra configurações antigas com local_mount_path único para local_folders.
        if self.local_folders.is_empty() && !self.local_mount_path.is_empty() {
            self.local_folders.push(self.local_mount_path.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEST_ID: AtomicU64 = AtomicU64::new(0);

    fn test_path() -> PathBuf {
        let id = NEXT_TEST_ID.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("sonante-config-{}-{id}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        dir.join("config.json")
    }

    fn remove_test_path(path: &Path) {
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    const LEGACY_CONFIG: &str = r#"{
        "first_run": false,
        "alsa_device": "default",
        "local_folders": [],
        "plex_url": "https://legacy-route.example.invalid:32400",
        "plex_token": "TEST_ACCOUNT_TOKEN",
        "playback_mode": "http",
        "local_mount_path": "/media/plex",
        "remote_share_path": "/music",
        "audio_output_type": "pipewire",
        "dop_enabled": false,
        "audio_buffer_size_kb": 8192,
        "replay_gain": "off"
    }"#;

    #[test]
    fn usage_modes_preserve_legacy_fingerprints_audio_and_beta_choice() {
        let legacy: AppConfig = serde_json::from_str(LEGACY_CONFIG).unwrap();
        assert!(legacy.full_mode());
        assert!(AppConfig::default().full_mode());
        let original = serde_json::to_vec(&legacy).unwrap();
        assert!(!String::from_utf8_lossy(&original).contains("usage_mode"));
        let explicit = LEGACY_CONFIG.replacen('{', "{\"usage_mode\":\"full\",", 1);
        assert_eq!(serde_json::to_vec(&serde_json::from_str::<AppConfig>(&explicit).unwrap()).unwrap(), original);
        for route in ["pipewire", "alsa"] {
            let mut full = legacy.clone(); full.audio_output_type = route.into(); full.experimental_features = true;
            let mut simple = full.clone(); simple.usage_mode = UsageMode::Simple;
            assert!(simple.experimental_features);
            assert!(!crate::route_save_resume_requested(&full, &simple));
            let decoded: AppConfig = serde_json::from_slice(&serde_json::to_vec(&simple).unwrap()).unwrap();
            assert_eq!(decoded, simple);
            let mut restored = decoded; restored.usage_mode = UsageMode::Full;
            assert_eq!(restored, full);
        }
    }

    #[test]
    fn coordinated_audio_preferences_remain_optional_for_legacy_and_persist_when_selected() {
        let legacy: AppConfig = serde_json::from_str(LEGACY_CONFIG).unwrap();
        assert_eq!(legacy.coordinated_audio_mode, None);
        assert_eq!(legacy.dsd_to_pcm_authorized, None);
        let legacy_json = serde_json::to_string(&legacy).unwrap();
        assert!(!legacy_json.contains("coordinated_audio_mode"));
        assert!(!legacy_json.contains("dsd_to_pcm_authorized"));

        for (mode, authorized) in [
            (CoordinatedAudioMode::Direct, Some(false)),
            (CoordinatedAudioMode::Equalizer, Some(true)),
        ] {
            let mut selected = legacy.clone();
            selected.coordinated_audio_mode = Some(mode);
            selected.dsd_to_pcm_authorized = authorized;
            let encoded = serde_json::to_vec(&selected).unwrap();
            let reopened: AppConfig = serde_json::from_slice(&encoded).unwrap();
            assert_eq!(reopened, selected);
            let path = test_path();
            selected.save_to_path(&path).unwrap();
            let reopened = AppConfig::load_from_path(&path).unwrap();
            assert_eq!(reopened.coordinated_audio_mode, selected.coordinated_audio_mode);
            assert_eq!(reopened.dsd_to_pcm_authorized, selected.dsd_to_pcm_authorized);
            assert_eq!(reopened.audio_output_type, selected.audio_output_type);
            remove_test_path(&path);
        }
    }

    #[test]
    fn legacy_coordinated_preference_shapes_load_and_shared_stays_additive() {
        // 0.8.5 encodings: absent, null, a stale equalizer, and a Direct profile.
        let legacy: AppConfig = serde_json::from_str(LEGACY_CONFIG).unwrap();
        let mut value = serde_json::to_value(&legacy).unwrap();
        let object = value.as_object_mut().unwrap();
        object.remove("coordinated_audio_mode");
        assert_eq!(serde_json::from_value::<AppConfig>(value.clone()).unwrap().coordinated_audio_mode, None);
        value["coordinated_audio_mode"] = serde_json::Value::Null;
        assert_eq!(serde_json::from_value::<AppConfig>(value.clone()).unwrap().coordinated_audio_mode, None);
        value["coordinated_audio_mode"] = "equalizer".into();
        value["audio_output_type"] = "pipewire".into();
        let stale: AppConfig = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(stale.coordinated_audio_mode, Some(CoordinatedAudioMode::Equalizer));
        value["coordinated_audio_mode"] = "direct".into();
        value["audio_output_type"] = "alsa".into();
        assert_eq!(serde_json::from_value::<AppConfig>(value.clone()).unwrap().coordinated_audio_mode, Some(CoordinatedAudioMode::Direct));
        // Shared is the absence of a preference: clearing it omits the key, so 0.8.5 reads it unchanged.
        let mut shared = stale; shared.coordinated_audio_mode = None;
        assert!(!serde_json::to_string(&shared).unwrap().contains("coordinated_audio_mode"));
        // A future value is not introduced: an unknown mode is rejected, never silently mapped.
        value["coordinated_audio_mode"] = "shared".into();
        assert!(serde_json::from_value::<AppConfig>(value).is_err());
    }

    #[test]
    fn stored_local_roots_exclude_the_legacy_plex_mount_fallback() {
        let path = test_path();
        fs::write(path.as_path(), br#"{"local_mount_path":"/fixture/plex"}"#).unwrap();
        assert!(AppConfig::load_stored_local_folders_from_path(&path).unwrap().is_empty());
        fs::write(path.as_path(), br#"{"local_mount_path":"/fixture/plex","local_folders":["/fixture/music"]}"#).unwrap();
        assert_eq!(AppConfig::load_stored_local_folders_from_path(&path).unwrap(), vec!["/fixture/music"]);
        remove_test_path(&path);
    }

    #[test]
    fn experimental_features_are_opt_in_and_preserve_legacy_fingerprints() {
        let legacy: AppConfig = serde_json::from_str(LEGACY_CONFIG).unwrap();
        assert!(!legacy.experimental_features);
        assert!(!AppConfig::default().experimental_features);
        let original = serde_json::to_vec(&legacy).unwrap();
        assert!(!String::from_utf8_lossy(&original).contains("experimental_features"));
        let mut enabled = legacy.clone(); enabled.experimental_features = true;
        assert!(!crate::route_save_resume_requested(&legacy, &enabled));
        assert!(!crate::is_local_folders_only_change(&legacy, &enabled));
        let encoded = serde_json::to_vec(&enabled).unwrap();
        assert!(serde_json::from_slice::<AppConfig>(&encoded).unwrap().experimental_features);
        enabled.experimental_features = false;
        assert_eq!(serde_json::to_vec(&enabled).unwrap(), original);
        let explicit_false = LEGACY_CONFIG.replacen('{', "{\"experimental_features\":false,", 1);
        assert_eq!(crate::managed_save_intent::recovery_config_hash(explicit_false.as_bytes()).unwrap(), crate::managed_save_intent::recovery_config_hash(LEGACY_CONFIG.as_bytes()).unwrap());
    }
    #[test]
    fn legacy_recovery_fingerprint_omits_absent_direct_metadata() {
        use sha2::{Digest, Sha256};
        let mut cfg: AppConfig=serde_json::from_str(LEGACY_CONFIG).unwrap();
        cfg.apply_legacy_migrations();
        let serialized=serde_json::to_vec(&cfg).unwrap();
        let text=std::str::from_utf8(&serialized).unwrap();
        assert!(!text.contains("direct_volume_choice"));
        assert!(!text.contains("direct_muted"));
        let expected: [u8;32]=Sha256::digest(&serialized).into();
        assert_eq!(crate::managed_save_intent::recovery_config_hash(LEGACY_CONFIG.as_bytes()).unwrap(),expected);
        let explicit_false=LEGACY_CONFIG.replacen('{',"{\"direct_muted\":false,",1);
        assert_eq!(crate::managed_save_intent::recovery_config_hash(explicit_false.as_bytes()).unwrap(),expected);
        cfg.direct_muted=true;
        let muted=serde_json::to_vec(&cfg).unwrap();
        assert_ne!(crate::managed_save_intent::recovery_config_hash(&muted).unwrap(),expected);
        assert!(serde_json::from_slice::<AppConfig>(&muted).unwrap().direct_muted);
    }

    #[test]
    fn direct_choice_migration_is_context_bound_and_mute_survives_durable_reopen() {
        let path=test_path();let mut cfg=AppConfig::default();cfg.first_run=false;cfg.audio_output_type="alsa".into();cfg.alsa_device="hw:CARD=Fixture,DEV=0".into();
        assert!(cfg.confirmed_direct_choice().is_none());
        cfg.direct_volume_choice=cfg.direct_context();cfg.direct_muted=true;cfg.validate_direct_choice().unwrap();cfg.save_to_path(&path).unwrap();
        let loaded=AppConfig::load_from_path(&path).unwrap();assert_eq!(loaded.confirmed_direct_choice(),cfg.direct_context());assert!(loaded.direct_muted);
        for changed in ["endpoint","dop","version","shared"] {
            let mut other=loaded.clone();match changed {"endpoint"=>other.alsa_device="hw:CARD=Other,DEV=0".into(),"dop"=>other.dop_enabled=!other.dop_enabled,"version"=>other.direct_volume_choice.as_mut().unwrap().version=2,_=>other.audio_output_type="pipewire".into()}
            assert!(other.confirmed_direct_choice().is_none());assert!(other.validate_direct_choice().is_err());
        }
        assert_eq!(AppConfig::load_from_path(&path).unwrap(),loaded);remove_test_path(&path);
    }

    #[test]
    fn absent_file_loads_defaults() {
        let path = test_path();
        assert_eq!(AppConfig::load_from_path(&path).unwrap(), AppConfig::default());
        remove_test_path(&path);
    }

    #[test]
    fn save_to_path_creates_and_replaces_config() {
        let path = test_path();
        let mut config = AppConfig::default();
        config.save_to_path(&path).unwrap();
        assert_eq!(AppConfig::load_from_path(&path).unwrap(), config);

        config.first_run = false;
        config.local_folders = vec!["/media/music".to_string()];
        config.save_to_path(&path).unwrap();
        assert_eq!(AppConfig::load_from_path(&path).unwrap(), config);
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        remove_test_path(&path);
    }

    #[test]
    fn defaults_are_portable_for_first_run() {
        let config = AppConfig::default();

        assert!(config.first_run);
        assert_eq!(config.audio_output_type, "pipewire");
        assert_eq!(config.alsa_device, "default");
        assert!(config.plex_url.is_empty());
        assert!(config.online_artwork_enabled);
    }

    #[test]
    fn valid_040_config_preserves_roots_and_plex() {
        let path = test_path();
        fs::write(&path, LEGACY_CONFIG).unwrap();
        let config = AppConfig::load_from_path(&path).unwrap();
        assert_eq!(config.local_folders, vec!["/media/plex"]);
        assert_eq!(config.plex_url, "https://legacy-route.example.invalid:32400");
        assert_eq!(config.plex_token, "TEST_ACCOUNT_TOKEN");
        assert!(config.online_artwork_enabled);
        remove_test_path(&path);
    }

    #[test]
    fn invalid_json_is_an_error_and_cannot_be_overwritten() {
        let path = test_path();
        let original = b"{invalid config bytes";
        fs::write(&path, original).unwrap();
        assert!(AppConfig::load_from_path(&path).is_err());
        assert!(matches!(
            AppConfig::default().save_to_path(&path),
            Err(ConfigSaveError::BeforeRename(_))
        ));
        assert_eq!(fs::read(&path).unwrap(), original);
        remove_test_path(&path);
    }

    #[test]
    fn existing_unreadable_config_is_an_error() {
        let path = test_path();
        fs::create_dir(&path).unwrap();
        assert!(AppConfig::load_from_path(&path).is_err());
        assert!(matches!(
            AppConfig::default().save_to_path(&path),
            Err(ConfigSaveError::BeforeRename(_))
        ));
        remove_test_path(&path);
    }

    #[test]
    fn legacy_config_without_server_identity_still_deserializes() {
        let config: AppConfig = serde_json::from_str(LEGACY_CONFIG).unwrap();

        assert_eq!(config.plex_server_id, None);
        assert_eq!(config.plex_server_name, None);
        assert_eq!(
            config.plex_url,
            "https://legacy-route.example.invalid:32400"
        );
        assert_eq!(config.plex_token, "TEST_ACCOUNT_TOKEN");
    }

    #[test]
    fn server_identity_fields_survive_config_roundtrip() {
        let mut config = AppConfig::default();
        config.plex_server_id = Some("fixture-machine-id".to_string());
        config.plex_server_name = Some("Fixture Music Server".to_string());

        let serialized = serde_json::to_string(&config).unwrap();
        let restored: AppConfig = serde_json::from_str(&serialized).unwrap();

        assert_eq!(restored.plex_server_id, config.plex_server_id);
        assert_eq!(restored.plex_server_name, config.plex_server_name);
        assert_eq!(restored.plex_url, config.plex_url);
        assert_eq!(restored.plex_token, config.plex_token);
    }

    #[test]
    fn legacy_migration_does_not_change_plex_server_or_route() {
        let mut config: AppConfig = serde_json::from_str(LEGACY_CONFIG).unwrap();
        let original_url = config.plex_url.clone();
        let original_token = config.plex_token.clone();

        config.apply_legacy_migrations();

        assert_eq!(config.plex_server_id, None);
        assert_eq!(config.plex_server_name, None);
        assert_eq!(config.plex_url, original_url);
        assert_eq!(config.plex_token, original_token);
        assert_eq!(config.local_folders, vec!["/media/plex"]);
    }

    // -- interface mode in config.json ---------------------------------------------------

    fn finished_config() -> AppConfig {
        let mut config: AppConfig = serde_json::from_str(LEGACY_CONFIG).unwrap();
        config.first_run = false;
        config
    }

    #[test]
    fn an_absent_interface_mode_keeps_the_legacy_shape_and_fingerprint() {
        let legacy: AppConfig = serde_json::from_str(LEGACY_CONFIG).unwrap();
        assert_eq!(legacy.interface_mode, None);
        let encoded = serde_json::to_vec(&legacy).unwrap();
        assert!(!String::from_utf8(encoded.clone()).unwrap().contains("interface_mode"));
        // Writing the same bytes again reproduces the fingerprint of the file as it was.
        let reread: AppConfig = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(crate::managed_save_intent::recovery_config_hash(&encoded).unwrap(),
                   crate::managed_save_intent::recovery_config_hash(&serde_json::to_vec(&reread).unwrap()).unwrap());
        assert_eq!(AppConfig::default().interface_mode, None);
    }

    #[test]
    fn a_present_interface_mode_round_trips_in_both_values_and_changes_the_fingerprint() {
        for (mode, text) in [(InterfaceMode::Desktop, "desktop"), (InterfaceMode::Appliance, "appliance")] {
            let mut config = finished_config();
            config.interface_mode = Some(mode);
            let encoded = serde_json::to_string(&config).unwrap();
            assert!(encoded.contains(&format!("\"interface_mode\":\"{text}\"")), "{encoded}");
            assert_eq!(serde_json::from_str::<AppConfig>(&encoded).unwrap().interface_mode, Some(mode));
        }
        let without = serde_json::to_vec(&finished_config()).unwrap();
        let mut with = finished_config();
        with.interface_mode = Some(InterfaceMode::Appliance);
        assert_ne!(crate::managed_save_intent::recovery_config_hash(&without).unwrap(),
                   crate::managed_save_intent::recovery_config_hash(&serde_json::to_vec(&with).unwrap()).unwrap());
    }

    #[test]
    fn an_invalid_interface_mode_is_refused_and_the_file_is_preserved() {
        let path = test_path();
        let text = LEGACY_CONFIG.replacen('{', "{\"interface_mode\":\"tablet\",", 1);
        fs::write(&path, &text).unwrap();
        assert!(AppConfig::load_from_path(&path).unwrap_err().contains("preservado"));
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }

    #[test]
    fn an_unknown_field_is_ignored_on_load_and_the_old_shape_loads_without_the_field() {
        let future = LEGACY_CONFIG.replacen('{', "{\"field_from_a_newer_app\":42,", 1);
        let loaded: AppConfig = serde_json::from_str(&future).unwrap();
        assert_eq!(loaded.interface_mode, None);
        // An app that does not know the mode simply never writes it: older shapes keep loading.
        assert_eq!(serde_json::from_str::<AppConfig>(LEGACY_CONFIG).unwrap().interface_mode, None);
    }

    #[test]
    fn saving_the_mode_changes_only_that_field_atomically() {
        let path = test_path();
        // Already-migrated shape, so the only difference can be the new field.
        let mut start = finished_config();
        start.apply_legacy_migrations();
        start.save_to_path(&path).unwrap();
        // The in-memory copy is what the app loaded (legacy migrations applied).
        let config = AppConfig::load_from_path(&path).unwrap();
        let before: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let saved = config.save_interface_mode_to_path(&path, InterfaceMode::Appliance).unwrap();
        assert_eq!(saved.interface_mode, Some(InterfaceMode::Appliance));
        let mut after: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(after.as_object_mut().unwrap().remove("interface_mode"), Some(serde_json::json!("appliance")));
        assert_eq!(after, before, "every other field is byte-for-value identical");
        assert_eq!(AppConfig::load_from_path(&path).unwrap(), saved);
        // Choosing the same mode again writes nothing.
        let stamp = fs::metadata(&path).unwrap().modified().unwrap();
        saved.save_interface_mode_to_path(&path, InterfaceMode::Appliance).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), stamp);
        // Back to Desktop is an explicit value, not an absence.
        let back = saved.save_interface_mode_to_path(&path, InterfaceMode::Desktop).unwrap();
        assert_eq!(AppConfig::load_from_path(&path).unwrap().interface_mode, Some(InterfaceMode::Desktop));
        assert_eq!(back.interface_mode, Some(InterfaceMode::Desktop));
    }

    #[test]
    fn an_unreadable_absent_or_changed_config_is_never_written_by_the_mode_command() {
        // Corrupted: refused, bytes preserved.
        let path = test_path();
        fs::write(&path, b"{ this is not json").unwrap();
        let error = finished_config().save_interface_mode_to_path(&path, InterfaceMode::Appliance).unwrap_err();
        assert!(error.contains("preservado"), "{error}");
        assert_eq!(fs::read(&path).unwrap(), b"{ this is not json");
        // Absent file: not created (the wizard owns first-run saves).
        let absent = test_path();
        assert!(finished_config().save_interface_mode_to_path(&absent, InterfaceMode::Appliance).is_err() || !absent.exists());
        assert!(!absent.exists());
        // First run: refused before touching anything.
        let first = test_path();
        let mut wizard = finished_config();
        wizard.first_run = true;
        wizard.save_to_path(&first).unwrap();
        let bytes = fs::read(&first).unwrap();
        assert_eq!(wizard.save_interface_mode_to_path(&first, InterfaceMode::Appliance).unwrap_err(), "INTERFACE_MODE_FIRST_RUN");
        assert_eq!(fs::read(&first).unwrap(), bytes);
        // Someone else saved in the meantime: refused, file kept.
        let stale = test_path();
        let current = finished_config();
        current.save_to_path(&stale).unwrap();
        let mut other = current.clone();
        other.replay_gain = "track".into();
        other.save_to_path(&stale).unwrap();
        let bytes = fs::read(&stale).unwrap();
        assert_eq!(current.save_interface_mode_to_path(&stale, InterfaceMode::Appliance).unwrap_err(), "INTERFACE_MODE_CONFIG_CHANGED");
        assert_eq!(fs::read(&stale).unwrap(), bytes);
    }

    #[test]
    fn a_missing_or_invalid_library_sort_means_the_default_and_never_refuses_the_config() {
        let legacy: AppConfig = serde_json::from_str(LEGACY_CONFIG).unwrap();
        assert!(legacy.library_sort.is_empty());
        assert!(!serde_json::to_string(&legacy).unwrap().contains("library_sort"), "the legacy shape and fingerprint stay");
        for invalid in ["null", "7", "\"album-asc\"", "[]", "{}", r#"{"local":"by-size","plex":3,"navidrome":null}"#, r#"{"emby":"name"}"#, r#"{"jellyfin":"album-asc"}"#] {
            let text = LEGACY_CONFIG.replacen('{', &format!("{{\"library_sort\":{invalid},"), 1);
            let loaded: AppConfig = serde_json::from_str(&text).unwrap();
            assert_eq!(loaded, legacy, "{invalid}");
        }
        // One bad value does not lose the good ones.
        let text = LEGACY_CONFIG.replacen('{', r#"{"library_sort":{"local":"year-newest","plex":"nope"},"#, 1);
        let loaded: AppConfig = serde_json::from_str(&text).unwrap();
        assert_eq!(loaded.library_sort, LibrarySort { local: Some("year-newest".into()), ..Default::default() });
    }

    #[test]
    fn saving_a_library_sort_changes_only_that_source_and_survives_a_reopen() {
        let path = test_path();
        let mut start = finished_config();
        start.apply_legacy_migrations();
        start.save_to_path(&path).unwrap();
        let config = AppConfig::load_from_path(&path).unwrap();
        let before: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let saved = config.save_library_sort_to_path(&path, "local", "album-asc").unwrap();
        let saved = saved.save_library_sort_to_path(&path, "navidrome", "name").unwrap();
        assert_eq!(AppConfig::load_from_path(&path).unwrap(), saved);
        let mut after: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(after.as_object_mut().unwrap().remove("library_sort"), Some(serde_json::json!({"local":"album-asc","navidrome":"name"})));
        assert_eq!(after, before);
        let bytes = fs::read(&path).unwrap();
        for (source, order) in [("local", "name"), ("plex", "album-asc"), ("emby", "name"), ("jellyfin", "album-asc"), ("local", "")] {
            assert_eq!(saved.save_library_sort_to_path(&path, source, order).unwrap_err(), "LIBRARY_SORT_INVALID");
        }
        assert_eq!(config.save_library_sort_to_path(&path, "plex", "album_asc").unwrap_err(), "LIBRARY_SORT_CONFIG_CHANGED");
        let mut wizard = saved.clone();
        wizard.first_run = true;
        assert_eq!(wizard.save_library_sort_to_path(&path, "plex", "album_asc").unwrap_err(), "LIBRARY_SORT_FIRST_RUN");
        assert_eq!(fs::read(&path).unwrap(), bytes);
        // An ordinary save from a draft opened earlier keeps the orders.
        let mut stale_draft = finished_config();
        stale_draft.library_sort.set("local", "year-newest").unwrap();
        stale_draft.keep_library_sort_from(&saved);
        assert_eq!(stale_draft.library_sort, saved.library_sort);
    }

    #[test]
    fn an_ordinary_save_keeps_the_mode_and_only_the_wizard_may_choose_it() {
        let mut observed = finished_config();
        observed.interface_mode = Some(InterfaceMode::Appliance);
        let mut stale_draft = finished_config(); // draft opened before the mode was chosen
        stale_draft.keep_interface_mode_from(&observed);
        assert_eq!(stale_draft.interface_mode, Some(InterfaceMode::Appliance));
        let mut wizard_start = finished_config();
        wizard_start.first_run = true;
        let mut wizard_end = finished_config();
        wizard_end.interface_mode = Some(InterfaceMode::Appliance);
        wizard_end.keep_interface_mode_from(&wizard_start);
        assert_eq!(wizard_end.interface_mode, Some(InterfaceMode::Appliance));
    }
}
