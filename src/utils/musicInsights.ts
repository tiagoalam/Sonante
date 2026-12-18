import type { FavoriteAlbum } from "../types/favorite";
import type { LocalAlbum } from "../types/local";
import type { HistoryEntry } from "../services/history";
import { localAlbumForFavorite } from "./favoriteArtwork.ts";
import { localAlbumForMedia } from "./playerNavigation.ts";
import { localArtistIdentity } from "./localArtistNavigation.ts";
import { genreComparisonKey } from "./albumGenres.ts";

export type ActivityPeriod = "sevenDays" | "thirtyDays" | "month" | "year" | "all";
export type ActivitySummary = { entries: HistoryEntry[]; trackRecords: number; sourceCounts: Record<string, number>; activeDays: number };
const DAY = 86_400_000;

export function activityWindow(period: ActivityPeriod, now: number): { start: number; end: number } {
  const date = new Date(now);
  const yearStart = Date.UTC(date.getUTCFullYear(), 0, 1);
  return { start: period === "sevenDays" ? now - 7 * DAY : period === "thirtyDays" ? now - 30 * DAY
    : period === "month" ? Date.UTC(date.getUTCFullYear(), date.getUTCMonth(), 1)
      : period === "year" ? yearStart : 0, end: now };
}

/** History is a capped latest-play ledger with one row per distinct track, not a play counter. */
export function summarizeActivity(entries: readonly HistoryEntry[], period: ActivityPeriod, now: number): ActivitySummary {
  const { start, end } = activityWindow(period, now);
  const visible = entries.filter(entry => Number.isFinite(entry.played_at) && entry.played_at >= start && entry.played_at <= end);
  const sourceCounts: Record<string, number> = {};
  const days = new Set<string>();
  for (const entry of visible) {
    const source = entry.track.media_locator?.kind ?? "local";
    sourceCounts[source] = (sourceCounts[source] ?? 0) + 1;
    days.add(new Date(entry.played_at).toISOString().slice(0, 10));
  }
  return { entries: visible, trackRecords: visible.length, sourceCounts, activeDays: days.size };
}

export function dailyActivity(entries: readonly HistoryEntry[], now: number, dayCount = 7): { day: string; count: number }[] {
  const result = Array.from({ length: Math.max(1, Math.min(31, dayCount)) }, (_, index) => {
    const date = new Date(now); date.setUTCHours(0, 0, 0, 0); date.setUTCDate(date.getUTCDate() - (Math.min(31, dayCount) - index - 1));
    return { day: date.toISOString().slice(0, 10), count: 0 };
  });
  const counts = new Map(result.map(item => [item.day, item]));
  for (const entry of entries) {
    const bucket = counts.get(new Date(entry.played_at).toISOString().slice(0, 10));
    if (bucket) bucket.count++;
  }
  return result;
}

export function dailyActivityCounts(counts: Readonly<Record<string, number>>, now: number, dayCount = 7): { day: string; count: number }[] {
  const length = Math.max(1, Math.min(31, dayCount));
  return Array.from({ length }, (_, index) => {
    const date = new Date(now); date.setUTCHours(0, 0, 0, 0); date.setUTCDate(date.getUTCDate() - (length - index - 1));
    const day = date.toISOString().slice(0, 10);
    return { day, count: counts[day] ?? 0 };
  });
}

function decodedSqliteFolder(uri: string): { sourceId: string; folder: string } | null {
  const match = uri.match(/^sqlite-(?:track|cue):\/\/([1-9]\d*)\/([A-Za-z0-9_-]+)(?:\/[1-9]\d*)?$/);
  if (!match) return null;
  try {
    const encoded = match[2].replace(/-/g, "+").replace(/_/g, "/");
    const binary = atob(encoded + "=".repeat((4 - encoded.length % 4) % 4));
    const bytes = Uint8Array.from(binary, character => character.charCodeAt(0));
    const path = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
    const parts = path.split("/");
    if (!parts.length || parts.some(part => !part || part === "." || part === "..") || path.includes("\\")) return null;
    return { sourceId: match[1], folder: parts.slice(0, -1).join("/") };
  } catch { return null; }
}

function albumForHistoryUri(uri: string, albums: readonly LocalAlbum[], folders: ReadonlyMap<string, LocalAlbum[]>): LocalAlbum | null {
  if (!uri.startsWith("sqlite-track://") && !uri.startsWith("sqlite-cue://")) {
    return localAlbumForMedia({ kind: "local", uri, queue_index: 0 }, albums);
  }
  const decoded = decodedSqliteFolder(uri);
  if (!decoded) return null;
  const matches = (folders.get(decoded.folder) ?? []).filter(album => album.source_id === decoded.sourceId);
  return matches.length === 1 ? matches[0] : null;
}

function stableRank(id: string): number {
  let hash = 2166136261;
  for (let i = 0; i < id.length; i++) hash = Math.imul(hash ^ id.charCodeAt(i), 16777619);
  return hash >>> 0;
}

