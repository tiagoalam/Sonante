import { normalizeLocalNavigationText } from "../utils/localAlbumNavigation";
import type { AppConfig, MusicSource } from "../types/config";
import { CoverPlay } from "./source/CoverPlay";
import { sourceEnabled, MUSIC_SOURCES } from "../utils/musicSources";
import { useTrackSelection } from "./TrackSelection";
import { useQueueInsertion } from "./QueueInsertionMenu";
import type { TrackMetadata } from "../types/audio";
import {favoriteLocalTracks,favoritePlexTracks} from '../utils/favoriteTracks';
import { usePlaybackAttempt } from "../utils/usePlaybackAttempt";
import { PlaybackRequestNotice } from "./PlaybackRequestNotice";
import { logError } from "../utils/frontendDiagnostics";
import React, { useEffect, useMemo, useState, useRef } from "react";
import {
  Heart,
  Play,
  Disc3,
  Search,
  ArrowLeft,
  Clock,
  AlertTriangle,
  ListPlus,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { FavoriteAlbum } from "../types/favorite";
import type { PlaybackIntent } from "../utils/playbackIntent";
import { guardFavoritePlayback, isFavoriteFilesMissing } from "../utils/favoriteAvailability";
import { remoteLibraries, type RemoteKind } from "../services/navidrome";
import { logRemoteError, RemoteSource } from "./source/RemoteSource";
import { NavidromeView } from "./deferredViews";
import { favoritesService } from "../services/favorites";
import { audioService } from "../services/audio";
import { plexService } from "../services/plex";
import { PlexImage } from "./PlexImage";
import { PlaylistPickerModal } from "./PlaylistPickerModal";
import { LibrarySourceTabs } from "./LibrarySourceTabs";
import type { NewPlaylistItem } from "../types/playlist";
import type { LocalAlbum } from "../types/local";
import { FavoriteLocalArtwork } from "./FavoriteLocalArtwork";
import { localAlbumForFavorite, sqliteFavoriteUnavailable } from "../utils/favoriteArtwork";
import { unresolvedBackupReference } from "../utils/backupPreferences";


interface Props {
  config: AppConfig;
  onFavoritesChanged?: () => void;
  isPlaybackAvailable: boolean;
  sqliteBacked?: boolean;
  localAlbums?: readonly LocalAlbum[];
  sqliteArtworkReady?: boolean;
}

export const FavoritesView: React.FC<Props> = ({ config, onFavoritesChanged, isPlaybackAvailable,
  sqliteBacked = false, localAlbums = [], sqliteArtworkReady = false }) => {
  const { t } = useTranslation();
  const [favorites, setFavorites] = useState<FavoriteAlbum[]>([]);
  const [activeTab, setActiveTab] = useState<MusicSource>(() => MUSIC_SOURCES.find(source => sourceEnabled(config, source)) ?? "local");
  const [search, setSearch] = useState("");
  // Subsonic and Jellyfin keep their favorites per account and draw their own list.
  const [remoteConfigured, setRemoteConfigured] = useState<Partial<Record<RemoteKind, boolean>>>({});
  const [remoteCount, setRemoteCount] = useState<Partial<Record<RemoteKind, number>>>({});
  const remoteTab: RemoteKind | null = activeTab === "navidrome" || activeTab === "jellyfin" ? activeTab : null;
  const shownSources = MUSIC_SOURCES.filter(source => sourceEnabled(config, source) && (source !== "navidrome" && source !== "jellyfin" || remoteConfigured[source]));
  const remoteLabel = (kind: RemoteKind) => remoteConfigured[kind] ? { [kind]: `${t(`sources.names.${kind}`)}${remoteCount[kind] === undefined ? "" : ` (${remoteCount[kind]})`}` } : {};
  const [loading, setLoading] = useState(true);

  // Their numbers are read from the local favorites file as soon as the screen opens. A count is only
  // taken for the connection on screen, and a read that started before a newer number is dropped.
  const remoteConnection = useRef<Partial<Record<RemoteKind, string>>>({});
  const remoteCountVersion = useRef<Record<RemoteKind, number>>({ navidrome: 0, jellyfin: 0 });
  const publishRemoteCount = (kind: RemoteKind, count: number | undefined) => {
    remoteCountVersion.current[kind]++;
    setRemoteCount(previous => ({ ...previous, [kind]: count }));
  };
  const readRemoteCount = (kind: RemoteKind, connectionId: string, live: () => boolean) => {
    const version = remoteCountVersion.current[kind];
    const current = () => live() && remoteConnection.current[kind] === connectionId && remoteCountVersion.current[kind] === version;
    // A failure leaves the tab without a number: never a zero that nobody read.
    void remoteLibraries[kind].favorites(connectionId)
      .then(albums => { if (current()) publishRemoteCount(kind, albums.length); })
      .catch(error => { if (current()) { publishRemoteCount(kind, undefined); logRemoteError(kind, "catalog", error); } });
  };

  const [selectedAlbum, setSelectedAlbum] = useState<FavoriteAlbum | null>(null);
  const [tracks, setTracks] = useState<{
    title: string;
    artist: string;
    duration?: number;
    uri?: string;
    media_locator?: import("../types/audio").MediaLocator;
  }[]>([]);
  const [loadingTracks, setLoadingTracks] = useState(false);
  const [playlistItems, setPlaylistItems] = useState<NewPlaylistItem[] | null>(null);

  const albumGeneration=useRef(0),alive=useRef(true);
  const selectedIdentity=JSON.stringify([selectedAlbum?.source,selectedAlbum?.id,selectedAlbum?.path_or_key]);
  const selectedIdentityRef=useRef(selectedIdentity);selectedIdentityRef.current=selectedIdentity;
  const closeAlbum=()=>{albumGeneration.current++;setSelectedAlbum(null);setTracks([]);setLoadingTracks(false);setPlaylistItems(null);};
  const loadFavoriteTracks=(fav:FavoriteAlbum)=>fav.source==='local'?favoriteLocalTracks(fav,audioService,sqliteBacked):plexService.getAlbumTracks(fav.path_or_key).then(items=>favoritePlexTracks(items,fav));
  const queueContext = useMemo(() => ({}), [selectedIdentity, activeTab, search, tracks]);
  const metadata = (track: typeof tracks[number], fav: FavoriteAlbum): TrackMetadata => {
    const sqliteLocator = track.uri?.startsWith("sqlite-track://") || track.uri?.startsWith("sqlite-cue://");
    const { uri, ...rest } = track;
    return {
      ...rest,
      album: fav.title,
      media_locator: track.media_locator ?? (uri ? { kind: "local", uri } : undefined),
      // SQLite virtual locators belong in media_locator. The playback adapter
      // rejects them in the legacy uri field before Rust can resolve them.
      ...(sqliteLocator ? {} : uri ? { uri } : {}),
    };
  };
  const queueActions = useQueueInsertion(queueContext, isPlaybackAvailable && !loadingTracks);
  const selection = useTrackSelection(queueContext, selectedAlbum ? tracks.map(track => metadata(track, selectedAlbum)) : [], isPlaybackAvailable && !loadingTracks);
  const albumRequest = (fav: FavoriteAlbum) => ({ track: { title: fav.title, artist: fav.artist, album: fav.title }, scope: "album" as const,
    load: async () => (await loadFavoriteTracks(fav)).map(track => metadata(track, fav)) });
  const loadFavorites = async (current: () => boolean) => {
    try {
      const data = await favoritesService.getFavorites();
      if(current())setFavorites((data || []).filter(item => sourceEnabled(config, item.source)));
    } catch (err) {
      if(current())logError("favorites.load", err);
    } finally {
      if(current())setLoading(false);
    }
  };

  useEffect(() => {
    let live=true;alive.current=true;setLoading(true);setRemoteConfigured({});setRemoteCount({});
    remoteConnection.current={};
    const stops: (() => void)[] = [];
    const statusRequest = { navidrome: 0, jellyfin: 0 };
    void loadFavorites(() => live);
    for (const kind of ["navidrome", "jellyfin"] as const) {
      if (!sourceEnabled(config, kind)) continue;
      const connect = () => {
        const own = ++statusRequest[kind];
        const latest = () => live && own === statusRequest[kind];
        void remoteLibraries[kind].status()
          .then(status => {
            if (!latest()) return;
            remoteConnection.current[kind] = status.connection_id ?? undefined;
            setRemoteConfigured(previous => ({ ...previous, [kind]: !!status.connection_id }));
            if (status.connection_id) readRemoteCount(kind, status.connection_id, () => live);
          })
          .catch(error => { if (latest()) logRemoteError(kind, "catalog", error); });
      };
      // Another account may be connected while this screen is open: forget its predecessor's number.
      void remoteLibraries[kind].subscribeConfiguration(() => {
        if (!live) return;
        remoteConnection.current[kind] = undefined;
        publishRemoteCount(kind, undefined);
        connect();
      }).then(stop => { if (live) stops.push(stop); else stop(); })
        .catch(error => { if (live) logRemoteError(kind, "catalog", error); });
      connect();
    }
    return()=>{live=false;alive.current=false;albumGeneration.current++;stops.forEach(stop => stop());};
  }, [config.sources]);

  // Leaving a tab while a favorite is still being saved: the file is read again for the tabs not open.
  useEffect(() => {
    let live = true;
    for (const kind of ["navidrome", "jellyfin"] as const) {
      const connectionId = remoteConnection.current[kind];
      if (connectionId && kind !== activeTab) readRemoteCount(kind, connectionId, () => live && alive.current);
    }
    return () => { live = false; };
  }, [activeTab]);

  useEffect(() => {
    if (!sourceEnabled(config, activeTab)) { closeAlbum(); setActiveTab(MUSIC_SOURCES.find(source => sourceEnabled(config, source)) ?? 'local'); }
  }, [config.sources, activeTab]);

  const handleToggleFav = async (e: React.MouseEvent, fav: FavoriteAlbum) => {
    e.stopPropagation();
    try {
      await favoritesService.toggleFavorite(fav);
      if(!alive.current)return;
      setFavorites((prev) => prev.filter((item) => !(item.id === fav.id && item.source === fav.source)));
      if(selectedIdentityRef.current===JSON.stringify([fav.source,fav.id,fav.path_or_key]))closeAlbum();
      if (onFavoritesChanged) {
        onFavoritesChanged();
      }
    } catch (err) {
      logError("favorites.toggle", err);
    }
  };

  const moved = (fav: FavoriteAlbum) =>
    sqliteFavoriteUnavailable(fav, localAlbums, sqliteBacked, sqliteArtworkReady);
  const unavailableMessage = (fav: FavoriteAlbum) =>
    unresolvedBackupReference(fav.path_or_key) ? t("backup.unresolvedAlert") : moved(fav) ? t("favorites.movedAlert") : t("favorites.missingDiskAlert");

  const handleOpenAlbum = async (fav: FavoriteAlbum) => {
    if(!alive.current)return;
    if (!sourceEnabled(config, fav.source)) return;
    if (fav.exists === false || moved(fav)) {
      alert(unavailableMessage(fav));
      return;
    }

    const generation=++albumGeneration.current;
    setSelectedAlbum(fav);setTracks([]);setPlaylistItems(null);setLoadingTracks(true);
    const current=()=>alive.current&&generation===albumGeneration.current;
    try {const loaded=await loadFavoriteTracks(fav);if(current())setTracks(loaded);}
    catch(err){if(current()){logError("favorites.load-tracks",err);if(err instanceof Error&&['SQLITE_LEGACY_FAVORITE_REQUIRES_RESOLUTION','SQLITE_FAVORITE_REFERENCE_UNAVAILABLE'].includes(err.message))alert(t("favorites.legacyLocalRequiresResolution"));}}
    finally {if(current())setLoadingTracks(false);}
  };

  const request = usePlaybackAttempt(JSON.stringify([selectedIdentity, activeTab, search, isPlaybackAvailable]));
  const [, setAvailabilityVersion] = useState(0);
  // A Local album whose files vanished after the last index: say so, remember it for
  // this session only, and leave the stored favorite untouched. The note is cleared
  // when the album starts again. Any other failure keeps the generic playback notice.
  const runFavoritePlayback = (fav: FavoriteAlbum, action: (intent: PlaybackIntent) => Promise<boolean>) =>
    request.run(async intent => {
      const outcome = await guardFavoritePlayback(fav, () => action(intent));
      if (outcome !== "skipped" && alive.current) setAvailabilityVersion(version => version + 1);
      if (outcome === "missing" && intent.current()) alert(t("favorites.movedAlert"));
      if (outcome === "source-unavailable" && intent.current()) alert(t("favorites.sourceUnavailableAlert"));
    });
  const handlePlayAll = (startIndex = 0, explicitSelection = false) => {
    if (!isPlaybackAvailable) return;
    if (loadingTracks || !selectedAlbum || tracks.length === 0) return;
    const meta = tracks.map((track) => ({
      ...metadata(track, selectedAlbum),
      thumb: selectedAlbum.source === "local" ? selectedAlbum.thumb || null : null,
      plex_image: selectedAlbum.source === "plex" ? selectedAlbum.plex_image || null : null,
    }));
    void runFavoritePlayback(selectedAlbum, async intent => { await audioService.playTracks(meta, startIndex, intent, explicitSelection); return true; });
  };

  const handleQuickPlayCard = async (e: React.MouseEvent, fav: FavoriteAlbum) => {
    e.stopPropagation();
    if (!isPlaybackAvailable) return;
    if (!sourceEnabled(config, fav.source)) return;
    if (fav.exists === false || moved(fav)) {
      alert(unavailableMessage(fav));
      return;
    }

    await runFavoritePlayback(fav, async intent => {
      const loaded=await loadFavoriteTracks(fav);
      if(!intent.current())return false;
      const meta=loaded.map(track=>({...metadata(track,fav),thumb:fav.source==='local'?fav.thumb||null:null,plex_image:fav.source==='plex'?fav.plex_image||null:null}));
      if(!meta.length)return false;
      await audioService.playTracks(meta,0,intent);return true;
    });
  };

  const formatDuration = (secs?: number) => {
    if (!secs || isNaN(secs)) return "--:--";
    const m = Math.floor(secs / 60);
    const s = Math.floor(secs % 60);
    return `${m}:${s.toString().padStart(2, "0")}`;
  };

  const toPlaylistItem = (track: (typeof tracks)[number]): NewPlaylistItem | null => {
    const mediaLocator = track.media_locator ?? (track.uri
      ? { kind: "local" as const, uri: track.uri }
      : null);
    if (loadingTracks || !mediaLocator || !selectedAlbum) return null;
    return {
      media_locator: mediaLocator,
      metadata: {
        title: track.title,
        artist: track.artist,
        album: selectedAlbum.title,
        duration: track.duration,
      },
    };
  };

  const albumPlaylistItems = () =>
    tracks.map(toPlaylistItem).filter((item): item is NewPlaylistItem => item !== null);

  const currentList = favorites.filter((f) => f.source === activeTab && Boolean(f.id));
  const filtered = currentList.filter(
    (f) =>
      normalizeLocalNavigationText(f.title || "").includes(normalizeLocalNavigationText(search)) ||
      normalizeLocalNavigationText(f.artist || "").includes(normalizeLocalNavigationText(search))
  );
  const sqliteAlbumForFavorite = (favorite: FavoriteAlbum): LocalAlbum | null =>
    localAlbumForFavorite(favorite, localAlbums, sqliteBacked);

  return (
    <main className="min-h-0 min-w-0 flex-1 flex flex-col overflow-hidden bg-[var(--theme-surface-base,#121212)] select-none">
      <PlaybackRequestNotice failure={request.failure} />{queueActions.menu}
      <div className="flex shrink-0 items-center justify-between p-8 pb-4 border-b border-[color:var(--theme-border-soft,#222222)]">
        <div className="flex items-center space-x-3">
          {selectedAlbum && (
            <button
              onClick={closeAlbum}
              className="p-1.5 rounded-lg bg-[var(--theme-surface-raised,#1E1E1E)] border border-[color:var(--theme-border-soft,#333333)] hover:bg-[var(--theme-surface-hover,#2A2A2A)] text-[color:var(--theme-fg-primary,#ffffff)] transition-colors cursor-pointer mr-1"
              title={t("favorites.back")}
            >
              <ArrowLeft size={16} />
            </button>
          )}

          <div>
            <h2 className="text-2xl font-bold text-[color:var(--theme-fg-primary,#ffffff)] tracking-tight flex items-center space-x-2">
              <Heart size={22} className="text-[color:var(--theme-fg-accent,#E5A00D)]" fill="#E5A00D" />
              <span>{selectedAlbum ? selectedAlbum.title : t("favorites.title")}</span>
            </h2>
            <p className="text-xs text-[color:var(--theme-fg-muted,#888888)] mt-0.5">
              {selectedAlbum
                ? selectedAlbum.artist
                : remoteTab && remoteCount[remoteTab] === undefined ? t(`${remoteTab}.subtitle`) : t("favorites.count", { count: remoteTab ? remoteCount[remoteTab] : filtered.length })}
            </p>
          </div>
        </div>

        {!selectedAlbum && !remoteTab && (
          <div className="flex items-center space-x-4">
            <div className="relative flex items-center w-64">
              <Search size={14} className="absolute left-3 text-[color:var(--theme-fg-muted,#666666)]" />
              <input
                type="text"
                value={search}
                onChange={(e) => setSearch(e.target.value)}
                placeholder={t("favorites.filterPlaceholder")}
                className="w-full bg-[var(--theme-surface-panel,#1A1A1A)] border border-[color:var(--theme-border-soft,#2B2B2B)] rounded-lg pl-9 pr-3 py-1.5 text-xs text-[color:var(--theme-fg-primary,#ffffff)] placeholder-[color:var(--theme-fg-muted,#666666)] outline-none focus:border-[color:var(--theme-border-accent,#E5A00D)] transition-colors"
              />
            </div>
          </div>
        )}
      </div>

      {!selectedAlbum && shownSources.length > 0 && <LibrarySourceTabs source={activeTab} idPrefix="favorites-source"
        label={t("favorites.sourceTabs")} sources={shownSources}
        labels={{ ...remoteLabel("navidrome"), ...remoteLabel("jellyfin"), local: `${t("favorites.tabLocal")}${loading ? "" : ` (${favorites.filter(item => item.source === "local" && item.id).length})`}`, plex: `${t("favorites.tabPlex")}${loading ? "" : ` (${favorites.filter(item => item.source === "plex" && item.id).length})`}` }}
        onChange={source => { setActiveTab(source); closeAlbum(); }} />}

      <div id={!selectedAlbum ? "favorites-source-panel" : undefined} role={!selectedAlbum ? "tabpanel" : undefined}
        aria-labelledby={!selectedAlbum ? `favorites-source-${activeTab}` : undefined}
        className={remoteTab ? "min-h-0 flex-1 flex flex-col overflow-hidden" : "flex-1 overflow-y-auto p-8"}>
        {remoteTab && remoteConfigured[remoteTab] ? <RemoteSource key={remoteTab} kind={remoteTab}><NavidromeView available={isPlaybackAvailable} favoritesOnly embedded onFavoritesChange={(count, connectionId) => { if (remoteConnection.current[remoteTab] === connectionId) publishRemoteCount(remoteTab, count); }} /></RemoteSource> : selectedAlbum ? (
          <div className="space-y-8 animate-in fade-in duration-100">
            <div className="flex items-end space-x-6">
              <div className="relative w-52 h-52 rounded-xl bg-[var(--theme-surface-raised,#202020)] border border-[color:var(--theme-border-soft,#2B2B2B)] overflow-hidden shrink-0 shadow-2xl flex items-center justify-center">
                {selectedAlbum.source === "plex" && selectedAlbum.plex_image ? (
                  <PlexImage
                    image={selectedAlbum.plex_image}
                    alt=""
                    className="w-full h-full object-cover"
                    fallback={<Disc3 size={64} className="text-[color:var(--theme-fg-faint,#444444)]" />}
                  />
                ) : selectedAlbum.thumb ? (
                  <img src={selectedAlbum.thumb} alt="" className="w-full h-full object-cover" />
                ) : selectedAlbum.source === "local" && sqliteBacked ? (
                  <FavoriteLocalArtwork favorite={selectedAlbum} album={sqliteAlbumForFavorite(selectedAlbum)}
                    localAlbums={localAlbums} artworkReady={sqliteArtworkReady} alt={selectedAlbum.title}
                    className="w-full h-full object-cover"
                    fallback={<div className="absolute inset-0 flex items-center justify-center text-[color:var(--theme-fg-faint,#444444)]"><Disc3 size={64} /></div>} />
                ) : (
                  <Disc3 size={64} className="text-[color:var(--theme-fg-faint,#444444)]" />
                )}
              </div>

              <div className="space-y-3">
                <span className="text-xs font-bold text-[color:var(--theme-fg-accent,#E5A00D)] uppercase tracking-wider flex items-center space-x-1">
                  <Heart size={13} fill="#E5A00D" />
                  <span>
                    {selectedAlbum.title} (
                    {selectedAlbum.source === "local"
                      ? t("favorites.tabLocal")
                      : t("favorites.tabPlex")}
                    )
                  </span>
                </span>
                <h1 className="text-3xl font-black text-[color:var(--theme-fg-primary,#ffffff)]">{selectedAlbum.title}</h1>
                <p className="text-base text-[color:var(--theme-fg-secondary,#CCCCCC)] font-medium">{selectedAlbum.artist}</p>
                <p className="text-xs text-[color:var(--theme-fg-muted,#777777)]">
                  {selectedAlbum.year ? `${selectedAlbum.year} • ` : ""}
                  {t("common.trackCount", { count: tracks.length })}
                </p>

                <div className="pt-2 flex items-center space-x-3">
                  <button
                    onClick={() => handlePlayAll(0)}
                    disabled={!isPlaybackAvailable || tracks.length === 0}
                    className="flex items-center space-x-2 px-6 py-2.5 rounded-xl bg-[#E5A00D] hover:bg-[#F5B01D] text-black font-bold text-xs shadow-lg transition-transform active:scale-95 cursor-pointer disabled:opacity-50"
                  >
                    <Play size={16} fill="black" />
                    <span>{t("favorites.playAlbum")}</span>
                  </button>

                  <button
                    type="button"
                    onClick={() => setPlaylistItems(albumPlaylistItems())}
                    disabled={tracks.length === 0}
                    className="flex items-center space-x-2 rounded-xl border border-[color:var(--theme-border-soft,#333333)] bg-[var(--theme-surface-raised,#222222)] px-4 py-2.5 text-xs font-semibold text-[color:var(--theme-fg-primary,#ffffff)] hover:bg-[var(--theme-surface-hover,#2A2A2A)] disabled:opacity-50"
                    title={t("playlists.addAlbum")}
                  >
                    <ListPlus size={15} />
                    <span>{t("playlists.addAlbum")}</span>
                  </button>

                  <button
                    onClick={(e) => handleToggleFav(e, selectedAlbum)}
                    className="flex items-center space-x-2 px-4 py-2.5 rounded-xl bg-[var(--theme-surface-raised,#222222)] hover:bg-[var(--theme-surface-hover,#2A2A2A)] text-xs font-semibold text-[color:var(--theme-fg-accent,#E5A00D)] border border-[color:var(--theme-border-soft,#333333)] transition-colors cursor-pointer"
                  >
                    <Heart size={15} fill="#E5A00D" />
                    <span>{t("favorites.removeFavorite")}</span>
                  </button>
                </div>
              </div>
            </div>

            {loadingTracks ? (
              <div className="h-40 flex items-center justify-center text-xs text-[color:var(--theme-fg-muted,#666666)]">
                {t("plex.loading")}
              </div>
            ) : (
              <div className="bg-[var(--theme-surface-base,#141414)] border border-[color:var(--theme-border-soft,#222222)] rounded-xl overflow-hidden divide-y divide-[color:var(--theme-border-soft,#1D1D1D)]">
                <div className="grid grid-cols-12 items-center gap-2 px-4 py-2.5 text-[11px] font-bold text-[color:var(--theme-fg-muted,#666666)] uppercase tracking-wider bg-[var(--theme-surface-panel,#181818)]">
                  <span className="col-span-1 text-center">#</span>
                  <div className="col-span-8 flex min-w-0 flex-wrap items-center justify-between gap-x-3 gap-y-1">
                    <span>{t("plex.tracks")} ({tracks.length})</span>
                    {selectedAlbum && !loadingTracks && tracks.length > 0 && selection.toolbar}
                  </div>
                  <span className="col-span-3 text-right flex items-center justify-end space-x-1">
                    <Clock size={12} />
                    <span>{t("player.queue")}</span>
                  </span>
                </div>

                {tracks.map((tItem, idx) => (
                  <div
                    key={tItem.uri || (tItem.media_locator?.kind === "plex" ? tItem.media_locator.part_key : `${tItem.title}-${idx}`)}
                    onClick={event => { if (!selection.click(event, idx)) handlePlayAll(idx, true); }}
                    onContextMenu={event => queueActions.open(event, { track: metadata(tItem, selectedAlbum), album: async () => tracks.map(track => metadata(track, selectedAlbum)) })}
                    aria-disabled={!isPlaybackAvailable}
                    className={`${selection.checked(idx) ? "track-selected " : ""}grid grid-cols-12 px-4 py-3 text-xs items-center transition-colors group ${
                      isPlaybackAvailable
                        ? "hover:bg-[var(--theme-surface-raised,#1E1E1E)] cursor-pointer"
                        : "opacity-60 cursor-not-allowed"
                    }`}
                  >
                    <span className="col-span-1 text-center font-mono text-[color:var(--theme-fg-muted,#666666)] group-hover:text-[color:var(--theme-fg-accent,#E5A00D)]">
                      {selection.checkbox(idx)}<span className="ml-1">{idx + 1}</span>
                    </span>
                    <div className="col-span-8 flex flex-col pr-2">
                      <span className="font-semibold text-[color:var(--theme-fg-primary,#ffffff)] group-hover:text-[color:var(--theme-fg-accent,#E5A00D)] transition-colors truncate">
                        {tItem.title}
                      </span>
                      <span className="text-[11px] text-[color:var(--theme-fg-muted,#777777)] truncate">{tItem.artist}</span>
                    </div>
                    <div className="col-span-3 flex items-center justify-end gap-3">
                      <span className="font-mono text-[color:var(--theme-fg-muted,#888888)]">
                        {formatDuration(tItem.duration)}
                      </span>
                      <button
                        type="button"
                        onClick={(event) => {
                          event.stopPropagation();
                          const item = toPlaylistItem(tItem);
                          if (item) setPlaylistItems([item]);
                        }}
                        className="rounded-md p-1.5 text-[color:var(--theme-fg-muted,#777777)] hover:bg-[var(--theme-surface-hover,#2A2A2A)] hover:text-[color:var(--theme-fg-accent,#E5A00D)]"
                        title={t("playlists.addTrack")}
                      >
                        <ListPlus size={15} />
                      </button>
                    </div>
                  </div>
                ))}
              </div>
            )}
          </div>
        ) : loading ? (
          <div className="h-60 flex items-center justify-center text-xs text-[color:var(--theme-fg-muted,#666666)]">
            {t("plex.loading")}
          </div>
        ) : filtered.length === 0 ? (
          <div className="h-60 flex flex-col items-center justify-center text-[color:var(--theme-fg-muted,#666666)] space-y-2">
            <Heart size={36} className="opacity-30 text-[color:var(--theme-fg-accent,#E5A00D)]" />
            <span className="text-xs">
              {activeTab === "local" ? t("favorites.emptyLocal") : t("favorites.emptyPlex")}
            </span>
            <span className="text-[11px] text-[color:var(--theme-fg-faint,#555555)]">{t("favorites.emptyHint")}</span>
          </div>
        ) : (
          <div className="grid grid-cols-[repeat(auto-fill,minmax(170px,1fr))] gap-6">
            {filtered.map((fav) => {
              const isMissing = fav.exists === false || moved(fav) || isFavoriteFilesMissing(fav);
              return (
                <div
                  key={JSON.stringify([fav.source, fav.id, fav.path_or_key])}
                  onClick={() => handleOpenAlbum(fav)}
                  onContextMenu={event => { if (!isMissing) queueActions.open(event, albumRequest(fav)); }}
                  className={`group flex flex-col cursor-pointer ${isMissing ? "opacity-60" : ""}`}
                >
                  <div className="relative aspect-square w-full rounded-lg bg-[var(--theme-surface-raised,#202020)] overflow-hidden mb-2.5 shadow-md">
                    {!isMissing && <span className="album-queue-trigger">{queueActions.trigger(albumRequest(fav))}</span>}
                    {fav.source === "plex" && fav.plex_image ? (
                      <PlexImage
                        image={fav.plex_image}
                        alt={fav.title}
                        className="w-full h-full object-cover transition-transform duration-300 group-hover:scale-105"
                        loading="lazy"
                        fallback={
                          <div className="w-full h-full flex items-center justify-center text-[color:var(--theme-fg-faint,#444444)]">
                            <Disc3 size={40} />
                          </div>
                        }
                      />
                    ) : fav.thumb ? (
                      <img
                        src={fav.thumb}
                        alt={fav.title}
                        className="w-full h-full object-cover transition-transform duration-300 group-hover:scale-105"
                        loading="lazy"
                      />
                    ) : fav.source === "local" && sqliteBacked ? (
                      <FavoriteLocalArtwork favorite={fav} album={sqliteAlbumForFavorite(fav)}
                        localAlbums={localAlbums} artworkReady={sqliteArtworkReady} alt={fav.title}
                        className="w-full h-full object-cover transition-transform duration-300 group-hover:scale-105"
                        fallback={<div className="absolute inset-0 flex items-center justify-center text-[color:var(--theme-fg-faint,#444444)]"><Disc3 size={40} /></div>} />
                    ) : (
                      <div className="w-full h-full flex items-center justify-center text-[color:var(--theme-fg-faint,#444444)]">
                        <Disc3 size={40} />
                      </div>
                    )}
                    <button data-theme-surface="contrast"
                      onClick={(e) => handleToggleFav(e, fav)}
                      className="absolute top-2 right-2 p-1.5 rounded-full bg-black/60 hover:bg-black/80 text-[color:var(--theme-fg-accent,#E5A00D)] transition-transform active:scale-90 cursor-pointer shadow"
                      title={t("favorites.removeFavorite")}
                    >
                      <Heart size={14} fill="#E5A00D" />
                    </button>

                    {isMissing && (
                      <div data-theme-surface="contrast" className="absolute inset-0 bg-black/75 flex flex-col items-center justify-center p-3 text-center">
                        <AlertTriangle size={24} className="text-[color:var(--theme-fg-accent,#FFB020)] mb-1" />
                        <span className="text-[11px] font-bold text-[color:var(--theme-fg-primary,#ffffff)]">
                          {t(unresolvedBackupReference(fav.path_or_key) ? "backup.unresolved" : "favorites.missingDisk")}
                        </span>
                      </div>
                    )}

                    {!isMissing && <CoverPlay label={t("favorites.playAlbum")} disabled={!isPlaybackAvailable} onPlay={e => handleQuickPlayCard(e, fav)} />}
                  </div>

                  <span className="text-sm font-semibold text-[color:var(--theme-fg-primary,#ffffff)] truncate" title={fav.title}>
                    {fav.title}
                  </span>
                  <span className="text-xs text-[color:var(--theme-fg-secondary,#999999)] truncate mt-0.5" title={fav.artist}>
                    {fav.artist}
                  </span>
                  <span className="text-[11px] text-[color:var(--theme-fg-muted,#666666)] mt-0.5">
                    {fav.year ? `${fav.year} • ` : ""}
                    {fav.source === "local" ? t("favorites.tabLocal") : t("favorites.tabPlex")}
                  </span>
                </div>
              );
            })}
          </div>
        )}
      </div>
      {playlistItems && (
        <PlaylistPickerModal
          items={playlistItems}
          title={playlistItems.length === 1 ? t("playlists.addTrack") : t("playlists.addAlbum")}
          onClose={() => setPlaylistItems(null)}
        />
      )}
    </main>
  );
};

export default FavoritesView;
