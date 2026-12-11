use scarletbook::log::Log;
use scarletbook::output::{Format, Layout, OutputOptions, Tags};
use scarletbook::seek::{AreaIndex, IndexOptions, SeekPolicy, DEFAULT_INLINE_BUDGET};
use scarletbook::{Disc, Image, Slot, MASTER_TOC_LSN, SECTOR_SIZE};
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Instant, UNIX_EPOCH};

pub struct CountingReader {
    file: File,
    bytes_read: Arc<AtomicU64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FileSnapshot {
    canonical_path: String,
    size: u64,
    mtime_secs: u64,
    mtime_nanos: u32,
    device: u64,
    inode: u64,
    ctime_secs: i64,
    ctime_nanos: i64,
}

impl FileSnapshot {
    fn from_meta(path: &Path, meta: &fs::Metadata) -> Result<Self, String> {
        let modified = meta
            .modified()
            .map_err(|e| format!("mtime:{e}"))?
            .duration_since(UNIX_EPOCH)
            .map_err(|e| format!("mtime_epoch:{e}"))?;
        Ok(Self {
            canonical_path: fs::canonicalize(path)
                .map_err(|e| format!("canonicalize:{e}"))?
                .to_string_lossy()
                .into_owned(),
            size: meta.len(),
            mtime_secs: modified.as_secs(),
            mtime_nanos: modified.subsec_nanos(),
            device: meta.dev(),
            inode: meta.ino(),
            ctime_secs: meta.ctime(),
            ctime_nanos: meta.ctime_nsec(),
        })
    }

    fn current(path: &Path) -> Result<Self, String> {
        let meta = fs::metadata(path).map_err(|e| format!("source_unavailable:{e}"))?;
        Self::from_meta(path, &meta)
    }

    fn check_path(&self, path: &Path) -> Result<(), String> {
        let current = Self::current(path)?;
        if *self == current {
            return Ok(());
        }
        let mut changed = Vec::new();
        if self.canonical_path != current.canonical_path {
            changed.push("path");
        }
        if self.size != current.size {
            changed.push("size");
        }
        if (self.mtime_secs, self.mtime_nanos) != (current.mtime_secs, current.mtime_nanos) {
            changed.push("mtime");
        }
        if (self.device, self.inode) != (current.device, current.inode) {
            changed.push("device_inode");
        }
        if (self.ctime_secs, self.ctime_nanos) != (current.ctime_secs, current.ctime_nanos) {
            changed.push("ctime");
        }
        Err(format!("source_identity_changed:{}", changed.join(",")))
    }
}

impl CountingReader {
    fn open(path: &Path, bytes_read: Arc<AtomicU64>) -> io::Result<Self> {
        Ok(Self {
            file: File::open(path)?,
            bytes_read,
        })
    }
}

impl Read for CountingReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.file.read(buf)?;
        self.bytes_read.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

impl Seek for CountingReader {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.file.seek(position)
    }
}

pub struct VirtualDsf {
    pub disc: Disc<CountingReader>,
    pub layout: Layout,
    pub bytes_read: Arc<AtomicU64>,
    pub image_path: PathBuf,
    pub slot: Slot,
    pub track_number: u32,
    pub track_start: u32,
    pub track_end: u32,
    pub index_loaded: bool,
    snapshot: FileSnapshot,
}

/// A stable internal locator for one 1-based track in one master-TOC area.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SacdTrackLocator {
    pub image_path: PathBuf,
    pub slot: Slot,
    pub track_number: u32,
}

impl SacdTrackLocator {
    pub fn new(image_path: impl Into<PathBuf>, slot: Slot, track_number: u32) -> Self {
        Self {
            image_path: image_path.into(),
            slot,
            track_number,
        }
    }
}

/// Caller-selected paths for an experimental serialized seek index and its identity sidecar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexCachePaths {
    pub index: PathBuf,
    pub identity: PathBuf,
}

impl IndexCachePaths {
    pub fn new(index: impl Into<PathBuf>, identity: impl Into<PathBuf>) -> Self {
        Self {
            index: index.into(),
            identity: identity.into(),
        }
    }
}

