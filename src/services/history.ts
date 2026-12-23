import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import type { TrackMetadata } from "../types/audio";
import type { PlayerPlexNavigation } from "../types/plex";
export interface HistoryEntry { id: string; played_at: number; track: TrackMetadata }
export interface HistoryFile { version: number; enabled: boolean; entries: HistoryEntry[] }
export interface ActivitySummary { coverageStartedAt: number; plays: number; distinctTracks: number; activeDays: number;
  sourceCounts: Record<string, number>; dailyCounts: Record<string, number>; topLocalAlbums: { album: string; plays: number }[] }
export const historyService = {
  subscribe: (changed: () => void) => listen<void>("listening-history-changed", changed),
  list: () => invoke<HistoryFile>("listening_history"),
  configure: (enabled?: boolean, clear = false) => invoke<HistoryFile>("listening_history", { enabled, clear }),
  activity: (start: number, end: number, source?: "local" | "plex" | "navidrome" | "jellyfin") => invoke<ActivitySummary>("listening_activity", { start, end, source }),
  recentEvents: (limit = 1000) => invoke<HistoryEntry[]>("listening_event_recent", { limit }),
  plexNavigation: (id: string) => invoke<PlayerPlexNavigation["navigation"]>("history_plex_navigation", { id }),
};
