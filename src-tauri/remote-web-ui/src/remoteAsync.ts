import type { LibrarySearch, LibrarySource, QueuePage, RemoteSnapshot } from "./remoteApi.ts";
import { RemoteApiError } from "./remoteApi.ts";
import { appendQueuePage } from "./remoteModel.ts";

export type StateReader = (signal: AbortSignal) => Promise<RemoteSnapshot>;
export type QueueReader = (offset: number, signal: AbortSignal) => Promise<QueuePage>;
export type ArtworkReader = (key: string, signal: AbortSignal) => Promise<Blob>;

export type RemoteBackContext = {
  dialogOpen: boolean;
  menuOpen: boolean;
  collectionLevelOpen: boolean;
  albumDetailOpen: boolean;
  playlistDetailOpen: boolean;
  routeDepth: number;
};
export type RemoteBackAction = "close-dialog" | "close-menu" | "collection-level" | "album-detail" | "playlist-detail" | "route" | "exit";
export function resolveRemoteBackAction(context: RemoteBackContext): RemoteBackAction {
  if (context.dialogOpen) return "close-dialog";
  if (context.menuOpen) return "close-menu";
  if (context.albumDetailOpen) return "album-detail";
  if (context.collectionLevelOpen) return "collection-level";
  if (context.playlistDetailOpen) return "playlist-detail";
  return context.routeDepth > 0 ? "route" : "exit";
}

/** Wait before the next automatic attempt: 1, 2, 4, 8, 16 and then always 30 seconds. */
export function retryDelay(failures: number, limit = 30_000): number {
  return Math.min(limit, 1_000 * 2 ** Math.max(0, Math.min(16, failures - 1)));
}

/** Reads until it succeeds, is cancelled, or `onFailure` says that trying again is pointless. */
export async function retryUntilRead<T>(read: (signal: AbortSignal) => Promise<T>, options: {
  signal: AbortSignal;
  onValue: (value: T) => void;
  onFailure: (reason: unknown) => boolean;
  wait?: (milliseconds: number, signal: AbortSignal) => Promise<void>;
}): Promise<void> {
  const wait = options.wait ?? ((milliseconds, signal) => new Promise<void>((resolve) => {
    const timer = globalThis.setTimeout(resolve, milliseconds);
    signal.addEventListener("abort", () => { globalThis.clearTimeout(timer); resolve(); }, { once: true });
  }));
  for (let failures = 1; !options.signal.aborted; failures += 1) {
    try {
      const value = await read(options.signal);
      if (!options.signal.aborted) options.onValue(value);
      return;
    } catch (reason) {
      if (options.signal.aborted || !options.onFailure(reason)) return;
      await wait(retryDelay(failures), options.signal);
    }
  }
}

type ArtworkJob = {
  controller: AbortController;
  consumers: number;
  promise: Promise<Blob>;
  resolve: (blob: Blob) => void;
  reject: (error: unknown) => void;
  started: boolean;
};

export class LibraryArtworkPool {
  private readonly read: ArtworkReader;
  private readonly limit: number;
  private readonly cacheLimit: number;
  private readonly retries: number[];
  private readonly cache = new Map<string, Blob>();
  private readonly jobs = new Map<string, ArtworkJob>();
  private readonly pending: Array<{ key: string; job: ArtworkJob }> = [];
  private running = 0;

  constructor(read: ArtworkReader, options: { limit?: number; cacheLimit?: number; retries?: number[] } = {}) {
    this.read = read;
    this.limit = options.limit ?? 4;
    this.cacheLimit = options.cacheLimit ?? 48;
    this.retries = options.retries ?? [450, 1_200];
  }

