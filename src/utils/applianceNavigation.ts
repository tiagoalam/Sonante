import type { MusicSource } from "../types/config";

const MUSIC_SOURCES: readonly MusicSource[] = ["local", "plex", "navidrome", "jellyfin"];

/** Keeps a current library source, or chooses the first configured source when returning from a collection view. */
export function applianceLibrarySourceFor(
  currentSection: string | null,
  availableSources: readonly MusicSource[],
): MusicSource | null {
  if (MUSIC_SOURCES.includes(currentSection as MusicSource)
    && availableSources.includes(currentSection as MusicSource)) return currentSection as MusicSource;
  return MUSIC_SOURCES.find(source => availableSources.includes(source)) ?? null;
}

export function applianceLibraryNavigationFor(
  currentSection: string | null,
  currentView: string | null,
  availableSources: readonly MusicSource[],
): { source: MusicSource | null; resetNavigation: boolean } {
  const source = applianceLibrarySourceFor(currentSection, availableSources);
  const alreadyInLibrary = source !== null && currentSection === source
    && (source === "local" || currentView === "library");
  return { source, resetNavigation: !alreadyInLibrary };
}
