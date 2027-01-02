//! Jellyfin as an optional music source. Follows the Subsonic source: nothing
//! opens before the source is used, the engine only receives a local address,
//! and favorites and history never leave this computer.
mod api;
mod collections;
mod discovery;
pub(crate) use discovery::similar;
mod library;
mod listens;
pub(crate) use listens::Reporter;
mod store;
#[cfg(test)]
pub(crate) mod tests;
use crate::audio::{MediaLocator, TrackMetadata};
use crate::navidrome::{api::{Album, Song, SongFile}, favorites, proxy};
use api::Credentials;
pub(crate) use collections::{collection_capture, collection_resolve_target};
pub(crate) use library::{available, bind_tracks, resolve_saved, storage_locator, with_bound_tracks};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
use std::sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex, OnceLock};
use tauri::{AppHandle, Emitter, Manager};

pub(crate) const INVALID: &str = "JELLYFIN_INVALID";
/// Wrong user name or password.
pub(crate) const AUTH: &str = "JELLYFIN_AUTH";
/// The server no longer accepts the saved session.
pub(crate) const SESSION: &str = "JELLYFIN_SESSION";
pub(crate) const PERMISSION: &str = "JELLYFIN_PERMISSION";
pub(crate) const PROTOCOL: &str = "JELLYFIN_PROTOCOL";
pub(crate) const DATA_NOT_FOUND: &str = "JELLYFIN_DATA_NOT_FOUND";
pub(crate) const UNAVAILABLE: &str = "JELLYFIN_UNAVAILABLE";
/// The server did not answer at all: network, address or time limit.
pub(crate) const OFFLINE: &str = "JELLYFIN_OFFLINE";
pub(crate) const TLS: &str = "JELLYFIN_TLS";
pub(crate) const REDIRECT: &str = "JELLYFIN_REDIRECT";
pub(crate) const RATE_LIMITED: &str = "JELLYFIN_RATE_LIMITED";
pub(crate) const NOT_JELLYFIN: &str = "JELLYFIN_NOT_JELLYFIN";
pub(crate) const UNSUPPORTED: &str = "JELLYFIN_VERSION_UNSUPPORTED";
pub(crate) const STORAGE: &str = "JELLYFIN_STORAGE";
pub(crate) const CHANGED: &str = "JELLYFIN_CONTEXT_CHANGED";
const FAVORITES: &str = "jellyfin-favorites.json";
const EVENT: &str = "jellyfin-configuration-changed";
/// Same limits as the Subsonic source.
const ALBUM_TRACKS: usize = 5000;
const QUEUE_TRACKS: usize = 500;

/// The shared favorites file format reports the Subsonic code.
fn favorite_error(error: String) -> String { error.replacen("NAVIDROME_", "JELLYFIN_", 1) }
pub(crate) fn portable_favorites_snapshot(config_dir: &std::path::Path) -> Result<(Vec<u8>, u64), String> {
    favorites::portable_snapshot(&config_dir.join(FAVORITES)).map_err(favorite_error)
}
/// The server and the person, not the address: moving the server keeps
/// favorites, playlists and history.
fn scope(c: &Credentials) -> String {
    format!("{:x}", Sha256::digest(serde_json::to_vec(&["jellyfin", &c.server_id, &c.user_id]).expect("string array")))
}

