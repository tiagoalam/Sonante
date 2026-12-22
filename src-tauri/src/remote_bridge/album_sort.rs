//! Album orderings offered by the Remote. The mode names and their order come from
//! `src/utils/albumSortOptions.ts`; the local comparators mirror `sortLocalAlbums` in the
//! main app and are checked against the same fixture (`tests/fixtures/album-sort-parity.json`).
use super::browse::local_artist_identity;
use crate::sqlite_library::LocalBrowserAlbumDto as Album;
use std::cmp::Ordering;

pub(super) const LOCAL_MODES: [&str; 8] = [
    "album-asc", "album-desc", "artist-asc", "artist-desc",
    "year-newest", "year-oldest", "added-newest", "added-oldest",
];
pub(super) const PLEX_MODES: [&str; 7] = [
    "added_recent", "album_asc", "album_desc", "artist_asc", "artist_desc", "year_desc", "year_asc",
];

/// Remote protocol versions before the full list sent `title`, `artist` and `year`.
pub(super) fn local_mode(sort: &str) -> Option<&'static str> {
    let sort = match sort { "title" => "album-asc", "artist" => "artist-asc", "year" => "year-newest", other => other };
    LOCAL_MODES.iter().copied().find(|mode| *mode == sort)
}

pub(super) fn plex_mode(sort: &str) -> Option<&'static str> {
    let sort = if sort == "title" { "album_asc" } else { sort };
    PLEX_MODES.iter().copied().find(|mode| *mode == sort)
}

pub(super) fn plex_server_sort(mode: &str) -> &'static str {
    match mode {
        "album_asc" => "titleSort:asc",
        "album_desc" => "titleSort:desc",
        "artist_asc" => "artist.titleSort:asc",
        "artist_desc" => "artist.titleSort:desc",
        "year_desc" => "originallyAvailableAt:desc",
        "year_asc" => "originallyAvailableAt:asc",
        _ => "addedAt:desc",
    }
}

// Accent- and case-insensitive, digit runs compared as numbers (Intl.Collator numeric/base).
fn text(left: &str, right: &str) -> Ordering {
    let (left, right) = (local_artist_identity(left), local_artist_identity(right));
    let (mut l, mut r) = (left.chars().peekable(), right.chars().peekable());
    loop {
        match (l.peek().copied(), r.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(a), Some(b)) if a.is_ascii_digit() && b.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut digits = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) { digits.push(c); it.next(); }
                    digits.trim_start_matches('0').to_owned()
                };
                let (x, y) = (take(&mut l), take(&mut r));
                let order = x.len().cmp(&y.len()).then_with(|| x.cmp(&y));
                if order != Ordering::Equal { return order; }
            }
            (Some(a), Some(b)) => {
                // Collator order puts digits before letters; plain code point order does too.
                if a != b { return a.cmp(&b); }
                l.next(); r.next();
            }
        }
    }
}

fn year(album: &Album) -> Option<u32> {
    album.year.as_deref().filter(|y| y.len() == 4 && y.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|y| y.parse().ok()).filter(|y| (1000..=9999).contains(y))
}

fn added(album: &Album) -> Option<&str> {
    album.added_at.as_deref().filter(|value| {
        let b = value.as_bytes();
        b.len() == 20 && b[4] == b'-' && b[7] == b'-' && b[10] == b'T' && b[13] == b':' && b[16] == b':' && b[19] == b'Z'
            && b.iter().enumerate().all(|(i, c)| matches!(i, 4 | 7 | 10 | 13 | 16 | 19) || c.is_ascii_digit())
    })
}

fn fields(left: &Album, right: &Album, order: &[&str]) -> Ordering {
    for field in order {
        let (a, b) = match *field {
            "title" => (left.title.as_str(), right.title.as_str()),
            "artist" => (left.artist.as_str(), right.artist.as_str()),
            "year" => (left.year.as_deref().unwrap_or(""), right.year.as_deref().unwrap_or("")),
            _ => (left.id.as_str(), right.id.as_str()),
        };
        let compared = text(a, b);
        if compared != Ordering::Equal { return compared; }
    }
    left.id.cmp(&right.id)
}

pub(super) fn sort_local(albums: &mut [&Album], mode: &str) {
    albums.sort_by(|left, right| match mode {
        "album-desc" => fields(left, right, &["title", "artist", "year", "id"]).reverse(),
        "artist-asc" => fields(left, right, &["artist", "title", "year", "id"]),
        "artist-desc" => fields(left, right, &["artist", "title", "year", "id"]).reverse(),
        "year-newest" | "year-oldest" => match (year(left), year(right)) {
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some(a), Some(b)) if a != b => if mode == "year-newest" { b.cmp(&a) } else { a.cmp(&b) },
            _ => text(&left.title, &right.title).then_with(|| text(&left.id, &right.id)).then_with(|| left.id.cmp(&right.id)),
        },
        "added-newest" | "added-oldest" => match (added(left), added(right)) {
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some(a), Some(b)) if a != b => if mode == "added-newest" { b.cmp(a) } else { a.cmp(b) },
            _ => fields(left, right, &["title", "artist", "year", "id"]),
        },
        _ => fields(left, right, &["title", "artist", "year", "id"]),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    // Simulated layer: albums built from the shared JSON fixture; no catalog, Remote server or Plex.
    #[test]
    fn local_orderings_match_the_main_app_fixture_for_every_mode() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!("../../../tests/fixtures/album-sort-parity.json")).unwrap();
        let albums = fixture["albums"].as_array().unwrap().iter().map(|row| {
            let mut album = super::super::tests::private_album_fixture();
            album.id = row["id"].as_str().unwrap().into();
            album.title = row["title"].as_str().unwrap().into();
            album.artist = row["artist"].as_str().unwrap().into();
            album.year = row["year"].as_str().map(str::to_owned);
            album.added_at = row["added_at"].as_str().map(str::to_owned);
            album
        }).collect::<Vec<_>>();
        for mode in LOCAL_MODES {
            let mut refs = albums.iter().collect::<Vec<_>>();
            sort_local(&mut refs, mode);
            let got = refs.iter().map(|album| album.id.as_str()).collect::<Vec<_>>();
            let want = fixture["expected"][mode].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect::<Vec<_>>();
            assert_eq!(got, want, "{mode}");
        }
    }

    #[test]
    fn modes_accept_the_legacy_names_and_reject_unknown_ones() {
        assert_eq!(local_mode("title"), Some("album-asc"));
        assert_eq!(local_mode("year"), Some("year-newest"));
        assert_eq!(local_mode("added-oldest"), Some("added-oldest"));
        assert_eq!(local_mode("added_recent"), None);
        assert_eq!(plex_mode("title"), Some("album_asc"));
        assert_eq!(plex_mode("artist_desc"), Some("artist_desc"));
        assert_eq!(plex_mode("year-newest"), None);
        assert_eq!(plex_server_sort("year_asc"), "originallyAvailableAt:asc");
        assert_eq!(plex_server_sort("added_recent"), "addedAt:desc");
    }
}
