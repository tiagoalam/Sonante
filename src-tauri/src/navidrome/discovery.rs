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
        .filter(|v| !v.trim().is_empty() && v.len() <= 2048)
        .map(api::shown)
        .ok_or(PROTOCOL)?;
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
        .filter(|row| api::identified(row) && row["name"].as_str().is_some_and(|name| !name.trim().is_empty()))
        .map(artist)
        .collect::<Result<_, _>>()?;
    let albums = api::albums(rows(value, "album", LIMIT + 1)?)?;
    let songs = rows(value, "song", LIMIT + 1)?
        .iter()
        .filter(|row| api::identified(row))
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
    let albums = api::albums(rows(value, "album", 5000)?)?;
    current(&connection_id)?;
    Ok(ArtistDetail { artist, albums })
}
/// Every artist of the library. An entry without an identity or a name cannot be
/// opened, so it is left out instead of hiding all the others.
fn artist_list(root: &Value) -> Result<Vec<Artist>, String> {
    let index = root.get("artists").filter(|v| v.is_object()).ok_or(PROTOCOL)?;
    let mut list = Vec::new();
    for group in rows(index, "index", 2048)? {
        list.extend(rows(group, "artist", 50_000)?.iter().filter_map(|row| artist(row).ok()));
    }
    if list.len() > 50_000 { return Err(PROTOCOL.into()); }
    Ok(list)
}
pub(super) async fn artists(connection_id: String) -> Result<Vec<Artist>, String> {
    let root = current(&connection_id)?.request("getArtists", &[]).await?;
    current(&connection_id)?;
    artist_list(&root)
}
#[derive(Debug, PartialEq, Serialize)]
pub(crate) struct Genre { name: String, album_count: Option<u32> }
/// Genres with at least one album, as far as the server says.
fn genre_list(root: &Value) -> Result<Vec<Genre>, String> {
    let group = root.get("genres").filter(|v| v.is_object()).ok_or(PROTOCOL)?;
    Ok(rows(group, "genre", 8192)?.iter().filter_map(|row| {
        let name = row["value"].as_str().filter(|name| !name.trim().is_empty() && name.len() <= 128 && !name.chars().any(char::is_control))?;
        let album_count = row["albumCount"].as_u64().filter(|n| *n <= 1_000_000).map(|n| n as u32);
        (album_count != Some(0)).then(|| Genre { name: name.into(), album_count })
    }).collect())
}
pub(super) async fn genres(connection_id: String) -> Result<Vec<Genre>, String> {
    let root = current(&connection_id)?.request("getGenres", &[]).await?;
    current(&connection_id)?;
    genre_list(&root)
}
/// The protocol has no list of years. Each decade, or each year of one decade,
/// is asked for a single album, four questions at a time. Newest first.
pub(super) async fn years(connection_id: String, decade: Option<u32>) -> Result<Vec<u32>, String> {
    let c = current(&connection_id)?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |v| v.as_secs());
    let last = 1970 + (now / 31_556_952) as u32 + 1;
    let found = years_until(&c, decade, last).await?;
    current(&connection_id)?;
    Ok(found)
}
pub(super) async fn years_until(c: &std::sync::Arc<super::Connection>, decade: Option<u32>, last: u32) -> Result<Vec<u32>, String> {
    let (starts, span): (Vec<u32>, u32) = match decade {
        None => ((1900..=last).step_by(10).collect(), 9),
        Some(decade) if decade % 10 == 0 && (1900..=last).contains(&decade) => ((decade..=last.min(decade + 9)).collect(), 0),
        _ => return Err(INVALID.into()),
    };
    let mut found = Vec::new();
    for group in starts.chunks(4) {
        let mut questions = tokio::task::JoinSet::new();
        for &from in group {
            let c = c.clone();
            questions.spawn(async move {
                let params = [("type", "byYear".into()), ("fromYear", from.to_string()), ("toYear", (from + span).to_string()), ("size", "1".into())];
                let root = c.request("getAlbumList2", &params).await?;
                Ok::<_, String>((!super::album_rows(&root, "albumList2")?.0.is_empty()).then_some(from))
            });
        }
        while let Some(answer) = questions.join_next().await {
            found.extend(answer.map_err(|_| super::UNAVAILABLE)??);
        }
    }
    found.sort_unstable_by(|a, b| b.cmp(a));
    Ok(found)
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
    let (suggested, _) = super::album_rows(&random, "albumList2")?;
    let (added, _) = super::album_rows(&newest, "albumList2")?;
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
    fn artists_and_genres_skip_what_cannot_be_opened_and_refuse_another_shape() {
        let root = serde_json::json!({"artists":{"index":[{"name":"A","artist":[{"id":"a","name":"Ana","albumCount":2},{"id":"x","name":""}]},{"name":"B","artist":[{"id":"b","name":"Bia"}]}]}});
        let names: Vec<_> = artist_list(&root).unwrap().into_iter().map(|a| (a.id, a.name, a.album_count)).collect();
        assert_eq!(names, vec![("a".into(), "Ana".into(), Some(2)), ("b".into(), "Bia".into(), None)]);
        assert!(artist_list(&serde_json::json!({"artists":{}})).unwrap().is_empty());
        let genres = serde_json::json!({"genres":{"genre":[{"value":"Samba","albumCount":3},{"value":"Vazio","albumCount":0},{"value":" "},{"value":"Rock"}]}});
        assert_eq!(genre_list(&genres).unwrap(), vec![Genre { name: "Samba".into(), album_count: Some(3) }, Genre { name: "Rock".into(), album_count: None }]);
        for wrong in [serde_json::json!({}), serde_json::json!({"artists":[],"genres":[]})] {
            assert!(artist_list(&wrong).is_err() && genre_list(&wrong).is_err());
        }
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
            SnapshotRows::Albums(api::albums(rows(object,"album",5000)?)?)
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
                let name = value["value"].as_str().ok_or(PROTOCOL)?;
                page.push((name.into(), name.into(), None));
            }
        }
        total += 1;
        Ok(())
    };
    if artists {
        let index = root.get("artists").filter(|v| v.is_object()).ok_or(PROTOCOL)?;
        for group in rows(index, "index", 2048)? {
            for row in rows(group, "artist", 50_000)?.iter()
                .filter(|row| api::identified(row) && row["name"].as_str().is_some_and(|name| !name.trim().is_empty())) { visit(row)?; }
        }
    } else {
        let groups = root.get("genres").filter(|v| v.is_object()).ok_or(PROTOCOL)?;
        for row in rows(groups, "genre", 8192)?.iter().filter(|row| row["value"].as_str()
            .is_some_and(|name| !name.trim().is_empty() && name.len() <= 128 && !name.chars().any(char::is_control))) { visit(row)?; }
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
    let (mut albums, sent) = super::album_rows(&root, "albumList2")?;
    if sent > limit+1 { return Err(PROTOCOL.into()); }
    let end = offset + sent;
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
        if row.get("albumId").is_none_or(Value::is_null) || !api::identified(row) { continue; }
        let id = |key: &str| row[key].as_str().filter(|id| api::id(id)).map(str::to_owned).ok_or(PROTOCOL.to_owned());
        playable.push((id("albumId")?, id("id")?));
    }
    Ok(playable)
}
#[cfg(test)]
mod messy_tags_tests {
    use super::*;

