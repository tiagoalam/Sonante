use super::*;

pub(super) fn occurrence(revision: &str, index: usize) -> String {
    remote::digest(format!("sonante-remote-queue-occurrence-v1:{revision}:{index}").as_bytes())
}

fn queue_action(
    index: &QueueArtworkIndex,
    command: &Command,
) -> Result<(String, audio::QueueEditAction), String> {
    use audio::QueueEditAction;
    let lookup = |id: &String| index.occurrences.get(id).copied().ok_or("REMOTE_CHANGED");
    let (revision, edit) = match command {
        Command::QueueRemove {
            occurrence,
            revision,
        } => (
            revision,
            QueueEditAction::Remove {
                index: lookup(occurrence)?,
            },
        ),
        Command::QueueNext {
            occurrence,
            revision,
        } => (
            revision,
            QueueEditAction::Next {
                index: lookup(occurrence)?,
            },
        ),
        Command::QueueMove {
            occurrence,
            target,
            revision,
        } => (
            revision,
            QueueEditAction::Move {
                from: lookup(occurrence)?,
                to: lookup(target)?,
            },
        ),
        _ => return Err("REMOTE_INVALID".into()),
    };
    if queue_wire_revision(&index.revision) != *revision {
        return Err("QUEUE_EDIT_CHANGED".into());
    }
    Ok((index.revision.clone(), edit))
}

pub(super) fn edit_queue(app: &AppHandle, command: Command, current: &Guard) -> Result<(), String> {
    let media = app.state::<MediaState>();
    let (revision, action) = {
        let index = media.queue_art.lock().map_err(|_| "REMOTE_BUSY")?;
        queue_action(&index, &command)?
    };
    let audio = app.state::<AudioState>();
    let transactions = app.state::<ConfigTransactionState>();
    let token = crate::admit_or_validate_playback(&audio.0, &transactions, None)?;
    if crate::initial_playback_context(&transactions, Some(&token))?.is_some() {
        return Err("REMOTE_BUSY".into());
    }
    let _permit = crate::begin_volume_transaction(&transactions)?;
    if transactions.shutdown_requested() || transactions.shutdown_started() {
        return Err("REMOTE_BUSY".into());
    }
    transactions.manual_check_playback.admit()?;
    let mut engine = audio.0.lock().map_err(|_| "REMOTE_BUSY")?;
    engine.validate_playback_intent(&token)?;
    // edit_queue verifies the actual MPD revision before selecting occurrence IDs.
    remote::authorized_effect(current, || engine.edit_queue(&revision, action))
}

#[derive(serde::Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum PlaylistEdit {
    Create {
        name: String,
    },
    Rename {
        playlist: String,
        revision: String,
        name: String,
    },
    Delete {
        playlist: String,
        revision: String,
        confirmed: bool,
    },
    Remove {
        playlist: String,
        revision: String,
        item: String,
    },
    Move {
        playlist: String,
        revision: String,
        item: String,
        target: String,
    },
    Add {
        playlist: String,
        revision: String,
        album: String,
        track: Option<String>,
        index: Option<usize>,
    },
}

impl PlaylistEdit {
    fn selection(&self) -> Option<(&str, &str)> {
        match self {
            Self::Create { .. } => None,
            Self::Rename {
                playlist, revision, ..
            }
            | Self::Delete {
                playlist, revision, ..
            }
            | Self::Remove {
                playlist, revision, ..
            }
            | Self::Move {
                playlist, revision, ..
            }
            | Self::Add {
                playlist, revision, ..
            } => Some((playlist, revision)),
        }
    }

    pub(crate) fn valid(&self) -> bool {
        if self.selection().is_some_and(|(playlist, revision)| {
            !remote::opaque(playlist) || !remote::opaque(revision)
        }) {
            return false;
        }
        match self {
            Self::Create { name } | Self::Rename { name, .. } => {
                !name.trim().is_empty()
                    && name.chars().count() <= 128
                    && !name.chars().any(char::is_control)
            }
            Self::Delete { confirmed, .. } => *confirmed,
            Self::Remove { item, .. } => remote::opaque(item),
            Self::Move { item, target, .. } => {
                remote::opaque(item) && remote::opaque(target) && item != target
            }
            Self::Add {
                album,
                track,
                index,
                ..
            } => remote::opaque(album) && remote::valid_track_selection(*index, track.as_deref()),
        }
    }
}

