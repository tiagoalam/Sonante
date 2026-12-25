use super::*;
use serde_json::{json, Value};

pub(super) type Categories = Vec<(String, String, Option<u32>)>;

/// Room for every artist of a large library (about 200 bytes each).
const ARTIST_INDEX_LIMIT: usize = 65_536;
/// As many genres as the servers' lists are read up to.
const GENRE_LIMIT: usize = 8192;

#[derive(Default)]
pub(super) struct CategoryIndex(Mutex<HashMap<String, String>>);

impl CategoryIndex {
    fn key(scope: &str, kind: &str, value: &str) -> String {
        remote::digest(
            &serde_json::to_vec(&("remote-category-v1", scope, kind, value)).unwrap_or_default(),
        )
    }

    pub(super) fn remember(&self, scope: &str, kind: &str, id: &str, label: &str) -> Result<String, String> {
        // Legacy genre rows are strings. Bind their exact displayed label to
        // the native key; artists use native identity even for duplicate names.
        let value = if kind == "genre" { label } else { id };
        let key = Self::key(scope, kind, value);
        let mut map = self.0.lock().map_err(|_| "REMOTE_BUSY")?;
        if map.len() >= ARTIST_INDEX_LIMIT && !map.contains_key(&key) {
            if let Some(old) = map.keys().next().cloned() {
                map.remove(&old);
            }
        }
        map.insert(key.clone(), id.to_owned());
        Ok(key)
    }

    pub(super) fn resolve(&self, scope: &str, kind: &str, selection: &str) -> Result<String, String> {
        let key = if kind == "genre" {
            Self::key(scope, kind, selection)
        } else {
            selection.to_owned()
        };
        let map = self.0.lock().map_err(|_| "REMOTE_BUSY")?;
        let id = map.get(&key).ok_or("REMOTE_CHANGED")?;
        if kind == "artist" && Self::key(scope, kind, id) != key {
            return Err("REMOTE_CHANGED".into());
        }
        Ok(id.clone())
    }

    pub(super) fn resolve_local_artist(
        &self,
        selection: &str,
        requested_source: Option<&str>,
    ) -> Result<(String, String), String> {
        let id = self.0.lock().map_err(|_| "REMOTE_BUSY")?
            .get(selection).cloned().ok_or("REMOTE_CHANGED")?;
        let (source, normalized) = id.split_once('|').ok_or("REMOTE_CHANGED")?;
        if !source.starts_with("sqlite-") || normalized.is_empty()
            || requested_source.is_some_and(|requested| requested != source)
            || Self::key(source, "artist", &id) != selection
        {
            return Err("REMOTE_CHANGED".into());
        }
        Ok((source.to_owned(), normalized.to_owned()))
    }
}

/// Same identity as the main app (`normalizeLocalNavigationText`): trim, canonical
/// decomposition, drop combining marks, lowercase. "Antônio" and "Antonio" are one artist.
/// Credits joined by "/" are separated only by `local_credits`, never here.
pub(crate) fn local_artist_identity(name: &str) -> String {
    use icu_normalizer::DecomposingNormalizerBorrowed;
    let decomposed = DecomposingNormalizerBorrowed::new_nfd().normalize(name.trim());
    decomposed.chars().filter(|c| !matches!(*c as u32,
        0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F)).collect::<String>().to_lowercase()
}

/// The provider's own id of a genre. What was listed is only kept while Sonante is open and for one connection,
/// but the phone keeps its page: a genre that is not known any more is looked for in the provider's list again.
pub(super) async fn genre_id<F: std::future::Future<Output = Result<(Categories, usize), String>>>(
    media: &MediaState, scope: &str, name: &str, read: impl Fn(usize) -> F,
) -> Result<String, String> {
    if let Ok(id) = media.categories.resolve(scope, "genre", name) { return Ok(id); }
    let mut offset = 0;
    while offset < GENRE_LIMIT {
        let (rows, total) = read(offset).await?;
        offset += rows.len();
        // The page trims the name before it asks.
        if let Some((id, _, _)) = rows.iter().find(|(_, label, _)| label.trim() == name.trim()) {
            media.categories.remember(scope, "genre", id, name)?;
            return Ok(id.clone());
        }
        if rows.is_empty() || offset >= total { break; }
    }
    Err("REMOTE_CHANGED".into())
}

