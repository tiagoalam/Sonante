// A cover or a list that the network kept away is asked for again a few times while it is on
// screen, and then no more. What does not exist or was refused is not asked for again.
// The phone page uses this too: nothing here depends on React or on Tauri.
export const CONNECTION_RETRY_DELAYS: readonly number[] = [2_000, 5_000, 10_000, 30_000];

const text = (error: unknown): string => typeof error === "string" ? error
  : error instanceof Error ? error.message : "";

/** Codes end in `_OFFLINE`. Plex lists still answer in words, pinned by a test in `plex.rs`. */
export function isConnectionFailure(error: unknown): boolean {
  const value = text(error);
  return /^[A-Z0-9_]+_OFFLINE$/.test(value) || value === "HOME_DEADLINE" || value === "PLEX_DISCOVER_UNAVAILABLE"
    || value.startsWith("Tempo limite ao ") || value.endsWith("por erro de conexão.");
}

type Watch = (seen: (visible: boolean) => void) => () => void;

/** Tells when the element enters and leaves the screen. Without the means to know, it is there. */
export const watchOnScreen = (node: Element | null, rootMargin: string): Watch => seen => {
  if (!node || typeof IntersectionObserver === "undefined") return () => {};
  const observer = new IntersectionObserver(entries => {
    if (entries.length) seen(entries[entries.length - 1].isIntersecting);
  }, { rootMargin });
  observer.observe(node);
  return () => observer.disconnect();
};

export class ConnectionRetry {
  private readonly again: () => void;
  private readonly watch: Watch | undefined;
  private readonly connectionFailed: (error: unknown) => boolean;
  private attempts = 0;
  private timer: ReturnType<typeof setTimeout> | null = null;
  private visible = true;
  private due = false;
  private unwatch: (() => void) | null = null;

  constructor(again: () => void, watch?: Watch, connectionFailed = isConnectionFailure) {
    this.again = again;
    this.watch = watch;
    this.connectionFailed = connectionFailed;
  }

  /** Whether it will be asked for again. */
  failed(error: unknown): boolean {
    if (this.timer !== null || this.due) return true;
    if (!this.connectionFailed(error) || this.attempts >= CONNECTION_RETRY_DELAYS.length) { this.stop(); return false; }
    if (!this.unwatch && this.watch) this.unwatch = this.watch(visible => {
      this.visible = visible;
      if (visible && this.due) this.ask();
    });
    this.timer = setTimeout(() => {
      this.timer = null;
      if (this.visible) this.ask(); else this.due = true;
    }, CONNECTION_RETRY_DELAYS[this.attempts++]);
    return true;
  }

  stop(): void {
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = null;
    this.due = false;
    this.unwatch?.();
    this.unwatch = null;
    this.visible = true;
  }

  private ask(): void {
    this.due = false;
    this.again();
  }
}
