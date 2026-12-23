import type { HistoryEntry, HistoryFile } from "../services/history";
import type { LocalAlbum } from "../types/local";
import type { AppConfig } from "../types/config";
import type { PlexAlbum } from "../types/plex";
import type { NavidromeAlbum } from "../types/navidrome";
import { sourceLocatorEnabled } from "./musicSources.ts";
import { localAlbumForMedia } from "./playerNavigation.ts";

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

export async function recentlyHeardAlbums(history: HistoryFile | null, config: AppConfig,
  localAlbums: readonly LocalAlbum[], resolveAlbum: (entry: HistoryEntry, albums: readonly LocalAlbum[]) => Promise<ResolvedHeardAlbum | null> = async (entry, albums) => {
    const locator = entry.track.media_locator;
    if (locator?.kind !== "local" || locator.uri.includes("://")) return null;
    const album = localAlbumForMedia({ kind: "local", uri: locator.uri, queue_index: 0 }, albums);
    return album ? { album: { kind: "local", album, identity: JSON.stringify([album.source_id ?? null, album.id]) } } : null;
  }, limit = 5, scanLimit = 60): Promise<RecentlyHeardAlbum[]> {
  if (!history?.enabled || !Number.isSafeInteger(limit) || limit <= 0) return [];
  const seenAlbums = new Set<string>();
  const entries: RecentlyHeardAlbum[] = [];
  const ordered = [...history.entries].sort((left, right) => right.played_at - left.played_at);
  let scanned = 0;
  for (const entry of ordered) {
    const track = entry.track;
    const locator = track.media_locator;
    if (!track.title.trim()
      || !locator || !["local", "plex", "navidrome", "jellyfin"].includes(locator.kind)
      || !sourceLocatorEnabled(config, locator)) continue;
    if (scanned++ >= scanLimit) break;
    const resolved = await resolveAlbum(entry, localAlbums).catch(() => null);
    if (!resolved) continue;
    const { album } = resolved;
    const albumKey = album.identity;
    if (seenAlbums.has(albumKey)) continue;
    seenAlbums.add(albumKey);
    entries.push({ entry, album });
    if (entries.length >= limit) break;
  }
  return entries;
}
