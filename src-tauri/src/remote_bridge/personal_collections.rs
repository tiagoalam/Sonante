use super::*;
use sonante_sqlite_catalog::collections::{Collection, Member};
use std::sync::OnceLock;

type LocalSnapshot = OnceLock<Result<Arc<Vec<sqlite_library::LocalBrowserAlbumDto>>, String>>;

const ROOT: &str = "/api/v1/library/personal-collections";
const MEMBER_LIMIT: usize = 8;

#[derive(Clone)]
pub(super) struct AlbumSelection {
    member: Member,
    album: RemoteAlbumRef,
    source_current: Guard,
}

fn collection_key(collection: &Collection) -> String {
    remote::digest(
        format!(
            "sonante-remote-personal-collection-v1:{}:{}",
            collection.id, collection.created_ns
        )
        .as_bytes(),
    )
}

fn member_key(collection: &str, member: &Member) -> String {
    let binding = (&member.id, &member.source, &member.scope, &member.reference);
    remote::digest(
        &serde_json::to_vec(&("sonante-remote-collection-member-v1", collection, binding))
            .unwrap_or_default(),
    )
}

fn collection_revision(key: &str, updated_ns: i64, members: &[Member]) -> Result<String, String> {
    let members = members.iter().map(|member| member_key(key, member)).collect::<Vec<_>>();
    Ok(remote::digest(&serde_json::to_vec(&(key, updated_ns, members)).map_err(|_| "REMOTE_UNAVAILABLE")?))
}

#[derive(serde::Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum CollectionEdit {
    Add { collection: String, album: String },
    Move { collection: String, revision: String, item: String, target: String },
    Remove { collection: String, revision: String, item: String, confirmed: bool },
}

impl CollectionEdit {
    pub(crate) fn valid(&self) -> bool {
        match self {
            Self::Add { collection, album } => remote::opaque(collection) && remote::opaque(album),
            Self::Move { collection, revision, item, target } =>
                [collection, revision, item, target].iter().all(|value| remote::opaque(value)) && item != target,
            Self::Remove { collection, revision, item, confirmed } =>
                *confirmed && [collection, revision, item].iter().all(|value| remote::opaque(value)),
        }
    }
}

/// The member that must come right after `item` for it to take the place of `target`.
fn move_before(members: &[Member], item: usize, target: usize) -> Option<i64> {
    let next = if item < target { target + 1 } else { target };
    members.get(next).map(|member| member.id)
}

