//! Initial Local album suggestions, following the presentation grouping and
//! least-represented artist sampling in explorePresentation.ts and explore.ts.
use super::{remote_local_album_playable, REDISCOVERY_LIMIT, REMOTE_ALBUM_TRACK_LIMIT};
use crate::sqlite_library::LocalBrowserAlbumDto;
use chrono::NaiveDate;
use icu_normalizer::ComposingNormalizerBorrowed;
use std::collections::{BTreeMap, HashMap};

fn presentation_text(value: &str) -> Option<String> {
    let nfc = ComposingNormalizerBorrowed::new_nfc();
    let value = nfc.normalize(value);
    let normalized = value.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let normalized = nfc.normalize(&normalized).into_owned();
    if !normalized.chars().any(char::is_alphanumeric)
        || normalized.chars().any(|c| c.is_ascii_control())
        || matches!(normalized.as_str(),
            "unknown" | "desconhecido" | "desconhecida" | "unknown artist" | "artista desconhecido"
            | "unknown album" | "álbum desconhecido" | "album desconhecido" | "unknown title"
            | "various artists" | "vários artistas" | "varios artistas" | "va" | "v.a." | "v/a"
            | "untitled" | "sem título" | "sem titulo" | "sem artista" | "not provided" | "não informado"
            | "artist not provided" | "artista não informado" | "title not provided" | "título não informado"
            | "n/a" | "na" | "none")
    {
        return None;
    }
    Some(normalized)
}

fn known_year(value: &str) -> Option<i32> {
    let mut parts = value.trim().split('-');
    let parse = |part: &str, digits| {
        (part.len() == digits && part.bytes().all(|b| b.is_ascii_digit()))
            .then(|| part.parse::<u32>().ok()).flatten()
    };
    let year = parse(parts.next()?, 4)? as i32;
    if year < 1000 { return None; }
    if let Some(month) = parts.next() {
        let month = parse(month, 2)?;
        let day = parts.next().map_or(Some(1), |day| parse(day, 2))?;
        NaiveDate::from_ymd_opt(year, month, day)?;
    }
    parts.next().is_none().then_some(year)
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Group {
    Item(String),
    Presentation(String, String, i32),
}

pub(super) fn pick(
    albums: &[LocalBrowserAlbumDto],
    mut random_index: impl FnMut(usize) -> usize,
) -> Vec<&LocalBrowserAlbumDto> {
    let mut known_years = HashMap::<(String, String), (i32, bool)>::new();
    let candidates = albums.iter()
        .filter(|album| remote_local_album_playable(album)
            && (1..=REMOTE_ALBUM_TRACK_LIMIT).contains(&album.track_count))
        .map(|album| {
            let artist = presentation_text(&album.artist);
            let base = artist.clone().zip(presentation_text(&album.title));
            let year = album.year.as_deref().and_then(known_year);
            if let (Some(base), Some(year)) = (&base, year) {
                let known = known_years.entry(base.clone()).or_insert((year, false));
                known.1 |= known.0 != year;
            }
            (album, artist, base, year)
        }).collect::<Vec<_>>();

    let mut groups = BTreeMap::<_, (&LocalBrowserAlbumDto, Option<String>)>::new();
    for (album, artist, base, year) in candidates {
        let key = match base {
            Some(base) => {
                let year = year.or_else(|| {
                    known_years.get(&base).and_then(|&(year, conflicting)| (!conflicting).then_some(year))
                });
                Group::Presentation(base.0, base.1, year.unwrap_or(10_000))
            }
            None => Group::Item(album.id.clone()),
        };
        let representative = groups.entry(key).or_insert_with(|| (album, artist.clone()));
        if album.id < representative.0.id {
            *representative = (album, artist);
        }
    }

    let mut candidates = groups.into_values().collect::<Vec<_>>();
    for i in (1..candidates.len()).rev() {
        candidates.swap(i, random_index(i + 1));
    }
    let mut selected = Vec::new();
    let mut counts = HashMap::new();
    while selected.len() < REDISCOVERY_LIMIT {
        let Some((index, _)) = candidates.iter().enumerate().min_by_key(|(_, (_, artist))| {
            artist.as_ref().and_then(|artist| counts.get(artist)).copied().unwrap_or(0)
        }) else { break; };
        let (album, artist) = candidates.remove(index);
        if let Some(artist) = artist {
            *counts.entry(artist).or_insert(0) += 1;
        }
        selected.push(album);
    }
    selected
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collection_suggestions_match_explore_fixture_and_skip_unavailable_albums() {
        #[derive(serde::Deserialize)]
        struct Fixture {
            albums: Vec<Album>,
            expected: Vec<String>,
        }
        #[derive(serde::Deserialize)]
        struct Album {
            id: String,
            artist: String,
            title: String,
            year: Option<String>,
        }
        let fixture: Fixture = serde_json::from_str(include_str!(
            "../../../tests/fixtures/remoteCollectionSuggestions.json"
        )).unwrap();
        let mut albums = fixture.albums.into_iter().map(|album| LocalBrowserAlbumDto {
            id: album.id,
            artist: album.artist,
            title: album.title,
            year: album.year,
            ..super::super::tests::private_album_fixture()
        }).collect::<Vec<_>>();
        let ids = |albums: &[LocalBrowserAlbumDto]| pick(albums, |size| size - 1)
            .into_iter().map(|album| album.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&albums), fixture.expected);
        assert!(ids(&[]).is_empty());
        albums.iter_mut().for_each(|album| album.playback_available = false);
        assert!(ids(&albums).is_empty());
        albums[0].playback_available = true;
        assert_eq!(ids(&albums), ["a1"]);
    }
}
