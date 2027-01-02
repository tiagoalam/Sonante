//! Artists, years, genres, search and Explore. Each reads one bounded page, or
//! one page per music library, and never changes playback.
use super::{api, current, Album, Connection, CHANGED, INVALID, PROTOCOL};
use crate::navidrome::api::Song;
use serde::Serialize;
use serde_json::Value;
use std::{collections::BTreeMap, time::{Duration, Instant}};

const LIMIT: usize = 21;
const LIST: usize = 1000;
const LIST_MAX: usize = 100_000;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct Artist { pub(super) id: String, pub(super) name: String, pub(super) album_count: Option<u32> }
#[derive(Clone, Serialize)]
pub(crate) struct SearchSong { #[serde(flatten)] pub(super) song: Song, pub(super) album_id: Option<String> }
#[derive(Serialize)]
pub(crate) struct SearchResults {
    connection_id: String, account_id: String,
    pub(super) artists: Vec<Artist>, pub(super) albums: Vec<Album>, pub(super) songs: Vec<SearchSong>,
}
#[derive(Serialize)]
pub(crate) struct ArtistDetail { pub(super) artist: Artist, pub(super) albums: Vec<Album> }
#[derive(Debug, PartialEq, Serialize)]
pub(crate) struct Genre { pub(super) name: String, pub(super) album_count: Option<u32> }
#[derive(Serialize)]
pub(crate) struct Explore { pub(super) suggested: Vec<Album>, pub(super) added: Vec<Album> }

fn name(value: &Value, max: usize) -> Option<String> {
    value["Name"].as_str().filter(|v| !v.trim().is_empty() && v.len() <= max && !v.chars().any(char::is_control)).map(str::to_owned)
}
fn count(value: &Value) -> Option<u32> { value["AlbumCount"].as_u64().filter(|n| *n <= 1_000_000).map(|n| n as u32) }
/// An entry without an identity or a name cannot be opened, so it is left out
/// instead of hiding all the others.
fn artist(value: &Value) -> Option<Artist> {
    Some(Artist { id: value["Id"].as_str().filter(|v| api::id(v))?.to_owned(), name: value["Name"].as_str().filter(|v| !v.trim().is_empty() && v.len() <= 2048).map(crate::navidrome::api::shown)?, album_count: count(value) })
}
fn user(c: &Connection) -> (&'static str, String) { ("userId", c.credentials.user_id.clone()) }

/// Reads a whole list, page by page.
async fn all(c: &Connection, path: &str, params: &[(&str, String)]) -> Result<Vec<Value>, String> {
    let mut rows = Vec::new();
    loop {
        let mut params = params.to_vec();
        params.extend([("startIndex", rows.len().to_string()), ("limit", LIST.to_string())]);
        let value = c.request(path, &params).await?;
        let added = value["Items"].as_array().filter(|rows| rows.len() <= LIST).ok_or(PROTOCOL)?;
        rows.extend(added.iter().cloned());
        if added.len() < LIST { return Ok(rows); }
        if rows.len() >= LIST_MAX { return Err(PROTOCOL.into()); }
    }
}
/// Genres are only listed inside a library, so the music ones are asked first.
async fn music_libraries(c: &Connection) -> Result<Vec<String>, String> {
    let value = c.request("UserViews", &[user(c)]).await?;
    let (rows, _) = api::page(&value, 1000)?;
    Ok(rows.iter().filter(|row| row["CollectionType"] == "music")
        .filter_map(|row| row["Id"].as_str().filter(|v| api::id(v)).map(str::to_owned)).collect())
}
pub(super) async fn artists(connection_id: String) -> Result<Vec<Artist>, String> {
    let c = current(&connection_id)?;
    let params = [user(&c), ("fields", "ItemCounts".into()), ("enableImages", "false".into()), ("enableUserData", "false".into()), ("sortBy", "SortName".into())];
    let rows = all(&c, "Artists/AlbumArtists", &params).await?;
    current(&connection_id)?;
    Ok(rows.iter().filter_map(artist).collect())
}
pub(super) async fn genres(connection_id: String) -> Result<Vec<Genre>, String> {
    let c = current(&connection_id)?;
    let mut found = BTreeMap::<String, Option<u32>>::new();
    for library in music_libraries(&c).await? {
        let params = [user(&c), ("parentId", library), ("includeItemTypes", "MusicAlbum".into()), ("fields", "ItemCounts".into()), ("enableImages", "false".into())];
        for row in all(&c, "Genres", &params).await? {
            // The name is what filters the albums; `|` separates names there.
            let Some(name) = name(&row, 128).filter(|name| !name.contains('|')) else { continue };
            let total = count(&row);
            found.entry(name).and_modify(|old| *old = old.zip(total).map(|(a, b)| a.saturating_add(b))).or_insert(total);
        }
    }
    current(&connection_id)?;
    Ok(found.into_iter().filter(|(_, count)| *count != Some(0)).map(|(name, album_count)| Genre { name, album_count }).collect())
}
/// Decades with albums, or the years of one decade. Newest first.
pub(super) async fn years(connection_id: String, decade: Option<u32>) -> Result<Vec<u32>, String> {
    if decade.is_some_and(|decade| decade % 10 != 0 || decade > 9990) { return Err(INVALID.into()); }
    let c = current(&connection_id)?;
    let params = [user(&c), ("includeItemTypes", "MusicAlbum".into()), ("recursive", "true".into()), ("enableImages", "false".into()), ("enableUserData", "false".into())];
    let rows = all(&c, "Years", &params).await?;
    current(&connection_id)?;
    let mut years: Vec<u32> = rows.iter().filter_map(|row| row["Name"].as_str()?.parse().ok()).filter(|year| (1..=9999).contains(year))
        .filter_map(|year| match decade { None => Some(year - year % 10), Some(decade) => (year - year % 10 == decade).then_some(year) }).collect();
    years.sort_unstable_by(|a, b| b.cmp(a));
    years.dedup();
    Ok(years)
}
/// Every album of the signed-in person, with what the rules of a smart playlist look at.
fn smart_album(row: &Value) -> Result<crate::smart_playlists::Album, String> {
    let album = api::album(row)?;
    let mut genres: Vec<String> = row["Genres"].as_array().into_iter().flatten().take(64).filter_map(|v| v.as_str().map(str::to_owned)).collect();
    if genres.iter().any(|v| v.len() > 256) { return Err(PROTOCOL.into()); }
    genres = genres.iter().map(|genre| crate::navidrome::api::shown(genre)).collect();
    genres.sort();
    genres.dedup();
    // The server writes fractions of a second; only UTC is taken.
    let created = row["DateCreated"].as_str().filter(|v| v.ends_with('Z')).and_then(|v| v.get(..19)).map(|v| format!("{v}Z"));
    Ok(crate::smart_playlists::Album { id: album.id.clone(), title: album.title, artist: album.artist, genres, year: album.year,
        added_at: crate::smart_playlists::local_added(created.as_deref()), favorite_key: album.id, image: None })
}
async fn every_album(c: &Connection, fields: &str) -> Result<Vec<Value>, String> {
    let params = [user(c), ("includeItemTypes", "MusicAlbum".into()), ("recursive", "true".into()), ("fields", fields.to_owned()),
        ("sortBy", "SortName".into())];
    // User data stays on: without it the server leaves the number of tracks out.
    all(c, "Items", &params).await
}
pub(crate) async fn smart_catalog(account_id: &str) -> Result<Vec<crate::smart_playlists::Album>, String> {
    let c = super::library::connection_for_account(account_id)?;
    let rows = every_album(&c, "Genres,DateCreated").await?;
    api::still(c.active())?;
    rows.iter().filter(|row| api::identified(row)).map(smart_album).collect()
}
pub(super) async fn edition_catalog(connection_id: &str, account_id: &str) -> Result<Vec<Album>, String> {
    let c = current(connection_id)?;
    if super::scope(&c.credentials) != account_id { return Err(CHANGED.into()); }
    let rows = every_album(&c, "RecursiveItemCount").await?;
    current(connection_id)?;
    api::albums(&rows)
}
/// Titles and sizes of one album, for Compare versions. The path the server also
/// sends is not read.
pub(crate) async fn edition_profile(connection_id: &str, account_id: &str, id: &str) -> Result<Option<crate::album_file_sizes::Profile>, String> {
    let c = current(connection_id)?;
    if super::scope(&c.credentials) != account_id || !api::id(id) { return Err(CHANGED.into()); }
    let params = [user(&c), ("parentId", id.to_owned()), ("includeItemTypes", "Audio".into()), ("recursive", "true".into()), ("fields", "MediaSources".into()),
        ("enableUserData", "false".into()), ("limit", super::ALBUM_TRACKS.to_string()), ("sortBy", "ParentIndexNumber,IndexNumber,SortName".into())];
    let value = c.request("Items", &params).await?;
    current(connection_id)?;
    let (rows, total) = api::page(&value, super::ALBUM_TRACKS)?;
    Ok((total == rows.len()).then(|| crate::album_file_sizes::jellyfin_profile(rows)).flatten())
}
fn albums(value: &Value, max: usize) -> Result<Vec<Album>, String> { api::albums(api::page(value, max)?.0) }

pub(super) async fn search(connection_id: String, query: String) -> Result<SearchResults, String> {
    let query = query.trim();
    if !(2..=160).contains(&query.chars().count()) || query.chars().any(char::is_control) { return Err(INVALID.into()); }
    let c = current(&connection_id)?;
    let params = |kind: &str| [user(&c), ("searchTerm", query.to_owned()), ("includeItemTypes", kind.to_owned()), ("recursive", "true".into()),
        ("limit", LIMIT.to_string()), ("fields", "RecursiveItemCount".into())];
    let (by_artist, by_album, by_song) = (params("MusicArtist"), params("MusicAlbum"), params("Audio"));
    let (artists, found, songs) = tokio::try_join!(c.request("Items", &by_artist), c.request("Items", &by_album), c.request("Items", &by_song))?;
    let songs = api::page(&songs, LIMIT)?.0.iter()
        .filter(|row| api::identified(row))
        .map(|row| Ok(SearchSong { song: api::song(row)?, album_id: row["AlbumId"].as_str().filter(|v| api::id(v)).map(str::to_owned) }))
        .collect::<Result<_, String>>()?;
    current(&connection_id)?;
    Ok(SearchResults {
        account_id: super::scope(&c.credentials),
        artists: api::page(&artists, LIMIT)?.0.iter().filter_map(artist).collect(),
        albums: albums(&found, LIMIT)?,
        songs, connection_id,
    })
}
/// Every album the person takes part in, the same set the search leads to.
fn artist_albums(c: &Connection, id: &str) -> Vec<(&'static str, String)> {
    vec![user(c), ("artistIds", id.to_owned()), ("includeItemTypes", "MusicAlbum".into()), ("recursive", "true".into()),
        ("fields", "RecursiveItemCount".into()), ("sortBy", "ProductionYear,SortName".into()), ("sortOrder", "Descending,Ascending".into())]
}
pub(super) async fn artist_detail(connection_id: String, id: String) -> Result<ArtistDetail, String> {
    if !api::id(&id) { return Err(INVALID.into()); }
    let c = current(&connection_id)?;
    let item = c.item(&id).await?;
    if item["Type"] != "MusicArtist" { return Err(PROTOCOL.into()); }
    let mut artist = artist(&item).ok_or(PROTOCOL)?;
    let albums = api::albums(&all(&c, "Items", &artist_albums(&c, &id)).await?)?;
    current(&connection_id)?;
    artist.album_count = Some(albums.len() as u32);
    Ok(ArtistDetail { artist, albums })
}
/// One page of the artists or genres, for the Remote. The list is read once: the
/// server's own pages count entries without a name, which are not shown.
pub(crate) async fn remote_categories(connection_id: &str, artists: bool, offset: usize, limit: usize) -> Result<(Vec<super::Category>, usize), String> {
    const FRESH: Duration = Duration::from_secs(45);
    const PAGING: Duration = Duration::from_secs(600);
    if offset >= LIST_MAX || !(1..=50).contains(&limit) { return Err(INVALID.into()); }
    let c = current(connection_id)?;
    let mut lists = c.lists.lock().await;
    let slot = &mut lists[usize::from(artists)];
    let known = slot.as_ref().filter(|(read, _)| read.elapsed() < if offset == 0 { FRESH } else { PAGING }).map(|(_, rows)| rows.clone());
    let rows = match known {
        Some(rows) => rows,
        None => {
            let rows: Vec<super::Category> = if artists {
                self::artists(connection_id.into()).await?.into_iter().map(|artist| (artist.id, artist.name, artist.album_count)).collect()
            } else {
                genres(connection_id.into()).await?.into_iter().map(|genre| (genre.name.clone(), genre.name, genre.album_count)).collect()
            };
            let rows = std::sync::Arc::new(rows);
            *slot = Some((Instant::now(), rows.clone()));
            rows
        }
    };
    drop(lists);
    current(connection_id)?;
    Ok((rows.iter().skip(offset).take(limit).cloned().collect(), rows.len()))
}
/// One page of the same albums, in the same order, as `artist_detail`.
pub(crate) async fn remote_artist_albums(connection_id: &str, id: &str, offset: usize, limit: usize) -> Result<(Vec<Album>, usize), String> {
    if !api::id(id) || offset >= LIST_MAX || !(1..=50).contains(&limit) { return Err(INVALID.into()); }
    let c = current(connection_id)?;
    let mut params = artist_albums(&c, id);
    params.extend([("startIndex", offset.to_string()), ("limit", limit.to_string())]);
    let value = c.request("Items", &params).await?;
    current(connection_id)?;
    let (rows, total) = api::page(&value, limit)?;
    Ok((api::albums(rows)?, total))
}
pub(super) async fn explore(connection_id: String) -> Result<Explore, String> {
    let c = current(&connection_id)?;
    let params = |sort: &str, order: &str| [user(&c), ("includeItemTypes", "MusicAlbum".into()), ("recursive", "true".into()), ("limit", "18".into()),
        ("fields", "RecursiveItemCount".into()), ("sortBy", sort.to_owned()), ("sortOrder", order.to_owned())];
    let (random, newest) = (params("Random", "Ascending"), params("DateCreated,SortName", "Descending,Ascending"));
    let (suggested, added) = tokio::try_join!(c.request("Items", &random), c.request("Items", &newest))?;
    current(&connection_id)?;
    Ok(Explore { suggested: albums(&suggested, 18)?, added: albums(&added, 18)? })
}
/// The record of a queue, what Jellyfin offers as similar (`GET /Albums/{itemId}/Similar`)
/// and what is like it in the library.
pub(crate) async fn similar(connection_id: &str, album: &str) -> Result<crate::continue_similar::Similar, String> {
    let c = current(connection_id)?;
    let found = similar_on(&c, album).await?;
    current(connection_id)?;
    Ok(found)
}
async fn similar_on(c: &Connection, album: &str) -> Result<crate::continue_similar::Similar, String> {
    use crate::continue_similar::{Record, Similar};
    if !api::id(album) { return Err(INVALID.into()); }
    let value = c.request(&format!("Items/{album}"), &[user(c)]).await?;
    let record = |row: &Value| Some(Record {
        key: row["Id"].as_str().filter(|key| api::id(key))?.to_owned(),
        title: crate::navidrome::api::shown(row["Name"].as_str()?),
        genres: row["Genres"].as_array().into_iter().flatten().filter_map(Value::as_str).take(16).map(crate::navidrome::api::shown).collect(),
        year: row["ProductionYear"].as_u64().and_then(|year| u32::try_from(year).ok()),
    });
    let records = |root: &Value| root["Items"].as_array().into_iter().flatten().filter_map(record).collect::<Vec<_>>();
    let seed = record(&value).ok_or(PROTOCOL)?;
    let offered = c.request(&format!("Albums/{album}/Similar"), &[user(c), ("limit", "24".into()), ("fields", "Genres".into())])
        .await.map(|root| records(&root)).unwrap_or_default();
    let filter = if let Some(genre) = seed.genres.first() {
        Some(("genres", genre.clone()))
    } else {
        seed.year.map(|year| ("years", (year.saturating_sub(5)..=year + 5).map(|year| year.to_string()).collect::<Vec<_>>().join(",")))
    };
    let mut library = Vec::new();
    if let Some(filter) = filter {
        let params = [user(c), ("includeItemTypes", "MusicAlbum".into()), ("recursive", "true".into()), ("limit", "100".into()),
            ("fields", "Genres".into()), ("sortBy", "Random".into()), filter];
        library = records(&c.request("Items", &params).await?);
    }
    Ok(Similar { seed, offered, library })
}
#[cfg(test)]
mod messy_tags_tests {
    use super::*;

    #[test]
    fn a_control_character_or_a_missing_title_does_not_hide_the_others() {
        let rows = [serde_json::json!({"Id":"0123456789abcdef0123456789abcde0","Type":"MusicAlbum","Name":"Line\nbreak","AlbumArtists":[{"Name":"Tab\there"}],"Genres":["Ro\nck"]}),
            serde_json::json!({"Id":"0123456789abcdef0123456789abcde1","Type":"MusicAlbum"}), serde_json::json!({"Type":"MusicAlbum","Name":"No identity"})];
        let shown = api::albums(&rows).unwrap();
        assert_eq!(shown.iter().map(|a| (a.title.as_str(), a.artist.as_str())).collect::<Vec<_>>(),
            [("Line break", "Tab here"), (crate::navidrome::api::NO_ALBUM_TITLE, "")]);
        assert_eq!(smart_album(&rows[0]).unwrap().genres, ["Ro ck"]);
        let songs = api::songs(&[serde_json::json!({"Id":"0123456789abcdef0123456789abcde4","Type":"Audio","Name":"One\u{0}two","Album":"Al\rbum"}),
            serde_json::json!({"Id":"0123456789abcdef0123456789abcde5","Type":"Audio"}), serde_json::json!({"Type":"Audio","Name":"gone"})]).unwrap();
        assert_eq!(songs.iter().map(|s| (s.title.as_str(), s.album.as_str())).collect::<Vec<_>>(),
            [("One two", "Al bum"), (crate::navidrome::api::NO_SONG_TITLE, "")]);
        assert_eq!(artist(&serde_json::json!({"Id":"0123456789abcdef0123456789abcde3","Name":"Ar\ntist"})).unwrap().name, "Ar tist");
        assert!(artist(&serde_json::json!({"Id":"0123456789abcdef0123456789abcde2"})).is_none());
        assert!(api::album(&serde_json::json!({"Id":"0123456789abcdef0123456789abcde0","Type":"MusicAlbum","Name":"x".repeat(2049)})).is_err(), "the size is still limited");
    }
}
#[cfg(test)]
mod similar_tests {
    use super::super::tests::{json, fail, Active, Server};
    #[tokio::test]
    async fn the_servers_own_similar_records_and_the_same_genre_are_read() {
        let (seed, offered, other) = ("1".repeat(32), "2".repeat(32), "3".repeat(32));
        let row = |id: &str, name: &str| serde_json::json!({"Id": id, "Name": name, "Genres": ["Samba"], "ProductionYear": 1975});
        let (first, second, third) = (row(&seed, "Seed"), row(&offered, "Offered"), row(&other, "Other"));
        let server = Server::start(move |r| match r.path.strip_prefix("/jelly/").unwrap() {
            p if p.starts_with("Albums/") && p.ends_with("/Similar") => json(serde_json::json!({"Items": [second.clone()]})),
            p if p.starts_with("Items/") => json(first.clone()),
            "Items" => { assert_eq!(r.query.get("genres").map(String::as_str), Some("Samba")); json(serde_json::json!({"Items": [third.clone()]})) }
            _ => fail(404),
        });
        let _active = Active::session(&server).await;
        let found = super::similar("session", &seed).await.unwrap();
        assert_eq!((found.seed.title.as_str(), found.seed.year), ("Seed", Some(1975)));
        assert_eq!(found.offered.iter().map(|r| r.key.clone()).collect::<Vec<_>>(), [offered]);
        assert_eq!(found.library.iter().map(|r| r.key.clone()).collect::<Vec<_>>(), [other]);
        assert!(server.seen().iter().any(|line| line.contains(&format!("Albums/{seed}/Similar"))));
    }
}
