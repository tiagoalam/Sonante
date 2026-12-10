//! Opt-in digital integration: owned MPD, synthetic media, ALSA file/null only.
use super::*;
use crate::audio::AudioEngine;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

struct Owned(Child);

impl Owned {
    fn stop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
        }
        let _ = self.0.wait();
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        self.stop();
    }
}

fn wait(mut predicate: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(8);
    while !predicate() {
        assert!(Instant::now() < end, "owned MPD fixture deadline");
        thread::sleep(Duration::from_millis(10));
    }
}

fn assert_private_directory(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let metadata = fs::symlink_metadata(path).unwrap();
        assert!(
            metadata.file_type().is_dir(),
            "fixture path is not a directory"
        );
        assert_eq!(metadata.permissions().mode() & 0o777, 0o700);
    }
    #[cfg(not(unix))]
    {
        let metadata = fs::symlink_metadata(path).unwrap();
        assert!(
            metadata.file_type().is_dir(),
            "fixture path is not a directory"
        );
    }
}

fn direct_test_engine() -> PathBuf {
    let role = std::env::var("SONANTE_DIRECT_GAIN_QA_ENGINE_ID").unwrap_or("release".into());
    let (engine, expected) = match role.as_str() {
        "dev" => (
            PathBuf::from("/engine/mpd"),
            "46ea7b1eaa1969f377698155b041589e9475998a3859a4c96f7937565fda7841".to_owned(),
        ),
        "release" => (
            PathBuf::from("/usr/lib/sonante/runtimes/v1/mpd-direct"),
            "63b9906909ee2781860c2f8acbe29b527351a28d22bed89065ba942447efdacc".to_owned(),
        ),
        "experimental" => (
            PathBuf::from(
                std::env::var("SONANTE_DIRECT_GAIN_QA_ENGINE_PATH")
                    .expect("experimental engine path must be pinned explicitly"),
            ),
            std::env::var("SONANTE_DIRECT_GAIN_QA_ENGINE_SHA256")
                .expect("experimental engine SHA-256 must be pinned explicitly"),
        ),
        _ => panic!("unknown fixture role"),
    };
    assert!(
        engine.is_file(),
        "MPD fixture engine is missing: {}",
        engine.display()
    );

    use sha2::{Digest, Sha256};
    let actual = format!("{:x}", Sha256::digest(fs::read(&engine).unwrap()));
    assert_eq!(
        actual, expected,
        "MPD fixture engine SHA-256 did not match its pinned identity"
    );
    eprintln!(
        "Verified MPD fixture engine: role={role} path={} sha256={actual}",
        engine.display()
    );
    engine
}

fn pcm_media(bits: u16, rate: u32) -> (Vec<u8>, Vec<i64>) {
    assert!(matches!(bits, 16 | 24 | 32));
    let frame_count = 8827usize;
    let modulus = 1i64 << bits;
    let sign = modulus >> 1;
    let mut pcm = Vec::with_capacity(frame_count * 2 * usize::from(bits / 8));
    let mut samples = Vec::with_capacity(frame_count * 2);

    for index in 0..frame_count {
        for seed in [0x1357_9bdf_i64, 0x2468_ace1_i64] {
            let raw = (index as i64 * 0x1f12_3bb5 + seed) & (modulus - 1);
            let sample = if raw >= sign { raw - modulus } else { raw };
            samples.push(sample);
            let encoded = sample.to_le_bytes();
            pcm.extend_from_slice(&encoded[..usize::from(bits / 8)]);
        }
    }

    let channels = 2u16;
    let block = channels * (bits / 8);
    let mut wav = b"RIFF".to_vec();
    wav.extend_from_slice(&(36u32 + pcm.len() as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&(rate * u32::from(block)).to_le_bytes());
    wav.extend_from_slice(&block.to_le_bytes());
    wav.extend_from_slice(&bits.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    wav.extend_from_slice(&pcm);
    (wav, samples)
}

fn dsd_media() -> (Vec<u8>, Vec<u8>) {
    dsd_media_with_channel_bytes(8 * 4096)
}

fn dsd_media_with_channel_bytes(size: usize) -> (Vec<u8>, Vec<u8>) {
    assert!(
        size > 0 && size % 4096 == 0,
        "DSF channel size must use whole blocks"
    );
    let left: Vec<u8> = (0..size)
        .map(|i| ((i * 17 + i / 127 + 3) % 256) as u8)
        .collect();
    let right: Vec<u8> = (0..size)
        .map(|i| ((i * 29 + i / 113 + 101) % 256) as u8)
        .collect();
    let reference = left
        .iter()
        .zip(&right)
        .flat_map(|(a, b)| [*a, *b])
        .collect();
    let mut dsf = b"DSD ".to_vec();
    for n in [28, 92 + (size * 2) as u64, 0] {
        dsf.extend_from_slice(&n.to_le_bytes());
    }
    dsf.extend_from_slice(b"fmt ");
    dsf.extend_from_slice(&52u64.to_le_bytes());
    for n in [1u32, 0, 2, 2, 2822400, 8] {
        dsf.extend_from_slice(&n.to_le_bytes());
    }
    dsf.extend_from_slice(&((size * 8) as u64).to_le_bytes());
    for n in [4096u32, 0] {
        dsf.extend_from_slice(&n.to_le_bytes());
    }
    dsf.extend_from_slice(b"data");
    dsf.extend_from_slice(&(12 + (size * 2) as u64).to_le_bytes());
    for i in (0..size).step_by(4096) {
        dsf.extend_from_slice(&left[i..i + 4096]);
        dsf.extend_from_slice(&right[i..i + 4096]);
    }
    (dsf, reference)
}

fn capture_file(dir: &Path) -> Result<PathBuf, String> {
    let mut captures = fs::read_dir(dir)
        .map_err(|error| error.to_string())?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("capture-") && name.ends_with(".raw"))
        })
        .collect::<Vec<_>>();
    captures.sort();
    if captures.len() != 1 {
        return Err(format!(
            "expected one ALSA capture, found {}",
            captures.len()
        ));
    }
    Ok(captures.remove(0))
}

#[derive(Debug)]
struct CaptureFormat {
    rate: u32,
    channels: usize,
    bits: u16,
    format: String,
}

fn capture_format(path: &Path) -> Result<CaptureFormat, String> {
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .and_then(|value| value.strip_prefix("capture-"))
        .and_then(|value| value.strip_suffix(".raw"))
        .ok_or_else(|| "ALSA file plugin did not expand its capture metadata".to_string())?;
    let mut fields = name.splitn(4, '-');
    let rate = fields
        .next()
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| format!("invalid capture rate in {name}"))?;
    let channels = fields
        .next()
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| format!("invalid capture channel count in {name}"))?;
    let bits = fields
        .next()
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| format!("invalid capture bit depth in {name}"))?;
    let format = fields
        .next()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("invalid capture sample format in {name}"))?
        .to_string();
    Ok(CaptureFormat {
        rate,
        channels,
        bits,
        format,
    })
}

