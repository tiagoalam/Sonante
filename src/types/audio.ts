import type { DspSnapshot } from "./equalizer";
import type { PlexImageRef } from "./plex";
import type { AudioRouteSnapshot, AudioRoute, LegacyRouteIssue } from "../utils/audioRoute";

export type AudioRouteOperationState = "stable" | "transitioning" | "failed" | "uncertain";
export type AudioRouteEvidence =
  | "persisted_configuration"
  | "supervisor_output_applied"
  | "mpd_protocol_available"
  | "playback_snapshot_consistent"
  | "direct_pcm_observed"
  | "dsp_graph_verified"
  | "windows_session_observed";
export type AudioRouteDiagnostic =
  | "configuration_unavailable"
  | "invalid_configuration"
  | "ambiguous_legacy_configuration"
  | "supervisor_unavailable"
  | "supervisor_failed"
  | "configuration_failed"
  | "configuration_uncertain"
  | "output_not_applied"
  | "output_configuration_changed"
  | "playback_snapshot_inconsistent"
  | "direct_pcm_not_observed"
  | "dsp_not_verified"
  | "dsp_failed"
  | "dsp_requires_shared_access"
  | "null_output_test_mode"
  | "windows_exclusive_not_observable";

/** Read-only runtime projection. A confirmed software route does not claim audible output. */
export interface AudioRouteProjection {
  coordinatedMode?: { confirmed: import("./config").CoordinatedAudioMode | "shared" | null };
  generation: number;
  operationId: string | null;
  operation: AudioRouteOperationState;
  route: AudioRouteSnapshot | null;
  applied: AudioRoute | null;
  evidence: AudioRouteEvidence[];
  diagnostic: AudioRouteDiagnostic | null;
  pcmAcquired: boolean | null;
  exclusiveAccessConfirmed: boolean | null;
  legacyIssues: LegacyRouteIssue[];
}

export type MediaLocator =
  | { kind: "navidrome"; connection_id: string; song_id: string; account_id?: string | null }
  | { kind: "jellyfin"; connection_id: string; song_id: string; account_id?: string | null }
  | { kind: "radio"; station_id: string }
  | { kind: "upnp"; session_id: string }
  | { kind: "local"; uri: string }
  | {
      kind: "plex";
      server_id: string;
      part_key: string;
      rating_key?: string | null;
      file_path?: string | null;
    };

export type CurrentMedia =
  | { kind: "navidrome"; connection_id: string; song_id: string; queue_index: number }
  | { kind: "jellyfin"; connection_id: string; song_id: string; queue_index: number }
  | { kind: "radio"; station_id: string; queue_index: number }
  | { kind: "upnp"; session_id: string; queue_index: number }
  | { kind: "local"; uri: string; queue_index: number }
  | { kind: "plex"; server_id: string; part_key: string; queue_index: number };

export interface TrackMetadata {
  title: string;
  artist: string;
  album: string;
  thumb?: string | null;
  plex_image?: PlexImageRef | null;
  media_locator?: MediaLocator | null;
  uri?: string;
  duration?: number;
}

export interface AudioDevice {
  id: string;
  name: string;
}

export interface DeviceAvailability {
  id: string;
  state: "available" | "busy" | "indeterminate" | "current_sonante";
}

export interface VolumeStatus {
  value: number;
  muted: boolean;
  writable: boolean;
  available: boolean;
  direct_gain?: "pending" | "unity" | "muted" | "changed";
  direct_token?: string;
  shared_token?: string;
  backend: "direct_equipment" | "alsa_hardware" | "pipewire" | "mpd_software" | "unavailable";
}

export interface PlaybackDiagnostic {
  code: "output_busy" | "output_unavailable" | "playback_error" | "queue_uncertain" | "persistence_failed" | "format_unsupported" | "dop_unsupported" | "dsd_conversion_requires_authorization";
}

export interface PlaybackOptions {
  repeat: boolean;
  single: "off" | "on" | "oneshot";
  random: boolean;
}
export type PlaybackOptionAction = "cycle_repeat" | "toggle_random";

export type OutputObservation =
  | { state: "unverified"; reason: "unavailable" | "not_playing" | "shared" | "occupied" | "unreadable" | "malformed" | "not_owned" | "ambiguous" | "changed" | "limit" | "busy" }
  | { state: "observed"; configured_endpoint: string; card: number; device: number; subdevice: number; format: string; rate: number; channels: number; kernel_release?: string | null; usb_device?: { vendor_id: string; product_id: string; model: string } | null };

export interface SignalProcessing {
  transport?: { kind: "pcm" | "native_dsd" | "dop"; source_rate: number; output_rate: number; channels: number; epoch: number } | null;
  mpd_volume: number | null;
}

