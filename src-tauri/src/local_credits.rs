//! Artists joined by "/" in one tag value, separated only in what is listed.
//! Nothing here is written to the catalog: albums keep the credit as it was read.
use crate::remote_bridge::local_artist_identity as identity;
use crate::sqlite_library::LocalBrowserAlbumDto;
use serde::Serialize;
use std::collections::{HashMap, HashSet};

/// Names that look like two artists and are one, whatever else the library has.
/// The last two are in a real library: one band each, not "Quartet" or "The Don Rendell".
const WHOLE: &[&str] = &["AC/DC", "case/lang/veirs", "GZA/Genius", "Love/Hate", "Isao Suzuki Trio/Quartet", "The Don Rendell / Ian Carr Quintet"];
const MIN_LETTERS: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct SplitCredit { pub(crate) credit: String, pub(crate) artists: Vec<String> }

/// The artists of a credit, when at least one of them is an artist of the same library on its own.
fn split(credit: &str, alone: &HashSet<String>) -> Option<Vec<String>> {
    if !credit.contains('/') { return None; }
    let parts = credit.split('/').map(str::trim).collect::<Vec<_>>();
    let whole = |name: &str| name.split('/').map(identity).collect::<Vec<_>>();
    if parts.iter().any(|part| part.chars().filter(|c| c.is_alphabetic()).count() < MIN_LETTERS)
        || !parts.iter().any(|part| alone.contains(&identity(part)))
        || WHOLE.iter().any(|name| whole(name) == whole(credit)) { return None; }
    let mut seen = HashSet::new();
    Some(parts.into_iter().filter(|part| seen.insert(identity(part))).map(str::to_owned).collect())
}

/// Fills `split_credits` for a whole list of albums; each library is judged by its own artists.
pub(crate) fn separate(albums: &mut [LocalBrowserAlbumDto]) {
    let mut alone = HashMap::<Option<String>, HashSet<String>>::new();
    for album in albums.iter().filter(|album| album.single_credits.iter().any(|credit| credit.contains('/'))) {
        alone.entry(album.source_id.clone()).or_default();
    }
    if alone.is_empty() { return; }
    for album in albums.iter() {
        if let Some(names) = alone.get_mut(&album.source_id) {
            names.extend(album.artist_names.iter().filter(|name| !name.contains('/')).map(|name| identity(name)));
        }
    }
    for album in albums.iter_mut() {
        let Some(names) = alone.get(&album.source_id) else { continue };
        album.split_credits = album.single_credits.iter()
            .filter_map(|credit| Some(SplitCredit { credit: credit.clone(), artists: split(credit, names)? })).collect();
    }
}

/// Who a credit of this album is listed under.
pub(crate) fn artists_of<'a>(album: &'a LocalBrowserAlbumDto, credit: &'a str) -> Vec<&'a str> {
    album.split_credits.iter().find(|split| identity(&split.credit) == identity(credit))
        .map_or_else(|| vec![credit], |split| split.artists.iter().map(String::as_str).collect())
}

/// Every artist this album is listed under, each one once.
pub(crate) fn listed(album: &LocalBrowserAlbumDto) -> Vec<&str> {
    let mut seen = HashSet::new();
    album.artist_names.iter().flat_map(|name| artists_of(album, name))
        .filter(|name| { let id = identity(name); !id.is_empty() && seen.insert(id) }).collect()
}

