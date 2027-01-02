import { useEffect, useState } from "react";
import { pickAlbum, pickPaged } from "../utils/surprise";
import { loadLocalAlbumQueue } from "../utils/queueAlbumLoader";
import { localArtworkResolver } from "../utils/localArtworkSession";
import { playPlexAlbum } from "../utils/plexAlbumPlayback";
import { audioService } from "../services/audio";
import { plexService } from "../services/plex";
import type { LocalAlbum } from "../types/local";
import type { PlexAlbum } from "../types/plex";
import type { NavidromeAlbum } from "../types/navidrome";
import type { useRemoteSource } from "./source/RemoteSource";
import { AlbumArtworkPlaceholder } from "./AlbumArtworkPlaceholder";
import { PlexImage } from "./PlexImage";
import { Artwork } from "./NavidromeArtwork";
import type { SurprisePick } from "./SurpriseAlbum";

function LocalCover({ album }: { album: LocalAlbum }) {
  const [cover, setCover] = useState<string | null>(() => localArtworkResolver.get(album.id));
  useEffect(() => {
    let mounted = true;
    if (!cover) void localArtworkResolver.resolve(album, () => false, () => false, () => {}, () => mounted)
      .then(value => { if (mounted) setCover(value); }).catch(() => {});
    return () => { mounted = false; };
  }, [album]);
  return cover ? <img src={cover} alt="" /> : <AlbumArtworkPlaceholder />;
}

export async function localSurprise(albums: readonly LocalAlbum[], last: string | null): Promise<SurprisePick | null> {
  const album = pickAlbum(albums.filter(item => item.playback_available !== false), item => item.id, last);
  return album && { id: album.id, title: album.title, artist: album.artist, cover: <LocalCover album={album} />,
    play: async intent => audioService.playTracks(await loadLocalAlbumQueue(album), 0, intent) };
}

export async function plexSurprise(albums: readonly PlexAlbum[], last: string | null): Promise<SurprisePick | null> {
  const album = pickAlbum(albums, item => item.rating_key, last);
  return album && { id: album.rating_key, title: album.title, artist: album.artist,
    cover: album.thumb ? <PlexImage image={album.thumb} alt="" fallback={<AlbumArtworkPlaceholder />} /> : <AlbumArtworkPlaceholder />,
    play: intent => playPlexAlbum(album, plexService.getAlbumTracks,
      async (tracks, index, request) => { await audioService.playTracks(tracks, index, request); }, () => intent.current(), intent) };
}

/** Subsonic and Jellyfin. */
export async function remoteSurprise(service: ReturnType<typeof useRemoteSource>["service"], connection: string,
  genre: string | null, last: string | null): Promise<SurprisePick | null> {
  const id = (item: NavidromeAlbum) => item.id;
  const album = genre === null
    // Without a genre the server draws: its random shelf.
    ? pickAlbum((await service.explore(connection)).suggested, id, last)
    : await pickPaged(async offset => {
      const page = await service.albums(connection, "", "name", offset, 18, { genre });
      return { items: page.albums, total: page.total ?? null };
      // Some Subsonic servers only say the size of a genre in the genre list.
    }, id, last, (await service.genres(connection)).find(item => item.name === genre)?.album_count ?? null);
  return album && { id: album.id, title: album.title, artist: album.artist, cover: <Artwork connection={connection} id={album.cover_id} />,
    play: intent => service.play(connection, album.id, 0, intent) };
}
