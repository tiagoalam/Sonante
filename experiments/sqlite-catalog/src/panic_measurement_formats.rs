//! MEASUREMENT ONLY (s4g). Damaged APE, AAC (ADTS), DSF and CUE inputs through the
//! isolated parsers and, for everything that misbehaves, through the real indexer.
//! Nothing here changes indexing logic. Every case runs in a child process (this
//! same test binary) so that an abort, a hang or an absurd allocation is observed
//! and recorded instead of killing the measurement:
//!   * panic  - caught with `catch_unwind` in the child (location recorded);
//!   * crash  - the child died (SIGABRT from an allocation failure, a stack
//!              overflow, ...), the case that was running is recorded;
//!   * hang   - no answer for 10 s, the child is killed;
//!   * slow   - more than 500 ms;
//!   * heavy  - more than 64 MiB live above the starting point, or a single
//!              allocation request above 64 MiB (child address space is limited
//!              to 6 GiB so a giant request fails instead of being granted).
//!
//! Run: `cargo test --locked --offline panic_measurement_formats -- --nocapture --include-ignored`
//! (`SONANTE_FMT_REPORT=<file>` writes the report, `SONANTE_FMT_REPRO=<dir>` the
//! smallest reproducing input per site).

use super::{cue, metadata, Catalog};
use std::alloc::{GlobalAlloc, Layout, System};
use std::io::{BufRead, BufReader, Cursor};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;

// ---------------------------------------------------------------- allocation counters
struct Counting;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static MAX_REQUEST: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        MAX_REQUEST.fetch_max(layout.size(), Relaxed);
        let pointer = System.alloc(layout);
        if !pointer.is_null() {
            PEAK.fetch_max(LIVE.fetch_add(layout.size(), Relaxed) + layout.size(), Relaxed);
        }
        pointer
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        MAX_REQUEST.fetch_max(layout.size(), Relaxed);
        let pointer = System.alloc_zeroed(layout);
        if !pointer.is_null() {
            PEAK.fetch_max(LIVE.fetch_add(layout.size(), Relaxed) + layout.size(), Relaxed);
        }
        pointer
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Relaxed);
        System.dealloc(pointer, layout)
    }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        MAX_REQUEST.fetch_max(new_size, Relaxed);
        let moved = System.realloc(pointer, layout, new_size);
        if !moved.is_null() {
            LIVE.fetch_sub(layout.size(), Relaxed);
            PEAK.fetch_max(LIVE.fetch_add(new_size, Relaxed) + new_size, Relaxed);
        }
        moved
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

// ---------------------------------------------------------------- cases
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Parser,
    Cue,
    Indexer,
    Folder,
}

struct Case {
    format: &'static str,
    group: &'static str,
    label: String,
    kind: Kind,
    ext: &'static str,
    bytes: Vec<u8>,
    /// Folder cases: other regular files of the library (relative name, bytes).
    extra: Vec<(String, Vec<u8>)>,
    /// Folder cases: symbolic links (name, target as written).
    links: Vec<(String, String)>,
    /// Folder cases: an empty directory with this name.
    directories: Vec<String>,
}

impl Case {
    fn new(format: &'static str, group: &'static str, label: String, kind: Kind, ext: &'static str, bytes: Vec<u8>) -> Self {
        Case { format, group, label, kind, ext, bytes, extra: vec![], links: vec![], directories: vec![] }
    }
}

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!("sonante-fmt-measure-{}-{}", std::process::id(), NEXT.fetch_add(1, Relaxed)));
        std::fs::create_dir_all(&path).unwrap();
        Scratch(path)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn id3_tag(items: &[(lofty::tag::ItemKey, &str)]) -> Vec<u8> {
    let mp3 = metadata::synthetic_mp3(&[(lofty::tag::TagType::Id3v2, items)], false);
    assert_eq!(&mp3[..3], b"ID3");
    let size = mp3[6..10].iter().fold(0usize, |total, byte| (total << 7) | usize::from(*byte & 0x7f));
    mp3[..10 + size].to_vec()
}

fn tags() -> Vec<(lofty::tag::ItemKey, &'static str)> {
    use lofty::tag::ItemKey::*;
    vec![(TrackTitle, "Title"), (TrackArtist, "Artist"), (AlbumTitle, "Album"), (Genre, "Rock"), (RecordingDate, "1999-05-04"), (TrackNumber, "3")]
}

fn ape_items(items: &[(&str, &str)]) -> Vec<u8> {
    let mut out = Vec::new();
    for (key, value) in items {
        out.extend_from_slice(&(value.len() as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(key.as_bytes());
        out.push(0);
        out.extend_from_slice(value.as_bytes());
    }
    out
}

fn ape_tag_part(items: &[(&str, &str)], with_header: bool) -> Vec<u8> {
    let body = ape_items(items);
    let size = body.len() as u32 + 32;
    let make = |flags: u32| {
        let mut part = b"APETAGEX".to_vec();
        part.extend_from_slice(&2000u32.to_le_bytes());
        part.extend_from_slice(&size.to_le_bytes());
        part.extend_from_slice(&(items.len() as u32).to_le_bytes());
        part.extend_from_slice(&flags.to_le_bytes());
        part.extend_from_slice(&[0; 8]);
        part
    };
    let mut out = Vec::new();
    if with_header {
        out.extend(make(0xA000_0000));
    }
    out.extend(body);
    out.extend(make(0x8000_0000));
    out
}

/// "MAC " descriptor and header of a 3.99 file followed by a few bytes of audio.
fn ape_stream() -> Vec<u8> {
    let mut out = b"MAC ".to_vec();
    out.extend_from_slice(&3990u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&52u32.to_le_bytes()); // descriptor bytes
    out.extend_from_slice(&24u32.to_le_bytes()); // header bytes
    out.extend_from_slice(&0u32.to_le_bytes()); // seek table
    out.extend_from_slice(&44u32.to_le_bytes()); // wav header
    out.extend_from_slice(&32u32.to_le_bytes()); // audio bytes
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // wav tail
    out.extend_from_slice(&[0; 16]); // md5
    out.extend_from_slice(&2000u16.to_le_bytes()); // compression
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&73728u32.to_le_bytes()); // blocks per frame
    out.extend_from_slice(&100u32.to_le_bytes()); // final frame blocks
    out.extend_from_slice(&1u32.to_le_bytes()); // total frames
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&44100u32.to_le_bytes());
    out.extend_from_slice(&[0x11; 32]);
    out
}

