//! Persistent, source-scoped seek indexes for the SACD reader.
//!
//! A `SacdIndexJob` advances in bounded synchronous steps. Callers must run
//! `begin` and `advance` on a blocking worker, never on a UI, scanner, or audio
//! thread. One job per cache root is allowed at a time.

use crate::{path_codec, scanner, Result, SacdAreaSlot, SacdResolvedTrack, VerifiedTrackFile};
use scarletbook::seek::DEFAULT_INLINE_BUDGET;
use scarletbook::{
    log::Log, AreaIndex, Disc, Error as ScarletError, Image, IndexOptions, SeekPolicy, Slot,
};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex, OnceLock, Weak,
    },
    time::Instant,
};

const MAGIC: &[u8; 8] = b"SONSACD1";
const FORMAT_VERSION: u32 = 1;
const MAX_INDEX_BYTES: u64 = 32 * 1024 * 1024;
const MAX_INDEX_MEMORY_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_INDEX_STEP_SECTORS: u64 = 65_536;
const FNV_OFFSET: u64 = 0xcbf29ce484222325;
const FNV_PRIME: u64 = 0x100000001b3;
static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

static ACTIVE_ROOTS: OnceLock<Mutex<std::collections::HashMap<PathBuf, Weak<AtomicBool>>>> =
    OnceLock::new();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SacdIndexState {
    NotStarted,
    Indexing,
    Ready,
    Failed,
    Cancelled,
    Obsolete,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SacdIndexProgress {
    pub state: SacdIndexState,
    /// Number of image sectors covered by the verified index frontier.
    pub sectors_indexed: u64,
    pub sectors_total: u64,
    pub serialized_index_bytes: usize,
    pub source_bytes_read: u64,
    pub elapsed_micros: u64,
    pub restored_from_cache: bool,
    pub rejected_cache: bool,
}

#[derive(Clone, Debug, Default)]
pub struct SacdIndexCancellation(Arc<AtomicBool>);

impl SacdIndexCancellation {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

#[derive(Clone)]
pub struct SacdIndexManager {
    root: PathBuf,
    active: Arc<AtomicBool>,
}

impl SacdIndexManager {
    /// Create a private cache directory below the application's controlled
    /// data directory. The supplied directory must not be a music collection.
    pub fn new(application_data_directory: impl AsRef<Path>) -> Result<Self> {
        fs::create_dir_all(application_data_directory.as_ref())
            .map_err(|error| format!("create application data directory: {error}"))?;
        let root = application_data_directory.as_ref().join("sacd-index-v1");
        match fs::create_dir(&root) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(format!("create SACD index directory: {error}")),
        }
        let metadata = fs::symlink_metadata(&root)
            .map_err(|error| format!("inspect SACD index directory: {error}"))?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err("SACD index directory is not a real directory".into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&root, fs::Permissions::from_mode(0o700))
                .map_err(|error| format!("secure SACD index directory: {error}"))?;
        }
        let root = fs::canonicalize(&root)
            .map_err(|error| format!("resolve SACD index directory: {error}"))?;
        let registry = ACTIVE_ROOTS.get_or_init(Default::default);
        let mut roots = registry
            .lock()
            .map_err(|_| "SACD index manager lock is poisoned")?;
        let active = roots.get(&root).and_then(Weak::upgrade).unwrap_or_else(|| {
            let active = Arc::new(AtomicBool::new(false));
            roots.insert(root.clone(), Arc::downgrade(&active));
            active
        });
        Ok(Self { root, active })
    }

    pub fn cache_directory(&self) -> &Path {
        &self.root
    }

    /// Begin or resume index construction for an authorized stereo track.
    /// The file must come from `Catalog::open_verified_sacd_image`.
    pub fn begin(
        &self,
        track: SacdResolvedTrack,
        verified_file: &VerifiedTrackFile,
        cancellation: SacdIndexCancellation,
    ) -> Result<SacdIndexJob> {
        if track.locator.area_slot != SacdAreaSlot::Stereo || track.channel_count != 2 {
            return Err("only a two-channel SACD area can be indexed for playback".into());
        }
        if self
            .active
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err("another SACD index job is active for this data directory".into());
        }
        let lease = JobLease(self.active.clone());
        let CheckedDisc { mut disc, area, bytes_read, .. } = open_checked_disc(&track, verified_file)?;
        let slot = Slot::TwoChannel;
        let area_start = u64::from(area.audio_start_lsn);
        let area_end = u64::from(area.audio_end_lsn)
            .checked_add(1)
            .ok_or("SACD area sector range overflows")?;
        let sectors_total = area_end
            .checked_sub(area_start)
            .ok_or("SACD area sector range is invalid")?;
        let mut identity = CacheIdentity::new(&track, &disc)?;
        identity.device_is_unstable = verified_file.device_number_is_unstable();
        let cache_path = self.cache_path(&track)?;
        let mut rejected_cache = false;
        let mut restored_from_cache = false;
        match read_cached_index(&cache_path, &identity, &area, disc.toc().sectors) {
            Ok(Some(index)) => {
                disc.set_seek_index(slot, index)
                    .map_err(|error| format!("bind cached SACD index: {error}"))?;
                restored_from_cache = true;
            }
            Ok(None) => {
                disc.enable_seek_index(slot, IndexOptions::new())
                    .map_err(|error| format!("enable SACD seek index: {error}"))?;
            }
            Err(_) => {
                rejected_cache = true;
                disc.enable_seek_index(slot, IndexOptions::new())
                    .map_err(|error| format!("enable SACD seek index: {error}"))?;
            }
        }
        disc.set_seek_policy(slot, SeekPolicy::Exact)
            .map_err(|error| format!("set exact SACD seek policy: {error}"))?;
        let cancel_token = disc.cancel_token();
        let index = disc
            .seek_index(slot)
            .ok_or("SACD seek index was not initialized")?;
        let state = if index.is_complete() {
            SacdIndexState::Ready
        } else {
            SacdIndexState::Indexing
        };
        let serialized_index_bytes = index.to_bytes().len();
        let sectors_indexed = index.frontier().saturating_sub(area_start);
        let opened_bytes = bytes_read.load(Ordering::Relaxed);
        Ok(SacdIndexJob {
            _lease: lease,
            track,
            identity,
            cache_path,
            disc,
            area,
            bytes_read,
            cancel_token,
            cancellation,
            state,
            sectors_indexed,
            sectors_total,
            serialized_index_bytes,
            source_bytes_read: opened_bytes,
            started: Instant::now(),
            restored_from_cache,
            rejected_cache,
        })
    }

    /// The exactly indexed area of a track, when the saved index is complete. It takes no
    /// job lease, so an index being built in the background does not stand in the way.
    pub fn open_complete(
        &self,
        track: SacdResolvedTrack,
        verified_file: &VerifiedTrackFile,
        cancellation: SacdIndexCancellation,
    ) -> Result<Option<SacdIndexedArea>> {
        let CheckedDisc { mut disc, area, bytes_read, .. } = open_checked_disc(&track, verified_file)?;
        let mut identity = CacheIdentity::new(&track, &disc)?;
        identity.device_is_unstable = verified_file.device_number_is_unstable();
        let cached = read_cached_index(&self.cache_path(&track)?, &identity, &area, disc.toc().sectors);
        // A missing, partial or rejected cache is not an error here: the job rebuilds it.
        let Ok(Some(index)) = cached else { return Ok(None) };
        if !index.is_complete() {
            return Ok(None);
        }
        disc.set_seek_index(Slot::TwoChannel, index)
            .map_err(|error| format!("bind cached SACD index: {error}"))?;
        disc.set_seek_policy(Slot::TwoChannel, SeekPolicy::Exact)
            .map_err(|error| format!("set exact SACD seek policy: {error}"))?;
        let cancel_token = disc.cancel_token();
        Ok(Some(SacdIndexedArea { disc, track, cancellation, cancel_token, bytes_read }))
    }

    fn cache_path(&self, track: &SacdResolvedTrack) -> Result<PathBuf> {
        let key = cache_key(track)?;
        Ok(self.root.join(format!("{key:016x}.idx")))
    }
}

