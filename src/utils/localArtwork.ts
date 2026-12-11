import type { LocalAlbum } from "../types/local";

type CoverLookup = (album: LocalAlbum) => Promise<string | null>;
type FolderLookup = (path: string) => Promise<string | null>;
export type OnlineCacheStatus = "positive" | "negative" | "miss" | "ineligible";
export type ArtworkPhase = "online_request" | "online_cache_positive" | "online_cache_negative" | "online_ineligible" | "deferred";
export type CurrentFlag = boolean | (() => boolean);
export type ArtworkRequest = Promise<string | null> & { cancel: () => void };
export const LOCAL_ARTWORK_MEMORY_BUDGET = 32 * 1024 * 1024;
const current = (flag: CurrentFlag): boolean => typeof flag === "function" ? flag() : flag;

function resolvedArtworkRequest(value: string | null): ArtworkRequest {
  return Object.assign(Promise.resolve(value), { cancel: () => {} });
}

type ArtworkConsumer = { isActive: () => boolean; detach: () => void };
type QueuedArtworkTask = {
  background: boolean;
  order: number;
  isRelevant: () => boolean;
  start: () => void;
  cancel: () => void;
};

// Keep this JSON tuple in sync with OnlineAlbumCoverRequest::cache_key in Rust.
// JSON provides unambiguous field boundaries and preserves older progress keys.
export function onlineArtworkCacheKey(album: Pick<LocalAlbum, "id" | "title" | "artist" | "year">): string {
  const yearText = album.year?.trim() ?? "";
  const year = /^[0-9]{4}$/.test(yearText) && Number(yearText) >= 1850 && Number(yearText) <= 2100
    ? yearText : null;
  return JSON.stringify([album.id.trim(), album.title.trim(), album.artist.trim(), year]);
}

const onlineInFlight = new Map<string, Promise<string | null>>();

export function artworkReadBlocked(updating: boolean, catalog: {
  loaded: boolean; loading: boolean; saveBlocked: boolean; mpdBusy: boolean; error: string | null; manualCheckPlayback?: boolean; manualCheckArtwork?: boolean;
}): boolean {
  const confirmedCheck = catalog.manualCheckPlayback === true && catalog.manualCheckArtwork === true;
  return ((updating || catalog.manualCheckPlayback === true) && !confirmedCheck)
    || !catalog.loaded || catalog.loading || catalog.saveBlocked || catalog.mpdBusy || !!catalog.error;
}

export class LocalArtworkResolver {
  private readonly getLocalCover: FolderLookup;
  private readonly getOnlineCover: CoverLookup;
  private readonly getOnlineCacheStatus?: (album: LocalAlbum) => Promise<OnlineCacheStatus>;
  private readonly onPublish?: (album: LocalAlbum | undefined, cover: string, source: "local" | "online") => void;
  private readonly maxCached: number;
  private readonly maxCachedBytes: number;
  private readonly covers = new Map<string, string>();
  private cachedBytes = 0;
  private readonly coverSources = new Map<string, "local" | "online">();
  private readonly onlineSearchKeys = new Map<string, string>();
  // Persisted SQLite art is intentionally a small, presentation-only image.
  // Keep that distinction so playback can upgrade it to the validated source
  // artwork without changing the fast thumbnail path used by album cards.
  private readonly presentationOnly = new Set<string>();
  private readonly inFlight = new Map<string, { generation: number; searchKey: string; promise: Promise<string | null>; getPhase: () => ArtworkPhase | undefined; consumers: Set<() => boolean> }>();
  private generation = 0;
  private blocked = false;
  private catalog: readonly LocalAlbum[] | null = null;
  private active = 0;
  private queued: QueuedArtworkTask[] = [];
  private queueOrder = 0;
  private readonly listeners = new Map<string, Set<(cover: string) => void>>();

