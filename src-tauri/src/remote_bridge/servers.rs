//! The two music servers the Remote reads the same way: Subsonic and Jellyfin.
//! The phone only receives opaque keys and pictures; addresses, tokens and the
//! servers' own ids stay on this computer.
use super::*;
use serde_json::Value;

const MISSING: &str = "REMOTE_UNAVAILABLE";

/// The Remote answers four requests at a time. A server that does not answer may
/// hold two of them, so the player, the queue and the other sources keep working.
struct Patience { reads: tokio::sync::Semaphore, wait: Duration, no_covers_since: Mutex<Option<Instant>> }
static JELLYFIN: Patience = Patience::new(Duration::from_millis(1500));
/// Shorter than the page's own limit, so the phone gets the reason and not only a delay.
const READ: Duration = Duration::from_secs(10);
const COVER: Duration = Duration::from_secs(6);
const NO_COVERS: Duration = Duration::from_secs(15);

impl Patience {
    const fn new(wait: Duration) -> Self { Self { reads: tokio::sync::Semaphore::const_new(2), wait, no_covers_since: Mutex::new(None) } }
    async fn read<T>(&self, limit: Duration, work: impl std::future::Future<Output = Result<T, String>>) -> Result<T, String> {
        let _slot = tokio::time::timeout(self.wait, self.reads.acquire()).await.map_err(|_| "REMOTE_BUSY")?.map_err(|_| MISSING)?;
        let result = tokio::time::timeout(limit, work).await.map_err(|_| jellyfin::OFFLINE.to_owned())?;
        // It answers again: a page that is updated now also gets its covers.
        if result.is_ok() { *self.no_covers_since.lock().map_err(|_| "REMOTE_BUSY")? = None; }
        result
    }
    /// A page has dozens of covers; one without an answer is enough to stop asking for a while.
    async fn cover<T>(&self, limit: Duration, work: impl std::future::Future<Output = Result<T, String>>) -> Result<T, String> {
        let quiet = self.no_covers_since.lock().map_err(|_| "REMOTE_BUSY")?.is_some_and(|since| since.elapsed() < NO_COVERS);
        if quiet { return Err(jellyfin::OFFLINE.into()); }
        let result = self.read(limit, work).await;
        if matches!(&result, Err(error) if error == jellyfin::OFFLINE || error == jellyfin::UNAVAILABLE) {
            *self.no_covers_since.lock().map_err(|_| "REMOTE_BUSY")? = Some(Instant::now());
        }
        result
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum MusicServer { Subsonic, Jellyfin }

impl MusicServer {
    pub(super) const ALL: [Self; 2] = [Self::Subsonic, Self::Jellyfin];

    /// The source id the phone sends back. It names the kind of server, never its address.
    pub(super) fn id(self) -> &'static str { match self { Self::Subsonic => "navidrome", Self::Jellyfin => "jellyfin" } }
    pub(super) fn label(self) -> &'static str { match self { Self::Subsonic => "Subsonic", Self::Jellyfin => "Jellyfin" } }
    pub(super) fn from_source(source: &str) -> Option<Self> { Self::ALL.into_iter().find(|server| server.id() == source) }

    /// The live connection and the account, or nothing while the source is off or not set up.
    pub(super) fn context(self, app: &AppHandle) -> Result<Option<(String, String)>, String> {
        tauri::async_runtime::block_on(self.context_async(app))
    }
    /// The same from inside the runtime, where blocking on it panics.
    pub(super) async fn context_async(self, app: &AppHandle) -> Result<Option<(String, String)>, String> {
        let (connection, account) = match self {
            Self::Jellyfin => {
                if !music_sources::jellyfin() { return Ok(None); }
                let status = jellyfin::jellyfin_status(app.clone()).await?;
                (status.connection_id, status.account_id)
            }
            Self::Subsonic => {
                if !music_sources::navidrome() { return Ok(None); }
                let status = navidrome::navidrome_status(app.clone()).await?;
                (status.connection_id, status.account_id)
            }
        };
        let (Some(connection), Some(account)) = (connection, account) else { return Ok(None); };
        if !navidrome::valid_account(&account) { return Err(MISSING.into()); }
        Ok(Some((connection, account)))
    }
    /// Refuses anything that carries the address or a credential of the server.
    fn data(self, connection_id: &str, value: impl Serialize) -> Result<Value, String> {
        match self {
            Self::Subsonic => navidrome::remote_data(connection_id, value),
            Self::Jellyfin => jellyfin::remote_data(connection_id, value),
        }
    }
    pub(super) fn album_key(self, account_id: &str, id: &str) -> String {
        remote::digest(format!("sonante-remote-{}-album-v1:{account_id}:{id}", self.id()).as_bytes())
    }
    pub(super) fn locator(self, connection_id: &str, account_id: &str, song_id: &str) -> MediaLocator {
        let (connection_id, account_id, song_id) = (connection_id.to_owned(), Some(account_id.to_owned()), song_id.to_owned());
        match self {
            Self::Subsonic => MediaLocator::Navidrome { connection_id, account_id, song_id },
            Self::Jellyfin => MediaLocator::Jellyfin { connection_id, account_id, song_id },
        }
    }

    pub(super) fn remember(self, state: &MediaState, connection_id: &str, account_id: &str, album: &Value) -> Result<RemoteLibraryAlbum, String> {
        let id = album["id"].as_str().filter(|value| !value.is_empty() && value.len() <= 128).ok_or(MISSING)?;
        let key = self.album_key(account_id, id);
        let artist = album["artist"].as_str().unwrap_or_default();
        let artist_refs = album["artist_id"].as_str().filter(|value| !value.is_empty() && value.len() <= 128)
            .map(|native_id| browse::remember_artist(state, connection_id, native_id, artist)
                .map(|id| vec![RemoteArtistReference { credit: None, id, name: clean(artist, 256) }]))
            .transpose()?.unwrap_or_default();
        let mut index = state.library_albums.lock().map_err(|_| "REMOTE_BUSY")?;
        if index.len() >= ALBUM_INDEX_LIMIT && !index.contains_key(&key) {
            if let Some(oldest) = index.keys().next().cloned() { index.remove(&oldest); }
        }
        index.insert(key.clone(), RemoteAlbumRef::Server {
            server: self, connection_id: connection_id.to_owned(), account_id: account_id.to_owned(), id: id.to_owned(),
            cover_id: album["cover_id"].as_str().map(str::to_owned),
        });
        Ok(RemoteLibraryAlbum {
            id: key.clone(),
            title: clean(album["title"].as_str().unwrap_or_default(), 512),
            artist: clean(artist, 512),
            artists: album["artist"].as_str().map(|value| vec![clean(value, 256)]).unwrap_or_default(),
            artist_refs,
            year: album["year"].as_u64().map(|value| value.to_string()),
            genres: Vec::new(),
            source_id: Some(self.id().into()),
            source_name: Some(self.label().into()),
            track_count: album["song_count"].as_u64().and_then(|value| usize::try_from(value).ok()),
            artwork: key,
            playable: true, preparation: None, queueable: true, playlistable: true, favorite: false,
        })
    }
    fn remember_all(self, state: &MediaState, connection_id: &str, account_id: &str, albums: &Value) -> Result<Vec<RemoteLibraryAlbum>, String> {
        albums.as_array().ok_or(MISSING)?.iter().map(|album| self.remember(state, connection_id, account_id, album)).collect()
    }

    pub(super) async fn categories(self, connection_id: &str, artists: bool, offset: usize, limit: usize) -> Result<(browse::Categories, usize), String> {
        match self {
            Self::Subsonic => navidrome::remote_categories(connection_id, artists, offset, limit).await,
            Self::Jellyfin => JELLYFIN.read(READ, jellyfin::remote_categories(connection_id, artists, offset, limit)).await,
        }
    }
    /// One page of albums: all of them, of one artist or of one genre.
    pub(super) async fn album_page(
        self, state: &MediaState, connection_id: &str, account_id: &str, offset: usize, limit: usize, sort: Option<&str>, filter: Option<(&str, &str)>,
    ) -> Result<(Vec<RemoteLibraryAlbum>, usize), String> {
        let connection = connection_id.to_owned();
        let id = match filter {
            Some(("genre", name)) => Some(browse::genre_id(state, connection_id, name, |offset| self.categories(connection_id, false, offset, 50)).await?),
            Some((kind, value)) => Some(state.categories.resolve(connection_id, kind, value)?),
            None => None,
        };
        let genre = matches!(filter, Some(("genre", _)));
        // Jellyfin orders the albums of a genre as all the others, so those take the common page below.
        if let Some(id) = id.as_deref().filter(|_| !genre || self == Self::Subsonic) {
            let (albums, total) = match self {
                Self::Subsonic => navidrome::remote_filtered_albums(connection_id, id, !genre, offset, limit).await?,
                Self::Jellyfin => JELLYFIN.read(READ, jellyfin::remote_artist_albums(connection_id, id, offset, limit)).await?,
            };
            return Ok((self.remember_all(state, connection_id, account_id, &self.data(connection_id, albums)?)?, total));
        }
        if limit != 36 { return Err("REMOTE_INVALID".into()); }
        let page = match self {
            Self::Subsonic => {
                let sort = if sort == Some("recent") { navidrome::Sort::Recent } else { navidrome::Sort::Name };
                self.data(connection_id, navidrome::navidrome_albums(connection, String::new(), sort, offset, Some(36), None).await?)?
            }
            Self::Jellyfin => {
                let sort = match sort { Some("recent") => jellyfin::Sort::Recent, Some("artist") => jellyfin::Sort::Artist, Some("year") => jellyfin::Sort::Year, _ => jellyfin::Sort::Name };
                self.data(connection_id, JELLYFIN.read(READ, jellyfin::jellyfin_albums(connection, String::new(), sort, offset, Some(36), id.map(jellyfin::Filter::Genre))).await?)?
            }
        };
        let items = self.remember_all(state, connection_id, account_id, &page["albums"])?;
        let total = page["total"].as_u64().and_then(|count| usize::try_from(count).ok())
            .unwrap_or_else(|| offset.saturating_add(items.len()).saturating_add(usize::from(page["more"] == true)));
        Ok((items, total))
    }
    /// An album and its songs, as the server describes them.
    pub(super) async fn detail(self, connection_id: &str, id: &str) -> Result<Value, String> {
        let (connection, id) = (connection_id.to_owned(), id.to_owned());
        let detail = match self {
            Self::Subsonic => self.data(connection_id, navidrome::navidrome_album(connection, id).await?)?,
            Self::Jellyfin => self.data(connection_id, JELLYFIN.read(READ, jellyfin::jellyfin_album(connection, id)).await?)?,
        };
        if !detail["album"].is_object() || !detail["songs"].is_array() { return Err(MISSING.into()); }
        Ok(detail)
    }
    fn songs(detail: &Value) -> Result<&Vec<Value>, String> {
        detail["songs"].as_array().filter(|songs| (1..=500).contains(&songs.len())).ok_or_else(|| MISSING.into())
    }
    /// The rows of the open album. Only Subsonic keeps a star per track.
    pub(super) fn rows(self, key: &str, connection_id: &str, account_id: &str, detail: &Value) -> Result<Vec<RemoteLibraryTrack>, String> {
        Self::songs(detail)?.iter().enumerate().map(|(index, song)| {
            let id = edits::track_id(key, &self.locator(connection_id, account_id, song["id"].as_str().ok_or(MISSING)?));
            let stars = self == Self::Subsonic;
            Ok(RemoteLibraryTrack {
                favorite_id: stars.then(|| id.clone()), favorite: stars.then(|| song["starred"].as_bool()).flatten(), id,
                index,
                disc: song["disc"].as_u64().and_then(|value| u32::try_from(value).ok()).unwrap_or(1),
                title: clean(song["title"].as_str().unwrap_or_default(), 512),
                artist: clean(song["artist"].as_str().unwrap_or_default(), 512),
                album: clean(song["album"].as_str().unwrap_or_default(), 512),
                duration: song["duration"].as_f64().filter(|value| value.is_finite() && *value > 0.0),
            })
        }).collect()
    }
    /// The same songs, ready for the queue, a playlist or playback.
    pub(super) fn tracks(self, connection_id: &str, account_id: &str, detail: &Value) -> Result<Vec<audio::TrackMetadata>, String> {
        Self::songs(detail)?.iter().map(|song| Ok(audio::TrackMetadata {
            title: clean(song["title"].as_str().unwrap_or_default(), 512),
            artist: clean(song["artist"].as_str().unwrap_or_default(), 512),
            album: clean(song["album"].as_str().unwrap_or_default(), 512),
            uri: String::new(), thumb: None, plex_image: None,
            duration: song["duration"].as_f64().filter(|value| value.is_finite() && *value > 0.0),
            media_locator: Some(self.locator(connection_id, account_id, song["id"].as_str().filter(|value| !value.is_empty()).ok_or(MISSING)?)),
        })).collect()
    }
    pub(super) async fn explore(self, state: &MediaState, connection_id: &str, account_id: &str) -> Result<[Vec<RemoteLibraryAlbum>; 2], String> {
        let connection = connection_id.to_owned();
        let value = match self {
            Self::Subsonic => self.data(connection_id, navidrome::navidrome_explore(connection).await?)?,
            Self::Jellyfin => self.data(connection_id, JELLYFIN.read(READ, jellyfin::jellyfin_explore(connection)).await?)?,
        };
        let shown = |field: &str| -> Result<Vec<_>, String> {
            let mut albums = self.remember_all(state, connection_id, account_id, &value[field])?;
            albums.truncate(18);
            Ok(albums)
        };
        Ok([shown("suggested")?, shown("added")?])
    }
    async fn found(self, connection_id: &str, query: &str) -> Result<Value, String> {
        let (connection, query) = (connection_id.to_owned(), query.to_owned());
        match self {
            Self::Subsonic => self.data(connection_id, navidrome::navidrome_search(connection, query).await?),
            Self::Jellyfin => self.data(connection_id, JELLYFIN.read(READ, jellyfin::jellyfin_search(connection, query)).await?),
        }
    }
    /// Artists, albums and tracks. A track opens in its album, so the album is read too.
    pub(super) async fn search(self, state: &MediaState, connection_id: &str, account_id: &str, query: &str) -> Result<(Vec<RemoteLibraryAlbum>, Value), String> {
        const TRACK_CAP: usize = 8;
        let value = self.found(connection_id, query).await?;
        let artists = value["artists"].as_array().ok_or(MISSING)?.iter().take(20).map(|artist| {
            browse::artist_hit(state, connection_id, artist["id"].as_str().ok_or(MISSING)?, artist["name"].as_str().ok_or(MISSING)?,
                artist["album_count"].as_u64().and_then(|value| value.try_into().ok()))
        }).collect::<Result<Vec<_>, String>>()?;
        let mut albums = self.remember_all(state, connection_id, account_id, &value["albums"])?;
        albums.truncate(24);
        let songs = value["songs"].as_array().ok_or(MISSING)?;
        let mut details = HashMap::<String, Value>::new();
        let mut tracks = Vec::new();
        for song in songs.iter().take(TRACK_CAP) {
            let Some(album_id) = song["album_id"].as_str() else { continue; };
            if !details.contains_key(album_id) {
                let detail = self.detail(connection_id, album_id).await?;
                self.remember(state, connection_id, account_id, &detail["album"])?;
                details.insert(album_id.to_owned(), detail);
            }
            let song_id = song["id"].as_str().ok_or(MISSING)?;
            let Some(index) = details[album_id]["songs"].as_array().and_then(|songs| songs.iter().position(|item| item["id"] == song_id)) else { continue; };
            tracks.push(serde_json::json!({
                "album": self.album_key(account_id, album_id), "index": index,
                "title": clean(song["title"].as_str().unwrap_or_default(), 512),
                "artist": clean(song["artist"].as_str().unwrap_or_default(), 512),
                "albumTitle": clean(song["album"].as_str().unwrap_or_default(), 512),
                "duration": song["duration"].as_f64().filter(|value| value.is_finite() && *value > 0.0),
            }));
        }
        Ok((albums, serde_json::json!({"artists": artists, "tracks": tracks, "limited": songs.len() > TRACK_CAP})))
    }

    pub(super) fn favorites(self, app: &AppHandle, connection_id: &str) -> Result<Vec<Value>, String> {
        let connection = connection_id.to_owned();
        let albums = match self {
            Self::Subsonic => self.data(connection_id, tauri::async_runtime::block_on(navidrome::navidrome_favorites(app.clone(), connection))?)?,
            Self::Jellyfin => self.data(connection_id, tauri::async_runtime::block_on(jellyfin::jellyfin_favorites(app.clone(), connection))?)?,
        };
        let Value::Array(albums) = albums else { return Err(MISSING.into()); };
        Ok(albums)
    }
    /// Kept on this computer; the server is not told.
    pub(super) fn set_favorite(self, app: &AppHandle, connection_id: String, id: String, enabled: bool, current: Guard) -> Result<usize, String> {
        tauri::async_runtime::block_on(async {
            match self {
                Self::Subsonic => navidrome::navidrome_set_favorite_guarded(app.clone(), connection_id, id, enabled, current).await.map(|list| list.len()),
                Self::Jellyfin => JELLYFIN.read(READ, jellyfin::set_favorite_guarded(app.clone(), connection_id, id, enabled, current)).await.map(|list| list.len()),
            }
        })
    }
    /// The album of the track being played.
    pub(super) fn playing_album(self, app: &AppHandle, connection_id: &str, song_id: &str) -> Result<(String, Value), String> {
        let (active, account) = self.context(app)?.ok_or("REMOTE_SOURCE_DISABLED")?;
        if active != connection_id { return Err("REMOTE_CHANGED".into()); }
        let locator = self.locator(connection_id, &account, song_id);
        tauri::async_runtime::block_on(async {
            let (owner, album) = match self {
                Self::Subsonic => navidrome::navidrome_song_navigation(app.clone(), locator).await.map(|found| (found.account_id, found.album_id))?,
                Self::Jellyfin => JELLYFIN.read(READ, jellyfin::jellyfin_song_navigation(app.clone(), locator)).await.map(|found| (found.account_id, found.album_id))?,
            };
            if owner != account { return Err("REMOTE_CHANGED".into()); }
            Ok((account, self.detail(connection_id, &album).await?))
        })
    }

    /// The cover of one track, asked when the queue or the player shows it.
    pub(super) async fn song_cover(self, connection_id: &str, song_id: &str) -> Result<Option<(String, Vec<u8>)>, String> {
        let (connection, song) = (connection_id.to_owned(), song_id.to_owned());
        let id = match self {
            Self::Subsonic => navidrome::navidrome_song_cover_id(connection, song).await?,
            Self::Jellyfin => JELLYFIN.cover(COVER, jellyfin::jellyfin_song_cover_id(connection, song)).await?,
        };
        match id { Some(id) => self.cover(connection_id, &id).await, None => Ok(None) }
    }
    pub(super) async fn cover(self, connection_id: &str, cover_id: &str) -> Result<Option<(String, Vec<u8>)>, String> {
        let (connection, id) = (connection_id.to_owned(), cover_id.to_owned());
        Ok(image(&match self {
            Self::Subsonic => navidrome::navidrome_cover(connection, id).await?,
            Self::Jellyfin => JELLYFIN.cover(COVER, jellyfin::jellyfin_cover(connection, id)).await?,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jellyfin::tests as fixture;

    /// Simulated layer: a small Jellyfin server on the loopback interface; no engine and no app.
    #[tokio::test]
    async fn a_jellyfin_track_has_its_cover_in_the_player_and_in_the_queue() {
        let server = fixture::Server::start(fixture::library);
        let _active = fixture::Active::session(&server).await;
        let track = audio::TrackMetadata { title: "Faixa".into(), artist: "Ana".into(), album: "Da lata".into(), uri: String::new(), thumb: None, plex_image: None, duration: None,
            media_locator: Some(MediaLocator::Jellyfin { connection_id: "session".into(), song_id: fixture::song_id(1), account_id: None }) };
        assert!(queue_track_has_artwork(&track), "the queue row asks for its cover");
        let (kind, bytes) = MusicServer::Jellyfin.song_cover("session", &fixture::song_id(1)).await.unwrap().unwrap();
        assert_eq!((kind.as_str(), bytes.starts_with(&[0xff, 0xd8, 0xff])), ("image/jpeg", true));
        assert!(server.seen().iter().all(|line| !line.contains(fixture::TOKEN)));
    }

    const ACCOUNT: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
    /// What reaches the phone holds no credential, no address and no id of the server.
    fn opaque(server: &fixture::Server, value: impl Serialize) {
        let text = serde_json::to_string(&value).unwrap();
        for secret in [fixture::TOKEN, server.url.as_str(), fixture::USER, fixture::ALBUM, fixture::ARTIST, "session", ACCOUNT, "/private"] {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
    }

    #[tokio::test]
    async fn jellyfin_albums_artists_and_genres_page_with_the_orders_of_the_main_app() {
        let server = fixture::Server::start(fixture::library);
        let _active = fixture::Active::session(&server).await;
        let state = MediaState::default();
        let page = |offset, sort, filter| MusicServer::Jellyfin.album_page(&state, "session", ACCOUNT, offset, 36, sort, filter);
        let (first, total) = page(0, None, None).await.unwrap();
        assert_eq!((first.len(), total, first[0].source_id.as_deref(), first[0].source_name.as_deref()), (36, 40, Some("jellyfin"), Some("Jellyfin")));
        assert_eq!((first[0].year.as_deref(), first[0].track_count, first[0].artist_refs.len()), (Some("1995"), Some(12), 1));
        opaque(&server, &first);
        for (sort, asked) in [("recent", "sortBy=DateCreated"), ("name", "sortBy=SortName"), ("artist", "sortBy=AlbumArtist"), ("year", "sortBy=ProductionYear")] {
            assert_eq!(page(36, Some(sort), None).await.unwrap().0.len(), 4);
            assert!(server.seen().last().unwrap().contains(asked), "{sort}");
        }
        let (artists, total) = MusicServer::Jellyfin.categories("session", true, 0, 36).await.unwrap();
        assert_eq!((artists.len(), total), (36, 1499));
        let asked = server.seen().len();
        assert_eq!(MusicServer::Jellyfin.categories("session", true, 1476, 36).await.unwrap().0.len(), 23);
        assert_eq!(server.seen().len(), asked, "the next pages come from the list already read");
        let (genres, _) = MusicServer::Jellyfin.categories("session", false, 0, 36).await.unwrap();
        assert_eq!(genres.iter().map(|genre| genre.1.as_str()).collect::<Vec<_>>(), ["Rock", "Samba"]);
        assert_eq!(page(0, None, Some(("genre", "Vazio"))).await.err().as_deref(), Some("REMOTE_CHANGED"), "only a genre of the server's list opens");
        page(0, Some("year"), Some(("genre", "Samba"))).await.unwrap();
        assert!(server.seen().last().unwrap().contains("genres=Samba") && server.seen().last().unwrap().contains("ProductionYear"));
        let artist = first[0].artist_refs[0].id.clone();
        assert_eq!(page(36, None, Some(("artist", &artist))).await.unwrap().0.len(), 4);
        let last = server.seen().last().unwrap().clone();
        assert!(last.contains(&format!("artistIds={}", fixture::ARTIST)) && last.contains("startIndex=36"));
    }

    /// The path of the phone, without the app: the HTTP answer, the options of the page and `Browse`.
    struct Phone { media: MediaState, provider: Provider }
    enum Provider { Server(MusicServer, String), Plex(plex::PlexClient, String) }
    impl Phone {
        fn server(server: MusicServer, connection: &str) -> Self { Self { media: MediaState::default(), provider: Provider::Server(server, connection.into()) } }
        fn plex(url: &str) -> Self {
            let config = crate::config::AppConfig { plex_url: url.into(), plex_token: "fixture-account-token".into(), plex_server_id: Some("fixture-machine-id".into()),
                plex_server_name: Some("Fixture Plex".into()), ..Default::default() };
            let media = MediaState::default();
            // The phone reads the sources again whenever it reconnects.
            let source = remember_plex_source(&media, "fixture-machine-id", &plex::PlexLibrary { key: "3".into(), title: "Musica".into() }).unwrap();
            Self { media, provider: Provider::Plex(plex::PlexClient::playback_client_for_test(&config), source) }
        }
        fn source(&self) -> String { match &self.provider { Provider::Server(server, _) => server.id().into(), Provider::Plex(_, source) => source.clone() } }
    }
    impl remote::Backend for Phone {
        fn active(&self) -> bool { true }
        fn queue(&self, _: usize) -> Result<QueuePage, String> { Err("unused".into()) }
        fn control(&self, _: Command, _: Guard) -> Result<(), String> { Err("unused".into()) }
        fn artwork(&self, _: &str, _: Guard) -> Result<Option<(String, Vec<u8>)>, String> { Err("unused".into()) }
        fn queue_artwork(&self, _: &str, _: Guard) -> Result<Option<(String, Vec<u8>)>, String> { Err("unused".into()) }
        fn library(&self, path: &str, _: Guard) -> Result<Value, String> {
            let endpoint = path.split_once('?').unwrap().0;
            let (source, offset, limit) = parse_page_params(path, true, endpoint.ends_with("/albums"))?;
            let (source, params) = (source.unwrap(), query_parameters(path)?);
            let text = |key: &str| params.get(key).map(|value| decode_query(value)).transpose();
            let (artist, genre) = (text("artist")?, text("genre")?);
            let sort = validate_provider_album_options(&params, None, &source)?;
            let browse = browse::Browse::new(endpoint, offset, limit, artist.as_deref(), genre.as_deref(), sort)?;
            let browsed = match &self.provider {
                Provider::Server(server, connection) => browse.server(&self.media, *server, connection, ACCOUNT)?,
                Provider::Plex(client, source) => browse.plex(&self.media, client, &known_plex_source(&self.media, source)?, source)?,
            };
            Ok(match browsed { browse::Browsed::Categories(value) => value, browse::Browsed::Albums(page) => serde_json::json!(page) })
        }
    }
    fn ask(phone: Phone) -> impl Fn(&str, &[(&str, &str)]) -> (u16, Value) {
        let shared = Arc::new(remote::Shared::default());
        let token = shared.auth.lock().unwrap().test_token();
        let source = phone.source();
        let backend: Arc<dyn remote::Backend> = Arc::new(phone);
        move |list, extra| {
            // As `URLSearchParams` writes it.
            let mut url = reqwest::Url::parse(&format!("http://phone/api/v1/library/{list}?limit=36&source={source}")).unwrap();
            url.query_pairs_mut().extend_pairs(extra);
            crate::remote_http::test_library_request(&format!("{}?{}", url.path(), url.query().unwrap()), &token, shared.clone(), backend.clone())
        }
    }
    fn open_genre(ask: &impl Fn(&str, &[(&str, &str)]) -> (u16, Value), name: &str) -> (u16, Value) {
        // The page trims the name before it asks.
        ask("albums", &[("offset", "0"), ("genre", name.trim())])
    }
    /// Lists every genre and opens each one as the page does. Returns how many albums each has.
    fn open_each_genre(phone: Phone) -> Vec<(String, u64)> {
        let ask = ask(phone);
        let mut names = Vec::<String>::new();
        loop {
            let (status, page) = ask("genres", &[("offset", &names.len().to_string())]);
            assert_eq!(status, 200, "{page}");
            let items = page["items"].as_array().unwrap();
            names.extend(items.iter().map(|name| name.as_str().unwrap().to_owned()));
            if items.is_empty() || names.len() as u64 >= page["total"].as_u64().unwrap() { break; }
        }
        names.into_iter().map(|name| {
            let (status, page) = open_genre(&ask, &name);
            assert_eq!(status, 200, "a listed genre opens: {page}");
            (name, page["total"].as_u64().unwrap())
        }).collect()
    }
    /// More genres than one page of the phone holds, with the characters that need care in an address.
    fn many_genres() -> Vec<String> {
        ["R&B", "Rock/Pop", "Drum + Bass", "Música Brasileira", " Folk "].into_iter().map(str::to_owned).chain((0..70).map(|n| format!("Gênero {n:02}"))).collect()
    }
    fn subsonic(r: &fixture::Request) -> fixture::Reply {
        let q = |key: &str| r.query.get(key).cloned().unwrap_or_default();
        let answer = match r.path.rsplit('/').next().unwrap() {
            "getGenres.view" => serde_json::json!({"genres": {"genre": many_genres().iter().map(|name| serde_json::json!({"value": name, "albumCount": 1})).collect::<Vec<_>>()}}),
            "getAlbumList2.view" => {
                let known = q("type") == "byGenre" && many_genres().contains(&q("genre"));
                serde_json::json!({"albumList2": {"album": if known { vec![serde_json::json!({"id": "album-a", "name": "Album", "artist": "Artist"})] } else { vec![] }}})
            }
            _ => serde_json::json!({}),
        };
        let mut answer = answer; answer["status"] = "ok".into(); answer["version"] = "1.16.1".into();
        fixture::json(serde_json::json!({"subsonic-response": answer}))
    }
    fn plex_server(r: &fixture::Request) -> fixture::Reply {
        let q = |key: &str| r.query.get(key).cloned().unwrap_or_default();
        let mut container = serde_json::json!({"machineIdentifier": "fixture-machine-id"});
        let mut page = |field: &str, rows: Vec<Value>| {
            let offset = q("X-Plex-Container-Start").parse::<usize>().unwrap_or(0);
            let (total, shown) = (rows.len(), rows.into_iter().skip(offset).take(36).collect::<Vec<_>>());
            container["offset"] = offset.into(); container["size"] = shown.len().into(); container["totalSize"] = total.into(); container[field] = shown.into();
        };
        match r.path.as_str() {
            "/library/sections/3/genre" => page("Directory", many_genres().iter().enumerate().map(|(n, name)| serde_json::json!({"key": (n + 100).to_string(), "title": name.trim()})).collect()),
            "/library/sections/3/all" if q("genre").parse::<usize>().is_ok_and(|n| (100..100 + many_genres().len()).contains(&n)) =>
                page("Metadata", vec![serde_json::json!({"type": "album", "ratingKey": "42", "librarySectionID": "3", "title": "Album", "parentTitle": "Artist", "parentRatingKey": "7"})]),
            _ => {}
        }
        fixture::json(serde_json::json!({"MediaContainer": container}))
    }
    fn root(server: &fixture::Server) -> String { server.url.trim_end_matches("/jelly/").to_owned() }

    #[test]
    fn every_genre_listed_on_the_phone_opens() {
        let server = fixture::Server::start(fixture::library);
        let active = tauri::async_runtime::block_on(fixture::Active::session(&server));
        assert_eq!(open_each_genre(Phone::server(MusicServer::Jellyfin, "session")), [("Rock".into(), 40), ("Samba".into(), 40)]);
        drop(active);
        let server = fixture::Server::start(subsonic);
        let active = navidrome::TestSession::open(&server.url);
        let opened = open_each_genre(Phone::server(MusicServer::Subsonic, "session"));
        assert_eq!((opened.len(), opened.iter().all(|(_, albums)| *albums == 1)), (75, true), "Subsonic");
        drop(active);
        let server = fixture::Server::start(plex_server);
        let opened = open_each_genre(Phone::plex(&root(&server)));
        assert_eq!((opened.len(), opened.iter().all(|(_, albums)| *albums == 1)), (75, true), "Plex");
    }

    /// Sonante keeps what it listed only while it is open; the phone keeps its page. The same happens when the
    /// account is connected again. "changed" is for a genre that the server no longer has.
    #[test]
    fn a_genre_still_on_the_phone_opens_after_sonante_restarts() {
        let jellyfin = fixture::Server::start(fixture::library);
        let _jellyfin = tauri::async_runtime::block_on(fixture::Active::session(&jellyfin));
        let sonic = fixture::Server::start(subsonic);
        let _sonic = navidrome::TestSession::open(&sonic.url);
        let plex = fixture::Server::start(plex_server);
        let restarted = || [(Phone::server(MusicServer::Jellyfin, "session"), "Samba"), (Phone::server(MusicServer::Subsonic, "session"), "Gênero 69"), (Phone::plex(&root(&plex)), "Gênero 69")];
        let opened = restarted().map(|(phone, name)| open_genre(&ask(phone), name)).map(|(status, page)| (status, page["error"].clone()));
        assert_eq!(opened, [(200, Value::Null), (200, Value::Null), (200, Value::Null)], "Jellyfin, Subsonic, Plex");
        for (phone, _) in restarted() {
            let (status, page) = open_genre(&ask(phone), "Nunca existiu");
            assert_eq!((status, &page["error"]), (409, &serde_json::json!("changed")));
        }
    }

    /// Opens every genre of a real server, only reading: SONANTE_JELLYFIN_CHECK=<file>. Prints counts, never names.
    #[test]
    #[ignore]
    fn every_genre_of_a_real_jellyfin_server_opens_on_the_phone() {
        let session = tauri::async_runtime::block_on(fixture::RealSession::start());
        let phone = || Phone::server(MusicServer::Jellyfin, &session.connection);
        let opened = open_each_genre(phone());
        let again = opened.iter().filter(|(name, _)| open_genre(&ask(phone()), name).0 == 200).count();
        let empty = opened.iter().filter(|(_, albums)| *albums == 0).count();
        println!("Gêneros do Jellyfin real: {} abertos, {empty} sem álbuns; {again} abertos com o Sonante reaberto", opened.len());
        tauri::async_runtime::block_on(session.end());
        assert!(!opened.is_empty() && empty == 0 && again == opened.len());
    }

    #[test]
    fn jellyfin_takes_only_its_own_orders() {
        let asked = |sort: &str| validate_provider_album_options(&HashMap::from([("sort", sort.to_owned())]), None, "jellyfin");
        for sort in ["recent", "name", "artist", "year"] { assert_eq!(asked(sort).unwrap(), Some(sort)); }
        for sort in ["artist_asc", "added-newest"] { assert!(asked(sort).is_err()); }
        assert!(validate_provider_album_options(&HashMap::from([("sort", "artist".to_owned())]), None, "navidrome").is_err());
        assert_eq!(parse_source_id("jellyfin").unwrap(), "jellyfin");
    }

    #[tokio::test]
    async fn a_jellyfin_album_opens_and_gives_tracks_to_the_queue() {
        let server = fixture::Server::start(fixture::library);
        let _active = fixture::Active::session(&server).await;
        let state = MediaState::default();
        let detail = MusicServer::Jellyfin.detail("session", fixture::ALBUM).await.unwrap();
        let album = MusicServer::Jellyfin.remember(&state, "session", ACCOUNT, &detail["album"]).unwrap();
        let rows = MusicServer::Jellyfin.rows(&album.id, "session", ACCOUNT, &detail).unwrap();
        assert_eq!((album.title.as_str(), rows.len(), rows[0].title.as_str(), rows[3].disc), ("Da lata", 4, "Faixa 1", 2));
        assert!(rows.iter().all(|row| row.favorite_id.is_none()), "there are no track favorites on this source");
        opaque(&server, serde_json::json!({"album": album, "tracks": rows}));
        let tracks = MusicServer::Jellyfin.tracks("session", ACCOUNT, &detail).unwrap();
        assert!(tracks.iter().zip(&rows).all(|(track, row)| edits::track_id(&album.id, track.media_locator.as_ref().unwrap()) == row.id));
        assert!(tracks.iter().all(|track| track.uri.is_empty() && matches!(track.media_locator, Some(MediaLocator::Jellyfin { .. }))));
    }

    #[tokio::test]
    async fn jellyfin_is_searched_and_explored() {
        let server = fixture::Server::start(fixture::library);
        let _active = fixture::Active::session(&server).await;
        let state = MediaState::default();
        let (albums, found) = MusicServer::Jellyfin.search(&state, "session", ACCOUNT, "ana").await.unwrap();
        assert_eq!((found["artists"].as_array().unwrap().len(), albums.len(), found["tracks"].as_array().unwrap().len()), (1, 21, 1));
        let track = &found["tracks"][0];
        assert!(known_album(&state, track["album"].as_str().unwrap()).is_ok() && track["index"] == 0);
        opaque(&server, (&albums, &found));
        let [suggested, added] = MusicServer::Jellyfin.explore(&state, "session", ACCOUNT).await.unwrap();
        assert_eq!((suggested.len(), added.len()), (18, 18));
        opaque(&server, (&suggested, &added));
    }

    fn playing(id: &str, locator: MediaLocator) -> playlists::PlaylistItem {
        playlists::PlaylistItem { id: id.into(), media_locator: locator, local_proof: None,
            metadata: playlists::PlaylistItemMetadata { title: id.into(), artist: "Ana".into(), album: "Da lata".into(), duration: Some(60.) } }
    }

    #[tokio::test]
    async fn jellyfin_tracks_are_listed_and_play_again_from_the_recent_ones() {
        let server = fixture::Server::start(fixture::library);
        let _active = fixture::Active::session(&server).await;
        let item = playing("Faixa", MusicServer::Jellyfin.locator("session", ACCOUNT, &fixture::song_id(1)));
        let track = audio::TrackMetadata { title: "Faixa".into(), artist: "Ana".into(), album: "Da lata".into(), uri: String::new(), thumb: None, plex_image: None, duration: None, media_locator: Some(item.media_locator) };
        let history = crate::listening_history::HistoryFile { version: 1, enabled: true, entries: vec![
            crate::listening_history::HistoryEntry { id: "one".into(), played_at: 1_700_000_000_000, track }] };
        let wire = recent_history_wire(&history, 3);
        assert_eq!(wire["items"][0]["source"], "Jellyfin");
        assert!(remote::opaque(wire["items"][0]["selection"].as_str().unwrap()));
        opaque(&server, wire);
    }

    #[tokio::test]
    async fn a_playlist_plays_its_jellyfin_tracks_only_while_the_source_is_on() {
        let item = playing("Faixa", MusicServer::Jellyfin.locator("session", ACCOUNT, &fixture::song_id(1)));
        let server = fixture::Server::start(fixture::library);
        let active = fixture::Active::session(&server).await;
        assert!(playlist_item_playable(&item));
        music_sources::test_enable_jellyfin(false);
        assert!(!playlist_item_playable(&item));
        drop(active);
    }

    #[test]
    fn a_playlist_leaves_out_what_cannot_play_and_says_how_many() {
        let local = |id: &str| playing(id, MediaLocator::Local { uri: format!("album/{id}.flac") });
        let radio = |id: &str| playing(id, MediaLocator::Radio { station_id: id.into() });
        let list = |items: Vec<playlists::PlaylistItem>| Playlist { id: "list".into(), name: "Lista".into(), created_at: 1, updated_at: 1, items };
        let mixed = || list(vec![radio("a"), local("b"), radio("c"), local("d")]);
        let (kept, start, skipped) = playable_playlist(mixed(), None).unwrap();
        assert_eq!((kept.items.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), start, skipped), (vec!["b", "d"], None, 2));
        assert_eq!(playable_playlist(mixed(), Some(3)).unwrap().1.as_deref(), Some("d"));
        let refused = |value: Result<(Playlist, Option<String>, usize), String>| remote::public_error(&value.err().unwrap());
        assert_eq!(refused(playable_playlist(mixed(), Some(0))), "track_unavailable");
        assert_eq!(refused(playable_playlist(list(vec![radio("a")]), None)), "nothing_playable");
        assert_eq!(refused(playable_playlist(list(Vec::new()), None)), "unavailable");
        assert_eq!(remote::public_error(NO_PLAYABLE_PLAYLIST_ITEMS), "nothing_playable");
    }

    #[tokio::test]
    async fn a_jellyfin_server_that_does_not_answer_leaves_room_for_the_other_sources() {
        let patience = Patience::new(Duration::from_millis(40));
        let short = Duration::from_millis(120);
        let slow = || patience.read(short, std::future::pending::<Result<(), String>>());
        let started = Instant::now();
        // The Remote answers four requests at a time: two may wait for this server, the others are told at once.
        let (a, b, c, d) = tokio::join!(slow(), slow(), slow(), slow());
        assert!(started.elapsed() < Duration::from_secs(2));
        assert_eq!([a, b].map(|r| r.unwrap_err()), [jellyfin::OFFLINE; 2]);
        assert_eq!([c, d].map(|r| r.unwrap_err()), ["REMOTE_BUSY"; 2]);
        assert_eq!(patience.read(short, async { Ok(7) }).await.unwrap(), 7);
        // After one cover without an answer the next ones are not even asked for a while.
        assert!(patience.cover(short, std::future::pending::<Result<(), String>>()).await.is_err());
        let asked = std::sync::atomic::AtomicBool::new(false);
        let again = patience.cover(short, async { asked.store(true, std::sync::atomic::Ordering::Relaxed); Ok(()) }).await;
        assert_eq!((again.unwrap_err().as_str(), asked.load(std::sync::atomic::Ordering::Relaxed)), (jellyfin::OFFLINE, false));
    }

    /// The same connection, without connecting again: the lists, a genre and the covers.
    #[test]
    fn the_phone_reads_a_jellyfin_server_again_as_soon_as_it_is_back() {
        let server = fixture::Server::start(fixture::library);
        let mut cable = fixture::Cable::to(&server);
        let _active = tauri::async_runtime::block_on(fixture::Active::at(&cable.url()));
        let ask = ask(Phone::server(MusicServer::Jellyfin, "session"));
        let screens = || [ask("albums", &[("offset", "0")]).0, ask("artists", &[("offset", "0")]).0, ask("genres", &[("offset", "0")]).0, open_genre(&ask, "Samba").0];
        let cover = || tauri::async_runtime::block_on(MusicServer::Jellyfin.cover("session", &format!("{}.a1b2", fixture::ALBUM))).map(|image| image.is_some());
        assert_eq!((screens(), cover()), ([200; 4], Ok(true)));
        for _ in 0..2 {
            cable.cut();
            assert_eq!(ask("albums", &[("offset", "0")]), (409, serde_json::json!({"error": "source_offline"})));
            // Artists and genres read a moment ago stay in memory.
            assert_eq!(screens(), [409, 200, 200, 409]);
            assert!(cover().is_err());
            cable.mend();
            assert_eq!((screens(), cover()), ([200; 4], Ok(true)));
        }
    }

    #[tokio::test]
    async fn each_jellyfin_failure_has_its_own_message_on_the_phone() {
        let state = MediaState::default();
        let code = |result: Result<(Vec<RemoteLibraryAlbum>, usize), String>| remote::public_error(&result.err().unwrap());
        let ended = fixture::Server::start(|_| (401, "text/plain", Vec::new(), Vec::new()));
        let active = fixture::Active::session(&ended).await;
        assert_eq!(code(MusicServer::Jellyfin.album_page(&state, "session", ACCOUNT, 0, 36, None, None).await), "source_session");
        assert_eq!(code(MusicServer::Jellyfin.album_page(&state, "another", ACCOUNT, 0, 36, None, None).await), "changed");
        drop(ended);
        assert_eq!(code(MusicServer::Jellyfin.album_page(&state, "session", ACCOUNT, 0, 36, None, None).await), "source_offline");
        drop(active);
    }

    #[tokio::test]
    async fn nothing_of_the_jellyfin_server_reaches_the_phone_or_the_log_when_it_fails() {
        // This server puts the token and its own address in everything it answers.
        let server = fixture::Server::start(|request| {
            let private = format!("{} http://127.0.0.1/private {}", fixture::TOKEN, fixture::USER);
            match request.path.len() % 4 {
                0 => (500, "text/plain", private.into_bytes(), vec![]),
                1 => (404, "text/html", private.into_bytes(), vec![]),
                2 => (200, "application/json", format!("{{\"Items\": \"{private}\"}}").into_bytes(), vec![]),
                _ => (302, "text/plain", Vec::new(), vec![format!("Location: http://127.0.0.1/{}", fixture::TOKEN)]),
            }
        });
        let _active = fixture::Active::session(&server).await;
        let (jellyfin, state) = (MusicServer::Jellyfin, MediaState::default());
        let mut errors = Vec::new();
        errors.extend(jellyfin.album_page(&state, "session", ACCOUNT, 0, 36, None, None).await.err());
        errors.extend(jellyfin.categories("session", true, 0, 36).await.err());
        errors.extend(jellyfin.categories("session", false, 0, 36).await.err());
        errors.extend(jellyfin.detail("session", fixture::ALBUM).await.err());
        errors.extend(jellyfin.explore(&state, "session", ACCOUNT).await.err());
        errors.extend(jellyfin.search(&state, "session", ACCOUNT, "lata").await.err());
        errors.extend(jellyfin.song_cover("session", &fixture::song_id(1)).await.err());
        errors.extend(jellyfin.cover("session", fixture::ALBUM).await.err());
        assert!(errors.len() >= 7, "{errors:?}");
        for error in &errors {
            assert!(error.chars().all(|c| c.is_ascii_uppercase() || c == '_'), "a code, never a text of the server: {error}");
            opaque(&server, remote::public_error(error));
        }
    }

    /// Reads a real server, only reading: SONANTE_JELLYFIN_CHECK=<file>. Prints counts, never values.
    #[tokio::test]
    #[ignore]
    async fn the_remote_reads_a_real_jellyfin_server() {
        let session = fixture::RealSession::start().await;
        let (jellyfin, state, id, account) = (MusicServer::Jellyfin, MediaState::default(), session.connection.clone(), "e".repeat(64));
        let mut sent = Vec::new();
        let mut totals = Vec::new();
        for sort in ["recent", "name", "artist", "year"] {
            let (albums, total) = jellyfin.album_page(&state, &id, &account, 0, 36, Some(sort), None).await.unwrap();
            totals.push(total);
            sent.push(serde_json::to_string(&albums).unwrap());
        }
        assert!(totals.iter().all(|total| *total == totals[0] && *total > 0));
        let native = MusicServer::Jellyfin.data(&id, jellyfin::jellyfin_albums(id.clone(), String::new(), jellyfin::Sort::Recent, 0, Some(36), None).await.unwrap()).unwrap();
        let native = native["albums"].as_array().unwrap();
        let text = |album: &Value, field: &str| album[field].as_str().map(str::to_owned);
        let detail = jellyfin.detail(&id, &text(&native[0], "id").unwrap()).await.unwrap();
        let rows = jellyfin.rows("key", &id, &account, &detail).unwrap();
        let tracks = jellyfin.tracks(&id, &account, &detail).unwrap();
        assert_eq!(rows.len(), tracks.len());
        sent.push(serde_json::to_string(&rows).unwrap());
        let (artists, artist_total) = jellyfin.categories(&id, true, 0, 36).await.unwrap();
        let (genres, genre_total) = jellyfin.categories(&id, false, 0, 36).await.unwrap();
        let (found, result) = jellyfin.search(&state, &id, &account, &text(&native[0], "title").unwrap()).await.unwrap();
        assert!(!artists.is_empty() && !genres.is_empty() && !found.is_empty());
        sent.push(serde_json::to_string(&found).unwrap() + &result.to_string());
        let [suggested, added] = jellyfin.explore(&state, &id, &account).await.unwrap();
        sent.push(serde_json::to_string(&(&suggested, &added)).unwrap());
        let cover = native.iter().find_map(|album| text(album, "cover_id")).unwrap();
        let (kind, bytes) = jellyfin.cover(&id, &cover).await.unwrap().unwrap();
        assert!(kind.starts_with("image/") && !bytes.is_empty());
        assert!(sent.iter().all(|text| session.private.iter().all(|secret| !text.contains(secret.as_str()))));
        println!("Remote e Jellyfin real: {} álbuns, {artist_total} artistas, {genre_total} gêneros, {} faixas no primeiro, capa de {} bytes", totals[0], rows.len(), bytes.len());
        session.end().await;
    }
}
