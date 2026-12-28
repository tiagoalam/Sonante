//! Puts a portable backup in place, and takes it back out.
//!
//! Nothing changes while Sonante is open. A confirmed restore waits in the
//! profile and runs at the next start, under the profile lease and before the
//! history, the play events and the audio engine exist:
//!
//! 1. everything that will be written is prepared and checked in memory;
//! 2. the files it replaces are copied, byte by byte, to a generation;
//! 3. `applying` is recorded, the files are replaced and read back;
//! 4. `committed` is recorded.
//!
//! A failure before 3 changes nothing. A failure or a power cut after it puts
//! the generation back. The last committed generation is what "undo" uses.
use crate::config::AppConfig;
use crate::favorites::FavoriteAlbum;
use crate::portable_backup::{self as archive, sha256, BackupSummary, Component, ComponentId, InterfacePreferences, LocalReferences, PortableSettings, ARCHIVE_ERROR, BACKUP_OPERATION, MAX_ARCHIVE_SIZE, UNRESOLVED_LOCAL, UNRESOLVED_PLEX};
use crate::sqlite_library::{backup_links::{self, CatalogMark, MemberLink, Proof}, SqliteLibraryState};
use serde::{Deserialize, Serialize};
use sonante_sqlite_catalog::collections::PortableCollections;
use std::{collections::{BTreeMap, BTreeSet}, path::{Path, PathBuf}};

const STATE_DIR: &str = "backup-restore-v2";
const JOURNAL: &str = "journal.json";
const STAGED: &str = "staged.snb";
const PREFERENCES: &str = "preferences.json";
const FOUND: &str = "found-links.json";
const LINKS: &str = "links.json";
const EVENTS: &str = "listening-events.sqlite";
const EVENTS_SHARED_MEMORY: &str = "listening-events.sqlite-shm";
/// Scope of the local albums of a collection that nothing here proves yet.
const UNRESOLVED_SCOPE: &str = "backup-unresolved-v1";
const RECOVERY_REQUIRED: &str = "BACKUP_RESTORE_RECOVERY_REQUIRED";
const MARGIN: u64 = 16 * 1024 * 1024;

/// Every file a restore may replace. The write-ahead log and the journal of the
/// events are part of what the events are.
const FILES: [&str; 13] = [
    "favorites.json", "playlists.json", "smart-playlists.json", "smart-playlists-jellyfin.json", "listening-history.json", EVENTS, "listening-events.sqlite-wal", "listening-events.sqlite-journal",
    "equalizer-shared-v1.json", "headphones-v1.json", "navidrome-favorites.json", "jellyfin-favorites.json", "radio-favorites.json",
];

type Step<'a> = &'a mut dyn FnMut(&str) -> Result<(), String>;
#[cfg(test)]
const POWER_CUT: &str = "TEST_POWER_CUT";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind { Restore, Undo, Relink }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Phase { Armed, Applying, Committed, RolledBack, Refused, Seen }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Undo { generation: String, applied_at: u64, backup_created_at: u64 }

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    version: u32,
    kind: Kind,
    phase: Phase,
    at: u64,
    /// The archive of a restore.
    digest: Option<String>,
    /// What was in place before the operation.
    generation: Option<String>,
    reason: Option<String>,
    /// The interface has choices of its own to put in place.
    preferences: bool,
    /// How many references a relink brought back.
    relinked: usize,
    undo: Option<Undo>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Generation { version: u32, files: BTreeMap<String, Option<String>> }

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Links { version: u32, proofs: BTreeMap<String, Proof> }

/// What the search in this computer proved, waiting for the next start.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Found { version: u32, mark: CatalogMark, map: BTreeMap<String, String>, members: Vec<FoundMember> }
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FoundMember { id: i64, reference: String, link: MemberLink }

/// `own` is what this same profile had, and not what a backup brought.
struct Plan { files: BTreeMap<&'static str, Option<Vec<u8>>>, links: Option<Vec<u8>>, collections: Option<PortableCollections>, settings: Option<PortableSettings>, own: bool, preferences: Option<Vec<u8>>, relinked: usize }

/// The profile that an operation works on.
struct Profile<'a> { dir: &'a Path, catalog: &'a SqliteLibraryState }

impl Profile<'_> {
    fn state(&self, name: &str) -> PathBuf { self.dir.join(STATE_DIR).join(name) }
    fn place(&self, name: &str) -> PathBuf { if name == LINKS { self.state(name) } else { self.dir.join(name) } }
    fn journal(&self) -> Result<Option<Journal>, String> { read_journal(self.dir) }
    fn record(&self, journal: &Journal) -> Result<(), String> { write_json(&self.state(JOURNAL), journal) }
    fn collections(&self) -> Result<PortableCollections, String> {
        serde_json::from_slice(&self.catalog.export_personal_collections()?).map_err(|_| "COLLECTION_PORTABLE_UNAVAILABLE".into())
    }
    fn put_collections(&self, data: &PortableCollections) -> Result<(), String> {
        self.catalog.replace_personal_collections(&serde_json::to_vec(data).map_err(|_| ARCHIVE_ERROR)?)?;
        if sorted(self.collections()?) != sorted(data.clone()) { return Err("BACKUP_VERIFY_FAILED".into()); }
        Ok(())
    }
}

fn sorted(mut data: PortableCollections) -> PortableCollections {
    data.collections.sort_by_key(|item| item.id);
    data.members.sort_by_key(|item| item.id);
    data.snapshots.sort_by_key(|item| item.member_id);
    data.files.sort_by_key(|item| (item.member_id, item.position));
    data.segments.sort_by_key(|item| (item.member_id, item.position));
    data
}
fn write_json(path: &Path, value: &impl Serialize) -> Result<(), String> {
    archive::write_private(path, &serde_json::to_vec(value).map_err(|_| ARCHIVE_ERROR)?, "backup restore state").map_err(|_| "BACKUP_WRITE_FAILED".into())
}
fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    archive::read_private_file(path, MAX_ARCHIVE_SIZE)?.map(|bytes| serde_json::from_slice(&bytes).map_err(|_| "BACKUP_RESTORE_STATE_INVALID".into())).transpose()
}
fn read_journal(dir: &Path) -> Result<Option<Journal>, String> {
    let journal: Option<Journal> = read_json(&dir.join(STATE_DIR).join(JOURNAL))?;
    if journal.as_ref().is_some_and(|journal| journal.version != 1 || !journal.generation.iter().chain(journal.undo.iter().map(|undo| &undo.generation)).all(|name| valid_generation(name))) {
        return Err("BACKUP_RESTORE_STATE_INVALID".into());
    }
    Ok(journal)
}
fn valid_generation(name: &str) -> bool { name.strip_prefix("before-").is_some_and(|id| id.len() == 16 && id.bytes().all(|byte| byte.is_ascii_hexdigit())) }
fn remove(path: &Path) -> Result<(), String> { crate::persistence::remove_private_synced(path, "backup restore state").map(|_| ()).map_err(|_| "BACKUP_WRITE_FAILED".into()) }