struct JobLease(Arc<AtomicBool>);

impl Drop for JobLease {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

pub(crate) struct CountedFile {
    file: File,
    bytes_read: Arc<AtomicU64>,
    /// Reads fail once `bytes_read` reaches this; `u64::MAX` for no limit.
    pub(crate) limit: Arc<AtomicU64>,
}

impl Read for CountedFile {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.bytes_read.load(Ordering::Relaxed) >= self.limit.load(Ordering::Relaxed) {
            return Err(io::Error::other("SACD read budget exceeded"));
        }
        let count = self.file.read(out)?;
        self.bytes_read.fetch_add(count as u64, Ordering::Relaxed);
        Ok(count)
    }
}

impl Seek for CountedFile {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.file.seek(position)
    }
}

/// A disc opened on the verified image, checked against the catalogued track.
pub(crate) struct CheckedDisc {
    pub(crate) disc: Disc<CountedFile>,
    pub(crate) area: scarletbook::Area,
    pub(crate) bytes_read: Arc<AtomicU64>,
    pub(crate) limit: Arc<AtomicU64>,
}

pub(crate) fn open_checked_disc(
    track: &SacdResolvedTrack,
    verified_file: &VerifiedTrackFile,
) -> Result<CheckedDisc> {
    if track.locator.area_slot != SacdAreaSlot::Stereo || track.channel_count != 2 {
        return Err("only a two-channel SACD area can be indexed for playback".into());
    }
    if !verified_file_matches_track(verified_file, track) || !path_identity_matches(track) {
        return Err("SACD image changed before index construction".into());
    }
    let reader_file = verified_file
        .try_clone_file()
        .map_err(|error| format!("duplicate verified SACD image handle: {error}"))?;
    let bytes_read = Arc::new(AtomicU64::new(0));
    let limit = Arc::new(AtomicU64::new(u64::MAX));
    let reader = CountedFile {
        file: reader_file,
        bytes_read: bytes_read.clone(),
        limit: limit.clone(),
    };
    let image = Image::options()
        .with_log(Log::none())
        .open(reader)
        .map_err(|error| format!("open SACD image for indexing: {error}"))?;
    let disc = Disc::from_image(image)
        .map_err(|error| format!("read SACD TOC for indexing: {error}"))?;
    if super::sacd::toc_fingerprint(&disc) != track.locator.toc_fingerprint {
        return Err("SACD TOC changed before index construction".into());
    }
    let area = disc
        .toc()
        .area(Slot::TwoChannel)
        .ok_or("cataloged SACD stereo area is absent from current TOC")?
        .clone();
    let current_track = area
        .track(track.locator.track_number)
        .ok_or("cataloged SACD track is absent from current TOC")?;
    if area.channel_count != 2
        || current_track.start_frame != track.start_frame
        || current_track.duration_frames != track.duration_frames
    {
        return Err("cataloged SACD track does not match the current TOC".into());
    }
    Ok(CheckedDisc { disc, area, bytes_read, limit })
}

