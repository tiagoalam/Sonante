import type { LibraryPage } from "./remoteApi.ts";

type FavoriteItem = { id?: unknown; favorite?: unknown };

function withFavorite(value: unknown, id: string, favorite: boolean): unknown {
  if (Array.isArray(value)) return value.map((item) => withFavorite(item, id, favorite));
  if (!value || typeof value !== "object") return value;
  const item = value as FavoriteItem;
  if (item.id === id && typeof item.favorite === "boolean") return { ...item, favorite };
  return Object.fromEntries(Object.entries(value).map(([key, child]) => [key, withFavorite(child, id, favorite)]));
}

/**
 * What the user had on screen in each list, so that going back shows the same pages at the same place.
 * It lives only in memory. Opening a list forward forgets it first, so only going back reuses it.
 */
export class ListMemory {
  private readonly lists = new Map<string, unknown>();
  private readonly scrolls = new Map<string, number>();
  private readonly limit: number;

  constructor(limit = 40) { this.limit = limit; }

  get<T>(key: string): T | undefined { return this.lists.get(key) as T | undefined; }

  set(key: string, value: unknown): void {
    this.lists.delete(key);
    this.lists.set(key, value);
    for (const oldest of this.lists.keys()) {
      if (this.lists.size <= this.limit) break;
      this.lists.delete(oldest);
      this.scrolls.delete(oldest);
    }
  }

  scroll(key: string): number { return this.scrolls.get(key) ?? 0; }

  setScroll(key: string, top: number): void { this.scrolls.set(key, top); }

  /** Forgets one list and everything kept under it (`library` also covers `library:…`). */
  forget(name: string): void {
    for (const map of [this.lists, this.scrolls]) {
      for (const key of map.keys()) if (key === name || key.startsWith(`${name}:`)) map.delete(key);
    }
  }

  clear(): void { this.lists.clear(); this.scrolls.clear(); }

  /**
   * A music folder entered or left the PC. What mixes folders, or belongs to one that left, is read
   * again when opened; the lists of the servers and of the folders still there are kept.
   */
  forgetChangedFolders(present: readonly string[]): void {
    const unaffected = (key: string) => ["navidrome", "jellyfin", "plex-", ...present].some((source) =>
      key.startsWith(`explore:${source}`) || key.startsWith(`library:["${source}${source === "plex-" ? "" : '"'}`));
    for (const map of [this.lists, this.scrolls]) {
      for (const key of map.keys()) if (!unaffected(key)) map.delete(key);
    }
  }

  setFavorite(id: string, favorite: boolean): void {
    for (const [key, value] of this.lists) this.lists.set(key, withFavorite(value, id, favorite));
  }
}

/** Reads again as many items as were on screen, so a refreshed list does not become shorter than it was. */
export async function readPages<T>(read: (offset: number) => Promise<LibraryPage<T>>, count: number): Promise<LibraryPage<T>> {
  let page = await read(0);
  const items = [...page.items];
  while (items.length < count && items.length < page.total && page.items.length) {
    page = await read(items.length);
    items.push(...page.items);
  }
  return { ...page, items, offset: 0 };
}

/** The local folders among the sources, as one value that only changes when one enters or leaves. */
export function localFolderKey(sources: readonly { id: string }[] | undefined): string {
  return (sources ?? []).map(({ id }) => id).filter((id) => id.startsWith("sqlite-")).sort().join();
}

export type ScrollTarget = { scrollTop: number; scrollTo(x: number, y: number): void };

/**
 * A list only accepts its old position after its rows exist. This asks on every frame until the position
 * is held, the user touches the page, another navigation starts, or the time ends.
 */
export class ScrollRestorer {
  private run = 0;
  private readonly frame: (step: () => void) => void;
  private readonly now: () => number;
  private readonly timeout: number;

  constructor(
    frame: (step: () => void) => void = (step) => { globalThis.requestAnimationFrame(step); },
    now: () => number = () => Date.now(),
    timeout = 5_000,
  ) {
    this.frame = frame;
    this.now = now;
    this.timeout = timeout;
  }

  cancel(): void { this.run += 1; }

  restore(target: ScrollTarget, top: number): void {
    const own = ++this.run;
    const started = this.now();
    let held = 0;
    const step = () => {
      if (own !== this.run) return;
      held = Math.abs(target.scrollTop - top) <= 1 ? held + 1 : 0;
      if (held >= 3 || this.now() - started > this.timeout) return;
      if (!held) target.scrollTo(0, top);
      this.frame(step);
    };
    this.frame(step);
  }
}

/** Screens to go back through. A screen appears once, so going back always reaches Home, and Home has nothing behind it. */
export function pushRoute<T extends string>(stack: readonly T[], current: T, next: T): T[] {
  if (next === "home") return [];
  if (next === current) return [...stack];
  const seen = stack.indexOf(next);
  return seen >= 0 ? stack.slice(0, seen) : [...stack, current];
}