fn adts_frames(count: usize) -> Vec<u8> {
    (0..count).flat_map(|_| [0xff, 0xf1, 0x50, 0x80, 0x00, 0xe0, 0xfc]).collect()
}

fn dsf(id3: Option<&[u8]>, audio_len: usize) -> Vec<u8> {
    let data_len = 12usize + audio_len;
    let metadata_offset = if id3.is_some() { 80 + data_len } else { 0 };
    let file_len = 80 + data_len + id3.map_or(0, <[u8]>::len);
    let mut bytes = b"DSD ".to_vec();
    bytes.extend_from_slice(&28u64.to_le_bytes());
    bytes.extend_from_slice(&(file_len as u64).to_le_bytes());
    bytes.extend_from_slice(&(metadata_offset as u64).to_le_bytes());
    bytes.extend_from_slice(b"fmt ");
    bytes.extend_from_slice(&52u64.to_le_bytes());
    for value in [1u32, 0, 2, 2, 2_822_400, 1] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes.extend_from_slice(&((audio_len * 8 / 2) as u64).to_le_bytes());
    bytes.extend_from_slice(&4096u32.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&(data_len as u64).to_le_bytes());
    bytes.resize(bytes.len() + audio_len, 0x69);
    if let Some(id3) = id3 {
        bytes.extend_from_slice(id3);
    }
    bytes
}

struct Base {
    format: &'static str,
    name: &'static str,
    ext: &'static str,
    kind: Kind,
    bytes: Vec<u8>,
}

fn bases() -> Vec<Base> {
    let tags = tags();
    let id3 = id3_tag(&tags);
    let ape_items_list = [("Title", "Title"), ("Artist", "Artist"), ("Album", "Album"), ("Year", "1999"), ("Track", "3/12"), ("Genre", "Rock")];
    let mut ape_with_header = ape_stream();
    ape_with_header.extend(ape_tag_part(&ape_items_list, true));
    let mut ape_footer_only = ape_stream();
    ape_footer_only.extend(ape_tag_part(&ape_items_list, false));
    let mut ape_id3v1 = ape_stream();
    ape_id3v1.extend(ape_tag_part(&ape_items_list[..2], false));
    ape_id3v1.extend(b"TAG");
    ape_id3v1.extend(vec![b'x'; 125]);
    let mut ape_id3v2 = id3.clone();
    ape_id3v2.extend(ape_stream());
    let mut aac_padded = vec![0u8; 16];
    aac_padded.extend(adts_frames(4));
    let mut aac_id3 = id3.clone();
    aac_id3.extend(adts_frames(6));
    let mut aac_id3v1 = adts_frames(6);
    aac_id3v1.extend(b"TAG");
    aac_id3v1.extend(vec![b'y'; 125]);
    let mut aac_two_tags = id3.clone();
    aac_two_tags.extend(id3.clone());
    aac_two_tags.extend(adts_frames(3));
    let mut aac_adif = b"ADIF".to_vec();
    aac_adif.extend(vec![0u8; 24]);
    vec![
        Base { format: "ape", name: "ape-footer-tag", ext: "ape", kind: Kind::Parser, bytes: ape_footer_only },
        Base { format: "ape", name: "ape-header-and-footer-tag", ext: "ape", kind: Kind::Parser, bytes: ape_with_header },
        Base { format: "ape", name: "ape-with-id3v1", ext: "ape", kind: Kind::Parser, bytes: ape_id3v1 },
        Base { format: "ape", name: "ape-with-id3v2-prefix", ext: "ape", kind: Kind::Parser, bytes: ape_id3v2 },
        Base { format: "aac", name: "aac-bare-frames", ext: "aac", kind: Kind::Parser, bytes: adts_frames(6) },
        Base { format: "aac", name: "aac-leading-zeros", ext: "aac", kind: Kind::Parser, bytes: aac_padded },
        Base { format: "aac", name: "aac-id3v2", ext: "aac", kind: Kind::Parser, bytes: aac_id3 },
        Base { format: "aac", name: "aac-id3v1", ext: "aac", kind: Kind::Parser, bytes: aac_id3v1 },
        Base { format: "aac", name: "aac-two-id3v2", ext: "aac", kind: Kind::Parser, bytes: aac_two_tags },
        Base { format: "aac", name: "aac-adif", ext: "aac", kind: Kind::Parser, bytes: aac_adif },
        Base { format: "dsf", name: "dsf-no-tag", ext: "dsf", kind: Kind::Parser, bytes: dsf(None, 64) },
        Base { format: "dsf", name: "dsf-id3v2", ext: "dsf", kind: Kind::Parser, bytes: dsf(Some(&id3), 64) },
    ]
}

const CUE_ONE_FILE: &str = "REM GENRE \"Rock\"\nREM DATE 1999\nREM DISCNUMBER 1\nPERFORMER \"Artist\"\nTITLE \"Album\"\nFILE \"a.flac\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"One\"\n    PERFORMER \"Artist One\"\n    INDEX 01 00:00:00\n  TRACK 02 AUDIO\n    TITLE \"Two\"\n    INDEX 00 03:10:00\n    INDEX 01 03:12:00\n  TRACK 03 AUDIO\n    TITLE \"Three\"\n    ISRC ABCDE1234567\n    INDEX 01 07:45:74\n";
const CUE_TWO_FILES: &str = "CATALOG 0123456789012\nPERFORMER \"Various\"\nTITLE \"Two files\"\nFILE \"a.flac\" WAVE\n  TRACK 01 AUDIO\n    FLAGS DCP\n    PREGAP 00:02:00\n    INDEX 01 00:00:00\nFILE \"sub/b.flac\" WAVE\n  TRACK 02 AUDIO\n    TITLE \"Café — 日本語\"\n    INDEX 01 00:00:00\n  TRACK 03 DATA\n    INDEX 01 05:00:00\n";
const CUE_LINES_GARBAGE: &[&str] = &[
    "", "TRACK", "TRACK 01", "TRACK 99999999999 AUDIO", "TRACK 0 AUDIO", "TRACK 100 AUDIO", "TRACK 01 AUDIO extra", "TRACK -1 AUDIO",
    "INDEX", "INDEX 01", "INDEX 01 00:00", "INDEX 01 99:99:99", "INDEX 01 00:00:75", "INDEX 01 00:60:00",
    "INDEX 01 99999999999999999999:00:00", "INDEX 01 18446744073709551615:00:00", "INDEX 01 -1:00:00", "INDEX 01 00:00:00 00",
    "INDEX 99 00:00:00", "INDEX 00 00:00:00", "INDEX ZZ 00:00:00",
    "FILE", "FILE \"", "FILE \"a.flac", "FILE \"\" WAVE", "FILE a.flac", "FILE \"../../etc/passwd\" WAVE", "FILE \"/abs/path.flac\" WAVE",
    "FILE \"a\\\\b.flac\" WAVE", "FILE \"a.flac\" WAVE WAVE", "FILE \"./a.flac\" WAVE", "FILE \"sub//b.flac\" WAVE", "FILE \"a.flac\x00\" WAVE",
    "TITLE", "TITLE \"", "TITLE \"unterminated", "TITLE \"\"", "PERFORMER", "PERFORMER \"\"",
    "REM", "REM DATE", "REM DATE x", "REM DISCNUMBER", "REM DISCNUMBER 99999999999", "REM DISCNUMBER -1", "REM GENRE", "REM UNKNOWN thing",
    "PREGAP", "POSTGAP 99:99:99", "FLAGS", "ISRC", "CATALOG", "UNKNOWN DIRECTIVE", "\u{feff}", "\t\t", "; comment", "\u{0}", "\u{7f}\u{7f}",
];

