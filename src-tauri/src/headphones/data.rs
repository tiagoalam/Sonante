//! Which measurements exist (embedded names only) and their curves (downloaded).
use super::calc::Curve;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

pub(crate) const COMMIT: &str = "7ae0f56d53074872b028649617a22bbb4232feb7";
const TARGETS_SHA256: &str = "9a0ddef2c0c5c5c1e91161dc97c1e45812381cc6d0a4297d42c7a1347c5c88a2";
const MAX_CURVE_BYTES: usize = 64 * 1024;
const MAX_TARGETS_BYTES: usize = 1024 * 1024;
const MAX_RESULTS: usize = 40;
const MAX_QUERY: usize = 80;

#[derive(Debug)]
pub(crate) struct Measurement {
    pub(crate) id: String,
    pub(crate) key: String,
    pub(crate) name: String,
    /// "(sample 2)" and the like, when one source measured the model more than once.
    pub(crate) sample: Option<String>,
    pub(crate) source: &'static str,
    pub(crate) form: &'static str,
    pub(crate) rig: Option<&'static str>,
    pub(crate) targets: Vec<&'static str>,
}

#[derive(serde::Serialize, Debug, PartialEq)]
pub(crate) struct Model { key: String, name: String, form: &'static str, measurements: usize }

fn split_sample(name: &str) -> (&str, Option<&str>) {
    let Some((base, rest)) = name.rsplit_once(" (") else { return (name, None) };
    let Some(inner) = rest.strip_suffix(')') else { return (name, None) };
    let lower = inner.to_ascii_lowercase();
    let is_sample = ["sample ", "serial number "].iter().any(|p| lower.strip_prefix(p)
        .is_some_and(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')));
    if is_sample { (base, Some(inner)) } else { (name, None) }
}

/// Measurements in AutoEq's order of preference for a model.
pub(crate) fn index() -> &'static [Measurement] {
    static INDEX: OnceLock<Vec<Measurement>> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut list = Vec::with_capacity(7000);
        let mut group: Option<(&'static str, &'static str, Option<&'static str>, Vec<&'static str>)> = None;
        for line in include_str!("index.txt").lines() {
            if let Some(head) = line.strip_prefix('>') {
                let mut parts = head.split('|');
                group = match (parts.next(), parts.next(), parts.next()) {
                    (Some(source), Some(form), Some(rig)) => Some((source, form, (!rig.is_empty()).then_some(rig), parts.collect())),
                    _ => None,
                };
            } else if let (Some((source, form, rig, targets)), false) = (&group, line.starts_with('#')) {
                let (name, sample) = split_sample(line);
                let folder = rig.map(|r| format!("{r}/")).unwrap_or_default();
                list.push(Measurement {
                    id: format!("{source}/data/{form}/{folder}{line}.csv"),
                    key: format!("{form}/{}", name.to_lowercase()),
                    name: name.to_owned(),
                    sample: sample.map(str::to_owned),
                    source: if *source == "rtings" { "Rtings" } else { source },
                    form, rig: *rig, targets: targets.clone(),
                });
            }
        }
        list
    })
}

pub(crate) fn measurement(id: &str) -> Option<&'static Measurement> { index().iter().find(|m| m.id == id) }
pub(crate) fn measurements(key: &str) -> Vec<&'static Measurement> { index().iter().filter(|m| m.key == key).collect() }

fn squash(text: &str) -> String { text.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect() }

/// Local search; nothing typed leaves the computer.
pub(crate) fn search(query: &str) -> Vec<Model> {
    let query: String = query.chars().take(MAX_QUERY).collect();
    let words: Vec<String> = query.split_whitespace().map(squash).filter(|w| !w.is_empty()).collect();
    if words.iter().map(|w| w.chars().count()).sum::<usize>() < 2 { return Vec::new(); }
    let mut found: Vec<Model> = Vec::new();
    let mut place = std::collections::HashMap::new();
    for m in index() {
        if let Some(i) = place.get(m.key.as_str()) { let model: &mut Model = &mut found[*i]; model.measurements += 1; continue; }
        let name = squash(&m.name);
        if words.iter().all(|w| name.contains(w.as_str())) {
            place.insert(m.key.as_str(), found.len());
            found.push(Model { key: m.key.clone(), name: m.name.clone(), form: m.form, measurements: 1 });
        }
    }
    let whole = words.concat();
    found.sort_by_cached_key(|m| {
        let name = squash(&m.name);
        (!name.ends_with(&whole), !name.starts_with(&whole), std::cmp::Reverse(m.measurements), name)
    });
    found.truncate(MAX_RESULTS);
    found
}