/// Progress and resource counters for one bounded index extension call.
#[derive(Clone, Debug)]
pub struct IndexStep {
    pub complete: bool,
    pub index_bytes: usize,
    pub index_memory_bytes: usize,
    pub source_reader_bytes: u64,
    pub elapsed_ms: f64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackSummary {
    pub number: u32,
    pub start_frame: u32,
    pub duration_frames: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AreaSummary {
    pub slot: Slot,
    pub channels: u8,
    pub tracks: Vec<TrackSummary>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscSummary {
    pub image_sectors: u64,
    pub areas: Vec<AreaSummary>,
}

const IDENTITY_FORMAT: &str = "sonante-sacd-index-identity-v3";
const FNV_OFFSET: u64 = 0xcbf29ce484222325;
const FNV_PRIME: u64 = 0x100000001b3;
static TEMP_FILE_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, PartialEq, Eq)]
struct CacheIdentity {
    file: FileSnapshot,
    toc_fingerprint: u64,
    image_sectors: u64,
    area_start: u32,
    area_end: u32,
    area_channels: u8,
    slot: Slot,
}

impl CacheIdentity {
    fn current(
        disc: &mut Disc<CountingReader>,
        slot: Slot,
        file: FileSnapshot,
    ) -> Result<Self, String> {
        let (area_start, area_end, area_channels) = disc
            .toc()
            .area(slot)
            .map(|area| (area.audio_start_lsn, area.audio_end_lsn, area.channel_count))
            .ok_or_else(|| format!("identity_area_missing:{slot}"))?;
        let toc_fingerprint = raw_toc_fingerprint(disc)?;
        Ok(Self {
            file,
            toc_fingerprint,
            image_sectors: disc.toc().sectors,
            area_start,
            area_end,
            area_channels,
            slot,
        })
    }

    fn encode(&self, index_fingerprint: u64) -> String {
        let slot = match self.slot {
            Slot::TwoChannel => "stereo",
            Slot::Multichannel => "multichannel",
        };
        format!(
            "format={IDENTITY_FORMAT}\ncanonical_path_hex={}\nfile_size={}\nmtime_secs={}\nmtime_nanos={}\ndevice={}\ninode={}\nctime_secs={}\nctime_nanos={}\ntoc_fingerprint_fnv64={:016x}\nimage_sectors={}\narea_start={}\narea_end={}\narea_channels={}\narea_slot={}\nindex_fingerprint_fnv64={index_fingerprint:016x}\n",
            hex_encode(self.file.canonical_path.as_bytes()), self.file.size,
            self.file.mtime_secs, self.file.mtime_nanos, self.file.device, self.file.inode,
            self.file.ctime_secs, self.file.ctime_nanos, self.toc_fingerprint,
            self.image_sectors, self.area_start, self.area_end, self.area_channels, slot,
        )
    }