pub(super) fn artist_hit(
    media: &MediaState,
    scope: &str,
    id: &str,
    name: &str,
    count: Option<u32>,
) -> Result<Value, String> {
    Ok(
        json!({"id":remember_artist(media, scope, id, name)?, "name":clean(name,256), "albumCount":count}),
    )
}

pub(super) fn remember_artist(media: &MediaState, scope: &str, id: &str, name: &str) -> Result<String, String> {
    let key = media.categories.remember(scope, "artist", id, name)?;
    let mut refs = media.artist_refs.lock().map_err(|_| "REMOTE_BUSY")?;
    if refs.len() >= ARTIST_INDEX_LIMIT && !refs.contains_key(&key) {
        if let Some(old) = refs.keys().next().cloned() { refs.remove(&old); }
    }
    refs.insert(key.clone(), (scope.to_owned(), id.to_owned()));
    Ok(key)
}

/// Local artists of the given albums, one row per source and artist identity.
pub(super) fn local_artist_page(
    media: &MediaState,
    albums: &[&crate::sqlite_library::LocalBrowserAlbumDto],
    offset: usize,
    limit: usize,
) -> Result<(Vec<Value>, usize), String> {
    let mut artists = std::collections::BTreeMap::<(String, String), (usize, usize, String)>::new();
    for album in albums {
        let Some(source) = album.source_id.as_ref() else { continue; };
        let mut album_artists = std::collections::HashSet::new();
        for name in crate::local_credits::listed(album) {
            let normalized = local_artist_identity(name);
            if normalized.is_empty() || !album_artists.insert(normalized.clone()) { continue; }
            let entry = artists.entry((source.clone(), normalized)).or_insert_with(|| (0, 0, name.to_owned()));
            entry.0 = entry.0.saturating_add(album.track_count);
            entry.1 = entry.1.saturating_add(1);
            if name > entry.2.as_str() { entry.2 = name.to_owned(); }
        }
    }
    let total = artists.len();
    // Only the rows sent to the Remote are registered: registering the whole library
    // pushed earlier rows out of the index and they could no longer be opened.
    let items = artists.into_iter().skip(offset).take(limit).map(|((source, normalized), (track_count, album_count, name))| {
        let hit = artist_hit(media, &source, &format!("{source}|{normalized}"), &name, Some(album_count as u32))?;
        Ok(json!({"id":hit["id"],"name":hit["name"],"trackCount":track_count,"albumCount":album_count}))
    }).collect::<Result<Vec<_>, String>>()?;
    Ok((items, total))
}

