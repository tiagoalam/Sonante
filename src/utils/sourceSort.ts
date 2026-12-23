import type { MusicSource } from "../types/config.ts";
import { SOURCE_CAPABILITIES } from "./sourceCapabilities.ts";

/** Album order chosen in each source, as config.json remembers it. */
export type LibrarySort = Partial<Record<MusicSource, string | null>>;

type AlbumSort<S extends MusicSource> = typeof SOURCE_CAPABILITIES[S]["albumSorts"][number];

/** The remembered order, or the default of the source when it is missing or unknown. */
export function sourceAlbumSort<S extends MusicSource>(source: S, remembered: unknown): AlbumSort<S> {
  const accepted: readonly string[] = SOURCE_CAPABILITIES[source].albumSorts;
  return (typeof remembered === "string" && accepted.includes(remembered) ? remembered : accepted[0]) as AlbumSort<S>;
}

/**
 * Saves one order at a time and only the last one chosen in each source. A
 * refusal (for example while Preferences are being saved) is tried again a few
 * times; meanwhile the screen already shows the chosen order.
 */
export function createLibrarySortSaver(save: (source: MusicSource, order: string) => Promise<unknown>,
  onError: (error: unknown) => void, wait: (attempt: number) => Promise<void> = attempt => new Promise(done => setTimeout(done, attempt * 1000)),
  attempts = 4) {
  const pending = new Map<MusicSource, string>();
  let running = false;
  const run = async () => {
    running = true;
    let attempt = 0;
    while (pending.size) {
      const [source, order] = [...pending][0];
      try {
        await save(source, order);
        if (pending.get(source) === order) pending.delete(source);
        attempt = 0;
      } catch (error) {
        if (++attempt >= attempts) { pending.delete(source); attempt = 0; onError(error); }
        else await wait(attempt);
      }
    }
    running = false;
  };
  return (source: MusicSource, order: string) => {
    pending.set(source, order);
    if (!running) void run();
  };
}
