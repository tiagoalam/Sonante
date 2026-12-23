import type { Headphone, HeadphoneGraphData, HeadphoneMeasurement, HeadphoneTaste, HeadphoneTune, TuneSettings } from "../types/headphones";

export const TASTE_LIMITS = {
  bass_db: { min: -6, max: 8, step: 0.5 },
  treble_db: { min: -6, max: 6, step: 0.5 },
  tilt_db: { min: -1, max: 1, step: 0.1 },
} as const;

export const TASTE_STARTS: { id: string; taste: HeadphoneTaste }[] = [
  { id: "neutral", taste: { bass_db: 0, treble_db: 0, tilt_db: 0 } },
  { id: "warm", taste: { bass_db: 2, treble_db: -2, tilt_db: -0.3 } },
  { id: "body", taste: { bass_db: 5, treble_db: 0, tilt_db: 0 } },
  { id: "voice", taste: { bass_db: -1.5, treble_db: 1, tilt_db: 0.1 } },
  { id: "night", taste: { bass_db: 3, treble_db: -3, tilt_db: -0.2 } },
];

/** Everyone whose measurements are in the embedded index, as credited on screen. */
export const MEASUREMENT_AUTHORS = [
  "oratory1990", "Kuulokenurkka", "Super Review", "HypetheSonics", "freeryder05", "Harpo", "kr0mka", "Fahryst",
  "RikudouGoku", "Hi End Portable", "Bakkwatan", "Auriculares Argentina", "ToneDeafMonk", "Ted's Squig Hoard",
  "Regan Cipher", "Kazi", "Jaytiss", "DHRME", "Filk", "Rtings", "Innerfidelity", "Headphone.com Legacy",
];

export const sameTaste = (a: HeadphoneTaste, b: HeadphoneTaste) =>
  Math.abs(a.bass_db - b.bass_db) < 0.01 && Math.abs(a.treble_db - b.treble_db) < 0.01 && Math.abs(a.tilt_db - b.tilt_db) < 0.01;

export const sameTuneSettings = (a: TuneSettings | null, b: TuneSettings | null) =>
  a === b || (!!a && !!b && a.measurement === b.measurement && a.target === b.target && a.strength === b.strength && sameTaste(a.taste, b.taste));

/** Same prefix as `safety.rs`: the engine tells a headphone adjustment from a manual preset by it. */
export const HEADPHONE_PRESET_PREFIX = "hp-";

/** Another measurement keeps the target only when it is compatible with it. */
export function withMeasurement(settings: TuneSettings, measurement: HeadphoneMeasurement): TuneSettings {
  const target = settings.target && measurement.targets.includes(settings.target) ? settings.target : measurement.targets[0] ?? null;
  return { ...settings, measurement: measurement.id, target };
}

export const findTune = (headphones: Headphone[], ref: { headphone: string; tune: string } | null): { headphone: Headphone; tune: HeadphoneTune } | null => {
  const headphone = ref && headphones.find(h => h.id === ref.headphone);
  const tune = headphone && headphone.tunes.find(item => item.id === ref.tune);
  return headphone && tune ? { headphone, tune } : null;
};

/** Published names minus what only describes AutoEq's internal files. */
export const targetLabel = (label: string) => label.replace(/ without bass$/, "");

export function freeName(name: string, taken: string[], max = 80): string {
  const used = new Set(taken.map(item => item.toLowerCase()));
  if (!used.has(name.toLowerCase())) return name;
  for (let index = 2; ; index++) {
    const suffix = ` ${index}`;
    const next = name.slice(0, max - suffix.length) + suffix;
    if (!used.has(next.toLowerCase())) return next;
  }
}

/**
 * Runs one call at a time and keeps only the newest request that arrives meanwhile,
 * so a moving control never piles up work.
 */
export function latestOnly<T>(run: (value: T) => Promise<void>) {
  let waiting: { value: T } | null = null;
  let active: Promise<void> | null = null;
  const loop = async () => {
    while (waiting) {
      const { value } = waiting;
      waiting = null;
      await run(value).catch(() => undefined);
    }
    active = null;
  };
  return (value: T): Promise<void> => {
    waiting = { value };
    active ??= loop();
    return active;
  };
}

/** The same, with an independent line for each key. */
export function latestOnlyBy<T>(run: (key: string, value: T) => Promise<void>) {
  const lines = new Map<string, (value: T) => Promise<void>>();
  return (key: string, value: T): Promise<void> => {
    if (!lines.has(key)) lines.set(key, latestOnly(item => run(key, item)));
    return lines.get(key)!(value);
  };
}

export const GRAPH_RANGE_DB = 12;

/** Closed area between two curves, for the disagreement band. */
export function bandPath(low: number[], high: number[], x: (index: number) => number, y: (db: number) => number): string {
  const line = (values: number[], indexes: number[]) => indexes.map(i => `${x(i).toFixed(1)},${y(values[i]).toFixed(1)}`).join(" L");
  const forward = low.map((_, i) => i);
  return `M${line(high, forward)} L${line(low, [...forward].reverse())} Z`;
}

/** Largest distance from the target between 100 Hz and 10 kHz, before and with the adjustment. */
export function graphSummary(data: HeadphoneGraphData): { before: number | null; after: number } {
  const peak = (values: number[]) => values.reduce((most, value, i) => data.hz[i] >= 100 && data.hz[i] <= 10_000 ? Math.max(most, Math.abs(value)) : most, 0);
  return { before: data.without ? peak(data.without) : null, after: peak(data.with) };
}

/** Rounds of 6 that make a preference clear. By chance alone, 5 or 6 happen about once in 5 tests. */
export const CLEAR_PREFERENCE = 5;

/** The curve of the other side on the scale of the open adjustment. `other` null means no EQ. */
export function otherCurve(open: HeadphoneGraphData | null, other: HeadphoneGraphData | null | undefined): number[] | null {
  if (!open) return null;
  const base = open.without ?? open.hz.map(() => 0);
  if (other === undefined) return base;
  if (!other || other.hz.length !== open.hz.length) return null;
  return base.map((db, i) => db + other.with[i] - (other.without?.[i] ?? 0));
}
