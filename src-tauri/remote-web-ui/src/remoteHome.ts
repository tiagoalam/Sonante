export const remoteHomeShortcutIds = [
  "library", "explore", "favorites", "playlists", "radio", "sources", "equalizer", "audio", "now", "queue", "screen",
] as const;

export type RemoteHomeShortcut = typeof remoteHomeShortcutIds[number];

const validShortcuts = new Set<string>(remoteHomeShortcutIds);

export const defaultRemoteHomeShortcuts: RemoteHomeShortcut[] = [
  "library", "explore", "favorites", "playlists", "now",
];

export function homeSuggestions<T extends { id: string }>(
  hasListeningHistory: boolean,
  recentlyAdded: readonly T[],
  suggestions: readonly T[],
): T[] {
  if (hasListeningHistory) return [];
  const recentIds = new Set(recentlyAdded.map((item) => item.id));
  return suggestions.filter((item) => !recentIds.has(item.id));
}

export function parseRemoteHomeShortcuts(value: string | null): RemoteHomeShortcut[] {
  if (!value) return [...defaultRemoteHomeShortcuts];
  try {
    const parsed: unknown = JSON.parse(value);
    if (!Array.isArray(parsed)) return [...defaultRemoteHomeShortcuts];
    const output: RemoteHomeShortcut[] = [];
    for (const item of parsed) {
      if (typeof item !== "string" || !validShortcuts.has(item) || output.includes(item as RemoteHomeShortcut)) continue;
      output.push(item as RemoteHomeShortcut);
      if (output.length === 6) break;
    }
    return output;
  } catch {
    return [...defaultRemoteHomeShortcuts];
  }
}

export function updateRemoteHomeShortcut(
  current: readonly RemoteHomeShortcut[],
  shortcut: RemoteHomeShortcut,
  selected: boolean,
): RemoteHomeShortcut[] {
  if (selected) {
    if (current.includes(shortcut) || current.length >= 6) return [...current];
    return [...current, shortcut];
  }
  return current.filter((item) => item !== shortcut);
}

export function reorderRemoteHomeShortcut(
  current: readonly RemoteHomeShortcut[],
  shortcut: RemoteHomeShortcut,
  direction: -1 | 1,
): RemoteHomeShortcut[] {
  const index = current.indexOf(shortcut);
  const target = index + direction;
  if (index < 0 || target < 0 || target >= current.length) return [...current];
  const output = [...current];
  [output[index], output[target]] = [output[target], output[index]];
  return output;
}

export type HomeSourceKind = "local" | "plex" | "navidrome" | "jellyfin";
export const homeSourceKinds: readonly HomeSourceKind[] = ["local", "plex", "navidrome", "jellyfin"];
/** The names the phone already uses for the servers; Local has its own translation. */
export const homeServerNames: Record<Exclude<HomeSourceKind, "local">, string> = { plex: "Plex", navidrome: "Subsonic", jellyfin: "Jellyfin" };
export const HOME_TAB_STORAGE = "sonante.remote.home.recent-tab";

/** One tab per source that is set up, also while it does not answer. */
export function homeRecentSources(capabilities: {
  sources: readonly { id: string; capabilities?: readonly string[] }[];
  unavailableSources?: readonly string[];
} | null): HomeSourceKind[] {
  if (!capabilities) return [];
  const found = new Set<HomeSourceKind>();
  for (const { id, capabilities: supported } of capabilities.sources) {
    if (!supported?.includes("explore")) continue;
    if (id.startsWith("sqlite-")) found.add("local");
    else if (id.startsWith("plex-")) found.add("plex");
    else if (id === "navidrome" || id === "jellyfin") found.add(id);
  }
  for (const kind of ["plex", "navidrome", "jellyfin"] as const) {
    if (capabilities.unavailableSources?.includes(homeServerNames[kind])) found.add(kind);
  }
  return homeSourceKinds.filter((kind) => found.has(kind));
}

export function openHomeTab(sources: readonly HomeSourceKind[], preferred: string | null): HomeSourceKind | null {
  return sources.find((source) => source === preferred) ?? sources[0] ?? null;
}

/** The PC's own list, local and Plex in its order, then each server, loaded on its own. */
export type HomeFavoriteShelf = "desktop" | "navidrome" | "jellyfin";
export function homeFavoriteShelves(sources: readonly HomeSourceKind[]): HomeFavoriteShelf[] {
  return ["desktop", ...sources.filter((kind): kind is "navidrome" | "jellyfin" => kind === "navidrome" || kind === "jellyfin")];
}
export function homeFavorites<T>(shelves: readonly HomeFavoriteShelf[], kept: Partial<Record<HomeFavoriteShelf, T[]>>): T[] {
  return shelves.flatMap((shelf) => kept[shelf] ?? []).slice(0, 6);
}