impl Adapter {
    pub(super) fn playlist_edit(
        &self,
        body: &[u8],
        current: Guard,
    ) -> Result<serde_json::Value, String> {
        let edit: PlaylistEdit = serde_json::from_slice(body).map_err(|_| "REMOTE_INVALID")?;
        if !edit.valid() {
            return Err("REMOTE_INVALID".into());
        }
        let items = if let PlaylistEdit::Add {
            album,
            track,
            index,
            ..
        } = &edit
        {
            self.selected_tracks(album, *index, track.as_deref(), &current)?
                .into_iter()
                .map(|track| {
                    Ok(playlists::NewPlaylistItem {
                        media_locator: track.media_locator.ok_or("REMOTE_UNAVAILABLE")?,
                        metadata: playlists::PlaylistItemMetadata {
                            title: track.title,
                            artist: track.artist,
                            album: track.album,
                            duration: track.duration,
                        },
                    })
                })
                .collect::<Result<Vec<_>, String>>()?
        } else {
            Vec::new()
        };
        let media = self.0.state::<MediaState>();
        let state = self.0.state::<PlaylistState>();
        let store = state.0.lock().map_err(|_| "REMOTE_BUSY")?;
        let id = remote::authorized_effect(&current, || {
            apply_playlist_edit(&store, &media, edit, items)
        })?;
        Ok(serde_json::json!({"accepted": true, "id": id}))
    }
}

// All callers hold PlaylistState while comparing the revision and committing
// through the same store used by desktop editors.
fn apply_playlist_edit(
    store: &PlaylistStore,
    media: &MediaState,
    edit: PlaylistEdit,
    items: Vec<playlists::NewPlaylistItem>,
) -> Result<String, String> {
    if let PlaylistEdit::Create { name } = &edit {
        return remember_playlist(media, &store.create(name)?.id);
    }
    let (key, revision) = edit.selection().ok_or("REMOTE_INVALID")?;
    let id = known_playlist(media, key)?;
    let playlist = store.get(&id)?;
    if playlist_revision(&playlist) != revision {
        return Err("REMOTE_CHANGED".into());
    }
    let position = |key: &str| {
        playlist
            .items
            .iter()
            .position(|item| playlist_item_key(&id, &item.id) == key)
            .ok_or("REMOTE_CHANGED")
    };
    match &edit {
        PlaylistEdit::Create { .. } => return Err("REMOTE_INVALID".into()),
        PlaylistEdit::Rename { name, .. } => {
            store.rename(&id, name)?;
        }
        PlaylistEdit::Delete { .. } => {
            store.delete(&id)?;
        }
        PlaylistEdit::Remove { item, .. } => {
            store.remove_item(&id, &playlist.items[position(item)?].id)?;
        }
        PlaylistEdit::Move { item, target, .. } => {
            let (from, to) = (position(item)?, position(target)?);
            let mut order: Vec<_> = playlist.items.iter().map(|item| item.id.clone()).collect();
            let moved = order.remove(from);
            order.insert(to, moved);
            store.reorder_items(&id, &order)?;
        }
        PlaylistEdit::Add { .. } => {
            store.add_items(&id, items)?;
        }
    }
    Ok(key.to_owned())
}

