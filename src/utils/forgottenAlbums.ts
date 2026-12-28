import type { LocalAlbum } from '../types/local';

export interface ForgottenHistory { enabled: boolean; since: number | null; albums: Record<string, number> }
export const FORGOTTEN_AFTER = 90 * 24 * 60 * 60 * 1000;

export interface Forgotten {
  /** `off` and `short` never claim that a record was not played. */
  state: 'off' | 'short' | 'ready';
  since: number | null;
  /** Played, the last time more than 90 days ago; the longest ago first. */
  longAgo: LocalAlbum[];
  /** No play recorded since `since`. */
  never: LocalAlbum[];
}

function rank(id: string, day: number): number {
  let hash = 2166136261 ^ day;
  for (let i = 0; i < id.length; i++) hash = Math.imul(hash ^ id.charCodeAt(i), 16777619);
  return hash >>> 0;
}

export function forgottenAlbums(albums: readonly LocalAlbum[], history: ForgottenHistory, now: number, limit: number): Forgotten {
  if (!history.enabled) return { state: 'off', since: null, longAgo: [], never: [] };
  const before = now - FORGOTTEN_AFTER;
  const longAgo = albums.filter(album => album.id in history.albums && history.albums[album.id] < before)
    .sort((a, b) => history.albums[a.id] - history.albums[b.id]).slice(0, limit);
  // A record counts as never played only after the history itself is older than the wait.
  if (history.since === null || history.since > before) return { state: 'short', since: history.since, longAgo, never: [] };
  const day = Math.floor(now / 86_400_000);
  const never = albums.filter(album => !(album.id in history.albums)).sort((a, b) => rank(a.id, day) - rank(b.id, day)).slice(0, limit);
  return { state: 'ready', since: history.since, longAgo, never };
}
