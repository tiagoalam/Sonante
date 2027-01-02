import { ConnectionBudget, type ConnectionKind, type RequestRole } from "./remoteConnections.ts";
import type { RemoteFolderProblem } from "./remoteDevice.ts";
import { validAudio, validFolderProblems, validPower, validSleep, type PowerAction, type RemoteAudio, type RemotePower, type RemoteSleep, type SleepMinutes } from "./remoteDevice.ts";
import type { EqPreset, EquipmentProfile, Protection } from "../../../src/types/equalizer";

export type RemoteErrorCode =
  | "unauthorized"
  | "invalid"
  | "origin"
  | "pairing_closed"
  | "pairing_failed"
  | "device_limit"
  | "busy"
  | "changed"
  | "audio_changed"
  | "audio_playing"
  | "audio_rejected"
  | "screen_changed"
  | "screen_communication"
  | "desktop_required"
  | "unavailable"
  | "artwork_missing"
  | "source_session"
  | "source_offline"
  | "nothing_playable"
  | "track_unavailable"
  | "cancelled";

export class RemoteApiError extends Error {
  readonly code: RemoteErrorCode;

  constructor(code: RemoteErrorCode) {
    super(code);
    this.name = "RemoteApiError";
    this.code = code;
  }
}

export type PlaybackOptions = { repeat: boolean; single: "off" | "on" | "oneshot"; random: boolean };
export type OutputTransport = { kind: "pcm" | "native_dsd" | "dop"; source_rate: number; output_rate: number; channels: number; epoch: number };

export const screenLayouts = ["cover", "vu", "spectrum", "technical", "lyrics"] as const;
export type ScreenLayout = typeof screenLayouts[number];

/** The computer's bit-perfect badge, repeated as it is; absent before Sonante 0.9.5 and in doubt. */
export type RemoteBitPerfect = {
  server: boolean; bits: number; rate: number; output_format: string;
  device_model: string; usb_controller: string; engine: string;
};

export interface RemoteServerSkip { server: string; sign_in: boolean; count: number }
export type RemoteNotice = { id: number } & (
  | { kind: "server_skipped" | "server_refused" | "queue_refused"; servers: RemoteServerSkip[] }
  | { kind: "tracks_failed"; title: string; count: number }
  | { kind: "continued"; album: string; artist: string }
);

export type RemoteSnapshot = {
  bit_perfect?: RemoteBitPerfect;
  /** `vu` and `spectrum` are the drawings in use; absent before Sonante 0.9.4. */
  screen?: { layout: ScreenLayout | null; revision: string; confirmation?: string | null; vu?: string; spectrum?: string };
  opening?: boolean;
  notice?: RemoteNotice | null;
  playback_error?: { code: "output_busy" | "output_unavailable" | "format_unsupported" | "dop_unsupported" | "dsd_conversion_requires_authorization" | "playback_error" | "queue_uncertain" | "persistence_failed" } | null;
  schema: 1;
  available: boolean;
  state: "play" | "pause" | "stop" | "";
  elapsed: number;
  sound_delay_ms?: number;
  age_ms?: number;
  duration: number;
  media: string;
  title: string;
  artist: string;
  album: string;
  source: string;
  audio_format: string;
  index: number | null;
  volume: number;
  muted: boolean;
  shared_mute_context?: string;
  volume_writable: boolean;
  playback_options?: PlaybackOptions | null;
  output_transport?: OutputTransport | null;
  sleep?: RemoteSleep;
  power?: RemotePower;
  audio?: RemoteAudio;
  /** A network folder of music was not mounted in time when Sonante opened with the system. */
  folders_missing?: boolean;
  /** Changes when the PC gains or loses a music folder; absent before Sonante 0.9.4. */
  capabilities_revision?: number;
  folder_problems?: RemoteFolderProblem[];
};

export type QueueTrack = {
  index: number;
  occurrence?: string;
  title: string;
  artist: string;
  album: string;
  duration: number | null;
  artwork?: string | null;
};

export type QueuePage = {
  revision: string;
  total: number;
  offset: number;
  tracks: QueueTrack[];
  protected_index?: number | null;
};

export type LibrarySource = { id: string; name: string; trackCount: number | null; capabilities?: string[] };
export type LibraryArtist = { name: string; id?: string; trackCount?: number; albumCount?: number | null };
export type LibraryArtistReference = { name: string; id: string; /** The album credit, when it joins this artist and others. */ credit?: string };
export type LibraryFolder = { id: string; name: string };
export type LibraryAlbum = {
  id: string;
  title: string;
  artist: string;
  artists: string[];
  artistRefs?: LibraryArtistReference[];
  year: string | null;
  genres: string[];
  sourceId: string | null;
  sourceName: string | null;
  trackCount: number | null;
  artwork: string;
  playable: boolean;
  preparation?: "sacd";
  queueable?: boolean;
  playlistable?: boolean;
  favorite?: boolean;
};
export type LibraryTrack = {
  index: number;
  id?: string;
  disc: number;
  title: string;
  artist: string;
  album: string;
  duration: number | null;
};
export type PersonalCollection = { id: string; name: string };
export type PersonalCollectionMember = {
  id: string;
  title: string;
  artist: string;
  source: "Local" | "Plex" | "Subsonic" | "Jellyfin";
  status: "available" | "unavailable" | "unresolved";
  album: LibraryAlbum | null;
};
export type PersonalCollectionDetail = PersonalCollection & LibraryPage<PersonalCollectionMember> & { revision: string };

export type LibraryPage<T> = { items: T[]; offset: number; limit: number; total: number; unavailable?: string[] };
export type LibrarySearchTrack = { album: string; index: number; title: string; artist: string; albumTitle: string; duration: number | null };
export type RecentListening = { title: string; artist: string; album: string; source: string; playedAt: number; selection: string | null };
export type LibrarySearch = {
  artists: LibraryArtist[];
  albums: LibraryAlbum[];
  tracks: LibrarySearchTrack[];
  limited: boolean;
};
export type RemoteCapabilities = {
  serverName: string;
  equipmentMode?: "desktop" | "appliance" | "unknown";
  desktopVersion: string;
  protocolVersion: string;
  features: Record<string, boolean>;
  sources: LibrarySource[];
  /** Configured sources that did not answer; absent before Sonante 0.9.1. */
  unavailableSources?: string[];
};
export type RemotePlaylist = { id: string; name: string; trackCount: number; playableCount: number; updatedAt: number };
export type RemotePlaylistTrack = { id: string; index: number; title: string; artist: string; album: string; duration: number | null; source: string; playable: boolean };
export type RemotePlaylistDetail = { id: string; name: string; revision: string; updatedAt: number; offset: number; limit: number; total: number; items: RemotePlaylistTrack[] };
export type RadioChoice = { name: string; stationcount: number };
export type RadioFilters = { countries: RadioChoice[]; genres: RadioChoice[] };
export type RadioStation = { id: string; name: string; countryCode: string; tags: string[]; codec: string; bitrate: number; manual: boolean; favorite: boolean };
export type RadioPage = { items: RadioStation[]; offset: number; limit: number; total?: number; hasMore?: boolean };
export type SignalPathDetails = {
  inputFormat?: string;
  transport?: OutputTransport;
  confirmedAccess?: "shared" | "exclusive";
  confirmedDestination?: "system_default" | "device";
  equalizer?: true;
  output?: { format: string; rate: number; channels: number };
};

export type AudioPresetRef = { kind: "built_in" | "user"; id: string };
export type RemoteAudioMode = "direct" | "shared" | "equalizer";
export type RemoteEqComparison = {
  token: string;
  side: "reference" | "equalized";
  source: EqPreset;
  effective_gain_db: number;
  interrupted: boolean;
};
export type RemoteEquipmentPresetEdit = "add" | "remove" | "prefer";
export type RemoteHeadphone = { headphone: string; tune: string; preset: string };
type AudioControls = {
  modeRevision: string | null;
  applyRevision: string | null;
  compareRevision?: string | null;
  appliedSelected: boolean;
  presetRevision: string;
  /** Names only; absent in an older Sonante. */
  headphone?: RemoteHeadphone | null;
  /** The one a preset took out of use, offered until Sonante closes. */
  lastHeadphone?: RemoteHeadphone | null;
  selectedPreset: AudioPresetRef;
  presets: { reference: AudioPresetRef; name: string }[];
  builtIns?: EqPreset[];
  userPresets?: EqPreset[];
  equipmentProfiles?: EquipmentProfile[];
  runtime?: { applied: EqPreset | null; verified: boolean; inPath: boolean | null; protection: Protection | null; comparison?: RemoteEqComparison | null };
};
export type RemoteAudioControls = AudioControls;
export type RemoteAudioInfo = {
  mode?: RemoteAudioMode | null;
  outputDevice?: string | null;
  controls?: AudioControls | null;
  health: string;
  playbackConsistent: boolean;
  inputFormat: string | null;
  playbackOptions: PlaybackOptions | null;
  route: null | { state: string | null; operation: string | null; configuredAccess: string | null; confirmedAccess: string | null; confirmedDestination: string | null; confirmedProcessing: string | null; pcmAcquired: boolean; exclusiveAccessConfirmed: boolean; diagnostic: string | null };
  dsp: null | { phase: string; inPath: boolean; verified: boolean; profile: string | null };
  signalPath: string | null;
  signalPathDetails?: SignalPathDetails | null;
};

