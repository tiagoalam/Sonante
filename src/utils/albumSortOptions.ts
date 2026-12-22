// Single source of the album sort modes, in display order. The main app and the
// Remote UI both build their selectors from these lists; the Remote server maps
// the same values to its own paged ordering.
export const LOCAL_ALBUM_SORT_MODES = [
  "album-asc", "album-desc", "artist-asc", "artist-desc",
  "year-newest", "year-oldest", "added-newest", "added-oldest",
] as const;
export type LocalAlbumSortMode = typeof LOCAL_ALBUM_SORT_MODES[number];

export const PLEX_ALBUM_SORT_MODES = [
  "added_recent", "album_asc", "album_desc", "artist_asc", "artist_desc", "year_desc", "year_asc",
] as const;
export type PlexAlbumSortMode = typeof PLEX_ALBUM_SORT_MODES[number];
