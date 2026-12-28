//! Versioned, non-compressed Sonante data backup. It has no filesystem paths:
//! component identifiers are a closed enum and payloads follow manifest order.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use std::{collections::HashSet, io::{Read, Write}, path::Path};
pub(crate) static BACKUP_OPERATION:std::sync::Mutex<()> = std::sync::Mutex::new(());

const MAGIC: &[u8; 16] = b"SONANTE-BACKUP\0\x01";
const MAX_MANIFEST: usize = 128 * 1024;
const MAX_COMPONENTS: usize = 16;
const MAX_COMPONENT_SIZE: u64 = 256 * 1024 * 1024;
pub(crate) const MAX_ARCHIVE_SIZE: u64 = 384 * 1024 * 1024;
const FORMAT_VERSION: u32 = 1;
pub(crate) const ARCHIVE_ERROR: &str = "BACKUP_INVALID";

pub(crate) const UNRESOLVED_LOCAL: &str = "sonante-unresolved-local://";
pub(crate) const UNRESOLVED_PLEX: &str = "sonante-unresolved-plex://";

/// A Plex album kept with the server it belongs to; on any other server its number is another album.
pub(crate) fn unresolved_plex_reference(server:Option<&str>,reference:&str)->String {
    format!("{UNRESOLVED_PLEX}{}/{}",server.map_or_else(||"-".to_owned(),|server|URL_SAFE_NO_PAD.encode(server)),URL_SAFE_NO_PAD.encode(reference))
}
/// The server, when known, and the original reference.
pub(crate) fn original_plex_reference(value:&str)->Option<(Option<String>,String)> {
    let (server,reference)=value.strip_prefix(UNRESOLVED_PLEX)?.split_once('/')?;
    let text=|value:&str|String::from_utf8(URL_SAFE_NO_PAD.decode(value).ok()?).ok();
    Some((if server=="-"{None}else{Some(text(server)?)},text(reference)?))
}
/// What an unresolved local reference was on the computer that wrote it.
pub(crate) fn original_local_reference(value:&str)->Option<String> {
    String::from_utf8(URL_SAFE_NO_PAD.decode(value.strip_prefix(UNRESOLVED_LOCAL)?).ok()?).ok()
}

pub(crate) fn unresolved_local_reference(reference:&str)->String {
    format!("sonante-unresolved-local://{}",URL_SAFE_NO_PAD.encode(reference.as_bytes()))
}

pub(crate) fn is_unresolved_local_reference(value:&str)->bool {
    let Some(encoded)=value.strip_prefix("sonante-unresolved-local://") else{return false};
    if let Some(digest)=encoded.strip_prefix("sha256-") {
        return digest.len()==64&&digest.bytes().all(|b|b.is_ascii_hexdigit());
    }
    let Ok(bytes)=URL_SAFE_NO_PAD.decode(encoded) else{return false};
    if URL_SAFE_NO_PAD.encode(&bytes)!=encoded{return false;}
    let Ok(original)=std::str::from_utf8(&bytes) else{return false;};
    !original.is_empty()&&!original.contains(['\0','\r','\n'])
        &&(original.starts_with("sqlite-track://")||original.starts_with("sqlite-cue://")||crate::local_media::is_safe_relative_mpd_uri(original))
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ComponentId {
    PortableSettings,
    InterfacePreferences,
    Favorites,
    Playlists,
    PersonalCollections,
    RecentTracks,
    ListeningEvents,
    EqualizerPresets,
    NavidromeFavorites,
    JellyfinFavorites,
    Headphones,
    SmartPlaylists,
    /// Only in a backup of a profile that has one: 0.9.4 refuses a backup with it.
    JellyfinSmartPlaylists,
    RadioFavorites,
    LocalReferences,
}

/// In every backup, since the first format. The others are there only when they have something.
const ALWAYS_PRESENT: [ComponentId; 9] = [
    ComponentId::PortableSettings, ComponentId::InterfacePreferences, ComponentId::Favorites, ComponentId::Playlists, ComponentId::PersonalCollections,
    ComponentId::RecentTracks, ComponentId::ListeningEvents, ComponentId::EqualizerPresets, ComponentId::NavidromeFavorites,
];

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum OmissionReason { Unreadable, Unsafe, TooLarge }

/// What a backup had to leave out. `items` is `None` when it was the whole part.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Omission { pub id: ComponentId, pub title: &'static str, pub reason: OmissionReason, pub items: Option<u64> }

#[derive(Debug)]
pub(crate) struct CreatedBackup {
    pub archive: Vec<u8>,
    pub omitted: Vec<Omission>,
    /// Local music that could not be read now: it comes back on this computer, and on no other.
    pub local_without_proof: usize,
}

impl ComponentId {
    pub(crate) const ALL: [Self; 15] = [
        Self::PortableSettings, Self::InterfacePreferences, Self::Favorites, Self::Playlists, Self::PersonalCollections, Self::RecentTracks, Self::ListeningEvents,
        Self::EqualizerPresets, Self::NavidromeFavorites, Self::JellyfinFavorites, Self::Headphones, Self::SmartPlaylists, Self::JellyfinSmartPlaylists, Self::RadioFavorites, Self::LocalReferences,
    ];
    fn title(self) -> &'static str {
        match self {
            Self::PortableSettings => "Preferências gerais portáveis",
            Self::InterfacePreferences => "Preferências da interface",
            Self::Favorites => "Favoritos",
            Self::Playlists => "Playlists",
            Self::PersonalCollections => "Coleções pessoais",
            Self::RecentTracks => "Recentes (lista legada)",
            Self::ListeningEvents => "Eventos de reprodução",
            Self::EqualizerPresets => "Presets pessoais do equalizador",
            Self::NavidromeFavorites => "Favoritos Subsonic",
            Self::JellyfinFavorites => "Favoritos Jellyfin",
            Self::Headphones => "Meus fones",
            Self::SmartPlaylists => "Playlists inteligentes",
            Self::JellyfinSmartPlaylists => "Playlists inteligentes do Jellyfin",
            Self::RadioFavorites => "Rádios favoritas",
            Self::LocalReferences => "Provas das músicas locais",
        }
    }
    fn schema(self) -> u32 {
        match self {
            Self::ListeningEvents => 2,
            Self::PersonalCollections => 1,
            Self::PortableSettings | Self::InterfacePreferences => 1,
            Self::Favorites | Self::Playlists | Self::RecentTracks | Self::EqualizerPresets | Self::NavidromeFavorites | Self::JellyfinFavorites | Self::Headphones | Self::SmartPlaylists | Self::JellyfinSmartPlaylists | Self::RadioFavorites | Self::LocalReferences => 1,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ComponentDescriptor {
    id: ComponentId,
    schema: u32,
    size: u64,
    sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format_version: u32,
    sonante_version: String,
    compatibility: String,
    created_at: u64,
    components: Vec<ComponentDescriptor>,
}

#[derive(Debug, Clone)]
pub(crate) struct Component {
    pub id: ComponentId,
    pub bytes: Vec<u8>,
}

#[derive(Debug)]
struct ParsedComponent { id:ComponentId, range:std::ops::Range<usize> }

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BackupSummary {
    pub format_version: u32,
    pub sonante_version: String,
    pub created_at: u64,
    pub total_bytes: u64,
    pub components: Vec<BackupComponentSummary>,
    pub credentials_included: bool,
    pub music_files_included: bool,
    pub digest: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BackupComponentSummary {
    pub id: String,
    pub title: &'static str,
    pub size: u64,
    /// How many things of its kind there are, once the content was checked.
    pub items: Option<u64>,
}

#[derive(Debug)]
pub(crate) struct ParsedBackup<'a> {
    pub summary: BackupSummary,
    payload: &'a [u8],
    components: Vec<ParsedComponent>,
    pub digest: String,
}

pub(crate) fn sha256(bytes: &[u8]) -> String { format!("{:x}", Sha256::digest(bytes)) }

pub(crate) fn now() -> Result<u64, String> {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .map(|v| v.as_secs()).map_err(|_| ARCHIVE_ERROR.into())
}

pub(crate) fn encode(components: Vec<Component>) -> Result<Vec<u8>, String> { encode_as(components, env!("CARGO_PKG_VERSION")) }

fn encode_as(components: Vec<Component>, version: &str) -> Result<Vec<u8>, String> {
    if components.is_empty() || components.len() > MAX_COMPONENTS { return Err(ARCHIVE_ERROR.into()); }
    let mut seen = HashSet::new();
    let mut ordered = components;
    ordered.sort_by_key(|c| c.id);
    let mut descriptors = Vec::with_capacity(ordered.len());
    let mut total = 0u64;
    for component in &ordered {
        let size = u64::try_from(component.bytes.len()).map_err(|_| ARCHIVE_ERROR)?;
        if size > MAX_COMPONENT_SIZE || !seen.insert(component.id) { return Err(ARCHIVE_ERROR.into()); }
        total = total.checked_add(size).ok_or(ARCHIVE_ERROR)?;
        descriptors.push(ComponentDescriptor { id: component.id, schema: component.id.schema(), size, sha256: sha256(&component.bytes) });
    }
    let manifest = Manifest {
        format_version: FORMAT_VERSION,
        sonante_version: version.to_string(),
        compatibility: "0.8.x".into(),
        created_at: now()?,
        components: descriptors,
    };
    let encoded = serde_json::to_vec(&manifest).map_err(|_| ARCHIVE_ERROR)?;
    if encoded.len() > MAX_MANIFEST { return Err(ARCHIVE_ERROR.into()); }
    let predicted = (MAGIC.len() as u64).checked_add(4 + 32).and_then(|v| v.checked_add(encoded.len() as u64)).and_then(|v| v.checked_add(total)).ok_or(ARCHIVE_ERROR)?;
    if predicted > MAX_ARCHIVE_SIZE { return Err("BACKUP_TOO_LARGE".into()); }
    let mut output = Vec::with_capacity(predicted as usize);
    output.extend_from_slice(MAGIC);
    output.extend_from_slice(&(encoded.len() as u32).to_le_bytes());
    output.extend_from_slice(Sha256::digest(&encoded).as_slice());
    output.extend_from_slice(&encoded);
    for component in ordered { output.extend_from_slice(&component.bytes); }
    Ok(output)
}

pub(crate) fn parse(bytes: &[u8]) -> Result<ParsedBackup<'_>, String> {
    if bytes.len() as u64 > MAX_ARCHIVE_SIZE || bytes.len() < MAGIC.len() + 4 + 32 || &bytes[..MAGIC.len()] != MAGIC {
        return Err(ARCHIVE_ERROR.into());
    }
    let mut cursor = MAGIC.len();
    let manifest_size = u32::from_le_bytes(bytes[cursor..cursor+4].try_into().map_err(|_| ARCHIVE_ERROR)?) as usize;
    cursor += 4;
    if manifest_size == 0 || manifest_size > MAX_MANIFEST || cursor + 32 + manifest_size > bytes.len() { return Err(ARCHIVE_ERROR.into()); }
    let expected_manifest_hash = &bytes[cursor..cursor+32]; cursor += 32;
    let raw_manifest = &bytes[cursor..cursor+manifest_size]; cursor += manifest_size;
    let actual_manifest_hash = Sha256::digest(raw_manifest);
    if expected_manifest_hash != actual_manifest_hash.as_slice() { return Err(ARCHIVE_ERROR.into()); }
    // The hash matched, so a manifest that this version cannot read came from a newer one.
    let manifest: Manifest = serde_json::from_slice(raw_manifest).map_err(|_| "BACKUP_INCOMPATIBLE")?;
    if manifest.format_version != FORMAT_VERSION || manifest.compatibility != "0.8.x"
        || manifest.components.is_empty() || manifest.components.len() > MAX_COMPONENTS
        || manifest.created_at == 0 || manifest.created_at > 253_402_300_799
        || !compatible_version(&manifest.sonante_version) { return Err("BACKUP_INCOMPATIBLE".into()); }
    let mut seen = HashSet::new();
    let mut components = Vec::with_capacity(manifest.components.len());
    let mut total = 0u64;
    for descriptor in &manifest.components {
        if !seen.insert(descriptor.id) || descriptor.schema != descriptor.id.schema() || descriptor.size > MAX_COMPONENT_SIZE
            || descriptor.sha256.len() != 64 || !descriptor.sha256.bytes().all(|v| v.is_ascii_hexdigit()) {
            return Err(ARCHIVE_ERROR.into());
        }
        total = total.checked_add(descriptor.size).ok_or(ARCHIVE_ERROR)?;
        let end = cursor.checked_add(usize::try_from(descriptor.size).map_err(|_| ARCHIVE_ERROR)?).ok_or(ARCHIVE_ERROR)?;
        let data = bytes.get(cursor..end).ok_or(ARCHIVE_ERROR)?;
        if sha256(data) != descriptor.sha256 { return Err("BACKUP_CHECKSUM_INVALID".into()); }
        components.push(ParsedComponent { id: descriptor.id, range:cursor..end });
        cursor = end;
    }
    if cursor != bytes.len() || total > MAX_ARCHIVE_SIZE { return Err(ARCHIVE_ERROR.into()); }
    let summary = BackupSummary {
        format_version: manifest.format_version,
        sonante_version: manifest.sonante_version,
        created_at: manifest.created_at,
        total_bytes: bytes.len() as u64,
        components: manifest.components.iter().map(|item| BackupComponentSummary {
            id: format!("{:?}", item.id), items: None, title: item.id.title(), size: item.size,
        }).collect(),
        credentials_included: false,
        music_files_included: false,
        digest: sha256(bytes),
    };
    Ok(ParsedBackup { summary, payload:bytes, components, digest: sha256(bytes) })
}

fn compatible_version(value: &str) -> bool {
    let mut pieces = value.split('.');
    pieces.next() == Some("0") && matches!(pieces.next(), Some("8" | "9")) && pieces.next().and_then(|v| v.parse::<u32>().ok()).is_some() && pieces.next().is_none()
}

pub(crate) fn component<'a>(parsed: &ParsedBackup<'a>, id: ComponentId) -> Option<&'a [u8]> {
    parsed.components.iter().find(|item| item.id == id).map(|item| &parsed.payload[item.range.clone()])
}

