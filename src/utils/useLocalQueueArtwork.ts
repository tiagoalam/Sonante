import { useEffect, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import type { PlaybackStatus, QueueArtworkContext, TrackMetadata } from "../types/audio";
import { localAlbumCatalog } from "./localAlbumCatalogSession";
import { localArtworkResolver } from "./localArtworkSession";
import { artworkReadBlocked } from "./localArtwork";
import { queueItemArtwork } from "./nowPlayingPresentation";
import { localAlbumForMedia } from "./playerNavigation";
import { VisibleQueueArtwork } from "./visibleQueueArtwork";
import { VisibleSqliteQueueAlbums } from "./visibleSqliteQueueAlbums";
import { sqliteLibrary } from "../services/sqliteLibrary";
import { audioService } from "../services/audio";
import { logError } from "./frontendDiagnostics";

const localMedia = (item: TrackMetadata) => item.media_locator?.kind === "navidrome" || item.media_locator?.kind === "jellyfin" || item.media_locator?.kind === "plex" || item.media_locator?.kind === "radio" || item.media_locator?.kind === "upnp" ? null
  : { kind: "local" as const, uri: item.media_locator?.kind === "local" ? item.media_locator.uri : item.uri ?? "", queue_index: 0 };
const sqliteArtworkLocator = (uri: string) => uri.startsWith("sqlite-track://") || uri.startsWith("sqlite-cue://") || uri.startsWith("sqlite-sacd://");
const sqliteSacdLocator = (uri: string) => uri.startsWith("sqlite-sacd://");

export function useLocalQueueArtwork(items: TrackMetadata[], start: number, end: number,
  open: boolean, available: boolean, status: PlaybackStatus | undefined,
  context: QueueArtworkContext | undefined, detached: boolean, visibleIndices?: readonly number[]) {
  const catalog = useSyncExternalStore(localAlbumCatalog.subscribe, localAlbumCatalog.getSnapshot);
  const blocked = !open || !available || !context || context.blocked || !!status?.is_updating;
  const visible = visibleIndices
    ? visibleIndices.map(index => queueItemArtwork(items[index], index, status))
    : items.slice(start, end).map((item, offset) => queueItemArtwork(item, start + offset, status));
  const hasLocal = visible.some(item => (!item.thumb || sqliteSacdLocator(localMedia(item)?.uri ?? "")) && !item.plex_image && !!localMedia(item)?.uri);
  const revision = context?.generation;
  const detachedRevision = useRef<number | undefined>(undefined);
  const detachedBlocked = useRef(true);
  useEffect(() => {
    if (!detached || !context) return;
    const changed = detachedRevision.current !== undefined && detachedRevision.current !== revision;
    const wasBlocked = detachedBlocked.current;
    detachedRevision.current = revision;
    detachedBlocked.current = blocked;
    if (!hasLocal && !localAlbumCatalog.getSnapshot().loaded) return;
    localAlbumCatalog.setUpdating(blocked);
    if (!blocked && changed && !wasBlocked && localAlbumCatalog.getSnapshot().loaded) localAlbumCatalog.requestRefresh();
  }, [detached, revision, blocked, hasLocal, !!context]);
  useEffect(() => {
    if (!blocked && hasLocal) localAlbumCatalog.ensureLoaded(false, true);
  }, [blocked, hasLocal, catalog.loaded, catalog.loading, catalog.mpdBusy, catalog.saveBlocked]);
  const readBlocked = blocked || artworkReadBlocked(!!status?.is_updating, catalog)
    || (detached && (detachedRevision.current !== revision || (detachedBlocked.current && !blocked)));
  useLayoutEffect(() => {
    if (detached) localArtworkResolver.setContext(readBlocked, catalog.albums);
  }, [detached, readBlocked, catalog.albums]);

  // Logical identity only: polling metadata/elapsed changes do not restart reads.
  const queueKey = JSON.stringify(items.map(item => item.media_locator?.kind === "plex"
    ? ["plex", item.media_locator.server_id, item.media_locator.part_key] : ["local", localMedia(item)?.uri]));
  const session = useMemo(() => readBlocked ? null : {}, [readBlocked, queueKey, catalog.albums, revision, context?.onlineEnabled]);
  const [, redraw] = useState(0);
  const online = useRef(false);
  online.current = context?.onlineEnabled ?? false;
  const controller = useMemo(() => new VisibleQueueArtwork(async (album, consumerActive) => {
    const active = () => consumerActive()
      && !artworkReadBlocked(false, localAlbumCatalog.getSnapshot())
      && localAlbumCatalog.getSnapshot().albums.includes(album);
    try {
      if (!active()) return null;
      const sacdAlbum = album.id.startsWith("sqlite-sacd-album:");
      const cover = sacdAlbum
        ? await sqliteLibrary.albumCover(album.folder_path)
        : await localArtworkResolver.resolve(album, false, false, undefined, active);
      if (!active()) return null;
      if (cover || !online.current) return cover;
      const cached = await audioService.getCachedOnlineAlbumCover(album);
      return active() ? cached : null;
    } catch (error) {
      if (active()) logError("artwork.album-load", error);
      return null;
    }
  }, (album, publish) => album.id.startsWith("sqlite-sacd-album:")
    ? () => {}
    : localArtworkResolver.subscribe(album.id, publish), () => redraw(value => value + 1)), []);
  const sqliteAlbums = useMemo(() => new VisibleSqliteQueueAlbums(locator => sqliteLibrary.albumForTrack(locator),
    () => redraw(value => value + 1)), []);
  useLayoutEffect(() => {
    controller.begin(session);
    return () => controller.begin(null);
  }, [controller, session]);
  useLayoutEffect(() => {
    sqliteAlbums.begin(session);
    return () => sqliteAlbums.begin(null);
  }, [sqliteAlbums, session]);
  const visibleArtworkItems = visible.filter(item => (!item.thumb || sqliteSacdLocator(localMedia(item)?.uri ?? "")) && !item.plex_image && item.media_locator?.kind !== "plex");
  const sqliteLocators = visibleArtworkItems.map(item => localMedia(item)?.uri ?? "")
    .filter(sqliteArtworkLocator);
  const sqliteVisibleKey = JSON.stringify(sqliteLocators);
  useEffect(() => { sqliteAlbums.show(sqliteLocators); }, [sqliteAlbums, session, sqliteVisibleKey]);
  const albumForItem = (item: TrackMetadata) => {
    const media = localMedia(item);
    const pathAlbum = localAlbumForMedia(media, catalog.albums);
    if (pathAlbum || !media || !sqliteArtworkLocator(media.uri)) return pathAlbum;
    const id = sqliteAlbums.get(session, media.uri);
    return id ? catalog.albums.find(album => album.id === id) ?? null : null;
  };
  const albums = visibleArtworkItems.map(albumForItem).filter(album => album !== null);
  const visibleKey = JSON.stringify(albums.map(album => album.id));
  useEffect(() => { controller.show(albums); }, [controller, session, visibleKey]);
  return (item: TrackMetadata): TrackMetadata => {
    const uri = localMedia(item)?.uri ?? "";
    if (readBlocked || (item.thumb && !sqliteSacdLocator(uri)) || item.plex_image || item.media_locator?.kind === "plex") return item;
    const cover = controller.get(session, albumForItem(item));
    return cover ? { ...item, thumb: cover } : item;
  };
}
