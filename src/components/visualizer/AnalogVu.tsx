import React from "react";
import type { AudioLevelFrame } from "../../types/audio";
import { InstrumentCanvas } from "./InstrumentCanvas";
import type { VuVariant } from "../../utils/instrumentModels";
export type AnalogVuVariant = VuVariant;
interface AnalogVuProps {
  levels: AudioLevelFrame; active: boolean; variant: AnalogVuVariant;
  leftLabel: string; rightLabel: string; relativeLabel: string; fullscreen?: boolean; compact?: boolean;
}
export const AnalogVu: React.FC<AnalogVuProps> = ({ levels, active, variant, leftLabel, rightLabel, relativeLabel, fullscreen, compact }) =>
  <InstrumentCanvas levels={levels} active={active} mode={`vu-${variant}`}
    labels={{ left: leftLabel, right: rightLabel, relative: relativeLabel }} label={`${leftLabel} / ${rightLabel} — ${relativeLabel} · RMS dBFS`} fullscreen={fullscreen} compact={compact} />;
