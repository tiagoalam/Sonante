import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { recordArtworkCancel, recordArtworkIpcEnd, recordArtworkIpcStart } from "./gridDiagnostics.ts";

export type SqliteArtworkThumbnail = {
  status: "ready" | "pending" | "missing" | "invalid" | "retryable" | "deferred";
  dataUri: string | null;
};

type Unlisten = () => void;
type Invoke = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;
type Listen = <T>(event: string, handler: (event: { payload: T }) => void) => Promise<Unlisten>;

export const SQLITE_ARTWORK_READY_EVENT = "sonante-sqlite-artwork-ready";
export const SQLITE_ARTWORK_MEMORY_BUDGET = 8 * 1024 * 1024;

/** Small byte-bounded session cache. Persistent data remains in Rust/SQLite. */
export class SqliteArtworkThumbnails {
  private readonly invokeNative: Invoke;
  private readonly listenNative: Listen;
  private readonly maxBytes: number;
  private entries = new Map<string, { value: string; bytes: number }>();
  private bytes = 0;
  private watchers = new Map<string, Set<() => void>>();
  private listener?: Promise<Unlisten>;
  private peeks = new Map<string, Promise<SqliteArtworkThumbnail>>();

  constructor(invokeNative: Invoke = invoke, listenNative: Listen = listen,
    maxBytes = SQLITE_ARTWORK_MEMORY_BUDGET) {
    this.invokeNative = invokeNative;
    this.listenNative = listenNative;
    this.maxBytes = Math.max(0, maxBytes);
  }

  get(albumId: string): string | null {
    const entry = this.entries.get(albumId);
    if (!entry) return null;
    this.entries.delete(albumId);
    this.entries.set(albumId, entry);
    return entry.value;
  }

  private put(albumId: string, value: string): void {
    const bytes = value.length * 2; // JS strings are UTF-16 in WebKit.
    if (bytes > this.maxBytes) return;
    const old = this.entries.get(albumId);
    if (old) { this.entries.delete(albumId); this.bytes -= old.bytes; }
    while (this.bytes + bytes > this.maxBytes && this.entries.size) {
      const oldest = this.entries.keys().next().value as string | undefined;
      if (!oldest) break;
      const removed = this.entries.get(oldest);
      this.entries.delete(oldest);
      if (removed) this.bytes -= removed.bytes;
    }
    this.entries.set(albumId, { value, bytes });
    this.bytes += bytes;
  }

  async request(albumId: string, requestId: string): Promise<SqliteArtworkThumbnail> {
    recordArtworkIpcStart();
    let failed = true;
    try {
      const reply = await this.invokeNative<SqliteArtworkThumbnail>("sqlite_library_artwork_thumbnail", {
        albumId, requestId,
      });
      const validated = this.validate(reply);
      if (validated.status === "ready" && validated.dataUri) this.put(albumId, validated.dataUri);
      failed = false;
      return validated;
    } finally {
      recordArtworkIpcEnd(failed);
    }
  }

  cancel(requestId: string): Promise<void> {
    recordArtworkCancel();
    return this.invokeNative<void>("sqlite_library_artwork_cancel", { requestId });
  }

  /** Read a prepared thumbnail without changing queue state or touching source files. */
  peek(albumId: string): Promise<SqliteArtworkThumbnail> {
    const memoryHit = this.get(albumId);
    if (memoryHit) return Promise.resolve({ status: "ready", dataUri: memoryHit });
    const existing = this.peeks.get(albumId);
    if (existing) return existing;
    const request = this.readCached(albumId).finally(() => {
      if (this.peeks.get(albumId) === request) this.peeks.delete(albumId);
    });
    this.peeks.set(albumId, request);
    return request;
  }

  private async readCached(albumId: string): Promise<SqliteArtworkThumbnail> {
    recordArtworkIpcStart();
    let failed = true;
    try {
      const reply = this.validate(await this.invokeNative<SqliteArtworkThumbnail>("sqlite_library_artwork_thumbnail_cached", { albumId }));
      if (reply.status === "ready" && reply.dataUri) this.put(albumId, reply.dataUri);
      failed = false;
      return reply;
    } finally {
      recordArtworkIpcEnd(failed);
    }
  }

  private validate(reply: SqliteArtworkThumbnail): SqliteArtworkThumbnail {
    if (!reply || !["ready", "pending", "missing", "invalid", "retryable", "deferred"].includes(reply.status)
      || (reply.status === "ready" && (typeof reply.dataUri !== "string" || !reply.dataUri.startsWith("data:image/jpeg;base64,")))) {
      throw new Error("SQLITE_ARTWORK_REPLY_INVALID");
    }
    return reply;
  }

  subscribe(albumId: string, changed: () => void): Promise<Unlisten> {
    let listeners = this.watchers.get(albumId);
    if (!listeners) { listeners = new Set(); this.watchers.set(albumId, listeners); }
    listeners.add(changed);
    if (!this.listener) {
      this.listener = this.listenNative<string>(SQLITE_ARTWORK_READY_EVENT, event => {
        this.watchers.get(event.payload)?.forEach(listener => listener());
      }).catch(error => {
        this.listener = undefined;
        throw error;
      });
    }
    return this.listener.then(unlisten => () => {
      listeners?.delete(changed);
      if (listeners?.size === 0) this.watchers.delete(albumId);
      if (this.watchers.size === 0) {
        this.listener = undefined;
        unlisten();
      }
    });
  }

  diagnostics(): { entries: number; estimatedBytes: number; byteBudget: number } {
    return { entries: this.entries.size, estimatedBytes: this.bytes, byteBudget: this.maxBytes };
  }
}

export const sqliteArtworkThumbnails = new SqliteArtworkThumbnails();
