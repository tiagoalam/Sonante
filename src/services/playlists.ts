import { localSourceReadQueue } from "../utils/localSourceReadQueue.ts";
import { ensureDirectOutputChoice } from "./config";
import { beginPlaybackIntent, isServerRefusal, playbackIntentToken, type PlaybackIntent } from "../utils/playbackIntent";
import { invoke } from "@tauri-apps/api/core";

import type {
  M3uExportReport,
  M3uImportReport,
  NewPlaylistItem,
  Playlist,
  PlaylistItemAvailability,
} from "../types/playlist";

export const isDuplicatePlaylistNameError = (cause: unknown): boolean =>
  String(cause).includes("playlist_name_duplicate");

export const playlistsService = {
  list: (): Promise<Playlist[]> => invoke<Playlist[]>("list_playlists"),
  create: (name: string): Promise<Playlist> => invoke<Playlist>("create_playlist", { name }),
  createWithItems: (name: string, items: NewPlaylistItem[]): Promise<Playlist> =>
    invoke<Playlist>("create_playlist_with_items", { name, items }),
  rename: (id: string, name: string): Promise<Playlist> =>
    invoke<Playlist>("rename_playlist", { id, name }),
  delete: (id: string): Promise<void> => invoke<void>("delete_playlist", { id }),
  addItem: (playlistId: string, item: NewPlaylistItem): Promise<Playlist> =>
    invoke<Playlist>("add_playlist_item", { playlistId, item }),
  addItems: (playlistId: string, items: NewPlaylistItem[]): Promise<Playlist> =>
    invoke<Playlist>("add_playlist_items", { playlistId, items }),
  removeItem: (playlistId: string, itemId: string): Promise<Playlist> =>
    invoke<Playlist>("remove_playlist_item", { playlistId, itemId }),
  reorderItems: (playlistId: string, orderedItemIds: string[]): Promise<Playlist> =>
    invoke<Playlist>("reorder_playlist_items", { playlistId, orderedItemIds }),
  importM3u: (): Promise<M3uImportReport | null> => invoke<M3uImportReport | null>("import_playlist_m3u"),
  exportM3u: (id: string): Promise<M3uExportReport | null> => invoke<M3uExportReport | null>("export_playlist_m3u", { id }),
  resolveItems: (playlistId: string): Promise<PlaylistItemAvailability[]> =>
    invoke<PlaylistItemAvailability[]>("resolve_playlist_items", { playlistId }),
  play: async (playlistId: string, startItemId?: string, shuffle = false, intent: PlaybackIntent = beginPlaybackIntent()): Promise<{ skipped_count: number }> =>
    (async()=>{
      const token=await playbackIntentToken(intent);
      return localSourceReadQueue.control(async()=>{
        if(!intent.current())throw "PLAYBACK_SUPERSEDED";
        await ensureDirectOutputChoice(intent);if(!intent.current())throw "PLAYBACK_SUPERSEDED";
        return invoke<{ skipped_count: number }>("play_playlist", { playlistId, startItemId, shuffle, intent:token })
          .catch((error: unknown) => { throw isServerRefusal(error) ? "PLAYBACK_SUPERSEDED" : error; });
      });
    })(),
};