struct CacheIdentity {
    /// Of the file as opened now; never saved.
    device_is_unstable: bool,
    source_id: i64,
    root: Vec<u8>,
    relative: Vec<u8>,
    size: i64,
    mtime_ns: i64,
    device: u64,
    inode: u64,
    ctime_ns: i64,
    toc_fingerprint: u64,
    slot: u8,
    image_sectors: u64,
    sector_format: u8,
    area_start: u32,
    area_end_exclusive: u32,
    channels: u8,
}

impl CacheIdentity {
    fn new(track: &SacdResolvedTrack, disc: &Disc<CountedFile>) -> Result<Self> {
        let area = disc
            .toc()
            .area(Slot::TwoChannel)
            .ok_or("cataloged SACD stereo area is absent from current TOC")?;
        Ok(Self {
            device_is_unstable: false,
            source_id: track.locator.source_id,
            root: path_codec::encode_root(&track.source_root)?,
            relative: path_codec::encode_relative(&track.locator.relative_path)?,
            size: track.size,
            mtime_ns: track.mtime_ns,
            device: track.device,
            inode: track.inode,
            ctime_ns: track.ctime_ns,
            toc_fingerprint: track.locator.toc_fingerprint,
            slot: 1,
            image_sectors: disc.toc().sectors,
            sector_format: sector_format_code(disc.toc().sector_format),
            area_start: area.audio_start_lsn,
            area_end_exclusive: area
                .audio_end_lsn
                .checked_add(1)
                .ok_or("SACD area range overflows")?,
            channels: area.channel_count,
        })
    }
}

pub struct SacdIndexJob {
    _lease: JobLease,
    track: SacdResolvedTrack,
    identity: CacheIdentity,
    cache_path: PathBuf,
    disc: Disc<CountedFile>,
    area: scarletbook::Area,
    bytes_read: Arc<AtomicU64>,
    cancel_token: scarletbook::CancelToken,
    cancellation: SacdIndexCancellation,
    state: SacdIndexState,
    sectors_indexed: u64,
    sectors_total: u64,
    serialized_index_bytes: usize,
    source_bytes_read: u64,
    started: Instant,
    restored_from_cache: bool,
    rejected_cache: bool,
}

