import type { HistoryEntry, HistoryFile } from "../services/history";
import type { LocalAlbum } from "../types/local";
import type { AppConfig } from "../types/config";
import type { PlexAlbum } from "../types/plex";
import type { NavidromeAlbum } from "../types/navidrome";
import { sourceLocatorEnabled } from "./musicSources.ts";
import { localAlbumForMedia } from "./playerNavigation.ts";
import { isConnectionFailure } from "./connectionRetry.ts";

export function recentlyAddedLocalAlbums(albums: readonly LocalAlbum[], limit = 5): LocalAlbum[] {
  if (!Number.isSafeInteger(limit) || limit <= 0) return [];
  return albums
    .map(album => ({ album, addedAt: Date.parse(album.added_at ?? "") }))
    .filter((item): item is { album: LocalAlbum; addedAt: number } => Number.isFinite(item.addedAt))
    .sort((left, right) => right.addedAt - left.addedAt || left.album.title.localeCompare(right.album.title))
    .slice(0, limit)
    .map(item => item.album);
}

export type HeardAlbum =
  | { kind: "local"; album: LocalAlbum; identity: string }
  | { kind: "plex"; album: PlexAlbum; identity: string }
  | { kind: "navidrome"; album: NavidromeAlbum; identity: string; connectionId: string; accountId: string }
  | { kind: "jellyfin"; album: NavidromeAlbum; identity: string; connectionId: string; accountId: string };
export interface RecentlyHeardAlbum { entry: HistoryEntry; album: HeardAlbum }
export interface ResolvedHeardAlbum { album: HeardAlbum }

const DEADLINE = "HOME_DEADLINE";
/** Waits no longer than this; the request itself cannot be cancelled and its answer is ignored. */
export function withDeadline<T>(work: Promise<T>, ms: number): Promise<T> {
  return new Promise((done, fail) => {
    const timer = setTimeout(() => fail(new Error(DEADLINE)), ms);
    work.then(value => { clearTimeout(timer); done(value); }, error => { clearTimeout(timer); fail(error); });
  });
}
export const isDeadline = (error: unknown): boolean => error instanceof Error && error.message === DEADLINE;

export interface HeardProgress {
  entries: RecentlyHeardAlbum[];
  /** Sources with nothing left to ask. */
  settled: ReadonlySet<string>;
  /** Of those, the ones that did not answer: what was kept for them still stands. */
  failed: ReadonlySet<string>;
  /** Of those, the ones that the connection kept away. */
  offline: ReadonlySet<string>;
}
export interface HeardOptions {
  /** How many entries of one source are resolved at once. */
  concurrency?: number;
  deadlineMs?: number;
  onProgress?: (progress: HeardProgress) => void;
}

/**
 * The albums of the newest listens. Each source is resolved on its own, a few entries at a time,
 * so that a slow or unreachable one delays nothing but itself.
 */
export async function recentlyHeardAlbums(history: HistoryFile | null, config: AppConfig,
  localAlbums: readonly LocalAlbum[], resolveAlbum: (entry: HistoryEntry, albums: readonly LocalAlbum[]) => Promise<ResolvedHeardAlbum | null> = async (entry, albums) => {
    const locator = entry.track.media_locator;
    if (locator?.kind !== "local" || locator.uri.includes("://")) return null;
    const album = localAlbumForMedia({ kind: "local", uri: locator.uri, queue_index: 0 }, albums);
    return album ? { album: { kind: "local", album, identity: JSON.stringify([album.source_id ?? null, album.id]) } } : null;
  }, limit = 5, scanLimit = 60, options: HeardOptions = {}): Promise<RecentlyHeardAlbum[]> {
  if (!history?.enabled || !Number.isSafeInteger(limit) || limit <= 0) return [];
  const { concurrency = 4, deadlineMs = 10_000, onProgress } = options;
  const eligible = [...history.entries].sort((left, right) => right.played_at - left.played_at).filter(entry => {
    const locator = entry.track.media_locator;
    return !!entry.track.title.trim() && !!locator && ["local", "plex", "navidrome", "jellyfin"].includes(locator.kind)
      && sourceLocatorEnabled(config, locator);
  }).slice(0, scanLimit);
  const lanes = new Map<string, number[]>();
  eligible.forEach((entry, index) => {
    const kind = entry.track.media_locator!.kind;
    lanes.set(kind, [...lanes.get(kind) ?? [], index]);
  });
  const resolved = new Array<HeardAlbum | undefined>(eligible.length);
  const settled = new Set<string>();
  const failed = new Set<string>();
  const offline = new Set<string>();
  const distinctBefore = (end: number) => {
    const seen = new Set<string>();
    for (let index = 0; index < end; index++) if (resolved[index]) seen.add(resolved[index]!.identity);
    return seen.size;
  };
  const assemble = () => {
    const seen = new Set<string>();
    const entries: RecentlyHeardAlbum[] = [];
    for (let index = 0; index < eligible.length && entries.length < limit; index++) {
      const album = resolved[index];
      if (!album || seen.has(album.identity)) continue;
      seen.add(album.identity);
      entries.push({ entry: eligible[index], album });
    }
    return entries;
  };
  const report = () => onProgress?.({ entries: assemble(), settled: new Set(settled), failed: new Set(failed), offline: new Set(offline) });
  await Promise.all([...lanes].map(async ([kind, queue]) => {
    let next = 0, answered = 0, errors = 0, dead = false, unreached = false;
    const worker = async () => {
      while (!dead && next < queue.length && distinctBefore(queue[next]) < limit) {
        const index = queue[next++];
        try {
          const found = await withDeadline(resolveAlbum(eligible[index], localAlbums), deadlineMs);
          answered++;
          if (found) { resolved[index] = found.album; report(); }
        } catch (error) {
          errors++;
          if (isConnectionFailure(error)) unreached = true;
          if (isDeadline(error)) dead = true;
        }
      }
    };
    await Promise.all(Array.from({ length: Math.min(concurrency, queue.length) }, worker));
    settled.add(kind);
    if (dead || (errors > 0 && answered === 0)) {
      failed.add(kind);
      if (unreached) offline.add(kind);
    }
    report();
  }));
  return assemble();
}
