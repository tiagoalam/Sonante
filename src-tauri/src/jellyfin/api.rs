//! Jellyfin REST subset (10.9 or newer). Only the configured origin, only the
//! current `Authorization` header, and safe error codes.
use super::{AUTH, CHANGED, DATA_NOT_FOUND, INVALID, NOT_JELLYFIN, OFFLINE, PERMISSION, PROTOCOL, RATE_LIMITED, REDIRECT, SESSION, TLS, UNAVAILABLE, UNSUPPORTED};
use crate::navidrome::api::{Album, Song, SongFile};
use reqwest::{header::AUTHORIZATION, Client, RequestBuilder, Url};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

const TICKS: f64 = 10_000_000.0;
const MIN_VERSION: (u32, u32) = (10, 9);
pub(super) const JSON_LIMIT: usize = 16 * 1024 * 1024;

/// Item, user and server identifiers are always 32 hexadecimal digits.
pub(super) fn id(value: &str) -> bool {
    value.len() == 32 && value.bytes().all(|b| b.is_ascii_hexdigit())
}
/// Jellyfin sends the image version apart from the item. Both travel together,
/// so that a replaced cover is not mistaken for the previous one.
pub(super) fn cover_id(item: &str, tag: Option<&str>) -> Option<String> {
    let tag = tag.filter(|t| !t.is_empty() && t.len() <= 64 && t.bytes().all(|b| b.is_ascii_hexdigit()))?;
    id(item).then(|| format!("{item}.{tag}"))
}
pub(super) fn split_cover(value: &str) -> Option<(&str, &str)> {
    let (item, tag) = value.split_once('.')?;
    (cover_id(item, Some(tag)).as_deref() == Some(value)).then_some((item, tag))
}