/// The file as it is, whatever its mode: SQLite gives its log the mode of the session.
fn read_live(path: &Path) -> Result<Option<Vec<u8>>, String> {
    use std::{io::Read, os::unix::fs::{MetadataExt, OpenOptionsExt}};
    let file = match std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC).open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("BACKUP_SOURCE_UNAVAILABLE".into()),
    };
    let meta = file.metadata().map_err(|_| "BACKUP_SOURCE_UNAVAILABLE")?;
    if !meta.is_file() || meta.uid() != unsafe { libc::geteuid() } || meta.nlink() != 1 { return Err("BACKUP_SOURCE_UNSAFE".into()); }
    if meta.len() > MAX_ARCHIVE_SIZE { return Err("BACKUP_SOURCE_TOO_LARGE".into()); }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(MAX_ARCHIVE_SIZE + 1).read_to_end(&mut bytes).map_err(|_| "BACKUP_SOURCE_UNAVAILABLE")?;
    Ok(Some(bytes))
}
fn put(path: &Path, bytes: Option<&[u8]>) -> Result<(), String> {
    match bytes {
        Some(bytes) => archive::write_private(path, bytes, "restored data").map_err(|_| "BACKUP_WRITE_FAILED".to_owned())?,
        None => if path.symlink_metadata().is_ok() { remove(path)?; },
    }
    if read_live(path)?.as_deref() != bytes { return Err("BACKUP_VERIFY_FAILED".into()); }
    Ok(())
}

// ---------------------------------------------------------------- references

fn marker(reference: &str) -> String { archive::unresolved_local_reference(reference) }

/// Two different files may have had the same address on two computers. Then neither proof decides.
fn add_proof(proofs: &mut BTreeMap<String, Proof>, refused: &mut BTreeSet<String>, reference: String, proof: Proof) {
    if refused.contains(&reference) { return; }
    if proofs.get(&reference).is_some_and(|known| *known != proof) { proofs.remove(&reference); refused.insert(reference); return; }
    proofs.insert(reference, proof);
}

#[derive(Deserialize)]
struct PlaylistReferences { playlists: Vec<PlaylistItems> }
#[derive(Deserialize)]
struct PlaylistItems { items: Vec<Located> }
#[derive(Deserialize)]
struct RecentReferences { entries: Vec<RecentEntry> }
#[derive(Deserialize)]
struct RecentEntry { track: Located }
#[derive(Deserialize)]
struct Located { media_locator: Option<crate::audio::MediaLocator> }

/// The local references of some parts of a backup. Albums are named by their identity.
fn local_references<'a>(part: impl Fn(ComponentId) -> Option<&'a [u8]>, events: Option<Vec<String>>) -> Result<BTreeSet<String>, String> {
    let invalid = |_| "BACKUP_COMPONENT_INVALID".to_owned();
    let mut found = BTreeSet::new();
    if let Some(bytes) = part(ComponentId::Favorites) {
        for favorite in serde_json::from_slice::<Vec<FavoriteAlbum>>(bytes).map_err(invalid)?.into_iter().filter(|favorite| favorite.source == "local") {
            found.insert(match archive::original_local_reference(&favorite.path_or_key) {
                Some(original) => marker(backup_links::album_of(&original)),
                None => backup_links::album_of(&favorite.path_or_key).to_owned(),
            });
        }
    }
    let mut located = Vec::new();
    if let Some(bytes) = part(ComponentId::Playlists) { located.extend(serde_json::from_slice::<PlaylistReferences>(bytes).map_err(invalid)?.playlists.into_iter().flat_map(|playlist| playlist.items)); }
    if let Some(bytes) = part(ComponentId::RecentTracks) { located.extend(serde_json::from_slice::<RecentReferences>(bytes).map_err(invalid)?.entries.into_iter().map(|entry| entry.track)); }
    found.extend(located.into_iter().filter_map(|item| match item.media_locator { Some(crate::audio::MediaLocator::Local { uri }) => Some(uri), _ => None }));
    found.extend(events.into_iter().flatten());
    Ok(found)
}
/// The references of the play events of a backup, and how many plays there are.
fn events_in(bytes: &[u8]) -> Result<(Vec<String>, u64), String> {
    let copy = tempfile::NamedTempFile::new().map_err(|_| "BACKUP_TEMP_UNAVAILABLE")?;
    std::fs::write(copy.path(), bytes).map_err(|_| "BACKUP_TEMP_UNAVAILABLE")?;
    crate::listening_history::event_references(copy.path())
}

/// The proofs that go inside a new backup, and how many references have none.
pub(crate) fn references_of(components: &[Component], dir: &Path, catalog: &SqliteLibraryState, config: &AppConfig, progress: &(dyn Fn(usize, usize) + Sync)) -> Result<(LocalReferences, usize), String> {
    let part = |id| components.iter().find(|component| component.id == id).map(|component| component.bytes.as_slice());
    let events = part(ComponentId::ListeningEvents).map(events_in).transpose()?.map(|(references, _)| references);
    let references = local_references(part, events)?;
    let (unresolved, current): (BTreeSet<_>, BTreeSet<_>) = references.into_iter().partition(|reference| reference.starts_with(UNRESOLVED_LOCAL));
    let total = current.len();
    let mut proofs = backup_links::prove(catalog.database_path(), &current, &|done| progress(done, total))?;
    let known: Links = read_json(&dir.join(STATE_DIR).join(LINKS))?.unwrap_or_default();
    proofs.extend(known.proofs.into_iter().filter(|(reference, _)| unresolved.contains(reference)));
    let missing = current.iter().chain(&unresolved).filter(|reference| !proofs.contains_key(*reference)).count();
    Ok((LocalReferences::new(catalog.mark()?, config.plex_server_id.clone(), proofs), missing))
}

/// Follows a reference that came from a backup to what was proved here.
fn resolved(map: &BTreeMap<String, String>, value: &str) -> Option<String> {
    let original = archive::original_local_reference(value)?;
    if let Some(track) = map.get(value) { return Some(track.clone()); }
    let album = backup_links::album_of(&original);
    map.get(&marker(album)).map(|found| original.replacen(album, found, 1))
}

// ------------------------------------------------------------------- restore