// Normalize integer containers to a signed 32-bit left-justified value.
// This compares samples independently of whether ALSA reports packed or padded
// 24-bit storage; byte equality alone would confuse those containers.
fn decode_pcm_capture(raw: &[u8], format: &str) -> Result<(Vec<i64>, usize), String> {
    let bytes_per_sample = match format {
        "S16_LE" => 2,
        "S24_3LE" => 3,
        "S24_LE" | "S32_LE" => 4,
        other => return Err(format!("unsupported captured PCM format {other}")),
    };
    if raw.len() % bytes_per_sample != 0 {
        return Err(format!(
            "capture length {} is not aligned to {bytes_per_sample}-byte samples",
            raw.len()
        ));
    }
    let mut samples = Vec::with_capacity(raw.len() / bytes_per_sample);
    for sample in raw.chunks_exact(bytes_per_sample) {
        let normalized = match format {
            "S16_LE" => i16::from_le_bytes([sample[0], sample[1]]) as i64 * 65536,
            "S24_3LE" => {
                let value = i32::from_le_bytes([sample[0], sample[1], sample[2], 0]);
                let signed = (value << 8) >> 8;
                i64::from(signed) * 256
            }
            "S24_LE" => {
                let value = i32::from_le_bytes(sample.try_into().unwrap());
                let signed = ((value & 0x00ff_ffff) << 8) >> 8;
                let pad = (value >> 24) as u8;
                if pad != 0 && pad != if signed < 0 { 0xff } else { 0 } {
                    return Err("S24_LE capture had invalid high-byte padding".into());
                }
                i64::from(signed) * 256
            }
            "S32_LE" => i64::from(i32::from_le_bytes(sample.try_into().unwrap())),
            _ => unreachable!(),
        };
        samples.push(normalized);
    }
    Ok((samples, bytes_per_sample))
}

#[derive(Debug)]
struct DopAnalysis {
    payload: Vec<u8>,
    content_frames: usize,
    captured_frames: usize,
    tail_bytes: usize,
    partial_frame_bytes: usize,
    first_tail_framing_error_frame: Option<usize>,
    first_tail_invalid_marker: Option<(usize, u8)>,
    tail_invalid_markers: usize,
    tail_channel_marker_mismatches: usize,
    tail_repeated_markers: usize,
    tail_payload_is_dsd_silence: bool,
}

impl DopAnalysis {
    fn content_payload(&self) -> &[u8] {
        &self.payload[..self.content_frames * 4]
    }

    fn content_matches(&self, expected: &[u8]) -> bool {
        expected.len() == self.content_frames * 4 && self.content_payload() == expected
    }

    fn first_content_mismatch(&self, expected: &[u8]) -> Option<usize> {
        self.content_payload()
            .iter()
            .zip(expected)
            .position(|(actual, wanted)| actual != wanted)
    }

    fn tail_frames(&self) -> usize {
        self.captured_frames.saturating_sub(self.content_frames)
    }

    fn tail_classification(&self) -> &'static str {
        if self.tail_bytes == 0 {
            "none"
        } else if self.partial_frame_bytes != 0 {
            "partial_frame"
        } else if self.first_tail_framing_error_frame.is_some() {
            "invalid_framing"
        } else if self.tail_payload_is_dsd_silence {
            "valid_dsd_silence_padding"
        } else {
            "unexpected_additional_payload"
        }
    }

    fn tail_is_acceptable(&self) -> bool {
        matches!(
            self.tail_classification(),
            "none" | "valid_dsd_silence_padding"
        )
    }
}

fn analyze_dop_capture(raw: &[u8], expected_payload_bytes: usize) -> Result<DopAnalysis, String> {
    if expected_payload_bytes % 4 != 0 {
        return Err("expected DoP payload must contain whole stereo frames".into());
    }
    let content_frames = expected_payload_bytes / 4;
    let required_capture_bytes = content_frames
        .checked_mul(8)
        .ok_or_else(|| "DoP capture size overflow".to_string())?;
    if raw.len() < required_capture_bytes {
        return Err(format!(
            "truncated DoP content: captured {} bytes; expected at least {required_capture_bytes} bytes for {content_frames} frames",
            raw.len()
        ));
    }

    let captured_frames = raw.len() / 8;
    let partial_frame_bytes = raw.len() % 8;
    let mut payload = Vec::with_capacity(captured_frames * 4);
    let mut previous_marker = None;
    let mut first_tail_framing_error_frame = None;
    let mut first_tail_invalid_marker = None;
    let mut tail_invalid_markers = 0;
    let mut tail_channel_marker_mismatches = 0;
    let mut tail_repeated_markers = 0;
    let mut tail_payload_is_dsd_silence = true;

    for (index, frame) in raw.chunks_exact(8).enumerate() {
        let left = u32::from_le_bytes(frame[..4].try_into().unwrap());
        let right = u32::from_le_bytes(frame[4..].try_into().unwrap());
        let marker = (left >> 16) as u8;
        let marker_valid = marker == 5 || marker == 250;
        let channels_match = (right >> 16) as u8 == marker;
        let alternates = previous_marker != Some(marker);
        let payload_frame = [
            (left >> 8) as u8,
            (right >> 8) as u8,
            left as u8,
            right as u8,
        ];

        if index < content_frames {
            if !marker_valid {
                return Err(format!(
                    "invalid DoP marker {marker:#04x} inside content frame {index}"
                ));
            }
            if !channels_match {
                return Err(format!(
                    "DoP channel marker mismatch inside content frame {index}"
                ));
            }
            if !alternates {
                return Err(format!(
                    "DoP marker did not alternate inside content frame {index}"
                ));
            }
        } else {
            if !marker_valid {
                tail_invalid_markers += 1;
                first_tail_invalid_marker.get_or_insert((index, marker));
                first_tail_framing_error_frame.get_or_insert(index);
            }
            if !channels_match {
                tail_channel_marker_mismatches += 1;
                first_tail_framing_error_frame.get_or_insert(index);
            }
            if !alternates {
                tail_repeated_markers += 1;
                first_tail_framing_error_frame.get_or_insert(index);
            }
            if payload_frame != [0x69; 4] {
                tail_payload_is_dsd_silence = false;
            }
        }

        previous_marker = Some(marker);
        payload.extend_from_slice(&payload_frame);
    }

    Ok(DopAnalysis {
        payload,
        content_frames,
        captured_frames,
        tail_bytes: raw.len() - required_capture_bytes,
        partial_frame_bytes,
        first_tail_framing_error_frame,
        first_tail_invalid_marker,
        tail_invalid_markers,
        tail_channel_marker_mismatches,
        tail_repeated_markers,
        tail_payload_is_dsd_silence,
    })
}

fn native_dsd_capture(raw: &[u8], expected_bytes: usize) -> Result<Vec<u8>, String> {
    if raw.len() < expected_bytes {
        return Err(format!(
            "native DSD capture has {} bytes; expected at least {expected_bytes}",
            raw.len()
        ));
    }
    Ok(raw.to_vec())
}

