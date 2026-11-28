import { logError } from "./frontendDiagnostics.ts";
import type { LocalAlbum } from "../types/local";
import { onlineArtworkCacheKey, type ArtworkPhase } from "./localArtwork.ts";
import type { ArtworkProgressChange, ArtworkProgressEntry, ArtworkProgressResult } from "../services/artworkProgress";

export interface ArtworkEnrichmentStatus {
  active: boolean;
  outcome: "idle" | "running" | "completed" | "partial" | "cancelled";
  total: number;
  processed: number;
  found: number;
  onlineFound: number;
  failed: number;
  latestFoundTitle?: string;
  onlineActivity?: { kind: "searching" | "found"; title: string };
}

export interface ArtworkResolver {
  get(albumId: string): string | null;
  getSource?(albumId: string): "local" | "online" | null;
  resolve(album: LocalAlbum, onlineEnabled: () => boolean, libraryUpdating: () => boolean, onPhase?: (phase: ArtworkPhase) => void): Promise<string | null>;
}

export interface ArtworkProgressStore {
  load(): Promise<Record<string, ArtworkProgressEntry>>;
  save(changes: ArtworkProgressChange[]): Promise<void>;
}

const yieldToBrowser = (): Promise<void> => new Promise((resolve) => setTimeout(resolve, 0));

export class LocalArtworkEnrichment {
  private readonly resolver: ArtworkResolver;
  private readonly yieldBetweenItems: () => Promise<void>;
  private readonly reportError: (error: unknown) => void;
  private readonly progressStore?: ArtworkProgressStore;
  private persisted: Map<string, ArtworkProgressEntry> | null = null;
  private progressLoading: Promise<Map<string, ArtworkProgressEntry>> | null = null;
  private dirty: ArtworkProgressChange[] = [];
  private flushing = Promise.resolve();
  private activityTimer: ReturnType<typeof setTimeout> | null = null;
  private albums: LocalAlbum[] | null = null;
  private pendingCatalog: LocalAlbum[] | null = null;
  private ids = new Set<string>();
  private processed = new Set<string>();
  private foundIds = new Set<string>();
  private onlineFoundIds = new Set<string>();
  private failedIds = new Set<string>();
  private latestFoundId: string | null = null;
  private offlineMissing = new Set<string>();
  private index = 0;
  private generation = 0;
  private preparedGeneration = -1;
  private updating = false;
  private awaitingCatalog = false;
  private onlineEnabled = false;
  private manualRun: { allows: () => boolean; retryIds: Set<string> } | null = null;
  private running = false;
  private listeners = new Set<() => void>();
  private status: ArtworkEnrichmentStatus = {
    active: false, outcome: "idle", total: 0, processed: 0, found: 0, onlineFound: 0, failed: 0,
  };

  constructor(
    resolver: ArtworkResolver,
    yieldBetweenItems: () => Promise<void> = yieldToBrowser,
    reportError: (error: unknown) => void = (error) => logError("artwork.local-enrich", error),
    progressStore?: ArtworkProgressStore,
  ) {
    this.resolver = resolver;
    this.yieldBetweenItems = yieldBetweenItems;
    this.reportError = reportError;
    this.progressStore = progressStore;
  }

  getSnapshot = (): ArtworkEnrichmentStatus => this.status;

  // The browser displays the online notice, not per-album progress counters.
  getOnlineActivitySnapshot = (): ArtworkEnrichmentStatus["onlineActivity"] => this.status.onlineActivity;

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  private publish(patch: Partial<ArtworkEnrichmentStatus>): void {
    this.status = { ...this.status, ...patch };
    this.listeners.forEach((listener) => listener());
  }

  private isUpdating(): boolean {
    return this.updating && !(this.manualRun?.allows() ?? false);
  }

  private clearActivity(): void {
    if (this.activityTimer) clearTimeout(this.activityTimer);
    this.activityTimer = null;
    if (this.status.onlineActivity) this.publish({ onlineActivity: undefined });
  }

