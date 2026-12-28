//! Who made a record, as its files say: label, first release year and the people credited.
//! Only tags are read, never audio or pictures. Nothing here enters the catalog.
use lofty::{
    config::{ParseOptions, ParsingMode},
    file::{AudioFile, TaggedFileExt},
    id3::v2::{Frame, Id3v2Tag},
    iff::{aiff::AiffFile, wav::WavFile},
    mpeg::MpegFile,
    probe::Probe,
    tag::{ItemKey, Tag, TagType},
};
use std::io::{BufReader, Read, Seek, SeekFrom};

const TEXT: usize = 256;
const PEOPLE: usize = 64;
const ID3: usize = 16 * 1024 * 1024;

/// A participant and what they did, when the file says.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Performer {
    pub name: String,
    pub role: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Credits {
    pub labels: Vec<String>,
    pub original_year: Option<u32>,
    pub conductors: Vec<String>,
    pub performers: Vec<Performer>,
    pub producers: Vec<String>,
    pub lyricists: Vec<String>,
    pub arrangers: Vec<String>,
}

/// Names are kept as written: only the ends are trimmed. Nothing is split or joined.
fn clean(value: &str) -> Option<&str> {
    let value = value.trim_matches(|c: char| c == '\0' || c.is_whitespace());
    (!value.is_empty() && value.len() <= TEXT && !value.chars().any(char::is_control)).then_some(value)
}
fn push(list: &mut Vec<String>, value: &str) {
    if let Some(value) = clean(value) {
        if list.len() < PEOPLE && !list.iter().any(|old| old == value) {
            list.push(value.to_owned());
        }
    }
}
fn performer(list: &mut Vec<Performer>, name: &str, role: Option<&str>) {
    let Some(name) = clean(name) else { return };
    let value = Performer { name: name.to_owned(), role: role.and_then(clean).map(str::to_owned) };
    if list.len() < PEOPLE && !list.contains(&value) {
        list.push(value);
    }
}
/// `Name (instrument)`, the way Vorbis and APE taggers write a participant.
fn name_and_role(value: &str) -> (&str, Option<&str>) {
    let value = value.trim();
    match value.strip_suffix(')').and_then(|rest| rest.rsplit_once(" (")) {
        Some((name, role)) if !name.trim().is_empty() && !role.contains(['(', ')']) => (name, Some(role)),
        _ => (value, None),
    }
}

impl Credits {
    fn take(&mut self, tag: &Tag) {
        for value in tag.get_strings(ItemKey::Label) { push(&mut self.labels, value); }
        // Some taggers write only PUBLISHER. ID3 has one frame for both.
        if self.labels.is_empty() {
            for value in tag.get_strings(ItemKey::Publisher) { push(&mut self.labels, value); }
        }
        if self.original_year.is_none() {
            self.original_year = tag.get_string(ItemKey::OriginalReleaseDate).and_then(year);
        }
        for value in tag.get_strings(ItemKey::Conductor) { push(&mut self.conductors, value); }
        for value in tag.get_strings(ItemKey::Producer) { push(&mut self.producers, value); }
        for value in tag.get_strings(ItemKey::Lyricist) { push(&mut self.lyricists, value); }
        for value in tag.get_strings(ItemKey::Arranger) { push(&mut self.arrangers, value); }
        let written_role = matches!(tag.tag_type(), TagType::VorbisComments | TagType::Ape);
        for value in tag.get_strings(ItemKey::Performer) {
            let (name, role) = if written_role { name_and_role(value) } else { (value, None) };
            performer(&mut self.performers, name, role);
        }
    }
    /// ID3 keeps the musicians as pairs of instrument and name, which the common view loses.
    fn take_id3(&mut self, id3: &Id3v2Tag) {
        for frame in id3 {
            if let Frame::KeyValue(list) = frame {
                if frame.id_str() == "TMCL" {
                    for (role, name) in list.key_value_pairs.iter() {
                        performer(&mut self.performers, name, Some(role));
                    }
                }
            }
        }
        self.take(&Tag::from(id3.clone()));
    }
}
/// `1967`, `1967-05-26` and the like. Anything else says nothing.
fn year(value: &str) -> Option<u32> {
    let value = value.trim();
    let digits = value.get(..4)?;
    if !digits.bytes().all(|b| b.is_ascii_digit()) || value.as_bytes().get(4).is_some_and(u8::is_ascii_digit) {
        return None;
    }
    digits.parse().ok().filter(|year| (1800..=2999).contains(year))
}