fn dop_test_frame(marker: u8, left: [u8; 2], right: [u8; 2]) -> [u8; 8] {
    let mut frame = [0u8; 8];
    for (channel, payload) in [left, right].into_iter().enumerate() {
        let word = (u32::from(marker) << 16) | (u32::from(payload[1]) << 8) | u32::from(payload[0]);
        frame[channel * 4..channel * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    frame
}

fn dop_test_content() -> (Vec<u8>, Vec<u8>) {
    let frames = [
        dop_test_frame(0x05, [0x11, 0x22], [0x31, 0x42]),
        dop_test_frame(0xfa, [0x53, 0x64], [0x75, 0x86]),
    ];
    let capture = frames.into_iter().flatten().collect();
    let expected_payload = [0x22, 0x42, 0x11, 0x31, 0x64, 0x86, 0x53, 0x75].to_vec();
    (capture, expected_payload)
}

#[test]
fn pcm_container_normalization_and_dop_marker_checks_are_sample_exact() {
    let cases: [(&str, Vec<u8>, Vec<i64>); 4] = [
        (
            "S16_LE",
            [-32768i16, -1, 0, 1, 32767]
                .into_iter()
                .flat_map(i16::to_le_bytes)
                .collect(),
            vec![-2147483648, -65536, 0, 65536, 2147418112],
        ),
        (
            "S24_3LE",
            [-8388608i32, -1, 0, 1, 8388607]
                .into_iter()
                .flat_map(|sample| sample.to_le_bytes()[..3].to_vec())
                .collect(),
            vec![-2147483648, -256, 0, 256, 2147483392],
        ),
        (
            "S24_LE",
            [-8388608i32, -1, 0, 1, 8388607]
                .into_iter()
                .map(|sample| {
                    let value = if sample < 0 {
                        sample | !0x00ff_ffff
                    } else {
                        sample
                    };
                    value.to_le_bytes()
                })
                .flatten()
                .collect(),
            vec![-2147483648, -256, 0, 256, 2147483392],
        ),
        (
            "S32_LE",
            [i32::MIN, -1, 0, 1, i32::MAX]
                .into_iter()
                .flat_map(i32::to_le_bytes)
                .collect(),
            vec![-2147483648, -1, 0, 1, 2147483647],
        ),
    ];
    for (format, raw, expected) in cases {
        let (actual, _) = decode_pcm_capture(&raw, format).unwrap();
        assert_eq!(actual, expected, "{format}");
    }
    let zero_padded_24 = [-8388608i32, -1, 0, 1, 8388607]
        .into_iter()
        .flat_map(|sample| ((sample as u32) & 0x00ff_ffff).to_le_bytes())
        .collect::<Vec<_>>();
    assert_eq!(
        decode_pcm_capture(&zero_padded_24, "S24_LE").unwrap().0,
        vec![-2147483648, -256, 0, 256, 2147483392]
    );

    let (dop, expected_payload) = dop_test_content();
    let analysis = analyze_dop_capture(&dop, expected_payload.len()).unwrap();
    assert!(analysis.content_matches(&expected_payload));
    assert_eq!(analysis.tail_classification(), "none");
}

#[test]
fn dop_rejects_invalid_marker_inside_content() {
    let (mut capture, payload) = dop_test_content();
    capture[2] = 0;
    let error = analyze_dop_capture(&capture, payload.len()).unwrap_err();
    assert!(error.contains("invalid DoP marker 0x00 inside content frame 0"));
}

#[test]
fn dop_detects_changed_payload_without_confusing_it_with_framing() {
    let (mut capture, payload) = dop_test_content();
    capture[1] ^= 1;
    let analysis = analyze_dop_capture(&capture, payload.len()).unwrap();
    assert!(!analysis.content_matches(&payload));
    assert_eq!(analysis.first_content_mismatch(&payload), Some(0));
    assert_eq!(analysis.tail_classification(), "none");
}

#[test]
fn dop_rejects_truncated_content() {
    let (mut capture, payload) = dop_test_content();
    capture.pop();
    let error = analyze_dop_capture(&capture, payload.len()).unwrap_err();
    assert!(error.contains("truncated DoP content"));
}

#[test]
fn dop_rejects_non_alternating_content_markers() {
    let first = dop_test_frame(0x05, [0x11, 0x22], [0x31, 0x42]);
    let second = dop_test_frame(0x05, [0x53, 0x64], [0x75, 0x86]);
    let capture = first.into_iter().chain(second).collect::<Vec<_>>();
    let error = analyze_dop_capture(&capture, 8).unwrap_err();
    assert!(error.contains("did not alternate inside content frame 1"));
}

#[test]
fn dop_rejects_unexpected_additional_payload() {
    let (mut capture, payload) = dop_test_content();
    capture.extend_from_slice(&dop_test_frame(0x05, [0x12, 0x34], [0x56, 0x78]));
    let analysis = analyze_dop_capture(&capture, payload.len()).unwrap();
    assert!(analysis.content_matches(&payload));
    assert_eq!(
        analysis.tail_classification(),
        "unexpected_additional_payload"
    );
    assert!(!analysis.tail_is_acceptable());
}

#[test]
fn dop_reports_zero_filled_unframed_tail_without_hiding_valid_content() {
    let (mut capture, payload) = dop_test_content();
    capture.extend_from_slice(&[0; 16]);
    let analysis = analyze_dop_capture(&capture, payload.len()).unwrap();
    assert!(analysis.content_matches(&payload));
    assert_eq!(analysis.tail_frames(), 2);
    assert_eq!(analysis.tail_bytes, 16);
    assert_eq!(analysis.first_tail_invalid_marker, Some((2, 0)));
    assert_eq!(analysis.tail_invalid_markers, 2);
    assert_eq!(analysis.tail_repeated_markers, 1);
    assert_eq!(analysis.tail_classification(), "invalid_framing");
    assert!(!analysis.tail_is_acceptable());
}

#[test]
fn dop_accepts_only_validly_framed_dsd_silence_padding() {
    let (mut capture, payload) = dop_test_content();
    capture.extend_from_slice(&dop_test_frame(0x05, [0x69; 2], [0x69; 2]));
    capture.extend_from_slice(&dop_test_frame(0xfa, [0x69; 2], [0x69; 2]));
    let analysis = analyze_dop_capture(&capture, payload.len()).unwrap();
    assert!(analysis.content_matches(&payload));
    assert_eq!(analysis.tail_frames(), 2);
    assert_eq!(analysis.tail_classification(), "valid_dsd_silence_padding");
    assert!(analysis.tail_is_acceptable());
}

#[test]
#[ignore = "explicit synthetic ALSA file/null only: SONANTE_DIRECT_GAIN_QA=owned-file-null"]
fn real_direct_unity_and_mute_pcm_rates_native_dsd_and_dop() {
    assert_eq!(
        std::env::var("SONANTE_DIRECT_GAIN_QA").unwrap(),
        "owned-file-null"
    );
    let engine = direct_test_engine();

    // tempfile creates an unpredictable mode-0700 directory; keep() preserves
    // the generated fixture and capture for review after both success and fail.
    let root = tempfile::Builder::new()
        .prefix("sonante-direct-gain-qa-")
        .tempdir_in("/tmp")
        .unwrap()
        .keep();
    assert_eq!(root.parent(), Some(Path::new("/tmp")));
    assert_private_directory(&root);
    eprintln!("Synthetic audio evidence: {}", root.display());
    let cases = [
        ("pcm16_44100_stereo", Some((16u16, 44100u32)), false),
        ("pcm24_96000_stereo", Some((24u16, 96000u32)), false),
        ("pcm32_48000_stereo", Some((32u16, 48000u32)), false),
        ("native_dsd_2822400_stereo", None, false),
        ("dop_2822400_stereo", None, true),
    ];
    let (dsd_fixture, dsd_reference) = dsd_media();
    let mut receipts = vec![];
    let mut failures = vec![];

    for (kind, pcm_spec, dop) in cases {
        for muted in [false, true] {
            let case_root = tempfile::Builder::new()
                .prefix(&format!("{kind}-{}-", if muted { "mute" } else { "unity" }))
                .tempdir_in(&root)
                .unwrap()
                .keep();
            let dir = case_root;
            assert_private_directory(&dir);
            let music = dir.join("music");
            let playlists = dir.join("playlists");
            fs::create_dir(&music).unwrap();
            fs::create_dir(&playlists).unwrap();
            let (source, expected_samples, filename) = if let Some((bits, rate)) = pcm_spec {
                let (wav, samples) = pcm_media(bits, rate);
                (wav, Some((rate, bits, samples)), "fixture.wav")
            } else {
                (dsd_fixture.clone(), None, "fixture.dsf")
            };
            fs::write(music.join(filename), source).unwrap();
            let capture_template = dir.join("capture-%r-%c-%b-%f.raw");
            let socket = dir.join("socket");
            let socket = socket.to_str().unwrap();
            let asound = dir.join("asound.conf");
            fs::write(
                &asound,
                format!(
                    "pcm.proof_null {{ type null }}\npcm.proof_output {{ type file slave.pcm \"proof_null\" file \"{}\" format \"raw\" }}\n",
                    capture_template.display()
                ),
            )
            .unwrap();
            let conf = dir.join("mpd.conf");
            fs::write(
                &conf,
                format!(
                    r#"music_directory "{}"
playlist_directory "{}"
db_file "{}/db"
state_file "{}/state"
sticker_file "{}/sticker.sql"
pid_file "{}/mpd.pid"
bind_to_address "{}"
log_file "{}/mpd.log"
auto_update "no"
zeroconf_enabled "no"
replaygain "off"
volume_normalization "no"
decoder {{
 plugin "wildmidi"
 enabled "no"
}}
audio_output {{
 type "alsa"
 name "owned virtual file null"
 device "proof_output"
 dop "{dop}"
 pcm_eof_flush "yes"
 sonante_direct_strict "yes"
 close_on_pause "no"
 mixer_type "software"
 replay_gain_handler "none"
 always_on "yes"
}}
"#,
                    music.display(),
                    playlists.display(),
                    dir.display(),
                    dir.display(),
                    dir.display(),
                    dir.display(),
                    socket,
                    dir.display(),
                    dop = if dop { "yes" } else { "no" }
                ),
            )
            .unwrap();
            let log = fs::File::create(dir.join("process.log")).unwrap();
            let mut child = Owned(
                Command::new(&engine)
                    .arg("--no-daemon")
                    .arg(&conf)
                    .env("ALSA_CONFIG_PATH", &asound)
                    .env_remove("ALSA_CONFIG_DIR")
                    .env_remove("ALSA_CONFIG_UCM")
                    .env_remove("ALSA_PLUGIN_DIR")
                    .env_remove("ALSA_CARD")
                    .env_remove("ALSA_PCM_CARD")
                    .env_remove("ALSA_PCM_DEVICE")
                    .env("HOME", &dir)
                    .env("XDG_CONFIG_HOME", &dir)
                    .env("XDG_DATA_HOME", &dir)
                    .env("XDG_CACHE_HOME", &dir)
                    .env("XDG_STATE_HOME", &dir)
                    .env("XDG_RUNTIME_DIR", &dir)
                    .env_remove("LISTEN_PID")
                    .env_remove("LISTEN_FDS")
                    .env_remove("LISTEN_FDNAMES")
                    .env_remove("MPD_HOST")
                    .env_remove("MPD_PORT")
                    .env_remove("MPD_PASSWORD")
                    .stdin(Stdio::null())
                    .stdout(log.try_clone().unwrap())
                    .stderr(log)
                    .spawn()
                    .unwrap(),
            );
            wait(|| Path::new(socket).exists() || child.0.try_wait().unwrap().is_some());
            assert!(child.0.try_wait().unwrap().is_none());
            let pid = child.0.id();
            let command = |cmd: &str| AudioEngine::send_owned_command_to_socket(socket, pid, cmd);
            let session = Session::initialize(command).unwrap();
            command("update").unwrap();
            wait(|| {
                !command("status")
                    .unwrap()
                    .iter()
                    .any(|line| line.starts_with("updating_db:"))
            });
            command(&format!("add \"{filename}\"")).unwrap();
            let queued_files = command("playlistinfo")
                .unwrap()
                .into_iter()
                .filter_map(|line| line.strip_prefix("file: ").map(str::to_owned))
                .collect::<Vec<_>>();
            assert_eq!(
                queued_files,
                vec![filename.to_owned()],
                "queue must contain only the synthetic fixture"
            );
            assert_eq!(status(command("status").unwrap()).unwrap().volume, 0);
            session
                .set_mute(false, true, &session.token(), command)
                .unwrap();
            assert_eq!(status(command("status").unwrap()).unwrap().state, "stop");
            if muted {
                session
                    .set_mute(true, false, &session.token(), command)
                    .unwrap();
            }
            // Explicit fixture play, never emitted by the controller.
            command("play").unwrap();
            wait(|| {
                let lines = command("status").unwrap();
                assert!(
                    !lines.iter().any(|line| line.starts_with("error:")),
                    "{lines:?}"
                );
                status(lines).unwrap().state == "stop"
            });
            command("disableoutput 0").unwrap();
            child.stop();

            let capture = capture_file(&dir).unwrap();
            let raw = fs::read(&capture).unwrap();
            let (passed, receipt, failure) = if let Some((rate, bits, source_samples)) =
                expected_samples
            {
                let analysis = (|| -> Result<(bool, serde_json::Value, Option<String>), String> {
                    let format = capture_format(&capture)?;
                    let (actual, bytes_per_sample) = decode_pcm_capture(&raw, &format.format)?;
                    let expected = source_samples
                        .iter()
                        .map(|sample| if muted { 0 } else { sample << (32 - bits) })
                        .collect::<Vec<_>>();
                    let first_mismatch = actual.iter().zip(&expected).position(|(a, b)| a != b);
                    let count_match = actual.len() >= expected.len();
                    let compared = actual.len().min(expected.len());
                    let extra_silence =
                        count_match && actual[expected.len()..].iter().all(|sample| *sample == 0);
                    let supported_container = match bits {
                        16 => matches!(
                            format.format.as_str(),
                            "S16_LE" | "S24_3LE" | "S24_LE" | "S32_LE"
                        ),
                        24 => matches!(format.format.as_str(), "S24_3LE" | "S24_LE" | "S32_LE"),
                        32 => format.format == "S32_LE",
                        _ => false,
                    };
                    let metadata_match =
                        format.rate == rate && format.channels == 2 && supported_container;
                    let passed =
                        count_match && first_mismatch.is_none() && extra_silence && metadata_match;
                    let reason = (!passed).then(|| {
                        format!(
                            "PCM mismatch at ALSA file/null capture: expected {rate} Hz/2 ch; observed {} Hz/{} ch/{} bits/{}; compared {compared} of {} samples; first mismatch {first_mismatch:?}; extra silence {extra_silence}",
                            format.rate,
                            format.channels,
                            format.bits,
                            format.format,
                            expected.len()
                        )
                    });
                    let evidence = serde_json::json!({
                        "transport": kind,
                        "muted": muted,
                        "input_rate": rate,
                        "input_bits": bits,
                        "input_channels": 2,
                        "output_rate": format.rate,
                        "output_bits": format.bits,
                        "output_channels": format.channels,
                        "output_format": format.format,
                        "capture_boundary": "ALSA file plugin input; its slave is the ALSA null plugin",
                        "capture_bytes": raw.len(),
                        "sample_container_bytes": bytes_per_sample,
                        "samples_compared": compared,
                        "first_mismatch": first_mismatch,
                        "extra_silence": extra_silence,
                        "supported_container": supported_container,
                        "result": if passed { "validated" } else { "failed" }
                    });
                    Ok((passed, evidence, reason))
                })();
                match analysis {
                    Ok(result) => result,
                    Err(error) => (
                        false,
                        serde_json::json!({
                            "transport": kind,
                            "muted": muted,
                            "input_rate": rate,
                            "input_bits": bits,
                            "input_channels": 2,
                            "capture_boundary": "ALSA file plugin input; its slave is the ALSA null plugin",
                            "capture_bytes": raw.len(),
                            "result": "failed to decode capture metadata",
                            "error": error
                        }),
                        Some(error),
                    ),
                }
            } else {
                let expected = if muted {
                    vec![0x69; dsd_reference.len()]
                } else {
                    dsd_reference.clone()
                };
                if dop {
                    let analysis =
                        (|| -> Result<(bool, serde_json::Value, Option<String>), String> {
                            let format = capture_format(&capture)?;
                            let analysis = analyze_dop_capture(&raw, expected.len())?;
                            let content_matches = analysis.content_matches(&expected);
                            let first_mismatch = analysis.first_content_mismatch(&expected);
                            let tail_classification = analysis.tail_classification();
                            let metadata_match = format.rate == 176400
                                && format.channels == 2
                                && format.bits == 32
                                && format.format == "S24_LE";
                            let tail_acceptable = analysis.tail_is_acceptable();
                            let passed = content_matches && tail_acceptable && metadata_match;
                            let reason = (!passed).then(|| {
                            format!(
                                "DoP content match {content_matches} (first payload mismatch {first_mismatch:?}); tail {tail_classification} with {} frames/{} bytes (first framing error {:?}); output metadata {} Hz/{} ch/{} bits/{}; metadata match {metadata_match}",
                                analysis.tail_frames(),
                                analysis.tail_bytes,
                                analysis.first_tail_framing_error_frame,
                                format.rate,
                                format.channels,
                                format.bits,
                                format.format
                            )
                        });
                            let evidence = serde_json::json!({
                                "transport": kind,
                                "muted": muted,
                                "input_rate": 2822400,
                                "input_bits": 1,
                                "input_channels": 2,
                                "expected_content_frames": analysis.content_frames,
                                "captured_frames": analysis.captured_frames,
                                "capture_boundary": "ALSA file plugin input; its slave is the ALSA null plugin",
                                "output_rate": format.rate,
                                "output_bits": format.bits,
                                "output_channels": format.channels,
                                "output_format": format.format,
                                "metadata_match": metadata_match,
                                "content_marker_values_valid": true,
                                "content_channel_markers_match": true,
                                "content_marker_alternation_valid": true,
                                "payload_bytes_compared": analysis.content_payload().len(),
                                "first_payload_mismatch": first_mismatch,
                                "content_result": if content_matches { "validated" } else { "failed" },
                                "tail_frames": analysis.tail_frames(),
                                "tail_bytes": analysis.tail_bytes,
                                "partial_frame_bytes": analysis.partial_frame_bytes,
                                "tail_classification": tail_classification,
                                "first_tail_framing_error_frame": analysis.first_tail_framing_error_frame,
                                "first_tail_invalid_marker": analysis.first_tail_invalid_marker,
                                "tail_invalid_marker_count": analysis.tail_invalid_markers,
                                "tail_channel_marker_mismatches": analysis.tail_channel_marker_mismatches,
                                "tail_repeated_markers": analysis.tail_repeated_markers,
                                "tail_payload_all_dsd_silence": analysis.tail_payload_is_dsd_silence,
                                "capture_bytes": raw.len(),
                                "stream_result": if passed { "validated" } else { "failed" }
                            });
                            Ok((passed, evidence, reason))
                        })();
                    match analysis {
                        Ok(result) => result,
                        Err(error) => (
                            false,
                            serde_json::json!({
                                "transport": kind,
                                "muted": muted,
                                "input_rate": 2822400,
                                "input_bits": 1,
                                "input_channels": 2,
                                "capture_boundary": "ALSA file plugin input; its slave is the ALSA null plugin",
                                "capture_bytes": raw.len(),
                                "content_result": "failed",
                                "stream_result": "failed to decode DoP capture",
                                "error": error
                            }),
                            Some(error),
                        ),
                    }
                } else {
                    let analysis =
                        (|| -> Result<(bool, serde_json::Value, Option<String>), String> {
                            let format = capture_format(&capture)?;
                            let actual = native_dsd_capture(&raw, expected.len())?;
                            let first_mismatch = actual[..expected.len()]
                                .iter()
                                .zip(&expected)
                                .position(|(actual, wanted)| actual != wanted);
                            let tail = &actual[expected.len()..];
                            let tail_frame_aligned = tail.len() % 2 == 0;
                            let tail_is_silence = tail.iter().all(|byte| *byte == 0x69);
                            let tail_classification = if tail.is_empty() {
                                "none"
                            } else if !tail_frame_aligned {
                                "partial_frame"
                            } else if tail_is_silence {
                                "valid_dsd_silence_padding"
                            } else {
                                "unexpected_additional_payload"
                            };
                            let metadata_match = format.rate == 352800
                                && format.channels == 2
                                && format.bits == 8
                                && format.format == "DSD_U8";
                            let content_matches = first_mismatch.is_none();
                            let passed = content_matches
                                && tail_frame_aligned
                                && tail_is_silence
                                && metadata_match;
                            let reason = (!passed).then(|| {
                            format!(
                                "native DSD content match {content_matches} (first payload mismatch {first_mismatch:?}); tail {tail_classification} ({} bytes); output metadata {} Hz/{} ch/{} bits/{}; metadata match {metadata_match}",
                                tail.len(),
                                format.rate,
                                format.channels,
                                format.bits,
                                format.format
                            )
                        });
                            let evidence = serde_json::json!({
                                "transport": kind,
                                "muted": muted,
                                "input_rate": 2822400,
                                "input_bits": 1,
                                "input_channels": 2,
                                "expected_content_frames_per_channel": expected.len() / 2,
                                "captured_frames_per_channel": raw.len() / 2,
                                "capture_boundary": "ALSA file plugin input; its slave is the ALSA null plugin",
                                "output_rate": format.rate,
                                "output_bits": format.bits,
                                "output_channels": format.channels,
                                "output_format": format.format,
                                "metadata_match": metadata_match,
                                "payload_bytes_compared": expected.len(),
                                "first_payload_mismatch": first_mismatch,
                                "content_result": if content_matches { "validated" } else { "failed" },
                                "tail_bytes": tail.len(),
                                "tail_frames_per_channel": tail.len() / 2,
                                "tail_frame_aligned": tail_frame_aligned,
                                "tail_classification": tail_classification,
                                "tail_payload_all_dsd_silence": tail_is_silence,
                                "capture_bytes": raw.len(),
                                "stream_result": if passed { "validated" } else { "failed" }
                            });
                            Ok((passed, evidence, reason))
                        })();
                    match analysis {
                        Ok(result) => result,
                        Err(error) => (
                            false,
                            serde_json::json!({
                                "transport": kind,
                                "muted": muted,
                                "input_rate": 2822400,
                                "input_bits": 1,
                                "input_channels": 2,
                                "capture_boundary": "ALSA file plugin input; its slave is the ALSA null plugin",
                                "capture_bytes": raw.len(),
                                "content_result": "failed",
                                "stream_result": "failed to decode native DSD capture",
                                "error": error
                            }),
                            Some(error),
                        ),
                    }
                }
            };

            receipts.push(receipt);
            fs::write(
                root.join("result.json"),
                serde_json::to_vec_pretty(&receipts).unwrap(),
            )
            .unwrap();
            if !passed {
                failures.push(format!(
                    "{kind} {}: {}",
                    if muted { "mute" } else { "unity" },
                    failure.unwrap_or_else(|| "sample comparison failed".into())
                ));
            }
        }
    }

    assert!(
        failures.is_empty(),
        "synthetic digital mismatches: {failures:?}; evidence retained at {}",
        root.display()
    );
}

#[derive(Clone, Copy, Debug)]
enum DopOutputProfile {
    FixtureOriginal,
    StrictDisabled,
    AlwaysOnDisabled,
    CloseOnPauseEnabled,
    ReplayGainSoftware,
    ProductionEquivalent,
}

impl DopOutputProfile {
    fn name(self) -> &'static str {
        match self {
            Self::FixtureOriginal => "fixture-original",
            Self::StrictDisabled => "fixture-strict-no",
            Self::AlwaysOnDisabled => "fixture-always-on-no",
            Self::CloseOnPauseEnabled => "fixture-close-on-pause-yes",
            Self::ReplayGainSoftware => "fixture-replay-gain-software",
            Self::ProductionEquivalent => "production-equivalent-file-null",
        }
    }
}

fn dop_audio_output(profile: DopOutputProfile) -> String {
    match profile {
        DopOutputProfile::FixtureOriginal => r#"audio_output {
 type "alsa"
 name "owned virtual file null"
 device "proof_output"
 dop "yes"
 pcm_eof_flush "yes"
 sonante_direct_strict "yes"
 close_on_pause "no"
 mixer_type "software"
 replay_gain_handler "none"
 always_on "yes"
}"#
        .to_string(),
        DopOutputProfile::StrictDisabled => dop_audio_output(DopOutputProfile::FixtureOriginal)
            .replace(
                "sonante_direct_strict \"yes\"",
                "sonante_direct_strict \"no\"",
            ),
        DopOutputProfile::AlwaysOnDisabled => dop_audio_output(DopOutputProfile::FixtureOriginal)
            .replace("always_on \"yes\"", "always_on \"no\""),
        DopOutputProfile::CloseOnPauseEnabled => {
            dop_audio_output(DopOutputProfile::FixtureOriginal)
                .replace("close_on_pause \"no\"", "close_on_pause \"yes\"")
        }
        DopOutputProfile::ReplayGainSoftware => dop_audio_output(DopOutputProfile::FixtureOriginal)
            .replace(
                "replay_gain_handler \"none\"",
                "replay_gain_handler \"software\"",
            ),
        DopOutputProfile::ProductionEquivalent => r#"audio_output {
 type "alsa"
 name "Sonante Output"
 device "proof_output"
 dop "yes"
 pcm_eof_flush "yes"
 sonante_direct_strict "no"
 mixer_type "software"
}"#
        .to_string(),
    }
}

