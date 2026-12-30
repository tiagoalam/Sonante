//! Read-only DSF virtual reader backed by an exact, complete SACD seek index.
//!
//! This module exposes no socket and has no connection to MPD or Tauri playback.

use crate::{
    scanner, SacdIndexCancellation, SacdIndexedArea, SacdResolvedTrack, VerifiedTrackFile,
};
use scarletbook::{
    audio::{AudioFrame, TrackAudio},
    output::{Format, Layout, OutputOptions, PositionSource, Tags},
    seek::SpeculativeOptions,
    CursorOptions, Disc, Error as ScarletError, FrameSpan, SeekPolicy, Slot, TrackAudioCursor,
};
use std::{
    borrow::Cow,
    collections::VecDeque,
    fmt,
    io::{self, Read, Seek, SeekFrom},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
};

use crate::sacd_index::{open_checked_disc, CheckedDisc, CountedFile};

const MAX_READ_BYTES: usize = 256 * 1024;
/// How far past the last frame held a read may be and still be reached by reading on,
/// instead of searching for its position again (4 s of audio).
const READ_ON_FRAMES: u32 = 4 * 75;
/// Most bytes the check before playing may read. A position is found provisionally in
/// about 1 MB; an image that needs far more than this has none to offer.
const PROBE_BUDGET: u64 = 8 * 1024 * 1024;

/// The reading state of a reader that started without the exact index.
#[derive(Default)]
struct Provisional {
    cursor: Option<TrackAudioCursor>,
    kept: VecDeque<AudioFrame>,
}

/// The positions of the cursor in order, with the last few kept: `Layout::fill` may ask
/// for one again.
struct Window<'a, 'k> {
    frames: TrackAudio<'a, CountedFile>,
    kept: &'k mut VecDeque<AudioFrame>,
}

impl PositionSource for Window<'_, '_> {
    fn content(&mut self, t: u32) -> std::result::Result<Cow<'_, [u8]>, ScarletError> {
        while self.kept.back().is_none_or(|frame| frame.number < t) {
            let frame = self.frames.next().ok_or(ScarletError::InvalidArgument("past the range"))??;
            self.kept.push_back(frame);
        }
        // A block read starts again at the position where the last one ended.
        while self.kept.front().is_some_and(|frame| frame.number.saturating_add(16) < t) {
            self.kept.pop_front();
        }
        let front = self.kept.front().map_or(t, |frame| frame.number);
        let index = t.checked_sub(front).ok_or(ScarletError::InvalidArgument("position no longer held"))?;
        let frame = self.kept.get(index as usize).ok_or(ScarletError::InvalidArgument("position not held"))?;
        Ok(Cow::Borrowed(&frame.data))
    }
}

struct NoPositions;

