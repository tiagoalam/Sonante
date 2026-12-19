import { AlbumEditionsButton } from "./AlbumEditionsButton";
import { AlbumCatalog } from "./AlbumCatalog";
import { ApplianceLibraryToolbar } from "./appliance/ApplianceLibraryToolbar";
import { LocalCatalogReadError } from "./LocalCatalogReadError";
import { AlbumCatalogRow } from "./AlbumCatalogRow";
import { AlbumViewControls } from "./AlbumViewControls";
import { readAlbumPresentation, saveAlbumPresentation, type AlbumLayout, type AlbumPresentation } from "../utils/albumPresentation";
import { useTrackSelection } from "./TrackSelection";
import { loadLocalAlbumQueue } from "../utils/queueAlbumLoader";
import { useQueueInsertion } from "./QueueInsertionMenu";
import { localQueueTrack } from "../utils/queueActions";
import { loadQueuedAlbum } from "../utils/queueAlbumLoader";
import { usePlaybackAttempt } from "../utils/usePlaybackAttempt";
import { playbackIntentToken } from "../utils/playbackIntent";
import { listen } from "@tauri-apps/api/event";
import { canPlayLocalAlbum } from "../utils/sacdPlaybackAvailability";
import { scheduleSacdProgressReveal } from "../utils/sacdPreparationPresentation";
import { logError } from "../utils/frontendDiagnostics";
import React, { useEffect, useLayoutEffect, useMemo, useState, useRef, useSyncExternalStore } from "react";
import { createPlayerAlbumLookup, type PlayerNavigationTarget } from "../utils/playerNavigation";
import {
  Folder,
  Music2,
  Play,
  ArrowLeft,
  Disc3,
  Search,
  Grid,
  ListTree,
  Users,
  CalendarDays,
  Tags,
  Clock,
  Sparkles,
  RefreshCw,
  Heart,
  ListPlus,
  Pencil,
  Info,
  Stethoscope,
  Check,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { LocalImportPreviewSection } from "./LocalImportPreviewSection";
import { filterImportPreview, importPreviewForCatalog } from "../utils/localImportPreview";
import type { ImportArtworkCache } from "../utils/importArtworkCache";
import type { PreviewAlbum } from "../types/localImportPreview";
import { LocalItem, LocalAlbum } from "../types/local";
import type { PlaybackStatus } from "../types/audio";
import { FavoriteAlbum } from "../types/favorite";
import { audioService } from "../services/audio";
import { favoritesService } from "../services/favorites";
import { PlaylistPickerModal } from "./PlaylistPickerModal";
import type { NewPlaylistItem } from "../types/playlist";
import { flattenAlbumDiscs, type AlbumDiscTracks } from "../utils/localAlbumDiscs";
import { localAlbumCatalog } from "../utils/localAlbumCatalogSession";
import { confirmedCatalogPlaybackAllowed, emptyLocalAlbumCatalogState, refreshCatalogAfterSuccessfulCheck, localCatalogActivity, canRetryLocalCatalog, localCatalogPresentationAlbums } from "../utils/localAlbumCatalog";
import { albumLocationSources } from "../utils/localAlbumLocations";
import { localArtworkEnrichment, localArtworkResolver, localAlbumThumbnails } from "../utils/localArtworkSession";
import {
  filterLocalAlbumsByScope,
  localLibrarySourceOptions,
  localLibraryPathLabel,
  localLibrarySelectorPresentation,
  reconcileLocalLibrarySourceSelection,
  validLocalLibrarySourceSelection,
} from "../utils/localLibraryScope";
import {
  isTextLocalAlbumSort,
  LOCAL_ALBUM_INDEX_BUCKETS,
  localAlbumBucketFirstIndices,
  localAlbumNavigationResetKey,
  sortLocalAlbums,
  type LocalAlbumSortMode,
} from "../utils/localAlbumNavigation";
import {
  albumsForLocalArtist,
  deriveLocalArtists,
  filterAndSortLocalArtists,
  localArtistBucketFirstIndices,
  type LocalArtistSortMode,
} from "../utils/localArtistNavigation";
import {
  deriveLocalYearNavigation,
  filterLocalAlbumsByYear,
  filterLocalAlbumsWithoutYear,
  validLocalYearSelection,
} from "../utils/localYearNavigation";
import { type VirtualAlbumGridHandle } from "./VirtualAlbumGrid";
import { VirtualList, type VirtualListHandle } from "./VirtualList";
import { AlbumArtworkPlaceholder } from "./AlbumArtworkPlaceholder";
import { ToolbarSelect } from "./ToolbarSelect";
import { LocalMetadataView } from "./LocalMetadataView";
import { LocalAlbumTagEditorModal } from "./LocalAlbumTagEditorModal";
import { LibraryDoctorModal } from "./LibraryDoctorModal";
import { libraryDoctorAvailable, sqliteLibraryDoctorAvailable, sqliteLibraryDoctorVersion } from "../utils/libraryDoctor";
import { localTagEditingAvailable } from "../utils/localTagCapabilities";
import type { DoctorReviewContext } from "../utils/libraryDoctorReview";
import { LocalFileInfoModal } from "./LocalFileInfoModal";
import { LocalTagEditorModal } from "./LocalTagEditorModal";
import type { Source as SqliteSource, SqliteIndexProgress } from "../services/sqliteLibrary";
import type { LocalTrackTags } from "../types/localTags";
import { createAlbumTracksLoader, type AlbumTracksState } from "../utils/localAlbumTracks";
import { artworkReadBlocked, type ArtworkRequest } from "../utils/localArtwork";
import { validAlbumGenre } from "../utils/albumGenres";
import { deriveLocalGenreFamilies, filterLocalAlbumsByFamily } from "../utils/localGenreFamilies";
import { AlbumGenreGrid } from "./AlbumGenreGrid";
import { LibraryActivityPanel } from "./LibraryActivityPanel";
import { readSqliteLocalSourcePreference, saveSqliteLocalSourcePreference } from "../utils/appBootstrap";
import { SourceHeader } from "./SourceHeader";
import { usePersonalCollectionSelection } from "./PersonalCollectionSelection";
import { sqliteArtworkThumbnails } from "../utils/sqliteArtworkThumbnails";
import {
  recordGridIntersection,
  recordPosterMount,
  recordPosterRender,
  recordPosterUnmount,
  type GridDiagnosticMode,
} from "../utils/gridDiagnostics";

export { localAlbumCatalog } from "../utils/localAlbumCatalogSession";

type SacdPlaybackProgress = {
  intent: string;
  state: "indexing" | "ready" | "complete" | "cancelled";
  sectorsIndexed: number;
  sectorsTotal: number;
  sourceBytesRead: number;
  restoredFromCache: boolean;
};

function getLocalAlbumCover(album: LocalAlbum, onlineEnabled: boolean | (() => boolean), libraryUpdating: boolean | (() => boolean), consumerActive: () => boolean = () => true, sqliteBacked = false, preferOriginal = false): ArtworkRequest {
  const version = localAlbumCatalog.getSnapshot().albums;
  return localArtworkResolver.resolve(album, sqliteBacked ? false : onlineEnabled, () => {
    const catalog = localAlbumCatalog.getSnapshot();
    const updating = typeof libraryUpdating === "function" ? libraryUpdating() : libraryUpdating;
    const blocked = sqliteBacked ? updating || catalog.loading || !catalog.loaded || !!catalog.error : artworkReadBlocked(updating, catalog);
    return blocked || catalog.albums !== version || !catalog.albums.includes(album);
  }, undefined, consumerActive, false, preferOriginal);
}

async function loadAlbumDiscTracks(album: LocalAlbum): Promise<AlbumDiscTracks[]> {
  return audioService.getLocalAlbumTracks(album.id);
}

const LocalAlbumCard: React.FC<{
  layout?: AlbumLayout;
  album: LocalAlbum;
  isFavorite: boolean;
  onToggleFavorite: (e: React.MouseEvent, album: LocalAlbum, cover: string | null) => void;
  onClick: () => void;
  onPlayQuick: (e: React.MouseEvent) => void;
  isPlaybackAvailable: boolean;
  onlineArtworkEnabled: boolean;
  isLibraryUpdating: boolean;
  readEnabled: boolean;
  sqliteBacked?: boolean;
  preferFullArtwork?: boolean;
  diagnosticMode?: GridDiagnosticMode;
}> = ({ layout = "grid", album, isFavorite, onToggleFavorite, onClick, onPlayQuick, isPlaybackAvailable, onlineArtworkEnabled, isLibraryUpdating, readEnabled, sqliteBacked = false, preferFullArtwork = false, diagnosticMode }) => {
  if (diagnosticMode !== undefined) recordPosterRender();
  const { t } = useTranslation();
  const sacdAlbum = album.media_kind === "sacd_iso";
  const albumCanPlay = canPlayLocalAlbum(album, isPlaybackAvailable);
  const mediaBadge = sacdAlbum
    ? t("localBrowser.sacdArea", {
        area: t(album.area_slot === "stereo" ? "localBrowser.sacdStereo" : "localBrowser.sacdMultichannel"),
        channels: album.channel_count ?? "?",
      })
    : undefined;
  const collectionSelection = usePersonalCollectionSelection();
  const collectionAlbum = sqliteBacked && (album.id.startsWith("sqlite:") || album.id.startsWith("sqlite-cue-album:"))
    ? { source: "local" as const, albumId: album.id, title: album.title, artist: album.artist }
    : null;
  const selectedForCollection = collectionAlbum ? collectionSelection.isSelected(collectionAlbum) : false;
  const artworkEnabled = layout !== "details" && diagnosticMode !== "placeholders";
  const persistedOnly = diagnosticMode === "persisted";
  const persistentSqliteAlbum = sqliteBacked && album.id.startsWith("sqlite:") && !sacdAlbum;
  const cardContext = useMemo(() => ({}), [album, readEnabled, layout]);
  const cardQueueAllowed = albumCanPlay && !sacdAlbum;
  const cardActions = useQueueInsertion(cardContext, readEnabled && cardQueueAllowed);
  const albumRequest = { track: { title: album.title, artist: album.artist, album: album.title }, scope: "album" as const, load: () => loadLocalAlbumQueue(album) };
  // A saved thumbnail is a temporary paint fallback, never proof that the
  // full-resolution album artwork has been resolved for this view.
  const [cover, setCover] = useState<string | null>(() => readEnabled && artworkEnabled && !persistedOnly
    ? localArtworkResolver.get(album.id) : null);
  const [sqliteThumbnail, setSqliteThumbnail] = useState<string | null>(() =>
    persistentSqliteAlbum ? sqliteArtworkThumbnails.get(album.id) : null);
  const [failedCover, setFailedCover] = useState<string | null>(null);

  const cardRef = useRef<HTMLDivElement>(null);
  const imageRef = useRef<HTMLImageElement>(null);
  const [visible, setVisible] = useState(false);
  const [coverChecked, setCoverChecked] = useState(false);
  const displayCover = artworkEnabled ? (readEnabled ? (persistedOnly ? (persistentSqliteAlbum ? sqliteThumbnail : null) : cover || (persistentSqliteAlbum ? sqliteThumbnail : null)) : null)
    || (!persistedOnly && !persistentSqliteAlbum && (!readEnabled || !coverChecked ? localAlbumThumbnails.get(album) : null)) : null;
  const readEnabledRef = useRef(readEnabled);
  readEnabledRef.current = readEnabled;
  const onlineEnabledRef = useRef(onlineArtworkEnabled);
  const libraryUpdatingRef = useRef(isLibraryUpdating);
  const diagnosticPosterToken = useRef<object>({});
  onlineEnabledRef.current = onlineArtworkEnabled;
  libraryUpdatingRef.current = isLibraryUpdating;

  useEffect(() => {
    if (diagnosticMode === undefined) return;
    const token = diagnosticPosterToken.current;
    recordPosterMount(token);
    return () => recordPosterUnmount(token);
  }, [album.id, diagnosticMode]);

  useEffect(() => {
    setCoverChecked(false);
    if (!readEnabled || !artworkEnabled) { setCover(null); return; }
    if (persistedOnly) {
      setCover(null);
      setSqliteThumbnail(persistentSqliteAlbum ? sqliteArtworkThumbnails.get(album.id) : null);
      return;
    }
    const unsubscribe = localArtworkResolver.subscribe(album.id, setCover);
    const persistedThumbnail = sqliteBacked && !persistentSqliteAlbum ? localAlbumThumbnails.get(album) : null;
    if (persistedThumbnail) {
      localArtworkResolver.seedPersistedLocal(album.id, persistedThumbnail);
      setCover(persistedThumbnail);
      setCoverChecked(true);
    } else {
      setCover(localArtworkResolver.get(album.id));
      setSqliteThumbnail(persistentSqliteAlbum ? sqliteArtworkThumbnails.get(album.id) : null);
    }
    return unsubscribe;
  }, [album, readEnabled, artworkEnabled, sqliteBacked, persistentSqliteAlbum, persistedOnly]);

  useEffect(() => {
    if (!artworkEnabled) return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (diagnosticMode !== undefined) recordGridIntersection();
        if (entries[0].isIntersecting) {
          setVisible(true);
          observer.disconnect();
        }
      },
      { rootMargin: "150px" }
    );

    if (cardRef.current) {
      observer.observe(cardRef.current);
    }

    return () => {
      observer.disconnect();
    };
  }, [album.folder_path, artworkEnabled, diagnosticMode]);

  useEffect(() => {
    if (!readEnabled || !artworkEnabled || !visible) return;
    if (persistedOnly) {
      if (!persistentSqliteAlbum) { setSqliteThumbnail(null); setCoverChecked(true); return; }
      const memoryHit = sqliteArtworkThumbnails.get(album.id);
      if (memoryHit) { setSqliteThumbnail(memoryHit); setCoverChecked(true); return; }
      let active = true;
      void sqliteArtworkThumbnails.peek(album.id)
        .then(response => {
          if (!active) return;
          setSqliteThumbnail(response.status === "ready" ? response.dataUri : null);
          setCoverChecked(true);
        })
        .catch(error => {
          if (active) { setCoverChecked(true); logError("artwork.album-load", error); }
        });
      return () => { active = false; };
    }
    if (cover) return;
    if (persistentSqliteAlbum) {
      const requestId = crypto.randomUUID();
      let active = true;
      let loading = false;
      let completionArrived = false;
      let cancelOnlineRequest: (() => void) | undefined;
      let unsubscribe: (() => void) | undefined;
      const load = async () => {
        if (!active) return;
        if (loading) { completionArrived = true; return; }
        loading = true;
        let status: string | null = null;
        try {
          const response = await sqliteArtworkThumbnails.request(album.id, requestId);
          if (!active) return;
          status = response.status;
          if (response.status === "ready" && response.dataUri) {
            setSqliteThumbnail(response.dataUri);
            void sqliteArtworkThumbnails.cancel(requestId).catch(() => {});
          } else if (["missing", "invalid", "retryable", "deferred"].includes(response.status)) {
            setCoverChecked(true);
            void sqliteArtworkThumbnails.cancel(requestId).catch(() => {});
            if ((response.status === "missing" || response.status === "invalid") && onlineEnabledRef.current) {
              const onlineRequest = localArtworkResolver.resolveOnlineOnly(
                album,
                () => onlineEnabledRef.current,
                () => libraryUpdatingRef.current,
                undefined,
                () => active,
              );
              cancelOnlineRequest = onlineRequest.cancel;
              try {
                const onlineCover = await onlineRequest;
                if (active && onlineCover) setCover(onlineCover);
              } catch (error) {
                if (active) logError("artwork.album-load", error);
              } finally {
                cancelOnlineRequest = undefined;
              }
            }
          }
        } catch (error) {
          if (active) {
            setCoverChecked(true);
            logError("artwork.album-load", error);
          }
        } finally {
          loading = false;
          const shouldReload = completionArrived && status === "pending";
          completionArrived = false;
          if (active && shouldReload) void load();
        }
      };
      void sqliteArtworkThumbnails.subscribe(album.id, () => {
        if (!active) return;
        if (loading) completionArrived = true;
        else void load();
      })
        .then(stop => { if (active) { unsubscribe = stop; void load(); } else stop(); })
        .catch(error => { if (active) { setCoverChecked(true); logError("artwork.album-load", error); } });
      return () => {
        active = false;
        unsubscribe?.();
        cancelOnlineRequest?.();
        void sqliteArtworkThumbnails.cancel(requestId).catch(() => {});
      };
    }
    const persistedThumbnail = sqliteBacked ? localAlbumThumbnails.get(album) : null;
    if (persistedThumbnail) {
      localArtworkResolver.seedPersistedLocal(album.id, persistedThumbnail);
      setCover(persistedThumbnail);
      setCoverChecked(true);
      return;
    }
    let active = true;
    const version = localAlbumCatalog.getSnapshot().albums;
    const current = () => {
      const catalog = localAlbumCatalog.getSnapshot();
      const blocked = sqliteBacked
        ? libraryUpdatingRef.current || catalog.loading || !catalog.loaded || !!catalog.error
        : artworkReadBlocked(libraryUpdatingRef.current, catalog);
      return active && readEnabledRef.current && catalog.albums === version && catalog.albums.includes(album) && !blocked;
    };
    const request = getLocalAlbumCover(album, () => sqliteBacked ? false : onlineEnabledRef.current, () => libraryUpdatingRef.current,
      () => active && readEnabledRef.current, sqliteBacked);
    request
      .then((found) => {
        if (!active) return;
        if (found) { setCover(found); setCoverChecked(true); }
        else if (current()) { setCoverChecked(true); localAlbumThumbnails.forget(album, current); }
      })
      .catch((error) => logError("artwork.album-load", error));
    return () => { active = false; request.cancel(); };
  }, [album, visible, cover, onlineArtworkEnabled, isLibraryUpdating, readEnabled, artworkEnabled, sqliteBacked, persistentSqliteAlbum, persistedOnly]);

  const captureResolvedImage = (image: HTMLImageElement, trigger: "on_load" | "already_complete") => {
    if (!artworkEnabled || !readEnabled || !cover || displayCover !== cover || (image.currentSrc || image.src) !== cover) return;
    if (persistentSqliteAlbum) return;
    localAlbumThumbnails.capture(album, image, () => {
      const current = localAlbumCatalog.getSnapshot();
      return current.albums.includes(album) && (sqliteBacked
        ? !libraryUpdatingRef.current && current.loaded && !current.loading && !current.error
        : !artworkReadBlocked(libraryUpdatingRef.current, current));
    }, trigger);
  };

  // Data images may already be complete when catalog admission changes or React
  // reuses the DOM node. Such a transition does not promise another load event.
  useEffect(() => {
    const image = imageRef.current;
    if (image?.complete) captureResolvedImage(image, "already_complete");
  }, [album, cover, displayCover, readEnabled, isLibraryUpdating, persistentSqliteAlbum]);

  useEffect(() => { if (artworkEnabled && !persistentSqliteAlbum && !persistedOnly) localAlbumThumbnails.observeInitialCard(album); }, [album, artworkEnabled, persistentSqliteAlbum, persistedOnly]);

  // Upgrade only the focused carousel card. The existing resolver keeps its
  // generation checks, request sharing and bounded I/O admission.
  useEffect(() => {
    if (!preferFullArtwork || !readEnabled || !artworkEnabled || !visible) return;
    let active = true;
    const request = getLocalAlbumCover(album, () => sqliteBacked ? false : onlineEnabledRef.current,
      () => libraryUpdatingRef.current, () => active && readEnabledRef.current, sqliteBacked, true);
    void request
      .then(found => { if (active && found) setCover(found); })
      .catch(error => { if (active) logError("artwork.album-load", error); });
    return () => { active = false; request.cancel(); };
  }, [album, preferFullArtwork, visible, readEnabled, artworkEnabled, sqliteBacked, persistedOnly]);


  const artwork = displayCover && displayCover !== failedCover ? (
          <img
            src={displayCover}
            alt={album.title}
            className="w-full h-full object-cover transition-transform duration-300 group-hover:scale-105"
            loading="lazy"
            ref={imageRef}
            onLoad={event => captureResolvedImage(event.currentTarget, "on_load")}
            onError={() => setFailedCover(displayCover)}
          />
        ) : (
          <AlbumArtworkPlaceholder />
        );
  if (layout !== 'grid') return <div ref={cardRef} onContextMenu={event => { if (cardQueueAllowed) cardActions.open(event, albumRequest); }} className="relative h-full min-w-0">
    {cardQueueAllowed && cardActions.menu}{cardQueueAllowed && cardActions.notice && <div className="absolute inset-x-0 bottom-0 z-20">{cardActions.notice}</div>}
    <AlbumCatalogRow title={album.title} artist={album.artist || t("localBrowser.unknownArtist")} year={album.year} trackCount={album.track_count}
      discCount={album.discs.length} genres={album.genres} library={album.source_label} addedAt={album.added_at}
      detailed={layout==='details'} artwork={layout==='list'?artwork:undefined} favorite={isFavorite}
      mediaBadge={mediaBadge} favoriteDisabled={sacdAlbum}
      readable={readEnabled} playable={readEnabled&&albumCanPlay} onOpen={onClick} onPlay={onPlayQuick}
      onFavorite={event=>onToggleFavorite(event,album,cover)} queueAction={cardQueueAllowed ? cardActions.trigger(albumRequest) : null} />
  </div>;

  return (
    <div ref={cardRef} data-album-open data-grid-diagnostic-poster={diagnosticMode} onContextMenu={event => { if (cardQueueAllowed) cardActions.open(event, albumRequest); }} onClick={readEnabled ? onClick : undefined} aria-disabled={!readEnabled} className={`group flex flex-col relative ${readEnabled ? "cursor-pointer" : "cursor-default"}`}>
      {cardQueueAllowed && cardActions.menu}{cardQueueAllowed && cardActions.notice}
      <div className="relative aspect-square w-full rounded-lg bg-[var(--theme-surface-raised,#202020)] overflow-hidden mb-2.5 shadow-md">
        <span className="album-queue-trigger">{cardQueueAllowed ? cardActions.trigger(albumRequest) : null}</span>
        {artwork}

        {collectionSelection.enabled && collectionAlbum && <button type="button" data-theme-surface="contrast"
          aria-pressed={selectedForCollection} aria-label={t(selectedForCollection ? "collections.deselectAlbum" : "collections.selectAlbum", { title: album.title })}
          title={t(selectedForCollection ? "collections.deselectAlbum" : "collections.selectAlbum", { title: album.title })}
          onClick={event => { event.stopPropagation(); collectionSelection.toggle(collectionAlbum); }}
          className={`absolute left-2 top-2 z-20 rounded-full p-1.5 shadow backdrop-blur-xs ${selectedForCollection ? "bg-[var(--theme-control-accent,#E5A00D)] text-[color:var(--theme-control-on-accent,#000)]" : "bg-black/60 text-white/85 hover:text-white"}`}>
          {selectedForCollection ? <Check size={14} /> : <ListPlus size={14} />}
        </button>}


        <button data-theme-surface="contrast"
          onClick={(e) => onToggleFavorite(e, album, cover)}
          disabled={!readEnabled || sacdAlbum}
          className={`absolute top-2 right-2 p-1.5 rounded-full backdrop-blur-xs transition-transform active:scale-90 cursor-pointer shadow z-10 ${
            isFavorite
              ? "bg-black/60 text-[color:var(--theme-fg-accent,#E5A00D)]"
              : "bg-[var(--theme-surface-subtle,rgb(0_0_0_/_0.4))] text-[color:var(--theme-fg-secondary,rgb(255_255_255_/_0.7))] hover:text-[color:var(--theme-fg-primary,#ffffff)] opacity-0 group-hover:opacity-100"
          }`}
        >
          <Heart size={14} fill={isFavorite ? "#E5A00D" : "none"} />
        </button>

        <div data-theme-surface="contrast" className="absolute inset-0 bg-[var(--theme-surface-subtle,rgb(0_0_0_/_0.4))] opacity-0 group-hover:opacity-100 transition-opacity flex items-center justify-center">
          <button
            onClick={onPlayQuick}
            disabled={!albumCanPlay || !readEnabled}
            className="w-12 h-12 rounded-full bg-[#E5A00D] hover:bg-[#F5B01D] text-black flex items-center justify-center shadow-lg transition-transform active:scale-95 cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed"
          >
            <Play size={20} className="ml-1" fill="black" />
          </button>
        </div>
      </div>

      <span className="album-card-caption text-sm font-semibold text-[color:var(--theme-fg-primary,#ffffff)] truncate" title={album.title}>
        {album.title}
      </span>
      {mediaBadge && <span className="album-card-caption text-[10px] font-semibold text-[color:var(--theme-fg-accent,#E5A00D)] truncate mt-0.5">{mediaBadge}</span>}
      <span className="album-card-caption text-xs text-[color:var(--theme-fg-secondary,#999999)] truncate mt-0.5" title={album.artist || t("localBrowser.unknownArtist")}>
        {album.artist || t("localBrowser.unknownArtist")}
      </span>
      <span className="album-card-caption album-card-detail text-[11px] text-[color:var(--theme-fg-muted,#666666)] mt-0.5">
        {album.year ? `${album.year} • ` : ""}
        {t("localBrowser.trackCount", { count: album.track_count })}
      </span>
    </div>
  );
};

