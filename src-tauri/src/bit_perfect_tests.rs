use super::*;
use crate::{alsa_observation::Reason as Unverified, direct_volume::Gain, stream_witness::{Fault, Flac}};

const X86: &str = ENGINES[0].1;
const ARM: &str = ENGINES[1].1;

fn lines(text: &str) -> Vec<String> {
    text.lines().map(str::to_owned).collect()
}

const STATUS: &str = "volume: 100\nrepeat: 0\nrandom: 0\nsingle: 0\nconsume: 0\nplaylist: 4\nplaylistlength: 2\nmixrampdb: 0\nstate: play\nsong: 0\nsongid: 7\nnextsong: 1\nnextsongid: 8\naudio: 44100:16:2\nreplay_gain_mode: off\nfile: Album/01.flac\nPos: 0\nId: 7";

struct Case {
    arch: &'static str,
    playing: bool,
    direct: bool,
    engine: Option<&'static str>,
    output: Observation,
    media: Option<CurrentMedia>,
    audio: &'static str,
    volume: VolumeStatus,
    state: Option<EngineState>,
    source: Option<Source>,
    stream: Verdict,
}

fn output(format: &str, rate: u32, channels: u32, usb: bool) -> Observation {
    output_on(format, rate, channels, usb, Some("xhci_hcd"))
}

fn output_on(format: &str, rate: u32, channels: u32, usb: bool, controller: Option<&str>) -> Observation {
    Observation::Observed {
        configured_endpoint: "hw:CARD=E70,DEV=0".into(), card: 4, device: 0, subdevice: 0,
        format: format.into(), rate, channels,
        usb_device: usb.then(|| crate::alsa_observation::UsbDeviceIdentity::synthetic("E70", controller)),
        kernel_release: None,
    }
}

fn good() -> Case {
    Case {
        arch: "x86_64", playing: true, direct: true, engine: Some(X86),
        output: output("S32_LE", 44_100, 2, true),
        media: Some(CurrentMedia::Local { uri: "Album/01.flac".into(), queue_index: 0 }),
        audio: "44100:16:2",
        volume: VolumeStatus { value: 100, muted: false, writable: false, available: true,
            direct_gain: Some(Gain::Unity), direct_token: None, shared_token: None,
            backend: VolumeBackend::DirectEquipment },
        state: parse_state(&lines(STATUS)),
        source: Some(Source { flac: true, bits: 16, rate: 44_100, channels: 2 }),
        stream: Verdict::Unknown,
    }
}

fn run(case: &Case) -> Result<Badge, Reason> {
    evaluate(&case.inputs())
}

impl Case {
    fn inputs(&self) -> Inputs<'_> {
        Inputs { arch: self.arch, playing: self.playing, direct: self.direct, engine_sha: self.engine,
            output: Some(&self.output), media: self.media.as_ref(), audio_format: self.audio,
            volume: &self.volume, state: self.state.as_ref(), source: self.source.as_ref(), stream: self.stream }
    }
}

/// One change to a case that shows the badge must remove it, for the stated reason.
fn refused(reason: Reason, change: impl FnOnce(&mut Case)) {
    let mut case = good();
    change(&mut case);
    assert_eq!(run(&case), Err(reason));
}

fn with_status(case: &mut Case, from: &str, to: &str) {
    assert!(STATUS.contains(from), "{from}");
    case.state = parse_state(&lines(&STATUS.replace(from, to)));
}

#[test]
fn every_condition_met_shows_the_badge_with_its_evidence() {
    let badge = run(&good()).unwrap();
    assert_eq!((badge.bits, badge.rate, badge.channels, badge.output_format.as_str()), (16, 44_100, 2, "S32_LE"));
    assert_eq!(badge.capture, "pc-Velvet-20261222-233704/16-44100");
    assert!(badge.capture_with_analyzer);
}

