import {
  LOCAL_ALBUM_SORT_MODES, PLEX_ALBUM_SORT_MODES,
  type LocalAlbumSortMode, type PlexAlbumSortMode,
} from "../../../src/utils/albumSortOptions.ts";
import type { NavidromeSort } from "../../../src/types/navidrome.ts";

export type RemoteAlbumSort = LocalAlbumSortMode | PlexAlbumSortMode | NavidromeSort;

/** The desktop's own choices for the music servers, which order and page the albums themselves. */
const SERVER_ALBUM_SORT_MODES: Record<string, readonly NavidromeSort[]> = {
  navidrome: ["recent", "name"],
  jellyfin: ["recent", "name", "artist", "year"],
};

/** The modes offered for a source: the main app's own lists, nothing Remote-specific. */
export function albumSortModesFor(sourceId: string | null | undefined): readonly RemoteAlbumSort[] {
  // `null` is Local's "all libraries" scope.
  if (sourceId === null || sourceId?.startsWith("sqlite-")) return LOCAL_ALBUM_SORT_MODES;
  if (sourceId?.startsWith("plex-")) return PLEX_ALBUM_SORT_MODES;
  return SERVER_ALBUM_SORT_MODES[sourceId ?? ""] ?? [];
}

/** Subsonic lists a genre or an artist in its own order; Jellyfin, only an artist. */
export function albumSortApplies(sourceId: string | null | undefined, filter: string | undefined): boolean {
  return !filter || !(sourceId === "navidrome" || sourceId === "jellyfin" && filter === "artist");
}

/** The Remote opens every source by recently added. */
export function defaultAlbumSort(sourceId: string | null | undefined): RemoteAlbumSort | undefined {
  return sourceId?.startsWith("plex-") ? "added_recent" : SERVER_ALBUM_SORT_MODES[sourceId ?? ""] ? "recent"
    : sourceId === null || sourceId?.startsWith("sqlite-") ? "added-newest" : undefined;
}

export const albumSortLabelKey = {
  "album-asc": "sortAlbumAsc", "album-desc": "sortAlbumDesc", "artist-asc": "sortArtistAsc", "artist-desc": "sortArtistDesc",
  "year-newest": "sortYearNewest", "year-oldest": "sortYearOldest", "added-newest": "sortAddedNewest", "added-oldest": "sortAddedOldest",
  recent: "sortAddedRecent", name: "sortAlbumAsc", artist: "sortArtistAsc", year: "sortYearNewest", added_recent: "sortAddedRecent", album_asc: "sortAlbumAsc", album_desc: "sortAlbumDesc", artist_asc: "sortArtistAsc",
  artist_desc: "sortArtistDesc", year_desc: "sortYearNewest", year_asc: "sortYearOldest",
} as const satisfies Record<RemoteAlbumSort, string>;

/** The last order chosen in each source, kept by this phone. */
export type AlbumSorts = Partial<Record<"local" | "plex" | "navidrome" | "jellyfin", RemoteAlbumSort>>;

function sortSource(sourceId: string | null | undefined): keyof AlbumSorts | undefined {
  if (sourceId === null || sourceId?.startsWith("sqlite-")) return "local";
  if (sourceId?.startsWith("plex-")) return "plex";
  return sourceId === "navidrome" || sourceId === "jellyfin" ? sourceId : undefined;
}

export function parseAlbumSorts(saved: string | null): AlbumSorts {
  try {
    const value = JSON.parse(saved ?? "") as Record<string, unknown> | null;
    const sorts: AlbumSorts = {};
    for (const [source, id] of [["local", null], ["plex", "plex-"], ["navidrome", "navidrome"], ["jellyfin", "jellyfin"]] as const) {
      const mode = albumSortModesFor(id).find((item) => item === value?.[source]);
      if (mode) sorts[source] = mode;
    }
    return sorts;
  } catch { return {}; }
}

export function albumSortFor(sorts: AlbumSorts, sourceId: string | null | undefined): RemoteAlbumSort | undefined {
  const source = sortSource(sourceId);
  return source && sorts[source] || defaultAlbumSort(sourceId);
}

export function withAlbumSort(sorts: AlbumSorts, sourceId: string | null | undefined, sort: string): AlbumSorts {
  const source = sortSource(sourceId);
  const mode = albumSortModesFor(sourceId).find((item) => item === sort);
  return source && mode ? { ...sorts, [source]: mode } : sorts;
}