    fn decode(text: &str) -> Result<(Self, u64), String> {
        let mut fields = HashMap::<&str, &str>::new();
        for line in text.lines() {
            let (key, value) = line.split_once('=').ok_or("identity_line_invalid")?;
            if fields.insert(key, value).is_some() {
                return Err(format!("identity_duplicate:{key}"));
            }
        }
        let get = |key: &str| {
            fields
                .get(key)
                .copied()
                .ok_or_else(|| format!("identity_missing:{key}"))
        };
        if get("format")? != IDENTITY_FORMAT {
            return Err("identity_format_invalid".into());
        }
        let path_bytes = hex_decode(get("canonical_path_hex")?)?;
        let canonical_path = String::from_utf8(path_bytes).map_err(|_| "identity_path_invalid")?;
        let slot = match get("area_slot")? {
            "stereo" => Slot::TwoChannel,
            "multichannel" => Slot::Multichannel,
            _ => return Err("identity_slot_invalid".into()),
        };
        let parse_u64 = |key: &str| {
            get(key)?
                .parse::<u64>()
                .map_err(|_| format!("identity_number_invalid:{key}"))
        };
        let parse_u32 = |key: &str| {
            get(key)?
                .parse::<u32>()
                .map_err(|_| format!("identity_number_invalid:{key}"))
        };
        let parse_u8 = |key: &str| {
            get(key)?
                .parse::<u8>()
                .map_err(|_| format!("identity_number_invalid:{key}"))
        };
        let parse_i64 = |key: &str| {
            get(key)?
                .parse::<i64>()
                .map_err(|_| format!("identity_number_invalid:{key}"))
        };
        let file = FileSnapshot {
            canonical_path,
            size: parse_u64("file_size")?,
            mtime_secs: parse_u64("mtime_secs")?,
            mtime_nanos: parse_u32("mtime_nanos")?,
            device: parse_u64("device")?,
            inode: parse_u64("inode")?,
            ctime_secs: parse_i64("ctime_secs")?,
            ctime_nanos: parse_i64("ctime_nanos")?,
        };
        let toc_fingerprint = u64::from_str_radix(get("toc_fingerprint_fnv64")?, 16)
            .map_err(|_| "identity_toc_fingerprint_invalid")?;
        let identity = Self {
            file,
            toc_fingerprint,
            image_sectors: parse_u64("image_sectors")?,
            area_start: parse_u32("area_start")?,
            area_end: parse_u32("area_end")?,
            area_channels: parse_u8("area_channels")?,
            slot,
        };
        let index_fingerprint = u64::from_str_radix(get("index_fingerprint_fnv64")?, 16)
            .map_err(|_| "identity_index_fingerprint_invalid")?;
        Ok((identity, index_fingerprint))
    }

    fn mismatch_fields(&self, other: &Self) -> Vec<&'static str> {
        let mut mismatches = Vec::new();
        if self.file.canonical_path != other.file.canonical_path {
            mismatches.push("canonical_path");
        }
        if self.file.size != other.file.size {
            mismatches.push("file_size");
        }
        if (self.file.mtime_secs, self.file.mtime_nanos)
            != (other.file.mtime_secs, other.file.mtime_nanos)
        {
            mismatches.push("mtime");
        }
        if (self.file.device, self.file.inode) != (other.file.device, other.file.inode) {
            mismatches.push("device_inode");
        }
        if (self.file.ctime_secs, self.file.ctime_nanos)
            != (other.file.ctime_secs, other.file.ctime_nanos)
        {
            mismatches.push("ctime");
        }
        if self.toc_fingerprint != other.toc_fingerprint {
            mismatches.push("toc_fingerprint");
        }
        if self.image_sectors != other.image_sectors {
            mismatches.push("image_sectors");
        }
        if (
            self.area_start,
            self.area_end,
            self.area_channels,
            self.slot,
        ) != (
            other.area_start,
            other.area_end,
            other.area_channels,
            other.slot,
        ) {
            mismatches.push("area_identity");
        }
        mismatches
    }
}