export type RemoteCommand =
  | { action: "audio_equalizer" | "audio_apply_preset" | "audio_headphone"; revision: string }
  | { action: "audio_apply_draft"; revision: string; preset: EqPreset }
  | { action: "audio_compare"; revision: string; side: "reference" | "equalized" | "finish"; token: string | null }
  | { action: "audio_equipment_preset"; revision: string; id: string; edit: RemoteEquipmentPresetEdit; reference: AudioPresetRef | null }
  | { action: "audio_preset"; revision: string; reference: AudioPresetRef }
  | { action: "audio_preset_create"; revision: string; name: string; source: AudioPresetRef | null; preset: EqPreset }
  | { action: "audio_preset_update"; revision: string; id: string; preset: EqPreset }
  | { action: "screen_layout"; layout: ScreenLayout; revision: string; intent: string; model?: string }
  | { action: "play" | "pause" | "next" | "previous"; media: string }
  | { action: "seek"; media: string; seconds: number }
  | { action: "volume"; value: number }
  | { action: "shared_mute"; muted: boolean; context: string }
  | { action: "queue_play"; index: number; revision: string }
  | { action: "queue_remove" | "queue_next"; occurrence: string; revision: string }
  | { action: "queue_clear"; revision: string }
  | { action: "queue_move"; occurrence: string; target: string; revision: string }
  | ({ action: "queue_add"; album: string; placement: "end" | "next"; revision: string } & TrackSelection)
  | { action: "toggle_random" | "cycle_repeat"; expected: PlaybackOptions }
  | { action: "sleep_timer"; minutes: SleepMinutes | null; until?: "track" | "disc"; revision: number }
  | { action: "audio_retry" }
  | { action: "output"; target: "direct" | "shared" | "equalizer" | "confirm_direct"; device: string | null; revision: string }
  | { action: "music_folder"; key: string; operation: "use" | "remove" }
  | { action: "power"; operation: PowerAction; ticket: string };

function validAudioControls(value: AudioControls | null | undefined): boolean {
  if (value == null) return true;
  const ref = (value: AudioPresetRef | null | undefined) => !!value
    && (value.kind === "built_in" || value.kind === "user")
    && typeof value.id === "string" && /^[a-z0-9_-]{1,96}$/i.test(value.id);
  const hash = (value: string | null) => typeof value === "string" && /^[a-f0-9]{64}$/i.test(value);
  const headphone = (value: RemoteHeadphone | null | undefined) => value == null
    || [value.headphone, value.tune].every((name) => typeof name === "string" && name.length > 0 && Array.from(name).length <= 128)
      && typeof value.preset === "string" && /^hp-[a-z0-9_-]{1,96}$/iu.test(value.preset);
  return headphone(value.headphone) && headphone(value.lastHeadphone)
    && (value.modeRevision === null || hash(value.modeRevision))
    && (value.applyRevision === null || hash(value.applyRevision))
    && (value.compareRevision === undefined || value.compareRevision === null || hash(value.compareRevision))
    && typeof value.appliedSelected === "boolean"
    && hash(value.presetRevision) && ref(value.selectedPreset)
    && Array.isArray(value.presets) && value.presets.length <= 128
    && value.presets.every(preset => !!preset && ref(preset.reference) && typeof preset.name === "string" && preset.name.length <= 128)
    && (value.builtIns === undefined || Array.isArray(value.builtIns) && value.builtIns.length <= 128 && value.builtIns.every(validEqPreset))
    && (value.userPresets === undefined || Array.isArray(value.userPresets) && value.userPresets.length <= 128 && value.userPresets.every(validEqPreset))
    && (value.equipmentProfiles === undefined || Array.isArray(value.equipmentProfiles) && value.equipmentProfiles.length <= 128 && value.equipmentProfiles.every(validEquipmentProfile))
    && (value.runtime === undefined || !!value.runtime && (value.runtime.applied === null || validEqPreset(value.runtime.applied))
      && typeof value.runtime.verified === "boolean" && (value.runtime.inPath === null || typeof value.runtime.inPath === "boolean")
      && (value.runtime.protection === null || validProtection(value.runtime.protection))
      && (value.runtime.comparison === undefined || value.runtime.comparison === null || !!value.runtime.comparison
        && typeof value.runtime.comparison.token === "string" && value.runtime.comparison.token.length <= 45
        && /^cmp_[0-9]+_[0-9]+$/u.test(value.runtime.comparison.token)
        && ["reference", "equalized"].includes(value.runtime.comparison.side)
        && validEqPreset(value.runtime.comparison.source) && Number.isFinite(value.runtime.comparison.effective_gain_db)
        && typeof value.runtime.comparison.interrupted === "boolean"));
}

function validEqPreset(value: unknown): value is EqPreset {
  if (!value || typeof value !== "object") return false;
  const preset = value as EqPreset;
  return typeof preset.id === "string" && /^[A-Za-z0-9_-]{1,96}$/u.test(preset.id)
    && typeof preset.name === "string" && preset.name.trim().length > 0 && preset.name.length <= 80
    && Number.isFinite(preset.preamp_db) && preset.preamp_db >= -24 && preset.preamp_db <= 12
    && Array.isArray(preset.bands) && preset.bands.length === 10
    && new Set(preset.bands.map((band) => band?.id)).size === 10
    && preset.bands.every((band) => !!band && typeof band.id === "string" && /^[A-Za-z0-9_-]{1,96}$/u.test(band.id)
      && typeof band.enabled === "boolean" && ["peak", "low_shelf", "high_shelf"].includes(band.filter_type)
      && Number.isFinite(band.frequency_hz) && band.frequency_hz >= 20 && band.frequency_hz <= 20_000
      && Number.isFinite(band.gain_db) && band.gain_db >= -15 && band.gain_db <= 15
      && Number.isFinite(band.q) && band.q >= 0.1 && band.q <= 30);
}

function validProtection(value: Protection): boolean {
  return !!value && [value.requested_preamp_db, value.effective_preamp_db, value.attenuation_db,
    value.filter_bound_db, value.resampler_bound_db, value.ceiling_db].every(Number.isFinite);
}

function validEquipmentProfile(value: unknown): value is EquipmentProfile {
  if (!value || typeof value !== "object") return false;
  const profile = value as EquipmentProfile;
  const reference = (item: unknown) => !!item && typeof item === "object"
    && ((item as AudioPresetRef).kind === "built_in" || (item as AudioPresetRef).kind === "user")
    && typeof (item as AudioPresetRef).id === "string" && /^[A-Za-z0-9_-]{1,96}$/u.test((item as AudioPresetRef).id);
  return typeof profile.id === "string" && profile.id.length <= 128 && typeof profile.name === "string" && profile.name.length <= 128
    && ["headphones", "speakers", "other"].includes(profile.category)
    && (profile.manufacturer === null || typeof profile.manufacturer === "string" && profile.manufacturer.length <= 128)
    && (profile.opra_vendor_id === null || typeof profile.opra_vendor_id === "string" && profile.opra_vendor_id.length <= 128)
    && (profile.opra_product_id === null || typeof profile.opra_product_id === "string" && profile.opra_product_id.length <= 128)
    && Array.isArray(profile.presets) && profile.presets.length <= 128 && profile.presets.every(reference)
    && (profile.preferred_preset === null || reference(profile.preferred_preset));
}

export type TrackSelection = { index?: never; track?: never } | { index: number; track: string };

export type PlaylistEdit =
  | { action: "create"; name: string }
  | { action: "rename"; playlist: string; revision: string; name: string }
  | { action: "delete"; playlist: string; revision: string; confirmed: true }
  | { action: "remove"; playlist: string; revision: string; item: string }
  | { action: "move"; playlist: string; revision: string; item: string; target: string }
  | ({ action: "add"; playlist: string; revision: string; album: string } & TrackSelection);

export type CollectionEdit =
  | { action: "add"; collection: string; album: string }
  | { action: "move"; collection: string; revision: string; item: string; target: string }
  | { action: "remove"; collection: string; revision: string; item: string; confirmed: true };

type Fetcher = (input: RequestInfo | URL, init?: RequestInit) => Promise<Response>;
type RequestLane = "essential" | "background" | "source";
type PendingRemoteFetch = {
  lane: RequestLane;
  command: boolean;
  path: string;
  controller: AbortController;
  execute: (kind: ConnectionKind) => Promise<Response>;
  resolve: (response: Response) => void;
  reject: (error: unknown) => void;
  onAbort: () => void;
};