fn options() -> ParseOptions {
    ParseOptions::new().read_cover_art(false).read_properties(false).parsing_mode(ParsingMode::BestAttempt)
}
fn id3_bytes(bytes: &[u8]) -> Option<Credits> {
    let file = crate::metadata::parse_id3v2_mpeg(bytes).ok()?;
    let mut credits = Credits::default();
    if let Some(tag) = file.id3v2() { credits.take_id3(tag); }
    Some(credits)
}
/// The ID3 tag a DSF points to from its header.
fn dsf<R: Read + Seek>(reader: &mut R) -> Option<Credits> {
    let length = reader.seek(SeekFrom::End(0)).ok()?;
    reader.seek(SeekFrom::Start(0)).ok()?;
    let mut header = [0u8; 28];
    reader.read_exact(&mut header).ok()?;
    if &header[..4] != b"DSD " { return None; }
    let offset = u64::from_le_bytes(header[20..28].try_into().ok()?);
    if offset == 0 { return Some(Credits::default()); }
    id3_bytes(&crate::metadata::read_id3v2_bytes_at(reader, offset, length).ok()?)
}
/// The `ID3 ` chunk of a DSDIFF, skipping the audio by its declared size.
fn dff<R: Read + Seek>(reader: &mut R) -> Option<Credits> {
    let length = reader.seek(SeekFrom::End(0)).ok()?;
    reader.seek(SeekFrom::Start(0)).ok()?;
    let mut header = [0u8; 16];
    reader.read_exact(&mut header).ok()?;
    if &header[..4] != b"FRM8" || &header[12..16] != b"DSD " { return None; }
    for _ in 0..4096 {
        if reader.stream_position().ok()? >= length { return Some(Credits::default()); }
        let (id, size, start, _, next) = crate::metadata::read_dff_chunk_header(reader, length).ok()?;
        if &id == b"ID3 " {
            let size = usize::try_from(size).ok().filter(|size| *size <= ID3)?;
            reader.seek(SeekFrom::Start(start)).ok()?;
            let mut bytes = vec![0; size];
            reader.read_exact(&mut bytes).ok()?;
            return id3_bytes(&bytes);
        }
        reader.seek(SeekFrom::Start(next)).ok()?;
    }
    None
}