impl VirtualDsf {
    pub fn open(
        locator: &SacdTrackLocator,
        index_cache: Option<&IndexCachePaths>,
    ) -> Result<Self, String> {
        let image_path = locator.image_path.as_path();
        let slot = locator.slot;
        let track_number = locator.track_number;
        let bytes_read = Arc::new(AtomicU64::new(0));
        let reader = CountingReader::open(image_path, bytes_read.clone())
            .map_err(|e| format!("file_open:{e}"))?;
        let snapshot = FileSnapshot::from_meta(
            image_path,
            &reader
                .file
                .metadata()
                .map_err(|e| format!("open_file_metadata:{e}"))?,
        )?;
        snapshot.check_path(image_path)?;
        let image = Image::options()
            .with_log(Log::none())
            .open(reader)
            .map_err(|e| format!("image_open:{e:?}"))?;
        let mut disc = Disc::from_image(image).map_err(|e| format!("toc_parse:{e:?}"))?;
        let area = disc
            .toc()
            .area(slot)
            .cloned()
            .ok_or_else(|| format!("area_missing:{slot:?}"))?;
        let track = area
            .track(track_number)
            .ok_or_else(|| format!("track_out_of_range:{track_number}"))?;
        let track_start = track.start_frame;
        let track_end = track_start
            .checked_add(track.duration_frames)
            .ok_or("track_range_overflow")?;
        let index_loaded = if let Some(cache) = index_cache {
            let identity_text =
                fs::read_to_string(&cache.identity).map_err(|e| format!("identity_read:{e}"))?;
            let (stored_identity, expected_index_fingerprint) =
                CacheIdentity::decode(&identity_text)?;
            let current_identity = CacheIdentity::current(&mut disc, slot, snapshot.clone())?;
            let mismatches = stored_identity.mismatch_fields(&current_identity);
            if !mismatches.is_empty() {
                return Err(format!("identity_mismatch:{}", mismatches.join(",")));
            }
            let index_bytes = fs::read(&cache.index).map_err(|e| format!("index_read:{e}"))?;
            if fnv_bytes(&index_bytes) != expected_index_fingerprint {
                return Err("index_fingerprint_mismatch".into());
            }
            let index = AreaIndex::from_bytes(
                &area,
                disc.toc().sectors,
                &index_bytes,
                DEFAULT_INLINE_BUDGET,
            )
            .map_err(|e| format!("index_parse:{e:?}"))?;
            if !index.is_complete() {
                return Err("index_incomplete".into());
            }
            disc.set_seek_index(slot, index)
                .map_err(|e| format!("index_bind:{e:?}"))?;
            true
        } else {
            false
        };
        disc.set_seek_policy(slot, SeekPolicy::Exact)
            .map_err(|e| format!("seek_policy:{e:?}"))?;
        let options = OutputOptions::default().with_tags(Tags::None);
        let layout = disc
            .output_layout(slot, track_start, track_end, Format::Dsf, &options)
            .map_err(|e| format!("layout:{e:?}"))?;
        Ok(Self {
            disc,
            layout,
            bytes_read,
            image_path: image_path.to_path_buf(),
            slot,
            track_number,
            track_start,
            track_end,
            index_loaded,
            snapshot,
        })
    }

    pub fn size(&self) -> u64 {
        self.layout.size()
    }

    pub fn read_at(&mut self, offset: u64, out: &mut [u8]) -> Result<usize, String> {
        self.snapshot.check_path(&self.image_path)?;
        self.layout
            .read_at(&mut self.disc, offset, out)
            .map_err(|e| format!("read_at:{e:?}"))
    }

    pub fn reset_read_counter(&self) -> u64 {
        self.bytes_read.swap(0, Ordering::Relaxed)
    }
}

/// Return the SACD areas and their track frame ranges without opening audio layouts.
pub fn inspect(image_path: &Path) -> Result<DiscSummary, String> {
    let bytes_read = Arc::new(AtomicU64::new(0));
    let reader =
        CountingReader::open(image_path, bytes_read).map_err(|e| format!("file_open:{e}"))?;
    let image = Image::options()
        .with_log(Log::none())
        .open(reader)
        .map_err(|e| format!("image_open:{e:?}"))?;
    let disc = Disc::from_image(image).map_err(|e| format!("toc_parse:{e:?}"))?;
    let areas = disc
        .toc()
        .areas
        .iter()
        .map(|area| AreaSummary {
            slot: area.slot,
            channels: area.channel_count,
            tracks: area
                .tracks
                .iter()
                .map(|track| TrackSummary {
                    number: u32::from(track.number),
                    start_frame: track.start_frame,
                    duration_frames: track.duration_frames,
                })
                .collect(),
        })
        .collect();
    Ok(DiscSummary {
        image_sectors: disc.toc().sectors,
        areas,
    })
}

