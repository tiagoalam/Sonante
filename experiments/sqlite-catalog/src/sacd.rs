//! Source-scoped SACD catalog records and read-only TOC inspection.
//!
//! `.iso` files remain separate from ordinary audio tracks. This module only
//! indexes the bounded Scarletbook TOC; it never reads an area's audio sectors.

use crate::{path_codec, scanner, Catalog, DiskFile, Result, VerifiedTrackFile};
use rusqlite::{params, Connection};
use scarletbook::{log::Log, AreaKind, Disc, Error as ScarletError, Image, SectorFormat, Slot};
use std::{
    collections::HashMap,
    io::BufReader,
    path::{Path, PathBuf},
};

const PARSER_VERSION: i64 = 1;
const LOCATOR_PREFIX: &str = "sqlite-sacd://";
const MAX_LOCATOR_PATH_BYTES: usize = 32 * 1024;
const MAX_LOCATOR_LENGTH: usize = 2 * MAX_LOCATOR_PATH_BYTES + 128;
const FNV_OFFSET: u64 = 0xcbf29ce484222325;
const FNV_PRIME: u64 = 0x100000001b3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SacdAreaSlot {
    Stereo,
    Multichannel,
}

impl SacdAreaSlot {
    fn from_library(slot: Slot) -> Self {
        match slot {
            Slot::TwoChannel => Self::Stereo,
            Slot::Multichannel => Self::Multichannel,
        }
    }

    fn db(self) -> i64 {
        match self {
            Self::Stereo => 1,
            Self::Multichannel => 2,
        }
    }

    fn from_db(value: i64) -> Result<Self> {
        match value {
            1 => Ok(Self::Stereo),
            2 => Ok(Self::Multichannel),
            _ => Err("catalog contains an unknown SACD area slot".into()),
        }
    }

