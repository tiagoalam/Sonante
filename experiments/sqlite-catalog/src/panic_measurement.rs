//! MEASUREMENT ONLY. Passes a synthetic set of damaged audio files through the
//! real indexer (and, separately, the format parsers) inside `catch_unwind` and
//! records whether any of them makes `lofty`, the catalog's own parsers or the
//! standard library panic. Nothing here changes indexing logic; a panic found is
//! reported, never asserted away. In the release app `panic = "abort"` would turn
//! any of these panics into a crash of the whole process.
//!
//! Run: `cargo test --locked --offline panic_measurement -- --nocapture`
//! (set `SONANTE_PANIC_REPORT=/path/report.txt` to also write the report).

use super::{metadata, Catalog};
use std::collections::BTreeMap;
use std::io::Cursor;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Mutex;

struct Scratch(std::path::PathBuf);
impl Scratch {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!("sonante-panic-measure-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        std::fs::create_dir_all(&path).unwrap();
        Scratch(path)
    }
    fn path(&self) -> &std::path::Path { &self.0 }
}
impl Drop for Scratch {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

struct Base {
    name: &'static str,
    ext: &'static str,
    bytes: Vec<u8>,
}

fn wav() -> Vec<u8> {
    let data = vec![0u8; 400];
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&44100u32.to_le_bytes());
    out.extend_from_slice(&(44100u32 * 4).to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&data);
    out
}

fn bases() -> Vec<Base> {
    use lofty::tag::{ItemKey, TagType};
    let tags: &[(ItemKey, &str)] = &[(ItemKey::TrackTitle, "Title"), (ItemKey::TrackArtist, "Artist"), (ItemKey::AlbumTitle, "Album")];
    vec![
        Base { name: "flac", ext: "flac", bytes: include_bytes!("fixtures/synthetic.flac").to_vec() },
        Base { name: "flac-tagged", ext: "flac", bytes: metadata::synthetic_flac(&[("TITLE", "Title"), ("ARTIST", "Artist")]) },
        Base { name: "mp3", ext: "mp3", bytes: metadata::synthetic_mp3(&[], false) },
        Base { name: "mp3-id3v2", ext: "mp3", bytes: metadata::synthetic_mp3(&[(TagType::Id3v2, tags)], false) },
        Base { name: "m4a-aac", ext: "m4a", bytes: include_bytes!("fixtures/synthetic-aac.m4a").to_vec() },
        Base { name: "m4a-alac", ext: "m4a", bytes: include_bytes!("fixtures/synthetic-alac.m4a").to_vec() },
        Base { name: "ogg-vorbis", ext: "ogg", bytes: include_bytes!("fixtures/synthetic-vorbis.ogg").to_vec() },
        Base { name: "ogg-speex", ext: "ogg", bytes: include_bytes!("fixtures/synthetic-speex.ogg").to_vec() },
        Base { name: "opus", ext: "opus", bytes: include_bytes!("fixtures/synthetic-opus.opus").to_vec() },
        Base { name: "wav", ext: "wav", bytes: wav() },
        Base { name: "wavpack", ext: "wv", bytes: metadata::synthetic_wavpack() },
        Base { name: "aiff", ext: "aiff", bytes: metadata::synthetic_aiff(&[], &[], false) },
    ]
}

/// Deterministic pseudo-random bytes (xorshift), so the set is reproducible.
fn garbage(seed: u64, len: usize) -> Vec<u8> {
    let mut state = seed | 1;
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state & 0xff) as u8
        })
        .collect()
}

struct Case {
    label: String,
    ext: &'static str,
    bytes: Vec<u8>,
}