pub(super) fn track_id(album: &str, locator: &audio::MediaLocator) -> String {
    remote::digest(
        &serde_json::to_vec(&("remote-album-track-v1", album, locator)).unwrap_or_default(),
    )
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TrackFavorite {
    album: String,
    track: String,
    enabled: bool,
}

impl TrackFavorite {
    pub(crate) fn valid(&self) -> bool {
        remote::opaque(&self.album) && remote::opaque(&self.track)
    }
}

impl Adapter {
    pub(super) fn current_navigation(
        &self,
        path: &str,
        current: &Guard,
    ) -> Result<serde_json::Value, String> {
        let params = super::query_parameters(path)?;
        if params.len() != 1 { return Err("REMOTE_INVALID".into()); }
        let expected = params.get("media").filter(|value| remote::opaque(value)).ok_or("REMOTE_INVALID")?;
        let snapshot = tauri::async_runtime::block_on(crate::get_mpd_status_snapshot(self.0.clone(), None))?;
        let playback = snapshot.playback.as_ref().filter(|status| status.snapshot_consistent && status.playback_error.is_none()).ok_or("REMOTE_CHANGED")?;
        if key(&playback.current_media) != *expected || !current() { return Err("REMOTE_CHANGED".into()); }
        let media_state = self.0.state::<MediaState>();
        let album = match playback.current_media.clone() {
            Some(CurrentMedia::Local { uri, .. }) if SqliteLibraryState::is_sqlite_track_locator(&uri)
                || SqliteLibraryState::is_sqlite_sacd_locator(&uri) => {
                let id = self.0.state::<SqliteLibraryState>().album_for_track(&uri)?;
                id.and_then(|id| local_album_snapshot(&self.0, &media_state).ok()?.iter().find(|album| album.id == id).cloned())
                    .map(|album| project_album(&media_state, &album)).transpose()?
            }
            Some(CurrentMedia::Plex { server_id, part_key, queue_index }) if music_sources::plex() => {
                let queue = tauri::async_runtime::block_on(crate::get_queue_edit_snapshot(self.0.clone()))?;
                let track = queue.tracks.get(queue_index).ok_or("REMOTE_CHANGED")?;
                let Some(audio::MediaLocator::Plex { server_id: locator_server, part_key: locator_part, .. }) = track.media_locator.as_ref() else {
                    return Err("REMOTE_CHANGED".into());
                };
                if locator_server != &server_id || locator_part != &part_key { return Err("REMOTE_CHANGED".into()); }
                let client = self.0.state::<PlexState>().0.lock().map_err(|_| "REMOTE_BUSY")?.clone();
                if !client.navigation_server_is_selected(&server_id) { return Err("REMOTE_CHANGED".into()); }
                let navigation = tauri::async_runtime::block_on(client.resolve_track_navigation(&track.media_locator.clone().ok_or("REMOTE_CHANGED")?))?;
                if navigation.album.server_id.as_deref() != Some(server_id.as_str()) { return Err("REMOTE_CHANGED".into()); }
                Some(remember_plex_album(&media_state, &navigation.album)?)
            }
            Some(CurrentMedia::Navidrome { connection_id, song_id, .. }) if music_sources::navidrome() => {
                let (active, account) = navidrome_context(&self.0)?.ok_or("REMOTE_SOURCE_DISABLED")?;
                if active != connection_id { return Err("REMOTE_CHANGED".into()); }
                let locator = audio::MediaLocator::Navidrome { connection_id: connection_id.clone(), song_id: song_id.clone(), account_id: Some(account.clone()) };
                let navigation = tauri::async_runtime::block_on(crate::navidrome::navidrome_song_navigation(self.0.clone(), locator))?;
                if navigation.account_id != account { return Err("REMOTE_CHANGED".into()); }
                let detail = tauri::async_runtime::block_on(navidrome::navidrome_album(connection_id.clone(), navigation.album_id))?;
                let detail = navidrome::remote_data(&connection_id, detail)?;
                let album_value = detail.get("album").ok_or("REMOTE_UNAVAILABLE")?;
                Some(remember_navidrome_album(&media_state, &connection_id, &account, album_value)?)
            }
            _ => None,
        };
        let latest = tauri::async_runtime::block_on(crate::get_mpd_status_snapshot(self.0.clone(), None))?;
        if latest.playback.as_ref().is_none_or(|status| key(&status.current_media) != *expected) || !current() {
            return Err("REMOTE_CHANGED".into());
        }
        Ok(serde_json::json!({"album":album}))
    }

    pub(super) fn current_track_favorite(
        &self,
        path: &str,
        current: &Guard,
    ) -> Result<serde_json::Value, String> {
        let params = super::query_parameters(path)?;
        if params.len() != 1 { return Err("REMOTE_INVALID".into()); }
        let expected = params.get("media").filter(|value| remote::opaque(value)).ok_or("REMOTE_INVALID")?;
        let snapshot = tauri::async_runtime::block_on(crate::get_mpd_status_snapshot(self.0.clone(), None))?;
        let playback = snapshot.playback.as_ref().filter(|status| status.snapshot_consistent && status.playback_error.is_none()).ok_or("REMOTE_CHANGED")?;
        if key(&playback.current_media) != *expected || !current() { return Err("REMOTE_CHANGED".into()); }
        let Some(CurrentMedia::Navidrome { connection_id, song_id, .. }) = playback.current_media.clone() else {
            return Ok(serde_json::json!({"supported":false}));
        };
        let (active_connection, account_id) = navidrome_context(&self.0)?.ok_or("REMOTE_SOURCE_DISABLED")?;
        if active_connection != connection_id { return Err("REMOTE_CHANGED".into()); }
        let locator = audio::MediaLocator::Navidrome {
            connection_id: connection_id.clone(), account_id: Some(account_id.clone()), song_id: song_id.clone(),
        };
        let navigation = tauri::async_runtime::block_on(crate::navidrome::navidrome_song_navigation(self.0.clone(), locator))?;
        if navigation.account_id != account_id { return Err("REMOTE_CHANGED".into()); }
        let detail = tauri::async_runtime::block_on(navidrome::navidrome_album(connection_id.clone(), navigation.album_id))?;
        let detail = navidrome::remote_data(&connection_id, detail)?;
        let album_value = detail.get("album").ok_or("REMOTE_UNAVAILABLE")?;
        let songs = detail.get("songs").and_then(serde_json::Value::as_array).filter(|songs| songs.len() <= 500).ok_or("REMOTE_UNAVAILABLE")?;
        let (index, song) = songs.iter().enumerate().find(|(_, song)| song.get("id").and_then(serde_json::Value::as_str) == Some(song_id.as_str())).ok_or("REMOTE_CHANGED")?;
        let album = remember_navidrome_album(self.0.state::<MediaState>().inner(), &connection_id, &account_id, album_value)?;
        let locator = audio::MediaLocator::Navidrome { connection_id, account_id: Some(account_id), song_id };
        let track = track_id(&album.id, &locator);
        let latest = tauri::async_runtime::block_on(crate::get_mpd_status_snapshot(self.0.clone(), None))?;
        if latest.playback.as_ref().is_none_or(|status| key(&status.current_media) != *expected) || !current() {
            return Err("REMOTE_CHANGED".into());
        }
        Ok(serde_json::json!({"supported":true,"album":album.id,"track":track,"favorite":song.get("starred").and_then(serde_json::Value::as_bool).unwrap_or(false),"index":index}))
    }

    pub(super) fn track_favorite(
        &self,
        body: &[u8],
        current: Guard,
    ) -> Result<serde_json::Value, String> {
        let request: TrackFavorite = serde_json::from_slice(body).map_err(|_| "REMOTE_INVALID")?;
        if !request.valid() {
            return Err("REMOTE_INVALID".into());
        }
        if !matches!(
            known_album(self.0.state::<MediaState>().inner(), &request.album)?,
            RemoteAlbumRef::Navidrome { .. }
        ) {
            return Err("REMOTE_UNAVAILABLE".into());
        }
        let locator = self
            .album_tracks(&request.album, &current)?
            .into_iter()
            .filter_map(|track| track.media_locator)
            .find(|locator| track_id(&request.album, locator) == request.track)
            .ok_or("REMOTE_CHANGED")?;
        let audio::MediaLocator::Navidrome {
            connection_id,
            account_id: Some(account),
            song_id,
        } = locator
        else {
            return Err("REMOTE_CHANGED".into());
        };
        navidrome::set_remote_song_star(
            &connection_id,
            &account,
            &song_id,
            request.enabled,
            &current,
        )?;
        Ok(serde_json::json!({"accepted":true,"favorite":request.enabled}))
    }

    pub(super) fn favorite_tracks(
        &self,
        path: &str,
        current: &Guard,
    ) -> Result<serde_json::Value, String> {
        let (source, offset, limit) = parse_page_params(path, true, false)?;
        if source.as_deref() != Some("navidrome") || limit != 8 {
            return Err("REMOTE_INVALID".into());
        }
        let (connection, account) = navidrome_context(&self.0)?.ok_or("REMOTE_SOURCE_DISABLED")?;
        let (ids, total) =
            tauri::async_runtime::block_on(navidrome::remote_starred(&connection, offset, limit))?;
        let mut items = Vec::new();
        let mut cache = HashMap::new();
        let media = self.0.state::<MediaState>();
        for (album_id, song_id) in ids {
            if !current() {
                return Err("REMOTE_CHANGED".into());
            }
            if !cache.contains_key(&album_id) {
                let detail = tauri::async_runtime::block_on(navidrome::navidrome_album(
                    connection.clone(),
                    album_id.clone(),
                ))?;
                cache.insert(
                    album_id.clone(),
                    navidrome::remote_data(&connection, detail)?,
                );
            }
            let detail = &cache[&album_id];
            let songs = detail["songs"]
                .as_array()
                .filter(|s| s.len() <= 500)
                .ok_or("REMOTE_UNAVAILABLE")?;
            let (index, song) = songs
                .iter()
                .enumerate()
                .find(|(_, s)| s["id"].as_str() == Some(&song_id))
                .ok_or("REMOTE_CHANGED")?;
            if song["starred"] != true {
                return Err("REMOTE_CHANGED".into());
            }
            let album = remember_navidrome_album(&media, &connection, &account, &detail["album"])?;
            let locator = audio::MediaLocator::Navidrome {
                connection_id: connection.clone(),
                account_id: Some(account.clone()),
                song_id,
            };
            let track = track_id(&album.id, &locator);
            items.push(serde_json::json!({"album":album.id,"index":index,"title":song["title"],"artist":song["artist"],
                "albumTitle":album.title,"duration":song["duration"],"id":track,"favoriteId":track,"favorite":true}));
        }
        Ok(serde_json::json!({"items":items,"offset":offset,"limit":limit,"total":total}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn remote_queue_occurrences_preserve_duplicate_identity_and_reject_changed_pages() {
        let native = "q2:fixture";
        let wire = queue_wire_revision(native);
        let mut index = QueueArtworkIndex {
            revision: native.into(),
            ..Default::default()
        };
        for i in [2, 3] {
            index.occurrences.insert(occurrence(&wire, i), i);
        }
        let edit = Command::QueueMove {
            revision: wire.clone(),
            occurrence: occurrence(&wire, 3),
            target: occurrence(&wire, 2),
        };
        assert!(matches!(
            queue_action(&index, &edit).unwrap().1,
            audio::QueueEditAction::Move { from: 3, to: 2 }
        ));
        index.revision = "q2:other".into();
        assert!(queue_action(&index, &edit).is_err());
        let unknown = Command::QueueRemove {
            revision: wire.clone(),
            occurrence: occurrence(&wire, 10),
        };
        assert!(queue_action(&index, &unknown).is_err());
        let local = audio::MediaLocator::Local {
            uri: "private/sample.flac".into(),
        };
        assert!(remote::opaque(&track_id("album1", &local)));
        assert_ne!(track_id("album1", &local), track_id("album2", &local));
    }

    #[test]
    fn remote_playlist_mutations_share_the_desktop_store_and_reject_races() {
        let dir = tempfile::tempdir().unwrap();
        let store = PlaylistStore::new(dir.path().join("playlists.json"));
        let media = MediaState::default();
        let apply = |value, items| {
            let edit = serde_json::from_value::<PlaylistEdit>(value).unwrap();
            assert!(edit.valid());
            apply_playlist_edit(&store, &media, edit, items)
        };
        let key = apply(json!({"action":"create","name":"Example"}), vec![]).unwrap();
        let id = known_playlist(&media, &key).unwrap();
        let revision = || playlist_revision(&store.get(&id).unwrap());
        let item = |title: &str| playlists::NewPlaylistItem {
            media_locator: audio::MediaLocator::Local {
                uri: "fixture/same.flac".into(),
            },
            metadata: playlists::PlaylistItemMetadata {
                title: title.into(),
                artist: "Example".into(),
                album: "Example".into(),
                duration: None,
            },
        };
        apply(
            json!({"action":"add","playlist":key,"revision":revision(),"album":"d".repeat(64)}),
            vec![item("First"), item("Second")],
        )
        .unwrap();
        let before = store.get(&id).unwrap();
        let first = playlist_item_key(&id, &before.items[0].id);
        let second = playlist_item_key(&id, &before.items[1].id);
        let move_second = json!({"action":"move","playlist":key,"revision":revision(),"item":second,"target":first});
        apply(move_second.clone(), vec![]).unwrap();
        assert!(apply(move_second, vec![]).is_err());
        assert_eq!(store.get(&id).unwrap().items[0].metadata.title, "Second");
        let remove = json!({"action":"remove","playlist":key,"revision":revision(),"item":first});
        store.rename(&id, "Desktop").unwrap();
        assert!(apply(remove, vec![]).is_err());
        apply(
            json!({"action":"rename","playlist":key,"revision":revision(),"name":"Remote"}),
            vec![],
        )
        .unwrap();
        apply(
            json!({"action":"remove","playlist":key,"revision":revision(),"item":first}),
            vec![],
        )
        .unwrap();
        assert_eq!(store.get(&id).unwrap().items.len(), 1);
        apply(
            json!({"action":"delete","playlist":key,"revision":revision(),"confirmed":true}),
            vec![],
        )
        .unwrap();
        assert!(store.list().unwrap().is_empty());
    }
}