    fn locator_name(self) -> &'static str {
        match self {
            Self::Stereo => "stereo",
            Self::Multichannel => "multichannel",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SacdTrackLocator {
    pub source_id: i64,
    pub relative_path: PathBuf,
    pub area_slot: SacdAreaSlot,
    pub track_number: u32,
    /// Non-cryptographic fingerprint of parsed TOC fields; a locator is only
    /// resolved against the current catalog row and current file evidence.
    pub toc_fingerprint: u64,
}

impl SacdTrackLocator {
    pub fn encode(&self) -> Result<String> {
        if self.source_id <= 0 || !(1..=255).contains(&self.track_number) {
            return Err("invalid SACD locator identity".into());
        }
        let path = path_codec::encode_relative(&self.relative_path)?;
        if path.len() > MAX_LOCATOR_PATH_BYTES {
            return Err("SACD locator path exceeds the configured limit".into());
        }
        Ok(format!(
            "{LOCATOR_PREFIX}{}/{}/{}/{:016x}/{}",
            self.source_id,
            self.area_slot.locator_name(),
            self.track_number,
            self.toc_fingerprint,
            hex_encode(&path)
        ))
    }

    pub fn parse(value: &str) -> Result<Self> {
        if value.len() > MAX_LOCATOR_LENGTH {
            return Err("SACD locator exceeds the configured limit".into());
        }
        let body = value
            .strip_prefix(LOCATOR_PREFIX)
            .ok_or("invalid SACD locator scheme")?;
        let mut parts = body.split('/');
        let source = parts.next().ok_or("SACD locator source is missing")?;
        let slot = parts.next().ok_or("SACD locator area is missing")?;
        let track = parts.next().ok_or("SACD locator track is missing")?;
        let fingerprint = parts.next().ok_or("SACD locator fingerprint is missing")?;
        let path_hex = parts.next().ok_or("SACD locator path is missing")?;
        if parts.next().is_some()
            || source.is_empty()
            || !source.bytes().all(|byte| byte.is_ascii_digit())
            || (source.len() > 1 && source.starts_with('0'))
            || fingerprint.len() != 16
            || !fingerprint
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            || path_hex.is_empty()
            || path_hex.len() / 2 > MAX_LOCATOR_PATH_BYTES
            || !path_hex.len().is_multiple_of(2)
            || !path_hex
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err("malformed SACD locator".into());
        }
        let source_id = source
            .parse::<i64>()
            .ok()
            .filter(|id| *id > 0)
            .ok_or("invalid SACD locator source")?;
        let area_slot = match slot {
            "stereo" => SacdAreaSlot::Stereo,
            "multichannel" => SacdAreaSlot::Multichannel,
            _ => return Err("invalid SACD locator area".into()),
        };
        let track_number = track
            .parse::<u32>()
            .ok()
            .filter(|number| (1..=255).contains(number))
            .filter(|number| number.to_string() == track)
            .ok_or("invalid SACD locator track")?;
        let toc_fingerprint =
            u64::from_str_radix(fingerprint, 16).map_err(|_| "invalid SACD locator fingerprint")?;
        let relative_path =
            path_codec::decode_relative(path_codec::native_format()?, &hex_decode(path_hex)?)?;
        Ok(Self {
            source_id,
            relative_path,
            area_slot,
            track_number,
            toc_fingerprint,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SacdTrackRecord {
    pub track_number: u32,
    pub start_frame: u32,
    pub duration_frames: u32,
    pub duration_ms: u64,
    pub title: Option<String>,
    pub performer: Option<String>,
    pub locator: SacdTrackLocator,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SacdAlbumRecord {
    pub source_id: i64,
    pub source_generation: i64,
    pub relative_path: PathBuf,
    pub size: i64,
    pub mtime_ns: i64,
    pub device: u64,
    pub inode: u64,
    pub ctime_ns: i64,
    pub toc_fingerprint: u64,
    pub image_sectors: u64,
    /// Explicit master TOC text. Missing values remain `None`.
    pub album_title: Option<String>,
    pub album_artist: Option<String>,
    pub disc_title: Option<String>,
    pub disc_artist: Option<String>,
    pub area_slot: SacdAreaSlot,
    pub area_kind: String,
    pub channel_count: u8,
    pub sample_frequency_code: u8,
    pub frame_format: u8,
    pub area_config: u8,
    pub area_description: Option<String>,
    pub stereo_playable: bool,
    pub tracks: Vec<SacdTrackRecord>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SacdResolvedTrack {
    pub(super) locator: SacdTrackLocator,
    pub(super) source_root: PathBuf,
    pub(super) source_generation: i64,
    pub(super) size: i64,
    pub(super) mtime_ns: i64,
    pub(super) device: u64,
    pub(super) inode: u64,
    pub(super) ctime_ns: i64,
    pub(super) start_frame: u32,
    pub(super) duration_frames: u32,
    pub(super) channel_count: u8,
}

impl SacdResolvedTrack {
    pub fn locator(&self) -> &SacdTrackLocator {
        &self.locator
    }
    pub fn source_generation(&self) -> i64 {
        self.source_generation
    }
    pub fn size(&self) -> i64 {
        self.size
    }
    pub fn mtime_ns(&self) -> i64 {
        self.mtime_ns
    }
    pub fn start_frame(&self) -> u32 {
        self.start_frame
    }
    pub fn duration_frames(&self) -> u32 {
        self.duration_frames
    }
    pub fn channel_count(&self) -> u8 {
        self.channel_count
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ParsedTrack {
    number: u32,
    start_frame: u32,
    duration_frames: u32,
    title: Option<String>,
    performer: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ParsedArea {
    slot: SacdAreaSlot,
    kind: i64,
    channel_count: u8,
    sample_frequency_code: u8,
    frame_format: u8,
    area_config: u8,
    audio_start_lsn: u32,
    audio_end_lsn: u32,
    description: Option<String>,
    tracks: Vec<ParsedTrack>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ParsedDisc {
    toc_fingerprint: u64,
    image_sectors: u64,
    sector_format: i64,
    album_title: Option<String>,
    album_artist: Option<String>,
    disc_title: Option<String>,
    disc_artist: Option<String>,
    areas: Vec<ParsedArea>,
}

#[derive(Clone)]
struct PreparedImage {
    file: DiskFile,
    parsed: Option<ParsedDisc>,
}

#[derive(Default)]
pub(crate) struct SacdWork {
    pub(crate) changed: bool,
    images: Vec<PreparedImage>,
}

pub(super) fn toc_fingerprint(disc: &Disc<impl std::io::Read + std::io::Seek>) -> u64 {
    let toc = disc.toc();
    let mut hash = Fnv64::default();
    hash.update(&toc.sectors.to_be_bytes());
    hash.update(&[sector_format_code(toc.sector_format) as u8]);
    for value in [
        toc.master.text.album_title.as_deref(),
        toc.master.text.album_artist.as_deref(),
        toc.master.text.disc_title.as_deref(),
        toc.master.text.disc_artist.as_deref(),
    ] {
        hash.option_text(value);
    }
    for area in &toc.areas {
        hash.update(&[slot_code(SacdAreaSlot::from_library(area.slot)) as u8]);
        hash.update(&[match area.kind {
            AreaKind::TwoChannel => 1,
            AreaKind::Multichannel => 2,
        }]);
        hash.update(&[
            area.channel_count,
            area.sample_frequency_code,
            area.frame_format,
            area.area_config,
        ]);
        hash.update(&area.audio_start_lsn.to_be_bytes());
        hash.update(&area.audio_end_lsn.to_be_bytes());
        hash.option_text(area.text.description.as_deref());
        for track in &area.tracks {
            hash.update(&[track.number]);
            hash.update(&track.start_frame.to_be_bytes());
            hash.update(&track.duration_frames.to_be_bytes());
            hash.option_text(track.text.title.as_deref());
            hash.option_text(track.text.performer.as_deref());
        }
    }
    hash.0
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

    fn option_text(&mut self, text: Option<&str>) {
        match text {
            None => self.update(&[0]),
            Some(value) => {
                self.update(&[1]);
                self.update(&(value.len() as u64).to_be_bytes());
                self.update(value.as_bytes());
            }
        }
    }
}

fn slot_code(slot: SacdAreaSlot) -> i64 {
    slot.db()
}

fn sector_format_code(format: SectorFormat) -> i64 {
    match format {
        SectorFormat::Plain => 1,
        SectorFormat::Raw2054 => 2,
        SectorFormat::Raw2064 => 3,
        _ => 0,
    }
}

fn parse_reader(reader: BufReader<std::fs::File>) -> std::result::Result<ParsedDisc, ScarletError> {
    let image = Image::options().with_log(Log::none()).open(reader)?;
    let disc = Disc::from_image(image)?;
    let toc = disc.toc();
    let sector_format = sector_format_code(toc.sector_format);
    if sector_format == 0 || toc.areas.is_empty() {
        return Err(ScarletError::NotScarletbook);
    }
    let areas = toc
        .areas
        .iter()
        .map(|area| ParsedArea {
            slot: SacdAreaSlot::from_library(area.slot),
            kind: match area.kind {
                AreaKind::TwoChannel => 1,
                AreaKind::Multichannel => 2,
            },
            channel_count: area.channel_count,
            sample_frequency_code: area.sample_frequency_code,
            frame_format: area.frame_format,
            area_config: area.area_config,
            audio_start_lsn: area.audio_start_lsn,
            audio_end_lsn: area.audio_end_lsn,
            description: area.text.description.clone(),
            tracks: area
                .tracks
                .iter()
                .map(|track| ParsedTrack {
                    number: u32::from(track.number),
                    start_frame: track.start_frame,
                    duration_frames: track.duration_frames,
                    title: track.text.title.clone(),
                    performer: track.text.performer.clone(),
                })
                .collect(),
        })
        .collect();
    Ok(ParsedDisc {
        toc_fingerprint: toc_fingerprint(&disc),
        image_sectors: toc.sectors,
        sector_format,
        album_title: toc.master.text.album_title.clone(),
        album_artist: toc.master.text.album_artist.clone(),
        disc_title: toc.master.text.disc_title.clone(),
        disc_artist: toc.master.text.disc_artist.clone(),
        areas,
    })
}

fn parse_candidate(root: &Path, file: &DiskFile) -> Result<Option<ParsedDisc>> {
    scanner::with_open_file(root, file, parse_reader).and_then(|result| match result {
        Ok(parsed) => Ok(Some(parsed)),
        Err(ScarletError::Io(error)) if error.kind() == std::io::ErrorKind::UnexpectedEof => {
            Ok(None)
        }
        Err(ScarletError::Io(_)) => Err("I/O failure while reading SACD TOC".into()),
        Err(_) => Ok(None),
    })
}

fn stamp_matches(left: &DiskFile, right: &DiskFile) -> bool {
    left.size == right.size
        && left.mtime_ns == right.mtime_ns
        && left.device == right.device
        && left.inode == right.inode
        && left.ctime_ns == right.ctime_ns
}

fn previous_files(
    connection: &Connection,
    source_id: i64,
) -> Result<HashMap<PathBuf, (DiskFile, i64)>> {
    let path_format = path_codec::native_format()?;
    let mut statement = connection
        .prepare("SELECT relative_path,size,mtime_ns,device,inode,ctime_ns,parser_version FROM sacd_images WHERE source_id=? ORDER BY relative_path")
        .map_err(|error| format!("read previous SACD catalog: {error}"))?;
    let rows = statement
        .query_map([source_id], |row| {
            let device: Vec<u8> = row.get(3)?;
            let inode: Vec<u8> = row.get(4)?;
            Ok((
                row.get::<_, Vec<u8>>(0)?,
                DiskFile {
                    relative: PathBuf::new(),
                    size: row.get(1)?,
                    mtime_ns: row.get(2)?,
                    device: u64::from_be_bytes(
                        device
                            .try_into()
                            .map_err(|_| rusqlite::Error::InvalidQuery)?,
                    ),
                    inode: u64::from_be_bytes(
                        inode
                            .try_into()
                            .map_err(|_| rusqlite::Error::InvalidQuery)?,
                    ),
                    ctime_ns: row.get(5)?,
                },
                row.get::<_, i64>(6)?,
            ))
        })
        .map_err(|error| format!("read previous SACD catalog: {error}"))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|error| format!("read previous SACD catalog: {error}"))?;
    rows.into_iter()
        .map(|(encoded, mut file, version)| {
            file.relative = path_codec::decode_relative(path_format, &encoded)?;
            Ok((file.relative.clone(), (file, version)))
        })
        .collect()
}

pub(crate) fn prepare_work(
    root: &Path,
    source_id: Option<i64>,
    files: &[DiskFile],
    connection: &Connection,
    force: bool,
) -> Result<SacdWork> {
    let previous = match source_id {
        Some(id) => previous_files(connection, id)?,
        None => HashMap::new(),
    };
    let unchanged = !force
        && previous.len() == files.len()
        && files.iter().all(|file| {
            previous.get(&file.relative).is_some_and(|(old, version)| {
                *version == PARSER_VERSION && stamp_matches(old, file)
            })
        });
    if unchanged {
        return Ok(SacdWork::default());
    }
    let images = files
        .iter()
        .map(|file| {
            Ok(PreparedImage {
                file: file.clone(),
                parsed: parse_candidate(root, file)?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(SacdWork {
        changed: true,
        images,
    })
}

pub(crate) fn indexed_paths(connection: &rusqlite::Connection, source_id: i64) -> Result<Vec<PathBuf>> {
    let format = path_codec::native_format()?;
    let mut statement = connection.prepare("SELECT relative_path FROM sacd_images WHERE source_id=?")
        .map_err(|error| error.to_string())?;
    let rows = statement.query_map([source_id], |row| row.get::<_, Vec<u8>>(0))
        .map_err(|error| error.to_string())?;
    rows.map(|row| path_codec::decode_relative(format, &row.map_err(|error| error.to_string())?)).collect()
}

pub(crate) fn replace_catalog(tx: &crate::Tx<'_>, source_id: i64, work: &SacdWork) -> Result<()> {
    if !work.changed {
        return Ok(());
    }
    for image in &work.images {
        let relative = path_codec::encode_relative(&image.file.relative)?;
        tx.execute("DELETE FROM sacd_images WHERE source_id=? AND relative_path=?",
            &[crate::val_i(source_id), crate::val_b(relative.clone())])?;
        match &image.parsed {
            None => {
                tx.execute(
                    "INSERT INTO sacd_images(source_id,relative_path,size,mtime_ns,device,inode,ctime_ns,parser_version,status,rejection_code) VALUES(?,?,?,?,?,?,?,?,2,'not_sacd_or_toc_invalid')",
                    &[
                        crate::val_i(source_id), crate::val_b(relative), crate::val_i(image.file.size),
                        crate::val_i(image.file.mtime_ns), crate::val_b(image.file.device.to_be_bytes().to_vec()),
                        crate::val_b(image.file.inode.to_be_bytes().to_vec()), crate::val_i(image.file.ctime_ns),
                        crate::val_i(PARSER_VERSION),
                    ],
                )?;
            }
            Some(disc) => {
                tx.execute(
                    "INSERT INTO sacd_images(source_id,relative_path,size,mtime_ns,device,inode,ctime_ns,parser_version,status,rejection_code,toc_fingerprint,image_sectors,sector_format,album_title,album_artist,disc_title,disc_artist) VALUES(?,?,?,?,?,?,?,?,1,NULL,?,?,?,?,?,?,?)",
                    &[
                        crate::val_i(source_id), crate::val_b(relative.clone()), crate::val_i(image.file.size),
                        crate::val_i(image.file.mtime_ns), crate::val_b(image.file.device.to_be_bytes().to_vec()),
                        crate::val_b(image.file.inode.to_be_bytes().to_vec()), crate::val_i(image.file.ctime_ns),
                        crate::val_i(PARSER_VERSION), crate::val_b(disc.toc_fingerprint.to_be_bytes().to_vec()),
                        crate::val_i(i64::try_from(disc.image_sectors).map_err(|_| "SACD image sector count is out of range")?),
                        crate::val_i(disc.sector_format), crate::val_opt_t(disc.album_title.as_deref()),
                        crate::val_opt_t(disc.album_artist.as_deref()), crate::val_opt_t(disc.disc_title.as_deref()),
                        crate::val_opt_t(disc.disc_artist.as_deref()),
                    ],
                )?;
                for area in &disc.areas {
                    tx.execute(
                        "INSERT INTO sacd_areas(source_id,relative_path,area_slot,area_kind,channel_count,sample_frequency_code,frame_format,area_config,audio_start_lsn,audio_end_lsn,description) VALUES(?,?,?,?,?,?,?,?,?,?,?)",
                        &[
                            crate::val_i(source_id), crate::val_b(relative.clone()), crate::val_i(slot_code(area.slot)),
                            crate::val_i(area.kind), crate::val_i(i64::from(area.channel_count)),
                            crate::val_i(i64::from(area.sample_frequency_code)), crate::val_i(i64::from(area.frame_format)),
                            crate::val_i(i64::from(area.area_config)), crate::val_i(i64::from(area.audio_start_lsn)),
                            crate::val_i(i64::from(area.audio_end_lsn)), crate::val_opt_t(area.description.as_deref()),
                        ],
                    )?;
                    for track in &area.tracks {
                        tx.execute(
                            "INSERT INTO sacd_tracks(source_id,relative_path,area_slot,track_number,start_frame,duration_frames,title,performer) VALUES(?,?,?,?,?,?,?,?)",
                            &[
                                crate::val_i(source_id), crate::val_b(relative.clone()), crate::val_i(slot_code(area.slot)),
                                crate::val_i(i64::from(track.number)), crate::val_i(i64::from(track.start_frame)),
                                crate::val_i(i64::from(track.duration_frames)), crate::val_opt_t(track.title.as_deref()),
                                crate::val_opt_t(track.performer.as_deref()),
                            ],
                        )?;
                    }
                }
            }
        }
    }
    Ok(())
}

impl Catalog {
    /// SACD albums are represented per area, so a hybrid image cannot mix
    /// stereo and multichannel tracks into one logical album.
    pub fn sacd_albums_for_source(&self, source_id: i64) -> Result<Vec<SacdAlbumRecord>> {
        let source = crate::source_row(&self.db.connection, source_id)?;
        let path_format = path_codec::native_format()?;
        let mut statement = self.db.connection
            .prepare("SELECT i.relative_path,i.size,i.mtime_ns,i.device,i.inode,i.ctime_ns,i.toc_fingerprint,i.image_sectors,i.album_title,i.album_artist,i.disc_title,i.disc_artist,a.area_slot,a.area_kind,a.channel_count,a.sample_frequency_code,a.frame_format,a.area_config,a.description FROM sacd_images i JOIN sacd_areas a ON a.source_id=i.source_id AND a.relative_path=i.relative_path WHERE i.source_id=? AND i.status=1 ORDER BY i.relative_path,a.area_slot")
            .map_err(|error| format!("read SACD areas: {error}"))?;
        let rows = statement
            .query_map([source_id], |row| {
                Ok((
                    row.get::<_, Vec<u8>>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, Vec<u8>>(3)?,
                    row.get::<_, Vec<u8>>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, Vec<u8>>(6)?,
                    row.get::<_, i64>(7)?,
                    row.get::<_, Option<String>>(8)?,
                    row.get::<_, Option<String>>(9)?,
                    row.get::<_, Option<String>>(10)?,
                    row.get::<_, Option<String>>(11)?,
                    row.get::<_, i64>(12)?,
                    row.get::<_, i64>(13)?,
                    row.get::<_, i64>(14)?,
                    row.get::<_, i64>(15)?,
                    row.get::<_, i64>(16)?,
                    row.get::<_, i64>(17)?,
                    row.get::<_, Option<String>>(18)?,
                ))
            })
            .map_err(|error| format!("read SACD areas: {error}"))?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|error| format!("read SACD areas: {error}"))?;
        let mut albums = Vec::with_capacity(rows.len());
        for row in rows {
            let path = path_codec::decode_relative(path_format, &row.0)?;
            let fingerprint = u64::from_be_bytes(
                row.6
                    .as_slice()
                    .try_into()
                    .map_err(|_| "catalog SACD TOC fingerprint is invalid")?,
            );
            let slot = SacdAreaSlot::from_db(row.12)?;
            let mut tracks_statement = self.db.connection
                .prepare("SELECT track_number,start_frame,duration_frames,title,performer FROM sacd_tracks WHERE source_id=? AND relative_path=? AND area_slot=? ORDER BY track_number")
                .map_err(|error| format!("read SACD tracks: {error}"))?;
            let track_rows = tracks_statement
                .query_map(params![source_id, row.0, row.12], |track| {
                    Ok((
                        track.get::<_, u32>(0)?,
                        track.get::<_, u32>(1)?,
                        track.get::<_, u32>(2)?,
                        track.get::<_, Option<String>>(3)?,
                        track.get::<_, Option<String>>(4)?,
                    ))
                })
                .map_err(|error| format!("read SACD tracks: {error}"))?
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(|error| format!("read SACD tracks: {error}"))?;
            let tracks = track_rows
                .into_iter()
                .map(|(number, start, duration, title, performer)| {
                    Ok(SacdTrackRecord {
                        track_number: number,
                        start_frame: start,
                        duration_frames: duration,
                        duration_ms: u64::from(duration)
                            .checked_mul(1000)
                            .ok_or("SACD duration overflow")?
                            / 75,
                        title,
                        performer,
                        locator: SacdTrackLocator {
                            source_id,
                            relative_path: path.clone(),
                            area_slot: slot,
                            track_number: number,
                            toc_fingerprint: fingerprint,
                        },
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            albums.push(SacdAlbumRecord {
                source_id,
                source_generation: source.generation,
                relative_path: path,
                size: row.1,
                mtime_ns: row.2,
                device: u64::from_be_bytes(
                    row.3
                        .as_slice()
                        .try_into()
                        .map_err(|_| "catalog SACD device identity is invalid")?,
                ),
                inode: u64::from_be_bytes(
                    row.4
                        .as_slice()
                        .try_into()
                        .map_err(|_| "catalog SACD inode identity is invalid")?,
                ),
                ctime_ns: row.5,
                toc_fingerprint: fingerprint,
                image_sectors: u64::try_from(row.7)
                    .map_err(|_| "catalog SACD sector count is invalid")?,
                album_title: row.8,
                album_artist: row.9,
                disc_title: row.10,
                disc_artist: row.11,
                area_slot: slot,
                area_kind: if row.13 == 1 {
                    "two_channel"
                } else {
                    "multichannel"
                }
                .into(),
                channel_count: u8::try_from(row.14)
                    .map_err(|_| "catalog SACD channel count is invalid")?,
                sample_frequency_code: u8::try_from(row.15)
                    .map_err(|_| "catalog SACD sample frequency is invalid")?,
                frame_format: u8::try_from(row.16)
                    .map_err(|_| "catalog SACD frame format is invalid")?,
                area_config: u8::try_from(row.17)
                    .map_err(|_| "catalog SACD area config is invalid")?,
                area_description: row.18,
                stereo_playable: slot == SacdAreaSlot::Stereo && row.14 == 2,
                tracks,
            });
        }
        Ok(albums)
    }

    /// Resolve only catalog-owned identities. Multichannel areas are browsable
    /// but are not authorized by the first stereo-only reader backend.
    pub fn resolve_sacd_locator(&self, locator: &SacdTrackLocator) -> Result<SacdResolvedTrack> {
        if crate::unavailable_files(&self.db.connection, locator.source_id)?.contains(&locator.relative_path) {
            return Err("catalog SACD image unavailable".into());
        }
        if locator.area_slot != SacdAreaSlot::Stereo {
            return Err("multichannel SACD playback is not enabled".into());
        }
        let source = crate::source_row(&self.db.connection, locator.source_id)?;
        let relative = path_codec::encode_relative(&locator.relative_path)?;
        let row = self.db.connection.query_row(
            "SELECT i.size,i.mtime_ns,i.device,i.inode,i.ctime_ns,i.toc_fingerprint,a.channel_count,t.start_frame,t.duration_frames FROM sacd_images i JOIN sacd_areas a ON a.source_id=i.source_id AND a.relative_path=i.relative_path JOIN sacd_tracks t ON t.source_id=a.source_id AND t.relative_path=a.relative_path AND t.area_slot=a.area_slot WHERE i.source_id=? AND i.relative_path=? AND i.status=1 AND a.area_slot=1 AND a.channel_count=2 AND t.track_number=?",
            params![locator.source_id, relative, locator.track_number],
            |row| Ok((row.get::<_, i64>(0)?,row.get::<_, i64>(1)?,row.get::<_, Vec<u8>>(2)?,row.get::<_, Vec<u8>>(3)?,row.get::<_, i64>(4)?,row.get::<_, Vec<u8>>(5)?,row.get::<_, u8>(6)?,row.get::<_, u32>(7)?,row.get::<_, u32>(8)?)),
        ).map_err(|error| match error {
            rusqlite::Error::QueryReturnedNoRows => "SACD track locator is not present in the current catalog".to_owned(),
            other => format!("resolve SACD locator: {other}"),
        })?;
        let fingerprint = u64::from_be_bytes(
            row.5
                .as_slice()
                .try_into()
                .map_err(|_| "catalog SACD TOC fingerprint is invalid")?,
        );
        if fingerprint != locator.toc_fingerprint {
            return Err("SACD track locator is stale for the current TOC".into());
        }
        Ok(SacdResolvedTrack {
            locator: locator.clone(),
            source_root: source.canonical_path,
            source_generation: source.generation,
            size: row.0,
            mtime_ns: row.1,
            device: u64::from_be_bytes(
                row.2
                    .as_slice()
                    .try_into()
                    .map_err(|_| "catalog SACD device identity is invalid")?,
            ),
            inode: u64::from_be_bytes(
                row.3
                    .as_slice()
                    .try_into()
                    .map_err(|_| "catalog SACD inode identity is invalid")?,
            ),
            ctime_ns: row.4,
            channel_count: row.6,
            start_frame: row.7,
            duration_frames: row.8,
        })
    }

    /// Verify a browsing locator against the current source, image file
    /// identity, TOC and area track. This admits multichannel metadata reads
    /// without making those areas eligible for the stereo playback reader.
    pub fn verify_sacd_locator(&self, locator: &SacdTrackLocator) -> Result<()> {
        if crate::unavailable_files(&self.db.connection, locator.source_id)?.contains(&locator.relative_path) {
            return Err("catalog SACD image unavailable".into());
        }
        let source = crate::source_row(&self.db.connection, locator.source_id)?;
        let relative = path_codec::encode_relative(&locator.relative_path)?;
        let row = self
            .db
            .connection
            .query_row(
                "SELECT i.size,i.mtime_ns,i.device,i.inode,i.ctime_ns,i.toc_fingerprint FROM sacd_images i JOIN sacd_areas a ON a.source_id=i.source_id AND a.relative_path=i.relative_path JOIN sacd_tracks t ON t.source_id=a.source_id AND t.relative_path=a.relative_path AND t.area_slot=a.area_slot WHERE i.source_id=? AND i.relative_path=? AND i.status=1 AND a.area_slot=? AND t.track_number=?",
                params![locator.source_id, relative, locator.area_slot.db(), locator.track_number],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, Vec<u8>>(2)?,
                        row.get::<_, Vec<u8>>(3)?,
                        row.get::<_, i64>(4)?,
                        row.get::<_, Vec<u8>>(5)?,
                    ))
                },
            )
            .map_err(|error| match error {
                rusqlite::Error::QueryReturnedNoRows => {
                    "SACD browsing locator is not present in the current catalog".to_owned()
                }
                other => format!("verify SACD browsing locator: {other}"),
            })?;
        let fingerprint = u64::from_be_bytes(
            row.5
                .as_slice()
                .try_into()
                .map_err(|_| "catalog SACD TOC fingerprint is invalid")?,
        );
        if fingerprint != locator.toc_fingerprint {
            return Err("SACD browsing locator is stale for the current TOC".into());
        }
        let (file, identity) = scanner::open_verified_file(
            &source.canonical_path,
            &locator.relative_path,
            row.0,
            row.1,
        )?;
        let expected = (
            u64::from_be_bytes(
                row.2
                    .as_slice()
                    .try_into()
                    .map_err(|_| "catalog SACD device identity is invalid")?,
            ),
            u64::from_be_bytes(
                row.3
                    .as_slice()
                    .try_into()
                    .map_err(|_| "catalog SACD inode identity is invalid")?,
            ),
            row.0,
            row.1,
            row.4,
        );
        if !identity_still_matches(expected, identity, scanner::device_number_is_unstable(&file))
            || !scanner::identity_matches(&file, identity)
        {
            return Err("SACD image identity changed since cataloging".into());
        }
        Ok(())
    }

    pub fn open_verified_sacd_image(
        &self,
        locator: &SacdTrackLocator,
    ) -> Result<(SacdResolvedTrack, VerifiedTrackFile)> {
        let resolved = self.resolve_sacd_locator(locator)?;
        let (file, identity) = scanner::open_verified_file(
            &resolved.source_root,
            &resolved.locator.relative_path,
            resolved.size,
            resolved.mtime_ns,
        )?;
        let stored = (
            resolved.device,
            resolved.inode,
            resolved.size,
            resolved.mtime_ns,
            resolved.ctime_ns,
        );
        if !identity_still_matches(stored, identity, scanner::device_number_is_unstable(&file)) {
            return Err("SACD image identity changed since cataloging".into());
        }
        Ok((resolved, VerifiedTrackFile { file, identity }))
    }
}

/// Whether an opened image (device, inode, size, mtime, ctime) is the one catalogued.
/// As for CUE audio, only the device number is skipped, and only where the filesystem
/// does not keep it stable (NFS).
pub(crate) fn identity_still_matches(
    stored: (u64, u64, i64, i64, i64),
    observed: (u64, u64, i64, i64, i64),
    ignore_device: bool,
) -> bool {
    (ignore_device || stored.0 == observed.0)
        && (stored.1, stored.2, stored.3, stored.4) == (observed.1, observed.2, observed.3, observed.4)
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn hex_decode(text: &str) -> Result<Vec<u8>> {
    let mut result = Vec::with_capacity(text.len() / 2);
    for pair in text.as_bytes().as_chunks::<2>().0 {
        let digit = |byte: u8| match byte {
            b'0'..=b'9' => Ok(byte - b'0'),
            b'a'..=b'f' => Ok(byte - b'a' + 10),
            _ => Err("malformed SACD locator path".to_owned()),
        };
        result.push((digit(pair[0])? << 4) | digit(pair[1])?);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(1);

    struct TestDir(PathBuf);

    impl TestDir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "sonante-sqlite-sacd-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const SYNTHETIC_ISO: &[u8] =
        include_bytes!("../../sacd-iso/tests/fixtures/dst-features-2ch-6ch.iso");
    const SYNTHETIC_MULTICHANNEL_ONLY: &[u8] =
        include_bytes!("../../sacd-iso/tests/fixtures/dsd-5ch-only.iso");
    const SYNTHETIC_NO_TEXT: &[u8] = include_bytes!("../../sacd-iso/tests/fixtures/no-text.iso");

    #[test]
    fn locator_round_trip_and_rejects_unsafe_forms() {
        let locator = SacdTrackLocator {
            source_id: 7,
            relative_path: PathBuf::from("disc.iso"),
            area_slot: SacdAreaSlot::Stereo,
            track_number: 3,
            toc_fingerprint: 0xa1b2c3d4,
        };
        let text = locator.encode().unwrap();
        assert_eq!(SacdTrackLocator::parse(&text).unwrap(), locator);
        assert!(
            SacdTrackLocator::parse("sqlite-sacd://7/stereo/3/0000000000000001/2e2e2f78").is_err()
        );
        assert!(
            SacdTrackLocator::parse("sqlite-sacd://7/stereo/3/0000000000000001/2f746d70?x=1")
                .is_err()
        );
        assert!(SacdTrackLocator::parse(
            "sqlite-cue://7/stereo/3/0000000000000001/646973632e69736f"
        )
        .is_err());
        let long_path = SacdTrackLocator {
            relative_path: PathBuf::from("x".repeat(MAX_LOCATOR_PATH_BYTES + 1)),
            ..locator
        };
        assert!(long_path.encode().is_err());
        assert!(SacdTrackLocator::parse(&format!("{}x", "a".repeat(MAX_LOCATOR_LENGTH))).is_err());
    }

    #[test]
    fn source_catalog_separates_stereo_multichannel_and_invalid_iso() {
        let temp = TestDir::new();
        let source_path = temp.path().join("library");
        std::fs::create_dir_all(&source_path).unwrap();
        std::fs::write(source_path.join("synthetic.iso"), SYNTHETIC_ISO).unwrap();
        std::fs::write(source_path.join("mc-only.iso"), SYNTHETIC_MULTICHANNEL_ONLY).unwrap();
        std::fs::write(source_path.join("no-text.iso"), SYNTHETIC_NO_TEXT).unwrap();
        std::fs::write(source_path.join("ordinary.iso"), [0_u8; 4096]).unwrap();
        std::fs::write(source_path.join("truncated.iso"), &SYNTHETIC_ISO[..7000]).unwrap();
        std::fs::write(source_path.join("not-audio.txt"), b"metadata only").unwrap();
        let mut catalog = Catalog::open(temp.path().join("catalog.sqlite")).unwrap();
        let added = catalog.add_source(&source_path, "Fixture").unwrap();

        let albums = catalog.sacd_albums_for_source(added.source_id).unwrap();
        assert_eq!(albums.len(), 4);
        let hybrid: Vec<_> = albums
            .iter()
            .filter(|album| album.relative_path == Path::new("synthetic.iso"))
            .collect();
        assert_eq!(hybrid.len(), 2);
        let stereo = albums
            .iter()
            .find(|album| {
                album.relative_path == Path::new("synthetic.iso")
                    && album.area_slot == SacdAreaSlot::Stereo
            })
            .unwrap();
        let multichannel = albums
            .iter()
            .find(|album| {
                album.relative_path == Path::new("synthetic.iso")
                    && album.area_slot == SacdAreaSlot::Multichannel
            })
            .unwrap();
        assert_eq!(stereo.channel_count, 2);
        assert!(stereo.stereo_playable);
        assert_eq!(multichannel.channel_count, 6);
        assert!(!multichannel.stereo_playable);
        assert!(!stereo.tracks.is_empty());
        assert!(stereo.album_title.is_none() || !stereo.album_title.as_deref().unwrap().is_empty());
        let multichannel_only: Vec<_> = albums
            .iter()
            .filter(|album| album.relative_path == Path::new("mc-only.iso"))
            .collect();
        assert_eq!(multichannel_only.len(), 1);
        assert_eq!(multichannel_only[0].area_slot, SacdAreaSlot::Multichannel);
        assert!(!multichannel_only[0].stereo_playable);
        assert!(!multichannel_only[0].tracks.is_empty());
        let no_text: Vec<_> = albums
            .iter()
            .filter(|album| album.relative_path == Path::new("no-text.iso"))
            .collect();
        assert_eq!(no_text.len(), 1);
        assert!(no_text[0].album_title.is_none());
        assert!(no_text[0].album_artist.is_none());
        assert!(no_text[0]
            .tracks
            .iter()
            .all(|track| { track.title.is_none() && track.performer.is_none() }));

        let physical_iso_tracks: i64 = catalog
            .db
            .connection
            .query_row(
                "SELECT count(*) FROM tracks WHERE source_id=?",
                [added.source_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(physical_iso_tracks, 0);
        let rejected: i64 = catalog
            .db
            .connection
            .query_row(
                "SELECT count(*) FROM sacd_images WHERE source_id=? AND status=2",
                [added.source_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(rejected, 2);
        assert!(catalog
            .db
            .connection
            .execute(
                "INSERT INTO sacd_images(source_id,relative_path,size,mtime_ns,device,inode,ctime_ns,parser_version,status,rejection_code,toc_fingerprint,image_sectors,sector_format) VALUES(?1,X'62726f6b656e2e69736f',0,0,zeroblob(8),zeroblob(8),0,1,1,NULL,NULL,NULL,NULL)",
                [added.source_id],
            )
            .is_err());

        let locator = stereo.tracks[0].locator.clone();
        let text = locator.encode().unwrap();
        assert_eq!(SacdTrackLocator::parse(&text).unwrap(), locator);
        let resolved = catalog.resolve_sacd_locator(&locator).unwrap();
        assert_eq!(resolved.channel_count, 2);
        assert_eq!(resolved.locator.track_number, locator.track_number);
        let (resolved, file) = catalog.open_verified_sacd_image(&locator).unwrap();
        assert_eq!(resolved.size, SYNTHETIC_ISO.len() as i64);
        assert!(file.identity_is_current());
        assert!(catalog
            .resolve_sacd_locator(&multichannel.tracks[0].locator)
            .is_err());
    }

    #[test]
    fn verify_updates_stale_sacd_identity_and_removes_old_locators() {
        let temp = TestDir::new();
        let source_path = temp.path().join("library");
        std::fs::create_dir_all(&source_path).unwrap();
        let image_path = source_path.join("fixture.iso");
        std::fs::write(&image_path, SYNTHETIC_ISO).unwrap();
        // Cleanup needs one known file to still be there.
        std::fs::write(source_path.join("kept.flac"), b"kept").unwrap();
        let mut catalog = Catalog::open(temp.path().join("catalog.sqlite")).unwrap();
        let source_id = catalog
            .add_source(&source_path, "Fixture")
            .unwrap()
            .source_id;
        let old_locator = catalog.sacd_albums_for_source(source_id).unwrap()[0].tracks[0]
            .locator
            .clone();
        std::fs::remove_file(&image_path).unwrap();
        catalog.verify_source(source_id).unwrap();
        assert_eq!(catalog.unavailable_file_count(source_id).unwrap(), 1);
        assert_eq!(catalog.sacd_albums_for_source(source_id).unwrap()[0].tracks[0].locator, old_locator);
        assert!(catalog.resolve_sacd_locator(&old_locator).is_err());
        std::fs::write(&image_path, SYNTHETIC_ISO).unwrap();
        catalog.verify_source(source_id).unwrap();
        assert_eq!(catalog.unavailable_file_count(source_id).unwrap(), 0);
        assert!(catalog.resolve_sacd_locator(&old_locator).is_ok());
        std::fs::remove_file(&image_path).unwrap();
        catalog.verify_source(source_id).unwrap();
        assert_eq!(catalog.purge_trash_source(source_id).unwrap().removed, 1);
        assert!(catalog.sacd_albums_for_source(source_id).unwrap().is_empty());
        assert!(catalog.resolve_sacd_locator(&old_locator).is_err());
        std::fs::write(&image_path, SYNTHETIC_ISO).unwrap();
        catalog.verify_source(source_id).unwrap();
        std::fs::write(&image_path, [0_u8; 4096]).unwrap();
        catalog.verify_source(source_id).unwrap();
        assert!(catalog
            .sacd_albums_for_source(source_id)
            .unwrap()
            .is_empty());
        assert!(catalog.resolve_sacd_locator(&old_locator).is_err());
        std::fs::remove_file(&image_path).unwrap();
        catalog.verify_source(source_id).unwrap();
        assert!(catalog
            .sacd_albums_for_source(source_id)
            .unwrap()
            .is_empty());
        catalog.remove_source(source_id).unwrap();
        let remaining: i64 = catalog
            .db
            .connection
            .query_row(
                "SELECT count(*) FROM sacd_images WHERE source_id=?",
                [source_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(remaining, 0);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn explicit_verification_refreshes_stale_sacd_device_identity_and_preserves_locator() {
        use std::os::unix::fs::MetadataExt;

        let temp = TestDir::new();
        let source_path = temp.path().join("library");
        std::fs::create_dir_all(&source_path).unwrap();
        let image_path = source_path.join("fixture.iso");
        std::fs::write(&image_path, SYNTHETIC_ISO).unwrap();
        let mut catalog = Catalog::open(temp.path().join("catalog.sqlite")).unwrap();
        let source_id = catalog.add_source(&source_path, "SACD device fixture").unwrap().source_id;
        let before = catalog.sacd_albums_for_source(source_id).unwrap().into_iter()
            .find(|album| album.area_slot == SacdAreaSlot::Stereo).unwrap();
        let locator = before.tracks[0].locator.clone();
        let current_device = std::fs::metadata(&image_path).unwrap().dev();
        let stale_device = current_device ^ 1;
        catalog.db.connection.execute(
            "UPDATE sacd_images SET device=?1 WHERE source_id=?2",
            rusqlite::params![stale_device.to_be_bytes().as_slice(), source_id],
        ).unwrap();
        assert!(catalog.open_verified_sacd_image(&locator).is_err(),
            "a persisted device mismatch must fail closed before explicit verification");

        let refreshed = catalog.verify_source(source_id).unwrap();
        assert!(refreshed.generation > before.source_generation);
        let after = catalog.sacd_albums_for_source(source_id).unwrap().into_iter()
            .find(|album| album.area_slot == SacdAreaSlot::Stereo).unwrap();
        assert_eq!(after.tracks[0].locator, locator);
        assert_eq!(after.device, current_device);
        assert!(catalog.open_verified_sacd_image(&locator).is_ok());
    }

    #[test]
    fn browsing_locator_rejects_removed_and_symlink_replaced_images() {
        let temp = TestDir::new();
        let source_path = temp.path().join("library");
        std::fs::create_dir_all(&source_path).unwrap();
        let image_path = source_path.join("fixture.iso");
        std::fs::write(&image_path, SYNTHETIC_ISO).unwrap();
        let mut catalog = Catalog::open(temp.path().join("catalog.sqlite")).unwrap();
        let source_id = catalog
            .add_source(&source_path, "Fixture")
            .unwrap()
            .source_id;
        let locator = catalog
            .sacd_albums_for_source(source_id)
            .unwrap()
            .into_iter()
            .find(|album| album.area_slot == SacdAreaSlot::Stereo)
            .unwrap()
            .tracks[0]
            .locator
            .clone();
        assert!(catalog.verify_sacd_locator(&locator).is_ok());

        let outside = temp.path().join("outside.iso");
        std::fs::write(&outside, SYNTHETIC_ISO).unwrap();
        std::fs::remove_file(&image_path).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, &image_path).unwrap();
        assert!(catalog.verify_sacd_locator(&locator).is_err());

        std::fs::remove_file(&image_path).unwrap();
        assert!(catalog.verify_sacd_locator(&locator).is_err());
    }

    #[test]
    fn v10_to_v11_schema_migration_preserves_existing_source_rows() {
        let temp = TestDir::new();
        let source_path = temp.path().join("library");
        std::fs::create_dir_all(&source_path).unwrap();
        let mut catalog = Catalog::open(temp.path().join("catalog.sqlite")).unwrap();
        let source_id = catalog
            .add_source(&source_path, "Existing")
            .unwrap()
            .source_id;
        let old_generation = crate::source_row(&catalog.db.connection, source_id)
            .unwrap()
            .generation;
        catalog.db.connection.execute_batch(
            "DROP TABLE sacd_tracks; DROP TABLE sacd_areas; DROP TABLE sacd_images; DROP TABLE catalog_identity; DROP TABLE trash_origins; DROP TABLE unavailable_files; DROP TABLE IF EXISTS track_composers; DROP TABLE IF EXISTS track_details; DROP TABLE IF EXISTS file_observations; PRAGMA user_version=10;",
        ).unwrap();
        crate::ensure_schema(&mut catalog.db.connection).unwrap();
        assert_eq!(
            crate::schema_version(&catalog.db.connection).unwrap(),
            crate::CURRENT_SCHEMA_VERSION
        );
        assert_eq!(
            crate::source_row(&catalog.db.connection, source_id)
                .unwrap()
                .generation,
            old_generation
        );
        crate::validate_sacd_schema(&catalog.db.connection).unwrap();
    }
}