/// `None` when the file could not be read; an empty value when it credits nobody.
pub fn read_credits<R: Read + Seek>(extension: &str, mut reader: R) -> Option<Credits> {
    let extension = extension.to_ascii_lowercase();
    match extension.as_str() {
        "dsf" => return dsf(&mut reader),
        "dff" => return dff(&mut reader),
        _ => {}
    }
    reader.seek(SeekFrom::Start(0)).ok()?;
    let mut reader = BufReader::new(reader);
    let mut credits = Credits::default();
    match extension.as_str() {
        "mp3" => { let file = MpegFile::read_from(&mut reader, options()).ok()?; if let Some(tag) = file.id3v2() { credits.take_id3(tag); } }
        "wav" => { let file = WavFile::read_from(&mut reader, options()).ok()?; if let Some(tag) = file.id3v2() { credits.take_id3(tag); } }
        "aif" | "aiff" | "aifc" => { let file = AiffFile::read_from(&mut reader, options()).ok()?; if let Some(tag) = file.id3v2() { credits.take_id3(tag); } }
        _ => {
            let file = Probe::new(&mut reader).options(options()).guess_file_type().ok()?.read().ok()?;
            for tag in file.tags() { credits.take(tag); }
        }
    }
    Some(credits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn flac(comments: &[&str]) -> Vec<u8> {
        let mut block = Vec::new();
        block.extend(0u32.to_le_bytes());
        block.extend((comments.len() as u32).to_le_bytes());
        for comment in comments { block.extend((comment.len() as u32).to_le_bytes()); block.extend(comment.as_bytes()); }
        let mut bytes = b"fLaC".to_vec();
        bytes.extend([0, 0, 0, 34]);
        bytes.extend([0x10, 0, 0x10, 0, 0, 0, 0, 0, 0, 0, 0x0a, 0xc4, 0x42, 0xf0, 0, 0, 0, 0]);
        bytes.extend([0; 16]);
        bytes.push(0x84);
        bytes.extend(&(block.len() as u32).to_be_bytes()[1..]);
        bytes.extend(block);
        bytes
    }
    fn frame(id: &str, text: &[u8]) -> Vec<u8> {
        let size = text.len() as u32 + 1;
        let mut bytes = id.as_bytes().to_vec();
        bytes.extend([(size >> 21) as u8 & 127, (size >> 14) as u8 & 127, (size >> 7) as u8 & 127, size as u8 & 127, 0, 0, 3]);
        bytes.extend(text);
        bytes
    }
    fn id3(frames: &[Vec<u8>]) -> Vec<u8> {
        let body: Vec<u8> = frames.concat();
        let size = body.len() as u32;
        let mut bytes = b"ID3\x04\x00\x00".to_vec();
        bytes.extend([(size >> 21) as u8 & 127, (size >> 14) as u8 & 127, (size >> 7) as u8 & 127, size as u8 & 127]);
        bytes.extend(body);
        bytes
    }
    fn dsf_file(tag: &[u8]) -> Vec<u8> {
        let mut bytes = b"DSD ".to_vec();
        bytes.extend(28u64.to_le_bytes());
        bytes.extend((28 + tag.len() as u64).to_le_bytes());
        bytes.extend(28u64.to_le_bytes());
        bytes.extend(tag);
        bytes
    }

    #[test]
    fn vorbis_credits_are_kept_as_written_with_the_role_apart() {
        let file = flac(&["LABEL=Elenco ", "ORIGINALDATE=1964-03-01", "CONDUCTOR=Ana", "PRODUCER=Bia", "PRODUCER=Bia", "LYRICIST=Caio; Davi",
            "ARRANGER=Eva", "PERFORMER=Fábio (violão)", "PERFORMER=Gil", "PERFORMER=(sem nome)", "TITLE=Outra coisa"]);
        let credits = read_credits("flac", Cursor::new(file)).unwrap();
        assert_eq!(credits.labels, ["Elenco"]);
        assert_eq!(credits.original_year, Some(1964));
        assert_eq!(credits.lyricists, ["Caio; Davi"], "nothing is split by guessing");
        assert_eq!(credits.producers, ["Bia"]);
        assert_eq!((credits.conductors, credits.arrangers), (vec!["Ana".to_string()], vec!["Eva".to_string()]));
        assert_eq!(credits.performers, [
            Performer { name: "Fábio".into(), role: Some("violão".into()) },
            Performer { name: "Gil".into(), role: None },
            Performer { name: "(sem nome)".into(), role: None },
        ]);
    }

    #[test]
    fn id3_credits_include_the_musician_list_also_inside_a_dsf() {
        let tag = id3(&[frame("TPUB", b"Odeon"), frame("TDOR", b"1972"), frame("TMCL", b"piano\0Hermeto\0bass\0Iara"), frame("TIPL", b"producer\0Jo\xc3\xa3o")]);
        let credits = read_credits("dsf", Cursor::new(dsf_file(&tag))).unwrap();
        assert_eq!((credits.labels, credits.original_year), (vec!["Odeon".to_string()], Some(1972)));
        assert_eq!(credits.performers, [
            Performer { name: "Hermeto".into(), role: Some("piano".into()) },
            Performer { name: "Iara".into(), role: Some("bass".into()) },
        ]);
        assert_eq!(credits.producers, ["João"]);
    }

    #[test]
    fn unreadable_files_and_files_without_credits_differ() {
        assert_eq!(read_credits("flac", Cursor::new(b"not a file".to_vec())), None);
        assert_eq!(read_credits("flac", Cursor::new(flac(&["TITLE=Só o nome"]))), Some(Credits::default()));
        assert_eq!(year("0000"), None);
        assert_eq!(year("19720101"), None);
    }

    /// Counts, for the report, how many albums have each credit. Reads a copy of the
    /// catalog and the tags of the music, and prints numbers only.
    #[test]
    #[ignore = "reads the library named by SONANTE_COUNT_CATALOG, read-only"]
    fn count_credits_in_a_library() {
        let Ok(database) = std::env::var("SONANTE_COUNT_CATALOG") else { return };
        let catalog = crate::Catalog::open(database).unwrap();
        let mut albums = 0u32;
        let mut with = [0u32; 7];
        let (mut files, mut unreadable, mut silent) = (0u64, 0u64, 0u32);
        let mut work = Vec::new();
        for source in catalog.sources().unwrap() {
            for album in catalog.albums_for_source(source.id).unwrap() {
                let paths: Vec<_> = catalog.tracks_for_album(&album.id).unwrap().into_iter().map(|t| source.canonical_path.join(t.track.relative_path)).collect();
                work.push(paths);
            }
        }
        let next = std::sync::atomic::AtomicUsize::new(0);
        let results = std::sync::Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| loop {
                    let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(paths) = work.get(index) else { break };
                    let mut found = [false; 7];
                    let (mut read, mut failed) = (0u64, 0u64);
                    for path in paths {
                        let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
                        match std::fs::File::open(path).ok().and_then(|file| read_credits(extension, file)) {
                            Some(c) => {
                                read += 1;
                                for (slot, present) in [!c.labels.is_empty(), c.original_year.is_some(), !c.conductors.is_empty(), !c.performers.is_empty(),
                                    !c.producers.is_empty(), !c.lyricists.is_empty(), !c.arrangers.is_empty()].into_iter().enumerate() {
                                    found[slot] |= present;
                                }
                            }
                            None => failed += 1,
                        }
                    }
                    results.lock().unwrap().push((found, read, failed));
                });
            }
        });
        for (found, read, failed) in results.into_inner().unwrap() {
            albums += 1;
            files += read;
            unreadable += failed;
            silent += u32::from(read == 0);
            for (slot, present) in found.into_iter().enumerate() { with[slot] += u32::from(present); }
        }
        println!("albums={albums} without_any_readable_file={silent} files_read={files} files_unreadable={unreadable}");
        for (name, count) in ["label", "original_year", "conductor", "performers", "producer", "lyricist", "arranger"].iter().zip(with) {
            println!("{name}={count}");
        }
    }
}
