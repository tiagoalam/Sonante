//! The record that continues a queue: from the source of its last track.
use super::*;
use crate::continue_similar::{choose, named, Record};
use std::collections::HashSet;

pub(crate) struct Found { pub(crate) tracks: Vec<audio::TrackMetadata>, pub(crate) album: String, pub(crate) artist: String }

/// Records heard lately, by title; nothing while the history is off.
fn heard(app: &AppHandle) -> HashSet<String> {
    crate::listening_history::recent_events(app, 500).unwrap_or_default().iter().map(|entry| named(&entry.track.album)).collect()
}

fn random() -> u64 { getrandom::u64().unwrap_or_default() }

pub(crate) async fn similar_record(app: AppHandle, last: audio::TrackMetadata, queued: HashSet<String>) -> Result<Option<Found>, String> {
    let Some(locator) = last.media_locator.clone() else { return Ok(None) };
    let heard = heard(&app);
    match locator {
        MediaLocator::Local { .. } => local(app, last, queued, heard).await,
        MediaLocator::Plex { .. } => plex(app, last, queued, heard).await,
        MediaLocator::Navidrome { .. } => server(app, MusicServer::Subsonic, locator, queued, heard).await,
        MediaLocator::Jellyfin { .. } => server(app, MusicServer::Jellyfin, locator, queued, heard).await,
        // A radio or a sender has no record to follow.
        MediaLocator::Radio { .. } | MediaLocator::Upnp { .. } => Ok(None),
    }
}

async fn local(app: AppHandle, last: audio::TrackMetadata, queued: HashSet<String>, heard: HashSet<String>) -> Result<Option<Found>, String> {
    if !music_sources::local() { return Ok(None); }
    let handle = app.clone();
    let albums = tauri::async_runtime::spawn_blocking(move || local_album_snapshot(&handle, handle.state::<MediaState>().inner()))
        .await.map_err(|_| "REMOTE_UNAVAILABLE")??;
    let record = |album: &sqlite_library::LocalBrowserAlbumDto| Record {
        key: album.id.clone(), title: album.title.clone(), genres: album.genres.clone(),
        year: album.year.as_deref().and_then(|year| year.get(..4)?.parse().ok()),
    };
    let same_title = |album: &&sqlite_library::LocalBrowserAlbumDto| named(&album.title) == named(&last.album);
    let seed = albums.iter().filter(same_title).find(|album| named(&album.artist) == named(&last.artist))
        .or_else(|| albums.iter().find(same_title));
    let Some(seed) = seed.map(record) else { return Ok(None) };
    let library: Vec<Record> = albums.iter().filter(|album| remote_local_album_playable(album) && album.track_count <= REMOTE_ALBUM_TRACK_LIMIT)
        .map(record).collect();
    let Some(chosen) = choose(&seed, &[], &library, &queued, &heard, random()) else { return Ok(None) };
    let album = albums.iter().find(|album| album.id == chosen.key).ok_or("REMOTE_UNAVAILABLE")?;
    let tracks = crate::remote_local_album_tracks(app, album.id.clone()).await?;
    Ok(Some(Found { tracks, album: album.title.clone(), artist: album.artist.clone() }))
}

async fn plex(app: AppHandle, last: audio::TrackMetadata, queued: HashSet<String>, heard: HashSet<String>) -> Result<Option<Found>, String> {
    if !music_sources::plex() { return Ok(None); }
    let client = app.state::<PlexState>().0.lock().map_err(|_| "REMOTE_BUSY")?.clone();
    // The library of the last record, found by it.
    for library in client.get_music_libraries().await? {
        let albums = client.get_albums(&library.key, "titleSort:asc").await.map_err(|error| error.message)?.albums;
        let same_title = |album: &&plex::PlexAlbum| named(&album.title) == named(&last.album);
        let Some(seed) = albums.iter().filter(same_title).find(|album| named(&album.artist) == named(&last.artist))
            .or_else(|| albums.iter().find(same_title)) else { continue };
        let record = |album: &plex::PlexAlbum| Record { key: album.rating_key.clone(), title: album.title.clone(), genres: album.genres.clone(), year: album.year };
        let similar = client.similar_keys(&seed.rating_key).await.unwrap_or_default();
        let records: Vec<Record> = albums.iter().map(record).collect();
        let offered: Vec<Record> = records.iter().filter(|record| similar.contains(&record.key)).cloned().collect();
        let Some(chosen) = choose(&record(seed), &offered, &records, &queued, &heard, random()) else { return Ok(None) };
        let album = albums.iter().find(|album| album.rating_key == chosen.key).ok_or("REMOTE_UNAVAILABLE")?;
        let tracks = client.get_album_tracks(&album.rating_key).await?.into_iter().map(|track| audio::TrackMetadata {
            title: clean(&track.title, 512),
            artist: clean(track.artist.as_deref().unwrap_or(&album.artist), 512),
            album: clean(track.album_title.as_deref().unwrap_or(&album.title), 512),
            uri: String::new(), thumb: None, plex_image: track.thumb.or_else(|| album.thumb.clone()),
            duration: (track.duration_ms > 0).then_some(track.duration_ms as f64 / 1000.0),
            media_locator: Some(track.media_locator),
        }).collect();
        return Ok(Some(Found { tracks, album: album.title.clone(), artist: album.artist.clone() }));
    }
    Ok(None)
}

async fn server(app: AppHandle, server: MusicServer, locator: MediaLocator, queued: HashSet<String>, heard: HashSet<String>) -> Result<Option<Found>, String> {
    let Some((connection, account)) = server.context_async(&app).await? else { return Ok(None) };
    let similar = match server {
        MusicServer::Subsonic => {
            let album = navidrome::navidrome_song_navigation(app.clone(), locator).await?.album_id;
            navidrome::similar(&connection, &album).await?
        }
        MusicServer::Jellyfin => {
            let album = jellyfin::jellyfin_song_navigation(app.clone(), locator).await?.album_id;
            jellyfin::similar(&connection, &album).await?
        }
    };
    let Some(chosen) = choose(&similar.seed, &similar.offered, &similar.library, &queued, &heard, random()) else { return Ok(None) };
    let detail = server.detail(&connection, &chosen.key).await?;
    let artist = detail["album"]["artist"].as_str().unwrap_or_default().to_owned();
    let tracks = server.tracks(&connection, &account, &detail)?;
    Ok(Some(Found { tracks, album: chosen.title.clone(), artist }))
}