fn plan_restore(profile: &Profile, config: &AppConfig, bytes: &[u8]) -> Result<Plan, String> {
    let parsed = archive::parse(bytes)?;
    archive::validate_components(&parsed)?;
    let part = |id| archive::component(&parsed, id);
    let origin = part(ComponentId::LocalReferences).map(LocalReferences::read).transpose()?;
    let here = profile.catalog.mark()?;
    let trusted = |reference: &str| origin.as_ref().is_some_and(|origin| origin.mark.still_means(&here, reference));
    let quarantine = |reference: &str| (!reference.starts_with(UNRESOLVED_LOCAL) && !trusted(reference)).then(|| marker(reference));
    let server = config.plex_server_id.as_deref();
    let origin_server = origin.as_ref().and_then(|origin| origin.plex_server_id.as_deref());
    let favorite = |album: &FavoriteAlbum, value: &str| match album.source.as_str() {
        "local" => quarantine(value),
        "plex" if value.starts_with(UNRESOLVED_PLEX) => None,
        "plex" => {
            // A Plex album is only a number; the server gives it a meaning.
            let owner = album.plex_image.as_ref().filter(|image| image.is_valid()).map(|image| image.server_id.as_str()).or(origin_server);
            (owner.is_none() || owner != server).then(|| archive::unresolved_plex_reference(owner, value))
        }
        _ => None,
    };
    let work = tempfile::Builder::new().prefix("work-").tempdir_in(profile.dir.join(STATE_DIR)).map_err(|_| "BACKUP_TEMP_UNAVAILABLE")?;
    // The stores that keep something of this computer next to what is restored change a copy.
    let changed_copy = |name: &'static str, change: &dyn Fn(&Path) -> Result<(), String>| -> Result<Option<Vec<u8>>, String> {
        let copy = work.path().join(name);
        if let Some(bytes) = read_live(&profile.dir.join(name))? { archive::write_private(&copy, &bytes, name).map_err(|_| "BACKUP_WRITE_FAILED")?; }
        change(&copy)?;
        read_live(&copy)
    };
    let mut files = BTreeMap::new();
    if let Some(bytes) = part(ComponentId::Favorites) { files.insert("favorites.json", Some(FavoriteAlbum::remap(&FavoriteAlbum::canonical_portable(bytes)?, &favorite)?)); }
    if let Some(bytes) = part(ComponentId::Playlists) { files.insert("playlists.json", Some(crate::playlists::PlaylistStore::remap(&crate::playlists::PlaylistStore::canonical_portable(bytes)?, &quarantine)?)); }
    if let Some(bytes) = part(ComponentId::RecentTracks) { files.insert("listening-history.json", Some(crate::listening_history::HistoryStore::remap(&crate::listening_history::HistoryStore::canonical_portable(bytes)?, &quarantine)?)); }
    if let Some(bytes) = part(ComponentId::ListeningEvents) {
        let copy = work.path().join(EVENTS);
        archive::write_private(&copy, bytes, EVENTS).map_err(|_| "BACKUP_WRITE_FAILED")?;
        let before = crate::listening_history::event_references(&copy)?;
        crate::listening_history::remap_events(&copy, &quarantine)?;
        if crate::listening_history::event_references(&copy)?.1 != before.1 { return Err("BACKUP_VERIFY_FAILED".into()); }
        files.insert(EVENTS, read_live(&copy)?);
        files.insert("listening-events.sqlite-wal", None);
        files.insert("listening-events.sqlite-journal", None);
    }
    for (id, name) in [(ComponentId::SmartPlaylists, "smart-playlists.json"), (ComponentId::JellyfinSmartPlaylists, "smart-playlists-jellyfin.json"), (ComponentId::RadioFavorites, "radio-favorites.json"), (ComponentId::NavidromeFavorites, "navidrome-favorites.json"), (ComponentId::JellyfinFavorites, "jellyfin-favorites.json")] {
        if let Some(bytes) = part(id) { files.insert(name, Some(bytes.to_vec())); }
    }
    if let Some(bytes) = part(ComponentId::EqualizerPresets) {
        files.insert("equalizer-shared-v1.json", changed_copy("equalizer-shared-v1.json", &|copy| crate::equalizer::EqualizerStore::new(copy.to_path_buf()).restore_portable_user_presets(bytes).map_err(|_| "BACKUP_EQ_RESTORE_FAILED".into()))?);
    }
    if let Some(bytes) = part(ComponentId::Headphones) {
        files.insert("headphones-v1.json", changed_copy("headphones-v1.json", &|_| crate::headphones::store::restore_portable(work.path(), bytes).map_err(|_| "BACKUP_HEADPHONES_RESTORE_FAILED".into()))?);
    }
    let collections = part(ComponentId::PersonalCollections).map(|bytes| -> Result<PortableCollections, String> {
        let mut data: PortableCollections = serde_json::from_slice(bytes).map_err(|_| "BACKUP_COMPONENT_INVALID")?;
        for member in data.members.iter_mut().filter(|member| member.source == "local" && !trusted(&member.scope)) { member.scope = UNRESOLVED_SCOPE.into(); }
        Ok(data)
    }).transpose()?;
    // Parts that the backup does not have stay, and so do their proofs.
    let mut links: Links = read_json(&profile.state(LINKS))?.unwrap_or_default();
    let mut refused = BTreeSet::new();
    for (reference, proof) in origin.iter().flat_map(|origin| &origin.proofs) {
        if let Some(key) = if reference.starts_with(UNRESOLVED_LOCAL) { Some(reference.clone()) } else { quarantine(reference) } {
            add_proof(&mut links.proofs, &mut refused, key, proof.clone());
        }
    }
    links.version = 1;
    let mut settings = part(ComponentId::PortableSettings).map(PortableSettings::read).transpose()?;
    let preferences = part(ComponentId::InterfacePreferences).map(|bytes| -> Result<Vec<u8>, String> {
        let mut value: InterfacePreferences = serde_json::from_slice(bytes).map_err(|_| "BACKUP_PREFERENCES_INVALID")?;
        if let Some(settings) = &mut settings { settings.fill_interface_mode(value.interface_mode.as_deref()); }
        if let Some(sessions) = value.values.as_mut().and_then(|values| values.get_mut(archive::LISTENING_SESSIONS)) { *sessions = quarantine_sessions(sessions, &quarantine); }
        serde_json::to_vec(&value).map_err(|_| "BACKUP_PREFERENCES_INVALID".into())
    }).transpose()?;
    Ok(Plan { files, links: Some(serde_json::to_vec(&links).map_err(|_| ARCHIVE_ERROR)?), collections, settings, own: false, preferences, relinked: 0 })
}

/// A saved session names its tracks as `["local", <reference>]`. Text that is not that stays as it is.
fn quarantine_sessions(raw: &str, change: &dyn Fn(&str) -> Option<String>) -> String {
    let Ok(mut value) = serde_json::from_str::<serde_json::Value>(raw) else { return raw.into() };
    let albums = value.get_mut("sessions").and_then(|sessions| sessions.as_array_mut()).into_iter().flatten()
        .filter_map(|session| session.get_mut("albums")?.as_array_mut()).flatten();
    for key in albums.filter_map(|album| album.get_mut("keys")?.as_array_mut()).flatten() {
        let Some(Ok(mut parts)) = key.as_str().map(serde_json::from_str::<Vec<serde_json::Value>>) else { continue };
        let changed = match parts.as_slice() { [kind, uri] if kind == "local" => uri.as_str().and_then(change), _ => None };
        if let Some(changed) = changed { parts[1] = changed.into(); *key = serde_json::Value::String(serde_json::Value::Array(parts).to_string()); }
    }
    value.to_string()
}