#[derive(Clone, Copy, Debug)]
enum DopShutdown {
    ForceKillAfterDisable,
    SigtermAfterDisable,
}

impl DopShutdown {
    fn name(self) -> &'static str {
        match self {
            Self::ForceKillAfterDisable => "disableoutput then Child::kill (SIGKILL)",
            Self::SigtermAfterDisable => {
                "disableoutput then SIGTERM; bounded wait and SIGKILL fallback"
            }
        }
    }
}

impl Owned {
    fn stop_with_sigterm(&mut self) -> String {
        if let Some(status) = self.0.try_wait().ok().flatten() {
            return format!("already exited before SIGTERM: {status}");
        }

        #[cfg(unix)]
        {
            let signal_result = unsafe { libc::kill(self.0.id() as libc::pid_t, libc::SIGTERM) };
            if signal_result != 0 {
                let error = std::io::Error::last_os_error();
                self.stop();
                return format!("SIGTERM failed ({error}); Child::kill fallback");
            }
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline {
                if let Ok(Some(status)) = self.0.try_wait() {
                    return format!("SIGTERM; exited with {status}");
                }
                thread::sleep(Duration::from_millis(20));
            }
            self.stop();
            "SIGTERM timeout; Child::kill fallback".into()
        }

        #[cfg(not(unix))]
        {
            self.stop();
            "platform has no SIGTERM path; Child::kill fallback".into()
        }
    }

