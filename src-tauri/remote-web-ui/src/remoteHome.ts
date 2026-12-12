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