/// What is kept on disk. The password is used once, to sign in, and dropped.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Credentials {
    pub connection_id: String,
    pub server: String,
    pub server_id: String,
    pub user_id: String,
    pub username: String,
    pub token: String,
    /// One per installation: signing in again replaces the previous session.
    pub device_id: String,
}
fn word(value: &str, max: usize) -> bool {
    !value.is_empty() && value.len() <= max && value.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
impl Credentials {
    pub fn validate(&self) -> Result<(), String> {
        let valid = word(&self.connection_id, 192) && id(&self.server_id) && id(&self.user_id)
            && word(&self.token, 512) && word(&self.device_id, 128)
            && !self.username.trim().is_empty() && self.username.len() <= 256 && !self.username.chars().any(char::is_control);
        if !valid { return Err(INVALID.into()); }
        server(&self.server).map(|_| ())
    }
    pub fn request(&self, client: &Client, path: &str, params: &[(&str, String)]) -> Result<RequestBuilder, String> {
        let mut url = server(&self.server)?.join(path).map_err(|_| INVALID)?;
        if !params.is_empty() { url.query_pairs_mut().extend_pairs(params.iter().map(|(k, v)| (*k, v.as_str()))); }
        Ok(client.get(url).header(AUTHORIZATION, authorization(&self.device_id, Some(&self.token))))
    }
}
pub(super) fn authorization(device: &str, token: Option<&str>) -> String {
    let mut value = format!("MediaBrowser Client=\"Sonante\", Device=\"Linux\", DeviceId=\"{device}\", Version=\"{}\"", env!("CARGO_PKG_VERSION"));
    if let Some(token) = token { value.push_str(&format!(", Token=\"{token}\"")); }
    value
}
pub(super) fn server(value: &str) -> Result<Url, String> {
    crate::navidrome::api::server(value).map_err(|_| INVALID.into())
}
pub(super) fn transport(error: reqwest::Error) -> String {
    let mut cause: Option<&dyn std::error::Error> = Some(&error);
    while let Some(error) = cause {
        if error.to_string().to_ascii_lowercase().contains("certificate") { return TLS.into(); }
        cause = error.source();
    }
    OFFLINE.into()
}
pub(super) fn http(status: reqwest::StatusCode) -> Result<(), String> {
    Err(match status.as_u16() {
        200..=299 => return Ok(()),
        300..=399 => REDIRECT,
        401 => SESSION,
        403 => PERMISSION,
        404 => DATA_NOT_FOUND,
        429 => RATE_LIMITED,
        _ => UNAVAILABLE,
    }.into())
}
pub(super) async fn bytes(mut response: reqwest::Response, limit: usize) -> Result<Vec<u8>, String> {
    http(response.status())?;
    if response.content_length().is_some_and(|n| n > limit as u64) { return Err(PROTOCOL.into()); }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| UNAVAILABLE)? {
        if bytes.len() + chunk.len() > limit { return Err(PROTOCOL.into()); }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}
async fn json(request: RequestBuilder, limit: usize, timeout: Duration) -> Result<Value, String> {
    let response = request.timeout(timeout).send().await.map_err(transport)?;
    serde_json::from_slice(&bytes(response, limit).await?).map_err(|_| PROTOCOL.into())
}
pub(super) async fn get(client: &Client, c: &Credentials, path: &str, params: &[(&str, String)]) -> Result<Value, String> {
    json(c.request(client, path, params)?, JSON_LIMIT, Duration::from_secs(20)).await
}

pub(super) async fn post(client: &Client, c: &Credentials, path: &str, params: &[(&str, String)]) -> Result<(), String> {
    let mut url = server(&c.server)?.join(path).map_err(|_| INVALID)?;
    url.query_pairs_mut().extend_pairs(params.iter().map(|(k, v)| (*k, v.as_str())));
    let response = client.post(url).header(AUTHORIZATION, authorization(&c.device_id, Some(&c.token)))
        .timeout(Duration::from_secs(15)).send().await.map_err(transport)?;
    http(response.status())
}

pub(super) async fn post_json(client: &Client, c: &Credentials, path: &str, body: &Value) -> Result<(), String> {
    let url = server(&c.server)?.join(path).map_err(|_| INVALID)?;
    let response = client.post(url).header(AUTHORIZATION, authorization(&c.device_id, Some(&c.token)))
        .header(reqwest::header::CONTENT_TYPE, "application/json").body(body.to_string())
        .timeout(Duration::from_secs(15)).send().await.map_err(transport)?;
    http(response.status())
}

/// Confirms that the address answers as a Jellyfin server before any password is sent.
pub(super) async fn identify(client: &Client, base: &Url) -> Result<(String, String), String> {
    let url = base.join("System/Info/Public").map_err(|_| INVALID)?;
    let info = json(client.get(url), 64 * 1024, Duration::from_secs(10)).await.map_err(|error| match error.as_str() {
        DATA_NOT_FOUND | PROTOCOL | SESSION | PERMISSION => NOT_JELLYFIN.into(),
        _ => error,
    })?;
    let (Some(server_id), Some(version)) = (info["Id"].as_str().filter(|v| id(v)), info["Version"].as_str().filter(|v| v.len() <= 64)) else {
        return Err(NOT_JELLYFIN.into());
    };
    let mut parts = version.split('.').map(|part| part.parse::<u32>().ok());
    let (Some(Some(major)), Some(Some(minor))) = (parts.next(), parts.next()) else { return Err(NOT_JELLYFIN.into()); };
    if (major, minor) < MIN_VERSION { return Err(UNSUPPORTED.into()); }
    Ok((server_id.to_owned(), version.to_owned()))
}
pub(super) struct Login { pub user_id: String, pub username: String, pub token: String }
pub(super) async fn login(client: &Client, base: &Url, device: &str, username: &str, password: &str) -> Result<Login, String> {
    let url = base.join("Users/AuthenticateByName").map_err(|_| INVALID)?;
    let request = client.post(url).header(AUTHORIZATION, authorization(device, None))
        .json(&serde_json::json!({"Username": username, "Pw": password}));
    let value = json(request, 1024 * 1024, Duration::from_secs(15)).await
        .map_err(|error| if error == SESSION { AUTH.into() } else { error })?;
    let user_id = value["User"]["Id"].as_str().filter(|v| id(v)).ok_or(PROTOCOL)?;
    let token = value["AccessToken"].as_str().filter(|v| word(v, 512)).ok_or(PROTOCOL)?;
    let username = value["User"]["Name"].as_str().filter(|v| !v.trim().is_empty() && v.len() <= 2048 && !v.chars().any(char::is_control)).ok_or(PROTOCOL)?.to_owned();
    Ok(Login { user_id: user_id.into(), username, token: token.into() })
}
/// Ends this session on the server. The local copy is already gone by then.
pub(super) async fn logout(client: &Client, c: &Credentials) -> Result<(), String> {
    let url = server(&c.server)?.join("Sessions/Logout").map_err(|_| INVALID)?;
    let response = client.post(url).header(AUTHORIZATION, authorization(&c.device_id, Some(&c.token)))
        .timeout(Duration::from_secs(4)).send().await.map_err(transport)?;
    http(response.status())
}

/// A text of the server as it is shown: a control character is a space. The size is limited.
fn text(value: Option<&Value>) -> Result<String, String> {
    let value = value.and_then(Value::as_str).unwrap_or("");
    if value.len() > 2048 { return Err(PROTOCOL.into()); }
    Ok(crate::navidrome::api::shown(value))
}
fn title(value: Option<&Value>, absent: &str) -> Result<String, String> {
    let title = text(value)?;
    Ok(if title.trim().is_empty() { absent.to_owned() } else { title })
}
/// Whether an item can be opened. One that cannot is left out of its list; the others stay.
pub(super) fn identified(value: &Value) -> bool {
    value["Id"].as_str().is_some_and(id)
}
/// The albums of a list that have an identity. A list with entries and not one identity is
/// an unusable answer, not an empty library.
pub(super) fn albums(rows: &[Value]) -> Result<Vec<Album>, String> {
    let albums = rows.iter().filter(|row| identified(row)).map(album).collect::<Result<Vec<_>, String>>()?;
    if albums.is_empty() && !rows.is_empty() { return Err(PROTOCOL.into()); }
    Ok(albums)
}
fn people(value: &Value, key: &str) -> Result<String, String> {
    let Some(rows) = value[key].as_array() else { return Ok(String::new()); };
    let names = rows.iter().take(32).map(|row| text(Some(row.get("Name").unwrap_or(row)))).collect::<Result<Vec<_>, _>>()?;
    let mut joined = names.into_iter().filter(|name| !name.trim().is_empty()).collect::<Vec<_>>().join(", ");
    if joined.len() > 2048 { let mut end = 2048; while !joined.is_char_boundary(end) { end -= 1; } joined.truncate(end); }
    Ok(joined)
}
fn first_id(value: &Value, key: &str) -> Option<String> {
    value[key].as_array()?.iter().find_map(|row| row["Id"].as_str().filter(|v| id(v)).map(str::to_owned))
}
/// Album artist first; albums without one show the artists of their tracks.
pub(super) fn album_artist_id(value: &Value) -> Option<String> {
    first_id(value, "AlbumArtists").or_else(|| first_id(value, "ArtistItems"))
}
/// `Items` of a page and the total declared by the server.
pub(super) fn page(value: &Value, max: usize) -> Result<(&[Value], usize), String> {
    let rows = value["Items"].as_array().filter(|rows| rows.len() <= max).ok_or(PROTOCOL)?;
    let total = value["TotalRecordCount"].as_u64().filter(|n| *n <= 10_000_000).ok_or(PROTOCOL)?;
    Ok((rows, total as usize))
}
pub(super) fn album(value: &Value) -> Result<Album, String> {
    let album_id = value["Id"].as_str().filter(|v| id(v)).ok_or(PROTOCOL)?;
    if value["Type"].as_str() != Some("MusicAlbum") { return Err(PROTOCOL.into()); }
    let mut artist = people(value, "AlbumArtists")?;
    if artist.is_empty() { artist = people(value, "ArtistItems")?; }
    Ok(Album {
        id: album_id.into(),
        title: title(value.get("Name"), crate::navidrome::api::NO_ALBUM_TITLE)?,
        artist,
        artist_id: album_artist_id(value),
        year: value["ProductionYear"].as_u64().filter(|n| (1..=9999).contains(n)).map(|n| n as u32),
        cover_id: cover_id(album_id, value["ImageTags"]["Primary"].as_str()),
        // `ChildCount` also counts the pictures kept beside the tracks.
        // `ChildCount` also counts pictures. This one is right, but the server
        // sends it only while user data is on, which is its default.
        song_count: value["RecursiveItemCount"].as_u64().filter(|n| *n <= 100_000).map(|n| n as u32),
    })
}
pub(super) fn song(value: &Value) -> Result<Song, String> {
    let song_id = value["Id"].as_str().filter(|v| id(v)).ok_or(PROTOCOL)?;
    if value["Type"].as_str() != Some("Audio") { return Err(PROTOCOL.into()); }
    let mut artist = people(value, "Artists")?;
    if artist.is_empty() { artist = people(value, "AlbumArtists")?; }
    Ok(Song {
        starred: false,
        id: song_id.into(),
        title: title(value.get("Name"), crate::navidrome::api::NO_SONG_TITLE)?,
        artist,
        album: text(value.get("Album"))?,
        duration: seconds(value),
        disc: value["ParentIndexNumber"].as_u64().filter(|n| *n < 1000).unwrap_or(1).max(1) as u32,
        track: value["IndexNumber"].as_u64().filter(|n| *n < 100_000).unwrap_or(0) as u32,
    })
}
/// Disc and track order. Tracks without a number go last, as the server listed them.
pub(super) fn songs(rows: &[Value]) -> Result<Vec<Song>, String> {
    let mut songs = rows.iter().filter(|row| identified(row)).map(song).collect::<Result<Vec<_>, _>>()?;
    songs.sort_by_key(|song| (song.disc, if song.track == 0 { u32::MAX } else { song.track }));
    Ok(songs)
}
fn seconds(value: &Value) -> Option<f64> {
    value["RunTimeTicks"].as_f64().map(|ticks| ticks / TICKS).filter(|v| v.is_finite() && *v > 0.0 && *v <= 86_400.0)
}
/// The cover of the track's album, or its own when the album has none.
pub(super) fn song_cover(value: &Value) -> Option<String> {
    value["AlbumId"].as_str().and_then(|album| cover_id(album, value["AlbumPrimaryImageTag"].as_str()))
        .or_else(|| value["Id"].as_str().and_then(|own| cover_id(own, value["ImageTags"]["Primary"].as_str())))
}
/// What the server declares about the original file. Its path is never returned.
pub(super) fn song_file(value: &Value) -> SongFile {
    let source = &value["MediaSources"][0];
    let audio = source["MediaStreams"].as_array().and_then(|rows| rows.iter().find(|row| row["Type"] == "Audio")).unwrap_or(&Value::Null);
    let number = |value: &Value, limit: u64| value.as_u64().filter(|n| *n > 0 && *n <= limit);
    // DSD is reported in bytes: 352800 with "8 bits" is DSD64, 2.8224 MHz.
    let dsd = audio["Codec"].as_str().is_some_and(|codec| codec.starts_with("dsd_"));
    let rate = number(&audio["SampleRate"], 12_500_000).map(|n| n as u32);
    SongFile {
        container: source["Container"].as_str().filter(|v| word(v, 64)).map(str::to_ascii_uppercase),
        content_type: None,
        sample_rate: if dsd { rate.map(|n| n * 8) } else { rate },
        bit_depth: if dsd { None } else { number(&audio["BitDepth"], 64).map(|n| n as u32) },
        channels: number(&audio["Channels"], 64).map(|n| n as u32),
        bitrate_kbps: number(&audio["BitRate"], 1_000_000_000).or_else(|| number(&source["Bitrate"], 1_000_000_000)).map(|n| ((n + 500) / 1000) as u32).filter(|n| *n > 0),
        size: number(&source["Size"], 9_007_199_254_740_991),
        duration: seconds(value),
    }
}
pub(super) fn still(active: bool) -> Result<(), String> { if active { Ok(()) } else { Err(CHANGED.into()) } }