    fn stop_with_kill(&mut self) -> String {
        if let Some(status) = self.0.try_wait().ok().flatten() {
            return format!("already exited before Child::kill: {status}");
        }
        match self.0.kill() {
            Ok(()) => {
                let status = self.0.wait().ok();
                format!("Child::kill sent; exit status {status:?}")
            }
            Err(error) => {
                let status = self.0.wait().ok();
                format!("Child::kill returned {error}; exit status {status:?}")
            }
        }
    }
}

fn wait_capture_stable(path: &Path, timeout: Duration) -> (Vec<u8>, bool) {
    let deadline = Instant::now() + timeout;
    let mut previous_len = None;
    let mut stable_observations = 0usize;
    while Instant::now() < deadline {
        let current_len = fs::metadata(path).ok().map(|metadata| metadata.len());
        if current_len.is_some() && current_len == previous_len {
            stable_observations += 1;
            // The original MPD ALSA buffer defaults to 500 ms; require a full
            // 800 ms without growth before treating a natural-stop snapshot
            // as stable, so a sub-200 ms pause between writes is not enough.
            if stable_observations >= 16 {
                return (fs::read(path).unwrap_or_default(), true);
            }
        } else {
            stable_observations = 0;
        }
        previous_len = current_len;
        thread::sleep(Duration::from_millis(50));
    }
    (fs::read(path).unwrap_or_default(), false)
}

