//! The Direct "bit-perfect" indication. It is shown only when every condition is
//! read now, for the track playing now: the engine, bit depth, rate and output format
//! were captured over USB on this architecture, and the DAC is on an xHCI controller
//! (docs/audio-digital-validation.md says what was measured and what is inferred). It never compares the current samples and
//! says nothing about the inside of the DAC. Anything missing means no badge.
//! A track of Plex, Jellyfin or Subsonic also needs the loopback bridge to have
//! witnessed its stream: the header the engine received, and no fault since.
use crate::{alsa_observation::Observation, audio::{CurrentMedia, VolumeBackend, VolumeStatus}, stream_witness::{self, Verdict}};
use serde::Serialize;
use std::{collections::VecDeque, fs, os::unix::fs::OpenOptionsExt, path::{Path, PathBuf}, sync::Mutex};

/// The engine the captures were made with, per architecture.
const ENGINES: [(&str, &str); 2] = [
    ("x86_64", "63b9906909ee2781860c2f8acbe29b527351a28d22bed89065ba942447efdacc"),
    ("aarch64", "4a9c83261d16d97823c37cf1dfc5fdac42137e77b18947d9dc410ec2db110c5a"),
];

/// The kernel drivers of an xHCI host controller, by exact name (drivers/usb/host,
/// Linux 6.18). Measured without loss: `xhci_hcd` on a PC and `xhci-hcd` on an
/// Orange Pi 5; the others are inferred. EHCI lost the first packets of the stream
/// in 20 of 40 starts (docs/INVESTIGACAO-PERDA-USB-ORANGE.md). EHCI, OHCI, UHCI,
/// dwc2, dwc_otg and any name not listed here get no badge.
const XHCI_DRIVERS: [&str; 7] = [
    "xhci_hcd", "xhci-pci-renesas", // PCI
    "xhci-hcd", "xhci-mtk", "tegra-xusb", "xhci-renesas-hcd", "xhci-histb", // platform
];

pub(crate) struct Captured {
    arch: &'static str,
    bits: u8,
    rate: u32,
    /// The ALSA format sent to the DAC. A row proves this format, not one DAC.
    output: &'static str,
    /// Capture folder, the evidence of this row.
    source: &'static str,
    /// The app turns the analyzer on while a visualizer is shown, so every row
    /// should come from a capture with it on.
    analyzer_on: bool,
}

const fn row(arch: &'static str, bits: u8, rate: u32, output: &'static str, source: &'static str, analyzer_on: bool) -> Captured {
    Captured { arch, bits, rate, output, source, analyzer_on }
}

/// The only list of covered combinations: stereo FLAC, for local files and for the
/// three servers. Each row says the output format of its capture. Add a row only with
/// an approved capture.
const CAPTURED: &[Captured] = &[
    row("x86_64", 16, 44_100, "S32_LE", "pc-Velvet-20261222-233704/16-44100", true),
    row("x86_64", 16, 48_000, "S32_LE", "pc-Velvet-20261222-233704/16-48000", true),
    row("x86_64", 24, 44_100, "S32_LE", "pc-Velvet-20261222-233704/24-44100", true),
    row("x86_64", 24, 48_000, "S32_LE", "pc-Velvet-20261222-233704/24-48000", true),
    row("x86_64", 24, 88_200, "S32_LE", "pc-Velvet-20261222-233704/24-88200", true),
    row("x86_64", 24, 96_000, "S32_LE", "pc-Velvet-20261222-233704/24-96000", true),
    row("x86_64", 24, 176_400, "S32_LE", "pc-Velvet-20261222-233704/24-176400", true),
    row("x86_64", 24, 192_000, "S32_LE", "pc-Velvet-20261222-233704/24-192000", true),
    row("x86_64", 16, 44_100, "S24_3LE", "sk02-captura-20261228-153606/16-44100", true),
    row("x86_64", 16, 48_000, "S24_3LE", "sk02-captura-20261228-153606/16-48000", true),
    row("x86_64", 24, 44_100, "S24_3LE", "sk02-captura-20261228-153606/24-44100", true),
    row("x86_64", 24, 48_000, "S24_3LE", "sk02-captura-20261228-153606/24-48000", true),
    row("x86_64", 24, 88_200, "S24_3LE", "sk02-captura-20261228-153606/24-88200", true),
    row("x86_64", 24, 96_000, "S24_3LE", "sk02-captura-20261228-153606/24-96000", true),
    row("x86_64", 24, 176_400, "S24_3LE", "sk02-captura-20261228-153606/24-176400", true),
    row("x86_64", 24, 192_000, "S24_3LE", "sk02-captura-20261228-153606/24-192000", true),
    row("aarch64", 16, 44_100, "S32_LE", "orange-E70-20261223-090621/16-44100", true),
    row("aarch64", 16, 48_000, "S32_LE", "orange-E70-20261223-090621/16-48000", true),
    row("aarch64", 24, 44_100, "S32_LE", "orange-E70-20261223-090621/24-44100", true),
    row("aarch64", 24, 48_000, "S32_LE", "orange-E70-20261223-090621/24-48000", true),
    row("aarch64", 24, 88_200, "S32_LE", "orange-E70-20261223-090621/24-88200", true),
    row("aarch64", 24, 96_000, "S32_LE", "orange-E70-20261223-090621/24-96000", true),
    row("aarch64", 24, 176_400, "S32_LE", "orange-E70-20261223-090621/24-176400", true),
    row("aarch64", 24, 192_000, "S32_LE", "orange-E70-20261223-090621/24-192000", true),
];

