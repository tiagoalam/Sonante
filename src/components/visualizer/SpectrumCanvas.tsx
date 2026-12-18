import React from "react";
import { InstrumentCanvas } from "./InstrumentCanvas";
import type { SpectrumVariant } from "../../utils/instrumentModels";
export type SpectrumStyle = SpectrumVariant;
interface SpectrumCanvasProps { spectrum: number[]; active: boolean; label: string; style: SpectrumStyle; compact?: boolean; fullscreen?: boolean; }
export const SpectrumCanvas: React.FC<SpectrumCanvasProps> = ({ spectrum, active, label, style, compact, fullscreen }) =>
  <InstrumentCanvas levels={{ leftRms: 0, rightRms: 0, leftPeak: 0, rightPeak: 0, spectrum }} active={active}
    mode={`spectrum-${style}`} label={label} compact={compact} fullscreen={fullscreen} />;
