import type { TrackMetadata } from "../types/audio";
import { audioService } from "../services/audio";
import { plexService } from "../services/plex";
import { sqliteLibrary } from "../services/sqliteLibrary";
import { localAlbumCatalog } from "./localAlbumCatalogSession";
import { localAlbumForMedia } from "./playerNavigation";
import { flattenAlbumDiscs } from "./localAlbumDiscs";
import { localQueueTrack, plexQueueTrack } from "./queueActions";

export async function resolveSqliteAlbumForTrack(uri: string) {
  if (!uri.startsWith("sqlite-track://") && !uri.startsWith("sqlite-cue://")) {
    throw "QUEUE_INSERT_ALBUM_UNAVAILABLE";
  }
  const albumId = await sqliteLibrary.albumForTrack(uri);
  if (!albumId) throw "QUEUE_INSERT_ALBUM_UNAVAILABLE";
  const albums = await audioService.getLocalAlbums();
  const album = albums.find(candidate => candidate.id === albumId);
  if (!album) throw "QUEUE_INSERT_ALBUM_UNAVAILABLE";
  const groups = await audioService.getLocalAlbumTracks(albumId);
  // The locator and album tracks are read through separate IPC calls. Confirm
  // the exact queued identity still belongs to this album after that boundary.
  if (!groups.length || !flattenAlbumDiscs(groups).tracks.some(item => item.path === uri)) {
    throw "QUEUE_INSERT_ALBUM_UNAVAILABLE";
  }
  return { album, groups };
}

// Called only by an explicit whole-album menu action. Never infer album identity
// from title/artist or scan physical folders. Unknown identity refuses the action.
export async function loadQueuedAlbum(track: TrackMetadata, queueIndex?: number): Promise<TrackMetadata[]> {
  const locator = track.media_locator;
  if (locator?.kind === "plex" && queueIndex !== undefined) {
    const { navigation } = await plexService.resolvePlayerNavigation({ kind: "plex", server_id: locator.server_id, part_key: locator.part_key, queue_index: queueIndex });
    return (await plexService.getAlbumTracks(navigation.album.rating_key)).map(item => plexQueueTrack(item, navigation.album));
  }
  const uri = locator?.kind === "local" ? locator.uri : !locator ? track.uri : undefined;
  if (!uri) throw "QUEUE_INSERT_ALBUM_UNAVAILABLE";
  if (uri.startsWith("sqlite-track://") || uri.startsWith("sqlite-cue://")) {
    const { album, groups } = await resolveSqliteAlbumForTrack(uri);
    return flattenAlbumDiscs(groups).tracks.map(item => localQueueTrack(item, album));
  }
  const snapshot = localAlbumCatalog.getSnapshot();
  const albums = snapshot.loaded ? snapshot.albums : await audioService.getLocalAlbums();
  const album = localAlbumForMedia({ kind: "local", uri, queue_index: 0 }, albums);
  if (!album) throw "QUEUE_INSERT_ALBUM_UNAVAILABLE";
  return flattenAlbumDiscs(await audioService.getLocalAlbumTracks(album.id)).tracks.map(item => localQueueTrack(item, album));
}

export async function loadLocalAlbumQueue(album: import("../types/local").LocalAlbum): Promise<TrackMetadata[]> {
  const discs = await audioService.getLocalAlbumTracks(album.id);
  return flattenAlbumDiscs(discs).tracks.map(track => localQueueTrack(track, album));
}