export type LocalSubview = "browser" | "metadata";
export type LocalBrowserViewMode = "albums" | "artists" | "years" | "genres" | "folders";

export interface LocalBrowserViewProps {
  subview?: LocalSubview;
  initialViewMode?: LocalBrowserViewMode;
  onSubviewChange?: (subview: LocalSubview) => void;
  initialAlbumId?: string;
  albumNavigationAvailable?: boolean;
  onAlbumNavigationBack?: () => void;
  externalBackNavigation?: boolean;
  playerTarget?: Extract<PlayerNavigationTarget, { kind: "local" }>;
  onPlayerNavigationBack?: () => void;
  importPreview?: readonly PreviewAlbum[];
  importPreviewRevision?: number | null;
  importArtworkCache?: ImportArtworkCache;
  initialArtist?: string | null;
  onClearInitialArtist?: () => void;
  catalogRefreshRevision: number;
  isPlaybackAvailable: boolean;
  isLibraryUpdating: boolean;
  onlineArtworkEnabled: boolean;
  configuredLocalFolders: readonly string[];
  windowsLibraryStatus?: React.ReactNode;
  hideWindowsCatalogActivity?: boolean;
  sqliteBacked?: boolean;
  sqliteTagEditorEarlyAccessEnabled?: boolean;
  sqliteIndexing?: boolean;
  sqliteProgress?: SqliteIndexProgress | null;
  sqliteSources?: SqliteSource[];
  sqliteSourcesLoaded?: boolean;
  sqliteActivityHidden?: boolean;
  onSqliteActivityDismiss?: (operationId: string) => void;
  onSqliteRetryInitialIndex?: () => void;
  sqliteInitialIndexRunning?: boolean;
  sqliteInitialIndexNeedsSelection?: boolean;
  onSqliteAddFolder?: () => void;
  legacySqliteSourcesPending?: number;
  onImportLegacySqliteSources?: () => void;
  onSqliteVerifySource?: (sourceId: string) => Promise<boolean>;
  onSqliteReindexSource?: (sourceId: string) => Promise<void>;
  appliance?: boolean;
  applianceSourceNavigation?: React.ReactNode;
  playbackStatus?: PlaybackStatus;
}

/** SQLite catalog state that must accompany every Local album entry point. */
export type LocalBrowserCatalogContext = Required<Pick<LocalBrowserViewProps, "sqliteBacked">>
  & Pick<LocalBrowserViewProps,
    | "sqliteTagEditorEarlyAccessEnabled"
    | "sqliteIndexing"
    | "sqliteProgress"
    | "sqliteSources"
    | "sqliteSourcesLoaded"
    | "sqliteActivityHidden"
    | "onSqliteActivityDismiss"
    | "onSqliteRetryInitialIndex"
    | "sqliteInitialIndexRunning"
    | "sqliteInitialIndexNeedsSelection"
    | "onSqliteAddFolder"
    | "legacySqliteSourcesPending"
    | "onImportLegacySqliteSources"
    | "onSqliteVerifySource"
    | "onSqliteReindexSource"
  >;

export interface LocalBrowserEntryProps extends Omit<LocalBrowserViewProps, keyof LocalBrowserCatalogContext> {
  catalogContext: LocalBrowserCatalogContext;
}

/** Keeps route callers from silently falling back to the legacy MPD catalog. */
export const LocalBrowserEntry: React.FC<LocalBrowserEntryProps> = ({ catalogContext, ...props }) =>
  <LocalBrowserView {...props} {...catalogContext} />;

