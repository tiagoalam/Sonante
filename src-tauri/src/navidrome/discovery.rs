//! Bounded server queries. Discovery never reads the full catalog or changes playback.
use super::{api, current, Album, INVALID, PROTOCOL};
use serde::Serialize;
use serde_json::Value;
const LIMIT: usize = 20;
#[derive(Clone, Serialize)]
pub(crate) struct Artist {
    id: String,
    name: String,
    album_count: Option<u32>,
}
#[derive(Clone, Serialize)]
pub(crate) struct SearchSong {
    #[serde(flatten)]
    song: api::Song,
    album_id: Option<String>,
}
#[derive(Serialize)]
pub(crate) struct SearchResults {
    connection_id: String,
    account_id: String,
    artists: Vec<Artist>,
    albums: Vec<Album>,
    songs: Vec<SearchSong>,
}
fn rows<'a>(value: &'a Value, key: &str, max: usize) -> Result<&'a [Value], String> {
    match value.get(key) {
        None => Ok(&[]),
        Some(Value::Array(v)) if v.len() <= max => Ok(v),
        _ => Err(PROTOCOL.into()),
    }
}
fn artist(value: &Value) -> Result<Artist, String> {
    let id = value["id"]
        .as_str()
        .filter(|v| api::id(v))
        .ok_or(PROTOCOL)?
        .to_owned();
    let name = value["name"]
        .as_str()
        .filter(|v| !v.trim().is_empty() && v.len() <= 2048 && !v.chars().any(char::is_control))
        .ok_or(PROTOCOL)?
        .to_owned();
    Ok(Artist {
        id,
        name,
        album_count: value["albumCount"]
            .as_u64()
            .filter(|n| *n <= 100_000)
            .map(|n| n as u32),
    })
}
fn search_results(
    connection_id: &str,
    account_id: String,
    root: &Value,
) -> Result<SearchResults, String> {
    let value = root
        .get("searchResult3")
        .filter(|v| v.is_object())
        .ok_or(PROTOCOL)?;
    let artists = rows(value, "artist", LIMIT + 1)?
        .iter()
        .map(artist)
        .collect::<Result<_, _>>()?;
    let albums = rows(value, "album", LIMIT + 1)?
        .iter()
        .map(api::album)
        .collect::<Result<_, _>>()?;
    let songs = rows(value, "song", LIMIT + 1)?
        .iter()
        .map(|v| {
            let song = api::songs(
                &serde_json::json!({"name":v["album"],"artist":v["artist"],"song":[v]}),
            )?
            .into_iter()
            .next()
            .ok_or(PROTOCOL)?;
            let album_id = match v.get("albumId") {
                None | Some(Value::Null) => None,
                Some(Value::String(id)) if api::id(id) => Some(id.clone()),
                _ => return Err(PROTOCOL.into()),
            };
            Ok(SearchSong { song, album_id })
        })
        .collect::<Result<_, String>>()?;
    Ok(SearchResults {
        connection_id: connection_id.to_owned(),
        account_id,
        artists,
        albums,
        songs,
    })
}
pub(super) async fn search(connection_id: String, query: String) -> Result<SearchResults, String> {
    let query = query.trim();
    if !(2..=160).contains(&query.chars().count()) || query.chars().any(char::is_control) {
        return Err(INVALID.into());
    }
    let c = current(&connection_id)?;
    let root = c
        .request(
            "search3",
            &[
                ("query", query.into()),
                ("artistCount", (LIMIT + 1).to_string()),
                ("albumCount", (LIMIT + 1).to_string()),
                ("songCount", (LIMIT + 1).to_string()),
            ],
        )
        .await?;
    current(&connection_id)?;
    search_results(
        &connection_id,
        super::favorites::scope(&c.credentials),
        &root,
    )
}
#[derive(Serialize)]
pub(crate) struct ArtistDetail {
    artist: Artist,
    albums: Vec<Album>,
}
pub(super) async fn artist_detail(
    connection_id: String,
    id: String,
) -> Result<ArtistDetail, String> {
    if !api::id(&id) {
        return Err(INVALID.into());
    }
    let c = current(&connection_id)?;
    let root = c.request("getArtist", &[("id", id.clone())]).await?;
    let value = root
        .get("artist")
        .filter(|v| v["id"].as_str() == Some(&id))
        .ok_or(PROTOCOL)?;
    let artist = artist(value)?;
    let albums = rows(value, "album", 5000)?
        .iter()
        .map(api::album)
        .collect::<Result<_, _>>()?;
    current(&connection_id)?;
    Ok(ArtistDetail { artist, albums })
}
#[derive(Serialize)]
pub(crate) struct Explore {
    suggested: Vec<Album>,
    added: Vec<Album>,
}
pub(super) async fn explore(connection_id: String) -> Result<Explore, String> {
    let c = current(&connection_id)?;
    let random_params = [("type", "random".into()), ("size", "18".into())];
    let newest_params = [("type", "newest".into()), ("size", "18".into())];
    let (random, newest) = tokio::try_join!(
        c.request("getAlbumList2", &random_params),
        c.request("getAlbumList2", &newest_params)
    )?;
    let suggested = super::album_rows(&random, "albumList2")?;
    let added = super::album_rows(&newest, "albumList2")?;
    if suggested.len() > 18 || added.len() > 18 {
        return Err(PROTOCOL.into());
    }
    current(&connection_id)?;
    Ok(Explore { suggested, added })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn remote_starred_page_counts_only_album_addressable_children() {
        let root=serde_json::json!({"starred2":{"song":[{"id":"stream"},{"albumId":"real","id":"first"},{"albumId":null,"id":"other"},{"albumId":"real","id":"second"}]}});
        let playable = starred_ids(&root).unwrap();
        assert_eq!(window(&playable,1,8).unwrap(),(vec![("real".into(),"second".into())],2));
        assert!(window(&playable,3,8).is_err());
    }
    #[test]
    fn remote_navidrome_metadata_rejects_literal_and_escaped_secrets() {
        for field in ["artist","title","genre","name","album"] {
            for secret in ["private-key", "%70rivate-key"] {
                let wire = serde_json::json!([{field:format!("prefix {secret}")}]);
                assert!(crate::remote::validate_provider_text(&wire, &["private-key"]).is_err());
            }
        }
    }
    #[test]
    fn remote_category_pages_count_across_index_groups_and_keep_native_identity() {
        let root = serde_json::json!({"artists":{"index":[{"artist":[{"id":"a","name":"Two"},{"id":"b","name":"Same"}]},
            {"artist":[{"id":"c","name":"Same","albumCount":4}]}]}});
        let (artists, total) = category_page(&root, true, 1, 2).unwrap();
        assert_eq!(total,3);
        assert_eq!(artists,vec![("b".into(),"Same".into(),None),("c".into(),"Same".into(),Some(4))]);
        let genres = serde_json::json!({"genres":{"genre":[{"value":"Samba"},{"value":"Rock"}]}});
        assert_eq!(category_page(&genres, false, 2, 2).unwrap(),(vec![],2));
        assert!(category_page(&root,false,0,2).is_err());
    }
    #[test]
    fn search_payload_preserves_album_identity_and_contains_no_authenticated_urls() {
        let root = serde_json::json!({"searchResult3":{"artist":[{"id":"artist","name":"Artist","albumCount":1}],"album":[{"id":"album","name":"Album","artist":"Artist","songCount":1}],"song":[{"id":"song","title":"Track","artist":"Artist","album":"Album","albumId":"album","duration":120,"streamUrl":"https://private.invalid/?password=secret"}]}});
        let parsed = search_results("fixture-session", "a".repeat(64), &root).unwrap();
        assert_eq!(parsed.songs[0].song.album, "Album");
        assert_eq!(parsed.songs[0].album_id.as_deref(), Some("album"));
        assert_eq!(parsed.songs[0].song.duration, Some(120.));
        let safe = serde_json::to_string(&parsed).unwrap();
        for secret in ["password", "streamUrl", "https://private.invalid"] {
            assert!(!safe.contains(secret));
        }
        let mut invalid = root.clone();
        invalid["searchResult3"]["song"][0]["albumId"] = serde_json::json!("folder/β?edition=2");
        let opaque = search_results("fixture-session", "a".repeat(64), &invalid).unwrap();
        assert_eq!(opaque.songs[0].album_id.as_deref(), Some("folder/β?edition=2"));
        invalid = root.clone();
        invalid["searchResult3"]["artist"] =
            serde_json::json!(vec![serde_json::json!({"id":"artist","name":"Artist"}); 22]);
        assert!(search_results("fixture-session", "a".repeat(64), &invalid).is_err());
        assert!(search_results(
            "fixture-session",
            "a".repeat(64),
            &serde_json::json!({"searchResult3":[]})
        )
        .is_err());
    }
    #[test]
    fn discovery_parsers_bound_results_and_validate_artist_identity() {
        assert_eq!(
            artist(&serde_json::json!({"id":"artist/β?edition=2","name":"Artist"}))
                .unwrap()
                .id,
            "artist/β?edition=2"
        );
        assert!(artist(&serde_json::json!({"id":"bad\0id","name":"Artist"})).is_err());
        assert!(artist(&serde_json::json!({"id":"artist","name":""})).is_err());
        assert_eq!(
            artist(&serde_json::json!({"id":"artist","name":"Artist","albumCount":4}))
                .unwrap()
                .album_count,
            Some(4)
        );
        assert!(rows(&serde_json::json!({"album":[{},{}]}), "album", 1).is_err());
        assert!(rows(&serde_json::json!({"album":{}}), "album", 18).is_err());
        assert!(rows(&serde_json::json!({}), "album", 18)
            .unwrap()
            .is_empty());
    }
}