  constructor(
    getLocalCover: FolderLookup,
    getOnlineCover: CoverLookup,
    maxCached = 150,
    getOnlineCacheStatus?: (album: LocalAlbum) => Promise<OnlineCacheStatus>,
    onPublish?: (album: LocalAlbum | undefined, cover: string, source: "local" | "online") => void,
    maxCachedBytes = LOCAL_ARTWORK_MEMORY_BUDGET,
  ) {
    this.getLocalCover = getLocalCover;
    this.getOnlineCover = getOnlineCover;
    this.maxCached = maxCached;
    this.getOnlineCacheStatus = getOnlineCacheStatus;
    this.onPublish = onPublish;
    this.maxCachedBytes = Math.max(0, maxCachedBytes);
  }

  private removeCached(albumId: string): void {
    const cover = this.covers.get(albumId);
    if (cover) this.cachedBytes = Math.max(0, this.cachedBytes - cover.length * 2);
    this.covers.delete(albumId);
    this.coverSources.delete(albumId);
    this.onlineSearchKeys.delete(albumId);
    this.presentationOnly.delete(albumId);
  }

  private cacheCover(albumId: string, cover: string): boolean {
    const bytes = cover.length * 2;
    const maxEntries = Math.max(0, this.maxCached);
    if (bytes > this.maxCachedBytes || maxEntries === 0) return false;
    this.removeCached(albumId);
    while (this.covers.size >= maxEntries || this.cachedBytes + bytes > this.maxCachedBytes) {
      const oldest = this.covers.keys().next().value as string | undefined;
      if (!oldest) return false;
      this.removeCached(oldest);
    }
    this.covers.set(albumId, cover);
    this.cachedBytes += bytes;
    return true;
  }

  get(albumId: string): string | null {
    const cover = this.covers.get(albumId);
    if (!cover) return null;
    this.covers.delete(albumId);
    this.covers.set(albumId, cover);
    return cover;
  }

  getSource(albumId: string): "local" | "online" | null {
    return this.coverSources.get(albumId) ?? null;
  }

  /**
   * Seed a previously persisted, scope-validated local thumbnail. Used only by
   * the SQLite browser, whose thumbnail cache is keyed to the catalog source
   * generation; it avoids rereading a network root after an application restart.
   */
  seedPersistedLocal(albumId: string, cover: string): void {
    if (!albumId || !cover) return;
    // A browser remount may reseed the small persisted preview after the
    // player already upgraded this entry. Never downgrade session source art.
    if (this.coverSources.get(albumId) === "local" && this.covers.has(albumId) && !this.presentationOnly.has(albumId)) return;
    if (!this.cacheCover(albumId, cover)) return;
    this.coverSources.set(albumId, "local");
    this.presentationOnly.add(albumId);
    this.listeners.get(albumId)?.forEach(listener => listener(cover));
  }

  clearLocalCovers(): void {
    for (const [albumId, source] of this.coverSources) {
      if (source === "local") {
        this.removeCached(albumId);
      }
    }
  }

  getDiagnostics(): {
    active: number; queued: number; inFlight: number; blocked: boolean;
    cachedEntries: number; cachedCharacters: number; catalogAlbums: number | null; maxCachedEntries: number;
    estimatedBytes: number; byteBudget: number;
  } {
    let cachedCharacters = 0;
    for (const cover of this.covers.values()) cachedCharacters += cover.length;
    return {
      active: this.active,
      queued: this.queued.length,
      inFlight: this.inFlight.size,
      blocked: this.blocked,
      cachedEntries: this.covers.size,
      cachedCharacters,
      catalogAlbums: this.catalog?.length ?? null,
      maxCachedEntries: this.maxCached,
      estimatedBytes: this.cachedBytes,
      byteBudget: this.maxCachedBytes,
    };
  }

  setContext(blocked: boolean, catalog: readonly LocalAlbum[]): void {
    const currentById = new Map(catalog.map(album => [album.id, album]));
    for (const [albumId, searchKey] of this.onlineSearchKeys) {
      const currentAlbum = currentById.get(albumId);
      if (currentAlbum && onlineArtworkCacheKey(currentAlbum) === searchKey) continue;
      this.removeCached(albumId);
    }
    if (this.blocked === blocked && this.catalog === catalog) return;
    this.blocked = blocked;
    this.catalog = catalog;
    this.generation += 1;
    this.pruneQueued();
  }