// ---------------------------------------------------------------------- undo

fn read_generation(profile: &Profile, name: &str) -> Result<Plan, String> {
    let dir = profile.state(name);
    let generation: Generation = read_json(&dir.join("generation.json"))?.ok_or("BACKUP_RECOVERY_MISSING")?;
    let read = |file: &str| -> Result<Option<Vec<u8>>, String> {
        let Some(expected) = generation.files.get(file).ok_or("BACKUP_RECOVERY_INVALID")? else { return Ok(None) };
        let bytes = archive::read_private_file(&dir.join(file), MAX_ARCHIVE_SIZE)?.ok_or("BACKUP_RECOVERY_MISSING")?;
        if sha256(&bytes) != *expected { return Err("BACKUP_RECOVERY_INVALID".into()); }
        Ok(Some(bytes))
    };
    if generation.version != 1 { return Err("BACKUP_RECOVERY_INVALID".into()); }
    let mut files = BTreeMap::new();
    for name in FILES { files.insert(name, read(name)?); }
    Ok(Plan {
        files, links: read(LINKS)?,
        collections: Some(serde_json::from_slice(&read("collections.json")?.ok_or("BACKUP_RECOVERY_MISSING")?).map_err(|_| "BACKUP_RECOVERY_INVALID")?),
        settings: Some(PortableSettings::read(&read("settings.json")?.ok_or("BACKUP_RECOVERY_MISSING")?)?),
        own: true,
        // Written later, by the interface, right before it takes the restored choices.
        preferences: archive::read_private_file(&dir.join(PREFERENCES), MAX_ARCHIVE_SIZE)?,
        relinked: 0,
    })
}

/// Everything an operation may replace, copied and read back. The list is written last: without it there is no copy.
fn keep_generation(profile: &Profile, config: &AppConfig, step: Step) -> Result<String, String> {
    let name = format!("before-{:016x}", getrandom::u64().map_err(|_| "BACKUP_WRITE_FAILED")?);
    let dir = profile.state(&name);
    archive::ensure_private_dir(&dir)?;
    let mut generation = Generation { version: 1, files: BTreeMap::new() };
    let mut keep = |file: &str, bytes: Option<Vec<u8>>| -> Result<(), String> {
        step("copy")?;
        if let Some(bytes) = &bytes { put(&dir.join(file), Some(bytes))?; }
        generation.files.insert(file.into(), bytes.map(|bytes| sha256(&bytes)));
        Ok(())
    };
    for file in FILES.into_iter().chain([LINKS]) { keep(file, read_live(&profile.place(file))?)?; }
    keep("collections.json", Some(profile.catalog.export_personal_collections()?))?;
    keep("settings.json", Some(serde_json::to_vec(&PortableSettings::of(config)).map_err(|_| ARCHIVE_ERROR)?))?;
    step("copy list")?;
    write_json(&dir.join("generation.json"), &generation)?;
    Ok(name)
}

fn drop_generation(profile: &Profile, name: &str) {
    if !valid_generation(name) { return; }
    let dir = profile.state(name);
    // Only what this module writes there; anything else keeps the folder.
    for file in FILES.into_iter().chain([LINKS, "collections.json", "settings.json", PREFERENCES, "generation.json"]) { let _ = std::fs::remove_file(dir.join(file)); }
    let _ = std::fs::remove_dir(dir);
}
/// Working copies of a start that was cut short.
fn remove_leftovers(profile: &Profile) {
    let Ok(entries) = std::fs::read_dir(profile.dir.join(STATE_DIR)) else { return };
    for entry in entries.flatten().filter(|entry| entry.file_name().to_string_lossy().starts_with("work-") && entry.file_type().is_ok_and(|kind| kind.is_dir())) { let _ = std::fs::remove_dir_all(entry.path()); }
}
fn drop_other_generations(profile: &Profile, journal: &Journal) {
    let Ok(entries) = std::fs::read_dir(profile.dir.join(STATE_DIR)) else { return };
    for name in entries.flatten().filter_map(|entry| entry.file_name().into_string().ok()).filter(|name| valid_generation(name)) {
        if journal.generation.as_ref() != Some(&name) && journal.undo.as_ref().map(|undo| &undo.generation) != Some(&name) { drop_generation(profile, &name); }
    }
}

// -------------------------------------------------------------------- relink

fn plan_relink(profile: &Profile, config: &AppConfig) -> Result<Option<Plan>, String> {
    let here = profile.catalog.mark()?;
    let mut found: Option<Found> = read_json(&profile.state(FOUND))?;
    // The folders changed after the search: it has to be done again.
    if found.as_ref().is_some_and(|found| found.version != 1 || found.mark != here) { found = None; }
    let (map, members) = found.map(|found| (found.map, found.members)).unwrap_or_default();
    let count = std::cell::Cell::new(0);
    let local = |value: &str| resolved(&map, value).inspect(|_| count.set(count.get() + 1));
    let server = config.plex_server_id.as_deref();
    let mut files = BTreeMap::new();
    if let Some(bytes) = read_live(&profile.dir.join("favorites.json"))? {
        let changed = FavoriteAlbum::remap(&bytes, &|album, value| {
            if album.source == "local" { return local(value); }
            archive::original_plex_reference(value).filter(|(owner, _)| owner.is_some() && owner.as_deref() == server).map(|(_, original)| { count.set(count.get() + 1); original })
        });
        // Each album has an identity and an address, and both change.
        let albums = count.replace(0) / 2;
        if albums > 0 { files.insert("favorites.json", Some(changed?)); count.set(albums); }
    }
    let mut change = |name: &'static str, remap: &dyn Fn(&[u8]) -> Result<Vec<u8>, String>| -> Result<(), String> {
        let before = count.get();
        if let Some(bytes) = read_live(&profile.dir.join(name))? {
            let changed = remap(&bytes);
            if count.get() > before { files.insert(name, Some(changed?)); }
        }
        Ok(())
    };
    if !map.is_empty() {
        change("playlists.json", &|bytes| crate::playlists::PlaylistStore::remap(bytes, &local))?;
        change("listening-history.json", &|bytes| crate::listening_history::HistoryStore::remap(bytes, &local))?;
        let live = profile.dir.join(EVENTS);
        if live.symlink_metadata().is_ok() {
            let work = tempfile::Builder::new().prefix("work-").tempdir_in(profile.dir.join(STATE_DIR)).map_err(|_| "BACKUP_TEMP_UNAVAILABLE")?;
            let copy = work.path().join(EVENTS);
            // A copy made by SQLite itself, with what is still in its log.
            crate::listening_history::copy_events(&live, &copy)?;
            let (plays, before) = (crate::listening_history::event_references(&copy)?.1, count.get());
            crate::listening_history::remap_events(&copy, &local)?;
            if crate::listening_history::event_references(&copy)?.1 != plays { return Err("BACKUP_VERIFY_FAILED".into()); }
            if count.get() > before {
                files.insert(EVENTS, read_live(&copy)?);
                files.insert("listening-events.sqlite-wal", None);
                files.insert("listening-events.sqlite-journal", None);
            }
        }
    }
    let mut data = profile.collections()?;
    let mut changed = false;
    for FoundMember { id, reference, link } in members {
        if !data.members.iter().any(|member| member.id == id && member.scope == UNRESOLVED_SCOPE && member.reference == reference) { continue; }
        if link.apply(&mut data, id) { changed = true; count.set(count.get() + 1); }
    }
    if count.get() == 0 { return Ok(None); }
    let mut links: Links = read_json(&profile.state(LINKS))?.unwrap_or_default();
    links.version = 1;
    links.proofs.retain(|reference, _| !map.contains_key(reference));
    Ok(Some(Plan { files, links: Some(serde_json::to_vec(&links).map_err(|_| ARCHIVE_ERROR)?), collections: changed.then_some(data), settings: None, own: false, preferences: None, relinked: count.get() }))
}

