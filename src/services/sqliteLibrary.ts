import { invoke } from "@tauri-apps/api/core";

export type FolderSelection = { token: string; displayPath: string };

export type Source = {
  id: number;
  displayName: string;
  generation: number;
  trackCount: number;
  unavailableFileCount: number;
};

export type RemoveSourceResult = { sourceId: number; displayName: string; removedTrackCount: number; queueStopped: boolean };
export type LegacySourceMigrationStatus = { eligible: boolean; pendingSources: number };
export type LegacySourceImportResult = { importedSources: number; alreadyPresentSources: number; failedSourceNames: string[] };

export type IndexMetrics = {
  sourcesExamined: number;
  entriesVisited: number;
  filesExamined: number;
  filesNew: number;
  filesModified: number;
  filesUnchanged: number;
  filesRemoved: number;
  recordsWritten: number;
  filesOpenedForExtraction: number;
  filesProcessedByParser: number;
  successfulExtractions: number;
  filesWithoutTags: number;
  unsupportedFormats: number;
  extractionFailures: number;
};

export type Album = {
  sourceId: number;
  identity: string;
  title: string;
  albumArtists: string[];
  trackCount: number;
  staleTrackCount: number;
  dateValues: string[];
  ambiguous: boolean;
  directoryDisplay: string;
};

export type Artist = {
  name: string;
  appearsAsTrackArtist: boolean;
  appearsAsAlbumArtist: boolean;
  trackCount: number;
  albumCount: number;
  staleTrackCount: number;
};

export type Track = {
  relativePath: string;
  metadataStale: boolean;
  title: string | null;
  trackArtists: string[];
  albumArtists: string[];
  album: string | null;
  genre: string | null;
  dateText: string | null;
  trackNumber: number | null;
  discNumber: number | null;
  durationMs: number | null;
  sampleRate: number | null;
  channels: number | null;
  fileFormat: string | null;
  metadataStatus: string | null;
};

export type LibraryView = {
  sourceId: number;
  generation: number;
  albums: Album[];
  artists: Artist[];
};

export type PersonalCollection = { id: number; name: string; created_ns: number; updated_ns: number };
export type PersonalCollectionMember = {
  id: number; collection_id: number; source: "local" | "plex" | "subsonic" | "jellyfin";
  scope: string; reference: string; title: string; artist: string | null; position: number;
};
export type PersonalCollectionTarget =
  | { source: "local"; album_id: string }
  | { source: "plex"; server_id: string; library_id: string; rating_key: string }
  | { source: "subsonic" | "jellyfin"; account_id: string; album_id: string };
export type PersonalCollectionArtwork =
  | { source: "plex"; image: { server_id: string; path: string }; session: string }
  | { source: "subsonic" | "jellyfin"; connection_id: string; cover_id: string };
export type PersonalCollectionResolution = {
  status: "available" | "unavailable" | "unresolved";
  target: PersonalCollectionTarget | null;
  artwork?: PersonalCollectionArtwork | null;
  artwork_revision?: string | null;
};

export type IndexResult = {
  source: Source;
  metrics: IndexMetrics;
  view: LibraryView;
};

export type SqliteIndexProgress = {
  operationId: string;
  operation: "add" | "verify" | "reindex" | "remove" | "legacyImport";
  sourceName: string;
  phase: "pending" | "scanning" | "metadata" | "grouping" | "persisting" | "completed" | "failed";
  entriesVisited: number;
  filesExamined: number;
  audioFilesFound: number;
  metadataProcessed: number;
  metadataTotal: number;
  identifiedAlbums: number;
  identifiedArtists: number;
  countsProvisional: boolean;
  resultSummary?: "verifyChanged" | "verifyUnchanged" | "sourceRemoved" | "sourceRemovedQueueStopped";
  removedTrackCount?: number;
  errorMessage?: string;
};

export type SqliteInitialIndexSnapshot = {
  sequence: number;
  retryRequired?: boolean;
  roots: {
    operationId: string;
    sourceName: string;
    status: "pending" | "indexing" | "complete" | "failed";
    needsSelection?: boolean;
    progress?: SqliteIndexProgress;
  }[];
};

