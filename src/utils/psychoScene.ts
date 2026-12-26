export const PSYCHO_SCENES = ["kaleidoscope", "tunnel", "oil", "mandala"] as const;
export type PsychoScene = typeof PSYCHO_SCENES[number];
export type PsychoQuality = "auto" | "economy";
export interface PsychoPreferences { scene: PsychoScene; quality: PsychoQuality; intensity: number; }
// Same key as the first three scenes: old choices and old backups stay readable.
export const PSYCHO_PREFERENCES_KEY = "sonante.nowPlaying.psycho.v2";
export const PSYCHO_INTENSITY = { min: .2, max: 1.5, step: .05, normal: 1 } as const;
const REPLACED = new Map<unknown, PsychoScene>([["aurora", "oil"], ["cosmos", "tunnel"]]);
export const psychoSceneName = (value: unknown): PsychoScene =>
  PSYCHO_SCENES.find(scene => scene === value) ?? REPLACED.get(value) ?? "kaleidoscope";
export const psychoIntensity = (value: unknown): number => typeof value === "number" && Number.isFinite(value)
  ? Math.max(PSYCHO_INTENSITY.min, Math.min(PSYCHO_INTENSITY.max, value)) : PSYCHO_INTENSITY.normal;
export function parsePsychoPreferences(value: string | null): PsychoPreferences {
  try {
    const data: unknown = value ? JSON.parse(value) : null;
    if (data && typeof data === "object") {
      const p = data as Partial<PsychoPreferences>;
      return { scene: psychoSceneName(p.scene), quality: p.quality === "economy" ? "economy" : "auto", intensity: psychoIntensity(p.intensity) };
    }
  } catch { /* A visual preference never blocks playback. */ }
  return { scene: "kaleidoscope", quality: "auto", intensity: PSYCHO_INTENSITY.normal };
}
export function readPsychoPreferences(): PsychoPreferences {
  try { return parsePsychoPreferences(window.localStorage.getItem(PSYCHO_PREFERENCES_KEY)); }
  catch { return parsePsychoPreferences(null); }
}
export function savePsychoPreferences(value: PsychoPreferences): void {
  try { window.localStorage.setItem(PSYCHO_PREFERENCES_KEY, JSON.stringify(value)); }
  catch { /* The preference remains available in this session. */ }
}

const WIDTHS = [160, 192, 240, 288, 336, 384, 448, 512];
export const PSYCHO_MAX_WIDTH = WIDTHS[WIDTHS.length - 1];

/** The picture is computed small and stretched, always with the proportions of the stage. */
export function psychoPictureSize(width: number, height: number, base: number) {
  const w = Number.isFinite(width) ? Math.max(1, width) : 1, h = Number.isFinite(height) ? Math.max(1, height) : 1;
  // A tall stage keeps the same number of points as a wide one.
  const scale = Math.min(1, base / w, Math.sqrt(base * base * .75 / (w * h)));
  return { width: Math.max(2, Math.round(w * scale)), height: Math.max(2, Math.round(h * scale)) };
}

/** Finds how many points fit in the time available; drops fast, grows slowly. */
export class PsychoQualityControl {
  private step: number;
  private cost = 0;
  private samples = 0;
  private late = 0;
  private economy: boolean;
  private slowScreen = false;
  constructor(quality: PsychoQuality = "auto") {
    this.economy = quality === "economy";
    this.step = this.economy ? 2 : 4;
  }
  /** Without a worker the pictures share the interface's thread: small and few. */
  confine() { if (!this.economy || this.step > 1) { this.economy = true; this.step = 1; this.samples = 0; } }
  get base() { return WIDTHS[this.step]; }
  get interval() {
    if (this.economy) return 1000 / 20;
    return this.slowScreen || (this.step === 0 && this.cost > 26) ? 1000 / 15 : 1000 / 30;
  }
  /** `renderMs` is the time spent computing; `gap` the time between two pictures on the screen. */
  observe(renderMs: number, gap: number): boolean {
    const cost = Number.isFinite(renderMs) ? Math.max(0, Math.min(200, renderMs)) : 200;
    this.samples++;
    this.cost = this.samples === 1 ? cost : this.cost + (cost - this.cost) * .15;
    this.late = gap > this.interval * 2 + 15 ? this.late + 1 : Math.max(0, this.late - .25);
    if (this.late >= 15) { this.slowScreen = true; this.late = 0; }
    // Up to half of one core: the player, the engine and the equalizer come first.
    if (this.samples >= 10 && this.cost > 17 && this.step > 0) return this.move(-1);
    const limit = this.economy ? 2 : WIDTHS.length - 1;
    if (this.samples >= 90 && this.step < limit && this.cost * (WIDTHS[this.step + 1] / this.base) ** 2 < 12) return this.move(1);
    return false;
  }
  private move(direction: -1 | 1): boolean {
    const before = this.base;
    this.step += direction; this.cost *= (this.base / before) ** 2; this.samples = 1;
    return true;
  }
}