pub(crate) fn cache_dir() -> Result<PathBuf, String> {
    let base = std::env::var_os("XDG_CACHE_HOME").filter(|v| !v.is_empty()).map(PathBuf::from)
        .or_else(dirs::cache_dir).ok_or("HEADPHONES_CACHE_FAILED")?;
    Ok(base.join("sonante").join("headphones").join(&COMMIT[..12]))
}

fn curve_file(dir: &Path, id: &str) -> PathBuf { dir.join(format!("{}.csv", &format!("{:x}", Sha256::digest(id))[..32])) }
fn targets_file(dir: &Path) -> PathBuf { dir.join("targets.json") }

fn read_cached(path: &Path, max: usize) -> Option<Vec<u8>> {
    if !path.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() <= max as u64) { return None; }
    std::fs::read(path).ok()
}

/// Two numeric columns named `frequency` and `raw`, ascending, covering the audible range.
pub(crate) fn parse_curve(bytes: &[u8]) -> Result<Curve, String> {
    const BAD: &str = "HEADPHONES_CURVE_INVALID";
    if bytes.len() > MAX_CURVE_BYTES { return Err(BAD.into()); }
    let text = std::str::from_utf8(bytes).map_err(|_| BAD)?.trim_start_matches('\u{feff}');
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let head: Vec<String> = lines.next().ok_or(BAD)?.split(',').map(|c| c.trim().to_ascii_lowercase()).collect();
    let column = |name: &str| head.iter().position(|c| c == name).ok_or(BAD);
    let (f, raw) = (column("frequency")?, column("raw")?);
    let mut curve = Curve { hz: Vec::new(), db: Vec::new() };
    for line in lines {
        let cells: Vec<&str> = line.split(',').collect();
        let number = |i: usize| cells.get(i).and_then(|c| c.trim().parse::<f64>().ok()).filter(|v| v.is_finite()).ok_or(BAD);
        let (hz, db) = (number(f)?, number(raw)?);
        if cells.len() != head.len() || !(1. ..=200_000.).contains(&hz) || db.abs() > 300. || curve.hz.last().is_some_and(|last| hz <= *last) || curve.hz.len() >= 5000 {
            return Err(BAD.into());
        }
        curve.hz.push(hz);
        curve.db.push(db);
    }
    if curve.hz.len() < 50 || curve.hz[0] > 100. || curve.hz[curve.hz.len() - 1] < 10_000. { return Err(BAD.into()); }
    Ok(curve)
}

pub(crate) struct Target { pub(crate) curve: Curve, pub(crate) bass_db: f64 }

fn parse_target(bytes: &[u8], label: &str) -> Result<Target, String> {
    #[derive(serde::Deserialize)]
    struct Samples { frequency: Vec<f64>, raw: Vec<f64> }
    #[derive(serde::Deserialize)]
    struct Boost { gain: f64 }
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Entry { label: String, bass_boost: Boost, fr: Samples }
    let list: Vec<Entry> = serde_json::from_slice(bytes).map_err(|_| "HEADPHONES_TARGETS_INVALID")?;
    let t = list.into_iter().find(|t| t.label == label).ok_or("HEADPHONES_TARGET_UNKNOWN")?;
    if t.fr.frequency.len() < 50 || t.fr.frequency.len() != t.fr.raw.len() { return Err("HEADPHONES_TARGETS_INVALID".into()); }
    Ok(Target { curve: Curve { hz: t.fr.frequency, db: t.fr.raw }, bass_db: t.bass_boost.gain })
}

pub(crate) struct Library { pub(crate) dir: PathBuf, base: String, https_only: bool, targets_sha256: String }

impl Library {
    pub(crate) fn new() -> Result<Self, String> {
        Ok(Self {
            dir: cache_dir()?, https_only: true, targets_sha256: TARGETS_SHA256.into(),
            base: format!("https://raw.githubusercontent.com/jaakkopasanen/AutoEq/{COMMIT}"),
        })
    }