fn cue_bytes_variants() -> Vec<(String, Vec<u8>)> {
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    let mut add = |name: &str, bytes: Vec<u8>| out.push((name.to_owned(), bytes));
    let base = CUE_ONE_FILE.as_bytes().to_vec();
    // Invalid or unusual encodings.
    add("encoding-lone-ff", [b"TITLE \"".to_vec(), vec![0xff], b"\"\n".to_vec(), base.clone()].concat());
    add("encoding-overlong-nul", [b"TITLE \"".to_vec(), vec![0xc0, 0x80], b"\"\n".to_vec(), base.clone()].concat());
    add("encoding-surrogate", [b"TITLE \"".to_vec(), vec![0xed, 0xa0, 0x80], b"\"\n".to_vec(), base.clone()].concat());
    add("encoding-truncated-multibyte", [base.clone(), vec![0xe2, 0x82]].concat());
    add("encoding-bom-then-invalid", [vec![0xef, 0xbb, 0xbf, 0xff, 0xfe], base.clone()].concat());
    add("encoding-bom-only", vec![0xef, 0xbb, 0xbf]);
    add("encoding-double-bom", [vec![0xef, 0xbb, 0xbf, 0xef, 0xbb, 0xbf], base.clone()].concat());
    add("encoding-utf16le", std::iter::once(0xffu8).chain(std::iter::once(0xfe)).chain(CUE_ONE_FILE.encode_utf16().flat_map(|unit| unit.to_le_bytes())).collect());
    add("encoding-utf16be", std::iter::once(0xfeu8).chain(std::iter::once(0xff)).chain(CUE_ONE_FILE.encode_utf16().flat_map(|unit| unit.to_be_bytes())).collect());
    add("encoding-latin1-accent", [b"TITLE \"Caf".to_vec(), vec![0xe9], b"\"\n".to_vec(), base.clone()].concat());
    add("encoding-all-bytes", (0u8..=255).collect());
    add("encoding-nul-bytes", vec![0u8; 4096]);
    add("encoding-crlf", CUE_ONE_FILE.replace('\n', "\r\n").into_bytes());
    add("encoding-cr-only", CUE_ONE_FILE.replace('\n', "\r").into_bytes());
    add("encoding-no-final-newline", CUE_ONE_FILE.trim_end().as_bytes().to_vec());
    add("empty", vec![]);
    add("only-blank-lines", b"\n\n\n\n".to_vec());
    // Order and structure.
    add("index-out-of-order", CUE_ONE_FILE.replace("INDEX 01 03:12:00", "INDEX 01 00:00:00").into_bytes());
    add("index-reversed", CUE_ONE_FILE.replace("INDEX 01 07:45:74", "INDEX 01 01:00:00").into_bytes());
    add("index-equal-start", CUE_ONE_FILE.replace("INDEX 01 03:12:00", "INDEX 01 00:00:00").into_bytes());
    add("index-duplicate-01", CUE_ONE_FILE.replace("INDEX 00 03:10:00", "INDEX 01 03:10:00").into_bytes());
    add("index-00-after-01", CUE_ONE_FILE.replace("    INDEX 00 03:10:00\n    INDEX 01 03:12:00\n", "    INDEX 01 03:12:00\n    INDEX 00 03:10:00\n").into_bytes());
    add("index-max-timestamp", CUE_ONE_FILE.replace("07:45:74", "99:59:74").into_bytes());
    add("index-huge-minutes", CUE_ONE_FILE.replace("07:45:74", "4294967295:59:74").into_bytes());
    add("index-u64-minutes", CUE_ONE_FILE.replace("07:45:74", "307445734561825860:00:00").into_bytes());
    add("index-u64-overflow-minutes", CUE_ONE_FILE.replace("07:45:74", "18446744073709551615:59:74").into_bytes());
    add("track-numbers-not-increasing", CUE_ONE_FILE.replace("TRACK 02", "TRACK 01").into_bytes());
    add("track-before-file", "TRACK 01 AUDIO\nINDEX 01 00:00:00\nFILE \"a.flac\" WAVE\n".to_owned().into_bytes());
    add("index-before-track", "FILE \"a.flac\" WAVE\nINDEX 01 00:00:00\n".to_owned().into_bytes());
    add("track-without-index", "FILE \"a.flac\" WAVE\nTRACK 01 AUDIO\n".to_owned().into_bytes());
    add("file-without-track", "FILE \"a.flac\" WAVE\n".to_owned().into_bytes());
    add("only-data-tracks", "FILE \"a.flac\" WAVE\nTRACK 01 MODE1/2352\nINDEX 01 00:00:00\n".to_owned().into_bytes());
    add("track-99", "FILE \"a.flac\" WAVE\nTRACK 99 AUDIO\nINDEX 01 00:00:00\n".to_owned().into_bytes());
    add("track-100", "FILE \"a.flac\" WAVE\nTRACK 100 AUDIO\nINDEX 01 00:00:00\n".to_owned().into_bytes());
    // References.
    for (name, reference) in [
        ("ref-missing", "missing.flac"), ("ref-parent", "../a.flac"), ("ref-absolute", "/etc/passwd"), ("ref-dot", "."), ("ref-dotdot", ".."),
        ("ref-cue-itself", "album.cue"), ("ref-directory", "sub"), ("ref-trailing-slash", "a.flac/"), ("ref-backslash", "sub\\b.flac"),
        ("ref-unicode", "Café — 日本語.flac"), ("ref-empty-component", "sub//b.flac"), ("ref-deep", "a/b/c/d/e/f/g/h/i/j/k/l/m/n/o/p/q/r/s/t.flac"),
        ("ref-long-255", &"x".repeat(251)), ("ref-long-4097", &"y".repeat(4097)), ("ref-spaces", "  a.flac  "), ("ref-nul", "a\u{0}.flac"),
    ] {
        add(name, format!("FILE \"{reference}\" WAVE\nTRACK 01 AUDIO\nINDEX 01 00:00:00\n").into_bytes());
    }
    // Size and volume.
    let header = "FILE \"a.flac\" WAVE\n";
    add("tracks-99-valid", format!("{header}{}", (1..=99).map(|number| format!("TRACK {number:02} AUDIO\nINDEX 01 {:02}:00:00\n", number % 100)).collect::<String>()).into_bytes());
    add("tracks-100000-lines", format!("{header}{}", (0..100_000).map(|_| "TRACK 01 AUDIO\n").collect::<String>()).into_bytes());
    add("file-lines-100000", (0..100_000).map(|_| "FILE \"a.flac\" WAVE\n").collect::<String>().into_bytes());
    add("file-lines-20000-distinct", (0..20_000).map(|number| format!("FILE \"f{number}.flac\" WAVE\n")).collect::<String>().into_bytes());
    add("rem-lines-200000", format!("{header}{}TRACK 01 AUDIO\nINDEX 01 00:00:00\n", (0..200_000).map(|_| "REM GENRE \"x\"\n").collect::<String>()).into_bytes());
    add("performer-lines-100000-distinct", format!("{header}{}TRACK 01 AUDIO\nINDEX 01 00:00:00\n", (0..100_000).map(|number| format!("PERFORMER \"p{number}\"\n")).collect::<String>()).into_bytes());
    add("title-1MiB-line", format!("{header}TITLE \"{}\"\nTRACK 01 AUDIO\nINDEX 01 00:00:00\n", "t".repeat(1 << 20)).into_bytes());
    add("line-without-newline-3MiB", vec![b'A'; 3 << 20]);
    add("whitespace-only-3MiB", vec![b' '; 3 << 20]);
    add("keyword-with-3MiB-rest", [b"TITLE ".to_vec(), vec![b'"'; 3 << 20]].concat());
    add("size-exactly-4MiB", { let mut bytes = base.clone(); bytes.resize(4 << 20, b'\n'); bytes });
    add("size-4MiB-plus-1", { let mut bytes = base.clone(); bytes.resize((4 << 20) + 1, b'\n'); bytes });
    add("nested-quotes-1000000", [b"TITLE ".to_vec(), "\"\"".repeat(500_000).into_bytes()].concat());
    add("many-blank-lines-3MiB", vec![b'\n'; 3 << 20]);
    out
}