#[test]
fn route_engine_and_output_conditions() {
    refused(Reason::NotPlaying, |c| c.playing = false);
    refused(Reason::NotDirect, |c| c.direct = false);
    refused(Reason::EngineUnverified, |c| c.engine = None);
    refused(Reason::EngineUnverified, |c| c.engine = Some("46ea7b1eaa1969f377698155b041589e9475998a3859a4c96f7937565fda7841"));
    // The other architecture's proven hash is not this one's.
    refused(Reason::EngineUnverified, |c| c.engine = Some(ARM));
    refused(Reason::OutputUnobserved, |c| c.output = Observation::unverified(Unverified::Changed));
    refused(Reason::NotUsb, |c| c.output = output("S32_LE", 44_100, 2, false));
    refused(Reason::OutputNotProven, |c| c.output = output("S16_LE", 44_100, 2, true));
    refused(Reason::OutputNotProven, |c| c.output = output("S24_LE", 44_100, 2, true));
    refused(Reason::OutputNotProven, |c| c.output = output("S24_3BE", 44_100, 2, true));
    refused(Reason::RateDiffers, |c| c.output = output("S32_LE", 48_000, 2, true));
    refused(Reason::ChannelsDiffer, |c| c.output = output("S32_LE", 44_100, 8, true));
}

/// The same DAC and track, on each kind of host controller: one rule for both architectures.
#[test]
fn only_an_xhci_controller_shows_the_badge() {
    for (arch, engine) in [("x86_64", X86), ("aarch64", ARM)] {
        let on = |controller: Option<&str>| {
            let mut case = good();
            case.arch = arch;
            case.engine = Some(engine);
            case.output = output_on("S32_LE", 44_100, 2, true, controller);
            run(&case).map(|badge| badge.usb_controller)
        };
        for xhci in ["xhci_hcd", "xhci-pci-renesas", "xhci-hcd", "xhci-mtk", "tegra-xusb", "xhci-renesas-hcd", "xhci-histb"] {
            assert_eq!(on(Some(xhci)), Ok(xhci.into()), "{arch}");
        }
        for other in ["ehci-pci", "ehci-platform", "ehci_hcd", "ohci-pci", "ohci-platform", "ohci_hcd", "uhci_hcd",
            "dwc2", "dwc_otg", "dwc3", "vhci_hcd", "dummy_hcd", "musb-hdrc", "xhci-hcd-2", "XHCI_HCD", "xhci", "unknown", ""] {
            assert_eq!(on(Some(other)), Err(Reason::UsbControllerNotXhci), "{arch} {other}");
        }
        assert_eq!(on(None), Err(Reason::UsbControllerUnreadable), "{arch}");
    }
    // xHCI alone is not enough: an architecture without captures has no engine to accept.
    refused(Reason::EngineUnverified, |c| c.arch = "riscv64");
}

fn notice(case: &Case) -> Option<PortNotice> {
    let inputs = case.inputs();
    match outcome(&inputs, evaluate(&inputs)) { Some(Outcome::OtherPort(notice)) => Some(notice), _ => None }
}