fn categories(
    media: &MediaState,
    scope: &str,
    artist: bool,
    page: (Categories, usize),
    offset: usize,
    limit: usize,
) -> Result<Value, String> {
    let (rows, total) = page;
    let items = rows
        .into_iter()
        .map(|(id, name, count)| {
            if artist {
                artist_hit(media, scope, &id, &name, count)
            } else {
                media.categories.remember(scope, "genre", &id, &name)?;
                Ok(json!(name))
            }
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(json!({"items":items, "offset":offset, "limit":limit, "total":total}))
}

pub(super) fn plex_album_page(
    media: &MediaState,
    client: &plex::PlexClient,
    server_id: &str,
    section_id: &str,
    source: &str,
    offset: usize,
    limit: usize,
    artist: Option<&str>,
    genre: Option<&str>,
    sort: Option<&str>,
) -> Result<super::RemotePage<super::RemoteLibraryAlbum>, String> {
    let server_sort = super::album_sort::plex_server_sort(sort.unwrap_or("album_asc"));
    if artist.is_some() && genre.is_some() {
        return Err("REMOTE_INVALID".into());
    }
    let filter = artist
        .map(|value| ("artist", value))
        .or_else(|| genre.map(|value| ("genre", value)));
    let page = if let Some((kind, value)) = filter {
        let id = if kind == "genre" {
            tauri::async_runtime::block_on(genre_id(media, source, value, |offset| client.remote_categories(server_id, section_id, false, offset, limit)))?
        } else { media.categories.resolve(source, kind, value)? };
        tauri::async_runtime::block_on(client.remote_filtered_albums(
            server_id,
            section_id,
            kind == "artist",
            &id,
            offset,
            limit,
            server_sort,
        ))?
    } else {
        tauri::async_runtime::block_on(client.get_albums_page(section_id, offset, limit, server_sort))?
    };
    client.validate_remote_metadata(server_id, &page.albums)?;
    let items = page
        .albums
        .iter()
        .map(|album| super::remember_plex_album(media, album))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(super::RemotePage {
        items,
        total: page.total,
        offset,
        limit,
    })
}

/// One request for the albums, artists or genres of a provider. It does not need
/// the app, so the tests walk the same path as the phone.
pub(super) struct Browse<'a> {
    listing: Option<bool>,
    pub(super) offset: usize,
    pub(super) limit: usize,
    artist: Option<&'a str>,
    genre: Option<&'a str>,
    sort: Option<&'a str>,
}
pub(super) enum Browsed { Categories(Value), Albums(RemotePage<RemoteLibraryAlbum>) }

impl<'a> Browse<'a> {
    pub(super) fn new(endpoint: &str, offset: usize, limit: usize, artist: Option<&'a str>, genre: Option<&'a str>, sort: Option<&'a str>) -> Result<Self, String> {
        let listing = match endpoint {
            "/api/v1/library/albums" => None,
            "/api/v1/library/artists" => Some(true),
            "/api/v1/library/genres" => Some(false),
            _ => return Err("REMOTE_INVALID".into()),
        };
        if artist.is_some() && genre.is_some() { return Err("REMOTE_INVALID".into()); }
        Ok(Self { listing, offset, limit, artist, genre, sort })
    }
    pub(super) fn server(&self, media: &MediaState, server: MusicServer, connection: &str, account: &str) -> Result<Browsed, String> {
        let (offset, limit) = (self.offset, self.limit);
        if let Some(artists) = self.listing {
            let page = tauri::async_runtime::block_on(server.categories(connection, artists, offset, limit))?;
            return categories(media, connection, artists, page, offset, limit).map(Browsed::Categories);
        }
        let filter = self.artist.map(|v| ("artist", v)).or_else(|| self.genre.map(|v| ("genre", v)));
        let (items, total) = tauri::async_runtime::block_on(server.album_page(media, connection, account, offset, limit, self.sort, filter))?;
        Ok(Browsed::Albums(RemotePage { items, total, offset, limit }))
    }
    pub(super) fn plex(&self, media: &MediaState, client: &plex::PlexClient, section: &PlexSourceRef, source: &str) -> Result<Browsed, String> {
        let (offset, limit) = (self.offset, self.limit);
        if let Some(artists) = self.listing {
            let page = tauri::async_runtime::block_on(client.remote_categories(&section.server_id, &section.section_id, artists, offset, limit))?;
            return categories(media, source, artists, page, offset, limit).map(Browsed::Categories);
        }
        plex_album_page(media, client, &section.server_id, &section.section_id, source, offset, limit, self.artist, self.genre, self.sort).map(Browsed::Albums)
    }
}

impl Adapter {
    pub(super) fn provider_browse(&self, source: &str, browse: &Browse, current: &Guard) -> Result<Value, String> {
        let media = self.0.state::<MediaState>();
        let browsed = if let Some(server) = MusicServer::from_source(source) {
            let (connection, account) = server.context(&self.0)?.ok_or("REMOTE_SOURCE_DISABLED")?;
            browse.server(&media, server, &connection, &account)?
        } else {
            let (client, section) = plex_source(&self.0, &media, source)?;
            browse.plex(&media, &client, &section, source)?
        };
        match browsed {
            Browsed::Categories(value) => Ok(value),
            Browsed::Albums(mut page) => {
                if !current() { return Err("REMOTE_CHANGED".into()); }
                mark_remote_favorites(&self.0, &media, &mut page.items);
                Ok(json!(page))
            }
        }
    }

    pub(super) fn explore_added(&self, source: &str, current: &Guard) -> Result<Value, String> {
        let media = self.0.state::<MediaState>();
        let mut pending = false;
        if !music_sources::plex() { media.plex_recent.forget(); }
        let mut added = if (source == "local" || source.starts_with("sqlite-")) && music_sources::local() {
            let albums = local_album_snapshot(&self.0, &media)?;
            let mut recent = albums
                .iter()
                .filter(|album| source == "local" || album.source_id.as_deref() == Some(source))
                .filter_map(|album| {
                    Some((
                        crate::smart_playlists::local_added(album.added_at.as_deref())?,
                        album,
                    ))
                })
                .collect::<Vec<_>>();
            recent.sort_unstable_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.id.cmp(&b.1.id)));
            recent
                .into_iter()
                .take(18)
                .map(|(_, album)| project_album(&media, album))
                .collect::<Result<Vec<_>, _>>()?
        } else if source == "plex" && music_sources::plex() {
            let client = self.0.state::<PlexState>().0.lock().map_err(|_| "REMOTE_BUSY")?.clone();
            let (Some(server), Some(owner)) = (client.selected_server_id(), client.owner_mark()) else {
                media.plex_recent.forget();
                return Err("REMOTE_UNAVAILABLE".into());
            };
            let answer = media.plex_recent.read(&owner, std::sync::Arc::new(PlexLibraries { client, server }), 18,
                plex_recent::Times::default())?;
            pending = answer.pending;
            answer.albums.iter().map(|album| remember_plex_album(&media, album)).collect::<Result<Vec<_>, _>>()?
        } else if source.starts_with("plex-") {
            let (client, section) = plex_source(&self.0, &media, source)?;
            let recent = tauri::async_runtime::block_on(client.get_discover_recent(
                &section.server_id,
                &section.section_id,
                "en",
                20,
            ))?;
            recent
                .items
                .iter()
                .filter(|item| item.kind == "album" && item.added_at.is_some())
                .filter_map(|item| item.album.as_ref())
                .take(18)
                .map(|album| remember_plex_album(&media, album))
                .collect::<Result<Vec<_>, _>>()?
        } else {
            return Err("REMOTE_SOURCE_DISABLED".into());
        };
        if !current() {
            return Err("REMOTE_CHANGED".into());
        }
        mark_remote_favorites(&self.0, &media, &mut added);
        Ok(json!({"suggested":[],"added":added,"pending":pending}))
    }
}

