import { configBootstrapCause, type ConfigBootstrapCause } from "./utils/configBootstrapCause.ts";
import { SourceStatus } from './components/SourceStatus';
import { useSourceReadiness } from './utils/useSourceReadiness';
import {useNavidromeConfiguration} from "./utils/useNavidromeConfiguration";
import { sourceEnabled } from "./utils/musicSources";
import { subscribeAlbumEditions, type EditionAnchor } from './utils/albumEditions';
import { createExperimentalSessionObserver } from './utils/experimentalFeatures';
import { frontendStartup } from './utils/frontendStartup';
import { useAppWindowTitle } from './utils/useAppWindowTitle';
import { AboutModal } from './components/AboutModal';
import { LocalDiagnostics } from './components/LocalDiagnostics';
import { navidromeService } from './services/navidrome';
import { AlbumEditionsView, ListeningSessionsView, RadioView, HistoryView, EqualizerView, NavidromeArtistView, NavidromeView, NavidromeExploreView, PlaylistsView, UnifiedSearchView, ExploreView, PlexDiscoverView } from './components/deferredViews';
import { PlexBrowserLoadNotice } from "./components/PlexBrowserLoadNotice";
import { plexBrowserLoadState } from "./utils/plexBrowserLoadState";
import { Radio } from "lucide-react";
import { History } from "lucide-react";
import { useQueueInsertion } from "./components/QueueInsertionMenu";
import { plexQueueTrack } from "./utils/queueActions";
import {plexTrackArtist,plexTrackDurationSeconds} from './utils/plexTrackMetadata';
import { canToggleMute, directMuteRequest, sharedMuteRequest } from "./utils/signalPath";
import { LibraryRecoveryPanel } from "./components/LibraryRecoveryPanel";
import { LocalWatchNotice } from "./components/LocalWatchNotice";
import { getRememberedAudioDeviceName, rememberAudioDeviceName } from "./utils/audioDeviceNames";
import { routeSaveFailureMessage, switchToDirectOperationally } from "./utils/operationalRoute";
import { requestDirectVolumeChoice } from "./utils/directVolumeChoicePrompt";
import { setPlaybackResumeProbe } from "./utils/routeResumeWarning";
import { requestDirectDevice } from "./utils/directDevicePrompt";
import { usePlaybackAttempt } from "./utils/usePlaybackAttempt";
import { playbackNoticePresentation } from "./utils/playbackNoticePresentation";
import { PlaybackRequestNotice } from "./components/PlaybackRequestNotice";
import { usePlayerSourceInfo } from "./utils/usePlayerSourceInfo";
import { localPlaybackThumbnail } from "./utils/localPlaybackThumbnail";
import { useNavidromePlaybackArtwork } from "./utils/useNavidromePlaybackArtwork";
import { useLocalPlaybackArtwork } from "./utils/useLocalPlaybackArtwork";
import { UpdateAvailableNotice } from "./components/UpdateAvailableNotice";
import { updateCheckerService, type UpdateCheckResult } from "./services/updateChecker";
import { createLocalAlbumPlayback } from "./utils/localAlbumPlayback";
import { localLibrarySourceOptions, validLocalLibrarySourceSelection, filterLocalAlbumsByScope } from "./utils/localLibraryScope";
import { NowPlayingHost } from "./components/NowPlayingHost";
import { NowPlayingHosting, capturePagePresentation } from "./utils/nowPlayingHosting";
import { APPLIANCE_ANALYZER_DEMAND_EVENT, APPLIANCE_ANALYZER_FRAME_EVENT, APPLIANCE_ANALYZER_STATUS_EVENT, NOW_PLAYING_WINDOW_LABEL, claimAudioAnalyzerHost, closeDetachedWindow, exchangeDetachedHost, onDetachedWindowClosed, releaseAudioAnalyzerHost, REINCORPORATE_EVENT, NAVIGATE_EVENT, OPEN_AUDIO_SETTINGS_EVENT } from "./services/nowPlayingWindow";
import { configuredSignalRoute } from "./utils/signalPath";
import { audioModeConfig, audioModeFailureKey, equalizerIsActive, latestEqualizerSnapshot } from "./utils/audioExperience";
import { finishAudioModeRequest } from "./utils/audioModeRequest";
import { AUDIO_MODE_CHANGED, equalizerService } from "./services/equalizer";
import { logError, installInteractionProbe, recordInteractionState } from "./utils/frontendDiagnostics";
import { reportShortcutFailure } from "./utils/playbackControlFailure";
import React, { useEffect, useLayoutEffect, useState, useRef, useCallback, useMemo, useSyncExternalStore, memo } from "react";
import {
  Headphones,
  Layers3,
  Disc3,
  Folder,
  Server,
  Database,
  Sparkles,
  Play,
  Settings,
  ArrowLeft,
  Search,
  X,
  User,
  Info,
  RefreshCw,
  CheckCircle2,
  CircleAlert,
  Heart,
  ListMusic,
  ExternalLink,
  ListPlus,
  Compass,
  SlidersHorizontal,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { PlayerBar } from "./components/PlayerBar";
import { ApplianceShell, type AppliancePage } from "./components/appliance/ApplianceShell";
import { ApplianceMiniPlayer, AppliancePlayer } from "./components/appliance/AppliancePlayer";
import { ApplianceHome } from "./components/appliance/ApplianceHome";
import type { HeardAlbum } from "./utils/applianceHome";
import { ApplianceLibraryToolbar } from "./components/appliance/ApplianceLibraryToolbar";
import { readStoredInterfaceMode, resolveInterfaceMode, saveInterfaceMode, type InterfaceMode } from "./utils/interfaceMode";
import { queuePresentationTargets, readApplianceQueueOpen, saveApplianceQueueOpen } from "./utils/applianceQueue";
import { SourceHeader } from "./components/SourceHeader";
import { AlbumView } from "./components/AlbumView";
import { ArtistView } from "./components/ArtistView";
import { QueueDrawer } from "./components/QueueDrawer";
import { ExploreSourceTabs } from "./components/ExploreSourceTabs";
import { LibrarySourceTabs } from "./components/LibrarySourceTabs";
import { configuredExploreSources, exploreSourceFor, type ExploreSource } from "./utils/exploreNavigation";
import { discoverPush, type DiscoverPage } from "./utils/discoverNavigation";
import { playPlexAlbum } from "./utils/plexAlbumPlayback";
import { PlexDiscoverSession } from "./utils/plexDiscover";
import { mixPlaybackMetadata } from "./utils/plexLibraryMix";
import { playlistsService, isDuplicatePlaylistNameError } from "./services/playlists";
import { discoverLanguage } from "./utils/plexDiscoverPresentation";
import type { ExploreContext, ExploreEntry } from "./utils/explore";
import { exploreEntryIsCurrent } from "./utils/explore";
import { findCanonicalPlexAlbum, PlexCatalogCoordinator } from "./utils/plexCatalogCoordinator";
import { LocalBrowserEntry, localAlbumCatalog, type LocalBrowserCatalogContext, type LocalBrowserViewMode, type LocalSubview } from "./components/LocalBrowserView";
import { localExplorePresentation } from "./utils/localExploreState";
import { localArtworkEnrichment, localArtworkResolver, localAlbumThumbnails } from "./utils/localArtworkSession";
import { isSqliteCatalogEnabled } from "./utils/sqliteExperimentalMode";
import { artworkReadBlocked } from "./utils/localArtwork";
import { initialMediaSource, initialSqliteMediaSource, createMainSectionPreference, MAIN_SECTION_STORAGE_KEY, SQLITE_EXPERIMENTAL_MAIN_SECTION_STORAGE_KEY,
  preferredSqlitePlexLibrary, saveSqlitePlexLibraryPreference, type ApplianceShortcutId, type MainSection } from "./utils/appBootstrap";
import { initialSqliteIndexActivity, observeInitialSqliteIndex } from "./utils/sqliteInitialIndex";
import { createLibraryActivityVisibility } from "./utils/libraryActivityLifecycle";
import { applianceLibraryNavigationFor } from "./utils/applianceNavigation";
import { FavoritesView } from "./components/FavoritesView";
import { PersonalCollectionSelectionProvider, usePersonalCollectionSelection } from "./components/PersonalCollectionSelection";
import { PersonalCollectionsView } from "./components/PersonalCollectionsView";
import { PlaylistPickerModal } from "./components/PlaylistPickerModal";
import type { SettingsPage } from "./components/SettingsPages";
import { SettingsModal, QueueClearConfirmationDialog, formatConfigError } from "./components/SettingsModal";
import { WelcomeWizard } from "./components/WelcomeWizard";
import { DirectVolumeChoiceDialog } from "./components/DirectVolumeChoiceDialog";
import { DirectDeviceDialog } from "./components/DirectDeviceDialog";
import { PlexImage } from "./components/PlexImage";
import type { VirtualAlbumGridHandle } from "./components/VirtualAlbumGrid";
import { AlbumCatalog } from "./components/AlbumCatalog";
import { AlbumCatalogRow } from "./components/AlbumCatalogRow";
import { AlbumViewControls } from "./components/AlbumViewControls";
import { readAlbumPresentation, saveAlbumPresentation, type AlbumPresentation, type AlbumLayout } from "./utils/albumPresentation";
import { VirtualList, type VirtualListHandle } from "./components/VirtualList";
import { ToolbarSelect } from "./components/ToolbarSelect";
import { deriveAlbumGenres, filterAlbumsByGenre, validAlbumGenre } from "./utils/albumGenres";
import { AlbumGenreGrid } from "./components/AlbumGenreGrid";
import { SidebarNavItem } from "./components/SidebarNavItem";
import { plexService } from "./services/plex";
import { audioService, LOCAL_LIBRARY_RECONCILED_EVENT } from "./services/audio";
import { sqliteLibrary, type Source as SqliteSource, type SqliteIndexProgress, type SqliteInitialIndexSnapshot, type PersonalCollectionMember, type PersonalCollectionTarget } from "./services/sqliteLibrary";
import { configService } from "./services/config";
import { createImportArtworkCache } from "./utils/importArtworkCache";
import { createLocalImportPreview } from "./utils/localImportPreview";
import type { PreviewAlbum } from "./types/localImportPreview";
import { configSavePending, monitorConfigSave } from "./utils/configSaveMonitor";
import type { ConfigSavePhase, QueueClearAuthorization } from "./types/config";
import { createQueueClearConfirmationFlow, queueClearBinding, type QueueClearConfirmation } from "./utils/queueClearConfirmation";
import { favoritesService } from "./services/favorites";
import { createPlexFavoriteLoader } from "./utils/plexFavoriteIds";
import {
  NOW_PLAYING_READY_EVENT,
  openNowPlayingWindow,
  publishNowPlayingSnapshot,
} from "./services/nowPlayingWindow";
import { plexCollectionCacheKey } from "./services/plexArtworkCache";
import { invoke } from "@tauri-apps/api/core";
import { readAppliancePlayerView, saveAppliancePlayerView, type AppliancePlayerView } from "./utils/appliancePlayerPresentation";
import { emitTo, listen } from "@tauri-apps/api/event";
import {
  PlexLibrary,
  PlexAlbum,
  PlexCollection,
  SelectedArtist,
  PlexSearchResults,
  PlexTrack,
  PlexImageRef,
} from "./types/plex";
import { audioStartupSettled, awaitingAudioStartup as awaitingAudioStartupScreen } from "./utils/audioStartup";
import { PlaybackStatus, AudioDevice, MpdHealth, AudioRouteProjection, type AnalyzerStatus, type AudioLevelFrame } from "./types/audio";
import { acceptsAudioRouteGeneration } from "./utils/audioRoute";
import { applianceAnalyzerRelayMatches, publishApplianceAnalyzerFrame, publishApplianceAnalyzerStatus, resetApplianceAnalyzer } from "./utils/applianceAnalyzer";
import { AppConfig, type CoordinatedAudioMode, type MusicSource } from "./types/config";
import type { LocalAlbum } from "./types/local";
import type { DspSnapshot } from "./types/equalizer";
import { FavoriteAlbum } from "./types/favorite";
import type { NewPlaylistItem } from "./types/playlist";
import {
  isTextPlexAlbumSort,
  plexAlbumBucketFirstIndices,
  plexAlbumNavigationResetKey,
  sortPlexAlbums,
  type PlexAlbumSortMode,
} from "./utils/plexAlbumNavigation";
import { LOCAL_ALBUM_INDEX_BUCKETS } from "./utils/localAlbumNavigation";
import { currentMediaKey, PlayerNavigationRequests, visitPlayerTarget, type PlayerNavigationTarget, type PlayerNavigationSession } from "./utils/playerNavigation";
import {
  albumsForPlexArtist,
  derivePlexArtists,
  plexAlbumArtistTarget,
  plexArtistBucketFirstIndices,
  sortPlexArtists,
  type PlexArtistSortMode,
  type PlexArtistSummary,
} from "./utils/plexArtistNavigation";
import {
  derivePlexYearNavigation,
  plexAlbumsForYear,
  plexAlbumsWithoutYear,
} from "./utils/plexYearNavigation";

const createSqliteOperationId = () => typeof crypto !== "undefined" && "randomUUID" in crypto
  ? crypto.randomUUID()
  : `sqlite-${Date.now()}-${Math.random().toString(36).slice(2, 10)}`;

const safeSqliteError = (error: unknown) => (error instanceof Error ? error.message : String(error))
  .replace(/(?:\/(?:[^\s/:]+\/)*[^\s/:]+|[A-Za-z]:\\[^\s]+)/g, "[path]")
  .replace(/\s+/g, " ").trim().slice(0, 180) || "SQLITE_OPERATION_FAILED";

interface CollectionAlbumsCacheEntry {
  promise: Promise<PlexAlbum[]>;
  state: "pending" | "fulfilled" | "rejected";
}

const collectionAlbumsCache = new Map<string, CollectionAlbumsCacheEntry>();

const getCachedCollectionAlbums = (
  serverId: string,
  ratingKey: string,
  retryRejected = false,
): Promise<PlexAlbum[]> => {
  const cacheKey = plexCollectionCacheKey(serverId, ratingKey);
  const cached = collectionAlbumsCache.get(cacheKey);
  if (cached && (!retryRejected || cached.state !== "rejected")) {
    return cached.promise;
  }

  const request = plexService.getCollectionAlbums(ratingKey);
  const entry: CollectionAlbumsCacheEntry = { promise: request, state: "pending" };
  collectionAlbumsCache.set(cacheKey, entry);
  void request.then(
    () => {
      entry.state = "fulfilled";
    },
    () => {
      entry.state = "rejected";
    },
  );
  return request;
};

const PlexCollectionArtwork = memo<{ collection: PlexCollection }>(({ collection }) => {
  const artworkRef = useRef<HTMLDivElement>(null);
  const [primaryFailed, setPrimaryFailed] = useState(false);
  const [mosaicThumbs, setMosaicThumbs] = useState<PlexImageRef[]>([]);
  const [failedMosaicSlots, setFailedMosaicSlots] = useState<Set<number>>(new Set());
  const showPrimary = Boolean(collection.thumb) && !primaryFailed;

  useEffect(() => {
    if (showPrimary) return;

    let disposed = false;
    let requested = false;
    let observer: IntersectionObserver | undefined;

    const loadMosaic = () => {
      if (requested) return;
      requested = true;
      getCachedCollectionAlbums(collection.server_id, collection.rating_key)
        .then((albums) => {
          if (disposed) return;
          const thumbs = albums
            .filter((album): album is PlexAlbum & { thumb: PlexImageRef } => Boolean(album.thumb))
            .sort((a, b) => a.rating_key.localeCompare(b.rating_key))
            .map((album) => album.thumb)
            .slice(0, 4);
          setMosaicThumbs(thumbs);
          setFailedMosaicSlots(new Set());
        })
        .catch((err) => {
          if (!disposed) logError("plex.collection-artwork", err);
        });
    };

    const node = artworkRef.current;
    if (node && "IntersectionObserver" in window) {
      observer = new IntersectionObserver((entries) => {
        if (entries.some((entry) => entry.isIntersecting)) {
          observer?.disconnect();
          loadMosaic();
        }
      });
      observer.observe(node);
    } else {
      loadMosaic();
    }

    return () => {
      disposed = true;
      observer?.disconnect();
    };
  }, [collection.rating_key, collection.server_id, showPrimary]);

  if (showPrimary) {
    return (
      <div className="relative aspect-square w-full rounded-lg bg-[var(--theme-surface-raised,#202020)] overflow-hidden mb-2.5 shadow-md">
        <PlexImage
          image={collection.thumb!}
          alt={collection.title}
          className="w-full h-full object-cover transition-transform duration-300 group-hover:scale-105"
          loading="lazy"
          onLoadError={() => setPrimaryFailed(true)}
        />
      </div>
    );
  }

  return (
    <div
      ref={artworkRef}
      className="relative aspect-square w-full rounded-lg bg-[var(--theme-surface-raised,#202020)] border border-[color:var(--theme-border-soft,#2B2B2B)] overflow-hidden mb-2.5 shadow-md group-hover:border-[color:var(--theme-border-accent,#E5A00D)] transition-colors"
    >
      <div className="grid grid-cols-2 grid-rows-2 w-full h-full gap-px bg-[var(--theme-surface-hover,#2B2B2B)]">
        {[0, 1, 2, 3].map((slot) => {
          const thumb = mosaicThumbs[slot];
          return thumb && !failedMosaicSlots.has(slot) ? (
            <PlexImage
              key={`${slot}-${thumb.server_id}-${thumb.path}`}
              image={thumb}
              alt=""
              className="w-full h-full object-cover"
              loading="lazy"
              onLoadError={() => {
                setFailedMosaicSlots((current) => new Set(current).add(slot));
              }}
            />
          ) : (
            <div key={slot} className="w-full h-full bg-[var(--theme-surface-panel,#1B1B1B)] flex items-center justify-center">
              <Disc3 size={18} className="text-[color:var(--theme-fg-faint,#444444)]" />
            </div>
          );
        })}
      </div>
    </div>
  );
});

PlexCollectionArtwork.displayName = "PlexCollectionArtwork";

// Card isolado e memorizado para evitar re-render a cada 1s da telemetria do player
const PlexAlbumCard = memo<{
  album: PlexAlbum;
  isFav: boolean;
  onSelect: (album: PlexAlbum) => void;
  onPlayQuick: (e: React.MouseEvent, album: PlexAlbum) => void;
  onToggleFav: (e: React.MouseEvent, album: PlexAlbum) => void;
  onSelectArtist: (artist: SelectedArtist) => void;
  removeFavText: string;
  addFavText: string;
  playAlbumText: string;
  isPlaybackAvailable: boolean;
  layout?: AlbumLayout;
}>(({
  album,
  isFav,
  onSelect,
  onPlayQuick,
  onToggleFav,
  onSelectArtist,
  removeFavText,
  addFavText,
  playAlbumText,
  isPlaybackAvailable,
  layout = "grid",
}) => {
  const { t } = useTranslation();
  const collectionSelection = usePersonalCollectionSelection();
  const collectionAlbum = album.server_id && album.library_id
    ? { source: "plex" as const, serverId: album.server_id, libraryId: album.library_id, ratingKey: album.rating_key, title: album.title, artist: album.artist }
    : null;
  const selectedForCollection = collectionAlbum ? collectionSelection.isSelected(collectionAlbum) : false;
  const cardContext = useMemo(() => ({}), [album]);
  const cardActions = useQueueInsertion(cardContext, isPlaybackAvailable);
  const artistTarget = plexAlbumArtistTarget(album);
  const artistAction = artistTarget ? (
    <button type="button" title={album.artist}
      onClick={event => { event.stopPropagation(); onSelectArtist(artistTarget); }}
      className="max-w-full truncate text-left text-xs text-[color:var(--theme-fg-secondary,#999999)] hover:text-[color:var(--theme-fg-accent,#E5A00D)] transition-colors">
      {album.artist}
    </button>
  ) : undefined;
  const albumRequest = { track: { title: album.title, artist: album.artist, album: album.title }, scope: "album" as const,
    load: async () => (await plexService.getAlbumTracks(album.rating_key)).map(track => plexQueueTrack(track, album)) };
  if (layout !== "grid") {
    const added = typeof album.added_at === "number" && album.added_at > 0 ? new Date(album.added_at * 1000) : null;
    return <div className="relative h-full min-w-0" onContextMenu={event => cardActions.open(event, albumRequest)}>
      {cardActions.menu}<div className="absolute bottom-0 right-2 z-30">{cardActions.notice}</div>
      <AlbumCatalogRow title={album.title} artist={album.artist} year={album.year ? String(album.year) : undefined}
        genres={album.genres} library={album.library_title} addedAt={added && Number.isFinite(added.getTime()) ? added.toISOString() : null}
        detailed={layout === "details"} favorite={isFav} readable playable={isPlaybackAvailable}
        artwork={layout === "list" ? album.thumb ? <PlexImage image={album.thumb} alt="" className="h-full w-full object-cover" loading="lazy" /> : <Disc3 className="h-full w-full p-4" /> : undefined}
        onOpen={() => onSelect(album)} onPlay={event => onPlayQuick(event, album)} onFavorite={event => onToggleFav(event, album)}
        queueAction={cardActions.trigger(albumRequest)} artistAction={artistAction} />
    </div>;
  }
  return (
    <div data-album-open onContextMenu={event => cardActions.open(event, albumRequest)}
      onClick={() => onSelect(album)}
      className="group flex flex-col cursor-pointer relative"
    >
      {cardActions.menu}{cardActions.notice}
      <div className="relative aspect-square w-full rounded-lg bg-[var(--theme-surface-raised,#202020)] overflow-hidden mb-2.5 shadow-md">
        <span className="album-queue-trigger">{cardActions.trigger(albumRequest)}</span>
        {album.thumb ? (
          <PlexImage
            image={album.thumb}
            alt={album.title}
            className="w-full h-full object-cover transition-transform duration-300 group-hover:scale-105"
            loading="lazy"
          />
        ) : (
          <div className="w-full h-full flex items-center justify-center text-[color:var(--theme-fg-faint,#444444)]">
            <Disc3 size={40} />
          </div>
        )}

        {collectionSelection.enabled && collectionAlbum && <button type="button" data-theme-surface="contrast"
          aria-pressed={selectedForCollection} aria-label={t(selectedForCollection ? "collections.deselectAlbum" : "collections.selectAlbum", { title: album.title })}
          title={t(selectedForCollection ? "collections.deselectAlbum" : "collections.selectAlbum", { title: album.title })}
          onClick={event => { event.stopPropagation(); collectionSelection.toggle(collectionAlbum); }}
          className={`absolute left-2 top-2 z-20 rounded-full p-1.5 shadow backdrop-blur-xs ${selectedForCollection ? "bg-[var(--theme-control-accent,#E5A00D)] text-[color:var(--theme-control-on-accent,#000)]" : "bg-black/60 text-white/85 hover:text-white"}`}>
          {selectedForCollection ? <CheckCircle2 size={14} /> : <ListPlus size={14} />}
        </button>}


        <button data-theme-surface="contrast"
          onClick={(e) => onToggleFav(e, album)}
          className={`absolute top-2 right-2 p-1.5 rounded-full backdrop-blur-xs transition-transform active:scale-90 cursor-pointer shadow z-20 ${
            isFav
              ? "bg-black/60 text-[color:var(--theme-fg-accent,#E5A00D)]"
              : "bg-[var(--theme-surface-subtle,rgb(0_0_0_/_0.4))] text-[color:var(--theme-fg-secondary,rgb(255_255_255_/_0.7))] hover:text-[color:var(--theme-fg-primary,#ffffff)] opacity-0 group-hover:opacity-100"
          }`}
          title={isFav ? removeFavText : addFavText}
        >
          <Heart size={14} fill={isFav ? "#E5A00D" : "none"} />
        </button>

        <div data-theme-surface="contrast" className="absolute inset-0 bg-[var(--theme-surface-subtle,rgb(0_0_0_/_0.4))] opacity-0 group-hover:opacity-100 transition-opacity flex items-center justify-center pointer-events-none">
          <button
            onClick={(e) => onPlayQuick(e, album)}
            disabled={!isPlaybackAvailable}
            className="w-12 h-12 rounded-full bg-[#E5A00D] hover:bg-[#F5B01D] text-black flex items-center justify-center shadow-lg transition-transform active:scale-95 cursor-pointer pointer-events-auto disabled:opacity-50 disabled:cursor-not-allowed"
            title={isPlaybackAvailable ? playAlbumText : undefined}
          >
            <Play size={20} className="ml-1" fill="black" />
          </button>
        </div>
      </div>

      <span className="album-card-caption text-sm font-semibold text-[color:var(--theme-fg-primary,#ffffff)] truncate" title={album.title}>
        {album.title}
      </span>
      {artistTarget ? (
        <button type="button" onClick={event => { event.stopPropagation(); onSelectArtist(artistTarget); }}
          className="album-card-caption text-xs text-[color:var(--theme-fg-secondary,#999999)] hover:text-[color:var(--theme-fg-accent,#E5A00D)] transition-colors truncate mt-0.5 text-left cursor-pointer">
          {album.artist}
        </button>
      ) : (
        <span className="album-card-caption text-xs text-[color:var(--theme-fg-secondary,#999999)] truncate mt-0.5">
          {album.artist}
        </span>
      )}
      {album.year && (
        <span className="album-card-caption album-card-detail text-[11px] text-[color:var(--theme-fg-muted,#666666)] mt-0.5">
          {album.year}
        </span>
      )}
    </div>
  );
});

PlexAlbumCard.displayName = "PlexAlbumCard";

export function App() {
  const { t, i18n } = useTranslation();
  const sqliteMode = isSqliteCatalogEnabled();
  const localCatalog = useSyncExternalStore(localAlbumCatalog.subscribe, localAlbumCatalog.getSnapshot);
  const [config, setConfigState] = useState<AppConfig | null>(null);
  // The browser-side value is read once, only to migrate it into config.json.
  const [legacyInterfaceMode] = useState(() => readStoredInterfaceMode());
  const resolvedInterface = useMemo(() => resolveInterfaceMode(config, legacyInterfaceMode), [config, legacyInterfaceMode]);
  const interfaceMode: InterfaceMode = resolvedInterface.mode;
  const configLoaded = config !== null;
  useEffect(() => {
    if (!configLoaded) return;
    void invoke("publish_remote_interface", { mode: interfaceMode })
      .catch(error => logError("remote.interface-publish", error));
  }, [configLoaded, interfaceMode]);
  useEffect(() => {
    if (!resolvedInterface.migrate) return;
    const mode = resolvedInterface.mode;
    let active = true;
    void invoke("set_interface_mode", { mode })
      .then(() => { if (active) setConfigState(previous => previous && !previous.interface_mode ? { ...previous, interface_mode: mode } : previous); })
      .catch(error => logError("interface-mode.migrate", error));
    return () => { active = false; };
  }, [resolvedInterface.migrate, resolvedInterface.mode]);
  // Mirror for an older app after a downgrade; never read back once config.json has the mode.
  useEffect(() => { if (config?.interface_mode) saveInterfaceMode(config.interface_mode); }, [config?.interface_mode]);
  useEffect(() => {
    let active = true;
    const subscription = listen("remote-eq-preset-selected", () => {
      if (active) window.dispatchEvent(new Event("sonante:remote-eq-preset-selected"));
    });
    void subscription.catch(error => logError("audio.health", error));
    return () => {
      active = false;
      void subscription.then(unlisten => unlisten()).catch(error => logError("audio.health", error));
    };
  }, []);
  const [showQueue, setShowQueue] = useState(false);
  useEffect(() => {
    if (configLoaded) setShowQueue(interfaceMode === "appliance" && readApplianceQueueOpen());
  }, [configLoaded]); // eslint-disable-line react-hooks/exhaustive-deps
  const [appliancePage, setAppliancePage] = useState<AppliancePage>("home");
  const [screenLayout, setScreenLayout] = useState(readAppliancePlayerView);
  const [screenRequest, setScreenRequest] = useState(0);
  const [screenListening, setScreenListening] = useState(false);
  const screenRevision = useRef<string | null>(null);
  const screenPublication = useRef(Promise.resolve());
  const screenConfirmation = useRef<string | null>(null);
  const chooseScreenLayout = (layout: AppliancePlayerView, confirmation?: string) => {
    screenConfirmation.current = confirmation ?? null;
    screenRevision.current = null;
    saveAppliancePlayerView(layout);
    setScreenLayout(layout);
    setScreenRequest(value => value + 1);
  };
  useEffect(() => {
    let disposed = false;
    const listener = listen<[AppliancePlayerView, string, string]>("remote-appliance-screen", ({ payload: [layout, revision, intent] }) => {
      if (disposed || screenRevision.current !== revision) return;
      chooseScreenLayout(layout, intent);
      setAppliancePage("player");
    });
    void listener.then(() => { if (!disposed) setScreenListening(true); }).catch(error => logError("remote.screen-listener", error));
    return () => { disposed = true; void listener.then(unlisten => unlisten()).catch(error => logError("remote.screen-listener", error)); };
  }, []);
  const [applianceAnalyzerDemand, setApplianceAnalyzerDemand] = useState(false);
  const [applianceLocalAlbumId, setApplianceLocalAlbumId] = useState<string | null>(null);
  const [applianceLocalNavigationRevision, setApplianceLocalNavigationRevision] = useState(0);
  const [applianceLocalViewMode, setApplianceLocalViewMode] = useState<LocalBrowserViewMode>("albums");
  const changeInterfaceMode = (mode: InterfaceMode) => {
    if (mode === interfaceMode) return;
    void invoke("set_interface_mode", { mode })
      .then(() => {
        setShowQueue(mode === "appliance" && readApplianceQueueOpen());
        setConfigState(previous => previous ? { ...previous, interface_mode: mode } : previous);
      })
      .catch(error => logError("interface-mode.change", error));
  };
  useEffect(() => {
    if (interfaceMode === "appliance") saveApplianceQueueOpen(showQueue);
  }, [interfaceMode, showQueue]);
  const configRef = useRef(config);
  configRef.current = config;
  const [sqliteSources, setSqliteSources] = useState<SqliteSource[]>([]);
  const [sqliteSourcesLoaded, setSqliteSourcesLoaded] = useState(false);
  const [legacySqliteSourcesPending, setLegacySqliteSourcesPending] = useState(0);
  const sqliteArtworkContextRequest = useRef(0);
  const navidromeConfiguration=useNavidromeConfiguration(sourceEnabled(config,"navidrome"));
  useLayoutEffect(() => {
    frontendStartup.mark("shell_committed");
    let nextFrame: number | undefined;
    const firstFrame = window.requestAnimationFrame(() => {
      nextFrame = window.requestAnimationFrame(() => frontendStartup.mark("shell_frame_observed"));
    });
    return () => {
      window.cancelAnimationFrame(firstFrame);
      if (nextFrame !== undefined) window.cancelAnimationFrame(nextFrame);
    };
  }, []);
  useLayoutEffect(() => { if (config) frontendStartup.mark("config_committed"); }, [Boolean(config)]);
  useEffect(() => { if (localCatalog.loaded) frontendStartup.mark("library_accessible"); }, [localCatalog.loaded]);
  const setConfig = useCallback((next: AppConfig) => {
    const artworkFolders = sqliteMode ? [] : next.local_folders;
    localAlbumCatalog.setPresentationContext(next.first_run || !sourceEnabled(next, "local") ? [] : next.local_folders);
    if (sqliteMode && !next.first_run && sourceEnabled(next, "local")) {
      const request = ++sqliteArtworkContextRequest.current;
      setSqliteSourcesLoaded(false);
      localAlbumThumbnails.setPersistenceEnabled(false);
      void sqliteLibrary.sources()
        .then(sources => {
          if (request === sqliteArtworkContextRequest.current) {
            setSqliteSources(sources);
            setSqliteSourcesLoaded(true);
          }
        })
        .catch(error => {
          logError("artwork.local-enrich", error);
          if (request === sqliteArtworkContextRequest.current) {
            setSqliteSources([]);
          }
        });
    } else {
      sqliteArtworkContextRequest.current++;
      setSqliteSourcesLoaded(false);
      localAlbumThumbnails.setPersistenceEnabled(true);
      localAlbumThumbnails.setContext(next.first_run || !sourceEnabled(next, "local") ? [] : artworkFolders);
    }
    localPlaybackThumbnail.setContext(next.first_run || !sourceEnabled(next, "local") ? [] : artworkFolders);
    setConfigState(next);
  }, [sqliteMode]);
  const refreshSqliteArtworkContext = useCallback(async () => {
    if (!sqliteMode) return;
    const request = ++sqliteArtworkContextRequest.current;
    setSqliteSourcesLoaded(false);
    const sources = await sqliteLibrary.sources();
    if (request !== sqliteArtworkContextRequest.current) return;
    setSqliteSources(sources);
    setSqliteSourcesLoaded(true);
  }, [sqliteMode]);
  const refreshSqliteCatalogAfterTrashCleanup = useCallback(async () => {
    localAlbumCatalog.requestRefresh();
    setLocalCatalogRevision(revision => revision + 1);
    await refreshSqliteArtworkContext();
  }, [refreshSqliteArtworkContext]);
  const [devices, setDevices] = useState<AudioDevice[]>([]);
  const [mediaSource, setMediaSource] = useState<MainSection | null>(sqliteMode ? "local" : null);
  // Older installations may still restore the former AutoEQ destination.
  // Keep that stored route usable by showing the stable manual editor only.
  const showManualEqualizer = mediaSource === "equalizer" || mediaSource === "autoeq";
  const eqReturnSectionRef = useRef<MainSection>("local");
  const [playerNavigation, setPlayerNavigation] = useState<PlayerNavigationSession | null>(null);
  const playerTarget = playerNavigation?.target ?? null;
  const [exploreDetail, setExploreDetail] = useState<ExploreEntry | null>(null);
  const [navidromeArea,setNavidromeArea]=useState<"library"|"explore">("library");
  const [exploreSource, setExploreSource] = useState<ExploreSource>("local");
  const [exploreSourceId, setExploreSourceId] = useState<string | null>(null);
  const exploreDetailReturnRef = useRef<HTMLElement | null>(null);
  const [exploreLocalSubview, setExploreLocalSubview] = useState<LocalSubview>("browser");
  const [localSubview, setLocalSubview] = useState<LocalSubview>("browser");
  const [playerLocalSubview, setPlayerLocalSubview] = useState<{ revision: number; view: LocalSubview } | null>(null);
  const playerSubview = playerLocalSubview?.revision === playerNavigation?.revision ? playerLocalSubview?.view ?? "browser" : "browser";
  const changePlayerLocalSubview = (view: LocalSubview) => setPlayerLocalSubview({ revision: playerNavigation?.revision ?? 0, view });
  const playerReturnSection = playerNavigation?.returnSection ?? null;
  const setPlayerTarget = (target: PlayerNavigationTarget | null) => {
    setPlayerNavigation(previous => previous && target ? { ...previous, target, revision: previous.revision + 1 } : null);
  };
  const [playerNavigationError, setPlayerNavigationError] = useState(false);
  const playerNavigationRequests = useMemo(() => new PlayerNavigationRequests(), []);
  const [collectionToOpen, setCollectionToOpen] = useState<number | null>(null);
  const collectionNavigationGeneration = useRef(0);
  useEffect(() => { collectionNavigationGeneration.current++; }, [mediaSource]);
  // Keep the previous view (including its context and scroll) mounted while visiting the player target.
  const centralSection = playerReturnSection ?? (mediaSource === "equalizer" || mediaSource === "autoeq" ? eqReturnSectionRef.current : mediaSource);
  const mainSectionPreferenceRef = useRef<ReturnType<typeof createMainSectionPreference> | null>(null);
  if (!mainSectionPreferenceRef.current) {
    mainSectionPreferenceRef.current = createMainSectionPreference(setMediaSource, undefined,
      sqliteMode ? SQLITE_EXPERIMENTAL_MAIN_SECTION_STORAGE_KEY : MAIN_SECTION_STORAGE_KEY,
      sqliteMode ? initialSqliteMediaSource : initialMediaSource);
  }
  const mainSectionPreference = mainSectionPreferenceRef.current;
  const [editionAnchor, setEditionAnchor] = useState<EditionAnchor | null>(null);
  const [bootstrapError, setBootstrapError] = useState(false);
  const [bootstrapCause, setBootstrapCause] = useState<ConfigBootstrapCause | null>(null);
  const [managedSavePending, setManagedSavePending] = useState(false);
  const [playlistItems, setPlaylistItems] = useState<NewPlaylistItem[] | null>(null);
  const [localSelectedArtist, setLocalSelectedArtist] = useState<string | null>(null);
  const [localCatalogRevision, setLocalCatalogRevision] = useState(0);
  const [manualSqliteIndexing, setSqliteIndexing] = useState(false);
  const [manualSqliteProgress, setSqliteProgress] = useState<SqliteIndexProgress | null>(null);
  const [initialSqliteIndex, setInitialSqliteIndex] = useState<SqliteInitialIndexSnapshot | null>(null);
  const initialIndexActivity = initialSqliteIndexActivity(
    initialSqliteIndex, t("sqliteLibrary.initialIndexFailed"), t("sqliteLibrary.title"),
  );
  const initialIndexRunning = initialIndexActivity !== null
    && initialIndexActivity.phase !== "failed" && initialIndexActivity.phase !== "completed";
  const sqliteIndexing = manualSqliteIndexing || initialIndexRunning;
  const sqliteProgress = manualSqliteIndexing || (initialIndexActivity?.phase === "completed" && manualSqliteProgress)
    ? manualSqliteProgress : initialIndexActivity ?? manualSqliteProgress;
  const initialIndexFailed = !manualSqliteIndexing && initialIndexActivity?.phase === "failed";
  const initialIndexNeedsSelection = initialIndexFailed && !!initialSqliteIndex?.roots.find(
    root => root.operationId === initialIndexActivity?.operationId && root.needsSelection,
  );
  const selectingInitialFolder = useRef(false);
  const [hiddenSqliteActivityId, setHiddenSqliteActivityId] = useState<string | null>(null);
  const sqliteActivityVisibilityRef = useRef<ReturnType<typeof createLibraryActivityVisibility> | null>(null);
  if (!sqliteActivityVisibilityRef.current) {
    sqliteActivityVisibilityRef.current = createLibraryActivityVisibility(setHiddenSqliteActivityId);
  }
  useEffect(() => {
    if (sqliteProgress) sqliteActivityVisibilityRef.current?.begin(sqliteProgress.operationId);
    sqliteActivityVisibilityRef.current?.update(sqliteProgress);
  }, [sqliteProgress?.operationId, sqliteProgress?.phase]);
  useEffect(() => () => sqliteActivityVisibilityRef.current?.dispose(), []);
  const sqliteOperationIdRef = useRef<string | null>(null);
  const [libraries, setLibraries] = useState<PlexLibrary[]>([]);
  const [loadingLibraries, setLoadingLibraries] = useState(true);
  const [selectedLibrary, setSelectedLibrary] = useState<PlexLibrary | null>(null);
  const [discoverSelection, setDiscoverSelection] = useState<string | null>(null);
  const [plexArea, setPlexArea] = useState<"library" | "discover">("library");
  const [discoverPages, setDiscoverPages] = useState<DiscoverPage[]>([]);
  const discoverTop = discoverPages[discoverPages.length - 1];
  const discoverAlbum = discoverTop?.album ? discoverTop : null;
  const discoverArtist = discoverTop?.artist ? discoverTop : null;
  const setDiscoverAlbum = (page: { identity: unknown; album: PlexAlbum } | null) => setDiscoverPages(pages => page ? discoverPush(pages, page) : pages.slice(0, -1));
  const setDiscoverArtist = (page: { identity: unknown; artist: SelectedArtist }) => setDiscoverPages(pages => discoverPush(pages, page));
  const plexDiscover = useMemo(() => new PlexDiscoverSession(plexService.getDiscover, plexService.getDiscoverChildren, plexService.getDiscoverRecent, Math.random, plexService.getDiscoverArtist, plexService.getLibraryMix, plexService.getLibraryMixYears, plexService.getLibraryMixStyles), []);
  const [playlistRevision, setPlaylistRevision] = useState(0);
  const loadDiscoverArtist = useCallback((artist: SelectedArtist) => plexDiscover.loadArtist(artist), [plexDiscover]);
  const closeDiscoverArtist = useCallback(() => { plexDiscover.cancelArtist(); setDiscoverPages(pages => pages.slice(0, -1)); }, [plexDiscover]);
  // Opaque identities prevent credential values from reaching cards, errors or persisted navigation.
  const plexConnectionIdentity = useMemo(() => ({}), [config?.plex_server_id, config?.plex_url, config?.plex_token, config?.sources?.plex]);
  const plexConnectionIdentityRef = useRef(plexConnectionIdentity);
  plexConnectionIdentityRef.current = plexConnectionIdentity;
  const plexFavoriteLoader = useMemo(() => createPlexFavoriteLoader(), []);
  const plexBrowserIdentity = useMemo(() => ({}), [plexConnectionIdentity, selectedLibrary?.key]);
  const collectionSourceContext = useMemo(() => ({
    cacheRevision: JSON.stringify([sqliteSources.map(source => [source.id, source.generation]), config?.plex_server_id ?? null, navidromeConfiguration.revision]),
  }), [plexConnectionIdentity, navidromeConfiguration.revision, localCatalog.albums, sqliteSources, config?.plex_server_id]);
  const plexBrowserIdentityRef = useRef(plexBrowserIdentity);
  plexBrowserIdentityRef.current = plexBrowserIdentity;
  const plexCatalogRetryRef = useRef<unknown>(null);
  const [plexLibrariesIdentity, setPlexLibrariesIdentity] = useState<unknown>(null);
  const [plexLibrariesError, setPlexLibrariesError] = useState(false);
  const [plexDiscoveryAttempt, setPlexDiscoveryAttempt] = useState(0);
  const plexCatalog = useMemo(() => new PlexCatalogCoordinator(
    libraryId => plexService.getAlbums(libraryId, "added"), error => logError("plex.albums-load", error)), []);
  const plexBrowserCatalog = useSyncExternalStore(plexCatalog.subscribe, plexCatalog.getSnapshot);
  useEffect(() => {
    plexCatalog.setContext(plexConnectionIdentity, sourceEnabled(config, "plex") ? config?.plex_server_id ?? "" : "");
    return () => { plexCatalog.invalidate(plexConnectionIdentity); };
  }, [plexCatalog, plexConnectionIdentity]);

  const [plexAlbumLoad, setPlexAlbumLoad] = useState<{ identity: unknown; phase: "loading" | "ready" | "error" } | null>(null);
  // Discover's selector never changes the traditional Plex library browser.
  const discoverSelectionId = discoverSelection ?? selectedLibrary?.key ?? "";
  const discoverLocale = discoverLanguage(i18n.resolvedLanguage ?? i18n.language);
  const discoverIdentity = useMemo(() => ({}), [plexConnectionIdentity, discoverSelectionId, discoverLocale]);
  const discoverScope = useMemo(() => plexLibrariesIdentity === plexConnectionIdentity && config?.plex_server_id
    && (discoverSelectionId === "all" ? libraries.length > 0 : libraries.some(l => l.key === discoverSelectionId))
    ? { identity: discoverIdentity, serverId: config.plex_server_id, libraryId: discoverSelectionId, language: discoverLocale, libraries } : null,
    [libraries, plexLibrariesIdentity, plexConnectionIdentity, discoverIdentity, discoverSelectionId, discoverLocale, config?.plex_server_id]);
  useLayoutEffect(() => { plexDiscover.setContext(discoverScope); setDiscoverPages([]); }, [plexDiscover, discoverScope]);

  const [plexViewMode, setPlexViewMode] = useState<"albums" | "artists" | "years" | "genres" | "collections">("albums");
  const [hasCollections, setHasCollections] = useState(false);
  const [plexAlbumPresentation, setPlexAlbumPresentation] = useState<AlbumPresentation>(() => readAlbumPresentation("plex"));
  const changePlexAlbumPresentation = (next: AlbumPresentation) => {
    setPlexAlbumPresentation(next);
    saveAlbumPresentation("plex", next);
  };
  const [plexSortMode, setPlexSortMode] = useState<PlexAlbumSortMode>("added_recent");
  const [selectedPlexGenre, setSelectedPlexGenre] = useState<string | null>(null);
  const [plexArtistSortMode, setPlexArtistSortMode] = useState<PlexArtistSortMode>("artist_asc");
  const [showSettings, setShowSettings] = useState(false);
  const [settingsInitialPage, setSettingsInitialPage] = useState<SettingsPage>("interface");
  const [localFoldersDraft, setLocalFoldersDraft] = useState<AppConfig | null>(null);
  const queueClearFlowRef = useRef(createQueueClearConfirmationFlow());
  const [queueClearConfirmation, setQueueClearConfirmation] = useState<QueueClearConfirmation | null>(null);
  const configSaveInProgressRef = useRef(false);
  const audioModeBusyRef = useRef(false);
  const [audioModeRequest, setAudioModeRequest] = useState<CoordinatedAudioMode | null>(null);
  const [audioModeError, setAudioModeError] = useState<string | null>(null);
  const configSaveGenerationRef = useRef(0);
  const [configSavePhase, setConfigSavePhase] = useState<"local" | "other" | null>(null);
  const [localSavePhase, setLocalSavePhase] = useState<ConfigSavePhase | null>(null);
  const [importPreviewState, setImportPreviewState] = useState<{ albums: PreviewAlbum[]; revision: number | null }>({ albums: [], revision: null });
  const importPreview = importPreviewState.albums;
  const importArtworkCache = useMemo(() => createImportArtworkCache(configService.getLocalImportArtwork), []);
  const importPreviewRef = useRef<ReturnType<typeof createLocalImportPreview> | null>(null);
  const configSaveMonitorRef = useRef<ReturnType<typeof monitorConfigSave> | null>(null);
  const [configSaveNotice, setConfigSaveNotice] = useState<{
    kind: "success" | "error" | "warning";
    initialPreparationFailed?: boolean;
    detail?: string;
    positionNotRestored?: boolean;
    reloadFailed?: boolean;
    refusal?: "fullRescan" | "planChanged" | "queueChanged" | "queueCheckRequired" | "overlap";
    stagingCleanupFailed?: boolean;
    uncertain?: boolean;
    statusUnavailable?: boolean;
  } | null>(null);
  // Expire only visible success notices; progress and failures stay explicit.
  useEffect(() => {
    if (configSavePhase || configSaveNotice?.kind !== "success" || configSaveNotice.uncertain || configSaveNotice.statusUnavailable) return;
    const notice = configSaveNotice;
    const generation = configSaveGenerationRef.current;
    let active = true;
    const timer = window.setTimeout(() => {
      if (!active || configSaveInProgressRef.current || generation !== configSaveGenerationRef.current) return;
      setConfigSaveNotice(current => current === notice ? null : current);
    }, 30_000);
    return () => { active = false; window.clearTimeout(timer); };
  }, [configSaveNotice, configSavePhase]);
  const [showAbout, setShowAbout] = useState(false);
  const screenAvailable = interfaceMode === "appliance" && !!config && !config.first_run
    && !showSettings && !showAbout;
  useLayoutEffect(() => {
    const revision = screenListening && screenAvailable ? crypto.randomUUID().replace(/-/g, "") : null;
    screenRevision.current = revision;
    const confirmation = screenConfirmation.current;
    screenConfirmation.current = null;
    screenPublication.current = screenPublication.current.then(async () => {
      if (screenRevision.current !== revision) return;
      await invoke("publish_appliance_screen", {
        revision, confirmation, layout: revision && appliancePage === "player" ? screenLayout : null,
      });
    }).catch(error => logError("remote.screen-publish", error));
    return () => { screenRevision.current = null; };
  }, [screenAvailable, appliancePage, screenLayout, screenListening, screenRequest]);
  const [updateNotice, setUpdateNotice] = useState<UpdateCheckResult | null>(null);

  useEffect(() => {
    if (!config || config.first_run) return;
    let active = true;
    void updateCheckerService.check(false).then(result => {
      if (active && result.notification_available) setUpdateNotice(result);
    }).catch(() => {});
    return () => { active = false; };
  }, [config?.first_run]);

  const dismissUpdateNotice = () => {
    const version = updateNotice?.latest_version;
    setUpdateNotice(null);
    if (version) void updateCheckerService.dismiss(version).catch(() => {});
  };

  // Favorite IDs are scoped to the opaque Plex connection identity so an old
  // session cannot render them while its replacement is loading.
  const [plexFavoriteSnapshot, setPlexFavoriteSnapshot] = useState<{
    identity: unknown;
    ids: Set<string>;
  }>(() => ({ identity: plexConnectionIdentity, ids: new Set() }));
  const plexFavIds = plexFavoriteSnapshot.identity === plexConnectionIdentity
    ? plexFavoriteSnapshot.ids
    : new Set<string>();

  // Fila e status global
  const [playbackStatus, setPlaybackStatus] = useState<PlaybackStatus>({
    state: "stop",
    elapsed: 0.0,
    duration: 0.0,
    audio_format: "",
    current_media: null,
    title: "",
    artist: "",
    album: "",
    thumb: null,
    plex_image: null,
    volume: {
      value: 100,
      muted: false,
      writable: true,
      available: true,
      backend: "unavailable",
    },
    is_updating: false,
    options: null,
  });
  const [mpdHealth, setMpdHealth] = useState<MpdHealth>({ state: "starting" });
  const [startupPlayback, setStartupPlayback] = useState<"ready" | "restoring" | "recovery_required">("ready");
  const [startupQueue, setStartupQueue] = useState<"ready" | "restoring" | "partial" | "failed">("ready");
  const [queueCachePreserved, setQueueCachePreserved] = useState(false);
  const [queueCacheNoticeDismissed, setQueueCacheNoticeDismissed] = useState(false);
  const startupRetryRef = useRef(false);
  // Latches when the engine first resolves; later "starting" values are transitions, not startup.
  const [audioStartupLatched, setAudioStartupLatched] = useState(false);
  const isPlaybackAvailable = mpdHealth.state === "available";
  if (!audioStartupLatched && audioStartupSettled(false, mpdHealth.state, !!config && !config.first_run)) {
    setAudioStartupLatched(true); // render-phase latch: applied before this render commits
  }
  useEffect(() => {
    if (isPlaybackAvailable) frontendStartup.mark("playback_control_available");
  }, [isPlaybackAvailable]);
  const coordinatedAudio = playbackStatus.audio_route?.coordinatedMode;
  // An output Save is an audio transition: it blocks conflicting audio requests until it settles.
  const audioModeTransitioning = audioModeRequest !== null || configSavePhase === "other"
    || playbackStatus.audio_route?.operation === "transitioning";
  const audioModeBusy = startupPlayback !== "ready" || audioModeTransitioning;
  // Route recovery: with the engine unavailable (recovery_required) the output route can still be
  // chosen from the normal controls; playback and queue edits stay fenced by their own gates.
  // While the queue is being restored, or another transition runs, nothing may start.
  const routeRecoveryOpen = startupPlayback === "recovery_required" && !coordinatedAudio;
  const operationalModeBusy = startupPlayback === "restoring" || audioModeTransitioning;
  const equalizerActive = equalizerIsActive(playbackStatus.shared_dsp, playbackStatus.audio_route);
  const equalizerShared = coordinatedAudio ? equalizerActive : configuredSignalRoute(config)?.mode === "shared";
  const refreshAudioStatusRef = useRef<(() => Promise<void>) | null>(null);
  const audioConfigRequestRef = useRef(0);
  const sourceReadiness = useSourceReadiness({ config, available: isPlaybackAvailable, unavailable: mpdHealth.state === 'unavailable', updating: playbackStatus.is_updating, catalog: localCatalog, sqliteMode,
    plexIdentity: plexConnectionIdentity, plexCurrent: plexLibrariesIdentity === plexConnectionIdentity, plexLoading: loadingLibraries, plexError: plexLibrariesError,
    plexAttempt: plexDiscoveryAttempt, retryPlex: () => setPlexDiscoveryAttempt(value => value + 1),
    navConfigured: navidromeConfiguration.configured, navRevision: navidromeConfiguration.revision });
  const statusRequestGenerationRef = useRef(0);
  const audioRouteGenerationRef = useRef(-1);
  const audioRouteSnapshotRef = useRef<AudioRouteProjection | null>(null);
  const plexLibraryRequestGenerationRef = useRef(0);
  const plexSearchRequestGenerationRef = useRef(0);
  const plexGridRef = useRef<VirtualAlbumGridHandle>(null);
  const plexArtistListRef = useRef<VirtualListHandle>(null);
  const [plexScrollContainer, setPlexScrollContainer] = useState<HTMLDivElement | null>(null);

  useEffect(() => installInteractionProbe(() => localArtworkResolver.getDiagnostics()), []);
  useLayoutEffect(() => {
    recordInteractionState({ section: mediaSource, health: mpdHealth.state, bootstrap: !config || mediaSource === null,
      settings: showSettings, about: showAbout, wizard: !!config?.first_run,
      queueConfirmation: !!queueClearConfirmation, playlistPicker: !!playlistItems,
      saveBlocked: localCatalog.saveBlocked, catalogLoading: localCatalog.loading, catalogAlbums: localCatalog.albums.length });
  }, [mediaSource, mpdHealth.state, config?.first_run, showSettings, showAbout,
    queueClearConfirmation, playlistItems, localCatalog.saveBlocked, localCatalog.loading, localCatalog.albums.length]);

  const statusRef = useRef(playbackStatus);
  const sqliteArtworkAlbumsRef = useRef(localCatalog.albums);
  useLayoutEffect(() => {
    // Publish the artwork gate before child passive effects start cover queries.
    // The isolated SQLite browser has no MPD readiness state; its own catalog
    // load/error state is the only relevant gate for local cover reads.
    if (sqliteMode && sqliteArtworkAlbumsRef.current !== localCatalog.albums) {
      // A confirmed SQLite generation change invalidates in-memory local covers;
      // matching persisted thumbnails are re-seeded by the browser components.
      localArtworkResolver.clearLocalCovers();
      sqliteArtworkAlbumsRef.current = localCatalog.albums;
    }
    const blocked = sqliteMode
      ? localCatalog.loading || !localCatalog.loaded || !!localCatalog.error
      : artworkReadBlocked(playbackStatus.is_updating, localCatalog);
    localArtworkResolver.setContext(blocked, localCatalog.albums);
    localArtworkEnrichment.setUpdating(sqliteMode || blocked || localCatalog.manualCheckPlayback === true);
  }, [sqliteMode, playbackStatus.is_updating, localCatalog]);
  useEffect(() => {
    localArtworkEnrichment.setOnlineEnabled((sourceEnabled(config, "local") && config?.online_artwork_enabled) ?? false);
  }, [config?.online_artwork_enabled, config?.sources?.local]);
  const sessionProgress = useMemo(() => createExperimentalSessionObserver(() => import('./utils/listeningSessionProgress')), []);
  useEffect(() => { void sessionProgress.update(Boolean(config && !config.first_run), playbackStatus); }, [config, playbackStatus, sessionProgress]);
  useEffect(() => () => sessionProgress.dispose(), [sessionProgress]);
  const queueArtworkRevision = useRef({ albums: localCatalog.albums, revision: localCatalogRevision, value: 0 });
  if (queueArtworkRevision.current.albums !== localCatalog.albums || queueArtworkRevision.current.revision !== localCatalogRevision) {
    queueArtworkRevision.current = { albums: localCatalog.albums, revision: localCatalogRevision, value: queueArtworkRevision.current.value + 1 };
  }
  const queueArtwork = useMemo(() => ({
    blocked: !sourceEnabled(config, "local") || !config || config.first_run || !!configSavePhase || showSettings || showAbout
      || playbackStatus.is_updating || localCatalog.loading || localCatalog.saveBlocked || localCatalog.mpdBusy || !!localCatalog.error,
    onlineEnabled: (sourceEnabled(config, "local") && config?.online_artwork_enabled) ?? false,
    generation: queueArtworkRevision.current.value,
  }), [config?.first_run, !!config, configSavePhase, showSettings, showAbout, playbackStatus.is_updating,
    localCatalog.loading, localCatalog.saveBlocked, localCatalog.mpdBusy, localCatalog.error, config?.sources?.local, config?.online_artwork_enabled, queueArtworkRevision.current.value]);
  const ensurePlaybackArtworkCatalog = useCallback(() => localAlbumCatalog.ensureLoaded(false, sourceEnabled(config, "local")), [config?.sources?.local]);
  const sourceArtworkPlayback = useNavidromePlaybackArtwork(playbackStatus, isPlaybackAvailable,
    Boolean(sourceEnabled(config, "navidrome") && config && !config.first_run && !showSettings && !showAbout));
  const presentationPlayback = useLocalPlaybackArtwork(sourceArtworkPlayback, localCatalog, isPlaybackAvailable,
    Boolean(sourceEnabled(config, "local") && config && !config.first_run && !showSettings && !showAbout),
    (sourceEnabled(config, "local") && config?.online_artwork_enabled) ?? false, ensurePlaybackArtworkCatalog);
  // Source facts depend on the playing origin. Local indexing must not clear
  // Plex labels or invalidate their in-flight read in either player host.
  const playerSourceKind = playbackStatus.current_media?.kind;
  const applianceBusyNotice = interfaceMode === "appliance" && mpdHealth.state === "available"
    && playbackStatus.state !== "play" && playbackStatus.playback_error?.code === "output_busy"
    ? playbackNoticePresentation(playbackStatus.playback_error, configuredSignalRoute(config)?.mode,
      playerSourceKind, getRememberedAudioDeviceName(config?.alsa_device))
    : null;

  const sourceInfoContext = useMemo(() => ({}), [playerSourceKind,
    playerSourceKind === "local" ? (sqliteMode ? null : config?.local_folders) : null,
    playerSourceKind === "local" ? localCatalogRevision : null,
    playerSourceKind === "local" ? localCatalog.albums : null,
    playerSourceKind === "plex" ? config?.plex_server_id : null,
    playerSourceKind === "plex" ? config?.plex_token : null,
    playerSourceKind === "plex" ? plexConnectionIdentity : null,
    playerSourceKind === "plex" ? plexBrowserCatalog : null]);
  const sourceInfo = usePlayerSourceInfo(playbackStatus.current_media, sourceInfoContext,
    !!config && !config.first_run && !configSavePhase && isPlaybackAvailable
      && (playerSourceKind !== "local" || (sqliteMode
        ? localCatalog.loaded && !localCatalog.loading && !localCatalog.saveBlocked && !localCatalog.error
        : !playbackStatus.is_updating && !localCatalog.saveBlocked && !localCatalog.loading && !localCatalog.mpdBusy)));
  useEffect(() => {
    statusRef.current = playbackStatus;
  }, [playbackStatus]);
  const playbackAvailableRef = useRef(isPlaybackAvailable);
  useEffect(() => {
    playbackAvailableRef.current = isPlaybackAvailable;
  }, [isPlaybackAvailable]);
  const nowPlayingTitleRef = useRef(t("nowPlaying.windowTitle"));
  nowPlayingTitleRef.current = t("nowPlaying.windowTitle");
  const hostingRef = useRef<NowPlayingHosting | null>(null);
  if (!hostingRef.current) hostingRef.current = new NowPlayingHosting({
    beforeEmbed: () => { if (previousPageRef.current && !previousEmbeddedRef.current) restorePageRef.current = capturePagePresentation(previousPageRef.current, document.activeElement); },
    claim: claimAudioAnalyzerHost, open: () => openNowPlayingWindow(nowPlayingTitleRef.current),
    activate: async (runtime, owner) => { await exchangeDetachedHost("activate", runtime, owner); },
    suspend: async () => { await exchangeDetachedHost("suspend"); }, close: closeDetachedWindow,
    stop: releaseAudioAnalyzerHost, id: () => window.crypto.randomUUID(),
  });
  const nowPlayingHosting = hostingRef.current;
  const hosting = useSyncExternalStore(nowPlayingHosting.subscribe, nowPlayingHosting.getSnapshot);
  const applianceAnalyzerConsumerRef = useRef<string | null>(null);
  if (!applianceAnalyzerConsumerRef.current) applianceAnalyzerConsumerRef.current = window.crypto.randomUUID();
  const applianceAnalyzerSequenceRef = useRef(0);
  const applianceAnalyzerDemandRef = useRef(applianceAnalyzerDemand);
  applianceAnalyzerDemandRef.current = applianceAnalyzerDemand;
  const appliancePcmSinceRef = useRef<number | null>(null);
  if (!applianceAnalyzerDemand || mpdHealth.state !== "available" || playbackStatus.state !== "play") {
    appliancePcmSinceRef.current = null;
  } else {
    appliancePcmSinceRef.current ??= Date.now();
  }
  const analyzerOnlyHostRef = useRef(false);
  const [analyzerOnlyHost, setAnalyzerOnlyHost] = useState(false);
  // The embedded host is the primary Now Playing presentation for both the
  // original and SQLite-backed Local catalogs. SQLite only changes how the
  // current track is resolved; it must not suppress the host that show() waits
  // for to acknowledge readiness.
  const nowPlayingEmbedded = hosting.mode === "embedded";
  const queueTargets = queuePresentationTargets(interfaceMode, appliancePage, nowPlayingEmbedded, showQueue);
  useEffect(() => {
    let disposed = false;
    const cleanups: Array<() => void> = [];
    const register = async <T,>(event: string, handler: (payload: T) => void) => {
      const cleanup = await listen<T>(event, message => { if (!disposed) handler(message.payload); });
      if (disposed) cleanup(); else cleanups.push(cleanup);
    };
    const acceptRelay = <T,>(relay: { runtime: string; consumerId: string; owner: { host: "now-playing"; sessionId: string; generation: number; leaseId?: string }; data: T }, apply: (data: T) => void) => {
      const runtime = nowPlayingHosting.getDetachedRuntime();
      const owner = nowPlayingHosting.getDetachedOwner();
      if (!owner || owner.host !== "now-playing") return;
      if (!applianceAnalyzerDemandRef.current
        || !applianceAnalyzerRelayMatches(relay, runtime, applianceAnalyzerConsumerRef.current, owner)) return;
      apply(relay.data);
    };
    void Promise.all([
      register(APPLIANCE_ANALYZER_FRAME_EVENT, (relay: { runtime: string; consumerId: string; owner: { host: "now-playing"; sessionId: string; generation: number; leaseId?: string }; data: AudioLevelFrame }) =>
        acceptRelay(relay, data => publishApplianceAnalyzerFrame(data, appliancePcmSinceRef.current))),
      register(APPLIANCE_ANALYZER_STATUS_EVENT, (relay: { runtime: string; consumerId: string; owner: { host: "now-playing"; sessionId: string; generation: number; leaseId?: string }; data: AnalyzerStatus }) =>
        acceptRelay(relay, publishApplianceAnalyzerStatus)),
    ]).catch(error => { if (!disposed) logError("app.now-playing-listener", error); });
    return () => { disposed = true; cleanups.forEach(cleanup => cleanup()); };
  }, [nowPlayingHosting]);

  useEffect(() => {
    if (!applianceAnalyzerDemand) {
      resetApplianceAnalyzer();
      if (!analyzerOnlyHost) return;
      if (hosting.mode === "embedded" && !hosting.busy) {
        void nowPlayingHosting.collapse().finally(() => {
          analyzerOnlyHostRef.current = false;
          setAnalyzerOnlyHost(false);
        });
      } else if (hosting.mode === "closed" || hosting.mode === "detached") {
        analyzerOnlyHostRef.current = false;
        setAnalyzerOnlyHost(false);
      }
      return;
    }

    if (hosting.mode === "detached") return;

    if (hosting.mode === "closed" && !hosting.busy && !analyzerOnlyHostRef.current) {
      analyzerOnlyHostRef.current = true;
      setAnalyzerOnlyHost(true);
      void nowPlayingHosting.show().then(() => {
        if (nowPlayingHosting.getSnapshot().mode !== "embedded") {
          analyzerOnlyHostRef.current = false;
          setAnalyzerOnlyHost(false);
          publishApplianceAnalyzerStatus({ available: false, reason: "mpd_unavailable" });
        }
      });
    }
  }, [applianceAnalyzerDemand, analyzerOnlyHost, hosting.mode, hosting.busy, nowPlayingHosting]);

  useEffect(() => {
    if (hosting.mode !== "detached" || hosting.busy) return;
    const runtime = nowPlayingHosting.getDetachedRuntime();
    if (!runtime) return;
    const sequence = ++applianceAnalyzerSequenceRef.current;
    void emitTo(NOW_PLAYING_WINDOW_LABEL, APPLIANCE_ANALYZER_DEMAND_EVENT, {
      runtime, consumerId: applianceAnalyzerConsumerRef.current!, sequence, active: applianceAnalyzerDemand,
    }).catch(error => { if (applianceAnalyzerDemand) logError("now-playing.open", error); });
  }, [applianceAnalyzerDemand, hosting.mode, hosting.busy, nowPlayingHosting]);

  useEffect(() => () => {
    const runtime = nowPlayingHosting.getDetachedRuntime();
    if (!runtime) return;
    const sequence = ++applianceAnalyzerSequenceRef.current;
    void emitTo(NOW_PLAYING_WINDOW_LABEL, APPLIANCE_ANALYZER_DEMAND_EVENT, {
      runtime, consumerId: applianceAnalyzerConsumerRef.current!, sequence, active: false,
    }).catch(() => {});
  }, [nowPlayingHosting]);
  const previousPageRef = useRef<HTMLDivElement>(null);
  const restorePageRef = useRef<(() => void) | null>(null);
  const previousEmbeddedRef = useRef(false);
  const showNowPlaying = () => {
    if (!hosting.busy && !nowPlayingEmbedded && previousPageRef.current)
      restorePageRef.current = capturePagePresentation(previousPageRef.current, document.activeElement);
    setShowQueue(false);
    void nowPlayingHosting.show();
  };
  useLayoutEffect(() => {
    if (nowPlayingEmbedded && interfaceMode === "desktop") setShowQueue(false);
    if (previousEmbeddedRef.current && !nowPlayingEmbedded) { restorePageRef.current?.(); restorePageRef.current = null; }
    previousEmbeddedRef.current = nowPlayingEmbedded;
  }, [nowPlayingEmbedded, interfaceMode]);
  useEffect(() => onDetachedWindowClosed(nowPlayingHosting.detachedClosed), [nowPlayingHosting]);
  const nowPlayingReadyRef = useRef(false);
  const nowPlayingSnapshotRef = useRef({
    selectedOutputName: getRememberedAudioDeviceName(config?.alsa_device),
    route: configuredSignalRoute(config),
    health: mpdHealth,
    playback: presentationPlayback,
    sourceInfo,
    queueArtwork,
  });

  const publishCurrentNowPlayingSnapshot = useCallback(() => {
    if (!nowPlayingReadyRef.current) return;
    void publishNowPlayingSnapshot(nowPlayingSnapshotRef.current).catch(() => {
      nowPlayingReadyRef.current = false;
    });
  }, []);

  const invalidateStatusRequests = useCallback(() => {
    statusRequestGenerationRef.current += 1;
    setMpdHealth({ state: "starting" });
  }, []);

  // Listagens Plex
  const [loadedBrowserAlbums, setAlbums] = useState<PlexAlbum[]>([]);
  // Reuse the confirmed traditional Plex browser catalog.
  const albums = plexBrowserCatalog.identity === plexConnectionIdentity
    ? plexBrowserCatalog.libraries.find(item => item.library.key === selectedLibrary?.key && item.phase === "complete")?.albums ?? loadedBrowserAlbums
    : [];
  const [collections, setCollections] = useState<PlexCollection[]>([]);

  // Navegação interna Plex
  const [activeCollection, setActiveCollection] = useState<PlexCollection | null>(null);
  const [collectionAlbums, setCollectionAlbums] = useState<PlexAlbum[]>([]);
  const collectionGeneration=useRef(0),collectionAlive=useRef(true);
  const [loadingCollection,setLoadingCollection]=useState(false);
  const collectionContext=useMemo(()=>({identity:JSON.stringify([plexBrowserIdentity,selectedLibrary?.key,centralSection,plexArea])}),[plexBrowserIdentity,selectedLibrary?.key,centralSection,plexArea]);
  const collectionContextRef=useRef(collectionContext);collectionContextRef.current=collectionContext;
  useEffect(()=>{collectionAlive.current=true;return()=>{collectionAlive.current=false;collectionGeneration.current++;};},[]);
  const clearCollection=()=>{collectionGeneration.current++;setActiveCollection(null);setCollectionAlbums([]);setLoadingCollection(false);};
  const [activeAlbum, setActiveAlbum] = useState<PlexAlbum | null>(null);
  const [activeArtist, setActiveArtist] = useState<SelectedArtist | null>(null);
  const [fallbackPlexArtist, setFallbackPlexArtist] = useState<PlexArtistSummary | null>(null);
  const [selectedPlexDecade, setSelectedPlexDecade] = useState<number | null>(null);
  const [selectedPlexYear, setSelectedPlexYear] = useState<number | null>(null);
  const [selectedPlexUnknownYear, setSelectedPlexUnknownYear] = useState(false);

  // Busca Global
  const [searchQuery, setSearchQuery] = useState("");
  const [searchResults, setSearchResults] = useState<PlexSearchResults | null>(null);
  const [isSearching, setIsSearching] = useState(false);
  const searchInputRef = useRef<HTMLInputElement>(null);

  const [loading, setLoading] = useState(false);

  useLayoutEffect(() => {
    playerNavigationRequests.setContext(JSON.stringify([
      currentMediaKey(playbackStatus.current_media), mediaSource, selectedLibrary?.key,
      activeAlbum?.rating_key, activeArtist?.rating_key, activeCollection?.rating_key,
      plexViewMode, searchQuery, config?.plex_server_id,
    ]));
  }, [playbackStatus.current_media, mediaSource, selectedLibrary, activeAlbum, activeArtist,
    activeCollection, plexViewMode, searchQuery, config?.plex_server_id, playerNavigationRequests]);
  useLayoutEffect(() => { playerNavigationRequests.invalidate(); }, [localCatalog.albums,
    localCatalog.saveBlocked, localCatalog.loading, localCatalog.mpdBusy, localCatalog.error,
    playbackStatus.is_updating, mpdHealth.state, config?.plex_token, navidromeConfiguration.revision, config?.sources?.navidrome, playerNavigationRequests]);
  useEffect(() => () => playerNavigationRequests.invalidate(), [playerNavigationRequests]);

  const closePlayerNavigation = () => {
    playerNavigationRequests.invalidate();
    setPlayerNavigation(null);
    if (playerReturnSection) mainSectionPreference.navigate(playerReturnSection);
  };

  useEffect(() => {
    if (playerTarget?.kind === "plex") closePlayerNavigation();
  }, [config?.plex_server_id, config?.plex_token]);

  const navigateFromPlayer = (view: "album" | "artist") => {
    setPlayerNavigationError(false);
    void playerNavigationRequests.open(
      playbackStatus.current_media, view,
      localCatalog.loaded && !localCatalog.loading && !localCatalog.saveBlocked && !localCatalog.mpdBusy
        && !localCatalog.error && !playbackStatus.is_updating ? localCatalog.albums : [],
      plexService.resolvePlayerNavigation,
      target => {
        setPlayerNavigation(previous => visitPlayerTarget(previous, target, centralSection ?? target.kind));
        mainSectionPreference.navigate(target.kind);
      },
      () => setPlayerNavigationError(true),
      playbackStatus.artist,
      audioService.getLocalAlbumTracks,
      navidromeService.resolvePlayerNavigation,
      sqliteMode ? sqliteLibrary.albumForTrack : undefined,
    );
  };

  const openCollectionAlbum = useCallback(async (_member: PersonalCollectionMember, resolved: PersonalCollectionTarget) => {
    const own = ++collectionNavigationGeneration.current;
    setPlayerNavigationError(false);
    try {
      let target: PlayerNavigationTarget;
      if (resolved.source === "local") {
        if (!sqliteMode || !sourceEnabled(config, "local")) throw new Error("unavailable");
        const catalog = localAlbumCatalog.getSnapshot();
        if (catalog.loading || !catalog.loaded || catalog.error || catalog.saveBlocked || catalog.mpdBusy
          || playbackStatus.is_updating || catalog.albums !== localCatalog.albums) throw new Error("unavailable");
        const album = catalog.albums.find(item => item.id === resolved.album_id);
        if (!album) throw new Error("unresolved");
        const groups = await audioService.getLocalAlbumTracks(album.id);
        const latest = localAlbumCatalog.getSnapshot();
        if (own !== collectionNavigationGeneration.current) return;
        if (!groups.length || latest.albums !== catalog.albums || latest.loading || !latest.loaded || latest.error
          || latest.saveBlocked || latest.mpdBusy || playbackStatus.is_updating
          || !latest.albums.some(item => item.id === album.id)) throw new Error("changed");
        target = { kind: "local", view: "album", albumId: album.id, verified: { groups, catalog: latest.albums } };
      } else if (resolved.source === "plex") {
        if (!sourceEnabled(config, "plex") || config?.plex_server_id !== resolved.server_id) throw new Error("unavailable");
        const library = libraries.find(item => item.key === resolved.library_id);
        const catalogScope = plexCatalog.getSnapshot();
        if (!library || catalogScope.serverId !== resolved.server_id) throw new Error("unavailable");
        const plexAlbums = await plexCatalog.loadLibrary(library);
        if (own !== collectionNavigationGeneration.current) return;
        const album = findCanonicalPlexAlbum(plexAlbums, {
          server_id: resolved.server_id,
          library_id: resolved.library_id,
          rating_key: resolved.rating_key,
        });
        if (!album) throw new Error("unresolved");
        target = {
          kind: "plex", view: "album",
          album,
          artist: {
            rating_key: album.artist_rating_key ?? "",
            name: album.artist,
            server_id: album.server_id,
            library_id: album.library_id,
          },
        };
      } else {
        if (!sourceEnabled(config, "navidrome")) throw new Error("unavailable");
        target = { kind: "navidrome", view: "album", accountId: resolved.account_id, albumId: resolved.album_id, artistId: null };
      }
      if (own === collectionNavigationGeneration.current) {
        setPlayerNavigation(previous => visitPlayerTarget(previous, target, centralSection ?? "collections"));
      }
    } catch {
      if (own === collectionNavigationGeneration.current) setPlayerNavigationError(true);
    }
  }, [sqliteMode, config, libraries, plexCatalog, localCatalog.albums, localCatalog.loaded, localCatalog.loading, localCatalog.error,
    localCatalog.saveBlocked, localCatalog.mpdBusy, playbackStatus.is_updating, centralSection]);

  const navigateFromNowPlaying = async (view: "album" | "artist") => {
    if (nowPlayingHosting.getSnapshot().busy) return;
    if (nowPlayingHosting.getSnapshot().mode === "detached") await nowPlayingHosting.reincorporate();
    if (nowPlayingHosting.getSnapshot().mode === "embedded") await nowPlayingHosting.collapse();
    if (nowPlayingHosting.getSnapshot().mode === "closed") navigateFromPlayer(view);
  };
  const nowPlayingNavigationRef = useRef(navigateFromNowPlaying);
  nowPlayingNavigationRef.current = navigateFromNowPlaying;
  useEffect(() => {
    let disposed = false;
    const cleanups: Array<() => void> = [];
    const register = async <T,>(name: string, fn: (data: T) => void) => {
      const cleanup = await listen<T>(name, event => { if (!disposed) fn(event.payload); });
      if (disposed) cleanup(); else cleanups.push(cleanup);
    };
    void Promise.all([
      register<{ runtime: string }>(REINCORPORATE_EVENT, data => { if (nowPlayingHosting.isDetachedRuntime(data.runtime)) void nowPlayingHosting.reincorporate(); }),
      register<{ runtime: string; view: "album" | "artist" }>(NAVIGATE_EVENT, data => { if (nowPlayingHosting.isDetachedRuntime(data.runtime) && (data.view === "album" || data.view === "artist")) void nowPlayingNavigationRef.current(data.view); }),
      register<{ runtime: string }>(OPEN_AUDIO_SETTINGS_EVENT, data => {
        if (nowPlayingHosting.isDetachedRuntime(data.runtime) && !configSaveInProgressRef.current) {
          setSettingsInitialPage("audio");
          setShowSettings(true);
        }
      }),
    ]).catch(err => logError("app.now-playing-listener", err));
    return () => { disposed = true; cleanups.forEach(fn => fn()); };
  }, [nowPlayingHosting]);

  const refreshPlexFavorites = useCallback(() => {
    const identity = plexConnectionIdentity;
    plexFavoriteLoader.setIdentity(identity);
    const enabled = !!config && !config.first_run && sourceEnabled(config, "plex");
    if (!enabled) {
      plexFavoriteLoader.invalidate();
      setPlexFavoriteSnapshot({ identity, ids: new Set() });
      return;
    }
    void plexFavoriteLoader
      .load(true, () => favoritesService.getFavorites())
      .then(ids => {
        const currentConfig = configRef.current;
        if (ids === null
          || plexConnectionIdentityRef.current !== identity
          || !currentConfig
          || currentConfig.first_run
          || !sourceEnabled(currentConfig, "plex")) return;
        setPlexFavoriteSnapshot({ identity, ids });
      })
      .catch(error => {
        const currentConfig = configRef.current;
        if (plexConnectionIdentityRef.current === identity
          && currentConfig
          && !currentConfig.first_run
          && sourceEnabled(currentConfig, "plex")) logError("favorites.load", error);
      });
  }, [config, plexConnectionIdentity, plexFavoriteLoader]);

  useEffect(() => {
    if (!sqliteMode || !config || config.first_run || !sourceEnabled(config, "local")) return;
    // The SQLite catalog is loaded from its saved database explicitly; this does
    // not use LocalAlbumCatalog's MPD readiness gate or start a filesystem scan.
    localAlbumCatalog.requestRefresh();
  }, [sqliteMode, config?.first_run, config?.sources?.local, config?.local_folders]);

  const initialLocalEnabled = sqliteMode && !!config && !config.first_run && sourceEnabled(config, "local");
  useEffect(() => {
    if (!initialLocalEnabled) {
      setInitialSqliteIndex(null);
      return;
    }
    let completedRoots = 0;
    return observeInitialSqliteIndex(
      receive => listen<SqliteInitialIndexSnapshot>("sqlite-library-initial-index-status", event => receive(event.payload)),
      sqliteLibrary.initialIndexStatus,
      snapshot => {
        if (snapshot.sequence === 0 && snapshot.roots.length === 0) return;
        setInitialSqliteIndex(snapshot);
        const completed = snapshot.roots.filter(root => root.status === "complete").length;
        if (completed > completedRoots) {
          localAlbumCatalog.requestRefresh();
          setLocalCatalogRevision(revision => revision + 1);
          void refreshSqliteArtworkContext().catch(error => logError("sqlite-library.initial-index-refresh", error));
        }
        completedRoots = completed;
      },
      error => logError("sqlite-library.initial-index-status", error),
    );
  }, [initialLocalEnabled, refreshSqliteArtworkContext]);
  const retryInitialIndex = async () => {
    if (selectingInitialFolder.current || !initialIndexActivity) return;
    selectingInitialFolder.current = true;
    let token: string | undefined;
    try {
      if (initialIndexNeedsSelection) {
        token = (await sqliteLibrary.chooseFolder())?.token;
        if (token) await sqliteLibrary.reauthorizeInitialIndex(initialIndexActivity.operationId, token);
      } else {
        await sqliteLibrary.retryInitialIndex();
      }
    } catch (error) {
      logError("sqlite-library.initial-index-retry", error);
    } finally {
      if (token) void sqliteLibrary.cancelFolderSelection(token).catch(() => {});
      selectingInitialFolder.current = false;
    }
  };

  const refreshLegacySqliteMigrationStatus = useCallback(async () => {
    if (!sqliteMode || !config || config.first_run || !sourceEnabled(config, "local")) {
      setLegacySqliteSourcesPending(0);
      return;
    }
    const status = await sqliteLibrary.legacySourceMigrationStatus();
    setLegacySqliteSourcesPending(status.eligible ? status.pendingSources : 0);
  }, [sqliteMode, config]);

  useEffect(() => {
    let active = true;
    if (!sqliteMode || !config || config.first_run || !sourceEnabled(config, "local")) {
      setLegacySqliteSourcesPending(0);
      return () => { active = false; };
    }
    void sqliteLibrary.legacySourceMigrationStatus()
      .then(status => { if (active) setLegacySqliteSourcesPending(status.eligible ? status.pendingSources : 0); })
      .catch(error => { if (active) { setLegacySqliteSourcesPending(0); logError("sqlite-library.legacy-migration-status", error); } });
    return () => { active = false; };
  }, [sqliteMode, config?.first_run, config?.sources?.local, config?.local_folders]);

  const importLegacySqliteSources = useCallback(async () => {
    if (!sqliteMode || sqliteOperationIdRef.current) return;
    const operationId = createSqliteOperationId();
    sqliteOperationIdRef.current = operationId;
    sqliteActivityVisibilityRef.current?.begin(operationId);
    setSqliteIndexing(true);
    setSqliteProgress({ operationId, operation: "legacyImport", sourceName: t("sqliteLibrary.legacyImportTitle"), phase: "scanning",
      entriesVisited: 0, filesExamined: 0, audioFilesFound: 0, metadataProcessed: 0, metadataTotal: 0,
      identifiedAlbums: 0, identifiedArtists: 0, countsProvisional: true });
    let unlisten = () => {};
    try {
      try {
        unlisten = await listen<SqliteIndexProgress>("sqlite-library-index-progress", event => {
          if (sqliteOperationIdRef.current === operationId && event.payload.operationId === operationId) setSqliteProgress(event.payload);
        });
      } catch (error) { logError("sqlite-library.progress-listener", error); }
      const result = await sqliteLibrary.importLegacySources(operationId);
      localAlbumCatalog.requestRefresh();
      setLocalCatalogRevision(revision => revision + 1);
      try { await refreshSqliteArtworkContext(); } catch (error) { logError("artwork.local-enrich", error); }
      try { await refreshLegacySqliteMigrationStatus(); } catch (error) { logError("sqlite-library.legacy-migration-status", error); }
      if (result.failedSourceNames.length > 0) {
        setSqliteProgress(() => ({
          operationId, operation: "legacyImport", sourceName: t("sqliteLibrary.legacyImportTitle"), phase: "failed",
          entriesVisited: 0, filesExamined: 0, audioFilesFound: 0, metadataProcessed: 0, metadataTotal: 0,
          identifiedAlbums: 0, identifiedArtists: 0, countsProvisional: false,
          errorMessage: t("sqliteLibrary.legacyImportFailed", { count: result.failedSourceNames.length }),
        }));
      } else {
        setSqliteProgress(current => current?.operationId === operationId
          ? { ...current, phase: "completed", countsProvisional: false }
          : { operationId, operation: "legacyImport", sourceName: t("sqliteLibrary.legacyImportTitle"), phase: "completed",
            entriesVisited: 0, filesExamined: 0, audioFilesFound: 0, metadataProcessed: 0, metadataTotal: 0,
            identifiedAlbums: 0, identifiedArtists: 0, countsProvisional: false });
      }
    } catch (error) {
      logError("sqlite-library.legacy-import", error);
      setSqliteProgress(current => ({ ...(current?.operationId === operationId ? current : {
        operationId, operation: "legacyImport" as const, sourceName: t("sqliteLibrary.legacyImportTitle"), entriesVisited: 0,
        filesExamined: 0, audioFilesFound: 0, metadataProcessed: 0, metadataTotal: 0, identifiedAlbums: 0,
        identifiedArtists: 0, countsProvisional: false,
      }), phase: "failed", errorMessage: safeSqliteError(error) }));
    } finally {
      unlisten();
      if (sqliteOperationIdRef.current === operationId) sqliteOperationIdRef.current = null;
      setSqliteIndexing(false);
    }
  }, [sqliteMode, refreshSqliteArtworkContext, refreshLegacySqliteMigrationStatus, t]);

  const addSqliteFolder = useCallback(async () => {
    if (!sqliteMode || sqliteOperationIdRef.current) return;
    const operationId = createSqliteOperationId();
    sqliteOperationIdRef.current = operationId;
    sqliteActivityVisibilityRef.current?.begin(operationId);
    setSqliteIndexing(true);
    setSqliteProgress(null);
    let sourceName = "Biblioteca Local";
    try {
      const selected = await sqliteLibrary.chooseFolder();
      if (!selected) return;
      const pathParts = selected.displayPath.split(/[\\/]/).filter(Boolean);
      sourceName = pathParts[pathParts.length - 1] || sourceName;
      setSqliteProgress({ operationId, operation: "add", sourceName, phase: "scanning", entriesVisited: 0, filesExamined: 0, audioFilesFound: 0, metadataProcessed: 0, metadataTotal: 0, identifiedAlbums: 0, identifiedArtists: 0, countsProvisional: true });
      let unlisten = () => {};
      try {
        try {
          unlisten = await listen<SqliteIndexProgress>("sqlite-library-index-progress", event => {
            if (sqliteOperationIdRef.current === operationId && event.payload.operationId === operationId) setSqliteProgress(event.payload);
          });
        } catch (error) {
          logError("sqlite-library.progress-listener", error);
        }
        const result = await sqliteLibrary.addAndIndex(selected.token, operationId);
        setSqliteProgress({ operationId, operation: "add", sourceName, phase: "completed", entriesVisited: result.metrics.entriesVisited,
          filesExamined: result.metrics.filesExamined, audioFilesFound: result.source.trackCount, metadataProcessed: result.source.trackCount,
          metadataTotal: result.source.trackCount, identifiedAlbums: result.view.albums.length, identifiedArtists: result.view.artists.length,
          countsProvisional: false });
      } finally {
        unlisten();
      }
      localAlbumCatalog.requestRefresh();
      setLocalCatalogRevision(revision => revision + 1);
      try { await refreshSqliteArtworkContext(); } catch (error) { logError("artwork.local-enrich", error); }
    } catch (error) {
      logError("sqlite-library.add-index", error);
      setSqliteProgress(current => current?.operationId === operationId
        ? { ...current, phase: "failed", errorMessage: safeSqliteError(error) }
        : { operationId, operation: "add", sourceName, phase: "failed", entriesVisited: 0, filesExamined: 0,
          audioFilesFound: 0, metadataProcessed: 0, metadataTotal: 0, identifiedAlbums: 0, identifiedArtists: 0,
          countsProvisional: false, errorMessage: safeSqliteError(error) });
    } finally {
      if (sqliteOperationIdRef.current === operationId) sqliteOperationIdRef.current = null;
      setSqliteIndexing(false);
    }
  }, [sqliteMode, refreshSqliteArtworkContext]);

  const verifySqliteSource = useCallback(async (sourceKey: string): Promise<boolean> => {
    if (!sqliteMode) return false;
    if (sqliteOperationIdRef.current) throw new Error("SQLITE_LIBRARY_OPERATION_IN_PROGRESS");
    const match = /^sqlite-(\d+)$/.exec(sourceKey);
    if (!match) throw new Error("SQLITE_SOURCE_ID_INVALID");
    const operationId = createSqliteOperationId();
    const sourceName = "Biblioteca Local";
    sqliteOperationIdRef.current = operationId;
    sqliteActivityVisibilityRef.current?.begin(operationId);
    setSqliteIndexing(true);
    setSqliteProgress({ operationId, operation: "verify", sourceName, phase: "scanning", entriesVisited: 0, filesExamined: 0,
      audioFilesFound: 0, metadataProcessed: 0, metadataTotal: 0, identifiedAlbums: 0, identifiedArtists: 0, countsProvisional: false });
    let unlisten = () => {};
    try {
      try {
        unlisten = await listen<SqliteIndexProgress>("sqlite-library-index-progress", event => {
          if (sqliteOperationIdRef.current === operationId && event.payload.operationId === operationId) setSqliteProgress(event.payload);
        });
      } catch (error) {
        logError("sqlite-library.progress-listener", error);
      }
      const result = await sqliteLibrary.verify(Number(match[1]), operationId);
      setSqliteProgress({ operationId, operation: "verify", sourceName: result.source.displayName, phase: "completed",
        entriesVisited: result.metrics.entriesVisited, filesExamined: result.metrics.filesExamined,
        audioFilesFound: result.source.trackCount, metadataProcessed: result.source.trackCount, metadataTotal: result.source.trackCount,
        identifiedAlbums: result.view.albums.length, identifiedArtists: result.view.artists.length, countsProvisional: false,
        resultSummary: result.metrics.filesNew + result.metrics.filesModified + result.metrics.filesRemoved > 0 ? "verifyChanged" : "verifyUnchanged" });
      localAlbumCatalog.requestRefresh();
      setLocalCatalogRevision(revision => revision + 1);
      try { await refreshSqliteArtworkContext(); } catch (error) { logError("artwork.local-enrich", error); }
      return result.metrics.filesNew + result.metrics.filesModified + result.metrics.filesRemoved > 0;
    } catch (error) {
      logError("sqlite-library.verify", error);
      setSqliteProgress(current => current?.operationId === operationId
        ? { ...current, phase: "failed", errorMessage: safeSqliteError(error) }
        : { operationId, operation: "verify", sourceName, phase: "failed", entriesVisited: 0, filesExamined: 0,
          audioFilesFound: 0, metadataProcessed: 0, metadataTotal: 0, identifiedAlbums: 0, identifiedArtists: 0,
          countsProvisional: false, errorMessage: safeSqliteError(error) });
      throw error;
    } finally {
      unlisten();
      if (sqliteOperationIdRef.current === operationId) sqliteOperationIdRef.current = null;
      setSqliteIndexing(false);
    }
  }, [sqliteMode, refreshSqliteArtworkContext]);

  const reindexSqliteSource = useCallback(async (sourceKey: string): Promise<void> => {
    if (!sqliteMode) return;
    if (sqliteOperationIdRef.current) throw new Error("SQLITE_LIBRARY_OPERATION_IN_PROGRESS");
    const match = /^sqlite-(\d+)$/.exec(sourceKey);
    const sourceId = match ? Number(match[1]) : NaN;
    if (!Number.isSafeInteger(sourceId) || sourceId <= 0) throw new Error("SQLITE_SOURCE_ID_INVALID");
    const operationId = createSqliteOperationId();
    const sourceName = sqliteSources.find(source => source.id === sourceId)?.displayName ?? "Biblioteca Local";
    sqliteOperationIdRef.current = operationId;
    sqliteActivityVisibilityRef.current?.begin(operationId);
    setSqliteIndexing(true);
    setSqliteProgress({ operationId, operation: "reindex", sourceName, phase: "scanning", entriesVisited: 0, filesExamined: 0,
      audioFilesFound: 0, metadataProcessed: 0, metadataTotal: 0, identifiedAlbums: 0, identifiedArtists: 0, countsProvisional: false });
    let unlisten = () => {};
    try {
      try {
        unlisten = await listen<SqliteIndexProgress>("sqlite-library-index-progress", event => {
          if (sqliteOperationIdRef.current === operationId && event.payload.operationId === operationId) setSqliteProgress(event.payload);
        });
      } catch (error) { logError("sqlite-library.progress-listener", error); }
      const result = await sqliteLibrary.reindex(sourceId, operationId);
      setSqliteProgress({ operationId, operation: "reindex", sourceName: result.source.displayName, phase: "completed",
        entriesVisited: result.metrics.entriesVisited, filesExamined: result.metrics.filesExamined,
        audioFilesFound: result.source.trackCount, metadataProcessed: result.source.trackCount, metadataTotal: result.source.trackCount,
        identifiedAlbums: result.view.albums.length, identifiedArtists: result.view.artists.length, countsProvisional: false });
      localAlbumCatalog.requestRefresh();
      setLocalCatalogRevision(revision => revision + 1);
      try { await refreshSqliteArtworkContext(); } catch (error) { logError("artwork.local-enrich", error); }
    } catch (error) {
      logError("sqlite-library.reindex", error);
      setSqliteProgress(current => current?.operationId === operationId
        ? { ...current, phase: "failed", errorMessage: safeSqliteError(error) }
        : { operationId, operation: "reindex", sourceName, phase: "failed", entriesVisited: 0, filesExamined: 0,
          audioFilesFound: 0, metadataProcessed: 0, metadataTotal: 0, identifiedAlbums: 0, identifiedArtists: 0,
          countsProvisional: false, errorMessage: safeSqliteError(error) });
    } finally {
      unlisten();
      if (sqliteOperationIdRef.current === operationId) sqliteOperationIdRef.current = null;
      setSqliteIndexing(false);
    }
  }, [sqliteMode, sqliteSources, refreshSqliteArtworkContext]);

  const removeSqliteSource = useCallback(async (sourceKey: string): Promise<void> => {
    if (!sqliteMode) return;
    if (sqliteOperationIdRef.current) throw new Error("SQLITE_LIBRARY_OPERATION_IN_PROGRESS");
    const match = /^sqlite-(\d+)$/.exec(sourceKey);
    const sourceId = match ? Number(match[1]) : NaN;
    if (!Number.isSafeInteger(sourceId) || sourceId <= 0) throw new Error("SQLITE_SOURCE_ID_INVALID");
    const operationId = createSqliteOperationId();
    const sourceName = sqliteSources.find(source => source.id === sourceId)?.displayName ?? "Biblioteca Local";
    sqliteOperationIdRef.current = operationId;
    sqliteActivityVisibilityRef.current?.begin(operationId);
    setSqliteIndexing(true);
    setSqliteProgress({ operationId, operation: "remove", sourceName, phase: "persisting", entriesVisited: 0, filesExamined: 0,
      audioFilesFound: 0, metadataProcessed: 0, metadataTotal: 0, identifiedAlbums: 0, identifiedArtists: 0, countsProvisional: false });
    try {
      const result = await sqliteLibrary.remove(sourceId);
      setSqliteProgress({ operationId, operation: "remove", sourceName: result.displayName, phase: "completed",
        entriesVisited: 0, filesExamined: 0, audioFilesFound: 0, metadataProcessed: 0, metadataTotal: 0,
        identifiedAlbums: 0, identifiedArtists: 0, countsProvisional: false,
        resultSummary: result.queueStopped ? "sourceRemovedQueueStopped" : "sourceRemoved", removedTrackCount: result.removedTrackCount });
      localAlbumCatalog.requestRefresh();
      setLocalCatalogRevision(revision => revision + 1);
      try { await refreshSqliteArtworkContext(); } catch (error) { logError("artwork.local-enrich", error); }
    } catch (error) {
      logError("sqlite-library.remove-source", error);
      setSqliteProgress(current => current?.operationId === operationId
        ? { ...current, phase: "failed", errorMessage: safeSqliteError(error) }
        : { operationId, operation: "remove", sourceName, phase: "failed", entriesVisited: 0, filesExamined: 0,
          audioFilesFound: 0, metadataProcessed: 0, metadataTotal: 0, identifiedAlbums: 0, identifiedArtists: 0,
          countsProvisional: false, errorMessage: safeSqliteError(error) });
    } finally {
      if (sqliteOperationIdRef.current === operationId) sqliteOperationIdRef.current = null;
      setSqliteIndexing(false);
    }
  }, [sqliteMode, sqliteSources, refreshSqliteArtworkContext]);

  const beginConfigSave = (phase: "local" | "other"): boolean => {
    if (configSaveInProgressRef.current || audioModeBusyRef.current) return false;
    if (queueClearFlowRef.current.isPending()) return false;
    configSaveGenerationRef.current += 1;
    configSaveInProgressRef.current = true;
    if (phase === "local") localAlbumCatalog.setSaveBlocked(true);
    setConfigSavePhase(phase);
    setConfigSaveNotice(null);
    return true;
  };

  const finishConfigSave = () => {
    configSaveInProgressRef.current = false;
    setConfigSavePhase(null);
    setLocalSavePhase(null);
  };

  const reportLocalFoldersSaveFailure = async (error: unknown, uncertain = false, isCurrent = () => true) => {
    const detail = formatConfigError(error);
    const [reason, cleanup] = detail.split(";");
    const refusal = reason === "LOCAL_SOURCE_FULL_RESCAN_REQUIRED" ? "fullRescan"
      : reason === "LOCAL_SOURCE_TARGETED_PLAN_CHANGED" ? "planChanged"
      : !uncertain && reason === "LOCAL_SOURCE_REMOVAL_QUEUE_CONFIRMATION_STALE" ? "queueChanged"
      : !uncertain && reason === "LOCAL_SOURCE_NEW_OVERLAP" ? "overlap"
      : !uncertain && queueClearBinding(detail) ? "queueCheckRequired" : undefined;
    logError("settings.local-folders-save", error);
    let reloadFailed = false;
    try {
      const confirmed = await configService.getConfig();
      if (!isCurrent()) return;
      setConfig(confirmed);
      if (!uncertain) localAlbumCatalog.setSaveBlocked(false);
    } catch (reloadError) {
      reloadFailed = true;
      logError("settings.reload-confirmed", reloadError);
    }
    if (!isCurrent()) return;
    setConfigSaveNotice({
      kind: "error",
      initialPreparationFailed: reason.startsWith("FIRST_RUN_CATALOG_PENDING"),
      detail: reason.startsWith("FIRST_RUN_CATALOG_PENDING") || refusal ? undefined : reason.startsWith("LOCAL_INDEX_") ? t("indexCoverage.failed") : detail,
      reloadFailed,
      refusal,
      stagingCleanupFailed: Boolean(refusal) && cleanup === "LOCAL_SOURCE_STAGING_CLEANUP_FAILED",
      uncertain,
    });
  };

  useEffect(() => {
    let disposed = false;
    const preview = createLocalImportPreview(configService.getLocalImportPreview,
      (albums, revision) => setImportPreviewState({ albums, revision: revision ?? null }),
      { artwork: importArtworkCache, catalogRevision: localAlbumCatalog.getConfirmedRevision });
    const stopCatalogHandoff = localAlbumCatalog.subscribe(() => {
      preview.confirmCatalog(localAlbumCatalog.getConfirmedRevision());
    });
    importPreviewRef.current = preview;
    const monitor = monitorConfigSave(configService.getSaveOperation, (operation) => {
      preview.observe(operation);
      const generation = ++configSaveGenerationRef.current;
      const isCurrent = () => !disposed && generation === configSaveGenerationRef.current;
      const confirmation = queueClearFlowRef.current.observe(operation);
      if (operation.phase === "uncertain") localAlbumCatalog.setSaveBlocked(true);
      setQueueClearConfirmation(null);
      if (configSavePending(operation)) {
        localAlbumCatalog.setSaveBlocked(true);
        localAlbumCatalog.setConfirmedPlayback(operation.phase === "indexing" && operation.confirmed_playback === true);
        configSaveInProgressRef.current = true;
        setConfigSavePhase("local");
        setLocalSavePhase(operation.phase);
        setConfigSaveNotice(null);
        return;
      }
      localAlbumCatalog.setConfirmedPlayback(false);
      void (async () => {
        try {
          if (confirmation) {
            localAlbumCatalog.setSaveBlocked(false);
            setQueueClearConfirmation(confirmation);
            setConfigSaveNotice(null);
          } else if (operation.phase === "completed") {
            const confirmed = await configService.getConfig();
            if (!isCurrent()) return;
            setConfig(confirmed);
            localAlbumCatalog.setSaveBlocked(false);
            setLocalCatalogRevision((revision) => revision + 1);
            setConfigSaveNotice(operation.coverage?.outcome === "partial" ? null : { kind: "success" });
          } else {
            await reportLocalFoldersSaveFailure(operation.error ?? operation.phase, operation.phase === "uncertain", isCurrent);
          }
        } catch (error) {
          if (isCurrent()) await reportLocalFoldersSaveFailure(error, true, isCurrent);
        } finally {
          if (isCurrent()) finishConfigSave();
        }
      })();
    }, (error) => {
      logError("settings.save-status", error);
      localAlbumCatalog.setConfirmedPlayback(false);
      if (configSaveMonitorRef.current?.isPending()) {
        // Losing the observer is not evidence of failure/completion. Keep the
        // pending operation and continue observing without enabling another Save.
        setConfigSaveNotice({ kind: "error", statusUnavailable: true });
      }
    });
    configSaveMonitorRef.current = monitor;
    return () => {
      disposed = true;
      monitor.dispose();
      stopCatalogHandoff();
      preview.dispose();
      importPreviewRef.current = null;
      configSaveMonitorRef.current = null;
      queueClearFlowRef.current.discard();
    };
  }, []);

  const startLocalFoldersSave = (nextConfig: AppConfig, authorization?: QueueClearAuthorization): boolean => {
    const monitor = configSaveMonitorRef.current;
    if (!monitor || !beginConfigSave("local")) return false;
    const generation = configSaveGenerationRef.current;
    const isCurrent = () => generation === configSaveGenerationRef.current && configSaveMonitorRef.current === monitor;
    importPreviewRef.current?.clear();
    const proposal = queueClearFlowRef.current.begin(nextConfig);
    setQueueClearConfirmation(null);
    setLocalSavePhase("preparing");
    monitor.beginAcceptance();
    void (async () => {
      try {
        const response = await configService.saveConfig(proposal, authorization);
        if (!isCurrent()) return;
        if (response.status === "accepted") {
          queueClearFlowRef.current.accepted(response.operation.id);
          monitor.accepted(response.operation);
        } else {
          queueClearFlowRef.current.discard();
          monitor.acceptanceFailed();
          const confirmed = await configService.getConfig();
          if (!isCurrent()) return;
          setConfig(confirmed);
          localAlbumCatalog.setSaveBlocked(false);
          setLocalCatalogRevision((revision) => revision + 1);
          setConfigSaveNotice({ kind: "success" });
          finishConfigSave();
        }
      } catch (error) {
        if (!isCurrent()) return;
        queueClearFlowRef.current.discard();
        monitor.acceptanceFailed();
        await reportLocalFoldersSaveFailure(error, false, isCurrent);
        if (isCurrent() && formatConfigError(error) === "LOCAL_SOURCE_NEW_OVERLAP") {
          setLocalFoldersDraft({ ...proposal, local_folders: [...proposal.local_folders] });
          setSettingsInitialPage("local");
          setShowSettings(true);
        }
        if (isCurrent()) finishConfigSave();
      }
    })();
    return true;
  };

  const cancelQueueClear = (operationId: string) => {
    if (configSaveInProgressRef.current) return;
    if (!queueClearFlowRef.current.cancel(operationId)) return;
    setQueueClearConfirmation(null);
    setSettingsInitialPage("sources");
    setShowSettings(true);
  };

  const confirmQueueClear = (operationId: string) => {
    if (configSaveInProgressRef.current) return;
    const request = queueClearFlowRef.current.confirm(operationId);
    if (!request) return;
    setQueueClearConfirmation(null);
    startLocalFoldersSave(request.config, request.authorization);
  };

  // Carga inicial de configurações e dispositivos
  useEffect(() => {
    let disposed = false;
    configService.getConfig()
      .then(async (cfg) => {
        if (disposed) return;
        if (cfg.first_run) {
          const devs = await configService.getAudioDevices();
          if (disposed) return;
          setDevices(devs);
        }
        setConfig(cfg);
        mainSectionPreference.restore(cfg);
      })
      .catch((error) => {
        if (!disposed) {
          logError("app.bootstrap", error);
          setManagedSavePending(formatConfigError(error).includes("MANAGED_FOLDERS_SAVE_PENDING"));
          setBootstrapCause(configBootstrapCause(error));
          setBootstrapError(true);
        }
      });
    return () => { disposed = true; };
  }, []);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;

    void listen(NOW_PLAYING_READY_EVENT, () => {
      if (disposed) return;
      nowPlayingReadyRef.current = true;
      publishCurrentNowPlayingSnapshot();
    }).then((cleanup) => {
      if (disposed) cleanup();
      else unlisten = cleanup;
    }).catch((err) => {
      if (!disposed) logError("app.now-playing-listener", err);
    });

    return () => {
      disposed = true;
      nowPlayingReadyRef.current = false;
      unlisten?.();
    };
  }, [publishCurrentNowPlayingSnapshot]);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;

    void listen(LOCAL_LIBRARY_RECONCILED_EVENT, () => {
      if (!disposed) localAlbumCatalog.requestRefresh();
    }).then((cleanup) => {
      if (disposed) cleanup();
      else unlisten = cleanup;
    }).catch((error) => {
      if (!disposed) logError("local.reconciliation-listener", error);
    });

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [sqliteMode]);

  useEffect(() => {
    nowPlayingSnapshotRef.current = {
      selectedOutputName: getRememberedAudioDeviceName(config?.alsa_device),
      route: configuredSignalRoute(config),
      health: mpdHealth,
      playback: presentationPlayback,
      sourceInfo,
      queueArtwork,
    };
    publishCurrentNowPlayingSnapshot();
  }, [config, mpdHealth, presentationPlayback, sourceInfo, queueArtwork, publishCurrentNowPlayingSnapshot]);

  // Atualiza favoritos Plex ao alternar a fonte de mídia
  useEffect(() => {
    refreshPlexFavorites();
  }, [mediaSource, refreshPlexFavorites]);

  // Fonte única de saúde e telemetria do MPD (polling encadeado, sem sobreposição).
  useEffect(() => {
    let disposed = false;
    let timer: number | undefined;

    const clearPlaybackEvidence = (health: MpdHealth) => {
      setMpdHealth(health);
      setPlaybackStatus(previous => ({
        ...previous,
        output_observation: null,
        engine_evidence: null,
        shared_dsp: null,
        audio_route: audioRouteSnapshotRef.current,
      }));
    };

    const readStatus = async () => {
      const generation = statusRequestGenerationRef.current + 1;
      statusRequestGenerationRef.current = generation;
      try {
        const snapshot = await audioService.getMpdStatusSnapshot();
        if (disposed || generation !== statusRequestGenerationRef.current) return;

        const route = snapshot.audio_route;
        if (route && Number.isSafeInteger(route.generation)
          && !acceptsAudioRouteGeneration(route.generation, audioRouteGenerationRef.current)) return;

        setStartupPlayback(snapshot.startup_playback ?? "ready");
        setStartupQueue(snapshot.startup_queue ?? "ready");
        setQueueCachePreserved(snapshot.queue_cache_notice === "preserved");
        if (!route || !Number.isSafeInteger(route.generation)) {
          audioRouteSnapshotRef.current = null;
        } else {
          audioRouteGenerationRef.current = route.generation;
          audioRouteSnapshotRef.current = route;
        }

        if (snapshot.health.state === "available" && snapshot.playback) {
          localAlbumCatalog.onMpdStatus(snapshot.playback.is_updating, snapshot.manual_check_playback === true, snapshot.manual_check_artwork === true);
          setMpdHealth(snapshot.health);
          setPlaybackStatus({ ...snapshot.playback, output_observation: snapshot.output_observation ?? null, engine_evidence: snapshot.engine_evidence ?? null, shared_dsp: snapshot.shared_dsp ?? null, audio_route: audioRouteSnapshotRef.current });
        } else if (snapshot.health.state === "available") {
          clearPlaybackEvidence({ state: "unavailable", reason: "protocol_unavailable" });
        } else {
          clearPlaybackEvidence(snapshot.health);
        }
      } catch (err) {
        if (!disposed && generation === statusRequestGenerationRef.current) {
          audioRouteSnapshotRef.current = null;
          clearPlaybackEvidence({ state: "unavailable", reason: "protocol_unavailable" });
          logError("audio.health", err);
        }
      }
    };

    const update = async () => {
      await readStatus();
      if (!disposed) timer = window.setTimeout(update, 1000);
    };
    refreshAudioStatusRef.current = readStatus;
    void update();
    return () => {
      disposed = true;
      refreshAudioStatusRef.current = null;
      statusRequestGenerationRef.current += 1;
      if (timer !== undefined) window.clearTimeout(timer);
    };
  }, []);

  const retryAudioStartup = async () => {
    if (startupRetryRef.current) return;
    startupRetryRef.current = true;
    setStartupPlayback("restoring");
    try {
      await audioService.retryAudioStartup();
    } catch (error) {
      logError("audio.health", error);
      setStartupPlayback("recovery_required");
    } finally {
      startupRetryRef.current = false;
      await refreshAudioStatusRef.current?.();
    }
  };

  const refreshAudioModeConfig = useCallback(async () => {
    const request = ++audioConfigRequestRef.current;
    const generation = configSaveGenerationRef.current;
    try {
      const confirmed = await configService.getConfig();
      if (request !== audioConfigRequestRef.current || configSaveInProgressRef.current
        || generation !== configSaveGenerationRef.current) return;
      setConfigState(previous => previous ? { ...previous, ...audioModeConfig(confirmed) } : previous);
    } catch (error) {
      logError("settings.reload", error);
    }
  }, []);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void listen(AUDIO_MODE_CHANGED, () => {
      if (disposed || audioModeBusyRef.current) return;
      void refreshAudioModeConfig();
      void refreshAudioStatusRef.current?.();
    }).then(cleanup => {
      if (disposed) cleanup();
      else unlisten = cleanup;
    }).catch(error => logError("audio.health", error));
    return () => { disposed = true; unlisten?.(); };
  }, [refreshAudioModeConfig]);

  const beginRouteSave = (audioRestartExpected: boolean): boolean => {
    if (!beginConfigSave("other")) return false;
    if (audioRestartExpected) invalidateStatusRequests();
    return true;
  };
  const handleConfigSaved = (audioRestartExpected: boolean, warning?: string) => {
    if (warning === "position_not_restored") setConfigSaveNotice({ kind: "warning", positionNotRestored: true });
    if (audioRestartExpected) invalidateStatusRequests();
    configService.getConfig().then(setConfig).catch(error => logError("settings.reload", error));
    refreshPlexFavorites();
  };

  // Direct from any operational control (Appliance shortcut, Equalizer screen): the
  // same consent + transactional Save as the Preferences cards, with no Preferences
  // and no Save click. A missing endpoint asks for a present device and then continues.
  const operationalDirectRef = useRef(false);
  const switchDirectOperationally = async () => {
    if (operationalDirectRef.current || operationalModeBusy || audioModeBusyRef.current || configSaveInProgressRef.current) return;
    operationalDirectRef.current = true;
    setAudioModeError(null);
    try {
      await switchToDirectOperationally({
        getConfig: configService.getConfig,
        getDevices: configService.getAudioDevices,
        chooseDevice: requestDirectDevice,
        rememberDevice: device => rememberAudioDeviceName(device.id, device.name),
        askConsent: requestDirectVolumeChoice,
        begin: beginRouteSave,
        save: candidate => configService.saveConfig(candidate),
        accepted: operation => configSaveMonitorRef.current?.accepted(operation),
        finished: finishConfigSave,
      }, async outcome => {
        if (outcome.status === "confirmed") { handleConfigSaved(true, outcome.warning); return; }
        if (outcome.status !== "failed") return; // cancelled/blocked: the previous mode is untouched
        const diagnostic = formatConfigError(outcome.error);
        logError("settings.save", outcome.error);
        if (outcome.stage === "save") {
          await configService.getConfig().then(setConfig).catch(error => logError("settings.reload-confirmed", error));
          alert(routeSaveFailureMessage(diagnostic, t));
        }
      });
    } finally {
      operationalDirectRef.current = false;
      void refreshAudioModeConfig();
      void refreshAudioStatusRef.current?.();
    }
  };

  const requestAudioMode = async (mode: CoordinatedAudioMode) => {
    if (mode === "direct") {
      if (showSettings) return;
      if (!coordinatedAudio && !routeRecoveryOpen) {
        if (audioModeBusy || audioModeBusyRef.current || configSaveInProgressRef.current) return;
        setAudioModeError(null);
        setSettingsInitialPage("audio");
        setShowSettings(true);
        return;
      }
      if (coordinatedAudio?.confirmed === "direct") return;
      await switchDirectOperationally();
      return;
    }
    // Shared EQ is also a recovery destination: with the engine gone the backend coordinator
    // proves the absence itself and refuses anything it cannot prove.
    if ((!coordinatedAudio && !routeRecoveryOpen) || (routeRecoveryOpen ? operationalModeBusy : audioModeBusy)
      || audioModeBusyRef.current || configSaveInProgressRef.current
      || coordinatedAudio?.confirmed === mode) return;
    audioModeBusyRef.current = true;
    setAudioModeRequest(mode);
    setAudioModeError(null);
    try {
      await equalizerService.coordinateMode(mode);
    } catch (error) {
      logError("audio.health", error);
      setAudioModeError(audioModeFailureKey(error));
    } finally {
      finishAudioModeRequest(audioModeBusyRef, () => setAudioModeRequest(null), [
        refreshAudioModeConfig,
        () => refreshAudioStatusRef.current?.(),
      ]);
    }
  };

  useAppWindowTitle(isPlaybackAvailable, playbackStatus);

  // A route change while music plays warns that it will resume (check the equipment volume).
  const playingRef = useRef(false);
  playingRef.current = playbackStatus.state === "play";
  useEffect(() => {
    setPlaybackResumeProbe(async () => ({ playing: playingRef.current,
      confirmed: await configService.getConfig().catch(() => null) }));
    return () => setPlaybackResumeProbe(null);
  }, []);

  // Atalhos de Teclado Globais
  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "k") {
        if (!config || config.first_run || e.defaultPrevented || showSettings || showAbout || document.querySelector('dialog[open], [role="dialog"], [role="alertdialog"], [data-local-tag-dialog-open]')) return;
        e.preventDefault();
        const openSearch = () => { resetAllNavigation(); mainSectionPreference.navigate("search"); window.dispatchEvent(new Event("sonante:focus-unified-search")); };
        if (nowPlayingHosting.getSnapshot().busy) return;
        if (nowPlayingHosting.getSnapshot().mode === "embedded") void nowPlayingHosting.collapse().then(openSearch).catch(error => logError("now-playing.open", error));
        else openSearch();
        return;
      }
      // EQ owns its editing keys, including SVG points and its native dialog.
      if ((e.target as Element | null)?.closest?.("[data-equalizer]")) return;
      if ((e.target as Element | null)?.closest?.("[data-source-navigation]")) return;
      if ((e.target as Element | null)?.closest?.("[data-unified-search]")) return;
      if (nowPlayingHosting.getSnapshot().mode === "embedded" && !showSettings && !showAbout) return;
      if ((showSettings || showAbout) && e.key === "Escape") e.preventDefault();
      const activeEl = document.activeElement;
      const isInput =
        activeEl?.tagName === "INPUT" ||
        activeEl?.tagName === "SELECT" ||
        activeEl?.tagName === "TEXTAREA";

      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") {
        e.preventDefault();
        if (playerTarget || centralSection === "search" || (centralSection === "plex" && plexArea === "discover")) return; // The library search field is hidden in these views.
        searchInputRef.current?.focus();
        searchInputRef.current?.select();
        return;
      }

      if (e.key === "Escape") {
        // The Local dialog owns Escape, including draft/result confirmations and Apply guards.
        if (document.querySelector("[data-local-tag-dialog-open]")) return;
        // Keep Settings mounted until its coordinated save reports a result.
        if (showSettings && configSaveInProgressRef.current) return;
        playerNavigationRequests.invalidate();
        if (showAbout) {
          setShowAbout(false);
        } else if (showSettings) {
          setShowSettings(false);
          setLocalFoldersDraft(null);
        } else if (showQueue) {
          setShowQueue(false);
        } else if (playerTarget) {
          closePlayerNavigation();
        } else if (exploreDetail) {
          closeExploreAlbum();
        } else if (discoverAlbum) {
          setDiscoverAlbum(null);
        } else if (discoverArtist) {
          closeDiscoverArtist();
        } else if (centralSection === "plex" && plexArea === "discover" && plexDiscover.getSnapshot().detail) {
          plexDiscover.back();
        } else if (searchQuery) {
          setSearchQuery("");
        } else if (activeEl instanceof HTMLElement) {
          activeEl.blur();
        }
        return;
      }

      if (activeEl instanceof HTMLElement && activeEl.closest("[data-now-playing-queue-content]")) return;
      if (isInput) return;
      // Space activates a Discover card and arrows scroll its shelf; neither is
      // a playback shortcut while keyboard focus belongs to this navigation.
      if (activeEl instanceof HTMLElement && activeEl.closest("[data-plex-discover]")) return;

      if (!playbackAvailableRef.current) return;

      const current = statusRef.current;

      if (e.code === "Space") {
        e.preventDefault();
        audioService.togglePlay().catch(error => reportShortcutFailure("player.toggle", error, logError));
      } else if (e.code === "ArrowRight") {
        e.preventDefault();
        playerNavigationRequests.invalidate();
        audioService.next().catch(error => logError("player.next", error));
      } else if (e.code === "ArrowLeft") {
        e.preventDefault();
        playerNavigationRequests.invalidate();
        audioService.previous().catch(error => logError("player.previous", error));
      } else if (e.code === "ArrowUp") {
        e.preventDefault();
        if (!current.volume.available || !current.volume.writable) return;
        const nextVol = Math.min(current.volume.value + 5, 100);
        audioService.setVolume(nextVol).catch(error => logError("player.volume", error));
      } else if (e.code === "ArrowDown") {
        e.preventDefault();
        if (!current.volume.available || !current.volume.writable) return;
        const prevVol = Math.max(current.volume.value - 5, 0);
        audioService.setVolume(prevVol).catch(error => logError("player.volume", error));
      } else if (e.key.toLowerCase() === "m") {
        e.preventDefault();
        if (e.repeat || !canToggleMute(current)) return;
        if (current.volume.backend === "direct_equipment") {
          const request = directMuteRequest(current);
          if (request) audioService.setDirectMute(request).catch(error => { logError("player.volume", error); window.alert(t("player.directControlFailed")); });
          return;
        }
        const request=sharedMuteRequest(current);
        if(request) audioService.setSharedMute(request).catch(error=>{logError("player.volume",error);window.alert(t("player.sharedMuteFailed"));});
      }
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [config, showSettings, showAbout, showQueue, searchQuery, playerTarget, exploreDetail, discoverAlbum, discoverArtist, closeDiscoverArtist, centralSection, plexArea, plexDiscover]);

  // Carregar ou Limpar Bibliotecas do Plex
  useEffect(() => {
    if (!sourceEnabled(config, "plex") || !config?.plex_token || config.plex_token.trim().length === 0) {
      mainSectionPreference.plexDiscoveryFinished(false);
      setLoadingLibraries(false);
      setLibraries([]);
      setSelectedLibrary(null);
      setAlbums([]);
      setCollections([]);
      setActiveAlbum(null);
      clearCollection();
      setActiveArtist(null);
      setFallbackPlexArtist(null);
      setSelectedPlexDecade(null);
      setSelectedPlexYear(null);
      setSelectedPlexUnknownYear(false);
      setSelectedPlexGenre(null);
      return;
    }

    let disposed = false;
    setPlexLibrariesError(false);
    setLibraries([]);
    setSelectedLibrary(null);
    setLoadingLibraries(true);
    plexService
      .getLibraries()
      .then((libs) => {
        if (disposed) return;
        mainSectionPreference.plexDiscoveryFinished(libs.length > 0);
        setPlexLibrariesIdentity(plexConnectionIdentity);
        setLibraries(libs);
        if (libs.length > 0) {
          const preferredLibrary = sqliteMode
            ? preferredSqlitePlexLibrary(libs, config?.plex_server_id)
            : libs[0] ?? null;
          setSelectedLibrary(preferredLibrary);
        } else {
          setSelectedLibrary(null);
        }
      })
      .catch((err) => {
        if (!disposed) {
          mainSectionPreference.plexDiscoveryFinished(false);
          setPlexLibrariesIdentity(plexConnectionIdentity);
          setPlexLibrariesError(true);
          logError("plex.libraries-load", err);
        }
      })
      .finally(() => {
        if (!disposed) setLoadingLibraries(false);
      });

    return () => {
      disposed = true;
    };
  }, [plexConnectionIdentity, plexDiscoveryAttempt, config?.plex_server_id, sqliteMode]);

  // Carregar o catálogo base e as coleções da biblioteca ativa uma única vez.
  useEffect(() => {
    if (!selectedLibrary || plexLibrariesIdentity !== plexConnectionIdentity) {
      setAlbums([]);
      setCollections([]);
      setHasCollections(false);
      setLoading(false);
      return;
    }
    // Discover requests its own bounded hubs; the full catalog belongs to the library browser.
    if (centralSection !== "plex" || plexArea !== "library") return;
    const generation = plexLibraryRequestGenerationRef.current + 1;
    plexLibraryRequestGenerationRef.current = generation;
    let disposed = false;

    setActiveAlbum(null);
    clearCollection();
    setActiveArtist(null);
    setFallbackPlexArtist(null);
    setSelectedPlexDecade(null);
    setSelectedPlexYear(null);
    setSelectedPlexUnknownYear(false);
    setSelectedPlexGenre(null);
    setSearchQuery("");
    setSearchResults(null);
    // Keep valid same-context inventory on failure; never display another scope.
    if (plexAlbumLoad && plexAlbumLoad.identity !== plexBrowserIdentity) setAlbums([]);
    setCollections([]);
    setHasCollections(false);
    setLoading(true);
    setPlexAlbumLoad({ identity: plexBrowserIdentity, phase: "loading" });
    void Promise.allSettled([
      plexCatalog.loadLibrary(selectedLibrary),
      plexService.getCollections(selectedLibrary.key),
    ]).then(([albumResult, collectionResult]) => {
      if (disposed || generation !== plexLibraryRequestGenerationRef.current) return;
      if (albumResult.status === "fulfilled") {
        setAlbums(albumResult.value);
        sourceReadiness.report('plex', 'ready');
        setPlexAlbumLoad({ identity: plexBrowserIdentity, phase: "ready" });
      } else {
        sourceReadiness.report('plex', 'error');
        setPlexAlbumLoad({ identity: plexBrowserIdentity, phase: "error" });
        logError("plex.albums-load", albumResult.reason);
      }
      if (collectionResult.status === "fulfilled") {
        const loadedCollections = collectionResult.value;
        setCollections(loadedCollections);
        setHasCollections(loadedCollections.length > 0);
        if (loadedCollections.length === 0) {
          setPlexViewMode((current) => current === "collections" ? "albums" : current);
        }
      } else {
        setHasCollections(false);
        setPlexViewMode((current) => current === "collections" ? "albums" : current);
        logError("plex.collections-load", collectionResult.reason);
      }
      setLoading(false);
    });

    return () => {
      disposed = true;
    };
  }, [selectedLibrary, plexLibrariesIdentity, plexConnectionIdentity, plexBrowserIdentity, plexCatalog, centralSection, plexArea]);

  const retryPlexBrowser = async () => {
    if (loadingLibraries || plexCatalogRetryRef.current === plexBrowserIdentity) return;
    if (plexLibrariesError || plexLibrariesIdentity !== plexConnectionIdentity || !selectedLibrary) {
      // Same discovery path used by Discover's existing retry button.
      setPlexDiscoveryAttempt(attempt => attempt + 1);
      return;
    }
    if (plexAlbumLoad?.identity === plexBrowserIdentity && plexAlbumLoad.phase === "loading") return;
    const identity = plexBrowserIdentity;
    const generation = ++plexLibraryRequestGenerationRef.current;
    const current = () => plexBrowserIdentityRef.current === identity && plexLibraryRequestGenerationRef.current === generation;
    plexCatalogRetryRef.current = identity;
    setPlexAlbumLoad({ identity, phase: "loading" });
    try {
      const loaded = await plexCatalog.loadLibrary(selectedLibrary, true);
      if (!current()) return;
      setAlbums(loaded);
      sourceReadiness.report('plex', 'ready');
      setPlexAlbumLoad({ identity, phase: "ready" });
    } catch (error) {
      if (!current()) return;
      sourceReadiness.report('plex', 'error');
      setPlexAlbumLoad({ identity, phase: "error" });
      logError("plex.albums-load", error);
    } finally {
      if (plexCatalogRetryRef.current === identity) plexCatalogRetryRef.current = null;
    }
  };

  // Busca Plex
  useEffect(() => {
    const q = searchQuery.trim();
    const generation = plexSearchRequestGenerationRef.current + 1;
    plexSearchRequestGenerationRef.current = generation;
    if (q.length === 0 || centralSection !== "plex" || plexArea !== "library") {
      setSearchResults(null);
      setIsSearching(false);
      return;
    }

    setIsSearching(true);
    const timer = setTimeout(() => {
      plexService
        .search(q, selectedLibrary?.key)
        .then((res) => {
          if (generation === plexSearchRequestGenerationRef.current) setSearchResults(res);
        })
        .catch((error) => {
          if (generation === plexSearchRequestGenerationRef.current) logError("plex.search", error);
        })
        .finally(() => {
          if (generation === plexSearchRequestGenerationRef.current) setIsSearching(false);
        });
    }, 300);

    return () => {
      clearTimeout(timer);
      if (generation === plexSearchRequestGenerationRef.current) {
        plexSearchRequestGenerationRef.current += 1;
      }
    };
  }, [searchQuery, selectedLibrary, centralSection, plexArea]);

  const handleSelectCollection = async (col: PlexCollection) => {
    if(!collectionAlive.current||collectionContextRef.current!==collectionContext)return;
    const generation=++collectionGeneration.current,context=collectionContext;
    const current=()=>collectionAlive.current&&generation===collectionGeneration.current&&collectionContextRef.current===context;
    setActiveCollection(col);setCollectionAlbums([]);setLoadingCollection(true);
    try {
      const items=await getCachedCollectionAlbums(col.server_id,col.rating_key,true);
      if(current())setCollectionAlbums(items);
    } catch(err) {if(current())logError("plex.collection-albums",err);}
    finally {if(current())setLoadingCollection(false);}
  };

  const appPlayback = usePlaybackAttempt(JSON.stringify([centralSection, mediaSource, selectedLibrary?.key, searchQuery, plexArea, activeAlbum?.rating_key, showSettings, showAbout, !!playerTarget]));
  const queueSearchContext = useMemo(() => ({}), [plexConnectionIdentity, centralSection, selectedLibrary?.key, searchQuery, searchResults, showSettings, showAbout, nowPlayingEmbedded, isPlaybackAvailable]);
  const searchQueueActions = useQueueInsertion(queueSearchContext, isPlaybackAvailable && centralSection === "plex" && !showSettings && !showAbout && !nowPlayingEmbedded && !playerTarget);
  const searchQueueRequest = (track: PlexTrack) => ({ track: plexQueueTrack(track), album: track.album_rating_key
    ? async () => (await plexService.getAlbumTracks(track.album_rating_key!)).map(item => plexQueueTrack(item)) : undefined });
  const handlePlayQuick = useCallback(async (e: React.MouseEvent, album: PlexAlbum) => {
    e.stopPropagation();
    if (!playbackAvailableRef.current) return;
    await appPlayback.run(intent => playPlexAlbum(album, plexService.getAlbumTracks, async (tracks,index,request) => { await audioService.playTracks(tracks,index,request); }, () => playbackAvailableRef.current, intent));
  }, [appPlayback]);

  const handleTogglePlexCardFav = useCallback(async (e: React.MouseEvent, album: PlexAlbum) => {
    e.stopPropagation();
    const albumKey = String(album.rating_key || "");
    if (!albumKey) return;

    const favItem: FavoriteAlbum = {
      id: albumKey,
      source: "plex",
      title: album.title,
      artist: album.artist,
      year: album.year != null ? String(album.year) : undefined,
      thumb: null,
      plex_image: album.thumb || null,
      path_or_key: albumKey,
      exists: true,
    };

    try {
      const added = await favoritesService.toggleFavorite(favItem);
      if (plexConnectionIdentityRef.current !== plexConnectionIdentity) return;
      plexFavoriteLoader.setIdentity(plexConnectionIdentity);
      plexFavoriteLoader.invalidate();
      setPlexFavoriteSnapshot((previous) => {
        const next = new Set(previous.identity === plexConnectionIdentity ? previous.ids : []);
        if (added) next.add(albumKey);
        else next.delete(albumKey);
        return { identity: plexConnectionIdentity, ids: next };
      });
    } catch (err) {
      logError("plex.favorite-toggle", err);
    }
  }, [plexConnectionIdentity, plexFavoriteLoader]);

  const handleSelectArtist = useCallback((artist: SelectedArtist) => {
    const normalizedArtistKey = artist.rating_key.trim();
    if (!normalizedArtistKey) return;
    setFallbackPlexArtist(null);
    setActiveArtist({ ...artist, rating_key: normalizedArtistKey });
  }, []);

  const handlePlexModeChange = (mode: "albums" | "artists" | "years" | "genres" | "collections") => {
    setPlexViewMode(mode);
    setActiveAlbum(null);
    setActiveArtist(null);
    clearCollection();
    setFallbackPlexArtist(null);
    setSelectedPlexDecade(null);
    setSelectedPlexYear(null);
    setSelectedPlexUnknownYear(false);
    setSelectedPlexGenre(null);
  };

  const resetAllNavigation = () => {
    playerNavigationRequests.invalidate();
    setPlayerNavigation(null);
    setPlayerNavigationError(false);
    setExploreDetail(null);
    setDiscoverPages([]);
    plexDiscover.cancelArtist();
    setLocalSelectedArtist(null);
    setActiveAlbum(null);
    clearCollection();
    setActiveArtist(null);
    setFallbackPlexArtist(null);
    setSelectedPlexDecade(null);
    setSelectedPlexYear(null);
    setSelectedPlexUnknownYear(false);
    setSelectedPlexGenre(null);
    setSearchQuery("");
    setSearchResults(null);
  };

  useEffect(() => {
    if (!config) return;
    const fallback = initialMediaSource(config) ?? 'radio';
    if (mediaSource === "collections" && !sqliteMode) { resetAllNavigation(); mainSectionPreference.navigate(fallback); }
    if (playerReturnSection === "collections" && !sqliteMode) setPlayerNavigation(previous => previous ? { ...previous, returnSection: fallback } : null);
  }, [config, mediaSource, playerReturnSection, sqliteMode]);

  const editionNavigation = useRef<(anchor: EditionAnchor) => void>(() => {});
  editionNavigation.current = anchor => {
    if (!config || config.first_run || showSettings || showAbout) return;
    resetAllNavigation(); setEditionAnchor(anchor); mainSectionPreference.navigate("editions");
  };
  useEffect(() => subscribeAlbumEditions(anchor => editionNavigation.current(anchor)), []);

  const navigateLocalSubview = (view: LocalSubview) => {
    if (playerTarget?.kind === "local") {
      changePlayerLocalSubview(view);
      return;
    }
    setLocalSubview(view);
    if (!playerTarget && mediaSource === "local") {
      return;
    }
    resetAllNavigation();
    mainSectionPreference.navigate("local");
  };

  const handlePlexLibraryChange = (libraryKey: string) => {
    const library = libraries.find((item) => item.key === libraryKey);
    if (!library || library.key === selectedLibrary?.key) return;
    plexLibraryRequestGenerationRef.current += 1;
    plexSearchRequestGenerationRef.current += 1;
    setAlbums([]);
    setCollections([]);
    setHasCollections(false);
    setLoading(true);
    setActiveAlbum(null);
    clearCollection();
    setActiveArtist(null);
    setFallbackPlexArtist(null);
    setSelectedPlexDecade(null);
    setSelectedPlexYear(null);
    setSelectedPlexUnknownYear(false);
    setSelectedPlexGenre(null);
    setSearchQuery("");
    setSearchResults(null);
    setSelectedLibrary(library);
    if (sqliteMode) saveSqlitePlexLibraryPreference(config?.plex_server_id, library.key);
  };

  const configureSource = (source: 'local' | 'plex' | 'navidrome') => {
    if (configSaveInProgressRef.current) return;
    setSettingsInitialPage(source); setShowSettings(true);
  };
  const isPlexConnected = Boolean(sourceEnabled(config, "plex") && config?.plex_token && config.plex_token.trim().length > 0);
  const localExploreConfigured = Boolean(sourceEnabled(config, "local")
    && (sqliteMode ? config : config?.local_folders.length));
  const exploreSources = config ? configuredExploreSources(config,navidromeConfiguration.configured) : [];
  const isExploreSection = centralSection === "explore" || centralSection === "plex" && plexArea === "discover" || centralSection === "navidrome" && navidromeArea === "explore";
  const showExploreTabs = isExploreSection && exploreSources.length > 1;
  const activeExploreSource: ExploreSource = centralSection === "explore" ? "local" : centralSection === "navidrome" ? "navidrome" : "plex";
  const navigateExplore = (preferred: ExploreSource = exploreSource) => {
    const source = exploreSourceFor(exploreSources, preferred);
    resetAllNavigation();
    setExploreSource(source);
    setPlexArea(source === "plex" ? "discover" : "library");
    setNavidromeArea(source === "navidrome" ? "explore" : "library");
    mainSectionPreference.navigate(source === "plex" ? "plex" : source === "navidrome" ? "navidrome" : "explore");
  };
  const applianceExploreNavigation = interfaceMode === "appliance" && isExploreSection ? {
    sourceNavigation: showExploreTabs
      ? <ExploreSourceTabs source={activeExploreSource} sources={exploreSources} onChange={navigateExplore} compact />
      : undefined,
    onPrepareSession: () => { resetAllNavigation(); mainSectionPreference.navigate("sessions"); },
  } : undefined;
  const { state: localExploreState, activity: exploreLoadingActivity } = localExplorePresentation({
    configured: localExploreConfigured, starting: sqliteMode ? false : mpdHealth.state === "starting", available: sqliteMode || isPlaybackAvailable,
    updating: playbackStatus.is_updating, catalog: localCatalog,
    savePhase: configSavePhase === "local" ? localSavePhase : null,
    saveStatusUncertain: Boolean(configSaveNotice?.uncertain || configSaveNotice?.statusUnavailable),
  });
  const exploreSourceOptions = useMemo(() => localLibrarySourceOptions(localCatalog.albums), [localCatalog.albums]);
  const activeExploreSourceId = validLocalLibrarySourceSelection(exploreSourceId, exploreSourceOptions);
  const exploreAlbums = useMemo(() => filterLocalAlbumsByScope(localCatalog.albums, activeExploreSourceId, ""), [localCatalog.albums, activeExploreSourceId]);
  useLayoutEffect(() => {
    setExploreDetail(null); exploreDetailReturnRef.current = null;
  }, [activeExploreSourceId]);
  useEffect(() => { if (exploreSourceId !== activeExploreSourceId && localCatalog.loaded) setExploreSourceId(activeExploreSourceId); }, [exploreSourceId, activeExploreSourceId, localCatalog.loaded]);
  const exploreContext: ExploreContext = {
    local: { albums: exploreAlbums, state: localExploreState === "ready" && !exploreAlbums.length ? "empty" : localExploreState, sourceId: activeExploreSourceId },
  };
  const exploreLive = useRef({ context: exploreContext, visible: false });
  exploreLive.current = { context: exploreContext, visible: centralSection === "explore" && !playerTarget && !exploreDetail && !showSettings && !showAbout };
  const exploreEntryCurrent = (entry: ExploreEntry) => {
    const current = exploreLive.current.context;
    return exploreEntryIsCurrent(current, entry);
  };
  const explorePlayback = useMemo(() => createLocalAlbumPlayback(
    audioService.getLocalAlbumTracks,
    album => sqliteMode ? Promise.resolve(localAlbumThumbnails.get(album)) : localArtworkResolver.resolveLocalOnly(album),
    async (tracks,index,intent) => { await audioService.playTracks(tracks,index,intent); },
  ), [sqliteMode]);
  useLayoutEffect(() => () => explorePlayback.cancel(), [explorePlayback, exploreAlbums, activeExploreSourceId,
    centralSection, playerTarget, exploreDetail, showSettings, showAbout, isPlaybackAvailable, playbackStatus.is_updating,
    localCatalog.albums, localCatalog.loaded, localCatalog.loading, localCatalog.saveBlocked, localCatalog.mpdBusy, localCatalog.error]);
  const playExploreAlbum = (entry: ExploreEntry, current: () => boolean) => {
    const version = localAlbumCatalog.getSnapshot().albums;
    const scope = exploreLive.current.context.local.albums;
    const saveGeneration = configSaveGenerationRef.current;
    return explorePlayback.play(entry.album, () => {
      const catalog = localAlbumCatalog.getSnapshot();
      return playbackAvailableRef.current && !configSaveInProgressRef.current && configSaveGenerationRef.current === saveGeneration
        && exploreLive.current.visible && current() && exploreEntryCurrent(entry)
        && exploreLive.current.context.local.albums === scope && catalog.albums === version && catalog.albums.includes(entry.album)
        && catalog.loaded && !catalog.loading && !catalog.saveBlocked && !catalog.mpdBusy && !catalog.error;
    });
  };
  const openExploreAlbum = (entry: ExploreEntry) => {
    if (!exploreLive.current.visible || !exploreEntryCurrent(entry)) return;
    exploreDetailReturnRef.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    setExploreLocalSubview("browser");
    setExploreDetail(entry);
  };
  const closeExploreAlbum = () => {
    if (document.querySelector("[data-local-tag-dialog-open]")) return;
    setExploreDetail(null);
    requestAnimationFrame(() => exploreDetailReturnRef.current?.focus({ preventScroll: true }));
  };

  const plexLibraryOptions = useMemo(() => libraries.length > 0
    ? libraries.map((library) => ({ value: library.key, label: library.title }))
    : [{
        value: "",
        label: t(loadingLibraries ? "sidebar.loadingLibraries" : "sidebar.noLibraries"),
      }], [libraries, loadingLibraries, t]);
  const plexAlbumSortOptions = useMemo(() => [
    { value: "added_recent", label: t("plex.sortAddedRecent") },
    { value: "album_asc", label: t("plex.sortAlbumAsc") },
    { value: "album_desc", label: t("plex.sortAlbumDesc") },
    { value: "artist_asc", label: t("plex.sortArtistAsc") },
    { value: "artist_desc", label: t("plex.sortArtistDesc") },
    { value: "year_desc", label: t("plex.sortYearNewest") },
    { value: "year_asc", label: t("plex.sortYearOldest") },
  ], [t]);
  const plexArtistSortOptions = useMemo(() => [
    { value: "artist_asc", label: t("plex.sortArtistAsc") },
    { value: "artist_desc", label: t("plex.sortArtistDesc") },
  ], [t]);
  const plexGenreOptions = useMemo(() => deriveAlbumGenres(albums), [albums]);
  const activePlexGenre = plexViewMode === "genres" ? validAlbumGenre(selectedPlexGenre, plexGenreOptions) : null;
  const selectedPlexGenreSummary = plexGenreOptions.find(genre => genre.value === activePlexGenre);
  const selectedPlexGenreAlbums = useMemo(() => activePlexGenre === null ? [] : sortPlexAlbums(filterAlbumsByGenre(albums, activePlexGenre), plexSortMode),
    [albums, activePlexGenre, plexSortMode]);
  useEffect(() => { if (selectedPlexGenre !== activePlexGenre) setSelectedPlexGenre(activePlexGenre); }, [selectedPlexGenre, activePlexGenre]);
  const sortedPlexAlbums = useMemo(
    () => sortPlexAlbums(albums, plexSortMode),
    [albums, plexSortMode],
  );
  const plexAlbumBucketIndices = useMemo(
    () => plexAlbumBucketFirstIndices(sortedPlexAlbums, plexSortMode),
    [plexSortMode, sortedPlexAlbums],
  );
  const plexArtists = useMemo(() => derivePlexArtists(albums), [albums]);
  const sortedPlexArtists = useMemo(
    () => sortPlexArtists(plexArtists, plexArtistSortMode),
    [plexArtistSortMode, plexArtists],
  );
  const plexArtistBucketIndices = useMemo(
    () => plexArtistBucketFirstIndices(sortedPlexArtists),
    [sortedPlexArtists],
  );
  const fallbackPlexArtistAlbums = useMemo(
    () => fallbackPlexArtist
      ? sortPlexAlbums(albumsForPlexArtist(albums, fallbackPlexArtist), "album_asc")
      : [],
    [albums, fallbackPlexArtist],
  );
  const plexYearNavigation = useMemo(() => derivePlexYearNavigation(albums), [albums]);
  const selectedPlexYearAlbums = useMemo(
    () => selectedPlexUnknownYear
      ? plexAlbumsWithoutYear(albums)
      : selectedPlexYear === null
        ? []
        : plexAlbumsForYear(albums, selectedPlexYear),
    [albums, selectedPlexUnknownYear, selectedPlexYear],
  );
  const selectedPlexDecadeSummary = selectedPlexDecade === null
    ? undefined
    : plexYearNavigation.decades.find((item) => item.decade === selectedPlexDecade);
  const plexLoadState = plexBrowserLoadState({
    loadingLibraries, librariesError: plexLibrariesError, librariesIdentity: plexLibrariesIdentity,
    connectionIdentity: plexConnectionIdentity, selectedLibrary, browserIdentity: plexBrowserIdentity, albumLoad: plexAlbumLoad,
  });
  const plexLoadBlocksContent = !!plexLoadState && (!selectedLibrary || (!albums.length && !searchQuery.trim()));
  const plexCountsReady = plexAlbumLoad?.identity === plexBrowserIdentity && plexAlbumLoad.phase === "ready";
  const plexCounts = {
    albums: albums.length, artists: plexArtists.length, genres: plexGenreOptions.length, collections: collections.length,
    years: plexYearNavigation.decades.reduce((n, decade) => n + decade.years.length, 0) + Number(plexYearNavigation.unknownCount > 0),
  };
  const hasPlexSubview = Boolean(
    activeCollection
    || fallbackPlexArtist
    || selectedPlexDecade !== null
    || selectedPlexYear !== null
    || selectedPlexUnknownYear
    || activePlexGenre !== null,
  );
  const plexHeaderCount = searchQuery.trim().length > 0 ? null
    : activeCollection ? t("plex.albumsCount", { count: collectionAlbums.length })
      : fallbackPlexArtist ? t("plex.albumsCount", { count: fallbackPlexArtistAlbums.length })
        : activePlexGenre !== null ? t("plex.albumsCount", { count: selectedPlexGenreAlbums.length })
          : selectedPlexUnknownYear || selectedPlexYear !== null ? t("plex.albumsCount", { count: selectedPlexYearAlbums.length })
            : selectedPlexDecadeSummary ? t("plex.albumsCount", { count: selectedPlexDecadeSummary.albumCount })
              : plexViewMode === "collections" ? t("plex.collectionsCount", { count: collections.length })
                : plexViewMode === "artists" ? t("plex.artistsCount", { count: plexArtists.length })
                  : t("plex.albumsCount", { count: albums.length });
  const showPlexSourceHeader = !hasPlexSubview && searchQuery.trim().length === 0;
  const visibleSearchAlbums = useMemo(() => filterAlbumsByGenre(searchResults?.albums ?? [],
    activePlexGenre), [searchResults, activePlexGenre]);
  const showPlexAlbumIndex = searchQuery.trim().length === 0
    && plexViewMode === "albums"
    && isTextPlexAlbumSort(plexSortMode);
  const showPlexArtistIndex = !hasPlexSubview
    && searchQuery.trim().length === 0
    && plexViewMode === "artists";
  const isApplianceLibraryRoot = interfaceMode === "appliance" && centralSection === "plex"
    && !activeAlbum && !activeArtist && !hasPlexSubview;
  const appliancePlexCategoryOptions: { mode: typeof plexViewMode; label: string; count: number }[] = [
    { mode: "albums", label: t("plex.tabAlbums"), count: plexCounts.albums },
    { mode: "artists", label: t("plex.tabArtists"), count: plexCounts.artists },
    { mode: "genres", label: t("common.genresLabel"), count: plexCounts.genres },
    { mode: "years", label: t("plex.tabYears"), count: plexCounts.years },
    ...(hasCollections ? [{ mode: "collections" as const, label: t("plex.tabCollections"), count: plexCounts.collections }] : []),
  ];
  const appliancePlexCategories = !hasPlexSubview && !searchQuery.trim() ? appliancePlexCategoryOptions.map(option =>
    <button key={option.mode} type="button" aria-pressed={plexViewMode === option.mode}
      onClick={() => handlePlexModeChange(option.mode)} className="appliance-library-category">
      <span>{option.label}{plexCountsReady && <span className="ml-1 tabular-nums opacity-70">{option.count}</span>}</span>
    </button>) : null;
  const appliancePlexSort = !searchQuery.trim() && plexViewMode === "albums"
    ? <ToolbarSelect value={plexSortMode} options={plexAlbumSortOptions} onChange={value => setPlexSortMode(value as PlexAlbumSortMode)} label={t("plex.sortLabel")} />
    : !searchQuery.trim() && plexViewMode === "artists"
      ? <ToolbarSelect value={plexArtistSortMode} options={plexArtistSortOptions} onChange={value => setPlexArtistSortMode(value as PlexArtistSortMode)} label={t("plex.sortLabel")} />
      : null;
  const appliancePlexLibrarySelection = <div className="appliance-library-selection">
    <span className="appliance-library-selection-label">{t("plex.libraryLabel")}</span>
    <ToolbarSelect value={selectedLibrary?.key ?? ""} options={plexLibraryOptions} onChange={handlePlexLibraryChange}
      label={t("plex.libraryLabel")} disabled={loadingLibraries || libraries.length === 0} className="appliance-library-selection-select" />
  </div>;
  const appliancePlexFilters = <>
    <div className="relative min-w-56 flex-1">
      <Search size={16} className="absolute left-3 top-4 text-[color:var(--theme-fg-muted,#888)]" />
      <input ref={searchInputRef} type="text" value={searchQuery} onChange={event => setSearchQuery(event.target.value)}
        placeholder={t("plex.searchPlaceholder")} aria-label={t("plex.searchPlaceholder")}
        className="min-h-12 w-full rounded-lg border border-[color:var(--theme-border-soft,#2B2B2B)] bg-[var(--theme-surface-panel,#1A1A1A)] pl-10 pr-9 text-sm text-[color:var(--theme-fg-primary,#fff)] placeholder-[color:var(--theme-fg-muted,#888)] outline-none focus:border-[color:var(--theme-border-accent,#E5A00D)]" />
      {searchQuery && <button type="button" aria-label={t("unifiedSearch.clear")} onClick={() => setSearchQuery("")}
        className="absolute right-2 top-1 min-h-10 min-w-10 text-[color:var(--theme-fg-muted,#888)] hover:text-white"><X size={16} /></button>}
    </div>
    {(plexViewMode === "albums" || searchQuery.trim()) && <div className="appliance-library-filter-view-controls"><AlbumViewControls value={plexAlbumPresentation} onChange={changePlexAlbumPresentation} /></div>}
  </>;

  const handlePlexContextBack = () => {
    if (activeCollection) {
      clearCollection();
    } else if (fallbackPlexArtist) {
      setFallbackPlexArtist(null);
    } else if (activePlexGenre !== null) {
      setSelectedPlexGenre(null);
    } else if (selectedPlexUnknownYear) {
      setSelectedPlexUnknownYear(false);
    } else if (selectedPlexYear !== null) {
      setSelectedPlexYear(null);
    } else if (selectedPlexDecade !== null) {
      setSelectedPlexDecade(null);
    }
  };

  const awaitingAudioStartup = awaitingAudioStartupScreen({
    bootstrapError, firstRun: config?.first_run, retrying: startupRetryRef.current,
    health: mpdHealth.state, settled: audioStartupLatched,
  });
  if (!config || mediaSource === null || awaitingAudioStartup) {
    return (
      <main className="h-screen w-screen overflow-y-auto flex items-start justify-center py-12 bg-[var(--theme-surface-base,#121212)] text-[color:var(--theme-fg-primary,#E0E0E0)]">
        <div className="max-w-xl px-6 text-center">
          <h1 className="text-xl font-black tracking-wider text-[color:var(--theme-fg-accent,#E5A00D)]">SONANTE</h1>
          <p className="mt-3 text-sm text-[color:var(--theme-fg-muted,#888888)]">
            {t(managedSavePending ? "app.managedSavePending" : bootstrapError ? "app.bootstrapError" : "wizard.starting")}
          </p>
          {bootstrapError && bootstrapCause && <p role="status" className="mt-2 text-sm">{t(bootstrapCause === "invalid" ? "app.bootstrapCauseInvalid" : "app.bootstrapCauseUnreadable")}</p>}
          {bootstrapError && <LibraryRecoveryPanel />}
          {bootstrapError && <div className="mt-5 text-left"><LocalDiagnostics /></div>}
        </div>
      </main>
    );
  }

  if (config && config.first_run) {
    return (
      <>
        <WelcomeWizard
          initialConfig={config}
          devices={devices}
          onFinish={(newConfig) => {
            setConfig(newConfig);
            mainSectionPreference.finishSetup(newConfig);
            if (sqliteMode && sourceEnabled(newConfig, "local") && newConfig.local_folders.length > 0) {
              const firstFolder = newConfig.local_folders[0].split(/[\\/]/).filter(Boolean).pop();
              setInitialSqliteIndex({
                sequence: 0,
                roots: [{
                  operationId: "initial-local-pending",
                  sourceName: firstFolder || t("sqliteLibrary.title"),
                  status: "pending",
                }],
              });
            }
          }}
        />
        <DirectVolumeChoiceDialog />
        <DirectDeviceDialog />
      </>
    );
  }

  const openApplianceLibrary = () => {
    setAppliancePage("library");
    const previousRecentAlbum = applianceLocalAlbumId !== null;
    setApplianceLocalAlbumId(null);
    const navigation = applianceLibraryNavigationFor(mediaSource,
      mediaSource === "plex" ? plexArea : mediaSource === "navidrome" ? navidromeArea : null,
      applianceLibrarySources);
    if (navigation.source === "local") {
      if (navigation.resetNavigation) {
        resetAllNavigation();
        mainSectionPreference.navigate("local");
      }
      if (!navigation.resetNavigation && previousRecentAlbum) setApplianceLocalNavigationRevision(value => value + 1);
      setLocalSubview("browser");
      return;
    }
    if (navigation.source === "plex") {
      if (navigation.resetNavigation) {
        resetAllNavigation();
        mainSectionPreference.navigate("plex");
      }
      setPlexArea("library");
      return;
    }
    if (navigation.source === "navidrome") {
      if (navigation.resetNavigation) {
        resetAllNavigation();
        mainSectionPreference.navigate("navidrome");
      }
      setNavidromeArea("library");
      return;
    }
    resetAllNavigation();
    mainSectionPreference.navigate("radio");
  };
  const openApplianceExplore = () => {
    setAppliancePage("explore");
    setApplianceLocalAlbumId(null);
    navigateExplore();
  };
  const openApplianceSource = (source: MusicSource) => {
    setAppliancePage("library");
    setApplianceLocalAlbumId(null);
    resetAllNavigation();
    if (source === "local") {
      setApplianceLocalNavigationRevision(value => value + 1);
      setLocalSubview("browser");
      mainSectionPreference.navigate("local");
    } else if (source === "plex") {
      setPlexArea("library");
      mainSectionPreference.navigate("plex");
    } else {
      setNavidromeArea("library");
      mainSectionPreference.navigate("navidrome");
    }
  };
  const applianceHasMusicSource = sourceEnabled(config, "local") || sourceEnabled(config, "plex") || sourceEnabled(config, "navidrome");
  const availableApplianceShortcuts: ApplianceShortcutId[] = [
    "direct", "equalizer", "favorites", "playlists", "radio", "history", "audio-output", "remote", "settings", "player",
    ...(sourceEnabled(config, "local") ? ["library-refresh"] as const : []),
    ...(applianceHasMusicSource ? ["sources", "albums", "explore"] as const : []),
    ...(sourceEnabled(config, "local") || sourceEnabled(config, "plex") ? ["artists", "genres", "decades"] as const : []),
    "sessions", "compare",
  ];
  const openApplianceEqualizer = () => {
    eqReturnSectionRef.current = centralSection && centralSection !== "equalizer" && centralSection !== "autoeq" ? centralSection : "local";
    resetAllNavigation();
    mainSectionPreference.navigate("equalizer");
    setAppliancePage("equalizer");
  };
  const openApplianceLocalView = (mode: LocalBrowserViewMode) => {
    setAppliancePage("library");
    setApplianceLocalAlbumId(null);
    setApplianceLocalViewMode(mode);
    setLocalSubview("browser");
    resetAllNavigation();
    setApplianceLocalNavigationRevision(value => value + 1);
    mainSectionPreference.navigate("local");
  };
  const handleApplianceShortcut = (shortcut: ApplianceShortcutId) => {
    if (shortcut === "direct" || shortcut === "equalizer") {
      if (routeRecoveryOpen) {
        void requestAudioMode(shortcut);
      } else if (!coordinatedAudio) {
        if (!configSaveInProgressRef.current) { setSettingsInitialPage("audio"); setShowSettings(true); }
      } else if (shortcut === "direct") {
        if (coordinatedAudio.confirmed !== "direct") void requestAudioMode("direct");
      } else if (coordinatedAudio.confirmed === "equalizer") openApplianceEqualizer();
      else void requestAudioMode("equalizer");
      return;
    }
    if (shortcut === "library-refresh") {
      setAppliancePage("library");
      resetAllNavigation();
      mainSectionPreference.navigate("local");
      void (async () => {
        for (const source of sqliteSources) await verifySqliteSource("sqlite-" + source.id);
      })().catch(error => logError("sqlite-library.shortcut-refresh", error));
      return;
    }
    if (shortcut === "audio-output" || shortcut === "remote" || shortcut === "settings") {
      if (configSaveInProgressRef.current) return;
      setSettingsInitialPage(shortcut === "audio-output" ? "audio" : shortcut === "remote" ? "network" : "interface");
      setShowSettings(true);
      return;
    }
    if (shortcut === "player") { setAppliancePage("player"); return; }
    if (shortcut === "sources") {
      const source: MusicSource | null = sourceEnabled(config, "local") ? "local"
        : sourceEnabled(config, "plex") ? "plex" : sourceEnabled(config, "navidrome") ? "navidrome" : null;
      if (source) openApplianceSource(source);
      return;
    }
    if (shortcut === "explore") { openApplianceExplore(); return; }
    if (shortcut === "albums" || shortcut === "artists" || shortcut === "genres" || shortcut === "decades") {
      const mode: LocalBrowserViewMode = shortcut === "decades" ? "years" : shortcut;
      if (sourceEnabled(config, "local")) openApplianceLocalView(mode);
      else if (sourceEnabled(config, "plex")) {
        setAppliancePage("library");
        resetAllNavigation();
        setPlexArea("library");
        handlePlexModeChange(shortcut === "decades" ? "years" : shortcut);
        mainSectionPreference.navigate("plex");
      } else if (shortcut === "albums" && sourceEnabled(config, "navidrome")) openApplianceSource("navidrome");
      return;
    }
    const destination: Partial<Record<ApplianceShortcutId, MainSection>> = {
      favorites: "favorites", playlists: "playlists", radio: "radio", history: "history", sessions: "sessions", compare: "editions",
    };
    const section = destination[shortcut];
    if (section) {
      setAppliancePage("library");
      resetAllNavigation();
      if (shortcut === "compare") setEditionAnchor(null);
      mainSectionPreference.navigate(section);
    }
  };
  const applianceLibrarySource = centralSection === "local" || centralSection === "plex" || centralSection === "navidrome"
    ? centralSection : null;
  const applianceLibrarySources = (["local", "plex", "navidrome"] as const).filter(source => sourceEnabled(config, source));
  const applianceLibrarySourceNavigation = interfaceMode === "appliance" && applianceLibrarySource
    ? <LibrarySourceTabs source={applianceLibrarySource} onChange={openApplianceSource} idPrefix="appliance-library-source"
        label={t("appliance.library")} sources={applianceLibrarySources}
        labels={{ local: t("sources.names.local"), plex: t("sources.names.plex"), navidrome: t("navidrome.title") }} compact />
    : undefined;
  const openApplianceRecentAlbum = (album: LocalAlbum) => {
    setAppliancePage("library");
    setLocalSubview("browser");
    setApplianceLocalNavigationRevision(value => value + 1);
    setApplianceLocalAlbumId(album.id);
    resetAllNavigation();
    mainSectionPreference.navigate("local");
  };
  const openApplianceHeardRemoteAlbum = (heard: HeardAlbum) => {
    if (heard.kind === "local") return openApplianceRecentAlbum(heard.album);
    if (heard.kind === "plex" && (!heard.album.server_id || !heard.album.rating_key
      || config.plex_server_id !== heard.album.server_id)) return;
    setAppliancePage("library");
    setApplianceLocalAlbumId(null);
    resetAllNavigation();
    let target: PlayerNavigationTarget;
    if (heard.kind === "plex") {
      setPlexArea("library");
      mainSectionPreference.navigate("plex");
      target = { kind: "plex", view: "album", album: heard.album,
        artist: { rating_key: heard.album.artist_rating_key ?? "", name: heard.album.artist,
          server_id: heard.album.server_id, library_id: heard.album.library_id } };
    } else {
      setNavidromeArea("library");
      mainSectionPreference.navigate("navidrome");
      target = { kind: "navidrome", view: "album", accountId: heard.accountId, albumId: heard.album.id, artistId: null };
    }
    setPlayerNavigation(previous => visitPlayerTarget(previous, target, heard.kind));
  };
  const openApplianceSearch = () => {
    setAppliancePage("search");
    setApplianceLocalAlbumId(null);
    resetAllNavigation();
    mainSectionPreference.navigate("search");
    window.dispatchEvent(new Event("sonante:focus-unified-search"));
  };
  const handleAppliancePageChange = (page: AppliancePage) => {
    if (page === "library") openApplianceLibrary();
    else if (page === "explore") openApplianceExplore();
    else {
      setAppliancePage(page);
      if (page === "home" || page === "player") setApplianceLocalAlbumId(null);
    }
  };

  const localBrowserCatalogContext: LocalBrowserCatalogContext = {
    sqliteBacked: sqliteMode,
    sqliteTagEditorEarlyAccessEnabled: sqliteMode,
    sqliteIndexing,
    sqliteProgress,
    sqliteSources,
    sqliteSourcesLoaded,
    sqliteActivityHidden: hiddenSqliteActivityId === sqliteProgress?.operationId,
    onSqliteActivityDismiss: operationId => sqliteActivityVisibilityRef.current?.dismiss(operationId),
    onSqliteRetryInitialIndex: initialIndexFailed ? retryInitialIndex : undefined,
    sqliteInitialIndexRunning: initialIndexRunning,
    sqliteInitialIndexNeedsSelection: initialIndexNeedsSelection,
    onSqliteAddFolder: addSqliteFolder,
    legacySqliteSourcesPending,
    onImportLegacySqliteSources: importLegacySqliteSources,
    onSqliteVerifySource: verifySqliteSource,
    onSqliteReindexSource: reindexSqliteSource,
  };

  return (
    <PersonalCollectionSelectionProvider enabled={sqliteMode} onViewCollection={id => { resetAllNavigation(); setCollectionToOpen(id); mainSectionPreference.navigate("collections"); }}><div className="h-screen w-screen flex flex-col bg-[var(--theme-surface-base,#121212)] text-[color:var(--theme-fg-primary,#E0E0E0)] overflow-hidden select-none"
      onClickCapture={() => playerNavigationRequests.invalidate()}
      onChangeCapture={() => playerNavigationRequests.invalidate()}>
      <div className="min-h-0 flex-1 flex overflow-hidden" data-interface-mode={interfaceMode}>
        {/* Barra Lateral */}
        <aside data-sonante-sidebar hidden={interfaceMode === "appliance"} style={interfaceMode === "appliance" ? { display: "none" } : undefined} inert={hosting.busy || interfaceMode === "appliance" ? true : undefined} onClickCapture={() => { if (nowPlayingEmbedded && !hosting.busy) void nowPlayingHosting.collapse(); }} className="flex min-h-0 w-56 shrink-0 flex-col overflow-hidden border-r border-[color:var(--theme-border-soft,#262626)] bg-[var(--theme-surface-panel,#181818)] p-3">
          <div className="mb-4 flex shrink-0 items-center gap-2.5 px-3 py-3">
            <Sparkles className="shrink-0 text-[color:var(--theme-fg-accent,#E5A00D)]" size={21} />
            <h1 className="truncate text-base font-black tracking-[0.14em] text-[color:var(--theme-fg-accent,#E5A00D)]">SONANTE</h1>
          </div>
          <div className="min-h-0 flex-1 space-y-4 overflow-y-auto pb-3">
            <section aria-labelledby="sidebar-music-group">
              <h2 id="sidebar-music-group" className="mb-2 px-3 text-[10px] font-bold uppercase tracking-[0.16em] text-[color:var(--theme-fg-muted,#5F5F5F)]">
                {t("sidebar.musicGroup")}
              </h2>
              <nav aria-label={t("sidebar.musicGroup")} className="space-y-1">
                <SidebarNavItem diagnosticAction="search" icon={Search} label={t("unifiedSearch.menu")} trailing={<kbd className="text-[10px] opacity-60">{t("unifiedSearch.shortcut")}</kbd>}
                  active={mediaSource === "search"} onClick={() => { resetAllNavigation(); mainSectionPreference.navigate("search"); }} />
                {exploreSources.length > 0 && <SidebarNavItem diagnosticAction="explore" icon={Compass} label={t("explore.title")}
                  active={!playerTarget && isExploreSection}
                  onClick={() => navigateExplore()} />}

              </nav>
            </section>

            <section aria-labelledby="sidebar-sources-group">
              <h2 id="sidebar-sources-group" className="mb-1 px-3 text-[10px] font-bold uppercase tracking-[0.16em] text-[color:var(--theme-fg-muted,#5F5F5F)]">{t('sources.title')}</h2>
              <nav aria-label={t('sources.title')} className="ml-2 space-y-0.5 border-l border-[color:var(--theme-border-soft,#303030)] pl-1">
                <SidebarNavItem diagnosticAction="local" sourceEnabled={sourceEnabled(config, "local")}
                  icon={Folder}
                  label={t("sidebar.local")}
                  active={mediaSource === "local"}
                  onClick={() => navigateLocalSubview("browser")}
                  trailing={<SourceStatus state={sourceReadiness.statuses.local} />}
                />
                <SidebarNavItem diagnosticAction="plex" sourceEnabled={sourceEnabled(config, "plex")}
                  icon={Server}
                  label={t("sidebar.plex")}
                  trailing={<SourceStatus state={sourceReadiness.statuses.plex} />}
                  active={mediaSource === "plex" && plexArea === "library"}
                  onClick={() => {
                    setPlexArea("library");
                    resetAllNavigation();
                    mainSectionPreference.navigate("plex");
                  }}
                />
                <SidebarNavItem diagnosticAction="navidrome" sourceEnabled={sourceEnabled(config, "navidrome")} trailing={<SourceStatus state={sourceReadiness.statuses.navidrome} />} icon={Database} label={t('navidrome.title')} active={mediaSource === 'navidrome' && navidromeArea === "library"} onClick={() => { setNavidromeArea("library"); resetAllNavigation(); mainSectionPreference.navigate('navidrome'); }} />
                <SidebarNavItem icon={Radio} label={t("radio.title")} active={mediaSource === "radio"}
                  onClick={() => { resetAllNavigation(); mainSectionPreference.navigate("radio"); }} />
              </nav>
            </section>

            <section aria-labelledby="sidebar-collection-group">
              <h2 id="sidebar-collection-group" className="mb-2 px-3 text-[10px] font-bold uppercase tracking-[0.16em] text-[color:var(--theme-fg-muted,#5F5F5F)]">
                {t("sidebar.collectionGroup")}
              </h2>
              <nav aria-label={t("sidebar.collectionGroup")} className="space-y-1">
                <SidebarNavItem diagnosticAction="favorites"
                  icon={Heart}
                  label={t("sidebar.favorites")}
                  active={mediaSource === "favorites"}
                  onClick={() => {
                    resetAllNavigation();
                    mainSectionPreference.navigate("favorites");
                  }}
                />
                <SidebarNavItem icon={Headphones} label={t("sessions.title")} active={mediaSource === "sessions"}
                  onClick={() => { resetAllNavigation(); mainSectionPreference.navigate("sessions"); }} />
                <SidebarNavItem icon={Layers3} label={t("editions.menu")} active={mediaSource === "editions"}
                  onClick={() => { resetAllNavigation(); setEditionAnchor(null); mainSectionPreference.navigate("editions"); }} />
                <SidebarNavItem icon={History} label={t("history.title")} active={mediaSource === "history"}
                  onClick={() => { resetAllNavigation(); mainSectionPreference.navigate("history"); }} />
                <SidebarNavItem diagnosticAction="playlists"
                  icon={ListMusic}
                  label={t("sidebar.playlists")}
                  active={mediaSource === "playlists"}
                  onClick={() => {
                    resetAllNavigation();
                    mainSectionPreference.navigate("playlists");
                  }}
                />
                {sqliteMode && <SidebarNavItem icon={Layers3} label={t("collections.navTitle")} active={mediaSource === "collections"}
                  onClick={() => { resetAllNavigation(); mainSectionPreference.navigate("collections"); }} />}
              </nav>
            </section>
          </div>

          <nav aria-label={t("sidebar.utilitiesGroup")} className="mt-auto shrink-0 space-y-0.5 pt-2">
            <SidebarNavItem icon={SlidersHorizontal} label={t("equalizer.title")}
              active={mediaSource === "equalizer" || mediaSource === "autoeq"} sourceEnabled={equalizerActive || Boolean(coordinatedAudio)}
              onClick={() => {
                if (mediaSource && mediaSource !== "equalizer" && mediaSource !== "autoeq") eqReturnSectionRef.current = mediaSource;
                resetAllNavigation();
                mainSectionPreference.navigate("equalizer");
              }} />
            <SidebarNavItem diagnosticAction="settings"
              icon={Settings}
              label={t("sidebar.preferences")}
              onClick={() => { if (!configSaveInProgressRef.current) { setSettingsInitialPage("interface"); setShowSettings(true); } }}
            />
            <SidebarNavItem diagnosticAction="about"
              icon={Info}
              label={t("sidebar.about")}
              onClick={() => setShowAbout(true)}
            />
          </nav>
        </aside>

        <div className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden">
        {interfaceMode === "appliance" && <ApplianceShell
          page={appliancePage}
          onPageChange={handleAppliancePageChange}
          onOpenSearch={openApplianceSearch}
          queueOpen={showQueue}
          onOpenQueue={() => setShowQueue(open => !open)}
          onOpenSettings={() => {
            if (!configSaveInProgressRef.current) { setSettingsInitialPage("interface"); setShowSettings(true); }
          }}
        >
          {appliancePage === "home" && <ApplianceHome
            config={config}
            localAlbums={localCatalog.albums}
            localReady={localCatalog.loaded && !localCatalog.loading && !localCatalog.error}
            localCatalogError={Boolean(localCatalog.error)}
            sqliteBacked={sqliteMode}
            onlineArtworkEnabled={sourceEnabled(config, "local") && config.online_artwork_enabled}
            isLibraryUpdating={playbackStatus.is_updating}
            isPlaybackAvailable={isPlaybackAvailable}
            playback={playbackStatus}
            audioModeBusy={audioModeBusy}
            selectedOutputName={getRememberedAudioDeviceName(config.alsa_device)}
            availableShortcuts={availableApplianceShortcuts}
            onOpenShortcut={handleApplianceShortcut}
            onOpenAlbum={openApplianceRecentAlbum}
            onOpenHeardAlbum={openApplianceHeardRemoteAlbum}
          />}
          {appliancePage === "player" && <div className="appliance-playback-layout" data-queue-open={queueTargets.integrated ? "true" : "false"}>
            <div className="appliance-playback-main">
              <AppliancePlayer
                immersiveView={screenLayout}
                onChooseImmersiveView={chooseScreenLayout}
                status={presentationPlayback}
                health={mpdHealth}
                route={configuredSignalRoute(config)}
                selectedOutputName={getRememberedAudioDeviceName(config?.alsa_device)}
                sourceInfo={sourceInfo}
                onOpenLibrary={openApplianceLibrary}
                onAnalyzerDemandChange={setApplianceAnalyzerDemand}
              />
            </div>
            <QueueDrawer
              isOpen={queueTargets.integrated}
              integrated
              appliance
              onClose={() => setShowQueue(false)}
              status={presentationPlayback}
              artworkContext={queueArtwork}
              isPlaybackAvailable={isPlaybackAvailable}
            />
          </div>}
        </ApplianceShell>}
        <div style={{ display: interfaceMode === "appliance" && appliancePage !== "library" && appliancePage !== "explore" && appliancePage !== "search" && appliancePage !== "equalizer" ? "none" : "contents" }}>


        {(mediaSource === "equalizer" || mediaSource === "autoeq") && (
          <div className={nowPlayingEmbedded || playerTarget || !showManualEqualizer ? "hidden" : "flex min-h-0 min-w-0 flex-1 flex-col"}
            id="equalizer-page"
            inert={nowPlayingEmbedded || playerTarget || !showManualEqualizer ? true : undefined} data-equalizer-page>
            {equalizerActive || coordinatedAudio || routeRecoveryOpen || audioModeRequest !== null
              ? <EqualizerView shared={equalizerShared}
                  transitioning={audioModeTransitioning}
                  onRefreshStatus={() => void refreshAudioStatusRef.current?.()}
                  coordinated={coordinatedAudio || routeRecoveryOpen ? {
                    active: equalizerActive,
                    busy: routeRecoveryOpen ? operationalModeBusy : audioModeBusy,
                    switchMode: () => void requestAudioMode(equalizerActive ? "direct" : "equalizer"),
                  } : undefined}
                  available={mpdHealth.state === "starting" ? null : mpdHealth.state === "available"} runtime={playbackStatus.shared_dsp}
                  onConfigure={() => { if (!configSaveInProgressRef.current) { setSettingsInitialPage("audio"); setShowSettings(true); } }}
                  onReturn={() => {
                    mainSectionPreference.navigate(eqReturnSectionRef.current);
                    if (interfaceMode === "appliance") setAppliancePage("home");
                  }} />
              : <main className="flex min-h-0 flex-1 items-center justify-center overflow-y-auto p-6" data-equalizer-disabled>
                  <section className="max-w-md text-center">
                    <SlidersHorizontal size={24} aria-hidden="true" className="mx-auto mb-3 text-[color:var(--theme-fg-muted,#888888)]" />
                    <h1 className="text-lg font-semibold text-[color:var(--theme-fg-primary,#ffffff)]">{t("equalizer.disabledTitle")}</h1>
                    <p className="mx-auto mt-2 max-w-sm text-sm leading-relaxed text-[color:var(--theme-fg-secondary,#AAAAAA)]">
                      {configuredSignalRoute(config)?.mode === "direct"
                        ? t("equalizer.disabledExclusive") : t("equalizer.disabledDescription")}
                    </p>
                    <button type="button" onClick={() => {
                      if (!configSaveInProgressRef.current) { setSettingsInitialPage("audio"); setShowSettings(true); }
                    }} className="mt-4 rounded-lg bg-[var(--theme-control-accent,#E5A00D)] px-4 py-2 text-sm font-semibold text-[color:var(--theme-control-on-accent,#000000)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)]">
                      {t("equalizer.openAudioSettings")}
                    </button>
                  </section>
                </main>}
          </div>
        )}

        <div ref={previousPageRef} data-now-playing-previous-page className={nowPlayingEmbedded || mediaSource === "equalizer" || mediaSource === "autoeq" ? "hidden" : "contents"} inert={nowPlayingEmbedded || mediaSource === "equalizer" || mediaSource === "autoeq" ? true : undefined}>
        {/* Painel Central */}
        <div className={playerTarget ? "hidden" : "contents"}>
        <div className={isExploreSection ? "flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden" : "contents"}>
        {interfaceMode !== "appliance" && isExploreSection && <div className="flex justify-end border-b border-[color:var(--theme-border-soft,#292929)] px-8 py-2"><button type="button" className="inline-flex items-center gap-2 rounded-lg px-3 py-2 text-xs font-semibold text-[color:var(--theme-fg-accent,#E5A00D)] hover:bg-[var(--theme-surface-raised,#242424)]" onClick={() => { resetAllNavigation(); mainSectionPreference.navigate("sessions"); }}><Headphones size={15} />{t("sessions.prepare")}</button></div>}
        {interfaceMode !== "appliance" && showExploreTabs && <ExploreSourceTabs source={activeExploreSource} sources={exploreSources} onChange={navigateExplore} />}
        <div id={showExploreTabs && interfaceMode !== "appliance" ? "explore-source-panel" : undefined} role={showExploreTabs && interfaceMode !== "appliance" ? "tabpanel" : undefined}
          aria-labelledby={showExploreTabs && interfaceMode !== "appliance" ? `explore-source-${activeExploreSource}` : undefined}
          className={isExploreSection ? `flex min-h-0 min-w-0 flex-1 ${interfaceMode === "appliance" ? "flex-col" : ""}` : "contents"}>
        {centralSection && (centralSection === 'local' || centralSection === 'plex' || centralSection === 'navidrome' || centralSection === 'explore') && !sourceEnabled(config, centralSection === 'explore' ? 'local' : centralSection) ? <main className="flex flex-1 flex-col items-center justify-center gap-4 p-8 text-center"><p className="text-sm text-[color:var(--theme-fg-secondary,#999)]">{t('sources.disabledNotice')}</p><button type="button" className="rounded-lg bg-[var(--theme-control-accent,#E5A00D)] px-4 py-2 text-sm font-semibold text-[color:var(--theme-control-on-accent,#000)]" onClick={() => configureSource(centralSection === 'explore' ? 'local' : centralSection)}>{t('sources.enableConfigure')}</button></main> : centralSection === "collections" && sqliteMode ? <PersonalCollectionsView sourceContext={collectionSourceContext} requestedCollectionId={collectionToOpen} onRequestHandled={() => setCollectionToOpen(null)} onOpenAlbum={(member, target) => { void openCollectionAlbum(member, target); }} onContextChange={() => { collectionNavigationGeneration.current++; }} /> : centralSection === "navidrome" && navidromeArea === "explore" ? <NavidromeExploreView playbackStatus={playbackStatus} available={isPlaybackAvailable} active={!playerTarget && !showSettings && !showAbout && !nowPlayingEmbedded} revision={navidromeConfiguration.revision} onConfigure={() => configureSource("navidrome")} applianceNavigation={applianceExploreNavigation} /> : centralSection === "navidrome" ? <NavidromeView playbackStatus={playbackStatus} onCatalogAvailability={phase => sourceReadiness.report('navidrome', phase)} available={isPlaybackAvailable} active={!playerTarget&&!showSettings&&!showAbout&&!nowPlayingEmbedded} onConfigure={() => configureSource("navidrome")} appliance={interfaceMode === "appliance"} applianceSourceNavigation={applianceLibrarySourceNavigation} /> : centralSection === "search" ? (
          <UnifiedSearchView config={config} navidromeConfigured={navidromeConfiguration.configured} navidromeRevision={navidromeConfiguration.revision} plexIdentity={plexConnectionIdentity} status={playbackStatus}
            sqliteBacked={sqliteMode}
            sqliteIndexing={sqliteIndexing} sqliteSources={sqliteSources}
            sqliteTagEditorEarlyAccessEnabled={sqliteMode}
            isPlaybackAvailable={isPlaybackAvailable} catalogRefreshRevision={localCatalogRevision}
            active={!playerTarget && !showSettings && !showAbout && !nowPlayingEmbedded}
            onFavoritesChanged={refreshPlexFavorites} />
        ) : centralSection === "explore" ? (
          <div className="contents">
            <div className={exploreDetail ? "hidden" : "contents"}>
              <ExploreView context={exploreContext} sqliteBacked={sqliteMode} active={!exploreDetail && !playerTarget}
                applianceNavigation={applianceExploreNavigation}
                configurationReady={config !== null}
                loadingActivity={exploreLoadingActivity} onConfigure={() => { if (!configSaveInProgressRef.current) { setSettingsInitialPage("local"); setShowSettings(true); } }}
                canRetryLocal={isPlaybackAvailable && !playbackStatus.is_updating && !localCatalog.saveBlocked && !localCatalog.loading && !localCatalog.mpdBusy}
                retryLocal={() => { if (isPlaybackAvailable && !playbackStatus.is_updating && !localCatalog.saveBlocked && !localCatalog.loading && !localCatalog.mpdBusy) localAlbumCatalog.requestRefresh(); }}
                onlineArtworkEnabled={(sourceEnabled(config, "local") && config?.online_artwork_enabled) ?? false}
                artworkBlocked={!isPlaybackAvailable || artworkReadBlocked(playbackStatus.is_updating, localCatalog)}
                sourceSelector={<ToolbarSelect value={activeExploreSourceId ?? ""}
                  options={[{ value: "", label: t("explore.allLibraries") }, ...exploreSourceOptions.map(source => ({ value: source.id, label: source.label }))]}
                  label={t("explore.selectSource")} disabled={!localCatalog.loaded || localExploreState !== "ready" && localExploreState !== "empty" || !isPlaybackAvailable || !!playerTarget}
                  onChange={value => { setExploreDetail(null); setExploreSourceId(value || null); }} />}
                ensureLocal={() => localAlbumCatalog.ensureLoaded(playbackStatus.is_updating, localExploreConfigured && isPlaybackAvailable)}
                isCurrent={exploreEntryCurrent} onOpen={openExploreAlbum} onPlay={playExploreAlbum} isPlaybackAvailable={isPlaybackAvailable} />
            </div>
            {exploreDetail?.source === "local" && <LocalBrowserEntry catalogContext={localBrowserCatalogContext} appliance={interfaceMode === "appliance"} playbackStatus={playbackStatus} initialAlbumId={exploreDetail.album.id}
              subview={exploreLocalSubview} onSubviewChange={setExploreLocalSubview}
              albumNavigationAvailable={exploreEntryCurrent(exploreDetail)} onAlbumNavigationBack={closeExploreAlbum}
              catalogRefreshRevision={localCatalogRevision} isPlaybackAvailable={isPlaybackAvailable} isLibraryUpdating={playbackStatus.is_updating}
              onlineArtworkEnabled={(sourceEnabled(config, "local") && config?.online_artwork_enabled) ?? false} configuredLocalFolders={config?.local_folders ?? []} />}
          </div>
        ) : centralSection === "editions" ? (
          <AlbumEditionsView readiness={sourceReadiness.statuses} retrySource={sourceReadiness.retry} reportSource={sourceReadiness.report} config={config} available={isPlaybackAvailable} status={playbackStatus} anchor={editionAnchor}
            active={!playerTarget && !showSettings && !showAbout && !nowPlayingEmbedded}
            sourceIdentity={plexConnectionIdentity} navidromeRevision={navidromeConfiguration.revision} catalogRefreshRevision={localCatalogRevision}
            localBrowserCatalogContext={localBrowserCatalogContext} />
        ) : centralSection === "sessions" ? (
          <ListeningSessionsView config={config} available={isPlaybackAvailable} status={playbackStatus}
            active={!playerTarget && !showSettings && !showAbout && !nowPlayingEmbedded} />
        ) : centralSection === "radio" ? (
          <RadioView available={isPlaybackAvailable} status={playbackStatus}
            active={!playerTarget && !showSettings && !showAbout && !nowPlayingEmbedded} />
        ) : centralSection === "history" ? (
          <HistoryView config={config} plexIdentity={plexConnectionIdentity} status={playbackStatus} isPlaybackAvailable={isPlaybackAvailable} catalogRefreshRevision={localCatalogRevision}
            localBrowserCatalogContext={localBrowserCatalogContext}
            appliance={interfaceMode === "appliance"}
            active={!playerTarget && !showSettings && !showAbout && !nowPlayingEmbedded} />
        ) : centralSection === "playlists" ? (
          <PlaylistsView config={config} isPlaybackAvailable={isPlaybackAvailable} playbackStatus={playbackStatus} refreshKey={playlistRevision} />
        ) : centralSection === "favorites" ? (
          <FavoritesView key={JSON.stringify(config.sources)} config={config}
            onFavoritesChanged={refreshPlexFavorites}
            isPlaybackAvailable={isPlaybackAvailable}
            sqliteBacked={sqliteMode}
            localAlbums={sqliteMode ? localCatalog.albums : undefined}
            sqliteArtworkReady={sqliteMode && sqliteSourcesLoaded && localCatalog.loaded && !localCatalog.loading
              && !localCatalog.saveBlocked && !localCatalog.mpdBusy && !localCatalog.error && !sqliteIndexing}
          />
        ) : centralSection === "local" ? (
          <LocalBrowserEntry key={`${applianceLocalNavigationRevision}:${applianceLocalAlbumId ?? "root"}`}
            catalogContext={localBrowserCatalogContext}
            appliance={interfaceMode === "appliance"} applianceSourceNavigation={applianceLibrarySourceNavigation}
            playbackStatus={playbackStatus}
            subview={localSubview} onSubviewChange={setLocalSubview}
            initialViewMode={interfaceMode === "appliance" ? applianceLocalViewMode : "albums"}
            initialAlbumId={applianceLocalAlbumId ?? undefined}
            onAlbumNavigationBack={() => {
              setApplianceLocalAlbumId(null);
              setApplianceLocalNavigationRevision(value => value + 1);
            }}
            initialArtist={localSelectedArtist}
            onClearInitialArtist={() => setLocalSelectedArtist(null)}
            importPreview={importPreview}
            importPreviewRevision={importPreviewState.revision}
            importArtworkCache={importArtworkCache}
            catalogRefreshRevision={localCatalogRevision}
            isPlaybackAvailable={isPlaybackAvailable}
            isLibraryUpdating={playbackStatus.is_updating}
            onlineArtworkEnabled={(sourceEnabled(config, "local") && config?.online_artwork_enabled) ?? false}
            configuredLocalFolders={config?.local_folders ?? []}
          />
        ) : !isPlexConnected ? (
          <main className="flex-1 flex flex-col items-center justify-center bg-[var(--theme-surface-base,#121212)] select-none p-8 text-center animate-in fade-in duration-200">
            <div className="w-16 h-16 rounded-2xl bg-[#E5A00D]/10 border border-[color:var(--theme-border-accent,#E5A00D)]/20 flex items-center justify-center text-[color:var(--theme-fg-accent,#E5A00D)] mb-4 shadow-xl">
              <Server size={32} />
            </div>
            <h2 className="text-xl font-bold text-[color:var(--theme-fg-primary,#ffffff)] mb-2">{t("plex.disconnectedTitle")}</h2>
            <p className="text-xs text-[color:var(--theme-fg-muted,#888888)] max-w-md mb-6 leading-relaxed">
              {t("plex.disconnectedDesc")}
            </p>
            <button
              onClick={() => { if (!configSaveInProgressRef.current) { setSettingsInitialPage("plex"); setShowSettings(true); } }}
              className="flex items-center space-x-2 px-6 py-2.5 rounded-xl bg-[#E5A00D] hover:bg-[#F5B01D] text-black font-bold text-xs shadow-lg transition-transform active:scale-95 cursor-pointer"
            >
              <ExternalLink size={15} />
              <span>{t("plex.connectBtn")}</span>
            </button>
          </main>
        ) : plexArea === "discover" ? (
          <div data-plex-discover className="contents">
            <div className={(discoverAlbum?.identity === discoverIdentity || discoverArtist?.identity === discoverIdentity) ? "hidden" : "contents"}>
              <PlexDiscoverView session={plexDiscover} scope={discoverScope} active={!discoverAlbum && !discoverArtist && !playerTarget}
                applianceNavigation={applianceExploreNavigation}
                onSaveMix={async (name, items) => {
                  try { await playlistsService.createWithItems(name, items); }
                  catch (cause) { throw isDuplicatePlaylistNameError(cause) ? "playlists.duplicateName" : "playlists.createAndAddError"; }
                  setPlaylistRevision(value => value + 1);
                }}
                onPlayAlbum={(album, current) => appPlayback.run(intent => playPlexAlbum(album, plexService.getAlbumTracks, async (tracks,index,request) => { await audioService.playTracks(tracks,index,request); }, () => current() && playbackAvailableRef.current, intent))}
                isPlaybackAvailable={isPlaybackAvailable} onPlayMix={async tracks => {
                  if (!playbackAvailableRef.current || !discoverScope || !plexDiscover.isScope(discoverScope)) throw new Error("PLEX_DISCOVER_CONTEXT");
                  await appPlayback.run(intent => audioService.playTracks(mixPlaybackMetadata(tracks), 0, intent));
                }}
                selection={discoverSelectionId} libraries={libraries} librariesLoading={loadingLibraries} librariesError={plexLibrariesError}
                onRetryLibraries={() => setPlexDiscoveryAttempt(attempt => attempt + 1)}
                onLibraryChange={setDiscoverSelection} onLibrary={() => { setDiscoverPages([]); plexDiscover.cancelArtist(); setPlexArea("library"); }}
                onOpenArtist={artist => { if (discoverScope && plexDiscover.isScope(discoverScope)) setDiscoverArtist({ identity: discoverIdentity, artist }); }}
                onOpenAlbum={album => { if (discoverScope && plexDiscover.isScope(discoverScope)) setDiscoverAlbum({ identity: discoverIdentity, album }); }} />
            </div>
            {discoverPages.map((page, index) => page.identity === discoverIdentity && <div key={index} className={index === discoverPages.length - 1 ? "contents" : "hidden"}>
              {page.artist ? <ArtistView appliance={interfaceMode === "appliance"} artist={page.artist} requestIdentity={discoverIdentity} loadContent={loadDiscoverArtist}
                active={index === discoverPages.length - 1 && !playerTarget} onBack={closeDiscoverArtist}
                onSelectAlbum={album => { if (discoverScope && plexDiscover.isScope(discoverScope)) setDiscoverAlbum({ identity: discoverIdentity, album }); }}
                status={playbackStatus} isPlaybackAvailable={isPlaybackAvailable} />
              : <AlbumView appliance={interfaceMode === "appliance"} status={playbackStatus} album={page.album} active={index === discoverPages.length - 1 && !playerTarget}
                onBack={() => setDiscoverAlbum(null)} onToggleFavorite={refreshPlexFavorites} isPlaybackAvailable={isPlaybackAvailable}
                onSelectArtist={artist => {
                  if (!discoverScope || !plexDiscover.isScope(discoverScope)) return;
                  setDiscoverArtist({ identity: discoverIdentity, artist: { ...artist, server_id: page.album.server_id, library_id: page.album.library_id } });
                }} />}
            </div>)}
          </div>
        ) : activeAlbum ? (
          <AlbumView
            appliance={interfaceMode === "appliance"}
            status={playbackStatus}
            album={activeAlbum}
            onBack={() => setActiveAlbum(null)}
            onSelectArtist={(art) => {
              const artistKey = art.rating_key.trim();
              if (!artistKey) return;
              setActiveAlbum(null);
              setActiveArtist({ ...art, rating_key: artistKey });
            }}
            onToggleFavorite={refreshPlexFavorites}
            isPlaybackAvailable={isPlaybackAvailable}
          />
        ) : activeArtist ? (
          <ArtistView
            appliance={interfaceMode === "appliance"}
            artist={activeArtist}
            requestIdentity={plexConnectionIdentity}
            onBack={() => setActiveArtist(null)}
            onSelectAlbum={(alb) => setActiveAlbum(alb)}
            status={playbackStatus}
            isPlaybackAvailable={isPlaybackAvailable}
          />
        ) : (
          <main data-appliance-library={isApplianceLibraryRoot ? "true" : undefined} className="flex-1 flex flex-col overflow-hidden bg-[var(--theme-surface-base,#121212)]">
            {isApplianceLibraryRoot && <ApplianceLibraryToolbar title={t("appliance.library")} count={plexHeaderCount}
              sourceNavigation={applianceLibrarySourceNavigation} librarySelection={appliancePlexLibrarySelection} categories={appliancePlexCategories}
              sort={appliancePlexSort} filters={appliancePlexFilters} />}
            <div className={isApplianceLibraryRoot ? "hidden" : "flex flex-wrap items-center justify-between gap-4 px-8 pt-8 pb-4"}>
              <div className="flex min-w-0 items-start space-x-3">
                {hasPlexSubview && (
                  <button
                    onClick={handlePlexContextBack}
                    className="p-1.5 rounded-lg bg-[var(--theme-surface-raised,#1E1E1E)] border border-[color:var(--theme-border-soft,#333333)] hover:bg-[var(--theme-surface-hover,#2A2A2A)] text-[color:var(--theme-fg-primary,#ffffff)] transition-colors cursor-pointer mr-1"
                    title={t("plex.back")}
                  >
                    <ArrowLeft size={16} />
                  </button>
                )}
                {showPlexSourceHeader ? <SourceHeader icon={Disc3} title={t("sources.names.plex")}
                  description={t("sourceHeaders.plexDescription")} meta={plexHeaderCount} accentClassName="text-orange-400" /> : <div>
                  <h2 className="text-2xl font-bold text-[color:var(--theme-fg-primary,#ffffff)] tracking-tight">
                    {searchQuery.trim().length > 0
                      ? t("plex.resultsFor", { query: searchQuery })
                      : activeCollection
                        ? activeCollection.title
                        : fallbackPlexArtist
                          ? fallbackPlexArtist.name
                          : selectedPlexGenreSummary
                            ? selectedPlexGenreSummary.label
                          : selectedPlexUnknownYear
                            ? t("plex.unknownYear")
                            : selectedPlexYear !== null
                              ? String(selectedPlexYear)
                              : selectedPlexDecade !== null
                                ? `${selectedPlexDecade}s`
                                : plexViewMode === "genres" ? t("common.genresLabel") : t("player.source.plex")}
                  </h2>
                  {plexHeaderCount && <p className="mt-1 text-sm font-medium tabular-nums text-[color:var(--theme-fg-secondary,#BBBBBB)]">{plexHeaderCount}</p>}
                </div>}
              </div>
            </div>

            {!isApplianceLibraryRoot && !hasPlexSubview && searchQuery.trim().length === 0 && (
              <div className="flex flex-wrap gap-1 border-b border-[color:var(--theme-border-soft,#222222)] px-8 pb-3">
                <button
                  type="button"
                  onClick={() => handlePlexModeChange("albums")}
                  className={`rounded-md px-4 py-1.5 text-xs font-semibold transition-all cursor-pointer ${
                    plexViewMode === "albums" ? "bg-[#E5A00D] text-black shadow" : "text-[color:var(--theme-fg-secondary,#999999)] hover:bg-[var(--theme-surface-raised,#1E1E1E)] hover:text-[color:var(--theme-fg-primary,#ffffff)]"
                  }`}
                >
                  {t("plex.tabAlbums")} {plexCountsReady && <span className="tabular-nums opacity-75">({plexCounts.albums})</span>}
                </button>
                <button
                  type="button"
                  onClick={() => handlePlexModeChange("artists")}
                  className={`rounded-md px-4 py-1.5 text-xs font-semibold transition-all cursor-pointer ${
                    plexViewMode === "artists" ? "bg-[#E5A00D] text-black shadow" : "text-[color:var(--theme-fg-secondary,#999999)] hover:bg-[var(--theme-surface-raised,#1E1E1E)] hover:text-[color:var(--theme-fg-primary,#ffffff)]"
                  }`}
                >
                  {t("plex.tabArtists")} {plexCountsReady && <span className="tabular-nums opacity-75">({plexCounts.artists})</span>}
                </button>
                <button
                  type="button"
                  onClick={() => handlePlexModeChange("years")}
                  className={`rounded-md px-4 py-1.5 text-xs font-semibold transition-all cursor-pointer ${
                    plexViewMode === "years" ? "bg-[#E5A00D] text-black shadow" : "text-[color:var(--theme-fg-secondary,#999999)] hover:bg-[var(--theme-surface-raised,#1E1E1E)] hover:text-[color:var(--theme-fg-primary,#ffffff)]"
                  }`}
                >
                  {t("plex.tabYears")} {plexCountsReady && <span className="tabular-nums opacity-75">({plexCounts.years})</span>}
                </button>
                <button
                  type="button"
                  onClick={() => handlePlexModeChange("genres")}
                  className={`rounded-md px-4 py-1.5 text-xs font-semibold transition-all cursor-pointer ${
                    plexViewMode === "genres" ? "bg-[#E5A00D] text-black shadow" : "text-[color:var(--theme-fg-secondary,#999999)] hover:bg-[var(--theme-surface-raised,#1E1E1E)] hover:text-[color:var(--theme-fg-primary,#ffffff)]"
                  }`}
                >
                  {t("common.genresLabel")} {plexCountsReady && <span className="tabular-nums opacity-75">({plexCounts.genres})</span>}
                </button>
                {hasCollections && (
                  <button
                    type="button"
                    onClick={() => handlePlexModeChange("collections")}
                    className={`rounded-md px-4 py-1.5 text-xs font-semibold transition-all cursor-pointer ${
                      plexViewMode === "collections" ? "bg-[#E5A00D] text-black shadow" : "text-[color:var(--theme-fg-secondary,#999999)] hover:bg-[var(--theme-surface-raised,#1E1E1E)] hover:text-[color:var(--theme-fg-primary,#ffffff)]"
                    }`}
                  >
                    {t("plex.tabCollections")} {plexCountsReady && <span className="tabular-nums opacity-75">({plexCounts.collections})</span>}
                  </button>
                )}
              </div>
            )}

            <div className={isApplianceLibraryRoot ? "hidden" : "flex flex-wrap items-center gap-3 border-b border-[color:var(--theme-border-soft,#222222)] px-8 py-3"}>
              <div className="flex items-center gap-2 text-xs text-[color:var(--theme-fg-muted,#888888)]">
                <span>{t("plex.libraryLabel")}</span>
                <ToolbarSelect
                  value={selectedLibrary?.key ?? ""}
                  options={plexLibraryOptions}
                  onChange={handlePlexLibraryChange}
                  label={t("plex.libraryLabel")}
                  disabled={loadingLibraries || libraries.length === 0}
                  className="max-w-52"
                />
              </div>

              <div className="relative flex w-72 max-w-full items-center">
                <Search size={15} className="absolute left-3 text-[color:var(--theme-fg-muted,#666666)]" />
                <input
                  ref={searchInputRef}
                  type="text"
                  value={searchQuery}
                  onChange={(event) => setSearchQuery(event.target.value)}
                  placeholder={t("plex.searchPlaceholder")}
                  className="w-full rounded-lg border border-[color:var(--theme-border-soft,#2B2B2B)] bg-[var(--theme-surface-panel,#1A1A1A)] py-1.5 pl-9 pr-8 text-xs text-[color:var(--theme-fg-primary,#ffffff)] placeholder-[color:var(--theme-fg-muted,#666666)] outline-none focus:border-[color:var(--theme-border-accent,#E5A00D)]"
                />
                {searchQuery && (
                  <button type="button" onClick={() => setSearchQuery("")} className="absolute right-2.5 text-[color:var(--theme-fg-muted,#666666)] hover:text-[color:var(--theme-fg-primary,#ffffff)] cursor-pointer">
                    <X size={14} />
                  </button>
                )}
              </div>

              {searchQuery.trim().length === 0 && ((!hasPlexSubview && plexViewMode === "albums") || activePlexGenre !== null) && (
                <div className="flex items-center gap-2 text-xs text-[color:var(--theme-fg-muted,#888888)]">
                  <span>{t("plex.sortLabel")}</span>
                  <ToolbarSelect
                    value={plexSortMode}
                    options={plexAlbumSortOptions}
                    onChange={(nextValue) => setPlexSortMode(nextValue as PlexAlbumSortMode)}
                    label={t("plex.sortLabel")}
                    className="max-w-52"
                  />
                </div>
              )}
              {(searchQuery.trim().length > 0 || hasPlexSubview || plexViewMode === "albums") && (
                <AlbumViewControls value={plexAlbumPresentation} onChange={changePlexAlbumPresentation} />
              )}
              {!hasPlexSubview && searchQuery.trim().length === 0 && plexViewMode === "artists" && (
                <div className="flex items-center gap-2 text-xs text-[color:var(--theme-fg-muted,#888888)]">
                  <span>{t("plex.sortLabel")}</span>
                  <ToolbarSelect
                    value={plexArtistSortMode}
                    options={plexArtistSortOptions}
                    onChange={(nextValue) => setPlexArtistSortMode(nextValue as PlexArtistSortMode)}
                    label={t("plex.sortLabel")}
                    className="max-w-52"
                  />
                </div>
              )}
            </div>

            {(showPlexAlbumIndex || showPlexArtistIndex) && (
              <nav
                aria-label={t(plexViewMode === "artists" ? "plex.artistIndex" : "plex.albumIndex")}
                className={isApplianceLibraryRoot ? "appliance-library-index flex items-center gap-1 overflow-x-auto px-8 py-1" : "flex flex-wrap items-center gap-1 border-b border-[color:var(--theme-border-soft,#222222)] px-8 py-2"}
              >
                {LOCAL_ALBUM_INDEX_BUCKETS.map((bucket) => {
                  const index = plexViewMode === "artists"
                    ? plexArtistBucketIndices.get(bucket)
                    : plexAlbumBucketIndices.get(bucket);
                  const label = t("plex.jumpToBucket", { bucket });
                  return (
                    <button
                      key={bucket}
                      type="button"
                      disabled={index === undefined}
                      title={label}
                      aria-label={label}
                      onClick={() => {
                        if (index === undefined) return;
                        if (plexViewMode === "artists") plexArtistListRef.current?.scrollToIndex(index);
                        else plexGridRef.current?.scrollToIndex(index);
                      }}
                      className={`${isApplianceLibraryRoot ? "min-h-10 min-w-10" : "h-6 min-w-6"} rounded px-1 text-[11px] font-semibold text-[color:var(--theme-fg-secondary,#999999)] transition-colors hover:bg-[var(--theme-surface-hover,#282828)] hover:text-[color:var(--theme-fg-accent,#E5A00D)] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)] disabled:cursor-default disabled:text-[color:var(--theme-fg-faint,#444444)] disabled:hover:bg-transparent`}
                    >
                      {bucket}
                    </button>
                  );
                })}
              </nav>
            )}

            <div ref={setPlexScrollContainer} className={isApplianceLibraryRoot ? "appliance-library-content min-h-0 flex-1 overflow-y-auto" : "flex-1 overflow-y-auto p-8"}>
              <PlexBrowserLoadNotice state={plexLoadState} compact={!plexLoadBlocksContent} onRetry={() => { void retryPlexBrowser(); }} />
              {plexLoadBlocksContent ? null : searchQuery.trim().length > 0 ? (
                isSearching ? (
                  <div className="h-40 flex items-center justify-center text-xs text-[color:var(--theme-fg-muted,#666666)]">
                    {t("plex.searching")}
                  </div>
                ) : searchResults &&
                  (searchResults.artists.length > 0 ||
                    visibleSearchAlbums.length > 0 ||
                    searchResults.tracks.length > 0) ? (
                  <div className="space-y-8">
                    {searchResults.artists.length > 0 && (
                      <div>
                        <h3 className="text-sm font-bold text-[color:var(--theme-fg-muted,#888888)] uppercase tracking-wider mb-3">
                          {t("plex.artists")} <span className="tabular-nums">({searchResults.artists.length})</span>
                        </h3>
                        <div className="flex flex-wrap gap-3">
                          {searchResults.artists.map((art) => (
                            <button
                              key={art.rating_key}
                              onClick={() =>
                                setActiveArtist({ rating_key: art.rating_key, name: art.name })
                              }
                              className="flex items-center space-x-3 bg-[var(--theme-surface-panel,#181818)] border border-[color:var(--theme-border-soft,#262626)] hover:border-[color:var(--theme-border-accent,#E5A00D)] rounded-full pl-1.5 pr-4 py-1.5 transition-colors cursor-pointer"
                            >
                              <div className="w-8 h-8 rounded-full bg-[var(--theme-surface-raised,#242424)] overflow-hidden flex items-center justify-center">
                                {art.thumb ? (
                                  <PlexImage image={art.thumb} alt="" className="w-full h-full object-cover" />
                                ) : (
                                  <User size={14} className="text-[color:var(--theme-fg-muted,#666666)]" />
                                )}
                              </div>
                              <span className="text-xs font-bold text-[color:var(--theme-fg-primary,#ffffff)]">{art.name}</span>
                            </button>
                          ))}
                        </div>
                      </div>
                    )}

                    {visibleSearchAlbums.length > 0 && (
                      <div>
                        <h3 className="text-sm font-bold text-[color:var(--theme-fg-muted,#888888)] uppercase tracking-wider mb-3">
                          {t("plex.albums")} <span className="tabular-nums">({visibleSearchAlbums.length})</span>
                        </h3>
                        <AlbumCatalog sourceLabel={t("sources.names.plex")} presentation={plexAlbumPresentation} applianceGrid={isApplianceLibraryRoot} items={visibleSearchAlbums}
                          getItemKey={album => album.rating_key} scrollContainer={plexScrollContainer}
                          resetKey={JSON.stringify([selectedLibrary?.key, "search", searchQuery])}
                          renderItem={(album) => {
                            const albumKey = String(album.rating_key || "");
                            return (
                              <PlexAlbumCard
                                layout={plexAlbumPresentation.layout === 'carousel' || plexAlbumPresentation.layout === 'shelf' ? 'grid' : plexAlbumPresentation.layout}
                                key={albumKey || album.title}
                                album={album}
                                isFav={albumKey ? plexFavIds.has(albumKey) : false}
                                onSelect={(a) => setActiveAlbum(a)}
                                onPlayQuick={handlePlayQuick}
                                onToggleFav={handleTogglePlexCardFav}
                                onSelectArtist={handleSelectArtist}
                                removeFavText={t("favorites.removeFavorite")}
                                addFavText={t("common.addFavorite")}
                                playAlbumText={t("plex.playAlbum")}
                                isPlaybackAvailable={isPlaybackAvailable}
                              />
                            );
                          }}
                        />
                      </div>
                    )}

                    {searchResults.tracks.length > 0 && (
                      <div>
                        {searchQueueActions.notice}{searchQueueActions.menu}
                        <h3 className="text-sm font-bold text-[color:var(--theme-fg-muted,#888888)] uppercase tracking-wider mb-3">
                          {t("plex.tracks")} <span className="tabular-nums">({searchResults.tracks.length})</span>
                        </h3>
                        <div className="divide-y divide-[color:var(--theme-border-soft,#1A1A1A)] bg-[var(--theme-surface-base,#141414)] rounded-xl border border-[color:var(--theme-border-soft,#222222)] p-2">
                          {searchResults.tracks.map((track) => (
                            <div
                              key={track.rating_key}
                              onContextMenu={event => searchQueueActions.open(event, searchQueueRequest(track))}
                              onClick={() => {
                                if (!isPlaybackAvailable) return;
                                const meta = [
                                  {
                                    title: track.title,
                                    artist: plexTrackArtist(track),
                                    album: track.album_title || "",
                                    plex_image: track.thumb || null,
                                    media_locator: track.media_locator,
                                    duration: plexTrackDurationSeconds(track),
                                  },
                                ];
                                void appPlayback.run(intent => audioService.playTracks(meta, 0, intent));
                              }}
                              aria-disabled={!isPlaybackAvailable}
                              className={`flex items-center justify-between p-2.5 rounded-lg transition-colors group ${
                                isPlaybackAvailable
                                  ? "hover:bg-[var(--theme-surface-raised,#1E1E1E)] cursor-pointer"
                                  : "opacity-60 cursor-not-allowed"
                              }`}
                            >
                              <div className="flex items-center space-x-3 min-w-0 pr-4">
                                <div className="w-9 h-9 rounded bg-[var(--theme-surface-raised,#202020)] overflow-hidden shrink-0">
                                  {track.thumb ? (
                                    <PlexImage image={track.thumb} alt="" className="w-full h-full object-cover" />
                                  ) : (
                                    <div className="w-full h-full flex items-center justify-center text-[color:var(--theme-fg-faint,#444444)]">
                                      <Disc3 size={16} />
                                    </div>
                                  )}
                                </div>
                                <div className="flex flex-col min-w-0">
                                  <span className="text-xs font-bold text-[color:var(--theme-fg-primary,#ffffff)] group-hover:text-[color:var(--theme-fg-accent,#E5A00D)] transition-colors truncate">
                                    {track.title}
                                  </span>
                                  {track.album_title && (
                                    <span className="text-[11px] text-[color:var(--theme-fg-muted,#777777)] truncate">
                                      {track.album_title}
                                    </span>
                                  )}
                                </div>
                              </div>
                              <div className="flex items-center gap-1">
                                <button
                                  type="button"
                                  onClick={(event) => {
                                    event.stopPropagation();
                                    setPlaylistItems([
                                      {
                                        media_locator: track.media_locator,
                                        metadata: {
                                          title: track.title,
                                          artist: track.artist || "",
                                          album: track.album_title || "",
                                          duration: track.duration_ms
                                            ? track.duration_ms / 1000
                                            : track.duration,
                                        },
                                      },
                                    ]);
                                  }}
                                  className="rounded-md p-1.5 text-[color:var(--theme-fg-muted,#777777)] hover:bg-[var(--theme-surface-hover,#2A2A2A)] hover:text-[color:var(--theme-fg-accent,#E5A00D)]"
                                  title={t("playlists.addTrack")}
                                >
                                  <ListPlus size={15} />
                                </button>
                                {searchQueueActions.trigger(searchQueueRequest(track))}
                                <Play size={14} className="text-[color:var(--theme-fg-muted,#888888)] group-hover:text-[color:var(--theme-fg-primary,#ffffff)] shrink-0 mr-2" />
                              </div>
                            </div>
                          ))}
                        </div>
                      </div>
                    )}
                  </div>
                ) : (
                  <div className="h-40 flex items-center justify-center text-xs text-[color:var(--theme-fg-muted,#666666)]">
                    {t("plex.noResults", { query: searchQuery })}
                  </div>
                )
              ) : ((loading && !plexLoadState) || (activeCollection && loadingCollection)) ? (
                <div className="h-full flex items-center justify-center text-[color:var(--theme-fg-muted,#666666)]">
                  {t("plex.loading")}
                </div>
              ) : activeCollection ? (
                <AlbumCatalog sourceLabel={t("sources.names.plex")} presentation={plexAlbumPresentation} applianceGrid={isApplianceLibraryRoot} items={collectionAlbums}
                  getItemKey={album => album.rating_key} scrollContainer={plexScrollContainer}
                  resetKey={JSON.stringify([selectedLibrary?.key, "collection", activeCollection.rating_key])}
                  renderItem={(album) => {
                    const albumKey = String(album.rating_key || "");
                    return (
                      <PlexAlbumCard
                        layout={plexAlbumPresentation.layout === 'carousel' || plexAlbumPresentation.layout === 'shelf' ? 'grid' : plexAlbumPresentation.layout}
                        key={albumKey || album.title}
                        album={album}
                        isFav={albumKey ? plexFavIds.has(albumKey) : false}
                        onSelect={(a) => setActiveAlbum(a)}
                        onPlayQuick={handlePlayQuick}
                        onToggleFav={handleTogglePlexCardFav}
                        onSelectArtist={handleSelectArtist}
                        removeFavText={t("favorites.removeFavorite")}
                        addFavText={t("common.addFavorite")}
                        playAlbumText={t("plex.playAlbum")}
                        isPlaybackAvailable={isPlaybackAvailable}
                      />
                    );
                  }}
                />
              ) : fallbackPlexArtist ? (
                <AlbumCatalog
                  sourceLabel={t("sources.names.plex")}
                  presentation={plexAlbumPresentation} applianceGrid={isApplianceLibraryRoot}
                  items={fallbackPlexArtistAlbums}
                  getItemKey={(album) => album.rating_key}
                  scrollContainer={plexScrollContainer}
                  resetKey={JSON.stringify([selectedLibrary?.key, "fallback-artist", fallbackPlexArtist.id])}
                  renderItem={(album) => {
                    const albumKey = String(album.rating_key || "");
                    return (
                      <PlexAlbumCard
                        layout={plexAlbumPresentation.layout === 'carousel' || plexAlbumPresentation.layout === 'shelf' ? 'grid' : plexAlbumPresentation.layout}
                        album={album}
                        isFav={albumKey ? plexFavIds.has(albumKey) : false}
                        onSelect={setActiveAlbum}
                        onPlayQuick={handlePlayQuick}
                        onToggleFav={handleTogglePlexCardFav}
                        onSelectArtist={handleSelectArtist}
                        removeFavText={t("favorites.removeFavorite")}
                        addFavText={t("common.addFavorite")}
                        playAlbumText={t("plex.playAlbum")}
                        isPlaybackAvailable={isPlaybackAvailable}
                      />
                    );
                  }}
                />
              ) : selectedPlexYear !== null || selectedPlexUnknownYear ? (
                <AlbumCatalog
                  sourceLabel={t("sources.names.plex")}
                  presentation={plexAlbumPresentation} applianceGrid={isApplianceLibraryRoot}
                  items={selectedPlexYearAlbums}
                  getItemKey={(album) => album.rating_key}
                  scrollContainer={plexScrollContainer}
                  resetKey={JSON.stringify([selectedLibrary?.key, selectedPlexYear, selectedPlexUnknownYear])}
                  renderItem={(album) => {
                    const albumKey = String(album.rating_key || "");
                    return (
                      <PlexAlbumCard
                        layout={plexAlbumPresentation.layout === 'carousel' || plexAlbumPresentation.layout === 'shelf' ? 'grid' : plexAlbumPresentation.layout}
                        album={album}
                        isFav={albumKey ? plexFavIds.has(albumKey) : false}
                        onSelect={setActiveAlbum}
                        onPlayQuick={handlePlayQuick}
                        onToggleFav={handleTogglePlexCardFav}
                        onSelectArtist={handleSelectArtist}
                        removeFavText={t("favorites.removeFavorite")}
                        addFavText={t("common.addFavorite")}
                        playAlbumText={t("plex.playAlbum")}
                        isPlaybackAvailable={isPlaybackAvailable}
                      />
                    );
                  }}
                />
              ) : plexViewMode === "genres" ? (
                activePlexGenre !== null ? (
                  <AlbumCatalog
                    sourceLabel={t("sources.names.plex")}
                    presentation={plexAlbumPresentation}
                    items={selectedPlexGenreAlbums}
                    getItemKey={(album) => album.rating_key}
                    scrollContainer={plexScrollContainer}
                    resetKey={JSON.stringify([selectedLibrary?.key, "genre", activePlexGenre, plexSortMode])}
                    renderItem={(album) => {
                      const albumKey = String(album.rating_key || "");
                      return (
                        <PlexAlbumCard
                          layout={plexAlbumPresentation.layout === 'carousel' || plexAlbumPresentation.layout === 'shelf' ? 'grid' : plexAlbumPresentation.layout}
                          album={album}
                          isFav={albumKey ? plexFavIds.has(albumKey) : false}
                          onSelect={setActiveAlbum}
                          onPlayQuick={handlePlayQuick}
                          onToggleFav={handleTogglePlexCardFav}
                          onSelectArtist={handleSelectArtist}
                          removeFavText={t("favorites.removeFavorite")}
                          addFavText={t("common.addFavorite")}
                          playAlbumText={t("plex.playAlbum")}
                          isPlaybackAvailable={isPlaybackAvailable}
                        />
                      );
                    }}
                  />
                ) : <AlbumGenreGrid genres={plexGenreOptions} onSelect={setSelectedPlexGenre}
                  albumCountLabel={count => t("plex.albumsCount", { count })} />
              ) : plexViewMode === "albums" ? (
                <AlbumCatalog
                  sourceLabel={t("sources.names.plex")}
                  presentation={plexAlbumPresentation} applianceGrid={isApplianceLibraryRoot}
                  ref={plexGridRef}
                  items={sortedPlexAlbums}
                  getItemKey={(album) => album.rating_key}
                  scrollContainer={plexScrollContainer}
                  resetKey={JSON.stringify([plexAlbumNavigationResetKey(selectedLibrary?.key ?? null, plexSortMode)])}
                  renderItem={(album) => {
                    const albumKey = String(album.rating_key || "");
                    return (
                      <PlexAlbumCard
                        layout={plexAlbumPresentation.layout === 'carousel' || plexAlbumPresentation.layout === 'shelf' ? 'grid' : plexAlbumPresentation.layout}
                        album={album}
                        isFav={albumKey ? plexFavIds.has(albumKey) : false}
                        onSelect={(a) => setActiveAlbum(a)}
                        onPlayQuick={handlePlayQuick}
                        onToggleFav={handleTogglePlexCardFav}
                        onSelectArtist={handleSelectArtist}
                        removeFavText={t("favorites.removeFavorite")}
                        addFavText={t("common.addFavorite")}
                        playAlbumText={t("plex.playAlbum")}
                        isPlaybackAvailable={isPlaybackAvailable}
                      />
                    );
                  }}
                />
              ) : plexViewMode === "artists" ? (
                <VirtualList
                  ref={plexArtistListRef}
                  items={sortedPlexArtists}
                  rowHeight={56}
                  getItemKey={(artist) => artist.id}
                  scrollContainer={plexScrollContainer}
                  resetKey={JSON.stringify([selectedLibrary?.key, plexArtistSortMode])}
                  renderItem={(artist) => (
                    <button
                      type="button"
                      onClick={() => {
                        if (artist.ratingKey) {
                          setActiveArtist({ rating_key: artist.ratingKey, name: artist.name });
                        } else {
                          setFallbackPlexArtist(artist);
                        }
                      }}
                      className="flex h-full w-full items-center justify-between border-b border-[color:var(--theme-border-soft,#1D1D1D)] px-4 text-left transition-colors hover:bg-[var(--theme-surface-raised,#1E1E1E)] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-inset focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)]"
                    >
                      <span className="truncate pr-4 text-sm font-semibold text-[color:var(--theme-fg-primary,#ffffff)]">{artist.name}</span>
                      <span className="shrink-0 text-xs text-[color:var(--theme-fg-muted,#777777)]">
                        {t("plex.albumsCount", { count: artist.albumCount })}
                      </span>
                    </button>
                  )}
                />
              ) : plexViewMode === "years" ? (
                selectedPlexDecadeSummary ? (
                  <div className="grid grid-cols-[repeat(auto-fill,minmax(130px,1fr))] gap-4">
                    {selectedPlexDecadeSummary.years.map((year) => (
                      <button
                        key={year.year}
                        type="button"
                        onClick={() => setSelectedPlexYear(year.year)}
                        className="rounded-xl border border-[color:var(--theme-border-soft,#2B2B2B)] bg-[var(--theme-surface-panel,#181818)] p-5 text-left transition-colors hover:border-[color:var(--theme-border-accent,#E5A00D)] hover:bg-[var(--theme-surface-raised,#1E1E1E)] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)]"
                      >
                        <span className="block text-xl font-bold text-[color:var(--theme-fg-primary,#ffffff)]">{year.year}</span>
                        <span className="mt-1 block text-xs text-[color:var(--theme-fg-muted,#777777)]">
                          {t("plex.albumsCount", { count: year.albumCount })}
                        </span>
                      </button>
                    ))}
                  </div>
                ) : (
                  <div className="grid grid-cols-[repeat(auto-fill,minmax(170px,1fr))] gap-4">
                    {plexYearNavigation.decades.map((decade) => (
                      <button
                        key={decade.decade}
                        type="button"
                        onClick={() => setSelectedPlexDecade(decade.decade)}
                        aria-label={t("plex.decadeLabel", { decade: decade.decade })}
                        className="rounded-xl border border-[color:var(--theme-border-soft,#2B2B2B)] bg-[var(--theme-surface-panel,#181818)] p-5 text-left transition-colors hover:border-[color:var(--theme-border-accent,#E5A00D)] hover:bg-[var(--theme-surface-raised,#1E1E1E)] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)]"
                      >
                        <span className="block text-xl font-bold text-[color:var(--theme-fg-primary,#ffffff)]">{t("plex.decadeShort", { decade: decade.decade })}</span>
                        <span className="mt-1 block text-xs text-[color:var(--theme-fg-muted,#777777)]">
                          {t("plex.albumsCount", { count: decade.albumCount })}
                        </span>
                      </button>
                    ))}
                    {plexYearNavigation.unknownCount > 0 && (
                      <button
                        type="button"
                        onClick={() => setSelectedPlexUnknownYear(true)}
                        className="rounded-xl border border-[color:var(--theme-border-soft,#2B2B2B)] bg-[var(--theme-surface-panel,#181818)] p-5 text-left transition-colors hover:border-[color:var(--theme-border-accent,#E5A00D)] hover:bg-[var(--theme-surface-raised,#1E1E1E)] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)]"
                      >
                        <span className="block text-lg font-bold text-[color:var(--theme-fg-primary,#ffffff)]">{t("plex.unknownYear")}</span>
                        <span className="mt-1 block text-xs text-[color:var(--theme-fg-muted,#777777)]">
                          {t("plex.albumsCount", { count: plexYearNavigation.unknownCount })}
                        </span>
                      </button>
                    )}
                  </div>
                )
              ) : (
                <div className="grid grid-cols-[repeat(auto-fill,minmax(170px,1fr))] gap-6">
                  {collections.map((col) => (
                    <div
                      key={col.rating_key}
                      onClick={() => handleSelectCollection(col)}
                      className="flex flex-col cursor-pointer group"
                    >
                      <PlexCollectionArtwork collection={col} />

                      <span className="text-sm font-semibold text-[color:var(--theme-fg-primary,#ffffff)] truncate" title={col.title}>
                        {col.title}
                      </span>
                      <span className="text-xs text-[color:var(--theme-fg-accent,#E5A00D)] font-bold mt-0.5">
                        {t("plex.itemsCount", { count: col.child_count })}
                      </span>
                    </div>
                  ))}
                </div>
              )}
            </div>
          </main>
        )}
        </div>
        </div>
        </div>
        {playerTarget && (
          <div className="contents">
            {playerTarget.kind === "local" ? (
              <LocalBrowserEntry catalogContext={localBrowserCatalogContext}
                key={`${playerNavigation?.revision}:${playerTarget.view}:${playerTarget.albumId}`}
                appliance={interfaceMode === "appliance"}
                playbackStatus={playbackStatus}
                subview={playerSubview} onSubviewChange={changePlayerLocalSubview}
                playerTarget={playerTarget}
                onPlayerNavigationBack={closePlayerNavigation}
                catalogRefreshRevision={localCatalogRevision}
                isPlaybackAvailable={isPlaybackAvailable}
                isLibraryUpdating={playbackStatus.is_updating}
                onlineArtworkEnabled={(sourceEnabled(config, "local") && config?.online_artwork_enabled) ?? false}
                configuredLocalFolders={config?.local_folders ?? []}
              />
            ) : playerTarget.kind === "navidrome" ? (
              playerTarget.view === "artist" && playerTarget.artistId ? <NavidromeArtistView appliance={interfaceMode === "appliance"} playbackStatus={playbackStatus}
                key={`${playerNavigation?.revision}:${playerTarget.artistId}`} artist={{account_id:playerTarget.accountId,id:playerTarget.artistId}}
                onBack={closePlayerNavigation} available={isPlaybackAvailable && sourceEnabled(config,"navidrome")} revision={navidromeConfiguration.revision} />
                : <NavidromeView playbackStatus={playbackStatus} key={`${playerNavigation?.revision}:${playerTarget.albumId}`} embedded
                  appliance={interfaceMode === "appliance"}
                  initialAlbum={{account_id:playerTarget.accountId,id:playerTarget.albumId}} onAlbumBack={closePlayerNavigation}
                  available={isPlaybackAvailable && sourceEnabled(config,"navidrome")} />
            ) : playerTarget.view === "album" ? (
              <AlbumView
                appliance={interfaceMode === "appliance"}
                status={playbackStatus}
                key={`${playerNavigation?.revision}:${playerTarget.album.rating_key}`}
                album={playerTarget.album}
                onBack={() => playerTarget.returnToArtist
                  ? setPlayerTarget({ ...playerTarget, view: "artist", returnToArtist: false })
                  : closePlayerNavigation()}
                onSelectArtist={artist => setPlayerTarget({ ...playerTarget, artist, view: "artist", returnToArtist: false })}
                onToggleFavorite={refreshPlexFavorites}
                isPlaybackAvailable={isPlaybackAvailable}
              />
            ) : (
              <ArtistView
                appliance={interfaceMode === "appliance"}
                key={`${playerNavigation?.revision}:${playerTarget.artist.rating_key}`}
                artist={playerTarget.artist}
                requestIdentity={plexConnectionIdentity}
                onBack={closePlayerNavigation}
                onSelectAlbum={album => setPlayerTarget({ ...playerTarget, album, view: "album", returnToArtist: true })}
                status={playbackStatus}
                isPlaybackAvailable={isPlaybackAvailable}
              />
            )}
          </div>
        )}
        </div>
        </div>
        {nowPlayingEmbedded && <div className={analyzerOnlyHost ? "hidden" : "flex-1 min-h-0 min-w-0"} data-now-playing-embedded>
          <NowPlayingHost snapshot={{ selectedOutputName: getRememberedAudioDeviceName(config?.alsa_device), route: configuredSignalRoute(config), health: mpdHealth, playback: presentationPlayback, sourceInfo, queueArtwork }} owner={hosting.owner} embedded busy={hosting.busy} hostingError={hosting.error}
            analyzerRequested={applianceAnalyzerDemand} analyzerOnly={analyzerOnlyHost}
            onAnalyzerFrame={(data: AudioLevelFrame) => { if (applianceAnalyzerDemand) publishApplianceAnalyzerFrame(data); }}
            onAnalyzerStatus={(data: AnalyzerStatus) => { if (applianceAnalyzerDemand) publishApplianceAnalyzerStatus(data); }}
            onReady={nowPlayingHosting.hostReady} onCollapse={() => void nowPlayingHosting.collapse()} onDetach={() => void nowPlayingHosting.detach()}
            onOpenAudioSettings={() => {
              if (!configSaveInProgressRef.current) { setSettingsInitialPage("audio"); setShowSettings(true); }
            }}
            onNavigate={view => void navigateFromNowPlaying(view)} />
        </div>}
        {interfaceMode === "appliance" && appliancePage !== "player" && <ApplianceMiniPlayer
          status={presentationPlayback}
          health={mpdHealth}
          onOpenPlayer={() => setAppliancePage("player")}
          onOpenQueue={() => setShowQueue(true)}
        />}
        </div>
      </div>

      {!nowPlayingEmbedded && applianceBusyNotice && (
        <p role="alert" className="px-6 py-2 text-xs text-[color:var(--theme-fg-error,var(--color-red-200))]">
          {t(applianceBusyNotice.key, applianceBusyNotice.values)}
        </p>
      )}
      {queueCachePreserved && !queueCacheNoticeDismissed && (
        <div className="flex items-center justify-between gap-3 border-t border-[color:var(--theme-border-soft,#383838)] px-4 py-2 text-xs" data-queue-cache-notice>
          <span role="status">{t("player.queueCachePreserved")}</span>
          <button type="button" className="rounded border px-3 py-1" onClick={() => setQueueCacheNoticeDismissed(true)}>
            {t("player.queueCacheDismiss")}
          </button>
        </div>
      )}
      {(startupQueue === "partial" || startupQueue === "failed") && (
        <p role={startupQueue === "failed" ? "alert" : "status"} className="border-t px-4 py-2 text-xs">
          {t(startupQueue === "failed" ? "player.savedQueueRestoreFailed" : "player.savedQueuePartiallyRestored")}
        </p>
      )}
      {(startupPlayback !== "ready" || (mpdHealth.state === "unavailable" && config && !config.first_run)) && (
        <div className="flex items-center justify-between gap-3 border-t border-[color:var(--theme-border-soft,#383838)] px-4 py-2 text-xs">
          <span role={startupPlayback === "restoring" ? "status" : "alert"}>
            {t(startupPlayback === "restoring" ? "player.startupRestoring"
              : mpdHealth.state === "unavailable" ? "player.engineUnavailable" : "player.audioOutputUnconfirmed")}
          </span>
          {startupPlayback === "recovery_required" && (
            <button type="button" className="rounded border px-3 py-1" onClick={() => void retryAudioStartup()}>
              {t("player.startupRetry")}
            </button>
          )}
        </div>
      )}
      {!nowPlayingEmbedded && !showSettings && startupPlayback === "ready" && (audioModeRequest || audioModeError) &&
        <div className="flex items-center justify-between gap-3 border-t border-[color:var(--theme-border-soft,#383838)] px-4 py-2 text-xs">
          <span role={audioModeError ? "alert" : "status"}>{t(audioModeError ?? "audioExperience.status.changing")}</span>
          {audioModeError && <button type="button" onClick={() => setAudioModeError(null)} aria-label={t("player.dismissNavigationError")}><X size={14} /></button>}
        </div>}
      {!nowPlayingEmbedded && hosting.error && <p role="alert" className="px-6 py-2 text-xs text-[color:var(--theme-fg-error,var(--color-red-200))]">{t("nowPlaying.transitionFailed")}</p>}
      <div hidden={nowPlayingEmbedded} className={interfaceMode === "appliance" ? "hidden" : ""} data-now-playing-player-bar>
      {playerNavigationError && (
        <div role="alert" className="flex items-center justify-between gap-4 border-t border-[color:var(--theme-border-soft,#383838)] bg-[var(--theme-surface-panel,#211D14)] px-6 py-2 text-xs text-[color:var(--theme-fg-accent,#D7AD52)]">
          <span>{t("player.navigationUnavailable")}</span>
          <button type="button" onClick={() => setPlayerNavigationError(false)} aria-label={t("player.dismissNavigationError")} className="p-1"><X size={14} /></button>
        </div>
      )}

      <PlaybackRequestNotice failure={appPlayback.failure} />
      {!sqliteMode && sourceEnabled(config, "local") && <LocalWatchNotice onOpenSettings={() => { setSettingsInitialPage("local"); setShowSettings(true); }} />}
      <PlayerBar
        interactionDisabled={sqliteMode && !isPlaybackAvailable}
        route={configuredSignalRoute(config)}
        selectedOutputName={getRememberedAudioDeviceName(config?.alsa_device)}
        onOpenAudioSettings={() => {
          if (!configSaveInProgressRef.current) { setSettingsInitialPage("audio"); setShowSettings(true); }
        }}
        status={presentationPlayback}
        onArtworkLoaded={(status, image) => {
          if (!status.plex_image) localPlaybackThumbnail.capture(status.current_media, image,
            () => (image.currentSrc || image.src) === status.thumb);
        }}
        onArtworkFailed={(status, source) => localPlaybackThumbnail.forget(status.current_media, source)}
        sourceInfo={sourceInfo}
        health={mpdHealth}
        onOpenNowPlaying={showNowPlaying}
        onToggleQueue={() => setShowQueue(!showQueue)}
        isQueueOpen={showQueue}
        onNavigateToArtist={playerSourceKind === "upnp" ? undefined : () => navigateFromPlayer("artist")}
        onNavigateToAlbum={playerSourceKind === "upnp" ? undefined : () => navigateFromPlayer("album")}
      />
      </div>
      {(configSavePhase || configSaveNotice) && (
        <div
          role={configSaveNotice?.kind === "error" || configSaveNotice?.kind === "warning" ? "alert" : "status"}
          aria-live={configSaveNotice?.kind === "error" ? "assertive" : "polite"}
          className="fixed bottom-[var(--player-compact-height,112px)] right-6 z-40 max-h-[60vh] max-w-sm overflow-y-auto rounded-lg border border-[color:var(--theme-border-soft,#383838)] bg-[var(--theme-surface-panel,#1D1D1D)] p-4 text-xs text-[color:var(--theme-fg-primary,#ffffff)] shadow-xl"
        >
          <div className="flex items-start gap-2">
            {configSavePhase ? (
              <RefreshCw size={16} className="shrink-0 animate-spin text-[color:var(--theme-fg-accent,#E5A00D)]" />
            ) : configSaveNotice?.kind === "success" ? (
              <CheckCircle2 size={16} className="shrink-0 text-[color:var(--theme-fg-success,#4BB543)]" />
            ) : (
              <CircleAlert size={16} className={`shrink-0 ${configSaveNotice?.kind === "warning" ? "text-[color:var(--theme-fg-accent,var(--color-amber-300))]" : "text-[color:var(--theme-fg-error,var(--color-red-400))]"}`} />
            )}
            <div className="min-w-0 flex-1">
              <div className="font-semibold">
                {configSavePhase === "local" ? t(localSavePhase === "preparing" ? "settings.preparingLibrary"
                  : localSavePhase === "removing" ? "settings.removingLibrary"
                  : localSavePhase === "validating" ? "settings.validatingLibrary" : "settings.updatingLibrary")
                  : configSavePhase === "other" ? t("settings.savingSettings")
                  : configSaveNotice?.positionNotRestored ? t("settings.outputPositionNotRestored")
                  : configSaveNotice?.kind === "success" ? t("settings.libraryUpdateSucceeded")
                  : configSaveNotice?.initialPreparationFailed ? t("settings.initialLibraryFailed")
                  : configSaveNotice?.uncertain ? t("settings.librarySaveUncertain")
                  : configSaveNotice?.refusal === "fullRescan" ? t("settings.fullIndexRequired")
                  : configSaveNotice?.refusal === "overlap" ? t("settings.localFolderOverlap")
                  : configSaveNotice?.refusal === "planChanged" ? t("settings.libraryChangedBeforeSave")
                  : configSaveNotice?.refusal === "queueChanged" ? t("settings.queueClearStale")
                  : configSaveNotice?.refusal === "queueCheckRequired" ? t("settings.queueClearCheckRequired")
                  : t("settings.libraryUpdateFailed")}
              </div>
              {configSavePhase === "local" && (localSavePhase === "preparing" || localSavePhase === "indexing") && <div className="mt-1 text-[color:var(--theme-fg-secondary,#999999)]">{t("settings.indexingMayTakeTime")}</div>}
              {configSaveNotice?.kind === "error" && (
                <div className="mt-1 whitespace-pre-wrap break-words text-[color:var(--theme-fg-error,var(--color-red-300))]">
                  {configSaveNotice.refusal && <div>{t("settings.noChangesApplied")}</div>}
                  {configSaveNotice.refusal === "fullRescan" && <div className="mt-1">{t("settings.fullIndexNotStarted")}</div>}
                  {(configSaveNotice.refusal === "queueChanged" || configSaveNotice.refusal === "queueCheckRequired") && <div className="mt-1">{t("settings.queueClearRecheck")}</div>}
                  {configSaveNotice.detail && <details className="mt-2">
                    <summary className="cursor-pointer">{t("libraryRecovery.details")}</summary>
                    <div className="mt-1">{configSaveNotice.detail}</div>
                  </details>}
                  {configSaveNotice.statusUnavailable && <div>{t("settings.librarySaveStatusUnavailable")}</div>}
                  {configSaveNotice.stagingCleanupFailed && <div className="mt-1">{t("settings.stagingCleanupFailed")}</div>}
                  {configSaveNotice.reloadFailed && <div className="mt-1">{t("settings.confirmedConfigUnavailable")}</div>}
                </div>
              )}
            </div>
            {configSaveNotice && (
              <button type="button" onClick={() => setConfigSaveNotice(null)} aria-label={t("settings.dismissStatus")} className="shrink-0 text-[color:var(--theme-fg-secondary,#999999)] hover:text-[color:var(--theme-fg-primary,#ffffff)]">
                <X size={14} />
              </button>
            )}
          </div>
        </div>
      )}
      {playlistItems && (
        <PlaylistPickerModal
          items={playlistItems}
          title={t("playlists.addTrack")}
          onClose={() => setPlaylistItems(null)}
        />
      )}

      <QueueDrawer
        isOpen={queueTargets.drawer}
        appliance={interfaceMode === "appliance"}
        onClose={() => setShowQueue(false)}
        status={presentationPlayback}
        artworkContext={queueArtwork}
        isPlaybackAvailable={isPlaybackAvailable}
      />

      {showSettings && (
        <SettingsModal
          sqliteExperimental={sqliteMode}
          artworkCatalogReady={sqliteMode && !!config && sourceEnabled(config, "local") && !!config.online_artwork_enabled
            && localCatalog.loaded && !localCatalog.loading && !localCatalog.error
            && !localCatalog.saveBlocked && !localCatalog.mpdBusy && !localCatalog.manualCheckPlayback && !localCatalog.manualCheckArtwork}
          onSearchMissingArtwork={() => {
            localArtworkEnrichment.searchMissing(localCatalog.albums, () => {
              const current = localAlbumCatalog.getSnapshot();
              const latestConfig = configRef.current;
              return sqliteMode && !!latestConfig && !latestConfig.first_run && sourceEnabled(latestConfig, "local") && !!latestConfig.online_artwork_enabled
                && current.albums === localCatalog.albums
                && current.loaded && !current.loading && !current.error && !current.saveBlocked && !current.mpdBusy
                && !current.manualCheckPlayback && !current.manualCheckArtwork;
            });
          }}
          sqliteSources={sqliteSources}
          sqliteIndexing={sqliteIndexing}
          sqliteProgress={sqliteProgress}
          onSqliteAddFolder={addSqliteFolder}
          onSqliteVerifySource={verifySqliteSource}
          onSqliteReindexSource={reindexSqliteSource}
          onSqliteRemoveSource={removeSqliteSource}
          onSqliteCatalogChanged={refreshSqliteCatalogAfterTrashCleanup}
          initialPage={settingsInitialPage}
          interfaceMode={interfaceMode}
          onInterfaceModeChange={changeInterfaceMode}
          initialDraft={localFoldersDraft}
          initialFolderOverlap={Boolean(localFoldersDraft)}
          equalizerAvailable={mpdHealth.state === "starting" ? null : mpdHealth.state === "available"}
          equalizerShared={equalizerShared}
          onRequestEqualizerRecovery={routeRecoveryOpen && !operationalModeBusy ? () => void requestAudioMode("equalizer") : undefined}
          coordinatedAudio={coordinatedAudio ? {
            confirmed: coordinatedAudio.confirmed,
            busy: audioModeBusy,
            error: audioModeError,
            config,
            request: mode => void requestAudioMode(mode),
          } : undefined}
          equalizerRuntime={playbackStatus.shared_dsp}
          audioRoute={playbackStatus.audio_route}
          onAudioRouteConfirmed={(projection, runtime: DspSnapshot) => {
            if (!acceptsAudioRouteGeneration(projection.generation, audioRouteGenerationRef.current)) return;
            audioRouteGenerationRef.current = projection.generation;
            const next = coordinatedAudio && !projection.coordinatedMode
              ? { ...projection, coordinatedMode: { confirmed: null } } : projection;
            audioRouteSnapshotRef.current = next;
            setPlaybackStatus(previous => ({
              ...previous,
              audio_route: next,
              shared_dsp: latestEqualizerSnapshot(runtime, previous.shared_dsp),
            }));
          }}
          isPlaying={playbackStatus.state === "play"}
          outputObservation={playbackStatus.output_observation}
          onClose={() => { setShowSettings(false); setLocalFoldersDraft(null); }}
          isLibraryUpdating={playbackStatus.is_updating}
          onLibraryRescanned={() => setLocalCatalogRevision((revision) => revision + 1)}
          onSaveStarted={beginRouteSave}
          onSaveFinished={finishConfigSave}
          onSaveAccepted={(operation) => configSaveMonitorRef.current?.accepted(operation)}
          onStartLocalFoldersSave={startLocalFoldersSave}
          onSaved={handleConfigSaved}
        />
      )}

      {queueClearConfirmation && !configSavePhase && (
        <QueueClearConfirmationDialog
          onCancel={() => cancelQueueClear(queueClearConfirmation.operationId)}
          onConfirm={() => confirmQueueClear(queueClearConfirmation.operationId)}
        />
      )}

      {updateNotice && <UpdateAvailableNotice update={updateNotice} onDismiss={dismissUpdateNotice} />}
      {showAbout && <AboutModal onClose={() => setShowAbout(false)} />}
      <DirectVolumeChoiceDialog />
      <DirectDeviceDialog />
    </div></PersonalCollectionSelectionProvider>
  );
}

export default App;
