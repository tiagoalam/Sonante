export interface LocalItem {
  item_type: "directory" | "file";
  path: string;
  name: string;
  title?: string;
  artist?: string;
  album?: string;
  duration?: number;
}

export interface LocalAlbumTagPresence {
  evaluated_track_count: number;
  missing: { album: number; artist: number; album_artist: number; date: number; genre: number };
}

export interface LocalAlbum {
  id: string;
  /** The catalog's folders from the library's root to the record. */
  folder_segments?: string[];
  title: string;
  artist: string;
  /** All artists represented by the catalog entry; MPD albums may omit this. */
  artist_names?: string[];
  /** Credits joined by "/" that are listed under each artist; the album keeps the credit itself. */
  split_credits?: { credit: string; artists: string[] }[];
  year?: string;
  added_at?: string | null;
  genres?: string[];
  folder_path: string;
  source_id?: string | null;
  source_label?: string | null;
  track_count: number;
  discs: LocalAlbumDisc[];
  tag_presence?: LocalAlbumTagPresence | null;
  /** Why SQLite grouped this release according to the legacy Local rules. */
  grouping_notes?: string[];
  /** Catalog media kind; only stereo SACD areas use the dedicated player route. */
  media_kind?: "sacd_iso";
  area_slot?: "stereo" | "multichannel";
  channel_count?: number;
  playback_available?: boolean;
  formats?: { format: string; sample_rate?: number; bit_depth?: number }[];
  /** From the tags; a composer is never listed as an artist. */
  composers?: string[];
}

export interface LocalAlbumDisc {
  number: number;
  label: string;
  folder_path: string;
  track_count: number;
}

export interface LocalAlbumDiscTracks {
  disc: LocalAlbumDisc;
  tracks: LocalItem[];
}

// Informational projection only; never a read/playback capability.
export type LocalSourceAvailabilityRow = {
  source_id: string;
  label: string;
} & (
  | { status: "available"; reason: null }
  | { status: "unavailable"; reason: "not_found" | "permission_denied" | "io_error" }
  | { status: "identity_conflict"; reason: "origin_mismatch" }
);
export interface LocalSourceAvailabilityObservation {
  admission: "not_product_admission";
  sources: readonly LocalSourceAvailabilityRow[];
  observed_conflict: boolean;
}
