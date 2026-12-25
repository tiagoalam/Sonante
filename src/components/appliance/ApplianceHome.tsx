import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { CalendarDays, Check, ChevronDown, ChevronLeft, ChevronRight, ChevronUp, Compass, Database, Disc3, GitCompareArrows, Headphones, Heart, History, Layers3, ListMusic, Play, Radio, RotateCcw, Settings, Settings2, SlidersHorizontal, Smartphone, Speaker, Tags, UsersRound, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { audioService } from "../../services/audio";
import type { AppConfig } from "../../types/config";
import type { LocalAlbum } from "../../types/local";
import type { PlaybackStatus } from "../../types/audio";
import { plexService } from "../../services/plex";
import { remoteLibraries } from "../../services/navidrome";
import { RemoteSource } from "../source/RemoteSource";
import { navidromeQueueTrack } from "../../utils/navidromeTracks";
import { plexQueueTrack } from "../../utils/queueActions";
import { usePlaybackAttempt } from "../../utils/usePlaybackAttempt";
import { sourceEnabled } from "../../utils/musicSources";
import { DEFAULT_APPLIANCE_SHORTCUTS, readApplianceShortcutPreference, saveApplianceShortcutPreference, type ApplianceShortcutId } from "../../utils/appBootstrap";
import { loadLocalAlbumQueue } from "../../utils/queueAlbumLoader";
import { audioModeForRoute, audioRouteStatusKind } from "../../utils/audioExperience";
import { discoverLanguage } from "../../utils/plexDiscoverPresentation";
import { LocalSearchAlbumArtwork } from "../SearchAlbumArtwork";
import { PlaybackRequestNotice } from "../PlaybackRequestNotice";
import { useQueueInsertion } from "../QueueInsertionMenu";
import { TrackArtwork } from "../TrackArtwork";
import { PlexImage } from "../PlexImage";
import { Artwork as NavidromeArtwork } from "../NavidromeArtwork";
import { ExploreSourceTabs } from "../ExploreSourceTabs";
import type { HeardAlbum } from "../../utils/applianceHome";
import type { HomeItem } from "../../utils/homeCache";
import { carouselNavigation, carouselStep } from "../../utils/applianceAlbumCarousel.ts";
import { APPLIANCE_HEARD_LIMIT, useApplianceShelves, type RemoteConfigured, type ShelfStatus } from "./useApplianceShelves";

/** Cards drawn invisibly while a shelf has nothing, so that its place is already the right size. */
const PLACEHOLDERS = [0, 1, 2, 3, 4, 5];

interface ApplianceAlbumCarouselProps {
  label: string;
  previousLabel: string;
  nextLabel: string;
  children: ReactNode;
  className: string;
  sparse: boolean;
  placeholder: boolean;
}

function ApplianceAlbumCarousel({ label, previousLabel, nextLabel, children, className, sparse, placeholder }: ApplianceAlbumCarouselProps) {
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

  return <div ref={container} aria-hidden={placeholder || undefined} className="appliance-album-carousel" data-home-sparse={sparse || undefined}
    data-carousel-overflow={navigation.overflow || undefined} data-carousel-placeholder={placeholder || undefined}>
    {navigation.overflow && <button type="button" className="appliance-album-carousel-arrow appliance-album-carousel-previous"
      aria-label={previousLabel} disabled={navigation.start} onClick={() => move(-1)}><ChevronLeft aria-hidden="true" /></button>}
    <div ref={viewport} className={className} tabIndex={placeholder ? -1 : 0} role="group" aria-label={label}>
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
  remoteConfigured?: RemoteConfigured;
}

export function ApplianceHome({ config, localAlbums, localReady, localCatalogError, sqliteBacked, onlineArtworkEnabled,
  isLibraryUpdating, isPlaybackAvailable, playback, selectedOutputName, onOpenAlbum, onOpenShortcut,
  availableShortcuts, onOpenHeardAlbum, audioModeBusy = false, remoteConfigured = {} }: Props) {
  const { t, i18n } = useTranslation();
  const [shortcutIds, setShortcutIds] = useState<ApplianceShortcutId[]>(() => readApplianceShortcutPreference());
  const [editingShortcuts, setEditingShortcuts] = useState(false);
  const [shortcutDraft, setShortcutDraft] = useState<ApplianceShortcutId[]>([]);
  const { tabs, tab, selectTab, recent, heard, favorites } = useApplianceShelves({ config, localAlbums, localReady,
    localCatalogError, sqliteBacked, language: discoverLanguage(i18n?.language ?? "en"), remoteConfigured });
  const request = usePlaybackAttempt("appliance.home.continue-listening", "player.request");
  const favoriteAlbumActions = useQueueInsertion(useMemo(() => ({}), [favorites.items.map(item => item.album.identity).join(), config.sources]), isPlaybackAvailable);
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

  /** A kept card becomes live once its catalog or server is there again. */
  const current = (card: HeardAlbum): { card: HeardAlbum; ready: boolean } => {
    if (card.kind === "plex") return { card, ready: true };
    if (card.kind !== "local") return { card, ready: !!card.connectionId };
    const album = localReady ? localAlbums.find(candidate => candidate.id === card.album.id
      && (candidate.source_id ?? null) === (card.album.source_id ?? null)) : undefined;
    return album ? { card: { ...card, album }, ready: true } : { card, ready: false };
  };
  const loadHeardAlbumQueue = async (heard: HeardAlbum) => {
    if (heard.kind === "local") return loadLocalAlbumQueue(heard.album);
    if (heard.kind === "plex") return (await plexService.getAlbumTracks(heard.album.rating_key)).map(track => plexQueueTrack(track, heard.album));
    const detail = await remoteLibraries[heard.kind].album(heard.connectionId, heard.album.id);
    return detail.songs.map(song => navidromeQueueTrack({ connection_id: heard.connectionId, account_id: heard.accountId,
      server: null, username: null }, song, heard.kind));
  };
  const openHeardAlbum = (heard: HeardAlbum) => {
    const live = current(heard);
    if (!live.ready) return;
    if (live.card.kind === "local") return isPlaybackAvailable ? onOpenAlbum(live.card.album) : undefined;
    if (isPlaybackAvailable) onOpenHeardAlbum(live.card);
  };
  const playHeardAlbum = (heard: HeardAlbum) => {
    const { card, ready } = current(heard);
    if (!ready || !isPlaybackAvailable || (card.kind === "local" && card.album.playback_available === false)) return;
    void request.run(async intent => {
      if (card.kind === "navidrome" || card.kind === "jellyfin") await remoteLibraries[card.kind].play(card.connectionId, card.album.id, 0, intent);
      else await audioService.playTracks(await loadHeardAlbumQueue(card), 0, intent);
    });
  };
  const artwork = (heard: HeardAlbum, className: string, fallback: ReactNode) => heard.kind === "local"
    ? <LocalSearchAlbumArtwork album={heard.album} active localReady={localReady} sqliteBacked={sqliteBacked}
        onlineArtworkEnabled={onlineArtworkEnabled} isLibraryUpdating={isLibraryUpdating} className={className} />
    : heard.kind === "plex" ? heard.album.thumb ? <PlexImage image={heard.album.thumb} alt="" className={className} fallback={fallback} /> : fallback
      : <RemoteSource kind={heard.kind}><NavidromeArtwork connection={heard.connectionId} id={heard.connectionId ? heard.album.cover_id : null} className={className} /></RemoteSource>;
  const origin = (heard: HeardAlbum) => heard.kind === "local" ? t("history.local") : t(`history.${heard.kind}`);
  const retryButton = (retry: () => void) => <button type="button" className="appliance-home-retry" onClick={retry}>{t("appliance.homeShelves.retry")}</button>;
  /** What an empty shelf says, over the place kept for it. */
  const message = (shelf: "favorites" | "recent" | "heard", state: ShelfStatus, retry: () => void) =>
    <div className="appliance-home-section-status" data-state={state}>
      <p role="status">{t(`appliance.homeShelves.${shelf}.${state}`)}</p>{state === "error" && retryButton(retry)}
    </div>;
  /** A failed update of a shelf that still shows what it had. */
  const note = (items: readonly HomeItem[], state: ShelfStatus, retry: () => void) => items.length > 0 && state === "error"
    ? <p className="appliance-home-section-note" role="status"><span>{t("appliance.homeShelves.stale")}</span>{retryButton(retry)}</p> : null;

  return <main className="appliance-home" aria-label={t("appliance.home")}>
    <header className="appliance-home-heading">
      <h1>{t("appliance.yourMusic")}</h1>
      <p className="appliance-home-device" role="status" aria-live="polite">
        <span>{dacName ?? t("appliance.audioOutput")}</span><span>{modeLabel}</span>
      </p>
    </header>

    <section className="appliance-home-shortcuts" aria-label={t("appliance.quickActions")}>
      <div className="appliance-home-shortcuts-row">
      <nav aria-label={t("appliance.quickActions")} aria-busy={audioModeBusy}>
        {visibleShortcuts.map(({ id, label, Icon, active }) => <button key={id} type="button"
          data-appliance-shortcut={id} data-active={active ? "true" : undefined} aria-current={active ? "true" : undefined}
          disabled={audioModeBusy && (id === "direct" || id === "equalizer")} onClick={() => onOpenShortcut(id)} title={label}>
          <Icon aria-hidden="true" /><span>{label}</span>
        </button>)}
      </nav>
        <button type="button" className="appliance-shortcut-customize" onClick={customizeShortcuts}
          aria-label={t("appliance.shortcutSettings.open")} aria-expanded={editingShortcuts}>
          <Settings2 aria-hidden="true" /><span>{t("appliance.shortcutSettings.customize")}</span>
        </button>
      </div>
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

    <section className="appliance-home-section appliance-home-recent" aria-busy={recent.status === "loading"} aria-labelledby="appliance-home-recent-title">
      <div className="appliance-home-section-heading">
        <h2 id="appliance-home-recent-title">{t("appliance.recentlyAdded")}</h2>
        {note(recent.items, recent.status, recent.retry)}
        {tabs.length > 1 && tab && <ExploreSourceTabs source={tab} sources={tabs} onChange={selectTab} compact />}
      </div>
      <div className="appliance-home-shelf">
        <ApplianceAlbumCarousel key={tab ?? "none"} className="appliance-recent-grid"
          label={t("appliance.recentlyAdded")} previousLabel={t("appliance.homeShelves.previousRecent")}
          nextLabel={t("appliance.homeShelves.nextRecent")} sparse={recent.items.length > 0 && recent.items.length <= 2} placeholder={!recent.items.length}>
          {recent.items.length ? recent.items.map(({ album: card }) => <button key={card.identity} type="button" className="appliance-recent-album"
            aria-label={t("appliance.openRecentAlbum", { title: card.album.title })}
            onClick={() => { const live = current(card); if (live.card.kind === "local") { if (live.ready) onOpenAlbum(live.card.album); } else openHeardAlbum(card); }}>
            <span className="appliance-recent-art" data-carousel-art>{artwork(current(card).card, "appliance-recent-artwork", <Disc3 size={40} />)}</span>
            <span className="appliance-recent-copy"><strong>{card.album.title}</strong><span>{card.album.artist}</span></span>
          </button>) : PLACEHOLDERS.map(index => <span key={index} className="appliance-recent-album">
            <span className="appliance-recent-art" data-carousel-art />
            <span className="appliance-recent-copy"><strong>{"\u00a0"}</strong><span>{"\u00a0"}</span></span>
          </span>)}
        </ApplianceAlbumCarousel>
        {!recent.items.length && message("recent", recent.status, recent.retry)}
      </div>
    </section>

    <section className="appliance-home-section appliance-home-heard" aria-busy={heard.status === "loading"} aria-labelledby="appliance-home-heard-title">
      <div className="appliance-home-section-heading">
        <h2 id="appliance-home-heard-title">{t("appliance.recentlyHeard")}</h2>
        {note(heard.items, heard.status, heard.retry)}
        <button type="button" className="appliance-home-view-all" onClick={() => onOpenShortcut("history")}>{t("appliance.viewHistory")}</button>
      </div>
      <div className="appliance-home-shelf">
        <div className="appliance-heard-grid">
          {heard.items.map(({ album: kept, played }) => {
            const entry = heard.tracks.get(played?.id ?? "");
            const { card, ready } = current(kept);
            const album = card.album;
            const fallback = <TrackArtwork track={entry ?? {}} alt="" />;
            return <div key={card.identity} className="appliance-heard-item" role="link" tabIndex={0}
              aria-label={t("appliance.openRecentAlbum", { title: album.title })} onClick={() => openHeardAlbum(kept)}
              onKeyDown={event => { if (event.key === "Enter" || event.key === " ") { event.preventDefault(); openHeardAlbum(kept); } }}>
              <span className="appliance-heard-art">{artwork(card, "appliance-heard-artwork", fallback)}</span>
              <span className="appliance-heard-copy"><strong>{album.title}</strong><span>{album.artist || t("appliance.artistUnavailable")}</span><small>{origin(card)}</small></span>
              <button type="button" className="appliance-heard-play" aria-label={t("common.playAlbum")} title={t("common.playAlbum")}
                disabled={!ready || !isPlaybackAvailable || (card.kind === "local" && card.album.playback_available === false)}
                onClick={event => { event.stopPropagation(); playHeardAlbum(kept); }}><Play aria-hidden="true" size={20} fill="currentColor" /></button>
            </div>;
          })}
          {Array.from({ length: Math.max(0, APPLIANCE_HEARD_LIMIT - heard.items.length) }, (_, index) =>
            <div key={index} className="appliance-heard-item" data-placeholder aria-hidden="true">
              <span className="appliance-heard-art" />
              <span className="appliance-heard-copy"><strong>{"\u00a0"}</strong><span>{"\u00a0"}</span><small>{"\u00a0"}</small></span>
            </div>)}
        </div>
        {!heard.items.length && message("heard", heard.status, heard.retry)}
      </div>
      <PlaybackRequestNotice failure={request.failure} />
    </section>

    <section className="appliance-home-section appliance-home-favorites" aria-busy={favorites.status === "loading"} aria-labelledby="appliance-home-favorites-title">
      <div className="appliance-home-section-heading"><h2 id="appliance-home-favorites-title">{t("favorites.title")}</h2>
        {note(favorites.items, favorites.status, favorites.retry)}
        <button type="button" className="appliance-home-view-all" onClick={() => onOpenShortcut("favorites")}>{t("appliance.viewAll")}</button></div>
      <div className="appliance-home-shelf">
        <ApplianceAlbumCarousel className="appliance-favorite-grid"
          label={t("favorites.title")} previousLabel={t("appliance.homeShelves.previousFavorites")}
          nextLabel={t("appliance.homeShelves.nextFavorites")} sparse={favorites.items.length > 0 && favorites.items.length <= 2} placeholder={!favorites.items.length}>
          {favorites.items.length ? favorites.items.map(({ album: kept }) => {
            const { card, ready } = current(kept);
            const album = card.album;
            const queue = { track: { title: album.title, artist: album.artist, album: album.title }, scope: "album" as const,
              current: () => sourceEnabled(config, card.kind) && favorites.items.some(item => item.album.identity === card.identity),
              load: () => loadHeardAlbumQueue(card) };
            return <div key={card.identity} className="appliance-favorite-card" onContextMenu={event => { if (ready) favoriteAlbumActions.open(event, queue); }}>
              <div className="appliance-favorite-art" data-carousel-art><button type="button" className="appliance-favorite-cover" onClick={() => openHeardAlbum(kept)} aria-label={t("appliance.openRecentAlbum", { title: album.title })}>{artwork(card, "appliance-favorite-artwork", <Disc3 size={40} />)}</button>
                {ready && <span className="appliance-favorite-queue">{favoriteAlbumActions.trigger(queue)}</span>}
                <button type="button" className="appliance-favorite-play" disabled={!ready} onClick={() => playHeardAlbum(kept)} aria-label={t("common.playAlbum")} title={t("common.playAlbum")}><Play size={20} fill="currentColor" /></button></div>
              <button type="button" className="appliance-favorite-copy" onClick={() => openHeardAlbum(kept)}><strong>{album.title}</strong><span>{album.artist}</span><small>{origin(card)}</small></button>
            </div>;
          }) : PLACEHOLDERS.map(index => <div key={index} className="appliance-favorite-card">
            <div className="appliance-favorite-art" data-carousel-art />
            <span className="appliance-favorite-copy"><strong>{"\u00a0"}</strong><span>{"\u00a0"}</span><small>{"\u00a0"}</small></span>
          </div>)}
        </ApplianceAlbumCarousel>
        {!favorites.items.length && message("favorites", favorites.status, favorites.retry)}
      </div>
      {favoriteAlbumActions.menu}
    </section>
  </main>;
}