pub(crate) fn read_file(path: &Path) -> Result<Vec<u8>, String> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let file = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK).open(path).map_err(|_| "BACKUP_READ_FAILED")?;
    let meta = file.metadata().map_err(|_| "BACKUP_READ_FAILED")?;
    if !meta.is_file() || meta.nlink() != 1 || meta.len() == 0 || meta.len() > MAX_ARCHIVE_SIZE { return Err("BACKUP_INVALID".into()); }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(MAX_ARCHIVE_SIZE + 1).read_to_end(&mut bytes).map_err(|_| "BACKUP_READ_FAILED")?;
    if bytes.len() as u64 != meta.len() || bytes.len() as u64 > MAX_ARCHIVE_SIZE { return Err(ARCHIVE_ERROR.into()); }
    Ok(bytes)
}

pub(crate) fn write_new_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::os::{fd::{AsRawFd, FromRawFd}, unix::{ffi::OsStrExt, fs::OpenOptionsExt}};
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).ok_or("BACKUP_DESTINATION_INVALID")?;
    let name = path.file_name().ok_or("BACKUP_DESTINATION_INVALID")?;
    let parent_file = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC).open(parent).map_err(|_| "BACKUP_DESTINATION_UNAVAILABLE")?;
    let id = getrandom::u64().map_err(|_| "BACKUP_CREATE_FAILED")?;
    let temp_name = std::ffi::CString::new(format!(".sonante-backup-{}-{id}.tmp", std::process::id())).map_err(|_| "BACKUP_DESTINATION_INVALID")?;
    let destination_name = std::ffi::CString::new(name.as_bytes()).map_err(|_| "BACKUP_DESTINATION_INVALID")?;
    let raw = unsafe { libc::openat(parent_file.as_raw_fd(), temp_name.as_ptr(), libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC, 0o600) };
    if raw < 0 { return Err("BACKUP_DESTINATION_UNAVAILABLE".into()); }
    let mut file = unsafe { std::fs::File::from_raw_fd(raw) };
    let result = (|| {
        file.write_all(bytes).map_err(|_| "BACKUP_WRITE_FAILED")?;
        file.sync_all().map_err(|_| "BACKUP_DURABILITY_UNCERTAIN")?;
        // Memory cards and sticks have no hard links, and network folders may have no exclusive rename.
        let renamed = unsafe { libc::syscall(libc::SYS_renameat2, parent_file.as_raw_fd(), temp_name.as_ptr(), parent_file.as_raw_fd(), destination_name.as_ptr(), libc::RENAME_NOREPLACE) };
        if renamed == 0 {
            // Some of them refuse to flush a folder; the file itself is already on the disk.
            return match parent_file.sync_all() { Err(error) if error.raw_os_error() != Some(libc::EINVAL) => Err("BACKUP_DURABILITY_UNCERTAIN".to_owned()), _ => Ok(()) };
        }
        if std::io::Error::last_os_error().kind() == std::io::ErrorKind::AlreadyExists { return Err("BACKUP_DESTINATION_EXISTS".into()); }
        let linked = unsafe { libc::linkat(parent_file.as_raw_fd(), temp_name.as_ptr(), parent_file.as_raw_fd(), destination_name.as_ptr(), 0) };
        if linked != 0 { return Err(if std::io::Error::last_os_error().kind() == std::io::ErrorKind::AlreadyExists { "BACKUP_DESTINATION_EXISTS" } else { "BACKUP_PUBLISH_UNSUPPORTED" }.into()); }
        let unlinked = unsafe { libc::unlinkat(parent_file.as_raw_fd(), temp_name.as_ptr(), 0) };
        if unlinked != 0 { return Err("BACKUP_DURABILITY_UNCERTAIN".into()); }
        parent_file.sync_all().map_err(|_| "BACKUP_DURABILITY_UNCERTAIN")?;
        Ok(())
    })();
    if result.is_err() { unsafe { libc::unlinkat(parent_file.as_raw_fd(), temp_name.as_ptr(), 0); } }
    result
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct InterfacePreferences {
    appearance: Option<String>, language: Option<String>, pub interface_mode: Option<String>,
    /// The other choices the interface remembers. Absent in the first format.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub values: Option<std::collections::BTreeMap<String, String>>,
}