/// Extend one seek-index step and persist the resulting index and its identity sidecar.
/// Repeated calls resume from the previous partial cache. A zero step is rejected.
pub fn index_cache_step(
    image_path: &Path,
    slot: Slot,
    cache: &IndexCachePaths,
    step_sectors: u64,
) -> Result<IndexStep, String> {
    if step_sectors == 0 {
        return Err("index_step_zero".into());
    }
    let started = Instant::now();
    let bytes_read = Arc::new(AtomicU64::new(0));
    let reader = CountingReader::open(image_path, bytes_read.clone())
        .map_err(|e| format!("file_open:{e}"))?;
    let snapshot = FileSnapshot::from_meta(
        image_path,
        &reader
            .file
            .metadata()
            .map_err(|e| format!("open_file_metadata:{e}"))?,
    )?;
    let image = Image::options()
        .with_log(Log::none())
        .open(reader)
        .map_err(|e| format!("image_open:{e:?}"))?;
    let mut disc = Disc::from_image(image).map_err(|e| format!("toc_parse:{e:?}"))?;
    let area = disc
        .toc()
        .area(slot)
        .cloned()
        .ok_or_else(|| format!("area_missing:{slot}"))?;
    let identity = CacheIdentity::current(&mut disc, slot, snapshot.clone())?;
    let index_exists = cache.index.exists();
    let identity_exists = cache.identity.exists();
    if index_exists != identity_exists {
        return Err("cache_pair_incomplete".into());
    }
    if index_exists {
        let text = fs::read_to_string(&cache.identity).map_err(|e| format!("identity_read:{e}"))?;
        let (stored, expected_hash) = CacheIdentity::decode(&text)?;
        let mismatches = stored.mismatch_fields(&identity);
        if !mismatches.is_empty() {
            return Err(format!("identity_mismatch:{}", mismatches.join(",")));
        }
        let bytes = fs::read(&cache.index).map_err(|e| format!("index_read:{e}"))?;
        if fnv_bytes(&bytes) != expected_hash {
            return Err("index_fingerprint_mismatch".into());
        }
        let index = AreaIndex::from_bytes(&area, disc.toc().sectors, &bytes, DEFAULT_INLINE_BUDGET)
            .map_err(|e| format!("index_parse:{e:?}"))?;
        disc.set_seek_index(slot, index)
            .map_err(|e| format!("index_bind:{e:?}"))?;
    } else {
        disc.enable_seek_index(slot, IndexOptions::new())
            .map_err(|e| format!("index_enable:{e:?}"))?;
    }
    disc.set_seek_policy(slot, SeekPolicy::Exact)
        .map_err(|e| format!("seek_policy:{e:?}"))?;
    let extension_complete = disc
        .extend_seek_index(slot, step_sectors)
        .map_err(|e| format!("index_extend:{e:?}"))?;
    let index = disc
        .seek_index(slot)
        .ok_or_else(|| "index_missing_after_extend".to_string())?;
    let complete = extension_complete || index.is_complete();
    let index_memory_bytes = index.memory();
    let index_bytes = index.to_bytes();
    if FileSnapshot::current(image_path)? != snapshot {
        return Err("source_changed_during_index_step".into());
    }
    let final_identity = CacheIdentity::current(&mut disc, slot, snapshot.clone())?;
    if !identity.mismatch_fields(&final_identity).is_empty() {
        return Err("source_identity_changed_during_index_step".into());
    }
    let source_reader_bytes = bytes_read.load(Ordering::Relaxed);
    write_atomic(&cache.index, &index_bytes)?;
    write_atomic(
        &cache.identity,
        final_identity.encode(fnv_bytes(&index_bytes)).as_bytes(),
    )?;
    Ok(IndexStep {
        complete,
        index_bytes: index_bytes.len(),
        index_memory_bytes,
        source_reader_bytes,
        elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
    })
}

fn fnv_update(mut hash: u64, bytes: &[u8]) -> u64 {
    for byte in bytes {
        hash = (hash ^ u64::from(*byte)).wrapping_mul(FNV_PRIME);
    }
    hash
}

fn fnv_bytes(bytes: &[u8]) -> u64 {
    fnv_update(FNV_OFFSET, bytes)
}

fn raw_toc_fingerprint(disc: &mut Disc<CountingReader>) -> Result<u64, String> {
    let mut ranges = vec![(u64::from(MASTER_TOC_LSN), 1u64)];
    ranges.extend(
        disc.toc()
            .areas
            .iter()
            .map(|area| (u64::from(area.toc_lsn), u64::from(area.toc_sectors))),
    );
    let mut hash = FNV_OFFSET;
    let mut sector = vec![0u8; SECTOR_SIZE];
    for (start_lsn, count) in ranges {
        hash = fnv_update(hash, &start_lsn.to_le_bytes());
        hash = fnv_update(hash, &count.to_le_bytes());
        for offset in 0..count {
            disc.image_mut()
                .read_sectors(start_lsn + offset, &mut sector)
                .map_err(|e| format!("toc_fingerprint_read:{e:?}"))?;
            hash = fnv_update(hash, &sector);
        }
    }
    Ok(hash)
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0xf) as usize] as char);
    }
    out
}