/// A completed index bound to its verified SACD track and open image reader.
/// The fields remain crate-private so callers cannot forge an indexed area.
pub struct SacdIndexedArea {
    pub(super) disc: Disc<CountedFile>,
    pub(super) track: SacdResolvedTrack,
    pub(super) cancellation: SacdIndexCancellation,
    pub(super) cancel_token: scarletbook::CancelToken,
    pub(super) bytes_read: Arc<AtomicU64>,
}

impl SacdIndexJob {
    pub fn progress(&self) -> SacdIndexProgress {
        SacdIndexProgress {
            state: self.state,
            sectors_indexed: self.sectors_indexed,
            sectors_total: self.sectors_total,
            serialized_index_bytes: self.serialized_index_bytes,
            source_bytes_read: self.source_bytes_read,
            elapsed_micros: self.started.elapsed().as_micros().min(u64::MAX as u128) as u64,
            restored_from_cache: self.restored_from_cache,
            rejected_cache: self.rejected_cache,
        }
    }

    pub fn advance(&mut self, max_sectors: u64) -> Result<SacdIndexProgress> {
        self.step(max_sectors, true)
    }

    /// Like `advance`, without rewriting the saved index; `save` (or the step that
    /// completes the index) does. For small steps, which would each cost a disk sync.
    pub fn advance_unsaved(&mut self, max_sectors: u64) -> Result<SacdIndexProgress> {
        self.step(max_sectors, false)
    }

    /// Writes what has been indexed so far, so that a later job resumes from it.
    pub fn save(&self) -> Result<()> {
        let index = self
            .disc
            .seek_index(Slot::TwoChannel)
            .ok_or("SACD seek index was not initialized")?;
        persist_cache(&self.cache_path, &self.identity, &index.to_bytes())
    }

    fn step(&mut self, max_sectors: u64, save: bool) -> Result<SacdIndexProgress> {
        if max_sectors == 0 {
            return Err("SACD index step must cover at least one sector".into());
        }
        if self.state != SacdIndexState::Indexing {
            return Ok(self.progress());
        }
        if self.cancellation.is_cancelled() {
            self.cancel_token.cancel();
        }
        if self.cancel_token.is_cancelled() {
            self.state = SacdIndexState::Cancelled;
            return Ok(self.progress());
        }
        if !path_identity_matches(&self.track) {
            self.state = SacdIndexState::Obsolete;
            return Err("SACD image identity changed during index construction".into());
        }
        let before = self.bytes_read.load(Ordering::Relaxed);
        let result = self
            .disc
            .extend_seek_index(Slot::TwoChannel, max_sectors.min(MAX_INDEX_STEP_SECTORS));
        if self.cancellation.is_cancelled() {
            self.cancel_token.cancel();
        }
        match result {
            Ok(_) => {}
            Err(ScarletError::Cancelled) => {
                self.state = SacdIndexState::Cancelled;
                return Ok(self.progress());
            }
            Err(error) => {
                self.state = SacdIndexState::Failed;
                return Err(format!("extend SACD seek index: {error}"));
            }
        }
        if self.cancel_token.is_cancelled() {
            self.state = SacdIndexState::Cancelled;
            return Ok(self.progress());
        }
        if !path_identity_matches(&self.track) {
            self.state = SacdIndexState::Obsolete;
            return Err("SACD image identity changed while extending index".into());
        }
        let index = self
            .disc
            .seek_index(Slot::TwoChannel)
            .ok_or("SACD seek index disappeared during extension")?;
        if index.memory() > MAX_INDEX_MEMORY_BYTES {
            self.state = SacdIndexState::Failed;
            return Err("SACD seek index exceeded the configured memory limit".into());
        }
        let bytes = index.to_bytes();
        if bytes.len() as u64 > MAX_INDEX_BYTES {
            self.state = SacdIndexState::Failed;
            return Err("SACD seek index exceeded the configured storage limit".into());
        }
        let frontier_start = u64::from(self.area.audio_start_lsn);
        self.sectors_indexed = index.frontier().saturating_sub(frontier_start);
        self.serialized_index_bytes = bytes.len();
        self.source_bytes_read = self.source_bytes_read.saturating_add(
            self.bytes_read
                .load(Ordering::Relaxed)
                .saturating_sub(before),
        );
        if save || index.is_complete() {
            if let Err(error) = persist_cache(&self.cache_path, &self.identity, &bytes) {
                self.state = SacdIndexState::Failed;
                return Err(error);
            }
        }
        self.state = if index.is_complete() {
            SacdIndexState::Ready
        } else {
            SacdIndexState::Indexing
        };
        Ok(self.progress())
    }