pub(crate) const LISTENING_SESSIONS: &str = "sonante.listeningSessions.v1";
/// The same list as src/utils/backupPreferences.ts.
const REMEMBERED: [&str; 17] = [
    "sonante.album-presentation.v1.local", "sonante.album-presentation.v1.plex", "sonante.album-presentation.v1.navidrome",
    "sonante.album-presentation.v1.jellyfin", "sonante.album-presentation.v1.collections",
    "sonante.appliance.immersive-view", "sonante.appliance.instrument.vu.v1", "sonante.appliance.instrument.spectrum.v1",
    "sonante.appliance.queue-open.v1", "sonante.appliance.shortcuts",
    "sonante.nowPlaying.look.v1", "sonante.nowPlaying.lyrics.enabled.v1", "sonante.nowPlaying.psycho.v2",
    "sonante.nowPlaying.queuePanels.v1", "sonante.nowPlaying.visualizerMode", "sonante.listeningSessions.v1",
    "sonante.listeningSessions.jellyfin.v1",
];

pub(crate) fn normalized_interface_preferences(raw:&str)->Result<Vec<u8>,String>{
    let value:InterfacePreferences=serde_json::from_str(raw).map_err(|_|"BACKUP_PREFERENCES_INVALID")?;
    if value.appearance.as_deref().is_some_and(|v|!matches!(v,"dark"|"light"|"cyber"|"summer"|"zen"|"nocturne"))
        || value.language.as_deref().is_some_and(|v|!matches!(v,"en"|"pt-BR"))
        || value.interface_mode.as_deref().is_some_and(|v|!matches!(v,"desktop"|"appliance"))
        || value.values.iter().flatten().any(|(key,text)|!REMEMBERED.contains(&key.as_str())||text.len()>if key.starts_with("sonante.listeningSessions."){6_000_000}else{16*1024}) { return Err("BACKUP_PREFERENCES_INVALID".into()); }
    serde_json::to_vec(&value).map_err(|_|"BACKUP_PREFERENCES_INVALID".into())
}

/// What a person chose, and not what this computer is: folders, connections, audio output and
/// the name of the equipment stay out.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PortableSettings {
    version:u32,
    usage_mode:crate::config::UsageMode,
    sources:Option<crate::config::EnabledSources>,
    online_artwork_enabled:bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    interface_mode:Option<crate::config::InterfaceMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    library_sort:Option<crate::config::LibrarySort>,
}

impl PortableSettings {
    pub(crate) fn of(config:&crate::config::AppConfig)->Self {
        Self{version:1,usage_mode:config.usage_mode,sources:config.sources,online_artwork_enabled:config.online_artwork_enabled,interface_mode:config.interface_mode,library_sort:Some(config.library_sort.clone())}
    }
    pub(crate) fn read(bytes:&[u8])->Result<Self,String> {
        serde_json::from_slice(bytes).ok().filter(|settings:&Self|settings.version==1).ok_or_else(||"BACKUP_COMPONENT_INVALID".into())
    }
    /// The first format kept the interface mode only with the preferences of the interface.
    pub(crate) fn fill_interface_mode(&mut self,mode:Option<&str>) {
        if self.interface_mode.is_none(){self.interface_mode=match mode{Some("desktop")=>Some(crate::config::InterfaceMode::Desktop),Some("appliance")=>Some(crate::config::InterfaceMode::Appliance),_=>None};}
    }
    /// What this same profile had, choices never made included.
    pub(crate) fn put_back(self,config:&mut crate::config::AppConfig) {
        config.interface_mode=self.interface_mode;
        self.apply(config);
    }
    pub(crate) fn apply(self,config:&mut crate::config::AppConfig) {
        config.usage_mode=self.usage_mode;config.sources=self.sources;config.online_artwork_enabled=self.online_artwork_enabled;
        // Absent in the first format, which says nothing about it.
        if self.interface_mode.is_some(){config.interface_mode=self.interface_mode;}
        if let Some(sort)=self.library_sort{config.library_sort=sort;}
    }
}

fn settings_snapshot(config:&crate::config::AppConfig)->Result<Vec<u8>,String>{
    serde_json::to_vec(&PortableSettings::of(config)).map_err(|_|ARCHIVE_ERROR.into())
}

/// What proves the local references of a backup, and which catalog and Plex server wrote it.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LocalReferences {
    version:u32,
    pub mark:crate::sqlite_library::backup_links::CatalogMark,
    pub plex_server_id:Option<String>,
    pub proofs:std::collections::BTreeMap<String,crate::sqlite_library::backup_links::Proof>,
}

impl LocalReferences {
    pub(crate) fn new(mark:crate::sqlite_library::backup_links::CatalogMark,plex_server_id:Option<String>,proofs:std::collections::BTreeMap<String,crate::sqlite_library::backup_links::Proof>)->Self {
        Self{version:1,mark,plex_server_id,proofs}
    }
    pub(crate) fn read(bytes:&[u8])->Result<Self,String> {
        serde_json::from_slice(bytes).ok().filter(|links:&Self|links.version==1&&links.proofs.len()<=500_000&&links.proofs.values().all(|proof|proof.is_valid()))
            .ok_or_else(||"BACKUP_COMPONENT_INVALID".into())
    }
}

