//! Durable account/track references. No token, address or session enters the stores.
use super::{api, scope, state, Connection, CHANGED, INVALID, PROTOCOL, UNAVAILABLE};
use crate::audio::{MediaLocator, TrackMetadata};
use serde::Serialize;
use std::sync::Arc;

pub(crate) use crate::navidrome::valid_account;

pub(super) fn connection_for_account(id: &str) -> Result<Arc<Connection>, String> {
    if !valid_account(id) { return Err(CHANGED.into()); }
    state().current.lock().map_err(|_| UNAVAILABLE)?.as_ref()
        .filter(|c| c.active() && scope(&c.credentials) == id).cloned().ok_or(CHANGED.into())
}
pub(crate) fn storage_locator(locator: &MediaLocator) -> Option<MediaLocator> {
    let MediaLocator::Jellyfin { account_id: Some(account_id), song_id, .. } = locator else { return None; };
    (valid_account(account_id) && api::id(song_id)).then(|| MediaLocator::Jellyfin {
        account_id: Some(account_id.clone()), song_id: song_id.clone(), connection_id: String::new(),
    })
}
pub(super) fn bound(c: &Connection, locator: &MediaLocator) -> Result<MediaLocator, String> {
    let MediaLocator::Jellyfin { account_id: Some(account_id), song_id, .. } = locator else { return Err(INVALID.into()); };
    if !c.active() || !api::id(song_id) || *account_id != scope(&c.credentials) { return Err(CHANGED.into()); }
    Ok(MediaLocator::Jellyfin { connection_id: c.credentials.connection_id.clone(), account_id: Some(account_id.clone()), song_id: song_id.clone() })
}
/// Points saved tracks at the live connection. Either all of them change or none.
pub(crate) fn bind_tracks(tracks: &mut [TrackMetadata]) -> Result<(), String> {
    if !tracks.iter().any(|t| matches!(t.media_locator, Some(MediaLocator::Jellyfin { .. }))) { return Ok(()); }
    let c = state().current.lock().map_err(|_| UNAVAILABLE)?.as_ref().filter(|c| c.active()).cloned().ok_or(CHANGED)?;
    let values = tracks.iter().map(|track| match &track.media_locator {
        Some(locator @ MediaLocator::Jellyfin { .. }) => bound(&c, locator).map(Some),
        other => Ok(other.clone()),
    }).collect::<Result<Vec<_>, String>>()?;
    for (track, value) in tracks.iter_mut().zip(values) { track.media_locator = value; }
    Ok(())
}
/// Holds the connection through the queue effect, so that a reconnect cannot
/// swap the local address in the middle. Called after taking Audio.
pub(crate) fn with_bound_tracks<T>(tracks: Vec<TrackMetadata>, work: impl FnOnce(Vec<TrackMetadata>) -> Result<T, String>) -> Result<T, String> {
    if !tracks.iter().any(|t| matches!(t.media_locator, Some(MediaLocator::Jellyfin { .. }))) { return work(tracks); }
    let guard = state().current.lock().map_err(|_| UNAVAILABLE)?;
    let c = guard.as_ref().filter(|c| c.active()).ok_or(CHANGED)?;
    for track in &tracks {
        if let Some(locator @ MediaLocator::Jellyfin { connection_id, .. }) = &track.media_locator {
            if *connection_id != c.credentials.connection_id { return Err(CHANGED.into()); }
            bound(c, locator)?;
        }
    }
    let result = work(tracks);
    drop(guard);
    result
}
async fn song(locator: &MediaLocator) -> Result<(Arc<Connection>, serde_json::Value), String> {
    let MediaLocator::Jellyfin { account_id: Some(account_id), song_id, .. } = locator else { return Err(INVALID.into()); };
    let c = connection_for_account(account_id)?;
    let value = c.song(song_id).await?;
    Ok((c, value))
}
pub(crate) async fn resolve_saved(locator: &MediaLocator) -> Result<(String, MediaLocator), String> {
    let (c, value) = song(locator).await?;
    Ok((c.stream(value["Id"].as_str().ok_or(PROTOCOL)?)?, bound(&c, locator)?))
}
/// Refuses a saved list or session of another server or person.
pub(crate) fn account(id: &str) -> Result<(), String> { connection_for_account(id).map(|_| ()) }
pub(crate) async fn smart_favorites(id: &str) -> Result<Vec<String>, String> {
    let c = connection_for_account(id)?;
    let own = id.to_owned();
    let result = tauri::async_runtime::spawn_blocking(move || super::favorites::read(&super::path().with_file_name(super::FAVORITES), &own))
        .await.map_err(|_| UNAVAILABLE)?.map_err(super::favorite_error)?;
    api::still(c.active())?;
    Ok(result.into_iter().map(|album| album.id).collect())
}
pub(crate) async fn available(locator: &MediaLocator) -> Result<bool, String> { song(locator).await.map(|_| true) }

#[derive(Serialize)]
pub(crate) struct SongNavigation { pub(crate) account_id: String, pub(crate) album_id: String }
pub(super) async fn song_navigation(app: tauri::AppHandle, locator: MediaLocator) -> Result<SongNavigation, String> {
    super::jellyfin_status(app).await?;
    let (c, value) = song(&locator).await?;
    let album_id = value["AlbumId"].as_str().filter(|v| api::id(v)).ok_or(PROTOCOL)?.to_string();
    api::still(c.active())?;
    Ok(SongNavigation { account_id: scope(&c.credentials), album_id })
}
