//! LAN commands share native playback admission, queue revisions and volume policy.
mod edits;
mod browse;
mod plex_recent;
pub(crate) use browse::local_artist_identity;
mod album_sort;
mod collection_suggestions;
mod personal_collections;
mod servers;
mod similar;
pub(crate) use similar::{similar_record, Found};
mod menu;
pub(crate) use edits::{PlaylistEdit,TrackFavorite};
pub(crate) use personal_collections::{CollectionEdit, CollectionPlay};
/// "Play" of a personal collection, from the computer or the Appliance.
#[tauri::command]
pub(crate) async fn play_personal_collection(app: AppHandle, id: i64, intent: Option<String>) -> Result<personal_collections::CollectionPlayed, String> {
    Adapter(app).play_collection(id, None, intent, None).await
}
#[cfg(test)]
pub(crate) use edits::clear_shown_queue;
use crate::{
    audio::{CurrentMedia, PlaybackStatus, VolumeBackend},
    remote::{self, Backend, Command, Guard, QueuePage, QueueTrack, Snapshot},
    *,
};
use serde::Serialize;
use std::{collections::HashMap, sync::{Arc, Mutex}, time::{Duration, Instant}};
use tauri::{AppHandle, Emitter, Manager};
#[cfg(target_os = "linux")]
use crate::sqlite_artwork::SqliteArtworkState;
use servers::MusicServer;
#[derive(Clone)]
struct Media {
    key: String,
    current: Option<CurrentMedia>,
    thumb: Option<String>,
    plex: Option<plex::PlexImageRef>,
}
#[derive(Default)]
struct ScreenState {
    confirmed: Option<remote::Screen>,
    requested: bool,
}

impl ScreenState {
    fn request(&mut self, revision: &str, emit: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        let confirmed = self.confirmed.as_ref().ok_or("REMOTE_UNAVAILABLE")?;
        if self.requested || confirmed.revision != revision {
            return Err("REMOTE_SCREEN_CHANGED".into());
        }
        emit()?;
        self.requested = true;
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct MediaState {
    screen: Mutex<ScreenState>,
    interface: Mutex<Option<remote::InterfaceMode>>,
    badge: Mutex<Option<(ScreenBadge, std::time::Instant)>>,
    current: Mutex<Option<Media>>,
    art: Mutex<Option<(String, String, Vec<u8>)>>,
    queue_art: Mutex<QueueArtworkIndex>,
    queue_marks: Mutex<Vec<usize>>,
    categories: browse::CategoryIndex,
    plex_recent: std::sync::Arc<plex_recent::Recent<plex::PlexAlbum>>,
    artist_refs: Mutex<HashMap<String, (String, String)>>,
    local_folders: Mutex<HashMap<String, (String, Vec<String>)>>,
    library_albums: Mutex<HashMap<String, RemoteAlbumRef>>,
    plex_sources: Mutex<HashMap<String, PlexSourceRef>>,
    playlists: Mutex<HashMap<String, String>>,
    collection_albums: Mutex<HashMap<String, personal_collections::AlbumSelection>>,
    collection_read: Mutex<()>,
    radio_stations: Mutex<HashMap<String, String>>,
    rediscovery: Mutex<()>,
    local_albums: Mutex<Option<(Instant, Arc<Vec<sqlite_library::LocalBrowserAlbumDto>>)>>,
    menu: MenuSources,
}
#[derive(Default)]
struct MenuSources {
    local: menu::Source<Vec<(i64, String, usize)>>,
    servers: [menu::Source<bool>; 2],
    /// Key and title of each music library.
    plex: menu::Source<Vec<(String, String)>>,
}
/// Asks Plex for its libraries, when there is a Plex to ask.
fn ask_plex(app: &AppHandle, retry: std::time::Duration) -> Option<(plex::PlexClient, String)> {
    let client = app.state::<PlexState>().0.lock().ok()?.clone();
    let server_id = client.selected_server_id()?;
    let asked = client.clone();
    app.state::<MediaState>().menu.plex.ask(&client.owner_mark()?, retry, move || {
        Ok(tauri::async_runtime::block_on(asked.get_music_libraries())?.into_iter()
            .map(|library| (library.key, library.title)).collect())
    });
    Some((client, server_id))
}
#[derive(Clone)]
enum RemoteAlbumRef {
    Local(sqlite_library::LocalBrowserAlbumDto),
    Server { server: MusicServer, connection_id: String, account_id: String, id: String, cover_id: Option<String> },
    Plex(plex::PlexAlbum),
}
#[derive(Clone)]
struct PlexSourceRef { server_id: String, section_id: String, name: String }
#[derive(Clone)]
struct QueueArtworkRef { revision: String, index: usize, identity: String }
#[derive(Default)]
struct QueueArtworkIndex { revision: String, occurrences: HashMap<String, usize>, entries: HashMap<String, QueueArtworkRef> }
fn clean(value: &str, max: usize) -> String {
    value
        .chars()
        .filter(|c| !c.is_control())
        .take(max)
        .collect()
}
fn key(media: &Option<CurrentMedia>) -> String {
    remote::digest(&serde_json::to_vec(media).unwrap_or_default())
}
fn queue_track_identity(track: &audio::TrackMetadata) -> String {
    remote::digest(&serde_json::to_vec(&(track.media_locator.as_ref(), track.uri.as_str())).unwrap_or_default())
}
pub(crate) fn queue_wire_revision(audio_revision: &str) -> String {
    format!("q1:{}", remote::digest(audio_revision.as_bytes()))
}
fn queue_artwork_key(revision: &str, index: usize, track: &audio::TrackMetadata) -> String {
    remote::digest(&serde_json::to_vec(&(revision, index, queue_track_identity(track))).unwrap_or_default())
}
fn queue_track_has_artwork(track: &audio::TrackMetadata) -> bool {
    if track.thumb.as_deref().is_some_and(|value| image(value).is_some()) || track.plex_image.is_some() { return true; }
    match &track.media_locator {
        Some(audio::MediaLocator::Local { uri }) => !uri.is_empty(),
        Some(audio::MediaLocator::Navidrome { connection_id, song_id, .. } | audio::MediaLocator::Jellyfin { connection_id, song_id, .. }) =>
            !connection_id.is_empty() && !song_id.is_empty(),
        Some(audio::MediaLocator::Plex { .. } | audio::MediaLocator::Upnp { .. } | audio::MediaLocator::Radio { .. }) => false,
        None => !track.uri.is_empty() && !track.uri.starts_with("http://") && !track.uri.starts_with("https://"),
    }
}
fn current_plex_locator<'a>(
    tracks: &'a [audio::TrackMetadata],
    index: usize,
    server: &str,
    part: &str,
) -> Option<&'a MediaLocator> {
    tracks.get(index)?.media_locator.as_ref().filter(|locator| {
        matches!(locator, MediaLocator::Plex { server_id, part_key, .. }
            if server_id == server && part_key == part)
    })
}

/// The player counts only the items it holds; the queue list also has the unavailable ones.
fn playing_plex_locator<'a>(queue: &'a audio::QueueEditSnapshot, queue_index: usize, server: &str, part: &str) -> Option<&'a MediaLocator> {
    current_plex_locator(&queue.tracks, audio::visible_position(&queue.unavailable, queue_index), server, part)
}

/// The album number repeats between Plex servers. Old favorites without a server still match by number.
fn is_plex_favorite(favorite: &crate::favorites::FavoriteAlbum, album: &plex::PlexAlbum) -> bool {
    favorite.source == "plex"
        && (favorite.path_or_key == album.rating_key || favorite.id == album.rating_key)
        && match (favorite.plex_image.as_ref().map(|image| image.server_id.as_str()), album.server_id.as_deref()) {
            (Some(saved), Some(current)) => saved == current,
            _ => true,
        }
}

/// In "all sources", one source that does not answer is named instead of hiding the others.
fn optional_favorites<T>(source: &str, name: &'static str, read: Result<Vec<T>, String>, unavailable: &mut Vec<&'static str>) -> Result<Vec<T>, String> {
    match read {
        Err(_) if source == "all" => { unavailable.push(name); Ok(Vec::new()) }
        read => read,
    }
}

fn sqlite_artwork_locator(media: &Option<CurrentMedia>) -> Option<&str> {
    match media {
        Some(CurrentMedia::Local { uri, .. })
            if SqliteLibraryState::is_sqlite_track_locator(uri)
                || SqliteLibraryState::is_sqlite_sacd_locator(uri) => Some(uri),
        _ => None,
    }
}
fn project_queue_page(value: audio::QueueEditSnapshot, offset: usize, artwork: &mut QueueArtworkIndex) -> Result<QueuePage, String> {
    let total = value.tracks.len();
    if offset > total { return Err("REMOTE_CHANGED".into()); }
    let audio_revision = value.revision;
    let revision = queue_wire_revision(&audio_revision);
    if artwork.revision != audio_revision {
        artwork.revision.clone_from(&audio_revision);
        artwork.entries.clear();
        artwork.occurrences.clear();
    }
    let tracks = value.tracks.into_iter().enumerate().skip(offset).take(60).map(|(index, track)| {
        let art_key = queue_track_has_artwork(&track).then(|| queue_artwork_key(&revision, index, &track));
        if let Some(art_key) = &art_key {
            artwork.entries.insert(art_key.clone(), QueueArtworkRef {
                revision: audio_revision.clone(), index, identity: queue_track_identity(&track),
            });
        }
        let occurrence = edits::occurrence(&revision, index);
        artwork.occurrences.insert(occurrence.clone(), index);
        QueueTrack {
            occurrence,
            index,
            title: clean(&track.title, 512),
            artist: clean(&track.artist, 512),
            album: clean(&track.album, 512),
            duration: track.duration.filter(|value| value.is_finite() && *value > 0.),
            artwork: art_key,
        }
    }).collect();
    Ok(QueuePage { revision, total, offset, tracks, protected_index: value.protected_index })
}
fn index(media: &Option<CurrentMedia>) -> Option<usize> {
    match media {
        Some(
            CurrentMedia::Local { queue_index, .. }
            | CurrentMedia::Plex { queue_index, .. }
            | CurrentMedia::Navidrome { queue_index, .. }
            | CurrentMedia::Jellyfin { queue_index, .. }
            | CurrentMedia::Radio { queue_index, .. }
            | CurrentMedia::Upnp { queue_index, .. },
        ) => Some(*queue_index),
        _ => None,
    }
}
pub(crate) fn shared_mute_context(local_context: &str) -> String {
    remote::digest(format!("sonante-remote-shared-mute-v1:{local_context}").as_bytes())
}

fn public(status: &PlaybackStatus) -> Snapshot {
    Snapshot {
        schema: 1,
        // MPD keeps the error of a track or of an output that did not open until the next play. The
        // queue is still there, so the phone keeps its controls: it may be the only one there is.
        // Only a queue that could not be confirmed takes them away (see `remote::may_start_music`).
        available: status.snapshot_consistent && status.playback_error != Some(crate::audio::PlaybackDiagnostic::QueueUncertain),
        state: match status.state.as_str() {
            "play" => "play",
            "pause" => "pause",
            _ => "stop",
        }
        .into(),
        elapsed: if status.elapsed.is_finite() {
            status.elapsed.max(0.)
        } else {
            0.
        },
        duration: if status.duration.is_finite() {
            status.duration.max(0.)
        } else {
            0.
        },
        sound_delay_ms: status.sound_delay_ms,
        age_ms: 0,
        media: key(&status.current_media),
        title: clean(&status.title, 512),
        artist: clean(&status.artist, 512),
        album: clean(&status.album, 512),
        source: match &status.current_media {
            Some(CurrentMedia::Local { .. }) => "Local",
            Some(CurrentMedia::Plex { .. }) => "Plex",
            Some(CurrentMedia::Navidrome { .. }) => "Subsonic",
            Some(CurrentMedia::Jellyfin { .. }) => "Jellyfin",
            Some(CurrentMedia::Radio { .. }) => "Radio",
            Some(CurrentMedia::Upnp { .. }) => "UPnP",
            _ => "",
        }
        .into(),
        audio_format: clean(&status.audio_format, 100),
        index: index(&status.current_media),
        volume: status.volume.value.min(100),
        muted: status.volume.muted,
        volume_writable: status.volume.available
            && status.volume.writable
            && !matches!(status.volume.backend, VolumeBackend::DirectEquipment),
        shared_mute_context: (status.snapshot_consistent
            && status.playback_error.is_none()
            && status.volume.available
            && status.volume.writable
            && matches!(status.volume.backend, VolumeBackend::PipeWire | VolumeBackend::MpdSoftware))
            .then(|| status.volume.shared_token.as_deref().map(shared_mute_context))
            .flatten(),
        playback_error: status.playback_error,
        opening: status.opening,
        notice: status.notice.clone(),
        playback_options: status.options,
        output_transport: status.processing.as_ref().and_then(|processing| processing.transport.clone()),
    }
}
impl Media {
    fn from_playback(status: &PlaybackStatus, key: String) -> Self {
        Self {
            key,
            current: status.current_media.clone(),
            thumb: status.thumb.clone(),
            plex: status.plex_image.clone(),
        }
    }
}

#[cfg(test)]
pub(crate) fn phone_snapshot(status: &PlaybackStatus) -> Snapshot { public(status) }
#[cfg(test)]
pub(crate) fn playback_artwork_projection(status: &PlaybackStatus) -> (Option<CurrentMedia>, Option<PlexImageRef>) {
    let media = Media::from_playback(status, public(status).media);
    (media.current, media.plex)
}

pub(crate) fn publish(app: &AppHandle, status: &PlaybackStatus) {
    if crate::null_output_test_mode() {
        return;
    }
    let Some(state) = app.try_state::<remote::State>() else {
        return;
    };
    if !state.enabled.load(std::sync::atomic::Ordering::Acquire) {
        return;
    }
    let mut frame = public(status);
    // The Remote lists unavailable items too, so its position counts them.
    if let (Some(index), Some(media)) = (frame.index, app.try_state::<MediaState>()) {
        if let Ok(mut marks) = media.queue_marks.lock() {
            // Never wait for the engine here; a busy engine keeps the last known marks.
            if let Some(audio) = app.try_state::<crate::AudioState>() {
                if let Ok(audio) = audio.0.try_lock() { *marks = audio.unavailable_positions(); }
            }
            frame.index = Some(crate::audio::visible_position(&marks, index));
        }
    }
    if let Some(media) = app.try_state::<MediaState>() {
        if let Ok(mut stored) = media.current.lock() {
            *stored = Some(Media::from_playback(status, frame.media.clone()));
        }
    }
    state.publish(frame);
}
/// Where the music was when the player was last observed; None if it was not on a track.
pub(crate) fn last_place(app: &AppHandle) -> Option<(CurrentMedia, f64)> {
    let last = app.try_state::<remote::State>()?.last()?;
    let media = app.try_state::<MediaState>()?.current.lock().ok()?.as_ref().filter(|media| media.key == last.media)?.current.clone()?;
    (last.state != "stop").then_some((media, last.elapsed))
}
fn require_main(window: &tauri::WebviewWindow) -> Result<(), String> {
    if window.label() == "main" {
        Ok(())
    } else {
        Err("REMOTE_UNAVAILABLE".into())
    }
}
#[tauri::command]
pub(crate) fn publish_appliance_screen(
    window: tauri::WebviewWindow,
    revision: Option<String>,
    layout: Option<remote::ScreenLayout>,
    confirmation: Option<String>,
    vu: Option<remote::InstrumentModel>,
    spectrum: Option<remote::InstrumentModel>,
) -> Result<(), String> {
    require_main(&window)?;
    if vu.is_some_and(|model| model.layout() != remote::ScreenLayout::Vu)
        || spectrum.is_some_and(|model| model.layout() != remote::ScreenLayout::Spectrum)
    {
        return Err("REMOTE_CHANGED".into());
    }
    if [revision.as_deref(), confirmation.as_deref()].into_iter().flatten()
        .any(|value| !remote::valid_screen_revision(value))
    {
        return Err("REMOTE_CHANGED".into());
    }
    let state = window.state::<MediaState>();
    *state.screen.lock().map_err(|_| "REMOTE_BUSY")? = ScreenState {
        confirmed: revision.map(|revision| remote::Screen { layout, revision, confirmation, vu, spectrum }),
        requested: false,
    };
    Ok(())
}

/// The bit-perfect badge the computer's screen is showing. The phone only repeats it.
#[derive(Debug, Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub(crate) struct ScreenBadge {
    #[serde(skip_serializing)]
    media: CurrentMedia,
    #[serde(skip_serializing)]
    audio_format: String,
    server: bool,
    bits: u8,
    rate: u32,
    output_format: String,
    device_model: String,
    usb_controller: String,
    engine: String,
}

/// The screen reports about once a second; a report older than this is no report.
const BADGE_LIFE: std::time::Duration = std::time::Duration::from_secs(4);

/// The badge for the frame the phone is about to receive, or nothing when in doubt: an old
/// report, another track or format, or a frame that is not plainly playing at full volume.
fn badge_for(badge: &Option<(ScreenBadge, std::time::Instant)>, frame: &Snapshot) -> Option<serde_json::Value> {
    let (badge, at) = badge.as_ref()?;
    let holds = at.elapsed() < BADGE_LIFE
        && frame.available && frame.state == "play" && frame.playback_error.is_none()
        && !frame.muted && frame.volume == 100
        && key(&Some(badge.media.clone())) == frame.media
        && clean(&badge.audio_format, 100) == frame.audio_format;
    holds.then(|| serde_json::to_value(badge).ok()).flatten()
}

#[tauri::command]
pub(crate) fn publish_remote_badge(window: tauri::WebviewWindow, badge: Option<ScreenBadge>) -> Result<(), String> {
    require_main(&window)?;
    *window.state::<MediaState>().badge.lock().map_err(|_| "REMOTE_BUSY")? =
        badge.map(|badge| (badge, std::time::Instant::now()));
    Ok(())
}

#[tauri::command]
pub(crate) fn publish_remote_interface(window: tauri::WebviewWindow, mode: remote::InterfaceMode) -> Result<(), String> {
    require_main(&window)?;
    *window.state::<MediaState>().interface.lock().map_err(|_| "REMOTE_BUSY")? = Some(mode);
    Ok(())
}

fn configured(app: &AppHandle) -> Result<(), String> {
    require_network_services_enabled()?;
    let state = app.state::<ConfigState>();
    let config = state.0.lock().map_err(|_| "REMOTE_BUSY")?;
    if config.first_run {
        Err("REMOTE_UNAVAILABLE".into())
    } else {
        Ok(())
    }
}
type FolderProblems = Vec<crate::folder_recovery::FolderProblem>;
/// The state is polled: it carries the last known answer and never waits for the folders.
fn recent_folder_problems(app: &AppHandle) -> FolderProblems {
    let app = app.clone();
    crate::folder_recovery::WATCH.read(move || crate::local_folder_problems_now(&app).unwrap_or_default())
}

fn folder_key(folder: &str) -> String { remote::digest(format!("music-folder\0{folder}").as_bytes()) }

fn folder_for_key(problems: &FolderProblems, key: &str) -> Option<String> {
    problems.iter().find(|problem| folder_key(&problem.folder) == key).map(|problem| problem.folder.clone())
}

/// The last part of each path only: the rest may name the person who uses the computer.
fn folder_list(problems: &FolderProblems) -> Option<serde_json::Value> {
    (!problems.is_empty()).then(|| problems.iter().take(16).map(|problem| serde_json::json!({
        "key": folder_key(&problem.folder),
        "name": std::path::Path::new(&problem.folder).file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default(),
        "cause": problem.cause, "refusal": problem.refusal, "can_use_current": problem.can_use_current,
    })).collect::<Vec<_>>().into())
}

#[cfg(test)]
#[test]
fn the_phone_gets_a_folder_name_and_an_opaque_key_never_its_path() {
    use crate::folder_recovery::{Cause, FolderProblem};
    let problems = vec![FolderProblem { folder: "/home/someone/Music".into(), cause: Cause::Changed, refusal: None, can_use_current: true }];
    let listed = folder_list(&problems).unwrap();
    assert_eq!(listed[0]["name"], "Music");
    assert_eq!(listed[0]["cause"], "changed");
    assert!(!listed.to_string().contains("someone"));
    let key = listed[0]["key"].as_str().unwrap();
    assert!(remote::opaque(key));
    assert_eq!(folder_for_key(&problems, key).as_deref(), Some("/home/someone/Music"));
    assert_eq!(folder_for_key(&problems, &"0".repeat(64)), None);
    assert!(folder_list(&Vec::new()).is_none());
    let command: remote::Command = serde_json::from_value(serde_json::json!({"action":"music_folder","key":key,"operation":"use"})).unwrap();
    assert!(command.valid());
    assert!(serde_json::from_value::<remote::Command>(serde_json::json!({"action":"music_folder","key":key,"operation":"use","path":"/x"})).is_err());
}

fn require_network_services_enabled() -> Result<(), String> {
    network_services_enabled(crate::null_output_test_mode())
}
fn network_services_enabled(null_output_test: bool) -> Result<(), String> {
    if null_output_test {
        Err("NULL_OUTPUT_TEST_SERVICES_DISABLED".into())
    } else {
        Ok(())
    }
}
/// The action was done and only saving the queue failed, or nothing played because of a server
/// that the notice in the snapshot names: the phone is told by its state, not by an error that
/// would read as something else.
fn done_unsaved<T>(result: Result<T, String>) -> Result<Option<T>, String> {
    match result {
        Err(error) if error == "PLAYBACK_PERSISTENCE_FAILED" || error.starts_with(crate::server_lookup::REFUSED) => Ok(None),
        result => result.map(Some),
    }
}
pub(crate) fn media_matches(audio: &audio::AudioEngine, expected: &str) -> Result<(), String> {
    let status = audio.get_telemetry_status()?;
    if !status.snapshot_consistent || key(&status.current_media) != expected {
        return Err("REMOTE_CHANGED".into());
    }
    Ok(())
}
fn mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else {
        None
    }
}
fn remote_artwork_diag(source: &str, stage: &str, outcome: &str, bytes: Option<usize>, mime: Option<&str>, elapsed_ms: Option<u128>) {
    if std::env::var_os("SONANTE_REMOTE_ARTWORK_DIAGNOSTICS").as_deref() != Some(std::ffi::OsStr::new("1")) { return; }
    eprintln!("[RemoteArtwork] source={source} stage={stage} outcome={outcome} bytes={} mime={} elapsed_ms={}",
        bytes.map_or_else(|| "-".to_string(), |value| value.to_string()), mime.unwrap_or("-"),
        elapsed_ms.map_or_else(|| "-".to_string(), |value| value.to_string()));
}
fn remote_artwork_error_class(error: &str) -> &'static str {
    let value = error.to_ascii_lowercase();
    if value.contains("timeout") || value.contains("timed out") { "timeout" }
    else if value.contains("cancel") || value.contains("superseded") { "cancelled" }
    else if value.contains("changed") || value.contains("stale") || value.contains("identity") { "source-changed" }
    else if value.contains("not found") || value.contains("missing") || value.contains("not available") { "missing" }
    else { "resolution-error" }
}

fn remote_local_artwork(value: &str) -> Option<(String, Vec<u8>)> {
    use base64::Engine;
    if value.len() > 11 * 1024 * 1024 { return None; }
    let (prefix, encoded) = value.split_once(',')?;
    if !matches!(prefix, "data:image/png;base64" | "data:image/jpeg;base64" | "data:image/webp;base64" | "data:image/gif;base64") { return None; }
    let bytes = base64::engine::general_purpose::STANDARD.decode(encoded).ok()?;
    if bytes.len() > 8 * 1024 * 1024 { return None; }
    let kind = mime(&bytes)?;
    if bytes.len() > 2 * 1024 * 1024 {
        let thumbnail = crate::local_import_artwork::thumbnail_jpeg_bytes(&bytes, 512)?;
        return Some(("image/jpeg".into(), thumbnail));
    }
    Some((kind.into(), bytes))
}

