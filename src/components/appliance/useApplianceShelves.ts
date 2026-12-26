import { useEffect, useMemo, useRef, useState } from "react";
import { favoritesService } from "../../services/favorites";
import { historyService, type HistoryEntry, type HistoryFile } from "../../services/history";
import { plexService } from "../../services/plex";
import { remoteLibraries } from "../../services/navidrome";
import { logRemoteError } from "../source/RemoteSource";
import { logError } from "../../utils/frontendDiagnostics";
import { sqliteLibrary } from "../../services/sqliteLibrary";
import { recentlyHeardAlbums, type HeardAlbum, type HeardProgress } from "../../utils/applianceHome";
import { createHomeSources, favoriteItems, heardMemory, localRecent } from "../../utils/homeShelves";
import { accountMark, cachedAccount, cachedShelf, cachedTabs, keepShelf, onHomeSourcePurged, pruneHomeCache,
  readRecentTab, rememberTabs, saveRecentTab, type HomeItem, type ShelfName } from "../../utils/homeCache";
import { ConnectionRetry } from "../../utils/connectionRetry";
import { MUSIC_SOURCES, sourceEnabled } from "../../utils/musicSources";
import type { MusicSource } from "../../types/config";
import { APPLIANCE_HOME_ALBUM_LIMIT } from "../../utils/applianceAlbumCarousel.ts";
import type { AppConfig } from "../../types/config";
import type { LocalAlbum } from "../../types/local";

// Outlives the screen: leaving the Home and coming back asks little again.
const resolvedListens = heardMemory();
onHomeSourcePurged(resolvedListens.forget);

export const APPLIANCE_HEARD_LIMIT = 6;
const HEARD_SCAN = 60;

export type ShelfStatus = "loading" | "ready" | "error";
export interface Shelf { items: HomeItem[]; status: ShelfStatus; retry: () => void }
/** Whether a server is set up; nothing while that is not yet known. */
export interface RemoteConfigured { navidrome?: boolean; jellyfin?: boolean }

interface Answer { items?: HomeItem[]; done?: boolean; failed?: boolean }
type Answers = Partial<Record<MusicSource, Answer>>;

const fromCache = (shelf: ShelfName): Answers => Object.fromEntries(MUSIC_SOURCES.flatMap(source => {
  const items = cachedShelf(source, shelf);
  return items ? [[source, { items }]] : [];
}));
const newestFirst = (left: HomeItem, right: HomeItem) => right.rank - left.rank;
function merge(items: HomeItem[], order: (left: HomeItem, right: HomeItem) => number, limit: number): HomeItem[] {
  const seen = new Set<string>();
  return [...items].sort(order).filter(item => !seen.has(item.album.identity) && !!seen.add(item.album.identity)).slice(0, limit);
}
const status = (items: HomeItem[], answers: Answer[]): ShelfStatus =>
  answers.some(answer => answer.failed) ? "error" : !items.length && answers.some(answer => !answer.done) ? "loading" : "ready";