fn push_mutations(cases: &mut Vec<Case>, format: &'static str, name: &str, kind: Kind, ext: &'static str, bytes: &[u8]) {
    let n = bytes.len();
    let mut push = |group: &'static str, label: String, mutated: Vec<u8>| cases.push(Case::new(format, group, format!("{name}: {label}"), kind, ext, mutated));
    push("valid", "undamaged".into(), bytes.to_vec());
    // Single-byte changes at every position (first and last 1 KiB of a large file).
    let positions: Vec<usize> = if n <= 2048 { (0..n).collect() } else { (0..1024).chain(n - 1024..n).collect() };
    for &position in &positions {
        for (tag, value) in [("0x00", 0x00u8), ("0xFF", 0xff), ("0x7F", 0x7f), ("0x80", 0x80), ("xor-0x80", bytes[position] ^ 0x80), ("+1", bytes[position].wrapping_add(1)), ("-1", bytes[position].wrapping_sub(1))] {
            let mut changed = bytes.to_vec();
            changed[position] = value;
            push("byte", format!("byte {position} = {tag}"), changed);
        }
    }
    // Declared sizes: 4 and 8 byte fields, both byte orders, at every window position.
    let window_positions: Vec<usize> = if n <= 1024 { (0..n).collect() } else { (0..512).chain(n - 256..n).collect() };
    for &position in &window_positions {
        for little in [true, false] {
            if position + 4 <= n {
                for value in [0xffff_ffffu32, 0x7fff_ffff, 0x8000_0000, 0x1000_0000, 0x0000_0000, 1] {
                    let mut changed = bytes.to_vec();
                    changed[position..position + 4].copy_from_slice(&if little { value.to_le_bytes() } else { value.to_be_bytes() });
                    push("size32", format!("u32 {} at {position} = {value:#x}", if little { "LE" } else { "BE" }), changed);
                }
            }
            if position + 8 <= n && (position < 192 || position + 96 >= n) {
                for value in [u64::MAX, i64::MAX as u64, 1u64 << 63, 1u64 << 40, 1u64 << 32, 0] {
                    let mut changed = bytes.to_vec();
                    changed[position..position + 8].copy_from_slice(&if little { value.to_le_bytes() } else { value.to_be_bytes() });
                    push("size64", format!("u64 {} at {position} = {value:#x}", if little { "LE" } else { "BE" }), changed);
                }
            }
        }
    }
    // Truncations: every length up to 256, then 32 evenly spaced, then the last 4 bytes.
    let mut lengths: Vec<usize> = (0..n.min(257)).collect();
    lengths.extend((1..32).map(|step| n * step / 32));
    lengths.extend((1..=4).map(|back| n.saturating_sub(back)));
    lengths.sort_unstable();
    lengths.dedup();
    for length in lengths {
        push("truncated", format!("truncated to {length}"), bytes[..length].to_vec());
    }
    // Junk before and after.
    for count in [1usize, 7, 64, 1500] {
        push("junk", format!("{count} junk bytes before"), [vec![0xA5; count], bytes.to_vec()].concat());
        push("junk", format!("{count} junk bytes after"), [bytes.to_vec(), vec![0x5A; count]].concat());
    }
    // Zeros and one repeated byte.
    push("zeros", "all zeros".into(), vec![0; n]);
    push("zeros", "all 0xFF".into(), vec![0xff; n]);
}