  load(key: string, signal: AbortSignal, prioritize = false): Promise<Blob> {
    if (signal.aborted) return Promise.reject(new RemoteApiError("cancelled"));
    const cached = this.cache.get(key);
    if (cached) {
      this.cache.delete(key); this.cache.set(key, cached);
      return Promise.resolve(cached);
    }
    let job = this.jobs.get(key);
    if (!job) {
      let resolve!: (blob: Blob) => void;
      let reject!: (error: unknown) => void;
      const promise = new Promise<Blob>((yes, no) => { resolve = yes; reject = no; });
      job = { controller: new AbortController(), consumers: 0, promise, resolve, reject, started: false };
      this.jobs.set(key, job);
      this.pending.push({ key, job });
    }
    job.consumers += 1;
    if (prioritize && !job.started) {
      this.removePending(key, job);
      this.pending.unshift({ key, job });
    }
    this.pump();
    const own = job;
    return new Promise((resolve, reject) => {
      let released = false;
      const release = () => {
        if (released) return;
        released = true;
        signal.removeEventListener("abort", abort);
        own.consumers = Math.max(0, own.consumers - 1);
        if (!own.consumers && this.jobs.get(key) === own) {
          if (!own.started) this.removePending(key, own);
          own.controller.abort();
          this.jobs.delete(key);
          this.pump();
        }
      };
      const abort = () => { release(); reject(new RemoteApiError("cancelled")); };
      signal.addEventListener("abort", abort, { once: true });
      own.promise.then((blob) => { if (!signal.aborted) resolve(blob); }, reject).finally(release);
    });
  }

  clear(): void {
    for (const { job } of this.pending) { job.controller.abort(); job.reject(new RemoteApiError("cancelled")); }
    this.pending.length = 0;
    for (const job of this.jobs.values()) job.controller.abort();
    this.jobs.clear(); this.cache.clear();
  }

  invalidate(key: string): void { this.cache.delete(key); }

  private removePending(key: string, job: ArtworkJob): void {
    const index = this.pending.findIndex((item) => item.key === key && item.job === job);
    if (index >= 0) this.pending.splice(index, 1);
  }

  private pump(): void {
    while (this.running < this.limit && this.pending.length) {
      const item = this.pending.shift();
      if (!item || this.jobs.get(item.key) !== item.job || !item.job.consumers) continue;
      item.job.started = true; this.running += 1;
      void this.run(item.key, item.job);
    }
  }

  private async run(key: string, job: ArtworkJob): Promise<void> {
    try {
      let blob: Blob | null = null;
      for (let attempt = 0; attempt <= this.retries.length; attempt += 1) {
        if (job.controller.signal.aborted) throw new RemoteApiError("cancelled");
        try { blob = await this.read(key, job.controller.signal); break; }
        catch (error) {
          const terminal = error instanceof RemoteApiError && ["artwork_missing", "changed", "invalid", "unauthorized", "cancelled"].includes(error.code);
          if (job.controller.signal.aborted || terminal || attempt === this.retries.length) throw error;
          await new Promise<void>((resolve, reject) => {
            const timer = globalThis.setTimeout(resolve, this.retries[attempt]);
            job.controller.signal.addEventListener("abort", () => { globalThis.clearTimeout(timer); reject(new RemoteApiError("cancelled")); }, { once: true });
          });
        }
      }
      if (!blob || job.controller.signal.aborted) throw new RemoteApiError("cancelled");
      if (this.jobs.get(key) === job) {
        this.cache.delete(key); this.cache.set(key, blob);
        while (this.cache.size > this.cacheLimit) this.cache.delete(this.cache.keys().next().value!);
      }
      job.resolve(blob);
    } catch (error) { job.reject(error); }
    finally {
      if (this.jobs.get(key) === job) this.jobs.delete(key);
      this.running = Math.max(0, this.running - 1); this.pump();
    }
  }
}

type Timer = ReturnType<typeof globalThis.setTimeout>;

export class StatePoller {
  private readonly read: StateReader;
  private readonly canPoll: () => boolean;
  private readonly onState: (snapshot: RemoteSnapshot) => void;
  private readonly onError: (error: unknown) => void;
  private readonly schedule: (callback: () => void, delay: number) => Timer;
  private readonly cancel: (timer: Timer) => void;
  private readonly onlineDelay: number;
  private readonly retryDelay: number;
  private readonly maxRetryDelay: number;
  private active = false;
  private paused = false;
  private epoch = 0;
  private timer: Timer | null = null;
  private activeController: AbortController | null = null;
  private inFlightEpoch: number | null = null;
  private runAfterFlight = false;
  private consecutiveFailures = 0;