fn dop_stage_receipt(raw: &[u8], expected_payload: &[u8]) -> serde_json::Value {
    let expected_frames = expected_payload.len() / 4;
    let expected_content_bytes = expected_frames.saturating_mul(8);
    let tail = raw
        .get(expected_content_bytes.min(raw.len())..)
        .unwrap_or_default();
    let tail_full_frames = tail.chunks_exact(8).collect::<Vec<_>>();
    let first_tail_frame_hex = tail_full_frames.first().map(|frame| {
        frame
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    });
    let last_tail_frame_hex = tail_full_frames.last().map(|frame| {
        frame
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    });
    let tail_zero_frames = tail_full_frames
        .iter()
        .filter(|frame| frame.iter().all(|byte| *byte == 0))
        .count();

    match analyze_dop_capture(raw, expected_payload.len()) {
        Ok(analysis) => {
            let payload_matches = analysis.content_matches(expected_payload);
            let tail_classification = analysis.tail_classification();
            serde_json::json!({
                "expected_content_frames": expected_frames,
                "expected_content_bytes": expected_content_bytes,
                "captured_bytes": raw.len(),
                "captured_complete_frames": raw.len() / 8,
                "captured_partial_frame_bytes": raw.len() % 8,
                "payload_bytes_compared": analysis.content_payload().len(),
                "payload_matches": payload_matches,
                "first_payload_mismatch": analysis.first_content_mismatch(expected_payload),
                "content_markers_valid_and_alternating": true,
                "tail_frames": analysis.tail_frames(),
                "tail_bytes": analysis.tail_bytes,
                "tail_partial_frame_bytes": analysis.partial_frame_bytes,
                "tail_classification": tail_classification,
                "tail_zero_frames": tail_zero_frames,
                "tail_all_bytes_zero": !tail.is_empty() && tail.iter().all(|byte| *byte == 0),
                "tail_payload_all_dsd_silence": analysis.tail_payload_is_dsd_silence,
                "first_tail_frame_hex": first_tail_frame_hex,
                "last_tail_frame_hex": last_tail_frame_hex,
                "first_tail_framing_error_frame": analysis.first_tail_framing_error_frame,
                "first_tail_invalid_marker": analysis.first_tail_invalid_marker,
                "first_tail_invalid_marker_byte_offset": analysis.first_tail_invalid_marker.map(|(frame, _)| frame * 8 + 2),
                "tail_invalid_markers": analysis.tail_invalid_markers,
                "tail_channel_marker_mismatches": analysis.tail_channel_marker_mismatches,
                "tail_repeated_markers": analysis.tail_repeated_markers,
                "framing_valid_through_capture": analysis.tail_is_acceptable(),
                "content_result": if payload_matches { "validated" } else { "failed" },
                "stream_result": if payload_matches && analysis.tail_is_acceptable() { "validated" } else { "failed" }
            })
        }
        Err(error) => serde_json::json!({
            "expected_content_frames": expected_frames,
            "expected_content_bytes": expected_content_bytes,
            "captured_bytes": raw.len(),
            "captured_complete_frames": raw.len() / 8,
            "captured_partial_frame_bytes": raw.len() % 8,
            "tail_bytes_after_expected_content": tail.len(),
            "tail_zero_frames": tail_zero_frames,
            "tail_all_bytes_zero": !tail.is_empty() && tail.iter().all(|byte| *byte == 0),
            "first_tail_frame_hex": first_tail_frame_hex,
            "last_tail_frame_hex": last_tail_frame_hex,
            "content_result": "failed_or_unparseable",
            "stream_result": "failed",
            "analysis_error": error
        }),
    }
}

