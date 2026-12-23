import type { MusicSource } from "../types/config.ts";

/** Fixed order of the library views, in Desktop and Appliance. */
export const SOURCE_VIEWS = ["albums", "artists", "years", "genres", "collections", "folders"] as const;
export type SourceView = typeof SOURCE_VIEWS[number];

/**
 * What each source can offer. The screens draw the same shared components
 * (components/source) and differ only where a capability here differs. A new
 * source starts by declaring its line.
 */
export interface SourceCapabilities {
  /** More than one library can be chosen on screen. */
  libraries: boolean;
  views: readonly SourceView[];
  /** The whole collection is known here, so tabs show totals and lists have an A–Z index. */
  totals: boolean;
  search: { where: "here" | "server"; returns: readonly ("albums" | "artists" | "tracks")[] };
  /** Accepted sort orders. The first one is the default. */
  albumSorts: readonly string[];
  /** Empty when the order of the artists cannot be chosen. */
  artistSorts: readonly string[];
  /** Format and sample rate filter. */
  audioFilter: boolean;
  editMetadata: boolean;
}

export const SOURCE_CAPABILITIES = {
  local: {
    libraries: true,
    views: ["albums", "artists", "years", "genres", "folders"],
    totals: true,
    search: { where: "here", returns: ["albums", "artists"] },
    albumSorts: ["added-newest", "added-oldest", "album-asc", "album-desc", "artist-asc", "artist-desc", "year-newest", "year-oldest"],
    artistSorts: ["artist-asc", "artist-desc"],
    audioFilter: true,
    editMetadata: true,
  },
  plex: {
    libraries: true,
    views: ["albums", "artists", "years", "genres", "collections"],
    totals: true,
    search: { where: "server", returns: ["artists", "albums", "tracks"] },
    albumSorts: ["added_recent", "album_asc", "album_desc", "artist_asc", "artist_desc", "year_desc", "year_asc"],
    artistSorts: ["artist_asc", "artist_desc"],
    audioFilter: false,
    editMetadata: false,
  },
  navidrome: {
    libraries: false,
    views: ["albums", "artists", "years", "genres"],
    totals: false,
    search: { where: "server", returns: ["albums", "artists"] },
    albumSorts: ["recent", "name"],
    artistSorts: [],
    audioFilter: false,
    editMetadata: false,
  },
  jellyfin: {
    libraries: false,
    views: ["albums", "artists", "years", "genres"],
    totals: false,
    search: { where: "server", returns: ["albums", "artists"] },
    albumSorts: ["recent", "name", "artist", "year"],
    artistSorts: [],
    audioFilter: false,
    editMetadata: false,
  },
} as const satisfies Record<MusicSource, SourceCapabilities>;

/** Tabs to draw, always in the fixed order, without the ones this moment does not have. */
export function sourceViews(source: MusicSource, hidden: readonly SourceView[] = []): SourceView[] {
  const views: readonly SourceView[] = SOURCE_CAPABILITIES[source].views;
  return SOURCE_VIEWS.filter(view => views.includes(view) && !hidden.includes(view));
}