  constructor(
    read: StateReader,
    canPoll: () => boolean,
    onState: (snapshot: RemoteSnapshot) => void,
    onError: (error: unknown) => void,
    schedule: (callback: () => void, delay: number) => Timer = (callback, delay) =>
      globalThis.setTimeout(callback, delay),
    cancel: (timer: Timer) => void = (timer) => globalThis.clearTimeout(timer),
    onlineDelay = 1_500,
    retryDelay = 3_000,
    maxRetryDelay = 15_000,
  ) {
    this.read = read;
    this.canPoll = canPoll;
    this.onState = onState;
    this.onError = onError;
    this.schedule = schedule;
    this.cancel = cancel;
    this.onlineDelay = onlineDelay;
    this.retryDelay = retryDelay;
    this.maxRetryDelay = Math.max(retryDelay, maxRetryDelay);
  }

  start(): void {
    this.stop();
    this.active = true;
    this.paused = false;
    this.scheduleNext(0);
  }

  stop(): void {
    this.active = false;
    this.paused = false;
    this.epoch += 1;
    this.clearTimer();
    this.runAfterFlight = false;
    this.consecutiveFailures = 0;
    this.activeController?.abort();
  }

  pause(): void {
    if (!this.active) return;
    this.paused = true;
    this.clearTimer();
    this.activeController?.abort();
  }

  resume(): void {
    if (!this.active || !this.paused) return;
    this.paused = false;
    if (this.inFlightEpoch === this.epoch) this.runAfterFlight = true;
    else this.scheduleNext(0);
  }

  refresh(): void {
    if (!this.active || this.paused || !this.canPoll()) return;
    if (this.inFlightEpoch === this.epoch) {
      this.runAfterFlight = true;
      return;
    }
    this.scheduleNext(0);
  }

  /** Asks again now, giving up a request that may be stuck on the previous network. */
  restart(): void {
    if (!this.active || this.paused || !this.canPoll()) return;
    this.consecutiveFailures = 0;
    this.activeController?.abort();
    this.refresh();
  }

  private scheduleNext(delay: number): void {
    if (!this.active || this.paused || !this.canPoll()) return;
    this.clearTimer();
    const own = this.epoch;
    this.timer = this.schedule(() => {
      this.timer = null;
      void this.poll(own);
    }, delay);
  }

  private async poll(own: number): Promise<void> {
    if (!this.isCurrent(own) || !this.canPoll()) return;
    if (this.inFlightEpoch === own) {
      this.runAfterFlight = true;
      return;
    }

    const controller = new AbortController();
    this.activeController = controller;
    this.inFlightEpoch = own;
    let delay = this.retryDelay;
    try {
      const snapshot = await this.read(controller.signal);
      if (!this.isCurrent(own) || controller.signal.aborted) return;
      this.consecutiveFailures = 0;
      this.onState(snapshot);
      delay = this.onlineDelay;
    } catch (error) {
      if (this.isCurrent(own) && !controller.signal.aborted) {
        this.consecutiveFailures += 1;
        delay = Math.min(this.maxRetryDelay, this.retryDelay * 2 ** Math.min(8, this.consecutiveFailures - 1));
        this.onError(error);
      }
    } finally {
      if (this.activeController === controller) this.activeController = null;
      if (this.inFlightEpoch === own) this.inFlightEpoch = null;
      if (this.isCurrent(own) && this.canPoll()) {
        this.scheduleNext(this.runAfterFlight ? 0 : delay);
      }
      if (this.inFlightEpoch !== own) this.runAfterFlight = false;
    }
  }

  private isCurrent(own: number): boolean {
    return this.active && !this.paused && own === this.epoch;
  }

  get failureCount(): number { return this.consecutiveFailures; }

  private clearTimer(): void {
    if (this.timer === null) return;
    this.cancel(this.timer);
    this.timer = null;
  }
}

export type QueueViewState = {
  page: QueuePage | null;
  loading: boolean;
  error: string | null;
};