fn remote_thumbnail_jpeg(bytes: &[u8], max_edge: u32) -> Option<Vec<u8>> {
    use gdk_pixbuf::prelude::*;
    if let Some(thumbnail) = crate::local_import_artwork::thumbnail_jpeg_bytes(bytes, max_edge) { return Some(thumbnail); }
    if !bytes.starts_with(b"GIF87a") && !bytes.starts_with(b"GIF89a") { return None; }
    let loader = gdk_pixbuf::PixbufLoader::with_type("gif").ok()?;
    let valid = std::rc::Rc::new(std::cell::Cell::new(false));
    let checked = valid.clone();
    loader.connect_size_prepared(move |loader, width, height| {
        checked.set(width > 0 && height > 0 && width <= 4096 && height <= 4096);
        let scale = (f64::from(max_edge) / f64::from(width.max(height).max(1))).min(1.0);
        loader.set_size((f64::from(width) * scale).round().max(1.0) as i32, (f64::from(height) * scale).round().max(1.0) as i32);
    });
    if loader.write(bytes).is_err() || loader.close().is_err() || !valid.get() { return None; }
    loader.pixbuf()?.save_to_bufferv("jpeg", &[("quality", "88")]).ok()
}
fn image(value: &str) -> Option<(String, Vec<u8>)> {
    use base64::Engine;
    if value.len() > 3 * 1024 * 1024 {
        return None;
    }
    let (prefix, data) = value.split_once(',')?;
    if !matches!(
        prefix,
        "data:image/png;base64" | "data:image/jpeg;base64" | "data:image/webp;base64" | "data:image/gif;base64"
    ) {
        return None;
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .ok()?;
    if bytes.len() > 2 * 1024 * 1024 {
        return None;
    }
    Some((mime(&bytes)?.into(), bytes))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RemoteArtistReference {
    id: String,
    name: String,
    /// The credit of the album, when it joins this artist and others.
    #[serde(skip_serializing_if = "Option::is_none")]
    credit: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RemoteLibraryAlbum {
    id: String,
    title: String,
    artist: String,
    artists: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    artist_refs: Vec<RemoteArtistReference>,
    year: Option<String>,
    genres: Vec<String>,
    source_id: Option<String>,
    source_name: Option<String>,
    track_count: Option<usize>,
    artwork: String,
    playable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    preparation: Option<String>,
    /// Whole-album queue and playlist operations retain their existing safety
    /// envelope. Some formats (currently Remote SACD) are play-only.
    queueable: bool,
    playlistable: bool,
    #[serde(default)]
    favorite: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RemotePage<T> {
    items: Vec<T>,
    offset: usize,
    limit: usize,
    total: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RemoteLibraryTrack {
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    favorite_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    favorite: Option<bool>,
    index: usize,
    disc: u32,
    title: String,
    artist: String,
    album: String,
    duration: Option<f64>,
}

fn album_key(id: &str) -> String {
    remote::digest(format!("sonante-remote-album-v1:{id}").as_bytes())
}

fn safe_plex_key(value: &str) -> bool {
    !value.is_empty() && value.len() <= 128
        && value.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn plex_source_key(server_id: &str, section_id: &str) -> String {
    format!("plex-{}", remote::digest(format!("sonante-remote-plex-source-v1:{server_id}:{section_id}").as_bytes()))
}

fn remember_plex_source(state: &MediaState, server_id: &str, library: &plex::PlexLibrary) -> Result<String, String> {
    if !safe_plex_key(server_id) || !safe_plex_key(&library.key) || library.title.is_empty() || library.title.len() > 256 {
        return Err("REMOTE_UNAVAILABLE".into());
    }
    let key = plex_source_key(server_id, &library.key);
    let mut sources = state.plex_sources.lock().map_err(|_| "REMOTE_BUSY")?;
    if sources.len() >= 64 && !sources.contains_key(&key) {
        if let Some(oldest) = sources.keys().next().cloned() { sources.remove(&oldest); }
    }
    sources.insert(key.clone(), PlexSourceRef { server_id: server_id.to_owned(), section_id: library.key.clone(), name: clean(&library.title, 128) });
    Ok(key)
}

fn known_plex_source(state: &MediaState, key: &str) -> Result<PlexSourceRef, String> {
    if key.len() != 69 || !key.starts_with("plex-") || !key[5..].bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("REMOTE_INVALID".into());
    }
    state.plex_sources.lock().map_err(|_| "REMOTE_BUSY")?.get(key).cloned().ok_or_else(|| "REMOTE_CHANGED".into())
}

/// An evicted album can no longer be opened. Heap per local entry: about 2 KB with
/// ordinary tags, 8.6 KB with long ones (34 MB and 141 MB when full).
const ALBUM_INDEX_LIMIT: usize = 16_384;

fn remember_plex_album(state: &MediaState, album: &plex::PlexAlbum) -> Result<RemoteLibraryAlbum, String> {
    let server_id = album.server_id.as_deref().filter(|value| safe_plex_key(value)).ok_or("REMOTE_CHANGED")?;
    let library_id = album.library_id.as_deref().filter(|value| safe_plex_key(value));
    if !safe_plex_key(&album.rating_key) { return Err("REMOTE_CHANGED".into()); }
    let source_id = library_id.map(|library_id| plex_source_key(server_id, library_id));
    let name = source_id.as_ref().and_then(|id| state.plex_sources.lock().ok()?.get(id).map(|source| source.name.clone())).unwrap_or_else(|| "Plex".into());
    let artist_refs = match (source_id.as_deref(), album.artist_rating_key.as_deref()) {
        (Some(scope), Some(native_id)) if safe_plex_key(native_id) => vec![RemoteArtistReference { credit: None,
            id: browse::remember_artist(state, scope, native_id, &album.artist)?,
            name: clean(&album.artist, 256),
        }],
        _ => Vec::new(),
    };
    let library_identity = library_id.unwrap_or("favorites");
    let key = remote::digest(format!("sonante-remote-plex-album-v1:{server_id}:{library_identity}:{}", album.rating_key).as_bytes());
    let mut index = state.library_albums.lock().map_err(|_| "REMOTE_BUSY")?;
    if index.len() >= ALBUM_INDEX_LIMIT && !index.contains_key(&key) {
        if let Some(oldest) = index.keys().next().cloned() { index.remove(&oldest); }
    }
    index.insert(key.clone(), RemoteAlbumRef::Plex(album.clone()));
    Ok(RemoteLibraryAlbum {
        id: key.clone(), title: clean(&album.title, 512), artist: clean(&album.artist, 512),
        artists: vec![clean(&album.artist, 256)], year: album.year.map(|year| year.to_string()),
        artist_refs,
        genres: album.genres.iter().map(|value| clean(value, 128)).take(24).collect(),
        source_id, source_name: Some(name), track_count: None,
        artwork: key, playable: true, preparation: None, queueable: true, playlistable: true, favorite: false,
    })
}

fn remember_album(state: &MediaState, album: &sqlite_library::LocalBrowserAlbumDto) -> Result<String, String> {
    let key = album_key(&album.id);
    let mut index = state.library_albums.lock().map_err(|_| "REMOTE_BUSY")?;
    if index.len() >= ALBUM_INDEX_LIMIT && !index.contains_key(&key) {
        if let Some(oldest) = index.keys().next().cloned() { index.remove(&oldest); }
    }
    index.insert(key.clone(), RemoteAlbumRef::Local(album.clone()));
    Ok(key)
}

fn known_album(state: &MediaState, key: &str) -> Result<RemoteAlbumRef, String> {
    if key.len() != 64 || !key.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("REMOTE_INVALID".into());
    }
    state.library_albums.lock().map_err(|_| "REMOTE_BUSY")?
        .get(key).cloned().ok_or_else(|| "REMOTE_CHANGED".into())
}

fn plex_source(app: &AppHandle, media: &MediaState, key: &str) -> Result<(plex::PlexClient, PlexSourceRef), String> {
    if !music_sources::plex() { return Err("REMOTE_SOURCE_DISABLED".into()); }
    let client = app.state::<PlexState>().0.lock().map_err(|_| "REMOTE_BUSY")?.clone();
    let source = selected_plex_source(media, key, &client)?;
    Ok((client, source))
}

fn selected_plex_source(media: &MediaState, key: &str, client: &plex::PlexClient) -> Result<PlexSourceRef, String> {
    if !music_sources::plex() { return Err("REMOTE_SOURCE_DISABLED".into()); }
    let source = known_plex_source(media, key)?;
    if !client.navigation_server_is_selected(&source.server_id) { return Err("REMOTE_CHANGED".into()); }
    Ok(source)
}

fn search_read<T>(current: &Guard, read: impl std::future::Future<Output = Result<T, String>>) -> Result<T, String> {
    if !current() { return Err("REMOTE_CHANGED".into()); }
    tauri::async_runtime::block_on(async {
        tokio::pin!(read);
        loop {
            tokio::select! {
                result = &mut read => return result,
                _ = tokio::time::sleep(Duration::from_millis(150)) => {
                    if !current() { return Err("REMOTE_CHANGED".into()); }
                }
            }
        }
    })
}

fn plex_search(
    app: &AppHandle,
    media: &MediaState,
    source_key: &str,
    query: &str,
    current: &Guard,
) -> Result<serde_json::Value, String> {
    let (client, source) = plex_source(app, media, source_key)?;
    let results = search_read(current, client.search(query, Some(&source.section_id)))?;
    client.validate_remote_metadata(&source.server_id, &results)?;
    let artists = results.artists.iter().take(20).map(|artist| browse::artist_hit(media, source_key, &artist.rating_key, &artist.name, None)).collect::<Result<Vec<_>, _>>()?;
    let mut albums = Vec::new();
    for mut album in results.albums.into_iter().take(24) {
        if album.server_id.as_deref().is_some_and(|server| server != source.server_id) { continue; }
        album.server_id = Some(source.server_id.clone());
        album.library_id = Some(source.section_id.clone());
        albums.push(remember_plex_album(media, &album)?);
    }
    mark_remote_favorites(app, media, &mut albums);
    let track_result_count = results.tracks.len();
    let mut details = HashMap::<String, Vec<plex::PlexTrack>>::new();
    let mut tracks = Vec::new();
    const TRACK_CAP: usize = 8;
    for track in results.tracks.into_iter().take(TRACK_CAP) {
        let navigation = search_read(current, client.resolve_track_navigation(&track.media_locator))?;
        let mut album = navigation.album;
        if album.server_id.as_deref() != Some(source.server_id.as_str()) { return Err("REMOTE_CHANGED".into()); }
        album.library_id = Some(source.section_id.clone());
        let album_key = remember_plex_album(media, &album)?.id;
        let album_tracks = if let Some(cached) = details.get(&album.rating_key) {
            cached.clone()
        } else {
            let loaded = search_read(current, client.get_album_tracks(&album.rating_key))?;
            if loaded.is_empty() || loaded.len() > 500 { continue; }
            details.insert(album.rating_key.clone(), loaded.clone());
            loaded
        };
        let Some(index) = album_tracks.iter().position(|item| item.media_locator == track.media_locator) else { continue; };
        tracks.push(serde_json::json!({
            "album": album_key,
            "index": index,
            "title": clean(&track.title, 512),
            "artist": track.artist.as_deref().map(|value| clean(value, 512)).unwrap_or_default(),
            "albumTitle": track.album_title.as_deref().map(|value| clean(value, 512)).unwrap_or_default(),
            "duration": (track.duration_ms > 0).then_some(track.duration_ms as f64 / 1000.0),
        }));
    }
    if !client.navigation_server_is_selected(&source.server_id) { return Err("REMOTE_CHANGED".into()); }
    let limited = albums.len() >= 24 || track_result_count > TRACK_CAP || artists.len() >= 20;
    Ok(serde_json::json!({"artists": artists, "albums": albums, "tracks": tracks, "limited": limited}))
}

fn query_parameters(path: &str) -> Result<HashMap<&str, String>, String> {
    let (_, query) = path.split_once('?').ok_or("REMOTE_INVALID")?;
    if query.is_empty() || query.len() > 256 { return Err("REMOTE_INVALID".into()); }
    let mut values = HashMap::new();
    for part in query.split('&') {
        let (key, value) = part.split_once('=').ok_or("REMOTE_INVALID")?;
        if value.is_empty() || values.insert(key, value.to_owned()).is_some() {
            return Err("REMOTE_INVALID".into());
        }
    }
    Ok(values)
}

fn parse_page_params(path: &str, source_required: bool, filters_allowed: bool) -> Result<(Option<String>, usize, usize), String> {
    let values = query_parameters(path)?;
    if values.keys().any(|key| !matches!(*key, "source" | "offset" | "limit")
        && !(filters_allowed && matches!(*key, "artist" | "genre" | "folder" | "year" | "sort")))
        || source_required && !values.contains_key("source")
    { return Err("REMOTE_INVALID".into()); }
    let source = values.get("source").map(|value| parse_source_id(value)).transpose()?;
    let offset = values.get("offset").map(|value| value.parse::<usize>().ok().filter(|n| *n < 100_000).ok_or("REMOTE_INVALID".to_owned())).transpose()?.unwrap_or(0);
    let limit = values.get("limit").map(|value| value.parse::<usize>().ok().filter(|n| (1..=50).contains(n)).ok_or("REMOTE_INVALID".to_owned())).transpose()?.unwrap_or(40);
    Ok((source, offset, limit))
}

fn parse_source_id(value: &str) -> Result<String, String> {
    let valid_local = value.strip_prefix("sqlite-").is_some_and(|id| id.parse::<i64>().is_ok_and(|id| id > 0));
    let valid_plex = value.len() == 69 && value.starts_with("plex-") && value[5..].bytes().all(|byte| byte.is_ascii_hexdigit());
    (valid_local || MusicServer::from_source(value).is_some() || valid_plex).then(|| value.to_owned()).ok_or_else(|| "REMOTE_INVALID".into())
}

fn validate_local_source_id(source: &str, available_ids: &[i64]) -> Result<(), String> {
    let id = source.strip_prefix("sqlite-")
        .and_then(|value| value.parse::<i64>().ok())
        .filter(|id| *id > 0)
        .ok_or_else(|| "REMOTE_INVALID".to_owned())?;
    if available_ids.contains(&id) { Ok(()) } else { Err("REMOTE_CHANGED".into()) }
}

fn validate_local_source_available(library: &SqliteLibraryState, source: Option<&str>) -> Result<(), String> {
    let Some(source) = source.filter(|source| source.starts_with("sqlite-")) else { return Ok(()); };
    let library = library.clone();
    let sources = tauri::async_runtime::block_on(tauri::async_runtime::spawn_blocking(move || library.list_sources()))
        .map_err(|_| "REMOTE_UNAVAILABLE".to_string())??;
    let available_ids = sources.iter().map(|item| item.id).collect::<Vec<_>>();
    validate_local_source_id(source, &available_ids)
}

fn validate_provider_album_options(params: &HashMap<&str, String>, year: Option<&str>, source: &str) -> Result<Option<&'static str>, String> {
    // Plex, Subsonic and Jellyfin pages take the main app's sort modes for each.
    // Unsupported provider filters and sorts are still rejected.
    if year.is_some() { return Err("REMOTE_INVALID".into()); }
    let requested = params.get("sort").map(String::as_str);
    if source.starts_with("plex-") {
        return requested.map_or(Ok(None), |sort| album_sort::plex_mode(sort).map(Some).ok_or_else(|| "REMOTE_INVALID".to_string()));
    }
    match requested {
        None | Some("title") => Ok(None),
        Some("recent") => Ok(Some("recent")),
        Some("name") => Ok(Some("name")),
        Some("artist") if source == MusicServer::Jellyfin.id() => Ok(Some("artist")),
        Some("year") if source == MusicServer::Jellyfin.id() => Ok(Some("year")),
        Some(_) => Err("REMOTE_INVALID".into()),
    }
}

fn decode_query(value: &str) -> Result<String, String> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => { decoded.push(b' '); index += 1; }
            b'%' => {
                let pair = bytes.get(index + 1..index + 3).ok_or("REMOTE_INVALID")?;
                let digit = |byte: u8| match byte {
                    b'0'..=b'9' => Some(byte - b'0'),
                    b'a'..=b'f' => Some(byte - b'a' + 10),
                    b'A'..=b'F' => Some(byte - b'A' + 10),
                    _ => None,
                };
                let high = digit(pair[0]).ok_or("REMOTE_INVALID")?;
                let low = digit(pair[1]).ok_or("REMOTE_INVALID")?;
                decoded.push((high << 4) | low);
                index += 3;
            }
            byte => { decoded.push(byte); index += 1; }
        }
    }
    let value = String::from_utf8(decoded).map_err(|_| "REMOTE_INVALID")?;
    if value.chars().any(char::is_control) { return Err("REMOTE_INVALID".into()); }
    Ok(value)
}

enum FavoriteCandidate<'a> {
    Local { album: &'a sqlite_library::LocalBrowserAlbumDto, exists: bool },
    Plex { album: plex::PlexAlbum },
    Server { server: MusicServer, connection_id: String, account_id: String, value: serde_json::Value },
}

fn favorite_album(state: &MediaState, candidate: FavoriteCandidate) -> Result<RemoteLibraryAlbum, String> {
    let mut projected = match candidate {
        FavoriteCandidate::Local { album, exists } => {
            let mut projected = project_album(state, album)?;
            projected.playable &= exists || remote_sacd_stereo_playable(album);
            projected
        }
        FavoriteCandidate::Plex { album } => remember_plex_album(state, &album)?,
        FavoriteCandidate::Server { server, connection_id, account_id, value } =>
            server.remember(state, &connection_id, &account_id, &value)?,
    };
    projected.favorite = true;
    Ok(projected)
}

type PlexFavorites = HashMap<String, (String, String, Option<plex::PlexImageRef>)>;

/// The requested page of favorites and their total. Only that page enters the
/// Remote index.
fn shown_favorites(state: &MediaState, candidates: Vec<FavoriteCandidate>, offset: usize, limit: usize)
    -> Result<(Vec<RemoteLibraryAlbum>, usize, PlexFavorites), String> {
    let total = candidates.len();
    let mut page = Vec::new();
    let mut plex_favorites = PlexFavorites::new();
    for candidate in candidates.into_iter().skip(offset).take(limit) {
        let plex = match &candidate {
            FavoriteCandidate::Plex { album } => album.server_id.clone()
                .map(|server| (server, album.rating_key.clone(), album.thumb.clone())),
            _ => None,
        };
        let projected = favorite_album(state, candidate)?;
        if let Some(reference) = plex { plex_favorites.insert(projected.id.clone(), reference); }
        page.push(projected);
    }
    Ok((page, total, plex_favorites))
}

/// Whether the favorites of this source include the local ones and the Plex ones of the PC's list.
fn kept_favorite_kinds(source: &str) -> (bool, bool) {
    (matches!(source, "all" | "desktop" | "local"), matches!(source, "all" | "desktop" | "plex"))
}

const HOME_FAVORITE_NAMES: std::time::Duration = std::time::Duration::from_secs(2);
const HOME_FAVORITE_DETAILS: std::time::Duration = std::time::Duration::from_secs(5);

fn remote_favorites_page(
    app: &AppHandle,
    state: &MediaState,
    source: &str,
    offset: usize,
    limit: usize,
) -> Result<serde_json::Value, String> {
    if !matches!(source, "all" | "desktop" | "local" | "plex" | "navidrome" | "jellyfin") || limit != 36 {
        return Err("REMOTE_INVALID".into());
    }
    let mut unavailable = Vec::new();
    let mut candidates = Vec::new();
    let mut local_albums = None;
    let mut plex_library_names = HashMap::<String, String>::new();
    let mut plex_libraries_loaded = false;
    // "desktop" is the list the PC itself keeps: local and Plex together, in its order. It is the
    // phone's Home, so a Plex that is slow only leaves its albums without the extra details.
    let desktop = source == "desktop";
    let (with_local, with_plex) = kept_favorite_kinds(source);
    if with_local || with_plex {
        let favorites = tauri::async_runtime::block_on(crate::get_favorites(None))?;
        if with_local {
            local_albums = Some(local_album_reference_snapshot(app)?);
        }
        for favorite in favorites {
            if favorite.source == "local" && with_local && music_sources::local() {
                if let Some(albums) = &local_albums {
                    let sqlite_id = favorite.path_or_key.strip_prefix("sqlite-album://");
                    if let Some(album) = albums.iter().find(|album| {
                        album.id == favorite.id || album.folder_path == favorite.path_or_key
                            || sqlite_id.is_some_and(|id| album.id == id)
                    }) {
                        candidates.push(FavoriteCandidate::Local { album, exists: favorite.exists });
                    }
                }
            } else if favorite.source == "plex" && with_plex && music_sources::plex() {
                let config_server = app.state::<ConfigState>().0.lock().map_err(|_| "REMOTE_BUSY")?.plex_server_id.clone();
                let client = app.state::<PlexState>().0.lock().map_err(|_| "REMOTE_BUSY")?.clone();
                let Some(server_id) = client.selected_server_id() else { continue; };
                if config_server.as_deref().is_some_and(|configured| configured != server_id)
                    || !safe_plex_key(&favorite.path_or_key) { continue; }
                let thumb = favorite.plex_image.filter(|image| image.is_valid() && image.server_id == server_id);
                if !plex_libraries_loaded {
                    let libraries = tauri::async_runtime::block_on(async {
                        if !desktop { return client.get_music_libraries().await.unwrap_or_default(); }
                        tokio::time::timeout(HOME_FAVORITE_NAMES, client.get_music_libraries()).await
                            .ok().and_then(Result::ok).unwrap_or_default()
                    });
                    for library in libraries {
                        if safe_plex_key(&library.key) && !library.title.is_empty() && library.title.len() <= 256
                            && client.validate_remote_metadata(&server_id, &library.title).is_ok() {
                            plex_library_names.insert(library.key, clean(&library.title, 128));
                        }
                    }
                    plex_libraries_loaded = true;
                }
                let album = plex::PlexAlbum {
                    added_at: None,
                    server_id: Some(server_id.to_owned()),
                    library_id: None,
                    rating_key: favorite.path_or_key,
                    title: clean(&favorite.title, 512),
                    artist: clean(&favorite.artist, 512),
                    artist_rating_key: None,
                    year: favorite.year.as_deref().and_then(|value| value.parse::<u32>().ok()).filter(|year| (1000..=9999).contains(year)),
                    genres: Vec::new(),
                    thumb,
                };
                // The same keys `remember_plex_album` requires, so the total stays exact.
                if album.server_id.as_deref().is_some_and(safe_plex_key) && safe_plex_key(&album.rating_key) {
                    candidates.push(FavoriteCandidate::Plex { album });
                }
            }
        }
    }
    for server in MusicServer::ALL.into_iter().filter(|server| source == "all" || source == server.id()) {
        let read = server.context(app).and_then(|context| {
            let Some((connection_id, account_id)) = context else { return Ok(Vec::new()); };
            Ok(server.favorites(app, &connection_id)?.into_iter().map(|value| FavoriteCandidate::Server {
                server, connection_id: connection_id.clone(), account_id: account_id.clone(), value,
            }).collect())
        });
        candidates.extend(optional_favorites(source, server.label(), read, &mut unavailable)?);
    }
    let (mut page, total, plex_favorites) = shown_favorites(state, candidates, offset, limit)?;
    if !page.is_empty() && !plex_favorites.is_empty() {
        let client = app.state::<PlexState>().0.lock().map_err(|_| "REMOTE_BUSY")?.clone();
        let lookups = page.iter().filter_map(|item| {
            plex_favorites.get(&item.id).map(|(server, rating, _)| (item.id.clone(), server.clone(), rating.clone()))
        }).collect::<Vec<_>>();
        let mut queued = lookups.into_iter();
        let resolved = tauri::async_runtime::block_on(async {
            let mut jobs = tokio::task::JoinSet::new();
            for (item_id, server_id, rating_key) in queued.by_ref().take(4) {
                let client = client.clone();
                jobs.spawn(async move {
                    (item_id, server_id, client.get_album_metadata(&rating_key).await)
                });
            }
            let mut albums = HashMap::new();
            let until = tokio::time::Instant::now() + HOME_FAVORITE_DETAILS;
            loop {
                let next = if desktop {
                    tokio::time::timeout_at(until, jobs.join_next()).await.ok().flatten()
                } else { jobs.join_next().await };
                let Some(result) = next else { break; };
                if let Ok((item_id, server_id, Ok(album))) = result {
                    albums.insert(item_id, (server_id, album));
                }
                if let Some((item_id, server_id, rating_key)) = queued.next() {
                    let client = client.clone();
                    jobs.spawn(async move {
                        (item_id, server_id, client.get_album_metadata(&rating_key).await)
                    });
                }
            }
            albums
        });
        for item in &mut page {
            let Some((server_id, mut album)) = resolved.get(&item.id).cloned() else { continue; };
            if album.server_id.as_deref() != Some(server_id.as_str()) { continue; }
            let Some(library_id) = album.library_id.clone() else { continue; };
            let Some((_, _, fallback_thumb)) = plex_favorites.get(&item.id) else { continue; };
            if album.thumb.is_none() { album.thumb.clone_from(fallback_thumb); }
            let library = plex::PlexLibrary {
                key: library_id.clone(),
                title: plex_library_names.get(&library_id).filter(|title| !title.is_empty()).cloned().unwrap_or_else(|| "Plex".into()),
            };
            if client.validate_remote_metadata(&server_id, &library.title).is_err()
                || remember_plex_source(state, &server_id, &library).is_err() { continue; }
            if let Ok(mut projected) = remember_plex_album(state, &album) {
                projected.favorite = true;
                *item = projected;
            }
        }
    }
    let mut result = serde_json::to_value(RemotePage { items: page, offset, limit, total }).unwrap_or_default();
    if !unavailable.is_empty() { result["unavailable"] = serde_json::json!(unavailable); }
    Ok(result)
}

fn mark_remote_favorites(app: &AppHandle, state: &MediaState, albums: &mut [RemoteLibraryAlbum]) {
    if albums.is_empty() { return; }
    let desktop_favorites = tauri::async_runtime::block_on(crate::get_favorites(None)).unwrap_or_default();
    let mut server_favorites = HashMap::<(MusicServer, String, String), std::collections::HashSet<String>>::new();
    for album in albums {
        let Ok(reference) = known_album(state, &album.id) else { continue; };
        album.favorite = match reference {
            RemoteAlbumRef::Local(local) => desktop_favorites.iter().any(|favorite| {
                favorite.source == "local" && (favorite.id == local.id || favorite.path_or_key == local.folder_path
                    || favorite.path_or_key.strip_prefix("sqlite-album://").is_some_and(|id| id == local.id))
            }),
            RemoteAlbumRef::Plex(plex_album) => desktop_favorites.iter().any(|favorite| is_plex_favorite(favorite, &plex_album)),
            RemoteAlbumRef::Server { server, connection_id, account_id, id, .. } => {
                server_favorites.entry((server, connection_id.clone(), account_id)).or_insert_with(|| {
                    server.favorites(app, &connection_id).unwrap_or_default().iter()
                        .filter_map(|favorite| favorite["id"].as_str().map(str::to_owned)).collect()
                }).contains(&id)
            }
        };
    }
}

fn playlist_track_source(item: &playlists::PlaylistItem) -> &'static str {
    match &item.media_locator {
        MediaLocator::Local { .. } => "Local",
        MediaLocator::Plex { .. } => "Plex",
        MediaLocator::Navidrome { .. } => "Subsonic",
        MediaLocator::Jellyfin { .. } => "Jellyfin",
        MediaLocator::Radio { .. } => "Radio",
        MediaLocator::Upnp { .. } => "UPnP",
    }
}