struct PlexLibraries { client: plex::PlexClient, server: String }

impl plex_recent::Libraries<plex::PlexAlbum> for PlexLibraries {
    fn libraries(&self) -> plex_recent::Reading<Vec<String>> {
        let client = self.client.clone();
        Box::pin(async move {
            client.get_music_libraries().await.map(|list| list.into_iter().map(|library| library.key).collect()).map_err(|_| ())
        })
    }
    fn recent(&self, library: String) -> plex_recent::Reading<Vec<(u64, plex::PlexAlbum)>> {
        let (client, server) = (self.client.clone(), self.server.clone());
        Box::pin(async move {
            let recent = client.get_discover_recent(&server, &library, "en", 20).await.map_err(|_| ())?;
            Ok(recent.items.into_iter().filter(|item| item.kind == "album")
                .filter_map(|item| Some((item.added_at?, item.album?))).collect())
        })
    }
}

pub(super) fn newest<T>(mut dated: Vec<(u64, T)>, limit: usize) -> Vec<T> {
    // Stable: equal dates keep the order the server gave.
    dated.sort_by(|a, b| b.0.cmp(&a.0));
    dated.into_iter().take(limit).map(|(_, value)| value).collect()
}

pub(super) fn signal_path(snapshot: &MpdStatusSnapshot) -> Option<Value> {
    if snapshot.health != MpdHealth::Available {
        return None;
    }
    let playback = snapshot
        .playback
        .as_ref()
        .filter(|p| p.snapshot_consistent && p.playback_error.is_none() && p.state == "play")?;
    let mut stages = serde_json::Map::new();
    if !playback.audio_format.trim().is_empty() {
        stages.insert(
            "inputFormat".into(),
            json!(clean(&playback.audio_format, 100)),
        );
    }
    if let Some(transport) = playback
        .processing
        .as_ref()
        .and_then(|p| p.transport.as_ref())
    {
        stages.insert("transport".into(), json!(transport));
    }
    if let Some(route) = snapshot
        .audio_route
        .as_ref()
        .filter(|p| p.operation == audio_route::RouteOperationState::Stable)
        .and_then(|p| p.route.as_ref())
        .filter(|r| r.state == audio_route::AudioRouteState::Confirmed)
        .and_then(|r| r.confirmed.as_ref())
    {
        stages.insert("confirmedAccess".into(), json!(route.access));
        stages.insert(
            "confirmedDestination".into(),
            json!(match route.destination {
                audio_route::AudioDestination::SystemDefault => "system_default",
                _ => "device",
            }),
        );
    }
    if snapshot
        .shared_dsp
        .as_ref()
        .is_some_and(|dsp| dsp.verified && dsp.in_path == Some(true))
    {
        stages.insert("equalizer".into(), json!(true));
    }
    if let Some(alsa_observation::Observation::Observed {
        format,
        rate,
        channels,
        ..
    }) = &snapshot.output_observation
    {
        stages.insert(
            "output".into(),
            json!({"format":clean(format,32),"rate":rate,"channels":channels}),
        );
    }
    (!stages.is_empty()).then_some(Value::Object(stages))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn albums_of_several_libraries_are_ordered_by_date_together() {
        let merged = newest(vec![(30, "a30"), (10, "a10"), (40, "b40"), (20, "b20"), (30, "b30")], 4);
        assert_eq!(merged, ["b40", "a30", "b30", "b20"]);
    }

    #[test]
    fn every_listed_local_artist_can_still_be_opened_after_paging_a_large_library() {
        // Simulated layer: synthetic album rows and the in-memory Remote index; no catalog or server.
        let media = MediaState::default();
        let albums = (0..6000).map(|i| {
            let mut album = crate::remote_bridge::tests::private_album_fixture();
            album.id = format!("sqlite:1:{i}");
            album.artist_names = vec![format!("Artist {i:05}")];
            album.source_id = Some("sqlite-1".into());
            album.track_count = 1;
            album
        }).collect::<Vec<_>>();
        let albums = albums.iter().collect::<Vec<_>>();
        let mut shown = Vec::new();
        for offset in (0..6000).step_by(36) {
            let (items, total) = local_artist_page(&media, &albums, offset, 36).unwrap();
            assert_eq!(total, 6000);
            shown.extend(items.into_iter().map(|item| item["id"].as_str().unwrap().to_owned()));
        }
        let lost = shown.iter().filter(|id| media.categories.resolve_local_artist(id, None).is_err()).count();
        assert_eq!((shown.len(), lost), (6000, 0));
    }

    #[test]
    fn the_remote_lists_and_opens_each_artist_of_a_joined_credit() {
        let album = |id: &str, credit: &str| crate::sqlite_library::LocalBrowserAlbumDto {
            id: id.into(), artist: credit.into(), artist_names: vec![credit.into()], single_credits: vec![credit.into()],
            source_id: Some("sqlite-1".into()), ..super::super::tests::private_album_fixture()
        };
        let mut albums = vec![album("one", "Amaro Freitas"), album("two", "Amaro Freitas/Shabaka"), album("three", "AC/DC")];
        crate::local_credits::separate(&mut albums);
        let media = MediaState::default();
        let (rows, total) = local_artist_page(&media, &albums.iter().collect::<Vec<_>>(), 0, 36).unwrap();
        let shown = rows.iter().map(|row| (row["name"].as_str().unwrap(), row["albumCount"].as_u64().unwrap())).collect::<Vec<_>>();
        assert_eq!((shown, total), (vec![("AC/DC", 1), ("Amaro Freitas", 2), ("Shabaka", 1)], 3));
        let wire = serde_json::to_value(project_album(&media, &albums[1]).unwrap()).unwrap();
        assert_eq!((&wire["artist"], &wire["artists"]), (&json!("Amaro Freitas/Shabaka"), &json!(["Amaro Freitas/Shabaka"])));
        assert_eq!(wire["artistRefs"].as_array().unwrap().iter().map(|r| (r["name"].clone(), r["credit"].clone(), r["id"].clone())).collect::<Vec<_>>(),
            [(json!("Amaro Freitas"), json!("Amaro Freitas/Shabaka"), rows[1]["id"].clone()), (json!("Shabaka"), json!("Amaro Freitas/Shabaka"), rows[2]["id"].clone())]);
        let mut sorted = albums.iter().collect::<Vec<_>>();
        super::super::album_sort::sort_local(&mut sorted, super::super::album_sort::local_mode("artist-asc").unwrap());
        assert_eq!(sorted.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["three", "one", "two"]);
    }

    #[test]
    fn local_artist_tokens_bind_catalog_identity_and_source_scope() {
        let media = MediaState::default();
        let first = artist_hit(&media, "sqlite-2", "sqlite-2|artist name", "Artist Name", Some(3)).unwrap();
        let second = artist_hit(&media, "sqlite-9", "sqlite-9|artist name", "Artist Name", Some(4)).unwrap();
        let first_id = first["id"].as_str().unwrap();
        let second_id = second["id"].as_str().unwrap();
        assert_ne!(first_id, second_id);
        assert_eq!(media.categories.resolve_local_artist(first_id, None).unwrap(), ("sqlite-2".into(), "artist name".into()));
        assert!(media.categories.resolve_local_artist(first_id, Some("sqlite-9")).is_err());
        assert!(media.categories.resolve_local_artist("Artist Name", None).is_err());
        let first_source = media.artist_refs.lock().unwrap().get(first_id).cloned().unwrap();
        assert_eq!(first_source, ("sqlite-2".into(), "sqlite-2|artist name".into()));
    }

    #[test]
    fn plex_artist_references_bind_native_identity_and_server_library_scope() {
        let media = MediaState::default();
        let first_source = super::super::plex_source_key("server_01", "7");
        let second_source = super::super::plex_source_key("server_01", "9");
        let first = remember_artist(&media, &first_source, "101", "Homonymous artist").unwrap();
        let second = remember_artist(&media, &second_source, "202", "Homonymous artist").unwrap();

        assert_ne!(first, second);
        assert_eq!(media.categories.resolve(&first_source, "artist", &first).unwrap(), "101");
        assert_eq!(media.categories.resolve(&second_source, "artist", &second).unwrap(), "202");
        assert_eq!(media.artist_refs.lock().unwrap().get(&first), Some(&(first_source.clone(), "101".into())));
        assert_eq!(media.artist_refs.lock().unwrap().get(&second), Some(&(second_source.clone(), "202".into())));
        assert!(media.categories.resolve(&second_source, "artist", &first).is_err());
        assert!(media.categories.resolve(&first_source, "artist", "Homonymous artist").is_err());
    }
}

