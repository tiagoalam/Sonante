import { parseLrc, type LrcParseResult } from "../../../src/utils/lrcParser.ts";
import { automaticLyricsMatches, type LyricsQuery, type LyricsRecord } from "../../../src/utils/trackLyrics.ts";

/** What the PC answered about the current track. */
export type LyricsReply =
  | { kind: "local"; content: string }
  | { kind: "chosen"; record: LyricsRecord }
  | { kind: "online"; records: LyricsRecord[]; query: LyricsQuery }
  | { kind: LyricsMessage };
export type LyricsMessage = "none" | "unsupported" | "not_found" | "offline" | "service" | "read_error" | "changed";
export type LyricsView =
  | { kind: "text"; parsed: LrcParseResult; online: boolean }
  | { kind: "instrumental" }
  | { kind: "message"; message: LyricsMessage };

const MESSAGES: readonly string[] = ["none", "unsupported", "not_found", "offline", "service", "read_error", "changed"];
const message = (value: LyricsMessage): LyricsView => ({ kind: "message", message: value });

function recordView(record: LyricsRecord): LyricsView {
  if (record.instrumental) return { kind: "instrumental" };
  if (record.syncedLyrics) {
    try {
      const parsed = parseLrc(record.syncedLyrics);
      if (parsed.kind === "synchronized") return { kind: "text", parsed, online: true };
    } catch { /* Prefer a valid plain version below. */ }
  }
  try {
    if (record.plainLyrics) return { kind: "text", parsed: parseLrc(record.plainLyrics), online: true };
  } catch { /* Reported below. */ }
  return message("read_error");
}

/** The same choice the PC makes, with its own ranking of the online results. */
export function lyricsView(raw: unknown): LyricsView | null {
  const reply = raw as LyricsReply | null;
  if (!reply || typeof reply !== "object") return null;
  try {
    if (reply.kind === "local") return { kind: "text", parsed: parseLrc(reply.content), online: false };
    if (reply.kind === "chosen") return recordView(reply.record);
    if (reply.kind === "online") {
      const best = automaticLyricsMatches(reply.records, reply.query)[0];
      return best ? recordView(best) : message("not_found");
    }
  } catch {
    return message("read_error");
  }
  return MESSAGES.includes(reply.kind) ? message(reply.kind) : null;
}

/** Position between two observations of the player, in milliseconds. */
export function lyricsPosition(elapsed: number, observedAt: number, now: number, playing: boolean): number {
  const seconds = elapsed + (playing ? Math.max(0, Math.min(now - observedAt, 6_000)) / 1000 : 0);
  return Number.isFinite(seconds) && seconds >= 0 ? Math.floor(seconds * 1000) : 0;
}