  private foundOnline(title: string): void {
    this.clearActivity();
    this.publish({ onlineActivity: { kind: "found", title } });
    this.activityTimer = setTimeout(() => {
      this.activityTimer = null;
      this.publish({ onlineActivity: undefined });
    }, 3500);
  }

  private flush(): void {
    if (!this.progressStore || this.dirty.length === 0) return;
    const changes = this.dirty.splice(0);
    this.flushing = this.flushing.then(() => this.progressStore!.save(changes)).catch((error) => {
      this.reportError(error);
      this.dirty.unshift(...changes);
    });
  }

  private remember(album: LocalAlbum, result: ArtworkProgressResult, onlineComplete: boolean): void {
    if (!this.progressStore) return;
    const profileKey = onlineArtworkCacheKey(album);
    this.persisted?.set(profileKey, { result, online_complete: onlineComplete, checked_at: Math.floor(Date.now() / 1000) });
    this.dirty.push({ album_id: profileKey, result, online_complete: onlineComplete });
    if (this.dirty.length >= 200) this.flush();
  }

  setUpdating(updating: boolean): void {
    if (this.updating === updating) return;
    this.updating = updating;
    if (updating) {
      this.awaitingCatalog = true;
      this.pendingCatalog = null;
      this.generation++;
      this.clearActivity();
      this.publish({ active: false, outcome: "idle", total: 0, processed: 0, found: 0, onlineFound: 0,
        failed: 0, latestFoundTitle: undefined });
      this.flush();
    } else if (this.pendingCatalog) {
      const catalog = this.pendingCatalog;
      this.pendingCatalog = null;
      this.setCatalog(catalog);
    }
    // On true -> false, wait for a successful, fresh catalog load.
  }

  setOnlineEnabled(enabled: boolean): void {
    if (this.onlineEnabled === enabled) return;
    this.onlineEnabled = enabled;
    if (!enabled && this.manualRun) {
      const wasActive = this.status.active;
      this.manualRun = null;
      this.generation++;
      this.clearActivity();
      this.publish({ active: false, outcome: wasActive ? "cancelled" : "idle" });
    }
    if (enabled) {
      for (const id of this.offlineMissing) {
        this.processed.delete(id);
        this.failedIds.delete(id);
      }
      this.offlineMissing.clear();
      this.index = 0;
      this.publish({ processed: this.processed.size, failed: this.failedIds.size, outcome: "idle" });
      this.start();
    }
  }

  setCatalog(albums: LocalAlbum[]): void {
    if (this.isUpdating()) {
      if (albums !== this.albums) this.pendingCatalog = albums;
      return;
    }
    this.pendingCatalog = null;
    if (this.awaitingCatalog && albums === this.albums) return;
    if (albums === this.albums && !this.awaitingCatalog) return;
    this.albums = albums;
    this.index = 0;
    this.generation++;
    const generation = this.generation;
    this.awaitingCatalog = false;
    this.clearActivity();
    this.publish({ active: false, outcome: "idle", total: 0, processed: 0, found: 0, onlineFound: 0,
      failed: 0, latestFoundTitle: undefined });
    // A browser task yields a paint after the catalog has been published.
    void this.prepareCatalog(generation);
  }