// ---------------------------------------------------------------- operations

fn apply(profile: &Profile, config: &mut AppConfig, plan: &Plan, step: Step) -> Result<(), String> {
    if plan.files.contains_key(EVENTS) {
        // It describes the old log and nobody has the events open.
        step(EVENTS_SHARED_MEMORY)?;
        let shared = profile.dir.join(EVENTS_SHARED_MEMORY);
        if shared.symlink_metadata().is_ok() { std::fs::remove_file(shared).map_err(|_| "BACKUP_WRITE_FAILED")?; }
    }
    for (name, bytes) in &plan.files { step(name)?; put(&profile.dir.join(name), bytes.as_deref())?; }
    step(LINKS)?;
    put(&profile.state(LINKS), plan.links.as_deref())?;
    if let Some(data) = &plan.collections { step("collections")?; profile.put_collections(data)?; }
    if let Some(settings) = &plan.settings {
        step("settings")?;
        let mut next = config.clone();
        if plan.own { settings.clone().put_back(&mut next); } else { settings.clone().apply(&mut next); }
        if next != *config {
            next.save_to_path(&profile.dir.join("config.json")).map_err(|_| "BACKUP_CONFIG_RESTORE_FAILED")?;
            *config = next;
        }
    }
    Ok(())
}

/// Reads everything again as the application will.
fn verify(profile: &Profile, config: &AppConfig, plan: &Plan) -> Result<(), String> {
    for (name, bytes) in &plan.files { if read_live(&profile.dir.join(name))?.as_deref() != bytes.as_deref() { return Err("BACKUP_VERIFY_FAILED".into()); } }
    if plan.settings.is_some() && AppConfig::load_from_path(&profile.dir.join("config.json")).map_err(|_| "BACKUP_VERIFY_FAILED")? != *config { return Err("BACKUP_VERIFY_FAILED".into()); }
    Ok(())
}
fn verify_readable(profile: &Profile) -> Result<(), String> {
    if profile.dir.join(EVENTS).symlink_metadata().is_ok() { archive::verify_active(profile.dir, profile.catalog)?; }
    crate::smart_playlists::portable_snapshot(&profile.dir.join("smart-playlists.json"))?;
    crate::smart_playlists::portable_snapshot(&profile.dir.join("smart-playlists-jellyfin.json"))?;
    crate::radio::Store::portable_snapshot(&profile.dir.join("radio-favorites.json"))?;
    crate::headphones::store::portable_snapshot(profile.dir).map(|_| ())
}

fn put_back(profile: &Profile, config: &mut AppConfig, generation: &str) -> Result<(), String> {
    let plan = read_generation(profile, generation)?;
    apply(profile, config, &plan, &mut |_| Ok(()))?;
    verify(profile, config, &plan)
}

fn run(profile: &Profile, config: &mut AppConfig, mut journal: Journal, step: Step) -> Result<Journal, String> {
    let backup_created_at = std::cell::Cell::new(0);
    let prepared = (|| -> Result<Option<(Plan, String)>, String> {
        // Before the working copies, which need room too.
        if archive::available_space(profile.dir)? < MARGIN { return Err("BACKUP_SPACE_INSUFFICIENT".into()); }
        let plan = match journal.kind {
            Kind::Restore => {
                let bytes = archive::read_private_file(&profile.state(STAGED), MAX_ARCHIVE_SIZE)?.ok_or("BACKUP_STAGE_MISSING")?;
                if Some(sha256(&bytes)) != journal.digest { return Err("BACKUP_STAGE_CHANGED".into()); }
                backup_created_at.set(archive::parse(&bytes)?.summary.created_at);
                plan_restore(profile, config, &bytes)?
            }
            Kind::Undo => read_generation(profile, &journal.undo.as_ref().ok_or("BACKUP_UNDO_MISSING")?.generation)?,
            Kind::Relink => match plan_relink(profile, config)? { Some(plan) => plan, None => return Ok(None) },
        };
        let size = |bytes: &Option<Vec<u8>>| bytes.as_ref().map_or(0, |bytes| bytes.len() as u64);
        let mut needed = MARGIN + plan.files.values().map(size).sum::<u64>();
        for name in FILES { needed += profile.dir.join(name).symlink_metadata().map_or(0, |meta| meta.len()); }
        if archive::available_space(profile.dir)? < needed { return Err("BACKUP_SPACE_INSUFFICIENT".into()); }
        Ok(Some((plan, keep_generation(profile, config, &mut *step)?)))
    })();
    let (plan, generation) = match prepared {
        Ok(Some(prepared)) => prepared,
        Ok(None) => return Ok(journal),
        #[cfg(test)]
        Err(error) if error == POWER_CUT => return Err(error),
        // Nothing was touched. The prepared file goes first: on a full disk it gives room to write the refusal,
        // and without it an old request can never run by itself later.
        Err(reason) => { if journal.kind == Kind::Restore { let _ = remove(&profile.state(STAGED)); } journal.phase = Phase::Refused; journal.reason = Some(reason); journal.at = archive::now()?; let _ = profile.record(&journal); drop_other_generations(profile, &journal); return Ok(journal); }
    };
    journal.phase = Phase::Applying;
    journal.generation = Some(generation.clone());
    let previous = journal.clone();
    let result = (|| -> Result<Journal, String> {
        step("applying")?;
        profile.record(&journal)?;
        apply(profile, config, &plan, &mut *step)?;
        step("verify")?;
        verify(profile, config, &plan)?;
        verify_readable(profile)?;
        let at = archive::now()?;
        if let Some(preferences) = &plan.preferences { step("preferences")?; put(&profile.state(PREFERENCES), Some(preferences))?; }
        let mut done = Journal { phase: Phase::Committed, at, reason: None, preferences: plan.preferences.is_some() || (journal.kind == Kind::Relink && journal.preferences), relinked: plan.relinked, ..journal.clone() };
        match done.kind {
            Kind::Restore => done.undo = Some(Undo { generation: generation.clone(), applied_at: at, backup_created_at: backup_created_at.get() }),
            Kind::Undo => done.undo = None,
            Kind::Relink => {}
        }
        step("commit")?;
        profile.record(&done)?;
        Ok(done)
    })();
    match result {
        Ok(done) => {
            // What is left over is never needed again; failing to remove it is not a failure.
            let _ = remove(&profile.state(FOUND));
            if done.kind == Kind::Restore { let _ = remove(&profile.state(STAGED)); }
            drop_other_generations(profile, &done);
            Ok(done)
        }
        #[cfg(test)]
        Err(error) if error == POWER_CUT => Err(error),
        Err(reason) => {
            eprintln!("[Backup] {} did not finish: {}", if previous.kind == Kind::Restore { "restore" } else { "operation" }, crate::diagnostics::error_summary(&reason));
            roll_back(profile, config, previous, &reason)
        }
    }
}