fn playlist_item_playable(item: &playlists::PlaylistItem) -> bool {
    matches!(&item.media_locator, MediaLocator::Local { .. } | MediaLocator::Plex { .. } | MediaLocator::Navidrome { .. } | MediaLocator::Jellyfin { .. })
        && music_sources::require_locator(&item.media_locator).is_ok()
}

/// The part of a playlist the Remote can play, where to start and how many tracks
/// were left out. The main app then skips those whose file or track is gone.
fn playable_playlist(mut playlist: Playlist, start: Option<usize>) -> Result<(Playlist, Option<String>, usize), String> {
    let total = playlist.items.len();
    if total == 0 || total > 500 || start.is_some_and(|index| index >= total) { return Err("REMOTE_UNAVAILABLE".into()); }
    if start.is_some_and(|index| !playlist_item_playable(&playlist.items[index])) { return Err(SELECTED_PLAYLIST_ITEM_UNAVAILABLE.into()); }
    let start = start.map(|index| playlist.items[index].id.clone());
    playlist.items.retain(playlist_item_playable);
    if playlist.items.is_empty() { return Err(NO_PLAYABLE_PLAYLIST_ITEMS.into()); }
    let left_out = total - playlist.items.len();
    Ok((playlist, start, left_out))
}

fn project_album(state: &MediaState, album: &sqlite_library::LocalBrowserAlbumDto) -> Result<RemoteLibraryAlbum, String> {
    let key = remember_album(state, album)?;
    let playable = remote_local_album_playable(album);
    let artist_refs = album.source_id.as_deref().map(|source| {
        let mut seen = std::collections::HashSet::new();
        // The Remote refuses a whole page if one album lists more than 32.
        album.artist_names.iter().flat_map(|credit| crate::local_credits::artists_of(album, credit).into_iter().map(move |name| (credit, name)))
        .take(32).filter_map(|(credit, name)| {
            let normalized = browse::local_artist_identity(name);
            if normalized.is_empty() || !seen.insert(normalized.clone()) { return None; }
            let native_id = format!("{source}|{normalized}");
            Some(browse::remember_artist(state, source, &native_id, name).map(|id| RemoteArtistReference {
                id, name: clean(name, 256), credit: (credit != name).then(|| clean(credit, 256)),
            }))
        }).collect::<Result<Vec<_>, String>>()
    }).transpose()?.unwrap_or_default();
    Ok(RemoteLibraryAlbum {
        id: key.clone(),
        title: clean(&album.title, 512),
        artist: clean(&album.artist, 512),
        artists: album.artist_names.iter().map(|value| clean(value, 256)).take(32).collect(),
        artist_refs,
        year: album.year.as_deref().map(|value| clean(value, 16)),
        genres: album.genres.iter().map(|value| clean(value, 128)).take(24).collect(),
        source_id: album.source_id.clone(),
        source_name: album.source_label.as_deref().map(|value| clean(value, 128)),
        track_count: Some(album.track_count),
        artwork: key,
        playable,
        preparation: remote_sacd_stereo_playable(album).then(|| "sacd".to_owned()),
        queueable: album.playback_available,
        playlistable: album.playback_available,
        favorite: false,
    })
}

/// The Remote uses the Desktop's existing validated SACD playback path. Only
/// stereo, two-channel catalog entries fitting that path's 64-track session
/// bound may expose the play action. Queue/playlist editing remains disabled
/// for SACD until those multi-effect operations have an explicit Remote
/// contract.
fn remote_sacd_stereo_playable(album: &sqlite_library::LocalBrowserAlbumDto) -> bool {
    cfg!(target_os = "linux")
        && album.id.starts_with("sqlite-sacd-album:")
        && album.media_kind.as_deref() == Some("sacd_iso")
        && album.area_slot.as_deref() == Some("stereo")
        && album.channel_count == Some(2)
        && (1..=64).contains(&album.track_count)
}

fn expected_sacd_media_key(track: &audio::TrackMetadata, queue_index: usize) -> Option<String> {
    match track.media_locator.as_ref()? {
        audio::MediaLocator::Local { uri } if sqlite_library::SqliteLibraryState::is_sqlite_sacd_locator(uri) => {
            Some(key(&Some(CurrentMedia::Local { uri: uri.clone(), queue_index })))
        }
        _ => None,
    }
}

/// An album found by its title, an artist or a genre; `q` is already a search key.
fn album_matches(album: &sqlite_library::LocalBrowserAlbumDto, q: &str) -> bool {
    std::iter::once(&album.title).chain(&album.artist_names).chain(&album.genres)
        .any(|text| sonante_sqlite_catalog::search_key(text).contains(q))
}

fn remote_local_album_playable(album: &sqlite_library::LocalBrowserAlbumDto) -> bool {
    album.playback_available || remote_sacd_stereo_playable(album)
}

const REMOTE_RECENT_LIMIT: usize = 8;

fn recent_selection(entry: &crate::listening_history::HistoryEntry) -> Option<String> {
    let locator = entry.track.media_locator.as_ref()?;
    music_sources::require_locator(locator).ok()?;
    match locator {
        MediaLocator::Local { uri } if SqliteLibraryState::is_sqlite_track_locator(uri)
            || (crate::local_media::is_safe_relative_mpd_uri(uri)
                && crate::local_media::is_catalog_track_uri(uri)) => {}
        MediaLocator::Plex { rating_key: Some(key), .. } if !key.is_empty() => {}
        MediaLocator::Navidrome { .. } if navidrome::storage_locator(locator).is_some() => {}
        MediaLocator::Jellyfin { .. } if jellyfin::storage_locator(locator).is_some() => {}
        _ => return None,
    }
    Some(remote::digest(&serde_json::to_vec(&("recent", &entry.id, entry.played_at, locator)).ok()?))
}

fn recent_entries(history: &crate::listening_history::HistoryFile)
    -> impl Iterator<Item = (&crate::listening_history::HistoryEntry, &'static str)>
{
    history.entries.iter().filter_map(|entry| {
        let source = match entry.track.media_locator.as_ref()? {
            MediaLocator::Local { .. } => "Local",
            MediaLocator::Plex { .. } => "Plex",
            MediaLocator::Navidrome { .. } => "Subsonic",
            MediaLocator::Jellyfin { .. } => "Jellyfin",
            _ => return None,
        };
        Some((entry, source))
    }).take(REMOTE_RECENT_LIMIT)
}

fn recent_history_wire(history: &crate::listening_history::HistoryFile, limit: usize) -> serde_json::Value {
    let items = recent_entries(history).take(limit).map(|(entry, source)| {
        serde_json::json!({
            "title": clean(&entry.track.title, 256), "artist": clean(&entry.track.artist, 256),
            "album": clean(&entry.track.album, 256), "source": source, "playedAt": entry.played_at,
            "selection": recent_selection(entry),
        })
    }).collect::<Vec<_>>();
    serde_json::json!({"items":items})
}

fn remote_year_page(albums: &[sqlite_library::LocalBrowserAlbumDto], source: &str, offset: usize, limit: usize) -> serde_json::Value {
    let mut years = std::collections::BTreeMap::<u32, usize>::new();
    let mut unknown = 0usize;
    for album in albums.iter().filter(|album| album.source_id.as_ref().is_some_and(|id| if source == "local" { id.starts_with("sqlite-") } else { id == source })) {
        match local_album_year(album) {
            Some(year) => *years.entry(year).or_default() += 1,
            None => unknown = unknown.saturating_add(1),
        }
    }
    let mut values = years.into_iter().rev().map(|(year, count)| serde_json::json!({"year":year.to_string(),"count":count})).collect::<Vec<_>>();
    if unknown > 0 { values.push(serde_json::json!({"year":"unknown","count":unknown})); }
    let total = values.len();
    let items = values.drain(..).skip(offset).take(limit).collect::<Vec<_>>();
    serde_json::json!({"items":items,"offset":offset,"limit":limit,"total":total})
}

fn local_album_year(album: &sqlite_library::LocalBrowserAlbumDto) -> Option<u32> {
    album.year.as_deref().and_then(|value| value.parse::<u32>().ok()).filter(|year| (1000..=9999).contains(year))
}

fn playlist_key(id: &str) -> String {
    remote::digest(format!("sonante-remote-playlist-v1:{id}").as_bytes())
}

fn local_folder_key(source: &str, segments: &[String]) -> String {
    remote::digest(format!("sonante-remote-local-folder-v1:{source}:{}", segments.join("\0")).as_bytes())
}

fn playlist_revision(playlist: &Playlist) -> String {
    remote::digest(&serde_json::to_vec(&(playlist.id.as_str(), playlist.updated_at, playlist.items.iter().map(|item| item.id.as_str()).collect::<Vec<_>>())).unwrap_or_default())
}

fn remember_playlist(state: &MediaState, id: &str) -> Result<String, String> {
    let key = playlist_key(id);
    let mut playlists = state.playlists.lock().map_err(|_| "REMOTE_BUSY")?;
    if playlists.len() >= 512 && !playlists.contains_key(&key) {
        if let Some(oldest) = playlists.keys().next().cloned() { playlists.remove(&oldest); }
    }
    playlists.insert(key.clone(), id.to_owned());
    Ok(key)
}

fn known_playlist(state: &MediaState, key: &str) -> Result<String, String> {
    if key.len() != 64 || !key.bytes().all(|byte| byte.is_ascii_hexdigit()) { return Err("REMOTE_INVALID".into()); }
    state.playlists.lock().map_err(|_| "REMOTE_BUSY")?.get(key).cloned().ok_or_else(|| "REMOTE_CHANGED".into())
}

fn playlist_item_key(playlist_id: &str, item_id: &str) -> String {
    remote::digest(format!("sonante-remote-playlist-item-v1:{playlist_id}:{item_id}").as_bytes())
}

fn radio_station_key(id: &str) -> String {
    remote::digest(format!("sonante-remote-radio-station-v1:{id}").as_bytes())
}

fn remember_radio_station(state: &MediaState, station: &radio::Station) -> Result<String, String> {
    if !radio::valid_id(&station.id) { return Err("REMOTE_INVALID".into()); }
    let key = radio_station_key(&station.id);
    let mut stations = state.radio_stations.lock().map_err(|_| "REMOTE_BUSY")?;
    if stations.len() >= 400 && !stations.contains_key(&key) {
        if let Some(oldest) = stations.keys().next().cloned() { stations.remove(&oldest); }
    }
    stations.insert(key.clone(), station.id.clone());
    Ok(key)
}

fn known_radio_station(state: &MediaState, key: &str) -> Result<String, String> {
    if key.len() != 64 || !key.bytes().all(|byte| byte.is_ascii_hexdigit()) { return Err("REMOTE_INVALID".into()); }
    state.radio_stations.lock().map_err(|_| "REMOTE_BUSY")?.get(key).cloned().ok_or_else(|| "REMOTE_CHANGED".into())
}

fn remote_station(state: &MediaState, station: &radio::Station, favorite: bool) -> Result<serde_json::Value, String> {
    Ok(serde_json::json!({
        "id": remember_radio_station(state, station)?,
        "name": clean(&station.name, 200),
        "countryCode": clean(&station.country_code, 2),
        "tags": station.tags.iter().take(12).map(|tag| clean(tag, 60)).collect::<Vec<_>>(),
        "codec": clean(&station.codec, 24),
        "bitrate": station.bitrate.min(10_000),
        "manual": station.manual,
        "favorite": favorite,
    }))
}

fn local_album_snapshot(app: &AppHandle, state: &MediaState) -> Result<Arc<Vec<sqlite_library::LocalBrowserAlbumDto>>, String> {
    const TTL: Duration = Duration::from_secs(15);
    if let Some((created, albums)) = state.local_albums.lock().map_err(|_| "REMOTE_BUSY")?.as_ref() {
        if created.elapsed() < TTL { return Ok(albums.clone()); }
    }
    let library = app.state::<SqliteLibraryState>().inner().clone();
    let loaded = tauri::async_runtime::block_on(tauri::async_runtime::spawn_blocking(move || library.local_browser_albums()))
        .map_err(|_| "REMOTE_UNAVAILABLE".to_string())??;
    let loaded = Arc::new(loaded);
    let mut cache = state.local_albums.lock().map_err(|_| "REMOTE_BUSY")?;
    if let Some((created, current)) = cache.as_ref() {
        if created.elapsed() < TTL { return Ok(current.clone()); }
    }
    *cache = Some((Instant::now(), loaded.clone()));
    Ok(loaded)
}

fn local_album_reference_snapshot(app: &AppHandle) -> Result<Arc<Vec<sqlite_library::LocalBrowserAlbumDto>>, String> {
    let library = app.state::<SqliteLibraryState>().inner().clone();
    let loaded = tauri::async_runtime::block_on(tauri::async_runtime::spawn_blocking(move || {
        library.local_browser_reference_albums()
    })).map_err(|_| "REMOTE_UNAVAILABLE".to_string())??;
    Ok(Arc::new(loaded))
}

const REDISCOVERY_DAY_MS: u64 = 86_400_000;
const REDISCOVERY_DAYS: u64 = 30;
const REDISCOVERY_LIMIT: usize = 10;
const REMOTE_ALBUM_TRACK_LIMIT: usize = 500;

fn local_album_rediscovery<'a>(
    albums: &'a [sqlite_library::LocalBrowserAlbumDto],
    history: &[crate::listening_history::HistoryEntry],
    index: &sqlite_library::LocalBrowserHistoryIndex,
    now: u64,
) -> Vec<&'a sqlite_library::LocalBrowserAlbumDto> {
    let Some(cutoff) = now.checked_sub(REDISCOVERY_DAYS * REDISCOVERY_DAY_MS) else {
        return Vec::new();
    };
    let mut last_played = std::collections::HashMap::<usize, u64>::new();
    for entry in history {
        let Some(MediaLocator::Local { uri }) = entry.track.media_locator.as_ref() else {
            continue;
        };
        let Some(album) = index.album(uri) else { continue };
        last_played.entry(album).and_modify(|played| *played = (*played).max(entry.played_at))
            .or_insert(entry.played_at);
    }
    let mut selected: Vec<_> = last_played.into_iter()
        .map(|(album, played)| (&albums[album], played))
        .filter(|(album, played)| {
            *played <= cutoff && remote_local_album_playable(album)
                && (1..=REMOTE_ALBUM_TRACK_LIMIT).contains(&album.track_count)
        })
        .collect();
    selected.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.id.cmp(&b.0.id)));
    selected.into_iter().take(REDISCOVERY_LIMIT).map(|(album, _)| album).collect()
}

struct Adapter(AppHandle);
impl Adapter {
    fn album_tracks(&self, album: &str, current: &Guard) -> Result<(Vec<audio::TrackMetadata>, Guard), String> {
        if !current() { return Err("REMOTE_CHANGED".into()); }
        let (reference, current, selection) = self.album_selection(album, current)?;
        let tracks = match reference {
            RemoteAlbumRef::Local(selected) => {
                if !music_sources::local() { return Err("REMOTE_SOURCE_DISABLED".into()); }
                if !remote_local_album_playable(&selected) || selected.track_count > REMOTE_ALBUM_TRACK_LIMIT {
                    return Err("REMOTE_INVALID".into());
                }
                tauri::async_runtime::block_on(crate::remote_local_album_tracks(self.0.clone(), selected.id))?
            }
            RemoteAlbumRef::Server { server, connection_id, account_id, id, .. } => {
                if server.context(&self.0)? != Some((connection_id.clone(), account_id.clone())) { return Err("REMOTE_CHANGED".into()); }
                let detail = tauri::async_runtime::block_on(server.detail(&connection_id, &id))?;
                server.tracks(&connection_id, &account_id, &detail)?
            }
            RemoteAlbumRef::Plex(album) => {
                if !music_sources::plex() { return Err("REMOTE_SOURCE_DISABLED".into()); }
                let server_id = album.server_id.as_deref().ok_or("REMOTE_CHANGED")?;
                let client = self.0.state::<PlexState>().0.lock().map_err(|_| "REMOTE_BUSY")?.clone();
                if !client.navigation_server_is_selected(server_id) { return Err("REMOTE_CHANGED".into()); }
                let plex_tracks = tauri::async_runtime::block_on(client.get_album_tracks(&album.rating_key))?;
                client.validate_remote_metadata(server_id, &plex_tracks)?;
                client.validate_remote_metadata(server_id, &album)?;
                if plex_tracks.is_empty() || plex_tracks.len() > 500 {
                    return Err("REMOTE_INVALID".into());
                }
                let tracks = plex_tracks.into_iter().map(|track| audio::TrackMetadata {
                    title: clean(&track.title, 512),
                    artist: clean(track.artist.as_deref().unwrap_or(&album.artist), 512),
                    album: clean(track.album_title.as_deref().unwrap_or(&album.title), 512),
                    uri: String::new(),
                    thumb: None,
                    plex_image: track.thumb.or_else(|| selection.as_ref().and(album.thumb.clone())),
                    duration: (track.duration_ms > 0).then_some(track.duration_ms as f64 / 1000.0),
                    media_locator: Some(track.media_locator),
                }).collect::<Vec<_>>();
                tracks
            }
        };
        if tracks.is_empty() || tracks.len() > 500 { return Err("REMOTE_UNAVAILABLE".into()); }
        self.revalidate_collection_album(selection.as_ref(), &current)?;
        Ok((tracks, current))
    }

    fn selected_tracks(&self, album: &str, index: Option<usize>, track: Option<&str>, current: &Guard) -> Result<(Vec<audio::TrackMetadata>, Guard), String> {
        let (mut tracks, current) = self.album_tracks(album, current)?;
        match index {
            None => Ok((tracks, current)),
            Some(index) if tracks.get(index).and_then(|t| t.media_locator.as_ref()).is_some_and(|locator| {
                track.is_some_and(|id| edits::track_id(album, locator) == id)
            }) => Ok((vec![tracks.swap_remove(index)], current)),
            Some(_) => Err("REMOTE_CHANGED".into()),
        }
    }
}
impl Adapter {
    fn rediscovery(&self, path: &str, current: &Guard) -> Result<serde_json::Value, String> {
        let params = query_parameters(path)?;
        if params.len() != 1 || params.get("source").map(String::as_str) != Some("local") {
            return Err("REMOTE_INVALID".into());
        }
        configured(&self.0)?;
        if !music_sources::local() { return Err("REMOTE_SOURCE_DISABLED".into()); }
        if !current() { return Err("REMOTE_CHANGED".into()); }
        let media = self.0.state::<MediaState>();
        let _selection = media.rediscovery.try_lock().map_err(|_| "REMOTE_BUSY")?;
        let history_state = self.0.try_state::<crate::listening_history::HistoryState>();
        let history = history_state.as_ref().and_then(|state| {
            let _clear = state.activity_clear.try_lock().ok()?;
            let mut store = state.store.lock().ok()?;
            let history = store.list().ok()?;
            history.enabled.then(|| (history.entries, store.privacy_revision()))
        });
        let history = history.map(|(legacy, revision)| {
            let events = if crate::portable_backup::event_catalog_provenance_is_local(
                &crate::persistence::sonante_config_dir(),
            ) {
                crate::listening_history::recent_events(&self.0, 1000).unwrap_or_default()
            } else {
                // Portable restore quarantines Local locators in the legacy ledger.
                Vec::new()
            };
            (if events.is_empty() { legacy } else { events }, revision)
        });
        let mut index = sqlite_library::LocalBrowserHistoryIndex::default();
        if let Some((entries, _)) = &history {
            for entry in entries {
                if let Some(MediaLocator::Local { uri }) = &entry.track.media_locator {
                    index.expect(uri);
                }
            }
        }
        if !current() { return Err("REMOTE_CHANGED".into()); }

        let (albums, index) = if index.is_empty() {
            (local_album_snapshot(&self.0, media.inner())?, index)
        } else {
            let library = self.0.state::<SqliteLibraryState>().inner().clone();
            tauri::async_runtime::block_on(tauri::async_runtime::spawn_blocking(move || {
                let albums = library.local_browser_history_albums(&mut index)?;
                Ok::<_, String>((Arc::new(albums), index))
            })).map_err(|_| "REMOTE_UNAVAILABLE".to_owned())??
        };
        let ensure_current = || {
            if !current() { return Err("REMOTE_CHANGED".to_owned()); }
            if !music_sources::local() { return Err("REMOTE_SOURCE_DISABLED".to_owned()); }
            Ok(())
        };
        ensure_current()?;
        let project = |mode, selected: Vec<&sqlite_library::LocalBrowserAlbumDto>| {
            let mut items = selected.into_iter().map(|album| project_album(media.inner(), album))
                .collect::<Result<Vec<_>, _>>()?;
            mark_remote_favorites(&self.0, media.inner(), &mut items);
            ensure_current()?;
            Ok::<_, String>(serde_json::json!({"mode": mode, "items": items}))
        };

        if let (Some((entries, privacy_revision)), Some(state)) = (history, history_state) {
            if !index.is_empty() {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
                    .map_err(|_| "REMOTE_UNAVAILABLE")?.as_millis().min(u64::MAX as u128) as u64;
                let selected = local_album_rediscovery(&albums, &entries, &index, now);
                if !selected.is_empty() {
                    let result = project("rediscovery", selected)?;
                    if let Ok(_clear) = state.activity_clear.try_lock() {
                        let store = state.store.lock().map_err(|_| "REMOTE_BUSY")?;
                        if store.privacy_revision() == privacy_revision {
                            return Ok(result);
                        }
                    }
                }
            }
        }
        project("collection", collection_suggestions::pick(&albums, |size| {
            getrandom::u64().map_or(0, |value| (value % size as u64) as usize)
        }))
    }

    async fn play_recent_track(&self, mut track: audio::TrackMetadata, current: Guard) -> Result<(), String> {
        if !current() { return Err("REMOTE_CHANGED".into()); }
        let locator = track.media_locator.as_ref().ok_or("REMOTE_UNAVAILABLE")?;
        music_sources::require_locator(locator)?;
        match locator {
            MediaLocator::Plex { .. } => {
                let client = self.0.state::<PlexState>().0.lock().map_err(|_| "REMOTE_BUSY")?.clone();
                let (availability, artwork) = client.media_availability_with_artwork(locator).await;
                if !matches!(availability, crate::plex::PlexMediaAvailability::Available) {
                    return Err("REMOTE_UNAVAILABLE".into());
                }
                track.plex_image = artwork;
            }
            MediaLocator::Navidrome { .. } => {
                navidrome::navidrome_status(self.0.clone()).await?;
                navidrome::resolve_saved(locator).await?;
            }
            MediaLocator::Jellyfin { .. } => {
                jellyfin::jellyfin_status(self.0.clone()).await?;
                jellyfin::resolve_saved(locator).await?;
            }
            MediaLocator::Local { uri } if !SqliteLibraryState::is_sqlite_track_locator(uri) => {
                if !self.0.state::<AudioState>().0.lock().map_err(|_| "REMOTE_BUSY")?.local_media_exists(uri)? {
                    return Err("REMOTE_UNAVAILABLE".into());
                }
            }
            MediaLocator::Local { .. } => {} // Playback verifies the catalog binding and configured roots.
            _ => return Err("REMOTE_UNAVAILABLE".into()),
        }
        done_unsaved(crate::remote_play_tracks(self.0.clone(), vec![track], 0, true, current).await).map(|_| ())
    }
}

impl Backend for Adapter {
    fn equipment(&self) -> remote::Equipment {
        let state = self.0.state::<ConfigState>();
        let name = state.0.lock().ok().and_then(|config| {
            remote::normalize_equipment_name(config.equipment_name.as_deref()).unwrap_or_default()
        });
        let mode = self.0.state::<MediaState>().interface.lock().ok().and_then(|mode| *mode);
        remote::Equipment { name, mode }
    }