#[test]
fn another_port_is_suggested_only_when_the_controller_is_all_that_is_missing() {
    for controller in [Some("ehci-platform"), Some("ohci-pci"), Some("uhci_hcd"), Some("dwc2"), Some("dwc_otg"), Some("other"), None] {
        let ehci = |change: &dyn Fn(&mut Case)| {
            let mut case = good();
            case.output = output_on("S32_LE", 44_100, 2, true, controller);
            change(&mut case);
            case
        };
        assert_eq!(notice(&ehci(&|_| {})), Some(PortNotice {
            media: CurrentMedia::Local { uri: "Album/01.flac".into(), queue_index: 0 },
            audio_format: "44100:16:2".into(), rate: 44_100, output_format: "S32_LE".into(),
        }), "{controller:?}");
        let others: [&dyn Fn(&mut Case); 13] = [
            &|c| c.playing = false,
            &|c| c.direct = false,
            &|c| c.engine = None,
            &|c| c.output = output_on("S16_LE", 44_100, 2, true, controller),
            &|c| c.output = output_on("S32_LE", 48_000, 2, true, controller),
            &|c| c.output = output_on("S32_LE", 44_100, 2, false, controller),
            &|c| c.volume.value = 99,
            &|c| c.volume.muted = true,
            &|c| c.source = None,
            &|c| c.source.as_mut().unwrap().flac = false,
            &|c| c.state = None,
            &|c| with_status(c, "replay_gain_mode: off", "replay_gain_mode: track"),
            &|c| with_status(c, "mixrampdb: 0", "mixrampdb: 0\nxfade: 2"),
        ];
        for (index, change) in others.iter().enumerate() { assert_eq!(notice(&ehci(change)), None, "{controller:?} {index}"); }
    }
    // A combination that was never captured: another port would not help.
    let mut case = good();
    case.audio = "96000:16:2";
    with_status(&mut case, "audio: 44100:16:2", "audio: 96000:16:2");
    case.source = Some(Source { flac: true, bits: 16, rate: 96_000, channels: 2 });
    case.output = output_on("S32_LE", 96_000, 2, true, Some("ehci-pci"));
    assert_eq!(run(&case), Err(Reason::NotCaptured));
    assert_eq!(notice(&case), None);
    // With the badge there is no notice.
    assert_eq!(notice(&good()), None);
}

/// The DAC moves to another port while the same track goes on: the next reading
/// has no badge, the log says why, and moving back restores it.
#[test]
fn moving_the_dac_to_another_port_while_playing_is_judged_again() {
    let mut log = Log::default();
    let mut case = good();
    case.arch = "aarch64";
    case.engine = Some(ARM);
    let mut read = |controller| {
        case.output = output_on("S32_LE", 44_100, 2, true, controller);
        let result = run(&case);
        let lines = log_lines(&mut log, 10, true, Some(ARM), &result);
        (result.is_ok(), lines.last().cloned().unwrap_or_default())
    };
    assert!(read(Some("xhci-hcd")).0);
    assert_eq!(read(Some("ehci-platform")), (false, "[BitPerfect] not shown: UsbControllerNotXhci".into()));
    assert_eq!(read(Some("ehci-platform")), (false, String::new()));
    assert_eq!(read(None), (false, "[BitPerfect] not shown: UsbControllerUnreadable".into()));
    assert!(read(Some("xhci-hcd")).0);
}

#[test]
fn source_conditions() {
    // ALAC, WAV, MP3: a header that was read and is not FLAC.
    refused(Reason::NotFlac, |c| c.source.as_mut().unwrap().flac = false);
    refused(Reason::SourceNotRead, |c| c.source = None);
    refused(Reason::NotStereo, |c| c.source.as_mut().unwrap().channels = 1);
    refused(Reason::BitDepth, |c| c.source.as_mut().unwrap().bits = 32);
    refused(Reason::SourceFormatDiffers, |c| c.source.as_mut().unwrap().bits = 24);
    // DSD never matches a PCM header.
    refused(Reason::SourceFormatDiffers, |c| { c.audio = "dsd64:2"; with_status(c, "audio: 44100:16:2", "audio: dsd64:2"); });
    // A server track never leans on the header of a file: without the bridge it is unproven.
    refused(Reason::StreamUnproven, |c| c.media = Some(CurrentMedia::Plex { server_id: "s".into(), part_key: "p".into(), queue_index: 0 }));
    refused(Reason::NotALocalFile, |c| c.media = Some(CurrentMedia::Radio { station_id: "r".into(), queue_index: 0 }));
    refused(Reason::NotALocalFile, |c| with_status(c, "file: Album/01.flac", "file: http://host/01.flac"));
    refused(Reason::NotALocalFile, |c| with_status(c, "Pos: 0", "Range: 0.000-10.000\nPos: 0"));
}