  private pruneQueued(): void {
    if (this.queued.length === 0) return;
    const retained: QueuedArtworkTask[] = [];
    for (const item of this.queued) {
      if (item.isRelevant()) retained.push(item);
      else item.cancel();
    }
    this.queued = retained;
  }

  private startNextQueued(): void {
    this.pruneQueued();
    this.queued.sort((a, b) => Number(a.background) - Number(b.background) || a.order - b.order);
    this.queued.shift()?.start();
  }

  private schedule(task: () => Promise<string | null>, background = false, isRelevant: () => boolean = () => true): Promise<string | null> {
    return new Promise((resolve, reject) => {
      let started = false;
      const start = () => {
        if (started) return;
        started = true;
        if (!isRelevant()) { resolve(null); return; }
        this.active += 1;
        void task().then(resolve, reject).finally(() => {
          this.active -= 1;
          this.startNextQueued();
        });
      };
      if (this.active < 2) start();
      else {
        const item: QueuedArtworkTask = {
          background,
          order: this.queueOrder++,
          isRelevant,
          start,
          cancel: () => {
            if (started) return;
            started = true;
            resolve(null);
          },
        };
        this.queued.push(item);
        this.queued.sort((a, b) => Number(a.background) - Number(b.background) || a.order - b.order);
        this.pruneQueued();
      }
    });
  }

  private createConsumer(active: CurrentFlag): ArtworkConsumer {
    let attached = true;
    return {
      isActive: () => attached && current(active),
      detach: () => { attached = false; },
    };
  }

  private observe(
    entry: NonNullable<ReturnType<typeof this.inFlight.get>>,
    consumer: ArtworkConsumer,
    contextBlocked: () => boolean,
    albumId: string,
    onPhase?: (phase: ArtworkPhase) => void,
  ): ArtworkRequest {
    entry.consumers.add(consumer.isActive);
    let cancelled = false;
    let resolveCancellation!: (value: string | null) => void;
    const cancellation = new Promise<string | null>(resolve => { resolveCancellation = resolve; });
    const observed = entry.promise.then(cover => {
      if (!consumer.isActive()) { onPhase?.("deferred"); return null; }
      if (contextBlocked() || entry.getPhase() === "deferred") { onPhase?.("deferred"); return this.get(albumId); }
      return cover;
    }).finally(() => {
      consumer.detach();
      entry.consumers.delete(consumer.isActive);
    });
    const request = Object.assign(Promise.race([observed, cancellation]), {
      cancel: () => {
        if (cancelled) return;
        cancelled = true;
        consumer.detach();
        entry.consumers.delete(consumer.isActive);
        resolveCancellation(null);
        this.pruneQueued();
      },
    });
    return request;
  }

  subscribe(albumId: string, listener: (cover: string) => void): () => void {
    const listeners = this.listeners.get(albumId) ?? new Set();
    listeners.add(listener);
    this.listeners.set(albumId, listeners);
    return () => {
      listeners.delete(listener);
      if (listeners.size === 0) this.listeners.delete(albumId);
    };
  }

  private publish(albumId: string, cover: string, source: "local" | "online", upgradePreview = false): boolean {
    if (this.covers.has(albumId) && !(upgradePreview && this.presentationOnly.has(albumId))) return true;
    const cached = this.cacheCover(albumId, cover);
    if (cached) {
      this.coverSources.set(albumId, source);
      if (source === "online") {
        const album = this.catalog?.find(candidate => candidate.id === albumId);
        if (album) this.onlineSearchKeys.set(albumId, onlineArtworkCacheKey(album));
      }
    }
    this.listeners.get(albumId)?.forEach((listener) => listener(cover));
    this.onPublish?.(this.catalog?.find(candidate => candidate.id === albumId), cover, source);
    return cached;
  }

