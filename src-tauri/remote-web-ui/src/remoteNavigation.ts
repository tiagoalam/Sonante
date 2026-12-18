import type { LibraryArtistReference } from "./remoteApi.ts";

export type ArtistNavigationDetail = {
  artist: LibraryArtistReference;
  sourceId: string | null;
  sourceName?: string;
  albumCount?: number;
};

export type RemoteView = "home" | "now" | "queue" | "library" | "search" | "explore" | "favorites" | "playlists" | "personalCollections" | "radio" | "audio" | "equalizer" | "sources" | "settings" | "about" | "screen";
export type AlbumReturnState = { view: RemoteView; scroll: number };

export function albumCardOpenHandler(albumId: string, openAlbum: (id: string) => void): () => void {
  return () => openAlbum(albumId);
}

export function beginAlbumNavigation(currentView: RemoteView, scroll: number, albumId: string) {
  return {
    view: currentView === "library" || currentView === "search" ? currentView : "library",
    selectedAlbum: albumId,
    returnTo: { view: currentView, scroll },
  };
}

export function returnFromAlbum(returnTo: AlbumReturnState) {
  return { view: returnTo.view, selectedAlbum: null, scroll: returnTo.scroll };
}

export function libraryDetailSurface(selectedAlbum: string | null, hasSelectedArtist: boolean): "album" | "artist" | "collection" {
  if (selectedAlbum !== null) return "album";
  return hasSelectedArtist ? "artist" : "collection";
}

export function artistNavigationDetail(
  artist: LibraryArtistReference,
  sourceId: string | null,
  sourceName?: string,
  albumCount?: number,
): ArtistNavigationDetail {
  return { artist, sourceId, sourceName, albumCount };
}
