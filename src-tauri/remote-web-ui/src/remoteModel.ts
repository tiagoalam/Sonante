import type { QueuePage, RemoteCommand, RemoteSnapshot } from "./remoteApi.ts";
import { RemoteApiError } from "./remoteApi.ts";

const MEDIA_KEY = /^[a-f0-9]{64}$/u;
const QUEUE_REVISION = /^q1:[a-f0-9]{64}$/u;

export type SacdPlaybackFeedback = {
  requestId: string;
  albumId: string;
  trackIndex: number | null;
  initialMedia: string;
  expectedMedia: string | null;
  phase: "preparing" | "confirming" | "failed" | "cancelled";
  visible: boolean;
};

export type SacdPlaybackFeedbackEvent =
  | { type: "reveal"; requestId: string }
  | { type: "accepted"; requestId: string; expectedMedia: string | null }
  | { type: "snapshot"; requestId: string; media: string; state: string; available: boolean }
  | { type: "failed" | "cancelled" | "clear"; requestId: string };

export function startSacdPlaybackFeedback(
  requestId: string,
  albumId: string,
  trackIndex: number | null,
  initialMedia: string,
): SacdPlaybackFeedback {
  return { requestId, albumId, trackIndex, initialMedia, expectedMedia: null, phase: "preparing", visible: false };
}

export function transitionSacdPlaybackFeedback(
  current: SacdPlaybackFeedback | null,
  event: SacdPlaybackFeedbackEvent,
): SacdPlaybackFeedback | null {
  if (!current || current.requestId !== event.requestId) return current;
  if (event.type === "clear") return null;
  if (event.type === "reveal") return current.phase === "preparing" || current.phase === "confirming" ? { ...current, visible: true } : current;
  if (event.type === "failed") return { ...current, phase: "failed", visible: true };
  if (event.type === "cancelled") return current.visible ? { ...current, phase: "cancelled" } : null;
  if (event.type === "accepted") {
    if (current.phase === "failed" || current.phase === "cancelled") return current;
    if (!event.expectedMedia || !MEDIA_KEY.test(event.expectedMedia)) return { ...current, phase: "failed", visible: true };
    return { ...current, phase: "confirming", expectedMedia: event.expectedMedia };
  }
  if (event.type !== "snapshot") return current;
  if (current.phase === "confirming" && event.available && event.state === "play" && event.media === current.expectedMedia) return null;
  if (current.phase === "confirming"
    && event.available && event.media !== current.initialMedia && event.media !== current.expectedMedia) {
    return current.visible ? { ...current, phase: "cancelled" } : null;
  }
  return current;
}

export type PlaybackAction = "play" | "pause" | "next" | "previous";

export function formatTime(value: number): string {
  const total = Number.isFinite(value) ? Math.max(0, Math.floor(value)) : 0;
  return Math.floor(total / 60) + ":" + String(total % 60).padStart(2, "0");
}

export function playbackEnabled(snapshot: RemoteSnapshot | null, connected: boolean, busy: boolean): boolean {
  return Boolean(snapshot && connected && snapshot.available && !busy);
}

export function playCommandEnabled(snapshot: RemoteSnapshot | null, connected: boolean, busy: boolean): boolean {
  return playbackEnabled(snapshot, connected, busy)
    || Boolean(connected && !busy && snapshot?.playback_error?.code === "output_busy"
      && (snapshot.state === "stop" || snapshot.state === "pause") && MEDIA_KEY.test(snapshot.media));
}

export function volumeEnabled(snapshot: RemoteSnapshot | null, connected: boolean, busy: boolean): boolean {
  return Boolean(playbackEnabled(snapshot, connected, busy) && snapshot?.volume_writable);
}

export function remoteConnectionFailureState(consecutiveFailures: number): "reconnecting" | "disconnected" {
  return Number.isFinite(consecutiveFailures) && consecutiveFailures >= 3 ? "disconnected" : "reconnecting";
}

