// What the Appliance Home last showed, kept so that it is on screen at once, also after closing
// and reopening. Kept per source and account; only the fields a card draws are written, never a
// token, a password or an address that could carry one.
import type { HeardAlbum } from "./applianceHome.ts";
import type { MusicSource } from "../types/config";

export const HOME_CACHE_KEY = "sonante.appliance.home.cache.v1";
export const HOME_TAB_KEY = "sonante.appliance.home.recent-tab";
const MAX_BYTES = 128 * 1024;
const MAX_ITEMS = 12;
const SOURCES: readonly MusicSource[] = ["local", "plex", "navidrome", "jellyfin"];

export type ShelfName = "recent" | "heard" | "favorites";
export interface HomeItem {
  album: HeardAlbum;
  /** Order inside its shelf: added date, played time or favorite position. */
  rank: number;
  /** Only in "heard": what was played. */
  played?: { id: string; title: string; artist: string; album: string };
}
export type HomePartition = { account: string } & Partial<Record<ShelfName, HomeItem[]>>;
type CacheFile = { v: 1; tabs: MusicSource[]; parts: Partial<Record<MusicSource, HomePartition>> };
export type HomeStorage = Pick<Storage, "getItem" | "setItem" | "removeItem">;

const storage = (): HomeStorage | null => {
  try { return typeof localStorage === "undefined" ? null : localStorage; } catch { return null; }
};
const empty = (): CacheFile => ({ v: 1, tabs: [], parts: {} });

/** A one-way mark that tells two accounts apart without keeping what identifies them. */
export function accountMark(secret: string): string {
  let hash = 0x811c9dc5;
  for (let index = 0; index < secret.length; index++) hash = Math.imul(hash ^ secret.charCodeAt(index), 0x01000193);
  return (hash >>> 0).toString(16).padStart(8, "0");
}

