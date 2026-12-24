//! Albums kept in a personal collection. The reference names the server, the
//! person and the album, as the favorites do: no token, address or session.
use super::{api, current, detail, remote_data, scope, state, Album, Connection, CHANGED, DATA_NOT_FOUND, INVALID, PROTOCOL, UNAVAILABLE};
use crate::navidrome::ResolvedCollectionAlbum;
use sonante_sqlite_catalog::collections::NewMember;
use std::sync::Arc;

pub(crate) async fn collection_capture(connection_id: &str, account_id: &str, album_id: &str) -> Result<NewMember, String> {
    let c = current(connection_id)?;
    if !super::library::valid_account(account_id) || scope(&c.credentials) != account_id { return Err(CHANGED.into()); }
    let album = detail(&c, album_id).await?.album;
    if !Arc::ptr_eq(&c, &current(connection_id)?) { return Err(CHANGED.into()); }
    member(&c, account_id, album)
}

fn member(c: &Connection, account_id: &str, album: Album) -> Result<NewMember, String> {
    let private = [&c.credentials.token, &c.secret];
    if [&album.title, &album.artist].iter().any(|value| private.iter().any(|secret| !secret.is_empty() && value.contains(secret.as_str()))) {
        return Err(INVALID.into());
    }
    Ok(NewMember {
        source: "jellyfin".into(),
        scope: format!("v1:{account_id}"),
        reference: format!("v1:{}", album.id),
        title: album.title,
        artist: (!album.artist.trim().is_empty()).then_some(album.artist),
    })
}

/// "unresolved": the reference or the album does not exist. "unavailable":
/// the source is off, the server did not answer or another person is signed in.
pub(crate) async fn collection_resolve_target(scope_id: &str, reference: &str) -> Result<ResolvedCollectionAlbum, &'static str> {
    let account = scope_id.strip_prefix("v1:").filter(|id| super::library::valid_account(id)).ok_or("unresolved")?;
    let album_id = reference.strip_prefix("v1:").filter(|id| api::id(id)).ok_or("unresolved")?;
    let c = state().current.lock().map_err(|_| UNAVAILABLE).ok()
        .and_then(|current| current.as_ref().filter(|c| c.active() && scope(&c.credentials) == account).cloned()).ok_or("unavailable")?;
    let connection_id = c.credentials.connection_id.clone();
    let result = detail(&c, album_id).await;
    if !current(&connection_id).is_ok_and(|active| Arc::ptr_eq(&c, &active)) { return Err("unavailable"); }
    let album = match result {
        Ok(detail) => detail.album,
        Err(error) if [PROTOCOL, INVALID, DATA_NOT_FOUND].contains(&error.as_str()) => return Err("unresolved"),
        Err(_) => return Err("unavailable"),
    };
    let expected = Arc::downgrade(&c);
    Ok(ResolvedCollectionAlbum {
        remote_album: remote_data(&connection_id, &album),
        current: Arc::new(move || expected.upgrade().is_some_and(|connection| connection.active())),
        account_id: account.to_owned(),
        album_id: album_id.to_owned(),
        connection_id,
        cover_id: album.cover_id.filter(|id| api::split_cover(id).is_some()),
    })
}