fn validate_component(id: ComponentId, bytes: &[u8]) -> Result<(), String> {
    if id != ComponentId::ListeningEvents { reject_sensitive_json(bytes)?; }
    match id {
        ComponentId::PortableSettings => { PortableSettings::read(bytes)?; }
        ComponentId::InterfacePreferences => { let raw=std::str::from_utf8(bytes).map_err(|_|"BACKUP_COMPONENT_INVALID")?; normalized_interface_preferences(raw)?; }
        ComponentId::Favorites => { crate::favorites::FavoriteAlbum::validate_portable(bytes)?; }
        ComponentId::Playlists => { crate::playlists::PlaylistStore::validate_portable(bytes)?; }
        ComponentId::RecentTracks => { crate::listening_history::HistoryStore::validate_portable(bytes)?; }
        ComponentId::ListeningEvents => {
            let db=tempfile::NamedTempFile::new().map_err(|_|"BACKUP_TEMP_UNAVAILABLE")?;
            std::fs::write(db.path(),bytes).map_err(|_|"BACKUP_TEMP_UNAVAILABLE")?;
            let conn=rusqlite::Connection::open_with_flags(db.path(),rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|_|"BACKUP_SQLITE_INVALID")?;
            let check:String=conn.query_row("PRAGMA quick_check",[],|r|r.get(0)).map_err(|_|"BACKUP_SQLITE_INVALID")?;
            let version:i64=conn.pragma_query_value(None,"user_version",|r|r.get(0)).map_err(|_|"BACKUP_SQLITE_INVALID")?;
            if check!="ok"||version!=2{return Err("BACKUP_SQLITE_INVALID".into());}
            let objects:Vec<(String,String)>=conn.prepare("SELECT type,name FROM sqlite_master WHERE name NOT LIKE 'sqlite_%' ORDER BY type,name").map_err(|_|"BACKUP_SQLITE_INVALID")?
                .query_map([],|r|Ok((r.get(0)?,r.get(1)?))).map_err(|_|"BACKUP_SQLITE_INVALID")?
                .collect::<rusqlite::Result<_>>().map_err(|_|"BACKUP_SQLITE_INVALID")?;
            let allowed=[("index","play_events_time_track"),("index","play_events_track_time"),("index","track_snapshots_album"),("index","track_snapshots_source_track"),("table","event_meta"),("table","play_events"),("table","track_snapshots")];
            if objects.iter().map(|(t,n)|(t.as_str(),n.as_str())).collect::<Vec<_>>()!=allowed{return Err("BACKUP_SQLITE_INVALID".into());}
            for column in ["key","value"] {let _=conn.prepare(&format!("SELECT {column} FROM event_meta LIMIT 0")).map_err(|_|"BACKUP_SQLITE_INVALID")?;}
            for column in ["track_id","source","library_id","album_id","title","artist","album","track_json"] {let _=conn.prepare(&format!("SELECT {column} FROM track_snapshots LIMIT 0")).map_err(|_|"BACKUP_SQLITE_INVALID")?;}
            for column in ["id","played_at","track_id"] {let _=conn.prepare(&format!("SELECT {column} FROM play_events LIMIT 0")).map_err(|_|"BACKUP_SQLITE_INVALID")?;}
            let mut stmt=conn.prepare("SELECT track_json FROM track_snapshots").map_err(|_|"BACKUP_SQLITE_INVALID")?;
            for row in stmt.query_map([],|r|r.get::<_,String>(0)).map_err(|_|"BACKUP_SQLITE_INVALID")? {
                let raw=row.map_err(|_|"BACKUP_SQLITE_INVALID")?;
                let track:crate::audio::TrackMetadata=serde_json::from_str(&raw).map_err(|_|"BACKUP_SQLITE_INVALID")?;
                if crate::listening_history::sanitize_for_backup(&track).is_none(){return Err("BACKUP_SENSITIVE_DATA".into());}
            }
            let mut stmt=conn.prepare("SELECT track_id,source,library_id,album_id,title,artist,album FROM track_snapshots").map_err(|_|"BACKUP_SQLITE_INVALID")?;
            for row in stmt.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,Option<String>>(2)?,r.get::<_,Option<String>>(3)?,r.get::<_,String>(4)?,r.get::<_,String>(5)?,r.get::<_,String>(6)?))).map_err(|_|"BACKUP_SQLITE_INVALID")? {
                let (track_id,source,library_id,album_id,title,artist,album)=row.map_err(|_|"BACKUP_SQLITE_INVALID")?;
                if !matches!(source.as_str(),"local"|"plex"|"navidrome"|"subsonic"|"jellyfin")||[track_id.as_str(),library_id.as_deref().unwrap_or(""),album_id.as_deref().unwrap_or(""),title.as_str(),artist.as_str(),album.as_str()].iter().any(|s|crate::plex::contains_plex_token(s)||s.contains("?token=")||s.contains("&token=")){return Err("BACKUP_SENSITIVE_DATA".into());}
            }
        }
        ComponentId::EqualizerPresets => { crate::equalizer::EqualizerStore::validate_portable_user_presets(bytes).map_err(|_|"BACKUP_COMPONENT_INVALID")?; }
        ComponentId::PersonalCollections => { let data:sonante_sqlite_catalog::collections::PortableCollections=serde_json::from_slice(bytes).map_err(|_|"BACKUP_COMPONENT_INVALID")?;data.validate().map_err(|_|"BACKUP_COMPONENT_INVALID")?; }
        // Same file format as the Subsonic favorites.
        ComponentId::JellyfinFavorites => { crate::navidrome::validate_portable_favorites(bytes).map_err(|_|"BACKUP_COMPONENT_INVALID")?; }
        ComponentId::Headphones => { crate::headphones::store::validate_portable(bytes).map_err(|_|"BACKUP_COMPONENT_INVALID")?; }
        ComponentId::SmartPlaylists | ComponentId::JellyfinSmartPlaylists => { crate::smart_playlists::validate_portable(bytes)?; }
        ComponentId::RadioFavorites => { crate::radio::Store::validate_portable(bytes)?; }
        ComponentId::LocalReferences => { LocalReferences::read(bytes)?; }
        ComponentId::NavidromeFavorites => { crate::navidrome::validate_portable_favorites(bytes).map_err(|_|"BACKUP_COMPONENT_INVALID")?; }
    }
    Ok(())
}

fn reject_sensitive_value(value:&serde_json::Value)->Result<(),String>{
    match value {
        serde_json::Value::Object(fields)=>for (key,value) in fields {
            let key=key.to_ascii_lowercase();
            if ["password","token","secret","credential","authorization"].iter().any(|part|key.contains(part)){return Err("BACKUP_SENSITIVE_DATA".into());}
            reject_sensitive_value(value)?;
        },
        serde_json::Value::Array(values)=>for value in values {reject_sensitive_value(value)?;},
        serde_json::Value::String(text)=>{let lower=text.to_ascii_lowercase();if crate::plex::contains_plex_token(text)||["?token=","&token=","?password=","&password=","?api_key=","&api_key=","?apikey=","&apikey=","?authorization=","&authorization="].iter().any(|marker|lower.contains(marker)){return Err("BACKUP_SENSITIVE_DATA".into());}},
        _=>{}
    }
    Ok(())
}

/// The same check for one item, so that it alone stays out.
pub(crate) fn is_sensitive(item:&impl Serialize)->bool{
    serde_json::to_value(item).map_or(true,|value|reject_sensitive_value(&value).is_err())
}

fn reject_sensitive_json(bytes:&[u8])->Result<(),String>{
    let value:serde_json::Value=serde_json::from_slice(bytes).map_err(|_|"BACKUP_COMPONENT_INVALID")?;
    reject_sensitive_value(&value)
}

pub(crate) fn validate_components(parsed:&ParsedBackup<'_>)->Result<(),String>{
    for item in &parsed.components { validate_component(item.id,&parsed.payload[item.range.clone()])?; }
    Ok(())
}

pub(crate) fn write_private(path:&Path, bytes:&[u8], label:&str)->Result<(),String>{
    crate::persistence::atomic_write_private_synced(path,bytes,label).map_err(|e|e.to_string())
}

pub(crate) fn remove_sqlite_sidecar(path:&Path)->Result<(),String>{
    use std::os::unix::fs::MetadataExt;
    match std::fs::symlink_metadata(path){
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(()),
        Err(_)=>Err("BACKUP_RESTORE_APPLY_FAILED".into()),
        Ok(meta) if meta.is_file()&&!meta.file_type().is_symlink()&&meta.uid()==unsafe{libc::geteuid()}&&meta.nlink()==1&&meta.mode()&0o077==0=>std::fs::remove_file(path).map_err(|_|"BACKUP_RESTORE_APPLY_FAILED".into()),
        Ok(_)=>Err("BACKUP_RESTORE_STATE_UNSAFE".into())
    }
}

pub(crate) fn available_space(path:&Path)->Result<u64,String>{
    use std::os::unix::ffi::OsStrExt;
    let path=std::ffi::CString::new(path.as_os_str().as_bytes()).map_err(|_|"BACKUP_SPACE_UNKNOWN")?;
    let mut stats=std::mem::MaybeUninit::<libc::statvfs>::uninit();
    if unsafe{libc::statvfs(path.as_ptr(),stats.as_mut_ptr())}!=0{return Err("BACKUP_SPACE_UNKNOWN".into());}
    let stats=unsafe{stats.assume_init()};
    (stats.f_bavail as u64).checked_mul(stats.f_frsize as u64).ok_or_else(||"BACKUP_SPACE_UNKNOWN".into())
}

pub(crate) fn ensure_private_dir(path:&Path)->Result<(),String>{
    use std::os::unix::fs::MetadataExt;
    match std::fs::symlink_metadata(path){
        Ok(meta) if meta.is_dir()&&!meta.file_type().is_symlink()&&meta.uid()==unsafe{libc::geteuid()}&&meta.mode()&0o077==0=>Ok(()),
        Ok(_)=>Err("BACKUP_STATE_UNSAFE".into()),
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{
            std::fs::create_dir(path).map_err(|_|"BACKUP_STATE_UNAVAILABLE")?;
            #[cfg(unix)] {use std::os::unix::fs::PermissionsExt;std::fs::set_permissions(path,std::fs::Permissions::from_mode(0o700)).map_err(|_|"BACKUP_STATE_UNAVAILABLE")?;}
            Ok(())
        }
        Err(_)=>Err("BACKUP_STATE_UNAVAILABLE".into())
    }
}

