//! Read-only DSF virtual reader backed by an exact, complete SACD seek index.
//!
//! This module exposes no socket and has no connection to MPD or Tauri playback.

use crate::{
    scanner, SacdIndexCancellation, SacdIndexedArea, SacdResolvedTrack, VerifiedTrackFile,
};
use scarletbook::{
    output::{Format, Layout, OutputOptions, Tags},
    Disc, Error as ScarletError, SeekPolicy, Slot,
};
use std::{
    fmt,
    io::{self, Read, Seek, SeekFrom},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
};

use crate::sacd_index::CountedFile;

const MAX_READ_BYTES: usize = 256 * 1024;

#[derive(Debug)]
pub enum SacdReadError {
    Cancelled,
    Obsolete,
    InvalidRange,
    Unsupported(String),
    Read(String),
}

impl fmt::Display for SacdReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("SACD read was cancelled"),
            Self::Obsolete => f.write_str("SACD image identity is no longer current"),
            Self::InvalidRange => f.write_str("SACD DSF range is invalid"),
            Self::Unsupported(message) | Self::Read(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for SacdReadError {}

pub struct SacdDsfReader {
    disc: Disc<CountedFile>,
    layout: Layout,
    track: SacdResolvedTrack,
    verified_file: VerifiedTrackFile,
    cancellation: SacdIndexCancellation,
    cancel_token: scarletbook::CancelToken,
    bytes_read: Arc<AtomicU64>,
    cursor: u64,
}

impl SacdIndexedArea {
    /// Transfer a completed exact-index area into a read-only DSF virtual reader.
    /// The verified file must be the descriptor returned for the same catalog locator.
    pub fn into_dsf_reader(
        self,
        verified_file: VerifiedTrackFile,
    ) -> std::result::Result<SacdDsfReader, SacdReadError> {
        let SacdIndexedArea {
            disc,
            track,
            cancellation,
            cancel_token,
            bytes_read,
        } = self;
        SacdDsfReader::new(
            disc,
            track,
            verified_file,
            cancellation,
            cancel_token,
            bytes_read,
        )
    }
}

impl SacdDsfReader {
    pub(super) fn new(
        mut disc: Disc<CountedFile>,
        track: SacdResolvedTrack,
        verified_file: VerifiedTrackFile,
        cancellation: SacdIndexCancellation,
        cancel_token: scarletbook::CancelToken,
        bytes_read: Arc<AtomicU64>,
    ) -> std::result::Result<Self, SacdReadError> {
        if track.locator.area_slot != crate::SacdAreaSlot::Stereo || track.channel_count != 2 {
            return Err(SacdReadError::Unsupported(
                "only stereo SACD areas are enabled in the virtual DSF reader".into(),
            ));
        }
        if !verified_file.identity_is_current()
            || !verified_file.matches_identity((
                track.device,
                track.inode,
                track.size,
                track.mtime_ns,
                track.ctime_ns,
            ))
            || !path_identity_matches(&track)
        {
            return Err(SacdReadError::Obsolete);
        }
        if super::sacd::toc_fingerprint(&disc) != track.locator.toc_fingerprint {
            return Err(SacdReadError::Obsolete);
        }
        let area = disc
            .toc()
            .area(Slot::TwoChannel)
            .ok_or(SacdReadError::Obsolete)?;
        let current_track = area
            .track(track.locator.track_number)
            .ok_or(SacdReadError::Obsolete)?;
        if area.channel_count != 2
            || current_track.start_frame != track.start_frame
            || current_track.duration_frames != track.duration_frames
        {
            return Err(SacdReadError::Obsolete);
        }
        let end = track
            .start_frame
            .checked_add(track.duration_frames)
            .ok_or(SacdReadError::InvalidRange)?;
        disc.set_seek_policy(Slot::TwoChannel, SeekPolicy::Exact)
            .map_err(|error| SacdReadError::Read(error.to_string()))?;
        let options = OutputOptions::default().with_tags(Tags::None);
        let layout = disc
            .output_layout(
                Slot::TwoChannel,
                track.start_frame,
                end,
                Format::Dsf,
                &options,
            )
            .map_err(|error| SacdReadError::Read(error.to_string()))?;
        Ok(Self {
            disc,
            layout,
            track,
            verified_file,
            cancellation,
            cancel_token,
            bytes_read,
            cursor: 0,
        })
    }

    pub fn size(&self) -> u64 {
        self.layout.size()
    }

    pub fn bytes_read_from_image(&self) -> u64 {
        self.bytes_read.load(Ordering::Relaxed)
    }

    pub fn cancel(&self) {
        self.cancellation.cancel();
        self.cancel_token.cancel();
    }

    /// Read a bounded DSF byte range. Calls are exclusive through `&mut self`;
    /// callers needing parallel HTTP ranges must open independent readers.
    pub fn read_at(
        &mut self,
        offset: u64,
        out: &mut [u8],
    ) -> std::result::Result<usize, SacdReadError> {
        if self.cancellation.is_cancelled() || self.cancel_token.is_cancelled() {
            self.cancel_token.cancel();
            return Err(SacdReadError::Cancelled);
        }
        if offset >= self.layout.size() || out.is_empty() {
            return Ok(0);
        }
        self.check_current()?;
        let max = out.len().min(MAX_READ_BYTES);
        let count = self
            .layout
            .read_at(&mut self.disc, offset, &mut out[..max])
            .map_err(map_read_error)?;
        if self.cancellation.is_cancelled() || self.cancel_token.is_cancelled() {
            self.cancel_token.cancel();
            return Err(SacdReadError::Cancelled);
        }
        self.check_current()?;
        Ok(count)
    }

    fn check_current(&self) -> std::result::Result<(), SacdReadError> {
        if !self.verified_file.identity_is_current() || !path_identity_matches(&self.track) {
            return Err(SacdReadError::Obsolete);
        }
        Ok(())
    }
}

fn path_identity_matches(track: &SacdResolvedTrack) -> bool {
    scanner::open_verified_file(
        &track.source_root,
        &track.locator.relative_path,
        track.size,
        track.mtime_ns,
    )
    .is_ok_and(|(_, identity)| {
        identity
            == (
                track.device,
                track.inode,
                track.size,
                track.mtime_ns,
                track.ctime_ns,
            )
    })
}

fn map_read_error(error: ScarletError) -> SacdReadError {
    match error {
        ScarletError::Cancelled => SacdReadError::Cancelled,
        other => SacdReadError::Read(other.to_string()),
    }
}

impl Read for SacdDsfReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let count = self
            .read_at(self.cursor, out)
            .map_err(|error| io::Error::other(error.to_string()))?;
        self.cursor = self.cursor.saturating_add(count as u64);
        Ok(count)
    }
}