    fn keeps_idle_devices(&self) -> bool { keeps_idle_devices(&self.0) }
    fn credential_path(&self) -> Option<std::path::PathBuf> {
        Some(crate::persistence::sonante_config_dir().join("remote-clients.json"))
    }
    fn bit_perfect(&self, frame: &Snapshot) -> Option<serde_json::Value> {
        badge_for(&*self.0.state::<MediaState>().badge.lock().ok()?, frame)
    }
    fn screen(&self) -> Option<remote::Screen> {
        self.0.state::<MediaState>().screen.lock().ok()?.confirmed.clone()
    }
    fn sleep_timer(&self) -> Option<serde_json::Value> { serde_json::to_value(crate::sleep_timer::current(&self.0)?).ok() }
    fn power(&self) -> Option<serde_json::Value> {
        let state = self.0.try_state::<crate::remote_power::State>()?;
        let (offer, stale) = state.offer();
        if stale {
            let app = self.0.clone();
            tauri::async_runtime::spawn_blocking(move || { app.state::<crate::remote_power::State>().check(); });
        }
        serde_json::to_value(offer?).ok()
    }
    fn folders_missing(&self) -> bool { self.0.state::<crate::network_folders::State>().missing() }
    fn music_folders(&self) -> Option<serde_json::Value> { folder_list(&recent_folder_problems(&self.0)) }
    fn capabilities_revision(&self) -> Option<u64> {
        let catalog = self.0.try_state::<crate::sqlite_library::SqliteLibraryState>()?.catalog_revision();
        // All of it is held in memory: the state is asked for every second or two.
        let plex = music_sources::plex()
            .then(|| self.0.state::<PlexState>().0.lock().ok().and_then(|client| client.selected_server_id()))
            .flatten();
        // A source that answered late, or came back, is one more reason to read the menu again.
        let answers = self.0.try_state::<MediaState>().map(|media| {
            if plex.is_some() && media.menu.plex.failed() { ask_plex(&self.0, menu::RETRY_UNASKED); }
            media.menu.local.changes() + media.menu.servers.iter().map(menu::Source::changes).sum::<u64>() + media.menu.plex.changes()
        });
        Some(self.equipment().revision((catalog, music_sources::enabled_mask(), music_sources::servers_revision(), plex, answers)))
    }
    fn lyrics(&self) -> Result<serde_json::Value, String> { crate::remote_lyrics::current(&self.0) }
    fn output(&self) -> Result<serde_json::Value, String> {
        use crate::remote_output::{Driver, Phase};
        // The engine and the supervisor are held while the output changes: the
        // phone is answered at once, without reading them.
        let phase = crate::remote_output::JOBS.phase();
        let observed = if phase == Phase::Switching {
            Default::default()
        } else {
            crate::remote_output::Pc(self.0.clone()).observe()?
        };
        Ok(crate::remote_output::view(&observed, phase))
    }
    fn audio(&self) -> Option<serde_json::Value> { serde_json::to_value(crate::audio_restart::observe(&self.0)?).ok() }
    fn active(&self) -> bool {
        configured(&self.0).is_ok()
            && self
                .0
                .try_state::<ConfigTransactionState>()
                .is_some_and(|v| !v.shutdown_requested() && !v.shutdown_started())
    }
    fn queue(&self, offset: usize) -> Result<QueuePage, String> {
        configured(&self.0)?;
        let value = tauri::async_runtime::block_on(crate::get_queue_edit_snapshot(self.0.clone()))?;
        let media = self.0.state::<MediaState>();
        let mut artwork = media.queue_art.lock().map_err(|_| "REMOTE_BUSY")?;
        project_queue_page(value, offset, &mut artwork)
    }
    fn control(&self, command: Command, current: Guard) -> Result<(), String> {
        if !current() || !command.valid() {
            return Err("REMOTE_CHANGED".into());
        }
        configured(&self.0)?;
        let app = &self.0;
        let transactions = app.state::<ConfigTransactionState>();
        if transactions.shutdown_requested() || transactions.shutdown_started() {
            return Err("REMOTE_BUSY".into());
        }
        match &command {
            Command::AudioEqualizer { revision } => return tauri::async_runtime::block_on(
                crate::equalizer_commands::remote_enable_equalizer(app.clone(), revision.clone(), current)),
            Command::AudioHeadphone { revision } => return tauri::async_runtime::block_on(
                crate::equalizer_commands::remote_use_last_headphone(app.clone(), revision.clone(), current)),
            Command::AudioApplyPreset { revision } => return tauri::async_runtime::block_on(
                crate::equalizer_commands::remote_edit_live_equalizer(
                    app.clone(), revision.clone(), crate::equalizer_commands::RemoteLiveEqEdit::Apply(None), current)),
            Command::AudioApplyDraft { revision, preset } => return tauri::async_runtime::block_on(
                crate::equalizer_commands::remote_edit_live_equalizer(
                    app.clone(), revision.clone(), crate::equalizer_commands::RemoteLiveEqEdit::Apply(Some(preset.clone())), current)),
            Command::AudioCompare { revision, side, token } => return tauri::async_runtime::block_on(
                crate::equalizer_commands::remote_edit_live_equalizer(
                    app.clone(), revision.clone(), crate::equalizer_commands::RemoteLiveEqEdit::Compare { action: *side, token: token.clone() }, current)),
            Command::AudioEquipmentPreset { revision, id, edit, reference } => return tauri::async_runtime::block_on(
                crate::equalizer_commands::remote_edit_equipment_preset(
                    app.clone(), revision.clone(), id.clone(), *edit, reference.clone(), current)),
            Command::AudioPreset { revision, reference } => return tauri::async_runtime::block_on(
                crate::equalizer_commands::remote_select_preset(app.clone(), revision.clone(), reference.clone(), current)),
            Command::AudioPresetCreate { revision, name, source, preset } => return tauri::async_runtime::block_on(
                crate::equalizer_commands::remote_create_preset(app.clone(), revision.clone(), name.clone(), source.clone(), preset.clone(), current)),
            Command::AudioPresetUpdate { revision, id, preset } => return tauri::async_runtime::block_on(
                crate::equalizer_commands::remote_update_preset(app.clone(), revision.clone(), id.clone(), preset.clone(), current)),
            _ => {}
        }
        if let Command::ScreenLayout { layout, revision, intent, model } = &command {
            return remote::authorized_effect(&current, || {
                let media = app.state::<MediaState>();
                let mut screen = media.screen.lock().map_err(|_| "REMOTE_BUSY")?;
                screen.request(revision, || {
                    app.emit_to("main", "remote-appliance-screen", (layout, revision, intent, model))
                        .map_err(|_| "REMOTE_UNAVAILABLE".into())
                })
            });
        }
        if let Command::SleepTimer { minutes, until, revision } = command {
            return remote::authorized_effect(&current, || crate::sleep_timer::set_observed(app, minutes, until, revision));
        }
        if let Command::Power { operation, ticket } = &command {
            return app.state::<crate::remote_power::State>().run(*operation, ticket, &current);
        }
        if let Command::AudioRetry {} = command { return crate::audio_restart::retry(app, &current); }
        if let Command::Output { target, device, revision } = &command {
            return crate::remote_output::request(&crate::remote_output::JOBS,
                std::sync::Arc::new(crate::remote_output::Pc(app.clone())), *target, device.as_deref(), revision, current);
        }
        if let Command::MusicFolder { key, operation } = &command {
            if !current() { return Err("REMOTE_CHANGED".into()); }
            // Looked up again now: the key only names a folder that still has a problem.
            let folder = folder_for_key(&crate::local_folder_problems_now(app)?, key).ok_or("REMOTE_CHANGED")?;
            let action = match operation {
                remote::MusicFolderOperation::Use => crate::FolderAction::UseCurrent,
                remote::MusicFolderOperation::Remove => crate::FolderAction::Remove,
            };
            return crate::run_local_folder_action(app, &folder, action).map_err(|error| if error.ends_with(":no_problem") || error.ends_with(":not_eligible") {
                "REMOTE_CHANGED".into()
            } else if error.ends_with(":busy") { "REMOTE_BUSY".into() } else { error });
        }
        transactions.operations.reject_playback()?;
        let audio = app.state::<AudioState>();
        audio.note_transport_intervention();
        match command {
            Command::QueueRemove { .. } | Command::QueueMove { .. } | Command::QueueNext { .. } => {
                done_unsaved(edits::edit_queue(app, command, &current))?;
            }
            Command::QueueClear { revision } => { done_unsaved(edits::clear_queue(app, &revision, &current))?; }
            Command::QueueAdd { album, track, index, placement, revision } => {
                let (tracks, current) = self.selected_tracks(&album, index, track.as_deref(), &current)?;
                done_unsaved(tauri::async_runtime::block_on(crate::enqueue_tracks_impl(
                    app.clone(), tracks, placement, None, Some((revision, current)),
                )))?;
            }
            Command::ToggleRandom { expected } | Command::CycleRepeat { expected } => {
                use crate::playback_options::PlaybackOptionAction;
                let action = if matches!(command, Command::ToggleRandom { .. }) {
                    PlaybackOptionAction::ToggleRandom
                } else { PlaybackOptionAction::CycleRepeat };
                crate::with_playback_control(&audio.0, &transactions, |engine| {
                    remote::authorized_effect(&current, || match crate::sleep_timer::cancel_for_repeat(app, engine, action)? {
                        Some(_) => Ok(()),
                        None => engine.change_playback_option(action, expected).map(|_| ()),
                    })
                })?;
            }
            Command::SharedMute { muted, context } => {
                let result = (|| {
                    let _permit = crate::begin_volume_transaction(&transactions)?;
                    let supervisor = app.state::<SupervisorState>();
                    let mut supervisor = supervisor.0.lock().map_err(|_| "REMOTE_BUSY")?;
                    let engine = audio.0.lock().map_err(|_| "REMOTE_BUSY")?;
                    crate::apply_shared_mute_checked(
                        &mut supervisor, &engine, muted, &context, Some(current.as_ref()),
                    )
                })();
                if current() {
                    let _ = tauri::async_runtime::block_on(crate::get_playback_status(app.clone(), None));
                }
                return result;
            }
            Command::Volume { value } => {
                if !current() {
                    return Err("REMOTE_CHANGED".into());
                }
                // Share the desktop policy and dispatch, with revocation checked
                // after waiting for the output/audio locks and before the write.
                let _permit = crate::begin_volume_transaction(&transactions)?;
                let supervisor = app.state::<SupervisorState>();
                let supervisor = supervisor.0.lock().map_err(|_| "REMOTE_BUSY")?;
                crate::require_gradual_volume(supervisor.volume_backend())?;
                let backend = supervisor.shared_volume_backend();
                drop(supervisor);
                crate::set_volume_with_backend(
                    backend,
                    value,
                    |value| {
                        if !current() {
                            return Err("REMOTE_CHANGED".into());
                        }
                        shared_volume::set_pipewire_volume(value)
                    },
                    |value| {
                        let engine = audio.0.lock().map_err(|_| "REMOTE_BUSY")?;
                        if !current() {
                            return Err("REMOTE_CHANGED".into());
                        }
                        engine.set_volume(value)
                    },
                )?;
            }
            command => {
                let shared = {
                    let state = app.state::<ConfigState>();
                    let config = state.0.lock().map_err(|_| "REMOTE_BUSY")?;
                    crate::is_shared_output(&config)
                };
                let expected = match &command {
                    Command::Play { media }
                    | Command::Pause { media }
                    | Command::Next { media }
                    | Command::Previous { media }
                    | Command::Seek { media, .. } => Some(media.clone()),
                    _ => None,
                };
                let check = |engine: &audio::AudioEngine| {
                    if !current() {
                        return Err("REMOTE_CHANGED".into());
                    }
                    if let Some(expected) = &expected {
                        media_matches(engine, expected)?;
                    }
                    Ok(())
                };
                let token = crate::admit_or_validate_playback_checked(
                    &audio.0,
                    &transactions,
                    None,
                    &check,
                )?;
                crate::finish_playback_intent(&audio.0, &transactions, &token, |engine| {
                    check(engine)?;
                    match command {
                        Command::Play { .. } => engine.play(shared),
                        Command::Pause { .. } => engine.pause(),
                        Command::Next { .. } => engine.next(shared),
                        Command::Previous { .. } => engine.previous(shared),
                        Command::Seek { seconds, .. } => engine.seek(seconds, shared),
                        Command::QueuePlay { index, revision } => {
                            let fresh = engine.queue_edit_snapshot()?;
                            if queue_wire_revision(&fresh.revision) != revision || index >= fresh.tracks.len() {
                                return Err("QUEUE_EDIT_CHANGED".into());
                            }
                            if !current() {
                                return Err("REMOTE_CHANGED".into());
                            }
                            let playable = engine.playable_queue_position(index).ok_or("REMOTE_UNAVAILABLE")?;
                            engine.play_index(playable, shared)
                        }
                        _ => Err("REMOTE_INVALID".into()),
                    }
                })?;
            }
        }
        // A single informational refresh after an accepted action; polling still
        // belongs to the existing desktop telemetry loop. Failure cannot undo ACK.
        let _ = tauri::async_runtime::block_on(crate::get_playback_status(app.clone(), None));
        Ok(())
    }
    fn artwork(&self, wanted: &str, current: Guard) -> Result<Option<(String, Vec<u8>)>, String> {
        if !current() {
            return Err("REMOTE_CHANGED".into());
        }
        let cache = self.0.state::<MediaState>();
        let media = cache
            .current
            .lock()
            .map_err(|_| "REMOTE_BUSY")?
            .as_ref()
            .filter(|v| v.key == wanted)
            .cloned()
            .ok_or("REMOTE_CHANGED")?;
        let sqlite_locator = sqlite_artwork_locator(&media.current).map(str::to_owned);
        if sqlite_locator.is_none() {
            if let Some((_, kind, data)) = cache
                .art
                .lock()
                .map_err(|_| "REMOTE_BUSY")?
                .as_ref()
                .filter(|v| v.0 == wanted)
            {
                return Ok(Some((kind.clone(), data.clone())));
            }
        }
        // Catalog artwork is bound to a current source generation and exact
        // media identity. Resolve SQLite Local/CUE/SACD locators through the
        // verified catalog path instead of sending a virtual locator to MPD.
        let result = if let Some(locator) = sqlite_locator.as_ref() {
            let locator = locator.clone();
            let library = self.0.state::<SqliteLibraryState>().inner().clone();
            let cover = tauri::async_runtime::block_on(tauri::async_runtime::spawn_blocking(
                move || library.album_cover_for_track_locator(&locator),
            ))
            .map_err(|_| "REMOTE_UNAVAILABLE")??;
            cover.as_deref().and_then(image).or_else(|| media.thumb.as_deref().and_then(image))
        } else if let Some(value) = media.thumb.as_deref().and_then(image) {
            Some(value)
        } else if let Some(CurrentMedia::Plex { server_id, part_key, queue_index }) = &media.current {
            if !music_sources::plex() {
                return Err("REMOTE_SOURCE_DISABLED".into());
            }
            let client = self.0.state::<PlexState>().0.lock().map_err(|_| "REMOTE_BUSY")?.clone();
            let reference = if let Some(reference) = media.plex {
                reference
            } else {
                // A saved playlist carries the track locator, but no image reference.
                // Resolve only the current occurrence so artwork cannot delay playback.
                let queue = tauri::async_runtime::block_on(crate::get_queue_edit_snapshot(self.0.clone()))?;
                let locator = playing_plex_locator(&queue, *queue_index, server_id, part_key)
                    .ok_or("REMOTE_CHANGED")?;
                let (availability, artwork) = tauri::async_runtime::block_on(client.media_availability_with_artwork(locator));
                match availability {
                    crate::plex::PlexMediaAvailability::Available => {}
                    crate::plex::PlexMediaAvailability::Unavailable(reason) if crate::plex::did_not_answer(&reason) => return Err("PLEX_ARTWORK_OFFLINE".into()),
                    _ => return Ok(None),
                }
                let Some(reference) = artwork else { return Ok(None); };
                reference
            };
            let bytes = tauri::async_runtime::block_on(client.get_image(&reference))?;
            if bytes.len() > 2 * 1024 * 1024 {
                return Ok(None);
            }
            mime(&bytes).map(|m| (m.into(), bytes))
        } else {
            match media.current {
                Some(CurrentMedia::Local { uri, .. }) => tauri::async_runtime::block_on(
                    crate::get_local_cover(uri, self.0.clone(), None),
                )?
                .as_deref()
                .and_then(image),
                Some(CurrentMedia::Navidrome { connection_id, song_id, .. }) =>
                    tauri::async_runtime::block_on(MusicServer::Subsonic.song_cover(&connection_id, &song_id))?,
                Some(CurrentMedia::Jellyfin { connection_id, song_id, .. }) =>
                    tauri::async_runtime::block_on(MusicServer::Jellyfin.song_cover(&connection_id, &song_id))?,
                _ => None,
            }
        };
        if !current()
            || cache
                .current
                .lock()
                .map_err(|_| "REMOTE_BUSY")?
                .as_ref()
                .is_none_or(|v| v.key != wanted)
        {
            return Err("REMOTE_CHANGED".into());
        }
        if sqlite_locator.is_none() {
            if let Some((kind, data)) = &result {
                *cache.art.lock().map_err(|_| "REMOTE_BUSY")? =
                    Some((wanted.into(), kind.clone(), data.clone()));
            }
        }
        Ok(result)
    }
    fn queue_artwork(&self, wanted: &str, current: Guard) -> Result<Option<(String, Vec<u8>)>, String> {
        if !current() { return Err("REMOTE_CHANGED".into()); }
        let entry = self.0.state::<MediaState>().queue_art.lock().map_err(|_| "REMOTE_BUSY")?
            .entries.get(wanted).cloned().ok_or("REMOTE_CHANGED")?;
        let fresh = tauri::async_runtime::block_on(crate::get_queue_edit_snapshot(self.0.clone()))?;
        if !current() || fresh.revision != entry.revision { return Err("REMOTE_CHANGED".into()); }
        let Some(track) = fresh.tracks.get(entry.index) else { return Err("REMOTE_CHANGED".into()); };
        if queue_track_identity(track) != entry.identity || queue_artwork_key(&queue_wire_revision(&fresh.revision), entry.index, track) != wanted {
            return Err("REMOTE_CHANGED".into());
        }
        let sacd_locator = match track.media_locator.as_ref() {
            Some(audio::MediaLocator::Local { uri })
                if SqliteLibraryState::is_sqlite_sacd_locator(uri) => Some(uri.clone()),
            _ => None,
        };
        let result = if let Some(locator) = sacd_locator {
            let library = self.0.state::<SqliteLibraryState>().inner().clone();
            let cover = tauri::async_runtime::block_on(tauri::async_runtime::spawn_blocking(
                move || library.album_cover_for_track_locator(&locator),
            ))
            .map_err(|_| "REMOTE_UNAVAILABLE")??;
            cover.as_deref().and_then(image).or_else(|| track.thumb.as_deref().and_then(image))
        } else if let Some(value) = track.thumb.as_deref().and_then(image) {
            Some(value)
        } else if let Some(reference) = track.plex_image.as_ref() {
            if !music_sources::plex() { return Ok(None); }
            let client = self.0.state::<PlexState>().0.lock().map_err(|_| "REMOTE_BUSY")?.clone();
            let bytes = tauri::async_runtime::block_on(client.get_image(reference))?;
            if bytes.len() > 2 * 1024 * 1024 { None } else { mime(&bytes).map(|kind| (kind.into(), bytes)) }
        } else {
            match track.media_locator.as_ref() {
                Some(audio::MediaLocator::Local { uri }) if uri.starts_with("sqlite-track://") || uri.starts_with("sqlite-cue://") => {
                    let locator = uri.clone();
                    let library = self.0.state::<SqliteLibraryState>().inner().clone();
                    let cover = tauri::async_runtime::block_on(tauri::async_runtime::spawn_blocking(move || library.album_cover_for_track_locator(&locator)))
                        .map_err(|_| "REMOTE_UNAVAILABLE")??;
                    cover.as_deref().and_then(image)
                }
                Some(audio::MediaLocator::Local { uri }) => tauri::async_runtime::block_on(
                    crate::get_local_cover(uri.clone(), self.0.clone(), None),
                )?.as_deref().and_then(image),
                Some(audio::MediaLocator::Navidrome { connection_id, song_id, .. }) =>
                    tauri::async_runtime::block_on(MusicServer::Subsonic.song_cover(connection_id, song_id))?,
                Some(audio::MediaLocator::Jellyfin { connection_id, song_id, .. }) =>
                    tauri::async_runtime::block_on(MusicServer::Jellyfin.song_cover(connection_id, song_id))?,
                _ if track.media_locator.is_none() && !track.uri.is_empty()
                    && !track.uri.starts_with("http://") && !track.uri.starts_with("https://") => tauri::async_runtime::block_on(
                        crate::get_local_cover(track.uri.clone(), self.0.clone(), None),
                    )?.as_deref().and_then(image),
                _ => None,
            }
        };
        if !current() { return Err("REMOTE_CHANGED".into()); }
        Ok(result.filter(|(_, bytes)| bytes.len() <= 2 * 1024 * 1024))
    }