#[test]
fn a_rate_without_capture_has_no_badge_and_each_row_is_per_architecture() {
    let at = |arch: &'static str, engine, bits: u8, rate: u32, audio: &'static str| {
        let mut case = good();
        case.arch = arch;
        case.engine = Some(engine);
        case.audio = audio;
        let controller = if arch == "aarch64" { "xhci-hcd" } else { "xhci_hcd" };
        case.output = output_on("S32_LE", rate, 2, true, Some(controller));
        case.source = Some(Source { flac: true, bits, rate, channels: 2 });
        with_status(&mut case, "audio: 44100:16:2", &format!("audio: {audio}"));
        run(&case).map(|badge| (badge.capture, badge.capture_with_analyzer))
    };
    assert_eq!(at("x86_64", X86, 24, 352_800, "352800:24:2"), Err(Reason::NotCaptured));
    assert_eq!(at("x86_64", X86, 16, 96_000, "96000:16:2"), Err(Reason::NotCaptured));
    assert_eq!(at("aarch64", ARM, 24, 352_800, "352800:24:2"), Err(Reason::NotCaptured));
    assert_eq!(at("aarch64", ARM, 16, 96_000, "96000:16:2"), Err(Reason::NotCaptured));
    assert_eq!(at("aarch64", ARM, 16, 48_000, "48000:16:2"), Ok(("orange-E70-20261223-090621/16-48000", true)));
    assert_eq!(at("aarch64", ARM, 16, 44_100, "44100:16:2"), Ok(("orange-E70-20261223-090621/16-44100", true)));
    assert_eq!(at("aarch64", ARM, 24, 192_000, "192000:24:2"), Ok(("orange-E70-20261223-090621/24-192000", true)));
}

/// The ARM64 candidate for the badge carries the published engines, not the homologation ones.
#[test]
fn only_the_published_engines_are_proven() {
    let binary = |text: &str, name: &str| serde_json::from_str::<serde_json::Value>(text).unwrap()["binaries"][name].as_str().unwrap().to_owned();
    let published = include_str!("../../packaging/distribution-0.9.7/aarch64.runtime.json");
    assert!(ENGINES.contains(&("aarch64", binary(published, "mpd-direct").as_str())));
    let digest = <sha2::Sha256 as sha2::Digest>::digest(published.as_bytes());
    assert_eq!(format!("{digest:x}"), "e3d8b23445256df6e46706987b62a25627f77f71faeb1b354bb4b729ecc2f3e0");
    let homologation = binary(include_str!("../../packaging/aarch64-homologation-runtimes.json"), "mpd-direct");
    assert!(homologation.starts_with("aaaedd31"));
    assert!(!ENGINES.iter().any(|(_, sha)| *sha == homologation));
}

fn measured(arch: &str) -> &'static str { if arch == "aarch64" { "xhci-hcd" } else { "xhci_hcd" } }

#[test]
fn every_listed_row_names_an_approved_capture_in_the_validation_record() {
    let record = include_str!("../../docs/audio-digital-validation.md");
    for row in CAPTURED.iter().chain(CAPTURED_HTTP) {
        let line = record.lines().find(|line| line.starts_with(&format!("| {} |", row.source))).expect(row.source);
        assert!(line.contains(&format!("| {} |", row.arch)) && line.ends_with("| approved |"), "{line}");
        assert!(line.contains(&format!("{} {} |", row.output, row.rate)), "{line}");
        // The captures from a server did not record the analyzer, and do not claim it.
        let analyzer = if CAPTURED_HTTP.iter().any(|http| http.source == row.source) { "| não registrado |" }
            else if row.analyzer_on { "| ligado |" } else { "| desligado |" };
        assert!(line.contains(analyzer) && !(analyzer == "| não registrado |" && row.analyzer_on), "{line}");
        // The capture itself ran on the xHCI controller measured on that architecture.
        let controller = measured(row.arch);
        assert!(XHCI_DRIVERS.contains(&controller));
        assert!(line.contains(&format!("| {controller} |")), "{line}");
    }
}