  resolve(
    album: LocalAlbum,
    onlineEnabled: CurrentFlag,
    libraryUpdating: CurrentFlag,
    onPhase?: (phase: ArtworkPhase) => void,
    consumerActive: CurrentFlag = true,
    background = false,
    preferOriginal = false,
    onlineOnly = false,
  ): ArtworkRequest {
    this.pruneQueued();
    const searchKey = onlineArtworkCacheKey(album);
    const inFlightKey = JSON.stringify([album.id, onlineOnly]);
    const cached = this.get(album.id);
    if (cached && this.coverSources.get(album.id) === "online" && this.onlineSearchKeys.get(album.id) !== searchKey) {
      this.removeCached(album.id);
    }
    const currentCached = this.get(album.id);
    if (currentCached && !(preferOriginal && this.presentationOnly.has(album.id))) return resolvedArtworkRequest(currentCached);
    const generation = this.generation;
    const contextBlocked = () => this.blocked || generation !== this.generation || current(libraryUpdating)
      || (this.catalog !== null && (!this.catalog.includes(album)
        || !this.catalog.some(candidate => candidate.id === album.id && onlineArtworkCacheKey(candidate) === searchKey)));
    if (contextBlocked() || !current(consumerActive)) {
      onPhase?.("deferred");
      return resolvedArtworkRequest(null);
    }
    const inFlight = this.inFlight.get(inFlightKey);
    if (inFlight?.generation === generation && inFlight.searchKey === searchKey
      && inFlight.getPhase() !== "deferred") {
      return this.observe(inFlight, this.createConsumer(consumerActive), contextBlocked, album.id, onPhase);
    }
    const consumer = this.createConsumer(consumerActive);
    const consumers = new Set([consumer.isActive]);
    const blocked = () => contextBlocked() || !Array.from(consumers).some(consumer => consumer());
    let phase: ArtworkPhase | undefined;
    const pending = this.schedule(() => {
      // A queued card may have disappeared, or its cover may have arrived through another path.
      if (!blocked()) {
        const cached = this.get(album.id);
        if (cached && !(preferOriginal && this.presentationOnly.has(album.id))
          && (this.coverSources.get(album.id) !== "online" || this.onlineSearchKeys.get(album.id) === searchKey)) {
          return Promise.resolve(cached);
        }
      }
      const reportPhase = (nextPhase: ArtworkPhase) => {
        phase = nextPhase;
        onPhase?.(nextPhase);
      };
      return onlineOnly
        ? lookupOnlineAlbumArtwork(album, this.getOnlineCover, onlineEnabled, blocked, this.getOnlineCacheStatus, reportPhase)
        : lookupAlbumArtwork(album, this.getLocalCover, this.getOnlineCover, onlineEnabled, blocked, this.getOnlineCacheStatus, reportPhase);
    }, background, () => !blocked())
      .then((cover) => {
        if (blocked()) { phase = "deferred"; onPhase?.(phase); return this.get(album.id); }
        if (cover) {
          const cached = this.publish(album.id, cover,
            phase === "online_request" || phase === "online_cache_positive" ? "online" : "local", preferOriginal);
          return cached ? this.get(album.id) ?? cover : cover;
        }
        return this.get(album.id);
      })
      .catch(error => {
        if (!blocked()) throw error;
        phase = "deferred"; onPhase?.(phase); return this.get(album.id);
      })
      .finally(() => { if (this.inFlight.get(inFlightKey)?.promise === pending) this.inFlight.delete(inFlightKey); });
    const entry = { generation, searchKey, promise: pending, getPhase: () => phase, consumers };
    this.inFlight.set(inFlightKey, entry);
    return this.observe(entry, consumer, contextBlocked, album.id, onPhase);
  }