export function formatAudioFormat(value: string, locale: string): string | null {
  const match = /^([1-9][0-9]{3,5}):([1-9][0-9]?):([1-9][0-9]?)$/u.exec(value.trim());
  if (!match) return null;
  const rate = Number(match[1]);
  const bits = Number(match[2]);
  const channels = Number(match[3]);
  if (rate < 8_000 || rate > 768_000 || bits > 64 || channels > 64) return null;
  const khz = new Intl.NumberFormat(locale, { maximumFractionDigits: 1 }).format(rate / 1_000);
  const channelLabel = locale.toLowerCase().startsWith("pt")
    ? channels === 1 ? "canal" : "canais"
    : channels === 1 ? "channel" : "channels";
  return `${khz} kHz · ${bits} bit · ${channels} ${channelLabel}`;
}

export function formatNowPlayingArtist(artist: string, title: string, emptyArtist: string): string | null {
  const value = artist.trim();
  if (value) return value;
  return title.trim() ? null : emptyArtist;
}

export function makePlaybackCommand(
  action: PlaybackAction,
  snapshot: RemoteSnapshot | null,
): RemoteCommand | null {
  if (!snapshot || !MEDIA_KEY.test(snapshot.media)) return null;
  return { action, media: snapshot.media };
}

export function makeSeekCommand(media: string, seconds: number): RemoteCommand | null {
  if (!MEDIA_KEY.test(media) || !Number.isFinite(seconds) || seconds < 0 || seconds > 86_400) {
    return null;
  }
  return { action: "seek", media, seconds };
}

export function makeVolumeCommand(
  snapshot: RemoteSnapshot | null,
  value: number,
  connected: boolean,
  busy: boolean,
): RemoteCommand | null {
  if (
    !volumeEnabled(snapshot, connected, busy) ||
    !Number.isInteger(value) ||
    value < 0 ||
    value > 100
  ) {
    return null;
  }
  return { action: "volume", value };
}

export function makeSharedMuteCommand(
  snapshot: RemoteSnapshot | null,
  connected: boolean,
  busy: boolean,
): Extract<RemoteCommand, { action: "shared_mute" }> | null {
  if (!snapshot || !volumeEnabled(snapshot, connected, busy)) return null;
  const context = snapshot.shared_mute_context;
  if (typeof context !== "string" || !/^[a-f0-9]{64}$/.test(context)) return null;
  return { action: "shared_mute", muted: !(snapshot.muted || snapshot.volume === 0), context };
}

export function makeQueuePlayCommand(index: number, revision: string): RemoteCommand | null {
  if (
    !Number.isSafeInteger(index) ||
    index < 0 ||
    index >= 100_000 ||
    !QUEUE_REVISION.test(revision)
  ) {
    return null;
  }
  return { action: "queue_play", index, revision };
}

export function requestId(cryptoObject: Crypto = globalThis.crypto): string {
  try {
    if (typeof cryptoObject.randomUUID === "function") {
      return cryptoObject.randomUUID().replaceAll("-", "");
    }
    const bytes = new Uint8Array(16);
    cryptoObject.getRandomValues(bytes);
    return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
  } catch {
    return "remote-" + Date.now().toString(36) + "-" + Math.random().toString(36).slice(2, 12);
  }
}

export type QueuePhase = "idle" | "loading" | "ready";
export type QueuePresentation = "idle" | "loading" | "ready" | "empty" | "error";

export function queuePresentation(
  phase: QueuePhase,
  error: string | null,
  total: number,
): QueuePresentation {
  if (error) return "error";
  if (phase === "loading") return "loading";
  if (phase !== "ready") return "idle";
  return total === 0 ? "empty" : "ready";
}

/** Whether the end-of-list sentinel of an artist page may ask for more by itself. */
export function mayAutoLoadMore(loading: boolean, error: string | null, loaded: number, total: number): boolean {
  return !loading && !error && loaded < total;
}

export function queueRemovalProtected(index: number, pageIndex: number | null | undefined,
  playback: Pick<RemoteSnapshot, "state" | "index"> | null): boolean {
  return index === pageIndex || (playback?.index === index &&
    (playback.state === "play" || playback.state === "pause"));
}

export function appendQueuePage(previous: QueuePage | null, next: QueuePage): QueuePage {
  if (!previous || next.offset === 0) return next;
  if (next.revision !== previous.revision || next.offset !== previous.tracks.length) {
    throw new RemoteApiError("changed");
  }
  return {
    ...next,
    offset: 0,
    tracks: [...previous.tracks, ...next.tracks],
  };
}