  /** Run the existing bounded resolver against a SQLite catalog only after an explicit user action. */
  searchMissing(albums: LocalAlbum[], allowed: () => boolean): boolean {
    if (!this.onlineEnabled || !allowed() || !albums.length) return false;
    if (this.manualRun?.allows()) return false;
    this.manualRun = null;
    if (this.isUpdating() && !allowed()) return false;
    const retryIds = new Set<string>();
    for (const album of albums) {
      if (this.resolver.get(album.id)) continue;
      const profileKey = onlineArtworkCacheKey(album);
      const current = this.persisted?.get(profileKey);
      const legacy = this.persisted?.get(album.id);
      const previous = current ?? (legacy && ["local", "embedded"].includes(legacy.result) ? legacy : undefined);
      if (!previous || previous.result === "none") {
        retryIds.add(album.id);
        this.processed.delete(album.id);
        this.offlineMissing.delete(album.id);
        this.failedIds.delete(album.id);
      }
    }
    this.manualRun = { allows: allowed, retryIds };
    this.index = 0;
    this.publish({ processed: this.processed.size, failed: this.failedIds.size, outcome: "idle" });
    if (retryIds.size === 0) {
      this.manualRun = null;
      this.publish({ active: false, outcome: "completed", total: albums.length, processed: albums.length });
      return true;
    }
    if (albums !== this.albums) this.setCatalog(albums);
    else this.start();
    return true;
  }

  private async prepareCatalog(generation: number): Promise<void> {
    await this.yieldBetweenItems();
    if (this.persisted === null) {
      this.progressLoading ??= (this.progressStore?.load() ?? Promise.resolve<Record<string, ArtworkProgressEntry>>({})).then((entries) => new Map<string, ArtworkProgressEntry>(Object.entries(entries))).catch((error) => {
        this.reportError(error);
        return new Map<string, ArtworkProgressEntry>();
      });
      this.persisted = await this.progressLoading;
    }
    if (generation !== this.generation || this.isUpdating() || this.awaitingCatalog || !this.albums) return;
    const persisted = this.persisted;
    if (!persisted) return;
    this.ids = new Set(this.albums.map((album) => album.id));
    this.processed = new Set([...this.processed].filter((id) => this.ids.has(id)));
    this.foundIds = new Set([...this.foundIds].filter((id) => this.ids.has(id)));
    this.onlineFoundIds = new Set([...this.onlineFoundIds].filter((id) => this.ids.has(id)));
    this.failedIds = new Set([...this.failedIds].filter((id) => this.ids.has(id)));
    if (this.latestFoundId && !this.ids.has(this.latestFoundId)) this.latestFoundId = null;
    this.offlineMissing = new Set([...this.offlineMissing].filter((id) => this.ids.has(id)));
    for (const album of this.albums) {
      if (this.manualRun?.retryIds.has(album.id)) continue;
      const profileKey = onlineArtworkCacheKey(album);
      const currentEntry = persisted.get(profileKey);
      const legacyEntry = persisted.get(album.id);
      const entry = currentEntry ?? (legacyEntry && (["local", "embedded"].includes(legacyEntry.result)
        || (legacyEntry.result === "none" && !legacyEntry.online_complete)) ? legacyEntry : undefined);
      if (entry && (["local", "embedded"].includes(entry.result)
          || (entry.result === "none" && !entry.online_complete && !this.onlineEnabled)
          || (currentEntry && (entry.result === "ineligible" || entry.online_complete
            || (entry.result === "none" && !this.onlineEnabled))))) {
        this.processed.add(album.id);
        if (entry.result === "none" && !entry.online_complete) this.offlineMissing.add(album.id);
      } else if (this.resolver.get(album.id)) {
        this.processed.add(album.id);
        const source = this.resolver.getSource?.(album.id) ?? "local";
        if (source === "online") this.onlineFoundIds.add(album.id);
        this.remember(album, source, source === "online");
      }
    }
    this.publish({
      total: this.ids.size,
      processed: this.processed.size,
      found: this.foundIds.size,
      onlineFound: this.onlineFoundIds.size,
      failed: this.failedIds.size,
      latestFoundTitle: this.albums.find((album) => album.id === this.latestFoundId)?.title,
    });
    this.flush();
    this.preparedGeneration = generation;
    this.start();
  }

  private next(): LocalAlbum | null {
    if (!this.albums) return null;
    while (this.index < this.albums.length) {
      const album = this.albums[this.index++];
      if (!this.processed.has(album.id)) return album;
    }
    return null;
  }