/// What was also captured from a server: the same bridge and engine, fed over HTTP,
/// only the formats of the test tracks. It adds no combination; a server track in one
/// of these cites this capture, any other cites the local one (inference).
const CAPTURED_HTTP: &[Captured] = &[
    row("x86_64", 16, 44_100, "S32_LE", "pc-jellyfin-K17-20261226-223624/16-44100", false),
    row("x86_64", 24, 96_000, "S32_LE", "pc-jellyfin-K17-20261226-223624/24-96000", false),
    row("x86_64", 24, 192_000, "S32_LE", "pc-jellyfin-K17-20261226-223835/24-192000", false),
    row("aarch64", 16, 44_100, "S32_LE", "orange-jellyfin-E70-20261226-224603/16-44100", false),
    row("aarch64", 24, 96_000, "S32_LE", "orange-jellyfin-E70-20261226-224603/24-96000", false),
    row("aarch64", 24, 192_000, "S32_LE", "orange-jellyfin-E70-20261226-224603/24-192000", false),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reason {
    NotPlaying, NotDirect, EngineUnverified, OutputUnobserved, NotUsb, UsbControllerUnreadable,
    UsbControllerNotXhci, EngineStateUnavailable,
    TrackChanged, NotALocalFile, SourceNotRead, NotFlac, NotStereo, BitDepth, SourceFormatDiffers,
    RateDiffers, ChannelsDiffer, OutputNotProven, VolumeNotUnity, ReplayGain, Crossfade, MixRamp,
    NotCaptured, StreamUnproven, StreamDisturbed,
}

/// What the header of the file the engine is playing says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Source { pub flac: bool, pub bits: u8, pub rate: u32, pub channels: u8 }

/// One reading of the owned engine: `status`, `replay_gain_status`, `currentsong`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct EngineState {
    playing: bool,
    failed: bool,
    position: Option<usize>,
    song_id: Option<u32>,
    next_id: Option<u32>,
    audio: String,
    volume: Option<u8>,
    file: String,
    ranged: bool,
    replay_gain_off: bool,
    crossfade_off: bool,
    mixramp_off: bool,
}

