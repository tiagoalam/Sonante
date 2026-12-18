import { SPECTRUM_MODELS, VU_MODELS } from "./instrumentModels.ts";
import type { OutputObservation } from "../types/audio";
import type { SourceAudioFacts } from "../types/sourceAudio";
import { parseReportedMpdFormat } from "./signalPath.ts";
import { sourceAudioBadge } from "./sourceAudio.ts";

export type AppliancePlayerView = "cover" | "vu" | "spectrum" | "technical" | "lyrics";
export const APPLIANCE_PLAYER_VIEW_KEY = "sonante.appliance.immersive-view";

type ViewStorage = Pick<Storage, "getItem" | "setItem">;

function browserViewStorage(): ViewStorage | null {
  try { return typeof window === "undefined" ? null : window.localStorage; }
  catch { return null; }
}

export function readAppliancePlayerView(storage: ViewStorage | null = browserViewStorage()): AppliancePlayerView {
  try {
    const value = storage?.getItem(APPLIANCE_PLAYER_VIEW_KEY);
    return value === "vu" || value === "spectrum" || value === "technical" || value === "lyrics" ? value : "cover";
  } catch { return "cover"; }
}

export function saveAppliancePlayerView(view: AppliancePlayerView, storage: ViewStorage | null = browserViewStorage()): void {
  try { storage?.setItem(APPLIANCE_PLAYER_VIEW_KEY, view); }
  catch { /* The current session selection remains usable without storage. */ }
}

export const APPLIANCE_INSTRUMENT_MODELS = {
  vu: VU_MODELS,
  spectrum: SPECTRUM_MODELS,
} as const;
type InstrumentView = keyof typeof APPLIANCE_INSTRUMENT_MODELS;
export type ApplianceInstrumentModel<V extends InstrumentView> = keyof typeof APPLIANCE_INSTRUMENT_MODELS[V] & string;

const instrumentDefaults = { vu: "vu-amber", spectrum: "spectrum-neon" } as const;
export const applianceInstrumentKey = (view: InstrumentView) => `sonante.appliance.instrument.${view}.v1`;

export function applianceInstrumentModel<V extends InstrumentView>(view: V, value: unknown): ApplianceInstrumentModel<V> {
  return (typeof value === "string" && Object.prototype.hasOwnProperty.call(APPLIANCE_INSTRUMENT_MODELS[view], value)
    ? value : instrumentDefaults[view]) as ApplianceInstrumentModel<V>;
}

export function readApplianceInstrument<V extends InstrumentView>(view: V, storage: ViewStorage | null = browserViewStorage()) {
  try { return applianceInstrumentModel(view, storage?.getItem(applianceInstrumentKey(view))); }
  catch { return applianceInstrumentModel(view, null); }
}

export function saveApplianceInstrument<V extends InstrumentView>(view: V, value: unknown, storage: ViewStorage | null = browserViewStorage()) {
  const model = applianceInstrumentModel(view, value);
  try { storage?.setItem(applianceInstrumentKey(view), model); }
  catch { /* The active selection remains available for this session. */ }
  return model;
}

export function applianceAnalyzerDemand(view: AppliancePlayerView, hasTrack: boolean, playbackState: string): boolean {
  return hasTrack && playbackState === "play" && (view === "vu" || view === "spectrum");
}

export interface ApplianceChannelLabels {
  mono: string;
  stereo: string;
  channels: (count: number) => string;
}

export interface ApplianceFormatLabels extends ApplianceChannelLabels {
  pcm: string;
  pcmFloat: string;
  dsd: string;
}

export interface ApplianceFormatPresentation {
  primary: string;
  secondary: string;
}

const number = (value: number, locale: string, maximumFractionDigits = 3) =>
  new Intl.NumberFormat(locale, { maximumFractionDigits, useGrouping: false }).format(value);

const channelName = (count: number, labels: ApplianceChannelLabels) => count === 1 ? labels.mono
  : count === 2 ? labels.stereo : labels.channels(count);

/** MPD's decoded stream format is not source metadata or proof of DAC output. */
export function formatApplianceMpdAudio(value: string, locale: string, labels: ApplianceFormatLabels): ApplianceFormatPresentation | null {
  const format = parseReportedMpdFormat(value);
  if (format.kind === "pcm") return {
    primary: `${number(format.rateKhz, locale)} kHz / ${format.bits} bit`,
    secondary: `${labels.pcm} · ${channelName(format.channels, labels)}`,
  };
  if (format.kind === "pcm_float") return {
    primary: `${number(format.rateKhz, locale)} kHz`,
    secondary: `${labels.pcmFloat} · ${channelName(format.channels, labels)}`,
  };
  if (format.kind === "dsd") return {
    primary: `${labels.dsd}${format.level ?? ""} · ${number(format.rateMhz, locale, 4)} MHz`,
    secondary: `${labels.dsd} · ${channelName(format.channels, labels)}`,
  };
  return null;
}

/** Source facts are displayed only when the existing bounded reader recognized them. */
export function formatApplianceSourceAudio(info: SourceAudioFacts, locale: string): string | null {
  const badge = sourceAudioBadge(info);
  if (!badge) return null;
  if (badge.family === "dsd") {
    const rate = badge.rate === null ? null : `${number(badge.rate / 1_000_000, locale, 4)} MHz`;
    return [badge.label, rate].filter(Boolean).join(" · ");
  }
  const details: string[] = [];
  if (badge.rate !== null) details.push(`${number(badge.rate / 1000, locale)} kHz`);
  if (info.sample_type === "integer" && badge.depth !== null) details.push(`${badge.depth} bit`);
  return [badge.label, details.length ? details.join(" / ") : null].filter(Boolean).join(" · ");
}

/** An ALSA observation is separate from MPD's decoded format and from the DAC's own report. */
export function formatApplianceObservedOutput(
  output: Extract<OutputObservation, { state: "observed" }>,
  transport: "native_dsd" | "dop" | undefined,
  locale: string,
  labels: ApplianceChannelLabels & { nativeDsd: string; dop: string },
): ApplianceFormatPresentation {
  const transportLabel = transport === "native_dsd" ? labels.nativeDsd : transport === "dop" ? labels.dop : null;
  return {
    primary: [transportLabel, output.format].filter(Boolean).join(" · "),
    secondary: `${number(output.rate / 1000, locale)} kHz · ${channelName(output.channels, labels)}`,
  };
}