export class RemoteQueueController {
  private readonly read: QueueReader;
  private value: QueueViewState = { page: null, loading: false, error: null };
  private readonly listeners = new Set<() => void>();
  private generation = 0;
  private activeRequest: AbortController | null = null;
  private activePromise: Promise<void> | null = null;
  private activeOffset: number | null = null;
  private queuedRefresh: Promise<void> | null = null;

  constructor(read: QueueReader) {
    this.read = read;
  }

  getSnapshot = (): QueueViewState => this.value;

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  refresh(force = false): Promise<void> {
    if (!this.activePromise) return this.startLoad(0);
    if (this.activeOffset === 0 && !force) return this.activePromise;
    if (this.queuedRefresh) return this.queuedRefresh;

    const active = this.activePromise;
    const ownGeneration = ++this.generation;
    this.activeRequest?.abort();
    const queued = active
      .then(() => {
        if (ownGeneration !== this.generation) return;
        return this.startLoad(0);
      })
      .finally(() => {
        if (this.queuedRefresh === queued) this.queuedRefresh = null;
      });
    this.queuedRefresh = queued;
    return queued;
  }

  loadMore(): Promise<void> {
    const page = this.value.page;
    if (!page || page.tracks.length >= page.total || this.value.loading) return Promise.resolve();
    return this.startLoad(page.tracks.length);
  }

  clear(): void {
    this.generation += 1;
    this.activeRequest?.abort();
    this.activeRequest = null;
    this.activePromise = null;
    this.activeOffset = null;
    this.queuedRefresh = null;
    this.publish({ page: null, loading: false, error: null });
  }

  private startLoad(offset: number): Promise<void> {
    const operation = this.load(offset);
    this.activePromise = operation;
    this.activeOffset = offset;
    void operation.finally(() => {
      if (this.activePromise !== operation) return;
      this.activePromise = null;
      this.activeOffset = null;
    });
    return operation;
  }

  private async load(offset: number): Promise<void> {
    if (offset > 0 && this.value.loading) return;
    const own = ++this.generation;
    this.activeRequest?.abort();
    const controller = new AbortController();
    this.activeRequest = controller;
    this.publish({ ...this.value, loading: true, error: null });

    try {
      let usedOffset = offset;
      let page;
      try {
        page = await this.read(offset, controller.signal);
      } catch (error) {
        if (offset === 0 || !(error instanceof RemoteApiError) || error.code !== "changed") {
          throw error;
        }
        page = await this.read(0, controller.signal);
        usedOffset = 0;
      }
      if (!this.isCurrent(own)) return;
      if (offset > 0 && (!this.value.page || page.revision !== this.value.page.revision)) {
        if (usedOffset !== 0) {
          page = await this.read(0, controller.signal);
          usedOffset = 0;
          if (!this.isCurrent(own)) return;
        }
      }
      const previous = this.value.page;
      let next = usedOffset === 0 ? page : appendQueuePage(previous, page);
      if (offset === 0 && previous && previous.tracks.length > next.tracks.length) {
        if (previous.revision === next.revision && previous.total === next.total) {
          next = { ...next, tracks: [...next.tracks, ...previous.tracks.slice(next.tracks.length)] };
        } else {
          const restoreLength = Math.min(previous.tracks.length, next.total);
          while (next.tracks.length < restoreLength) {
            const continuation = await this.read(next.tracks.length, controller.signal);
            if (!this.isCurrent(own)) return;
            next = appendQueuePage(next, continuation);
          }
        }
      }
      this.publish({ page: next, loading: true, error: null });
    } catch (error) {
      if (this.isCurrent(own) && !controller.signal.aborted) {
        const code = error instanceof RemoteApiError ? error.code : "unavailable";
        this.publish({ ...this.value, loading: true, error: code });
      }
    } finally {
      if (this.activeRequest === controller) this.activeRequest = null;
      if (this.isCurrent(own)) this.publish({ ...this.value, loading: false });
    }
  }

  private isCurrent(own: number): boolean {
    return own === this.generation;
  }

  private publish(next: QueueViewState): void {
    this.value = next;
    for (const listener of this.listeners) listener();
  }
}