struct Connection {
    credentials: Credentials,
    version: Option<String>,
    client: reqwest::Client,
    port: u16,
    secret: String,
    live: AtomicBool,
    stop: Arc<tokio::sync::Notify>,
    covers: tokio::sync::Semaphore,
    details: Mutex<VecDeque<Detail>>,
    /// Artists and genres read for the Remote, which shows them page by page.
    lists: tokio::sync::Mutex<[Option<(std::time::Instant, Arc<Vec<Category>>)>; 2]>,
}
/// Id, name and number of albums.
pub(crate) type Category = (String, String, Option<u32>);
impl proxy::Upstream for Connection {
    fn active(&self) -> bool { Connection::active(self) }
    fn secret(&self) -> &str { &self.secret }
    /// The file as it is on the server's disk. This endpoint cannot transcode.
    fn original(&self, song: &str) -> Result<reqwest::RequestBuilder, String> {
        if !api::id(song) { return Err(INVALID.into()); }
        self.credentials.request(&self.client, &format!("Items/{song}/File"), &[])
    }
}
impl Connection {
    fn active(&self) -> bool { self.live.load(Ordering::Acquire) && crate::music_sources::jellyfin() }
    fn retire(&self) {
        self.live.store(false, Ordering::Release);
        self.stop.notify_one();
    }
    fn open(credentials: Credentials, version: Option<String>) -> Result<Arc<Self>, String> {
        credentials.validate()?;
        let (listener, port) = proxy::bind().map_err(|_| UNAVAILABLE)?;
        let connection = Arc::new(Self {
            credentials, version, port,
            client: client()?,
            secret: random()?,
            live: AtomicBool::new(true),
            stop: Arc::new(tokio::sync::Notify::new()),
            covers: tokio::sync::Semaphore::new(3),
            details: Mutex::new(VecDeque::new()),
            lists: Default::default(),
        });
        proxy::start(listener, Arc::downgrade(&connection), connection.stop.clone());
        Ok(connection)
    }
    fn stream(&self, song: &str) -> Result<String, String> {
        api::still(self.active())?;
        if !api::id(song) { return Err(INVALID.into()); }
        let proxy_id = crate::navidrome::api::proxy_id(song).ok_or(INVALID)?;
        Ok(format!("http://127.0.0.1:{}/nav/{}/{proxy_id}", self.port, self.secret))
    }
    async fn request(&self, path: &str, params: &[(&str, String)]) -> Result<Value, String> {
        api::still(self.active())?;
        let value = api::get(&self.client, &self.credentials, path, params).await;
        api::still(self.active())?;
        value
    }
    async fn item(&self, id: &str) -> Result<Value, String> {
        if !api::id(id) { return Err(INVALID.into()); }
        let value = self.request(&format!("Items/{id}"), &[("userId", self.credentials.user_id.clone())]).await?;
        if value["Id"].as_str() != Some(id) { return Err(PROTOCOL.into()); }
        Ok(value)
    }
    async fn song(&self, id: &str) -> Result<Value, String> {
        let value = self.item(id).await?;
        if value["Type"] != "Audio" { return Err(PROTOCOL.into()); }
        Ok(value)
    }
    fn remember(&self, detail: &Detail) -> Result<(), String> {
        if detail.songs.len() > QUEUE_TRACKS { return Ok(()); }
        let mut cache = self.details.lock().map_err(|_| UNAVAILABLE)?;
        cache.retain(|old| old.album.id != detail.album.id);
        cache.push_back(detail.clone());
        while cache.len() > 8 { cache.pop_front(); }
        Ok(())
    }
    fn prepared(&self, album: &str) -> Result<Detail, String> {
        api::still(self.active())?;
        self.details.lock().map_err(|_| UNAVAILABLE)?.iter().find(|detail| detail.album.id == album).cloned()
            .ok_or_else(|| "JELLYFIN_DETAILS_EXPIRED".into())
    }
}
impl Drop for Connection {
    fn drop(&mut self) { self.retire(); }
}
fn client() -> Result<reqwest::Client, String> { crate::navidrome::api::client().map_err(|_| UNAVAILABLE.into()) }
fn random() -> Result<String, String> { crate::navidrome::api::random().map_err(|_| UNAVAILABLE.into()) }