#[derive(Clone, Serialize)]
enum SnapshotRows {
    Categories(Vec<(String,String,Option<u32>)>),
    Albums(Vec<Album>),
    Starred(Vec<(String,String)>),
}
struct SnapshotEntry {
    connection: std::sync::Weak<super::Connection>,
    key: String,
    created: std::time::Instant,
    rows: std::sync::Arc<SnapshotRows>,
}
fn snapshots() -> &'static tokio::sync::Mutex<std::collections::VecDeque<SnapshotEntry>> {
    static CACHE: std::sync::OnceLock<tokio::sync::Mutex<std::collections::VecDeque<SnapshotEntry>>> = std::sync::OnceLock::new();
    CACHE.get_or_init(Default::default)
}
pub(super) async fn invalidate_stars(c: &std::sync::Arc<super::Connection>) {
    let owner = std::sync::Arc::downgrade(c);
    snapshots().lock().await.retain(|entry| !(entry.key == "getStarred2" && entry.connection.ptr_eq(&owner)));
}
async fn snapshot(connection_id: &str, endpoint: &'static str, artist_id: Option<&str>, offset: usize)
    -> Result<std::sync::Arc<SnapshotRows>, String> {
    let c = current(connection_id)?;
    let owner = std::sync::Arc::downgrade(&c);
    let key = artist_id.map_or_else(||endpoint.to_owned(), |id| format!("artist:{id}"));
    let mut cache = snapshots().lock().await;
    cache.retain(|entry| entry.connection.strong_count() > 0 && entry.created.elapsed() < std::time::Duration::from_secs(45));
    if let Some(entry) = cache.iter().find(|entry| entry.key == key && entry.connection.ptr_eq(&owner)) {
        if !c.active() { return Err(super::CHANGED.into()); }
        return Ok(entry.rows.clone());
    }
    // Restart paging after expiration or eviction. Reusing an offset in a new
    // provider snapshot could silently skip or repeat a changed record.
    if offset != 0 { return Err(super::CHANGED.into()); }
    let params: Vec<_> = artist_id.into_iter().map(|id| ("id",id.to_owned())).collect();
    let root = c.request(endpoint, &params).await?;
    let rows = match endpoint {
        "getArtists" | "getGenres" => SnapshotRows::Categories(category_page(&root, endpoint == "getArtists",0,50_000)?.0),
        "getStarred2" => SnapshotRows::Starred(starred_ids(&root)?),
        "getArtist" => {
            let object = root.get("artist").filter(|a| a["id"].as_str() == artist_id).ok_or(PROTOCOL)?;
            SnapshotRows::Albums(rows(object,"album",5000)?.iter().map(api::album).collect::<Result<_,_>>()?)
        }
        _ => return Err(INVALID.into()),
    };
    let wire = super::remote_data(connection_id, &rows)?;
    if serde_json::to_vec(&wire).map_err(|_| PROTOCOL)?.len() > 1024 * 1024 { return Err(PROTOCOL.into()); }
    if cache.len() >= 6 { cache.pop_front(); }
    let rows = std::sync::Arc::new(rows);
    cache.push_back(SnapshotEntry {connection:owner,key,created:std::time::Instant::now(),rows:rows.clone()});
    Ok(rows)
}
fn window<T: Clone>(rows: &[T], offset:usize, limit:usize) -> Result<(Vec<T>,usize),String> {
    if offset > rows.len() { return Err(super::CHANGED.into()); }
    Ok((rows[offset..rows.len().min(offset+limit)].to_vec(),rows.len()))
}

pub(crate) async fn remote_categories(connection_id: &str, artists: bool, offset: usize, limit: usize)
    -> Result<(Vec<(String, String, Option<u32>)>, usize), String> {
    if offset >= 100_000 || !(1..=50).contains(&limit) { return Err(INVALID.into()); }
    let cached = snapshot(connection_id, if artists {"getArtists"} else {"getGenres"}, None, offset).await?;
    let SnapshotRows::Categories(values) = cached.as_ref() else {return Err(PROTOCOL.into());};
    window(values,offset,limit)
}

fn category_page(root: &Value, artists: bool, offset: usize, limit: usize)
    -> Result<(Vec<(String, String, Option<u32>)>, usize), String> {
    // Neither Subsonic index endpoint supports pagination. The shared reader
    // caps the response at 2 MiB. Only one page is retained by the bridge.
    let mut total = 0;
    let mut page = Vec::new();
    let mut visit = |value: &Value| -> Result<(), String> {
        if total >= 50_000 { return Err(PROTOCOL.into()); }
        if (offset..offset + limit).contains(&total) {
            if artists {
                let item = artist(value)?;
                page.push((item.id, item.name, item.album_count));
            } else {
                let name = value["value"].as_str().filter(|name| !name.trim().is_empty() && name.len() <= 128 && !name.chars().any(char::is_control)).ok_or(PROTOCOL)?;
                page.push((name.into(), name.into(), None));
            }
        }
        total += 1;
        Ok(())
    };
    if artists {
        let index = root.get("artists").filter(|v| v.is_object()).ok_or(PROTOCOL)?;
        for group in rows(index, "index", 2048)? {
            for row in rows(group, "artist", 50_000)? { visit(row)?; }
        }
    } else {
        let groups = root.get("genres").filter(|v| v.is_object()).ok_or(PROTOCOL)?;
        for row in rows(groups, "genre", 8192)? { visit(row)?; }
    }
    Ok((page, total))
}

pub(crate) async fn remote_filtered_albums(connection_id: &str, id: &str, artists: bool, offset: usize, limit: usize)
    -> Result<(Vec<Album>, usize), String> {
    if !api::id(id) || offset >= 100_000 || !(1..=50).contains(&limit) { return Err(INVALID.into()); }
    if artists {
        let cached = snapshot(connection_id,"getArtist",Some(id),offset).await?;
        let SnapshotRows::Albums(values) = cached.as_ref() else {return Err(PROTOCOL.into());};
        return window(values,offset,limit);
    }
    let c = current(connection_id)?;
    let params = [("type", "byGenre".into()), ("genre", id.to_owned()), ("offset", offset.to_string()), ("size", (limit+1).to_string())];
    let root = c.request("getAlbumList2", &params).await?;
    current(connection_id)?;
    let mut albums = super::album_rows(&root, "albumList2")?;
    if albums.len() > limit+1 { return Err(PROTOCOL.into()); }
    let end = offset + albums.len();
    albums.truncate(limit);
    Ok((albums, end))
}

pub(crate) async fn remote_starred(connection_id: &str, offset: usize, limit: usize) -> Result<(Vec<(String, String)>, usize), String> {
    if offset >= 100_000 || limit != 8 { return Err(INVALID.into()); }
    let cached = snapshot(connection_id, "getStarred2",None,offset).await?;
    let SnapshotRows::Starred(values) = cached.as_ref() else {return Err(PROTOCOL.into());};
    window(values,offset,limit)
}
fn starred_ids(root: &Value) -> Result<Vec<(String,String)>,String> {
    let starred = root.get("starred2").filter(|v| v.is_object()).ok_or(PROTOCOL)?;
    let mut playable = Vec::new();
    for row in rows(starred, "song", 50_000)? {
        if row.get("albumId").is_none_or(Value::is_null) { continue; }
        let id = |key: &str| row[key].as_str().filter(|id| api::id(id)).map(str::to_owned).ok_or(PROTOCOL.to_owned());
        playable.push((id("albumId")?, id("id")?));
    }
    Ok(playable)
}