fn roll_back(profile: &Profile, config: &mut AppConfig, mut journal: Journal, reason: &str) -> Result<Journal, String> {
    put_back(profile, config, journal.generation.as_deref().ok_or("BACKUP_RECOVERY_MISSING")?)?;
    journal.phase = Phase::RolledBack;
    journal.reason = Some(reason.into());
    journal.at = archive::now()?;
    profile.record(&journal)?;
    let _ = remove(&profile.state(FOUND));
    eprintln!("[Backup] previous data is back in place");
    Ok(journal)
}

fn at_startup_with(profile: &Profile, config: &mut AppConfig, step: Step) -> Result<Option<Journal>, String> {
    if profile.dir.join(STATE_DIR).symlink_metadata().is_err() { return Ok(None); }
    archive::ensure_private_dir(&profile.dir.join(STATE_DIR))?;
    remove_leftovers(profile);
    let journal = profile.journal()?;
    match journal {
        Some(journal) if journal.phase == Phase::Applying => roll_back(profile, config, journal, "BACKUP_INTERRUPTED").map(Some),
        Some(journal) if journal.phase == Phase::Armed => run(profile, config, journal, step).map(Some),
        // Without a journal nothing was ever restored, and there is nothing to relink.
        Some(journal) => {
            let waiting = profile.state(FOUND).symlink_metadata().is_ok() || has_plex_waiting(profile.dir, config);
            if !waiting { return Ok(None); }
            let relink = Journal { kind: Kind::Relink, relinked: 0, reason: None, ..journal };
            run(profile, config, relink, step).map(Some)
        }
        None => Ok(None),
    }
}

/// Runs what was confirmed before Sonante closed. An error means that the data is neither
/// the old nor the new one, and the profile must not be opened.
pub(crate) fn at_startup(dir: &Path, catalog: &SqliteLibraryState, config: &mut AppConfig) -> Result<(), String> {
    at_startup_with(&Profile { dir, catalog }, config, &mut |_| Ok(())).map(|_| ()).map_err(|error| {
        eprintln!("[Backup] {}", crate::diagnostics::error_summary(&error));
        RECOVERY_REQUIRED.into()
    })
}

fn has_plex_waiting(dir: &Path, config: &AppConfig) -> bool {
    let Some(server) = config.plex_server_id.as_deref() else { return false };
    let favorites: Vec<FavoriteAlbum> = read_live(&dir.join("favorites.json")).ok().flatten().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    favorites.iter().any(|album| archive::original_plex_reference(&album.path_or_key).is_some_and(|(owner, _)| owner.as_deref() == Some(server)))
}

// ------------------------------------------------------- while Sonante is open