pub(crate) fn parse_state(lines: &[String]) -> Option<EngineState> {
    // A repeated field means the reply cannot be trusted.
    let value = |key: &str| -> Option<Option<&str>> {
        let mut found = lines.iter().filter_map(|line| line.split_once(": ")).filter(|(k, _)| *k == key);
        let first = found.next().map(|(_, v)| v);
        found.next().is_none().then_some(first)
    };
    let number = |key: &str| -> Option<Option<u32>> {
        match value(key)? { Some(text) => text.parse().ok().map(Some), None => Some(None) }
    };
    let state = value("state")??;
    // MPD 0.24 omits xfade and mixrampdelay when they are not positive; absence
    // only counts in a complete status reply.
    let complete = ["playlist", "playlistlength", "repeat", "random", "single", "consume", "mixrampdb"]
        .iter().all(|key| matches!(value(key), Some(Some(_))));
    let off = |key: &str| complete && match value(key) {
        Some(None) => true,
        Some(Some(text)) => text == "nan" || text.parse::<f64>().is_ok_and(|n| n <= 0.0),
        None => false,
    };
    Some(EngineState {
        playing: state == "play",
        failed: value("error")?.is_some(),
        position: number("song")?.map(|n| n as usize),
        song_id: number("songid")?,
        next_id: number("nextsongid")?,
        audio: value("audio")?.unwrap_or_default().to_owned(),
        volume: number("volume")?.and_then(|n| u8::try_from(n).ok()),
        file: value("file")?.unwrap_or_default().to_owned(),
        ranged: value("Range")?.is_some(),
        replay_gain_off: value("replay_gain_mode")? == Some("off"),
        crossfade_off: off("xfade"),
        mixramp_off: off("mixrampdelay"),
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Badge {
    /// What it was computed for: the interface drops it when any of these differ.
    pub media: CurrentMedia,
    pub audio_format: String,
    pub bits: u8,
    pub rate: u32,
    pub channels: u8,
    pub output_format: String,
    pub device_model: String,
    pub usb_controller: String,
    pub engine_sha256: String,
    pub capture: &'static str,
    pub capture_with_analyzer: bool,
}

/// Everything holds except the USB controller: another port may bring the badge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct PortNotice {
    /// What it was computed for, as in `Badge`.
    pub media: CurrentMedia,
    pub audio_format: String,
    pub rate: u32,
    pub output_format: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Outcome { Badge(Badge), OtherPort(PortNotice) }

pub(crate) struct Inputs<'a> {
    pub arch: &'a str,
    pub playing: bool,
    pub direct: bool,
    pub engine_sha: Option<&'a str>,
    pub output: Option<&'a Observation>,
    pub media: Option<&'a CurrentMedia>,
    pub audio_format: &'a str,
    pub volume: &'a VolumeStatus,
    pub state: Option<&'a EngineState>,
    pub source: Option<&'a Source>,
    /// What the bridge saw of the stream `state.file` names, for a server track.
    pub stream: Verdict,
}

/// The controller is judged last, so a controller reason means that nothing else is missing.
pub(crate) fn evaluate(input: &Inputs) -> Result<Badge, Reason> {
    use Reason::*;
    let require = |ok: bool, reason: Reason| if ok { Ok(()) } else { Err(reason) };
    require(input.playing, NotPlaying)?;
    require(input.direct, NotDirect)?;
    let sha = input.engine_sha.ok_or(EngineUnverified)?;
    require(ENGINES.contains(&(input.arch, sha)), EngineUnverified)?;
    let Some(Observation::Observed { format, rate, channels, usb_device, .. }) = input.output else {
        return Err(OutputUnobserved);
    };
    let device = usb_device.as_ref().ok_or(NotUsb)?;
    let state = input.state.ok_or(EngineStateUnavailable)?;
    require(state.playing && !state.failed, EngineStateUnavailable)?;
    let media = input.media.ok_or(TrackChanged)?;
    let (queue_index, served) = match media {
        CurrentMedia::Local { queue_index, .. } => (queue_index, false),
        CurrentMedia::Plex { queue_index, .. } | CurrentMedia::Jellyfin { queue_index, .. }
            | CurrentMedia::Navidrome { queue_index, .. } => (queue_index, true),
        CurrentMedia::Radio { .. } | CurrentMedia::Upnp { .. } => return Err(NotALocalFile),
    };
    require(state.position == Some(*queue_index) && state.audio == input.audio_format, TrackChanged)?;
    let streamed;
    let source = if served {
        // Only the bridge of this PC can say what arrived.
        require(!state.ranged && bridged(&state.file), StreamUnproven)?;
        streamed = match input.stream {
            Verdict::Sound(flac) => Source { flac: true, bits: flac.bits, rate: flac.rate, channels: flac.channels },
            Verdict::Faulty(_) => return Err(StreamDisturbed),
            Verdict::Unknown => return Err(StreamUnproven),
        };
        &streamed
    } else {
        require(!state.ranged && !state.file.is_empty() && !state.file.contains("://"), NotALocalFile)?;
        input.source.ok_or(SourceNotRead)?
    };
    require(source.flac, NotFlac)?;
    require(source.channels == 2, NotStereo)?;
    require(matches!(source.bits, 16 | 24), BitDepth)?;
    require(input.audio_format == format!("{}:{}:{}", source.rate, source.bits, source.channels), SourceFormatDiffers)?;
    require(*rate == source.rate, RateDiffers)?;
    require(*channels == u32::from(source.channels), ChannelsDiffer)?;
    let proven = |row: &&Captured| row.arch == input.arch && row.output == format.as_str();
    require(CAPTURED.iter().any(|row| proven(&row)), OutputNotProven)?;
    let volume = input.volume;
    require(volume.backend == VolumeBackend::DirectEquipment && volume.available && !volume.muted
        && volume.value == 100 && volume.direct_gain == Some(crate::direct_volume::Gain::Unity)
        && state.volume == Some(100), VolumeNotUnity)?;
    require(state.replay_gain_off, ReplayGain)?;
    require(state.crossfade_off, Crossfade)?;
    require(state.mixramp_off, MixRamp)?;
    // A server is covered in the same combinations as a local file, and cites its
    // capture over HTTP where there is one.
    let same = |row: &&Captured| proven(row) && row.bits == source.bits && row.rate == source.rate;
    let local = CAPTURED.iter().find(same).ok_or(NotCaptured)?;
    let captured = served.then(|| CAPTURED_HTTP.iter().find(same)).flatten().unwrap_or(local);
    let controller = device.controller().ok_or(UsbControllerUnreadable)?;
    require(XHCI_DRIVERS.contains(&controller), UsbControllerNotXhci)?;
    Ok(Badge {
        media: media.clone(), audio_format: input.audio_format.to_owned(), bits: source.bits,
        rate: source.rate, channels: source.channels, output_format: format.clone(),
        device_model: device.model().to_owned(), usb_controller: controller.to_owned(), engine_sha256: sha.to_owned(),
        capture: captured.source, capture_with_analyzer: captured.analyzer_on,
    })
}

fn bridged(file: &str) -> bool {
    file.starts_with("http://127.0.0.1:")
}

fn outcome(input: &Inputs, result: Result<Badge, Reason>) -> Option<Outcome> {
    match (result, input.output, input.media) {
        (Ok(badge), ..) => Some(Outcome::Badge(badge)),
        (Err(Reason::UsbControllerUnreadable | Reason::UsbControllerNotXhci),
            Some(Observation::Observed { format, rate, .. }), Some(media)) => Some(Outcome::OtherPort(PortNotice {
            media: media.clone(), audio_format: input.audio_format.to_owned(), rate: *rate, output_format: format.clone(),
        })),
        _ => None,
    }
}

// Header reads happen off the status path: a library on a network share may hang,
// and then there is simply no badge.
type Key = (u32, u32, PathBuf);
struct Cache { entries: VecDeque<(Key, Option<Source>)>, reading: bool }
static CACHE: Mutex<Cache> = Mutex::new(Cache { entries: VecDeque::new(), reading: false });
const CACHED: usize = 4;

fn read_source(path: &Path) -> Option<Source> {
    let mut file = fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(path).ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() { return None; }
    let info = crate::local_file_info::read_file_info(&mut file, metadata.len()).ok()?;
    Some(Source {
        flac: info.codec == "FLAC" && info.format == "FLAC",
        bits: info.bit_depth.unwrap_or(0),
        rate: info.sample_rate.unwrap_or(0),
        channels: info.channels,
    })
}

/// The cached header for this exact engine, queue entry and file, starting a read
/// when there is none. `None` while it is not known yet.
fn source_for(key: Key) -> Option<Source> {
    let mut cache = CACHE.lock().ok()?;
    if let Some((_, source)) = cache.entries.iter().find(|(known, _)| *known == key) {
        return source.clone();
    }
    if !cache.reading {
        cache.reading = true;
        let started = std::thread::Builder::new().name("bit-perfect-source".into()).spawn(move || {
            let source = read_source(&key.2);
            if let Ok(mut cache) = CACHE.lock() {
                cache.reading = false;
                cache.entries.push_back((key, source));
                while cache.entries.len() > CACHED { cache.entries.pop_front(); }
            }
        });
        if started.is_err() { cache.reading = false; }
    }
    None
}

fn known(pid: u32, song_id: u32) -> bool {
    CACHE.lock().is_ok_and(|cache| cache.entries.iter().any(|((p, s, _), _)| *p == pid && *s == song_id))
}

fn file_path(library: &Path, file: &str) -> Option<PathBuf> {
    (!file.is_empty() && !file.contains("://")).then(|| {
        if file.starts_with('/') { PathBuf::from(file) } else { library.join(file) }
    })
}

#[derive(Default)]
struct Log { engine: Option<u32>, reason: Option<Option<Reason>> }
static LOG: Mutex<Log> = Mutex::new(Log { engine: None, reason: None });

/// Lines to log: once per engine started in Direct, and only when the outcome changes.
/// Never carries a file name, path or title.
fn log_lines(log: &mut Log, pid: u32, direct: bool, sha: Option<&str>, result: &Result<Badge, Reason>) -> Vec<String> {
    let mut lines = Vec::new();
    if direct && log.engine != Some(pid) {
        log.engine = Some(pid);
        log.reason = None;
        lines.push(format!("[BitPerfect] Direct: arch={} engine={}", std::env::consts::ARCH,
            sha.map_or("unverified", |sha| &sha[..sha.len().min(8)])));
    }
    let reason = result.as_ref().err().copied();
    if log.reason != Some(reason) {
        log.reason = Some(reason);
        match result {
            Ok(badge) => lines.push(format!("[BitPerfect] shown: {}/{} {} capture={}", badge.bits, badge.rate, badge.output_format, badge.capture)),
            Err(reason) => lines.push(format!("[BitPerfect] not shown: {reason:?}")),
        }
    }
    lines
}

pub(crate) struct Request<'a> {
    pub pid: u32,
    pub direct: bool,
    pub socket: Option<&'a Path>,
    pub library: &'a Path,
    pub engine_sha: Option<String>,
    pub playing: bool,
    pub output: Option<&'a Observation>,
    pub media: Option<&'a CurrentMedia>,
    pub audio_format: &'a str,
    pub volume: &'a VolumeStatus,
}

pub(crate) fn sample(request: Request) -> Option<Outcome> {
    let observed = matches!(request.output, Some(Observation::Observed { .. }));
    // Query the engine only when the cheap conditions already hold.
    let query = |command: &str| request.socket.and_then(|socket|
        crate::signal_processing::query_lines(socket, request.pid, command).ok());
    let state = (request.playing && request.direct && observed && request.engine_sha.is_some())
        .then(|| query("command_list_begin\nstatus\nreplay_gain_status\ncurrentsong\ncommand_list_end"))
        .flatten().and_then(|lines| parse_state(&lines));
    let stream = state.as_ref().map_or(Verdict::Unknown, |state| {
        if !bridged(&state.file) { return Verdict::Unknown; }
        stream_witness::verdict(&state.file)
    });
    // Streams that are neither playing nor next are forgotten.
    if let Some(state) = state.as_ref().filter(|_| stream_witness::any()) {
        let next = state.next_id.and_then(|next| query(&format!("playlistid {next}")))
            .and_then(|lines| lines.iter().find_map(|line| line.strip_prefix("file: ").map(str::to_owned)));
        stream_witness::forget_all_but(&[state.file.as_str(), next.as_deref().unwrap_or("")]);
    }
    let source = state.as_ref().and_then(|state| {
        let path = file_path(request.library, &state.file)?;
        source_for((request.pid, state.song_id?, path))
    });
    // Read the next queue entry ahead, so a gapless change does not blink.
    if let (Some(_), Some(next)) = (&source, state.as_ref().and_then(|s| s.next_id)) {
        if !known(request.pid, next) {
            if let Some(path) = query(&format!("playlistid {next}")).and_then(|lines| {
                let file = lines.iter().find_map(|line| line.strip_prefix("file: "))?;
                file_path(request.library, file)
            }) {
                let _ = source_for((request.pid, next, path));
            }
        }
    }
    let inputs = Inputs {
        arch: std::env::consts::ARCH, playing: request.playing, direct: request.direct,
        engine_sha: request.engine_sha.as_deref(), output: request.output, media: request.media,
        audio_format: request.audio_format, volume: request.volume, state: state.as_ref(),
        source: source.as_ref(), stream,
    };
    let result = evaluate(&inputs);
    if let Ok(mut log) = LOG.lock() {
        for line in log_lines(&mut log, request.pid, request.direct, request.engine_sha.as_deref(), &result) {
            println!("{line}");
        }
    }
    outcome(&inputs, result)
}

#[cfg(test)]
#[path = "bit_perfect_tests.rs"]
mod tests;