const IMAGE_TYPES = new Set(["image/png", "image/jpeg", "image/webp"]);
const IMAGE_KEY = /^[a-f0-9]{64}$/u;
const IMAGE_LIMIT = 2 * 1024 * 1024;

function validImage(blob: Blob): boolean {
  return IMAGE_TYPES.has(blob.type.toLowerCase()) && blob.size <= IMAGE_LIMIT;
}

export type CurrentArtworkOptions = {
  createURL?: (blob: Blob) => string;
  revokeURL?: (url: string) => void;
  schedule?: (callback: () => void, delay: number) => Timer;
  cancel?: (timer: Timer) => void;
  retryDelays?: number[];
};

export class CurrentArtworkLoader {
  private readonly fetchArtwork: ArtworkReader;
  private readonly onChange: (url: string | null, key: string) => void;
  private key = "";
  private generation = 0;
  private attempts = 0;
  private controller: AbortController | null = null;
  private timer: Timer | null = null;
  private url: string | null = null;
  private loading = false;
  private ready = false;
  private disposed = false;

  private readonly createURL: (blob: Blob) => string;
  private readonly revokeURL: (url: string) => void;
  private readonly schedule: (callback: () => void, delay: number) => Timer;
  private readonly cancel: (timer: Timer) => void;
  private readonly retryDelays: number[];

  constructor(
    fetchArtwork: ArtworkReader,
    onChange: (url: string | null, key: string) => void,
    options: CurrentArtworkOptions = {},
  ) {
    this.fetchArtwork = fetchArtwork;
    this.onChange = onChange;
    this.createURL = options.createURL ?? ((blob) => URL.createObjectURL(blob));
    this.revokeURL = options.revokeURL ?? ((url) => URL.revokeObjectURL(url));
    this.schedule =
      options.schedule ??
      ((callback, delay) => globalThis.setTimeout(callback, delay));
    this.cancel = options.cancel ?? ((timer) => globalThis.clearTimeout(timer));
    this.retryDelays = options.retryDelays ?? [1_500, 4_500, 10_000];
  }

  setKey(next: string): void {
    if (this.disposed || next === this.key) return;
    this.generation += 1;
    this.stopCurrent();
    this.key = IMAGE_KEY.test(next) ? next : "";
    this.attempts = 0;
    this.ready = false;
    this.onChange(null, this.key);
    if (this.key) void this.load(this.generation, this.key);
  }

  failed(key: string): void {
    if (this.disposed || key !== this.key) return;
    this.ready = false;
    this.revokeCurrentURL();
    this.onChange(null, this.key);
    this.retry(this.generation, this.key);
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    this.generation += 1;
    this.stopCurrent();
    this.key = "";
  }

  private async load(own: number, key: string): Promise<void> {
    if (this.disposed || own !== this.generation || this.loading || this.ready) return;
    this.loading = true;
    this.attempts += 1;
    const controller = new AbortController();
    this.controller = controller;
    try {
      const blob = await this.fetchArtwork(key, controller.signal);
      if (!this.isCurrent(own, key) || controller.signal.aborted) return;
      if (!validImage(blob)) throw new RemoteApiError("artwork_missing");
      this.url = this.createURL(blob);
      this.ready = true;
      this.onChange(this.url, key);
    } catch {
      if (this.isCurrent(own, key) && !controller.signal.aborted) this.retry(own, key);
    } finally {
      if (this.controller === controller) this.controller = null;
      if (this.isCurrent(own, key)) this.loading = false;
    }
  }

  private retry(own: number, key: string): void {
    if (this.retryDelays.length < this.attempts || this.timer !== null || !this.isCurrent(own, key)) {
      return;
    }
    const delay = this.retryDelays[this.attempts - 1];
    if (delay === undefined) return;
    this.timer = this.schedule(() => {
      this.timer = null;
      void this.load(own, key);
    }, delay);
  }

  private isCurrent(own: number, key: string): boolean {
    return !this.disposed && own === this.generation && key === this.key;
  }

  private stopCurrent(): void {
    this.controller?.abort();
    this.controller = null;
    this.loading = false;
    if (this.timer !== null) this.cancel(this.timer);
    this.timer = null;
    this.revokeCurrentURL();
  }