fn saved_label(value: &str, max: usize) -> String {
    // Unresolved rows can come from an imported SNB. Never present a locator
    // or credential-bearing URL from a saved display field.
    let decoded = urlencoding::decode(value).unwrap_or_else(|_| std::borrow::Cow::Borrowed(value));
    if decoded.contains("://")
        || decoded.split_whitespace().any(|part| part.starts_with('/'))
        || decoded.contains(":\\")
        || decoded.starts_with("\\\\")
    {
        return String::new();
    }
    clean(value, max)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CollectionPlay { collection: String, revision: String }

impl CollectionPlay {
    pub(crate) fn valid(&self) -> bool { remote::opaque(&self.collection) && remote::opaque(&self.revision) }
}

#[derive(serde::Serialize)]
pub(crate) struct CollectionPlayed { pub(crate) skipped_count: usize, pub(crate) unavailable_albums: usize }

impl Adapter {
    /// The tracks of one record of a collection, from whichever source it belongs to.
    fn collection_member_tracks(&self, member: &Member, current: &Guard, local: &LocalSnapshot) -> Result<Vec<crate::playlists::NewPlaylistItem>, String> {
        let album = self.project_collection_album(member, current, local).map_err(str::to_owned)?;
        let tracks = match self.album_selection(&album.id, current)?.0 {
            // Read from the catalog itself: the phone's limit of one album does not apply.
            RemoteAlbumRef::Local(selected) => tauri::async_runtime::block_on(async {
                let library = self.0.state::<SqliteLibraryState>().inner().clone();
                tauri::async_runtime::spawn_blocking(move || library.local_browser_album_tracks(&selected.id)).await
                    .map_err(|_| "unavailable".to_owned())?
            })?.into_iter().flat_map(|disc| disc.tracks).map(|item| {
                let locator = MediaLocator::Local { uri: item.path };
                crate::collection_play::item(locator, item.title.unwrap_or(item.name), item.artist.unwrap_or_default(), item.album.unwrap_or_default(), item.duration)
            }).collect(),
            _ => self.album_tracks(&album.id, current)?.0.into_iter().filter_map(|track| {
                Some(crate::collection_play::item(track.media_locator?, track.title, track.artist, track.album, track.duration))
            }).collect(),
        };
        Ok(tracks)
    }
    /// Reads every record and plays them as one playlist, with its way of skipping.
    pub(super) async fn play_collection(&self, id: i64, revision: Option<(String, String)>, intent: Option<String>, guard: Option<Guard>) -> Result<CollectionPlayed, String> {
        let current: Guard = guard.clone().unwrap_or_else(|| Arc::new(|| true));
        // Admitted before the records are read: whatever is asked afterwards wins.
        let intent = {
            let audio = self.0.state::<crate::AudioState>();
            let transactions = self.0.state::<crate::ConfigTransactionState>();
            crate::admit_or_validate_playback(&audio.0, &transactions, intent)?
        };
        let (app, reading) = (self.0.clone(), current.clone());
        let (name, albums) = tauri::async_runtime::spawn_blocking(move || {
            let library = app.state::<SqliteLibraryState>().inner().clone();
            let collection = library.remote_collections()?.into_iter().find(|collection| collection.id == id).ok_or("COLLECTION_NOT_FOUND")?;
            let members = library.remote_collection_members(collection.id)?;
            if let Some((key, revision)) = revision {
                if collection_revision(&key, collection.updated_ns, &members)? != revision { return Err("REMOTE_CHANGED".to_owned()); }
            }
            let local = LocalSnapshot::new();
            let adapter = Adapter(app.clone());
            let mut albums = Vec::with_capacity(members.len());
            for member in &members {
                if !reading() { return Err("REMOTE_CHANGED".into()); }
                albums.push(adapter.collection_member_tracks(member, &reading, &local).ok());
            }
            Ok::<_, String>((collection.name, albums))
        }).await.map_err(|_| "COLLECTION_UNAVAILABLE".to_owned())??;
        let (tracks, unavailable_albums) = crate::collection_play::join(albums)?;
        let playlist = crate::collection_play::playable(name, tracks);
        let result = crate::play_saved_playlist(&self.0, Some(intent), None, false, guard, || Ok(playlist)).await?;
        Ok(CollectionPlayed { skipped_count: result.skipped_count, unavailable_albums })
    }
    pub(super) fn personal_collection_play(&self, body: &[u8], current: Guard) -> Result<serde_json::Value, String> {
        let request: CollectionPlay = serde_json::from_slice(body).map_err(|_| "REMOTE_INVALID")?;
        if !request.valid() { return Err("REMOTE_INVALID".into()); }
        let id = self.0.state::<SqliteLibraryState>().remote_collections()?.into_iter()
            .find(|collection| collection_key(collection) == request.collection).ok_or("REMOTE_CHANGED")?.id;
        let played = tauri::async_runtime::block_on(self.play_collection(id, Some((request.collection, request.revision)), None, Some(current)));
        let skipped = done_unsaved(played)?.map_or((0, 0), |played| (played.skipped_count, played.unavailable_albums));
        Ok(serde_json::json!({"accepted": true, "skippedCount": skipped.0, "unavailableAlbums": skipped.1}))
    }

    pub(super) fn personal_collection_edit(&self, body: &[u8], current: Guard) -> Result<serde_json::Value, String> {
        let edit: CollectionEdit = serde_json::from_slice(body).map_err(|_| "REMOTE_INVALID")?;
        if !edit.valid() { return Err("REMOTE_INVALID".into()); }
        let library = self.0.state::<SqliteLibraryState>();
        let (CollectionEdit::Add { collection: key, .. } | CollectionEdit::Move { collection: key, .. } | CollectionEdit::Remove { collection: key, .. }) = &edit;
        let collection = library.remote_collections()?.into_iter()
            .find(|collection| collection_key(collection) == *key).ok_or("REMOTE_CHANGED")?;
        let position = |revision: &str, wanted: &[&str]| -> Result<(Vec<Member>, Vec<usize>), String> {
            let members = library.remote_collection_members(collection.id)?;
            if collection_revision(key, collection.updated_ns, &members)? != revision { return Err("REMOTE_CHANGED".into()); }
            let found = wanted.iter().map(|wanted| members.iter().position(|member| member_key(key, member) == *wanted).ok_or("REMOTE_CHANGED"))
                .collect::<Result<Vec<_>, _>>()?;
            Ok((members, found))
        };
        let added = match &edit {
            CollectionEdit::Add { album, .. } => {
                // An album opened from a collection has an ID of its own, which is not accepted here.
                let album = known_album(self.0.state::<MediaState>().inner(), album)?;
                let result = match album {
                    RemoteAlbumRef::Local(album) => library.remote_collection_add_local(collection.id, &album.id, &current),
                    RemoteAlbumRef::Plex(album) => {
                        let client = self.0.state::<PlexState>().0.lock().map_err(|_| "REMOTE_BUSY")?.clone();
                        let (server, section) = album.server_id.as_deref().zip(album.library_id.as_deref()).ok_or("REMOTE_CHANGED")?;
                        let member = tauri::async_runtime::block_on(client.collection_album(server, section, &album.rating_key))
                            .map_err(|_| "REMOTE_UNAVAILABLE")?;
                        library.remote_collection_add(collection.id, member, &current)
                    }
                    RemoteAlbumRef::Server { server, connection_id, account_id, id, .. } => {
                        let member = tauri::async_runtime::block_on(async {
                            match server {
                                MusicServer::Jellyfin => crate::jellyfin::collection_capture(&connection_id, &account_id, &id).await,
                                MusicServer::Subsonic => navidrome::collection_capture(&connection_id, &account_id, &id).await,
                            }
                        })?;
                        library.remote_collection_add(collection.id, member, &current)
                    }
                };
                match result {
                    Ok(_) => true,
                    Err(error) if error == "COLLECTION_DUPLICATE_MEMBER" => false,
                    Err(error) if error == "COLLECTION_NOT_FOUND" => return Err("REMOTE_CHANGED".into()),
                    Err(error) => return Err(error),
                }
            }
            CollectionEdit::Move { revision, item, target, .. } => {
                let (members, found) = position(revision, &[item, target])?;
                library.remote_collection_move(collection.id, members[found[0]].id, move_before(&members, found[0], found[1]), &current)?;
                false
            }
            CollectionEdit::Remove { revision, item, .. } => {
                let (members, found) = position(revision, &[item])?;
                library.remote_collection_remove(collection.id, members[found[0]].id, &current)?;
                false
            }
        };
        Ok(serde_json::json!({ "accepted": true, "id": key, "added": added }))
    }

    pub(super) fn personal_collections(
        &self,
        path: &str,
        current: &Guard,
    ) -> Result<serde_json::Value, String> {
        let (endpoint, _) = path.split_once('?').unwrap_or((path, ""));
        let (source, offset, limit) = parse_page_params(path, false, false)?;
        if source.is_some() {
            return Err("REMOTE_INVALID".into());
        }
        let library = self.0.state::<SqliteLibraryState>();
        let collections = library.remote_collections()?;
        if endpoint == ROOT {
            let total = collections.len();
            let items = collections.iter().skip(offset).take(limit).map(|collection| serde_json::json!({
                "id": collection_key(collection), "name": saved_label(&collection.name, 256),
            })).collect::<Vec<_>>();
            return Ok(serde_json::to_value(RemotePage {
                items,
                offset,
                limit,
                total,
            })
            .map_err(|_| "REMOTE_UNAVAILABLE")?);
        }
        let key = endpoint
            .strip_prefix(ROOT)
            .and_then(|value| value.strip_prefix('/'))
            .ok_or("REMOTE_INVALID")?;
        if !remote::opaque(key) || limit > MEMBER_LIMIT {
            return Err("REMOTE_INVALID".into());
        }
        let collection = collections
            .iter()
            .find(|collection| collection_key(collection) == key)
            .ok_or("REMOTE_CHANGED")?;
        let media = self.0.state::<MediaState>();
        let _read = media
            .collection_read
            .try_lock()
            .map_err(|_| "REMOTE_BUSY")?;
        let members = library.remote_collection_members(collection.id)?;
        let total = members.len();
        let revision = collection_revision(key, collection.updated_ns, &members)?;
        let items = tauri::async_runtime::block_on(async {
            let local = Arc::new(LocalSnapshot::new());
            let workers = members.into_iter().skip(offset).take(limit).map(|member| {
                let local = local.clone();
                let app = self.0.clone();
                let current = current.clone();
                let id = member_key(key, &member);
                tauri::async_runtime::spawn_blocking(move || {
                    let status = if current() { Adapter(app).project_collection_album(&member, &current, &local) } else { Err("unavailable") };
                    let (album, status) = match status {
                        Ok(album) => (Some(album), "available"),
                        Err(status) => (None, status),
                    };
                    serde_json::json!({
                        "id": id,
                        "title": saved_label(&member.title, 512),
                        "artist": member.artist.as_deref().map(|artist| saved_label(artist, 512)).unwrap_or_default(),
                        "source": match member.source.as_str() {
                            "local" => "Local", "plex" => "Plex", "subsonic" => "Subsonic", "jellyfin" => "Jellyfin", _ => "",
                        },
                        "status": status, "album": album,
                    })
                })
            }).collect::<Vec<_>>();
            let mut items = Vec::with_capacity(workers.len());
            for worker in workers {
                items.push(worker.await.map_err(|_| "REMOTE_UNAVAILABLE")?);
            }
            Ok::<_, String>(items)
        })?;
        if !current() {
            return Err("REMOTE_CHANGED".into());
        }
        Ok(serde_json::json!({
            "id": key, "name": saved_label(&collection.name, 256), "revision": revision,
            "items": items, "offset": offset, "limit": limit, "total": total,
        }))
    }

    fn project_collection_album(
        &self,
        member: &Member,
        current: &Guard,
        local: &LocalSnapshot,
    ) -> Result<RemoteLibraryAlbum, &'static str> {
        let library = self.0.state::<SqliteLibraryState>();
        let media = self.0.state::<MediaState>();
        let (mut album, source_current): (_, Guard) = match member.source.as_str() {
            "local" => {
                let (id, source_id, generation) = library.remote_local_collection_target(member)?;
                let albums = local
                    .get_or_init(|| local_album_snapshot(&self.0, &media))
                    .as_ref()
                    .map_err(|_| "unavailable")?;
                let album = albums
                    .iter()
                    .find(|item| item.id == id)
                    .ok_or("unavailable")?;
                let library = library.inner().clone();
                let check = Arc::new(move || {
                    music_sources::local()
                        && library.remote_collection_source_current(source_id, generation)
                });
                (
                    project_album(&media, album).map_err(|_| "unavailable")?,
                    check,
                )
            }
            "plex" => {
                let ((server, section), rating) = member
                    .scope
                    .strip_prefix("v1:")
                    .and_then(|scope| scope.split_once(':'))
                    .zip(member.reference.strip_prefix("v1:"))
                    .ok_or("unresolved")?;
                let client = self
                    .0
                    .state::<PlexState>()
                    .0
                    .lock()
                    .map_err(|_| "unavailable")?
                    .clone();
                let generation = client
                    .remote_collection_session(server)
                    .ok_or("unavailable")?;
                let album = tauri::async_runtime::block_on(client.get_album_metadata(rating))
                    .map_err(|_| "unavailable")?;
                if album.server_id.as_deref() != Some(server)
                    || album.library_id.as_deref() != Some(section)
                {
                    return Err("unresolved");
                }
                let server = server.to_owned();
                let check =
                    Arc::new(move || client.remote_collection_session(&server) == Some(generation));
                (
                    remember_plex_album(&media, &album).map_err(|_| "unavailable")?,
                    check,
                )
            }
            "subsonic" | "jellyfin" => {
                let server = if member.source == "jellyfin" { MusicServer::Jellyfin } else { MusicServer::Subsonic };
                let resolved = tauri::async_runtime::block_on(async {
                    match server {
                        MusicServer::Jellyfin => crate::jellyfin::collection_resolve_target(&member.scope, &member.reference).await,
                        MusicServer::Subsonic => navidrome::collection_resolve_target(&member.scope, &member.reference).await,
                    }
                })?;
                let value = resolved.remote_album.map_err(|_| "unavailable")?;
                (
                    server.remember(
                        &media,
                        &resolved.connection_id,
                        &resolved.account_id,
                        &value,
                    )
                    .map_err(|_| "unavailable")?,
                    resolved.current,
                )
            }
            _ => return Err("unresolved"),
        };
        if !current() {
            return Err("unavailable");
        }

        let reference = known_album(&media, &album.id).map_err(|_| "unavailable")?;
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|_| "unavailable")?;
        let id = remote::digest(&bytes);
        let mut aliases = media.collection_albums.lock().map_err(|_| "unavailable")?;
        if aliases.len() >= 512 {
            if let Some(oldest) = aliases.keys().next().cloned() {
                aliases.remove(&oldest);
            }
        }
        aliases.insert(
            id.clone(),
            AlbumSelection {
                member: member.clone(),
                album: reference,
                source_current,
            },
        );
        album.artwork = id.clone();
        album.id = id;
        album.playlistable = false;
        Ok(album)
    }

    pub(super) fn album_selection(
        &self,
        key: &str,
        current: &Guard,
    ) -> Result<(RemoteAlbumRef, Guard, Option<AlbumSelection>), String> {
        let media = self.0.state::<MediaState>();
        let selection = media
            .collection_albums
            .lock()
            .map_err(|_| "REMOTE_BUSY")?
            .get(key)
            .cloned();
        let Some(selection) = selection else {
            return Ok((known_album(&media, key)?, current.clone(), None));
        };
        let session = current.clone();
        let library = self.0.state::<SqliteLibraryState>().inner().clone();
        let bound = selection.clone();
        let current: Guard = Arc::new(move || {
            session()
                && (bound.source_current)()
                && library.remote_collection_member_matches(&bound.member)
        });
        if !current() {
            return Err("REMOTE_CHANGED".into());
        }
        Ok((selection.album.clone(), current, Some(selection)))
    }

    pub(super) fn revalidate_collection_album(
        &self,
        selection: Option<&AlbumSelection>,
        current: &Guard,
    ) -> Result<(), String> {
        if !current() {
            return Err("REMOTE_CHANGED".into());
        }
        if let Some(selection) = selection {
            match &selection.album {
                RemoteAlbumRef::Local(album) => {
                    let library = self.0.state::<SqliteLibraryState>();
                    if !library
                        .remote_local_collection_target(&selection.member)
                        .is_ok_and(|(id, _, _)| id == album.id)
                    {
                        return Err("REMOTE_CHANGED".into());
                    }
                }
                RemoteAlbumRef::Plex(album) => {
                    let client = self
                        .0
                        .state::<PlexState>()
                        .0
                        .lock()
                        .map_err(|_| "REMOTE_BUSY")?
                        .clone();
                    let latest = tauri::async_runtime::block_on(
                        client.get_album_metadata(&album.rating_key),
                    )?;
                    if latest.server_id != album.server_id || latest.library_id != album.library_id
                    {
                        return Err("REMOTE_CHANGED".into());
                    }
                }
                RemoteAlbumRef::Server { .. } => {}
            }
        }
        if !current() {
            return Err("REMOTE_CHANGED".into());
        }
        Ok(())
    }
}

