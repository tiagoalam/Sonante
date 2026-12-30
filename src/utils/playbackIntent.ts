// One preparation per admitted gesture. Backend tokens coordinate all windows;
// the local generation also fences work before its first IPC/HTTP await.
export interface PlaybackIntent {
  token: Promise<string | null>;
  current(): boolean;
  confirmCurrent(): Promise<boolean>;
  cancel(): void;
}
let admission: () => Promise<string | null> = () => Promise.resolve(null);
let cancellation: (token: string) => Promise<unknown> = async () => {};
let confirmation: (token: string) => Promise<boolean> = async () => true;
let latest: PlaybackIntent | undefined;
const playbackRequests = new Set<() => void>();
// Optional decorators such as A/B stop before another same-window gesture can
// start ordinary playback. No service is imported or started by this hook.
export function subscribePlaybackRequests(listener: () => void): () => void {
  playbackRequests.add(listener); return () => { playbackRequests.delete(listener); };
}
export function configurePlaybackIntents(admit: () => Promise<string>, cancel: (token: string) => Promise<unknown>, confirm: (token: string) => Promise<boolean> = async () => true) {
  admission = admit; cancellation = cancel; confirmation = confirm;
}
export function beginPlaybackIntent(): PlaybackIntent {
  for (const listener of playbackRequests) { try { listener(); } catch { /* Transport admission continues. */ } }
  latest?.cancel();
  let cancelled = false;
  const token = admission();
  // Admission may fail before a slow preparation reaches its await. The same
  // rejection is still propagated when consumed; never leave it unhandled.
  void token.catch(() => {});
  const intent: PlaybackIntent = { token, current: () => !cancelled && latest === intent,
    async confirmCurrent() {
      let value: string | null;
      try { value = await token; } catch { return intent.current(); }
      if (!intent.current()) return false;
      try { return (value === null || await confirmation(value)) && intent.current(); }
      catch { return false; }
    },
    cancel() {
      if (cancelled) return;
      cancelled = true;
      void token.then(value => value === null ? undefined : cancellation(value)).catch(() => {});
    } };
  latest = intent;
  return intent;
}
export const isPlaybackSuperseded = (error: unknown): boolean => error === "PLAYBACK_SUPERSEDED";
/** A selection nothing could play because of a server: the application's notice says which. */
export const isServerRefusal = (error: unknown): boolean => typeof error === "string" && error.startsWith("PLAYBACK_SERVER:");
export async function playbackIntentToken(intent: PlaybackIntent): Promise<string | null> {
  const token = await intent.token;
  if (!intent.current()) throw "PLAYBACK_SUPERSEDED";
  return token;
}
export type PlaybackFailure = "uncertain" | "persistence" | "failed" | "initialIndexing" | "legacyFavorite" | "unavailable" | "temporarilyUnavailable";
export function playbackFailure(error: unknown): PlaybackFailure {
  return error === "PLAYBACK_QUEUE_UNCERTAIN" ? "uncertain"
    : error === "PLAYBACK_PERSISTENCE_FAILED" ? "persistence"
    : error === "MPD_QUEUE_OBSERVATION_UNAVAILABLE" ? "temporarilyUnavailable"
    : (error === "PLAYBACK_TRACK_UNAVAILABLE" || error === "PLAYBACK_SELECTED_TRACK_UNAVAILABLE" || error === "SOURCE_PLAYBACK_QUARANTINED") ? "unavailable"
    : (error === "SQLITE_LEGACY_FAVORITE_REQUIRES_RESOLUTION" || error === "SQLITE_FAVORITE_REFERENCE_UNAVAILABLE") ? "legacyFavorite"
    : (error === "FIRST_RUN_CATALOG_INDEXING" || error === "LOCAL_ADDITION_INDEXING") ? "initialIndexing" : "failed";
}