fn hex_decode(value: &str) -> Result<Vec<u8>, String> {
    if value.len() & 1 != 0 {
        return Err("identity_hex_invalid".into());
    }
    let bytes = value.as_bytes();
    (0..bytes.len())
        .step_by(2)
        .map(|index| {
            let hi = (bytes[index] as char)
                .to_digit(16)
                .ok_or("identity_hex_invalid")?;
            let lo = (bytes[index + 1] as char)
                .to_digit(16)
                .ok_or("identity_hex_invalid")?;
            Ok(((hi << 4) | lo) as u8)
        })
        .collect()
}

fn write_atomic(path: &Path, contents: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("cache_dir:{e}"))?;
    }
    let suffix = TEMP_FILE_ID.fetch_add(1, Ordering::Relaxed);
    let mut temp_name = path.as_os_str().to_os_string();
    temp_name.push(format!(".tmp-{}-{suffix}", std::process::id()));
    let temp_path = PathBuf::from(temp_name);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp_path)
        .map_err(|e| format!("cache_temp_open:{e}"))?;
    if let Err(error) = file.write_all(contents).and_then(|_| file.sync_all()) {
        let _ = fs::remove_file(&temp_path);
        return Err(format!("cache_temp_write:{error}"));
    }
    fs::rename(&temp_path, path).map_err(|e| {
        let _ = fs::remove_file(&temp_path);
        format!("cache_rename:{e}")
    })
}

pub fn verify_dsf_header(v: &mut VirtualDsf) -> Result<(), String> {
    let mut header = [0u8; 92];
    let n = v.read_at(0, &mut header)?;
    if n != header.len()
        || &header[0..4] != b"DSD "
        || &header[28..32] != b"fmt "
        || &header[80..84] != b"data"
    {
        return Err(format!("invalid_header:length={n}"));
    }
    let get_u32 = |at: usize| u32::from_le_bytes(header[at..at + 4].try_into().unwrap());
    let get_u64 = |at: usize| u64::from_le_bytes(header[at..at + 8].try_into().unwrap());
    let file_size = get_u64(12);
    let channels = get_u32(52);
    let sample_rate = get_u32(56);
    let bits_per_sample = get_u32(60);
    let sample_count = get_u64(64);
    let block_size = get_u32(72);
    if file_size != v.size()
        || channels == 0
        || sample_rate == 0
        || sample_count == 0
        || block_size != 4096
    {
        return Err(format!("header_fields_invalid file_size={file_size} layout_size={} channels={channels} sample_rate={sample_rate} samples={sample_count} block={block_size}", v.size()));
    }
    println!("DSF_HEADER bytes=92 logical_size={} channels={} sample_rate={} bits_per_sample={} sample_count={} block_size={} index_loaded={} range={}..{}", file_size, channels, sample_rate, bits_per_sample, sample_count, block_size, v.index_loaded, v.track_start, v.track_end);
    Ok(())
}

pub fn proc_metrics() -> (u64, u64, u64) {
    let status = fs::read_to_string("/proc/self/status").unwrap_or_default();
    let io = fs::read_to_string("/proc/self/io").unwrap_or_default();
    let stat = fs::read_to_string("/proc/self/stat").unwrap_or_default();
    let value = |text: &str, key: &str| -> u64 {
        text.lines()
            .find_map(|line| line.strip_prefix(key))
            .and_then(|line| line.split_whitespace().next())
            .and_then(|n| n.parse().ok())
            .unwrap_or(0)
    };
    let cpu = stat
        .rfind(')')
        .and_then(|end| stat.get(end + 2..))
        .and_then(|rest| {
            let fields = rest.split_whitespace().collect::<Vec<_>>();
            Some(
                fields
                    .get(11)?
                    .parse::<u64>()
                    .ok()?
                    .saturating_add(fields.get(12)?.parse::<u64>().ok()?),
            )
        })
        .unwrap_or(0);
    (
        value(&status, "VmHWM:") * 1024,
        value(&io, "read_bytes:"),
        cpu,
    )
}

