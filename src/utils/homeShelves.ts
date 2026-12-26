// Where each shelf of the Appliance Home comes from. Every source is read on its own, with a
// deadline, and hands back ready cards; nothing here depends on the screen.
import type { AppConfig } from "../types/config";
import type { LocalAlbum } from "../types/local";
import type { PlexDiscoverRecent, PlexLibrary } from "../types/plex";
import type { NavidromeDetail, NavidromePage, NavidromeStatus, NavidromeAlbum } from "../types/navidrome";
import type { MediaLocator } from "../types/audio";
import type { HistoryEntry } from "../services/history";
import type { FavoriteAlbum } from "../types/favorite";
import { recentlyAddedLocalAlbums, withDeadline, type HeardAlbum, type ResolvedHeardAlbum } from "./applianceHome.ts";
import { localAlbumForFavorite } from "./favoriteArtwork.ts";
import { localAlbumForMedia } from "./playerNavigation.ts";
import { sourceEnabled } from "./musicSources.ts";
import { isConnectionFailure } from "./connectionRetry.ts";
import type { MusicSource } from "../types/config";
import type { HomeItem } from "./homeCache.ts";

export const HOME_DEADLINE_MS = 10_000;
/** The smallest window the Plex recent reader accepts. */
const PLEX_RECENT_WINDOW = 20;

export type RemoteHomeKind = "navidrome" | "jellyfin";
export interface RemoteHomeService {
  status: () => Promise<NavidromeStatus>;
  albums: (connectionId: string, query: string, sort: "recent", offset: number) => Promise<NavidromePage>;
  favorites: (connectionId: string) => Promise<NavidromeAlbum[]>;
  album: (connectionId: string, id: string) => Promise<NavidromeDetail>;
  songNavigation: (locator: MediaLocator) => Promise<{ account_id: string; album_id: string }>;
}
export interface HomeServices {
  plex: {
    getLibraries: () => Promise<PlexLibrary[]>;
    getDiscoverRecent: (serverId: string, sectionKey: string, language: string, windowSize: number) => Promise<PlexDiscoverRecent>;
  };
  remote: Record<RemoteHomeKind, RemoteHomeService>;
  favorites: () => Promise<FavoriteAlbum[]>;
  plexNavigation: (entryId: string) => Promise<{ album: { server_id?: string; library_id?: string; rating_key?: string } }>;
  resolveSqliteAlbum: (uri: string) => Promise<{ album: { id: string } }>;
}
export interface Loaded { account: string; items: HomeItem[]; partial?: boolean; offline?: boolean }

const localIdentity = (album: LocalAlbum) => JSON.stringify(["local", album.source_id ?? null, album.id]);
export const localItem = (album: LocalAlbum, rank: number): HomeItem =>
  ({ rank, album: { kind: "local", album, identity: localIdentity(album) } });

export function localRecent(albums: readonly LocalAlbum[], limit: number): HomeItem[] {
  return recentlyAddedLocalAlbums(albums, limit).map(localItem);
}

/** Questions asked at the same moment share one answer. */
function shared<T>(ask: () => Promise<T>): () => Promise<T> {
  let pending: Promise<T> | null = null;
  return () => {
    if (!pending) {
      const next = ask();
      pending = next;
      const forget = () => { if (pending === next) pending = null; };
      next.then(forget, forget);
    }
    return pending;
  };
}

/** What was resolved of the listens, kept by the caller so that the next visit does not ask again. */
export function heardMemory() {
  const heard = new Map<string, { account: string; album: HeardAlbum }>();
  const details = new Map<string, Promise<NavidromeDetail>>();
  return { heard, details,
    forget(source: MusicSource) {
      for (const map of [heard, details]) for (const key of map.keys()) if (key.startsWith(`${source}|`)) map.delete(key);
    },
  };
}