    /// The real source with a cache of its own.
    #[cfg(test)]
    pub(crate) fn in_dir(dir: PathBuf) -> Result<Self, String> { Ok(Self { dir, ..Self::new()? }) }

    #[cfg(test)]
    pub(crate) fn fixture(dir: PathBuf, base: String, targets: &[u8]) -> Self {
        Self { dir, base, https_only: false, targets_sha256: format!("{:x}", Sha256::digest(targets)) }
    }

    fn targets_bytes(&self) -> Option<Vec<u8>> {
        read_cached(&targets_file(&self.dir), MAX_TARGETS_BYTES).filter(|b| format!("{:x}", Sha256::digest(b)) == self.targets_sha256)
    }
    pub(crate) fn has(&self, id: &str) -> bool { curve_file(&self.dir, id).is_file() }
    pub(crate) fn curve(&self, id: &str) -> Result<Curve, String> {
        parse_curve(&read_cached(&curve_file(&self.dir, id), MAX_CURVE_BYTES).ok_or("HEADPHONES_CURVE_MISSING")?)
    }
    pub(crate) fn target(&self, label: &str) -> Result<Target, String> {
        parse_target(&self.targets_bytes().ok_or("HEADPHONES_CURVE_MISSING")?, label)
    }

    fn save(&self, path: &Path, bytes: &[u8]) -> Result<(), String> {
        crate::persistence::prepare_private_file_for_load(path, "headphone curve").map_err(|_| "HEADPHONES_CACHE_FAILED")?;
        crate::persistence::atomic_write_private(path, bytes, "headphone curve").map_err(|_| "HEADPHONES_CACHE_FAILED".into())
    }

    async fn get(&self, path: &str, max: usize) -> Result<Vec<u8>, String> {
        let failed = |e: reqwest::Error| if e.is_timeout() { "HEADPHONES_TIMEOUT" } else { "HEADPHONES_OFFLINE" };
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(8)).timeout(Duration::from_secs(20))
            .redirect(reqwest::redirect::Policy::none()).https_only(self.https_only)
            .user_agent(concat!("Sonante/", env!("CARGO_PKG_VERSION")))
            .build().map_err(|_| "HEADPHONES_OFFLINE")?;
        let mut url = reqwest::Url::parse(&self.base).map_err(|_| "HEADPHONES_OFFLINE")?;
        url.path_segments_mut().map_err(|_| "HEADPHONES_OFFLINE")?.extend(path.split('/'));
        let mut response = client.get(url).send().await.map_err(failed)?;
        if !response.status().is_success() { return Err("HEADPHONES_SERVER_REFUSED".into()); }
        if response.content_length().is_some_and(|n| n > max as u64) { return Err("HEADPHONES_TOO_LARGE".into()); }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(failed)? {
            if bytes.len() + chunk.len() > max { return Err("HEADPHONES_TOO_LARGE".into()); }
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    }