export type LocalExploreCollections = {
  redisc: LocalAlbum[]; unrecorded: LocalAlbum[]; personal: LocalAlbum[]; outsideRoutine: LocalAlbum[];
  historyUsable: boolean; matchedRecords: number;
};

export function localExploreCollections(albums: readonly LocalAlbum[], entries: readonly HistoryEntry[], historyEnabled: boolean,
  favorites: readonly FavoriteAlbum[], sqliteBacked: boolean, now: number, alreadySuggested: ReadonlySet<string> = new Set(), limit = 10): LocalExploreCollections {
  const folders = new Map<string, LocalAlbum[]>();
  for (const album of albums) for (const folder of album.discs.length ? album.discs.map(disc => disc.folder_path) : [album.folder_path]) {
    const values = folders.get(folder) ?? []; values.push(album); folders.set(folder, values);
  }
  const byId = new Map(albums.map(album => [album.id, album]));
  const lastPlayed = new Map<string, number>();
  let matchedRecords = 0;
  if (historyEnabled) for (const entry of entries) {
    const locator = entry.track.media_locator;
    if (locator?.kind !== "local") continue;
    const album = albumForHistoryUri(locator.uri, albums, folders);
    if (!album || !byId.has(album.id)) continue;
    matchedRecords++;
    lastPlayed.set(album.id, Math.max(lastPlayed.get(album.id) ?? 0, entry.played_at));
  }
  const recentArtistIds = new Set<string>();
  const recentGenres = new Set<string>();
  for (const id of lastPlayed.keys()) {
    const album = byId.get(id)!;
    for (const artist of [...(album.artist_names ?? []), album.artist]) if (artist.trim()) recentArtistIds.add(localArtistIdentity(artist));
    for (const genre of album.genres ?? []) if (genre.trim()) recentGenres.add(genreComparisonKey(genre));
  }
  const used = new Set(alreadySuggested);
  const take = (items: LocalAlbum[], diversify = false) => {
    const available = items.filter(album => !used.has(album.id));
    let candidates = available;
    if (diversify) {
      const seen = new Set<string>();
      const firstPass: LocalAlbum[] = [], remaining: LocalAlbum[] = [];
      for (const album of available) {
        const artist = [...(album.artist_names ?? []), album.artist].map(localArtistIdentity).filter(Boolean).sort()[0] ?? album.id;
        if (seen.has(artist)) remaining.push(album);
        else { seen.add(artist); firstPass.push(album); }
      }
      candidates = [...firstPass, ...remaining];
    }
    const selected = candidates.slice(0, limit);
    selected.forEach(album => used.add(album.id));
    return selected;
  };
  const redisc = historyEnabled ? take([...lastPlayed].filter(([, played]) => played <= now - 30 * DAY)
    .sort((a, b) => a[1] - b[1] || a[0].localeCompare(b[0])).flatMap(([id]) => byId.get(id) ?? [])) : [];
  const favoriteIds = new Set(favorites.filter(favorite => favorite.source === "local")
    .map(favorite => localAlbumForFavorite(favorite, albums, sqliteBacked)?.id).filter((id): id is string => !!id));
  const favoriteAnchors = albums.filter(album => favoriteIds.has(album.id));
  const favoriteArtists = new Set(favoriteAnchors.flatMap(album => [...(album.artist_names ?? []), album.artist].map(localArtistIdentity)).filter(Boolean));
  const favoriteGenres = new Set(favoriteAnchors.flatMap(album => (album.genres ?? []).map(genreComparisonKey)).filter(Boolean));
  const personal = take(albums.filter(album => favoriteIds.has(album.id)
    || [...(album.artist_names ?? []), album.artist].some(artist => favoriteArtists.has(localArtistIdentity(artist)))
    || (album.genres ?? []).some(genre => favoriteGenres.has(genreComparisonKey(genre))))
    .sort((a, b) => Number(favoriteIds.has(b.id)) - Number(favoriteIds.has(a.id))
      || (lastPlayed.get(a.id) ?? 0) - (lastPlayed.get(b.id) ?? 0) || stableRank(a.id) - stableRank(b.id)), true);
  const unrecorded = historyEnabled ? take(albums.filter(album => !lastPlayed.has(album.id)).slice().sort((a, b) => stableRank(a.id) - stableRank(b.id)), true) : [];
  const outsideRoutine = historyEnabled && matchedRecords > 0 ? take(albums.filter(album => !used.has(album.id)).filter(album => {
    const artists = [...(album.artist_names ?? []), album.artist].map(localArtistIdentity).filter(Boolean);
    const freshArtist = artists.length > 0 && artists.every(artist => !recentArtistIds.has(artist));
    const genres = (album.genres ?? []).map(genreComparisonKey).filter(Boolean);
    const freshGenre = genres.length > 0 && genres.every(genre => !recentGenres.has(genre));
    return !historyEnabled || freshArtist || freshGenre;
  }).sort((a, b) => stableRank(a.id) - stableRank(b.id)), true) : [];
  return { redisc, unrecorded, personal, outsideRoutine, historyUsable: historyEnabled, matchedRecords };
}