fn idle(dir: &Path) -> Result<Option<Journal>, String> {
    let journal = read_journal(dir)?;
    if journal.as_ref().is_some_and(|journal| matches!(journal.phase, Phase::Armed | Phase::Applying)) { return Err("BACKUP_RESTORE_PENDING".into()); }
    Ok(journal)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Inspection {
    summary: BackupSummary,
    /// The parts that this backup does not have. What is on this computer stays.
    absent: Vec<ComponentId>,
    /// Written by this same library, so its music is recognized at once.
    same_library: bool,
    local_references: usize,
    local_with_proof: usize,
}

fn stage(dir: &Path, catalog: &SqliteLibraryState, bytes: &[u8]) -> Result<Inspection, String> {
    let _operation = BACKUP_OPERATION.lock().map_err(|_| "BACKUP_BUSY")?;
    idle(dir)?;
    let mut parsed = archive::parse(bytes)?;
    archive::validate_components(&parsed)?;
    let part = |id| archive::component(&parsed, id);
    let events = part(ComponentId::ListeningEvents).map(events_in).transpose()?;
    let plays = events.as_ref().map(|(_, plays)| *plays);
    let mut references = local_references(part, events.map(|(references, _)| references))?;
    let origin = part(ComponentId::LocalReferences).map(LocalReferences::read).transpose()?;
    let mut proved = origin.as_ref().map_or(0, |origin| references.iter().filter(|reference| origin.proofs.contains_key(*reference)).count());
    if let Some(bytes) = part(ComponentId::PersonalCollections) {
        let data: PortableCollections = serde_json::from_slice(bytes).map_err(|_| "BACKUP_COMPONENT_INVALID")?;
        for member in data.members.iter().filter(|member| member.source == "local") {
            references.insert(format!("member:{}", member.id));
            if backup_links::member_proof(&data, member.id).is_some() { proved += 1; }
        }
    }
    let here = catalog.mark()?;
    let same_library = origin.as_ref().is_some_and(|origin| !here.catalog_id.is_empty() && origin.mark.catalog_id == here.catalog_id);
    let counts: Vec<Option<u64>> = ComponentId::ALL.iter().map(|id| part(*id).and_then(|bytes| if *id == ComponentId::ListeningEvents { plays } else { count(*id, bytes) })).collect();
    let absent = ComponentId::ALL.into_iter().filter(|id| *id != ComponentId::LocalReferences && part(*id).is_none()).collect();
    for item in &mut parsed.summary.components { item.items = ComponentId::ALL.iter().position(|id| format!("{id:?}") == item.id).and_then(|index| counts[index]); }
    archive::ensure_private_dir(&dir.join(STATE_DIR))?;
    archive::write_private(&dir.join(STATE_DIR).join(STAGED), bytes, "staged backup").map_err(|_| "BACKUP_WRITE_FAILED")?;
    Ok(Inspection { local_references: references.len(), local_with_proof: proved, summary: parsed.summary, absent, same_library })
}

fn count(id: ComponentId, bytes: &[u8]) -> Option<u64> {
    let value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let length = |value: Option<&serde_json::Value>| value.and_then(|value| value.as_array()).map(|items| items.len() as u64);
    match id {
        ComponentId::Favorites | ComponentId::EqualizerPresets => length(Some(&value)),
        ComponentId::Playlists | ComponentId::SmartPlaylists | ComponentId::JellyfinSmartPlaylists => length(value.get("playlists")),
        ComponentId::PersonalCollections => length(value.get("collections")),
        ComponentId::RecentTracks => length(value.get("entries")),
        ComponentId::Headphones => length(value.get("headphones")),
        ComponentId::RadioFavorites => length(value.get("stations")),
        ComponentId::NavidromeFavorites | ComponentId::JellyfinFavorites => value.get("accounts").and_then(|accounts| accounts.as_object()).map(|accounts| accounts.values().filter_map(|albums| length(Some(albums))).sum()),
        _ => None,
    }
}

fn arm(dir: &Path, digest: &str) -> Result<(), String> {
    let _operation = BACKUP_OPERATION.lock().map_err(|_| "BACKUP_BUSY")?;
    let undo = idle(dir)?.and_then(|journal| journal.undo);
    let state = dir.join(STATE_DIR);
    let bytes = archive::read_private_file(&state.join(STAGED), MAX_ARCHIVE_SIZE)?.ok_or("BACKUP_STAGE_MISSING")?;
    if sha256(&bytes) != digest { return Err("BACKUP_STAGE_CHANGED".into()); }
    write_json(&state.join(JOURNAL), &Journal { version: 1, kind: Kind::Restore, phase: Phase::Armed, at: archive::now()?, digest: Some(digest.into()), generation: None, reason: None, preferences: false, relinked: 0, undo })
}
fn arm_undo(dir: &Path) -> Result<(), String> {
    let _operation = BACKUP_OPERATION.lock().map_err(|_| "BACKUP_BUSY")?;
    let journal = idle(dir)?.filter(|journal| journal.undo.is_some()).ok_or("BACKUP_UNDO_MISSING")?;
    write_json(&dir.join(STATE_DIR).join(JOURNAL), &Journal { kind: Kind::Undo, phase: Phase::Armed, at: archive::now()?, digest: None, generation: None, reason: None, preferences: false, relinked: 0, ..journal })
}
fn cancel(dir: &Path) -> Result<(), String> {
    let _operation = BACKUP_OPERATION.lock().map_err(|_| "BACKUP_BUSY")?;
    let Some(journal) = read_journal(dir)?.filter(|journal| journal.phase == Phase::Armed) else { return Ok(()) };
    write_json(&dir.join(STATE_DIR).join(JOURNAL), &Journal { phase: Phase::Seen, ..journal })?;
    let _ = remove(&dir.join(STATE_DIR).join(STAGED));
    Ok(())
}
fn acknowledge(dir: &Path) -> Result<(), String> {
    let _operation = BACKUP_OPERATION.lock().map_err(|_| "BACKUP_BUSY")?;
    match read_journal(dir)? {
        Some(journal) if matches!(journal.phase, Phase::Committed | Phase::RolledBack | Phase::Refused) => write_json(&dir.join(STATE_DIR).join(JOURNAL), &Journal { phase: Phase::Seen, ..journal }),
        _ => Ok(()),
    }
}

/// What the interface had, kept before it takes the restored choices. The first copy wins: a second one could be half new.
fn keep_preferences(dir: &Path, current: &str) -> Result<(), String> {
    let _operation = BACKUP_OPERATION.lock().map_err(|_| "BACKUP_BUSY")?;
    let current = archive::normalized_interface_preferences(current)?;
    let Some(undo) = read_journal(dir)?.filter(|journal| journal.preferences).and_then(|journal| journal.undo) else { return Ok(()) };
    let path = dir.join(STATE_DIR).join(&undo.generation).join(PREFERENCES);
    if path.symlink_metadata().is_ok() { return Ok(()); }
    archive::write_private(&path, &current, PREFERENCES).map_err(|_| "BACKUP_WRITE_FAILED".into())
}
fn preferences_done(dir: &Path) -> Result<(), String> {
    let _operation = BACKUP_OPERATION.lock().map_err(|_| "BACKUP_BUSY")?;
    let Some(journal) = read_journal(dir)?.filter(|journal| journal.preferences) else { return Ok(()) };
    write_json(&dir.join(STATE_DIR).join(JOURNAL), &Journal { preferences: false, ..journal })?;
    let _ = remove(&dir.join(STATE_DIR).join(PREFERENCES));
    Ok(())
}

/// Reads the unresolved references that are in use now.
fn waiting(profile: &Profile) -> Result<(BTreeSet<String>, usize, PortableCollections), String> {
    let read = |name: &str| read_live(&profile.dir.join(name));
    let (favorites, playlists, recent) = (read("favorites.json")?, read("playlists.json")?, read("listening-history.json")?);
    let events = profile.dir.join(EVENTS);
    let events = if events.symlink_metadata().is_ok() { Some(crate::listening_history::event_references(&events)?.0) } else { None };
    let references = local_references(|id| match id { ComponentId::Favorites => favorites.as_deref(), ComponentId::Playlists => playlists.as_deref(), ComponentId::RecentTracks => recent.as_deref(), _ => None }, events)?;
    let plex = favorites.as_deref().map(serde_json::from_slice::<Vec<FavoriteAlbum>>).transpose().map_err(|_| "BACKUP_COMPONENT_INVALID")?.unwrap_or_default()
        .iter().filter(|album| album.path_or_key.starts_with(UNRESOLVED_PLEX)).count();
    let mut data = profile.collections()?;
    data.members.retain(|member| member.source == "local" && member.scope == UNRESOLVED_SCOPE);
    Ok((references.into_iter().filter(|reference| reference.starts_with(UNRESOLVED_LOCAL)).collect(), plex, data))
}

/// Looks in the music folders of this computer for what came from a backup. Only writes what it proved, for the next start.
fn search(dir: &Path, catalog: &SqliteLibraryState) -> Result<(), String> {
    let profile = Profile { dir, catalog };
    let (references, _, data) = waiting(&profile)?;
    if references.is_empty() && data.members.is_empty() { return Ok(()); }
    let known: Links = read_json(&profile.state(LINKS))?.unwrap_or_default();
    let mut proofs: BTreeMap<String, Proof> = known.proofs.into_iter().filter(|(reference, _)| references.contains(reference)).collect();
    let name = |id: i64| format!("member:{id}");
    for member in &data.members { if let Some(proof) = backup_links::member_proof(&data, member.id) { proofs.insert(name(member.id), proof); } }
    let mark = catalog.mark()?;
    let mut map = backup_links::find(catalog.database_path(), &proofs)?;
    let mut members = Vec::new();
    for member in &data.members {
        if let Some(album) = map.remove(&name(member.id)) { members.push(FoundMember { id: member.id, reference: member.reference.clone(), link: backup_links::member_link(catalog.database_path(), &album)? }); }
    }
    let _operation = BACKUP_OPERATION.lock().map_err(|_| "BACKUP_BUSY")?;
    if map.is_empty() && members.is_empty() { return remove(&profile.state(FOUND)); }
    write_json(&profile.state(FOUND), &Found { version: 1, mark, map, members })
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Status {
    kind: Option<Kind>,
    phase: Option<Phase>,
    reason: Option<String>,
    at: u64,
    relinked: usize,
    undo: Option<UndoStatus>,
    /// Items from a backup whose music was not recognized here yet.
    waiting: usize,
    /// How many of them were found and come back at the next start.
    found: usize,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct UndoStatus { applied_at: u64, backup_created_at: u64 }

fn status(dir: &Path, catalog: &SqliteLibraryState) -> Result<Status, String> {
    let Some(journal) = read_journal(dir)? else { return Ok(Status::default()) };
    let profile = Profile { dir, catalog };
    let (references, plex, data) = waiting(&profile)?;
    let found = read_json::<Found>(&profile.state(FOUND))?.map_or(0, |found| found.map.keys().filter(|reference| references.contains(*reference)).count() + found.members.iter().filter(|item| data.members.iter().any(|member| member.id == item.id)).count());
    Ok(Status {
        kind: Some(journal.kind), phase: Some(journal.phase), reason: journal.reason, at: journal.at, relinked: journal.relinked,
        undo: journal.undo.map(|undo| UndoStatus { applied_at: undo.applied_at, backup_created_at: undo.backup_created_at }),
        waiting: references.len() + plex + data.members.len(), found,
    })
}

// ------------------------------------------------------------------ commands

const PROGRESS: &str = "personal-backup-progress";

fn main_only(window: &tauri::WebviewWindow) -> Result<(), String> { if window.label() == "main" { Ok(()) } else { Err("BACKUP_MAIN_WINDOW_ONLY".into()) } }
fn config_dir() -> PathBuf { crate::supervisor::MpdSupervisor::sonante_config_dir() }
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|_| "BACKUP_OPERATION_FAILED".to_owned())?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Created { file_name: String, summary: BackupSummary, omitted: Vec<archive::Omission>, local_without_proof: usize }

#[tauri::command]
pub async fn create_personal_backup(window: tauri::WebviewWindow, config: tauri::State<'_, crate::ConfigState>, catalog: tauri::State<'_, SqliteLibraryState>, interface_preferences: String, suggested_name: String) -> Result<Option<Created>, String> {
    use tauri::Emitter;
    main_only(&window)?;
    let config = config.0.lock().map_err(|_| "BACKUP_CONFIG_UNAVAILABLE")?.clone();
    let catalog = catalog.inner().clone();
    blocking(move || {
        let Some(mut path) = rfd::FileDialog::new().add_filter("Sonante", &["snb"]).set_file_name(&suggested_name).save_file() else { return Ok(None) };
        if path.extension().is_none_or(|extension| !extension.eq_ignore_ascii_case("snb")) { path.as_mut_os_string().push(".snb"); }
        if path.symlink_metadata().is_ok() { return Err("BACKUP_DESTINATION_EXISTS".into()); }
        let last = std::sync::Mutex::new(std::time::Instant::now());
        let created = archive::create_archive(&config_dir(), &catalog, &config, &interface_preferences, &|done, total| {
            let Ok(mut last) = last.lock() else { return };
            if done == total || last.elapsed().as_millis() > 200 { *last = std::time::Instant::now(); let _ = window.emit(PROGRESS, (done, total)); }
        })?;
        archive::write_new_file(&path, &created.archive)?;
        // What counts is what is on the disk.
        let written = archive::read_file(&path)?;
        if written != created.archive { return Err("BACKUP_VERIFY_FAILED".into()); }
        Ok(Some(Created {
            file_name: path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default(),
            summary: archive::parse(&written)?.summary, omitted: created.omitted, local_without_proof: created.local_without_proof,
        }))
    }).await
}

#[tauri::command]
pub(crate) async fn inspect_personal_backup(window: tauri::WebviewWindow, catalog: tauri::State<'_, SqliteLibraryState>) -> Result<Option<Inspection>, String> {
    main_only(&window)?;
    let catalog = catalog.inner().clone();
    blocking(move || {
        let Some(path) = rfd::FileDialog::new().add_filter("Sonante", &["snb"]).pick_file() else { return Ok(None) };
        stage(&config_dir(), &catalog, &archive::read_file(&path)?).map(Some)
    }).await
}

#[tauri::command]
pub async fn confirm_personal_restore(window: tauri::WebviewWindow, expected_digest: String) -> Result<(), String> { main_only(&window)?; blocking(move || arm(&config_dir(), &expected_digest)).await }
#[tauri::command]
pub async fn undo_personal_restore(window: tauri::WebviewWindow) -> Result<(), String> { main_only(&window)?; blocking(|| arm_undo(&config_dir())).await }
#[tauri::command]
pub async fn cancel_personal_restore(window: tauri::WebviewWindow) -> Result<(), String> { main_only(&window)?; blocking(|| cancel(&config_dir())).await }
#[tauri::command]
pub async fn acknowledge_personal_restore(window: tauri::WebviewWindow) -> Result<(), String> { main_only(&window)?; blocking(|| acknowledge(&config_dir())).await }

#[tauri::command]
pub(crate) async fn personal_backup_status(window: tauri::WebviewWindow, catalog: tauri::State<'_, SqliteLibraryState>) -> Result<Status, String> {
    main_only(&window)?;
    let catalog = catalog.inner().clone();
    blocking(move || status(&config_dir(), &catalog)).await
}
/// Looks for the restored music again and says what is waiting.
#[tauri::command]
pub(crate) async fn find_restored_music(window: tauri::WebviewWindow, catalog: tauri::State<'_, SqliteLibraryState>) -> Result<Status, String> {
    main_only(&window)?;
    let catalog = catalog.inner().clone();
    blocking(move || { search(&config_dir(), &catalog)?; status(&config_dir(), &catalog) }).await
}

/// The choices that the interface has to put in place, or nothing.
#[tauri::command]
pub async fn restored_preferences(window: tauri::WebviewWindow) -> Result<Option<serde_json::Value>, String> {
    main_only(&window)?;
    blocking(|| {
        if !read_journal(&config_dir())?.is_some_and(|journal| journal.preferences) { return Ok(None); }
        read_json(&config_dir().join(STATE_DIR).join(PREFERENCES))
    }).await
}
#[tauri::command]
pub async fn keep_interface_preferences(window: tauri::WebviewWindow, current: String) -> Result<(), String> { main_only(&window)?; blocking(move || keep_preferences(&config_dir(), &current)).await }
#[tauri::command]
pub async fn restored_preferences_done(window: tauri::WebviewWindow) -> Result<(), String> { main_only(&window)?; blocking(|| preferences_done(&config_dir())).await }

/// Once per start, long after the window is ready.
pub(crate) fn spawn_search(app: tauri::AppHandle) {
    use tauri::Manager;
    let catalog = app.state::<SqliteLibraryState>().inner().clone();
    let _ = std::thread::Builder::new().name("backup-links".into()).spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(45));
        if read_journal(&config_dir()).ok().flatten().is_none() { return; }
        if let Err(error) = search(&config_dir(), &catalog) { eprintln!("[Backup] restored music search: {}", crate::diagnostics::error_summary(&error)); }
    });
}

#[cfg(test)]
mod tests;