    fn library(&self, path: &str, current: Guard) -> Result<serde_json::Value, String> {
        configured(&self.0)?;
        if !current() { return Err("REMOTE_CHANGED".into()); }
        let library = self.0.state::<SqliteLibraryState>().inner().clone();
        let media = self.0.state::<MediaState>();

        if path.starts_with("/api/v1/library/personal-collections") { return self.personal_collections(path, &current); }
        if path.starts_with("/api/v1/library/rediscovery?") { return self.rediscovery(path, &current); }
        if path.starts_with("/api/v1/library/favorites/tracks?") { return self.favorite_tracks(path, &current); }
        if path.starts_with("/api/v1/library/current-navigation?") { return self.current_navigation(path, &current); }
        if path.starts_with("/api/v1/library/current-track?") { return self.current_track_favorite(path, &current); }
        if path.starts_with("/api/v1/library/history?") {
            let params = query_parameters(path)?;
            if params.len() != 1 { return Err("REMOTE_INVALID".into()); }
            let limit = params.get("limit").and_then(|value| value.parse::<usize>().ok()).filter(|value| (1..=REMOTE_RECENT_LIMIT).contains(value)).ok_or("REMOTE_INVALID")?;
            let history = self.0.try_state::<crate::listening_history::HistoryState>()
                .map(|state| state.store.lock().map_err(|_| "REMOTE_BUSY".to_string())?.list())
                .transpose()?.unwrap_or_default();
            if !current() { return Err("REMOTE_CHANGED".into()); }
            return Ok(recent_history_wire(&history, limit));
        }
        if path.starts_with("/api/v1/library/years?") {
            let params = query_parameters(path)?;
            if params.keys().any(|key| !matches!(*key, "source" | "offset" | "limit")) { return Err("REMOTE_INVALID".into()); }
            let source = params.get("source").map(String::as_str).unwrap_or("local");
            if source != "local" && !parse_source_id(source)?.starts_with("sqlite-") { return Err("REMOTE_INVALID".into()); }
            validate_local_source_available(&library, Some(source))?;
            let offset = params.get("offset").map(|value| value.parse::<usize>().ok().filter(|value| *value < 100_000).ok_or("REMOTE_INVALID".to_owned())).transpose()?.unwrap_or(0);
            let limit = params.get("limit").map(|value| value.parse::<usize>().ok().filter(|value| (1..=50).contains(value)).ok_or("REMOTE_INVALID".to_owned())).transpose()?.unwrap_or(36);
            if !music_sources::local() { return Err("REMOTE_SOURCE_DISABLED".into()); }
            let albums = local_album_snapshot(&self.0, media.inner())?;
            if !current() { return Err("REMOTE_CHANGED".into()); }
            return Ok(remote_year_page(&albums, source, offset, limit));
        }
        if path == "/api/v1/library/sources" {
            // Every source is read at once and on its own: see `menu`.
            let until = Instant::now() + menu::WAIT;
            let menu = &media.menu;
            let local = music_sources::local();
            if local {
                menu.local.ask("local", std::time::Duration::ZERO, move || Ok(library.list_sources()?.into_iter().take(48)
                    .map(|source| (source.id, source.display_name, source.track_count)).collect()));
            }
            let configuration = format!("{}:{}", music_sources::servers_revision(), music_sources::enabled_mask());
            for (server, asked) in MusicServer::ALL.into_iter().zip(&menu.servers) {
                let app = self.0.clone();
                asked.ask(&configuration, std::time::Duration::ZERO, move || Ok(server.context(&app)?.is_some()));
            }
            let plex = music_sources::plex().then(|| ask_plex(&self.0, menu::RETRY)).flatten();

            let mut items = Vec::new();
            // A configured source that does not answer is named, so it does not look removed.
            let mut unavailable = Vec::new();
            if local {
                let known = menu.local.read(until, false);
                if known.unanswered { unavailable.push("Local"); }
                items.extend(known.value.into_iter().flatten().map(|(id, name, count)| serde_json::json!({
                    "id": format!("sqlite-{id}"),
                    "name": clean(&name, 128),
                    "trackCount": count,
                    "capabilities": ["albums", "artists", "genres", "folders", "years", "sort", "search", "favorites", "playlists", "explore", "rediscovery"],
                })));
            }
            for (server, asked) in MusicServer::ALL.into_iter().zip(&menu.servers) {
                let known = asked.read(until, false);
                if known.value == Some(true) {
                    items.push(serde_json::json!({"id": server.id(), "name": server.label(), "trackCount": null,
                        "capabilities": ["albums", "artists", "genres", "sort", "search", "favorites", "explore", "playlists"]}));
                }
                if known.unanswered { unavailable.push(server.label()); }
            }
            if let Some((client, server_id)) = plex {
                let known = menu.plex.read(until, true);
                if known.unanswered { unavailable.push("Plex"); }
                for (key, title) in known.value.into_iter().flatten().take(15) {
                    let library = plex::PlexLibrary { key, title };
                    if client.validate_remote_metadata(&server_id,&library.title).is_err() { continue; }
                    if let Ok(source_id) = remember_plex_source(media.inner(), &server_id, &library) {
                        items.push(serde_json::json!({
                            "id": source_id,
                            "name": format!("Plex · {}", clean(&library.title, 112)),
                            "trackCount": null,
                            "capabilities": ["albums", "artists", "genres", "sort", "search", "favorites", "playlists", "explore"],
                        }));
                    }
                }
            }
            return Ok(serde_json::json!({"items": items, "unavailable": unavailable}));
        }

        if path == "/api/v1/library/capabilities" {
            let sources = self.library("/api/v1/library/sources", current.clone())?;
            let source_count = sources.get("items").and_then(serde_json::Value::as_array).map_or(0, Vec::len);
            let equipment = self.equipment();
            return Ok(serde_json::json!({
                "serverName": equipment.display_name_for(
                    load_preferences().ok().flatten().and_then(|prefs| prefs.instance_id).as_deref().unwrap_or("")),
                "equipmentMode": equipment.mode_key(),
                "desktopVersion": env!("CARGO_PKG_VERSION"),
                "protocolVersion": remote::DISCOVERY_PROTOCOL_VERSION,
                "features": {
                    "collection": source_count > 0,
                    "favorites": source_count > 0,
                    "playlists": true,
                    "personalCollections": true,
                    "radio": true,
                    "audio": true,
                    "queue": true, "queueEdit": true, "queueClear": true, "queueAdd": true, "playbackOptions": true, "playlistEdit": true, "collectionEdit": true
                },
                "sources": sources.get("items").cloned().unwrap_or_default(),
                "unavailableSources": sources.get("unavailable").cloned().unwrap_or_default()
            }));
        }

        if path == "/api/v1/library/audio" {
            let snapshot = tauri::async_runtime::block_on(crate::get_mpd_status_snapshot(self.0.clone(), None))?;
            let playback = snapshot.playback.as_ref();
            let route = snapshot.audio_route.as_ref();
            let route_snapshot = route.and_then(|projection| projection.route.as_ref());
            let confirmed = route_snapshot.and_then(|value| value.confirmed.as_ref());
            let mode = confirmed.map(|value| match (value.access, value.processing) {
                (_, crate::audio_route::AudioProcessing::Equalizer) => "equalizer",
                (crate::audio_route::AudioAccess::Exclusive, _) => "direct",
                _ => "shared",
            });
            let output_device = confirmed.and_then(|value| match &value.destination {
                crate::audio_route::AudioDestination::Device(id) => crate::list_audio_devices()
                    .into_iter().find(|device| &device.id == id).map(|device| clean(&device.name, 96)),
                crate::audio_route::AudioDestination::SystemDefault => None,
            });
            let controls = crate::equalizer_commands::remote_audio_controls(&self.0).ok();
            let route_data = route.map(|projection| serde_json::json!({
                "state": route_snapshot.map(|value| value.state),
                "operation": projection.operation,
                "configuredAccess": route_snapshot.map(|value| value.requested.access),
                "confirmedAccess": confirmed.map(|value| value.access),
                "confirmedDestination": confirmed.map(|value| match value.destination {
                    crate::audio_route::AudioDestination::SystemDefault => "system_default",
                    crate::audio_route::AudioDestination::Device(_) => "device",
                }),
                "confirmedProcessing": confirmed.map(|value| value.processing),
                "pcmAcquired": projection.pcm_acquired,
                "exclusiveAccessConfirmed": projection.exclusive_access_confirmed,
            }));
            let dsp = snapshot.shared_dsp.as_ref().map(|value| serde_json::json!({
                "phase": value.phase,
                "inPath": value.in_path,
                "verified": value.verified,
                "profile": value.applied.as_ref().map(|preset| clean(&preset.name, 128)),
            }));
            if !current() { return Err("REMOTE_CHANGED".into()); }
            return Ok(serde_json::json!({
                "health": format!("{:?}", snapshot.health).to_lowercase(),
                "playbackConsistent": playback.is_some_and(|value| value.snapshot_consistent),
                "inputFormat": playback.map(|value| clean(&value.audio_format, 100)),
                "playbackOptions": playback.and_then(|value| value.options),
                "route": route_data,
                "mode": mode,
                "outputDevice": output_device,
                "controls": controls,
                "dsp": dsp,
                "signalPath": null,
                "signalPathDetails": browse::signal_path(&snapshot)
            }));
        }

        if path == "/api/v1/library/playlists" || path.starts_with("/api/v1/library/playlists?") {
            let (offset, limit) = if path.contains('?') {
                let params = query_parameters(path)?;
                if params.keys().any(|key| !matches!(*key, "offset" | "limit")) { return Err("REMOTE_INVALID".into()); }
                let (_, offset, limit) = parse_page_params(path, false, false)?;
                (offset, limit)
            } else { (0, 36) };
            if limit != 36 { return Err("REMOTE_INVALID".into()); }
            let state = self.0.state::<PlaylistState>();
            let playlists = state.0.lock().map_err(|_| "REMOTE_BUSY")?.list()?;
            let total = playlists.len();
            let items = playlists.iter().skip(offset).take(limit).map(|playlist| {
                let id = remember_playlist(media.inner(), &playlist.id)?;
                let playable_count = playlist.items.iter().filter(|item| playlist_item_playable(item)).count();
                Ok(serde_json::json!({
                    "id": id,
                    "name": clean(&playlist.name, 128),
                    "trackCount": playlist.items.len(),
                    "playableCount": playable_count,
                    "updatedAt": playlist.updated_at,
                }))
            }).collect::<Result<Vec<_>, String>>()?;
            if !current() { return Err("REMOTE_CHANGED".into()); }
            return Ok(serde_json::json!({"items":items,"offset":offset,"limit":limit,"total":total}));
        }

        if let Some(rest) = path.strip_prefix("/api/v1/library/playlists/") {
            let (key, query) = rest.split_once('?').map_or((rest, None), |(key, query)| (key, Some(query)));
            let (offset, limit) = if let Some(query) = query {
                let query_path = format!("/playlists?{query}");
                let params = query_parameters(&query_path)?;
                if params.keys().any(|key| !matches!(*key, "offset" | "limit")) { return Err("REMOTE_INVALID".into()); }
                let (_, offset, limit) = parse_page_params(&format!("/api/v1/library/playlists?{query}"), false, false)?;
                (offset, limit)
            } else { (0, 36) };
            if limit != 36 { return Err("REMOTE_INVALID".into()); }
            let internal_id = known_playlist(media.inner(), key)?;
            let state = self.0.state::<PlaylistState>();
            let playlist = state.0.lock().map_err(|_| "REMOTE_BUSY")?.get(&internal_id)?;
            let total = playlist.items.len();
            let items = playlist.items.iter().enumerate().skip(offset).take(limit).map(|(index, item)| serde_json::json!({
                "id": playlist_item_key(&playlist.id, &item.id),
                "index": index,
                "title": clean(&item.metadata.title, 512),
                "artist": clean(&item.metadata.artist, 512),
                "album": clean(&item.metadata.album, 512),
                "duration": item.metadata.duration.filter(|value| value.is_finite() && *value > 0.0),
                "source": playlist_track_source(item),
                "playable": playlist_item_playable(item),
            })).collect::<Vec<_>>();
            if !current() { return Err("REMOTE_CHANGED".into()); }
            return Ok(serde_json::json!({
                "id": key,
                "name": clean(&playlist.name, 128),
                "revision": playlist_revision(&playlist),
                "updatedAt": playlist.updated_at,
                "offset": offset,
                "limit": limit,
                "total": total,
                "items": items,
            }));
        }

        if path == "/api/v1/library/radio/filters" {
            let state = self.0.state::<radio::State>();
            let filters = tauri::async_runtime::block_on(radio::filters(&state))?;
            if !current() { return Err("REMOTE_CHANGED".into()); }
            return serde_json::to_value(filters).map_err(|_| "REMOTE_UNAVAILABLE".into());
        }

        if path == "/api/v1/library/radio/favorites" || path.starts_with("/api/v1/library/radio/favorites?") {
            let (offset, limit) = if path.contains('?') {
                let params = query_parameters(path)?;
                if params.keys().any(|key| !matches!(*key, "offset" | "limit")) { return Err("REMOTE_INVALID".into()); }
                let (_, offset, limit) = parse_page_params(path, false, false)?;
                (offset, limit)
            } else { (0, 36) };
            if limit != 36 { return Err("REMOTE_INVALID".into()); }
            let state = self.0.state::<radio::State>();
            let favorites = state.store.lock().map_err(|_| "REMOTE_BUSY")?.list()?;
            let total = favorites.len();
            let items = favorites.iter().skip(offset).take(limit).map(|station| remote_station(media.inner(), station, true)).collect::<Result<Vec<_>, _>>()?;
            if !current() { return Err("REMOTE_CHANGED".into()); }
            return Ok(serde_json::json!({"items":items,"offset":offset,"limit":limit,"total":total}));
        }

        if let Some((endpoint, _)) = path.split_once('?') {
            if endpoint == "/api/v1/library/favorites" {
                let params = query_parameters(path)?;
                if params.keys().any(|key| !matches!(*key, "source" | "offset" | "limit"))
                    || !params.get("source").is_some_and(|source| matches!(source.as_str(), "all" | "desktop" | "local" | "plex" | "navidrome" | "jellyfin"))
                { return Err("REMOTE_INVALID".into()); }
                let offset = params.get("offset").map(|value| value.parse::<usize>().ok().filter(|value| *value < 100_000).ok_or("REMOTE_INVALID".to_owned())).transpose()?.unwrap_or(0);
                let limit = params.get("limit").map(|value| value.parse::<usize>().ok().filter(|value| *value == 36).ok_or("REMOTE_INVALID".to_owned())).transpose()?.unwrap_or(36);
                if limit != 36 { return Err("REMOTE_INVALID".into()); }
                return remote_favorites_page(&self.0, media.inner(), params.get("source").unwrap(), offset, limit)
                    .and_then(|page| if current() { Ok(page) } else { Err("REMOTE_CHANGED".into()) });
            }
            if endpoint == "/api/v1/library/radio/search" {
                let params = query_parameters(path)?;
                if params.keys().any(|key| !matches!(*key, "name" | "country" | "genre" | "offset")) { return Err("REMOTE_INVALID".into()); }
                let field = |key: &str| -> Result<String, String> {
                    params.get(key).map(|value| decode_query(value)).transpose().map(|value| value.unwrap_or_default())
                };
                let offset = params.get("offset").map(|value| value.parse::<usize>().ok().filter(|value| *value < 100_000).ok_or("REMOTE_INVALID".to_owned())).transpose()?.unwrap_or(0);
                let search = radio::Search { name: field("name")?, country: field("country")?, genre: field("genre")?, offset };
                let state = self.0.state::<radio::State>();
                let page = tauri::async_runtime::block_on(radio::search(&state, search))?;
                let favorite_ids = state.store.lock().map_err(|_| "REMOTE_BUSY")?.list()?.into_iter().map(|station| station.id).collect::<std::collections::HashSet<_>>();
                let items = page.stations.iter().map(|station| remote_station(media.inner(), station, favorite_ids.contains(&station.id))).collect::<Result<Vec<_>, _>>()?;
                if !current() { return Err("REMOTE_CHANGED".into()); }
                return Ok(serde_json::json!({"items":items,"offset":offset,"limit":40,"hasMore":page.has_more}));
            }
            if endpoint == "/api/v1/library/explore" {
                let params = query_parameters(path)?;
                if params.len() != 1 { return Err("REMOTE_INVALID".into()); }
                let source = params.get("source").ok_or("REMOTE_INVALID")?;
                // The Home asks for a whole kind at once: every local folder or every Plex library.
                if source == "local" || source == "plex" { return self.explore_added(source, &current); }
                let source = parse_source_id(source)?;
                let Some(server) = MusicServer::from_source(&source) else { return self.explore_added(&source, &current); };
                let (connection_id, account_id) = server.context(&self.0)?.ok_or("REMOTE_SOURCE_DISABLED")?;
                let [mut suggested, mut added] = tauri::async_runtime::block_on(server.explore(media.inner(), &connection_id, &account_id))?;
                mark_remote_favorites(&self.0, media.inner(), &mut suggested);
                mark_remote_favorites(&self.0, media.inner(), &mut added);
                if !current() { return Err("REMOTE_CHANGED".into()); }
                return Ok(serde_json::json!({"suggested": suggested, "added": added}));
            }
            if endpoint == "/api/v1/library/search" {
                let params = query_parameters(path)?;
                if params.keys().any(|key| !matches!(*key, "q" | "source")) { return Err("REMOTE_INVALID".into()); }
                let query = decode_query(params.get("q").ok_or("REMOTE_INVALID")?)?;
                if query.trim().chars().count() < 2 || query.len() > 240 { return Err("REMOTE_INVALID".into()); }
                let source_key = params.get("source").map(|value| parse_source_id(value)).transpose()?;
                if let Some(server) = source_key.as_deref().and_then(MusicServer::from_source) {
                    let (connection_id, account_id) = server.context(&self.0)?.ok_or("REMOTE_SOURCE_DISABLED")?;
                    let (mut albums, mut result) = search_read(&current, server.search(media.inner(), &connection_id, &account_id, &query))?;
                    mark_remote_favorites(&self.0, media.inner(), &mut albums);
                    result["albums"] = serde_json::to_value(albums).map_err(|_| "REMOTE_UNAVAILABLE")?;
                    if !current() { return Err("REMOTE_CHANGED".into()); }
                    return Ok(result);
                }
                if let Some(source_key) = source_key.as_deref().filter(|key| key.starts_with("plex-")) {
                    let result = plex_search(&self.0, media.inner(), source_key, &query, &current)?;
                    if !current() { return Err("REMOTE_CHANGED".into()); }
                    return Ok(result);
                }
                if !music_sources::local() { return Err("REMOTE_SOURCE_DISABLED".into()); }
                let albums = local_album_snapshot(&self.0, media.inner())?;
                let q = sonante_sqlite_catalog::search_key(query.trim());
                let mut artist_hits = std::collections::BTreeMap::<(String, String), (String, usize)>::new();
                for album in albums.iter() {
                    if source_key.as_ref().is_some_and(|source| album.source_id.as_ref() != Some(source)) { continue; }
                    let Some(source) = album.source_id.as_ref() else { continue; };
                    let mut album_artists = std::collections::HashSet::new();
                    for artist in crate::local_credits::listed(album) {
                        let normalized = browse::local_artist_identity(artist);
                        if !normalized.is_empty() && album_artists.insert(normalized.clone()) && normalized.contains(&q) {
                            let entry = artist_hits.entry((source.clone(), normalized)).or_insert_with(|| (artist.to_owned(), 0));
                            entry.1 = entry.1.saturating_add(1);
                        }
                    }
                }
                let artist_hits = artist_hits.into_iter().take(20).map(|((source, normalized), (name, album_count))| {
                    browse::artist_hit(media.inner(), &source, &format!("{source}|{normalized}"), &name, Some(album_count as u32))
                }).collect::<Result<Vec<_>, _>>()?;
                let mut album_hits = albums.iter().filter(|album| {
                    source_key.as_ref().is_none_or(|source| album.source_id.as_ref() == Some(source))
                        && album_matches(album, &q)
                }).take(24).map(|album| project_album(media.inner(), album)).collect::<Result<Vec<_>, _>>()?;
                mark_remote_favorites(&self.0, media.inner(), &mut album_hits);
                let search_state = self.0.state::<SqliteLibraryState>().inner().clone();
                let search_query = query.clone();
                let tracks = tauri::async_runtime::block_on(tauri::async_runtime::spawn_blocking(move || search_state.search_local_tracks(&search_query)))
                    .map_err(|_| "REMOTE_UNAVAILABLE".to_string())??;
                let mut track_hits = Vec::new();
                let mut resolved_albums = HashMap::<String, Vec<audio::LocalItem>>::new();
                for track in tracks.tracks.into_iter().take(20) {
                    if !current() { return Err("REMOTE_CHANGED".into()); }
                    let Some(internal_id) = self.0.state::<SqliteLibraryState>().album_for_track(&track.path)? else { continue; };
                    let Some(album) = albums.iter().find(|album| album.id == internal_id) else { continue; };
                    if !remote_local_album_playable(album)
                        || source_key.as_ref().is_some_and(|source| album.source_id.as_ref() != Some(source)) { continue; }
                    let album_tracks = if let Some(items) = resolved_albums.get(&internal_id) { items.clone() } else {
                        let library = self.0.state::<SqliteLibraryState>().inner().clone();
                        let id = internal_id.clone();
                        let discs = tauri::async_runtime::block_on(tauri::async_runtime::spawn_blocking(move || library.local_browser_album_tracks(&id)))
                            .map_err(|_| "REMOTE_UNAVAILABLE".to_string())??;
                        let items = discs.into_iter().flat_map(|disc| disc.tracks).collect::<Vec<_>>();
                        resolved_albums.insert(internal_id.clone(), items.clone());
                        items
                    };
                    let Some(index) = album_tracks.iter().position(|item| item.path == track.path) else { continue; };
                    let key = remember_album(media.inner(), album)?;
                    track_hits.push(serde_json::json!({
                        "album": key, "index": index,
                        "title": clean(track.title.as_deref().unwrap_or(&track.name), 512),
                        "artist": clean(track.artist.as_deref().unwrap_or_default(), 512),
                        "albumTitle": clean(track.album.as_deref().unwrap_or(&album.title), 512),
                        "duration": track.duration.filter(|value| value.is_finite() && *value > 0.0),
                    }));
                }
                if !current() { return Err("REMOTE_CHANGED".into()); }
                return Ok(serde_json::json!({"artists": artist_hits, "albums": album_hits, "tracks": track_hits, "limited": tracks.limited}));
            }

            if endpoint == "/api/v1/library/folders" {
                let params = query_parameters(path)?;
                if params.keys().any(|key| !matches!(*key, "source" | "parent" | "offset" | "limit")) { return Err("REMOTE_INVALID".into()); }
                let source = params.get("source").ok_or("REMOTE_INVALID")?.to_string();
                if source != "local" {
                    let parsed = parse_source_id(&source)?;
                    if !parsed.starts_with("sqlite-") { return Err("REMOTE_INVALID".into()); }
                    validate_local_source_available(&library, Some(&source))?;
                }
                let offset = params.get("offset").map(|value| value.parse::<usize>().ok().filter(|n| *n < 100_000).ok_or("REMOTE_INVALID".to_owned())).transpose()?.unwrap_or(0);
                let limit = params.get("limit").map(|value| value.parse::<usize>().ok().filter(|n| (1..=50).contains(n)).ok_or("REMOTE_INVALID".to_owned())).transpose()?.unwrap_or(40);
                let (parent_source, parent) = if let Some(id) = params.get("parent") {
                    let found = media.inner().local_folders.lock().map_err(|_| "REMOTE_BUSY")?.get(id).cloned().ok_or("REMOTE_CHANGED")?;
                    if source != "local" && found.0 != source { return Err("REMOTE_CHANGED".into()); }
                    (Some(found.0), found.1)
                } else { (None, Vec::new()) };
                let albums = local_album_snapshot(&self.0, media.inner())?;
                let mut children = std::collections::BTreeMap::<(String, String), Vec<String>>::new();
                for album in albums.iter().filter(|album| album.source_id.as_ref().is_some_and(|id| id.starts_with("sqlite-") && (source == "local" || id == &source) && parent_source.as_ref().is_none_or(|parent_id| parent_id == id))) {
                    if album.folder_segments.len() <= parent.len() || !album.folder_segments.starts_with(&parent) { continue; }
                    let parts = album.folder_segments[..parent.len()+1].to_vec();
                    let Some(source_id) = album.source_id.clone() else { continue; };
                    children.entry((source_id, parts.last().cloned().unwrap_or_default())).or_insert(parts);
                }
                let total = children.len();
                let mut items = Vec::new();
                for ((source_id, name), parts) in children.into_iter().skip(offset).take(limit) {
                    let id = local_folder_key(&source_id, &parts);
                    let mut known = media.inner().local_folders.lock().map_err(|_| "REMOTE_BUSY")?;
                    if known.len() >= 8192 { known.clear(); }
                    known.insert(id.clone(), (source_id, parts));
                    items.push(serde_json::json!({"id":id,"name":clean(&name,128)}));
                }
                if !current() { return Err("REMOTE_CHANGED".into()); }
                return Ok(serde_json::json!({"items":items,"offset":offset,"limit":limit,"total":total}));
            }

            let endpoint_albums = endpoint == "/api/v1/library/albums";
            let (source_id, offset, limit) = parse_page_params(path, false, endpoint_albums)?;
            let source_key = source_id;
            validate_local_source_available(&library, source_key.as_deref())?;
            let params = query_parameters(path)?;
            let artist = params.get("artist").map(|value| decode_query(value)).transpose()?;
            let genre = params.get("genre").map(|value| decode_query(value)).transpose()?;
            let folder = params.get("folder").map(|value| value.as_str());
            let year = params.get("year").map(|value| value.as_str());
            let sort = params.get("sort").map(|value| value.as_str()).unwrap_or("title");
            if artist.as_ref().is_some_and(|value| value.trim().is_empty() || value.len() > 240)
                || genre.as_ref().is_some_and(|value| value.trim().is_empty() || value.len() > 240)
                || year.is_some_and(|value| value != "unknown" && (value.len() != 4 || !value.bytes().all(|byte| byte.is_ascii_digit()) || value.parse::<u32>().map_or(true, |year| !(1000..=9999).contains(&year))))
                || (!matches!(sort, "title" | "artist" | "year" | "recent" | "name") && album_sort::local_mode(sort).is_none() && album_sort::plex_mode(sort).is_none())
            { return Err("REMOTE_INVALID".into()); }
            if let Some(source) = source_key.as_deref().filter(|key| MusicServer::from_source(key).is_some() || key.starts_with("plex-")) {
                let provider_sort = validate_provider_album_options(&params, year, source)?;
                let browse = browse::Browse::new(endpoint, offset, limit, artist.as_deref(), genre.as_deref(), provider_sort)?;
                return self.provider_browse(source, &browse, &current);
            }
            let Some(sort) = album_sort::local_mode(sort) else { return Err("REMOTE_INVALID".into()); };
            let artist = artist.as_deref().map(|selection| media.inner().categories.resolve_local_artist(selection, source_key.as_deref())).transpose()?;
            let genre = genre.map(|s| s.to_lowercase());
            if !music_sources::local() { return Err("REMOTE_SOURCE_DISABLED".into()); }
            let albums = local_album_snapshot(&self.0, media.inner())?;
            let folder_ref = if let Some(folder_id) = folder {
                Some(media.inner().local_folders.lock().map_err(|_| "REMOTE_BUSY")?.get(folder_id).cloned().ok_or("REMOTE_CHANGED")?)
            } else { None };
            let mut filtered = albums.iter().filter(|album| {
                source_key.as_ref().is_none_or(|source| album.source_id.as_ref() == Some(source))
                    && folder_ref.as_ref().is_none_or(|(source, parts)| album.source_id.as_ref() == Some(source)
                        && album.folder_segments.starts_with(parts))
                    && artist.as_ref().is_none_or(|(artist_source, normalized)| album.source_id.as_ref() == Some(artist_source)
                        && crate::local_credits::has_artist(album, normalized))
                    && genre.as_ref().is_none_or(|genre| album.genres.iter().any(|name| name.to_lowercase() == *genre))
                    && year.is_none_or(|year| if year == "unknown" { local_album_year(album).is_none() } else { album.year.as_deref() == Some(year) })
            }).collect::<Vec<_>>();
            album_sort::sort_local(&mut filtered, sort);
            if endpoint_albums {
                let total = filtered.len();
                let mut items = filtered.into_iter().skip(offset).take(limit).map(|album| project_album(media.inner(), album)).collect::<Result<Vec<_>, _>>()?;
                mark_remote_favorites(&self.0, media.inner(), &mut items);
                if !current() { return Err("REMOTE_CHANGED".into()); }
                return Ok(serde_json::to_value(RemotePage { items, offset, limit, total }).unwrap_or_default());
            }
            if endpoint == "/api/v1/library/artists" {
                let (items, total) = browse::local_artist_page(media.inner(), &filtered, offset, limit)?;
                if !current() { return Err("REMOTE_CHANGED".into()); }
                return Ok(serde_json::json!({"items": items, "offset": offset, "limit": limit, "total": total}));
            }
            if endpoint == "/api/v1/library/genres" {
                let mut genres = filtered.iter().flat_map(|album| album.genres.iter().cloned())
                    .map(|genre| clean(&genre, 128)).filter(|genre| !genre.is_empty())
                    .collect::<std::collections::BTreeSet<_>>().into_iter().collect::<Vec<_>>();
                let total = genres.len();
                let items = genres.drain(..).skip(offset).take(limit).collect::<Vec<_>>();
                if !current() { return Err("REMOTE_CHANGED".into()); }
                return Ok(serde_json::json!({"items": items, "offset": offset, "limit": limit, "total": total}));
            }
            return Err("REMOTE_INVALID".into());
        }

        if let Some(key) = path.strip_prefix("/api/v1/library/albums/") {
            let (reference, current, selection) = self.album_selection(key, &current)?;
            return match reference {
                RemoteAlbumRef::Local(album) => {
                    if !music_sources::local() { return Err("REMOTE_SOURCE_DISABLED".into()); }
                    let internal_id = album.id.clone();
                    let for_tracks = internal_id.clone();
                    let discs = tauri::async_runtime::block_on(tauri::async_runtime::spawn_blocking(move || library.local_browser_album_tracks(&for_tracks)))
                        .map_err(|_| "REMOTE_UNAVAILABLE".to_string())??;
                    let flattened = discs.into_iter().flat_map(|disc| {
                        let number = disc.disc.number;
                        disc.tracks.into_iter().map(move |track| (number, track))
                    }).collect::<Vec<_>>();
                    if flattened.is_empty() || flattened.len() > 500 { return Err("REMOTE_UNAVAILABLE".into()); }
                    let mut projected = project_album(media.inner(), &album)?;
                    if selection.is_none() {
                        mark_remote_favorites(&self.0, media.inner(), std::slice::from_mut(&mut projected));
                    }
                    let projected = personal_collections::scoped_projection(projected, key, selection.as_ref())?;
                    let tracks = flattened.into_iter().enumerate().map(|(index, (disc, track))| RemoteLibraryTrack {
                        id: edits::track_id(key, &audio::MediaLocator::Local { uri: track.path.clone() }),
                        favorite_id: None, favorite: None,
                        index,
                        disc,
                        title: clean(track.title.as_deref().unwrap_or(&track.name), 512),
                        artist: clean(track.artist.as_deref().unwrap_or_default(), 512),
                        album: clean(track.album.as_deref().unwrap_or(&album.title), 512),
                        duration: track.duration.filter(|value| value.is_finite() && *value > 0.0),
                    }).collect::<Vec<_>>();
                    self.revalidate_collection_album(selection.as_ref(), &current)?;
                    Ok(serde_json::json!({"album": projected, "tracks": tracks}))
                }
                RemoteAlbumRef::Server { server, connection_id, account_id, id, .. } => {
                    let detail = tauri::async_runtime::block_on(server.detail(&connection_id, &id))?;
                    let mut projected = server.remember(media.inner(), &connection_id, &account_id, &detail["album"])?;
                    if selection.is_none() {
                        mark_remote_favorites(&self.0, media.inner(), std::slice::from_mut(&mut projected));
                    }
                    let projected = personal_collections::scoped_projection(projected, key, selection.as_ref())?;
                    let tracks = server.rows(key, &connection_id, &account_id, &detail)?;
                    self.revalidate_collection_album(selection.as_ref(), &current)?;
                    Ok(serde_json::json!({"album": projected, "tracks": tracks}))
                }
                RemoteAlbumRef::Plex(album) => {
                    if !music_sources::plex() { return Err("REMOTE_SOURCE_DISABLED".into()); }
                    let server_id = album.server_id.as_deref().ok_or("REMOTE_CHANGED")?;
                    let client = self.0.state::<PlexState>().0.lock().map_err(|_| "REMOTE_BUSY")?.clone();
                    if !client.navigation_server_is_selected(server_id) { return Err("REMOTE_CHANGED".into()); }
                    let plex_tracks = tauri::async_runtime::block_on(client.get_album_tracks(&album.rating_key))?;
                client.validate_remote_metadata(server_id, &plex_tracks)?;
                client.validate_remote_metadata(server_id, &album)?;
                    if plex_tracks.is_empty() || plex_tracks.len() > 500 { return Err("REMOTE_UNAVAILABLE".into()); }
                    let mut projected = remember_plex_album(media.inner(), &album)?;
                    if selection.is_none() {
                        mark_remote_favorites(&self.0, media.inner(), std::slice::from_mut(&mut projected));
                    }
                    let projected = personal_collections::scoped_projection(projected, key, selection.as_ref())?;
                    let tracks = plex_tracks.iter().enumerate().map(|(index, track)| RemoteLibraryTrack {
                        id: edits::track_id(key, &track.media_locator), favorite_id: None, favorite: None,
                        index,
                        disc: 1,
                        title: clean(&track.title, 512),
                        artist: track.artist.as_deref().map(|value| clean(value, 512)).unwrap_or_default(),
                        album: track.album_title.as_deref().map(|value| clean(value, 512)).unwrap_or_default(),
                        duration: (track.duration_ms > 0).then_some(track.duration_ms as f64 / 1000.0),
                    }).collect::<Vec<_>>();
                    if !client.navigation_server_is_selected(server_id) { return Err("REMOTE_CHANGED".into()); }
                    self.revalidate_collection_album(selection.as_ref(), &current)?;
                    Ok(serde_json::json!({"album": projected, "tracks": tracks}))
                }
            };
        }
        Err("REMOTE_INVALID".into())
    }

