//! What proves that a local reference of a backup is a file of this catalog:
//! the path inside the music folder, the size and a sample of the content.
//! Names, dates and catalog numbers never decide anything.
use super::*;
use sonante_sqlite_catalog::collections::{NewMember, PortableCollections, PortableCueSegment, PortableFileEvidence, PortableSnapshot};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FileProof { path: String, size: i64, sample: String }

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CueProof { cue: String, audio: String, track: u32, start: u64, end: Option<u64> }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Proof {
    Track { file: FileProof },
    Cue { file: FileProof, cue: CueProof },
    Album { files: Vec<FileProof>, cues: Vec<CueProof> },
}

impl Proof {
    pub(crate) fn is_valid(&self) -> bool {
        let file = |file: &FileProof| file.size >= 0 && file.sample.len() == 64 && file.sample.bytes().all(|byte| byte.is_ascii_hexdigit())
            && !file.path.is_empty() && file.path.len() <= 24_000;
        match self {
            Self::Track { file: proof } | Self::Cue { file: proof, .. } => file(proof),
            Self::Album { files, cues } => !files.is_empty() && files.len() <= 100_000 && cues.len() <= 100_000 && files.iter().all(file),
        }
    }
}

/// Which catalog wrote a reference, without naming any folder.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CatalogMark { pub catalog_id: String, pub sources: BTreeMap<i64, String> }

impl CatalogMark {
    /// Whether `reference`, written under `self`, still means the same file here.
    pub(crate) fn still_means(&self, here: &CatalogMark, reference: &str) -> bool {
        if self.catalog_id.is_empty() || self.catalog_id != here.catalog_id { return false; }
        match source_of(reference) {
            Some(source) => self.sources.get(&source).is_some_and(|folder| here.sources.get(&source) == Some(folder)),
            // Written before the catalog existed; it has no source number to compare.
            None => !reference.starts_with("sqlite"),
        }
    }
}

fn source_of(reference: &str) -> Option<i64> {
    let rest = ["sqlite-track://", "sqlite-cue://"].iter().find_map(|prefix| reference.strip_prefix(prefix)).map(|rest| rest.split('/').next())
        .or_else(|| {
            let album = album_of(reference);
            ["sqlite-cue-album:", "sqlite-sacd-album:", "sqlite:", "local1:"].iter().find_map(|prefix| album.strip_prefix(prefix)).map(|rest| rest.split(':').next())
        })??;
    rest.parse().ok().filter(|id| *id > 0)
}

/// `sqlite-album://<album>[/disc/<n>]` and `<album>` are the same album.
pub(crate) fn album_of(reference: &str) -> &str {
    let album = reference.strip_prefix("sqlite-album://").unwrap_or(reference);
    album.split_once("/disc/").map_or(album, |(album, _)| album)
}

pub(crate) fn mark(catalog: &Catalog) -> Result<CatalogMark, String> {
    Ok(CatalogMark {
        catalog_id: catalog.catalog_id()?,
        sources: catalog.sources()?.into_iter()
            .map(|source| (source.id, format!("{:x}", Sha256::digest(source.canonical_path.as_os_str().as_encoded_bytes())))).collect(),
    })
}

fn file_proof(catalog: &Catalog, source: i64, generation: i64, relative: &Path) -> Option<FileProof> {
    let (size, sample) = catalog.with_verified_source_track_file(source, generation, relative, |reader, length| {
        collection_local_sample(reader, length).map(|sample| (length, sample))
    }).ok()?.ok()?;
    Some(FileProof { path: collection_local_path(relative), size: i64::try_from(size).ok()?, sample })
}

fn album_proof(snapshot: &CollectionLocalSnapshot) -> Proof {
    let mut files: Vec<_> = snapshot.files.iter().map(|file| FileProof { path: file.path.clone(), size: file.size, sample: file.sample_sha256.clone() }).collect();
    let mut cues: Vec<_> = snapshot.segments.iter().map(|part| CueProof { cue: part.cue.clone(), audio: part.audio.clone(), track: part.track, start: part.start, end: part.end }).collect();
    files.sort(); cues.sort();
    Proof::Album { files, cues }
}

/// The proof that a collection already keeps of one of its local albums.
pub(crate) fn member_proof(data: &PortableCollections, member: i64) -> Option<Proof> {
    let number = |bytes: &[u8]| Some(u64::from_be_bytes(bytes.try_into().ok()?));
    let mut files: Vec<_> = data.files.iter().filter(|file| file.member_id == member).map(|file| FileProof {
        path: URL_SAFE_NO_PAD.encode(&file.path), size: file.size, sample: file.sample_sha256.iter().map(|byte| format!("{byte:02x}")).collect(),
    }).collect();
    let mut cues = data.segments.iter().filter(|part| part.member_id == member).map(|part| Some(CueProof {
        cue: URL_SAFE_NO_PAD.encode(&part.cue_path), audio: URL_SAFE_NO_PAD.encode(&part.audio_path), track: u32::try_from(part.track).ok()?,
        start: number(&part.start_frame)?, end: match &part.end_frame { Some(end) => Some(number(end)?), None => None },
    })).collect::<Option<Vec<_>>>()?;
    files.sort(); cues.sort();
    (!files.is_empty()).then_some(Proof::Album { files, cues })
}