fn cue_line_mutations(cases: &mut Vec<Case>, name: &str, text: &str) {
    let lines: Vec<&str> = text.lines().collect();
    let join = |lines: &[String]| lines.join("\n").into_bytes();
    let owned: Vec<String> = lines.iter().map(|line| (*line).to_owned()).collect();
    let mut push = |group: &'static str, label: String, bytes: Vec<u8>| cases.push(Case::new("cue", group, format!("{name}: {label}"), Kind::Cue, "cue", bytes));
    for index in 0..owned.len() {
        let mut deleted = owned.clone();
        deleted.remove(index);
        push("line", format!("delete line {index}"), join(&deleted));
        let mut doubled = owned.clone();
        doubled.insert(index, owned[index].clone());
        push("line", format!("duplicate line {index}"), join(&doubled));
        if index + 1 < owned.len() {
            let mut swapped = owned.clone();
            swapped.swap(index, index + 1);
            push("line", format!("swap lines {index} and {}", index + 1), join(&swapped));
        }
        for (garbage_index, garbage) in CUE_LINES_GARBAGE.iter().enumerate() {
            let mut replaced = owned.clone();
            replaced[index] = (*garbage).to_owned();
            push("line", format!("line {index} replaced by garbage #{garbage_index}"), join(&replaced));
            let mut inserted = owned.clone();
            inserted.insert(index, (*garbage).to_owned());
            push("line", format!("garbage #{garbage_index} inserted before line {index}"), join(&inserted));
        }
    }
    // Reversed and shuffled order of all lines.
    let mut reversed = owned.clone();
    reversed.reverse();
    push("line", "all lines reversed".into(), join(&reversed));
    for step in 2..6 {
        let shuffled: Vec<String> = (0..owned.len()).map(|index| owned[(index * step + step) % owned.len()].clone()).collect();
        push("line", format!("lines permuted with step {step}"), join(&shuffled));
    }
}

fn flac() -> Vec<u8> {
    metadata::synthetic_flac(&[("TITLE", "Referenced")])
}

fn build_cases() -> Vec<Case> {
    let mut cases = Vec::new();
    for base in bases() {
        push_mutations(&mut cases, base.format, base.name, base.kind, base.ext, &base.bytes);
    }
    for (name, text) in [("cue-one-file", CUE_ONE_FILE), ("cue-two-files", CUE_TWO_FILES)] {
        push_mutations(&mut cases, "cue", name, Kind::Cue, "cue", text.as_bytes());
        cue_line_mutations(&mut cases, name, text);
    }
    for (name, bytes) in cue_bytes_variants() {
        cases.push(Case::new("cue", "cue-special", name, Kind::Cue, "cue", bytes));
    }
    // Canaries: prove that the detector sees each kind of misbehaviour.
    for (ext, label) in [("canary-panic", "panics"), ("canary-abort", "aborts the process"), ("canary-alloc", "asks for 64 GiB"), ("canary-slow", "sleeps 700 ms"), ("canary-heavy", "holds 100 MiB"), ("canary-hang", "never returns")] {
        cases.push(Case::new("canary", "canary", format!("canary {label}"), Kind::Parser, ext, vec![]));
    }
    // Structured real-indexer cases, one library folder each.
    for base in bases() {
        cases.push(Case::new(base.format, "structured", format!("{}: undamaged through the indexer", base.name), Kind::Indexer, base.ext, base.bytes.clone()));
    }
    let audio = |name: &str| (name.to_owned(), flac());
    for (name, bytes) in cue_bytes_variants() {
        let mut case = Case::new("cue", "structured", format!("{name}: sheet in a library with a.flac and sub/b.flac"), Kind::Folder, "cue", bytes);
        case.extra = vec![audio("a.flac"), audio("sub/b.flac")];
        cases.push(case);
    }
    for (name, text) in [("cue-one-file", CUE_ONE_FILE), ("cue-two-files", CUE_TWO_FILES)] {
        let mut ok = Case::new("cue", "structured", format!("{name}: valid sheet, referenced files present"), Kind::Folder, "cue", text.as_bytes().to_vec());
        ok.extra = vec![audio("a.flac"), audio("sub/b.flac")];
        cases.push(ok);
        for (what, extra, links, directories) in [
            ("referenced files absent", vec![], vec![], vec![]),
            ("referenced files are zero-length", vec![("a.flac".to_owned(), vec![]), ("sub/b.flac".to_owned(), vec![])], vec![], vec![]),
            ("referenced files are text", vec![("a.flac".to_owned(), b"not audio".to_vec()), ("sub/b.flac".to_owned(), b"not audio".to_vec())], vec![], vec![]),
            ("referenced files are damaged flac", vec![("a.flac".to_owned(), flac()[..30].to_vec()), ("sub/b.flac".to_owned(), vec![0xff; 400])], vec![], vec![]),
            ("a.flac is a directory", vec![audio("sub/b.flac")], vec![], vec!["a.flac".to_owned()]),
            ("a.flac is a symlink to a real file", vec![audio("real.flac"), audio("sub/b.flac")], vec![("a.flac".to_owned(), "real.flac".to_owned())], vec![]),
            ("a.flac is a dangling symlink", vec![audio("sub/b.flac")], vec![("a.flac".to_owned(), "nowhere.flac".to_owned())], vec![]),
            ("a.flac is a symlink loop", vec![audio("sub/b.flac")], vec![("a.flac".to_owned(), "a.flac".to_owned())], vec![]),
            ("only sub/b.flac present", vec![audio("sub/b.flac")], vec![], vec![]),
            ("only a.flac present", vec![audio("a.flac")], vec![], vec![]),
        ] {
            let mut case = Case::new("cue", "structured", format!("{name}: {what}"), Kind::Folder, "cue", text.as_bytes().to_vec());
            case.extra = extra;
            case.links = links;
            case.directories = directories;
            cases.push(case);
        }
    }
    // Many sheets in one library and one sheet naming many present files.
    let mut many_sheets = Case::new("cue", "structured", "200 sheets over the same two audio files".into(), Kind::Folder, "cue", CUE_TWO_FILES.as_bytes().to_vec());
    many_sheets.extra = vec![audio("a.flac"), audio("sub/b.flac")];
    for number in 0..200 {
        many_sheets.extra.push((format!("sheet{number}.cue"), CUE_TWO_FILES.as_bytes().to_vec()));
    }
    cases.push(many_sheets);
    let sheet_for_many: String = (0..300).map(|number| format!("FILE \"f{number}.flac\" WAVE\nTRACK 01 AUDIO\nINDEX 01 00:00:00\n")).collect();
    let mut many_files = Case::new("cue", "structured", "one sheet naming 300 present files".into(), Kind::Folder, "cue", sheet_for_many.into_bytes());
    many_files.extra = (0..300).map(|number| audio(&format!("f{number}.flac"))).collect();
    cases.push(many_files);
    // Every other format as a damaged track beside a good one in the same folder.
    for base in bases() {
        let mut damaged = base.bytes.clone();
        damaged.truncate(damaged.len() / 2);
        let mut case = Case::new(base.format, "structured", format!("{}: half file beside good files", base.name), Kind::Folder, base.ext, damaged);
        case.extra = vec![audio("good.flac"), ("good.wav".to_owned(), pcm())];
        cases.push(case);
    }
    cases
}

