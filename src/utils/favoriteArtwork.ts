import type { FavoriteAlbum } from "../types/favorite";
import type { LocalAlbum } from "../types/local";

export function sqliteFavoriteArtworkIdentity(
  favorite: Pick<FavoriteAlbum, "id" | "source" | "path_or_key">,
  sqliteBacked: boolean,
): string | null {
  if (!sqliteBacked || favorite.source !== "local" || !favorite.path_or_key.startsWith("sqlite-album://")) return null;
  return JSON.stringify([favorite.id, favorite.path_or_key]);
}

export function localAlbumArtworkIdentity(album: Pick<LocalAlbum, "id" | "folder_path">): string {
  return JSON.stringify([album.id, album.folder_path]);
}

/** Resolves a Local album favorite only through its stored catalog identity. */
export function localAlbumForFavorite(
  favorite: Pick<FavoriteAlbum, "id" | "source" | "path_or_key">,
  albums: readonly LocalAlbum[],
  sqliteBacked: boolean,
): LocalAlbum | null {
  const sqliteIdentity = sqliteFavoriteArtworkIdentity(favorite, sqliteBacked);
  if (sqliteIdentity) return albums.find(album => localAlbumArtworkIdentity(album) === sqliteIdentity) ?? null;
  if (sqliteBacked) return null;

  const exactIdentity = albums.filter(album => album.id === favorite.id && album.folder_path === favorite.path_or_key);
  if (exactIdentity.length === 1) return exactIdentity[0];
  if (exactIdentity.length > 1) return null;
  const samePath = albums.filter(album => album.folder_path === favorite.path_or_key);
  return samePath.length === 1 ? samePath[0] : null;
}

/**
 * Display-only availability of a SQLite-backed Local favorite. The stored
 * favorite is never modified. A favorite is unavailable only when the catalog
 * view is fully loaded and has no available album with its exact identity;
 * until then it keeps the state it was stored with.
 */
export function sqliteFavoriteUnavailable(
  favorite: Pick<FavoriteAlbum, "id" | "source" | "path_or_key">,
  albums: readonly LocalAlbum[],
  sqliteBacked: boolean,
  catalogReady: boolean,
): boolean {
  if (!catalogReady) return false;
  if (!sqliteFavoriteArtworkIdentity(favorite, sqliteBacked)) return false;
  return localAlbumForFavorite(favorite, albums, sqliteBacked) === null;
}
