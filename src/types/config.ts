export type MusicSource = "local" | "plex" | "navidrome" | "jellyfin";
/** Jellyfin starts off: a file without it is the file of a version without it. */
export type EnabledSources = Record<Exclude<MusicSource, "jellyfin">, boolean> & { jellyfin?: boolean };

export type CoordinatedAudioMode = "direct" | "equalizer";

export interface AppConfig {
  coordinated_audio_mode?: CoordinatedAudioMode | null;
  dsd_to_pcm_authorized?: boolean | null;
  equipment_name?: string | null;
  interface_mode?: import("../utils/interfaceMode").InterfaceMode | null;
  /** Changed only through set_library_sort; an ordinary save keeps what is stored. */
  library_sort?: import("../utils/sourceSort").LibrarySort | null;
  usage_mode?: import("../utils/usageMode").UsageMode;
  experimental_features?: boolean;
  sources?: EnabledSources | null;
  first_run: boolean;
  alsa_device: string;
  direct_volume_choice?: { version: number; endpoint: string; dop_enabled: boolean } | null;
  direct_muted?: boolean;
  audio_output_type: "alsa" | "pipewire";
  local_folders: string[];
  online_artwork_enabled: boolean;
  plex_server_id?: string | null;
  plex_server_name?: string | null;
  /** Legacy initial route retained for configuration compatibility. */
  plex_url: string;
  plex_token: string;
  playback_mode: "http" | "local";
  local_mount_path: string;
  remote_share_path: string;
  dop_enabled: boolean;
  audio_buffer_size_kb: number;
  replay_gain: "off" | "track" | "album";
}

export type ConfigSavePhase = "preparing" | "removing" | "indexing" | "validating" | "completed" | "failed" | "uncertain";
export interface ConfigSaveOperation {
  id: string;
  phase: ConfigSavePhase;
  error: string | null;
  coverage?: import("../utils/indexCoverage").IndexCoverageReport;
  confirmed_playback?: boolean;
}
export type ConfigSaveWarning = "position_not_restored";
export type ConfigSaveResponse = { status: "completed"; warning?: ConfigSaveWarning; confirmedLocalFolders?: string[] } | { status: "accepted"; operation: ConfigSaveOperation };

export interface QueueClearAuthorization {
  confirmed: true;
  binding: string;
}