pub fn elapsed_ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;
    use std::time::SystemTime;

    struct TestDir(PathBuf);

    impl TestDir {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(1);
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "sonante-sacd-fixture-{}-{nonce}-{id}",
                std::process::id()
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

    fn fixture() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/dst-features-2ch-6ch.iso")
    }

    fn cache(dir: &Path) -> IndexCachePaths {
        IndexCachePaths::new(dir.join("area.index"), dir.join("area.identity"))
    }

    #[test]
    fn fixture_has_typed_areas_and_tracks() {
        let disc = inspect(&fixture()).unwrap();
        assert!(disc.image_sectors > 0);
        assert!(disc.areas.iter().any(|area| area.slot == Slot::TwoChannel
            && area.channels == 2
            && !area.tracks.is_empty()));
        assert!(disc.areas.iter().any(|area| area.slot == Slot::Multichannel
            && area.channels > 2
            && !area.tracks.is_empty()));
    }

    #[test]
    fn complete_index_restores_for_deterministic_virtual_dsf_reads() {
        let temp = TestDir::new();
        let cache = cache(&temp.0);
        let image = fixture();
        let partial = index_cache_step(&image, Slot::TwoChannel, &cache, 8).unwrap();
        assert!(!partial.complete);
        assert!(partial.index_bytes > 0);
        let step = index_cache_step(&image, Slot::TwoChannel, &cache, u64::MAX).unwrap();
        assert!(step.complete);
        assert!(step.index_bytes > 0);
        assert!(step.source_reader_bytes > 0);

        let locator = SacdTrackLocator::new(&image, Slot::TwoChannel, 1);
        let mut dsf = VirtualDsf::open(&locator, Some(&cache)).unwrap();
        assert!(dsf.index_loaded);
        assert!(dsf.size() > 92);
        let mut header = [0u8; 92];
        assert_eq!(dsf.read_at(0, &mut header).unwrap(), 92);
        assert_eq!(&header[0..4], b"DSD ");
        assert_eq!(&header[28..32], b"fmt ");
        assert_eq!(&header[80..84], b"data");
        let size = u64::from_le_bytes(header[12..20].try_into().unwrap());
        assert_eq!(size, dsf.size());

        let mut first = [0u8; 8192];
        let mut repeated = [0u8; 8192];
        let offset = (dsf.size() / 2).saturating_sub(4096);
        assert_eq!(dsf.read_at(offset, &mut first).unwrap(), first.len());
        assert_eq!(dsf.read_at(offset, &mut repeated).unwrap(), repeated.len());
        assert_eq!(first, repeated);
        assert_eq!(dsf.read_at(dsf.size(), &mut repeated).unwrap(), 0);
    }

    #[test]
    fn cache_rejects_other_image_and_corrupted_index() {
        let temp = TestDir::new();
        let cache = cache(&temp.0);
        let image = fixture();
        assert!(
            index_cache_step(&image, Slot::TwoChannel, &cache, u64::MAX)
                .unwrap()
                .complete
        );

        let other_image = temp.0.join("different-path.iso");
        fs::copy(&image, &other_image).unwrap();
        let other = SacdTrackLocator::new(&other_image, Slot::TwoChannel, 1);
        let error = VirtualDsf::open(&other, Some(&cache))
            .err()
            .expect("different image must be rejected");
        assert!(error.starts_with("identity_mismatch:"), "{error}");

        let mut bytes = fs::read(&cache.index).unwrap();
        let last = bytes.last_mut().unwrap();
        *last ^= 0x80;
        fs::write(&cache.index, bytes).unwrap();
        let locator = SacdTrackLocator::new(&image, Slot::TwoChannel, 1);
        let error = VirtualDsf::open(&locator, Some(&cache))
            .err()
            .expect("corrupted cache must be rejected");
        assert_eq!(error, "index_fingerprint_mismatch");
    }
}