/** `onAccount` hears which account answered, before anything of it is read. */
export function createHomeSources(services: HomeServices, deadlineMs = HOME_DEADLINE_MS,
  onAccount: (kind: RemoteHomeKind, accountId: string) => void = () => {}, memory = heardMemory()) {
  const within = <T,>(work: Promise<T>) => withDeadline(work, deadlineMs);
  const status = {
    navidrome: shared(() => services.remote.navidrome.status()),
    jellyfin: shared(() => services.remote.jellyfin.status()),
  };
  const connection = async (kind: RemoteHomeKind) => {
    const current = await within(status[kind]());
    if (!current.connection_id || !current.account_id) throw new Error("HOME_NOT_CONNECTED");
    onAccount(kind, current.account_id);
    return { connectionId: current.connection_id, accountId: current.account_id };
  };
  const remoteItem = (kind: RemoteHomeKind, current: { connectionId: string; accountId: string }, album: NavidromeAlbum, rank: number): HomeItem =>
    ({ rank, album: { kind, album, ...current, identity: JSON.stringify([kind, current.accountId, album.id]) } });
  const { heard, details } = memory;

  return {
    forget: memory.forget,

    async remoteRecent(kind: RemoteHomeKind, limit: number): Promise<Loaded> {
      const current = await connection(kind);
      const page = await within(services.remote[kind].albums(current.connectionId, "", "recent", 0));
      return { account: current.accountId, items: page.albums.slice(0, limit).map((album, rank) => remoteItem(kind, current, album, rank)) };
    },

    /** Every Plex music library, newest first across them. */
    async plexRecent(serverId: string, language: string, account: string, limit: number,
      early?: (items: HomeItem[]) => void): Promise<Loaded> {
      const libraries = await within(services.plex.getLibraries());
      type Read = Awaited<ReturnType<typeof services.plex.getDiscoverRecent>>;
      const newest = (read: Read[]) => read.flatMap(library => library.items)
        .flatMap(item => item.album ? [{ album: item.album, added: item.added_at ?? 0 }] : [])
        .sort((left, right) => right.added - left.added)
        .slice(0, limit)
        .map(({ album }, rank): HomeItem => ({ rank, album: { kind: "plex", album,
          identity: JSON.stringify(["plex", album.server_id, album.rating_key]) } }));
      // One slow library must not keep the others off the screen.
      const arrived: Read[] = [];
      const answers = await Promise.allSettled(libraries.map(library =>
        within(services.plex.getDiscoverRecent(serverId, library.key, language, PLEX_RECENT_WINDOW)).then(value => {
          arrived.push(value);
          if (arrived.length < libraries.length) early?.(newest(arrived));
          return value;
        })));
      const read = answers.flatMap(answer => answer.status === "fulfilled" ? [answer.value] : []);
      const unreached = answers.find(answer => answer.status === "rejected" && isConnectionFailure(answer.reason)) as PromiseRejectedResult | undefined;
      if (libraries.length && !read.length) throw unreached?.reason ?? new Error("HOME_PLEX_UNAVAILABLE");
      const items = newest(read);
      return { account, items, partial: read.length < libraries.length, offline: !!unreached };
    },

    /** Local and Plex favorites come in one list; `rank` keeps its order. */
    async keptFavorites() {
      return within(services.favorites());
    },

    async remoteFavorites(kind: RemoteHomeKind, limit: number): Promise<Loaded> {
      const current = await connection(kind);
      const albums = await within(services.remote[kind].favorites(current.connectionId));
      const base = kind === "navidrome" ? 10_000 : 20_000;
      return { account: current.accountId, items: albums.slice(0, limit).map((album, index) => remoteItem(kind, current, album, base + index)) };
    },

    /** Returns the resolver of one history pass. It rejects when the source did not answer. */
    heardResolver(config: AppConfig, localReady: boolean) {
      const sqlite = new Map<string, Promise<{ album: { id: string } }>>();
      return async (entry: HistoryEntry, albums: readonly LocalAlbum[]): Promise<ResolvedHeardAlbum | null> => {
        const locator = entry.track.media_locator;
        if (!locator) return null;
        if (locator.kind === "local") {
          if (!localReady || !sourceEnabled(config, "local")) return null;
          let album: LocalAlbum | null;
          if (locator.uri.startsWith("sqlite-track://") || locator.uri.startsWith("sqlite-cue://")) {
            let lookup = sqlite.get(locator.uri);
            if (!lookup) sqlite.set(locator.uri, lookup = services.resolveSqliteAlbum(locator.uri));
            const found = await lookup.catch(() => null);
            album = found ? albums.find(candidate => candidate.id === found.album.id) ?? null : null;
          } else album = localAlbumForMedia({ kind: "local", uri: locator.uri, queue_index: 0 }, albums);
          return album ? { album: { kind: "local", album, identity: localIdentity(album) } } : null;
        }
        if (locator.kind !== "plex" && locator.kind !== "navidrome" && locator.kind !== "jellyfin") return null;
        const key = `${locator.kind}|${JSON.stringify(locator)}`;
        const known = heard.get(key);
        const remember = (account: string, album: HeardAlbum) => {
          if (heard.size >= 120) heard.delete(heard.keys().next().value!);
          heard.set(key, { account, album });
          return { album };
        };
        if (locator.kind === "plex") {
          if (known) return { album: known.album };
          const { album } = await services.plexNavigation(entry.id);
          if (!album.server_id || !album.library_id || !album.rating_key) return null;
          return remember("", { kind: "plex", album: album as never,
            identity: JSON.stringify(["plex", album.server_id, album.library_id, album.rating_key]) });
        }
        const kind = locator.kind;
        const current = await connection(kind);
        if (known && known.account === current.accountId && (known.album.kind === "navidrome" || known.album.kind === "jellyfin")) {
          return { album: { ...known.album, connectionId: current.connectionId } };
        }
        const navigation = await services.remote[kind].songNavigation(locator);
        if (navigation.account_id !== current.accountId) return null;
        const detailKey = `${kind}|${current.connectionId}|${navigation.album_id}`;
        let detail = details.get(detailKey);
        if (!detail) {
          if (details.size >= 120) details.delete(details.keys().next().value!);
          details.set(detailKey, detail = services.remote[kind].album(current.connectionId, navigation.album_id));
          detail.catch(() => details.delete(detailKey));
        }
        const { album } = await detail;
        return remember(current.accountId, { kind, album, ...current, identity: JSON.stringify([kind, current.accountId, album.id]) });
      };
    },
  };
}
export type HomeSources = ReturnType<typeof createHomeSources>;

/** The Local and Plex cards of the favorites list, apart, so that neither waits for the other. */
export function favoriteItems(favorites: readonly FavoriteAlbum[], source: "local" | "plex", config: AppConfig,
  localAlbums: readonly LocalAlbum[], sqliteBacked: boolean, limit: number): HomeItem[] {
  const items: HomeItem[] = [];
  for (const [rank, favorite] of favorites.entries()) {
    if (items.length >= limit) break;
    if (favorite.source !== source) continue;
    if (source === "local") {
      const album = localAlbumForFavorite(favorite, localAlbums, sqliteBacked);
      if (album) items.push(localItem(album, rank));
      continue;
    }
    const serverId = favorite.plex_image?.server_id ?? config.plex_server_id;
    if (!serverId || !favorite.path_or_key || favorite.exists === false) continue;
    const album = { rating_key: favorite.path_or_key, title: favorite.title, artist: favorite.artist,
      server_id: serverId, thumb: favorite.plex_image ?? undefined };
    items.push({ rank, album: { kind: "plex", album: album as never, identity: JSON.stringify(["plex", serverId, favorite.path_or_key]) } });
  }
  return items;
}