    fn library_artwork(&self, key: &str, current: Guard) -> Result<Option<(String, Vec<u8>)>, String> {
        configured(&self.0)?;
        if !current() { return Err("REMOTE_CHANGED".into()); }
        let media = self.0.state::<MediaState>();
        let artist_ref = media.artist_refs.lock().map_err(|_| "REMOTE_BUSY")?.get(key).cloned();
        if let Some((source_key, artist_key)) = artist_ref {
            if source_key.starts_with("plex-") {
                let (client, section) = plex_source(&self.0, &media, &source_key)?;
                let portrait = tauri::async_runtime::block_on(client.get_artist_portrait(&section.server_id, &artist_key))?;
                let Some(portrait) = portrait else { return Ok(None); };
                if !current() || !client.navigation_server_is_selected(&section.server_id) { return Err("REMOTE_CHANGED".into()); }
                let bytes = tauri::async_runtime::block_on(client.get_image(&portrait))?;
                if bytes.len() > 2 * 1024 * 1024 || mime(&bytes).is_none() {
                    let Some(bytes) = remote_thumbnail_jpeg(&bytes, 600) else { return Ok(None); };
                    return Ok(current().then_some(("image/jpeg".into(), bytes)));
                }
                return Ok(mime(&bytes).map(|kind| (kind.into(), bytes)));
            }
            return Ok(None);
        }
        let (reference, current, _) = self.album_selection(key, &current)?;
        match reference {
            RemoteAlbumRef::Local(album) => {
                if !music_sources::local() { return Err("REMOTE_SOURCE_DISABLED".into()); }
                let album_id = album.id;
                let library = self.0.state::<SqliteLibraryState>().inner().clone();
                #[cfg(target_os = "linux")]
                {
                    let artwork_state = self.0.state::<SqliteArtworkState>().inner().clone();
                    let cached_id = album_id.clone();
                    let cached_library = library.clone();
                    let lookup = tauri::async_runtime::block_on(tauri::async_runtime::spawn_blocking(move || artwork_state.cached_thumbnail_bytes(&cached_id, &cached_library)))
                        .map_err(|_| "REMOTE_UNAVAILABLE".to_string())?;
                    match lookup {
                        Ok((_status, Some(bytes))) => {
                            remote_artwork_diag("local", "sqlite-cache", "ready", Some(bytes.len()), Some("image/jpeg"), None);
                            if !current() { return Err("REMOTE_CHANGED".into()); }
                            return Ok(Some(("image/jpeg".into(), bytes)));
                        }
                        Ok((status, None)) => remote_artwork_diag("local", "sqlite-cache", match status {
                            sqlite_artwork::ThumbnailStatus::Pending => "pending",
                            sqlite_artwork::ThumbnailStatus::Missing => "missing",
                            sqlite_artwork::ThumbnailStatus::Invalid => "invalid",
                            sqlite_artwork::ThumbnailStatus::Retryable => "retryable",
                            sqlite_artwork::ThumbnailStatus::Deferred => "deferred",
                            sqlite_artwork::ThumbnailStatus::Ready => "empty-ready",
                        }, None, None, None),
                        Err(_) => remote_artwork_diag("local", "sqlite-cache", "lookup-error", None, None, None),
                    }
                }
                let started = Instant::now();
                let artwork = match tauri::async_runtime::block_on(tauri::async_runtime::spawn_blocking(move || library.album_cover(&album_id)))
                    .map_err(|_| "REMOTE_UNAVAILABLE".to_string())? {
                    Ok(value) => value,
                    Err(error) => {
                        remote_artwork_diag("local", "sqlite-resolve", remote_artwork_error_class(&error), None, None, Some(started.elapsed().as_millis()));
                        return Err(error);
                    }
                };
                if !current() { return Err("REMOTE_CHANGED".into()); }
                let result: Option<(String, Vec<u8>)> = artwork.as_deref().and_then(remote_local_artwork);
                remote_artwork_diag("local", "sqlite-resolve", if result.is_some() { "ready" } else if artwork.is_none() { "missing" } else { "decode-or-size" },
                    result.as_ref().map(|(_, bytes)| bytes.len()), result.as_ref().map(|(kind, _)| kind.as_str()), Some(started.elapsed().as_millis()));
                Ok(result)
            }
            RemoteAlbumRef::Server { server, connection_id, cover_id, .. } => {
                let Some(cover_id) = cover_id else { return Ok(None); };
                let started = Instant::now();
                let result = match tauri::async_runtime::block_on(server.cover(&connection_id, &cover_id)) {
                    Ok(result) => result,
                    Err(error) => {
                        remote_artwork_diag(server.id(), "resolve", remote_artwork_error_class(&error), None, None, Some(started.elapsed().as_millis()));
                        return Err(error);
                    }
                };
                if !current() { return Err("REMOTE_CHANGED".into()); }
                remote_artwork_diag(server.id(), "resolve", if result.is_some() { "ready" } else { "decode-or-size" },
                    result.as_ref().map(|(_, bytes)| bytes.len()), result.as_ref().map(|(kind, _)| kind.as_str()), Some(started.elapsed().as_millis()));
                Ok(result)
            }
            RemoteAlbumRef::Plex(album) => {
                if !music_sources::plex() { return Err("REMOTE_SOURCE_DISABLED".into()); }
                let Some(reference) = album.thumb else { return Ok(None); };
                let client = self.0.state::<PlexState>().0.lock().map_err(|_| "REMOTE_BUSY")?.clone();
                if !client.navigation_server_is_selected(&reference.server_id) { return Err("REMOTE_CHANGED".into()); }
                let started = Instant::now();
                let bytes = match tauri::async_runtime::block_on(client.get_image(&reference)) {
                    Ok(bytes) => bytes,
                    Err(error) => {
                        remote_artwork_diag("plex", "resolve", remote_artwork_error_class(&error), None, None, Some(started.elapsed().as_millis()));
                        return Err(error);
                    }
                };
                if !current() || !client.navigation_server_is_selected(&reference.server_id) { return Err("REMOTE_CHANGED".into()); }
                let large_gif = bytes.len() > 2 * 1024 * 1024 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a"));
                if large_gif {
                    let transcode_started = Instant::now();
                    let thumbnail = match tauri::async_runtime::block_on(client.get_remote_thumbnail(&reference)) {
                        Ok(bytes) => bytes,
                        Err(error) => {
                            remote_artwork_diag("plex", "transcode", remote_artwork_error_class(&error), None, None, Some(transcode_started.elapsed().as_millis()));
                            return Err(error);
                        }
                    };
                    if !current() || !client.navigation_server_is_selected(&reference.server_id) { return Err("REMOTE_CHANGED".into()); }
                    let result: Option<(String, Vec<u8>)> = if thumbnail.len() > 2 * 1024 * 1024 || mime(&thumbnail).is_none() {
                        remote_thumbnail_jpeg(&thumbnail, 600).map(|thumbnail| ("image/jpeg".into(), thumbnail))
                    } else {
                        mime(&thumbnail).map(|kind| (kind.into(), thumbnail))
                    };
                    remote_artwork_diag("plex", "transcode", if result.is_some() { "ready" } else { "decode-or-size" },
                        result.as_ref().map(|(_, bytes)| bytes.len()), result.as_ref().map(|(kind, _)| kind.as_str()), Some(transcode_started.elapsed().as_millis()));
                    return result.map(Some).ok_or_else(|| "REMOTE_UNAVAILABLE".into());
                }
                let result: Option<(String, Vec<u8>)> = if bytes.len() > 2 * 1024 * 1024 || mime(&bytes).is_none() {
                    remote_thumbnail_jpeg(&bytes, 600).map(|thumbnail| ("image/jpeg".into(), thumbnail))
                } else { mime(&bytes).map(|kind| (kind.into(), bytes)) };
                remote_artwork_diag("plex", "resolve", if result.is_some() { "ready" } else { "decode-or-format" },
                    result.as_ref().map(|(_, bytes)| bytes.len()), result.as_ref().map(|(kind, _)| kind.as_str()), Some(started.elapsed().as_millis()));
                Ok(result)
            }
        }
    }

    fn library_play(&self, album: &str, index: Option<usize>, track: Option<&str>, current: Guard) -> Result<Option<String>, String> {
        configured(&self.0)?;
        if !current() { return Err("REMOTE_CHANGED".into()); }
        let (tracks, current) = self.album_tracks(album, &current)?;
        let play_index = index.unwrap_or(0);
        if let Some(track) = track {
            let locator = tracks.get(play_index).and_then(|track| track.media_locator.as_ref()).ok_or("REMOTE_CHANGED")?;
            if edits::track_id(album, locator) != track { return Err("REMOTE_CHANGED".into()); }
        } else if index.is_some() && known_album(self.0.state::<MediaState>().inner(), album).is_err() {
            return Err("REMOTE_CHANGED".into());
        }
        let expected_media = tracks.get(play_index).and_then(|track| expected_sacd_media_key(track, play_index));
        done_unsaved(tauri::async_runtime::block_on(crate::remote_play_tracks(self.0.clone(), tracks, play_index, index.is_some() || track.is_some(), current)))?;
        Ok(expected_media)
    }

    fn library_action(&self, path: &str, body: &[u8], current: Guard) -> Result<serde_json::Value, String> {
        configured(&self.0)?;
        if !current() { return Err("REMOTE_CHANGED".into()); }
        match path {
            "/api/v1/library/favorites/track" => self.track_favorite(body, current),
            "/api/v1/library/playlists/edit" => self.playlist_edit(body, current),
            "/api/v1/library/personal-collections/edit" => self.personal_collection_edit(body, current),
            "/api/v1/library/personal-collections/play" => self.personal_collection_play(body, current),
            "/api/v1/library/history/play" => {
                #[derive(serde::Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Request { selection: String }
                let request: Request = serde_json::from_slice(body).map_err(|_| "REMOTE_INVALID")?;
                if !remote::opaque(&request.selection) { return Err("REMOTE_INVALID".into()); }
                let history = self.0.state::<crate::listening_history::HistoryState>()
                    .store.lock().map_err(|_| "REMOTE_BUSY")?.list()?;
                let track = recent_entries(&history)
                    .find(|(entry, _)| recent_selection(entry).as_deref() == Some(request.selection.as_str()))
                    .map(|(entry, _)| entry.track.clone()).ok_or("REMOTE_CHANGED")?;
                done_unsaved(tauri::async_runtime::block_on(self.play_recent_track(track, current)))?;
                Ok(serde_json::json!({"accepted":true}))
            }
            "/api/v1/library/playlists/play" => {
                #[derive(serde::Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Request { playlist: String, revision: String, #[serde(default)] index: Option<usize> }
                let request: Request = serde_json::from_slice(body).map_err(|_| "REMOTE_INVALID")?;
                if request.revision.len() != 64 || !request.revision.bytes().all(|byte| byte.is_ascii_hexdigit())
                    || request.index.is_some_and(|index| index >= 500) { return Err("REMOTE_INVALID".into()); }
                let internal_id = known_playlist(self.0.state::<MediaState>().inner(), &request.playlist)?;
                let state = self.0.state::<PlaylistState>();
                let playlist = state.0.lock().map_err(|_| "REMOTE_BUSY")?.get(&internal_id)?;
                if playlist_revision(&playlist) != request.revision { return Err("REMOTE_CHANGED".into()); }
                let (playlist, item_id, left_out) = playable_playlist(playlist, request.index)?;
                let result = done_unsaved(tauri::async_runtime::block_on(crate::play_saved_playlist(
                    &self.0, None, item_id, false, Some(current), || Ok(playlist),
                )))?;
                Ok(serde_json::json!({"accepted":true,"skippedCount":left_out + result.map_or(0, |result| result.skipped_count)}))
            }
            "/api/v1/library/favorites/toggle" => {
                #[derive(serde::Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Request { album: String, enabled: bool }
                let request: Request = serde_json::from_slice(body).map_err(|_| "REMOTE_INVALID")?;
                let selected = known_album(self.0.state::<MediaState>().inner(), &request.album)?;
                let favorite = match selected {
                    RemoteAlbumRef::Local(album) => {
                        if !music_sources::local() { return Err("REMOTE_SOURCE_DISABLED".into()); }
                        FavoriteAlbum {
                            id: album.id.clone(), source: "local".into(), title: clean(&album.title, 512),
                            artist: clean(&album.artist, 512), year: album.year.clone(), thumb: None,
                            plex_image: None, path_or_key: format!("sqlite-album://{}", album.id), local_proof: None,
                            exists: remote_local_album_playable(&album),
                        }
                    }
                    RemoteAlbumRef::Plex(album) => {
                        if !music_sources::plex() { return Err("REMOTE_SOURCE_DISABLED".into()); }
                        let server_id = album.server_id.as_deref().ok_or("REMOTE_CHANGED")?;
                        let config_server = self.0.state::<ConfigState>().0.lock().map_err(|_| "REMOTE_BUSY")?.plex_server_id.clone();
                        let client = self.0.state::<PlexState>().0.lock().map_err(|_| "REMOTE_BUSY")?.clone();
                        if config_server.as_deref().is_some_and(|configured| configured != server_id)
                            || !client.navigation_server_is_selected(server_id) { return Err("REMOTE_CHANGED".into()); }
                        FavoriteAlbum {
                            id: album.rating_key.clone(), source: "plex".into(), title: clean(&album.title, 512),
                            artist: clean(&album.artist, 512), year: album.year.map(|year| year.to_string()),
                            thumb: None, plex_image: album.thumb.clone(), path_or_key: album.rating_key.clone(), local_proof: None, exists: true,
                        }
                    }
                    RemoteAlbumRef::Server { server, connection_id, id, .. } => {
                        let total = server.set_favorite(&self.0, connection_id, id, request.enabled, current)?;
                        return Ok(serde_json::json!({"accepted":true,"favorite":request.enabled,"total":total}));
                    }
                };
                let guard = current.clone();
                let favorite = tauri::async_runtime::block_on(crate::run_favorites_io(
                    &crate::FAVORITES_READS,
                    "favorites.remote_toggle",
                    None,
                    move || {
                        let config = AppConfig::load()?;
                        FavoriteAlbum::set_guarded(favorite, request.enabled, &config, move || guard())
                    },
                ))?;
                Ok(serde_json::json!({"accepted":true,"favorite":favorite}))
            }
            "/api/v1/library/radio/play" => {
                #[derive(serde::Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Request { station: String }
                let request: Request = serde_json::from_slice(body).map_err(|_| "REMOTE_INVALID")?;
                let internal_id = known_radio_station(self.0.state::<MediaState>().inner(), &request.station)?;
                let station = {
                    let state = self.0.state::<radio::State>();
                    let station = state.store.lock().map_err(|_| "REMOTE_BUSY")?.station(&internal_id)?;
                    station
                };
                if !current() { return Err("REMOTE_CHANGED".into()); }
                let track = station.track()?;
                done_unsaved(tauri::async_runtime::block_on(crate::remote_play_tracks(self.0.clone(), vec![track], 0, true, current)))?;
                Ok(serde_json::json!({"accepted":true}))
            }
            "/api/v1/library/radio/favorite" => {
                #[derive(serde::Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Request { station: String, enabled: bool }
                let request: Request = serde_json::from_slice(body).map_err(|_| "REMOTE_INVALID")?;
                let internal_id = known_radio_station(self.0.state::<MediaState>().inner(), &request.station)?;
                let guard = current.clone();
                let stations = {
                    let state = self.0.state::<radio::State>();
                    let mut store = state.store.lock().map_err(|_| "REMOTE_BUSY")?;
                    store.favorite_guarded(&internal_id, request.enabled, move || guard())?
                };
                if !current() { return Err("REMOTE_CHANGED".into()); }
                let favorite = stations.iter().any(|station| station.id == internal_id);
                Ok(serde_json::json!({"accepted":true,"favorite":favorite}))
            }
            _ => Err("REMOTE_INVALID".into()),
        }
    }
}
fn path() -> std::path::PathBuf {
    crate::persistence::sonante_config_dir().join("remote-control.json")
}
/// The saved interface, not the one that the window last announced: the window may be late.
fn keeps_idle_devices(app: &AppHandle) -> bool {
    app.state::<ConfigState>().0.lock().is_ok_and(|config| config.interface_mode == Some(crate::config::InterfaceMode::Appliance))
}
fn status(app: &AppHandle) -> Result<remote::Status, String> {
    app.state::<remote::State>().keep_idle_devices(keeps_idle_devices(app));
    app.state::<remote::State>().status()
}
fn load_preferences() -> Result<Option<remote::Preferences>, String> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    if !path().try_exists().map_err(|_| "REMOTE_PREFERENCES")? {
        return Ok(None);
    }
    crate::persistence::prepare_private_file_for_load(&path(), "remote-control.json")
        .map_err(|_| "REMOTE_PREFERENCES")?;
    let mut bytes = Vec::new();
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path())
        .map_err(|_| "REMOTE_PREFERENCES")?
        .take(4097)
        .read_to_end(&mut bytes)
        .map_err(|_| "REMOTE_PREFERENCES")?;
    if bytes.len() > 4096 {
        return Err("REMOTE_PREFERENCES".into());
    }
    let prefs = serde_json::from_slice::<remote::Preferences>(&bytes)
        .map_err(|_| "REMOTE_PREFERENCES")?;
    Ok(Some(prefs))
}
const NO_ADDRESS: &str = "REMOTE_NETWORK_ADDRESS";

/// Sonante may open before the network. Only that is tried again: every turn reads the saved
/// choice anew and applies the same rules for address, port and permission.
fn until_network(mut closing: impl FnMut() -> bool, mut sleep: impl FnMut(std::time::Duration), mut attempt: impl FnMut() -> Result<(), String>) -> Result<(), String> {
    let (mut turn, mut refused) = (0u32, 0);
    loop {
        sleep(std::time::Duration::from_secs(if turn < 60 { 2 } else { 15 }));
        turn = turn.saturating_add(1);
        if closing() { return Ok(()); }
        match attempt() {
            Ok(()) => return Ok(()),
            Err(error) if error == NO_ADDRESS => refused = 0,
            // A Save that is going on may refuse one turn; a port in use refuses all of them.
            Err(error) => { refused += 1; if refused == 5 { return Err(error); } }
        }
    }
}

#[cfg(test)]
#[test]
fn the_phone_service_waits_for_an_address_and_for_nothing_else() {
    let case = |answers: &[Result<(), &str>], closes_at: usize| {
        let (tries, waited) = (std::cell::Cell::new(0), std::cell::Cell::new(0));
        let result = until_network(|| tries.get() >= closes_at, |time| waited.set(waited.get() + time.as_secs()), || {
            let answer = answers[tries.get().min(answers.len() - 1)];
            tries.set(tries.get() + 1);
            answer.map_err(str::to_owned)
        });
        (result, tries.get(), waited.get())
    };
    let away = Err(NO_ADDRESS);
    assert_eq!(case(&[away, away, Ok(())], 999), (Ok(()), 3, 6));
    assert_eq!(case(&[away], 100), (Ok(()), 100, 120 + 41 * 15), "until Sonante closes, without haste");
    assert_eq!(case(&[away, Err("CONFIG"), Ok(())], 999).0, Ok(()));
    assert_eq!(case(&[Err("REMOTE_PORT_UNAVAILABLE")], 999), (Err("REMOTE_PORT_UNAVAILABLE".into()), 5, 10));
}

pub(crate) fn restore(app: &AppHandle) {
    match attempt_restore(app) {
        Ok(()) => {}
        Err(error) if error == NO_ADDRESS => {
            eprintln!("[Remote] restore=waiting_for_network");
            let worker = app.clone();
            let spawned = std::thread::Builder::new().name("sonante-remote-restore".into()).spawn(move || {
                let transactions = worker.state::<ConfigTransactionState>();
                let result = until_network(|| transactions.shutdown_requested() || transactions.shutdown_started(),
                    std::thread::sleep, || attempt_restore(&worker));
                eprintln!("[Remote] restore={}", if result.is_ok() { "after_network" } else { "unavailable" });
            });
            if spawned.is_err() { eprintln!("[Remote] restore=unavailable"); }
        }
        Err(_) => eprintln!("[Remote] restore=unavailable"),
    }
}