impl PositionSource for NoPositions {
    fn content(&mut self, _: u32) -> std::result::Result<Cow<'_, [u8]>, ScarletError> {
        Err(ScarletError::InvalidArgument("these bytes hold no audio"))
    }
}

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
    /// `None` reads exactly, from the complete seek index.
    provisional: Option<Provisional>,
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
        disc: Disc<CountedFile>,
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
        // The engine plays whole DSF blocks only, so what does not fill a track's last block
        // goes to the next file (8.2.7). The chain is always the disc's, whatever is queued,
        // so a track has the same bytes in every queue; a gap between tracks splits it.
        let options = OutputOptions::default()
            .with_tags(Tags::None)
            .with_dsf_chain(dsf_chain(&disc, track.locator.track_number)?);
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
            provisional: None,
        })
    }

    /// A reader that starts at once, without the exact seek index: its positions are
    /// provisional (specification 4, 4.2 item 8) where an exact start would read far, and
    /// exact where the library has a reason to doubt them.
    ///
    /// `None` when the image should be indexed first: its layout is suspect, the check at
    /// `probe` doubts the reading, or finding a position there costs more than the budget.
    pub fn open_provisional(
        track: SacdResolvedTrack,
        verified_file: VerifiedTrackFile,
        cancellation: SacdIndexCancellation,
        probe: bool,
        min_gap_sectors: Option<u64>,
    ) -> std::result::Result<Option<Self>, SacdReadError> {
        let CheckedDisc { disc, bytes_read, limit, .. } =
            open_checked_disc(&track, &verified_file).map_err(SacdReadError::Read)?;
        if area_layout_suspect(&disc) {
            return Ok(None);
        }
        let cancel_token = disc.cancel_token();
        let mut reader = Self::new(disc, track, verified_file, cancellation, cancel_token, bytes_read)?;
        let mut options = SpeculativeOptions::new();
        if let Some(sectors) = min_gap_sectors {
            options = options.with_min_gap_sectors(sectors);
        }
        if probe {
            limit.store(reader.bytes_read_from_image() + PROBE_BUDGET, Ordering::Relaxed);
            // The doubt is only reported while the library may still read provisionally.
            let policy = SeekPolicy::Speculative(options.with_exact_when_suspect(false));
            let trusted = reader.probe(policy);
            limit.store(u64::MAX, Ordering::Relaxed);
            if !trusted {
                return Ok(None);
            }
        }
        reader
            .disc
            .set_seek_policy(Slot::TwoChannel, SeekPolicy::Speculative(options.with_exact_when_suspect(true)))
            .map_err(|error| SacdReadError::Read(error.to_string()))?;
        reader.provisional = Some(Provisional::default());
        Ok(Some(reader))
    }

    pub fn is_provisional(&self) -> bool {
        self.provisional.is_some()
    }

    /// Looks for a position in the middle of the area, where reading is provisional:
    /// whether one is found, within the budget and with nothing to doubt it.
    fn probe(&mut self, policy: SeekPolicy) -> bool {
        let Some(playtime) = self.disc.toc().area(Slot::TwoChannel).map(|area| area.playtime_frames()) else {
            return false;
        };
        let middle = playtime / 2;
        let options = CursorOptions::new().with_policy(policy);
        let Ok(cursor) = self.disc.audio_cursor(Slot::TwoChannel, FrameSpan::Range(middle, playtime), options) else {
            return false;
        };
        let mut frames = self.disc.read_track_audio(cursor);
        matches!(frames.next(), Some(Ok(_))) && frames.suspect().is_none()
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
        let count = match self.provisional.as_mut() {
            None => self.layout.read_at(&mut self.disc, offset, &mut out[..max]),
            Some(state) => read_on(&self.layout, &mut self.disc, state, offset, &mut out[..max]),
        }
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

/// `Layout::read_at` for a reader without the index: the cursor carries on from one block
/// to the next, and searches for a position only when the read jumps.
fn read_on(
    layout: &Layout,
    disc: &mut Disc<CountedFile>,
    state: &mut Provisional,
    offset: u64,
    out: &mut [u8],
) -> std::result::Result<usize, ScarletError> {
    let end = offset.saturating_add(out.len() as u64).min(layout.size());
    let positions = layout.positions_for(offset..end);
    if positions.is_empty() {
        return layout.fill(offset, out, &mut NoPositions);
    }
    let held = match (state.kept.front(), state.kept.back()) {
        (Some(first), Some(last)) => first.number <= positions.start
            && positions.start <= last.number.saturating_add(READ_ON_FRAMES),
        _ => false,
    };
    let cursor = match state.cursor.take() {
        Some(cursor) if held => cursor,
        _ => {
            state.kept.clear();
            let last = layout.positions_for(0..layout.size()).end;
            disc.audio_cursor(Slot::TwoChannel, FrameSpan::Range(positions.start, last), CursorOptions::new())?
        }
    };
    let mut window = Window { frames: disc.read_track_audio(cursor), kept: &mut state.kept };
    let filled = layout.fill(offset, out, &mut window);
    match filled {
        Ok(_) => state.cursor = Some(window.frames.into_cursor()),
        Err(_) => state.kept.clear(),
    }
    filled
}

/// The run of tracks with no gap between them that holds `number`, as the chain of DSF
/// byte ranges `[a_1, b_K)` of specification 8, 8.2.7.
fn dsf_chain(disc: &Disc<CountedFile>, number: u32) -> std::result::Result<Option<(u32, u32)>, SacdReadError> {
    let area = disc.toc().area(Slot::TwoChannel).ok_or(SacdReadError::Obsolete)?;
    let tracks: Vec<(u32, u32)> = (1..)
        .map_while(|number| area.track(number))
        .map(|track| (track.start_frame, track.end_frame()))
        .collect();
    let index = (number as usize).checked_sub(1).filter(|index| *index < tracks.len())
        .ok_or(SacdReadError::Obsolete)?;
    let (bounds, position) = run_bounds(&tracks, index);
    let files = disc
        .plan_dsf_chain(Slot::TwoChannel, &bounds)
        .map_err(|error| SacdReadError::Read(error.to_string()))?;
    let file = files.into_iter().nth(position).ok_or(SacdReadError::Obsolete)?
        .map_err(|error| SacdReadError::Read(error.to_string()))?;
    Ok(Some(file.chain))
}

/// The bounds of the run of tracks (first frame, frame past the last) that holds `index`,
/// and the place of that track in the run. A gap, or an overlap, ends a run.
fn run_bounds(tracks: &[(u32, u32)], index: usize) -> (Vec<u32>, usize) {
    let joined = |i: usize| tracks[i - 1].1 == tracks[i].0;
    let mut first = index;
    while first > 0 && joined(first) {
        first -= 1;
    }
    let mut last = index;
    while last + 1 < tracks.len() && joined(last + 1) {
        last += 1;
    }
    let mut bounds: Vec<u32> = tracks[first..=last].iter().map(|track| track.0).collect();
    bounds.push(tracks[last].1);
    (bounds, index - first)
}

/// The library's own test of a suspect layout (`Suspect::AreaLayout`), made before any
/// audio is read: the stereo audio runs past the image or over the other area.
fn area_layout_suspect(disc: &Disc<CountedFile>) -> bool {
    let toc = disc.toc();
    let Some(area) = toc.area(Slot::TwoChannel) else { return true };
    let (start, end) = (u64::from(area.audio_start_lsn), u64::from(area.audio_end_lsn));
    if end >= toc.sectors {
        return true;
    }
    let overlaps = |from: u64, to: u64| from <= end && start <= to && from <= to;
    let other = toc.master.multichannel;
    if other.is_used() && [other.toc1_lsn, other.toc2_lsn].into_iter().filter(|lsn| *lsn != 0)
        .any(|lsn| overlaps(u64::from(lsn), u64::from(lsn) + u64::from(other.toc_sectors) - 1))
    {
        return true;
    }
    toc.area(Slot::Multichannel)
        .is_some_and(|area| overlaps(u64::from(area.audio_start_lsn), u64::from(area.audio_end_lsn)))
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

    /// A catalogued image and its exactly indexed readers, one per stereo track.
    struct Disc2 {
        temp: TestDir,
        catalog: Catalog,
        locators: Vec<crate::SacdTrackLocator>,
    }

    impl Disc2 {
        fn new(iso: &std::path::Path) -> Self {
            let temp = TestDir::new();
            let library = temp.0.join("library");
            fs::create_dir_all(&library).unwrap();
            fs::copy(iso, library.join("image.iso")).unwrap();
            let mut catalog = Catalog::open(temp.0.join("catalog.sqlite")).unwrap();
            let source = catalog.add_source(&library, "fixture").unwrap();
            let locators = catalog.sacd_albums_for_source(source.source_id).unwrap().into_iter()
                .find(|album| album.area_slot == SacdAreaSlot::Stereo).unwrap()
                .tracks.into_iter().map(|track| track.locator).collect();
            Self { temp, catalog, locators }
        }

        fn manager(&self) -> SacdIndexManager {
            SacdIndexManager::new(self.temp.0.join("app-data")).unwrap()
        }

        fn provisional(&self, track: usize, probe: bool, min_gap: Option<u64>) -> SacdDsfReader {
            let (resolved, file) = self.catalog.open_verified_sacd_image(&self.locators[track]).unwrap();
            SacdDsfReader::open_provisional(resolved, file, SacdIndexCancellation::default(), probe, min_gap)
                .unwrap().expect("a well formed image offers provisional positions")
        }

        fn index(&self) {
            let (resolved, file) = self.catalog.open_verified_sacd_image(&self.locators[0]).unwrap();
            let manager = self.manager();
            let mut job = manager.begin(resolved, &file, SacdIndexCancellation::default()).unwrap();
            // Small unsaved steps and a resumed job, as the background worker leaves them.
            job.advance_unsaved(64).unwrap();
            job.save().unwrap();
            drop(job);
            let (resolved, file) = self.catalog.open_verified_sacd_image(&self.locators[0]).unwrap();
            let mut job = manager.begin(resolved, &file, SacdIndexCancellation::default()).unwrap();
            assert!(job.progress().state == SacdIndexState::Ready || job.progress().restored_from_cache);
            while job.progress().state != SacdIndexState::Ready {
                job.advance_unsaved(1024).unwrap();
            }
        }

        fn exact(&self, track: usize) -> SacdDsfReader {
            let (resolved, file) = self.catalog.open_verified_sacd_image(&self.locators[track]).unwrap();
            self.manager().open_complete(resolved, &file, SacdIndexCancellation::default())
                .unwrap().expect("complete index").into_dsf_reader(file).unwrap()
        }
    }

    fn read_range(reader: &mut SacdDsfReader, offset: u64, length: usize, block: usize) -> Vec<u8> {
        let mut out = vec![0; length.min((reader.size().saturating_sub(offset)) as usize)];
        let mut done = 0;
        while done < out.len() {
            let end = out.len().min(done + block);
            let count = reader.read_at(offset + done as u64, &mut out[done..end]).unwrap();
            assert!(count > 0);
            done += count;
        }
        out
    }

    /// Provisional readers give the bytes of the exact ones: in sequence, at random offsets
    /// and when a middle track is the first thing opened.
    fn assert_provisional_matches_exact(iso: &std::path::Path, min_gap: Option<u64>) {
        let disc = Disc2::new(iso);
        let count = disc.locators.len();
        let middle = count / 2;
        let size = {
            let reader = disc.provisional(middle, true, min_gap);
            reader.size()
        };
        let mut opened_at_middle = disc.provisional(middle, true, min_gap);
        let middle_start = read_range(&mut opened_at_middle, size / 2, 200_000, 64 * 1024);
        let mut whole: Vec<Vec<u8>> = Vec::new();
        for track in 0..count {
            let mut reader = disc.provisional(track, false, min_gap);
            assert!(reader.is_provisional());
            let length = reader.size() as usize;
            whole.push(read_range(&mut reader, 0, length, 64 * 1024));
        }
        let mut seeks = Vec::new();
        let mut random = 0x9e37_79b9_u64;
        for turn in 0..40 {
            random = random.wrapping_mul(6364136223846793005).wrapping_add(1);
            let track = (random >> 40) as usize % count;
            let offset = (random >> 8) % whole[track].len() as u64;
            let mut reader = disc.provisional(track, false, min_gap);
            let first = read_range(&mut reader, offset, 100_000, 64 * 1024);
            // The same reader again, backwards: a new search.
            let back = read_range(&mut reader, offset / 2, 5000 + turn, 4096);
            seeks.push((track, offset, first, back));
        }
        disc.index();
        for track in 0..count {
            let mut reader = disc.exact(track);
            assert!(!reader.is_provisional());
            let length = reader.size() as usize;
            assert_eq!(length, whole[track].len(), "track {track}");
            assert!(read_range(&mut reader, 0, length, 64 * 1024) == whole[track], "track {track} differs");
        }
        let at = (size / 2) as usize;
        assert!(middle_start == whole[middle][at..at + middle_start.len()], "middle track opened first");
        for (track, offset, first, back) in seeks {
            let at = offset as usize;
            assert!(first == whole[track][at..at + first.len()], "track {track} at {offset}");
            let at = at / 2;
            assert!(back == whole[track][at..at + back.len()], "track {track} back to {at}");
        }
    }

    #[test]
    fn provisional_reading_matches_the_exact_one() {
        let temp = TestDir::new();
        let iso = temp.0.join("fixture.iso");
        fs::write(&iso, SYNTHETIC_ISO).unwrap();
        assert_provisional_matches_exact(&iso, Some(0));
    }

    /// The same on larger images from scarletbook-synth, with the library's own gap.
    #[test]
    #[ignore = "needs SONANTE_SACD_TEST_ISOS, a colon-separated list of images"]
    fn provisional_reading_matches_the_exact_one_on_large_images() {
        for iso in std::env::var("SONANTE_SACD_TEST_ISOS").expect("SONANTE_SACD_TEST_ISOS").split(':') {
            assert_provisional_matches_exact(std::path::Path::new(iso), None);
            assert_chain_loses_only_the_last_block(std::path::Path::new(iso));
        }
    }

    /// Both ways of reading the images of a COPY of a real catalog: the same bytes in up to
    /// four tracks of each, and the time to the first block with the image out of the page
    /// cache. Reads the images only; prints no name and no path.
    #[test]
    #[ignore = "needs SONANTE_SACD_REAL_CATALOG, a copy of a catalog"]
    fn real_images_give_the_same_bytes_both_ways() {
        use std::{os::fd::AsRawFd, time::Instant};
        // FNV-1a, only to name what was compared.
        let digest = |bytes: &[u8]| bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
        let database = PathBuf::from(std::env::var("SONANTE_SACD_REAL_CATALOG").expect("SONANTE_SACD_REAL_CATALOG"));
        let catalog = Catalog::open(&database).unwrap();
        let mut albums = Vec::new();
        for source in catalog.sources().unwrap() {
            albums.extend(catalog.sacd_albums_for_source(source.id).unwrap().into_iter()
                .filter(|album| album.area_slot == SacdAreaSlot::Stereo && album.stereo_playable));
        }
        for (number, album) in albums.into_iter().take(2).enumerate() {
            let temp = TestDir::new();
            let manager = SacdIndexManager::new(temp.0.join("app-data")).unwrap();
            let count = album.tracks.len();
            let mut chosen = vec![count / 2, 0, count / 4, count - 1, count * 3 / 4];
            chosen.dedup();
            chosen.truncate(4.max(count.min(4)));
            let open = |track: usize| catalog.open_verified_sacd_image(&album.tracks[track].locator).unwrap();
            let drop_cache = || {
                let (_, file) = open(0);
                let file = file.try_clone_file().unwrap();
                // SAFETY: an open descriptor and plain numbers.
                unsafe { libc::posix_fadvise(file.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED) };
            };
            let first_block = |reader: &mut SacdDsfReader| {
                let mut out = vec![0; 64 * 1024];
                reader.read_at(0, &mut out).unwrap();
            };
            let whole = |reader: &mut SacdDsfReader| {
                let size = reader.size() as usize;
                read_range(reader, 0, size, 64 * 1024)
            };

            drop_cache();
            let started = Instant::now();
            let (track, file) = open(chosen[0]);
            let mut reader = SacdDsfReader::open_provisional(track, file, SacdIndexCancellation::default(), true, None)
                .unwrap().expect("provisional positions");
            first_block(&mut reader);
            eprintln!("disc {}: provisional first block in {:?}, {} bytes read", number + 1,
                started.elapsed(), reader.bytes_read_from_image());
            let quick: Vec<Vec<u8>> = chosen.iter().map(|&track| {
                let (resolved, file) = open(track);
                let mut reader = SacdDsfReader::open_provisional(resolved, file, SacdIndexCancellation::default(), false, None)
                    .unwrap().unwrap();
                whole(&mut reader)
            }).collect();

            drop_cache();
            let started = Instant::now();
            let (track, file) = open(chosen[0]);
            let mut job = manager.begin(track, &file, SacdIndexCancellation::default()).unwrap();
            while job.progress().state != SacdIndexState::Ready {
                job.advance_unsaved(4096).unwrap();
            }
            let mut reader = job.into_indexed_area().unwrap().into_dsf_reader(file).unwrap();
            first_block(&mut reader);
            eprintln!("disc {}: exact first block in {:?}", number + 1, started.elapsed());
            drop(reader);
            for (&track, quick) in chosen.iter().zip(&quick) {
                let (resolved, file) = open(track);
                let mut reader = manager.open_complete(resolved, &file, SacdIndexCancellation::default())
                    .unwrap().expect("complete index").into_dsf_reader(file).unwrap();
                let exact = whole(&mut reader);
                eprintln!("disc {} track {}: {} bytes, hash {:016x} {}", number + 1, track + 1, exact.len(),
                    digest(&exact), if exact == *quick { "same" } else { "DIFFERENT" });
                assert!(exact == *quick);
            }
        }
    }

    /// Per channel, what a DSF file says it holds.
    fn dsf_channels(file: &[u8]) -> [Vec<u8>; 2] {
        let samples = u64::from_le_bytes(file[64..72].try_into().unwrap());
        let bytes = (samples / 8) as usize;
        let mut channels = [Vec::new(), Vec::new()];
        for (index, block) in file[92..].chunks(4096).enumerate() {
            channels[index % 2].extend_from_slice(block);
        }
        for channel in &mut channels {
            channel.truncate(bytes);
        }
        channels
    }

    /// The engine plays whole blocks. Track after track, those give the disc's DSD with
    /// nothing missing and nothing twice, short only of the last incomplete block.
    fn assert_chain_loses_only_the_last_block(iso: &std::path::Path) -> usize {
        let disc = Disc2::new(iso);
        disc.index();
        let mut played = [Vec::new(), Vec::new()];
        let mut recorded = [Vec::new(), Vec::new()];
        let mut lost_before = 0;
        for track in 0..disc.locators.len() {
            let mut reader = disc.exact(track);
            let length = reader.size() as usize;
            let chained = dsf_channels(&read_range(&mut reader, 0, length, 64 * 1024));
            // The track's own audio, as a file of its range of positions holds it.
            let (resolved, _) = disc.catalog.open_verified_sacd_image(&disc.locators[track]).unwrap();
            let (first, end) = (resolved.start_frame, resolved.start_frame + resolved.duration_frames);
            let layout = reader.disc.output_layout(Slot::TwoChannel, first, end, Format::Dsf,
                &OutputOptions::default().with_tags(Tags::None)).unwrap();
            let mut alone = vec![0; layout.size() as usize];
            let mut done = 0;
            while done < alone.len() {
                done += layout.read_at(&mut reader.disc, done as u64, &mut alone[done..]).unwrap();
            }
            let alone = dsf_channels(&alone);
            lost_before += alone[0].len() % 4096;
            for channel in 0..2 {
                let whole = chained[channel].len() / 4096 * 4096;
                played[channel].extend_from_slice(&chained[channel][..whole]);
                recorded[channel].extend_from_slice(&alone[channel]);
            }
        }
        for channel in 0..2 {
            let missing = recorded[channel].len() - played[channel].len();
            assert!(missing < 4096, "{missing} bytes lost");
            assert!(played[channel][..] == recorded[channel][..played[channel].len()], "channel {channel}");
        }
        eprintln!("chain: {} bytes per channel lost at the end; {lost_before} without it",
            recorded[0].len() - played[0].len());
        recorded[0].len() - played[0].len()
    }

    #[test]
    fn a_network_share_may_come_back_with_another_device_number() {
        let temp = TestDir::new();
        let iso = temp.0.join("fixture.iso");
        fs::write(&iso, SYNTHETIC_ISO).unwrap();
        let disc = Disc2::new(&iso);
        disc.index();
        let saved: Vec<(PathBuf, Vec<u8>)> = fs::read_dir(disc.temp.0.join("app-data").join("sacd-index-v1")).unwrap()
            .map(|entry| entry.unwrap().path()).map(|path| { let bytes = fs::read(&path).unwrap(); (path, bytes) })
            .collect();
        assert!(!saved.is_empty());
        let connection = rusqlite::Connection::open(disc.temp.0.join("catalog.sqlite")).unwrap();
        let change = |column: &str| {
            // The same eight bytes, another number.
            connection.execute(&format!("UPDATE sacd_images SET {column} = ?1"), [99_u64.to_be_bytes().as_slice()]).unwrap();
        };
        let device: Vec<u8> = connection.query_row("SELECT device FROM sacd_images", [], |row| row.get(0)).unwrap();
        change("device");
        let locator = &disc.locators[0];

        // On a local disk nothing changed.
        assert!(disc.catalog.open_verified_sacd_image(locator).is_err());
        assert!(disc.catalog.verify_sacd_locator(locator).is_err());

        crate::scanner::TREAT_AS_NFS.set(true);
        disc.catalog.verify_sacd_locator(locator).unwrap();
        // The index saved under the old number still serves, untouched.
        let mut reader = disc.exact(0);
        let mut first = vec![0; 4096];
        assert!(reader.read_at(0, &mut first).unwrap() > 0);
        let mut quick = disc.provisional(0, false, Some(0));
        assert!(quick.read_at(0, &mut first).unwrap() > 0);
        for (path, bytes) in &saved {
            assert_eq!(&fs::read(path).unwrap(), bytes, "the saved index was rewritten");
        }
        // Only the device number is skipped.
        connection.execute("UPDATE sacd_images SET device = ?1", [device.as_slice()]).unwrap();
        change("inode");
        assert!(disc.catalog.open_verified_sacd_image(locator).is_err());
        crate::scanner::TREAT_AS_NFS.set(false);
    }

    #[test]
    fn a_gap_between_tracks_splits_the_chain() {
        let tracks = [(0, 100), (100, 250), (300, 400), (400, 450)];
        assert_eq!(run_bounds(&tracks, 0), (vec![0, 100, 250], 0));
        assert_eq!(run_bounds(&tracks, 1), (vec![0, 100, 250], 1));
        assert_eq!(run_bounds(&tracks, 2), (vec![300, 400, 450], 0));
        assert_eq!(run_bounds(&tracks, 3), (vec![300, 400, 450], 1));
        assert_eq!(run_bounds(&[(5, 9)], 0), (vec![5, 9], 0));
    }

    #[test]
    fn chained_tracks_lose_nothing_between_them() {
        let temp = TestDir::new();
        let iso = temp.0.join("fixture.iso");
        fs::write(&iso, SYNTHETIC_ISO).unwrap();
        assert_chain_loses_only_the_last_block(&iso);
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
