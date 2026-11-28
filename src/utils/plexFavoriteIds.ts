import type { FavoriteAlbum } from "../types/favorite";

export function plexFavoriteIds(favorites: FavoriteAlbum[]): Set<string> {
  return new Set(
    favorites
      .filter(favorite => favorite.source === "plex" && favorite.id.trim().length > 0)
      .map(favorite => favorite.id.trim()),
  );
}

export function createPlexFavoriteLoader() {
  let identity: unknown;
  let revision = 0;

  const current = (request: number, requestIdentity: unknown) =>
    request === revision && requestIdentity === identity;

  return {
    setIdentity(next: unknown) {
      if (identity === next) return;
      identity = next;
      revision += 1;
    },
    invalidate() {
      revision += 1;
    },
    async load(
      enabled: boolean,
      read: () => Promise<FavoriteAlbum[]>,
    ): Promise<Set<string> | null> {
      const request = ++revision;
      const requestIdentity = identity;
      if (!enabled) return new Set();

      try {
        const favorites = await read();
        return current(request, requestIdentity) ? plexFavoriteIds(favorites) : null;
      } catch (error) {
        if (!current(request, requestIdentity)) return null;
        throw error;
      }
    },
  };
}
