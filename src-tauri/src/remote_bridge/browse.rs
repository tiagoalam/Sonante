use super::*;
use serde_json::{json, Value};

type Categories = Vec<(String, String, Option<u32>)>;

/// Room for every artist of a large library (about 200 bytes each).
const ARTIST_INDEX_LIMIT: usize = 65_536;

#[derive(Default)]
pub(super) struct CategoryIndex(Mutex<HashMap<String, String>>);

impl CategoryIndex {
    fn key(scope: &str, kind: &str, value: &str) -> String {
        remote::digest(
            &serde_json::to_vec(&("remote-category-v1", scope, kind, value)).unwrap_or_default(),
        )
    }

    fn remember(&self, scope: &str, kind: &str, id: &str, label: &str) -> Result<String, String> {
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

    fn resolve(&self, scope: &str, kind: &str, selection: &str) -> Result<String, String> {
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
/// Credits are NOT split on separators here, as in the main app.
pub(super) fn local_artist_identity(name: &str) -> String {
    use icu_normalizer::DecomposingNormalizerBorrowed;
    let decomposed = DecomposingNormalizerBorrowed::new_nfd().normalize(name.trim());
    decomposed.chars().filter(|c| !matches!(*c as u32,
        0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F)).collect::<String>().to_lowercase()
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
        for name in &album.artist_names {
            let normalized = local_artist_identity(name);
            if normalized.is_empty() || !album_artists.insert(normalized.clone()) { continue; }
            let entry = artists.entry((source.clone(), normalized)).or_insert_with(|| (0, 0, name.clone()));
            entry.0 = entry.0.saturating_add(album.track_count);
            entry.1 = entry.1.saturating_add(1);
            if name > &entry.2 { entry.2 = name.clone(); }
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
        let id = media.categories.resolve(source, kind, value)?;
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

impl Adapter {
    pub(super) fn provider_browse(
        &self,
        source: &str,
        endpoint: &str,
        offset: usize,
        limit: usize,
        artist: Option<&str>,
        genre: Option<&str>,
        sort: Option<&str>,
        current: &Guard,
    ) -> Result<Value, String> {
        let media = self.0.state::<MediaState>();
        let listing = match endpoint {
            "/api/v1/library/albums" => None,
            "/api/v1/library/artists" => Some(true),
            "/api/v1/library/genres" => Some(false),
            _ => return Err("REMOTE_INVALID".into()),
        };
        if artist.is_some() && genre.is_some() {
            return Err("REMOTE_INVALID".into());
        }
        let filter = artist
            .map(|v| ("artist", v))
            .or_else(|| genre.map(|v| ("genre", v)));
        let (mut items, total) = if source == "navidrome" {
            let (connection, account) =
                navidrome_context(&self.0)?.ok_or("REMOTE_SOURCE_DISABLED")?;
            if let Some(artists) = listing {
                let page = tauri::async_runtime::block_on(navidrome::remote_categories(
                    &connection,
                    artists,
                    offset,
                    limit,
                ))?;
                return categories(&media, &connection, artists, page, offset, limit);
            }
            let Some((kind, value)) = filter else {
                return navidrome_album_page(&self.0, &media, &connection, &account, offset, limit, sort);
            };
            let id = media.categories.resolve(&connection, kind, value)?;
            let (albums, total) =
                tauri::async_runtime::block_on(navidrome::remote_filtered_albums(
                    &connection,
                    &id,
                    kind == "artist",
                    offset,
                    limit,
                ))?;
            let items = albums
                .iter()
                .map(|album| {
                    remember_navidrome_album(
                        &media,
                        &connection,
                        &account,
                        &navidrome::remote_data(&connection, album)?,
                    )
                })
                .collect::<Result<Vec<_>, _>>()?;
            (items, total)
        } else {
            let (client, section) = plex_source(&self.0, &media, source)?;
            if let Some(artists) = listing {
                let page = tauri::async_runtime::block_on(client.remote_categories(
                    &section.server_id,
                    &section.section_id,
                    artists,
                    offset,
                    limit,
                ))?;
                return categories(&media, source, artists, page, offset, limit);
            }
            let mut page = plex_album_page(
                &media,
                &client,
                &section.server_id,
                &section.section_id,
                source,
                offset,
                limit,
                artist,
                genre,
                sort,
            )?;
            if !current() { return Err("REMOTE_CHANGED".into()); }
            mark_remote_favorites(&self.0, &media, &mut page.items);
            return Ok(serde_json::to_value(page).unwrap_or_default());
        };
        if !current() {
            return Err("REMOTE_CHANGED".into());
        }
        mark_remote_favorites(&self.0, &media, &mut items);
        Ok(json!(RemotePage {
            items,
            total,
            offset,
            limit
        }))
    }

    pub(super) fn explore_added(&self, source: &str, current: &Guard) -> Result<Value, String> {
        let media = self.0.state::<MediaState>();
        let mut added = if source.starts_with("sqlite-") && music_sources::local() {
            let albums = local_album_snapshot(&self.0, &media)?;
            let mut recent = albums
                .iter()
                .filter(|album| album.source_id.as_deref() == Some(source))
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
        Ok(json!({"suggested":[],"added":added}))
    }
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
        // Same as the main app: "/" is not a separator, so these remain two names.
        assert_ne!(id("Amaro Freitas/Shabaka"), id("Amaro Freitas/Jeff Parker"));
        assert_ne!(id("Bjork"), id("Björn"));
    }
}