#[derive(Default)]
struct State {
    loaded: AtomicBool,
    current: Mutex<Option<Arc<Connection>>>,
    serial: tokio::sync::Mutex<()>,
}
static STATE: OnceLock<State> = OnceLock::new();
fn state() -> &'static State { STATE.get_or_init(State::default) }
fn current(id: &str) -> Result<Arc<Connection>, String> {
    state().current.lock().map_err(|_| UNAVAILABLE)?.as_ref()
        .filter(|c| c.active() && c.credentials.connection_id == id).cloned().ok_or(CHANGED.into())
}
fn replace(mut next: Option<Arc<Connection>>) -> Result<(), String> {
    let mut current = state().current.lock().map_err(|_| UNAVAILABLE)?;
    if !crate::music_sources::jellyfin() { if let Some(connection) = next.take() { connection.retire(); } }
    if let Some(previous) = std::mem::replace(&mut *current, next) { previous.retire(); }
    Ok(())
}
pub(crate) fn suspend() {
    let _ = replace(None);
    state().loaded.store(false, Ordering::Release);
}
pub(crate) fn shutdown() {
    if let Ok(mut current) = state().current.lock() {
        if let Some(connection) = current.take() { connection.retire(); }
    }
}
pub(crate) fn resolve(connection_id: &str, song_id: &str) -> Result<String, String> { current(connection_id)?.stream(song_id) }
fn path() -> std::path::PathBuf { crate::persistence::sonante_config_dir().join("jellyfin.json") }
fn owner(app: &AppHandle) -> Result<(), String> {
    app.state::<crate::profile_lease::State>().lease().and_then(|l| l.validate()).map_err(|_| STORAGE.into())
}
async fn stored(app: &AppHandle) -> Result<Option<Credentials>, String> {
    owner(app)?;
    let stored = tauri::async_runtime::spawn_blocking(|| store::load(&path())).await.map_err(|_| STORAGE)??;
    owner(app)?;
    Ok(stored)
}
async fn keep(connection: Option<Credentials>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || store::save(&path(), connection)).await.map_err(|_| STORAGE)?
}