    pub fn into_indexed_area(self) -> std::result::Result<SacdIndexedArea, SacdIndexProgress> {
        let progress = self.progress();
        if progress.state != SacdIndexState::Ready {
            return Err(progress);
        }
        let SacdIndexJob {
            _lease,
            track,
            disc,
            cancellation,
            cancel_token,
            bytes_read,
            state,
            ..
        } = self;
        drop(_lease);
        debug_assert_eq!(state, SacdIndexState::Ready);
        Ok(SacdIndexedArea {
            disc,
            track,
            cancellation,
            cancel_token,
            bytes_read,
        })
    }
}

fn path_identity_matches(track: &SacdResolvedTrack) -> bool {
    scanner::open_verified_file(
        &track.source_root,
        &track.locator.relative_path,
        track.size,
        track.mtime_ns,
    )
    .is_ok_and(|(file, identity)| {
        super::sacd::identity_still_matches(
            (track.device, track.inode, track.size, track.mtime_ns, track.ctime_ns),
            identity,
            super::scanner::device_number_is_unstable(&file),
        )
    })
}

fn verified_file_matches_track(file: &VerifiedTrackFile, track: &SacdResolvedTrack) -> bool {
    file.identity_is_current()
        && file.matches_identity((
            track.device,
            track.inode,
            track.size,
            track.mtime_ns,
            track.ctime_ns,
        ))
}

fn cache_key(track: &SacdResolvedTrack) -> Result<u64> {
    let mut hash = Fnv64::default();
    hash.update(&track.locator.source_id.to_be_bytes());
    hash.update(&path_codec::encode_root(&track.source_root)?);
    hash.update(&path_codec::encode_relative(&track.locator.relative_path)?);
    hash.update(&[1]);
    Ok(hash.0)
}

fn sector_format_code(format: scarletbook::SectorFormat) -> u8 {
    match format {
        scarletbook::SectorFormat::Plain => 1,
        scarletbook::SectorFormat::Raw2054 => 2,
        scarletbook::SectorFormat::Raw2064 => 3,
        _ => 0,
    }
}

struct Fnv64(u64);

impl Default for Fnv64 {
    fn default() -> Self {
        Self(FNV_OFFSET)
    }
}

impl Fnv64 {
    fn update(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 ^= u64::from(*byte);
            self.0 = self.0.wrapping_mul(FNV_PRIME);
        }
    }
}

fn encode_cache(identity: &CacheIdentity, index: &[u8]) -> Result<Vec<u8>> {
    let index_len = u64::try_from(index.len()).map_err(|_| "SACD index is too large")?;
    if index_len > MAX_INDEX_BYTES {
        return Err("SACD index exceeds the configured cache size limit".into());
    }
    let mut bytes = Vec::with_capacity(index.len().saturating_add(128));
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&FORMAT_VERSION.to_be_bytes());
    bytes.extend_from_slice(&identity.source_id.to_be_bytes());
    push_bytes(&mut bytes, &identity.root)?;
    push_bytes(&mut bytes, &identity.relative)?;
    bytes.extend_from_slice(&identity.size.to_be_bytes());
    bytes.extend_from_slice(&identity.mtime_ns.to_be_bytes());
    bytes.extend_from_slice(&identity.device.to_be_bytes());
    bytes.extend_from_slice(&identity.inode.to_be_bytes());
    bytes.extend_from_slice(&identity.ctime_ns.to_be_bytes());
    bytes.extend_from_slice(&identity.toc_fingerprint.to_be_bytes());
    bytes.push(identity.slot);
    bytes.extend_from_slice(&identity.image_sectors.to_be_bytes());
    bytes.push(identity.sector_format);
    bytes.extend_from_slice(&identity.area_start.to_be_bytes());
    bytes.extend_from_slice(&identity.area_end_exclusive.to_be_bytes());
    bytes.push(identity.channels);
    bytes.extend_from_slice(&index_len.to_be_bytes());
    bytes.extend_from_slice(&fnv_bytes(index).to_be_bytes());
    bytes.extend_from_slice(index);
    Ok(bytes)
}

fn push_bytes(out: &mut Vec<u8>, value: &[u8]) -> Result<()> {
    let len = u32::try_from(value.len()).map_err(|_| "SACD cache identity field is too large")?;
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(value);
    Ok(())
}