export function useApplianceShelves({ config, localAlbums, localReady, localCatalogError, sqliteBacked, language, remoteConfigured }: {
  config: AppConfig; localAlbums: readonly LocalAlbum[]; localReady: boolean; localCatalogError: boolean;
  sqliteBacked: boolean; language: "pt-BR" | "en"; remoteConfigured: RemoteConfigured;
}) {
  const enabled = {
    local: sourceEnabled(config, "local"), plex: sourceEnabled(config, "plex"),
    navidrome: sourceEnabled(config, "navidrome"), jellyfin: sourceEnabled(config, "jellyfin"),
  };
  const plexAccount = `${config.plex_server_id ?? ""}:${accountMark(config.plex_token ?? "")}`;

  const [recentAnswers, setRecentAnswers] = useState<Answers>(() => fromCache("recent"));
  const [heardAnswers, setHeardAnswers] = useState<Answers>(() => fromCache("heard"));
  const [favoriteAnswers, setFavoriteAnswers] = useState<Answers>(() => fromCache("favorites"));
  const [history, setHistory] = useState<HistoryFile | null>(null);
  const [preferred, setPreferred] = useState<MusicSource | null>(() => readRecentTab());
  const [remembered] = useState(() => cachedTabs());
  const [attempts, setAttempts] = useState({ recent: 0, heard: 0, favorites: 0 });
  const askAgain = (shelf: ShelfName) => setAttempts(value => ({ ...value, [shelf]: value[shelf] + 1 }));
  // A list that the network kept away asks again by itself, with the limit of the covers.
  const repeats = useRef<Partial<Record<ShelfName, ConnectionRetry>>>({});
  const settle = (shelf: ShelfName) => { repeats.current[shelf]?.stop(); delete repeats.current[shelf]; };
  const repeat = (shelf: ShelfName, error: unknown) => {
    (repeats.current[shelf] ??= new ConnectionRetry(() => askAgain(shelf))).failed(error);
  };
  useEffect(() => () => { for (const pending of Object.values(repeats.current)) pending.stop(); repeats.current = {}; }, []);
  const retry = (shelf: ShelfName) => () => { settle(shelf); askAgain(shelf); };

  const sources = useRef<ReturnType<typeof createHomeSources> | null>(null);
  if (!sources.current) sources.current = createHomeSources({
    plex: plexService,
    remote: remoteLibraries,
    favorites: favoritesService.getFavorites,
    plexNavigation: historyService.plexNavigation,
    // Only the album's identity is asked: the catalog itself is already in memory.
    resolveSqliteAlbum: async (uri: string) => {
      const id = await sqliteLibrary.albumForTrack(uri);
      if (!id) throw new Error("HOME_ALBUM_UNKNOWN");
      return { album: { id } };
    },
  }, undefined, (kind, account) => pruneHomeCache({ [kind]: account }), resolvedListens);
  useEffect(() => onHomeSourcePurged(source => {
    for (const set of [setRecentAnswers, setHeardAnswers, setFavoriteAnswers]) set(value => {
      if (!value[source]) return value;
      const { [source]: _, ...rest } = value;
      return rest;
    });
  }), []);

  const tabs = MUSIC_SOURCES.filter(source => enabled[source] && (
    source === "local" ? config.local_folders.length > 0 || localAlbums.length > 0
      : source === "plex" ? !!config.plex_token?.trim()
        : remoteConfigured[source] ?? remembered.includes(source)));
  const tab = preferred && tabs.includes(preferred) ? preferred : tabs[0] ?? null;
  const tabsKnown = (!enabled.navidrome || remoteConfigured.navidrome !== undefined)
    && (!enabled.jellyfin || remoteConfigured.jellyfin !== undefined) && (!enabled.local || localReady);
  useEffect(() => { if (tabsKnown) rememberTabs(tabs); }, [tabsKnown, tabs.join()]);
  const selectTab = (source: MusicSource) => { setPreferred(source); saveRecentTab(source); };

  // Local comes from the catalog already in memory.
  const localItems = useMemo(() => enabled.local && localReady ? localRecent(localAlbums, APPLIANCE_HOME_ALBUM_LIMIT) : null,
    [config.sources, localAlbums, localReady]);
  useEffect(() => { if (localItems) keepShelf("local", "local", "recent", localItems); }, [localItems]);

  // Only the open tab asks its source.
  useEffect(() => () => settle("recent"), [tab]);
  useEffect(() => {
    if (!tab || tab === "local") return;
    let current = true;
    // While it repeats by itself, what the shelf says does not blink.
    if (!repeats.current.recent) setRecentAnswers(value => ({ ...value, [tab]: { items: value[tab]?.items } }));
    // What was kept stays on screen until every library answered; with nothing, show what arrives.
    const kept = !!cachedShelf(tab, "recent")?.length;
    const read = tab === "plex"
      ? sources.current!.plexRecent(config.plex_server_id ?? "", language, plexAccount, APPLIANCE_HOME_ALBUM_LIMIT,
        items => { if (current && !kept && items.length) setRecentAnswers(value => ({ ...value, plex: { items } })); })
      : sources.current!.remoteRecent(tab, APPLIANCE_HOME_ALBUM_LIMIT);
    void read.then(({ account, items, partial, offline }) => {
      if (!current) return;
      if (offline) repeat("recent", "HOME_OFFLINE"); else settle("recent");
      // A library that did not answer must not shorten what is kept.
      if (!partial) keepShelf(tab, account, "recent", items);
      setRecentAnswers(value => ({ ...value, [tab]: { items, done: true, failed: partial } }));
    }).catch(error => {
      if (!current) return;
      repeat("recent", error);
      if (tab === "plex") logError("plex.albums-load", error); else logRemoteError(tab, "catalog", error);
      setRecentAnswers(value => ({ ...value, [tab]: { items: value[tab]?.items, done: true, failed: true } }));
    });
    return () => { current = false; };
  }, [tab, config.sources, plexAccount, remoteConfigured.navidrome, remoteConfigured.jellyfin, attempts.recent]);

  const recentAnswer: Answer = tab === "local"
    ? localItems ? { items: localItems, done: true } : { items: recentAnswers.local?.items, done: localCatalogError, failed: localCatalogError }
    : tab ? recentAnswers[tab] ?? {} : { done: true };
  const recentItems = recentAnswer.items ?? [];

  useEffect(() => {
    let current = true, request = 0;
    let unlisten: (() => void) | undefined;
    const reload = () => {
      const own = ++request;
      void historyService.list()
        .then(value => { if (current && own === request) setHistory(value); })
        .catch(error => { if (current) logError("app.view-load", error); });
    };
    void historyService.subscribe(reload)
      .then(stop => { if (current) { unlisten = stop; reload(); } else stop(); })
      .catch(() => { if (current) reload(); });
    return () => { current = false; unlisten?.(); };
  }, [attempts.heard]);

  useEffect(() => {
    if (!history) return;
    if (!history.enabled) {
      for (const source of MUSIC_SOURCES) if (cachedAccount(source) !== undefined) keepShelf(source, cachedAccount(source)!, "heard", []);
      setHeardAnswers(Object.fromEntries(MUSIC_SOURCES.map(source => [source, { items: [], done: true }])));
      return;
    }
    let current = true, unreached = false;
    const show = ({ entries, settled, failed, offline }: HeardProgress) => {
      if (!current) return;
      unreached = offline.size > 0;
      setHeardAnswers(previous => Object.fromEntries(MUSIC_SOURCES.map(source => {
        const live = entries.filter(item => item.album.kind === source).map(({ album, entry }): HomeItem => ({ album, rank: entry.played_at,
          played: { id: entry.id, title: entry.track.title, artist: entry.track.artist, album: entry.track.album } }));
        const waiting = source === "local" && !localReady;
        const done = !waiting && settled.has(source);
        const lost = failed.has(source) || (source === "local" && localCatalogError);
        const items = done && !lost ? live : merge([...live, ...previous[source]?.items ?? []], newestFirst, APPLIANCE_HEARD_LIMIT);
        if (done && !lost && settled.has(source)) {
          const account = source === "local" ? "local" : source === "plex" ? plexAccount
            : (live[0]?.album as Extract<HeardAlbum, { kind: "navidrome" }> | undefined)?.accountId ?? cachedAccount(source);
          if (account) keepShelf(source, account, "heard", items);
        }
        return [source, { items, done: done || lost, failed: lost }];
      })));
    };
    void recentlyHeardAlbums(history, config, localAlbums, sources.current!.heardResolver(config, localReady),
      APPLIANCE_HEARD_LIMIT, HEARD_SCAN, { onProgress: progress => show(progress) })
      .then(entries => {
        if (!current) return;
        if (unreached) repeat("heard", "HOME_OFFLINE"); else settle("heard");
        // Sources with no listen at all report no progress of their own.
        const asked = new Set(history.entries.map(entry => entry.track.media_locator?.kind));
        const unused = MUSIC_SOURCES.filter(source => !asked.has(source) && !entries.some(item => item.album.kind === source));
        for (const source of unused) if (cachedAccount(source) !== undefined) keepShelf(source, cachedAccount(source)!, "heard", []);
        setHeardAnswers(previous => {
          const next = { ...previous };
          for (const source of MUSIC_SOURCES) {
            if (unused.includes(source)) next[source] = { items: [], done: true };
            else if (source !== "local" || localReady || localCatalogError) next[source] = { ...next[source], done: true };
          }
          return next;
        });
      });
    return () => { current = false; };
  }, [history, config.sources, plexAccount, localAlbums, localReady, localCatalogError, remoteConfigured.navidrome, remoteConfigured.jellyfin]);
  const heardEnabled = MUSIC_SOURCES.filter(source => enabled[source]);
  const heardItems = merge(heardEnabled.flatMap(source => heardAnswers[source]?.items ?? []), newestFirst, APPLIANCE_HEARD_LIMIT);

  // Local and Plex favorites: one list, two answers.
  useEffect(() => {
    if (!enabled.local && !enabled.plex) return;
    let current = true;
    void sources.current!.keptFavorites().then(favorites => {
      if (!current) return;
      const next: Answers = {};
      if (enabled.plex) {
        const items = favoriteItems(favorites, "plex", config, [], sqliteBacked, APPLIANCE_HOME_ALBUM_LIMIT);
        keepShelf("plex", plexAccount, "favorites", items);
        next.plex = { items, done: true };
      }
      if (enabled.local && localReady) {
        const items = favoriteItems(favorites, "local", config, localAlbums, sqliteBacked, APPLIANCE_HOME_ALBUM_LIMIT);
        keepShelf("local", "local", "favorites", items);
        next.local = { items, done: true };
      }
      setFavoriteAnswers(value => ({ ...value, ...next }));
    }).catch(error => {
      if (!current) return;
      repeat("favorites", error);
      logError("favorites.load", error);
      setFavoriteAnswers(value => ({ ...value,
        local: { items: value.local?.items, done: true, failed: true }, plex: { items: value.plex?.items, done: true, failed: true } }));
    });
    return () => { current = false; };
  }, [config.sources, config.plex_server_id, plexAccount, localAlbums, localReady, sqliteBacked, attempts.favorites]);
  for (const kind of ["navidrome", "jellyfin"] as const) useEffect(() => {
    if (!enabled[kind] || remoteConfigured[kind] === false) return;
    let current = true;
    void sources.current!.remoteFavorites(kind, APPLIANCE_HOME_ALBUM_LIMIT).then(({ account, items }) => {
      if (!current) return;
      keepShelf(kind, account, "favorites", items);
      setFavoriteAnswers(value => ({ ...value, [kind]: { items, done: true } }));
    }).catch(error => {
      if (!current) return;
      // A server that is not set up is not a failure.
      const absent = error instanceof Error && error.message === "HOME_NOT_CONNECTED";
      if (!absent) { repeat("favorites", error); logRemoteError(kind, "catalog", error); }
      setFavoriteAnswers(value => ({ ...value, [kind]: { items: absent ? [] : value[kind]?.items, done: true, failed: !absent } }));
    });
    return () => { current = false; };
  }, [config.sources, remoteConfigured[kind], attempts.favorites]);
  const favoriteSources = MUSIC_SOURCES.filter(source => enabled[source] && !(source !== "local" && source !== "plex" && remoteConfigured[source] === false));
  const favoriteList = merge(favoriteSources.flatMap(source => favoriteAnswers[source]?.items ?? []),
    (left, right) => left.rank - right.rank, APPLIANCE_HOME_ALBUM_LIMIT);
  const favoriteStates = favoriteSources.map(source => source === "local" && localCatalogError
    ? { done: true, failed: true } : favoriteAnswers[source] ?? {});

  return {
    tabs, tab, selectTab,
    recent: { items: recentItems, status: status(recentItems, [recentAnswer]), retry: retry("recent") } as Shelf,
    heard: { items: heardItems, tracks: new Map((history?.entries ?? []).map(entry => [entry.id, entry.track])), status: !history && !heardItems.length ? "loading"
      : status(heardItems, heardEnabled.map(source => heardAnswers[source] ?? {})), retry: retry("heard") } as Shelf & { tracks: Map<string, HistoryEntry["track"]> },
    favorites: { items: favoriteList, status: status(favoriteList, favoriteStates), retry: retry("favorites") } as Shelf,
  };
}