#[derive(Serialize)]
pub(crate) struct Status {
    pub(crate) connection_id: Option<String>,
    pub(crate) account_id: Option<String>,
    server: Option<String>,
    username: Option<String>,
    server_type: Option<&'static str>,
    server_version: Option<String>,
}
fn saved_status(c: Option<&Credentials>) -> Status {
    Status { connection_id: None, account_id: None, server: c.map(|c| c.server.clone()), username: c.map(|c| c.username.clone()), server_type: None, server_version: None }
}
fn status() -> Result<Status, String> {
    let current = state().current.lock().map_err(|_| UNAVAILABLE)?;
    let Some(c) = current.as_ref() else { return Ok(saved_status(None)); };
    Ok(Status {
        connection_id: Some(c.credentials.connection_id.clone()),
        account_id: Some(scope(&c.credentials)),
        server_type: c.version.as_ref().map(|_| "Jellyfin"),
        server_version: c.version.clone(),
        ..saved_status(Some(&c.credentials))
    })
}
/// The live connection, opened as when the source is visited.
pub(crate) async fn reporter(app: &AppHandle) -> Result<Reporter, String> {
    let status = jellyfin_status(app.clone()).await?;
    Ok(Reporter(current(&status.connection_id.ok_or(UNAVAILABLE)?)?))
}
#[tauri::command]
pub(crate) async fn jellyfin_status(app: AppHandle) -> Result<Status, String> {
    let _serial = state().serial.lock().await;
    if !crate::music_sources::jellyfin() {
        let stored = stored(&app).await?;
        suspend();
        return Ok(saved_status(stored.as_ref()));
    }
    if !state().loaded.load(Ordering::Acquire) {
        let stored = stored(&app).await?;
        if !crate::music_sources::jellyfin() { return Ok(saved_status(stored.as_ref())); }
        replace(stored.map(|c| Connection::open(c, None)).transpose()?)?;
        state().loaded.store(true, Ordering::Release);
    }
    status()
}
#[tauri::command]
pub(crate) async fn jellyfin_configuration(app: AppHandle) -> Result<bool, String> {
    if !crate::music_sources::jellyfin() { return Ok(false); }
    Ok(stored(&app).await?.is_some() && crate::music_sources::jellyfin())
}
/// Signs in and returns what is kept. The password goes no further than this.
async fn sign_in(client: &reqwest::Client, server: &str, username: &str, password: &str, device_id: String) -> Result<(Credentials, String), String> {
    let username = username.trim();
    if username.is_empty() || username.len() > 256 || username.chars().any(char::is_control) || password.len() > 4096 { return Err(INVALID.into()); }
    let base = api::server(server)?;
    let (server_id, version) = api::identify(client, &base).await?;
    let login = api::login(client, &base, &device_id, username, password).await?;
    let credentials = Credentials {
        connection_id: random()?, server: base.to_string(), server_id, device_id,
        user_id: login.user_id, username: login.username, token: login.token,
    };
    credentials.validate()?;
    Ok((credentials, version))
}
#[tauri::command]
pub(crate) async fn jellyfin_connect(app: AppHandle, server: String, username: String, password: String) -> Result<Status, String> {
    let _serial = state().serial.lock().await;
    let previous = stored(&app).await?;
    let device_id = match &previous { Some(previous) => previous.device_id.clone(), None => random()? };
    let client = client()?;
    let (credentials, version) = sign_in(&client, &server, &username, &password, device_id).await?;
    drop(password);
    owner(&app)?;
    let next = if crate::music_sources::jellyfin() { Some(Connection::open(credentials.clone(), Some(version))?) } else { None };
    if let Err(error) = keep(Some(credentials.clone())).await {
        if let Some(next) = &next { next.retire(); }
        return Err(error);
    }
    owner(&app)?;
    // Another server or person: the session left behind is no longer needed.
    if let Some(previous) = previous.filter(|p| p.token != credentials.token && scope(p) != scope(&credentials)) {
        let _ = api::logout(&client, &previous).await;
    }
    if !crate::music_sources::jellyfin() { suspend(); return Ok(saved_status(Some(&credentials))); }
    replace(next)?;
    state().loaded.store(true, Ordering::Release);
    let result = status()?;
    crate::music_sources::servers_changed();
    let _ = app.emit(EVENT, ());
    Ok(result)
}
#[tauri::command]
pub(crate) async fn jellyfin_disconnect(app: AppHandle) -> Result<Status, String> {
    let _serial = state().serial.lock().await;
    let previous = stored(&app).await?;
    keep(None).await?;
    owner(&app)?;
    replace(None)?;
    state().loaded.store(true, Ordering::Release);
    let result = status()?;
    crate::music_sources::servers_changed();
    let _ = app.emit(EVENT, ());
    // Removing works offline; ending the session on the server is a courtesy.
    if let Some(previous) = previous { let _ = api::logout(&client()?, &previous).await; }
    Ok(result)
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Sort { Recent, Name, Artist, Year }
impl Sort {
    fn params(self) -> [(&'static str, String); 2] {
        let (by, order) = match self {
            Sort::Recent => ("DateCreated,SortName", "Descending,Ascending"),
            Sort::Name => ("SortName", "Ascending"),
            Sort::Artist => ("AlbumArtist,SortName", "Ascending"),
            Sort::Year => ("ProductionYear,SortName", "Descending,Ascending"),
        };
        [("sortBy", by.into()), ("sortOrder", order.into())]
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Filter { Genre(String), Years { from: u32, to: u32 } }
impl Filter {
    fn param(&self) -> Result<(&'static str, String), String> {
        match self {
            Filter::Genre(name) if !name.trim().is_empty() && name.len() <= 128 && !name.contains('|') && !name.chars().any(char::is_control) => Ok(("genres", name.clone())),
            Filter::Years { from, to } if from <= to && *to <= 9999 && to - from < 100 =>
                Ok(("years", (*from..=*to).map(|year| year.to_string()).collect::<Vec<_>>().join(","))),
            _ => Err(INVALID.into()),
        }
    }
}
/// What the Remote may send to the phone: nothing that carries the token, the
/// address of the server or of the local proxy.
pub(crate) fn remote_data(connection_id: &str, value: impl Serialize) -> Result<Value, String> {
    let c = current(connection_id)?;
    let value = serde_json::to_value(value).map_err(|_| PROTOCOL)?;
    crate::remote::validate_provider_text(&value, &[&c.credentials.token, &c.secret, &c.credentials.server, c.credentials.server.trim_end_matches('/')])?;
    Ok(value)
}
pub(crate) use discovery::{edition_profile, remote_artist_albums, remote_categories, smart_catalog};
pub(crate) use library::{account, smart_favorites};

#[tauri::command]
pub(crate) async fn jellyfin_edition_catalog(app: AppHandle, connection_id: String, account_id: String) -> Result<Vec<Album>, String> {
    crate::require_completed_setup(&app)?;
    discovery::edition_catalog(&connection_id, &account_id).await
}

#[derive(Serialize)]
pub(crate) struct Page { albums: Vec<Album>, offset: usize, more: bool, total: Option<usize> }

#[tauri::command]
pub(crate) async fn jellyfin_albums(connection_id: String, query: String, sort: Sort, offset: usize, page_size: Option<usize>, filter: Option<Filter>) -> Result<Page, String> {
    let size = page_size.unwrap_or(36);
    let query = query.trim();
    if !matches!(size, 18 | 36 | 72) || offset > 1_000_000 || query.len() > 256 || query.chars().any(char::is_control)
        || (filter.is_some() && !query.is_empty()) { return Err(INVALID.into()); }
    let c = current(&connection_id)?;
    let mut params = vec![("userId", c.credentials.user_id.clone()), ("includeItemTypes", "MusicAlbum".into()), ("recursive", "true".into()),
        ("fields", "RecursiveItemCount".into()), ("startIndex", offset.to_string()), ("limit", size.to_string())];
    if let Some(filter) = &filter { params.push(filter.param()?); }
    if !query.is_empty() { params.push(("searchTerm", query.into())); }
    params.extend(sort.params());
    let value = c.request("Items", &params).await?;
    let (rows, total) = api::page(&value, size)?;
    let albums = api::albums(rows)?;
    current(&connection_id)?;
    Ok(Page { more: !rows.is_empty() && offset + rows.len() < total, total: Some(total), albums, offset })
}
#[tauri::command]
pub(crate) async fn jellyfin_artists(connection_id: String) -> Result<Vec<discovery::Artist>, String> { discovery::artists(connection_id).await }
#[tauri::command]
pub(crate) async fn jellyfin_artist(connection_id: String, id: String) -> Result<discovery::ArtistDetail, String> { discovery::artist_detail(connection_id, id).await }
#[tauri::command]
pub(crate) async fn jellyfin_genres(connection_id: String) -> Result<Vec<discovery::Genre>, String> { discovery::genres(connection_id).await }
#[tauri::command]
pub(crate) async fn jellyfin_years(connection_id: String, decade: Option<u32>) -> Result<Vec<u32>, String> { discovery::years(connection_id, decade).await }
#[tauri::command]
pub(crate) async fn jellyfin_search(connection_id: String, query: String) -> Result<discovery::SearchResults, String> { discovery::search(connection_id, query).await }
#[tauri::command]
pub(crate) async fn jellyfin_explore(connection_id: String) -> Result<discovery::Explore, String> { discovery::explore(connection_id).await }

#[derive(Clone, Serialize)]
pub(crate) struct Detail { album: Album, songs: Vec<Song>, artist_id: Option<String> }
async fn detail(c: &Connection, id: &str) -> Result<Detail, String> {
    let item = c.item(id).await?;
    let mut album = api::album(&item)?;
    let params = [("userId", c.credentials.user_id.clone()), ("parentId", id.to_owned()), ("includeItemTypes", "Audio".into()), ("recursive", "true".into()),
        ("enableUserData", "false".into()), ("limit", ALBUM_TRACKS.to_string()), ("sortBy", "ParentIndexNumber,IndexNumber,SortName".into())];
    let value = c.request("Items", &params).await?;
    let (rows, total) = api::page(&value, ALBUM_TRACKS)?;
    if total != rows.len() { return Err(PROTOCOL.into()); }
    let mut songs = api::songs(rows)?;
    for song in &mut songs {
        song.album.clone_from(&album.title);
        if song.artist.is_empty() { song.artist.clone_from(&album.artist); }
    }
    album.song_count = Some(songs.len() as u32);
    Ok(Detail { artist_id: album.artist_id.clone(), album, songs })
}
#[tauri::command]
pub(crate) async fn jellyfin_album(connection_id: String, id: String) -> Result<Detail, String> {
    let c = current(&connection_id)?;
    let value = detail(&c, &id).await?;
    current(&connection_id)?;
    c.remember(&value)?;
    Ok(value)
}
/// Read only when the file information of one track is opened.
#[tauri::command]
pub(crate) async fn jellyfin_song_file(connection_id: String, id: String) -> Result<SongFile, String> {
    let c = current(&connection_id)?;
    let value = c.song(&id).await?;
    current(&connection_id)?;
    Ok(api::song_file(&value))
}
#[derive(Serialize)]
pub(crate) struct PlayerNavigation { connection_id: String, song_id: String, account_id: String, album_id: String, artist_id: Option<String> }
#[tauri::command]
pub(crate) async fn jellyfin_player_navigation(connection_id: String, song_id: String) -> Result<PlayerNavigation, String> {
    let c = current(&connection_id)?;
    let value = c.song(&song_id).await?;
    let album_id = value["AlbumId"].as_str().filter(|v| api::id(v)).ok_or(PROTOCOL)?.to_owned();
    current(&connection_id)?;
    Ok(PlayerNavigation { account_id: scope(&c.credentials), artist_id: api::album_artist_id(&value), album_id, song_id, connection_id })
}
#[tauri::command]
pub(crate) async fn jellyfin_song_navigation(app: AppHandle, locator: MediaLocator) -> Result<library::SongNavigation, String> { library::song_navigation(app, locator).await }

#[tauri::command]
pub(crate) async fn jellyfin_song_cover_id(connection_id: String, song_id: String) -> Result<Option<String>, String> {
    let c = current(&connection_id)?;
    let cached = c.details.lock().map_err(|_| UNAVAILABLE)?.iter().rev()
        .find(|detail| detail.songs.iter().any(|song| song.id == song_id)).and_then(|detail| detail.album.cover_id.clone());
    if cached.is_some() { return Ok(cached); }
    let _slot = c.covers.acquire().await.map_err(|_| UNAVAILABLE)?;
    let value = c.song(&song_id).await?;
    current(&connection_id)?;
    Ok(api::song_cover(&value))
}
async fn cover(c: &Connection, id: &str) -> Result<String, String> {
    use base64::Engine;
    let (item, tag) = api::split_cover(id).ok_or(INVALID)?;
    let _slot = c.covers.acquire().await.map_err(|_| UNAVAILABLE)?;
    let params = [("maxWidth", "512".into()), ("maxHeight", "512".into()), ("quality", "90".into()), ("format", "Jpg".into()), ("tag", tag.to_owned())];
    let response = c.credentials.request(&c.client, &format!("Items/{item}/Images/Primary"), &params)?
        .timeout(std::time::Duration::from_secs(12)).send().await.map_err(api::transport)?;
    // `OFFLINE` only when the answer did not arrive whole; a missing or refused cover keeps its code.
    if crate::navidrome::api::not_ready(response.status()) { return Err(OFFLINE.into()); }
    api::http(response.status())?;
    let bytes = api::bytes(response, 512 * 1024).await.map_err(|error| if error == UNAVAILABLE { OFFLINE.into() } else { error })?;
    let mime = crate::navidrome::api::cover_type(&bytes).ok_or(PROTOCOL)?;
    Ok(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}
#[tauri::command]
pub(crate) async fn jellyfin_cover(connection_id: String, id: String) -> Result<String, String> {
    let c = current(&connection_id)?;
    let image = cover(&c, &id).await?;
    current(&connection_id)?;
    Ok(image)
}

#[tauri::command]
pub(crate) async fn jellyfin_favorites(app: AppHandle, connection_id: String) -> Result<Vec<Album>, String> {
    let _serial = state().serial.lock().await;
    owner(&app)?;
    let account = scope(&current(&connection_id)?.credentials);
    let albums = tauri::async_runtime::spawn_blocking(move || favorites::read(&path().with_file_name(FAVORITES), &account)).await.map_err(|_| STORAGE)?.map_err(favorite_error)?;
    owner(&app)?;
    current(&connection_id)?;
    Ok(albums)
}
#[tauri::command]
pub(crate) async fn jellyfin_set_favorite(app: AppHandle, connection_id: String, id: String, enabled: bool) -> Result<Vec<Album>, String> {
    set_favorite_guarded(app, connection_id, id, enabled, Arc::new(|| true)).await
}
/// `allowed` is the access of the phone that asked. It is checked again right before the change.
pub(crate) async fn set_favorite_guarded(app: AppHandle, connection_id: String, id: String, enabled: bool, allowed: crate::remote::Guard) -> Result<Vec<Album>, String> {
    let _serial = state().serial.lock().await;
    owner(&app)?;
    let albums = favorite(path().with_file_name(FAVORITES), &connection_id, id, enabled, allowed).await?;
    owner(&app)?;
    Ok(albums)
}
async fn favorite(file: std::path::PathBuf, connection_id: &str, id: String, enabled: bool, allowed: crate::remote::Guard) -> Result<Vec<Album>, String> {
    if !api::id(&id) { return Err(INVALID.into()); }
    let c = current(connection_id)?;
    // Removing remains possible while offline. Adding uses the server's own data.
    let album = if enabled { Some(detail(&c, &id).await?.album) } else { None };
    current(connection_id)?;
    let account = scope(&c.credentials);
    let albums = tauri::async_runtime::spawn_blocking(move || {
        if !allowed() { return Err(CHANGED.into()); }
        favorites::set(&file, &account, &id, album).map_err(favorite_error)
    }).await.map_err(|_| STORAGE)??;
    current(connection_id)?;
    Ok(albums)
}

/// The tracks of an album already opened, with their local addresses.
fn queue(c: &Connection, album: &str, start_index: usize) -> Result<(Vec<TrackMetadata>, Vec<String>), String> {
    let songs = c.prepared(album)?.songs;
    if songs.is_empty() || songs.len() > QUEUE_TRACKS || start_index >= songs.len() { return Err(INVALID.into()); }
    let uris = songs.iter().map(|song| c.stream(&song.id)).collect::<Result<Vec<_>, _>>()?;
    let account = scope(&c.credentials);
    let tracks = songs.into_iter().map(|song| TrackMetadata {
        title: song.title, artist: song.artist, album: song.album, thumb: None, plex_image: None, uri: String::new(), duration: song.duration,
        media_locator: Some(MediaLocator::Jellyfin { connection_id: c.credentials.connection_id.clone(), song_id: song.id, account_id: Some(account.clone()) }),
    }).collect();
    Ok((tracks, uris))
}
#[tauri::command]
pub(crate) async fn jellyfin_play_album(app: AppHandle, connection_id: String, id: String, start_index: usize, intent: Option<String>) -> Result<(), String> {
    let transactions = app.state::<crate::ConfigTransactionState>();
    let token = crate::admit_or_validate_playback(&app.state::<crate::AudioState>().0, &transactions, intent)?;
    if crate::initial_playback_context(&transactions, Some(&token))?.is_some() { return Err(crate::initial_plex_playback::WAIT.into()); }
    if !api::id(&id) { return Err(INVALID.into()); }
    let c = current(&connection_id)?;
    // The album was read and validated when it was opened: no network wait here.
    let (tracks, uris) = queue(&c, &id, start_index)?;
    let admitted = c.clone();
    let guard: crate::remote::Guard = Arc::new(move || current(&connection_id).is_ok_and(|current| Arc::ptr_eq(&current, &admitted)));
    crate::wait_for_queue_replacement_admission(app.clone(), &token, None, Some(guard)).await?;
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        crate::finish_playback_intent(&app.state::<crate::AudioState>().0, &app.state::<crate::ConfigTransactionState>(), &token, |audio| {
            let current = state().current.lock().map_err(|_| UNAVAILABLE)?;
            if !current.as_ref().is_some_and(|current| Arc::ptr_eq(current, &c) && current.active()) { return Err(CHANGED.into()); }
            audio.play_tracks(tracks, uris, start_index)
        })
    }).await.map_err(|_| UNAVAILABLE.to_string())?
}

/// For the diagnostics: whether a server is connected, its kind and its version. Nothing else.
pub(crate) fn diagnostic() -> Option<(Option<String>, Option<String>)> {
    let status = status().ok()?;
    status.connection_id?;
    Some((status.server_type.map(str::to_owned), status.server_version))
}