fn corpus() -> Vec<Case> {
    let bases = bases();
    let mut cases = Vec::new();
    for base in &bases {
        let n = base.bytes.len();
        let mut push = |kind: &str, ext: &'static str, bytes: Vec<u8>| cases.push(Case { label: format!("{}:{kind}", base.name), ext, bytes });
        push("valid", base.ext, base.bytes.clone());
        push("empty", base.ext, Vec::new());
        for cut in [1usize, 4, 12, 44] {
            push(&format!("truncated-{cut}"), base.ext, base.bytes[..cut.min(n)].to_vec());
        }
        push("truncated-half", base.ext, base.bytes[..n / 2].to_vec());
        push("truncated-minus-1", base.ext, base.bytes[..n.saturating_sub(1)].to_vec());
        push("zeros", base.ext, vec![0; n]);
        push("garbage", base.ext, garbage(7, n));
        let mut header_then_garbage = base.bytes[..n.min(64)].to_vec();
        header_then_garbage.extend(garbage(11, n.saturating_sub(64)));
        push("valid-header-garbage-body", base.ext, header_then_garbage);
        let mut tail_garbage = base.bytes[..n / 2].to_vec();
        tail_garbage.extend(garbage(13, n - n / 2));
        push("half-valid-then-garbage", base.ext, tail_garbage);
    }
    // Wrong extension: the content of one family under every other extension.
    let extensions = ["flac", "mp3", "m4a", "ogg", "wav", "opus", "aiff", "wv"];
    for base in bases.iter().filter(|base| ["flac", "mp3-id3v2", "m4a-aac", "ogg-vorbis", "wav", "wavpack", "aiff"].contains(&base.name)) {
        for ext in extensions {
            if ext != base.ext {
                cases.push(Case { label: format!("{}:content-as-.{ext}", base.name), ext, bytes: base.bytes.clone() });
            }
        }
    }
    cases
}

fn parse_directly(ext: &str, bytes: Vec<u8>) {
    let reader = Cursor::new(bytes);
    let _ = match ext {
        "wav" => metadata::parse_wav(reader),
        "aif" | "aiff" => metadata::parse_aiff(reader),
        "aifc" => metadata::parse_aifc(reader),
        "aac" => metadata::parse_aac(reader),
        "ape" => metadata::parse_ape(reader),
        "flac" => metadata::parse_flac(reader),
        "mp3" => metadata::parse_mp3(reader),
        "m4a" | "mp4" => metadata::parse_mp4(reader),
        "ogg" | "oga" | "opus" => metadata::parse_ogg(reader),
        "dsf" => metadata::parse_dsf(reader),
        "dff" => metadata::parse_dff(reader),
        "wv" => metadata::parse_wavpack(reader),
        _ => return,
    };
}

#[derive(Default)]
struct Captured(Mutex<Vec<(String, String)>>);

fn library_of(location: &str) -> &'static str {
    if location.contains("lofty") {
        "lofty"
    } else if location.contains("symphonia") {
        "symphonia"
    } else if location.contains("sonante-sqlite-catalog") || location.starts_with("src/") || location.contains("sqlite-catalog/src") {
        "sonante catalog parser"
    } else if location.contains("rusqlite") {
        "rusqlite"
    } else if location.contains("/rustc/") || location.contains("library/") {
        "std/core"
    } else {
        "other"
    }
}

/// Runs `work` and returns the panic (message, location) if it panicked.
fn guarded(captured: &Captured, work: impl FnOnce()) -> Option<(String, String)> {
    captured.0.lock().unwrap().clear();
    let outcome = catch_unwind(AssertUnwindSafe(work));
    let recorded = captured.0.lock().unwrap().pop();
    outcome.err().map(|payload| {
        recorded.unwrap_or_else(|| {
            let message = payload.downcast_ref::<&str>().map(|text| (*text).to_owned()).or_else(|| payload.downcast_ref::<String>().cloned()).unwrap_or_default();
            (message, "unknown".into())
        })
    })
}