    #[test]
    fn a_control_character_or_a_missing_title_does_not_hide_the_others() {
        let albums = serde_json::json!({"albumList2":{"album":[
            {"id":"a","name":"Line\nbreak","artist":"Tab\there"}, {"id":"b"}, {"name":"No identity"}, {"id":"c","name":"Fine"}]}});
        let (shown, sent) = super::super::album_rows(&albums, "albumList2").unwrap();
        assert_eq!(sent, 4);
        assert_eq!(shown.iter().map(|a| (a.title.as_str(), a.artist.as_str())).collect::<Vec<_>>(),
            [("Line break", "Tab here"), (api::NO_ALBUM_TITLE, ""), ("Fine", "")]);
        let songs = api::songs(&serde_json::json!({"name":"Al\rbum","artist":"A","song":[
            {"id":"1","title":"One\u{0}two","track":1}, {"id":"2","track":2}, {"title":"gone"}, {"id":"bad\nid","title":"gone"}]})).unwrap();
        assert_eq!(songs.iter().map(|s| (s.title.as_str(), s.album.as_str())).collect::<Vec<_>>(),
            [("One two", "Al bum"), (api::NO_SONG_TITLE, "Al bum")]);
        let found = search_results("c", "s".into(), &serde_json::json!({"searchResult3":{
            "artist":[{"id":"x","name":"Ar\ntist"},{"id":"y"},{"name":"gone"}],
            "album":[{"id":"a","name":"A\tB"},{"name":"gone"}],
            "song":[{"id":"1","title":"T\n","album":"Al","artist":"Ar"},{"title":"gone"}]}})).unwrap();
        assert_eq!((found.artists.len(), found.albums.len(), found.songs.len()), (1, 1, 1));
        assert_eq!(found.artists[0].name, "Ar tist");
        // The Remote pages the same lists.
        let (page, total) = category_page(&serde_json::json!({"genres":{"genre":[{"value":"Ro\nck"},{"value":"Jazz"}]}}), false, 0, 50).unwrap();
        assert_eq!((page.len(), total, page[0].0.as_str()), (1, 1, "Jazz"));
        let long = "x".repeat(2049);
        assert!(api::album(&serde_json::json!({"id":"a","name":long})).is_err(), "the size is still limited");
    }
}