fn pcm() -> Vec<u8> {
    let data = vec![0u8; 400];
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    for (width, value) in [(2, 1u32), (2, 2), (4, 44100), (4, 176_400), (2, 4), (2, 16)] {
        out.extend_from_slice(&value.to_le_bytes()[..width]);
    }
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&data);
    out
}

// ---------------------------------------------------------------- running one case
fn run_case(case: &Case, as_indexer: bool) {
    let kind = match (case.kind, as_indexer) {
        (Kind::Parser, true) => Kind::Indexer,
        (Kind::Cue, true) => Kind::Folder,
        (kind, _) => kind,
    };
    match kind {
        Kind::Parser => {
            let reader = Cursor::new(case.bytes.clone());
            match case.ext {
                "ape" => drop(metadata::parse_ape(reader)),
                "aac" => drop(metadata::parse_aac(reader)),
                "dsf" => drop(metadata::parse_dsf(reader)),
                "canary-abort" => std::process::abort(),
                "canary-alloc" => {
                    let huge: Vec<u8> = Vec::with_capacity(64 << 30);
                    std::hint::black_box(&huge);
                }
                "canary-slow" => std::thread::sleep(std::time::Duration::from_millis(700)),
                "canary-heavy" => {
                    let held = vec![1u8; 100 << 20];
                    std::hint::black_box(&held);
                }
                "canary-hang" => loop {
                    std::thread::sleep(std::time::Duration::from_secs(1));
                },
                other => panic!("no parser for {other}"),
            }
        }
        Kind::Cue => {
            if let Ok(sheet) = cue::parse(&case.bytes) {
                for file in &sheet.files {
                    let _ = cue::resolve_file_from_sheet(Path::new("album.cue"), file);
                }
            }
        }
        Kind::Indexer | Kind::Folder => {
            let library = Scratch::new();
            let database = Scratch::new();
            let root = library.path();
            if kind == Kind::Indexer {
                std::fs::write(root.join(format!("track.{}", case.ext)), &case.bytes).unwrap();
            } else {
                // A damaged non-sheet case keeps its own extension; a sheet case is `album.cue`.
                let main = if case.ext == "cue" { "album.cue".to_owned() } else { format!("damaged.{}", case.ext) };
                std::fs::write(root.join(main), &case.bytes).unwrap();
                let mut extra = case.extra.clone();
                if as_indexer && case.kind == Kind::Cue {
                    extra = vec![("a.flac".to_owned(), flac()), ("sub/b.flac".to_owned(), flac())];
                }
                for directory in &case.directories {
                    std::fs::create_dir_all(root.join(directory)).unwrap();
                }
                for (name, bytes) in &extra {
                    let path = root.join(name);
                    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                    std::fs::write(path, bytes).unwrap();
                }
                for (name, target) in &case.links {
                    std::os::unix::fs::symlink(target, root.join(name)).unwrap();
                }
            }
            let mut catalog = Catalog::open(database.path().join("catalog.sqlite3")).unwrap();
            if let Ok(report) = catalog.add_source(root, "measurement") {
                let _ = catalog.verify_source(report.source_id);
            }
        }
    }
}

// ---------------------------------------------------------------- child protocol
static PANIC: Mutex<Option<(String, String)>> = Mutex::new(None);

fn clean(text: &str) -> String {
    text.chars().map(|character| if character.is_control() { ' ' } else { character }).take(140).collect()
}

