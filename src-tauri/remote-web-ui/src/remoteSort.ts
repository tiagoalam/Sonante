import {
  LOCAL_ALBUM_SORT_MODES, PLEX_ALBUM_SORT_MODES,
  type LocalAlbumSortMode, type PlexAlbumSortMode,
} from "../../../src/utils/albumSortOptions.ts";
import type { NavidromeSort } from "../../../src/types/navidrome.ts";

/** The shared type also names the orders of Jellyfin, which the Remote does not browse. */
type SubsonicSort = Extract<NavidromeSort, "recent" | "name">;

export type RemoteAlbumSort = LocalAlbumSortMode | PlexAlbumSortMode | SubsonicSort;

/** The desktop's Subsonic choices; the server pages both (`getAlbumList2`). */
const SUBSONIC_ALBUM_SORT_MODES: readonly SubsonicSort[] = ["recent", "name"];

/** The modes offered for a source: the main app's own lists, nothing Remote-specific. */
export function albumSortModesFor(sourceId: string | null | undefined): readonly RemoteAlbumSort[] {
  // `null` is Local's "all libraries" scope.
  if (sourceId === null || sourceId?.startsWith("sqlite-")) return LOCAL_ALBUM_SORT_MODES;
  if (sourceId?.startsWith("plex-")) return PLEX_ALBUM_SORT_MODES;
  if (sourceId === "navidrome") return SUBSONIC_ALBUM_SORT_MODES;
  return [];
}

/** Same defaults as the main app: local by album A–Z, Plex and Subsonic by recently added. */
export function defaultAlbumSort(sourceId: string | null | undefined): RemoteAlbumSort | undefined {
  return sourceId?.startsWith("plex-") ? "added_recent" : sourceId === "navidrome" ? "recent"
    : sourceId === null || sourceId?.startsWith("sqlite-") ? "album-asc" : undefined;
}

export const albumSortLabelKey = {
  "album-asc": "sortAlbumAsc", "album-desc": "sortAlbumDesc", "artist-asc": "sortArtistAsc", "artist-desc": "sortArtistDesc",
  "year-newest": "sortYearNewest", "year-oldest": "sortYearOldest", "added-newest": "sortAddedNewest", "added-oldest": "sortAddedOldest",
  recent: "sortAddedRecent", name: "sortAlbumAsc", added_recent: "sortAddedRecent", album_asc: "sortAlbumAsc", album_desc: "sortAlbumDesc", artist_asc: "sortArtistAsc",
  artist_desc: "sortArtistDesc", year_desc: "sortYearNewest", year_asc: "sortYearOldest",
} as const satisfies Record<RemoteAlbumSort, string>;

/** Keeps a remembered choice only when the active source offers it. */
export function validAlbumSort(sourceId: string | null | undefined, sort: string): RemoteAlbumSort | undefined {
  const modes = albumSortModesFor(sourceId);
  return modes.find((mode) => mode === sort) ?? defaultAlbumSort(sourceId);
}
