import type { LrcParseResult } from "./lrcParser";

/**
 * Where the lyrics are: the player's position carried on since it was observed, less what
 * the sound still waits in the output buffers. Nothing else (the time bar, seeking) uses it.
 */
export function lyricsPosition(elapsed: number, observedAt: number, now: number, playing: boolean, soundDelayMs = 0): number {
  const seconds = elapsed + (playing ? Math.max(0, Math.min(now - observedAt, 6_000)) / 1000 : 0);
  return Number.isFinite(seconds) && seconds >= 0 ? Math.max(0, Math.floor(seconds * 1000 - soundDelayMs)) : 0;
}

/**
 * Return the line at a position. A file's `[offset:]` follows the LRC convention: a positive
 * value shows the lines sooner.
 */
export function activeLrcEventIndex(result: LrcParseResult, positionMs: number): number | null {
  if (result.kind !== "synchronized" || !Number.isSafeInteger(positionMs) || positionMs < 0) return null;
  const position = positionMs + (result.metadata.offsetMs ?? 0);
  let active: number | null = null;
  for (let index = 0; index < result.events.length; index++) {
    if (result.events[index].timestampMs > position) break;
    active = index;
  }
  return active;
}