  private revokeCurrentURL(): void {
    if (!this.url) return;
    this.revokeURL(this.url);
    this.url = null;
  }
}

type QueueArtworkEntry = {
  url: string | null;
  attempts: number;
  queued: boolean;
  loading: boolean;
  controller: AbortController | null;
  timer: Timer | null;
};

export type QueueArtworkOptions = {
  limit?: number;
  retryDelays?: number[];
  createURL?: (blob: Blob) => string;
  revokeURL?: (url: string) => void;
  schedule?: (callback: () => void, delay: number) => Timer;
  cancel?: (timer: Timer) => void;
};

export class QueueArtworkLoader {
  private readonly fetchArtwork: ArtworkReader;
  private readonly onChange: (key: string, url: string | null) => void;
  private readonly entries = new Map<string, QueueArtworkEntry>();
  private readonly pending: string[] = [];
  private running = 0;
  private disposed = false;
  private readonly limit: number;
  private readonly retryDelays: number[];
  private readonly createURL: (blob: Blob) => string;
  private readonly revokeURL: (url: string) => void;
  private readonly schedule: (callback: () => void, delay: number) => Timer;
  private readonly cancel: (timer: Timer) => void;

  constructor(
    fetchArtwork: ArtworkReader,
    onChange: (key: string, url: string | null) => void,
    options: QueueArtworkOptions = {},
  ) {
    this.fetchArtwork = fetchArtwork;
    this.onChange = onChange;
    this.limit = options.limit ?? 3;
    this.retryDelays = options.retryDelays ?? [500, 1_500];
    this.createURL = options.createURL ?? ((blob) => URL.createObjectURL(blob));
    this.revokeURL = options.revokeURL ?? ((url) => URL.revokeObjectURL(url));
    this.schedule =
      options.schedule ??
      ((callback, delay) => globalThis.setTimeout(callback, delay));
    this.cancel = options.cancel ?? ((timer) => globalThis.clearTimeout(timer));
  }

  request(key: string): void {
    if (this.disposed || !IMAGE_KEY.test(key)) return;
    let entry = this.entries.get(key);
    if (!entry) {
      entry = {
        url: null,
        attempts: 0,
        queued: false,
        loading: false,
        controller: null,
        timer: null,
      };
      this.entries.set(key, entry);
    }
    if (entry.url || entry.queued || entry.loading || entry.timer !== null) return;
    entry.queued = true;
    this.pending.push(key);
    this.pump();
  }

  failed(key: string): void {
    const entry = this.entries.get(key);
    if (!entry) return;
    if (entry.url) {
      this.revokeURL(entry.url);
      entry.url = null;
      this.onChange(key, null);
    }
    this.retry(key, entry);
  }

  retain(keys: string[]): void {
    const keep = new Set(keys.filter((key) => IMAGE_KEY.test(key)));
    for (const [key, entry] of this.entries) {
      if (keep.has(key)) continue;
      entry.controller?.abort();
      if (entry.timer !== null) this.cancel(entry.timer);
      if (entry.url) this.revokeURL(entry.url);
      this.entries.delete(key);
      this.onChange(key, null);
    }
    for (let index = this.pending.length - 1; index >= 0; index -= 1) {
      if (!keep.has(this.pending[index])) this.pending.splice(index, 1);
    }
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    for (const entry of this.entries.values()) {
      entry.controller?.abort();
      if (entry.timer !== null) this.cancel(entry.timer);
      if (entry.url) this.revokeURL(entry.url);
    }
    this.entries.clear();
    this.pending.length = 0;
  }

  private pump(): void {
    while (!this.disposed && this.running < this.limit && this.pending.length > 0) {
      const key = this.pending.shift();
      if (!key) continue;
      const entry = this.entries.get(key);
      if (!entry || entry.loading || entry.url) continue;
      entry.queued = false;
      entry.loading = true;
      entry.attempts += 1;
      const controller = new AbortController();
      entry.controller = controller;
      this.running += 1;
      void this.load(key, entry, controller);
    }
  }