/// Also true for the joined name, so links made before the separation keep opening.
pub(crate) fn has_artist(album: &LocalBrowserAlbumDto, normalized: &str) -> bool {
    listed(album).into_iter().chain(album.artist_names.iter().map(String::as_str)).any(|name| identity(name) == normalized)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn album(id: &str, source: &str, single: &[&str], multiple: &[&str]) -> LocalBrowserAlbumDto {
        let names = |values: &[&str]| values.iter().map(|v| (*v).to_owned()).collect::<Vec<_>>();
        LocalBrowserAlbumDto {
            id: id.into(), artist: single.first().or(multiple.first()).unwrap().to_string(),
            artist_names: names(&[single, multiple].concat()), single_credits: names(single),
            source_id: Some(source.into()), ..crate::remote_bridge::tests::private_album_fixture()
        }
    }

    #[test]
    fn a_joined_credit_is_listed_under_each_artist_only_with_proof_in_the_same_library() {
        let mut albums = vec![
            album("solo", "sqlite-1", &["Amaro Freitas"], &[]),
            album("joined", "sqlite-1", &["AMARO FREITÁS / Shabaka"], &[]),
            album("band", "sqlite-1", &["AC/DC"], &[]),
            album("unknown", "sqlite-1", &["Fulano/Beltrano"], &[]),
            album("short", "sqlite-1", &["Amaro Freitas/U2", "Amaro Freitas/", "Amaro Freitas//Ana"], &[]),
            album("tag", "sqlite-1", &[], &["Amaro Freitas/Zé Manoel", "Shabaka"]),
            album("twice", "sqlite-1", &["Amaro Freitas/Amaro Freitas"], &[]),
            album("other", "sqlite-2", &["Amaro Freitas/Jeff Parker"], &[]),
        ];
        let before = albums.clone();
        separate(&mut albums);
        let shown = albums.iter().map(|a| (a.id.as_str(), listed(a))).collect::<Vec<_>>();
        assert_eq!(shown, [
            ("solo", vec!["Amaro Freitas"]),
            ("joined", vec!["AMARO FREITÁS", "Shabaka"]),
            ("band", vec!["AC/DC"]),
            ("unknown", vec!["Fulano/Beltrano"]),
            ("short", vec!["Amaro Freitas/U2", "Amaro Freitas/", "Amaro Freitas//Ana"]),
            ("tag", vec!["Amaro Freitas/Zé Manoel", "Shabaka"]),
            ("twice", vec!["Amaro Freitas"]),
            ("other", vec!["Amaro Freitas/Jeff Parker"]),
        ]);
        // The album itself is untouched, and the joined name still finds it.
        for (old, new) in before.iter().zip(&albums) { assert_eq!((&old.id, &old.artist, &old.artist_names), (&new.id, &new.artist, &new.artist_names)); }
        assert!(has_artist(&albums[1], "amaro freitas / shabaka") && has_artist(&albums[1], "shabaka") && !has_artist(&albums[1], "amaro"));
    }

    #[test]
    fn some_names_stay_whole_even_with_proof() {
        for name in WHOLE.iter().chain(&["ac / dc", "Gza/genius"]) {
            let alone = name.split('/').map(identity).collect();
            assert_eq!(split(name, &alone), None, "{name}");
        }
        assert!(split("Elis Regina/Tom Jobim", &HashSet::from([identity("Tom Jobim")])).is_some());
    }

    /// Lists every joined credit of a temporary copy of a catalog: SONANTE_CREDITS_CHECK=<copy>.
    #[test]
    #[ignore]
    fn credits_of_a_catalog_copy() {
        let library = crate::sqlite_library::SqliteLibraryState::open(std::env::var_os("SONANTE_CREDITS_CHECK").unwrap()).unwrap();
        let mut albums = library.local_browser_reference_albums().unwrap();
        let names = |albums: &[LocalBrowserAlbumDto]| albums.iter()
            .flat_map(|a| listed(a).into_iter().map(|n| (a.source_id.clone(), identity(n))).collect::<Vec<_>>()).collect::<HashSet<_>>().len();
        let mut lines = std::collections::BTreeMap::<String, usize>::new();
        for album in &albums {
            for credit in album.artist_names.iter().filter(|name| name.contains('/')) {
                let shown = artists_of(album, credit);
                let line = if shown.len() > 1 || shown[0] != credit { format!("SEPARADO {credit} => {}", shown.join(" | ")) }
                    else if album.single_credits.contains(credit) { format!("MANTIDO  {credit}") } else { format!("MANTIDO (vários valores) {credit}") };
                *lines.entry(line).or_default() += 1;
            }
        }
        for (line, count) in lines { println!("CREDITO {line}  [{count} álbum(ns)]"); }
        let after = names(&albums);
        let timed = std::time::Instant::now();
        for _ in 0..20 { separate(&mut albums); }
        let rule = timed.elapsed() / 20;
        let timed = std::time::Instant::now();
        for _ in 0..20 { library.local_browser_reference_albums().unwrap(); }
        let whole = timed.elapsed() / 20;
        albums.iter_mut().for_each(|album| album.split_credits.clear());
        println!("CREDITO álbuns {} · artistas antes {} depois {after} · lista {whole:?}, dos quais a regra {rule:?}", albums.len(), names(&albums));
    }
}