  private start(): void {
    if (this.running || this.isUpdating() || this.awaitingCatalog || this.preparedGeneration !== this.generation || !this.albums?.length) return;
    if (this.index >= this.albums.length) return;
    const runGeneration = this.generation;
    this.running = true;
    this.publish({ active: true, outcome: "running" });
    void this.drain().finally(async () => {
      this.flush();
      await this.flushing;
      this.running = false;
      if (runGeneration === this.generation) {
        const cancelled = !!this.manualRun && !this.manualRun.allows();
        const finished = this.index >= (this.albums?.length ?? 0);
        const outcome = cancelled ? "cancelled" : finished
          ? this.failedIds.size > 0 ? "partial" : "completed"
          : "idle";
        this.publish({ active: false, outcome, failed: this.failedIds.size });
      }
      if (this.manualRun && !this.manualRun.allows()) this.manualRun = null;
      if (!this.isUpdating() && !this.awaitingCatalog && this.index < (this.albums?.length ?? 0)) this.start();
      else if (this.manualRun && this.index >= (this.albums?.length ?? 0)) this.manualRun = null;
    }).catch(this.reportError);
  }

  private async drain(): Promise<void> {
    while (!this.isUpdating() && !this.awaitingCatalog) {
      const album = this.next();
      if (!album) return;
      const generation = this.generation;
      const onlineEnabledAtStart = this.onlineEnabled;
      const manualRun = this.manualRun;
      const knownCover = this.resolver.get(album.id);
      const knownBefore = !!knownCover;
      let cover: string | null = knownCover;
      let phase: ArtworkPhase | undefined;
      let failed = false;
      try {
        cover = knownCover ?? await this.resolver.resolve(
          album, () => this.onlineEnabled, () => this.isUpdating(), (nextPhase) => {
            phase = nextPhase;
            if (nextPhase === "online_request" && generation === this.generation && !this.isUpdating()) {
              this.clearActivity();
              this.publish({ onlineActivity: { kind: "searching", title: album.title } });
            }
          },
        );
      } catch (error) {
        failed = true;
        this.reportError(error);
      }
      if (generation === this.generation && phase === "online_request" && this.status.onlineActivity?.kind === "searching"
          && this.status.onlineActivity.title === album.title) this.clearActivity();
      if (generation === this.generation && !this.isUpdating() && !this.awaitingCatalog && this.ids.has(album.id)) {
        if (phase === "deferred") return;
        if (!cover && !onlineEnabledAtStart && this.onlineEnabled) {
          // The preference changed while this item was resolving; retry its online phase.
          this.index = 0;
          await this.yieldBetweenItems();
          continue;
        }
        this.processed.add(album.id);
        if (failed) this.failedIds.add(album.id);
        else this.failedIds.delete(album.id);
        if (!cover && !this.onlineEnabled) this.offlineMissing.add(album.id);
        if (!failed) {
          const result: ArtworkProgressResult = cover
            ? (phase === "online_request" || phase === "online_cache_positive" || this.resolver.getSource?.(album.id) === "online" ? "online" : "local")
            : phase === "online_ineligible" ? "ineligible" : "none";
          const onlineComplete = phase === "online_request" || phase === "online_cache_negative"
            || (phase === "online_cache_positive" && !!cover) || phase === "online_ineligible"
            || (!!cover && this.resolver.getSource?.(album.id) === "online");
          this.remember(album, result, onlineComplete);
          if (cover && result === "online") this.onlineFoundIds.add(album.id);
        }
        manualRun?.retryIds.delete(album.id);
        if (cover && !knownBefore) {
          this.foundIds.add(album.id);
          this.latestFoundId = album.id;
          if (phase === "online_request") this.foundOnline(album.title);
        }
        this.publish({
          processed: this.processed.size,
          found: this.foundIds.size,
          onlineFound: this.onlineFoundIds.size,
          failed: this.failedIds.size,
          latestFoundTitle: cover && !knownBefore ? album.title : this.status.latestFoundTitle,
        });
      }
      await this.yieldBetweenItems();
    }
  }
}