export const LocalBrowserView: React.FC<LocalBrowserViewProps> = ({
  subview = "browser",
  initialViewMode = "albums",
  onSubviewChange,
  initialAlbumId,
  albumNavigationAvailable = true,
  onAlbumNavigationBack,
  externalBackNavigation = false,
  playerTarget,
  onPlayerNavigationBack,
  importPreview = [],
  importPreviewRevision = null,
  importArtworkCache,
  initialArtist,
  onClearInitialArtist,
  catalogRefreshRevision,
  isPlaybackAvailable,
  isLibraryUpdating,
  onlineArtworkEnabled,
  configuredLocalFolders,
  windowsLibraryStatus,
  hideWindowsCatalogActivity = false,
  sqliteBacked = false,
  sqliteTagEditorEarlyAccessEnabled = false,
  sqliteIndexing = false,
  sqliteProgress = null,
  sqliteSources = [],
  sqliteSourcesLoaded = false,
  sqliteActivityHidden = false,
  onSqliteActivityDismiss,
  onSqliteRetryInitialIndex,
  sqliteInitialIndexRunning,
  sqliteInitialIndexNeedsSelection,
  onSqliteAddFolder,
  legacySqliteSourcesPending = 0,
  onImportLegacySqliteSources,
  onSqliteVerifySource,
  onSqliteReindexSource,
  appliance = false,
  applianceSourceNavigation,
  playbackStatus,
}) => {
  const { t } = useTranslation();
  const localPlaybackAvailable = isPlaybackAvailable;
  const catalog = useSyncExternalStore(localAlbumCatalog.subscribe, localAlbumCatalog.getSnapshot);
  const artworkStatus = useSyncExternalStore(localArtworkEnrichment.subscribe, localArtworkEnrichment.getSnapshot);
  const albums = localCatalogPresentationAlbums(catalog);
  const openingAlbums = useMemo(() => sortLocalAlbums(albums, "album-asc"), [albums]);
  useLayoutEffect(() => { localAlbumThumbnails.setOpeningOrder(openingAlbums); }, [openingAlbums]);
  const initialAlbum = useMemo(() => initialAlbumId ? albums.find(album => album.id === initialAlbumId) ?? null : null, [initialAlbumId, albums]);
  const detailUnavailable = !!initialAlbumId && (!albumNavigationAvailable || !initialAlbum);
  const metadataMode = subview === "metadata" || detailUnavailable;
  const browserReads = useRef(!metadataMode);
  browserReads.current = !metadataMode;
  const [metadataAlbumId, setMetadataAlbumId] = useState<string | null>(playerTarget?.albumId ?? initialAlbumId ?? null);
  const playerAlbum = useMemo(() => playerTarget
    ? albums.find(item => item.id === playerTarget.albumId) ?? null : null, [playerTarget, albums]);
  const [viewMode, setViewMode] = useState<LocalBrowserViewMode>(playerTarget?.view === "artist" ? "artists" : initialViewMode);
  useEffect(() => {
    if (!playerTarget) setViewMode(initialViewMode);
  }, [initialViewMode, playerTarget]);
  // In SQLite mode, MPD update state belongs to a different catalog. Only the
  // explicit SQLite operation may show Local indexing/organization activity.
  const catalogUpdating = sqliteBacked ? sqliteIndexing : isLibraryUpdating;
  const emptyCatalogState = onSqliteRetryInitialIndex && albums.length === 0
    ? "error" : emptyLocalAlbumCatalogState(catalog, catalogUpdating);
  const catalogActivity = localCatalogActivity(catalogUpdating, catalog);
  const [albumSearch, setAlbumSearch] = useState("");
  const [selectedGenre, setSelectedGenre] = useState<string | null>(null);
  const [artistSearch, setArtistSearch] = useState("");
  const [selectedSourceId, setSelectedSourceId] = useState<string | null>(() =>
    playerAlbum?.source_id ?? initialAlbum?.source_id ?? (sqliteBacked ? readSqliteLocalSourcePreference() : null));
  const [albumPresentation, setAlbumPresentation] = useState<AlbumPresentation>(()=>readAlbumPresentation("local"));
  const changeAlbumPresentation = (next: AlbumPresentation) => { setAlbumPresentation(next); saveAlbumPresentation("local", next); };
  const gridDiagnosticsEnabled = Boolean(import.meta.env?.DEV && sqliteBacked && !metadataMode);
  const [albumSortMode, setAlbumSortMode] = useState<LocalAlbumSortMode>("album-asc");
  const [artistSortMode, setArtistSortMode] = useState<LocalArtistSortMode>("artist-asc");
  const [selectedDecade, setSelectedDecade] = useState<number | null>(null);
  const [selectedYear, setSelectedYear] = useState<number | null>(null);
  const [unknownYearSelected, setUnknownYearSelected] = useState(false);
  const [selectedAlbum, setSelectedAlbum] = useState<LocalAlbum | null>(playerTarget?.view === "album" ? playerAlbum : initialAlbum);
  const selectedAlbumIsSacd = selectedAlbum?.media_kind === "sacd_iso";
  const selectedAlbumCanPlay = selectedAlbum
    ? canPlayLocalAlbum(selectedAlbum, isPlaybackAvailable)
    : false;
  const selectedAlbumAreaLabel = selectedAlbumIsSacd
    ? t("localBrowser.sacdArea", {
        area: t(selectedAlbum.area_slot === "stereo" ? "localBrowser.sacdStereo" : "localBrowser.sacdMultichannel"),
        channels: selectedAlbum.channel_count ?? "?",
      })
    : null;
  const [albumLocations, setAlbumLocations] = useState<{
    album: LocalAlbum;
    paths: { label: string | null; absolutePath: string }[];
  } | null>(null);
  const [selectedArtist, setSelectedArtist] = useState<string | null>(playerTarget?.view === "artist" ? playerAlbum?.artist ?? null : initialArtist || null);
  const [trackState, setTrackState] = useState<AlbumTracksState>({ albumId: null, phase: "waiting", groups: [], error: null, catalogVersion: null });
  const tracksLoader = useMemo(() => createAlbumTracksLoader(createPlayerAlbumLookup(
    playerTarget, () => localAlbumCatalog.getSnapshot().albums, audioService.getLocalAlbumTracks,
  ), setTrackState, () => { if (!sqliteBacked) localAlbumCatalog.waitForMpd(); }), []);
  const catalogConfirmed = !detailUnavailable && confirmedCatalogPlaybackAllowed(catalog, isLibraryUpdating);
  // A check permits playback of confirmed tracks, not editing/inspecting a
  // generation while its writer owns it. Keep those existing guards strict.
  const catalogInspectionAllowed = !sqliteBacked && catalogConfirmed && !isLibraryUpdating && !catalog.manualCheckPlayback;
  const canDiagnoseAlbum = (albumId: string) => sqliteBacked
    ? sqliteLibraryDoctorAvailable(albumId, sqliteSources, sqliteIndexing, albums.map(album => album.id))
    : libraryDoctorAvailable(localAlbumCatalog.getSnapshot(), libraryUpdatingRef.current, albumId);
  const artworkBlocked = sqliteBacked
    ? metadataMode || sqliteIndexing || !catalog.loaded || catalog.loading || !!catalog.error
    : metadataMode || artworkReadBlocked(isLibraryUpdating, catalog);
  const tracksReady = catalogConfirmed && trackState.catalogVersion === albums && trackState.phase === "ready" && trackState.albumId === selectedAlbum?.id;
  const { tracks: albumTracks, sections: albumSections } = useMemo(
    () => flattenAlbumDiscs(tracksReady ? trackState.groups : []), [tracksReady, trackState.groups],
  );
  const isCurrentAlbumTrack = (track: LocalItem) => playbackStatus?.current_media?.kind === "local"
    && playbackStatus.current_media.uri === track.path;
  const [albumCover, setAlbumCover] = useState<string | null>(null);
  const albumGridRef = useRef<VirtualAlbumGridHandle>(null);
  const artistListRef = useRef<VirtualListHandle>(null);
  const onlineEnabledRef = useRef(onlineArtworkEnabled);
  const libraryUpdatingRef = useRef(isLibraryUpdating);
  const artworkBlockedRef = useRef(artworkBlocked);
  artworkBlockedRef.current = artworkBlocked;
  onlineEnabledRef.current = onlineArtworkEnabled && !catalog.manualCheckPlayback;
  libraryUpdatingRef.current = isLibraryUpdating;
  const initialCatalogMountHandled = useRef(false);
  const observedCatalogRefreshRevision = useRef(catalogRefreshRevision);
  const [favoriteIds, setFavoriteIds] = useState<Set<string>>(new Set());
  const [playlistItems, setPlaylistItems] = useState<NewPlaylistItem[] | null>(null);
  const [tagEditorAlbum, setTagEditorAlbum] = useState<LocalAlbum | null>(null);
  const [doctorReviewContext, setDoctorReviewContext] = useState<DoctorReviewContext | null>(null);
  const [doctorAlbum, setDoctorAlbum] = useState<LocalAlbum | null>(null);
  const doctorSelectedAlbum = useRef<string | undefined>(undefined);
  // Keep the dialog's identity stable across Local subviews; selection is blocked while it is open.
  doctorSelectedAlbum.current = doctorAlbum?.id ?? (metadataMode ? metadataAlbumId ?? undefined : selectedAlbum?.id);
  const libraryUpdatingForTags = useRef(isLibraryUpdating);
  libraryUpdatingForTags.current = isLibraryUpdating;
  const albumTagEditingAvailable = (albumId: string) => {
    const current = localAlbumCatalog.getSnapshot();
    return localTagEditingAvailable({
      sqliteBacked,
      earlyAccessEnabled: sqliteTagEditorEarlyAccessEnabled,
      sqliteEditSupported: sqliteBacked && albums.some(album => album.id === albumId),
      detailUnavailable,
      catalogLoaded: current.loaded,
      catalogLoading: current.loading,
      catalogError: !!current.error,
      mpdBusy: current.mpdBusy,
      saveBlocked: current.saveBlocked,
      manualCheckPlayback: !!current.manualCheckPlayback,
      libraryUpdating: libraryUpdatingForTags.current,
      albumPresent: current.albums.some((album) => album.id === albumId),
    });
  };
  const [tagEditorTrack, setTagEditorTrack] = useState<LocalItem | null>(null);
  const [fileInfoTrack, setFileInfoTrack] = useState<{ track: LocalItem; catalog: ReturnType<typeof localAlbumCatalog.getSnapshot> } | null>(null);
  const tagEditorOpen = useRef(false);
  tagEditorOpen.current = Boolean(tagEditorAlbum || tagEditorTrack || fileInfoTrack);
  const [scrollContainer, setScrollContainer] = useState<HTMLDivElement | null>(null);
  const diagnosticGridMode = gridDiagnosticsEnabled && !selectedAlbum && !selectedArtist && viewMode === "albums"
    && albumPresentation.layout === "grid"
    ? "normal" : undefined;

  const [currentPath, setCurrentPath] = useState<string>("");
  const [items, setItems] = useState<LocalItem[]>([]);
  const [loadingFolders, setLoadingFolders] = useState<boolean>(false);
  const [folderCover, setFolderCover] = useState<string | null>(null);

  useEffect(() => {
    let isMounted = true;
    favoritesService
      .getFavorites()
      .then((favs) => {
        if (isMounted) {
          setFavoriteIds(new Set(favs.filter((f) => f.source === "local").map((f) => f.id)));
        }
      })
      .catch(error => logError("favorites.load", error));

    return () => {
      isMounted = false;
    };
  }, [sqliteBacked]);

  useEffect(() => {
    if (!initialCatalogMountHandled.current) {
      initialCatalogMountHandled.current = true;
      // A player destination uses the already loaded catalogue; it must not rebuild it.
      if (initialAlbumId) return;
      // Artist destinations also come from the shared catalog. Load only if
      // missing, preserving the same readiness and source-admission checks.
      if (initialArtist) {
        localAlbumCatalog.ensureLoaded(isLibraryUpdating, isPlaybackAvailable);
        return;
      }
      if (metadataMode && localAlbumCatalog.getSnapshot().loaded) return;
      if (!playerTarget) localAlbumCatalog.setUpdating(isLibraryUpdating, true);
    }
  }, []);

  useEffect(() => {
    localAlbumCatalog.setUpdating(isLibraryUpdating);
  }, [isLibraryUpdating]);

  useEffect(() => {
    if (observedCatalogRefreshRevision.current === catalogRefreshRevision) return;
    observedCatalogRefreshRevision.current = catalogRefreshRevision;
    localAlbumCatalog.requestRefresh();
  }, [catalogRefreshRevision]);

  useEffect(() => {
    if (!sqliteBacked && !artworkBlocked && !initialAlbumId) {
      localArtworkEnrichment.setCatalog(catalog.albums);
    }
  }, [catalog.albums, artworkBlocked, initialAlbumId, sqliteBacked]);

  useEffect(() => {
    if (!selectedAlbum || metadataMode) return;
    const persistedThumbnail = sqliteBacked ? localAlbumThumbnails.get(selectedAlbum) : null;
    if (persistedThumbnail) localArtworkResolver.seedPersistedLocal(selectedAlbum.id, persistedThumbnail);
    const cached = persistedThumbnail ?? localArtworkResolver.get(selectedAlbum.id);
    setAlbumCover(cached);
    return localArtworkResolver.subscribe(selectedAlbum.id, setAlbumCover);
  }, [selectedAlbum, metadataMode, sqliteBacked]);

  useEffect(() => {
    if (!selectedAlbum || artworkBlocked) return;
    const persistedThumbnail = sqliteBacked ? localAlbumThumbnails.get(selectedAlbum) : null;
    if (persistedThumbnail) {
      localArtworkResolver.seedPersistedLocal(selectedAlbum.id, persistedThumbnail);
      setAlbumCover(persistedThumbnail);
      return;
    }
    let active = true;
    const request = getLocalAlbumCover(selectedAlbum, () => sqliteBacked ? false : onlineEnabledRef.current,
      () => artworkBlockedRef.current, () => active && browserReads.current, sqliteBacked);
    void request
      .then(cover => { if (active && cover) setAlbumCover(cover); })
      .catch(error => logError("artwork.album-load", error));
    return () => { active = false; request.cancel(); };
  }, [selectedAlbum, artworkBlocked, sqliteBacked]);

  useEffect(() => {
    if (initialArtist) {
      setSelectedArtist(initialArtist);
      setSelectedAlbum(null);
      setViewMode("artists");
    }
  }, [initialArtist]);

  useEffect(() => {
    if (!playerTarget) return;
    const album = playerAlbum;
    if (!album) {
      // Keep an in-flight batch and its results mounted until the user closes the editor.
      if (!tagEditorAlbum && !tagEditorTrack && !fileInfoTrack && !doctorAlbum && !metadataMode) onPlayerNavigationBack?.();
      return;
    }
    if (!browserReads.current) return;
    setSelectedSourceId(album.source_id ?? null);
    setSelectedAlbum(playerTarget.view === "album" ? album : null);
    setSelectedArtist(playerTarget.view === "artist"
      ? playerTarget.artistName && album.artist_names?.includes(playerTarget.artistName)
        ? playerTarget.artistName : album.artist
      : null);
    setViewMode(playerTarget.view === "artist" ? "artists" : "albums");
  }, [playerTarget, playerAlbum, tagEditorAlbum, fileInfoTrack]);

  useEffect(() => {
    if (sqliteBacked || !selectedAlbum || !catalog.loaded || metadataMode || albumLocations?.album === selectedAlbum) return;
    let active = true;
    const album = selectedAlbum;
    const sources = albumLocationSources(album);
    void Promise.allSettled(
      sources.map((source) => audioService.resolveLocalLibraryPath(source.path)),
    ).then((results) => {
      if (!active) return;
      const paths = results.flatMap((result, index) => {
        if (result.status === "rejected") {
          logError("local.album-location", result.reason);
          return [];
        }
        return [{ label: sources[index].label, absolutePath: result.value }];
      });
      setAlbumLocations({ album, paths });
    });
    return () => {
      active = false;
    };
  }, [selectedAlbum, metadataMode, catalog.loaded, sqliteBacked]);

  useEffect(() => {
    let active = true;
    if (!sqliteBacked && !metadataMode && viewMode === "folders") {
      setLoadingFolders(true);
      audioService.listLocalDirectory(currentPath)
        .then((data) => {
          if (active) setItems(data);
        })
        .catch(error => { if (active) logError("local.directory-list", error); })
        .finally(() => { if (active) setLoadingFolders(false); });
    }
    return () => { active = false; };
  }, [currentPath, viewMode, metadataMode, sqliteBacked]);

  useEffect(() => { setFolderCover(null); }, [currentPath]);
  useEffect(() => {
    if (sqliteBacked || viewMode !== "folders" || artworkBlocked) return;
    let active = true;
    const version = catalog.albums;
    void audioService.getLocalCover(currentPath).then(cover => {
      const currentCatalog = localAlbumCatalog.getSnapshot();
      if (active && currentCatalog.albums === version && !artworkReadBlocked(libraryUpdatingRef.current, currentCatalog)) setFolderCover(cover);
    }).catch(error => logError("artwork.folder-load", error));
    return () => { active = false; };
  }, [currentPath, viewMode, artworkBlocked, catalog.albums, sqliteBacked]);

  const handleToggleFavoriteLocal = async (e: React.MouseEvent, album: LocalAlbum, cov: string | null) => {
    e.stopPropagation();
    if (album.media_kind === "sacd_iso") return;
    const current = localAlbumCatalog.getSnapshot();
    if (!current.loaded || !current.albums.includes(album)) return;
    const favItem: FavoriteAlbum = {
      id: sqliteBacked ? album.id : album.folder_path,
      source: "local",
      title: album.title,
      artist: album.artist,
      year: album.year,
      thumb: sqliteBacked ? null : cov,
      path_or_key: album.folder_path,
      exists: true,
    };
    try {
      const added = await favoritesService.toggleFavorite(favItem);
      setFavoriteIds((prev) => {
        const next = new Set(prev);
        const id = sqliteBacked ? album.id : album.folder_path;
        if (added) next.add(id);
        else next.delete(id);
        return next;
      });
    } catch (err) {
      logError("local.favorite-toggle", err);
    }
  };

  const isLocalAlbumFavorite = (album: LocalAlbum) => favoriteIds.has(sqliteBacked ? album.id : album.folder_path);

  const handleSelectAlbum = async (album: LocalAlbum) => {
    if (!localAlbumCatalog.getSnapshot().loaded) return;
    setSelectedAlbum(album);
    setAlbumLocations(null);
    setAlbumCover(null);
  };

  useEffect(() => {
    if (metadataMode) return;
    if (trackState.phase === "ready" && trackState.albumId === selectedAlbum?.id && trackState.catalogVersion === albums && catalogConfirmed) return;
    const exists = selectedAlbum && albums.some(album => album.id === selectedAlbum.id);
    tracksLoader.select(exists ? selectedAlbum.id : null, catalogConfirmed, albums);
    return () => tracksLoader.cancel();
  }, [selectedAlbum?.id, albums, catalogConfirmed, tracksLoader, metadataMode]);

  useEffect(() => {
    if (!selectedAlbum) return;
    const refreshedAlbum = albums.find((album) => album.id === selectedAlbum.id);
    if (!refreshedAlbum) {
      setSelectedAlbum(null);
    } else if (refreshedAlbum !== selectedAlbum) {
      void handleSelectAlbum(refreshedAlbum);
    }
  }, [albums]);

  // Feedback belongs to one attempt in one Local view; old replies cannot
  // reappear after navigation, a new attempt or unmount.
  const playbackContext = useMemo(() => ({}), [
    subview, viewMode, currentPath, selectedAlbum?.id, selectedArtist, selectedSourceId,
    selectedGenre, selectedDecade, selectedYear, unknownYearSelected, albumSearch, artistSearch,
    initialAlbumId, playerTarget, albums, catalogRefreshRevision, configuredLocalFolders,
    localPlaybackAvailable, catalogConfirmed,
  ]);
  const localPlayback = usePlaybackAttempt(playbackContext, "local.album-play");
  const runLocalPlayback = localPlayback.run;
  const playbackFailure = localPlayback.failure;
  const [sacdPlaybackProgress, setSacdPlaybackProgress] = useState<SacdPlaybackProgress | null>(null);
  const [sacdProgressVisible, setSacdProgressVisible] = useState(false);
  const sacdProgressIntent = useRef<string | null>(null);
  const sacdProgressTimer = useRef<(() => void) | null>(null);
  useEffect(() => {
    if (!sqliteBacked) return;
    let live = true;
    let unlisten = () => {};
    void listen<SacdPlaybackProgress>("sacd-playback-progress", event => {
      if (live && event.payload.intent === sacdProgressIntent.current) setSacdPlaybackProgress(event.payload);
    }).then(stop => { if (live) unlisten = stop; else stop(); }).catch(() => {});
    return () => { live = false; unlisten(); };
  }, [sqliteBacked]);
  useEffect(() => {
    sacdProgressIntent.current = null;
    setSacdPlaybackProgress(null);
    setSacdProgressVisible(false);
    sacdProgressTimer.current?.();
    sacdProgressTimer.current = null;
    return () => {
      sacdProgressTimer.current?.();
      sacdProgressTimer.current = null;
    };
  }, [playbackContext]);
  const queueActions = useQueueInsertion(playbackContext, selectedAlbumCanPlay && !selectedAlbumIsSacd && catalogConfirmed && !isLibraryUpdating && !catalog.manualCheckPlayback);
  const selectableTracks = useMemo(() => selectedAlbum
    ? albumTracks.map(track => localQueueTrack(track, selectedAlbum, albumCover)) : [], [selectedAlbum, albumTracks, albumCover]);
  const selection = useTrackSelection(playbackContext, selectableTracks,
    Boolean(selectedAlbum && tracksReady && selectedAlbumCanPlay && !selectedAlbumIsSacd && catalogConfirmed && !isLibraryUpdating && !catalog.manualCheckPlayback));
  const queueRequest = (track: LocalItem, album?: LocalAlbum | null) => ({
    track: localQueueTrack(track, album, album ? albumCover : folderCover),
    album: album && tracksReady ? async () => albumTracks.map(item => localQueueTrack(item, album, albumCover)) : () => loadQueuedAlbum(localQueueTrack(track, album)),
  });

  const handlePlayEntireAlbum = (album: LocalAlbum, trackItems?: LocalItem[], startIdx = 0, explicitSelection = false) => runLocalPlayback(async intent => {
    if (!canPlayLocalAlbum(album, isPlaybackAvailable) || !catalogConfirmed || (trackItems && !tracksReady)) return;
    const files = trackItems ?? flattenAlbumDiscs(await loadAlbumDiscTracks(album)).tracks;
    const cov = (selectedAlbum?.id === album.id ? albumCover : null)
      || (sqliteBacked ? localAlbumThumbnails.get(album) : null)
      || (sqliteBacked ? null : await localArtworkResolver.resolveLocalOnly(album, () => artworkReadBlocked(libraryUpdatingRef.current, localAlbumCatalog.getSnapshot())).catch(error => {
      // Optional artwork must not reject a valid playback request when the
      // catalog writer owns its read scope. Native music/queue errors still fail.
      logError("local.album-artwork", error);
      return null;
    }));
    const currentCatalog = localAlbumCatalog.getSnapshot();
    if (currentCatalog.albums !== albums || !confirmedCatalogPlaybackAllowed(currentCatalog, libraryUpdatingRef.current)) return;
    const meta = files.map((f) => sqliteBacked ? localQueueTrack(f, album, cov) : ({
      title: f.title || f.name,
      artist: f.artist || album.artist,
      album: f.album || album.title,
      thumb: cov,
      uri: f.path,
      duration: f.duration,
    }));
    if (meta.length > 0) {
      const isSacd = meta.some(track => track.media_locator?.kind === "local" && track.media_locator.uri.startsWith("sqlite-sacd://"));
      let progressIntent: string | null = null;
      if (isSacd) {
        progressIntent = await playbackIntentToken(intent);
        if (progressIntent) {
          sacdProgressIntent.current = progressIntent;
          setSacdProgressVisible(false);
          setSacdPlaybackProgress({ intent: progressIntent, state: "indexing", sectorsIndexed: 0, sectorsTotal: 0, sourceBytesRead: 0, restoredFromCache: false });
          sacdProgressTimer.current?.();
          sacdProgressTimer.current = scheduleSacdProgressReveal(() => {
            if (sacdProgressIntent.current === progressIntent) setSacdProgressVisible(true);
          });
        }
      }
      try { await audioService.playTracks(meta, startIdx, intent, explicitSelection); }
      finally {
        if (progressIntent && sacdProgressIntent.current === progressIntent) {
          sacdProgressIntent.current = null;
          sacdProgressTimer.current?.();
          sacdProgressTimer.current = null;
          setSacdProgressVisible(false);
          setSacdPlaybackProgress(null);
        }
      }
    }
  });

  const formatDuration = (secs?: number) => {
    if (!secs || isNaN(secs)) return "--:--";
    const m = Math.floor(secs / 60);
    const s = Math.floor(secs % 60);
    return `${m}:${s.toString().padStart(2, "0")}`;
  };

  const toPlaylistItem = (
    track: LocalItem,
    fallbackAlbum?: LocalAlbum,
  ): NewPlaylistItem => ({
    media_locator: { kind: "local", uri: track.path },
    metadata: {
      title: track.title || track.name,
      artist: track.artist || fallbackAlbum?.artist || "",
      album: track.album || fallbackAlbum?.title || "",
      duration: track.duration,
    },
  });

  const handleLocalTagsSaved = (path: string, tags: LocalTrackTags) => {
    const updateTrack = (track: LocalItem): LocalItem => track.path === path
      ? {
          ...track,
          title: tags.title ?? undefined,
          artist: tags.artist ?? undefined,
          album: tags.album ?? undefined,
        }
      : track;
    setTrackState(current => ({ ...current, groups: current.groups.map(group => ({ ...group, tracks: group.tracks.map(updateTrack) })) }));
    setItems((current) => current.map(updateTrack));
    setTagEditorTrack((current) => current ? updateTrack(current) : null);
  };

  const [checkingLibrary, setCheckingLibrary] = useState(false);
  const [checkFeedback, setCheckFeedback] = useState<{scope: string; kind: "updated" | "unchanged" | "failed" | "unconfirmed" | "other-source-unavailable"} | null>(null);
  useEffect(() => {
    if (!checkFeedback || typeof window === "undefined") return;
    const feedback = checkFeedback;
    const timer = window.setTimeout(() => setCheckFeedback(current => current === feedback ? null : current), 30_000);
    return () => window.clearTimeout(timer);
  }, [checkFeedback]);
  const libraryCheckInFlight = useRef(false);
  const browserMounted = useRef(true);
  useEffect(() => { browserMounted.current = true; return () => { browserMounted.current = false; }; }, []);

  const sourceOptions = useMemo(() => sqliteBacked
    ? sqliteSources.map(source => ({ id: `sqlite-${source.id}`, label: source.displayName }))
    : localLibrarySourceOptions(albums), [albums, sqliteBacked, sqliteSources]);
  const libraryPresentation = sqliteBacked
    ? sourceOptions.length === 0 ? { mode: "empty" as const }
      : sourceOptions.length === 1 ? { mode: "single" as const, label: sourceOptions[0].label }
        : { mode: "multiple" as const }
    : localLibrarySelectorPresentation(configuredLocalFolders);
  const librarySelectOptions = useMemo(() => [
    { value: "", label: t("localBrowser.allLibraries") },
    ...sourceOptions.map((source) => {
      const catalogSource = sqliteBacked ? sqliteSources.find(item => `sqlite-${item.id}` === source.id) : undefined;
      return { value: source.id, label: catalogSource
        ? `${source.label} · ${catalogSource.trackCount} ${t("sqliteLibrary.sourceTrackCount")}` : source.label };
    }),
  ], [sourceOptions, sqliteBacked, sqliteSources, t]);
  const localAlbumSortOptions = useMemo(() => [
    { value: "album-asc", label: t("localBrowser.sortAlbumAsc") },
    { value: "album-desc", label: t("localBrowser.sortAlbumDesc") },
    { value: "artist-asc", label: t("localBrowser.sortArtistAsc") },
    { value: "artist-desc", label: t("localBrowser.sortArtistDesc") },
    { value: "year-newest", label: t("localBrowser.sortYearNewest") },
    { value: "year-oldest", label: t("localBrowser.sortYearOldest") },
    { value: "added-newest", label: t("localBrowser.sortAddedNewest") },
    { value: "added-oldest", label: t("localBrowser.sortAddedOldest") },
  ], [t]);
  const localArtistSortOptions = useMemo(() => [
    { value: "artist-asc", label: t("localBrowser.sortArtistAsc") },
    { value: "artist-desc", label: t("localBrowser.sortArtistDesc") },
  ], [t]);
  const activeSourceId = sqliteBacked && !sqliteSourcesLoaded
    ? null
    : validLocalLibrarySourceSelection(selectedSourceId, sourceOptions);
  // No source ID uses the same all-folder check as Settings. A bound ID limits discovery.
  const canSelectLibraryCheck = sqliteBacked ? sourceOptions.length > 0 : configuredLocalFolders.length > 0;
  const libraryCheckScope = JSON.stringify([configuredLocalFolders, activeSourceId]);
  const checkDisabled = checkingLibrary || !catalog.loaded || catalog.loading || catalog.saveBlocked
    || catalog.mpdBusy || !!catalog.error || (!sqliteBacked && isLibraryUpdating) || (!sqliteBacked && !isPlaybackAvailable)
    || (sqliteBacked && !activeSourceId)
    || (sqliteBacked && sqliteIndexing)
    || !!(tagEditorAlbum || tagEditorTrack || doctorAlbum || fileInfoTrack);
  const artworkProgressVisible = artworkStatus.active || artworkStatus.outcome !== "idle";
  const artworkProcessed = artworkStatus.total > 0
    ? Math.min(artworkStatus.processed, artworkStatus.active ? Math.max(0, artworkStatus.total - 1) : artworkStatus.total)
    : 0;
  const artworkProgress = viewMode === "albums" && (
    <div role="status" aria-label={t("artwork.progressLabel")} aria-live={artworkProgressVisible ? "polite" : "off"} aria-atomic="false"
      aria-hidden={!artworkProgressVisible} className={`ml-auto flex h-9 w-32 shrink-0 flex-col justify-center overflow-hidden sm:w-52${artworkProgressVisible ? "" : " invisible"}`}>
      <div className="flex min-w-0 items-center justify-end gap-1 whitespace-nowrap text-[9px] leading-3 tabular-nums">
        <Search size={11} aria-hidden="true" className="shrink-0 text-[color:var(--theme-fg-accent,#E5A00D)]" />
        <span className="shrink-0 text-[color:var(--theme-fg-secondary,#BBBBBB)]">
          {artworkStatus.active
            ? artworkStatus.total > 0 ? t("artwork.progressCount", { processed: artworkProcessed, total: artworkStatus.total }) : t("artwork.progressLabel")
            : artworkStatus.outcome === "completed" ? t("artwork.progressCompleted", { processed: artworkStatus.processed, total: artworkStatus.total })
              : artworkStatus.outcome === "partial" ? t("artwork.progressPartial", { failed: artworkStatus.failed })
                : artworkStatus.outcome === "cancelled" ? t("artwork.progressCancelled", { processed: artworkStatus.processed, total: artworkStatus.total })
                  : t("artwork.progressLabel")}
        </span>
        {artworkStatus.onlineFound > 0 && <>
          <span className="hidden shrink-0 text-[color:var(--theme-fg-muted,#777777)] sm:inline">
            {t("artwork.progressOnline", { count: artworkStatus.onlineFound })}
          </span>
          <span className="sr-only sm:hidden">
            {t("artwork.progressOnline", { count: artworkStatus.onlineFound })}
          </span>
        </>}
      </div>
      <div className={`mt-1 h-1 w-full overflow-hidden rounded-full bg-[var(--theme-surface-raised,#1E1E1E)]${artworkStatus.total > 0 && artworkProgressVisible ? "" : " invisible"}`}>
        {artworkStatus.total > 0 && artworkProgressVisible && <div role="progressbar" aria-label={t("artwork.progressBarLabel")}
          aria-valuemin={0} aria-valuemax={artworkStatus.total} aria-valuenow={artworkProcessed}
          className="h-full rounded-full bg-[color:var(--theme-fg-muted,#777777)]"
          style={{ width: `${Math.min(100, artworkProcessed / artworkStatus.total * 100)}%` }} />}
      </div>
    </div>
  );
  const handleLibraryCheck = async () => {
    if (!canSelectLibraryCheck || checkDisabled || libraryCheckInFlight.current) return;
    libraryCheckInFlight.current = true;
    const scope = libraryCheckScope;
    const source = activeSourceId ?? undefined;
    setCheckingLibrary(true);
    setCheckFeedback(null);
    try {
      const changed = sqliteBacked
        ? await onSqliteVerifySource?.(source ?? "") ?? false
        : await refreshCatalogAfterSuccessfulCheck(
            () => audioService.checkLocalLibrary(source, configuredLocalFolders), () => localAlbumCatalog.requestRefresh(),
          );
      if (browserMounted.current) setCheckFeedback({scope, kind: changed ? "updated" : "unchanged"});
    } catch (error) {
      logError("library.check-changes", error);
      if (browserMounted.current) setCheckFeedback({scope, kind:
        error === "LOCAL_INCREMENTAL_CHECK_OTHER_SOURCE_UNAVAILABLE" ? "other-source-unavailable"
          : error === "windows_library_check_unconfirmed" ? "unconfirmed" : "failed"});
    } finally {
      libraryCheckInFlight.current = false;
      if (browserMounted.current) setCheckingLibrary(false);
    }
  };
  // A successful catalog publication advances data and revision together. This
  // switches the render in one snapshot, before async partial/cache cleanup.
  const confirmedPreviewRevision = localAlbumCatalog.getConfirmedRevision();
  const visibleImportPreview = useMemo(
    () => filterImportPreview(importPreviewForCatalog(importPreview, importPreviewRevision, confirmedPreviewRevision), activeSourceId, albumSearch),
    [importPreview, activeSourceId, albumSearch, importPreviewRevision, confirmedPreviewRevision],
  );
  const scopedAlbums = useMemo(
    () => filterLocalAlbumsByScope(albums, activeSourceId, ""),
    [albums, activeSourceId],
  );
  const genreFamilyLabels = useMemo(() => ({
    brazilian: t("localGenreFamilies.brazilian"),
    classical: t("localGenreFamilies.classical"),
    metal: t("localGenreFamilies.metal"),
    electronic: t("localGenreFamilies.electronic"),
    jazz: t("localGenreFamilies.jazz"),
    blues: t("localGenreFamilies.blues"),
    reggae: t("localGenreFamilies.reggae"),
    hipHop: t("localGenreFamilies.hipHop"),
    funkSoul: t("localGenreFamilies.funkSoul"),
    folkCountry: t("localGenreFamilies.folkCountry"),
    rock: t("localGenreFamilies.rock"),
    pop: t("localGenreFamilies.pop"),
    latin: t("localGenreFamilies.latin"),
    world: t("localGenreFamilies.world"),
    soundtrack: t("localGenreFamilies.soundtrack"),
    other: t("localGenreFamilies.other"),
  }), [t]);
  const genreOptions = useMemo(() => deriveLocalGenreFamilies(scopedAlbums,
    family => genreFamilyLabels[family]), [scopedAlbums, genreFamilyLabels]);
  const activeGenre = viewMode === "genres" ? validAlbumGenre(selectedGenre, genreOptions) : null;
  const selectedGenreSummary = genreOptions.find(genre => genre.value === activeGenre);
  const genreAlbums = useMemo(() => activeGenre === null ? [] : sortLocalAlbums(
    filterLocalAlbumsByFamily(filterLocalAlbumsByScope(scopedAlbums, null, albumSearch), activeGenre), albumSortMode),
    [scopedAlbums, albumSearch, activeGenre, albumSortMode]);
  useEffect(() => { if (selectedGenre !== activeGenre) setSelectedGenre(activeGenre); }, [selectedGenre, activeGenre]);
  const filteredAlbums = useMemo(
    () => filterLocalAlbumsByScope(scopedAlbums, null, albumSearch),
    [scopedAlbums, albumSearch],
  );
  const sortedAlbums = useMemo(
    () => albumSortMode === "album-asc" && activeSourceId === null && albumSearch === ""
      ? openingAlbums
      : sortLocalAlbums(filteredAlbums, albumSortMode),
    [openingAlbums, filteredAlbums, albumSortMode, activeSourceId, albumSearch],
  );
  const albumBucketIndices = useMemo(
    () => localAlbumBucketFirstIndices(sortedAlbums, albumSortMode),
    [sortedAlbums, albumSortMode],
  );
  const artists = useMemo(() => deriveLocalArtists(scopedAlbums), [scopedAlbums]);
  const visibleArtists = useMemo(
    () => filterAndSortLocalArtists(artists, artistSearch, artistSortMode),
    [artists, artistSearch, artistSortMode],
  );
  const artistBucketIndices = useMemo(
    () => localArtistBucketFirstIndices(visibleArtists),
    [visibleArtists],
  );
  const yearNavigation = useMemo(
    () => deriveLocalYearNavigation(scopedAlbums),
    [scopedAlbums],
  );
  const artistAlbums = useMemo(
    () => selectedArtist
      ? sortLocalAlbums(albumsForLocalArtist(scopedAlbums, selectedArtist), "album-asc")
      : [],
    [scopedAlbums, selectedArtist],
  );
  const yearAlbums = useMemo(() => {
    const selected = unknownYearSelected
      ? filterLocalAlbumsWithoutYear(scopedAlbums)
      : selectedYear !== null
        ? filterLocalAlbumsByYear(scopedAlbums, selectedYear)
        : [];
    return sortLocalAlbums(selected, "album-asc");
  }, [scopedAlbums, selectedYear, unknownYearSelected]);
  const selectedDecadeSummary = selectedDecade === null
    ? null
    : yearNavigation.decades.find((item) => item.decade === selectedDecade) ?? null;

  useEffect(() => {
    if (!catalog.loaded || catalog.loading) return;
    const nextSelection = reconcileLocalLibrarySourceSelection(
      selectedSourceId, sourceOptions, !sqliteBacked || sqliteSourcesLoaded,
    );
    if (selectedSourceId !== nextSelection) setSelectedSourceId(nextSelection);
  }, [catalog.loaded, catalog.loading, selectedSourceId, sourceOptions, sqliteBacked, sqliteSourcesLoaded]);

  useEffect(() => {
    if (!sqliteBacked || !sqliteSourcesLoaded || !catalog.loaded || catalog.loading) return;
    // A saved source can be checked only after the asynchronous source list is
    // available. Do not overwrite it with the temporary all-sources view while
    // that list is still loading.
    saveSqliteLocalSourcePreference(activeSourceId);
  }, [sqliteBacked, sqliteSourcesLoaded, catalog.loaded, catalog.loading, activeSourceId]);

  useEffect(() => {
    if (!selectedArtist || !catalog.loaded || catalog.loading) return;
    if (artistAlbums.length === 0) {
      setSelectedArtist(null);
      onClearInitialArtist?.();
    }
  }, [artistAlbums.length, catalog.loaded, catalog.loading, onClearInitialArtist, selectedArtist]);

  useEffect(() => {
    const valid = validLocalYearSelection(
      yearNavigation,
      selectedDecade,
      selectedYear,
      unknownYearSelected,
    );
    if (valid.decade !== selectedDecade) setSelectedDecade(valid.decade);
    if (valid.year !== selectedYear) setSelectedYear(valid.year);
    if (valid.unknown !== unknownYearSelected) setUnknownYearSelected(valid.unknown);
  }, [selectedDecade, selectedYear, unknownYearSelected, yearNavigation]);

  const showContextBack = Boolean(
    playerTarget
    || initialAlbumId
    || selectedAlbum
    || selectedArtist
    || selectedDecade !== null
    || selectedYear !== null
    || unknownYearSelected
    || activeGenre !== null,
  );
  const headerTitle = selectedAlbum?.title
    ?? selectedArtist
    ?? selectedGenreSummary?.label
    ?? (unknownYearSelected ? t("localBrowser.unknownYear") : null)
    ?? (selectedYear !== null ? String(selectedYear) : null)
    ?? (selectedDecade !== null ? `${selectedDecade}s` : null)
    ?? (viewMode === "albums"
      ? t("localBrowser.albumsTitle")
      : viewMode === "artists"
        ? t("localBrowser.artistsTitle")
        : viewMode === "years"
          ? t("localBrowser.yearsTitle")
          : viewMode === "genres"
            ? t("common.genresLabel")
            : t("localBrowser.foldersTitle"));
  const tabCounts = {
    albums: scopedAlbums.length, artists: artists.length, genres: genreOptions.length,
    years: yearNavigation.decades.reduce((n, decade) => n + decade.years.length, 0) + Number(yearNavigation.unknownCount > 0),
    folders: currentPath === "" ? sourceOptions.length : null,
  };
  const headerCount = selectedAlbum
    ? selectedAlbum.artist
    : selectedArtist
      ? t("localBrowser.albumsCount", { count: artistAlbums.length })
      : activeGenre !== null
        ? t("localBrowser.albumsCount", { count: genreAlbums.length })
      : selectedYear !== null || unknownYearSelected
        ? t("localBrowser.albumsCount", { count: yearAlbums.length })
        : selectedDecadeSummary
          ? t("localBrowser.albumsCount", { count: selectedDecadeSummary.albumCount })
          : viewMode === "albums"
            ? albumSearch.trim() ? t("common.filteredAlbumsCount", { count: filteredAlbums.length, total: scopedAlbums.length }) : t("localBrowser.albumsCount", { count: filteredAlbums.length })
            : viewMode === "artists"
              ? artistSearch.trim() ? t("common.filteredArtistsCount", { count: visibleArtists.length, total: artists.length }) : t("localBrowser.artistsCount", { count: visibleArtists.length })
              : viewMode === "years" || viewMode === "genres"
                ? t("localBrowser.albumsCount", { count: scopedAlbums.length })
                : localLibraryPathLabel(currentPath, sourceOptions) || t("localBrowser.root");
  const showLocalSourceHeader = !selectedAlbum && !selectedArtist && activeGenre === null
    && selectedYear === null && !unknownYearSelected && selectedDecade === null && currentPath === "";

  const handleContextBack = () => {
    if (initialAlbumId && (!selectedAlbum || selectedAlbum.id === initialAlbumId)) {
      if (!tagEditorOpen.current && !doctorAlbum) onAlbumNavigationBack?.();
      return;
    }
    if (playerTarget && ((!selectedAlbum)
      || (playerTarget.view === "album" && selectedAlbum.id === playerTarget.albumId))) {
      onPlayerNavigationBack?.();
      return;
    }
    if (selectedAlbum) {
      setSelectedAlbum(null);
    } else if (selectedArtist) {
      setSelectedArtist(null);
      onClearInitialArtist?.();
    } else if (activeGenre !== null) {
      setSelectedGenre(null);
    } else if (unknownYearSelected) {
      setUnknownYearSelected(false);
    } else if (selectedYear !== null) {
      setSelectedYear(null);
    } else if (selectedDecade !== null) {
      setSelectedDecade(null);
    }
  };

  const selectViewMode = (mode: typeof viewMode) => {
    setViewMode(mode);
    setSelectedGenre(null);
    setSelectedAlbum(null);
    setSelectedArtist(null);
    setSelectedDecade(null);
    setSelectedYear(null);
    setUnknownYearSelected(false);
    onClearInitialArtist?.();
  };

  const selectMetadataAlbum = (albumId: string) => {
    if (tagEditorOpen.current || doctorAlbum || !localAlbumCatalog.getSnapshot().albums.some(album => album.id === albumId)) return;
    setMetadataAlbumId(albumId);
  };
  const openMetadataEditor = (albumId: string) => {
    if (tagEditorOpen.current || doctorAlbum || (!sqliteBacked && localAlbumCatalog.getSnapshot() !== catalog) || !albumTagEditingAvailable(albumId)) return;
    const album = albums.find(item => item.id === albumId);
    if (!album) return;
    tagEditorOpen.current = true;
    setDoctorAlbum(null);
    setDoctorReviewContext(null);
    setTagEditorAlbum(album);
  };
  const diagnoseMetadataAlbum = (albumId: string) => {
    if (tagEditorOpen.current || doctorAlbum || (!sqliteBacked && localAlbumCatalog.getSnapshot() !== catalog)
      || !canDiagnoseAlbum(albumId)) return;
    const album = albums.find(item => item.id === albumId);
    if (album) setDoctorAlbum(album);
  };

  const isApplianceLibraryRoot = appliance && subview === "browser" && !metadataMode && !detailUnavailable
    && !selectedAlbum && !selectedArtist && currentPath === "";
  const applianceCategories = ([
    ["albums", Grid, t("localBrowser.tabAlbums")],
    ["artists", Users, t("localBrowser.tabArtists")],
    ["years", CalendarDays, t("localBrowser.tabYears")],
    ["genres", Tags, t("common.genresLabel")],
    ...(!sqliteBacked ? [["folders", ListTree, t("localBrowser.tabFolders")] as const] : []),
  ] as const).map(([mode, Icon, label]) => <button key={mode} type="button" aria-pressed={viewMode === mode}
    onClick={() => selectViewMode(mode)} className="appliance-library-category">
    <Icon size={17} aria-hidden="true" /><span>{label}{catalog.loaded && !catalog.error && tabCounts[mode] !== null
      ? <span className="ml-1 tabular-nums opacity-70">{tabCounts[mode]}</span> : null}</span>
  </button>);
  const applianceSort = viewMode === "albums" || (viewMode === "genres" && activeGenre !== null)
    ? <div className="appliance-library-sort"><ToolbarSelect value={albumSortMode} options={localAlbumSortOptions}
        onChange={nextValue => setAlbumSortMode(nextValue as LocalAlbumSortMode)} label={t("localBrowser.sortLabel")} /></div>
    : viewMode === "artists" ? <div className="appliance-library-sort"><ToolbarSelect value={artistSortMode} options={localArtistSortOptions}
        onChange={nextValue => setArtistSortMode(nextValue as LocalArtistSortMode)} label={t("localBrowser.sortLabel")} /></div> : null;
  const applianceLibrarySelection = libraryPresentation.mode === "empty" ? null : <div className="appliance-library-selection">
    <span className="appliance-library-selection-label">{t("localBrowser.libraryScope")}</span>
    {libraryPresentation.mode === "single"
      ? <span className="appliance-library-selection-value" title={libraryPresentation.label}>{libraryPresentation.label}</span>
      : <ToolbarSelect value={activeSourceId ?? ""} options={librarySelectOptions}
          onChange={nextValue => setSelectedSourceId(nextValue || null)} label={t("localBrowser.libraryScope")} className="appliance-library-selection-select" />}
  </div>;
  const applianceFilters = <>
    {(viewMode === "albums" || (viewMode === "genres" && activeGenre !== null)) && <input type="text" value={albumSearch}
      onChange={event => setAlbumSearch(event.target.value)} placeholder={t("localBrowser.filterPlaceholder")}
      aria-label={t("localBrowser.filterPlaceholder")} className="min-h-12 min-w-56 flex-1 rounded-lg border border-[color:var(--theme-border-soft,#2B2B2B)] bg-[var(--theme-surface-panel,#1A1A1A)] px-3 text-sm text-[color:var(--theme-fg-primary,#fff)] placeholder-[color:var(--theme-fg-muted,#888)] outline-none focus:border-[color:var(--theme-border-accent,#E5A00D)]" />}
    {viewMode === "artists" && <input type="text" value={artistSearch} onChange={event => setArtistSearch(event.target.value)}
      placeholder={t("localBrowser.artistSearchPlaceholder")} aria-label={t("localBrowser.artistSearchPlaceholder")}
      className="min-h-12 min-w-56 flex-1 rounded-lg border border-[color:var(--theme-border-soft,#2B2B2B)] bg-[var(--theme-surface-panel,#1A1A1A)] px-3 text-sm text-[color:var(--theme-fg-primary,#fff)] placeholder-[color:var(--theme-fg-muted,#888)] outline-none focus:border-[color:var(--theme-border-accent,#E5A00D)]" />}
    {(viewMode === "albums" || !!selectedArtist || activeGenre !== null || selectedYear !== null || unknownYearSelected) && <div className="appliance-library-filter-view-controls"><AlbumViewControls value={albumPresentation} onChange={changeAlbumPresentation} /></div>}
    {sqliteBacked && legacySqliteSourcesPending > 0 && <button type="button" onClick={onImportLegacySqliteSources} disabled={sqliteIndexing}
      title={t("sqliteLibrary.legacyImportDescription", { count: legacySqliteSourcesPending })} className="min-h-12 rounded-lg border border-[color:var(--theme-border-soft,#383838)] px-4 text-sm text-[color:var(--theme-fg-secondary,#ccc)] disabled:opacity-50">
      {t("sqliteLibrary.legacyImportButton", { count: legacySqliteSourcesPending })}</button>}
    {sqliteBacked && <button type="button" onClick={onSqliteAddFolder} disabled={sqliteIndexing}
      className="min-h-12 rounded-lg bg-[#E5A00D] px-4 text-sm font-semibold text-black disabled:opacity-50">
      {sqliteIndexing ? t("sqliteLibrary.indexing") : t("sqliteLibrary.addFolder")}</button>}
    {sqliteBacked && activeSourceId && <button type="button" disabled={sqliteIndexing || !onSqliteReindexSource}
      onClick={() => { if (onSqliteReindexSource) void onSqliteReindexSource(activeSourceId).catch(error => logError("sqlite-library.reindex", error)); }}
      className="min-h-12 rounded-lg border border-[color:var(--theme-border-soft,#383838)] px-4 text-sm text-[color:var(--theme-fg-secondary,#ccc)] disabled:opacity-50">
      {t("sqliteLibrary.reindexSource")}</button>}
    {canSelectLibraryCheck && <button type="button" onClick={handleLibraryCheck} disabled={checkDisabled} aria-busy={checkingLibrary}
      title={t(checkingLibrary ? "localBrowser.checkLibrary.checking" : activeSourceId !== null || libraryPresentation.mode === "single" ? "localBrowser.checkLibrary.help" : "localBrowser.checkLibrary.helpAll")}
      className="min-h-12 rounded-lg border border-[color:var(--theme-border-soft,#383838)] px-4 text-sm text-[color:var(--theme-fg-secondary,#ccc)] disabled:opacity-50">
      <span className="inline-flex items-center gap-2"><RefreshCw size={16} className={checkingLibrary ? "animate-spin" : ""} />{sqliteBacked ? t("sqliteLibrary.refreshLibrary") : t("localBrowser.checkLibrary.button")}</span></button>}
    {checkFeedback?.scope === libraryCheckScope && <span role="status" className="text-sm text-[color:var(--theme-fg-secondary,#bbb)]">
      {t(checkFeedback.kind === "unconfirmed" ? "windowsPort.errors.windows_library_check_unconfirmed"
        : checkFeedback.kind === "updated" ? "localBrowser.checkLibrary.updated"
        : checkFeedback.kind === "unchanged" ? "localBrowser.checkLibrary.unchanged"
        : checkFeedback.kind === "other-source-unavailable" ? "localBrowser.checkLibrary.otherSourceUnavailable" : "localBrowser.checkLibrary.failed")}</span>}
  </>;
  const sqliteActivity = <LibraryActivityPanel activity={sqliteProgress} hidden={sqliteActivityHidden}
    onDismiss={onSqliteActivityDismiss} onRetry={onSqliteRetryInitialIndex}
    retryNeedsFolder={sqliteInitialIndexNeedsSelection} />;
  const showArtworkActivity = artworkStatus.active && viewMode === "albums" && !onSqliteRetryInitialIndex
    && !sqliteInitialIndexRunning;
  const applianceStatus = sqliteBacked ? <div className="flex min-w-0 items-center gap-2 text-xs text-[color:var(--theme-fg-secondary,#bbb)]">
    {showArtworkActivity ? artworkProgress : sqliteActivity}
  </div> : windowsLibraryStatus !== undefined ? <div className="flex min-w-0 items-center gap-3 text-xs text-[color:var(--theme-fg-secondary,#bbb)]">{windowsLibraryStatus}{artworkProgress}</div>
    : artworkProgress;

  return (
    <main data-appliance-library={isApplianceLibraryRoot ? "true" : undefined}
      data-appliance-detail={appliance ? selectedAlbum ? "album" : selectedArtist ? "artist" : undefined : undefined}
      className="flex-1 flex flex-col overflow-hidden bg-[var(--theme-surface-base,#121212)] select-none">
      {queueActions.notice}{queueActions.menu}
      {detailUnavailable && <div role="status" className="space-y-3 p-6 text-sm text-[color:var(--theme-fg-secondary,#BBBBBB)]">
        <p>{t("explore.detailUnavailable")}</p>
        <button type="button" disabled={Boolean(tagEditorAlbum || tagEditorTrack || doctorAlbum || fileInfoTrack)}
          onClick={() => onAlbumNavigationBack?.()} className="rounded px-2 py-1 focus-visible:ring-1 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)]">{t("explore.back")}</button>
      </div>}
      <div className={metadataMode && !detailUnavailable ? "contents" : "hidden"}>
        <LocalMetadataView catalog={catalog} updating={isLibraryUpdating} selectedAlbumId={metadataAlbumId}
          dialogsOpen={Boolean(tagEditorAlbum || tagEditorTrack || doctorAlbum || fileInfoTrack)} onSelectAlbum={selectMetadataAlbum}
          onDiagnose={diagnoseMetadataAlbum} onReview={openMetadataEditor}
          onBack={() => { if (!tagEditorOpen.current && !doctorAlbum) onSubviewChange?.("browser"); }} />
      </div>
      <div className={metadataMode ? "hidden" : "contents"}>
      {isApplianceLibraryRoot && <ApplianceLibraryToolbar title={t("appliance.library")} count={headerCount}
        sourceNavigation={applianceSourceNavigation} librarySelection={applianceLibrarySelection} categories={applianceCategories} sort={applianceSort}
        filters={applianceFilters} status={applianceStatus} />}
      <div className={isApplianceLibraryRoot ? "hidden" : sqliteBacked
        ? "grid min-h-[84px] shrink-0 grid-cols-[minmax(0,1fr)] items-center gap-3 px-4 py-3 sm:grid-cols-[minmax(220px,1fr)_minmax(0,1.8fr)_auto] sm:gap-3 sm:px-8"
        : windowsLibraryStatus !== undefined
          ? "flex items-center justify-between gap-3 px-8 pt-8 pb-4"
          : "flex flex-wrap items-center justify-between gap-4 px-8 pt-8 pb-4"}>
        <div data-appliance-artist-hero={appliance && selectedArtist ? "true" : undefined} className="flex min-w-0 flex-1 items-center space-x-3">
          {showContextBack && !(externalBackNavigation && (initialAlbumId && (!selectedAlbum || selectedAlbum.id === initialAlbumId) || initialArtist && !selectedAlbum)) && (
            <button
              data-appliance-detail-back={appliance && (selectedAlbum || selectedArtist) ? "true" : undefined}
              onClick={handleContextBack}
              className="p-1.5 rounded-lg bg-[var(--theme-surface-raised,#1E1E1E)] border border-[color:var(--theme-border-soft,#333333)] hover:bg-[var(--theme-surface-hover,#2A2A2A)] text-[color:var(--theme-fg-primary,#ffffff)] transition-colors cursor-pointer mr-1"
              title={t("localBrowser.back")}
            >
              <ArrowLeft size={16} />
            </button>
          )}

          {appliance && selectedArtist && <div data-appliance-detail-art aria-hidden="true" className="appliance-local-artist-placeholder"><Users size={32} /></div>}
          {showLocalSourceHeader ? <div className="min-w-0 flex-1">
            <SourceHeader icon={Music2} title={t("sources.names.local")} description={t("sourceHeaders.localDescription")} meta={headerCount}
              accentClassName="text-emerald-400" />
          </div> : <div data-appliance-detail-info={appliance && (selectedAlbum || selectedArtist) ? "true" : undefined} className="min-w-0 flex-1">
            <h2 className="truncate text-2xl font-bold text-[color:var(--theme-fg-primary,#ffffff)] tracking-tight">{headerTitle}</h2>
            <p className={`${selectedAlbum || viewMode === "folders"
              ? "mt-0.5 text-xs text-[color:var(--theme-fg-muted,#888888)]"
              : "mt-1 text-sm font-medium tabular-nums text-[color:var(--theme-fg-secondary,#BBBBBB)]"} truncate`}>{headerCount}</p>
          </div>}
        </div>
        {!sqliteBacked && (windowsLibraryStatus === undefined ? artworkProgress : (
          <div className="flex min-w-0 max-w-[48%] shrink-0 items-center justify-end gap-3 sm:max-w-[55%]">
            {windowsLibraryStatus}{artworkProgress}
          </div>
        ))}
        {sqliteBacked && <div className="h-14 min-w-0 sm:h-16">
          {showArtworkActivity ? artworkProgress : sqliteActivity}
        </div>}
        {sqliteBacked && <div className="ml-auto flex max-w-full shrink-0 items-center gap-2">
          {legacySqliteSourcesPending > 0 && <button type="button" onClick={onImportLegacySqliteSources} disabled={sqliteIndexing}
            title={t("sqliteLibrary.legacyImportDescription", { count: legacySqliteSourcesPending })}
            className="max-w-44 truncate rounded-lg border border-[color:var(--theme-border-soft,#383838)] px-2.5 py-2 text-center text-[11px] font-medium text-[color:var(--theme-fg-secondary,#cccccc)] hover:bg-[var(--theme-surface-raised,#1e1e1e)] disabled:opacity-50">
            {t("sqliteLibrary.legacyImportButton", { count: legacySqliteSourcesPending })}
          </button>}
          <button type="button" onClick={onSqliteAddFolder} disabled={sqliteIndexing}
            className="w-32 shrink-0 rounded-lg bg-[#E5A00D] px-3 py-2 text-center text-xs font-semibold text-black disabled:opacity-50">
            {sqliteIndexing ? t("sqliteLibrary.indexing") : t("sqliteLibrary.addFolder")}
          </button>
        </div>}
      </div>

      {!isApplianceLibraryRoot && !selectedAlbum && !selectedArtist && (
        <div className="flex flex-wrap gap-1 border-b border-[color:var(--theme-border-soft,#222222)] px-8 pb-3">
          {([
            ["albums", Grid, t("localBrowser.tabAlbums")],
            ["artists", Users, t("localBrowser.tabArtists")],
            ["years", CalendarDays, t("localBrowser.tabYears")],
            ["genres", Tags, t("common.genresLabel")],
            ...(!sqliteBacked ? [["folders", ListTree, t("localBrowser.tabFolders")] as const] : []),
          ] as const).map(([mode, Icon, label]) => (
            <button
              key={mode}
              type="button"
              onClick={() => selectViewMode(mode)}
              className={`flex items-center space-x-1.5 rounded-md px-3 py-1.5 text-xs font-semibold transition-all cursor-pointer ${
                viewMode === mode ? "bg-[#E5A00D] text-black shadow" : "text-[color:var(--theme-fg-secondary,#999999)] hover:bg-[var(--theme-surface-raised,#1E1E1E)] hover:text-[color:var(--theme-fg-primary,#ffffff)]"
              }`}
            >
              <Icon size={14} />
              <span>{label} {catalog.loaded && !catalog.error && tabCounts[mode] !== null && <span className="tabular-nums opacity-75">({tabCounts[mode]})</span>}</span>
            </button>
          ))}
        </div>
      )}

      {!isApplianceLibraryRoot && !selectedAlbum && viewMode !== "folders" && (
        <div className="grid grid-cols-1 gap-y-2 border-b border-[color:var(--theme-border-soft,#222222)] px-4 py-3 sm:px-8">
          <div className="flex min-w-0 flex-wrap items-center gap-2.5">
          {libraryPresentation.mode !== "empty" && <div className="flex min-w-0 items-center gap-2 text-xs text-[color:var(--theme-fg-muted,#888888)]">
            <span className="shrink-0">{t("localBrowser.libraryScope")}</span>
            {libraryPresentation.mode === "single" ? (
              <span className="max-w-44 truncate text-[color:var(--theme-fg-primary,#ffffff)]" title={libraryPresentation.label}>{libraryPresentation.label}</span>
            ) : <ToolbarSelect
              value={activeSourceId ?? ""}
              options={librarySelectOptions}
              onChange={(nextValue) => setSelectedSourceId(nextValue || null)}
              label={t("localBrowser.libraryScope")}
              className="max-w-44"
            />}
            {sqliteBacked && activeSourceId && <span className="ml-1 inline-flex shrink-0 items-center gap-1">
              <button type="button" disabled={sqliteIndexing || !onSqliteReindexSource} onClick={() => {
                if (onSqliteReindexSource) void onSqliteReindexSource(activeSourceId).catch(error => logError("sqlite-library.reindex", error));
              }}
                className="rounded px-2 py-1 text-[color:var(--theme-fg-muted,#888888)] hover:text-[color:var(--theme-fg-primary,#ffffff)] disabled:opacity-50"
                title={t("sqliteLibrary.reindexSource")} aria-label={t("sqliteLibrary.reindexSource")}>{t("sqliteLibrary.reindexShort")}</button>
            </span>}
          </div>}
          {(viewMode === "albums" || (viewMode === "genres" && activeGenre !== null)) && (
            <>
              <div className="relative flex min-w-0 w-full max-w-64 flex-1 items-center sm:w-auto sm:flex-none">
                <Search size={14} className="absolute left-3 text-[color:var(--theme-fg-muted,#666666)]" />
                <input type="text" value={albumSearch} onChange={(event) => setAlbumSearch(event.target.value)} placeholder={t("localBrowser.filterPlaceholder")} className="w-full rounded-lg border border-[color:var(--theme-border-soft,#2B2B2B)] bg-[var(--theme-surface-panel,#1A1A1A)] py-1.5 pl-9 pr-3 text-xs text-[color:var(--theme-fg-primary,#ffffff)] placeholder-[color:var(--theme-fg-muted,#666666)] outline-none focus:border-[color:var(--theme-border-accent,#E5A00D)]" />
              </div>
              <div className="flex min-w-0 items-center gap-2 text-xs text-[color:var(--theme-fg-muted,#888888)]">
                <span>{t("localBrowser.sortLabel")}</span>
                <ToolbarSelect
                  value={albumSortMode}
                  options={localAlbumSortOptions}
                  onChange={(nextValue) => setAlbumSortMode(nextValue as LocalAlbumSortMode)}
                  label={t("localBrowser.sortLabel")}
                  className="max-w-44"
                />
              </div>
            </>
          )}
          {viewMode === "artists" && !selectedArtist && (
            <>
              <div className="relative flex min-w-0 w-full max-w-64 flex-1 items-center sm:w-auto sm:flex-none">
                <Search size={14} className="absolute left-3 text-[color:var(--theme-fg-muted,#666666)]" />
                <input type="text" value={artistSearch} onChange={(event) => setArtistSearch(event.target.value)} placeholder={t("localBrowser.artistSearchPlaceholder")} className="w-full rounded-lg border border-[color:var(--theme-border-soft,#2B2B2B)] bg-[var(--theme-surface-panel,#1A1A1A)] py-1.5 pl-9 pr-3 text-xs text-[color:var(--theme-fg-primary,#ffffff)] placeholder-[color:var(--theme-fg-muted,#666666)] outline-none focus:border-[color:var(--theme-border-accent,#E5A00D)]" />
              </div>
              <div className="flex min-w-0 items-center gap-2 text-xs text-[color:var(--theme-fg-muted,#888888)]">
                <span>{t("localBrowser.sortLabel")}</span>
                <ToolbarSelect
                  value={artistSortMode}
                  options={localArtistSortOptions}
                  onChange={(nextValue) => setArtistSortMode(nextValue as LocalArtistSortMode)}
                  label={t("localBrowser.sortLabel")}
                  className="max-w-44"
                />
              </div>
            </>
          )}
          {(viewMode === 'albums' || !!selectedArtist || activeGenre !== null || selectedYear !== null || unknownYearSelected) && <AlbumViewControls value={albumPresentation} onChange={changeAlbumPresentation} />}
                {canSelectLibraryCheck && <div className="ml-auto flex min-w-0 shrink-0 items-center gap-2">
            <button type="button" onClick={handleLibraryCheck} disabled={checkDisabled} aria-busy={checkingLibrary}
              title={t(checkingLibrary ? "localBrowser.checkLibrary.checking" : activeSourceId !== null || libraryPresentation.mode === "single"
                ? "localBrowser.checkLibrary.help" : "localBrowser.checkLibrary.helpAll")}
              className="inline-flex shrink-0 items-center gap-1.5 rounded px-2 py-1 text-xs text-[color:var(--theme-fg-muted,#888888)] hover:text-[color:var(--theme-fg-primary,#ffffff)] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)] disabled:cursor-default disabled:opacity-50">
              <RefreshCw size={12} aria-hidden="true" className={checkingLibrary ? "animate-spin motion-reduce:animate-none" : ""} />
              {sqliteBacked ? t("sqliteLibrary.refreshLibrary") : t("localBrowser.checkLibrary.button")}
            </button>
            {checkFeedback?.scope === libraryCheckScope && <span role="status"
              title={checkFeedback.kind === "other-source-unavailable" ? t("localBrowser.checkLibrary.otherSourceUnavailableHelp") : undefined}
              className="max-w-40 truncate text-[11px] text-[color:var(--theme-fg-muted,#888888)]">
              {t(checkFeedback.kind === "unconfirmed" ? "windowsPort.errors.windows_library_check_unconfirmed"
                : checkFeedback.kind === "updated" ? "localBrowser.checkLibrary.updated"
                : checkFeedback.kind === "unchanged" ? "localBrowser.checkLibrary.unchanged"
                : checkFeedback.kind === "other-source-unavailable" ? "localBrowser.checkLibrary.otherSourceUnavailable" : "localBrowser.checkLibrary.failed")}
            </span>}
          </div>}
          </div>
        </div>
      )}

      {!selectedAlbum && !selectedArtist && viewMode === "albums" && isTextLocalAlbumSort(albumSortMode) && (
        <nav
          aria-label={t("localBrowser.albumIndex")}
          className={isApplianceLibraryRoot ? "appliance-library-index flex items-center gap-1 overflow-x-auto px-8 py-1" : "flex flex-wrap items-center gap-1 border-b border-[color:var(--theme-border-soft,#222222)] px-8 py-2"}
        >
          {LOCAL_ALBUM_INDEX_BUCKETS.map((bucket) => {
            const index = albumBucketIndices.get(bucket);
            const available = index !== undefined;
            const label = t("localBrowser.jumpToBucket", { bucket });
            return (
              <button
                key={bucket}
                type="button"
                disabled={!available}
                title={label}
                aria-label={label}
                onClick={() => {
                  if (index !== undefined) albumGridRef.current?.scrollToIndex(index);
                }}
                className={`${isApplianceLibraryRoot ? "min-h-10 min-w-10" : "h-6 min-w-6"} rounded px-1 text-[11px] font-semibold text-[color:var(--theme-fg-secondary,#999999)] transition-colors hover:bg-[var(--theme-surface-hover,#282828)] hover:text-[color:var(--theme-fg-accent,#E5A00D)] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)] disabled:cursor-default disabled:text-[color:var(--theme-fg-faint,#444444)] disabled:hover:bg-transparent`}
              >
                {bucket}
              </button>
            );
          })}
        </nav>
      )}
      {!selectedAlbum && !selectedArtist && viewMode === "artists" && (
        <nav aria-label={t("localBrowser.artistIndex")} className={isApplianceLibraryRoot ? "appliance-library-index flex items-center gap-1 overflow-x-auto px-8 py-1" : "flex flex-wrap items-center gap-1 border-b border-[color:var(--theme-border-soft,#222222)] px-8 py-2"}>
          {LOCAL_ALBUM_INDEX_BUCKETS.map((bucket) => {
            const index = artistBucketIndices.get(bucket);
            const label = t("localBrowser.jumpToArtistBucket", { bucket });
            return (
              <button key={bucket} type="button" disabled={index === undefined} title={label} aria-label={label} onClick={() => index !== undefined && artistListRef.current?.scrollToIndex(index)} className={`${isApplianceLibraryRoot ? "min-h-10 min-w-10" : "h-6 min-w-6"} rounded px-1 text-[11px] font-semibold text-[color:var(--theme-fg-secondary,#999999)] transition-colors hover:bg-[var(--theme-surface-hover,#282828)] hover:text-[color:var(--theme-fg-accent,#E5A00D)] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)] disabled:cursor-default disabled:text-[color:var(--theme-fg-faint,#444444)] disabled:hover:bg-transparent`}>
                {bucket}
              </button>
            );
          })}
        </nav>
      )}

      {!sqliteBacked && <div aria-hidden={!catalogActivity} className={`${hideWindowsCatalogActivity ? "hidden" : "h-9 min-w-0 shrink-0 px-8 text-xs text-[color:var(--theme-fg-accent,#E5A00D)] flex items-center gap-2 border-b border-[color:var(--theme-border-soft,#222222)]"}`}>
        {catalogActivity && <><Disc3 aria-hidden="true" size={14} className="animate-spin shrink-0" />
          <span className="min-w-0 truncate" title={t(catalogActivity === "indexing" ? "sidebar.indexingTooltip" : "localBrowser.organizing")}>
            {t(catalogActivity === "indexing" ? "sidebar.indexingTooltip" : "localBrowser.organizing")}
          </span></>}
      </div>}
      {playbackFailure && (
        <div role="alert" className="px-8 py-2 text-xs text-[color:var(--theme-fg-error,var(--color-red-400))] border-b border-[color:var(--theme-border-soft,#222222)]">
          {t(`player.requestError.${playbackFailure}`)}
        </div>
      )}
      {sacdPlaybackProgress && sacdProgressVisible && (
        <div role="status" aria-live="polite" className="flex items-center gap-3 border-b border-[color:var(--theme-border-soft,#222222)] px-8 py-2 text-xs text-[color:var(--theme-fg-secondary,#BBBBBB)]">
          <Disc3 size={14} className={sacdPlaybackProgress.state === "indexing" ? "animate-spin" : ""} aria-hidden="true" />
          <span>{t("localBrowser.sacdPreparingAudio")}</span>
          <button type="button" onClick={() => {
            localPlayback.cancel();
            sacdProgressIntent.current = null;
            sacdProgressTimer.current?.();
            sacdProgressTimer.current = null;
            setSacdProgressVisible(false);
            setSacdPlaybackProgress(null);
          }} className="rounded px-2 py-1 text-[color:var(--theme-fg-accent,#E5A00D)] hover:bg-[var(--theme-surface-hover,#282828)]">
            {t("localBrowser.sacdCancelPreparation")}
          </button>
        </div>
      )}
      {catalog.error && (
        <LocalCatalogReadError catalog={catalog} updating={isLibraryUpdating} available={isPlaybackAvailable} onRetry={() => {
          if (canRetryLocalCatalog(localAlbumCatalog.getSnapshot(), libraryUpdatingRef.current, isPlaybackAvailable)) localAlbumCatalog.requestRefresh();
        }} />
      )}
      <div data-appliance-detail-scroll={appliance && (selectedAlbum || selectedArtist) ? "true" : undefined} ref={setScrollContainer} className={isApplianceLibraryRoot ? "appliance-library-content min-h-0 flex-1 overflow-y-auto" : "flex-1 overflow-y-auto p-8"}>

        {selectedAlbum ? (
          <div className="space-y-8 animate-in fade-in duration-100">
            <div data-appliance-album-hero className="flex items-end space-x-6">
              <div data-appliance-detail-art className="w-52 h-52 rounded-xl bg-[var(--theme-surface-raised,#202020)] border border-[color:var(--theme-border-soft,#2B2B2B)] overflow-hidden shrink-0 shadow-2xl flex items-center justify-center">
                {albumCover ? (
                  <img src={albumCover} alt={selectedAlbum.title} className="w-full h-full object-cover" />
                ) : (
                  <AlbumArtworkPlaceholder size="detail" />
                )}
              </div>

              <div data-appliance-detail-info className="space-y-3">
                <span className="text-xs font-bold text-[color:var(--theme-fg-accent,#E5A00D)] uppercase tracking-wider flex items-center space-x-1">
                  <Sparkles size={13} />
                  <span>{t("localBrowser.albumsTitle")}</span>
                </span>
                <h1 className="text-3xl font-black text-[color:var(--theme-fg-primary,#ffffff)]">{selectedAlbum.title}</h1>
                {selectedAlbumAreaLabel && <p role="status" className="text-xs font-semibold text-[color:var(--theme-fg-accent,#E5A00D)]">
                  {selectedAlbumAreaLabel} · {t(selectedAlbumCanPlay ? "localBrowser.sacdPlaybackAvailable" : "localBrowser.sacdPlaybackUnavailable")}
                </p>}
                {selectedAlbumIsSacd ? <span className="text-base text-[color:var(--theme-fg-secondary,#CCCCCC)] font-medium">{selectedAlbum.artist || t("localBrowser.unknownArtist")}</span> : <button
                  type="button"
                  onClick={() => {
                    setSelectedArtist(selectedAlbum.artist);
                    setSelectedAlbum(null);
                    setViewMode("artists");
                    setSelectedGenre(null);
                    setSelectedDecade(null);
                    setSelectedYear(null);
                    setUnknownYearSelected(false);
                  }}
                  className="text-base text-[color:var(--theme-fg-secondary,#CCCCCC)] hover:text-[color:var(--theme-fg-accent,#E5A00D)] font-medium transition-colors cursor-pointer text-left block"
                  title={t("localBrowser.viewDiscography")}
                >
                  {selectedAlbum.artist}
                </button>}
                <p className="text-xs text-[color:var(--theme-fg-muted,#777777)]">
                  {selectedAlbum.year ? `${selectedAlbum.year} • ` : ""}
                  {t("localBrowser.trackCount", { count: tracksReady ? albumTracks.length : selectedAlbum.track_count })}
                </p>
                {albumLocations?.album === selectedAlbum && albumLocations.paths.length > 0 && (
                  <div className="space-y-1 text-[11px] text-[color:var(--theme-fg-muted,#777777)] min-w-0">
                    <p className="font-semibold">{t("localBrowser.location")}</p>
                    {albumLocations.paths.map((location, index) => (
                      <div key={`${location.absolutePath}-${index}`} className="min-w-0">
                        {location.label && <span className="block text-[color:var(--theme-fg-secondary,#999999)]">{location.label}</span>}
                        <span
                          className="block w-full max-w-xl truncate select-text cursor-text"
                          title={location.absolutePath}
                        >
                          {location.absolutePath}
                        </span>
                      </div>
                    ))}
                  </div>
                )}

                <div className="pt-2 flex flex-wrap items-center gap-3">
                  <button
                    onClick={() => handlePlayEntireAlbum(selectedAlbum, albumTracks.length ? albumTracks : undefined, 0)}
                    disabled={!selectedAlbumCanPlay || !catalogConfirmed || !tracksReady}
                    className="flex items-center space-x-2 px-6 py-2.5 rounded-xl bg-[#E5A00D] hover:bg-[#F5B01D] text-black font-bold text-xs shadow-lg transition-transform active:scale-95 cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed"
                  >
                    <Play size={16} fill="black" />
                    <span>{t("localBrowser.playAlbum")}</span>
                  </button>
                  {sqliteBacked && !selectedAlbumIsSacd && <button
                    type="button"
                    disabled={!canDiagnoseAlbum(selectedAlbum.id) || Boolean(tagEditorAlbum || tagEditorTrack || doctorAlbum || fileInfoTrack)}
                    onClick={() => diagnoseMetadataAlbum(selectedAlbum.id)}
                    className="flex items-center gap-1.5 rounded px-2 py-1.5 text-xs text-[color:var(--theme-fg-secondary,#BBBBBB)] hover:bg-[var(--theme-surface-hover,#282828)] disabled:cursor-not-allowed disabled:opacity-40"
                    title={t("libraryDoctor.open")}
                  ><Stethoscope size={15} /><span>{t("libraryDoctor.open")}</span></button>}
                  {sqliteBacked && sqliteTagEditorEarlyAccessEnabled && !selectedAlbumIsSacd && <button
                    type="button"
                    disabled={!albumTagEditingAvailable(selectedAlbum.id) || Boolean(tagEditorAlbum || tagEditorTrack || doctorAlbum || fileInfoTrack)}
                    onClick={() => openMetadataEditor(selectedAlbum.id)}
                    className="flex items-center gap-1.5 rounded px-2 py-1.5 text-xs text-[color:var(--theme-fg-secondary,#BBBBBB)] hover:bg-[var(--theme-surface-hover,#282828)] disabled:cursor-not-allowed disabled:opacity-40"
                    title={t("tagEditor.edit")}
                  ><Pencil size={14} /><span>{t("tagEditor.edit")}</span></button>}

                  <button
                    type="button"
                    onClick={() =>
                      setPlaylistItems(
                        albumTracks.map((track) => toPlaylistItem(track, selectedAlbum)),
                      )
                    }
                    disabled={albumTracks.length === 0 || !selectedAlbumCanPlay || selectedAlbumIsSacd}
                    className="flex items-center space-x-2 rounded-xl border border-[color:var(--theme-border-soft,#2B2B2B)] bg-[var(--theme-surface-raised,#1E1E1E)] px-4 py-2.5 text-xs font-bold text-[color:var(--theme-fg-primary,#ffffff)] hover:bg-[var(--theme-surface-hover,#282828)] disabled:opacity-50"
                    title={t("playlists.addAlbum")}
                  >
                    <ListPlus size={16} />
                    <span>{t("playlists.addAlbum")}</span>
                  </button>

                  {!selectedAlbumIsSacd && <AlbumEditionsButton album={selectedAlbum} source="local" albumId={selectedAlbum.id} disabled={Boolean(tagEditorAlbum || tagEditorTrack || doctorAlbum || fileInfoTrack)} />}
                  <button
                    disabled={selectedAlbumIsSacd}
                    onClick={(e) => handleToggleFavoriteLocal(e, selectedAlbum, albumCover)}
                    className="p-2.5 rounded-xl bg-[var(--theme-surface-raised,#1E1E1E)] border border-[color:var(--theme-border-soft,#2B2B2B)] hover:bg-[var(--theme-surface-hover,#282828)] text-[color:var(--theme-fg-primary,#ffffff)] transition-colors cursor-pointer"
                    title={isLocalAlbumFavorite(selectedAlbum) ? t("favorites.removeFavorite") : t("favorites.title")}
                  >
                    <Heart
                      size={16}
                      className={isLocalAlbumFavorite(selectedAlbum) ? "text-[color:var(--theme-fg-accent,#E5A00D)]" : "text-[color:var(--theme-fg-muted,#888888)]"}
                      fill={isLocalAlbumFavorite(selectedAlbum) ? "#E5A00D" : "none"}
                    />
                  </button>
                  {!sqliteBacked && <button
                    type="button"
                    disabled={Boolean(tagEditorAlbum || tagEditorTrack || doctorAlbum || fileInfoTrack)}
                    onClick={() => {
                      if (!tagEditorOpen.current && !doctorAlbum) {
                        setMetadataAlbumId(selectedAlbum.id);
                        onSubviewChange?.("metadata");
                      }
                    }}
                    className="flex items-center gap-1.5 rounded px-1 py-1 text-xs text-[color:var(--theme-fg-secondary,#999999)] transition-colors hover:text-[color:var(--theme-fg-primary,#ffffff)] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)] disabled:cursor-not-allowed disabled:opacity-40"
                    title={t("localMetadata.review")}
                  >
                    <Pencil size={15} />
                    <span>{t("localMetadata.review")}</span>
                  </button>}
                </div>
              </div>
            </div>

            <div data-appliance-detail-tracks className="bg-[var(--theme-surface-base,#141414)] border border-[color:var(--theme-border-soft,#222222)] rounded-xl overflow-hidden divide-y divide-[color:var(--theme-border-soft,#1D1D1D)]">
              {!tracksReady && (
                <div role={catalogConfirmed && trackState.albumId === selectedAlbum.id && trackState.phase === "error" ? "alert" : "status"} className="px-4 py-4 text-sm text-[color:var(--theme-fg-secondary,#CCCCCC)]">
                  {catalogConfirmed && trackState.albumId === selectedAlbum.id && trackState.phase === "error" ? trackState.error : t(catalogConfirmed && trackState.phase === "loading" ? "localBrowser.loadingTracks" : "localBrowser.waitingTracks")}
                </div>
              )}
              <div className="grid grid-cols-[2rem_minmax(0,1fr)_auto] items-center gap-2 px-4 py-2.5 text-[11px] font-bold text-[color:var(--theme-fg-muted,#666666)] uppercase tracking-wider bg-[var(--theme-surface-panel,#181818)]">
                <span className="text-center">#</span>
                <div className="flex min-w-0 flex-wrap items-center justify-between gap-x-3 gap-y-1">
                  <span className="min-w-0">{t("plex.tracks")} ({tracksReady ? albumTracks.length : selectedAlbum.track_count})</span>
                  {tracksReady && albumTracks.length > 0 && selectedAlbumCanPlay && selection.toolbar}
                </div>
                <span className="text-right flex items-center justify-end space-x-1">
                  <Clock size={12} />
                  <span>{t("localBrowser.duration")}</span>
                </span>
              </div>

              {albumSections.map((section) => (
                <React.Fragment key={section.disc.folder_path}>
                  {selectedAlbum.discs.length > 1 && (
                    <div className="px-4 py-2.5 text-xs font-bold text-[color:var(--theme-fg-accent,#E5A00D)] bg-[var(--theme-surface-panel,#181818)]">
                      {section.disc.label}
                    </div>
                  )}
                  {section.tracks.map((track, idx) => (
                    <div
                      key={track.path}
                      aria-current={appliance && isCurrentAlbumTrack(track) ? "true" : undefined}
                      data-current-track={appliance && isCurrentAlbumTrack(track) ? "true" : undefined}
                      onClick={event => { if (!selectedAlbumCanPlay) return; if (!selection.click(event, section.startIndex + idx)) void handlePlayEntireAlbum(selectedAlbum, albumTracks, section.startIndex + idx, true); }}
                      onContextMenu={event => { if (selectedAlbumCanPlay && !selectedAlbumIsSacd) queueActions.open(event, queueRequest(track, selectedAlbum)); }}
                  aria-disabled={!selectedAlbumCanPlay || !catalogConfirmed}
                      data-appliance-track-row={appliance ? "true" : undefined}
                      className={`${selection.checked(section.startIndex + idx) ? "track-selected " : ""}grid grid-cols-[2rem_minmax(0,1fr)_auto] px-4 py-3 text-xs items-center transition-colors group ${
                    isCurrentAlbumTrack(track) ? "bg-[var(--theme-surface-accent,#251E10)] text-[color:var(--theme-fg-accent,#E5A00D)]"
                    : selectedAlbumCanPlay && catalogConfirmed
                      ? "hover:bg-[var(--theme-surface-raised,#1E1E1E)] cursor-pointer"
                      : "opacity-60 cursor-not-allowed"
                  }`}
                >
                  <span className="text-center font-mono text-[color:var(--theme-fg-muted,#666666)] group-hover:text-[color:var(--theme-fg-accent,#E5A00D)]">
                    {selection.checkbox(section.startIndex + idx)}<span className="ml-1">{idx + 1}</span>
                  </span>
                  <div className="min-w-0 flex flex-col pr-2">
                    <span className="font-semibold text-[color:var(--theme-fg-primary,#ffffff)] group-hover:text-[color:var(--theme-fg-accent,#E5A00D)] transition-colors truncate">
                      {track.title || track.name}
                    </span>
                    <span className="text-[11px] text-[color:var(--theme-fg-muted,#777777)] truncate">
                      {track.artist || selectedAlbum.artist || t("localBrowser.unknownArtist")}
                    </span>
                  </div>
                  <div className="flex items-center justify-end gap-1.5">
                    <span className="font-mono text-[color:var(--theme-fg-muted,#888888)]">
                      {formatDuration(track.duration)}
                    </span>
                    <button
                      type="button"
                      disabled={!selectedAlbumCanPlay || selectedAlbumIsSacd}
                      onClick={(event) => {
                        event.stopPropagation();
                        setPlaylistItems([toPlaylistItem(track, selectedAlbum)]);
                      }}
                      className="rounded-md p-1.5 text-[color:var(--theme-fg-muted,#777777)] hover:bg-[var(--theme-surface-hover,#2A2A2A)] hover:text-[color:var(--theme-fg-accent,#E5A00D)]"
                      title={t("playlists.addTrack")}
                    >
                      <ListPlus size={15} />
                    </button>
                    {selectedAlbumCanPlay && !selectedAlbumIsSacd ? queueActions.trigger(queueRequest(track, selectedAlbum)) : null}
                    {!selectedAlbumIsSacd && <button type="button" disabled={!catalogInspectionAllowed} onClick={(event) => { event.stopPropagation(); setFileInfoTrack({ track: track, catalog: localAlbumCatalog.getSnapshot() }); }}
                      title={t("fileInfo.title")} aria-label={t("fileInfo.forTrack", { title: track.title || track.name })}
                      className="rounded-md p-1.5 text-[color:var(--theme-fg-muted,#777777)] hover:bg-[var(--theme-surface-hover,#2A2A2A)] hover:text-[color:var(--theme-fg-accent,#E5A00D)]">
                      <Info size={14} />
                    </button>}
                    <button
                      type="button"
                      disabled={sqliteBacked || !catalogInspectionAllowed}
                      onClick={(event) => {
                        event.stopPropagation();
                        if (catalogInspectionAllowed) setTagEditorTrack(track);
                      }}
                      className="rounded-md p-1.5 text-[color:var(--theme-fg-muted,#777777)] hover:bg-[var(--theme-surface-hover,#2A2A2A)] hover:text-[color:var(--theme-fg-accent,#E5A00D)] disabled:cursor-not-allowed disabled:opacity-40"
                      title={sqliteBacked ? t("sqliteLibrary.tagEditingUnavailable") : t("tagEditor.edit")}
                      aria-label={t("tagEditor.editTrack", { title: track.title || track.name })}
                    >
                      <Pencil size={14} />
                    </button>
                  </div>
                    </div>
                  ))}
                </React.Fragment>
              ))}
            </div>
          </div>
        ) : selectedArtist ? (
          <div className="space-y-6 animate-in fade-in duration-100">
            {artistAlbums.length === 0 && emptyCatalogState === "indexing" ? (
              <div className="h-60 flex items-center justify-center text-xs text-[color:var(--theme-fg-muted,#666666)]">
                {t(catalogActivity === "indexing" ? "sidebar.indexingTooltip" : "localBrowser.organizing")}
              </div>
            ) : emptyCatalogState === "error" ? null : artistAlbums.length === 0 ? (
              <div className="h-60 flex flex-col items-center justify-center text-[color:var(--theme-fg-muted,#666666)] space-y-2">
                <Disc3 size={40} className="opacity-40" />
                <span className="text-xs">{t("localBrowser.emptyAlbums")}</span>
              </div>
            ) : (
              <AlbumCatalog sourceLabel={t("sources.names.local")} presentation={albumPresentation} applianceGrid={isApplianceLibraryRoot || (appliance && Boolean(selectedArtist))}
                items={artistAlbums}
                getItemKey={(album) => album.id}
                scrollContainer={scrollContainer}
                resetKey={JSON.stringify([activeSourceId, selectedArtist])}
                renderItem={(album, carousel) => (
                  <LocalAlbumCard preferFullArtwork={carousel?.focused} layout={albumPresentation.layout === 'carousel' || albumPresentation.layout === 'shelf' ? 'grid' : albumPresentation.layout}
                    readEnabled={!metadataMode && catalog.loaded}
                    album={album}
                    isFavorite={isLocalAlbumFavorite(album)}
                    onToggleFavorite={handleToggleFavoriteLocal}
                    onClick={() => handleSelectAlbum(album)}
                    onPlayQuick={(e) => {
                      e.stopPropagation();
                      handlePlayEntireAlbum(album);
                    }}
                    isPlaybackAvailable={isPlaybackAvailable}
                    onlineArtworkEnabled={onlineArtworkEnabled && !catalog.manualCheckPlayback}
                    isLibraryUpdating={artworkBlocked}
                    sqliteBacked={sqliteBacked}
                  />
                )}
              />
            )}
          </div>
        ) : viewMode === "albums" ? (
          <>
            {filteredAlbums.length === 0 && visibleImportPreview.length > 0 ? null : emptyCatalogState === "indexing" ? (
              <div className="h-60 flex items-center justify-center text-xs text-[color:var(--theme-fg-muted,#666666)]">
                {t(catalogActivity === "indexing" ? "sidebar.indexingTooltip" : "localBrowser.organizing")}
              </div>
            ) : emptyCatalogState === "error" ? null
            : filteredAlbums.length === 0 ? (
              <div className="h-60 flex flex-col items-center justify-center text-[color:var(--theme-fg-muted,#666666)] space-y-2">
                <Disc3 size={40} className="opacity-40" />
                <span className="text-xs">{t("localBrowser.emptyAlbums")}</span>
              </div>
            ) : (
              <AlbumCatalog sourceLabel={t("sources.names.local")} presentation={albumPresentation} applianceGrid={isApplianceLibraryRoot}
                ref={albumGridRef}
                items={sortedAlbums}
                getItemKey={(album) => album.id}
                scrollContainer={scrollContainer}
                diagnosticMode={diagnosticGridMode}
                resetKey={JSON.stringify([localAlbumNavigationResetKey(activeSourceId, albumSearch, albumSortMode)])}
                renderItem={(album, carousel) => (
                  <LocalAlbumCard preferFullArtwork={carousel?.focused} layout={albumPresentation.layout === 'carousel' || albumPresentation.layout === 'shelf' ? 'grid' : albumPresentation.layout}
                    readEnabled={!metadataMode && catalog.loaded}
                    album={album}
                    isFavorite={isLocalAlbumFavorite(album)}
                    onToggleFavorite={handleToggleFavoriteLocal}
                    onClick={() => handleSelectAlbum(album)}
                    onPlayQuick={(e) => {
                      e.stopPropagation();
                      handlePlayEntireAlbum(album);
                    }}
                    isPlaybackAvailable={isPlaybackAvailable && catalogConfirmed}
                    onlineArtworkEnabled={onlineArtworkEnabled && !catalog.manualCheckPlayback}
                    isLibraryUpdating={artworkBlocked}
                    sqliteBacked={sqliteBacked}
                    diagnosticMode={diagnosticGridMode}
                  />
                )}
              />
            )}
            <LocalImportPreviewSection albums={visibleImportPreview} scrollContainer={scrollContainer} t={t} artworkCache={importArtworkCache} />
          </>
        ) : viewMode === "artists" ? (
          emptyCatalogState === "indexing" ? (
            <div className="h-60 flex items-center justify-center text-xs text-[color:var(--theme-fg-muted,#666666)]">
              {t(catalogActivity === "indexing" ? "sidebar.indexingTooltip" : "localBrowser.organizing")}
            </div>
          ) : emptyCatalogState === "error" ? null
          : visibleArtists.length === 0 ? (
            <div className="h-60 flex flex-col items-center justify-center text-[color:var(--theme-fg-muted,#666666)] space-y-2">
              <Users size={40} className="opacity-40" />
              <span className="text-xs">{t("localBrowser.emptyArtists")}</span>
            </div>
          ) : (
            <VirtualList
              ref={artistListRef}
              items={visibleArtists}
              rowHeight={56}
              getItemKey={(artist) => artist.id}
              scrollContainer={scrollContainer}
              resetKey={JSON.stringify([activeSourceId, artistSearch, artistSortMode])}
              renderItem={(artist) => (
                <button
                  type="button"
                  onClick={() => setSelectedArtist(artist.name)}
                  className="flex h-full w-full items-center justify-between border-b border-[color:var(--theme-border-soft,#1D1D1D)] px-4 text-left transition-colors hover:bg-[var(--theme-surface-raised,#1E1E1E)] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-inset focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)]"
                >
                  <span className="truncate pr-4 text-sm font-semibold text-[color:var(--theme-fg-primary,#ffffff)]">{artist.name}</span>
                  <span className="shrink-0 text-xs text-[color:var(--theme-fg-muted,#777777)]">{t("localBrowser.albumsCount", { count: artist.albumCount })}</span>
                </button>
              )}
            />
          )
        ) : viewMode === "genres" ? (
          activeGenre !== null ? (
            genreAlbums.length === 0 ? (
              <div className="h-60 flex items-center justify-center text-xs text-[color:var(--theme-fg-muted,#666666)]">
                {t("localBrowser.emptyAlbums")}
              </div>
            ) : (
              <AlbumCatalog sourceLabel={t("sources.names.local")} presentation={albumPresentation} applianceGrid={isApplianceLibraryRoot}
                items={genreAlbums}
                getItemKey={(album) => album.id}
                scrollContainer={scrollContainer}
                resetKey={JSON.stringify([activeSourceId, "genre", activeGenre, albumSearch, albumSortMode])}
                renderItem={(album, carousel) => (
                  <LocalAlbumCard preferFullArtwork={carousel?.focused} layout={albumPresentation.layout === 'carousel' || albumPresentation.layout === 'shelf' ? 'grid' : albumPresentation.layout}
                    readEnabled={!metadataMode && catalog.loaded}
                    album={album}
                    isFavorite={isLocalAlbumFavorite(album)}
                    onToggleFavorite={handleToggleFavoriteLocal}
                    onClick={() => handleSelectAlbum(album)}
                    onPlayQuick={(event) => {
                      event.stopPropagation();
                      handlePlayEntireAlbum(album);
                    }}
                    isPlaybackAvailable={isPlaybackAvailable}
                    onlineArtworkEnabled={onlineArtworkEnabled && !catalog.manualCheckPlayback}
                    isLibraryUpdating={artworkBlocked}
                    sqliteBacked={sqliteBacked}
                  />
                )}
              />
            )
          ) : emptyCatalogState === "indexing" ? (
            <div className="h-60 flex items-center justify-center text-xs text-[color:var(--theme-fg-muted,#666666)]">
              {t(catalogActivity === "indexing" ? "sidebar.indexingTooltip" : "localBrowser.organizing")}
            </div>
          ) : emptyCatalogState === "error" ? null : (
            <AlbumGenreGrid genres={genreOptions} onSelect={setSelectedGenre}
              albumCountLabel={count => t("localBrowser.albumsCount", { count })} />
          )
        ) : viewMode === "years" ? (
          selectedYear !== null || unknownYearSelected ? (
            yearAlbums.length === 0 ? (
              <div className="h-60 flex flex-col items-center justify-center text-[color:var(--theme-fg-muted,#666666)] space-y-2">
                <Disc3 size={40} className="opacity-40" />
                <span className="text-xs">{t("localBrowser.emptyAlbums")}</span>
              </div>
            ) : (
              <AlbumCatalog sourceLabel={t("sources.names.local")} presentation={albumPresentation} applianceGrid={isApplianceLibraryRoot}
                items={yearAlbums}
                getItemKey={(album) => album.id}
                scrollContainer={scrollContainer}
                resetKey={JSON.stringify([activeSourceId, selectedYear, unknownYearSelected])}
                renderItem={(album, carousel) => (
                  <LocalAlbumCard preferFullArtwork={carousel?.focused} layout={albumPresentation.layout === 'carousel' || albumPresentation.layout === 'shelf' ? 'grid' : albumPresentation.layout}
                    readEnabled={!metadataMode && catalog.loaded}
                    album={album}
                    isFavorite={isLocalAlbumFavorite(album)}
                    onToggleFavorite={handleToggleFavoriteLocal}
                    onClick={() => handleSelectAlbum(album)}
                    onPlayQuick={(event) => {
                      event.stopPropagation();
                      handlePlayEntireAlbum(album);
                    }}
                    isPlaybackAvailable={isPlaybackAvailable}
                    onlineArtworkEnabled={onlineArtworkEnabled && !catalog.manualCheckPlayback}
                    isLibraryUpdating={artworkBlocked}
                    sqliteBacked={sqliteBacked}
                  />
                )}
              />
            )
          ) : selectedDecadeSummary ? (
            <div className="grid grid-cols-[repeat(auto-fill,minmax(130px,1fr))] gap-4">
              {selectedDecadeSummary.years.map((year) => (
                <button
                  key={year.year}
                  type="button"
                  onClick={() => setSelectedYear(year.year)}
                  className="rounded-xl border border-[color:var(--theme-border-soft,#2B2B2B)] bg-[var(--theme-surface-panel,#181818)] p-5 text-left transition-colors hover:border-[color:var(--theme-border-accent,#E5A00D)] hover:bg-[var(--theme-surface-raised,#1E1E1E)] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)]"
                >
                  <span className="block text-xl font-bold text-[color:var(--theme-fg-primary,#ffffff)]">{year.year}</span>
                  <span className="mt-1 block text-xs text-[color:var(--theme-fg-muted,#777777)]">{t("localBrowser.albumsCount", { count: year.albumCount })}</span>
                </button>
              ))}
            </div>
          ) : emptyCatalogState === "indexing" ? (
            <div className="h-60 flex items-center justify-center text-xs text-[color:var(--theme-fg-muted,#666666)]">
              {t(catalogActivity === "indexing" ? "sidebar.indexingTooltip" : "localBrowser.organizing")}
            </div>
          ) : emptyCatalogState === "error" ? null : scopedAlbums.length === 0 ? (
            <div className="h-60 flex flex-col items-center justify-center text-[color:var(--theme-fg-muted,#666666)] space-y-2">
              <Disc3 size={40} className="opacity-40" />
              <span className="text-xs">{t("localBrowser.emptyAlbums")}</span>
            </div>
          ) : (
            <div className="grid grid-cols-[repeat(auto-fill,minmax(170px,1fr))] gap-4">
              {yearNavigation.decades.map((decade) => (
                <button
                  key={decade.decade}
                  type="button"
                  onClick={() => setSelectedDecade(decade.decade)}
                  aria-label={t("localBrowser.decadeLabel", { decade: decade.decade })}
                  className="rounded-xl border border-[color:var(--theme-border-soft,#2B2B2B)] bg-[var(--theme-surface-panel,#181818)] p-5 text-left transition-colors hover:border-[color:var(--theme-border-accent,#E5A00D)] hover:bg-[var(--theme-surface-raised,#1E1E1E)] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)]"
                >
                  <span className="block text-xl font-bold text-[color:var(--theme-fg-primary,#ffffff)]">{t("localBrowser.decadeShort", { decade: decade.decade })}</span>
                  <span className="mt-1 block text-xs text-[color:var(--theme-fg-muted,#777777)]">{t("localBrowser.albumsCount", { count: decade.albumCount })}</span>
                </button>
              ))}
              {yearNavigation.unknownCount > 0 && (
                <button
                  type="button"
                  onClick={() => setUnknownYearSelected(true)}
                  className="rounded-xl border border-[color:var(--theme-border-soft,#2B2B2B)] bg-[var(--theme-surface-panel,#181818)] p-5 text-left transition-colors hover:border-[color:var(--theme-border-accent,#E5A00D)] hover:bg-[var(--theme-surface-raised,#1E1E1E)] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)]"
                >
                  <span className="block text-lg font-bold text-[color:var(--theme-fg-primary,#ffffff)]">{t("localBrowser.unknownYear")}</span>
                  <span className="mt-1 block text-xs text-[color:var(--theme-fg-muted,#777777)]">{t("localBrowser.albumsCount", { count: yearNavigation.unknownCount })}</span>
                </button>
              )}
            </div>
          )
        ) : (
          <div className="space-y-4">
            {currentPath && (
              <button
                onClick={() => {
                  const parts = currentPath.split("/");
                  parts.pop();
                  setCurrentPath(parts.join("/"));
                }}
                className="flex items-center space-x-2 text-xs font-semibold text-[color:var(--theme-fg-muted,#888888)] hover:text-[color:var(--theme-fg-primary,#ffffff)] transition-colors cursor-pointer mb-2"
              >
                <ArrowLeft size={14} />
                <span>{t("localBrowser.upOneLevel")}</span>
              </button>
            )}

            {loadingFolders ? (
              <div className="h-40 flex items-center justify-center text-xs text-[color:var(--theme-fg-muted,#666666)]">
                {t("localBrowser.loadingFolder")}
              </div>
            ) : items.length === 0 ? (
              <div className="h-40 flex items-center justify-center text-xs text-[color:var(--theme-fg-muted,#666666)]">
                {t("localBrowser.emptyFolder")}
              </div>
            ) : (
              <div className="divide-y divide-[color:var(--theme-border-soft,#1D1D1D)] bg-[var(--theme-surface-base,#141414)] rounded-xl border border-[color:var(--theme-border-soft,#222222)]">
                {items.map((item) => {
                  const isDir = item.item_type === "directory";
                  return (
                    <div
                      key={item.path}
                      onContextMenu={isDir ? undefined : event => queueActions.open(event, queueRequest(item))}
                      onClick={() => {
                        if (isDir) {
                          setCurrentPath(item.path);
                        } else if (localPlaybackAvailable) {
                          const meta = [
                            {
                              title: item.title || item.name,
                              artist: item.artist || "",
                              album: item.album || "",
                              thumb: folderCover,
                              uri: item.path,
			      duration: item.duration,
                            },
                          ];
                          void runLocalPlayback(intent => audioService.playTracks(meta, 0, intent));
                        }
                      }}
                      aria-disabled={!isDir && !localPlaybackAvailable}
                      className={`flex items-center justify-between p-3 transition-colors group ${
                        isDir || localPlaybackAvailable
                          ? "hover:bg-[var(--theme-surface-raised,#1E1E1E)] cursor-pointer"
                          : "opacity-60 cursor-not-allowed"
                      }`}
                    >
                      <div className="flex items-center space-x-3 truncate mr-4">
                        {isDir ? (
                          <Folder size={18} className="text-[color:var(--theme-fg-accent,#E5A00D)] shrink-0" />
                        ) : <Disc3 size={18} className="shrink-0 text-[color:var(--theme-fg-muted,#777777)]" />}
                        <span className="text-xs font-medium text-[color:var(--theme-fg-primary,#ffffff)] truncate">
                          {isDir && !currentPath ? localLibraryPathLabel(item.path, sourceOptions) : item.title || item.name}
                        </span>
                      </div>

                      {!isDir && (
                        <div className="flex items-center gap-3">
                          <span className="text-xs font-mono text-[color:var(--theme-fg-muted,#666666)]">
                            {formatDuration(item.duration)}
                          </span>
                          <button
                            type="button"
                            onClick={(event) => {
                              event.stopPropagation();
                              setPlaylistItems([toPlaylistItem(item)]);
                            }}
                            className="rounded-md p-1.5 text-[color:var(--theme-fg-muted,#777777)] hover:bg-[var(--theme-surface-hover,#2A2A2A)] hover:text-[color:var(--theme-fg-accent,#E5A00D)]"
                            title={t("playlists.addTrack")}
                          >
                            <ListPlus size={15} />
                          </button>
                          {queueActions.trigger(queueRequest(item))}
                          <button type="button" disabled={!catalogInspectionAllowed} onClick={(event) => { event.stopPropagation(); setFileInfoTrack({ track: item, catalog: localAlbumCatalog.getSnapshot() }); }}
                            title={t("fileInfo.title")} aria-label={t("fileInfo.forTrack", { title: item.title || item.name })}
                            className="rounded-md p-1.5 text-[color:var(--theme-fg-muted,#777777)] hover:bg-[var(--theme-surface-hover,#2A2A2A)] hover:text-[color:var(--theme-fg-accent,#E5A00D)]">
                            <Info size={14} />
                          </button>
                          <button
                            type="button"
                            disabled={sqliteBacked || !catalogInspectionAllowed}
                            onClick={(event) => {
                              event.stopPropagation();
                              if (catalogInspectionAllowed) setTagEditorTrack(item);
                            }}
                            className="rounded-md p-1.5 text-[color:var(--theme-fg-muted,#777777)] hover:bg-[var(--theme-surface-hover,#2A2A2A)] hover:text-[color:var(--theme-fg-accent,#E5A00D)] disabled:cursor-not-allowed disabled:opacity-40"
                            title={sqliteBacked ? t("sqliteLibrary.tagEditingUnavailable") : t("tagEditor.edit")}
                            aria-label={t("tagEditor.editTrack", { title: item.title || item.name })}
                          >
                            <Pencil size={14} />
                          </button>
                        </div>
                      )}
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        )}
      </div>
      </div>
      {fileInfoTrack && <LocalFileInfoModal path={fileInfoTrack.track.path}
        displayName={fileInfoTrack.track.title || fileInfoTrack.track.name}
        available={catalogInspectionAllowed && localAlbumCatalog.getSnapshot() === fileInfoTrack.catalog}
        onClose={() => setFileInfoTrack(null)} />}
      {(tagEditorAlbum || tagEditorTrack || doctorAlbum || fileInfoTrack) && <span data-local-tag-dialog-open hidden />}
      {playlistItems && (
        <PlaylistPickerModal
          items={playlistItems}
          title={
            playlistItems.length === 1
              ? t("playlists.addTrack")
              : t("playlists.addAlbum")
          }
          onClose={() => setPlaylistItems(null)}
        />
      )}
      {tagEditorAlbum && (
        <LocalAlbumTagEditorModal
          albumId={tagEditorAlbum.id}
          displayName={tagEditorAlbum.title}
          available={(sqliteBacked ? !sqliteIndexing : catalogInspectionAllowed) && albums.some((album) => album.id === tagEditorAlbum.id)}
          catalogVersion={catalog}
          reviewContext={doctorReviewContext}
          isAvailable={() => (sqliteBacked || localAlbumCatalog.getSnapshot() === catalog) && albumTagEditingAvailable(tagEditorAlbum.id)}
          onBatchFinished={(result) => {
            if (sqliteBacked && result?.catalog_reconciled === false) return;
            if (result?.tracks.some((track) => track.mpd_refresh.state === "accepted")) {
              localAlbumCatalog.waitForMpd();
            } else {
              localAlbumCatalog.requestRefresh();
            }
          }}
          onClose={() => { setTagEditorAlbum(null); setDoctorReviewContext(null); }}
        />
      )}
      {doctorAlbum && doctorSelectedAlbum.current === doctorAlbum.id && !tagEditorAlbum && !tagEditorTrack && (
        <LibraryDoctorModal
          albumId={doctorAlbum.id}
          displayName={doctorAlbum.title}
          available={canDiagnoseAlbum(doctorAlbum.id)}
          catalogVersion={sqliteBacked
            ? sqliteLibraryDoctorVersion(doctorAlbum.id, sqliteSources)
            : catalog}
          isAvailable={() => localAlbumCatalog.getSnapshot() === catalog
            && doctorSelectedAlbum.current === doctorAlbum.id
            && !tagEditorOpen.current
            && (sqliteBacked
              ? sqliteLibraryDoctorAvailable(doctorAlbum.id, sqliteSources, sqliteIndexing, albums.map(album => album.id))
              : libraryDoctorAvailable(localAlbumCatalog.getSnapshot(), libraryUpdatingRef.current, doctorAlbum.id))}
          onReview={!sqliteBacked ? context => {
            if (tagEditorOpen.current || context.albumId !== doctorAlbum.id
              || doctorSelectedAlbum.current !== context.albumId || localAlbumCatalog.getSnapshot() !== catalog
              || !albumTagEditingAvailable(context.albumId)) return false;
            tagEditorOpen.current = true;
            setDoctorAlbum(null);
            setDoctorReviewContext(context);
            setTagEditorAlbum(doctorAlbum);
            return true;
          } : undefined}
          onClose={() => setDoctorAlbum(null)}
        />
      )}
      {tagEditorTrack && (
        <LocalTagEditorModal
          path={tagEditorTrack.path}
          displayName={tagEditorTrack.title || tagEditorTrack.name}
          onSaved={(tags) => handleLocalTagsSaved(tagEditorTrack.path, tags)}
          onClose={() => setTagEditorTrack(null)}
        />
      )}
    </main>
  );
};

export default LocalBrowserView;