/// Opens each catalog view only once.
struct Reader { catalog: Catalog, sources: Vec<Source>, views: HashMap<i64, SourceLibraryView> }

impl Reader {
    fn open(database: &Path) -> Result<Self, String> {
        let catalog = Catalog::open(database)?;
        Ok(Self { sources: catalog.sources()?, catalog, views: HashMap::new() })
    }
    fn generation(&self, source: i64) -> Option<i64> { self.sources.iter().find(|item| item.id == source).map(|item| item.generation) }
    fn view(&mut self, source: i64) -> Option<&SourceLibraryView> {
        if !self.views.contains_key(&source) { self.views.insert(source, self.catalog.source_library_view(source).ok()?); }
        self.views.get(&source)
    }
    fn cue(&mut self, source: i64, cue_path: &Path, track: u32) -> Option<(FileProof, CueProof)> {
        let generation = self.generation(source)?;
        let found = self.view(source)?.verified_cue_track(cue_path, track).ok()??;
        let file = file_proof(&self.catalog, source, generation, &found.audio_path)?;
        let cue = CueProof { cue: collection_local_path(cue_path), audio: file.path.clone(), track, start: found.start_frame, end: found.end_frame };
        Some((file, cue))
    }
    fn prove(&mut self, reference: &str) -> Option<Proof> {
        if let Ok((source, relative)) = parse_sqlite_track_locator(reference) {
            return Some(Proof::Track { file: file_proof(&self.catalog, source, self.generation(source)?, &relative)? });
        }
        if let Ok((source, cue, track)) = parse_sqlite_cue_locator(reference) {
            return self.cue(source, &cue, track).map(|(file, cue)| Proof::Cue { file, cue });
        }
        collection_local_snapshot(&self.catalog, album_of(reference)).ok().map(|(snapshot, ..)| album_proof(&snapshot))
    }
}

/// Reads the proof of each reference. What cannot be read now is simply absent.
pub(crate) fn prove(database: &Path, references: &BTreeSet<String>, progress: &(dyn Fn(usize) + Sync)) -> Result<BTreeMap<String, Proof>, String> {
    if references.is_empty() { return Ok(BTreeMap::new()); }
    let references: Vec<&String> = references.iter().collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let proofs = Mutex::new(BTreeMap::new());
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..references.len().min(4)).map(|_| scope.spawn(|| -> Result<(), String> {
            let mut reader = Reader::open(database)?;
            while let Some(reference) = references.get(next.fetch_add(1, Ordering::Relaxed)) {
                let proof = reader.prove(reference);
                let mut proofs = proofs.lock().map_err(|_| "BACKUP_OPERATION_FAILED")?;
                if let Some(proof) = proof { proofs.insert((*reference).clone(), proof); }
                drop(proofs);
                progress(next.load(Ordering::Relaxed).min(references.len()));
            }
            Ok(())
        })).collect();
        workers.into_iter().try_for_each(|worker| worker.join().map_err(|_| "BACKUP_OPERATION_FAILED".to_owned())?)
    })?;
    proofs.into_inner().map_err(|_| "BACKUP_OPERATION_FAILED".into())
}

/// Finds, in the catalog of this computer, the only file or album that each proof describes.
/// No candidate, or more than one, leaves the reference as it is.
pub(crate) fn find(database: &Path, proofs: &BTreeMap<String, Proof>) -> Result<BTreeMap<String, String>, String> {
    if proofs.is_empty() { return Ok(BTreeMap::new()); }
    let mut reader = Reader::open(database)?;
    let sources: Vec<(i64, i64)> = reader.sources.iter().map(|source| (source.id, source.generation)).collect();
    let mut sizes = HashMap::new();
    for (source, _) in &sources {
        for track in reader.catalog.tracks(*source)? { sizes.insert((*source, collection_local_path(&track.relative_path)), track.size); }
    }
    let decoded = |path: &str| URL_SAFE_NO_PAD.decode(path).ok().map(|bytes| PathBuf::from(std::ffi::OsString::from_vec(bytes)));
    let mut found = BTreeMap::new();
    for (reference, proof) in proofs {
        let files: &[FileProof] = match proof { Proof::Track { file } | Proof::Cue { file, .. } => std::slice::from_ref(file), Proof::Album { files, .. } => files };
        let mut matches = Vec::new();
        for (source, generation) in &sources {
            // The catalog alone already discards almost everything, without opening a file.
            if !files.iter().all(|file| sizes.get(&(*source, file.path.clone())) == Some(&file.size)) { continue; }
            match proof {
                Proof::Track { file } => {
                    let Some(relative) = decoded(&file.path) else { continue };
                    if file_proof(&reader.catalog, *source, *generation, &relative).as_ref() == Some(file) { matches.push(sqlite_track_locator(*source, &relative)?); }
                }
                Proof::Cue { file, cue } => {
                    let Some(path) = decoded(&cue.cue) else { continue };
                    if reader.cue(*source, &path, cue.track).as_ref() == Some(&(file.clone(), cue.clone())) { matches.push(sqlite_cue_locator(*source, &path, cue.track)?); }
                }
                Proof::Album { files, .. } => {
                    let paths: BTreeSet<&str> = files.iter().map(|file| file.path.as_str()).collect();
                    let Some(candidates) = reader.view(*source).and_then(|view| collection_local_albums_with(view, *source, &paths)) else { continue };
                    if candidates.len() > 8 { continue; }
                    matches.extend(candidates.into_iter().filter(|album| collection_local_snapshot(&reader.catalog, album).is_ok_and(|(snapshot, ..)| album_proof(&snapshot) == *proof)));
                }
            }
        }
        if let [only] = matches.as_slice() { found.insert(reference.clone(), only.clone()); }
    }
    Ok(found)
}

