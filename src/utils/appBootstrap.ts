import { sourceEnabled } from "./musicSources.ts";
import type { AppConfig } from "../types/config";

export function initialMediaSource(config: Pick<AppConfig, "plex_token" | "sources"> | null): "plex" | "local" | "navidrome" | "jellyfin" | "radio" | null {
  if (!config) return null;
  if (sourceEnabled(config, 'plex') && config.plex_token?.trim()) return 'plex';
  if (sourceEnabled(config, 'local')) return 'local';
  if (sourceEnabled(config, 'navidrome')) return 'navidrome';
  if (sourceEnabled(config, 'jellyfin')) return 'jellyfin';
  return 'radio';
}

export function initialSqliteMediaSource(config: Pick<AppConfig, "plex_token" | "sources"> | null): "plex" | "local" | "navidrome" | "jellyfin" | "radio" | null {
  if (!config) return null;
  if (sourceEnabled(config, "local")) return "local";
  return initialMediaSource(config);
}

export type MainSection = "editions" | "sessions" | "navidrome" | "jellyfin" | "radio" | "history" | "search" | "local" | "plex" | "favorites" | "playlists" | "collections" | "explore" | "equalizer" | "autoeq";
export function disabledAutoEqFallback(section: MainSection | null, betaEnabled: boolean): MainSection | null {
  return section === "autoeq" && !betaEnabled ? "equalizer" : null;
}
export const MAIN_SECTION_STORAGE_KEY = "sonante.lastMainSection";
export type ApplianceShortcutId = "direct" | "equalizer" | "albums" | "artists" | "favorites" | "playlists" | "radio" | "genres" | "decades" | "explore" | "history" | "sessions" | "compare" | "sources" | "audio-output" | "library-refresh" | "remote" | "settings" | "player";
export const APPLIANCE_SHORTCUTS_STORAGE_KEY = "sonante.appliance.shortcuts";
export const DEFAULT_APPLIANCE_SHORTCUTS: readonly ApplianceShortcutId[] = ["direct", "equalizer", "favorites", "playlists", "radio", "history"];
const APPLIANCE_SHORTCUT_IDS = new Set<ApplianceShortcutId>(["direct", "equalizer", "albums", "artists", "favorites", "playlists", "radio", "genres", "decades", "explore", "history", "sessions", "compare", "sources", "audio-output", "library-refresh", "remote", "settings", "player"]);
// This key remains backward compatible inside the dev064 WebView profile. The
// Tauri application identifier isolates it from the stable player's storage.
export const SQLITE_EXPERIMENTAL_MAIN_SECTION_STORAGE_KEY = MAIN_SECTION_STORAGE_KEY;
export const SQLITE_EXPERIMENTAL_PLEX_LIBRARY_STORAGE_KEY = "sonante.0.6.4-sqlite.lastPlexLibrary";
export const SQLITE_EXPERIMENTAL_LOCAL_SOURCE_STORAGE_KEY = "sonante.0.6.4-sqlite.lastLocalSource";
type SectionStorage = Pick<Storage, "getItem" | "setItem">;

function isMainSection(value: unknown): value is MainSection {
  return value === "editions" || value === "sessions" || value === "navidrome" || value === "jellyfin" || value === "radio" || value === "history" || value === "search" || value === "local" || value === "plex" || value === "favorites" || value === "playlists" || value === "collections" || value === "explore" || value === "equalizer" || value === "autoeq";
}

function browserStorage(): SectionStorage | null {
  try { return globalThis.localStorage ?? null; } catch { return null; }
}

function validApplianceShortcuts(value: unknown): ApplianceShortcutId[] | null {
  if (!Array.isArray(value)) return null;
  const result: ApplianceShortcutId[] = [];
  for (const id of value) {
    if (typeof id === "string" && APPLIANCE_SHORTCUT_IDS.has(id as ApplianceShortcutId) && !result.includes(id as ApplianceShortcutId)) {
      result.push(id as ApplianceShortcutId);
      if (result.length === 6) break;
    }
  }
  return result;
}

export function readApplianceShortcutPreference(storage: () => SectionStorage | null = browserStorage): ApplianceShortcutId[] {
  try {
    const stored = storage()?.getItem(APPLIANCE_SHORTCUTS_STORAGE_KEY);
    if (stored === null || stored === undefined) return [...DEFAULT_APPLIANCE_SHORTCUTS];
    return validApplianceShortcuts(JSON.parse(stored)) ?? [...DEFAULT_APPLIANCE_SHORTCUTS];
  } catch { return [...DEFAULT_APPLIANCE_SHORTCUTS]; }
}

export function saveApplianceShortcutPreference(shortcuts: readonly ApplianceShortcutId[], storage: () => SectionStorage | null = browserStorage): void {
  const valid = validApplianceShortcuts(shortcuts);
  if (!valid) return;
  try { storage()?.setItem(APPLIANCE_SHORTCUTS_STORAGE_KEY, JSON.stringify(valid)); } catch { /* Preferences are optional; this session keeps the selected order. */ }
}

