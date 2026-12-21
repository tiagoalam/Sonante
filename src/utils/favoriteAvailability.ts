import type { FavoriteAlbum } from "../types/favorite";

// Session-only note that a Local favorite's files were not found when playback
// started. It never touches the stored favorite reference: it lives in memory,
// vanishes on restart and is cleared as soon as the album plays again.
const filesMissing = new Set<string>();
const keyOf = (fav: Pick<FavoriteAlbum, "source" | "id" | "path_or_key">) =>
  JSON.stringify([fav.source, fav.id, fav.path_or_key]);

export const PLAYBACK_FILES_MISSING = "PLAYBACK_FILES_MISSING";
export const PLAYBACK_SOURCE_UNAVAILABLE = "PLAYBACK_SOURCE_UNAVAILABLE";

/** Only the exact backend code, only for Local: any other failure stays generic. */
export function isFavoriteFilesMissingError(fav: Pick<FavoriteAlbum, "source">, error: unknown): boolean {
  const code = typeof error === "string" ? error : error instanceof Error ? error.message : "";
  return fav.source === "local" && code === PLAYBACK_FILES_MISSING;
}
export const markFavoriteFilesMissing = (fav: Pick<FavoriteAlbum, "source" | "id" | "path_or_key">) => { filesMissing.add(keyOf(fav)); };
export const clearFavoriteFilesMissing = (fav: Pick<FavoriteAlbum, "source" | "id" | "path_or_key">) => filesMissing.delete(keyOf(fav));
export const isFavoriteFilesMissing = (fav: Pick<FavoriteAlbum, "source" | "id" | "path_or_key">) => filesMissing.has(keyOf(fav));
export const resetFavoriteFilesMissingForTests = () => filesMissing.clear();

export type FavoritePlaybackOutcome = "played" | "missing" | "source-unavailable" | "skipped";
/**
 * Runs a favorite's playback start. "missing": the backend reported that every
 * file of a Local album is gone (noted for this session, favorite untouched).
 * "played" clears an earlier note. Every other error is rethrown unchanged.
 */
export async function guardFavoritePlayback(
  fav: Pick<FavoriteAlbum, "source" | "id" | "path_or_key">,
  action: () => Promise<boolean>,
): Promise<FavoritePlaybackOutcome> {
  try {
    if (!(await action())) return "skipped";
    clearFavoriteFilesMissing(fav);
    return "played";
  } catch (error) {
    // A disconnected source says so and notes nothing: its files were not moved.
    const code = typeof error === "string" ? error : error instanceof Error ? error.message : "";
    if (fav.source === "local" && code === PLAYBACK_SOURCE_UNAVAILABLE) return "source-unavailable";
    if (!isFavoriteFilesMissingError(fav, error)) throw error;
    markFavoriteFilesMissing(fav);
    return "missing";
  }
}