fn run_dop_tail_case(
    engine: &Path,
    case_id: &str,
    profile: DopOutputProfile,
    muted: bool,
    channel_bytes: usize,
    shutdown: DopShutdown,
    root: &Path,
) -> serde_json::Value {
    let dir = tempfile::Builder::new()
        .prefix(&format!("dop-tail-{case_id}-"))
        .tempdir_in(root)
        .unwrap()
        .keep();
    assert_private_directory(&dir);
    let music = dir.join("music");
    let playlists = dir.join("playlists");
    fs::create_dir(&music).unwrap();
    fs::create_dir(&playlists).unwrap();
    let (fixture, source_payload) = dsd_media_with_channel_bytes(channel_bytes);
    fs::write(music.join("fixture.dsf"), &fixture).unwrap();

    let capture_template = dir.join("capture-%r-%c-%b-%f.raw");
    let asound = dir.join("asound.conf");
    fs::write(
        &asound,
        format!(
            "pcm.proof_null {{ type null }}\npcm.proof_output {{ type file slave.pcm \"proof_null\" file \"{}\" format \"raw\" }}\n",
            capture_template.display()
        ),
    )
    .unwrap();
    let output_config = dop_audio_output(profile);
    let socket_path = dir.join("socket");
    let conf = dir.join("mpd.conf");
    let mpd_config = format!(
        r#"music_directory "{}"
playlist_directory "{}"
db_file "{}/db"
state_file "{}/state"
sticker_file "{}/sticker.sql"
pid_file "{}/mpd.pid"
bind_to_address "{}"
log_file "{}/mpd.log"
log_level "verbose"
auto_update "no"
zeroconf_enabled "no"
replaygain "off"
volume_normalization "no"
decoder {{
 plugin "wildmidi"
 enabled "no"
}}
{}
"#,
        music.display(),
        playlists.display(),
        dir.display(),
        dir.display(),
        dir.display(),
        dir.display(),
        socket_path.display(),
        dir.display(),
        output_config,
    );
    fs::write(&conf, &mpd_config).unwrap();
    let log = fs::File::create(dir.join("process.log")).unwrap();
    let mut child = Owned(
        Command::new(engine)
            .arg("--no-daemon")
            .arg(&conf)
            .env("ALSA_CONFIG_PATH", &asound)
            .env_remove("ALSA_CONFIG_DIR")
            .env_remove("ALSA_CONFIG_UCM")
            .env_remove("ALSA_PLUGIN_DIR")
            .env_remove("ALSA_CARD")
            .env_remove("ALSA_PCM_CARD")
            .env_remove("ALSA_PCM_DEVICE")
            .env("HOME", &dir)
            .env("XDG_CONFIG_HOME", &dir)
            .env("XDG_DATA_HOME", &dir)
            .env("XDG_CACHE_HOME", &dir)
            .env("XDG_STATE_HOME", &dir)
            .env("XDG_RUNTIME_DIR", &dir)
            .env_remove("LISTEN_PID")
            .env_remove("LISTEN_FDS")
            .env_remove("LISTEN_FDNAMES")
            .env_remove("MPD_HOST")
            .env_remove("MPD_PORT")
            .env_remove("MPD_PASSWORD")
            .stdin(Stdio::null())
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .unwrap(),
    );
    wait(|| socket_path.exists() || child.0.try_wait().unwrap().is_some());
    assert!(child.0.try_wait().unwrap().is_none());
    let pid = child.0.id();
    let command = |cmd: &str| {
        AudioEngine::send_owned_command_to_socket(socket_path.to_str().unwrap(), pid, cmd)
    };
    let session = Session::initialize(command).unwrap();
    command("update").unwrap();
    wait(|| {
        !command("status")
            .unwrap()
            .iter()
            .any(|line| line.starts_with("updating_db:"))
    });
    command("add \"fixture.dsf\"").unwrap();
    assert_eq!(
        command("playlistinfo")
            .unwrap()
            .into_iter()
            .filter_map(|line| line.strip_prefix("file: ").map(str::to_owned))
            .collect::<Vec<_>>(),
        vec!["fixture.dsf".to_owned()],
        "queue must contain only the synthetic DSF fixture"
    );
    assert_eq!(status(command("status").unwrap()).unwrap().volume, 0);
    session
        .set_mute(false, true, &session.token(), command)
        .unwrap();
    assert_eq!(status(command("status").unwrap()).unwrap().state, "stop");
    if muted {
        session
            .set_mute(true, false, &session.token(), command)
            .unwrap();
    }

    command("play").unwrap();
    wait(|| {
        let lines = command("status").unwrap();
        assert!(
            !lines.iter().any(|line| line.starts_with("error:")),
            "{lines:?}"
        );
        status(lines).unwrap().state == "stop"
    });

    // Observe the natural EOF before disableoutput or process termination.
    let capture = capture_file(&dir).unwrap();
    let (natural_raw, natural_stable) = wait_capture_stable(&capture, Duration::from_secs(3));
    fs::write(dir.join("natural-stop.snapshot"), &natural_raw).unwrap();

    let disableoutput_result = match command("disableoutput 0") {
        Ok(_) => "ok".to_string(),
        Err(error) => format!("error: {error}"),
    };
    let termination = match shutdown {
        DopShutdown::ForceKillAfterDisable => child.stop_with_kill(),
        DopShutdown::SigtermAfterDisable => child.stop_with_sigterm(),
    };
    let capture = capture_file(&dir).unwrap();
    let (final_raw, final_stable) = wait_capture_stable(&capture, Duration::from_secs(3));
    fs::write(dir.join("final-capture.snapshot"), &final_raw).unwrap();

    let expected_payload = if muted {
        vec![0x69; source_payload.len()]
    } else {
        source_payload
    };
    let format_result = capture_format(&capture);
    let metadata_match = format_result.as_ref().is_ok_and(|format| {
        format.rate == 176_400
            && format.channels == 2
            && format.bits == 32
            && format.format == "S24_LE"
    });
    let output_format = format_result
        .as_ref()
        .map(|format| {
            serde_json::json!({
                "rate": format.rate,
                "channels": format.channels,
                "bits": format.bits,
                "format": format.format
            })
        })
        .unwrap_or_else(|error| serde_json::json!({"error": error.to_string()}));
    let mut natural_stage = dop_stage_receipt(&natural_raw, &expected_payload);
    let mut final_stage = dop_stage_receipt(&final_raw, &expected_payload);
    for stage in [&mut natural_stage, &mut final_stage] {
        stage["output_metadata_matches_dop"] = serde_json::json!(metadata_match);
        if !metadata_match {
            stage["stream_result"] = serde_json::json!("failed");
        }
    }
    let mpd_log = fs::read_to_string(dir.join("mpd.log")).unwrap_or_default();
    let negotiated_buffer_lines = mpd_log
        .lines()
        .filter(|line| line.contains("buffer_size") || line.contains("period_size"))
        .collect::<Vec<_>>();
    let source_frames = channel_bytes / 2;
    let source_duration_ms = source_frames as f64 / 176_400.0 * 1_000.0;
    let receipt = serde_json::json!({
        "scenario": case_id,
        "profile": profile.name(),
        "muted": muted,
        "owned_mpd_pid": pid,
        "source": {
            "format": "DSF DSD64",
            "rate_hz_per_channel": 2_822_400,
            "channels": 2,
            "channel_bytes": channel_bytes,
            "expected_dop_frames": source_frames,
            "expected_payload_bytes": expected_payload.len(),
            "expected_capture_content_bytes": source_frames * 8,
            "duration_ms": source_duration_ms
        },
        "mpd_audio_output_config": output_config,
        "effective_mpd_config": mpd_config,
        "isolated_alsa_config": fs::read_to_string(&asound).unwrap(),
        "alsa_config_path": asound.display().to_string(),
        "global_config_notes": [
            "replaygain off and volume_normalization no are held constant across all scenarios",
            "log_level verbose is diagnostic and held constant across all scenarios"
        ],
        "capture_boundary": "ALSA file plugin capture with its slave set to the ALSA null plugin",
        "output_format_from_capture_filename": output_format,
        "capture_file": capture.display().to_string(),
        "natural_stop": {
            "observation_point": "MPD status first reached state=stop; before disableoutput or process termination",
            "stable_length_observed": natural_stable,
            "stage": natural_stage,
            "snapshot": dir.join("natural-stop.snapshot").display().to_string()
        },
        "post_shutdown": {
            "stable_length_observed": final_stable,
            "stage": final_stage,
            "snapshot": dir.join("final-capture.snapshot").display().to_string()
        },
        "shutdown_method_requested": shutdown.name(),
        "shutdown_method_observed": termination,
        "disableoutput_result": disableoutput_result,
        "mpd_buffer_period_log_lines": negotiated_buffer_lines,
        "evidence_directory": dir.display().to_string()
    });
    eprintln!(
        "DoP case {case_id}: natural {}/{} bytes (stable={natural_stable}); final {}/{} bytes (stable={final_stable}); profile={} shutdown={termination}",
        natural_raw.len(),
        source_frames * 8,
        final_raw.len(),
        source_frames * 8,
        profile.name()
    );
    receipt
}