export interface EngineEvidence {
  state: "identified";
  evidence_id:
    | "mpd-pcm-eof-20261017"
    | "mpd-route-20261017"
    | "mpd-strict-route-20261017"
    | "mpd-strict-ubuntu2204-remap-20261018"
    | "mpd-strict-ubuntu2204-dop-tail-20261203"
    | "mpd-strict-arm64-dop-tail-20261205";
  scope: "pcm24_96000_stereo_gapless" | "pcm_dsd_route" | "pcm_dsd_route_strict";
  pcm_eof_flush: boolean;
}

/** Computed by the backend for one track; see src-tauri/src/bit_perfect.rs. */
export interface BitPerfectEvidence {
  media: CurrentMedia;
  audio_format: string;
  bits: number;
  rate: number;
  channels: number;
  output_format: string;
  device_model: string;
  usb_controller: string;
  engine_sha256: string;
  capture: string;
  capture_with_analyzer: boolean;
}

/** Only the USB controller is missing for the badge. */
export type BitPerfectPortNotice = Pick<BitPerfectEvidence, "media" | "audio_format" | "rate" | "output_format">;

/** What one server kept out of a selection. */
export interface ServerSkip { server: string; sign_in: boolean; count: number }
export type PlaybackNotice = { id: number } & (
  | { kind: "server_skipped" | "server_refused" | "queue_refused"; servers: ServerSkip[] }
  | { kind: "tracks_failed"; title: string; count: number }
  | { kind: "continued"; album: string; artist: string }
);

export interface PlaybackStatus {
  snapshot_consistent?: boolean;
  /** How far `elapsed` runs ahead of the sound; used only by the lyrics. */
  sound_delay_ms?: number;
  bit_perfect?: BitPerfectEvidence | null;
  bit_perfect_port?: BitPerfectPortNotice | null;
  processing?: SignalProcessing | null;
  output_observation?: OutputObservation | null;
  engine_evidence?: EngineEvidence | null;
  shared_dsp?: DspSnapshot | null;
  options: PlaybackOptions | null;
  state: string;
  elapsed: number;
  duration: number;
  audio_format: string;
  current_media: CurrentMedia | null;
  title: string;
  artist: string;
  album: string;
  thumb?: string | null;
  plex_image?: PlexImageRef | null;
  volume: VolumeStatus;
  is_updating: boolean; // <-- Necessário para o ícone de indexação/sincronização
  playback_error?: PlaybackDiagnostic | null;
  /** The track is still opening and will play from `elapsed` when it does. */
  opening?: boolean;
  /** Something to tell once, set for a few seconds. */
  notice?: PlaybackNotice | null;
  audio_route?: AudioRouteProjection | null;
}

export type MpdUnavailableReason =
  | "process_exited"
  | "socket_unavailable"
  | "protocol_unavailable"
  | "startup_failed"
  | "waiting_for_source";

export type MpdHealth =
  | { state: "starting" }
  | { state: "available" }
  | { state: "unavailable"; reason: MpdUnavailableReason }
  | { state: "stopping" };

export interface MpdStatusSnapshot {
  startup_playback?: "ready" | "restoring" | "recovery_required";
  startup_queue?: "ready" | "restoring" | "partial" | "failed";
  queue_cache_notice?: "preserved";
  manual_check_playback?: boolean;
  manual_check_artwork?: boolean;
  bit_perfect?: BitPerfectEvidence | null;
  bit_perfect_port?: BitPerfectPortNotice | null;
  output_observation?: OutputObservation | null;
  engine_evidence?: EngineEvidence | null;
  shared_dsp?: DspSnapshot | null;
  audio_route?: AudioRouteProjection | null;
  health: MpdHealth;
  playback: PlaybackStatus | null;
}

export interface ConfiguredSignalRoute {
  mode: "shared" | "direct";
  endpoint: string | null;
}

export interface QueueArtworkContext {
  blocked: boolean;
  onlineEnabled: boolean;
  generation: number;
}

export interface NowPlayingSnapshot {
  usageMode?: import("../utils/usageMode").UsageMode;
  selectedOutputName?: string | null;
  queueArtwork?: QueueArtworkContext;
  sourceInfo?: import("./sourceAudio").PlayerSourceInfo | null;
  route: ConfiguredSignalRoute | null;
  health: MpdHealth;
  playback: PlaybackStatus;
}

export interface AudioLevelFrame {
  /** When this frame is due on the screen: the FIFO read plus the wait for the sound. */
  pcmReadAtMs?: number;
  leftRms: number;
  rightRms: number;
  leftPeak: number;
  rightPeak: number;
  spectrum: number[];
}

export interface AnalyzerStatus {
  available: boolean;
  reason: string | null;
}

export interface QueueTrack {
  id: number;
  pos: number;
  file: string;
  title?: string;
  artist?: string;
  album?: string;
  duration?: number;
}

export interface AnalyzerOwner {
  host: "main" | "now-playing";
  sessionId: string;
  generation: number;
  leaseId?: string;
}
export interface AnalyzerEvent<T> { owner: AnalyzerOwner; data: T; }