/// The record of a queue, what the server offers as similar and what is like it in the
/// library. `getSimilarSongs2` answers by artist, with whatever the server is set up with.
pub(crate) async fn similar(connection_id: &str, album: &str) -> Result<crate::continue_similar::Similar, String> {
    let c = current(connection_id)?;
    let found = similar_on(&c, album).await?;
    current(connection_id)?;
    Ok(found)
}
async fn similar_on(c: &super::Connection, album: &str) -> Result<crate::continue_similar::Similar, String> {
    use crate::continue_similar::{Record, Similar};
    if !api::id(album) { return Err(INVALID.into()); }
    let root = c.request("getAlbum", &[("id", album.to_owned())]).await?;
    let value = &root["album"];
    let record = |row: &Value, id: &str, title: &str| Some(Record {
        key: row[id].as_str().filter(|key| api::id(key))?.to_owned(),
        title: api::shown(row[title].as_str()?),
        genres: row["genre"].as_str().map(api::shown).into_iter().collect(),
        year: row["year"].as_u64().and_then(|year| u32::try_from(year).ok()),
    });
    let seed = record(value, "id", "name").ok_or(PROTOCOL)?;
    let mut offered = Vec::new();
    if let Some(artist) = value["artistId"].as_str().filter(|key| api::id(key)) {
        if let Ok(root) = c.request("getSimilarSongs2", &[("id", artist.to_owned()), ("count", "50".into())]).await {
            for song in root["similarSongs2"]["song"].as_array().into_iter().flatten() {
                if let Some(found) = record(song, "albumId", "album") {
                    if !offered.iter().any(|record: &Record| record.key == found.key) { offered.push(found); }
                }
            }
        }
    }
    let params = if let Some(genre) = seed.genres.first() {
        Some(vec![("type", "byGenre".to_owned()), ("genre", genre.clone())])
    } else {
        seed.year.map(|year| vec![("type", "byYear".to_owned()), ("fromYear", year.saturating_sub(5).to_string()), ("toYear", (year + 5).to_string())])
    };
    let mut library = Vec::new();
    if let Some(mut params) = params {
        params.push(("size", "100".into()));
        let root = c.request("getAlbumList2", &params).await?;
        for row in root["albumList2"]["album"].as_array().into_iter().flatten() {
            let Some(mut found) = record(row, "id", "name") else { continue };
            // Asked by genre: a server that does not repeat it on the row still meant it.
            if !seed.genres.is_empty() { found.genres = seed.genres.clone(); }
            library.push(found);
        }
    }
    Ok(Similar { seed, offered, library })
}
#[cfg(test)]
mod similar_tests {
    use super::*;
    use std::io::{Read, Write};
    #[tokio::test]
    async fn similar_songs_of_the_artist_and_the_same_genre_are_read() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let peer = std::thread::spawn(move || (0..3).map(|_| {
            let (mut socket, _) = listener.accept().unwrap();
            socket.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
            let (mut data, mut byte) = (Vec::new(), [0]);
            while !data.ends_with(b"\r\n\r\n") && socket.read(&mut byte).unwrap_or(0) == 1 { data.push(byte[0]); }
            let line = String::from_utf8(data).unwrap().lines().next().unwrap().to_owned();
            let payload = if line.contains("getSimilarSongs2") {
                r#""similarSongs2":{"song":[{"albumId":"offered","album":"Offered","year":1976},{"albumId":"offered","album":"Offered"}]}"#
            } else if line.contains("getAlbumList2") {
                r#""albumList2":{"album":[{"id":"other","name":"Other","year":1970}]}"#
            } else {
                r#""album":{"id":"seed","name":"Seed","artistId":"artist","genre":"Samba","year":1975}"#
            };
            let body = format!(r#"{{"subsonic-response":{{"status":"ok",{payload}}}}}"#);
            write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            line
        }).collect::<Vec<_>>());
        let connection = super::super::Connection::open(api::Credentials {
            connection_id: "similar".into(), server: format!("http://{address}/"), username: "user".into(), password: "secret".into(),
            auth_method: api::AuthMethod::Password, api_version_index: Default::default(),
        }).unwrap();
        let found = similar_on(&connection, "seed").await.unwrap();
        connection.retire();
        let asked = peer.join().unwrap();
        assert_eq!((found.seed.title.as_str(), found.seed.genres.clone()), ("Seed", vec!["Samba".to_string()]));
        assert_eq!(found.offered.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(), ["offered"]);
        assert_eq!(found.library.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(), ["other"]);
        assert!(asked[1].contains("getSimilarSongs2") && asked[1].contains("id=artist"));
        assert!(asked[2].contains("type=byGenre") && asked[2].contains("genre=Samba"));
    }
}
