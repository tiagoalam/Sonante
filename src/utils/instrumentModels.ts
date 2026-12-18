export const VU_MODELS = {
  "vu-amber": "amber",
  "vu-blue": "blue",
  "vu-radial": "radial",
  "vu-studio-silver": "studio-silver",
  "vu-broadcast-green": "broadcast-green",
} as const;

export type VuModel = keyof typeof VU_MODELS;
export type VuVariant = typeof VU_MODELS[VuModel];
export const VU_MODEL_IDS = Object.keys(VU_MODELS) as VuModel[];

export const SPECTRUM_MODELS = {
  "spectrum-neon": "neon",
  "spectrum-segmented": "segmented",
  "spectrum-contour": "contour",
  "spectrum-orbit": "orbit",
} as const;
export type SpectrumModel = keyof typeof SPECTRUM_MODELS;
export type SpectrumVariant = typeof SPECTRUM_MODELS[SpectrumModel];
export const SPECTRUM_MODEL_IDS = Object.keys(SPECTRUM_MODELS) as SpectrumModel[];