#[test]
fn volume_mute_and_processing_conditions() {
    refused(Reason::VolumeNotUnity, |c| { c.volume.muted = true; c.volume.value = 0; c.volume.direct_gain = Some(Gain::Muted); });
    refused(Reason::VolumeNotUnity, |c| c.volume.value = 99);
    refused(Reason::VolumeNotUnity, |c| c.volume.direct_gain = Some(Gain::Pending));
    refused(Reason::VolumeNotUnity, |c| c.volume.direct_gain = Some(Gain::Changed));
    refused(Reason::VolumeNotUnity, |c| c.volume.direct_gain = None);
    refused(Reason::VolumeNotUnity, |c| c.volume.available = false);
    refused(Reason::VolumeNotUnity, |c| c.volume.backend = VolumeBackend::MpdSoftware);
    refused(Reason::VolumeNotUnity, |c| with_status(c, "volume: 100", "volume: 99"));
    refused(Reason::ReplayGain, |c| with_status(c, "replay_gain_mode: off", "replay_gain_mode: track"));
    refused(Reason::Crossfade, |c| with_status(c, "mixrampdb: 0", "mixrampdb: 0\nxfade: 2"));
    refused(Reason::MixRamp, |c| with_status(c, "mixrampdb: 0", "mixrampdb: 0\nmixrampdelay: 0.5"));
    // An incomplete status proves nothing by omission.
    refused(Reason::Crossfade, |c| with_status(c, "playlistlength: 2\n", ""));
}

#[test]
fn evidence_of_another_track_is_never_used() {
    refused(Reason::TrackChanged, |c| with_status(c, "song: 0\n", "song: 1\n"));
    refused(Reason::TrackChanged, |c| with_status(c, "audio: 44100:16:2", "audio: 48000:16:2"));
    refused(Reason::TrackChanged, |c| c.media = None);
    refused(Reason::EngineStateUnavailable, |c| c.state = None);
    refused(Reason::EngineStateUnavailable, |c| with_status(c, "state: play", "state: pause"));
    refused(Reason::EngineStateUnavailable, |c| with_status(c, "state: play", "state: play\nerror: failed"));
    // A repeated field makes the whole reply unusable.
    assert_eq!(parse_state(&lines(&format!("{STATUS}\nsongid: 9"))), None);
}