  resolveOnlineOnly(
    album: LocalAlbum,
    onlineEnabled: CurrentFlag,
    libraryUpdating: CurrentFlag,
    onPhase?: (phase: ArtworkPhase) => void,
    consumerActive: CurrentFlag = true,
    background = false,
  ): ArtworkRequest {
    return this.resolve(album, onlineEnabled, libraryUpdating, onPhase, consumerActive, background, false, true);
  }

  // Playback must never wait for an online request already in flight.
  async resolveLocalOnly(album: LocalAlbum, blocked: CurrentFlag = false): Promise<string | null> {
    const cached = this.get(album.id);
    if (cached && this.coverSources.get(album.id) === "online"
      && this.onlineSearchKeys.get(album.id) !== onlineArtworkCacheKey(album)) {
      this.removeCached(album.id);
    }
    const currentCached = this.get(album.id);
    if (currentCached) return currentCached;
    if (current(blocked)) return null;
    const cover = await lookupAlbumArtwork(album, this.getLocalCover, this.getOnlineCover, false, blocked);
    if (current(blocked)) return null;
    if (cover && !this.publish(album.id, cover, "local")) return cover;
    return this.get(album.id) ?? cover;
  }
}

export async function lookupAlbumArtwork(
  album: LocalAlbum,
  getLocalCover: FolderLookup,
  getOnlineCover: CoverLookup,
  onlineEnabled: CurrentFlag,
  libraryUpdating: CurrentFlag,
  getOnlineCacheStatus?: (album: LocalAlbum) => Promise<OnlineCacheStatus>,
  onPhase?: (phase: ArtworkPhase) => void,
): Promise<string | null> {
  const deferred = () => { onPhase?.("deferred"); return null; };
  if (current(libraryUpdating)) return deferred();
  // SQLite uses virtual album and per-disc locators for browser navigation,
  // but sqliteLibrary.albumCover resolves both forms to the same album ID.
  // Canonicalize those aliases before an artwork miss can repeat the same
  // catalog checks and source-filesystem reads once for every disc.
  const paths = new Set([album.folder_path, ...album.discs.map((disc) => disc.folder_path)]
    .map(path => path.startsWith("sqlite-album://") ? path.replace(/\/disc\/\d+$/, "") : path));
  for (const path of paths) {
    if (current(libraryUpdating)) return deferred();
    const cover = await getLocalCover(path);
    if (current(libraryUpdating)) return deferred();
    if (cover) return cover;
  }
  if (current(libraryUpdating)) return deferred();
  return lookupOnlineAlbumArtwork(album, getOnlineCover, onlineEnabled, libraryUpdating, getOnlineCacheStatus, onPhase);
}

export async function lookupOnlineAlbumArtwork(
  album: LocalAlbum,
  getOnlineCover: CoverLookup,
  onlineEnabled: CurrentFlag,
  libraryUpdating: CurrentFlag,
  getOnlineCacheStatus?: (album: LocalAlbum) => Promise<OnlineCacheStatus>,
  onPhase?: (phase: ArtworkPhase) => void,
): Promise<string | null> {
  const deferred = () => { onPhase?.("deferred"); return null; };
  if (current(libraryUpdating)) return deferred();
  if (!current(onlineEnabled)) return null;

  if (getOnlineCacheStatus) {
    const status = await getOnlineCacheStatus(album);
    if (current(libraryUpdating)) return deferred();
    if (!current(onlineEnabled)) return null;
    if (status === "negative" || status === "ineligible") {
      onPhase?.(status === "negative" ? "online_cache_negative" : "online_ineligible");
      return null;
    }
    onPhase?.(status === "positive" ? "online_cache_positive" : "online_request");
  } else {
    onPhase?.("online_request");
  }

  const cacheKey = onlineArtworkCacheKey(album);
  let pending = onlineInFlight.get(cacheKey);
  if (!pending) {
    pending = getOnlineCover(album).finally(() => onlineInFlight.delete(cacheKey));
    onlineInFlight.set(cacheKey, pending);
  }
  const cover = await pending;
  return current(libraryUpdating) ? deferred() : cover;
}