export type TrashFile = { key: string; relativePath: string; albumIds: string[]; trackLocators: string[]; eligible: boolean; recovered: boolean };
export type TrashSource = { sourceId: number; originStatus: "confirmed" | "unconfirmed" | "changed" | "network_origin_unverified" | "unavailable_or_unconfirmed"; blocked: RemovalBlock | null; total: number; files: TrashFile[] };
export type TrashResult = { total: number; sources: TrashSource[] };
export type RemovalBlock = "folder_missing" | "folder_empty" | "no_known_file" | "read_error" | "timeout" | "tag_edit_pending" | "cue_in_use";
export type RemovalEffects = { count: number; favorites: number; playlistItems: number; queueTracks: number; collections: number; sameStorage: boolean; blocked: RemovalBlock | null };
export type PurgeTrashResult = { eligible: number; removed: number; recovered: number; blocked: number; reason: RemovalBlock | null };

export type MigrationBackups = { count: number; totalBytes: number; folder: string; beyondKept: number };

/** Bit depth and composers being read for a library indexed before they were kept. */
export interface LibraryDetails { phase: "idle" | "reading" | "paused" | "waiting"; done: number; total: number }

export type BookletFile = { name: string; kind: "image" | "pdf" };
export const sqliteLibrary = {
  albumBooklet: (albumId: string) => invoke<BookletFile[]>("sqlite_library_album_booklet", { albumId }),
  bookletImage: (albumId: string, name: string) => invoke<string>("sqlite_library_booklet_image", { albumId, name }),
  openBookletPdf: (albumId: string, name: string) => invoke<void>("sqlite_library_open_booklet_pdf", { albumId, name }),
  details: () => invoke<LibraryDetails>("sqlite_library_details"),
  pauseDetails: (paused: boolean) => invoke<LibraryDetails>("sqlite_library_details_pause", { paused }),
  trackComposers: (path: string) => invoke<string[]>("sqlite_library_track_composers", { path }),
  migrationBackups: () => invoke<MigrationBackups>("sqlite_library_migration_backups"),
  chooseFolder: () => invoke<FolderSelection | null>("sqlite_library_choose_folder"),
  cancelFolderSelection: (selectedFolderToken: string) =>
    invoke<void>("sqlite_library_cancel_folder_selection", { selectedFolderToken }),
  initialIndexStatus: () => invoke<SqliteInitialIndexSnapshot>("sqlite_library_initial_index_status"),
  retryInitialIndex: () => invoke<void>("sqlite_library_retry_initial_index"),
  reauthorizeInitialIndex: (operationId: string, selectedFolderToken: string) =>
    invoke<void>("sqlite_library_reauthorize_initial_index", { operationId, selectedFolderToken }),
  sources: () => invoke<Source[]>("sqlite_library_sources"),
  legacySourceMigrationStatus: () => invoke<LegacySourceMigrationStatus>("sqlite_library_legacy_source_migration_status"),
  importLegacySources: (operationId: string) =>
    invoke<LegacySourceImportResult>("sqlite_library_import_legacy_sources", { operationId }),
  addAndIndex: (selectedFolderToken: string, operationId: string) =>
    invoke<IndexResult>("sqlite_library_add_and_index", { selectedFolderToken, operationId }),
  verify: (sourceId: number, operationId: string, confirmEmpty?: boolean) =>
    invoke<IndexResult>("sqlite_library_verify_source", { sourceId, operationId, confirmEmpty }),
  trash: (sourceId?: number) =>
    invoke<TrashResult>("sqlite_library_trash", sourceId === undefined ? {} : { sourceId }),
  missingFolders: () => invoke<number[]>("sqlite_library_missing_folders"),
  relocationMatches: (sourceId: number, selectedFolderToken: string) =>
    invoke<{ folder: string; matched: number; total: number }>("sqlite_library_relocation_matches", { sourceId, selectedFolderToken }),
  relocate: (sourceId: number, selectedFolderToken: string) =>
    invoke<void>("sqlite_library_relocate_source", { sourceId, selectedFolderToken }),
  removalEffects: (sourceId: number, keys?: string[]) =>
    invoke<RemovalEffects>("sqlite_library_removal_effects", { sourceId, keys }),
  purgeTrash: (sourceId: number, keys?: string[]) =>
    invoke<PurgeTrashResult>("sqlite_library_purge_trash", { sourceId, keys }),
  reindex: (sourceId: number, operationId: string, confirmEmpty?: boolean) =>
    invoke<IndexResult>("sqlite_library_reindex_source", { sourceId, operationId, confirmEmpty }),
  remove: (sourceId: number) =>
    invoke<RemoveSourceResult>("sqlite_library_remove_source", { sourceId }),
  openView: (sourceId: number) =>
    invoke<LibraryView>("sqlite_library_open_view", { sourceId }),
  albums: (sourceId: number) =>
    invoke<Album[]>("sqlite_library_albums", { sourceId }),
  artists: (sourceId: number) =>
    invoke<Artist[]>("sqlite_library_artists", { sourceId }),
  albumsForArtist: (sourceId: number, artistName: string) =>
    invoke<Album[]>("sqlite_library_albums_for_artist", { sourceId, artistName }),
  tracksForAlbum: (sourceId: number, albumIdentity: string) =>
    invoke<Track[]>("sqlite_library_tracks_for_album", { sourceId, albumIdentity }),
  albumCover: (virtualAlbumPath: string) => {
    const sacdPrefix = "sqlite-sacd-album://";
    const prefix = "sqlite-album://";
    const isSacd = virtualAlbumPath.startsWith(sacdPrefix);
    const selectedPrefix = isSacd ? sacdPrefix : prefix;
    if (!virtualAlbumPath.startsWith(selectedPrefix) || virtualAlbumPath.length > 65_536) return Promise.resolve(null);
    const albumId = isSacd
      ? virtualAlbumPath.slice(selectedPrefix.length)
      : virtualAlbumPath.slice(selectedPrefix.length).replace(/\/disc\/\d+$/, "");
    const validAlbumId = isSacd
      ? /^sqlite-sacd-album:[1-9]\d*:(?:stereo|multichannel):[a-f0-9]{16}:[A-Za-z0-9_-]+$/.test(albumId)
      : /^(?:sqlite|sqlite-cue-album):\d+:[A-Za-z0-9_-]+$/.test(albumId);
    if (!validAlbumId) return Promise.resolve(null);
    return invoke<string | null>("sqlite_library_album_cover", { albumId });
  },
  storeOnlineArtworkThumbnail: (albumId: string, dataUri: string) => {
    if (!/^(?:sqlite):[1-9]\d*:[A-Za-z0-9_-]+$/.test(albumId)
      || typeof dataUri !== "string" || dataUri.length > 24 * 1024 * 1024) return Promise.reject(new Error("ARTWORK_IMAGE_INVALID"));
    return invoke<void>("sqlite_library_store_online_artwork_thumbnail", { albumId, dataUri });
  },
  artworkDiagnostics: () => invoke<[number, number, number]>("sqlite_library_artwork_diagnostics"),
  albumForTrack: (trackLocator: string) => {
    if ((!trackLocator.startsWith("sqlite-track://") && !trackLocator.startsWith("sqlite-cue://") && !trackLocator.startsWith("sqlite-sacd://")) || trackLocator.length > 16_384) return Promise.resolve(null);
    return invoke<string | null>("sqlite_library_album_for_track", { trackLocator });
  },
  personalCollections: () => invoke<PersonalCollection[]>("personal_collections_list"),
  personalCollectionArtworkCacheNamespace: () => invoke<string>("sqlite_library_artwork_cache_namespace"),
  personalCollectionCreate: (name: string) => invoke<number>("personal_collection_create", { name }),
  personalCollectionRename: (id: number, name: string) => invoke<void>("personal_collection_rename", { id, name }),
  personalCollectionDelete: (id: number) => invoke<void>("personal_collection_delete", { id }),
  personalCollectionMembers: (id: number) => invoke<PersonalCollectionMember[]>("personal_collection_members", { id }),
  personalCollectionRemove: (id: number, memberId: number) => invoke<void>("personal_collection_remove", { id, memberId }),
  personalCollectionAddLocal: (id: number, albumId: string) => invoke<number>("personal_collection_add_local", { id, albumId }),
  personalCollectionAddPlex: (id: number, serverId: string, libraryId: string, ratingKey: string) =>
    invoke<number>("personal_collection_add_plex", { id, serverId, libraryId, ratingKey }),
  personalCollectionAddSubsonic: (id: number, connectionId: string, accountId: string, albumId: string) =>
    invoke<number>("personal_collection_add_subsonic", { id, connectionId, accountId, albumId }),
  personalCollectionAddJellyfin: (id: number, connectionId: string, accountId: string, albumId: string) =>
    invoke<number>("personal_collection_add_jellyfin", { id, connectionId, accountId, albumId }),
  /** Before another member of the same collection; null puts it last. */
  personalCollectionMove: (id: number, memberId: number, beforeId: number | null) =>
    invoke<void>("personal_collection_move", { id, memberId, beforeId }),
  personalCollectionResolve: (id: number, memberId: number) =>
    invoke<PersonalCollectionResolution>("personal_collection_resolve", { id, memberId }),
};