impl Seek for SacdDsfReader {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        let size = i128::from(self.size());
        let current = i128::from(self.cursor);
        let target = match position {
            SeekFrom::Start(value) => i128::from(value),
            SeekFrom::Current(delta) => current + i128::from(delta),
            SeekFrom::End(delta) => size + i128::from(delta),
        };
        if target < 0 || target > i128::from(u64::MAX) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid DSF seek position",
            ));
        }
        self.cursor = target as u64;
        Ok(self.cursor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Catalog, SacdAreaSlot, SacdIndexManager, SacdIndexState};
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
    };

    static NEXT: AtomicU64 = AtomicU64::new(1);
    const SYNTHETIC_ISO: &[u8] =
        include_bytes!("../../sacd-iso/tests/fixtures/dst-features-2ch-6ch.iso");

    struct TestDir(PathBuf);

    impl TestDir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "sonante-sacd-dsf-{}-{}",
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

    #[test]
    fn virtual_dsf_reads_header_offsets_eof_and_rejects_replaced_source() {
        let temp = TestDir::new();
        let source_path = temp.0.join("library");
        fs::create_dir_all(&source_path).unwrap();
        let image_path = source_path.join("fixture.iso");
        fs::write(&image_path, SYNTHETIC_ISO).unwrap();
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
        let locator = album.tracks[0].locator.clone();
        let (resolved, file) = catalog.open_verified_sacd_image(&locator).unwrap();
        let manager = SacdIndexManager::new(temp.0.join("app-data")).unwrap();
        let mut job = manager
            .begin(resolved, &file, SacdIndexCancellation::default())
            .unwrap();
        let mut progress = job.progress();
        while progress.state != SacdIndexState::Ready {
            progress = job.advance(4096).unwrap();
        }
        let mut reader = job
            .into_indexed_area()
            .unwrap()
            .into_dsf_reader(file)
            .unwrap();
        assert!(reader.size() > 92);

        let mut header = [0_u8; 92];
        assert_eq!(reader.read_at(0, &mut header).unwrap(), header.len());
        assert_eq!(&header[..4], b"DSD ");
        assert!(header.windows(4).any(|window| window == b"fmt "));
        let mut first_read = vec![0_u8; 4096];
        assert_eq!(
            reader.read_at(92, &mut first_read).unwrap(),
            first_read.len()
        );
        let mut repeated = vec![0_u8; 4096];
        assert_eq!(reader.read_at(92, &mut repeated).unwrap(), repeated.len());
        assert_eq!(first_read, repeated);
        let mut bounded = vec![0_u8; MAX_READ_BYTES + 17];
        assert_eq!(
            reader.read_at(92, &mut bounded).unwrap(),
            (reader.size() - 92).min(MAX_READ_BYTES as u64) as usize
        );

        let (resolved_again, file_again) = catalog.open_verified_sacd_image(&locator).unwrap();
        let restored_job = manager
            .begin(
                resolved_again,
                &file_again,
                SacdIndexCancellation::default(),
            )
            .unwrap();
        assert_eq!(restored_job.progress().state, SacdIndexState::Ready);
        assert!(restored_job.progress().restored_from_cache);
        let mut reference_reader = restored_job
            .into_indexed_area()
            .unwrap()
            .into_dsf_reader(file_again)
            .unwrap();
        let mut independent_reference = vec![0_u8; 4096];
        assert_eq!(
            reference_reader
                .read_at(92, &mut independent_reference)
                .unwrap(),
            independent_reference.len()
        );
        assert_eq!(first_read, independent_reference);

        let middle = reader.size() / 2;
        let mut middle_a = vec![0_u8; 2048];
        let mut middle_b = vec![0_u8; 2048];
        assert_eq!(
            reader.read_at(middle, &mut middle_a).unwrap(),
            middle_a.len()
        );
        assert_eq!(
            reader.read_at(middle, &mut middle_b).unwrap(),
            middle_b.len()
        );
        assert_eq!(middle_a, middle_b);

        let tail_start = reader.size() - 16;
        let mut tail = [0_u8; 64];
        assert_eq!(reader.read_at(tail_start, &mut tail).unwrap(), 16);
        assert_eq!(reader.read_at(reader.size(), &mut tail).unwrap(), 0);
        assert!(reader.bytes_read_from_image() > 0);

        reader.seek(SeekFrom::Start(middle)).unwrap();
        let mut via_read_trait = [0_u8; 32];
        assert_eq!(
            reader.read(&mut via_read_trait).unwrap(),
            via_read_trait.len()
        );
        assert_eq!(&via_read_trait, &middle_a[..via_read_trait.len()]);

        fs::write(&image_path, [0_u8; 4096]).unwrap();
        assert!(matches!(
            reader.read_at(92, &mut repeated),
            Err(SacdReadError::Obsolete)
        ));
    }

    #[test]
    fn virtual_dsf_cancellation_is_explicit() {
        let temp = TestDir::new();
        let source_path = temp.0.join("library");
        fs::create_dir_all(&source_path).unwrap();
        fs::write(source_path.join("fixture.iso"), SYNTHETIC_ISO).unwrap();
        let mut catalog = Catalog::open(temp.0.join("catalog.sqlite")).unwrap();
        let source_id = catalog
            .add_source(&source_path, "fixture")
            .unwrap()
            .source_id;
        let locator = catalog.sacd_albums_for_source(source_id).unwrap()[0].tracks[0]
            .locator
            .clone();
        let (resolved, file) = catalog.open_verified_sacd_image(&locator).unwrap();
        let manager = SacdIndexManager::new(temp.0.join("app-data")).unwrap();
        let mut job = manager
            .begin(resolved, &file, SacdIndexCancellation::default())
            .unwrap();
        let mut progress = job.progress();
        while progress.state != SacdIndexState::Ready {
            progress = job.advance(4096).unwrap();
        }
        let mut reader = job
            .into_indexed_area()
            .unwrap()
            .into_dsf_reader(file)
            .unwrap();
        reader.cancel();
        let mut buffer = [0_u8; 32];
        assert!(matches!(
            reader.read_at(0, &mut buffer),
            Err(SacdReadError::Cancelled)
        ));
    }
}