fn child(idfile: &str, from: usize, as_indexer: bool) {
    let cases = build_cases();
    let ids: Vec<usize> = std::fs::read_to_string(idfile).unwrap().lines().map(|line| line.parse().unwrap()).collect();
    std::panic::set_hook(Box::new(|info| {
        let location = info.location().map(|place| format!("{}:{}", place.file(), place.line())).unwrap_or_default();
        let message = info.payload().downcast_ref::<&str>().map(|text| (*text).to_owned()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
        *PANIC.lock().unwrap() = Some((message, location));
    }));
    for &id in &ids[from..] {
        println!("@@START\t{id}");
        let base = LIVE.load(Relaxed);
        PEAK.store(base, Relaxed);
        MAX_REQUEST.store(0, Relaxed);
        let started = std::time::Instant::now();
        let outcome = catch_unwind(AssertUnwindSafe(|| run_case(&cases[id], as_indexer)));
        let millis = started.elapsed().as_millis();
        let peak = PEAK.load(Relaxed).saturating_sub(base);
        let request = MAX_REQUEST.load(Relaxed);
        let (status, location, message) = match outcome {
            Ok(()) => ("ok".to_owned(), String::new(), String::new()),
            Err(_) => {
                let (message, location) = PANIC.lock().unwrap().take().unwrap_or_default();
                ("panic".to_owned(), location, clean(&message))
            }
        };
        println!("@@END\t{id}\t{status}\t{millis}\t{peak}\t{request}\t{location}\t{message}");
    }
    println!("@@DONE");
}

#[derive(Clone, Debug)]
enum Status {
    Ok,
    Panic { location: String, message: String },
    Crash(String),
    Hang,
}

#[derive(Clone, Debug)]
struct Outcome {
    id: usize,
    status: Status,
    millis: u128,
    peak: usize,
    request: usize,
}

impl Outcome {
    fn flagged(&self) -> bool {
        !matches!(self.status, Status::Ok) || self.millis > 500 || self.peak > MIB64 || self.request > MIB64
    }
}

const MIB64: usize = 64 << 20;

fn run_children(ids: &[usize], as_indexer: bool, work: &Path) -> Vec<Outcome> {
    use std::os::unix::process::{CommandExt, ExitStatusExt};
    use std::process::{Command, Stdio};
    use std::sync::mpsc;
    use std::time::Duration;
    let idfile = work.join(if as_indexer { "ids-indexer.txt" } else { "ids-parser.txt" });
    std::fs::write(&idfile, ids.iter().map(|id| format!("{id}\n")).collect::<String>()).unwrap();
    let mut outcomes = Vec::new();
    let mut from = 0usize;
    let executable = std::env::current_exe().unwrap();
    while from < ids.len() {
        let mut command = Command::new(&executable);
        command
            .args(["--exact", "panic_measurement_formats::formats_measurement", "--nocapture", "--test-threads=1", "--include-ignored"])
            .env("SONANTE_FMT_IDFILE", &idfile)
            .env("SONANTE_FMT_FROM", from.to_string())
            .env("SONANTE_FMT_INDEXER", if as_indexer { "1" } else { "0" })
            .env_remove("SONANTE_FMT_REPORT")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        unsafe {
            command.pre_exec(|| {
                let limit = libc::rlimit { rlim_cur: 6 << 30, rlim_max: 6 << 30 };
                libc::setrlimit(libc::RLIMIT_AS, &limit);
                Ok(())
            });
        }
        let mut process = command.spawn().unwrap();
        let (sender, receiver) = mpsc::channel::<(bool, String)>();
        for (is_stdout, stream) in [(true, Box::new(process.stdout.take().unwrap()) as Box<dyn std::io::Read + Send>), (false, Box::new(process.stderr.take().unwrap()))] {
            let sender = sender.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(stream).lines().map_while(Result::ok) {
                    if sender.send((is_stdout, line)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(sender);
        let mut running: Option<usize> = None;
        let mut stderr_tail: Vec<String> = Vec::new();
        let mut done = false;
        let mut hung = false;
        loop {
            match receiver.recv_timeout(Duration::from_secs(10)) {
                Ok((true, line)) => {
                    let fields: Vec<&str> = line.split('\t').collect();
                    match fields.first().copied() {
                        Some("@@START") => running = Some(fields[1].parse().unwrap()),
                        Some("@@END") => {
                            let id: usize = fields[1].parse().unwrap();
                            let status = if fields[2] == "ok" { Status::Ok } else { Status::Panic { location: fields[6].to_owned(), message: fields.get(7).copied().unwrap_or("").to_owned() } };
                            outcomes.push(Outcome { id, status, millis: fields[3].parse().unwrap(), peak: fields[4].parse().unwrap(), request: fields[5].parse().unwrap() });
                            running = None;
                            from += 1;
                        }
                        Some("@@DONE") => done = true,
                        _ => {}
                    }
                }
                Ok((false, line)) => {
                    stderr_tail.push(line);
                    if stderr_tail.len() > 4 {
                        stderr_tail.remove(0);
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    hung = true;
                    let _ = process.kill();
                    break;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        let exit = process.wait().unwrap();
        if done {
            break;
        }
        // The child did not finish: the case it was running is the culprit.
        let id = running.unwrap_or(ids[from]);
        let detail = match exit.signal() {
            Some(signal) => format!("signal {signal}: {}", clean(&stderr_tail.join(" | "))),
            None => format!("exit {:?}: {}", exit.code(), clean(&stderr_tail.join(" | "))),
        };
        outcomes.push(Outcome { id, status: if hung { Status::Hang } else { Status::Crash(detail) }, millis: if hung { 10_000 } else { 0 }, peak: 0, request: 0 });
        from = ids.iter().position(|candidate| *candidate == id).unwrap() + 1;
    }
    outcomes
}

fn library_of(location: &str) -> &'static str {
    if location.contains("lofty") {
        "lofty"
    } else if location.contains("symphonia") {
        "symphonia"
    } else if location.starts_with("src/") || location.contains("sqlite-catalog") {
        "sonante catalog"
    } else if location.contains("rusqlite") {
        "rusqlite"
    } else if location.contains("/rustc/") || location.contains("library/") {
        "std/core"
    } else {
        "other"
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect::<Vec<_>>().join("")
}

#[test]
#[ignore = "measurement harness (about one minute); run it explicitly, see the module comment"]
fn formats_measurement() {
    if let Ok(idfile) = std::env::var("SONANTE_FMT_IDFILE") {
        child(&idfile, std::env::var("SONANTE_FMT_FROM").unwrap().parse().unwrap(), std::env::var("SONANTE_FMT_INDEXER").unwrap() == "1");
        return;
    }
    let cases = build_cases();
    let work = Scratch::new();
    let started = std::time::Instant::now();
    let ids: Vec<usize> = (0..cases.len()).collect();
    let first = run_children(&ids, false, work.path());
    let flagged: Vec<usize> = first.iter().filter(|outcome| outcome.flagged() && matches!(cases[outcome.id].kind, Kind::Parser | Kind::Cue) && cases[outcome.id].format != "canary").map(|outcome| outcome.id).collect();
    let second = run_children(&flagged, true, work.path());
    let mut report: Vec<String> = Vec::new();
    report.push(format!("cases: {} (elapsed {} s)", cases.len(), started.elapsed().as_secs()));
    for format in ["ape", "aac", "dsf", "cue", "canary"] {
        let mine: Vec<&Outcome> = first.iter().filter(|outcome| cases[outcome.id].format == format).collect();
        let count = |predicate: &dyn Fn(&Outcome) -> bool| mine.iter().filter(|outcome| predicate(outcome)).count();
        let by_group = |group: &str| mine.iter().filter(|outcome| cases[outcome.id].group == group).count();
        report.push(format!(
            "{format}: {} cases | undamaged {} | byte {} size32 {} size64 {} truncated {} junk {} zeros {} line {} special {} structured-indexer {} | panic {} crash {} hang {} slow>500ms {} heavy>64MiB {}",
            mine.len(), by_group("valid"), by_group("byte"), by_group("size32"), by_group("size64"), by_group("truncated"), by_group("junk"), by_group("zeros"), by_group("line"), by_group("cue-special"), by_group("structured"),
            count(&|outcome| matches!(outcome.status, Status::Panic { .. })),
            count(&|outcome| matches!(outcome.status, Status::Crash(_))),
            count(&|outcome| matches!(outcome.status, Status::Hang)),
            count(&|outcome| outcome.millis > 500 && matches!(outcome.status, Status::Ok)),
            count(&|outcome| outcome.peak > MIB64 || outcome.request > MIB64),
        ));
    }
    report.push(format!("flagged in the parser pass and re-run through the real indexer: {}", flagged.len()));
    // Distinct sites, smallest reproducer first.
    let mut sites: std::collections::BTreeMap<String, Vec<(&Outcome, bool)>> = std::collections::BTreeMap::new();
    for (outcome, via_indexer) in first.iter().map(|outcome| (outcome, false)).chain(second.iter().map(|outcome| (outcome, true))) {
        if !outcome.flagged() {
            continue;
        }
        let kind = match &outcome.status {
            Status::Panic { location, message } => format!("PANIC [{}] {location} {message:?}", library_of(location)),
            Status::Crash(detail) => format!("CRASH {}", detail.split(':').next().unwrap_or("")),
            Status::Hang => "HANG".to_owned(),
            Status::Ok if outcome.millis > 500 => "SLOW".to_owned(),
            Status::Ok => "HEAVY".to_owned(),
        };
        sites.entry(format!("{} | {}", cases[outcome.id].format, kind)).or_default().push((outcome, via_indexer));
    }
    if sites.is_empty() {
        report.push("no panic, crash, hang, slow or heavy case in any pass".to_owned());
    }
    for (site, rows) in &sites {
        let parser_rows = rows.iter().filter(|(_, via)| !via).count();
        let indexer_rows = rows.iter().filter(|(_, via)| *via).count();
        let indexer_bad = rows.iter().filter(|(outcome, via)| *via && !matches!(outcome.status, Status::Ok)).count();
        report.push(format!("{site}: {parser_rows} in the parser pass, {indexer_rows} re-run through the indexer ({indexer_bad} of them panic/crash/hang there)"));
        let mut ordered: Vec<&(&Outcome, bool)> = rows.iter().collect();
        ordered.sort_by_key(|(outcome, _)| cases[outcome.id].bytes.len());
        for (outcome, via) in ordered.into_iter().take(3) {
            let case = &cases[outcome.id];
            let shown = if case.bytes.len() <= 200 { hex(&case.bytes) } else { format!("{} bytes", case.bytes.len()) };
            let detail = match &outcome.status {
                Status::Crash(detail) => detail.clone(),
                _ => format!("{} ms, peak {} KiB, largest request {} KiB", outcome.millis, outcome.peak / 1024, outcome.request / 1024),
            };
            report.push(format!("    {} [{}] {}: {} | {shown}", if *via { "indexer" } else { "parser " }, case.ext, case.label, detail));
            if let Ok(dir) = std::env::var("SONANTE_FMT_REPRO") {
                std::fs::create_dir_all(&dir).unwrap();
                let name: String = format!("{}-{}", case.format, outcome.id).chars().collect();
                std::fs::write(Path::new(&dir).join(format!("{name}.{}", case.ext)), &case.bytes).unwrap();
            }
        }
    }
    let text = report.join("\n");
    println!("\n=== FORMAT PANIC MEASUREMENT ===\n{text}\n=== END ===");
    if let Ok(path) = std::env::var("SONANTE_FMT_REPORT") {
        std::fs::write(path, &text).unwrap();
    }
    let canary = |label: &str| first.iter().find(|outcome| cases[outcome.id].label.ends_with(label)).unwrap();
    assert!(matches!(&canary("panics").status, Status::Panic { location, .. } if location.contains("panic_measurement_formats.rs")));
    assert!(matches!(&canary("aborts the process").status, Status::Crash(detail) if detail.contains("signal 6")));
    assert!(matches!(&canary("asks for 64 GiB").status, Status::Crash(detail) if detail.contains("memory allocation")), "{:?}", canary("asks for 64 GiB").status);
    assert!(canary("sleeps 700 ms").millis >= 700 && matches!(canary("sleeps 700 ms").status, Status::Ok));
    assert!(canary("holds 100 MiB").peak >= 100 << 20);
    assert!(matches!(canary("never returns").status, Status::Hang));
    assert!(cases.len() > 10_000, "{} cases", cases.len());
    assert!(!first.iter().any(|outcome| cases[outcome.id].group == "valid" && !matches!(outcome.status, Status::Ok)), "an undamaged input must not misbehave");
}

/// Time of `cue::parse` and of the real indexer for a sheet of N distinct PERFORMER lines
/// (the smallest form of the hang found by `formats_measurement`), against N repeats of one name.
#[test]
fn cue_performer_scaling() {
    if std::env::var("SONANTE_FMT_IDFILE").is_ok() {
        return;
    }
    let largest: usize = std::env::var("SONANTE_FMT_SCALE_MAX").ok().and_then(|value| value.parse().ok()).unwrap_or(20_000);
    let mut lines = Vec::new();
    let mut count = 2_500usize;
    while count <= largest {
        for distinct in [true, false] {
            let body: String = (0..count).map(|number| if distinct { format!("PERFORMER p{number}\n") } else { "PERFORMER p\n".to_owned() }).collect();
            let sheet = format!("FILE \"a.flac\" WAVE\n{body}TRACK 01 AUDIO\nINDEX 01 00:00:00\n").into_bytes();
            let started = std::time::Instant::now();
            let parsed = cue::parse(&sheet).map(|sheet| sheet.tracks.len());
            let parse_ms = started.elapsed().as_millis();
            let mut case = Case::new("cue", "scaling", "scaling".into(), Kind::Folder, "cue", sheet.clone());
            case.extra = vec![("a.flac".to_owned(), flac())];
            let started = std::time::Instant::now();
            run_case(&case, false);
            lines.push(format!("N={count:>7} {} sheet {:>8} bytes: cue::parse {parse_ms:>7} ms (tracks {parsed:?}); add_source+verify {:>7} ms", if distinct { "distinct" } else { "repeated" }, sheet.len(), started.elapsed().as_millis()));
        }
        count *= 2;
    }
    println!("\n=== CUE PERFORMER SCALING ===\n{}\n=== END ===", lines.join("\n"));
}