    /// Downloads what is missing for one measurement. Only names from the index are accepted.
    pub(crate) async fn fetch(&self, id: &str) -> Result<(), String> {
        measurement(id).ok_or("HEADPHONES_MEASUREMENT_UNKNOWN")?;
        if self.targets_bytes().is_none() {
            let bytes = self.get("webapp/data/targets.json", MAX_TARGETS_BYTES).await?;
            if format!("{:x}", Sha256::digest(&bytes)) != self.targets_sha256 { return Err("HEADPHONES_TARGETS_INVALID".into()); }
            self.save(&targets_file(&self.dir), &bytes)?;
        }
        if self.curve(id).is_err() {
            let bytes = self.get(&format!("measurements/{id}"), MAX_CURVE_BYTES).await?;
            parse_curve(&bytes)?;
            self.save(&curve_file(&self.dir, id), &bytes)?;
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::sync::{Arc, Mutex};

    /// Invented curves: a gentle bump whose size depends on the seed.
    pub(crate) fn synthetic_csv(seed: f64) -> String {
        let rows = super::super::calc::grid(1.02).into_iter()
            .map(|f| format!("{f:.2},{:.2}", seed * (-((f / 200.).log2()).powi(2)).exp() - 2. * (-((f / 4000.).log2() * 2.).powi(2)).exp()));
        std::iter::once("frequency,raw".to_owned()).chain(rows).collect::<Vec<_>>().join("\n")
    }
    /// Flat invented targets under the published labels.
    pub(crate) fn synthetic_targets() -> Vec<u8> {
        let mut labels: Vec<&str> = index().iter().flat_map(|m| m.targets.clone()).collect();
        labels.sort_unstable();
        labels.dedup();
        let hz = super::super::calc::grid(1.05);
        serde_json::to_vec(&labels.iter().map(|label| serde_json::json!({
            "label": label, "compatible": [], "recommended": [], "bassBoost": {"fc": 105, "q": 0.7, "gain": 0},
            "fr": {"frequency": hz, "raw": vec![0.; hz.len()]},
        })).collect::<Vec<_>>()).unwrap()
    }
    pub(crate) fn fill(library: &Library, ids: &[&str]) {
        library.save(&targets_file(&library.dir), &synthetic_targets()).unwrap();
        for (i, id) in ids.iter().enumerate() {
            library.save(&curve_file(&library.dir, id), synthetic_csv(3. + i as f64).as_bytes()).unwrap();
        }
    }

    type Reply = (u16, Vec<u8>);
    fn server(replies: Vec<Reply>) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || for (status, body) in replies {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 4096];
            let n = stream.read(&mut request).unwrap();
            log.lock().unwrap().push(String::from_utf8_lossy(&request[..n]).lines().next().unwrap().to_owned());
            let _ = write!(stream, "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nLocation: http://127.0.0.1:1/\r\nConnection: close\r\n\r\n", body.len());
            let _ = stream.write_all(&body);
        });
        (base, seen)
    }
    const ID: &str = "oratory1990/data/over-ear/Sennheiser HD 650.csv";

    #[test]
    fn the_index_has_names_and_targets_but_no_curve() {
        assert_eq!(index().len(), 6814);
        assert!(index().iter().all(|m| !m.targets.is_empty() && !m.name.is_empty()));
        assert!(include_str!("index.txt").starts_with(&format!("#{COMMIT}\n")));
        assert!(!include_str!("index.txt").contains("frequency"));
        let mut ids: Vec<_> = index().iter().map(|m| &m.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 6814);
    }

    #[test]
    fn a_measurement_only_offers_targets_made_for_its_rig() {
        let hd650 = measurements("over-ear/sennheiser hd 650");
        assert_eq!(hd650[0].source, "oratory1990");
        assert_eq!(hd650[0].targets, ["Harman over-ear 2018"]);
        for m in index().iter().filter(|m| m.source == "Rtings") {
            match (m.rig, m.form) {
                (Some("HMS II.3"), _) => assert!(m.targets.iter().all(|t| t.starts_with("HMS II.3"))),
                (Some("Bruel & Kjaer 5128"), "in-ear") => assert_eq!(m.targets, ["JM-1 with Harman filters"]),
                (Some("Bruel & Kjaer 5128"), _) => assert_eq!(m.targets, ["LMG 5128 0.6 without bass"]),
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(index().iter().filter(|m| m.source == "Rtings" && m.rig == Some("Bruel & Kjaer 5128")).count(), 119);
        assert!(!index().iter().any(|m| m.source == "crinacle" || m.source == "DHRME" && m.form == "over-ear"));
    }

    #[test]
    fn search_is_tolerant_and_prefers_the_exact_model() {
        let found = search("hd650");
        assert_eq!(found[0].name, "Sennheiser HD 650");
        assert!(found[0].measurements >= 5);
        assert_eq!(search("  sennheiser   HD-650 ")[0], found[0]);
        assert!(search("").is_empty() && search("a").is_empty() && search("zzzzqq").is_empty());
        assert!(search("in").len() <= MAX_RESULTS);
    }

    #[test]
    fn samples_of_one_source_belong_to_the_same_model() {
        assert_eq!(split_sample("AKG K371 (sample 2)"), ("AKG K371", Some("sample 2")));
        assert_eq!(split_sample("Koss KSC75 (Serial number 12-A)"), ("Koss KSC75", Some("Serial number 12-A")));
        assert_eq!(split_sample("1MORE Aero (ANC Off)"), ("1MORE Aero (ANC Off)", None));
    }

    #[test]
    fn malformed_curves_are_refused() {
        assert!(parse_curve(synthetic_csv(3.).as_bytes()).is_ok());
        let good = synthetic_csv(3.);
        for bad in [
            String::new(), "<html>".into(), "frequency,raw\n20,1\n30,2".into(), good.replace("raw", "other"),
            good.replacen("\n20.40", "\n19.00", 1), good.replacen(",", ",NaN", 2), format!("{good}\n20500,abc"),
            good.lines().take(200).collect::<Vec<_>>().join("\n"), format!("{good}{}", "\n".repeat(MAX_CURVE_BYTES)),
        ] { assert_eq!(parse_curve(bad.as_bytes()).unwrap_err(), "HEADPHONES_CURVE_INVALID"); }
    }

    #[tokio::test]
    async fn a_curve_is_downloaded_once_and_then_works_offline() {
        let dir = tempfile::tempdir().unwrap();
        let targets = synthetic_targets();
        let (base, seen) = server(vec![(200, targets.clone()), (200, synthetic_csv(3.).into_bytes())]);
        let library = Library::fixture(dir.path().join("cache"), base, &targets);
        assert_eq!(library.curve(ID).unwrap_err(), "HEADPHONES_CURVE_MISSING");
        library.fetch(ID).await.unwrap();
        library.fetch(ID).await.unwrap();
        assert!(library.has(ID) && library.curve(ID).is_ok() && library.target("Harman over-ear 2018").is_ok());
        assert_eq!(*seen.lock().unwrap(), [
            "GET /webapp/data/targets.json HTTP/1.1",
            "GET /measurements/oratory1990/data/over-ear/Sennheiser%20HD%20650.csv HTTP/1.1",
        ]);
    }

    #[tokio::test]
    async fn bad_answers_leave_nothing_in_the_cache() {
        let targets = synthetic_targets();
        for (replies, code) in [
            (vec![(200, b"{}".to_vec())], "HEADPHONES_TARGETS_INVALID"),
            (vec![(302, vec![])], "HEADPHONES_SERVER_REFUSED"),
            (vec![(404, vec![])], "HEADPHONES_SERVER_REFUSED"),
            (vec![(200, vec![b' '; MAX_TARGETS_BYTES + 1])], "HEADPHONES_TOO_LARGE"),
            (vec![(200, targets.clone()), (200, b"not a curve".to_vec())], "HEADPHONES_CURVE_INVALID"),
            (vec![(200, targets.clone()), (200, vec![b'1'; MAX_CURVE_BYTES + 1])], "HEADPHONES_TOO_LARGE"),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let (base, _) = server(replies);
            let library = Library::fixture(dir.path().join("cache"), base, &targets);
            assert_eq!(library.fetch(ID).await.unwrap_err(), code);
            assert!(!library.has(ID));
        }
        let dir = tempfile::tempdir().unwrap();
        let closed = Library::fixture(dir.path().join("cache"), "http://127.0.0.1:1".into(), &targets);
        assert_eq!(closed.fetch(ID).await.unwrap_err(), "HEADPHONES_OFFLINE");
        assert_eq!(closed.fetch("../../etc/passwd").await.unwrap_err(), "HEADPHONES_MEASUREMENT_UNKNOWN");
    }

    #[tokio::test]
    async fn the_real_source_only_accepts_https() {
        let mut library = Library::new().unwrap();
        assert!(library.base.starts_with("https://") && library.https_only);
        library.dir = tempfile::tempdir().unwrap().path().join("cache");
        library.base = "http://127.0.0.1:1".into();
        assert_eq!(library.fetch(ID).await.unwrap_err(), "HEADPHONES_OFFLINE");
    }

    /// Development only: the pinned files are still served and still accepted. Nothing is kept.
    #[tokio::test]
    #[ignore = "uses the network"]
    async fn the_real_source_serves_what_the_index_names() {
        let dir = tempfile::tempdir().unwrap();
        let mut library = Library::new().unwrap();
        library.dir = dir.path().join("cache");
        for m in measurements("over-ear/sennheiser hd 650") {
            library.fetch(&m.id).await.unwrap_or_else(|e| panic!("{}: {e}", m.id));
            library.curve(&m.id).unwrap();
            for target in &m.targets { library.target(target).unwrap(); }
        }
    }
}