fn attempt_restore(app: &AppHandle) -> Result<(), String> {
    if crate::null_output_test_mode() {
        app.state::<remote::State>().shutdown();
        return Ok(());
    }
    let transactions = app.state::<ConfigTransactionState>();
    if transactions.shutdown_requested() || transactions.shutdown_started() {
        return Ok(());
    }
    {
        let state = app.state::<remote::State>();
        let _serial = state.operation.lock().map_err(|_| "REMOTE_BUSY")?;
        if transactions.shutdown_requested() || transactions.shutdown_started() {
            return Ok(());
        }
        crate::admit_network_preferences(app)?;
        configured(app)?;
        let Some(prefs) = load_preferences()? else { return Ok(()); };
        if !prefs.enabled {
            return state.load_inactive_preferences(prefs);
        }
        state.configure(prefs.clone(), Arc::new(Adapter(app.clone())))?;
        let applied = state.preferences()?;
        if applied.instance_id != prefs.instance_id {
            crate::persistence::atomic_write_private(
                &path(),
                &serde_json::to_vec(&applied).map_err(|_| "REMOTE_PREFERENCES")?,
                "remote-control.json",
            )
            .map_err(|_| "REMOTE_PREFERENCES")?;
        }
        Ok(())
    }
}
#[tauri::command]
pub(crate) fn get_remote_control(
    window: tauri::WebviewWindow,
    app: AppHandle,
) -> Result<remote::Status, String> {
    require_main(&window)?;
    require_network_services_enabled()?;
    status(&app)
}
/// The preference and what the system allows without a password.
#[derive(Serialize)]
pub(crate) struct RemotePower { enabled: bool, actions: Vec<crate::remote_power::Action> }
#[tauri::command]
pub(crate) async fn get_remote_power(window: tauri::WebviewWindow, app: AppHandle) -> Result<RemotePower, String> {
    require_main(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<crate::remote_power::State>();
        RemotePower { enabled: state.enabled(), actions: state.check() }
    }).await.map_err(|_| "REMOTE_UNAVAILABLE".into())
}
#[tauri::command]
pub(crate) async fn set_remote_power(window: tauri::WebviewWindow, app: AppHandle, enabled: bool) -> Result<RemotePower, String> {
    require_main(&window)?;
    require_network_services_enabled()?;
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<crate::remote_power::State>();
        state.set_enabled(&crate::persistence::sonante_config_dir(), enabled)?;
        Ok(RemotePower { enabled: state.enabled(), actions: state.check() })
    }).await.map_err(|_| "REMOTE_UNAVAILABLE".to_string())?
}
#[tauri::command]
pub(crate) async fn set_remote_control(
    window: tauri::WebviewWindow,
    app: AppHandle,
    enabled: bool,
    port: u16,
) -> Result<remote::Status, String> {
    require_main(&window)?;
    require_network_services_enabled()?;
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<remote::State>();
        let _serial = state.operation.lock().map_err(|_| "REMOTE_BUSY")?;
        if enabled {
            configured(&app)?;
        }
        let transactions = app.state::<ConfigTransactionState>();
        if transactions.shutdown_requested() || transactions.shutdown_started() {
            return Err("REMOTE_BUSY".into());
        }
        crate::admit_network_preferences(&app)?;
        let previous = state.preferences()?;
        let next = remote::Preferences {
            enabled,
            port,
            instance_id: load_preferences()?.and_then(|prefs| prefs.instance_id).or_else(|| previous.instance_id.clone()),
        };
        let backend = Arc::new(Adapter(app.clone()));
        if let Err(error) = state.configure(next, backend.clone()) {
            let _ = if previous.enabled { state.configure(previous, backend) } else { state.load_inactive_preferences(previous) };
            return Err(error);
        }
        let next = state.preferences()?;
        if transactions.shutdown_requested() {
            state.suspend_under_operation();
            return Err("REMOTE_BUSY".into());
        }
        if crate::persistence::atomic_write_private(
            &path(),
            &serde_json::to_vec(&next).map_err(|_| "REMOTE_PREFERENCES")?,
            "remote-control.json",
        )
        .is_err()
        {
            let _ = if previous.enabled { state.configure(previous, backend) } else { state.load_inactive_preferences(previous) };
            return Err("REMOTE_PREFERENCES".into());
        }
        status(&app)
    })
    .await
    .map_err(|_| "REMOTE_UNAVAILABLE")?
}
#[tauri::command]
pub(crate) fn pair_remote_control(
    window: tauri::WebviewWindow,
    app: AppHandle,
) -> Result<remote::Status, String> {
    require_main(&window)?;
    require_network_services_enabled()?;
    let state = app.state::<remote::State>();
    let _serial = state.operation.lock().map_err(|_| "REMOTE_BUSY")?;
    configured(&app)?;
    if !state.enabled.load(std::sync::atomic::Ordering::Acquire) {
        return Err("REMOTE_DISABLED".into());
    }
    let data = state.shared().ok_or("REMOTE_DISABLED")?;
    data.auth.lock().map_err(|_| "REMOTE_BUSY")?.begin()?;
    status(&app)
}
#[tauri::command]
pub(crate) fn revoke_remote_control(
    window: tauri::WebviewWindow,
    app: AppHandle,
) -> Result<remote::Status, String> {
    require_main(&window)?;
    require_network_services_enabled()?;
    let state = app.state::<remote::State>();
    let _serial = state.operation.lock().map_err(|_| "REMOTE_BUSY")?;
    if let Some(data) = state.shared() {
        data.revoke()?;
    }
    status(&app)
}
#[tauri::command]
pub(crate) fn revoke_remote_client(
    window: tauri::WebviewWindow,
    app: AppHandle,
    client_id: String,
) -> Result<remote::Status, String> {
    require_main(&window)?;
    require_network_services_enabled()?;
    let state = app.state::<remote::State>();
    let _serial = state.operation.lock().map_err(|_| "REMOTE_BUSY")?;
    let data = state.shared().ok_or("REMOTE_DISABLED")?;
    data.revoke_client(&client_id)?;
    status(&app)
}
#[tauri::command]
pub(crate) fn remote_control_qr(
    window: tauri::WebviewWindow,
    app: AppHandle,
    url: String,
) -> Result<String, String> {
    require_main(&window)?;
    require_network_services_enabled()?;
    configured(&app)?;
    let state = status(&app)?;
    if !state.enabled || !state.urls.contains(&url) {
        return Err("REMOTE_CHANGED".into());
    }
    let code = state.code.ok_or("REMOTE_PAIRING_CLOSED")?;
    let qr = qrcode::QrCode::new(format!("{url}/#code={code}").as_bytes())
        .map_err(|_| "REMOTE_INVALID")?;
    Ok(qr
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(200, 200)
        .build())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    fn status() -> PlaybackStatus {
        serde_json::from_value(serde_json::json!({"snapshot_consistent":true,"state":"play","elapsed":12.5,"duration":180.,"audio_format":"48000:24:2","current_media":{"kind":"plex","server_id":"private-server","part_key":"/library/parts/1/file.flac?X-Plex-Token=private","queue_index":2},"title":"Song","artist":"Artist","album":"Album","thumb":"http://private/cover?token=private","plex_image":null,"volume":{"value":34,"muted":false,"writable":true,"available":true,"backend":"pipewire"},"is_updating":false})).unwrap()
    }

    pub(crate) fn private_album_fixture() -> sqlite_library::LocalBrowserAlbumDto {
        sqlite_library::LocalBrowserAlbumDto {
            id: "sqlite:3:internal-relative-identity".into(),
            title: "Fixture album".into(),
            artist: "Fixture artist".into(),
            artist_names: vec!["Fixture artist".into()],
            single_credits: Vec::new(), split_credits: Vec::new(),
            year: Some("2024".into()),
            added_at: None,
            genres: vec!["Jazz".into()],
            folder_path: "/home/fixture/Music/Album".into(),
            folder_segments: vec!["Jazz".into(), "Album".into()],
            source_id: Some("sqlite-3".into()),
            source_label: Some("Local test".into()),
            track_count: 2,
            discs: Vec::new(),
            tag_presence: None,
            grouping_notes: Vec::new(),
            media_kind: None,
            area_slot: None,
            channel_count: None,
            formats: Vec::new(), composers: Vec::new(), playback_available: true,
        }
    }

    #[test]
    fn every_shown_album_can_still_be_opened_after_scrolling_a_large_library() {
        // Simulated layer: synthetic album rows and the in-memory Remote index; no catalog or server.
        let state = MediaState::default();
        let shown = (0..16_000).map(|i| {
            let mut album = private_album_fixture();
            album.id = format!("sqlite:3:{i}");
            project_album(&state, &album).unwrap().id
        }).collect::<Vec<_>>();
        let lost = shown.iter().filter(|id| known_album(&state, id).is_err()).count();
        assert_eq!((shown.len(), lost), (16_000, 0));
        assert!(state.library_albums.lock().unwrap().len() <= ALBUM_INDEX_LIMIT);
    }

    #[test]
    fn favorites_register_only_the_albums_of_the_requested_page() {
        // Simulated layer: synthetic favorite albums and the in-memory Remote index; no catalog or server.
        let state = MediaState::default();
        let albums = (0..100).map(|i| {
            let mut album = private_album_fixture();
            album.id = format!("sqlite:3:{i}");
            album
        }).collect::<Vec<_>>();
        let candidates = albums.iter().map(|album| FavoriteCandidate::Local { album, exists: true }).collect();
        let (page, total, _) = shown_favorites(&state, candidates, 36, 36).unwrap();
        assert_eq!((page.len(), total), (36, 100));
        assert_eq!(state.library_albums.lock().unwrap().len(), 36);
        assert!(page.iter().all(|album| album.favorite && known_album(&state, &album.id).is_ok()));
    }

    #[test]
    fn an_album_with_many_artists_stays_within_what_the_remote_accepts() {
        // Simulated layer: one synthetic album row; the limit is the Remote page parser's.
        let web = include_str!("../remote-web-ui/src/remoteApi.ts");
        assert!(web.contains("album.artistRefs.length > 32"));
        let mut album = private_album_fixture();
        album.artist_names = (0..40).map(|i| format!("Artist {i}")).collect();
        let wire = project_album(&MediaState::default(), &album).unwrap();
        assert_eq!((wire.artist_refs.len(), wire.artists.len()), (32, 32));
    }

    #[test]
    fn subsonic_pages_accept_the_desktop_sorts_and_nothing_else() {
        // Simulated layer: the request option validator only; no server.
        let option = |sort: &'static str| validate_provider_album_options(&HashMap::from([("sort", sort.to_owned())]), None, "navidrome");
        assert_eq!(option("recent"), Ok(Some("recent")));
        assert_eq!(option("name"), Ok(Some("name")));
        assert_eq!(option("title"), Ok(None), "older clients keep the title order");
        assert!(option("year-newest").is_err());
    }

    #[test]
    fn sqlite_library_selection_requires_a_current_catalog_source() {
        assert!(validate_local_source_id("sqlite-7", &[3, 7, 11]).is_ok());
        assert_eq!(validate_local_source_id("sqlite-8", &[3, 7, 11]).unwrap_err(), "REMOTE_CHANGED");
        assert_eq!(validate_local_source_id("sqlite-0", &[3, 7, 11]).unwrap_err(), "REMOTE_INVALID");
        assert_eq!(validate_local_source_id("/home/music", &[3, 7, 11]).unwrap_err(), "REMOTE_INVALID");
    }

    #[test]
    fn local_year_pages_are_source_scoped_sorted_and_bounded() {
        let mut albums = vec![private_album_fixture(), private_album_fixture(), private_album_fixture(), private_album_fixture()];
        albums[2].year = Some("1998".into());
        albums[3].year = Some("invalid".into());
        albums[3].source_id = Some("sqlite-8".into());
        let page = remote_year_page(&albums, "sqlite-3", 0, 1);
        assert_eq!(page["total"], 2);
        assert_eq!(page["items"][0]["year"], "2024");
        assert_eq!(page["items"][0]["count"], 2);
        let page = remote_year_page(&albums, "local", 1, 1);
        assert_eq!(page["items"][0]["year"], "1998");
        assert_eq!(page["offset"], 1);
        assert_eq!(page["limit"], 1);
        let final_page = remote_year_page(&albums, "local", 2, 1);
        assert_eq!(final_page["items"][0]["year"], "unknown");
        assert_eq!(final_page["items"][0]["count"], 1);
        assert_eq!(local_album_year(&albums[3]), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn remote_local_rediscovery_matches_desktop_fixture() {
        #[derive(serde::Deserialize)]
        struct Fixture {
            now: u64,
            albums: Vec<Album>,
            events: Vec<Event>,
            expected: Vec<String>,
        }
        #[derive(serde::Deserialize)]
        struct Album {
            id: String,
            folder: String,
            source: i64,
            #[serde(default)]
            cue: bool,
        }
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Event {
            uri: String,
            days_ago: u64,
            kind: Option<String>,
        }
        let fixture: Fixture = serde_json::from_str(include_str!(
            "../../tests/fixtures/remoteRediscovery.json"
        )).unwrap();
        let entries = fixture.events.into_iter().map(|event| {
            let locator = if event.kind.as_deref() == Some("plex") {
                MediaLocator::Plex {
                    server_id: "fixture".into(), part_key: event.uri, rating_key: None, file_path: None,
                }
            } else {
                MediaLocator::Local { uri: event.uri }
            };
            crate::listening_history::HistoryEntry {
                id: "fixture".into(),
                played_at: fixture.now - event.days_ago * REDISCOVERY_DAY_MS,
                track: audio::TrackMetadata {
                    title: "Fixture track".into(),
                    artist: "Same artist".into(),
                    album: "Same title".into(),
                    thumb: None, plex_image: None, media_locator: Some(locator),
                    uri: String::new(), duration: None,
                },
            }
        }).collect::<Vec<_>>();
        let mut index = sqlite_library::LocalBrowserHistoryIndex::default();
        for entry in &entries {
            if let Some(MediaLocator::Local { uri }) = &entry.track.media_locator {
                index.expect(uri);
            }
        }
        let albums = fixture.albums.into_iter().enumerate().map(|(position, fixture)| {
            let mut album = private_album_fixture();
            album.id = fixture.id;
            album.source_id = Some(format!("sqlite-{}", fixture.source));
            let folder = std::path::Path::new(&fixture.folder);
            if fixture.cue {
                index.cue_track(fixture.source, &folder.join("album.cue"), 1, position);
            } else {
                index.physical_track(fixture.source, &folder.join("track.flac"), position);
            }
            album
        }).collect::<Vec<_>>();
        let selected = local_album_rediscovery(&albums, &entries, &index, fixture.now);
        assert_eq!(selected.iter().map(|album| &album.id).collect::<Vec<_>>(),
            fixture.expected.iter().collect::<Vec<_>>());
        let state = MediaState::default();
        let items = selected.into_iter().map(|album| project_album(&state, album).unwrap()).collect::<Vec<_>>();
        let wire = serde_json::to_string(&items).unwrap();
        assert_eq!(items.len(), REDISCOVERY_LIMIT);
        assert!(items.iter().zip(&fixture.expected).all(|(item, native_id)|
            matches!(known_album(&state, &item.id).unwrap(), RemoteAlbumRef::Local(album) if &album.id == native_id)
        ));
        for private in ["Folder-", "sqlite-track://", "sqlite-cue://", "played_at", "folder_path", "/home/fixture"] {
            assert!(!wire.contains(private), "unexpected private field or value: {private}");
        }
        // Remove the cap pressure to check the inclusive cutoff separately.
        let boundary_entries = entries.iter().filter(|entry| entry.played_at >= fixture.now - 30 * REDISCOVERY_DAY_MS)
            .cloned().collect::<Vec<_>>();
        let selected = local_album_rediscovery(&albums, &boundary_entries, &index, fixture.now);
        assert_eq!(selected.into_iter().map(|album| album.id.as_str()).collect::<Vec<_>>(), ["album-11"]);
    }

    #[test]
    fn rediscovery_refuses_portable_event_catalog_ids_even_after_acknowledgment() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path();
        assert!(crate::portable_backup::event_catalog_provenance_is_local(config));
        let restore = config.join("backup-restore-v1");
        std::fs::create_dir(&restore).unwrap();
        let journal = restore.join("restore-journal.json");
        std::fs::write(&journal, br#"{"state":"acknowledged"}"#).unwrap();
        assert!(!crate::portable_backup::event_catalog_provenance_is_local(config));
        std::fs::remove_file(&journal).unwrap();
        std::os::unix::fs::symlink(restore.join("missing"), journal).unwrap();
        assert!(!crate::portable_backup::event_catalog_provenance_is_local(config));
    }

    #[test]
    fn remote_recent_history_projects_bounded_opaque_selections() {
        let track = |locator| audio::TrackMetadata {
            title: "Fixture track".into(), artist: "Fixture artist".into(), album: "Fixture album".into(),
            thumb: Some("https://private.invalid/cover?token=secret".into()),
            plex_image: Some(PlexImageRef { server_id: "private-server".into(), path: "/library/metadata/secret/thumb".into() }),
            media_locator: Some(locator), uri: "/home/remote-test/Music/private.flac".into(), duration: Some(42.0),
        };
        let history = crate::listening_history::HistoryFile { version: 1, enabled: true, entries: vec![
            crate::listening_history::HistoryEntry { id: "one".into(), played_at: 1_700_000_000_000,
                track: track(audio::MediaLocator::Plex { server_id: "private-server".into(), part_key: "/library/parts/private".into(), rating_key: Some("12345678".into()), file_path: Some("/private/path".into()) }) },
            crate::listening_history::HistoryEntry { id: "two".into(), played_at: 1_699_999_000_000,
                track: track(audio::MediaLocator::Local { uri: "sqlite-track://private-locator".into() }) },
            crate::listening_history::HistoryEntry { id: "three".into(), played_at: 1_699_998_000_000,
                track: track(audio::MediaLocator::Navidrome { connection_id: "private-connection".into(), song_id: "private-song".into(), account_id: Some("a".repeat(64)) }) },
        ] };
        assert_eq!(recent_history_wire(&history, 2)["items"].as_array().unwrap().len(), 2);
        let wire = recent_history_wire(&history, 3);
        let plex_selection = wire["items"][0]["selection"].as_str().unwrap();
        assert!(remote::opaque(plex_selection));
        assert!(wire["items"][1]["selection"].is_null());
        let subsonic_selection = wire["items"][2]["selection"].as_str().unwrap();
        assert!(remote::opaque(subsonic_selection));
        assert_ne!(plex_selection, subsonic_selection);
        let mut changed = history.entries[0].clone();
        changed.played_at += 1;
        assert_ne!(recent_selection(&changed).as_deref(), Some(plex_selection));
        changed.track.media_locator = Some(MediaLocator::Local { uri: "album/song.flac".into() });
        assert!(recent_selection(&changed).is_some());
        changed.track.media_locator = Some(MediaLocator::Local { uri: "../song.flac".into() });
        assert_eq!(recent_selection(&changed), None);
        assert_eq!(wire["items"][0]["source"], "Plex");
        assert_eq!(wire["items"][1]["source"], "Local");
        let payload = wire.to_string();
        for hidden in ["private-server", "12345678", "private/path", "private-locator", "private-song", "private-connection", "token=secret"] {
            assert!(!payload.contains(hidden));
        }
    }

    #[test]
    fn the_computer_gets_the_folders_of_a_record_and_the_phone_does_not() {
        let album = private_album_fixture();
        let local = serde_json::to_value(&album).unwrap();
        assert_eq!(local["folder_segments"], serde_json::json!(album.folder_segments));
        assert!(!album.folder_segments.is_empty());
    }

    #[test]
    fn remote_library_album_ids_are_opaque_and_projected_data_excludes_local_paths() {
        let state = MediaState::default();
        let album = private_album_fixture();
        let wire = project_album(&state, &album).unwrap();
        assert_eq!(wire.id.len(), 64);
        assert_eq!(wire.artwork, wire.id);
        assert!(wire.playable && wire.queueable && wire.playlistable);
        assert_eq!(wire.artist_refs.len(), 1);
        assert_eq!(wire.artist_refs[0].name, "Fixture artist");
        let payload = serde_json::to_string(&wire).unwrap();
        assert!(!payload.contains("internal-relative-identity"));
        assert!(!payload.contains("/home/fixture"));
        assert!(!payload.contains("folder_path"));
        assert!(!payload.contains("folder_segments"));
        assert!(matches!(known_album(&state, &wire.id).unwrap(), RemoteAlbumRef::Local(value) if value.id == album.id));
        assert!(known_album(&state, &"f".repeat(64)).is_err());
    }

    #[test]
    fn remote_sacd_contract_exposes_only_bounded_stereo_playback() {
        let state = MediaState::default();
        let mut album = private_album_fixture();
        album.id = "sqlite-sacd-album:7:stereo:deadbeef:opaque".into();
        album.media_kind = Some("sacd_iso".into());
        album.area_slot = Some("stereo".into());
        album.channel_count = Some(2);
        album.track_count = 12;
        album.playback_available = false; // Catalog deliberately keeps this desktop-wide flag off.

        let wire = project_album(&state, &album).unwrap();
        assert_eq!(wire.playable, cfg!(target_os = "linux"));
        assert!(!wire.queueable && !wire.playlistable);
        let payload = serde_json::to_value(&wire).unwrap();
        assert_eq!(payload["playable"], cfg!(target_os = "linux"));
        assert_eq!(payload["preparation"], if cfg!(target_os = "linux") { serde_json::json!("sacd") } else { serde_json::Value::Null });
        assert_eq!(payload["queueable"], false);
        assert_eq!(payload["playlistable"], false);
        assert!(!payload.to_string().contains("sqlite-sacd-album"));

        album.area_slot = Some("multichannel".into());
        assert!(!remote_sacd_stereo_playable(&album));
        album.area_slot = Some("stereo".into());
        album.channel_count = Some(6);
        assert!(!remote_sacd_stereo_playable(&album));
        album.channel_count = Some(2);
        album.track_count = 65;
        assert!(!remote_sacd_stereo_playable(&album));
        album.track_count = 0;
        assert!(!remote_sacd_stereo_playable(&album));
    }

    #[test]
    fn sacd_confirmation_key_matches_the_current_media_identity() {
        let uri = sonante_sqlite_catalog::SacdTrackLocator {
            source_id: 7,
            relative_path: std::path::PathBuf::from("disc.iso"),
            area_slot: sonante_sqlite_catalog::SacdAreaSlot::Stereo,
            track_number: 1,
            toc_fingerprint: 0x1234,
        }.encode().unwrap();
        let track = audio::TrackMetadata {
            title: "Track".into(), artist: "Artist".into(), album: "Album".into(),
            thumb: None, plex_image: None, media_locator: Some(audio::MediaLocator::Local { uri: uri.clone() }),
            uri: String::new(), duration: Some(30.0),
        };
        let expected = Some(CurrentMedia::Local { uri: uri.clone(), queue_index: 4 });
        assert_eq!(expected_sacd_media_key(&track, 4), Some(key(&expected)));

        let ordinary = audio::TrackMetadata { media_locator: Some(audio::MediaLocator::Local { uri: "sqlite-track://not-sacd".into() }), ..track };
        assert_eq!(expected_sacd_media_key(&ordinary, 4), None);
    }

    #[test]
    fn local_folder_ids_are_opaque_source_scoped_and_pathless_on_the_wire() {
        let segments = vec!["Records".to_string(), "Bossa Nova".to_string()];
        let id = local_folder_key("sqlite-7", &segments);
        assert_eq!(id.len(), 64);
        assert_ne!(id, local_folder_key("sqlite-8", &segments));
        assert_ne!(id, local_folder_key("sqlite-7", &["Records".into(), "Jazz".into()]));
        assert!(!id.contains("Records"));
    }

    #[test]
    fn navidrome_album_wire_identity_is_opaque_and_bound_to_account_scope() {
        let state = MediaState::default();
        let wire = MusicServer::Subsonic.remember(&state, "private-connection", &"a".repeat(64), &serde_json::json!({
            "id":"server-album-id", "title":"Fixture", "artist":"Artist", "year":1974,
            "artist_id":"server-artist-id", "cover_id":"cover-id", "song_count":12
        })).unwrap();
        let payload = serde_json::to_string(&wire).unwrap();
        for hidden in ["server-album-id", "server-artist-id", "private-connection", "cover-id"] { assert!(!payload.contains(hidden)); }
        assert_eq!(wire.source_id.as_deref(), Some("navidrome"));
        assert_eq!(wire.track_count, Some(12));
        assert_eq!(wire.artist_refs.len(), 1);
        assert_eq!(wire.artist_refs[0].name, "Artist");
        assert_eq!(state.artist_refs.lock().unwrap().get(&wire.artist_refs[0].id).unwrap(), &("private-connection".into(), "server-artist-id".into()));
        assert!(matches!(known_album(&state, &wire.id).unwrap(), RemoteAlbumRef::Server { id, .. } if id == "server-album-id"));
        let no_identity = MusicServer::Subsonic.remember(&state, "private-connection", &"a".repeat(64), &serde_json::json!({
            "id":"album-without-artist-id", "title":"Fixture", "artist":"Artist"
        })).unwrap();
        assert!(no_identity.artist_refs.is_empty(), "artist text alone must not create a Subsonic link");
    }

    #[test]
    fn plex_library_and_album_wire_ids_hide_server_section_rating_key_and_artwork_path() {
        let state = MediaState::default();
        let source = remember_plex_source(&state, "server_01", &plex::PlexLibrary { key: "7".into(), title: "Fixture Library".into() }).unwrap();
        assert_eq!(source.len(), 69);
        let wire = remember_plex_album(&state, &plex::PlexAlbum {
            added_at: None, server_id: Some("server_01".into()), library_id: Some("7".into()),
            rating_key: "rating_42".into(), title: "Fixture album".into(), artist: "Fixture artist".into(),
            artist_rating_key: Some("artist_7".into()), year: Some(2024), genres: vec!["Jazz".into()],
            thumb: Some(plex::PlexImageRef { server_id: "server_01".into(), path: "/library/metadata/42/thumb/1".into() }),
        }).unwrap();
        assert_eq!(wire.source_id.as_deref(), Some(source.as_str()));
        assert_eq!(wire.track_count, None);
        assert_eq!(wire.artist_refs.len(), 1);
        assert_eq!(state.artist_refs.lock().unwrap().get(&wire.artist_refs[0].id).unwrap(), &(source.clone(), "artist_7".into()));
        let payload = serde_json::to_string(&wire).unwrap();
        for hidden in ["server_01", "rating_42", "/library/metadata"] { assert!(!payload.contains(hidden)); }
        assert!(matches!(known_album(&state, &wire.id).unwrap(), RemoteAlbumRef::Plex(album) if album.rating_key == "rating_42"));
        assert_eq!(known_plex_source(&state, &source).unwrap().section_id, "7");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn plex_favorite_artist_reference_round_trips_through_http_to_scoped_plex_albums() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
            sync::{atomic::{AtomicBool, AtomicUsize, Ordering}, Arc, Mutex},
            thread,
            time::Duration,
        };

        struct FixtureServer {
            base_url: String,
            paths: Arc<Mutex<Vec<String>>>,
            stop: Arc<AtomicBool>,
            worker: Option<thread::JoinHandle<()>>,
        }
        impl FixtureServer {
            fn start() -> Self {
                let listener = TcpListener::bind("127.0.0.1:0").unwrap();
                listener.set_nonblocking(true).unwrap();
                let base_url = format!("http://{}", listener.local_addr().unwrap());
                let paths = Arc::new(Mutex::new(Vec::new()));
                let recorded = paths.clone();
                let stop = Arc::new(AtomicBool::new(false));
                let stopping = stop.clone();
                let worker = thread::spawn(move || {
                    while !stopping.load(Ordering::Acquire) {
                        let mut stream = match listener.accept() {
                            Ok((stream, _)) => stream,
                            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                                thread::sleep(Duration::from_millis(2));
                                continue;
                            }
                            Err(_) => break,
                        };
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let mut bytes = Vec::new();
                        let mut chunk = [0u8; 1024];
                        while !bytes.windows(4).any(|window| window == b"\r\n\r\n") {
                            let Ok(count) = stream.read(&mut chunk) else { break; };
                            if count == 0 { break; }
                            bytes.extend_from_slice(&chunk[..count]);
                            if bytes.len() > 8192 { break; }
                        }
                        let request = String::from_utf8_lossy(&bytes);
                        let target = request.lines().next().and_then(|line| line.split_whitespace().nth(1)).unwrap_or("/");
                        let safe_target = target.split("&X-Plex-Token=").next().unwrap_or(target).to_owned();
                        recorded.lock().unwrap().push(safe_target.clone());
                        let value = if safe_target.starts_with("/identity") {
                            serde_json::json!({"MediaContainer":{"machineIdentifier":"fixture-machine-id"}})
                        } else if safe_target == "/library/sections" {
                            serde_json::json!({"MediaContainer":{"machineIdentifier":"fixture-machine-id"}})
                        } else if safe_target == "/library/metadata/7" || safe_target.starts_with("/library/metadata/7?") {
                            serde_json::json!({"MediaContainer":{"machineIdentifier":"fixture-machine-id","Metadata":[{
                                "type":"artist","ratingKey":"7","librarySectionID":"3","title":"Flaviola e o Bando do Sol"
                            }]}})
                        } else if safe_target.starts_with("/library/metadata/7/children?") {
                            serde_json::json!({"MediaContainer":{"machineIdentifier":"fixture-machine-id","librarySectionID":"3","offset":0,"size":1,"totalSize":1,"Metadata":[{
                                "type":"album","ratingKey":"album-42","librarySectionID":"3","parentTitle":"Flaviola e o Bando do Sol","parentRatingKey":"7","title":"Álbum esperado"
                            }]}})
                        } else {
                            serde_json::json!({"MediaContainer":{"machineIdentifier":"fixture-machine-id"}})
                        };
                        let body = serde_json::to_vec(&value).unwrap();
                        let _ = write!(stream,
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len());
                        let _ = stream.write_all(&body);
                    }
                });
                Self { base_url, paths, stop, worker: Some(worker) }
            }
        }
        impl Drop for FixtureServer {
            fn drop(&mut self) {
                self.stop.store(true, Ordering::Release);
                if let Some(worker) = self.worker.take() { let _ = worker.join(); }
            }
        }

        struct PlexBackend {
            media: Arc<MediaState>,
            client: plex::PlexClient,
            calls: AtomicUsize,
        }
        impl Backend for PlexBackend {
            fn active(&self) -> bool { true }
            fn queue(&self, _: usize) -> Result<QueuePage, String> { Err("unused".into()) }
            fn control(&self, _: Command, _: Guard) -> Result<(), String> { Err("unused".into()) }
            fn artwork(&self, _: &str, _: Guard) -> Result<Option<(String, Vec<u8>)>, String> { Err("unused".into()) }
            fn queue_artwork(&self, _: &str, _: Guard) -> Result<Option<(String, Vec<u8>)>, String> { Err("unused".into()) }
            fn library(&self, path: &str, current: Guard) -> Result<serde_json::Value, String> {
                self.calls.fetch_add(1, Ordering::SeqCst);
                let (source, offset, limit) = parse_page_params(path, false, true)?;
                let params = query_parameters(path)?;
                let artist = params.get("artist").map(|value| decode_query(value)).transpose()?;
                let genre = params.get("genre").map(|value| decode_query(value)).transpose()?;
                let year = params.get("year").map(String::as_str);
                let source = source.ok_or("REMOTE_INVALID")?;
                if source.starts_with("plex-") {
                    let sort = validate_provider_album_options(&params, year, &source)?;
                    let section = selected_plex_source(&self.media, &source, &self.client)?;
                    let page = browse::plex_album_page(
                        &self.media, &self.client, &section.server_id, &section.section_id,
                        &source, offset, limit, artist.as_deref(), genre.as_deref(), sort,
                    )?;
                    if !current() { return Err("REMOTE_CHANGED".into()); }
                    return serde_json::to_value(page).map_err(|_| "REMOTE_UNAVAILABLE".into());
                }
                Err("REMOTE_INVALID".into())
            }
        }

        let fixture = FixtureServer::start();
        let config = crate::config::AppConfig {
            plex_url: fixture.base_url.clone(),
            plex_token: "fixture-account-token".into(),
            plex_server_id: Some("fixture-machine-id".into()),
            plex_server_name: Some("Fixture Plex".into()),
            ..crate::config::AppConfig::default()
        };
        let client = plex::PlexClient::playback_client_for_test(&config);
        let media = Arc::new(MediaState::default());

        // This is the same projection used to put a favorited Plex album on
        // the Remote wire. It creates the opaque source and native artist ref.
        let source = remember_plex_source(&media, "fixture-machine-id", &plex::PlexLibrary {
            key: "3".into(), title: "Brasilidades".into(),
        }).unwrap();
        let favorite = remember_plex_album(&media, &plex::PlexAlbum {
            added_at: None,
            server_id: Some("fixture-machine-id".into()),
            library_id: Some("3".into()),
            rating_key: "album-42".into(),
            title: "Álbum favorito".into(),
            artist: "Flaviola e o Bando do Sol".into(),
            artist_rating_key: Some("7".into()),
            year: None,
            genres: Vec::new(),
            thumb: None,
        }).unwrap();
        assert_eq!(favorite.source_id.as_deref(), Some(source.as_str()));
        assert_eq!(favorite.artist_refs.len(), 1);
        let artist = favorite.artist_refs[0].id.clone();

        let backend = Arc::new(PlexBackend { media, client, calls: AtomicUsize::new(0) });
        let shared = Arc::new(crate::remote::Shared::default());
        let token = shared.auth.lock().unwrap().test_token();
        let request = format!(
            "/api/v1/library/albums?offset=0&limit=36&source={source}&artist={artist}&sort=title"
        );
        let (status, body) = crate::remote_http::test_library_request(
            &request, &token, shared.clone(), backend.clone(),
        );
        assert_eq!(status, 200, "Remote response was {body}");
        assert_eq!(body["total"], 1);
        assert_eq!(body["items"][0]["title"], "Álbum esperado");
        assert_eq!(body["items"][0]["sourceId"], source);
        assert_eq!(body["items"][0]["artistRefs"][0]["id"], artist);
        assert_eq!(backend.calls.load(Ordering::SeqCst), 1);
        let paths = fixture.paths.lock().unwrap();
        assert!(paths.iter().any(|path| path == "/identity"));
        assert!(paths.iter().any(|path| path == "/library/sections"));
        assert!(paths.iter().any(|path| path == "/library/metadata/7"));
        assert!(paths.iter().any(|path| path.starts_with("/library/metadata/7/children?")));
        let requests_before_rejection = paths.len();
        drop(paths);

        let unsupported_sort = request.replace("sort=title", "sort=artist");
        let (status, body) = crate::remote_http::test_library_request(
            &unsupported_sort, &token, shared, backend.clone(),
        );
        assert_eq!(status, 409);
        assert_eq!(body["error"], "unavailable");
        assert_eq!(backend.calls.load(Ordering::SeqCst), 2);
        assert_eq!(fixture.paths.lock().unwrap().len(), requests_before_rejection);
    }

    #[test]
    fn remote_library_queries_are_bounded_and_decode_utf8_search_terms() {
        assert_eq!(parse_page_params("/api/v1/library/albums?source=sqlite-3&offset=80&limit=36", false, true).unwrap(), (Some("sqlite-3".into()), 80, 36));
        assert_eq!(parse_page_params("/api/v1/library/albums?source=navidrome&offset=0&limit=36", false, true).unwrap(), (Some("navidrome".into()), 0, 36));
        let plex_source = format!("plex-{}", "a".repeat(64));
        assert_eq!(parse_page_params(&format!("/api/v1/library/albums?source={plex_source}&offset=0&limit=36"), false, true).unwrap().0.as_deref(), Some(plex_source.as_str()));
        assert!(parse_page_params("/api/v1/library/albums?source=sqlite-0&offset=80&limit=36", false, true).is_err());
        assert!(parse_page_params("/api/v1/library/albums?source=unknown&offset=0&limit=36", false, true).is_err());
        assert!(parse_page_params("/api/v1/library/albums?offset=100000", false, true).is_err());
        assert!(parse_page_params("/api/v1/library/artists?offset=0&artist=unknown", false, false).is_err());
        assert_eq!(decode_query("Tom%20Jobim%20%E2%80%93%20Wave").unwrap(), "Tom Jobim – Wave");
        assert!(decode_query("bad%ZZ").is_err());
    }

    #[test]
    fn playlist_and_radio_selections_are_opaque_bounded_and_keep_urls_private() {
        let state = MediaState::default();
        let playlist_id = "internal-playlist-id";
        let key = remember_playlist(&state, playlist_id).unwrap();
        assert_eq!(key.len(), 64);
        assert_eq!(known_playlist(&state, &key).unwrap(), playlist_id);
        assert!(known_playlist(&state, &"f".repeat(64)).is_err());
        assert_eq!(playlist_key(playlist_id), key);
        assert_ne!(playlist_item_key(playlist_id, "private-item"), "private-item");

        let station = radio::Station {
            id: "rb:12345678-1234-1234-1234-123456789abc".into(),
            name: "Fixture station".into(),
            country_code: "BR".into(),
            tags: vec!["jazz".into()],
            codec: "MP3".into(),
            bitrate: 128,
            favicon: Some("https://private.example/icon.png?token=secret".into()),
            stream_url: "https://private.example/live?password=secret".into(),
            manual: false,
        };
        let projected = remote_station(&state, &station, false).unwrap();
        let serialized = serde_json::to_string(&projected).unwrap();
        assert!(!serialized.contains("private.example"));
        assert!(!serialized.contains("password"));
        assert!(!serialized.contains("secret"));
        assert_eq!(projected["id"].as_str().unwrap().len(), 64);
        assert_eq!(known_radio_station(&state, projected["id"].as_str().unwrap()).unwrap(), station.id);
    }

    #[test]
    fn playlist_revision_changes_when_playlist_contents_change() {
        let mut playlist = Playlist { id: "private-id".into(), name: "Fixture".into(), created_at: 1, updated_at: 1, items: Vec::new() };
        let first = playlist_revision(&playlist);
        playlist.updated_at = 2;
        assert_ne!(playlist_revision(&playlist), first);
        assert_eq!(first.len(), 64);
    }

    #[test]
    fn current_plex_artwork_uses_exact_queue_occurrence_with_saved_locator() {
        let locator = MediaLocator::Plex {
            server_id: "server".into(), part_key: "/library/parts/42".into(),
            rating_key: Some("17".into()), file_path: None,
        };
        let tracks = vec![audio::TrackMetadata {
            title: "Track".into(), artist: "Artist".into(), album: "Album".into(),
            uri: String::new(), thumb: None, plex_image: None,
            media_locator: Some(locator), duration: None,
        }];
        assert!(matches!(current_plex_locator(&tracks, 0, "server", "/library/parts/42"),
            Some(MediaLocator::Plex { rating_key: Some(id), .. }) if id == "17"));
        assert!(current_plex_locator(&tracks, 1, "server", "/library/parts/42").is_none());
        assert!(current_plex_locator(&tracks, 0, "other", "/library/parts/42").is_none());
        assert!(current_plex_locator(&tracks, 0, "server", "/library/parts/43").is_none());
    }

    #[test]
    fn the_album_of_the_playing_plex_track_is_found_behind_unavailable_queue_items() {
        let track = |part: &str| audio::TrackMetadata {
            title: part.into(), artist: "Artist".into(), album: "Album".into(),
            uri: String::new(), thumb: None, plex_image: None, duration: None,
            media_locator: Some(MediaLocator::Plex {
                server_id: "server".into(), part_key: part.into(), rating_key: None, file_path: None,
            }),
        };
        let queue = audio::QueueEditSnapshot {
            tracks: vec![track("/gone"), track("/first"), track("/second")],
            revision: String::new(), unavailable: vec![0], protected_index: None,
        };
        assert!(playing_plex_locator(&queue, 0, "server", "/first").is_some());
        assert!(playing_plex_locator(&queue, 1, "server", "/second").is_some());
        assert!(playing_plex_locator(&queue, 0, "server", "/gone").is_none());
    }

    #[test]
    fn a_plex_heart_belongs_to_one_server_and_old_favorites_still_match() {
        let album = plex::PlexAlbum {
            server_id: Some("home".into()), library_id: None, rating_key: "17".into(), title: "Album".into(),
            artist: "Artist".into(), artist_rating_key: None, year: None, genres: Vec::new(), thumb: None, added_at: None,
        };
        let mut favorite = crate::favorites::FavoriteAlbum {
            id: "17".into(), source: "plex".into(), title: "Album".into(), artist: "Artist".into(), year: None,
            thumb: None, plex_image: None, path_or_key: "17".into(), local_proof: None, exists: true,
        };
        assert!(is_plex_favorite(&favorite, &album));
        for (server, expected) in [("home", true), ("office", false)] {
            favorite.plex_image = Some(plex::PlexImageRef { server_id: server.into(), path: "/library/metadata/17/thumb/1".into() });
            assert_eq!(is_plex_favorite(&favorite, &album), expected);
        }
    }

    #[test]
    fn one_source_that_does_not_answer_is_named_and_does_not_hide_the_other_favorites() {
        let mut unavailable = Vec::new();
        assert_eq!(optional_favorites("all", "Subsonic", Ok(vec![1]), &mut unavailable), Ok(vec![1]));
        assert!(unavailable.is_empty());
        assert_eq!(optional_favorites::<i32>("all", "Subsonic", Err("offline".into()), &mut unavailable), Ok(Vec::new()));
        assert_eq!(unavailable, ["Subsonic"]);
        assert!(optional_favorites::<i32>("navidrome", "Subsonic", Err("offline".into()), &mut unavailable).is_err());
    }

    #[test]
    fn current_artwork_resolves_sqlite_catalog_locators_through_the_catalog() {
        let uri = "sqlite-track://7/YWxidW0vMDEuZmxhYw";
        assert_eq!(sqlite_artwork_locator(&Some(CurrentMedia::Local { uri: uri.into(), queue_index: 0 })), Some(uri));
        assert_eq!(sqlite_artwork_locator(&Some(CurrentMedia::Radio { station_id: "station".into(), queue_index: 0 })), None);
    }
    #[test]
    fn null_output_profile_refuses_remote_service_access_without_starting_a_listener() {
        assert_eq!(network_services_enabled(true).unwrap_err(), "NULL_OUTPUT_TEST_SERVICES_DISABLED");
        assert!(network_services_enabled(false).is_ok());
        let state = remote::State::isolated_profile();
        assert!(!state.enabled.load(std::sync::atomic::Ordering::Acquire));
        assert_eq!(state.status().unwrap().port, remote::ISOLATED_PROFILE_DEFAULT_PORT);
    }
    #[test]
    fn remote_shared_mute_context_is_opaque_and_only_published_for_live_shared_routes() {
        let mut value = status();
        let context = "1:1234:PipeWire:52:829";
        value.volume.shared_token = Some(context.into());
        assert_eq!(public(&value).shared_mute_context, Some(shared_mute_context(context)));
        assert_ne!(shared_mute_context(context), shared_mute_context("2:1234:PipeWire:52:829"));
        assert!(!serde_json::to_string(&public(&value)).unwrap().contains(context));
        value.volume.backend = VolumeBackend::MpdSoftware;
        assert!(public(&value).shared_mute_context.is_some());
        value.volume.available = false;
        assert!(public(&value).shared_mute_context.is_none());
        value.volume.available = true;
        value.snapshot_consistent = false;
        assert!(public(&value).shared_mute_context.is_none());
        value.snapshot_consistent = true;
        value.volume.backend = VolumeBackend::DirectEquipment;
        assert!(public(&value).shared_mute_context.is_none());
    }

    #[test]
    fn remote_projection_contains_metadata_and_an_opaque_media_key_without_source_paths_or_tokens()
    {
        let mut value = status();
        let first = public(&value);
        let text = serde_json::to_string(&first).unwrap();
        assert!(!text.contains("private"));
        assert!(!text.contains("part_key"));
        assert!(!text.contains("thumb"));
        assert_eq!(first.index, Some(2));
        assert!(first.volume_writable);
        if let Some(CurrentMedia::Plex { queue_index, .. }) = &mut value.current_media {
            *queue_index = 3;
        }
        assert_ne!(public(&value).media, first.media);
        value.snapshot_consistent = false;
        assert!(!public(&value).available);
        value.volume.backend = VolumeBackend::DirectEquipment;
        assert!(!public(&value).volume_writable);
    }
    /// MPD keeps the error of a track until the next play, so only a play can end this state.
    #[test]
    fn a_track_that_failed_does_not_take_the_controls_away_from_the_phone() {
        let mut value = status();
        let available = |value: &PlaybackStatus| public(value).available;
        let volume = public(&value);
        use crate::audio::PlaybackDiagnostic::{DopUnsupported, DsdConversionRequiresAuthorization, FormatUnsupported, OutputBusy, OutputUnavailable, PersistenceFailed, PlaybackError};
        for failed in [OutputUnavailable, FormatUnsupported, PlaybackError, OutputBusy, DopUnsupported, DsdConversionRequiresAuthorization, PersistenceFailed] {
            value.playback_error = Some(failed);
            assert!(available(&value));
            let now = public(&value);
            assert_eq!(now.playback_error, value.playback_error, "the phone still tells what happened");
            assert_eq!((now.volume, now.volume_writable, now.state), (volume.volume, volume.volume_writable, volume.state.clone()));
        }
        value.snapshot_consistent = false;
        assert!(!available(&value));
        value.snapshot_consistent = true;
        // Its place in the queue is not known: only new music is safe, and that has its own way in.
        value.playback_error = Some(crate::audio::PlaybackDiagnostic::QueueUncertain);
        assert!(!available(&value) && remote::may_start_music(&public(&value)));
    }
    #[test]
    fn remote_projection_exposes_only_allowlisted_dsd_consent_diagnostic() {
        let mut value = status();
        value.playback_error = Some(crate::audio::PlaybackDiagnostic::DsdConversionRequiresAuthorization);
        let projected = public(&value);
        assert_eq!(projected.playback_error, Some(crate::audio::PlaybackDiagnostic::DsdConversionRequiresAuthorization));
        let wire = serde_json::to_string(&projected).unwrap();
        assert!(wire.contains("dsd_conversion_requires_authorization"));
        assert!(!wire.contains("SONANTE_EQ_DSD_CONVERSION_NOT_AUTHORIZED"));
    }
    #[test]
    fn remote_artwork_accepts_only_bounded_raster_payloads_never_a_url_or_svg() {
        use base64::Engine;
        assert!(image("http://private/cover?token=private").is_none());
        let svg = format!(
            "data:image/svg+xml;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(b"<svg/>")
        );
        assert!(image(&svg).is_none());
        let gif = base64::engine::general_purpose::STANDARD.decode("R0lGODlhAQABAAD/ACwAAAAAAQABAAACADs=").unwrap();
        assert_eq!(mime(&gif), Some("image/gif"));

        let png = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\nfixture")
        );
        assert_eq!(image(&png).unwrap().0, "image/png");
        assert!(image("data:image/png;base64,PGh0bWw+").is_none());
    }
    #[test]
    fn linux_queue_revision_remains_an_opaque_remote_q1_token_for_the_underlying_mpd_q2_snapshot() {
        let mpd_revision = format!("q2:{}", "a".repeat(64));
        let wire = queue_wire_revision(&mpd_revision);
        assert!(wire.starts_with("q1:"));
        assert_eq!(wire.len(), 67);
        assert!(!wire.contains(&mpd_revision));
        assert_eq!(wire, queue_wire_revision(&mpd_revision));
        assert_ne!(wire, queue_wire_revision(&format!("q2:{}", "b".repeat(64))));
    }
    #[test]
    fn remote_queue_artwork_keys_are_opaque_and_scoped_to_revision_and_position() {
        let track = audio::TrackMetadata {
            title: "Fixture".into(), artist: "Artist".into(), album: "Album".into(),
            thumb: None, plex_image: None,
            media_locator: Some(audio::MediaLocator::Local { uri: "sqlite-track://7/YQ".into() }),
            uri: "/private/music/a.flac".into(), duration: Some(10.),
        };
        let revision = format!("q1:{}", "a".repeat(64));
        let first = queue_artwork_key(&revision, 0, &track);
        assert_eq!(first.len(), 64);
        assert!(!first.contains("sqlite") && !first.contains("private"));
        assert_eq!(first, queue_artwork_key(&revision, 0, &track));
        assert_ne!(first, queue_artwork_key(&revision, 1, &track));
        assert_ne!(first, queue_artwork_key(&format!("q1:{}", "b".repeat(64)), 0, &track));
        assert!(queue_track_has_artwork(&track));
    }
    #[test]
    fn remote_queue_projection_keeps_twelve_rows_and_art_keys_for_same_album_with_partial_art_metadata() {
        let tracks = (0..12).map(|index| {
            let media_locator = match index {
                0..=5 => audio::MediaLocator::Local { uri: format!("sqlite-track://7/{}", index + 1) },
                6..=8 => audio::MediaLocator::Plex { server_id: "fixture-server".into(), part_key: format!("/fixture/{index}"), rating_key: None, file_path: None },
                _ => audio::MediaLocator::Navidrome { connection_id: "fixture-connection".into(), song_id: format!("song-{index}"), account_id: None },
            };
            audio::TrackMetadata {
                title: format!("Track {index}"), artist: "Fixture artist".into(), album: "Fixture album".into(),
                thumb: (index % 2 == 0).then(|| "invalid-or-omitted-fixture-thumb".into()),
                plex_image: (6..=8).contains(&index).then(|| PlexImageRef { server_id: "fixture-server".into(), path: format!("/library/metadata/{index}/thumb") }),
                media_locator: Some(media_locator), uri: format!("/private/audio/{index}.flac"), duration: Some(90.),
            }
        }).collect();
        let snapshot = audio::QueueEditSnapshot { tracks, revision: format!("q2:{}", "c".repeat(64)), unavailable: Vec::new(), protected_index: None };
        let mut index = QueueArtworkIndex::default();
        let page = project_queue_page(snapshot, 0, &mut index).unwrap();
        assert_eq!(page.total, 12);
        assert_eq!(page.tracks.len(), 12);
        assert_eq!(page.revision, queue_wire_revision(&format!("q2:{}", "c".repeat(64))));
        assert!(page.tracks.iter().all(|track| track.artwork.as_ref().is_some_and(|key| key.len() == 64)));
        let keys = page.tracks.iter().filter_map(|track| track.artwork.as_ref()).collect::<std::collections::HashSet<_>>();
        assert_eq!(keys.len(), 12, "duplicate queue items keep distinct positions");
        let payload = serde_json::to_string(&page).unwrap();
        assert!(!payload.contains("sqlite-track://") && !payload.contains("private/audio") && !payload.contains("fixture-server"));
        assert_eq!(index.entries.len(), 12);
    }
}