#[test]
#[ignore = "explicit synthetic ALSA file/null only: SONANTE_DIRECT_GAIN_QA=owned-file-null"]
fn real_direct_dop_tail_controlled_variants() {
    assert_eq!(
        std::env::var("SONANTE_DIRECT_GAIN_QA").unwrap(),
        "owned-file-null"
    );
    let engine = direct_test_engine();

    let root = tempfile::Builder::new()
        .prefix("sonante-dop-tail-matrix-")
        .tempdir_in("/tmp")
        .unwrap()
        .keep();
    assert_eq!(root.parent(), Some(Path::new("/tmp")));
    assert_private_directory(&root);
    eprintln!("DoP tail matrix evidence: {}", root.display());

    // A reproduces the old fixture's forced shutdown. B changes only that
    // shutdown method. C1-C4 each change one original output option. C-prod
    // uses the production output declaration on the same private file/null
    // chain. D varies only DSF duration under that production-equivalent profile.
    let mut scenarios = vec![
        (
            "A-unity",
            DopOutputProfile::FixtureOriginal,
            false,
            32_768,
            DopShutdown::ForceKillAfterDisable,
        ),
        (
            "A-mute",
            DopOutputProfile::FixtureOriginal,
            true,
            32_768,
            DopShutdown::ForceKillAfterDisable,
        ),
        (
            "B-unity",
            DopOutputProfile::FixtureOriginal,
            false,
            32_768,
            DopShutdown::SigtermAfterDisable,
        ),
        (
            "B-mute",
            DopOutputProfile::FixtureOriginal,
            true,
            32_768,
            DopShutdown::SigtermAfterDisable,
        ),
        (
            "C1-strict-no",
            DopOutputProfile::StrictDisabled,
            false,
            32_768,
            DopShutdown::SigtermAfterDisable,
        ),
        (
            "C2-always-on-no",
            DopOutputProfile::AlwaysOnDisabled,
            false,
            32_768,
            DopShutdown::SigtermAfterDisable,
        ),
        (
            "C3-close-on-pause-yes",
            DopOutputProfile::CloseOnPauseEnabled,
            false,
            32_768,
            DopShutdown::SigtermAfterDisable,
        ),
        (
            "C4-replay-gain-software",
            DopOutputProfile::ReplayGainSoftware,
            false,
            32_768,
            DopShutdown::SigtermAfterDisable,
        ),
        (
            "C-prod-unity",
            DopOutputProfile::ProductionEquivalent,
            false,
            32_768,
            DopShutdown::SigtermAfterDisable,
        ),
        (
            "C-prod-mute",
            DopOutputProfile::ProductionEquivalent,
            true,
            32_768,
            DopShutdown::SigtermAfterDisable,
        ),
        (
            "D-short",
            DopOutputProfile::ProductionEquivalent,
            false,
            16_384,
            DopShutdown::SigtermAfterDisable,
        ),
        (
            "D-long",
            DopOutputProfile::ProductionEquivalent,
            false,
            65_536,
            DopShutdown::SigtermAfterDisable,
        ),
    ];
    let mut receipts = Vec::with_capacity(scenarios.len());
    let mut failures = Vec::new();
    for (case_id, profile, muted, channel_bytes, shutdown) in scenarios.drain(..) {
        let receipt = run_dop_tail_case(
            &engine,
            case_id,
            profile,
            muted,
            channel_bytes,
            shutdown,
            &root,
        );
        let final_stream_result = receipt
            .pointer("/post_shutdown/stage/stream_result")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("missing");
        if final_stream_result != "validated" {
            failures.push(format!(
                "{case_id}: final stream_result={final_stream_result}"
            ));
        }
        if receipt
            .get("disableoutput_result")
            .and_then(serde_json::Value::as_str)
            != Some("ok")
        {
            failures.push(format!("{case_id}: disableoutput did not succeed"));
        }
        receipts.push(receipt);
        fs::write(
            root.join("result.json"),
            serde_json::to_vec_pretty(&receipts).unwrap(),
        )
        .unwrap();
    }

    assert!(
        failures.is_empty(),
        "controlled DoP matrix detected invalid stream(s): {failures:?}; all completed scenario receipts and raw captures are retained at {}",
        root.display()
    );
}

#[test]
fn dop_tail_matrix_changes_only_declared_fixture_options_and_durations() {
    let original = dop_audio_output(DopOutputProfile::FixtureOriginal);
    assert_eq!(
        dop_audio_output(DopOutputProfile::StrictDisabled),
        original.replace(
            "sonante_direct_strict \"yes\"",
            "sonante_direct_strict \"no\""
        )
    );
    assert_eq!(
        dop_audio_output(DopOutputProfile::AlwaysOnDisabled),
        original.replace("always_on \"yes\"", "always_on \"no\"")
    );
    assert_eq!(
        dop_audio_output(DopOutputProfile::CloseOnPauseEnabled),
        original.replace("close_on_pause \"no\"", "close_on_pause \"yes\"")
    );
    assert_eq!(
        dop_audio_output(DopOutputProfile::ReplayGainSoftware),
        original.replace(
            "replay_gain_handler \"none\"",
            "replay_gain_handler \"software\""
        )
    );
    assert!(!dop_audio_output(DopOutputProfile::ProductionEquivalent).contains("always_on"));
    assert!(!dop_audio_output(DopOutputProfile::ProductionEquivalent).contains("close_on_pause"));
    assert!(
        !dop_audio_output(DopOutputProfile::ProductionEquivalent).contains("replay_gain_handler")
    );

    for (channel_bytes, expected_frames) in [(16_384, 8_192), (32_768, 16_384), (65_536, 32_768)] {
        let (_, payload) = dsd_media_with_channel_bytes(channel_bytes);
        assert_eq!(channel_bytes / 2, expected_frames);
        assert_eq!(payload.len(), expected_frames * 4);
    }
}