const TOKEN = /^[a-f0-9]{64}$/u;
const MEDIA_KEY = /^[a-f0-9]{64}$/u;
const QUEUE_REVISION = /^q1:[a-f0-9]{64}$/u;
const IMAGE_TYPES = new Set(["image/png", "image/jpeg", "image/webp", "image/gif"]);
const PUBLIC_ERRORS = new Set<RemoteErrorCode>([
  "unauthorized",
  "invalid",
  "origin",
  "pairing_closed",
  "pairing_failed",
  "device_limit",
  "busy",
  "changed",
  "audio_changed",
  "audio_playing",
  "audio_rejected",
  "screen_changed",
  "desktop_required",
  "unavailable",
  "artwork_missing",
  "source_session",
  "source_offline",
  "nothing_playable",
  "track_unavailable",
]);
const ALLOWED_PATH =
  /^\/api\/v1\/(?:state|lyrics|output|pair|control|queue\?offset=\d{1,6}|artwork\/[a-f0-9]{64}|queue-artwork\/[a-f0-9]{64}|library\/(?:sources|capabilities|audio|albums(?:\?[^#]{1,256}|\/[a-f0-9]{64})|folders\?[^#]{1,256}|artists\?[^#]{1,256}|genres\?[^#]{1,256}|years\?[^#]{1,256}|search\?[^#]{1,256}|favorites\?[^#]{1,256}|history(?:\?[^#]{1,32}|\/play)|explore\?[^#]{1,256}|rediscovery\?source=local|current-navigation\?[^#]{1,128}|album-artwork\/[a-f0-9]{64}|play|favorites\/toggle|personal-collections(?:\/edit|\/play|\?offset=\d{1,6}&limit=36|\/[a-f0-9]{64}\?offset=\d{1,6}&limit=8)|playlists(?:\?[^#]{1,256}|\/[a-f0-9]{64}(?:\?[^#]{1,256})?|\/(?:play|edit))|radio\/(?:filters|favorites(?:\?[^#]{1,256})?|search\?[^#]{1,256}|play|favorite)))$/u;

function artworkDiagnostic(source: string, stage: string, values: Record<string, string | number>): void {
  try {
    if (globalThis.localStorage?.getItem("sonante.remote.artworkDiagnostics") !== "1") return;
    console.debug("[RemoteArtwork]", { source, stage, ...values });
  } catch { /* diagnostics stay unavailable in restricted storage contexts */ }
}

function requestCategory(path: string): string {
  const endpoint = path.split("?", 1)[0];
  if (endpoint === "/api/v1/state") return "state";
  if (endpoint === "/api/v1/control" || endpoint.startsWith("/api/v1/queue")) return "control";
  if (endpoint.includes("artwork")) return "artwork";
  if (endpoint.startsWith("/api/v1/library/")) return "library";
  return "other";
}

function remoteConnectionDiagnostic(event: string, values: Record<string, string | number>): void {
  try {
    if (globalThis.localStorage?.getItem("sonante.remote.connectionDiagnostics") !== "1") return;
    console.debug("[RemoteConnection]", { event, ...values });
  } catch { /* diagnostics remain opt-in when storage is available */ }
}

function requestLane(path: string, hasBody: boolean, apart = false): RequestLane {
  const endpoint = path.split("?", 1)[0];
  if (hasBody || endpoint === "/api/v1/state" || endpoint === "/api/v1/control"
    || endpoint.startsWith("/api/v1/queue")) return "essential";
  // The Home's reads of one server, which may take long or never answer, go apart from the rest so
  // that they hold nothing else back; three, to leave the browser a connection for the essential.
  return apart ? "source" : "background";
}

export class RemoteApiClient {
  /** Told after the server confirms a favorite, so that lists kept in memory follow it. */
  onFavorite: ((album: string, favorite: boolean) => void) | null = null;
  private readonly fetcher: Fetcher;
  private readonly timeoutMs: number;
  private token = "";
  private closed = false;
  private readonly requests = new Set<AbortController>();
  /** When each read began, to give up the ones a lost network left behind. */
  private readonly reading = new Map<AbortController, { since: number; giveUp: () => void }>();
  private readonly pendingFetches: PendingRemoteFetch[] = [];
  private readonly connections: ConnectionBudget;
  private activeFetches = 0;
  private activeBackgroundFetches = 0;
  private activeSourceFetches = 0;
  private confirmation: { token: string; refused: Promise<boolean> } | null = null;

  constructor(
    fetcher: Fetcher = globalThis.fetch.bind(globalThis),
    timeoutMs = 15_000,
    connections = new ConnectionBudget(),
  ) {
    this.fetcher = fetcher;
    this.connections = connections;
    this.timeoutMs = timeoutMs;
  }

  setToken(value: string): void {
    this.token = TOKEN.test(value) ? value : "";
    this.abortRequests();
  }

  networkLost(): void { this.connections.networkLost(); }
  networkBack(): void { this.connections.networkBack(); this.pumpFetches(); }

  /** Whether the PC answers a plain request, of the kind that loads the page. */
  async answers(): Promise<boolean> {
    if (!this.connections.mayProbe) return false;
    const ended = this.connections.begin("command", "same-origin");
    const controller = new AbortController();
    const timer = globalThis.setTimeout(() => { ended(null); controller.abort(); }, 5_000);
    try {
      const response = await this.fetcher("/", { signal: controller.signal, cache: "no-store", credentials: "same-origin" });
      ended(true);
      return response.status === 200;
    } catch { ended(false); return false; }
    finally { globalThis.clearTimeout(timer); }
  }

  /** Gives up the reads older than this. Commands are left alone: giving one up does not undo it. */
  abortStale(olderThan: number, now = Date.now()): void {
    for (const { since, giveUp } of [...this.reading.values()]) if (now - since >= olderThan) giveUp();
  }

  async pair(code: string, name: string): Promise<string> {
    const result = await this.requestJson("/api/v1/pair", { code, name });
    if (
      !result ||
      typeof result !== "object" ||
      (result as { schema?: unknown }).schema !== 1 ||
      typeof (result as { token?: unknown }).token !== "string" ||
      !TOKEN.test((result as { token: string }).token)
    ) {
      throw new RemoteApiError("unavailable");
    }
    return (result as { token: string }).token;
  }

  async getState(signal?: AbortSignal): Promise<RemoteSnapshot> {
    const raw = await this.requestJson("/api/v1/state", undefined, signal);
    return parseRemoteSnapshot(raw);
  }

  /** Output of the PC: confirmed mode, devices present and the last change. */
  async getOutput(signal?: AbortSignal): Promise<unknown> {
    return this.requestJson("/api/v1/output", undefined, signal);
  }

  /** Lyrics of the current track: the PC decides which track and where to look. */
  async getLyrics(signal?: AbortSignal): Promise<unknown> {
    return this.requestJson("/api/v1/lyrics", undefined, signal);
  }

  async getQueue(offset: number, signal?: AbortSignal): Promise<QueuePage> {
    if (!Number.isSafeInteger(offset) || offset < 0 || offset >= 100_000) {
      throw new RemoteApiError("invalid");
    }
    const raw = await this.requestJson("/api/v1/queue?offset=" + offset, undefined, signal);
    return parseQueuePage(raw);
  }

  async getArtwork(key: string, signal?: AbortSignal): Promise<Blob> {
    if (!MEDIA_KEY.test(key)) throw new RemoteApiError("invalid");
    return this.requestImage("/api/v1/artwork/" + key, signal);
  }

  async getQueueArtwork(key: string, signal?: AbortSignal): Promise<Blob> {
    if (!MEDIA_KEY.test(key)) throw new RemoteApiError("invalid");
    return this.requestImage("/api/v1/queue-artwork/" + key, signal);
  }

  async getLibrarySources(signal?: AbortSignal): Promise<LibrarySource[]> {
    const raw = await this.requestJson("/api/v1/library/sources", undefined, signal);
    const items = (raw as { items?: unknown } | null)?.items;
    if (!Array.isArray(items) || items.length > 64) throw new RemoteApiError("unavailable");
    return items.map(parseLibrarySource);
  }

  async getCapabilities(signal?: AbortSignal): Promise<RemoteCapabilities> {
    const raw = await this.requestJson("/api/v1/library/capabilities", undefined, signal) as RemoteCapabilities | null;
    if (!raw || typeof raw.serverName !== "string" || typeof raw.desktopVersion !== "string"
      || typeof raw.protocolVersion !== "string" || !raw.features || typeof raw.features !== "object"
      || !Array.isArray(raw.sources) || raw.sources.length > 64) throw new RemoteApiError("unavailable");
    return { ...raw, sources: raw.sources.map(parseLibrarySource), unavailableSources: sourceNames(raw.unavailableSources) };
  }

  async getLibraryAlbums(source: string | null, offset = 0, signal?: AbortSignal, filters: { artist?: string; genre?: string; folder?: string; year?: string; sort?: string } = {}): Promise<LibraryPage<LibraryAlbum>> {
    return this.getLibraryPage<LibraryAlbum>("albums", source, offset, signal, parseLibraryAlbum, filters);
  }

  async getLibraryYears(source: string | null, offset = 0, signal?: AbortSignal): Promise<LibraryPage<{ year: string; count: number }>> {
    const safeOffset = validateOffset(offset);
    const params = new URLSearchParams({ source: source ? parseSource(source) : "local", offset: String(safeOffset), limit: "36" });
    const raw = await this.requestJson(`/api/v1/library/years?${params}`, undefined, signal) as LibraryPage<unknown> | null;
    if (!raw || raw.offset !== safeOffset || raw.limit !== 36 || !Number.isSafeInteger(raw.total) || raw.total < 0 || raw.total > 10_000 || !Array.isArray(raw.items) || raw.items.length > 36) throw new RemoteApiError("unavailable");
    const items = raw.items.map((value) => {
      const item = value as { year?: unknown; count?: unknown } | null;
      if (!item || typeof item.year !== "string" || (item.year !== "unknown" && !/^\d{4}$/u.test(item.year)) || !Number.isSafeInteger(item.count) || (item.count as number) < 0 || (item.count as number) > 10_000_000) throw new RemoteApiError("unavailable");
      return { year: item.year, count: item.count as number };
    });
    return { items, offset: safeOffset, limit: 36, total: raw.total };
  }

  async getLocalFolders(parent?: string, offset = 0, signal?: AbortSignal, source: string | null = null): Promise<LibraryPage<LibraryFolder>> {
    const safeOffset = validateOffset(offset);
    if (parent !== undefined && !MEDIA_KEY.test(parent)) throw new RemoteApiError("invalid");
    const localSource = source === null ? "local" : parseSource(source);
    if (localSource !== "local" && !localSource.startsWith("sqlite-")) throw new RemoteApiError("invalid");
    const params = new URLSearchParams({ source: localSource, offset: String(safeOffset), limit: "50" });
    if (parent) params.set("parent", parent);
    const raw = await this.requestJson(`/api/v1/library/folders?${params}`, undefined, signal) as LibraryPage<unknown> | null;
    if (!raw || raw.offset !== safeOffset || raw.limit !== 50 || !Number.isSafeInteger(raw.total) || !Array.isArray(raw.items) || raw.items.length > 50) throw new RemoteApiError("unavailable");
    return { ...raw, items: raw.items.map((item) => {
      if (!item || typeof item !== "object" || typeof (item as LibraryFolder).id !== "string" || !MEDIA_KEY.test((item as LibraryFolder).id) || typeof (item as LibraryFolder).name !== "string") throw new RemoteApiError("unavailable");
      return { id: (item as LibraryFolder).id, name: (item as LibraryFolder).name.slice(0, 128) };
    }) };
  }

  async getLibraryArtists(source: string | null, offset = 0, signal?: AbortSignal): Promise<LibraryPage<LibraryArtist>> {
    return this.getLibraryPage("artists", source, offset, signal, parseArtist);
  }

  async getLibraryGenres(source: string | null, offset = 0, signal?: AbortSignal): Promise<LibraryPage<string>> {
    return this.getLibraryPage("genres", source, offset, signal, (value) => {
      if (typeof value !== "string") throw new RemoteApiError("unavailable");
      return value;
    });
  }

  async getLibraryFavorites(offset = 0, signal?: AbortSignal, source = "all", apart = false): Promise<LibraryPage<LibraryAlbum>> {
    if (!Number.isSafeInteger(offset) || offset < 0 || offset >= 100_000) throw new RemoteApiError("invalid");
    if (!["all", "desktop", "local", "plex", "navidrome", "jellyfin"].includes(source)) throw new RemoteApiError("invalid");
    const raw = await this.requestJson(`/api/v1/library/favorites?source=${source}&offset=${offset}&limit=36`, undefined, signal, apart);
    const value = raw as { items?: unknown; offset?: unknown; limit?: unknown; total?: unknown; unavailable?: unknown } | null;
    if (!value || !Array.isArray(value.items) || value.offset !== offset || value.limit !== 36 || !Number.isSafeInteger(value.total)) throw new RemoteApiError("unavailable");
    return { items: value.items.map(parseLibraryAlbum), offset, limit: 36, total: value.total as number, unavailable: sourceNames(value.unavailable) };
  }

  async toggleFavorite(album: string, enabled: boolean, signal?: AbortSignal): Promise<boolean> {
    const key = parseMediaKey(album);
    const raw = await this.requestJson("/api/v1/library/favorites/toggle", { album: key, enabled }, signal) as { accepted?: unknown; favorite?: unknown } | null;
    if (!raw || raw.accepted !== true || raw.favorite !== enabled) throw new RemoteApiError("unavailable");
    this.onFavorite?.(key, enabled);
    return enabled;
  }

  async getCurrentNavigation(media: string, signal?: AbortSignal): Promise<{ album: LibraryAlbum | null }> {
    if (!MEDIA_KEY.test(media)) throw new RemoteApiError("invalid");
    const raw = await this.requestJson(`/api/v1/library/current-navigation?media=${media}`, undefined, signal) as { album?: unknown } | null;
    if (!raw) throw new RemoteApiError("unavailable");
    return { album: raw.album == null ? null : parseLibraryAlbum(raw.album) };
  }

  async getRecentListening(limit = 6, signal?: AbortSignal): Promise<RecentListening[]> {
    if (!Number.isSafeInteger(limit) || limit < 1 || limit > 8) throw new RemoteApiError("invalid");
    const raw = await this.requestJson(`/api/v1/library/history?limit=${limit}`, undefined, signal) as { items?: unknown } | null;
    if (!raw || !Array.isArray(raw.items) || raw.items.length > limit) throw new RemoteApiError("unavailable");
    return raw.items.map((value) => {
      const item = value as RecentListening | null;
      if (!item || ![item.title, item.artist, item.album, item.source].every((field) => typeof field === "string" && field.length <= 256)
        || !["Local", "Plex", "Subsonic", "Jellyfin"].includes(item.source) || !Number.isSafeInteger(item.playedAt) || item.playedAt < 0 || item.playedAt > 8_640_000_000_000_000) throw new RemoteApiError("unavailable");
      return { title: item.title, artist: item.artist, album: item.album, source: item.source, playedAt: item.playedAt,
        selection: item.selection == null ? null : parseMediaKey(item.selection) };
    });
  }

  async playRecentListening(selection: string, signal?: AbortSignal): Promise<void> {
    const result = await this.requestJson("/api/v1/library/history/play", {
      selection: parseMediaKey(selection),
    }, signal) as { accepted?: unknown } | null;
    if (result?.accepted !== true) throw new RemoteApiError("unavailable");
  }

  async getPersonalCollections(offset = 0, signal?: AbortSignal): Promise<LibraryPage<PersonalCollection>> {
    return this.getPage("/api/v1/library/personal-collections", offset, signal, parsePersonalCollection);
  }

  async getPersonalCollection(id: string, offset = 0, signal?: AbortSignal): Promise<PersonalCollectionDetail> {
    const key = parseMediaKey(id);
    const limit = 8;
    const raw = await this.requestJson(
      `/api/v1/library/personal-collections/${key}?offset=${validateOffset(offset)}&limit=${limit}`, undefined, signal,
    ) as PersonalCollectionDetail | null;
    if (!raw || raw.id !== key || !MEDIA_KEY.test(raw.revision) || raw.offset !== offset || raw.limit !== limit
      || !Number.isSafeInteger(raw.total) || raw.total < 0 || !Array.isArray(raw.items) || raw.items.length > limit) {
      throw new RemoteApiError("unavailable");
    }
    return { ...parsePersonalCollection(raw), revision: raw.revision, offset, limit, total: raw.total,
      items: raw.items.map(parsePersonalCollectionMember) };
  }

  /** How many records and tracks stayed out. */
  async playPersonalCollection(collection: string, revision: string, signal?: AbortSignal): Promise<{ skipped: number; albums: number }> {
    const raw = await this.requestJson("/api/v1/library/personal-collections/play", { collection: parseMediaKey(collection), revision: parseMediaKey(revision) }, signal) as { accepted?: unknown; skippedCount?: unknown; unavailableAlbums?: unknown } | null;
    if (raw?.accepted !== true) throw new RemoteApiError("unavailable");
    const count = (value: unknown) => Number.isSafeInteger(value) && Number(value) > 0 ? Number(value) : 0;
    return { skipped: count(raw.skippedCount), albums: count(raw.unavailableAlbums) };
  }

  /** False when an album was already in the collection. */
  async editPersonalCollection(command: CollectionEdit, signal?: AbortSignal): Promise<boolean> {
    parseMediaKey(command.collection);
    if (command.action === "add") parseMediaKey(command.album);
    else {
      parseMediaKey(command.revision);
      parseMediaKey(command.item);
      if (command.action === "move") parseMediaKey(command.target);
    }
    const raw = await this.requestJson("/api/v1/library/personal-collections/edit", command, signal) as { accepted?: unknown; added?: unknown } | null;
    if (raw?.accepted !== true || typeof raw.added !== "boolean") throw new RemoteApiError("unavailable");
    return raw.added;
  }

  async getPlaylists(offset = 0, signal?: AbortSignal): Promise<LibraryPage<RemotePlaylist>> {
    const page = await this.getPage("/api/v1/library/playlists", offset, signal, parseRemotePlaylist);
    return page;
  }

  async getPlaylist(id: string, offset = 0, signal?: AbortSignal): Promise<RemotePlaylistDetail> {
    const key = parseMediaKey(id);
    const path = `/api/v1/library/playlists/${key}?offset=${validateOffset(offset)}&limit=36`;
    const raw = await this.requestJson(path, undefined, signal) as RemotePlaylistDetail | null;
    if (!raw || raw.id !== key || !/^[a-f0-9]{64}$/u.test(raw.revision) || typeof raw.name !== "string"
      || !Number.isSafeInteger(raw.updatedAt) || raw.offset !== offset || raw.limit !== 36
      || !Number.isSafeInteger(raw.total) || !Array.isArray(raw.items) || raw.items.length > 36) throw new RemoteApiError("unavailable");
    return { ...raw, items: raw.items.map(parsePlaylistTrack) };
  }

  async playPlaylist(id: string, revision: string, index?: number, signal?: AbortSignal): Promise<number> {
    const key = parseMediaKey(id);
    if (!/^[a-f0-9]{64}$/u.test(revision) || (index !== undefined && (!Number.isSafeInteger(index) || index < 0 || index >= 500))) throw new RemoteApiError("invalid");
    const raw = await this.requestJson("/api/v1/library/playlists/play", { playlist: key, revision, index }, signal) as { accepted?: unknown; skippedCount?: unknown } | null;
    if (!raw || raw.accepted !== true) throw new RemoteApiError("unavailable");
    // An older Sonante refused the whole list instead; it has no tracks to report.
    return Number.isSafeInteger(raw.skippedCount) && Number(raw.skippedCount) > 0 ? Number(raw.skippedCount) : 0;
  }

  async editPlaylist(command: PlaylistEdit, signal?: AbortSignal): Promise<string> {
    if ("playlist" in command) {
      parseMediaKey(command.playlist);
      parseMediaKey(command.revision);
    }
    if ("name" in command && (!command.name.trim() || command.name.length > 128)) throw new RemoteApiError("invalid");
    if ("item" in command) parseMediaKey(command.item);
    if (command.action === "move") parseMediaKey(command.target);
    if (command.action === "add") {
      parseMediaKey(command.album);
      if (command.index !== undefined) {
        parseMediaKey(command.track);
        if (!Number.isSafeInteger(command.index) || command.index < 0 || command.index >= 500) throw new RemoteApiError("invalid");
      }
    }
    const raw = await this.requestJson("/api/v1/library/playlists/edit", command, signal) as { accepted?: unknown; id?: unknown } | null;
    if (!raw || raw.accepted !== true || typeof raw.id !== "string" || !MEDIA_KEY.test(raw.id)) {
      throw new RemoteApiError("unavailable");
    }
    return raw.id;
  }

  async getRadioFilters(signal?: AbortSignal): Promise<RadioFilters> {
    const raw = await this.requestJson("/api/v1/library/radio/filters", undefined, signal) as RadioFilters | null;
    if (!raw || !Array.isArray(raw.countries) || !Array.isArray(raw.genres) || raw.countries.length > 300 || raw.genres.length > 300) throw new RemoteApiError("unavailable");
    return { countries: raw.countries.map(parseRadioChoice), genres: raw.genres.map(parseRadioChoice) };
  }

  async getRadioFavorites(offset = 0, signal?: AbortSignal): Promise<LibraryPage<RadioStation>> {
    return this.getPage("/api/v1/library/radio/favorites", offset, signal, parseRadioStation);
  }

  async searchRadio(filters: { name?: string; country?: string; genre?: string; offset?: number }, signal?: AbortSignal): Promise<RadioPage> {
    const offset = validateOffset(filters.offset ?? 0);
    if (offset > 10_000 || offset % 40 !== 0) throw new RemoteApiError("invalid");
    const params = new URLSearchParams({ offset: String(offset) });
    if (filters.name?.trim()) params.set("name", filters.name.trim().slice(0, 120));
    if (filters.country && !/^[A-Z]{2}$/u.test(filters.country)) throw new RemoteApiError("invalid");
    if (filters.genre?.trim()) params.set("genre", filters.genre.trim().slice(0, 80));
    const path = `/api/v1/library/radio/search?${params}`;
    if (path.length > 256) throw new RemoteApiError("invalid");
    const raw = await this.requestJson(path, undefined, signal) as RadioPage | null;
    if (!raw || raw.offset !== offset || raw.limit !== 40 || !Array.isArray(raw.items) || raw.items.length > 40 || typeof raw.hasMore !== "boolean") throw new RemoteApiError("unavailable");
    return { ...raw, items: raw.items.map(parseRadioStation) };
  }

  async toggleRadioFavorite(station: string, enabled: boolean, signal?: AbortSignal): Promise<void> {
    const key = parseMediaKey(station);
    const raw = await this.requestJson("/api/v1/library/radio/favorite", { station: key, enabled }, signal) as { accepted?: unknown; favorite?: unknown } | null;
    if (!raw || raw.accepted !== true || raw.favorite !== enabled) throw new RemoteApiError("unavailable");
  }

  async playRadio(station: string, signal?: AbortSignal): Promise<void> {
    const key = parseMediaKey(station);
    const raw = await this.requestJson("/api/v1/library/radio/play", { station: key }, signal) as { accepted?: unknown } | null;
    if (!raw || raw.accepted !== true) throw new RemoteApiError("unavailable");
  }

  async getAudioInfo(signal?: AbortSignal): Promise<RemoteAudioInfo> {
    const raw = await this.requestJson("/api/v1/library/audio", undefined, signal) as RemoteAudioInfo | null;
    if (!raw || typeof raw.health !== "string" || typeof raw.playbackConsistent !== "boolean"
      || (raw.inputFormat !== null && typeof raw.inputFormat !== "string")
      || (raw.playbackOptions !== null && typeof raw.playbackOptions !== "object")
      || (raw.route !== null && typeof raw.route !== "object")
      || (raw.dsp !== null && typeof raw.dsp !== "object")
      || (raw.signalPath !== null && typeof raw.signalPath !== "string")
      || (raw.mode != null && !["direct", "shared", "equalizer"].includes(raw.mode))
      || (raw.outputDevice != null && typeof raw.outputDevice !== "string")
      || !validAudioControls(raw.controls)
      || !validSignalPath(raw.signalPathDetails)) throw new RemoteApiError("unavailable");
    return raw;
  }

  async getRediscovery(signal?: AbortSignal): Promise<{ mode: "rediscovery" | "collection"; items: LibraryAlbum[] }> {
    const raw = await this.requestJson("/api/v1/library/rediscovery?source=local", undefined, signal) as { mode?: unknown; items?: unknown } | null;
    if (!raw || !Array.isArray(raw.items) || raw.items.length > 10) throw new RemoteApiError("unavailable");
    const mode = raw.mode === undefined ? "rediscovery" : raw.mode;
    if (mode !== "rediscovery" && mode !== "collection") throw new RemoteApiError("unavailable");
    const items = raw.items.map((item) => {
      const album = parseLibraryAlbum(item);
      if (!album.sourceId?.startsWith("sqlite-")) throw new RemoteApiError("unavailable");
      return album;
    });
    return { mode, items };
  }

  async getLibraryExplore(signal?: AbortSignal, source = "navidrome", apart = false): Promise<{ suggested: LibraryAlbum[]; added: LibraryAlbum[]; pending: boolean }> {
    // "local" and "plex" are every local folder and every Plex library, newest first across them.
    const key = source === "local" || source === "plex" ? source : parseSource(source);
    const raw = await this.requestJson(`/api/v1/library/explore?source=${key}`, undefined, signal, apart);
    // "pending": the PC is still reading this source; asking again brings more or newer albums.
    const value = raw as { suggested?: unknown; added?: unknown; pending?: unknown } | null;
    if (!value || !Array.isArray(value.suggested) || !Array.isArray(value.added)
      || value.suggested.length > 18 || value.added.length > 18) throw new RemoteApiError("unavailable");
    return { suggested: value.suggested.map(parseLibraryAlbum), added: value.added.map(parseLibraryAlbum), pending: value.pending === true };
  }

  async searchLibrary(query: string, source: string | null, signal?: AbortSignal): Promise<LibrarySearch> {
    const term = query.trim();
    if (term.length < 2 || term.length > 120) throw new RemoteApiError("invalid");
    const params = new URLSearchParams({ q: term });
    if (source) params.set("source", parseSource(source));
    const path = `/api/v1/library/search?${params}`;
    if (path.length > 256) throw new RemoteApiError("invalid");
    const raw = await this.requestJson(path, undefined, signal);
    const value = raw as { artists?: unknown; albums?: unknown; tracks?: unknown; limited?: unknown } | null;
    if (!value || !Array.isArray(value.artists) || !Array.isArray(value.albums) || !Array.isArray(value.tracks)
      || value.artists.length > 64 || value.albums.length > 64 || value.tracks.length > 128 || typeof value.limited !== "boolean") throw new RemoteApiError("unavailable");
    return {
      artists: value.artists.map(parseArtist),
      albums: value.albums.map(parseLibraryAlbum),
      tracks: value.tracks.map(parseLibrarySearchTrack),
      limited: value.limited,
    };
  }

  async getLibraryAlbum(id: string, signal?: AbortSignal): Promise<{ album: LibraryAlbum; tracks: LibraryTrack[] }> {
    const key = parseMediaKey(id);
    const raw = await this.requestJson(`/api/v1/library/albums/${key}`, undefined, signal);
    const value = raw as { album?: unknown; tracks?: unknown } | null;
    if (!value || !Array.isArray(value.tracks)) throw new RemoteApiError("unavailable");
    return { album: parseLibraryAlbum(value.album), tracks: value.tracks.map(parseLibraryTrack) };
  }

  async getLibraryArtwork(key: string, signal?: AbortSignal, source = "unknown"): Promise<Blob> {
    return this.requestImage(`/api/v1/library/album-artwork/${parseMediaKey(key)}`, signal, source);
  }

  async playLibraryAlbum(album: string, index?: number, signal?: AbortSignal, track?: string): Promise<string | null> {
    const key = parseMediaKey(album);
    if (index !== undefined && (!Number.isSafeInteger(index) || index < 0 || index >= 500)) throw new RemoteApiError("invalid");
    if (track !== undefined && index === undefined) throw new RemoteApiError("invalid");
    const result = await this.requestJson("/api/v1/library/play", {
      album: key, index, track: track === undefined ? undefined : parseMediaKey(track),
    }, signal);
    if (!result || typeof result !== "object" || (result as { accepted?: unknown }).accepted !== true) throw new RemoteApiError("unavailable");
    const media = (result as { media?: unknown }).media;
    if (media == null) return null;
    if (typeof media !== "string" || !MEDIA_KEY.test(media)) throw new RemoteApiError("unavailable");
    return media;
  }

  async sendControl(command: RemoteCommand, requestId: string, signal?: AbortSignal): Promise<void> {
    const result = await this.requestJson(
      "/api/v1/control",
      { request_id: requestId, command },
      signal,
    );
    if (!result || typeof result !== "object" || (result as { accepted?: unknown }).accepted !== true) {
      throw new RemoteApiError("unavailable");
    }
  }

  close(): void {
    this.closed = true;
    this.token = "";
    this.abortRequests();
  }

  private async requestJson(path: string, body?: unknown, signal?: AbortSignal, apart = false): Promise<unknown> {
    if (path !== "/api/v1/pair" && path !== "/api/v1/control" && !ALLOWED_PATH.test(path)) {
      throw new RemoteApiError("invalid");
    }
    return this.request(path, body, signal, false, "unknown", apart);
  }

  private async getLibraryPage<T>(
    kind: "albums" | "artists" | "genres",
    source: string | null,
    offset: number,
    signal: AbortSignal | undefined,
    parse: (value: unknown) => T,
    filters: { artist?: string; genre?: string; folder?: string; year?: string; sort?: string } = {},
  ): Promise<LibraryPage<T>> {
    if (!Number.isSafeInteger(offset) || offset < 0 || offset >= 100_000) throw new RemoteApiError("invalid");
    const params = new URLSearchParams({ offset: String(offset), limit: "36" });
    if (source) params.set("source", parseSource(source));
    for (const key of ["artist", "genre", "folder", "year"] as const) {
      const value = filters[key]?.trim();
      if (value && (key === "folder" ? MEDIA_KEY.test(value) : key === "year" ? value === "unknown" || /^\d{4}$/u.test(value) : value.length <= 120)) params.set(key, value);
    }
    if (filters.sort) params.set("sort", filters.sort);
    const path = `/api/v1/library/${kind}?${params}`;
    if (path.length > 256) throw new RemoteApiError("invalid");
    const raw = await this.requestJson(path, undefined, signal);
    const value = raw as { items?: unknown; offset?: unknown; limit?: unknown; total?: unknown } | null;
    if (!value || !Array.isArray(value.items) || value.offset !== offset || value.limit !== 36 || !Number.isSafeInteger(value.total)) throw new RemoteApiError("unavailable");
    return { items: value.items.map(parse), offset, limit: 36, total: value.total as number };
  }

  private async getPage<T>(path: string, offset: number, signal: AbortSignal | undefined, parse: (item: unknown) => T): Promise<LibraryPage<T>> {
    const safeOffset = validateOffset(offset);
    const raw = await this.requestJson(`${path}?offset=${safeOffset}&limit=36`, undefined, signal) as { items?: unknown; offset?: unknown; limit?: unknown; total?: unknown } | null;
    if (!raw || !Array.isArray(raw.items) || raw.offset !== safeOffset || raw.limit !== 36 || !Number.isSafeInteger(raw.total) || raw.items.length > 36) throw new RemoteApiError("unavailable");
    return { items: raw.items.map(parse), offset: safeOffset, limit: 36, total: raw.total as number };
  }

  private async requestImage(path: string, signal?: AbortSignal, artworkSource = "unknown"): Promise<Blob> {
    if (
      !ALLOWED_PATH.test(path) ||
      (!path.includes("/artwork/") && !path.includes("/queue-artwork/") && !path.includes("/album-artwork/"))
    ) {
      throw new RemoteApiError("invalid");
    }
    return (await this.request(path, undefined, signal, true, artworkSource)) as Blob;
  }

  /** The caller erases the pairing on "unauthorized", so one 401 is never enough: the state route is asked too. */
  private async request(
    path: string,
    body: unknown,
    signal: AbortSignal | undefined,
    image: boolean,
    artworkSource = "unknown",
    apart = false,
  ): Promise<unknown> {
    const token = this.token;
    try {
      return await this.requestOnce(path, body, signal, image, artworkSource, apart);
    } catch (error) {
      if (!token || !(error instanceof RemoteApiError) || error.code !== "unauthorized") throw error;
      if (this.token !== token) throw new RemoteApiError("cancelled");
      if (await this.tokenRefused(token)) throw error;
      throw new RemoteApiError(signal?.aborted || this.token !== token ? "cancelled" : "unavailable");
    }
  }

  private tokenRefused(token: string): Promise<boolean> {
    if (this.confirmation?.token === token) return this.confirmation.refused;
    const confirmation = {
      token,
      refused: this.requestOnce("/api/v1/state", undefined, undefined, false).then(
        () => false,
        (error: unknown) => error instanceof RemoteApiError && error.code === "unauthorized",
      ).finally(() => { if (this.confirmation === confirmation) this.confirmation = null; }),
    };
    this.confirmation = confirmation;
    return confirmation.refused;
  }

  private async requestOnce(
    path: string,
    body: unknown,
    signal: AbortSignal | undefined,
    image: boolean,
    artworkSource = "unknown",
    apart = false,
  ): Promise<unknown> {
    if (this.closed) throw new RemoteApiError("cancelled");

    const controller = new AbortController();
    this.requests.add(controller);
    let timedOut = false;
    const abort = () => controller.abort();
    // Given up by the watch, it fails as one that ran out of time, so no screen keeps waiting.
    if (body === undefined) this.reading.set(controller, { since: Date.now(), giveUp: () => { timedOut = true; abort(); } });
    const timer = globalThis.setTimeout(() => { timedOut = true; abort(); }, this.timeoutMs);
    const requestStarted = globalThis.performance?.now?.() ?? Date.now();
    const category = requestCategory(path);
    const communicationError = (body as { command?: { action?: string } } | undefined)?.command?.action === "screen_layout"
      ? "screen_communication" : "unavailable";
    let responseStatus = 0;
    const artworkStarted = image && path.includes("/album-artwork/") ? globalThis.performance?.now?.() ?? Date.now() : 0;
    if (image && path.includes("/album-artwork/")) artworkDiagnostic(artworkSource, "request-start", {});
    if (signal?.aborted) abort();
    else signal?.addEventListener("abort", abort, { once: true });

    const headers: Record<string, string> = {
      Accept: image ? "image/png,image/jpeg,image/webp,image/gif" : "application/json",
    };
    if (this.token) headers.Authorization = "Bearer " + this.token;
    if (body !== undefined) headers["Content-Type"] = "application/json";

    try {
      const response = await this.scheduleFetch(path, requestLane(path, body !== undefined, apart), body !== undefined, controller, (credentials) => this.fetcher(path, {
          method: body === undefined ? "GET" : "POST",
          headers,
          body: body === undefined ? undefined : JSON.stringify(body),
          signal: controller.signal,
          cache: "no-store",
          credentials,
          redirect: "error",
          referrerPolicy: "no-referrer",
        }));
      responseStatus = response.status;
      if (image && path.includes("/album-artwork/")) artworkDiagnostic(artworkSource, "http-response", {
        status: response.status,
        contentType: (response.headers.get("content-type") || "").split(";")[0].toLowerCase(),
        elapsedMs: Math.round((globalThis.performance?.now?.() ?? Date.now()) - artworkStarted),
      });
      if (!response.ok) {
        let code: unknown;
        try {
          code = (await response.json() as { error?: unknown })?.error;
        } catch {
          code = undefined;
        }
        if (response.status === 401) throw new RemoteApiError("unauthorized");
        throw new RemoteApiError(
          typeof code === "string" && PUBLIC_ERRORS.has(code as RemoteErrorCode)
            ? (code as RemoteErrorCode)
            : image && response.status === 404
              ? "artwork_missing"
              : "unavailable",
        );
      }
      if (!image) {
        try {
          return await response.json();
        } catch {
          throw new RemoteApiError("unavailable");
        }
      }

      const type = (response.headers.get("content-type") || "").split(";")[0].trim().toLowerCase();
      if (!IMAGE_TYPES.has(type)) {
        if (artworkSource !== "unknown") artworkDiagnostic(artworkSource, "client-reject", { reason: "unsupported-content-type", type });
        throw new RemoteApiError(artworkSource === "unknown" ? "artwork_missing" : "unavailable");
      }
      const blob = await response.blob();
      if (image && path.includes("/album-artwork/")) artworkDiagnostic(artworkSource, "body-received", { bytes: blob.size, type: blob.type || type });
      if (blob.size > 2 * 1024 * 1024) {
        if (image && path.includes("/album-artwork/")) artworkDiagnostic(artworkSource, "client-reject", { reason: "body-too-large", bytes: blob.size });
        throw new RemoteApiError(artworkSource === "unknown" ? "artwork_missing" : "unavailable");
      }
      if (blob.type.toLowerCase() !== type) return blob.slice(0, blob.size, type);
      return blob;
    } catch (error) {
      if (image && path.includes("/album-artwork/")) artworkDiagnostic(artworkSource, "request-error", {
        reason: error instanceof RemoteApiError ? error.code : controller.signal.aborted ? "cancelled" : "network-or-timeout",
      });
      if (timedOut) {
        remoteConnectionDiagnostic("request-timeout", {
          category, elapsedMs: Math.round((globalThis.performance?.now?.() ?? Date.now()) - requestStarted),
        });
        throw new RemoteApiError(communicationError);
      }
      if (error instanceof RemoteApiError) {
        if (error.code === "unauthorized") remoteConnectionDiagnostic("session-invalid", { category });
        else if (error.code === "unavailable") remoteConnectionDiagnostic("request-failed", {
          category, code: error.code, status: responseStatus,
          elapsedMs: Math.round((globalThis.performance?.now?.() ?? Date.now()) - requestStarted),
        });
        throw error;
      }
      if (controller.signal.aborted) throw new RemoteApiError("cancelled");
      remoteConnectionDiagnostic("request-failed", {
        category,
        elapsedMs: Math.round((globalThis.performance?.now?.() ?? Date.now()) - requestStarted),
      });
      throw new RemoteApiError(communicationError);
    } finally {
      globalThis.clearTimeout(timer);
      this.requests.delete(controller);
      this.reading.delete(controller);
      signal?.removeEventListener("abort", abort);
    }
  }

  private scheduleFetch(path: string, lane: RequestLane, command: boolean, controller: AbortController, execute: (kind: ConnectionKind) => Promise<Response>): Promise<Response> {
    return new Promise((resolve, reject) => {
      const pending: PendingRemoteFetch = { lane, command, path, controller, execute, resolve, reject, onAbort: () => undefined };
      pending.onAbort = () => {
        const index = this.pendingFetches.indexOf(pending);
        if (index < 0) return;
        this.pendingFetches.splice(index, 1);
        reject(new RemoteApiError("cancelled"));
        this.pumpFetches();
      };
      if (controller.signal.aborted) { reject(new RemoteApiError("cancelled")); return; }
      controller.signal.addEventListener("abort", pending.onAbort, { once: true });
      this.pendingFetches.push(pending);
      this.pumpFetches();
    });
  }

  private pumpFetches(): void {
    for (;;) {
      const role = (item: PendingRemoteFetch): RequestRole => item.path === "/api/v1/state" ? "state" : item.command ? "command" : "read";
      const fits = (item: PendingRemoteFetch) => this.connections.admit(role(item)) !== null && (item.lane === "source" ? this.activeSourceFetches < 3
        : this.activeFetches < 4 && (item.lane === "essential" || this.activeBackgroundFetches < 2));
      // The open tab goes ahead of the favorites still waiting.
      let index = this.pendingFetches.findIndex((item) => item.lane === "source" && item.path.startsWith("/api/v1/library/explore") && fits(item));
      if (index < 0) index = this.pendingFetches.findIndex(fits);
      if (index < 0) return;
      const [item] = this.pendingFetches.splice(index, 1);
      if (!item) return;
      item.controller.signal.removeEventListener("abort", item.onAbort);
      if (item.controller.signal.aborted) { item.reject(new RemoteApiError("cancelled")); continue; }
      const kind = this.connections.admit(role(item)) ?? "omit";
      const ended = this.connections.begin(role(item), kind);
      if (item.lane === "source") this.activeSourceFetches += 1;
      else this.activeFetches += 1;
      if (item.lane === "background") this.activeBackgroundFetches += 1;
      let held = true;
      let left = false;
      const release = () => {
        if (!held) return;
        held = false;
        item.controller.signal.removeEventListener("abort", given);
        if (item.lane === "source") this.activeSourceFetches -= 1;
        else this.activeFetches -= 1;
        if (item.lane === "background") this.activeBackgroundFetches -= 1;
        this.pumpFetches();
      };
      // A fetch may not settle after being given up; it must not keep its place for ever.
      const given = () => { ended(left ? null : "unsent"); item.reject(new RemoteApiError("cancelled")); release(); };
      item.controller.signal.addEventListener("abort", given, { once: true });
      void Promise.resolve().then(() => {
        if (!held) throw new RemoteApiError("cancelled");
        left = true;
        return item.execute(kind);
      })
        .then((response) => { ended(true); item.resolve(response); }, (error) => { ended(false); item.reject(error); }).finally(release);
    }
  }

  private abortRequests(): void {
    for (const request of this.requests) request.abort();
    this.requests.clear();
  }
}

function parseMediaKey(value: string): string {
  if (!/^[a-f0-9]{64}$/u.test(value)) throw new RemoteApiError("invalid");
  return value;
}

function validateOffset(value: number): number {
  if (!Number.isSafeInteger(value) || value < 0 || value >= 100_000) throw new RemoteApiError("invalid");
  return value;
}

function sourceNames(value: unknown): string[] {
  return Array.isArray(value) ? value.filter((name): name is string => typeof name === "string" && name.length <= 64).slice(0, 8) : [];
}

function parseLibrarySource(value: unknown): LibrarySource {
  const source = value as LibrarySource | null;
  if (!source || typeof source.id !== "string" || !/^(?:navidrome|jellyfin|sqlite-[1-9][0-9]{0,8}|plex-[a-f0-9]{64})$/u.test(source.id)
    || typeof source.name !== "string" || source.name.length > 256
    || (source.trackCount !== null && (!Number.isSafeInteger(source.trackCount) || source.trackCount < 0))
    || (source.capabilities !== undefined && (!Array.isArray(source.capabilities) || source.capabilities.length > 32 || source.capabilities.some((item) => typeof item !== "string")))) {
    throw new RemoteApiError("unavailable");
  }
  return source;
}

function parseArtist(value: unknown): LibraryArtist {
  const artist = value as LibraryArtist | null;
  if (!artist || typeof artist.name !== "string" || artist.name.length > 256
    || typeof artist.id !== "string" || !MEDIA_KEY.test(artist.id)
    || [artist.trackCount, artist.albumCount].some((count) => count != null && (!Number.isSafeInteger(count) || count < 0))) {
    throw new RemoteApiError("unavailable");
  }
  return artist;
}

function validSignalPath(details: SignalPathDetails | null | undefined): boolean {
  if (details == null) return true;
  if (typeof details !== "object" || Array.isArray(details)) return false;
  const { inputFormat, transport, confirmedAccess, confirmedDestination, equalizer, output } = details;
  return (inputFormat === undefined || typeof inputFormat === "string")
    && (transport === undefined || Boolean(transport && ["pcm", "native_dsd", "dop"].includes(transport.kind)
      && [transport.source_rate, transport.output_rate, transport.channels].every((number) => Number.isSafeInteger(number) && number > 0)
      && Number.isSafeInteger(transport.epoch)))
    && (confirmedAccess === undefined || ["shared", "exclusive"].includes(confirmedAccess))
    && (confirmedDestination === undefined || ["system_default", "device"].includes(confirmedDestination))
    && (equalizer === undefined || equalizer === true)
    && (output === undefined || Boolean(output && typeof output.format === "string"
      && [output.channels, output.rate].every((number) => Number.isSafeInteger(number) && number > 0)));
}

function parsePersonalCollection(value: unknown): PersonalCollection {
  const collection = value as PersonalCollection | null;
  if (!collection || typeof collection.name !== "string" || collection.name.length > 512) throw new RemoteApiError("unavailable");
  return { id: parseMediaKey(collection.id), name: collection.name };
}

function parsePersonalCollectionMember(value: unknown): PersonalCollectionMember {
  const item = value as PersonalCollectionMember | null;
  if (!item || typeof item.title !== "string" || typeof item.artist !== "string"
    || !["Local", "Plex", "Subsonic", "Jellyfin"].includes(item.source)
    || !["available", "unavailable", "unresolved"].includes(item.status)
    || (item.status === "available") !== (item.album != null)) throw new RemoteApiError("unavailable");
  return { id: parseMediaKey(item.id), title: item.title, artist: item.artist, source: item.source, status: item.status,
    album: item.album == null ? null : parseLibraryAlbum(item.album) };
}

function parseRemotePlaylist(value: unknown): RemotePlaylist {
  const playlist = value as RemotePlaylist | null;
  if (!playlist || !/^[a-f0-9]{64}$/u.test(playlist.id) || typeof playlist.name !== "string" || playlist.name.length > 128
    || !Number.isSafeInteger(playlist.trackCount) || playlist.trackCount < 0
    || !Number.isSafeInteger(playlist.playableCount) || playlist.playableCount < 0 || playlist.playableCount > playlist.trackCount
    || !Number.isSafeInteger(playlist.updatedAt) || playlist.updatedAt < 0) throw new RemoteApiError("unavailable");
  return playlist;
}

function parsePlaylistTrack(value: unknown): RemotePlaylistTrack {
  const item = value as RemotePlaylistTrack | null;
  if (!item || !/^[a-f0-9]{64}$/u.test(item.id) || !Number.isSafeInteger(item.index) || item.index < 0 || item.index >= 100_000
    || ![item.title, item.artist, item.album, item.source].every((field) => typeof field === "string")
    || typeof item.playable !== "boolean"
    || (item.duration !== null && (typeof item.duration !== "number" || !Number.isFinite(item.duration) || item.duration < 0))) throw new RemoteApiError("unavailable");
  return item;
}

function parseRadioChoice(value: unknown): RadioChoice {
  const choice = value as RadioChoice | null;
  if (!choice || typeof choice.name !== "string" || choice.name.length > 120
    || !Number.isSafeInteger(choice.stationcount) || choice.stationcount < 0) throw new RemoteApiError("unavailable");
  return choice;
}

function parseRadioStation(value: unknown): RadioStation {
  const station = value as RadioStation | null;
  if (!station || !/^[a-f0-9]{64}$/u.test(station.id) || typeof station.name !== "string" || station.name.length > 200
    || typeof station.countryCode !== "string" || station.countryCode.length > 2
    || !Array.isArray(station.tags) || station.tags.length > 12 || station.tags.some((tag) => typeof tag !== "string")
    || typeof station.codec !== "string" || station.codec.length > 24 || !Number.isSafeInteger(station.bitrate) || station.bitrate < 0 || station.bitrate > 10_000
    || typeof station.manual !== "boolean" || typeof station.favorite !== "boolean") throw new RemoteApiError("unavailable");
  return station;
}

function parseSource(value: string): string {
  if (value === "navidrome" || value === "jellyfin") return value;
  if (/^plex-[a-f0-9]{64}$/u.test(value)) return value;
  if (!/^sqlite-[1-9][0-9]{0,8}$/u.test(value)) throw new RemoteApiError("invalid");
  return value;
}

function parseLibraryAlbum(value: unknown): LibraryAlbum {
  const album = value as LibraryAlbum | null;
  if (!album || !/^[a-f0-9]{64}$/u.test(album.id) || !/^[a-f0-9]{64}$/u.test(album.artwork)
    || typeof album.title !== "string" || typeof album.artist !== "string"
    || !Array.isArray(album.artists) || !Array.isArray(album.genres)
    || (album.artistRefs !== undefined && (!Array.isArray(album.artistRefs) || album.artistRefs.length > 32
      || album.artistRefs.some((artist) => !artist || typeof artist.name !== "string" || artist.name.length > 256
        || artist.credit !== undefined && (typeof artist.credit !== "string" || artist.credit.length > 256)
        || typeof artist.id !== "string" || !MEDIA_KEY.test(artist.id))))
    || (album.trackCount !== null && !Number.isSafeInteger(album.trackCount))
    || (album.sourceId !== null && (typeof album.sourceId !== "string" || !/^(?:sqlite-[1-9][0-9]{0,8}|navidrome|jellyfin|plex-[a-f0-9]{64})$/u.test(album.sourceId)))
    || (album.sourceName !== null && typeof album.sourceName !== "string")
    || (album.favorite !== undefined && typeof album.favorite !== "boolean")
    || (album.preparation !== undefined && album.preparation !== "sacd")
    || (album.queueable !== undefined && typeof album.queueable !== "boolean")
    || (album.playlistable !== undefined && typeof album.playlistable !== "boolean")
    || typeof album.playable !== "boolean") {
    throw new RemoteApiError("unavailable");
  }
  return album;
}

function parseLibraryTrack(value: unknown): LibraryTrack {
  const track = value as LibraryTrack | null;
  if (!track || !Number.isSafeInteger(track.index) || track.index < 0 || track.index >= 500
    || !Number.isSafeInteger(track.disc) || track.disc < 1 || track.disc > 999
    || typeof track.title !== "string" || typeof track.artist !== "string" || typeof track.album !== "string"
    || (track.id != null && !MEDIA_KEY.test(track.id))
    || (track.duration !== null && (typeof track.duration !== "number" || !Number.isFinite(track.duration) || track.duration < 0))) {
    throw new RemoteApiError("unavailable");
  }
  return track;
}

function parseLibrarySearchTrack(value: unknown): LibrarySearch["tracks"][number] {
  const track = value as LibrarySearch["tracks"][number] | null;
  if (!track || !/^[a-f0-9]{64}$/u.test(track.album) || !Number.isSafeInteger(track.index) || track.index < 0 || track.index >= 500
    || typeof track.title !== "string" || typeof track.artist !== "string" || typeof track.albumTitle !== "string"
    || (track.duration !== null && (typeof track.duration !== "number" || !Number.isFinite(track.duration) || track.duration < 0))) {
    throw new RemoteApiError("unavailable");
  }
  return track;
}

function validBadge(value: unknown): RemoteBitPerfect | undefined {
  const badge = value as RemoteBitPerfect | null | undefined;
  return badge && typeof badge === "object" && typeof badge.server === "boolean"
    && Number.isSafeInteger(badge.bits) && badge.bits > 0 && Number.isSafeInteger(badge.rate) && badge.rate > 0
    && [badge.output_format, badge.device_model, badge.usb_controller, badge.engine]
      .every(text => typeof text === "string" && text.length > 0 && text.length <= 256)
    ? badge : undefined;
}

export function parseRemoteSnapshot(value: unknown): RemoteSnapshot {
  const snapshot = value as RemoteSnapshot | null;
  const index = snapshot?.index;
  if (
    !snapshot ||
    typeof snapshot !== "object" ||
    snapshot.schema !== 1 ||
    (snapshot.screen !== undefined && (
      !snapshot.screen || typeof snapshot.screen.revision !== "string" ||
      !/^[a-f0-9]{32}$/i.test(snapshot.screen.revision) ||
      (snapshot.screen.confirmation != null && (typeof snapshot.screen.confirmation !== "string" || !/^[a-f0-9]{32}$/i.test(snapshot.screen.confirmation))) ||
      (snapshot.screen.layout !== null && !screenLayouts.includes(snapshot.screen.layout))
    )) ||
    typeof snapshot.available !== "boolean" ||
    !["play", "pause", "stop", ""].includes(snapshot.state) ||
    typeof snapshot.media !== "string" ||
    (snapshot.media !== "" && !MEDIA_KEY.test(snapshot.media)) ||
    !["title", "artist", "album", "source", "audio_format"].every(
      (key) =>
        typeof (snapshot as unknown as Record<string, unknown>)[key] === "string" &&
        ((snapshot as unknown as Record<string, string>)[key].length <= 2048),
    ) ||
    !["elapsed", "duration", "volume"].every(
      (key) =>
        Number.isFinite((snapshot as unknown as Record<string, number>)[key]) &&
        (snapshot as unknown as Record<string, number>)[key] >= 0,
    ) ||
    snapshot.volume > 100 ||
    typeof snapshot.volume_writable !== "boolean" ||
    typeof snapshot.muted !== "boolean" ||
    (snapshot.playback_error !== undefined && snapshot.playback_error !== null && (
      typeof snapshot.playback_error !== "object" ||
      Object.keys(snapshot.playback_error).some(key => key !== "code") ||
      !["output_busy", "output_unavailable", "format_unsupported", "dop_unsupported", "dsd_conversion_requires_authorization", "playback_error", "queue_uncertain", "persistence_failed"].includes(snapshot.playback_error.code)
    )) ||
    (snapshot.playback_options !== undefined && snapshot.playback_options !== null && (
      typeof snapshot.playback_options !== "object" || typeof snapshot.playback_options.repeat !== "boolean"
      || typeof snapshot.playback_options.random !== "boolean"
      || !["off", "on", "oneshot"].includes(snapshot.playback_options.single)
    )) ||
    (snapshot.output_transport !== undefined && snapshot.output_transport !== null && (
      typeof snapshot.output_transport !== "object" || !["pcm", "native_dsd", "dop"].includes(snapshot.output_transport.kind)
      || !Number.isSafeInteger(snapshot.output_transport.source_rate) || !Number.isSafeInteger(snapshot.output_transport.output_rate)
      || !Number.isSafeInteger(snapshot.output_transport.channels) || !Number.isSafeInteger(snapshot.output_transport.epoch)
    )) ||
    (index !== null && (!Number.isSafeInteger(index) || (index as number) < 0))
  ) {
    throw new RemoteApiError("unavailable");
  }
  // A timer or a power offer that this page does not understand is not shown; playback goes on.
  return { ...snapshot, bit_perfect: validBadge(snapshot.bit_perfect), sleep: validSleep(snapshot.sleep), power: validPower(snapshot.power), audio: validAudio(snapshot.audio),
    folders_missing: (snapshot as { folders_missing?: unknown }).folders_missing === true || undefined,
    folder_problems: validFolderProblems(snapshot.folder_problems) };
}

export function parseQueuePage(value: unknown): QueuePage {
  const page = value as QueuePage | null;
  if (
    !page ||
    typeof page !== "object" ||
    !QUEUE_REVISION.test(page.revision) ||
    !Number.isSafeInteger(page.total) ||
    page.total < 0 ||
    page.total > 100_000 ||
    (page.protected_index != null && (!Number.isSafeInteger(page.protected_index) ||
      page.protected_index < 0 || page.protected_index >= page.total)) ||
    !Number.isSafeInteger(page.offset) ||
    page.offset < 0 ||
    page.offset > page.total ||
    !Array.isArray(page.tracks) ||
    page.tracks.length > 60 ||
    (page.tracks.length === 0 && page.offset < page.total) ||
    page.offset + page.tracks.length > page.total ||
    page.tracks.some(
      (track, index) =>
        !track ||
        track.index !== page.offset + index ||
        (track.occurrence != null && !MEDIA_KEY.test(track.occurrence)) ||
        !["title", "artist", "album"].every(
          (key) => typeof track[key as keyof QueueTrack] === "string" &&
            String(track[key as keyof QueueTrack]).length <= 2048,
        ) ||
        (track.duration !== null &&
          (!Number.isFinite(track.duration) || (track.duration as number) <= 0)) ||
        (track.artwork !== undefined &&
          track.artwork !== null &&
          !MEDIA_KEY.test(track.artwork)),
    )
  ) {
    throw new RemoteApiError("unavailable");
  }
  return page;
}
