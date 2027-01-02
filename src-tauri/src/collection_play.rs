//! "Play" on a personal collection: every record, in the order the collection shows.
use crate::playlists::{NewPlaylistItem, Playlist, PlaylistItem, PlaylistItemMetadata};

/// The limit of the queue.
pub(crate) const MAX: usize = 10_000;
pub(crate) const TOO_LONG: &str = "COLLECTION_TOO_LONG";

/// The tracks of the records that answered, in order, and how many records did not.
pub(crate) fn join(albums: Vec<Option<Vec<NewPlaylistItem>>>) -> Result<(Vec<NewPlaylistItem>, usize), String> {
    let (mut tracks, mut unavailable) = (Vec::new(), 0);
    for album in albums {
        match album.filter(|album| !album.is_empty()) {
            Some(album) => tracks.extend(album),
            None => unavailable += 1,
        }
        if tracks.len() > MAX { return Err(TOO_LONG.into()); }
    }
    if tracks.is_empty() { return Err(crate::NO_PLAYABLE_PLAYLIST_ITEMS.into()); }
    Ok((tracks, unavailable))
}

/// A track as the local playlists keep it.
pub(crate) fn item(media_locator: crate::audio::MediaLocator, title: String, artist: String, album: String, duration: Option<f64>) -> NewPlaylistItem {
    NewPlaylistItem { media_locator, metadata: PlaylistItemMetadata { title, artist, album, duration } }
}
/// Loose tracks as the play of a local playlist receives them. Nothing is saved.
pub(crate) fn playable(name: String, tracks: Vec<NewPlaylistItem>) -> Playlist {
    Playlist {
        id: "collection".into(), name, created_at: 0, updated_at: 0,
        items: tracks.into_iter().enumerate().map(|(position, track)| PlaylistItem {
            id: format!("collection-{position}"), media_locator: track.media_locator, metadata: track.metadata, local_proof: None,
        }).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::MediaLocator;

    fn album(name: &str, tracks: usize) -> Option<Vec<NewPlaylistItem>> {
        Some((1..=tracks).map(|n| item(
            MediaLocator::Local { uri: format!("{name}/{n}.flac") }, format!("{name}{n}"), String::new(), name.into(), None,
        )).collect())
    }

    #[test]
    fn a_collection_plays_in_its_order_and_skips_what_is_unavailable() {
        let (tracks, unavailable) = join(vec![album("b", 2), None, album("a", 1), album("c", 0), album("b", 2)]).unwrap();
        assert_eq!(tracks.iter().map(|t| t.metadata.title.as_str()).collect::<Vec<_>>(), ["b1", "b2", "a1", "b1", "b2"]);
        assert_eq!(unavailable, 2);
        assert_eq!(join(vec![None]).unwrap_err(), crate::NO_PLAYABLE_PLAYLIST_ITEMS);
        assert_eq!(join(Vec::new()).unwrap_err(), crate::NO_PLAYABLE_PLAYLIST_ITEMS);
        assert_eq!(join(vec![album("d", MAX), album("e", 1)]).unwrap_err(), TOO_LONG);
    }
}
