import { invoke } from "@tauri-apps/api/core";
import { forgottenAlbums, type ForgottenHistory } from "../utils/forgottenAlbums";
import { useQueueInsertion } from "./QueueInsertionMenu";
import { loadLocalAlbumQueue } from "../utils/queueAlbumLoader";
import { logError } from "../utils/frontendDiagnostics";
import React, { useEffect, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import { ArrowLeft, Compass, RefreshCw, UserRound, ChevronLeft, ChevronRight, Guitar, Piano, Mic2, Radio, Headphones, Music2, Disc3, AudioLines, ListMusic } from "lucide-react";
import { useTranslation } from "react-i18next";
import { createExploreSession, exploreOriginName, EXPLORE_PAGE_SIZE, EXPLORE_SUGGESTION_COUNT } from "../utils/explore";
import { exploreGenreCardStyle, assignExploreGenreColors, assignExploreGenreIcons } from "../utils/exploreGenreCards";
import { albumShelfEdges, albumShelfLayout, albumShelfTarget } from "../utils/exploreAlbumShelf";
import type { ExploreArtistGroup, ExploreContext, ExploreEntry, ExploreShelfId } from "../utils/explore";
import { artistPortraitInitials } from "../utils/artistInitials";
import { localArtworkResolver, localAlbumThumbnails } from "../utils/localArtworkSession";
import { historyService, type HistoryEntry, type HistoryFile } from "../services/history";
import { favoritesService } from "../services/favorites";
import { localExploreCollections } from "../utils/musicInsights";
import type { FavoriteAlbum } from "../types/favorite";
import { ExploreGenreSlice } from "./ExploreGenreSlice";
import { AlbumArtworkPlaceholder } from "./AlbumArtworkPlaceholder";
import { CoverPlay } from "./source/CoverPlay";
import { SurpriseAlbum } from "./SurpriseAlbum";
import { localSurprise } from "./surpriseSources";
import { ApplianceExploreToolbar, type ApplianceExploreNavigation } from "./appliance/ApplianceExploreToolbar";

const genreIcons = { guitar: Guitar, piano: Piano, mic: Mic2, radio: Radio, headphones: Headphones, music: Music2, disc: Disc3, audio: AudioLines, playlist: ListMusic };

export const ExploreAlbumCard: React.FC<{ entry: ExploreEntry; current: () => boolean; revision: number; active: boolean;
  onPlay?: (entry: ExploreEntry, current: () => boolean) => Promise<void>; isPlaybackAvailable?: boolean;
  onlineArtworkEnabled?: boolean; artworkBlocked?: boolean; artworkOnly?: boolean; fallback?: React.ReactNode; sqliteBacked?: boolean; appliance?: boolean; onOpen: () => void }> = ({ entry, current, revision, active, onPlay, isPlaybackAvailable = false, onlineArtworkEnabled = false, artworkBlocked = false, artworkOnly = false, fallback, sqliteBacked = false, appliance = false, onOpen }) => {
  const { t } = useTranslation();
  const [cover, setCover] = useState<string | null>(() => localArtworkResolver.get(entry.album.id));
  const [phase, setPhase] = useState<"idle" | "loading" | "ready" | "missing" | "error">("idle");
  const [visible, setVisible] = useState(() => typeof IntersectionObserver === "undefined");
  const cardNode = useRef<HTMLElement | null>(null);
  const live = useRef(current); live.current = current;
  const flags = useRef({ active, onlineArtworkEnabled, artworkBlocked });
  flags.current = { active, onlineArtworkEnabled, artworkBlocked };
  const [playing, setPlaying] = useState(false);
  const [playError, setPlayError] = useState(false);
  const pending = useRef(false);
  const sourcePlaybackAvailable = isPlaybackAvailable;
  const playbackEpoch = useRef(0);
  const mounted = useRef(false);
  useLayoutEffect(() => { mounted.current = true; return () => { mounted.current = false; }; }, []);
  useLayoutEffect(() => {
    playbackEpoch.current++;
    return () => { playbackEpoch.current++; };
  }, [entry, revision, active, isPlaybackAvailable, artworkBlocked]);
  const handlePlay = async () => {
    if (pending.current || !active || !sourcePlaybackAvailable || artworkBlocked || !live.current() || !onPlay) return;
    pending.current = true; setPlaying(true); setPlayError(false);
    const epoch = playbackEpoch.current;
    const valid = () => epoch === playbackEpoch.current && flags.current.active && !flags.current.artworkBlocked && live.current();
    try { await onPlay(entry, valid); }
    catch (error) {
      logError("local.album-play", error);
      if (valid()) setPlayError(true);
    } finally { pending.current = false; if (mounted.current) setPlaying(false); }
  };
  const queueContext = useMemo(() => ({}), [entry, revision, active]);
  const queueActions = useQueueInsertion(queueContext, active && sourcePlaybackAvailable && !artworkBlocked && !artworkOnly);
  const albumRequest = { track: { title: entry.album.title, artist: entry.album.artist, album: entry.album.title }, scope: "album" as const,
    load: () => loadLocalAlbumQueue(entry.album), current: () => live.current() };
  const origin = `${t(`explore.sources.${entry.source}`)} · ${exploreOriginName(entry) ?? t("explore.unknownOrigin")}`;
  useEffect(() => {
    if (!active || typeof IntersectionObserver === "undefined" || !cardNode.current) return;
    const observer = new IntersectionObserver(entries => {
      if (entries.some(item => item.isIntersecting)) { setVisible(true); observer.disconnect(); }
    }, { rootMargin: "150px" });
    observer.observe(cardNode.current);
    return () => observer.disconnect();
  }, [entry.key, active]);
  useEffect(() => {
    const persistedThumbnail = sqliteBacked && entry.source === "local" ? localAlbumThumbnails.get(entry.album) : null;
    if (persistedThumbnail) localArtworkResolver.seedPersistedLocal(entry.album.id, persistedThumbnail);
    const cached = persistedThumbnail ?? localArtworkResolver.get(entry.album.id);
    setCover(cached); setPhase(cached ? "ready" : "idle");
    return localArtworkResolver.subscribe(entry.album.id, value => {
      if (flags.current.active && live.current()) { setCover(value); setPhase("ready"); }
    });
  }, [entry.album, entry.source, sqliteBacked]);
  useEffect(() => {
    if (!active || !visible || artworkBlocked || !live.current()) return;
    let mounted = true;
    const interested = () => mounted && flags.current.active && !flags.current.artworkBlocked && live.current();
    const cached = localArtworkResolver.get(entry.album.id);
    if (cached) { setCover(cached); setPhase("ready"); return; }
    setPhase("loading");
    let deferred = false;
    void localArtworkResolver.resolve(entry.album, () => flags.current.onlineArtworkEnabled,
      () => flags.current.artworkBlocked, next => { deferred = next === "deferred"; }, interested).then(value => {
      if (interested()) { setCover(value); setPhase(value ? "ready" : deferred ? "idle" : "missing"); }
    }).catch(() => {
      if (interested()) setPhase("error"); // Retry on a later activation, never per render or polling.
    });
    return () => { mounted = false; };
  }, [entry.album, entry.source, active, visible, onlineArtworkEnabled, artworkBlocked, sqliteBacked]);
  const isAlbumArtwork = artworkOnly && !!cover;
  const artwork = <div aria-busy={phase === "loading"} role={isAlbumArtwork ? "img" : undefined}
      aria-label={isAlbumArtwork ? t("explore.artistAlbumCover", { album: entry.album.title }) : undefined}
      title={isAlbumArtwork ? t("explore.artistAlbumCover", { album: entry.album.title }) : undefined}
      className="relative aspect-square overflow-hidden rounded-lg bg-[var(--theme-surface-raised,#202020)]">
      {cover ? <img src={cover} alt="" className="h-full w-full object-cover transition-transform duration-300 group-hover:scale-105" onError={() => { setCover(null); setPhase("error"); }} /> : fallback ?? <AlbumArtworkPlaceholder />}
    </div>;
  if (artworkOnly) return <div ref={cardNode as React.Ref<HTMLDivElement>} className="h-full w-full">{artwork}</div>;
  return <div ref={cardNode as React.Ref<HTMLDivElement>} onContextMenu={event => queueActions.open(event, albumRequest)}
    onKeyDown={event => { if (event.key === " " || event.key === "Enter") event.stopPropagation(); }}
    className="group relative w-full min-w-0 rounded-xl p-2 text-left hover:bg-[var(--theme-surface-raised,#222222)]">
    <button type="button" onClick={() => { if (active && live.current()) onOpen(); }} disabled={!active}
      aria-label={`${entry.album.title || t("explore.untitled")} · ${entry.album.artist || t("explore.artistNotProvided")}`}
      className="absolute inset-0 z-[1] rounded-xl focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)] disabled:opacity-60" />
    {artwork}{queueActions.menu}<span className="album-queue-trigger">{queueActions.trigger(albumRequest)}</span>
    {onPlay && <CoverPlay area="top-2 left-2 right-2 z-[2] aspect-square rounded-lg" touch={appliance ? "center" : undefined}
      overlayProps={{ "data-appliance-explore-play": appliance ? "true" : undefined }} label={`${t("common.playAlbum")}: ${entry.album.title}`} title={t("common.playAlbum")}
      disabled={!active || !sourcePlaybackAvailable || artworkBlocked || playing} onPlay={handlePlay} />}
    <p className="mt-2 truncate text-sm font-semibold text-[color:var(--theme-fg-primary,#ffffff)]" title={entry.album.title}>{entry.album.title || t("explore.untitled")}</p>
    <p className="truncate text-xs text-[color:var(--theme-fg-secondary,#AAAAAA)]" title={entry.album.artist}>{entry.album.artist || t("explore.artistNotProvided")}</p>
    <p className="mt-1 truncate text-[11px] text-[color:var(--theme-fg-muted,#777777)]" title={origin}>{origin}</p>
    {playError && <p role="alert" className="text-xs text-[color:var(--theme-fg-error,var(--color-red-300))]">{t("explore.albumPlayError")}</p>}
  </div>;
};

export const ExploreArtistArtwork: React.FC<{ group: ExploreArtistGroup; active: boolean; album?: ExploreEntry;
  currentAlbum?: () => boolean; onlineArtworkEnabled?: boolean; artworkBlocked?: boolean }> = ({ group, active, album, currentAlbum, onlineArtworkEnabled, artworkBlocked }) => {
  const initials = artistPortraitInitials(group.name);
  const initialsFallback = <span aria-hidden="true" className="flex h-full w-full items-center justify-center text-3xl font-medium text-[color:var(--theme-fg-secondary,#AAAAAA)]">
    {initials ?? <UserRound size={44} strokeWidth={1.25} />}
  </span>;
  const fallback = album && currentAlbum ? <ExploreAlbumCard artworkOnly fallback={initialsFallback} entry={album} revision={0} active={active}
    current={currentAlbum} onlineArtworkEnabled={onlineArtworkEnabled} artworkBlocked={artworkBlocked} onOpen={() => {}} />
    : <div className="h-full w-full rounded-full border border-[color:var(--theme-border-soft,#333333)] bg-[var(--theme-surface-raised,#202020)]">{initialsFallback}</div>;
  return <div className="mx-auto h-32 w-32 shrink-0">{fallback}</div>;
};

export const ExploreAlbumShelf: React.FC<{ id: string; title: string; description?: string; cards: React.ReactElement[]; active: boolean;
  waiting: boolean; resetRevision: number; positions: Record<string, number>; onRenew?: () => void }> = ({ id, title, description, cards, active, waiting, resetRevision, positions, onRenew }) => {
  const { t } = useTranslation();
  const shelfNode = useRef<HTMLDivElement | null>(null);
  const shelfPosition = useRef(positions[id] ?? 0);
  const restoringShelf = useRef(true);
  const shelfActive = useRef(active); shelfActive.current = active && !waiting;
  const shelfReset = resetRevision;
  const lastReset = useRef(resetRevision);
  const shelfCount = waiting ? EXPLORE_SUGGESTION_COUNT : cards.length;
  const [shelfLayout, setShelfLayout] = useState(() => albumShelfLayout(0, shelfCount));
  const [shelfEdges, setShelfEdges] = useState({ previous: false, next: false });
  const updateShelfEdges = (node: HTMLDivElement) => {
    const next = albumShelfEdges(node.clientWidth, node.scrollWidth, node.scrollLeft);
    setShelfEdges(old => old.previous === next.previous && old.next === next.next ? old : next);
  };
  useLayoutEffect(() => {
    const node = shelfNode.current;
    if (!node || !active) return;
    const measure = () => {
      if (node.clientWidth <= 0) return; // Hidden details must not overwrite the saved position.
      const next = albumShelfLayout(node.clientWidth, shelfCount);
      setShelfLayout(old => old.viewportWidth === next.viewportWidth && old.cardWidth === next.cardWidth && old.visibleCount === next.visibleCount ? old : next);
      updateShelfEdges(node);
    };
    const scroll = () => {
      if (!shelfActive.current || node.clientWidth <= 0 || restoringShelf.current) return;
      shelfPosition.current = node.scrollLeft; positions[id] = node.scrollLeft; updateShelfEdges(node);
    };
    const observer = new ResizeObserver(measure);
    observer.observe(node); node.addEventListener("scroll", scroll, { passive: true }); measure();
    return () => { restoringShelf.current = true; observer.disconnect(); node.removeEventListener("scroll", scroll); };
  }, [active, shelfCount]);
  useLayoutEffect(() => {
    const node = shelfNode.current;
    if (!node || !active || waiting || node.clientWidth <= 0 || shelfLayout.viewportWidth !== node.clientWidth) return;
    restoringShelf.current = true;
    if (lastReset.current !== resetRevision) { shelfPosition.current = 0; positions[id] = 0; lastReset.current = resetRevision; }
    const left = Math.max(0, Math.min(shelfPosition.current, node.scrollWidth - node.clientWidth));
    node.scrollTo({ left, behavior: "auto" }); shelfPosition.current = left; positions[id] = left;
    updateShelfEdges(node); restoringShelf.current = false;
  }, [active, waiting, shelfLayout, shelfCount, shelfReset]);
  const scrollShelf = (direction: -1 | 1 | "first" | "last") => {
    const node = shelfNode.current;
    if (!node || !active || waiting || node.clientWidth <= 0 || node.scrollWidth <= node.clientWidth + 1) return;
    const left = albumShelfTarget(node.clientWidth, node.scrollWidth, node.scrollLeft, shelfLayout, direction);
    node.scrollTo({ left, behavior: window.matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth" });
  };
  return <section>
          <div className="flex items-center justify-between gap-4">
            <h2 className="text-lg font-bold text-[color:var(--theme-fg-primary,#ffffff)]">{title}</h2>
            <div className="flex shrink-0 gap-2">
              {onRenew && <button type="button" disabled={!active || waiting || !cards.length} onClick={onRenew} aria-label={t("explore.renewSection", { title })} title={t("explore.renewSectionHint")} className="rounded-full p-2 text-[color:var(--theme-fg-secondary,#AAAAAA)] hover:bg-[var(--theme-surface-raised,#222222)] hover:text-[color:var(--theme-fg-primary,#ffffff)] focus-visible:ring-1 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)] disabled:opacity-30"><RefreshCw size={16} /></button>}
              <button type="button" aria-controls={id} aria-label={t("explore.previousSuggestions")} title={t("explore.previousSuggestions")}
                disabled={!active || waiting || !shelfEdges.previous} onClick={() => scrollShelf(-1)}
                className="rounded-full p-2 text-[color:var(--theme-fg-secondary,#AAAAAA)] hover:bg-[var(--theme-surface-raised,#222222)] hover:text-[color:var(--theme-fg-primary,#ffffff)] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)] disabled:opacity-30"><ChevronLeft size={18} /></button>
              <button type="button" aria-controls={id} aria-label={t("explore.nextSuggestions")} title={t("explore.nextSuggestions")}
                disabled={!active || waiting || !shelfEdges.next} onClick={() => scrollShelf(1)}
                className="rounded-full p-2 text-[color:var(--theme-fg-secondary,#AAAAAA)] hover:bg-[var(--theme-surface-raised,#222222)] hover:text-[color:var(--theme-fg-primary,#ffffff)] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)] disabled:opacity-30"><ChevronRight size={18} /></button>
            </div>
          </div>
          {description && <p className="mt-1 text-xs text-[color:var(--theme-fg-muted,#888888)]">{description}</p>}
          <div className="relative mt-3">
            <div ref={shelfNode} id={id} role="region" aria-label={title} aria-busy={waiting} tabIndex={0}
              onKeyDown={event => {
                if (event.target !== event.currentTarget || event.defaultPrevented || (!shelfEdges.previous && !shelfEdges.next) || !active || waiting) return;
                const directions = { ArrowLeft: -1, ArrowRight: 1, Home: "first", End: "last" } as const;
                const direction = directions[event.key as keyof typeof directions];
                if (direction !== undefined) { event.preventDefault(); scrollShelf(direction); }
              }}
              className="explore-album-shelf grid grid-flow-col gap-6 overflow-x-auto overscroll-x-contain snap-x snap-mandatory py-1 focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)]"
              style={{ gridAutoColumns: `${shelfLayout.cardWidth}px` }}>
              {waiting ? Array.from({ length: EXPLORE_SUGGESTION_COUNT }, (_, index) => <div key={index} aria-hidden="true" className="min-w-0 snap-start rounded-xl p-2">
                <div className="aspect-square rounded-lg bg-[var(--theme-surface-raised,#202020)]" /><div className="mt-2 h-5 rounded bg-[var(--theme-surface-raised,#202020)]" />
                <div className="mt-1 h-4 w-2/3 rounded bg-[var(--theme-surface-raised,#202020)]" /><div className="mt-1 h-4 w-1/2 rounded bg-[var(--theme-surface-raised,#202020)]" />
              </div>) : cards.map(card => <div key={card.key} className="min-w-0 snap-start">{card}</div>)}
            </div>
            {waiting && <p role="status" className="pointer-events-none absolute inset-0 flex items-center justify-center text-sm text-[color:var(--theme-fg-secondary,#AAAAAA)]">{t("explore.creatingSuggestions")}</p>}
          </div>
          {!waiting && !cards.length && <p role="status" className="mt-4 text-xs text-[color:var(--theme-fg-secondary,#999999)]">{t("explore.noSuggestions")}</p>}
        </section>;
};

interface Props {
  context: ExploreContext;
  active: boolean;
  sourceSelector?: React.ReactNode;
  applianceNavigation?: ApplianceExploreNavigation;
  ensureLocal: () => void;
  isCurrent: (entry: ExploreEntry) => boolean;
  onOpen: (entry: ExploreEntry) => void;
  onPlay?: (entry: ExploreEntry, current: () => boolean) => Promise<void>;
  isPlaybackAvailable?: boolean;
  sqliteBacked?: boolean;
  onlineArtworkEnabled?: boolean;
  artworkBlocked?: boolean;
  configurationReady?: boolean;
  onConfigure?: () => void;
  retryLocal?: () => void;
  canRetryLocal?: boolean;
  loadingActivity?: "indexing" | "organizing" | null;
}
export const ExploreView: React.FC<Props> = ({ context, active, ensureLocal, isCurrent, onOpen, onPlay, isPlaybackAvailable = false, sqliteBacked = false, sourceSelector, applianceNavigation, onlineArtworkEnabled = false, artworkBlocked = false, configurationReady = true, onConfigure, retryLocal, canRetryLocal = true, loadingActivity = null }) => {
  const { t, i18n } = useTranslation();
  const session = useMemo(() => createExploreSession(), []);
  session.syncContext(configurationReady ? context : { ...context, local: { ...context.local, state: "loading" } }, active, false);
  const state = useSyncExternalStore(session.subscribe, session.getSnapshot, session.getSnapshot);
  const [musicSignals, setMusicSignals] = useState<{ history: HistoryFile | null; eventEntries: HistoryEntry[]; favorites: FavoriteAlbum[]; historyError: boolean; favoritesError: boolean }>({ history: null, eventEntries: [], favorites: [], historyError: false, favoritesError: false });
  const [forgottenHistory, setForgottenHistory] = useState<ForgottenHistory | null>(null);
  const ensure = useRef(ensureLocal); ensure.current = ensureLocal;
  useEffect(() => { session.activate(); return () => session.close(); }, [session]);
  useEffect(() => { if (active && configurationReady && context.local.state !== "not_configured") ensure.current(); }, [active, configurationReady, context.local.state]);
  const waiting = state.preparing || context.local.state === "loading";
  const slice = waiting ? null : state.slice;
  const continuousGenre = slice?.group.kind === "genre";
  const selected = continuousGenre ? [] : slice ? session.sliceEntries() : session.visibleEntries();
  const artists = session.visibleArtists(), genres = session.visibleGenres();
  const genreColors = assignExploreGenreColors(genres.map(group => group.value));
  const assignedGenreIcons = assignExploreGenreIcons(genres.map(group => group.value));
  const shelfPositions = useRef<Record<string, number>>({});
  const genrePositions = useRef<Record<string, number>>({});
  const sliceIdentity = useRef<string | null>(null);
  const viewScope = useRef(context.local.sourceId ?? null);
  const scrollNode = useRef<HTMLDivElement | null>(null);
  const mainPosition = useRef(0);
  useEffect(() => {
    if (!active) return;
    let live = true, version = 0, unlisten: (() => void) | undefined;
    const reload = () => {
      const own = ++version;
      // Apart from the others: it only exists with the SQLite library, and may take longer.
      if (sqliteBacked) void invoke<ForgottenHistory>("forgotten_history").then(value => { if (live && own === version) setForgottenHistory(value); },
        () => { if (live && own === version) setForgottenHistory(null); });
      void Promise.allSettled([historyService.list(), historyService.recentEvents(1000), favoritesService.getFavorites()]).then(([history, events, favorites]) => {
        if (!live || own !== version) return;
        const eventEntries = events.status === "fulfilled" ? events.value : [];
        setMusicSignals({ history: history.status === "fulfilled" ? history.value : null,
          eventEntries: eventEntries.length ? eventEntries : history.status === "fulfilled" ? history.value?.entries ?? [] : [],
          favorites: favorites.status === "fulfilled" ? favorites.value : [], historyError: history.status === "rejected" && events.status === "rejected", favoritesError: favorites.status === "rejected" });
      });
    };
    void historyService.subscribe(reload).then(stop => { if (live) unlisten = stop; else stop(); }).catch(() => {});
    reload();
    return () => { live = false; version++; unlisten?.(); };
  }, [active, context.local.albums, context.local.sourceId]);
  if (viewScope.current !== (context.local.sourceId ?? null)) {
    viewScope.current = context.local.sourceId ?? null;
    shelfPositions.current = {}; genrePositions.current = {}; sliceIdentity.current = null; mainPosition.current = 0;
  }
  useLayoutEffect(() => { if (active && !waiting && scrollNode.current) scrollNode.current.scrollTop = mainPosition.current; }, [active, waiting, context.local.sourceId]);

  if (!state.slice || state.slice.group.kind !== "genre") sliceIdentity.current = null;
  else if (sliceIdentity.current !== state.slice.group.key) { genrePositions.current[state.slice.group.key] = 0; sliceIdentity.current = state.slice.group.key; }
  const renew = () => {
    const before = session.getSnapshot(); session.renew();
    if (session.getSnapshot() !== before) Object.keys(shelfPositions.current).forEach(id => { shelfPositions.current[id] = 0; });
  };
  const canShowRenew = !slice && (waiting || selected.length > 0);
  const surprise = (compact: boolean, genre: { name: string; entries: readonly ExploreEntry[] } | null) => <SurpriseAlbum compact={compact}
    scope={`local:${context.local.sourceId ?? ""}:${genre?.name ?? ""}`} disabled={!active || !context.local.albums.length} playable={isPlaybackAvailable && !artworkBlocked}
    draw={last => localSurprise(genre ? genre.entries.map(entry => entry.album) : context.local.albums, last)} />;
  const sliceGenre = state.slice?.group.kind === "genre" ? { name: state.slice.group.name, entries: state.slice.entries } : null;
  const applianceToolbar = applianceNavigation && <ApplianceExploreToolbar {...applianceNavigation} librarySelector={sourceSelector}
    renewAction={<>{surprise(true, sliceGenre)}{canShowRenew && <button type="button" className="appliance-explore-icon-button"
      aria-label={t("explore.renew")} title={t("explore.renewHint")}
      disabled={!active || waiting || session.candidateCount() < 2} onClick={renew}><RefreshCw aria-hidden="true" /></button>}</>} />;
  const renewShelf = (id: ExploreShelfId) => {
    const before = session.getSnapshot(); session.renewShelf(id);
    if (session.getSnapshot() !== before) shelfPositions.current[`explore-${id === "albums" ? "album" : id}-shelf`] = 0;
  };
  // Online enrichment is confined to suggested albums; slices may reuse the same cache.
  const albumCards = selected.map(entry => <ExploreAlbumCard key={entry.key} appliance={Boolean(applianceNavigation)} entry={entry}
    revision={state.revision} active={active} onPlay={onPlay} isPlaybackAvailable={isPlaybackAvailable} onlineArtworkEnabled={!slice && onlineArtworkEnabled} artworkBlocked={artworkBlocked} sqliteBacked={sqliteBacked} current={() => (slice ? session.canUseSlice(entry, state.revision) : session.canUse(entry, state.revision)) && isCurrent(entry)}
    onOpen={() => { if ((slice ? session.canUseSlice(entry, state.revision) : session.canUse(entry, state.revision)) && isCurrent(entry)) onOpen(entry); }} />);
  const dynamicSelections = useMemo(() => {
    if (context.local.state !== "ready" || (!musicSignals.history && !musicSignals.historyError)) return null;
    const alreadySuggested = new Set([...state.selected, ...state.themes.flatMap(theme => theme.selected)].map(entry => entry.album.id));
    return localExploreCollections(context.local.albums, musicSignals.eventEntries, musicSignals.history?.enabled ?? false,
      musicSignals.favorites, sqliteBacked, Date.now(), alreadySuggested, EXPLORE_SUGGESTION_COUNT);
  }, [context.local.albums, context.local.state, musicSignals, sqliteBacked, state.selected, state.themes]);
  const forgotten = useMemo(() => sqliteBacked && forgottenHistory && context.local.state === "ready"
    ? forgottenAlbums(context.local.albums, forgottenHistory, Date.now(), EXPLORE_SUGGESTION_COUNT) : null,
    [context.local.albums, context.local.state, forgottenHistory, sqliteBacked]);
  const sinceDate = forgotten?.since ? new Date(forgotten.since).toLocaleDateString(i18n.language) : "";
  const dynamicCard = (album: typeof context.local.albums[number]) => {
    const entry: ExploreEntry = { key: JSON.stringify(["local", album.id]), source: "local", album, version: context.local.albums };
    return <ExploreAlbumCard key={entry.key} appliance={Boolean(applianceNavigation)} entry={entry} revision={state.revision} active={active} onPlay={onPlay}
      isPlaybackAvailable={isPlaybackAvailable} onlineArtworkEnabled={false} artworkBlocked={artworkBlocked} sqliteBacked={sqliteBacked}
      current={() => isCurrent(entry)} onOpen={() => { if (active && isCurrent(entry)) onOpen(entry); }} />;
  };
  const albumGrid = <div className="mt-3 grid grid-cols-[repeat(auto-fill,minmax(170px,1fr))] gap-6">{albumCards}</div>;
  const configured = context.local.state !== "not_configured";
  const scope = t("explore.localScope");
  const configureButton = onConfigure && <button id="explore-configure-collection" type="button" disabled={!active} onClick={onConfigure}
    className="mt-6 rounded-lg bg-[#E5A00D] px-5 py-3 text-sm font-semibold text-black hover:bg-[#F5B01D] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[color:var(--theme-border-soft,#ffffff)] disabled:opacity-40">{t("explore.configureCollection")}</button>;
  if (!configurationReady) return applianceNavigation ? <main data-appliance-explore="true" className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden bg-[var(--theme-surface-base,#121212)]">
    {applianceToolbar}<div className="flex min-h-0 flex-1 items-center justify-center p-8"><p role="status" className="text-sm text-[color:var(--theme-fg-secondary,#AAAAAA)]">{t("explore.creatingSuggestions")}</p></div></main>
    : <main className="flex min-h-0 flex-1 items-center justify-center bg-[var(--theme-surface-base,#121212)] p-8"><p role="status" className="text-sm text-[color:var(--theme-fg-secondary,#AAAAAA)]">{t("explore.creatingSuggestions")}</p></main>;
  if (!configured) {
    const emptyContent = <div className="max-w-lg text-center">
      <div aria-hidden="true" className="mx-auto mb-6 flex h-20 w-20 items-center justify-center rounded-full border border-[color:var(--theme-border-accent,#E5A00D)]/20 bg-[#E5A00D]/10 text-[color:var(--theme-fg-accent,#E5A00D)]"><Compass size={36} strokeWidth={1.5} /></div>
      <h1 className="text-2xl font-bold leading-snug text-[color:var(--theme-fg-primary,#ffffff)]">{t("explore.collectionStartTitle")}</h1>
      <p className="mt-4 text-sm leading-relaxed text-[color:var(--theme-fg-secondary,#AAAAAA)]">{t("explore.collectionStartText")}</p>
      {configureButton}
    </div>;
    return applianceNavigation
      ? <main data-appliance-explore="true" className="flex min-h-0 min-w-0 flex-1 flex-col overflow-y-auto bg-[var(--theme-surface-base,#121212)]">{applianceToolbar}<div className="flex min-h-0 flex-1 items-center justify-center p-8">{emptyContent}</div></main>
      : <main className="flex min-h-0 min-w-0 flex-1 items-center justify-center overflow-y-auto bg-[var(--theme-surface-base,#121212)] p-8">{emptyContent}</main>;
  }
  const unavailable = context.local.state === "unavailable";
  return <main data-appliance-explore={applianceNavigation ? "true" : undefined} className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden bg-[var(--theme-surface-base,#121212)] select-none">
    {applianceToolbar ?? <header className="flex flex-wrap items-center justify-between gap-4 border-b border-[color:var(--theme-border-soft,#222222)] px-8 pt-8 pb-4">
      <div className="min-w-0">
        <h1 className="flex items-center gap-2 text-2xl font-bold tracking-tight text-[color:var(--theme-fg-primary,#ffffff)]"><Compass size={22} className="shrink-0 text-[color:var(--theme-fg-accent,#E5A00D)]" />{t("explore.title")}</h1>
        <p className="mt-1 text-xs text-[color:var(--theme-fg-muted,#888888)]">{scope}</p>
      </div>
      {sourceSelector}
      {surprise(false, sliceGenre)}
      {!slice && (waiting || selected.length > 0) && <button type="button" disabled={!active || waiting || session.candidateCount() < 2} onClick={renew}
        title={t("explore.renewHint")} className="flex items-center gap-2 rounded-lg px-2 py-1.5 text-xs text-[color:var(--theme-fg-secondary,#AAAAAA)] hover:text-[color:var(--theme-fg-primary,#ffffff)] focus-visible:ring-1 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)] disabled:opacity-40">
        <RefreshCw size={14} />{t("explore.renew")}
      </button>}
    </header>}
    <div data-appliance-explore-content={applianceNavigation ? "true" : undefined} ref={scrollNode} onScroll={event => { if (active && !waiting) mainPosition.current = event.currentTarget.scrollTop; }} className={`min-h-0 flex-1 px-8 ${applianceNavigation ? "pt-2 pb-5" : "py-5"} ${continuousGenre ? "flex flex-col overflow-hidden" : "overflow-y-auto"}`}>
      {context.local.state !== "ready" && context.local.state !== "not_configured" && <p className="text-xs text-[color:var(--theme-fg-secondary,#999999)]"
        role={unavailable ? "alert" : "status"}>{t("explore.sources.local")}: {context.local.state === "loading" && loadingActivity ? t(loadingActivity === "indexing" ? "settings.updatingLibrary" : "localBrowser.organizing") : t(`explore.states.${context.local.state}`)}</p>}
      {context.local.state === "unavailable" && retryLocal && <button type="button" disabled={!active || !canRetryLocal} onClick={retryLocal}
        className="mt-2 rounded px-2 py-1 text-xs text-[color:var(--theme-fg-secondary,#AAAAAA)] hover:text-[color:var(--theme-fg-primary,#ffffff)] focus-visible:ring-1 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)] disabled:opacity-40">{t("explore.retryLocal")}</button>}
      {state.sliceInvalidated && <p role="status" className="mt-3 text-xs text-[color:var(--theme-fg-secondary,#999999)]">{t("explore.sliceInvalidated")}</p>}
      {!slice && !waiting && !selected.length ? <section className="flex min-h-64 flex-col items-center justify-center py-12 text-center">
        <p role={unavailable ? "alert" : "status"} className="max-w-md text-sm text-[color:var(--theme-fg-secondary,#AAAAAA)]">{t(unavailable ? "explore.collectionUnavailable" : "explore.collectionEmpty")}</p>
        {configureButton}
      </section> : slice ? <section className={continuousGenre ? "mt-4 flex min-h-0 flex-1 flex-col" : "mt-4"}>
        <button type="button" disabled={!active} onClick={() => session.leaveSlice(state.revision)} className="mb-4 flex items-center gap-2 rounded px-1 py-1 text-xs text-[color:var(--theme-fg-secondary,#AAAAAA)] hover:text-[color:var(--theme-fg-primary,#ffffff)] focus-visible:ring-1 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)]">
          <ArrowLeft size={16} />{t("explore.backToShelves")}
        </button>
        <h2 className="text-lg font-bold text-[color:var(--theme-fg-primary,#ffffff)]">{slice.group.name}</h2>
        <p className="mt-1 text-xs text-[color:var(--theme-fg-muted,#888888)]">{slice.group.kind === "artist" ? t(`explore.sources.${slice.group.source}`) : t("explore.genreSlice")}
          {" · "}{t("explore.sliceCount", { count: slice.entries.length })}</p>
        {continuousGenre ? <ExploreGenreSlice id={slice.group.key} label={slice.group.name} entries={slice.entries}
          active={active} positions={genrePositions.current} renderItem={entry => <ExploreAlbumCard key={entry.key} appliance={Boolean(applianceNavigation)} entry={entry} sqliteBacked={sqliteBacked}
            revision={state.revision} active={active} onPlay={onPlay} isPlaybackAvailable={isPlaybackAvailable} onlineArtworkEnabled={false} artworkBlocked={artworkBlocked}
            current={() => session.canUseSlice(entry, state.revision) && isCurrent(entry)}
            onOpen={() => { if (session.canUseSlice(entry, state.revision) && isCurrent(entry)) onOpen(entry); }} />} /> : albumGrid}
        {!slice.entries.length && <p role="status" className="mt-4 text-xs text-[color:var(--theme-fg-secondary,#999999)]">{t("explore.noSliceAlbums")}</p>}
        {!continuousGenre && slice.entries.length > EXPLORE_PAGE_SIZE && <nav aria-label={t("explore.pagination")} className="mt-5 flex items-center gap-4 text-xs text-[color:var(--theme-fg-secondary,#AAAAAA)]">
          <button type="button" disabled={!active || slice.page === 0} onClick={() => session.setPage(slice.page - 1, state.revision)} className="rounded px-2 py-1 hover:text-[color:var(--theme-fg-primary,#ffffff)] focus-visible:ring-1 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)] disabled:opacity-40">{t("explore.previousPage")}</button>
          <span>{t("explore.page", { current: slice.page + 1, total: Math.ceil(slice.entries.length / EXPLORE_PAGE_SIZE) })}</span>
          <button type="button" disabled={!active || (slice.page + 1) * EXPLORE_PAGE_SIZE >= slice.entries.length} onClick={() => session.setPage(slice.page + 1, state.revision)} className="rounded px-2 py-1 hover:text-[color:var(--theme-fg-primary,#ffffff)] focus-visible:ring-1 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)] disabled:opacity-40">{t("explore.nextPage")}</button>
        </nav>}
      </section> : <div className={`space-y-8 ${applianceNavigation ? "" : "pt-4"}`}>{[
        <ExploreAlbumShelf key="albums" id="explore-album-shelf" title={t("explore.shelf")} cards={albumCards}
          active={active && !slice} waiting={waiting} positions={shelfPositions.current} resetRevision={state.resets.albums ?? 0} onRenew={() => renewShelf("albums")} />,
        state.themes.map(theme => <ExploreAlbumShelf key={theme.id} id={`explore-${theme.id}-shelf`}
          title={theme.id === "genre" ? t("explore.genreTheme", { genre: theme.label }) : t(theme.current ? "explore.currentDecade" : "explore.pastDecade", { decade: theme.value })}
          cards={theme.selected.map(entry => <ExploreAlbumCard key={entry.key} appliance={Boolean(applianceNavigation)} entry={entry} sqliteBacked={sqliteBacked} revision={state.revision} active={active} onPlay={onPlay} isPlaybackAvailable={isPlaybackAvailable}
            onlineArtworkEnabled={onlineArtworkEnabled} artworkBlocked={artworkBlocked}
            current={() => session.canUseShelf(entry, state.revision, theme.id) && isCurrent(entry)}
            onOpen={() => { if (session.canUseShelf(entry, state.revision, theme.id) && isCurrent(entry)) onOpen(entry); }} />)}
          active={active && !slice} waiting={waiting} positions={shelfPositions.current} resetRevision={state.resets[theme.id] ?? 0} onRenew={() => renewShelf(theme.id)} />),
        <section key="artists">
          <div className="flex items-center justify-between gap-4"><h2 className="text-lg font-bold text-[color:var(--theme-fg-primary,#ffffff)]">{t("explore.artists")}</h2><button type="button" disabled={!active || waiting || !artists.length} onClick={() => renewShelf("artists")} aria-label={t("explore.renewSection", { title: t("explore.artists") })} className="rounded-full p-2 text-[color:var(--theme-fg-secondary,#AAAAAA)] hover:text-[color:var(--theme-fg-primary,#ffffff)] focus-visible:ring-1 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)] disabled:opacity-30"><RefreshCw size={16} /></button></div>
          <div className="mt-3 grid grid-cols-[repeat(auto-fit,minmax(170px,1fr))] gap-6">{waiting
            ? Array.from({ length: 4 }, (_, index) => <div key={index} aria-hidden="true" className="rounded-xl bg-[var(--theme-surface-panel,#1A1A1A)] px-4 py-5">
              <div className="mx-auto h-32 w-32 rounded-full bg-[var(--theme-surface-raised,#202020)]" /><div className="mt-4 h-5 rounded bg-[var(--theme-surface-raised,#202020)]" /><div className="mt-1 h-4 rounded bg-[var(--theme-surface-raised,#202020)]" />
            </div>) : artists.map(group => {
              const origin = `${t(`explore.sources.${group.source}`)}${group.albumCount !== undefined ? ` · ${t("explore.sliceCount", { count: group.albumCount })}` : ""}`;
              const artistAlbum = session.artistAlbum(group, entry => !!localArtworkResolver.get(entry.album.id));
              return <button key={group.key} type="button" disabled={!active} aria-label={`${group.name} · ${origin}`}
                onClick={() => session.openSlice(group, state.revision)}
                className="min-w-0 rounded-xl bg-[var(--theme-surface-panel,#1A1A1A)] px-4 py-5 text-center hover:bg-[var(--theme-surface-raised,#222222)] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)] disabled:opacity-40">
                <ExploreArtistArtwork album={artistAlbum}
                  currentAlbum={() => !!artistAlbum && session.validDetail(artistAlbum) && isCurrent(artistAlbum)}
                  onlineArtworkEnabled={onlineArtworkEnabled} artworkBlocked={artworkBlocked} group={group} active={active} />
                <p className="mt-4 truncate text-sm font-semibold text-[color:var(--theme-fg-primary,#ffffff)]" title={group.name}>{group.name}</p>
                <p className="mt-1 truncate text-[11px] text-[color:var(--theme-fg-muted,#888888)]" title={origin}>{origin}</p>
              </button>;
            })}</div>
          {!waiting && !artists.length && <p className="mt-3 text-xs text-[color:var(--theme-fg-muted,#888888)]">{t("explore.noArtists")}</p>}
        </section>,
        <section key="genres">
          <div className="flex items-center justify-between gap-4"><h2 className="text-lg font-bold text-[color:var(--theme-fg-primary,#ffffff)]">{t("explore.genres")}</h2><button type="button" disabled={!active || waiting || !genres.length} onClick={() => renewShelf("genres")} aria-label={t("explore.renewSection", { title: t("explore.genres") })} className="rounded-full p-2 text-[color:var(--theme-fg-secondary,#AAAAAA)] hover:text-[color:var(--theme-fg-primary,#ffffff)] focus-visible:ring-1 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)] disabled:opacity-30"><RefreshCw size={16} /></button></div>
          <div className="mt-3 grid grid-cols-[repeat(auto-fit,minmax(min(190px,100%),1fr))] gap-4">{waiting
            ? Array.from({ length: 4 }, (_, index) => <div key={index} aria-hidden="true" className="h-40 rounded-xl bg-[var(--theme-surface-panel,#1A1A1A)]" />)
            : genres.map(group => {
              const style = exploreGenreCardStyle(group.value), Icon = genreIcons[assignedGenreIcons[group.value] ?? style.icon];
              const count = t("explore.sliceCount", { count: session.genreAlbumCount(group) });
              const origin = group.sources.filter(source => context[source].state === "ready").map(source => t(`explore.sources.${source}`)).join(" / ");
              return <button data-theme-surface="contrast" key={group.key} type="button" disabled={!active} aria-label={`${group.name} · ${count} · ${origin}`}
                onClick={() => session.openSlice(group, state.revision)}
                style={{ backgroundColor: genreColors[group.value] ?? style.background, backgroundImage: "linear-gradient(135deg, rgba(255,255,255,0.06), transparent 70%)" }}
                className="relative flex h-40 min-w-0 flex-col justify-between overflow-hidden rounded-xl p-5 text-left text-[color:var(--theme-fg-primary,#ffffff)] transition-[filter] hover:brightness-110 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)] focus-visible:ring-offset-2 focus-visible:ring-offset-[#121212] disabled:opacity-60">
                <Icon aria-hidden="true" size={56} strokeWidth={1.4} className="pointer-events-none absolute right-4 bottom-4 opacity-20" />
                <p className="relative line-clamp-2 break-words text-xl font-bold leading-tight [overflow-wrap:anywhere]" title={group.name}>{group.name}</p>
                <div className="relative min-w-0 pr-16 text-[color:var(--theme-fg-primary,#F3EDE7)]">
                  <p className="text-xs font-medium">{count}</p>
                  <p className="mt-1 truncate text-[11px]" title={origin}>{origin}</p>
                </div>
              </button>;
            })}</div>
          {!waiting && !genres.length && <p className="mt-3 text-xs text-[color:var(--theme-fg-muted,#888888)]">{t("explore.noGenres")}</p>}
        </section>].flat().sort((a, b) => state.sectionOrder.indexOf(String(a.key) as ExploreShelfId) - state.sectionOrder.indexOf(String(b.key) as ExploreShelfId))}
        {musicSignals.historyError && <p role="status" className="text-xs text-[color:var(--theme-fg-muted,#999)]">{t("explore.historyUnavailable")}</p>}
        {musicSignals.favoritesError && <p role="status" className="text-xs text-[color:var(--theme-fg-muted,#999)]">{t("explore.favoritesUnavailable")}</p>}
        {dynamicSelections && (!dynamicSelections.historyUsable || dynamicSelections.matchedRecords === 0) && <p role="note" className="text-xs text-[color:var(--theme-fg-muted,#999)]">{t("explore.generalSuggestions")}</p>}
        {dynamicSelections && ([
          ["redisc", t("explore.redisc"), t("explore.rediscHint"), dynamicSelections.redisc],
          ["unrecorded", t("explore.unrecorded"), t("explore.unrecordedHint"), dynamicSelections.unrecorded],
          ["personal", t("explore.personal"), t("explore.personalHint"), dynamicSelections.personal],
          ["outside", t("explore.outsideRoutine"), t("explore.outsideRoutineHint"), dynamicSelections.outsideRoutine],
        ] as const).filter(([, , , albums]) => albums.length > 0).map(([id, title, hint, albums]) => <ExploreAlbumShelf key={`music-${id}`}
          id={`explore-music-${id}-shelf`} title={title} description={hint} cards={albums.map(dynamicCard)}
          active={active && !slice} waiting={waiting} resetRevision={0} positions={shelfPositions.current} />)}
        {forgotten && <section data-explore-forgotten aria-label={t("explore.forgotten")} className="space-y-4">
          <h2 className="text-lg font-bold text-[color:var(--theme-fg-primary,#ffffff)]">{t("explore.forgotten")}</h2>
          {forgotten.state === "off" && <p role="note" className="text-xs text-[color:var(--theme-fg-muted,#999)]">{t("explore.forgottenOff")}</p>}
          {forgotten.state === "short" && <p role="note" className="text-xs text-[color:var(--theme-fg-muted,#999)]">{sinceDate ? t("explore.forgottenShort", { date: sinceDate }) : t("explore.forgottenEmpty")}</p>}
          {forgotten.state === "ready" && !forgotten.longAgo.length && !forgotten.never.length && <p role="note" className="text-xs text-[color:var(--theme-fg-muted,#999)]">{t("explore.forgottenNone")}</p>}
          {([["long-ago", t("explore.forgottenLongAgo"), t("explore.forgottenLongAgoHint"), forgotten.longAgo],
            ["never", t("explore.forgottenNever", { date: sinceDate }), t("explore.forgottenNeverHint"), forgotten.never]] as const)
            .filter(([, , , albums]) => albums.length > 0).map(([id, title, hint, albums]) => <ExploreAlbumShelf key={id}
              id={`explore-forgotten-${id}-shelf`} title={title} description={hint} cards={albums.map(dynamicCard)}
              active={active && !slice} waiting={waiting} resetRevision={0} positions={shelfPositions.current} />)}
        </section>}
      </div>}
    </div>
  </main>;
};