const text = (value: unknown, max = 256): string => typeof value === "string" ? value.slice(0, max) : "";
const count = (value: unknown): number => typeof value === "number" && Number.isFinite(value) ? value : 0;
/** A Plex picture is a path on the server; anything with a query could carry a token. */
const picture = (value: unknown) => {
  const image = value as { server_id?: unknown; path?: unknown } | null | undefined;
  const path = text(image?.path, 512);
  return path.startsWith("/") && !path.startsWith("//") && !/[?#]|token/iu.test(path) && text(image?.server_id)
    ? { server_id: text(image!.server_id), path } : undefined;
};

/** Rebuilds a card from the fields it draws. Used both when writing and when reading. */
function slim(source: MusicSource, account: string, item: HomeItem): HomeItem | null {
  const card = item?.album;
  if (!card || card.kind !== source || typeof card.identity !== "string" || !card.album) return null;
  const raw = card.album as unknown as Record<string, unknown>;
  const played = item.played && { id: text(item.played.id, 128), title: text(item.played.title),
    artist: text(item.played.artist), album: text(item.played.album) };
  const base = { rank: count(item.rank), ...(played ? { played } : {}) };
  const identity = text(card.identity, 1024);
  const title = text(raw.title), artist = text(raw.artist);
  if (card.kind === "local") {
    if (!text(raw.id, 1024)) return null;
    return { ...base, album: { kind: "local", identity, album: { id: text(raw.id, 1024), title, artist,
      source_id: typeof raw.source_id === "string" ? raw.source_id : null, folder_path: text(raw.folder_path, 1024),
      track_count: count(raw.track_count), discs: [] } } };
  }
  if (card.kind === "plex") {
    if (!text(raw.rating_key, 128)) return null;
    const thumb = picture(raw.thumb);
    return { ...base, album: { kind: "plex", identity, album: { rating_key: text(raw.rating_key, 128), title, artist,
      server_id: text(raw.server_id), library_id: text(raw.library_id, 128) || undefined,
      artist_rating_key: text(raw.artist_rating_key, 128) || null, thumb } as never } };
  }
  if (!text(raw.id, 256)) return null;
  // The connection id lasts one run of the app, so it is not kept.
  return { ...base, album: { kind: card.kind, identity, connectionId: "", accountId: account,
    album: { id: text(raw.id, 256), title, artist, year: typeof raw.year === "number" ? raw.year : null,
      cover_id: text(raw.cover_id, 256) || null, song_count: null } } };
}

function read(store = storage()): CacheFile {
  try {
    const value = JSON.parse(store?.getItem(HOME_CACHE_KEY) ?? "null") as CacheFile | null;
    if (!value || value.v !== 1 || typeof value.parts !== "object" || !value.parts) return empty();
    const file = empty();
    file.tabs = Array.isArray(value.tabs) ? SOURCES.filter(source => value.tabs.includes(source)) : [];
    for (const source of SOURCES) {
      const part = value.parts[source];
      if (!part || typeof part.account !== "string") continue;
      const kept: HomePartition = { account: part.account };
      for (const shelf of ["recent", "heard", "favorites"] as const) {
        const items = part[shelf];
        if (Array.isArray(items)) kept[shelf] = items.slice(0, MAX_ITEMS)
          .flatMap(item => slim(source, part.account, item) ?? []);
      }
      file.parts[source] = kept;
    }
    return file;
  } catch { return empty(); }
}

function write(file: CacheFile, store = storage()): void {
  try {
    let body = JSON.stringify(file);
    // Over the limit, whole shelves go, the least needed first.
    for (const shelf of ["favorites", "heard", "recent"] as const) {
      if (body.length <= MAX_BYTES) break;
      for (const source of SOURCES) delete file.parts[source]?.[shelf];
      body = JSON.stringify(file);
    }
    store?.setItem(HOME_CACHE_KEY, body);
  } catch { /* The screen still works without the copy. */ }
}

export function cachedShelf(source: MusicSource, shelf: ShelfName, store = storage()): HomeItem[] | undefined {
  return read(store).parts[source]?.[shelf];
}
export function cachedAccount(source: MusicSource, store = storage()): string | undefined {
  return read(store).parts[source]?.account;
}
export function cachedTabs(store = storage()): MusicSource[] { return read(store).tabs; }
export function rememberTabs(tabs: readonly MusicSource[], store = storage()): void {
  const file = read(store);
  if (file.tabs.join() === tabs.join()) return;
  file.tabs = [...tabs];
  write(file, store);
}

export function keepShelf(source: MusicSource, account: string, shelf: ShelfName, items: readonly HomeItem[],
  store = storage()): void {
  const file = read(store);
  const before = file.parts[source];
  // Another account starts from nothing.
  const part: HomePartition = before?.account === account ? before : { account };
  part[shelf] = items.slice(0, MAX_ITEMS).flatMap(item => slim(source, account, item) ?? []);
  file.parts[source] = part;
  write(file, store);
}

const purgeListeners = new Set<(source: MusicSource) => void>();
/** For what is kept only in memory about a source. */
export function onHomeSourcePurged(listener: (source: MusicSource) => void): () => void {
  purgeListeners.add(listener);
  return () => { purgeListeners.delete(listener); };
}

export function purgeHomeSource(source: MusicSource, store = storage()): void {
  purgeListeners.forEach(listener => listener(source));
  const file = read(store);
  if (!file.parts[source]) return;
  delete file.parts[source];
  write(file, store);
}

/**
 * Drops what no longer belongs: a source turned off or disconnected, or kept for another account.
 * `accounts` holds, per source, false when it is off or not set up, the mark of the account when it
 * is known, and nothing while it is not yet known.
 */
export function pruneHomeCache(accounts: Partial<Record<MusicSource, string | false>>, store = storage()): void {
  const file = read(store);
  for (const source of SOURCES) {
    const account = accounts[source];
    const kept = file.parts[source]?.account;
    if (account === false || (account !== undefined && kept !== undefined && kept !== account)) purgeHomeSource(source, store);
  }
}

export function readRecentTab(store = storage()): MusicSource | null {
  try {
    const value = store?.getItem(HOME_TAB_KEY) as MusicSource | null | undefined;
    return value && SOURCES.includes(value) ? value : null;
  } catch { return null; }
}
export function saveRecentTab(source: MusicSource, store = storage()): void {
  try { store?.setItem(HOME_TAB_KEY, source); } catch { /* The choice then lasts until the app closes. */ }
}