pub(super) fn scoped_projection(
    projected: RemoteLibraryAlbum,
    key: &str,
    selection: Option<&AlbumSelection>,
) -> Result<serde_json::Value, String> {
    let mut value = serde_json::to_value(projected).map_err(|_| "REMOTE_UNAVAILABLE")?;
    if selection.is_some() {
        value["id"] = serde_json::json!(key);
        value["artwork"] = serde_json::json!(key);
        value["playlistable"] = serde_json::json!(false);
        value
            .as_object_mut()
            .ok_or("REMOTE_UNAVAILABLE")?
            .remove("favorite");
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(id: i64) -> Member {
        Member { id, collection_id: 1, source: "jellyfin".into(), scope: format!("v1:{}", "a".repeat(64)), reference: format!("v1:{id:032x}"),
            title: "Da lata".into(), artist: None, position: id }
    }

    #[test]
    fn moving_an_album_takes_the_place_of_the_other_one() {
        let members = [member(1), member(2), member(3)];
        assert_eq!(move_before(&members, 0, 1), Some(3), "down by one");
        assert_eq!(move_before(&members, 0, 2), None, "to the end");
        assert_eq!(move_before(&members, 2, 1), Some(2), "up by one");
        assert_eq!(move_before(&members, 2, 0), Some(1), "to the start");
    }

    #[test]
    fn the_revision_follows_the_order_and_never_carries_a_reference() {
        let key = "c".repeat(64);
        let revision = |order: &[i64]| collection_revision(&key, 7, &order.iter().map(|id| member(*id)).collect::<Vec<_>>()).unwrap();
        assert_ne!(revision(&[1, 2]), revision(&[2, 1]));
        assert!(remote::opaque(&revision(&[1])) && remote::opaque(&member_key(&key, &member(1))));
    }

    #[test]
    fn edits_need_opaque_ids_a_revision_and_a_confirmed_removal() {
        let (a, b) = ("a".repeat(64), "b".repeat(64));
        let valid = |value: serde_json::Value| serde_json::from_value::<CollectionEdit>(value).is_ok_and(|edit| edit.valid());
        assert!(valid(serde_json::json!({"action":"add","collection":a,"album":b})));
        assert!(valid(serde_json::json!({"action":"move","collection":a,"revision":a,"item":a,"target":b})));
        assert!(valid(serde_json::json!({"action":"remove","collection":a,"revision":a,"item":b,"confirmed":true})));
        for refused in [
            serde_json::json!({"action":"add","collection":a,"album":"/music/album"}),
            serde_json::json!({"action":"add","collection":a,"album":b,"reference":"v1:x"}),
            serde_json::json!({"action":"move","collection":a,"revision":a,"item":a,"target":a}),
            serde_json::json!({"action":"move","collection":a,"item":a,"target":b}),
            serde_json::json!({"action":"remove","collection":a,"revision":a,"item":b,"confirmed":false}),
            serde_json::json!({"action":"delete","collection":a}),
        ] { assert!(!valid(refused.clone()), "{refused}"); }
    }
}