/// `progress` receives how many local references were already proved, and the total.
pub(crate) fn create_archive(config_dir:&Path,catalog:&crate::sqlite_library::SqliteLibraryState,config:&crate::config::AppConfig,preferences:&str,progress:&(dyn Fn(usize,usize)+Sync))->Result<CreatedBackup,String>{
    let _operation=BACKUP_OPERATION.lock().map_err(|_|"BACKUP_BUSY")?;
    let (mut components,omitted)=create_components(config_dir,catalog,config,preferences)?;
    let (links,local_without_proof)=crate::backup_restore::references_of(&components,config_dir,catalog,config,progress)?;
    let bytes=serde_json::to_vec(&links).map_err(|_|ARCHIVE_ERROR)?;
    validate_component(ComponentId::LocalReferences,&bytes)?;
    components.push(Component{id:ComponentId::LocalReferences,bytes});
    let archive=encode(components)?;
    let parsed=parse(&archive)?;validate_components(&parsed)?;
    if !config.plex_token.is_empty()&&archive.windows(config.plex_token.len()).any(|part|part==config.plex_token.as_bytes()){return Err("BACKUP_SENSITIVE_DATA".into());}
    Ok(CreatedBackup{archive,omitted,local_without_proof})
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct RestoreJournal { version:u32,state:String,target_digest:String,recovery_digest:String }

fn apply_recovery_components(config_dir:&Path,catalog:&crate::sqlite_library::SqliteLibraryState,config:&mut crate::config::AppConfig,parsed:&ParsedBackup<'_>)->Result<(),String>{
    use ComponentId::*;
    for item in &parsed.components { validate_component(item.id,&parsed.payload[item.range.clone()])?; }
    let path=|name:&str|config_dir.join(name);
    for (id,name) in [(Favorites,"favorites.json"),(Playlists,"playlists.json"),(RecentTracks,"listening-history.json"),(ListeningEvents,"listening-events.sqlite")] {
        if let Some(bytes)=component(parsed,id){
            if id==ListeningEvents {
                let db=path("backup-restore-v1/listening-events.restore.sqlite");
                write_private(&db,bytes,"restored listening events")?;
                let live=path("listening-events.sqlite");
                for suffix in ["-wal","-shm","-journal"] { remove_sqlite_sidecar(&path(&format!("listening-events.sqlite{suffix}")))?; }
                std::fs::rename(&db,&live).map_err(|_|"BACKUP_RESTORE_APPLY_FAILED")?;
            } else {
                // The retained generation belongs to this profile. Validate and
                // sanitize the snapshot without quarantining its own locators.
                let canonical = match id {
                    Favorites => crate::favorites::FavoriteAlbum::canonical_portable(bytes)?,
                    Playlists => crate::playlists::PlaylistStore::canonical_portable(bytes)?,
                    RecentTracks => crate::listening_history::HistoryStore::canonical_portable(bytes)?,
                    _ => unreachable!("only JSON stores reach this branch"),
                };
                write_private(&path(name), &canonical, name)?;
            }
        }
    }
    if let Some(bytes)=component(parsed,PersonalCollections){
        catalog.replace_personal_collections(bytes)?;
    }
    if let Some(bytes)=component(parsed,EqualizerPresets){crate::equalizer::EqualizerStore::new(path("equalizer-shared-v1.json")).restore_portable_user_presets(bytes).map_err(|_|"BACKUP_EQ_RESTORE_FAILED")?;}
    if let Some(bytes)=component(parsed,NavidromeFavorites){write_private(&path("navidrome-favorites.json"),bytes,"navidrome favorites")?;}
    if let Some(bytes)=component(parsed,JellyfinFavorites){write_private(&path("jellyfin-favorites.json"),bytes,"jellyfin favorites")?;}
    if let Some(bytes)=component(parsed,JellyfinSmartPlaylists){write_private(&path("smart-playlists-jellyfin.json"),bytes,"jellyfin smart playlists")?;}
    if let Some(bytes)=component(parsed,Headphones){crate::headphones::store::restore_portable(config_dir,bytes).map_err(|_|"BACKUP_HEADPHONES_RESTORE_FAILED")?;}
    if let Some(bytes)=component(parsed,PortableSettings){
        self::PortableSettings::read(bytes)?.apply(config);
        config.save_to_path(&path("config.json")).map_err(|_|"BACKUP_CONFIG_RESTORE_FAILED")?;
    }
    Ok(())
}

pub(crate) fn verify_active(config_dir:&Path,catalog:&crate::sqlite_library::SqliteLibraryState)->Result<(),String>{
    for (id,bytes) in [
        (ComponentId::Favorites,crate::favorites::FavoriteAlbum::portable_snapshot(&config_dir.join("favorites.json"))?.0),
        (ComponentId::Playlists,crate::playlists::PlaylistStore::new(config_dir.join("playlists.json")).portable_snapshot()?.0),
        (ComponentId::RecentTracks,crate::listening_history::HistoryStore::portable_snapshot(&config_dir.join("listening-history.json"))?.0),
        (ComponentId::EqualizerPresets,crate::equalizer::EqualizerStore::new(config_dir.join("equalizer-shared-v1.json")).portable_user_presets().map_err(|_|"BACKUP_EQ_INVALID")?),
        (ComponentId::PersonalCollections,catalog.export_personal_collections()?),
        (ComponentId::NavidromeFavorites,crate::navidrome::portable_favorites_snapshot(config_dir)?.0),
        (ComponentId::JellyfinFavorites,crate::jellyfin::portable_favorites_snapshot(config_dir)?.0),
    ] { validate_component(id,&bytes)?; }
    let connection=rusqlite::Connection::open_with_flags(config_dir.join("listening-events.sqlite"),rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY|rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX).map_err(|_|"BACKUP_SQLITE_INVALID")?;
    let quick:String=connection.query_row("PRAGMA quick_check",[],|r|r.get(0)).map_err(|_|"BACKUP_SQLITE_INVALID")?;
    let version:i64=connection.pragma_query_value(None,"user_version",|r|r.get(0)).map_err(|_|"BACKUP_SQLITE_INVALID")?;
    if quick!="ok"||version!=2{return Err("BACKUP_SQLITE_INVALID".into());}
    Ok(())
}

/// Only for a restore that a version before 0.9.1 left behind; new ones are in `backup_restore`.
/// Called under the profile lease before history/event workers and playback are started.
/// A failed/incomplete prior apply is rolled back from the retained prior generation.
/// A portable event database is restored verbatim, including its original
/// catalog IDs. The journal survives acknowledgment, so its presence means
/// those IDs cannot be used as proof against the current catalog.
pub(crate) fn event_catalog_provenance_is_local(config_dir: &Path) -> bool {
    let journal = config_dir.join("backup-restore-v1").join("restore-journal.json");
    matches!(std::fs::symlink_metadata(journal), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
}

pub(crate) fn startup_restore(
    config_dir: &Path,
    catalog: &crate::sqlite_library::SqliteLibraryState,
    config: &mut crate::config::AppConfig,
) -> Result<(), String> {
    let state = config_dir.join("backup-restore-v1");
    let journal_path = state.join("restore-journal.json");
    match std::fs::symlink_metadata(&journal_path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err("BACKUP_RESTORE_RECOVERY_REQUIRED".into()),
        Ok(_) => {}
    }
    (|| -> Result<(), String> {
        ensure_private_dir(&state)?;
        let raw = read_private_file(&journal_path, 16 * 1024)?.ok_or("BACKUP_RESTORE_STATE_INVALID")?;
        let mut journal: RestoreJournal = serde_json::from_slice(&raw).map_err(|_| "BACKUP_RESTORE_STATE_INVALID")?;
        if journal.version != 1 {
            return Err("BACKUP_RESTORE_STATE_INVALID".into());
        }
        match journal.state.as_str() {
            "armed" => {
                // The original transaction durably marked applying before writing any personal data.
                journal.state = "deferred".into();
                write_private(&journal_path, &serde_json::to_vec(&journal).map_err(|_| ARCHIVE_ERROR)?, "backup restore journal")?;
                eprintln!("[Backup] BACKUP_RESTORE_DEFERRED: pending SNB restore was never applied and has been deferred");
            }
            "applying" => {
                let recovery = read_private_file(&state.join("recovery.snb"), MAX_ARCHIVE_SIZE)?.ok_or("BACKUP_RECOVERY_MISSING")?;
                let parsed = parse(&recovery)?;
                validate_components(&parsed)?;
                if parsed.digest != journal.recovery_digest || ALWAYS_PRESENT.iter().any(|id| component(&parsed, *id).is_none()) {
                    return Err("BACKUP_RECOVERY_INVALID".into());
                }
                apply_recovery_components(config_dir, catalog, config, &parsed)?;
                verify_active(config_dir, catalog)?;
                journal.state = "rolled_back".into();
                write_private(&journal_path, &serde_json::to_vec(&journal).map_err(|_| ARCHIVE_ERROR)?, "backup restore journal")?;
                eprintln!("[Backup] BACKUP_RESTORE_ROLLED_BACK: previous generation recovered");
            }
            "committed" | "rolled_back" | "acknowledged" | "deferred" => {}
            _ => return Err("BACKUP_RESTORE_STATE_INVALID".into()),
        }
        Ok(())
    })().map_err(|error| {
        eprintln!("[Backup] {}", crate::diagnostics::error_summary(&error));
        "BACKUP_RESTORE_RECOVERY_REQUIRED".into()
    })
}

pub(crate) fn read_private_file(path:&Path,limit:u64)->Result<Option<Vec<u8>>,String>{
    use std::os::unix::fs::{MetadataExt,OpenOptionsExt};
    let file=match std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW|libc::O_NONBLOCK|libc::O_CLOEXEC).open(path){Ok(f)=>f,Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(None),Err(_)=>return Err("BACKUP_SOURCE_UNAVAILABLE".into())};
    let meta=file.metadata().map_err(|_|"BACKUP_SOURCE_UNAVAILABLE")?;
    if !meta.is_file()||meta.uid()!=unsafe{libc::geteuid()}||meta.nlink()!=1||meta.mode()&0o077!=0||meta.len()>limit{return Err("BACKUP_SOURCE_UNSAFE".into());}
    let mut bytes=Vec::with_capacity(meta.len() as usize);file.take(limit+1).read_to_end(&mut bytes).map_err(|_|"BACKUP_SOURCE_UNAVAILABLE")?;
    if bytes.len() as u64>limit{return Err("BACKUP_SOURCE_TOO_LARGE".into());} Ok(Some(bytes))
}

fn sqlite_snapshot(source:&Path,staging:&Path)->Result<(Vec<u8>,u64),String>{
    use rusqlite::{backup::Backup,Connection,OpenFlags};
    use std::os::unix::fs::MetadataExt;
    let source_conn=match std::fs::symlink_metadata(source){
        Ok(meta)=>{
            if !meta.is_file()||meta.file_type().is_symlink()||meta.uid()!=unsafe{libc::geteuid()}||meta.nlink()!=1||meta.mode()&0o077!=0||meta.len()>MAX_COMPONENT_SIZE{return Err("BACKUP_SOURCE_UNSAFE".into());}
            Connection::open_with_flags(source,OpenFlags::SQLITE_OPEN_READ_ONLY|OpenFlags::SQLITE_OPEN_NO_MUTEX).map_err(|_|"BACKUP_SOURCE_UNAVAILABLE")?
        }
        Err(error) if error.kind()==std::io::ErrorKind::NotFound=>{
            let db=Connection::open_in_memory().map_err(|_|ARCHIVE_ERROR)?;
            let started=now()?;
            db.execute_batch("PRAGMA journal_mode=DELETE; CREATE TABLE event_meta(key TEXT PRIMARY KEY NOT NULL,value TEXT NOT NULL); CREATE TABLE track_snapshots(track_id TEXT PRIMARY KEY NOT NULL,source TEXT NOT NULL,library_id TEXT,album_id TEXT,title TEXT NOT NULL,artist TEXT NOT NULL,album TEXT NOT NULL,track_json TEXT NOT NULL); CREATE TABLE play_events(id INTEGER PRIMARY KEY,played_at INTEGER NOT NULL,track_id TEXT NOT NULL); CREATE INDEX play_events_time_track ON play_events(played_at,track_id); CREATE INDEX play_events_track_time ON play_events(track_id,played_at); CREATE INDEX track_snapshots_album ON track_snapshots(album_id); CREATE INDEX track_snapshots_source_track ON track_snapshots(source,track_id); PRAGMA user_version=2;").map_err(|_|ARCHIVE_ERROR)?;
            db.execute("INSERT INTO event_meta(key,value) VALUES('coverage_started_at',?1)",[started.to_string()]).map_err(|_|ARCHIVE_ERROR)?;
            db
        }
        Err(_)=>return Err("BACKUP_SOURCE_UNAVAILABLE".into())
    };
    let temp= tempfile::Builder::new().prefix("sonante-backup-sqlite-").suffix(".sqlite").tempfile_in(staging).map_err(|_|"BACKUP_TEMP_UNAVAILABLE")?;
    #[cfg(unix)] {use std::os::unix::fs::PermissionsExt;temp.as_file().set_permissions(std::fs::Permissions::from_mode(0o600)).map_err(|_|"BACKUP_TEMP_UNAVAILABLE")?;}
    let mut destination=Connection::open(temp.path()).map_err(|_|"BACKUP_TEMP_UNAVAILABLE")?;
    {let backup=Backup::new(&source_conn,&mut destination).map_err(|_|"BACKUP_SQLITE_FAILED")?;backup.run_to_completion(128,std::time::Duration::from_millis(20),None).map_err(|_|"BACKUP_SQLITE_FAILED")?;}
    let check:String=destination.query_row("PRAGMA quick_check",[],|r|r.get(0)).map_err(|_|"BACKUP_SQLITE_INVALID")?;
    let version:i64=destination.pragma_query_value(None,"user_version",|r|r.get(0)).map_err(|_|"BACKUP_SQLITE_INVALID")?;
    if check!="ok"||version!=2{return Err("BACKUP_SQLITE_INVALID".into());}
    let omitted=keep_portable_events(&mut destination).map_err(|_|"BACKUP_SQLITE_INVALID")?;
    drop(destination);
    std::fs::read(temp.path()).map(|bytes|(bytes,omitted)).map_err(|_|"BACKUP_SQLITE_FAILED".into())
}

/// In the copy, takes out the plays of tracks that cannot leave this computer and says how many.
fn keep_portable_events(copy:&mut rusqlite::Connection)->rusqlite::Result<u64>{
    let rows=copy.prepare("SELECT track_id,track_json,source,library_id,album_id,title,artist,album FROM track_snapshots")?.query_map([],|r|Ok((
        r.get::<_,String>(0)?,r.get::<_,String>(1)?,(r.get::<_,String>(2)?,r.get::<_,Option<String>>(3)?,r.get::<_,Option<String>>(4)?,r.get::<_,String>(5)?,r.get::<_,String>(6)?,r.get::<_,String>(7)?))))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let refused:Vec<String>=rows.into_iter().filter(|(id,json,columns)|{
        let track=serde_json::from_str::<crate::audio::TrackMetadata>(json).ok();
        track.as_ref().and_then(crate::listening_history::sanitize_for_backup).is_none()||is_sensitive(&(id,columns))||reject_sensitive_json(json.as_bytes()).is_err()
    }).map(|(id,..)|id).collect();
    if refused.is_empty(){return Ok(0);}
    // Deleted text must not stay in the free pages of the file.
    copy.execute_batch("PRAGMA journal_mode=DELETE; PRAGMA secure_delete=ON;")?;
    let tx=copy.transaction()?;let mut omitted=0;
    for id in &refused {
        omitted+=tx.execute("DELETE FROM play_events WHERE track_id=?1",[id])? as u64;
        tx.execute("DELETE FROM track_snapshots WHERE track_id=?1",[id])?;
    }
    tx.commit()?;copy.execute_batch("VACUUM")?;
    Ok(omitted.max(1))
}

pub(crate) fn create_components(config_dir:&Path,catalog:&crate::sqlite_library::SqliteLibraryState,config:&crate::config::AppConfig,interface_preferences:&str)->Result<(Vec<Component>,Vec<Omission>),String>{
    let paths=["favorites.json","playlists.json","listening-history.json","listening-events.sqlite","equalizer-shared-v1.json"];
    let nonce=getrandom::u64().map_err(|_|"BACKUP_TEMP_UNAVAILABLE")?;
    let staging=config_dir.join(format!(".backup-staging-{}-{nonce:016x}",std::process::id()));
    std::fs::create_dir(&staging).map_err(|_|"BACKUP_TEMP_UNAVAILABLE")?;
    #[cfg(unix)] {use std::os::unix::fs::PermissionsExt;std::fs::set_permissions(&staging,std::fs::Permissions::from_mode(0o700)).map_err(|_|"BACKUP_TEMP_UNAVAILABLE")?;}
    let result=(||{
        let mut items=vec![Component{id:ComponentId::PortableSettings,bytes:settings_snapshot(config)?},Component{id:ComponentId::InterfacePreferences,bytes:normalized_interface_preferences(interface_preferences)?}];
        let mut omitted=Vec::new();
        // One part that cannot be kept never takes the others with it, and never disappears unsaid.
        let mut add=|id:ComponentId,part:Result<(Vec<u8>,u64),String>|{
            let leave_out=|reason,items|Omission{id,title:id.title(),reason,items};
            let refused=match &part {
                Err(_)=>Some(OmissionReason::Unreadable),
                Ok((bytes,_)) if bytes.len() as u64>MAX_COMPONENT_SIZE=>Some(OmissionReason::TooLarge),
                Ok((bytes,_)) if !config.plex_token.is_empty()&&bytes.windows(config.plex_token.len()).any(|part|part==config.plex_token.as_bytes())=>Some(OmissionReason::Unsafe),
                Ok((bytes,_))=>validate_component(id,bytes).err().map(|error|if error=="BACKUP_SENSITIVE_DATA"{OmissionReason::Unsafe}else{OmissionReason::Unreadable}),
            };
            if let Some(reason)=refused {omitted.push(leave_out(reason,None));return;}
            let Ok((bytes,skipped))=part else{return};
            if skipped>0{omitted.push(leave_out(OmissionReason::Unsafe,Some(skipped)));}
            items.push(Component{id,bytes});
        };
        add(ComponentId::Favorites,crate::favorites::FavoriteAlbum::portable_snapshot(&config_dir.join(paths[0])));
        add(ComponentId::Playlists,crate::playlists::PlaylistStore::new(config_dir.join(paths[1])).portable_snapshot());
        add(ComponentId::RecentTracks,crate::listening_history::HistoryStore::portable_snapshot(&config_dir.join(paths[2])));
        add(ComponentId::ListeningEvents,sqlite_snapshot(&config_dir.join(paths[3]),&staging));
        add(ComponentId::EqualizerPresets,crate::equalizer::EqualizerStore::new(config_dir.join(paths[4])).portable_user_presets().map(|bytes|(bytes,0)).map_err(|_|"BACKUP_EQ_INVALID".into()));
        add(ComponentId::PersonalCollections,catalog.export_personal_collections().map(|bytes|(bytes,0)));
        add(ComponentId::NavidromeFavorites,crate::navidrome::portable_favorites_snapshot(config_dir));
        if config_dir.join("smart-playlists.json").symlink_metadata().is_ok() {
            add(ComponentId::SmartPlaylists,crate::smart_playlists::portable_snapshot(&config_dir.join("smart-playlists.json")));
        }
        let jellyfin_lists=config_dir.join("smart-playlists-jellyfin.json");
        if jellyfin_lists.symlink_metadata().is_ok() && !matches!(crate::smart_playlists::portable_snapshot(&jellyfin_lists).and_then(|(bytes,omitted)|Ok((crate::smart_playlists::validate_portable(&bytes)?,omitted))),Ok((0,0))) {
            add(ComponentId::JellyfinSmartPlaylists,crate::smart_playlists::portable_snapshot(&jellyfin_lists));
        }
        if config_dir.join("radio-favorites.json").symlink_metadata().is_ok() {
            add(ComponentId::RadioFavorites,crate::radio::Store::portable_snapshot(&config_dir.join("radio-favorites.json")));
        }
        if config_dir.join("jellyfin-favorites.json").symlink_metadata().is_ok() {
            add(ComponentId::JellyfinFavorites,crate::jellyfin::portable_favorites_snapshot(config_dir));
        }
        if let Some(part)=crate::headphones::store::portable_snapshot(config_dir).transpose() {
            add(ComponentId::Headphones,part);
        }
        Ok((items,omitted))
    })();
    let _=std::fs::remove_dir_all(staging);
    result
}

/// A restore as the versions before 0.9.1 left it: confirmed, with the previous data in an archive of its own.
#[cfg(test)]
fn leave_old_restore(dir:&Path,catalog:&crate::sqlite_library::SqliteLibraryState,config:&crate::config::AppConfig,preferences:&str,target:&[u8],phase:&str){
    let state=dir.join("backup-restore-v1");ensure_private_dir(&state).unwrap();
    let (components,omitted)=create_components(dir,catalog,config,preferences).unwrap();assert_eq!(omitted,[]);
    let recovery=encode(components).unwrap();
    write_private(&state.join("staged.snb"),target,"staged backup").unwrap();
    write_private(&state.join("recovery.snb"),&recovery,"recovery").unwrap();
    let journal=RestoreJournal{version:1,state:phase.into(),target_digest:sha256(target),recovery_digest:sha256(&recovery)};
    write_private(&state.join("restore-journal.json"),&serde_json::to_vec(&journal).unwrap(),"journal").unwrap();
}

#[cfg(test)]
mod sources_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{audio::{MediaLocator,TrackMetadata},listening_history::{HistoryEntry,HistoryFile}};
    use std::os::unix::fs::PermissionsExt;
    use tempfile::TempDir;
    fn sample() -> Vec<Component> { vec![Component { id: ComponentId::Favorites, bytes: br#"[{"id":"album-a"}]"#.to_vec() }, Component { id: ComponentId::RecentTracks, bytes: br#"{"version":1}"#.to_vec() }] }
    fn profile() -> TempDir { let dir=tempfile::tempdir().unwrap();std::fs::set_permissions(dir.path(),std::fs::Permissions::from_mode(0o700)).unwrap();dir }
    fn catalog(dir:&TempDir)->crate::sqlite_library::SqliteLibraryState { let db=dir.path().join("catalog/catalog.sqlite3");std::fs::create_dir_all(db.parent().unwrap()).unwrap();crate::sqlite_library::SqliteLibraryState::open(db).unwrap() }
    fn track(title:&str)->TrackMetadata {TrackMetadata{title:title.into(),artist:"Artist".into(),album:"Album".into(),thumb:None,plex_image:None,media_locator:Some(MediaLocator::Local{uri:"song.flac".into()}),uri:String::new(),duration:Some(120.)}}
    #[test] fn format_roundtrips_closed_component_set_and_manifest() { let bytes=encode(sample()).unwrap();let parsed=parse(&bytes).unwrap();assert_eq!(parsed.summary.format_version,1);assert!(!parsed.summary.credentials_included);assert!(component(&parsed,ComponentId::Favorites).unwrap().starts_with(b"[")); }
    #[test] fn rejects_truncation_trailing_bytes_unknown_version_duplicate_and_bad_checksum() {let valid=encode(sample()).unwrap();assert!(parse(&valid[..valid.len()-1]).is_err());let mut trailing=valid.clone();trailing.push(0);assert!(parse(&trailing).is_err());let mut corrupt=valid.clone();*corrupt.last_mut().unwrap()^=1;assert_eq!(parse(&corrupt).unwrap_err(),"BACKUP_CHECKSUM_INVALID");let mut version=valid.clone();let pos=MAGIC.len()+4+32+1;version[pos]=b'9';assert!(parse(&version).is_err());}
    #[test] fn backups_of_this_and_the_previous_series_are_accepted_and_no_other() {
        assert!(compatible_version(env!("CARGO_PKG_VERSION")));
        for version in ["0.8.0", "0.8.9", "0.9.0"] { assert!(compatible_version(version), "{version}"); }
        for version in ["0.7.4", "0.10.0", "1.9.0", "0.9", "0.9.x", "0.9.0.1"] { assert!(!compatible_version(version), "{version}"); }
    }
    #[test] fn archive_never_contains_filesystem_paths_as_entries() { let bytes=encode(sample()).unwrap();let parsed=parse(&bytes).unwrap();assert!(parsed.summary.components.iter().all(|c|!c.id.contains('/')&&!c.id.contains(".."))); }
    #[test] fn local_references_are_preserved_but_quarantined_from_catalog_id_collisions(){
        let original="sqlite-track://12/QWxidW0vMDEud2F2";
        let marker=unresolved_local_reference(original);
        assert!(is_unresolved_local_reference(&marker));
        let encoded=marker.strip_prefix("sonante-unresolved-local://").unwrap();
        assert_eq!(URL_SAFE_NO_PAD.decode(encoded).unwrap(),original.as_bytes());
        assert!(!is_unresolved_local_reference("sonante-unresolved-local://not-base64!"));
    }

    #[test]
    fn backup_uses_sqlite_online_backup_to_include_uncheckpointed_wal_data(){
        use rusqlite::Connection;
        let dir=profile();let staging=dir.path().join("staging");std::fs::create_dir(&staging).unwrap();
        let source=dir.path().join("listening-events.sqlite");let writer=Connection::open(&source).unwrap();
        writer.pragma_update(None,"journal_mode","WAL").unwrap();writer.pragma_update(None,"wal_autocheckpoint",0).unwrap();
        writer.execute_batch("CREATE TABLE event_meta(key TEXT PRIMARY KEY NOT NULL,value TEXT NOT NULL); CREATE TABLE track_snapshots(track_id TEXT PRIMARY KEY NOT NULL,source TEXT NOT NULL,library_id TEXT,album_id TEXT,title TEXT NOT NULL,artist TEXT NOT NULL,album TEXT NOT NULL,track_json TEXT NOT NULL); CREATE TABLE play_events(id INTEGER PRIMARY KEY,played_at INTEGER NOT NULL,track_id TEXT NOT NULL); CREATE INDEX play_events_time_track ON play_events(played_at,track_id); CREATE INDEX play_events_track_time ON play_events(track_id,played_at); CREATE INDEX track_snapshots_album ON track_snapshots(album_id); CREATE INDEX track_snapshots_source_track ON track_snapshots(source,track_id); PRAGMA user_version=2;").unwrap();
        writer.execute("INSERT INTO event_meta(key,value) VALUES('coverage_started_at','12345')",[]).unwrap();
        #[cfg(unix)] {use std::os::unix::fs::PermissionsExt;std::fs::set_permissions(&source,std::fs::Permissions::from_mode(0o600)).unwrap();}
        let copied=sqlite_snapshot(&source,&staging).unwrap().0;
        let tmp=tempfile::NamedTempFile::new().unwrap();std::fs::write(tmp.path(),copied).unwrap();
        let restored=Connection::open_with_flags(tmp.path(),rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let coverage:String=restored.query_row("SELECT value FROM event_meta WHERE key='coverage_started_at'",[],|r|r.get(0)).unwrap();
        assert_eq!(coverage,"12345");
    }

    #[test]
    fn armed_restore_is_deferred_without_writing_personal_data(){
        let source=profile();let target=profile();let source_catalog=catalog(&source);let target_catalog=catalog(&target);
        let mut source_config=crate::config::AppConfig::default();source_config.plex_token="BACKUP_MUST_NOT_CONTAIN_THIS_SECRET".into();
        let legacy_track=track("Legacy Recent");let source_history=HistoryFile{version:1,enabled:true,entries:vec![HistoryEntry{id:crate::listening_history::identity(&legacy_track),played_at:1_700_000_000,track:legacy_track} ]};
        write_private(&source.path().join("listening-history.json"),&serde_json::to_vec(&source_history).unwrap(),"history").unwrap();
        let current_track=track("Current Recent");let target_history=HistoryFile{version:1,enabled:true,entries:vec![HistoryEntry{id:crate::listening_history::identity(&current_track),played_at:1_700_000_001,track:current_track} ]};
        write_private(&target.path().join("listening-history.json"),&serde_json::to_vec(&target_history).unwrap(),"history").unwrap();
        let mut target_config=crate::config::AppConfig::default();target_config.usage_mode=crate::config::UsageMode::Simple;target_config.save_to_path(&target.path().join("config.json")).unwrap();
        let preferences=r#"{"appearance":"dark","language":"en","interface_mode":"desktop"}"#;
        let archive=create_archive(source.path(),&source_catalog,&source_config,preferences,&|_,_|{}).unwrap().archive;
        assert!(!archive.windows(source_config.plex_token.len()).any(|part|part==source_config.plex_token.as_bytes()));
        leave_old_restore(target.path(),&target_catalog,&target_config,preferences,&archive,"armed");
        let staged:HistoryFile=serde_json::from_slice(&std::fs::read(target.path().join("listening-history.json")).unwrap()).unwrap();
        assert_eq!(staged.entries[0].track.title,"Current Recent");
        let mut config=target_config.clone();
        let state = target.path().join("backup-restore-v1");
        let recovery = std::fs::read(state.join("recovery.snb")).unwrap();
        for _ in 0..2 {
            startup_restore(target.path(), &target_catalog, &mut config).unwrap();
            let history: HistoryFile = serde_json::from_slice(&std::fs::read(target.path().join("listening-history.json")).unwrap()).unwrap();
            assert_eq!(history.entries[0].track.title, "Current Recent");
            assert_eq!(config.usage_mode, crate::config::UsageMode::Simple);
            let journal: RestoreJournal = serde_json::from_slice(&std::fs::read(state.join("restore-journal.json")).unwrap()).unwrap();
            assert_eq!(journal.state, "deferred");
            assert_eq!(std::fs::read(state.join("staged.snb")).unwrap(), archive);
            assert_eq!(std::fs::read(state.join("recovery.snb")).unwrap(), recovery);
        }
    }

    #[test]
    fn interrupted_restore_rolls_back_from_retained_generation_before_startup_continues(){
        let source=profile();let target=profile();let source_catalog=catalog(&source);let target_catalog=catalog(&target);
        let source_config=crate::config::AppConfig::default();let mut target_config=crate::config::AppConfig::default();
        let previous = track("Previous");
        let old=HistoryFile{version:1,enabled:true,entries:vec![HistoryEntry{id:crate::listening_history::identity(&previous),played_at:1,track:previous}]};write_private(&target.path().join("listening-history.json"),&serde_json::to_vec(&old).unwrap(),"history").unwrap();
        target_config.save_to_path(&target.path().join("config.json")).unwrap();
        let preferences=r#"{"appearance":"dark","language":"en","interface_mode":"desktop"}"#;
        let archive=create_archive(source.path(),&source_catalog,&source_config,preferences,&|_,_|{}).unwrap().archive;
        leave_old_restore(target.path(),&target_catalog,&target_config,preferences,&archive,"applying");
        let state=target.path().join("backup-restore-v1");
        let interrupted=HistoryFile{version:1,enabled:true,entries:vec![HistoryEntry{id:"partial".into(),played_at:1,track:track("Partial")} ]};
        write_private(&target.path().join("listening-history.json"),&serde_json::to_vec(&interrupted).unwrap(),"history").unwrap();
        let recovery_path = state.join("recovery.snb");
        let recovery_bytes = std::fs::read(&recovery_path).unwrap();
        write_private(&recovery_path, b"corrupt", "recovery").unwrap();
        assert_eq!(startup_restore(target.path(), &target_catalog, &mut target_config).unwrap_err(), "BACKUP_RESTORE_RECOVERY_REQUIRED");
        write_private(&recovery_path, &recovery_bytes, "recovery").unwrap();
        startup_restore(target.path(), &target_catalog, &mut target_config).unwrap();
        startup_restore(target.path(), &target_catalog, &mut target_config).unwrap();
        let recovered:HistoryFile=serde_json::from_slice(&std::fs::read(target.path().join("listening-history.json")).unwrap()).unwrap();
        assert_eq!(recovered.entries[0].track.title, "Previous");
        assert_eq!(recovered.entries[0].track.media_locator, old.entries[0].track.media_locator);
        assert_eq!(std::fs::metadata(state.join("recovery.snb")).unwrap().len()>0,true);
    }

    #[test]
    fn backup_file_publication_never_overwrites_and_refuses_linked_input(){
        let dir=profile();let target=dir.path().join("existing.snb");std::fs::write(&target,b"original").unwrap();
        assert_eq!(write_new_file(&target,b"replacement").unwrap_err(),"BACKUP_DESTINATION_EXISTS");
        assert_eq!(std::fs::read(&target).unwrap(),b"original");
        let linked=dir.path().join("linked.snb");std::fs::hard_link(&target,&linked).unwrap();
        assert_eq!(read_file(&linked).unwrap_err(),"BACKUP_INVALID");
    }

    #[test]
    fn sensitive_json_components_are_rejected_before_restore(){
        let bytes=br#"{"version":1,"token":"private-value"}"#;
        assert_eq!(reject_sensitive_json(bytes).unwrap_err(),"BACKUP_SENSITIVE_DATA");
    }
}

/// What 0.8.x wrote: nine parts, no proofs and no word about the library.
#[cfg(test)]
pub(crate) fn first_format_for_tests(dir:&Path,catalog:&crate::sqlite_library::SqliteLibraryState,config:&crate::config::AppConfig,preferences:&str)->Vec<u8>{
    let mut components=create_components(dir,catalog,config,preferences).unwrap().0;
    let settings=components.iter_mut().find(|part|part.id==ComponentId::PortableSettings).unwrap();
    let mut value:serde_json::Value=serde_json::from_slice(&settings.bytes).unwrap();
    for field in ["interface_mode","library_sort"]{value.as_object_mut().unwrap().remove(field);}
    settings.bytes=serde_json::to_vec(&value).unwrap();
    assert_eq!(components.iter().map(|part|part.id).collect::<HashSet<_>>(),ALWAYS_PRESENT.into_iter().collect());
    encode_as(components,"0.8.9").unwrap()
}