#[test]
fn the_header_is_read_from_the_playing_file_and_cached_per_engine_entry() {
    let directory = std::env::temp_dir().join(format!("sonante-bitperfect-{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("track.flac");
    fs::write(&path, crate::local_file_info::tests::fixture(96_000, 24, 2, 100)).unwrap();
    let wait = |key: Key| {
        for _ in 0..200 {
            if let Some(source) = source_for(key.clone()) { return Some(source); }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        None
    };
    let expected = Source { flac: true, bits: 24, rate: 96_000, channels: 2 };
    assert_eq!(wait((1, 1, path.clone())), Some(expected.clone()));
    assert!(known(1, 1) && !known(1, 2) && !known(2, 1));
    // Another queue entry or engine reads again instead of reusing it.
    fs::write(&path, b"RIFFnot-flac").unwrap();
    assert_ne!(wait((1, 2, path.clone())), Some(expected.clone()));
    assert_eq!(wait((1, 1, path.clone())), Some(expected));
    assert_eq!(wait((1, 3, directory.clone())), None);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn log_lines_appear_once_and_carry_no_names() {
    let mut log = Log::default();
    let shown = run(&good());
    let first = log_lines(&mut log, 10, true, Some(X86), &shown);
    assert_eq!(first.len(), 2);
    assert!(first[0].starts_with("[BitPerfect] Direct: ") && first[0].ends_with("engine=63b99069"));
    assert!(log_lines(&mut log, 10, true, Some(X86), &shown).is_empty());
    assert_eq!(log_lines(&mut log, 10, true, Some(X86), &Err(Reason::VolumeNotUnity)), ["[BitPerfect] not shown: VolumeNotUnity"]);
    assert!(log_lines(&mut log, 10, true, Some(X86), &Err(Reason::VolumeNotUnity)).is_empty());
    // A new engine in Direct is announced again.
    assert_eq!(log_lines(&mut log, 11, true, None, &Err(Reason::EngineUnverified)).len(), 2);
    for line in first {
        assert!(!line.contains("01.flac") && !line.contains("Album"), "{line}");
    }
}

/// Literal reply of the distributed x86_64 engine to the query `sample` sends
/// (ALSA file over null, two queued FLAC tracks).
#[test]
fn the_distributed_engine_reply_is_understood() {
    let reply = "volume: 100\nrepeat: 0\nrandom: 0\nsingle: 0\nconsume: 0\npartition: default\nplaylist: 3\nplaylistlength: 2\nmixrampdb: 0\nstate: play\nlastloadedplaylist: \nsong: 0\nsongid: 1\ntime: 1:10\nelapsed: 0.978\nbitrate: 859\nduration: 10.000\naudio: 44100:16:2\nnextsong: 1\nnextsongid: 2\nreplay_gain_mode: off\nfile: track1.flac\nLast-Modified: 2026-12-23T02:56:30Z\nAdded: 2026-12-23T02:56:30Z\nFormat: 44100:16:2\nTime: 10\nduration: 10.000\nPos: 0\nId: 1";
    let state = parse_state(&lines(reply)).unwrap();
    assert!(state.playing && !state.failed && !state.ranged);
    assert!(state.replay_gain_off && state.crossfade_off && state.mixramp_off);
    assert_eq!((state.position, state.song_id, state.next_id), (Some(0), Some(1), Some(2)));
    assert_eq!((state.audio.as_str(), state.volume, state.file.as_str()), ("44100:16:2", Some(100), "track1.flac"));
}

/// The whole sampling path against a synthetic engine on a real socket: query,
/// header read off the status path, and the next entry read ahead for gapless.
#[test]
fn sampling_shows_the_badge_after_the_header_is_read_and_reads_the_next_entry() {
    use std::io::{BufRead, BufReader, Write};
    let directory = std::env::temp_dir().join(format!("sonante-bitperfect-sample-{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    for name in ["a.flac", "b.flac"] {
        fs::write(directory.join(name), crate::local_file_info::tests::fixture(44_100, 16, 2, 100)).unwrap();
    }
    let socket = directory.join("s");
    let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let _ = stream.write_all(b"OK MPD 0.24.0\n");
            let mut request = String::new();
            let _ = reader.read_line(&mut request);
            let reply = if request.starts_with("playlistid 908") {
                "file: b.flac\nPos: 1\nId: 908".to_owned()
            } else {
                while !request.ends_with("command_list_end\n") {
                    if reader.read_line(&mut request).unwrap_or(0) == 0 { break; }
                }
                STATUS.replace("songid: 7", "songid: 907").replace("nextsongid: 8", "nextsongid: 908")
                    .replace("Album/01.flac", "a.flac")
            };
            let _ = stream.write_all(format!("{reply}\nOK\n").as_bytes());
        }
    });
    let mut case = good();
    let controller = measured(std::env::consts::ARCH);
    case.output = output_on("S32_LE", 44_100, 2, true, Some(controller));
    let media = CurrentMedia::Local { uri: "a.flac".into(), queue_index: 0 };
    let sample_once = || sample(Request {
        pid: std::process::id(), direct: true, socket: Some(&socket), library: &directory,
        engine_sha: Some(ENGINES.iter().find(|(arch, _)| *arch == std::env::consts::ARCH).unwrap().1.to_owned()),
        playing: true, output: Some(&case.output), media: Some(&media), audio_format: "44100:16:2", volume: &case.volume,
    });
    let mut badge = None;
    for _ in 0..200 {
        badge = match sample_once() { Some(Outcome::Badge(badge)) => Some(badge), _ => None };
        if badge.is_some() && known(std::process::id(), 908) { break; }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(badge.map(|b| (b.bits, b.rate)), Some((16, 44_100)));
    assert!(known(std::process::id(), 908), "the next entry was not read ahead");
    fs::remove_dir_all(directory).unwrap();
}

const BRIDGED: &str = "http://127.0.0.1:41000/nav/secret/616263";

/// A server track through the bridge, with everything else in order.
fn served(arch: &'static str, bits: u8, rate: u32) -> Case {
    let mut case = good();
    case.arch = arch;
    case.engine = Some(if arch == "aarch64" { ARM } else { X86 });
    case.output = output_on("S32_LE", rate, 2, true, Some(measured(arch)));
    case.media = Some(CurrentMedia::Jellyfin { connection_id: "c".into(), song_id: "s".into(), queue_index: 0 });
    case.audio = Box::leak(format!("{rate}:{bits}:2").into_boxed_str());
    case.state = parse_state(&lines(&STATUS.replace("Album/01.flac", BRIDGED)
        .replace("audio: 44100:16:2", &format!("audio: {}", case.audio))));
    case.source = None;
    case.stream = Verdict::Sound(Flac { bits, rate, channels: 2 });
    case
}

#[test]
fn a_server_track_is_covered_at_the_formats_proven_with_a_local_file() {
    for (arch, pc) in [("x86_64", "pc-"), ("aarch64", "orange-")] {
        for (bits, rate) in [(16, 44_100), (16, 48_000), (24, 44_100), (24, 48_000), (24, 88_200), (24, 96_000),
            (24, 176_400), (24, 192_000)] {
            let badge = run(&served(arch, bits, rate)).unwrap();
            // The capture over HTTP is cited where there is one, the local one elsewhere.
            let over_http = matches!((bits, rate), (16, 44_100) | (24, 96_000) | (24, 192_000));
            assert_eq!(badge.capture.contains("jellyfin"), over_http, "{arch} {}", badge.capture);
            assert!(badge.capture.starts_with(pc) && badge.capture.ends_with(&format!("/{bits}-{rate}")), "{}", badge.capture);
        }
        for (bits, rate) in [(24, 352_800), (16, 96_000), (16, 88_200), (24, 32_000)] {
            assert_eq!(run(&served(arch, bits, rate)), Err(Reason::NotCaptured), "{arch} {bits}/{rate}");
        }
    }
    for media in [CurrentMedia::Plex { server_id: "s".into(), part_key: "/p.flac".into(), queue_index: 0 },
        CurrentMedia::Navidrome { connection_id: "c".into(), song_id: "s".into(), queue_index: 0 }] {
        let mut case = served("x86_64", 24, 88_200);
        case.media = Some(media);
        assert!(run(&case).is_ok());
    }
}

#[test]
fn server_captures_add_no_combination() {
    for http in CAPTURED_HTTP {
        assert_eq!(http.output, "S32_LE", "{}", http.source);
        assert!(CAPTURED.iter().any(|row| (row.arch, row.bits, row.rate, row.output)
            == (http.arch, http.bits, http.rate, http.output)), "{}", http.source);
    }
}

const FORMATS: [(u8, u32); 8] = [(16, 44_100), (16, 48_000), (24, 44_100), (24, 48_000), (24, 88_200), (24, 96_000),
    (24, 176_400), (24, 192_000)];

/// S24_3LE is proven on x86_64 only, for the eight formats of the SK02 capture, for a local
/// file and (by inference) for a server track. S16_LE and S24_LE are proven nowhere.
#[test]
fn s24_3le_is_proven_on_x86_64_only_and_s32_is_unchanged() {
    for (bits, rate) in FORMATS {
        for server in [false, true] {
            let play = |arch: &'static str, format: &str, output_rate: u32| {
                let mut case = served(arch, bits, rate);
                if !server {
                    case.media = Some(CurrentMedia::Local { uri: "Album/01.flac".into(), queue_index: 0 });
                    case.state = parse_state(&lines(&STATUS.replace("audio: 44100:16:2", &format!("audio: {}", case.audio))));
                    case.source = Some(Source { flac: true, bits, rate, channels: 2 });
                    case.stream = Verdict::Unknown;
                }
                case.output = output_on(format, output_rate, 2, true, Some(measured(arch)));
                run(&case)
            };
            let badge = play("x86_64", "S24_3LE", rate).unwrap();
            assert_eq!(badge.output_format, "S24_3LE");
            assert_eq!(badge.capture, format!("sk02-captura-20261228-153606/{bits}-{rate}"));
            assert!(badge.capture_with_analyzer);
            assert_eq!(play("aarch64", "S24_3LE", rate), Err(Reason::OutputNotProven), "{bits}/{rate}");
            for arch in ["x86_64", "aarch64"] {
                for format in ["S16_LE", "S24_LE"] {
                    assert_eq!(play(arch, format, rate), Err(Reason::OutputNotProven), "{arch} {format} {bits}/{rate}");
                }
                assert!(!play(arch, "S32_LE", rate).unwrap().capture.starts_with("sk02"));
            }
            let other = if rate == 48_000 { 96_000 } else { 48_000 };
            assert_eq!(play("x86_64", "S24_3LE", other), Err(Reason::RateDiffers), "{bits}/{rate}");
        }
    }
    // A rate that nobody captured stays uncovered in this output too.
    let mut case = served("x86_64", 24, 352_800);
    case.output = output_on("S24_3LE", 352_800, 2, true, Some("xhci_hcd"));
    assert_eq!(run(&case), Err(Reason::NotCaptured));
}

#[test]
fn a_server_track_needs_the_witness_of_the_stream_the_engine_plays() {
    let case = |change: fn(&mut Case)| { let mut case = served("x86_64", 24, 96_000); change(&mut case); run(&case) };
    assert_eq!(case(|c| c.stream = Verdict::Unknown), Err(Reason::StreamUnproven));
    for fault in [Fault::Partial, Fault::Status, Fault::UnknownLength, Fault::LengthChanged, Fault::Stalled,
        Fault::Cut, Fault::Silence, Fault::NoEngineLog] {
        let mut broken = served("x86_64", 24, 96_000);
        broken.stream = Verdict::Faulty(fault);
        assert_eq!(run(&broken), Err(Reason::StreamDisturbed), "{fault:?}");
    }
    // The header disagrees with what the engine decodes.
    assert_eq!(case(|c| c.stream = Verdict::Sound(Flac { bits: 16, rate: 96_000, channels: 2 })), Err(Reason::SourceFormatDiffers));
    // A server address given to the engine directly has no witness to trust.
    assert_eq!(case(|c| c.state = parse_state(&lines(&STATUS.replace("Album/01.flac", "https://server.invalid/library/parts/1/file.flac")
        .replace("44100:16:2", "96000:24:2")))), Err(Reason::StreamUnproven));
    assert_eq!(case(|c| c.media = Some(CurrentMedia::Radio { station_id: "r".into(), queue_index: 0 })), Err(Reason::NotALocalFile));
    // The same checks as a local file still apply.
    assert_eq!(case(|c| c.volume.value = 99), Err(Reason::VolumeNotUnity));
    assert_eq!(case(|c| c.direct = false), Err(Reason::NotDirect));
    // And a local file never leans on a witness.
    let mut local = good();
    local.stream = Verdict::Sound(Flac { bits: 16, rate: 44_100, channels: 2 });
    local.source = None;
    assert_eq!(run(&local), Err(Reason::SourceNotRead));
}