struct CacheCursor<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> CacheCursor<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let end = self
            .offset
            .checked_add(count)
            .ok_or("SACD cache length overflows")?;
        let value = self
            .bytes
            .get(self.offset..end)
            .ok_or("SACD cache is truncated")?;
        self.offset = end;
        Ok(value)
    }

    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_be_bytes(
            self.take(4)?
                .try_into()
                .map_err(|_| "SACD cache field is invalid")?,
        ))
    }

    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_be_bytes(
            self.take(8)?
                .try_into()
                .map_err(|_| "SACD cache field is invalid")?,
        ))
    }

    fn i64(&mut self) -> Result<i64> {
        Ok(i64::from_be_bytes(
            self.take(8)?
                .try_into()
                .map_err(|_| "SACD cache field is invalid")?,
        ))
    }

    fn bytes(&mut self) -> Result<Vec<u8>> {
        let len = usize::try_from(self.u32()?).map_err(|_| "SACD cache path is too large")?;
        if len > 1024 * 1024 {
            return Err("SACD cache path exceeds the configured limit".into());
        }
        Ok(self.take(len)?.to_vec())
    }
}

fn read_cached_index(
    path: &Path,
    expected: &CacheIdentity,
    area: &scarletbook::Area,
    image_sectors: u64,
) -> Result<Option<AreaIndex>> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("inspect SACD cache: {error}")),
    };
    if metadata.file_type().is_symlink()
        || !metadata.is_file()
        || metadata.len() > MAX_INDEX_BYTES + 2_000_000
    {
        return Err("SACD cache entry is not a bounded regular file".into());
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    File::open(path)
        .and_then(|file| {
            file.take(MAX_INDEX_BYTES + 2_000_001)
                .read_to_end(&mut bytes)
        })
        .map_err(|error| format!("read SACD cache: {error}"))?;
    if bytes.len() as u64 > MAX_INDEX_BYTES + 2_000_000 {
        return Err("SACD cache entry exceeds the configured limit".into());
    }
    let mut cursor = CacheCursor {
        bytes: &bytes,
        offset: 0,
    };
    if cursor.take(MAGIC.len())? != MAGIC || cursor.u32()? != FORMAT_VERSION {
        return Err("SACD cache format is invalid".into());
    }
    let source_id = cursor.i64()?;
    let root = cursor.bytes()?;
    let relative = cursor.bytes()?;
    let actual = CacheIdentity {
        source_id,
        root,
        relative,
        size: cursor.i64()?,
        mtime_ns: cursor.i64()?,
        device: cursor.u64()?,
        inode: cursor.u64()?,
        ctime_ns: cursor.i64()?,
        toc_fingerprint: cursor.u64()?,
        slot: cursor.u8()?,
        image_sectors: cursor.u64()?,
        sector_format: cursor.u8()?,
        area_start: cursor.u32()?,
        area_end_exclusive: cursor.u32()?,
        channels: cursor.u8()?,
        device_is_unstable: false,
    };
    let index_len = cursor.u64()?;
    let index_fingerprint = cursor.u64()?;
    if index_len > MAX_INDEX_BYTES {
        return Err("SACD cached index length exceeds the configured limit".into());
    }
    let index_bytes =
        cursor.take(usize::try_from(index_len).map_err(|_| "SACD cached index is too large")?)?;
    if cursor.offset != bytes.len()
        || !identity_matches(&actual, expected)
        || fnv_bytes(index_bytes) != index_fingerprint
    {
        return Err("SACD cache identity or contents do not match".into());
    }
    let index = AreaIndex::from_bytes(area, image_sectors, index_bytes, DEFAULT_INLINE_BUDGET)
        .map_err(|error| format!("decode SACD seek index: {error}"))?;
    if index.memory() > MAX_INDEX_MEMORY_BYTES {
        return Err("SACD cached seek index exceeds the configured memory limit".into());
    }
    Ok(Some(index))
}

fn identity_matches(left: &CacheIdentity, right: &CacheIdentity) -> bool {
    left.source_id == right.source_id
        && left.root == right.root
        && left.relative == right.relative
        && left.size == right.size
        && left.mtime_ns == right.mtime_ns
        // The saved index of a network share outlives its device number. `right` is
        // the identity expected now.
        && (right.device_is_unstable || left.device == right.device)
        && left.inode == right.inode
        && left.ctime_ns == right.ctime_ns
        && left.toc_fingerprint == right.toc_fingerprint
        && left.slot == right.slot
        && left.image_sectors == right.image_sectors
        && left.sector_format == right.sector_format
        && left.area_start == right.area_start
        && left.area_end_exclusive == right.area_end_exclusive
        && left.channels == right.channels
}

