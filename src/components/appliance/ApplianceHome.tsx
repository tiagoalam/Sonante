import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { CalendarDays, Check, ChevronDown, ChevronLeft, ChevronRight, ChevronUp, Compass, Database, Disc3, GitCompareArrows, Headphones, Heart, History, Layers3, ListMusic, Play, Radio, RotateCcw, Settings, Settings2, SlidersHorizontal, Smartphone, Speaker, Tags, UsersRound, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { audioService } from "../../services/audio";
import { favoritesService } from "../../services/favorites";
import { historyService, type HistoryFile } from "../../services/history";
import type { AppConfig } from "../../types/config";
import type { LocalAlbum } from "../../types/local";
import type { PlaybackStatus } from "../../types/audio";
import { plexService } from "../../services/plex";
import { remoteLibraries, type RemoteKind } from "../../services/navidrome";
import { logRemoteError, RemoteSource } from "../source/RemoteSource";
import { navidromeQueueTrack } from "../../utils/navidromeTracks";
import { plexQueueTrack } from "../../utils/queueActions";
import { logError } from "../../utils/frontendDiagnostics";
import { usePlaybackAttempt } from "../../utils/usePlaybackAttempt";
import { recentlyAddedLocalAlbums, recentlyHeardAlbums, type RecentlyHeardAlbum } from "../../utils/applianceHome";
import { sourceEnabled } from "../../utils/musicSources";
import { DEFAULT_APPLIANCE_SHORTCUTS, readApplianceShortcutPreference, saveApplianceShortcutPreference, type ApplianceShortcutId } from "../../utils/appBootstrap";
import { localAlbumForMedia } from "../../utils/playerNavigation";
import { resolveSqliteAlbumForTrack, loadLocalAlbumQueue } from "../../utils/queueAlbumLoader";
import { audioModeForRoute, audioRouteStatusKind } from "../../utils/audioExperience";
import { LocalSearchAlbumArtwork } from "../SearchAlbumArtwork";
import { PlaybackRequestNotice } from "../PlaybackRequestNotice";
import { useQueueInsertion } from "../QueueInsertionMenu";
import { TrackArtwork } from "../TrackArtwork";
import { PlexImage } from "../PlexImage";
import { Artwork as NavidromeArtwork } from "../NavidromeArtwork";
import type { HeardAlbum } from "../../utils/applianceHome";
import { localAlbumForFavorite } from "../../utils/favoriteArtwork";
import { APPLIANCE_HOME_ALBUM_LIMIT, carouselNavigation, carouselStep } from "../../utils/applianceAlbumCarousel.ts";

interface ApplianceAlbumCarouselProps {
  label: string;
  previousLabel: string;
  nextLabel: string;
  children: ReactNode;
  className: string;
  sparse: boolean;
}

function ApplianceAlbumCarousel({ label, previousLabel, nextLabel, children, className, sparse }: ApplianceAlbumCarouselProps) {
  const viewport = useRef<HTMLDivElement>(null);
  const container = useRef<HTMLDivElement>(null);
  const [navigation, setNavigation] = useState({ overflow: false, start: true, end: true });

  useEffect(() => {
    const element = viewport.current;
    const shell = container.current;
    if (!element || !shell) return;
    const update = () => {
      const artwork = element.querySelector<HTMLElement>("[data-carousel-art]");
      shell.style.setProperty("--carousel-arrow-top", `${Math.max(0, (artwork?.clientHeight ?? 88) / 2 - 22)}px`);
      const next = carouselNavigation(element.scrollLeft, element.clientWidth, element.scrollWidth);
      setNavigation(previous => previous.overflow === next.overflow && previous.start === next.start && previous.end === next.end
        ? previous : next);
    };
    const observer = new ResizeObserver(update);
    observer.observe(element);
    const firstArtwork = element.querySelector<HTMLElement>("[data-carousel-art]");
    if (firstArtwork) observer.observe(firstArtwork);
    element.addEventListener("scroll", update, { passive: true });
    window.addEventListener("resize", update);
    update();
    return () => {
      observer.disconnect();
      element.removeEventListener("scroll", update);
      window.removeEventListener("resize", update);
    };
  }, [children]);

  const move = (direction: -1 | 1) => {
    const element = viewport.current;
    if (!element) return;
    const card = element.firstElementChild as HTMLElement | null;
    const gap = Number.parseFloat(getComputedStyle(element).columnGap) || 0;
    element.scrollBy({ left: direction * carouselStep(card?.getBoundingClientRect().width ?? element.clientWidth, gap),
      behavior: matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth" });
  };

  return <div ref={container} className="appliance-album-carousel" data-home-sparse={sparse || undefined}
    data-carousel-overflow={navigation.overflow || undefined}>
    {navigation.overflow && <button type="button" className="appliance-album-carousel-arrow appliance-album-carousel-previous"
      aria-label={previousLabel} disabled={navigation.start} onClick={() => move(-1)}><ChevronLeft aria-hidden="true" /></button>}
    <div ref={viewport} className={className} tabIndex={0} role="group" aria-label={label}>
      {children}
    </div>
    {navigation.overflow && <button type="button" className="appliance-album-carousel-arrow appliance-album-carousel-next"
      aria-label={nextLabel} disabled={navigation.end} onClick={() => move(1)}><ChevronRight aria-hidden="true" /></button>}
  </div>;
}

interface Props {
  config: AppConfig;
  localAlbums: readonly LocalAlbum[];
  localReady: boolean;
  localCatalogError: boolean;
  sqliteBacked: boolean;
  onlineArtworkEnabled: boolean;
  isLibraryUpdating: boolean;
  isPlaybackAvailable: boolean;
  playback: PlaybackStatus;
  selectedOutputName?: string | null;
  onOpenAlbum: (album: LocalAlbum) => void;
  onOpenHeardAlbum: (album: HeardAlbum) => void;
  onOpenShortcut: (shortcut: ApplianceShortcutId) => void;
  availableShortcuts: readonly ApplianceShortcutId[];
  audioModeBusy?: boolean;
}

export function ApplianceHome({ config, localAlbums, localReady, localCatalogError, sqliteBacked, onlineArtworkEnabled,
  isLibraryUpdating, isPlaybackAvailable, playback, selectedOutputName, onOpenAlbum, onOpenShortcut,
  availableShortcuts, onOpenHeardAlbum, audioModeBusy = false }: Props) {
  const { t } = useTranslation();
  const [history, setHistory] = useState<HistoryFile | null>(null);
  const [recentlyHeard, setRecentlyHeard] = useState<RecentlyHeardAlbum[]>([]);
  const [favoriteAlbums, setFavoriteAlbums] = useState<HeardAlbum[]>([]);
  const [shortcutIds, setShortcutIds] = useState<ApplianceShortcutId[]>(() => readApplianceShortcutPreference());
  const [editingShortcuts, setEditingShortcuts] = useState(false);
  const [shortcutDraft, setShortcutDraft] = useState<ApplianceShortcutId[]>([]);
  const [favoriteStatus, setFavoriteStatus] = useState<"loading" | "ready" | "error">("loading");
  const heardAlbumCache = useRef(new Map<string, Promise<import("../../utils/applianceHome").ResolvedHeardAlbum | null>>());
  const request = usePlaybackAttempt("appliance.home.continue-listening", "player.request");
  const favoriteAlbumActions = useQueueInsertion(useMemo(() => ({}), [favoriteAlbums, config.sources]), isPlaybackAvailable);

  useEffect(() => {
    let current = true;
    let unlisten: (() => void) | undefined;
    const reload = () => {
      void historyService.list()
        .then(value => { if (current) setHistory(value); })
        .catch(error => { if (current) logError("app.view-load", error); });
    };
    void historyService.subscribe(reload)
      .then(stop => { if (current) { unlisten = stop; reload(); } else stop(); })
      .catch(() => { if (current) reload(); });
    return () => { current = false; unlisten?.(); };
  }, []);

  const localEnabled = sourceEnabled(config, "local");
  const recentStatus = !localEnabled ? "ready" : localCatalogError ? "error" : localReady ? "ready" : "loading";
  const recentAlbums = useMemo(() => sourceEnabled(config, "local") && localReady
    ? recentlyAddedLocalAlbums(localAlbums, APPLIANCE_HOME_ALBUM_LIMIT) : [], [config.sources, localAlbums, localReady]);
  useEffect(() => {
    let current = true;
    if (!history) { setRecentlyHeard([]); return () => { current = false; }; }
    const sqliteAlbums = new Map<string, Promise<import("../../types/local").LocalAlbum | null>>();
    const remoteStatus = new Map<RemoteKind, ReturnType<typeof remoteLibraries.navidrome.status>>();
    const resolveAlbum = async (entry: import("../../services/history").HistoryEntry, albums: readonly LocalAlbum[]) => {
      const locator = entry.track.media_locator;
      if (!locator) return null;
      const requestKey = JSON.stringify([locator.kind, locator]);
      let cached = heardAlbumCache.current.get(requestKey);
      if (!cached) {
        const pending = (async () => {
          if (locator.kind === "local") {
            if (!localReady || !sourceEnabled(config, "local")) return null;
            let album: LocalAlbum | null;
            if (locator.uri.startsWith("sqlite-track://") || locator.uri.startsWith("sqlite-cue://")) {
              let result = sqliteAlbums.get(locator.uri);
              if (!result) {
                result = resolveSqliteAlbumForTrack(locator.uri).then(value => albums.find(candidate => candidate.id === value.album.id) ?? null).catch(() => null);
                sqliteAlbums.set(locator.uri, result);
              }
              album = await result;
            } else album = localAlbumForMedia({ kind: "local", uri: locator.uri, queue_index: 0 }, albums);
            return album ? { album: { kind: "local" as const, album,
              identity: JSON.stringify(["local", album.source_id ?? null, album.id]) } } : null;
          }
          if (locator.kind === "plex") {
            const navigation = await historyService.plexNavigation(entry.id);
            const album = navigation.album;
            if (!album.server_id || !album.library_id || !album.rating_key) return null;
            return { album: { kind: "plex" as const, album,
              identity: JSON.stringify(["plex", album.server_id, album.library_id, album.rating_key]) } };
          }
          if (locator.kind === "navidrome" || locator.kind === "jellyfin") {
            const service = remoteLibraries[locator.kind];
            const navigation = await service.songNavigation(locator);
            let reading = remoteStatus.get(locator.kind);
            if (!reading) { reading = service.status(); remoteStatus.set(locator.kind, reading); }
            const status = await reading;
            if (!status.connection_id || status.account_id !== navigation.account_id) return null;
            const detail = await service.album(status.connection_id, navigation.album_id);
            return { album: { kind: locator.kind, album: detail.album, connectionId: status.connection_id,
              accountId: navigation.account_id,
              identity: JSON.stringify([locator.kind, navigation.account_id, detail.album.id]) } };
          }
          return null;
        })();
        cached = pending.then(value => {
          if (!value && heardAlbumCache.current.get(requestKey) === cached) heardAlbumCache.current.delete(requestKey);
          return value;
        }).catch(() => {
          if (heardAlbumCache.current.get(requestKey) === cached) heardAlbumCache.current.delete(requestKey);
          return null;
        });
        if (heardAlbumCache.current.size >= 120) heardAlbumCache.current.delete(heardAlbumCache.current.keys().next().value!);
        heardAlbumCache.current.set(requestKey, cached);
      }
      return cached;
    };
    void recentlyHeardAlbums(history, config, localAlbums, resolveAlbum, 6, 60)
      .then(entries => { if (current) setRecentlyHeard(entries); });
    return () => { current = false; };
  }, [history, config.sources, localAlbums, localReady]);
  useEffect(() => {
    let current = true;
    const load = async () => {
      const resolved: HeardAlbum[] = [];
      let failed = false;
      setFavoriteStatus("loading");
      if (sourceEnabled(config, "local") || sourceEnabled(config, "plex")) {
        try {
          const favorites = await favoritesService.getFavorites();
          for (const favorite of favorites) {
            if (resolved.length >= APPLIANCE_HOME_ALBUM_LIMIT || !sourceEnabled(config, favorite.source)) continue;
            if (favorite.source === "local") {
              const album = localAlbumForFavorite(favorite, localAlbums, sqliteBacked);
              if (!album) continue;
              resolved.push({ kind: "local", album, identity: JSON.stringify(["local", album.source_id ?? null, album.id]) });
            } else {
              const serverId = favorite.plex_image?.server_id ?? config.plex_server_id;
              if (!serverId || !favorite.path_or_key || favorite.exists === false) continue;
              const album = { rating_key: favorite.path_or_key, title: favorite.title, artist: favorite.artist,
                server_id: serverId, thumb: favorite.plex_image ?? undefined };
              resolved.push({ kind: "plex", album, identity: JSON.stringify(["plex", serverId, favorite.path_or_key]) });
            }
          }
        } catch (error) { failed = true; logError("favorites.load", error); }
      }
      for (const kind of ["navidrome", "jellyfin"] as const) if (resolved.length < APPLIANCE_HOME_ALBUM_LIMIT && sourceEnabled(config, kind)) {
        try {
          const status = await remoteLibraries[kind].status();
          if (status.connection_id && status.account_id) {
            const albums = await remoteLibraries[kind].favorites(status.connection_id);
            for (const album of albums) {
              if (resolved.length >= APPLIANCE_HOME_ALBUM_LIMIT) break;
              resolved.push({ kind, album, connectionId: status.connection_id, accountId: status.account_id,
                identity: JSON.stringify([kind, status.account_id, album.id]) });
            }
          }
        } catch (error) { failed = true; logRemoteError(kind, "catalog", error); }
      }
      if (current) {
        setFavoriteAlbums(resolved);
        setFavoriteStatus(failed ? "error" : "ready");
      }
    };
    void load();
    return () => { current = false; };
  }, [config.sources, config.plex_server_id, localAlbums, sqliteBacked]);
  const favoritesState = favoriteStatus === "error" || (localEnabled && localCatalogError) ? "error"
    : favoriteStatus === "loading" || (localEnabled && !localReady) ? "loading" : "ready";
  const confirmedRoute = audioRouteStatusKind(playback.audio_route) === "uncertain"
    ? null : playback.audio_route?.route?.confirmed ?? null;
  const coordinated = playback.audio_route?.coordinatedMode;
  const legacyMode = confirmedRoute ? audioModeForRoute(confirmedRoute) : null;
  const confirmedMode = coordinated
    ? coordinated.confirmed === "equalizer" ? "equalized" : coordinated.confirmed ?? (legacyMode === "shared" ? legacyMode : null)
    : legacyMode;
  const modeLabel = confirmedMode === "equalized" ? t("equalizer.title")
    : confirmedMode ? t(`signalPath.${confirmedMode}`) : t("appliance.audioModeUnavailable");
  const cleanedOutputName = selectedOutputName?.trim()
    .replace(/\s*\((?:plug)?hw:[^)]*\)/gi, "")
    .replace(/\s+(?:plug)?hw:\S+/gi, "")
    .trim();
  const friendlyOutputName = cleanedOutputName && !/^(?:plug)?hw:/i.test(cleanedOutputName) ? cleanedOutputName : null;
  const dacName = confirmedRoute?.access === "exclusive" && confirmedRoute.destination.kind === "device" ? friendlyOutputName : null;
  const available = new Set(availableShortcuts);
  const catalog = ([
    { id: "direct", label: t("audioExperience.appliance.directLabel"), Icon: Headphones },
    { id: "equalizer", label: t("equalizer.title"), Icon: SlidersHorizontal },
    { id: "albums", label: t("localBrowser.tabAlbums"), Icon: Disc3 },
    { id: "artists", label: t("localBrowser.tabArtists"), Icon: UsersRound },
    { id: "favorites", label: t("sidebar.favorites"), Icon: Heart },
    { id: "playlists", label: t("sidebar.playlists"), Icon: ListMusic },
    { id: "radio", label: t("radio.title"), Icon: Radio },
    { id: "genres", label: t("appliance.shortcutLabels.genres"), Icon: Tags },
    { id: "decades", label: t("appliance.shortcutLabels.decades"), Icon: CalendarDays },
    { id: "explore", label: t("explore.title"), Icon: Compass },
    { id: "history", label: t("history.title"), Icon: History },
    { id: "sessions", label: t("sessions.title"), Icon: Play },
    { id: "compare", label: t("editions.menu"), Icon: GitCompareArrows },
    { id: "sources", label: t("appliance.shortcutLabels.sources"), Icon: Database },
    { id: "audio-output", label: t("appliance.audioOutput"), Icon: Speaker },
    { id: "library-refresh", label: t("sqliteLibrary.refreshLibrary"), Icon: RotateCcw },
    { id: "remote", label: t("remote.title"), Icon: Smartphone },
    { id: "settings", label: t("appliance.settings"), Icon: Settings },
    { id: "player", label: t("appliance.player"), Icon: Layers3 },
  ] satisfies { id: ApplianceShortcutId; label: string; Icon: typeof Disc3 }[]).filter(item => available.has(item.id));
  const selectedShortcuts = shortcutIds.filter(id => available.has(id)).slice(0, 6);
  const shortcutCatalog = new Map(catalog.map(item => [item.id, item]));
  const visibleShortcuts = selectedShortcuts.flatMap(id => {
    const item = shortcutCatalog.get(id);
    return item ? [{ ...item, active: id === "direct" ? confirmedMode === "direct" : id === "equalizer" ? confirmedMode === "equalized" : false }] : [];
  });
  const customizeShortcuts = () => {
    setShortcutDraft(selectedShortcuts);
    setEditingShortcuts(true);
  };
  const saveShortcuts = () => {
    const next = shortcutDraft.filter(id => available.has(id)).slice(0, 6);
    saveApplianceShortcutPreference(next);
    setShortcutIds(next);
    setEditingShortcuts(false);
  };
  const restoreShortcuts = () => setShortcutDraft(DEFAULT_APPLIANCE_SHORTCUTS.filter(id => available.has(id)));
  const toggleShortcut = (id: ApplianceShortcutId) => setShortcutDraft(current => current.includes(id)
    ? current.filter(item => item !== id) : current.length < 6 ? [...current, id] : current);
  const moveShortcut = (id: ApplianceShortcutId, offset: -1 | 1) => setShortcutDraft(current => {
    const index = current.indexOf(id);
    const nextIndex = index + offset;
    if (index < 0 || nextIndex < 0 || nextIndex >= current.length) return current;
    const next = [...current];
    [next[index], next[nextIndex]] = [next[nextIndex], next[index]];
    return next;
  });

  const loadHeardAlbumQueue = async (heard: HeardAlbum) => {
    if (heard.kind === "local") return loadLocalAlbumQueue(heard.album);
    if (heard.kind === "plex") return (await plexService.getAlbumTracks(heard.album.rating_key)).map(track => plexQueueTrack(track, heard.album));
    const detail = await remoteLibraries[heard.kind].album(heard.connectionId, heard.album.id);
    return detail.songs.map(song => navidromeQueueTrack({ connection_id: heard.connectionId, account_id: heard.accountId,
      server: null, username: null }, song, heard.kind));
  };
  const openHeardAlbum = (heard: HeardAlbum) => {
    if (!isPlaybackAvailable) return;
    if (heard.kind === "local") onOpenAlbum(heard.album);
    else onOpenHeardAlbum(heard);
  };
  const playHeardAlbum = (heard: HeardAlbum) => {
    if (!isPlaybackAvailable || (heard.kind === "local" && heard.album.playback_available === false)) return;
    void request.run(async intent => {
      if (heard.kind === "navidrome" || heard.kind === "jellyfin") await remoteLibraries[heard.kind].play(heard.connectionId, heard.album.id, 0, intent);
      else await audioService.playTracks(await loadHeardAlbumQueue(heard), 0, intent);
    });
  };

  return <main className="appliance-home" aria-label={t("appliance.home")}>
    <header className="appliance-home-heading">
      <h1>{t("appliance.yourMusic")}</h1>
      <p className="appliance-home-device" role="status" aria-live="polite">
        <span>{dacName ?? t("appliance.audioOutput")}</span><span>{modeLabel}</span>
      </p>
    </header>

    <section className="appliance-home-shortcuts" aria-labelledby="appliance-home-shortcuts-title">
      <div className="appliance-home-shortcuts-heading">
        <h2 id="appliance-home-shortcuts-title">{t("appliance.quickActions")}</h2>
        <button type="button" className="appliance-shortcut-customize" onClick={customizeShortcuts}
          aria-label={t("appliance.shortcutSettings.open")} aria-expanded={editingShortcuts}>
          <Settings2 aria-hidden="true" /><span>{t("appliance.shortcutSettings.customize")}</span>
        </button>
      </div>
      <nav aria-label={t("appliance.quickActions")} aria-busy={audioModeBusy}>
        {visibleShortcuts.map(({ id, label, Icon, active }) => <button key={id} type="button"
          data-appliance-shortcut={id} data-active={active ? "true" : undefined} aria-current={active ? "true" : undefined}
          disabled={audioModeBusy && (id === "direct" || id === "equalizer")} onClick={() => onOpenShortcut(id)} title={label}>
          <Icon aria-hidden="true" /><span>{label}</span>
        </button>)}
      </nav>
      {editingShortcuts && <section className="appliance-shortcut-editor" aria-label={t("appliance.shortcutSettings.title")}>
        <div className="appliance-shortcut-editor-heading">
          <div><h3>{t("appliance.shortcutSettings.title")}</h3><p>{t("appliance.shortcutSettings.count", { count: shortcutDraft.length })}</p></div>
          <button type="button" className="appliance-shortcut-close" onClick={() => setEditingShortcuts(false)} aria-label={t("appliance.shortcutSettings.close")}><X aria-hidden="true" /></button>
        </div>
        <div className="appliance-shortcut-editor-list">
          {catalog.map(({ id, label, Icon }) => {
            const selected = shortcutDraft.includes(id);
            const index = shortcutDraft.indexOf(id);
            return <div key={id} className="appliance-shortcut-option" data-shortcut-option={id} data-selected={selected ? "true" : undefined}>
              <label><input type="checkbox" checked={selected} disabled={!selected && shortcutDraft.length >= 6}
                onChange={() => toggleShortcut(id)} /><Icon aria-hidden="true" /><span>{label}</span></label>
              {selected && <div className="appliance-shortcut-order">
                <button type="button" disabled={index === 0} aria-label={t("appliance.shortcutSettings.moveUp", { title: label })} onClick={() => moveShortcut(id, -1)}><ChevronUp aria-hidden="true" /></button>
                <button type="button" disabled={index === shortcutDraft.length - 1} aria-label={t("appliance.shortcutSettings.moveDown", { title: label })} onClick={() => moveShortcut(id, 1)}><ChevronDown aria-hidden="true" /></button>
              </div>}
            </div>;
          })}
        </div>
        <div className="appliance-shortcut-editor-actions">
          <button type="button" onClick={restoreShortcuts}><RotateCcw aria-hidden="true" />{t("appliance.shortcutSettings.restore")}</button>
          <span />
          <button type="button" onClick={() => setEditingShortcuts(false)}>{t("appliance.shortcutSettings.cancel")}</button>
          <button type="button" className="appliance-shortcut-save" onClick={saveShortcuts}><Check aria-hidden="true" />{t("appliance.shortcutSettings.save")}</button>
        </div>
      </section>}
    </section>

    <section className="appliance-home-section appliance-home-favorites" data-home-compact={!favoriteAlbums.length || undefined} aria-busy={favoritesState === "loading"} aria-labelledby="appliance-home-favorites-title">
      <div className="appliance-home-section-heading"><h2 id="appliance-home-favorites-title">{t("favorites.title")}</h2>
        <button type="button" className="appliance-home-view-all" onClick={() => onOpenShortcut("favorites")}>{t("appliance.viewAll")}</button></div>
      {(favoritesState !== "ready" || favoriteAlbums.length === 0) && <p className="appliance-home-section-status" role="status" data-state={favoritesState}>
        {t(`appliance.homeShelves.favorites.${favoritesState}`)}
      </p>}
      {favoriteAlbums.length > 0 && <ApplianceAlbumCarousel className="appliance-favorite-grid"
        label={t("favorites.title")} previousLabel={t("appliance.homeShelves.previousFavorites")}
        nextLabel={t("appliance.homeShelves.nextFavorites")} sparse={favoriteAlbums.length <= 2}>
        {favoriteAlbums.map(heard => {
          const album = heard.album;
          const request = { track: { title: album.title, artist: album.artist, album: album.title }, scope: "album" as const,
            current: () => sourceEnabled(config, heard.kind) && favoriteAlbums.some(item => item.identity === heard.identity),
            load: () => loadHeardAlbumQueue(heard) };
          const artwork = heard.kind === "local"
            ? <LocalSearchAlbumArtwork album={heard.album} active localReady={localReady} sqliteBacked={sqliteBacked} onlineArtworkEnabled={onlineArtworkEnabled} isLibraryUpdating={isLibraryUpdating} className="appliance-favorite-artwork" />
            : heard.kind === "plex" && heard.album.thumb ? <PlexImage image={heard.album.thumb} alt="" className="appliance-favorite-artwork" fallback={<Disc3 size={40} />} />
              : heard.kind === "navidrome" || heard.kind === "jellyfin" ? <RemoteSource kind={heard.kind}><NavidromeArtwork connection={heard.connectionId} id={heard.album.cover_id} className="appliance-favorite-artwork" /></RemoteSource> : <Disc3 size={40} />;
          const origin = heard.kind === "local" ? t("history.local") : t(`history.${heard.kind}`);
          return <div key={heard.identity} className="appliance-favorite-card" onContextMenu={event => favoriteAlbumActions.open(event, request)}>
            <div className="appliance-favorite-art" data-carousel-art><button type="button" className="appliance-favorite-cover" onClick={() => openHeardAlbum(heard)} aria-label={t("appliance.openRecentAlbum", { title: album.title })}>{artwork}</button>
              <span className="appliance-favorite-queue">{favoriteAlbumActions.trigger(request)}</span>
              <button type="button" className="appliance-favorite-play" onClick={() => playHeardAlbum(heard)} aria-label={t("common.playAlbum")} title={t("common.playAlbum")}><Play size={20} fill="currentColor" /></button></div>
            <button type="button" className="appliance-favorite-copy" onClick={() => openHeardAlbum(heard)}><strong>{album.title}</strong><span>{album.artist}</span><small>{origin}</small></button>
          </div>;
        })}
      </ApplianceAlbumCarousel>}
      {favoriteAlbumActions.menu}{favoriteAlbumActions.notice}
    </section>

    {recentlyHeard.length > 0 && <section className="appliance-home-section appliance-home-heard" aria-labelledby="appliance-home-heard-title">
      <div className="appliance-home-section-heading">
        <h2 id="appliance-home-heard-title">{t("appliance.recentlyHeard")}</h2>
        <button type="button" className="appliance-home-view-all" onClick={() => onOpenShortcut("history")}>{t("appliance.viewHistory")}</button>
      </div>
      <div className="appliance-heard-grid">
        {recentlyHeard.map(({ album: heard, entry }) => {
          const album = heard.album;
          const artwork = heard.kind === "local"
            ? <LocalSearchAlbumArtwork album={heard.album} active localReady={localReady} sqliteBacked={sqliteBacked}
                onlineArtworkEnabled={onlineArtworkEnabled} isLibraryUpdating={isLibraryUpdating} className="appliance-heard-artwork" />
            : heard.kind === "plex" && heard.album.thumb
              ? <PlexImage image={heard.album.thumb} alt="" className="appliance-heard-artwork" fallback={<TrackArtwork track={entry.track} alt="" />} />
              : heard.kind === "navidrome" || heard.kind === "jellyfin"
                ? <RemoteSource kind={heard.kind}><NavidromeArtwork connection={heard.connectionId} id={heard.album.cover_id} className="appliance-heard-artwork" /></RemoteSource>
                : <TrackArtwork track={entry.track} alt="" />;
          const origin = heard.kind === "local" ? t("history.local") : t(`history.${heard.kind}`);
          return <div key={heard.identity} className="appliance-heard-item" role="link" tabIndex={0}
            aria-label={t("appliance.openRecentAlbum", { title: album.title })} onClick={() => openHeardAlbum(heard)}
            onKeyDown={event => { if (event.key === "Enter" || event.key === " ") { event.preventDefault(); openHeardAlbum(heard); } }}>
            <span className="appliance-heard-art">{artwork}</span>
            <span className="appliance-heard-copy"><strong>{album.title}</strong><span>{album.artist || t("appliance.artistUnavailable")}</span><small>{origin}</small></span>
            <button type="button" className="appliance-heard-play" aria-label={t("common.playAlbum")} title={t("common.playAlbum")}
              disabled={!isPlaybackAvailable || (heard.kind === "local" && heard.album.playback_available === false)}
              onClick={event => { event.stopPropagation(); playHeardAlbum(heard); }}><Play aria-hidden="true" size={20} fill="currentColor" /></button>
          </div>;
        })}
      </div>
      <PlaybackRequestNotice failure={request.failure} />
    </section>}

    <section className="appliance-home-section appliance-home-recent" data-home-compact={!recentAlbums.length || undefined} aria-busy={recentStatus === "loading"} aria-labelledby="appliance-home-recent-title">
      <div className="appliance-home-section-heading">
        <h2 id="appliance-home-recent-title">{t("appliance.recentlyAdded")}</h2>
      </div>
      {recentAlbums.length === 0 && <p className="appliance-home-section-status" role="status" data-state={recentStatus}>
        {t(`appliance.homeShelves.recent.${recentStatus}`)}
      </p>}
      {recentAlbums.length > 0 && <ApplianceAlbumCarousel className="appliance-recent-grid"
        label={t("appliance.recentlyAdded")} previousLabel={t("appliance.homeShelves.previousRecent")}
        nextLabel={t("appliance.homeShelves.nextRecent")} sparse={recentAlbums.length <= 2}>
        {recentAlbums.map(album => <button key={album.id} type="button" className="appliance-recent-album"
          aria-label={t("appliance.openRecentAlbum", { title: album.title })} onClick={() => onOpenAlbum(album)}>
          <span className="appliance-recent-art" data-carousel-art>
            <LocalSearchAlbumArtwork album={album} active localReady={localReady} sqliteBacked={sqliteBacked}
              onlineArtworkEnabled={onlineArtworkEnabled} isLibraryUpdating={isLibraryUpdating}
              className="appliance-recent-artwork" />
          </span>
          <span className="appliance-recent-copy"><strong>{album.title}</strong><span>{album.artist}</span></span>
        </button>)}
      </ApplianceAlbumCarousel>}
    </section>
  </main>;
}