#[test]
fn panic_measurement_damaged_audio_files_through_the_indexer_and_the_parsers() {
    use std::sync::Arc;
    let captured = Arc::new(Captured::default());
    let measuring_thread = std::thread::current().id();
    let previous = std::panic::take_hook();
    let hook_capture = captured.clone();
    std::panic::set_hook(Box::new(move |info| {
        if std::thread::current().id() == measuring_thread {
            let location = info.location().map(|place| format!("{}:{}", place.file(), place.line())).unwrap_or_default();
            let message = info.payload().downcast_ref::<&str>().map(|text| (*text).to_owned()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
            hook_capture.0.lock().unwrap().push((message, location));
        } else {
            previous(info);
        }
    }));

    let cases = corpus();
    let mut report = Vec::new();
    let mut a_panics: Vec<(String, String, String)> = Vec::new();
    let mut a_outcomes: BTreeMap<&'static str, usize> = BTreeMap::new();

    // A. The real indexer: one library folder per file, so a panic names its file.
    for case in &cases {
        let library = Scratch::new();
        let db = Scratch::new();
        std::fs::write(library.path().join(format!("track.{}", case.ext)), &case.bytes).unwrap();
        let panic = guarded(&captured, || {
            let mut catalog = Catalog::open(db.path().join("catalog.sqlite3")).unwrap();
            let _ = catalog.add_source(library.path(), "measurement");
        });
        match panic {
            Some((message, location)) => {
                *a_outcomes.entry("panic").or_default() += 1;
                a_panics.push((format!("{} (.{})", case.label, case.ext), message, location));
            }
            None => *a_outcomes.entry("no panic").or_default() += 1,
        }
    }

    // B. The parsers alone: every one of the first 96 bytes set to 0x00, 0xFF and flipped.
    let mut b_attempts = 0usize;
    let mut b_panics: Vec<(String, String, String)> = Vec::new();
    for base in bases() {
        for position in 0..base.bytes.len().min(96) {
            for kind in 0..3u8 {
                let mut bytes = base.bytes.clone();
                bytes[position] = match kind {
                    0 => 0x00,
                    1 => 0xff,
                    _ => bytes[position] ^ 0x80,
                };
                b_attempts += 1;
                if let Some((message, location)) = guarded(&captured, || parse_directly(base.ext, bytes)) {
                    b_panics.push((format!("{} byte {position} set to {}", base.name, ["0x00", "0xFF", "xor 0x80"][kind as usize]), message, location));
                }
            }
        }
    }
    // C. Every file that panicked a parser alone is passed again through the real indexer.
    let mut c_rows: Vec<String> = Vec::new();
    for base in bases() {
        for position in 0..base.bytes.len().min(96) {
            for kind in 0..3u8 {
                let label = format!("{} byte {position} set to {}", base.name, ["0x00", "0xFF", "xor 0x80"][kind as usize]);
                if !b_panics.iter().any(|row| row.0 == label) {
                    continue;
                }
                let mut bytes = base.bytes.clone();
                bytes[position] = match kind { 0 => 0x00, 1 => 0xff, _ => bytes[position] ^ 0x80 };
                let library = Scratch::new();
                let db = Scratch::new();
                std::fs::write(library.path().join(format!("track.{}", base.ext)), &bytes).unwrap();
                let outcome = guarded(&captured, || {
                    let mut catalog = Catalog::open(db.path().join("catalog.sqlite3")).unwrap();
                    let _ = catalog.add_source(library.path(), "measurement");
                });
                c_rows.push(match outcome {
                    Some((message, location)) => format!("{label}: INDEXER PANICS ({message:?} at {location})"),
                    None => format!("{label}: indexer survived"),
                });
            }
        }
    }
    std::panic::set_hook(std::panic::take_hook()); // drop ours; the default hook returns

    report.push(format!("A. real indexer, one file per library: {} files: {:?}", cases.len(), a_outcomes));
    report.push(format!("B. parsers alone, header byte mutations: {b_attempts} attempts, {} panics", b_panics.len()));
    for (label, rows) in [("A", &a_panics), ("B", &b_panics)] {
        let mut by_site: BTreeMap<(String, &'static str), Vec<&(String, String, String)>> = BTreeMap::new();
        for row in rows.iter() {
            by_site.entry((row.2.clone(), library_of(&row.2))).or_default().push(row);
        }
        for ((location, library), group) in by_site {
            report.push(format!("  [{label}] {library} at {location}: {} case(s), message {:?}", group.len(), group[0].1));
            for row in group.iter().take(6) {
                report.push(format!("      {}", row.0));
            }
        }
    }
    report.push(format!("C. parser panics re-run through the real indexer: {}", c_rows.len()));
    report.extend(c_rows.iter().map(|row| format!("  [C] {row}")));
    let text = report.join("\n");
    println!("\n=== PANIC MEASUREMENT ===\n{text}\n=== END ===");
    if let Ok(path) = std::env::var("SONANTE_PANIC_REPORT") {
        std::fs::write(path, &text).unwrap();
    }
    // The measurement ran over the whole set and the undamaged files are fine.
    assert!(cases.len() >= 150, "{} cases", cases.len());
    assert!(b_attempts >= 2500, "{b_attempts} attempts");
    assert!(!a_panics.iter().any(|(label, _, _)| label.contains(":valid ")), "an undamaged file must not panic");
}
