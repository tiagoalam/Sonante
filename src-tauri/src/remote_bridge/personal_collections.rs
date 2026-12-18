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

impl Adapter {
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
        let revision = remote::digest(
            &serde_json::to_vec(&(
                key,
                collection.updated_ns,
                members
                    .iter()
                    .map(|member| member_key(key, member))
                    .collect::<Vec<_>>(),
            ))
            .map_err(|_| "REMOTE_UNAVAILABLE")?,
        );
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
                            "local" => "Local", "plex" => "Plex", "subsonic" => "Subsonic", _ => "",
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
            "subsonic" => {
                let resolved = tauri::async_runtime::block_on(
                    navidrome::collection_resolve_target(&member.scope, &member.reference),
                )?;
                let value = resolved.remote_album.map_err(|_| "unavailable")?;
                (
                    remember_navidrome_album(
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
                RemoteAlbumRef::Navidrome { .. } => {}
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