  private async load(key: string, entry: QueueArtworkEntry, controller: AbortController): Promise<void> {
    try {
      const blob = await this.fetchArtwork(key, controller.signal);
      if (
        this.disposed ||
        this.entries.get(key) !== entry ||
        controller.signal.aborted
      ) {
        return;
      }
      if (!validImage(blob)) throw new RemoteApiError("artwork_missing");
      entry.url = this.createURL(blob);
      this.onChange(key, entry.url);
    } catch {
      if (!this.disposed && this.entries.get(key) === entry && !controller.signal.aborted) {
        this.retry(key, entry);
      }
    } finally {
      if (this.entries.get(key) === entry) {
        entry.loading = false;
        entry.controller = null;
      }
      this.running = Math.max(0, this.running - 1);
      this.pump();
    }
  }

  private retry(key: string, entry: QueueArtworkEntry): void {
    if (
      this.disposed ||
      this.entries.get(key) !== entry ||
      entry.timer !== null ||
      entry.attempts > this.retryDelays.length
    ) {
      return;
    }
    const delay = this.retryDelays[entry.attempts - 1] ?? this.retryDelays.at(-1);
    if (delay === undefined) return;
    entry.timer = this.schedule(() => {
      entry.timer = null;
      if (this.entries.get(key) === entry) this.request(key);
    }, delay);
  }
}

export type CollectionSource = { id: string | null; name: string; capabilities: string[] };

export function primarySourceChoices(sources: CollectionSource[]): CollectionSource[] {
  const plex = sources.filter((source) => source.id?.startsWith("plex-") === true);
  return [
    ...sources.filter((source) => source.id === null),
    ...(plex.length ? [{ id: "plex", name: "Plex", capabilities: [...new Set(plex.flatMap((source) => source.capabilities))] }] : []),
    ...sources.filter((source) => source.id !== null && !source.id.startsWith("plex-")),
  ];
}

export function collectionSources(sources: LibrarySource[], localName: string): CollectionSource[] {
  const local = sources.filter(({ id }) => id.startsWith("sqlite-"));
  const external = sources.filter(({ id }) => !id.startsWith("sqlite-")).map((source) => ({
    ...source,
    capabilities: source.capabilities ?? ["albums", "search"],
  }));
  if (!local.length) return external;
  return [{
    id: null,
    name: localName,
    capabilities: [...new Set(local.flatMap(({ capabilities }) => capabilities ?? ["albums", "artists", "genres", "search"]))],
  }, ...external];
}

export type SearchGroups = {
  results: Array<{ source: CollectionSource; data: LibrarySearch }>;
  failed: string[];
  limited: boolean;
};

export async function searchSources(
  sources: CollectionSource[],
  search: (source: string | null, signal: AbortSignal) => Promise<LibrarySearch>,
  signal: AbortSignal,
): Promise<SearchGroups> {
  const countLimit = 12;
  const resultLimit = 12;
  const groups: SearchGroups = { results: [], failed: [], limited: sources.length > countLimit };
  const boundedSources = sources.slice(0, countLimit);
  for (let index = 0; index < boundedSources.length; index += 2) {
    if (signal.aborted) throw new RemoteApiError("cancelled");
    await Promise.all(boundedSources.slice(index, index + 2).map(async (source) => {
      try {
        const data = await search(source.id, signal);
        const artists = data.artists.slice(0, resultLimit);
        const albums = data.albums.slice(0, resultLimit);
        const tracks = data.tracks.slice(0, resultLimit);
        groups.limited ||= data.limited || artists.length < data.artists.length
          || albums.length < data.albums.length || tracks.length < data.tracks.length;
        groups.results.push({ source, data: { ...data, artists, albums, tracks } });
      } catch (error) {
        if (signal.aborted || (error instanceof RemoteApiError && error.code === "unauthorized")) throw error;
        groups.failed.push(source.name);
      }
    }));
  }
  if (signal.aborted) throw new RemoteApiError("cancelled");
  groups.results.sort((first, second) => boundedSources.indexOf(first.source) - boundedSources.indexOf(second.source));
  return groups;
}