fn persist_cache(path: &Path, identity: &CacheIdentity, index: &[u8]) -> Result<()> {
    let bytes = encode_cache(identity, index)?;
    let parent = path
        .parent()
        .ok_or("SACD cache path has no parent directory")?;
    for _ in 0..8 {
        let temp = parent.join(format!(
            ".sacd-index-{}-{}.tmp",
            std::process::id(),
            NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
        ));
        let mut file = match OpenOptions::new().write(true).create_new(true).open(&temp) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("create temporary SACD index: {error}")),
        };
        let result = (|| -> Result<()> {
            file.write_all(&bytes)
                .map_err(|error| format!("write temporary SACD index: {error}"))?;
            file.sync_all()
                .map_err(|error| format!("sync temporary SACD index: {error}"))?;
            drop(file);
            fs::rename(&temp, path)
                .map_err(|error| format!("publish SACD index atomically: {error}"))?;
            File::open(parent)
                .and_then(|directory| directory.sync_all())
                .map_err(|error| format!("sync SACD index directory: {error}"))?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        return result;
    }
    Err("could not allocate a temporary SACD index filename".into())
}

fn fnv_bytes(bytes: &[u8]) -> u64 {
    let mut hash = Fnv64::default();
    hash.update(bytes);
    hash.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Catalog, SacdAreaSlot};
    use std::sync::atomic::AtomicU64;

    static NEXT: AtomicU64 = AtomicU64::new(1);
    const SYNTHETIC_ISO: &[u8] =
        include_bytes!("../../sacd-iso/tests/fixtures/dst-features-2ch-6ch.iso");

    struct TestDir(PathBuf);

    impl TestDir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "sonante-sacd-index-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn catalog_fixture(temp: &TestDir) -> (Catalog, i64, crate::SacdTrackLocator) {
        let source_path = temp.0.join("library");
        fs::create_dir_all(&source_path).unwrap();
        fs::write(source_path.join("fixture.iso"), SYNTHETIC_ISO).unwrap();
        let mut catalog = Catalog::open(temp.0.join("catalog.sqlite")).unwrap();
        let source_id = catalog
            .add_source(&source_path, "fixture")
            .unwrap()
            .source_id;
        let album = catalog
            .sacd_albums_for_source(source_id)
            .unwrap()
            .into_iter()
            .find(|album| album.area_slot == SacdAreaSlot::Stereo)
            .unwrap();
        (catalog, source_id, album.tracks[0].locator.clone())
    }

    #[test]
    fn cache_build_restore_corruption_rejection_and_single_job_limit() {
        let temp = TestDir::new();
        let (catalog, _source_id, locator) = catalog_fixture(&temp);
        let (resolved, file) = catalog.open_verified_sacd_image(&locator).unwrap();
        let manager = SacdIndexManager::new(temp.0.join("app-data")).unwrap();
        assert!(manager
            .cache_directory()
            .starts_with(temp.0.join("app-data")));
        let mut job = manager
            .begin(resolved.clone(), &file, SacdIndexCancellation::default())
            .unwrap();
        assert!(manager
            .begin(resolved.clone(), &file, SacdIndexCancellation::default())
            .is_err());
        let mut progress = job.progress();
        for _ in 0..8 {
            if progress.state == SacdIndexState::Ready {
                break;
            }
            progress = job.advance(MAX_INDEX_STEP_SECTORS).unwrap();
        }
        assert_eq!(progress.state, SacdIndexState::Ready);
        assert!(progress.sectors_indexed >= progress.sectors_total);
        assert!(progress.serialized_index_bytes > 0);
        assert!(progress.source_bytes_read > 0);
        let cache_path = fs::read_dir(manager.cache_directory())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| path.extension().is_some_and(|ext| ext == "idx"))
            .unwrap();
        assert!(fs::metadata(&cache_path).unwrap().len() > 64);
        drop(job);

        let reopened = SacdIndexManager::new(temp.0.join("app-data")).unwrap();
        let restored = reopened
            .begin(resolved.clone(), &file, SacdIndexCancellation::default())
            .unwrap();
        let restored_progress = restored.progress();
        assert_eq!(restored_progress.state, SacdIndexState::Ready);
        assert!(restored_progress.restored_from_cache);
        assert!(restored_progress.source_bytes_read < progress.source_bytes_read);
        drop(restored);

        fs::write(&cache_path, b"corrupt cache").unwrap();
        let mut rejected = reopened
            .begin(resolved, &file, SacdIndexCancellation::default())
            .unwrap();
        assert!(rejected.progress().rejected_cache);
        assert_eq!(rejected.progress().state, SacdIndexState::Indexing);
        let progress = rejected.advance(MAX_INDEX_STEP_SECTORS).unwrap();
        assert_eq!(progress.state, SacdIndexState::Ready);
        assert!(fs::read_dir(reopened.cache_directory())
            .unwrap()
            .all(|entry| entry
                .unwrap()
                .path()
                .extension()
                .is_some_and(|ext| ext == "idx")));
    }

    #[test]
    fn index_job_cancels_between_bounded_steps_and_rejects_changed_file() {
        let temp = TestDir::new();
        let (catalog, _source_id, locator) = catalog_fixture(&temp);
        let (resolved, file) = catalog.open_verified_sacd_image(&locator).unwrap();
        let manager = SacdIndexManager::new(temp.0.join("app-data")).unwrap();
        let cancellation = SacdIndexCancellation::default();
        let mut job = manager
            .begin(resolved.clone(), &file, cancellation.clone())
            .unwrap();
        cancellation.cancel();
        assert_eq!(job.advance(1).unwrap().state, SacdIndexState::Cancelled);
        drop(job);

        let path = resolved.source_root.join(&resolved.locator.relative_path);
        fs::write(path, [0_u8; 4096]).unwrap();
        assert!(catalog.open_verified_sacd_image(&locator).is_err());
    }

    #[test]
    fn index_job_rejects_a_verified_handle_for_a_different_image() {
        let temp = TestDir::new();
        let source_path = temp.0.join("library");
        fs::create_dir_all(&source_path).unwrap();
        fs::write(source_path.join("first.iso"), SYNTHETIC_ISO).unwrap();
        fs::write(source_path.join("second.iso"), SYNTHETIC_ISO).unwrap();
        let mut catalog = Catalog::open(temp.0.join("catalog.sqlite")).unwrap();
        let source_id = catalog
            .add_source(&source_path, "fixture")
            .unwrap()
            .source_id;
        let albums = catalog.sacd_albums_for_source(source_id).unwrap();
        let first_locator = albums
            .iter()
            .find(|album| {
                album.relative_path == Path::new("first.iso")
                    && album.area_slot == SacdAreaSlot::Stereo
            })
            .unwrap()
            .tracks[0]
            .locator
            .clone();
        let second_locator = albums
            .iter()
            .find(|album| {
                album.relative_path == Path::new("second.iso")
                    && album.area_slot == SacdAreaSlot::Stereo
            })
            .unwrap()
            .tracks[0]
            .locator
            .clone();
        let (resolved, first_file) = catalog.open_verified_sacd_image(&first_locator).unwrap();
        let (_, second_file) = catalog.open_verified_sacd_image(&second_locator).unwrap();
        assert!(!first_file.same_object(&second_file));

        let manager = SacdIndexManager::new(temp.0.join("app-data")).unwrap();
        assert!(manager
            .begin(
                resolved.clone(),
                &second_file,
                SacdIndexCancellation::default(),
            )
            .is_err());
        assert!(manager
            .begin(resolved, &first_file, SacdIndexCancellation::default(),)
            .is_ok());
    }

    #[test]
    fn cache_is_rejected_after_same_toc_file_identity_changes() {
        let temp = TestDir::new();
        let (mut catalog, source_id, locator) = catalog_fixture(&temp);
        let (resolved, file) = catalog.open_verified_sacd_image(&locator).unwrap();
        let manager = SacdIndexManager::new(temp.0.join("app-data")).unwrap();
        let mut first = manager
            .begin(resolved, &file, SacdIndexCancellation::default())
            .unwrap();
        let mut progress = first.progress();
        while progress.state != SacdIndexState::Ready {
            progress = first.advance(MAX_INDEX_STEP_SECTORS).unwrap();
        }
        drop(first);

        let image_path = temp.0.join("library/fixture.iso");
        let mut changed = fs::read(&image_path).unwrap();
        let last = changed.last_mut().unwrap();
        *last ^= 0x01;
        fs::write(&image_path, changed).unwrap();
        catalog.verify_source(source_id).unwrap();
        let current_locator = catalog.sacd_albums_for_source(source_id).unwrap()[0].tracks[0]
            .locator
            .clone();
        assert_eq!(current_locator.toc_fingerprint, locator.toc_fingerprint);
        let (current, current_file) = catalog.open_verified_sacd_image(&current_locator).unwrap();
        let fresh = manager
            .begin(current, &current_file, SacdIndexCancellation::default())
            .unwrap();
        assert!(fresh.progress().rejected_cache);
        assert_eq!(fresh.progress().state, SacdIndexState::Indexing);
    }
}