#[cfg(test)]
#[test]
fn remote_screen_revision_allows_one_request_until_appliance_confirms() {
    let initial = remote::Screen { layout: Some(remote::ScreenLayout::Vu), revision: "first".into(), confirmation: None, vu: None, spectrum: None };
    let mut state = ScreenState { confirmed: Some(initial), requested: false };
    assert!(state.request("first", || Err("emit failed".into())).is_err());
    assert!(state.request("first", || Ok(())).is_ok());
    assert_eq!(state.confirmed.as_ref().unwrap().layout, Some(remote::ScreenLayout::Vu));
    assert!(state.request("first", || panic!("duplicate must not emit")).is_err());
    state = ScreenState {
        confirmed: Some(remote::Screen { layout: Some(remote::ScreenLayout::Spectrum), revision: "second".into(), confirmation: None, vu: None, spectrum: None }),
        requested: false,
    };
    let stale = state.request("first", || panic!("stale client must not emit")).unwrap_err();
    assert_eq!(remote::public_error(&stale), "screen_changed");
    assert_eq!(remote::public_error("QUEUE_EDIT_CHANGED"), "changed");
    assert!(state.request("second", || Ok(())).is_ok());
    state = ScreenState {
        confirmed: Some(remote::Screen { layout: Some(remote::ScreenLayout::Lyrics), revision: "lyrics".into(), confirmation: None, vu: None, spectrum: None }),
        requested: false,
    };
    assert_eq!(state.confirmed.as_ref().unwrap().layout, Some(remote::ScreenLayout::Lyrics));
}

#[cfg(test)]
mod home_favorite_tests {
    #[test]
    fn the_home_list_of_the_pc_has_local_and_plex_and_no_server() {
        assert_eq!(super::kept_favorite_kinds("desktop"), (true, true));
        for server in ["navidrome", "jellyfin"] {
            assert_eq!(super::kept_favorite_kinds(server), (false, false));
        }
    }
}

#[cfg(test)]
mod badge_tests {
    use super::*;

    fn playing() -> (ScreenBadge, Snapshot) {
        let media: CurrentMedia = serde_json::from_value(serde_json::json!({"kind":"local","uri":"a.flac","queue_index":0})).unwrap();
        let badge: ScreenBadge = serde_json::from_value(serde_json::json!({"media":media,"audio_format":"96000:24:2","server":false,
            "bits":24,"rate":96000,"output_format":"S32_LE","device_model":"DAC","usb_controller":"xhci_hcd","engine":"63b99069"})).unwrap();
        let frame = Snapshot { available: true, state: "play".into(), media: key(&Some(media)), audio_format: "96000:24:2".into(),
            volume: 100, ..Snapshot::default() };
        (badge, frame)
    }

    #[test]
    fn the_phone_gets_the_screen_badge_only_for_the_very_frame_it_reads() {
        let (badge, frame) = playing();
        let now = std::time::Instant::now();
        let shown = Some((badge.clone(), now));
        let sent = badge_for(&shown, &frame).expect("same track, playing, fresh");
        assert_eq!(sent["device_model"], "DAC");
        // The track's path never travels with it.
        assert!(sent.get("media").is_none() && sent.get("audio_format").is_none());
        assert!(badge_for(&None, &frame).is_none(), "a screen without the badge");
        assert!(badge_for(&Some((badge, now - BADGE_LIFE)), &frame).is_none(), "an old report");
        let doubts: [fn(&mut Snapshot); 7] = [
            |f| f.state = "pause".into(), |f| f.media = "other".into(), |f| f.audio_format = "44100:16:2".into(),
            |f| f.volume = 99, |f| f.muted = true, |f| f.available = false,
            |f| f.playback_error = Some(crate::audio::PlaybackDiagnostic::PlaybackError),
        ];
        for (n, doubt) in doubts.iter().enumerate() {
            let mut changed = frame.clone();
            doubt(&mut changed);
            assert!(badge_for(&shown, &changed).is_none(), "doubt {n}");
        }
    }
}
