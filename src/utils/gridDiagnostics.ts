export type GridDiagnosticMode = "normal" | "placeholders" | "persisted";

export interface GridDiagnosticSnapshot {
  mode: GridDiagnosticMode;
  gridRenderCalls: number;
  scrollEvents: number;
  resizeObserverCallbacks: number;
  measurementFrames: number;
  layoutMeasurements: number;
  gridWindowUpdates: number;
  gridWindowStableFrames: number;
  intersectionCallbacks: number;
  posterMounts: number;
  posterRenderCalls: number;
  posterUnmounts: number;
  mountedPosters: number;
  artworkIpcStarted: number;
  artworkIpcCompleted: number;
  artworkIpcFailed: number;
  artworkIpcPending: number;
  artworkCancels: number;
  heartbeatMaxGapMs: number;
  heartbeatGapsOver1s: number;
  longTaskCount: number;
  longTaskTotalMs: number;
}

const initialSnapshot = (): GridDiagnosticSnapshot => ({
  mode: "normal",
  gridRenderCalls: 0,
  scrollEvents: 0,
  resizeObserverCallbacks: 0,
  measurementFrames: 0,
  layoutMeasurements: 0,
  gridWindowUpdates: 0,
  gridWindowStableFrames: 0,
  intersectionCallbacks: 0,
  posterMounts: 0,
  posterRenderCalls: 0,
  posterUnmounts: 0,
  mountedPosters: 0,
  artworkIpcStarted: 0,
  artworkIpcCompleted: 0,
  artworkIpcFailed: 0,
  artworkIpcPending: 0,
  artworkCancels: 0,
  heartbeatMaxGapMs: 0,
  heartbeatGapsOver1s: 0,
  longTaskCount: 0,
  longTaskTotalMs: 0,
});

let counters = initialSnapshot();
const mountedPosters = new Set<object>();
let heartbeatUsers = 0;
let heartbeatTimer: ReturnType<typeof setInterval> | null = null;
let lastHeartbeat: number | null = null;
let longTaskObserver: PerformanceObserver | null = null;

function add(key: keyof GridDiagnosticSnapshot, amount = 1): void {
  if (!import.meta.env?.DEV) return;
  const current = counters[key];
  if (typeof current === "number") (counters as unknown as Record<string, number>)[key] = Math.max(0, current + amount);
}

export function setGridDiagnosticMode(mode: GridDiagnosticMode): void {
  if (!import.meta.env?.DEV) return;
  counters = { ...initialSnapshot(), mode, mountedPosters: mountedPosters.size };
}

export function recordGridRender(): void { add("gridRenderCalls"); }
export function recordGridScroll(): void { add("scrollEvents"); }
export function recordGridResize(): void { add("resizeObserverCallbacks"); }
export function recordGridMeasurementFrame(): void { add("measurementFrames"); }
export function recordGridLayoutMeasurement(): void { add("layoutMeasurements"); }
export function recordGridWindowUpdate(): void { add("gridWindowUpdates"); }
export function recordGridWindowStable(): void { add("gridWindowStableFrames"); }
export function recordGridIntersection(): void { add("intersectionCallbacks"); }
export function recordArtworkIpcStart(): void { add("artworkIpcStarted"); add("artworkIpcPending"); }
export function recordArtworkIpcEnd(failed: boolean): void {
  add("artworkIpcCompleted");
  if (failed) add("artworkIpcFailed");
  add("artworkIpcPending", -1);
}
export function recordArtworkCancel(): void { add("artworkCancels"); }
export function recordPosterRender(): void { add("posterRenderCalls"); }

export function recordPosterMount(token: object): void {
  if (!import.meta.env?.DEV || mountedPosters.has(token)) return;
  mountedPosters.add(token);
  add("posterMounts");
  counters.mountedPosters = mountedPosters.size;
}

export function recordPosterUnmount(token: object): void {
  if (!import.meta.env?.DEV || !mountedPosters.delete(token)) return;
  add("posterUnmounts");
  counters.mountedPosters = mountedPosters.size;
}

function heartbeat(): void {
  if (!import.meta.env?.DEV || typeof performance === "undefined") return;
  const now = performance.now();
  if (lastHeartbeat !== null) {
    const gap = Math.max(0, Math.round(now - lastHeartbeat - 500));
    counters.heartbeatMaxGapMs = Math.max(counters.heartbeatMaxGapMs, gap);
    if (gap >= 500) add("heartbeatGapsOver1s");
  }
  lastHeartbeat = now;
}

export function startGridDiagnosticHeartbeat(): () => void {
  if (!import.meta.env?.DEV) return () => {};
  heartbeatUsers += 1;
  if (heartbeatUsers === 1) {
    lastHeartbeat = null;
    heartbeatTimer = setInterval(heartbeat, 500);
    try {
      if (typeof PerformanceObserver !== "undefined") {
        longTaskObserver = new PerformanceObserver((entries) => {
          for (const entry of entries.getEntries()) {
            add("longTaskCount");
            add("longTaskTotalMs", Math.round(entry.duration));
          }
        });
        longTaskObserver.observe({ entryTypes: ["longtask"] });
      }
    } catch {
      longTaskObserver?.disconnect();
      longTaskObserver = null;
    }
  }
  let active = true;
  return () => {
    if (!active) return;
    active = false;
    heartbeatUsers = Math.max(0, heartbeatUsers - 1);
    if (heartbeatUsers === 0) {
      if (heartbeatTimer !== null) clearInterval(heartbeatTimer);
      heartbeatTimer = null;
      longTaskObserver?.disconnect();
      longTaskObserver = null;
      lastHeartbeat = null;
    }
  };
}

export function gridDiagnosticSnapshot(): GridDiagnosticSnapshot {
  return { ...counters, mountedPosters: mountedPosters.size };
}

if (typeof window !== "undefined" && import.meta.env?.DEV) {
  Object.defineProperty(window, "__sonanteGridDiagnostics", {
    configurable: true,
    enumerable: false,
    value: gridDiagnosticSnapshot,
  });
}