#[cfg(test)]
mod artist_count_tests {
    use super::*;

    // Simulated layer: MediaState with no provider; only the JSON projection is exercised.
    #[test]
    fn an_artist_count_the_provider_did_not_give_is_null_not_zero() {
        let media = MediaState::default();
        let unknown = artist_hit(&media, "plex-1", "7", "Artist", None).unwrap();
        assert!(unknown["albumCount"].is_null(), "{unknown}");
        let known = artist_hit(&media, "plex-1", "8", "Other", Some(3)).unwrap();
        assert_eq!(known["albumCount"], 3);
    }
}

#[cfg(test)]
mod artist_identity_tests {
    use super::local_artist_identity as id;

    // Simulated layer: the pure identity function only; no catalog or Remote server.
    #[test]
    fn accent_and_case_variants_share_one_artist_identity_but_credits_stay_distinct() {
        assert_eq!(id("Antônio Carlos Jobim"), id("Antonio Carlos Jobim"));
        assert_eq!(id("  ANTÔNIO carlos jobim "), id("Antonio Carlos Jobim"));
        assert_eq!(id("Caetano Veloso"), "caetano veloso");
        // The identity itself never separates "/"; `local_credits` does, with proof.
        assert_ne!(id("Amaro Freitas/Shabaka"), id("Amaro Freitas/Jeff Parker"));
        assert_ne!(id("Bjork"), id("Björn"));
    }
}