// Explore restores its principal library; legacy saved Explore values also map to Local.
// Only explicit navigation writes. Bootstrap, wizard and availability fallback
// publish a section without overwriting a saved preference.
export function createMainSectionPreference(
  publish: (section: MainSection | null) => void,
  storage: () => SectionStorage | null = browserStorage,
  storageKey = MAIN_SECTION_STORAGE_KEY,
  initialSource: (config: Pick<AppConfig, "plex_token" | "sources"> | null) => MainSection | null = initialMediaSource,
) {
  let navigationEnabled = false;
  let restoringPlex = false;
  let fallback: MainSection = "local";
  return {
    restore(config: Pick<AppConfig, "first_run" | "plex_token" | "sources"> | null) {
      navigationEnabled = Boolean(config && !config.first_run);
      let preferred: unknown = null;
      if (navigationEnabled) {
        try { preferred = storage()?.getItem(storageKey); } catch { /* Storage is optional. */ }
      }
      const initial = initialSource(config);
      fallback = sourceEnabled(config, "local") ? "local" : sourceEnabled(config, "navidrome") ? "navidrome" : sourceEnabled(config, "jellyfin") ? "jellyfin" : "radio";
      const preferredSourceUnavailable = preferred === "local" && !sourceEnabled(config, "local")
        || preferred === "plex" && (!sourceEnabled(config, "plex") || !config?.plex_token?.trim())
        || (preferred === "navidrome" || preferred === "jellyfin") && !sourceEnabled(config, preferred);
      const section = navigationEnabled && isMainSection(preferred)
        ? preferred === "explore" ? (sourceEnabled(config, 'local') ? 'local' : initial) :
          preferredSourceUnavailable ? initial : preferred
        : initial;
      restoringPlex = navigationEnabled && preferred === "plex" && section === "plex";
      publish(section);
    },
    finishSetup(config: Pick<AppConfig, "first_run" | "plex_token" | "sources">) {
      navigationEnabled = !config.first_run;
      restoringPlex = false;
      publish(initialSource(config));
    },
    navigate(section: MainSection) {
      if (!navigationEnabled || !isMainSection(section)) return;
      restoringPlex = false;
      publish(section);
      try { if (section !== "sessions" && section !== "editions") storage()?.setItem(storageKey, section === "explore" ? "local" : section); } catch { /* Navigation still works. */ }
    },
    plexDiscoveryFinished(available: boolean) {
      if (!restoringPlex) return;
      restoringPlex = false;
      if (!available) publish(fallback);
    },
  };
}

type PlexLibraryPreferenceStorage = Pick<Storage, "getItem" | "setItem">;

export function preferredSqlitePlexLibrary<T extends { key: string }>(
  libraries: readonly T[],
  serverId: string | null | undefined,
  storage: () => PlexLibraryPreferenceStorage | null = browserStorage,
): T | null {
  if (!serverId || libraries.length === 0) return libraries[0] ?? null;
  try {
    const stored = storage()?.getItem(SQLITE_EXPERIMENTAL_PLEX_LIBRARY_STORAGE_KEY);
    if (!stored) return libraries[0] ?? null;
    const preference: unknown = JSON.parse(stored);
    if (!preference || typeof preference !== "object") return libraries[0] ?? null;
    const saved = preference as { serverId?: unknown; libraryKey?: unknown };
    if (saved.serverId !== serverId || typeof saved.libraryKey !== "string") return libraries[0] ?? null;
    return libraries.find(library => library.key === saved.libraryKey) ?? libraries[0] ?? null;
  } catch {
    return libraries[0] ?? null;
  }
}

export function saveSqlitePlexLibraryPreference(
  serverId: string | null | undefined,
  libraryKey: string,
  storage: () => PlexLibraryPreferenceStorage | null = browserStorage,
): void {
  if (!serverId || !libraryKey) return;
  try {
    storage()?.setItem(SQLITE_EXPERIMENTAL_PLEX_LIBRARY_STORAGE_KEY, JSON.stringify({ serverId, libraryKey }));
  } catch { /* Persisting this preference is optional; Plex remains usable. */ }
}

export function readSqliteLocalSourcePreference(
  storage: () => SectionStorage | null = browserStorage,
): string | null {
  try {
    const value = storage()?.getItem(SQLITE_EXPERIMENTAL_LOCAL_SOURCE_STORAGE_KEY)?.trim();
    return value && value.length <= 256 ? value : null;
  } catch { return null; }
}

export function saveSqliteLocalSourcePreference(
  sourceId: string | null,
  storage: () => SectionStorage | null = browserStorage,
): void {
  try { storage()?.setItem(SQLITE_EXPERIMENTAL_LOCAL_SOURCE_STORAGE_KEY, sourceId ?? ""); }
  catch { /* The current library selection remains usable for this session. */ }
}