/// One local album of a collection, read again in the catalog of this computer.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MemberLink { scope: String, reference: String, locator: String, files: Vec<PortableFileEvidence>, segments: Vec<PortableCueSegment> }

pub(crate) fn member_link(database: &Path, album: &str) -> Result<MemberLink, String> {
    let CollectionLocalAlbum { member: NewMember { scope, reference, .. }, evidence, .. } = collection_local_prepare(&Catalog::open(database)?, album)?;
    Ok(MemberLink {
        scope, reference, locator: evidence.album_locator,
        files: evidence.files.into_iter().enumerate().map(|(position, file)| PortableFileEvidence {
            member_id: 0, position: position as i64, path: file.path, size: file.size, mtime_ns: file.mtime_ns, sample_sha256: file.sample_sha256,
        }).collect(),
        segments: evidence.segments.into_iter().enumerate().map(|(position, part)| PortableCueSegment {
            member_id: 0, position: position as i64, cue_path: part.cue_path, audio_path: part.audio_path, track: i64::from(part.track),
            start_frame: part.start_frame.to_be_bytes().to_vec(), end_frame: part.end_frame.map(|end| end.to_be_bytes().to_vec()),
            cue_size: part.cue_size, cue_mtime_ns: part.cue_mtime_ns, cue_device: part.cue_device.to_be_bytes().to_vec(),
            cue_inode: part.cue_inode.to_be_bytes().to_vec(), cue_ctime_ns: part.cue_ctime_ns,
        }).collect(),
    })
}

impl MemberLink {
    /// Points one member to the album found here. The name and the position in the collection stay.
    pub(crate) fn apply(self, data: &mut PortableCollections, member: i64) -> bool {
        let Some(collection) = data.members.iter().find(|item| item.id == member).map(|item| item.collection_id) else { return false };
        // The same album was added again by hand: the collection cannot hold it twice.
        if data.members.iter().any(|item| item.id != member && item.collection_id == collection && item.source == "local" && item.scope == self.scope && item.reference == self.reference) { return false; }
        data.snapshots.retain(|item| item.member_id != member);
        data.files.retain(|item| item.member_id != member);
        data.segments.retain(|item| item.member_id != member);
        data.snapshots.push(PortableSnapshot { member_id: member, version: 2, album_locator: self.locator });
        data.files.extend(self.files.into_iter().map(|item| PortableFileEvidence { member_id: member, ..item }));
        data.segments.extend(self.segments.into_iter().map(|item| PortableCueSegment { member_id: member, ..item }));
        for item in data.members.iter_mut().filter(|item| item.id == member) { item.scope = self.scope.clone(); item.reference = self.reference.clone(); }
        true
    }
}

#[cfg(test)]
pub(crate) fn first_album(database: &Path, source: i64) -> String { album_id_for_view(&Catalog::open(database).unwrap().source_library_view(source).unwrap().albums()[0]) }
#[cfg(test)]
pub(crate) fn track_reference(source: i64, relative: &str) -> String { sqlite_track_locator(source, Path::new(relative)).unwrap() }
#[cfg(test)]
pub(crate) fn add_to_collection(catalog: &mut Catalog, collection: i64, album: &str) { collection_local_add(catalog, collection, album).unwrap(); }
/// The album of the first collection member, as the collection page finds it.
#[cfg(test)]
pub(crate) fn resolve_first_member(database: &Path) -> Result<String, &'static str> {
    let mut catalog = Catalog::open(database).unwrap();
    let collection = catalog.collections().unwrap().first().ok_or("empty")?.id;
    let member = catalog.collection_members(collection).unwrap().into_iter().next().ok_or("empty")?;
    collection_local_resolve_member(&mut catalog, collection, member.id, &member.scope, &member.reference, &member.title, member.artist.as_deref())
}
