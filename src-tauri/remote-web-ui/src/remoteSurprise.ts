import { pickAlbum, pickPaged } from "../../../src/utils/surprise.ts";
import type { LibraryAlbum, RemoteApiClient } from "./remoteApi.ts";

/** One record of a source, at random. Only reads: nothing plays until it is asked. */
export async function drawRemoteAlbum(client: Pick<RemoteApiClient, "getLibraryAlbums" | "getLibraryExplore">,
  source: string, last: string | null, random = Math.random): Promise<LibraryAlbum | null> {
  const id = (album: LibraryAlbum) => album.id;
  // Subsonic and Jellyfin draw on the server: their random shelf covers the whole library.
  if (source === "navidrome" || source === "jellyfin") return pickAlbum((await client.getLibraryExplore(undefined, source)).suggested, id, last, random);
  return pickPaged(offset => client.getLibraryAlbums(source, offset), id, last, null, random);
}
