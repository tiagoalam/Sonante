import type { AudioLevelFrame } from "../types/audio";
export const INSTRUMENT_BANDS = 48;
export const ANALYZER_FRAME_TIMEOUT_MS = 150;

export function isFreshAnalyzerFrame(frame: AudioLevelFrame, now = Date.now()): boolean {
  const readAt = frame.pcmReadAtMs;
  return readAt === undefined || (readAt <= now && now - readAt < ANALYZER_FRAME_TIMEOUT_MS);
}
export const unitLevel = (v: number) => Number.isFinite(v) ? Math.max(0, Math.min(1, v)) : 0;
export const levelDbfs = (v: number) => v > 0 && Number.isFinite(v) ? Math.max(-90, Math.min(0, 20 * Math.log10(v))) : -90;
export const meterPosition = (v: number, floor = -48) => Math.max(0, Math.min(1, (levelDbfs(v) - floor) / -floor));
/** 0 VU on the needle meters, as the RMS this app measures (a full-scale sine reads -3 dBFS). */
export const VU_REFERENCE_DBFS = -14;
export const VU_TOP = 3;
/** Marks of a classic VU face; the deflection is proportional to the voltage. */
export const VU_MARKS = [-20, -10, -7, -5, -3, -2, -1, 0, 1, 2, 3];
export const vuMarkPosition = (vu: number) => 10 ** ((vu - VU_TOP) / 20);
const VU_FULL_SCALE = 10 ** ((VU_REFERENCE_DBFS + VU_TOP) / 20);
export const vuPosition = (rms: number) => rms > 0 && Number.isFinite(rms) ? Math.min(1, rms / VU_FULL_SCALE) : 0;
export interface InstrumentFrame {
  rms: number[];
  /** RMS followed with the inertia of a VU needle. */
  needle: number[];
  peak: number[];
  spectrum: number[];
  spectrumPeaks: number[];
}
const empty = (): InstrumentFrame => ({ rms: [0, 0], needle: [0, 0], peak: [0, 0], spectrum: Array(INSTRUMENT_BANDS).fill(0), spectrumPeaks: Array(INSTRUMENT_BANDS).fill(0) });

// Classic VU movement: 99% of a steady tone in 300 ms, the same up and down, with
// about 1% of overshoot. The stop keeps a loud passage from winding the needle up.
const NEEDLE_RATE = 13.5 / 1000, NEEDLE_DAMPING = .813, NEEDLE_STEP_MS = 4;
const NEEDLE_STOP = VU_FULL_SCALE * 1.03;

// One latest target and one time-based motion model for the complete instrument.
// This affects drawing only. The wait for the sound happens before, in the backend.
export class InstrumentMotion {
  readonly frame = empty();
  private target = empty();
  private holds = Array(INSTRUMENT_BANDS).fill(0);
  private meterHolds = [0, 0];
  private needleSpeed = [0, 0];
  private moveNeedle(channel: number, dt: number, snap: boolean): boolean {
    const target = Math.min(NEEDLE_STOP, this.target.rms[channel]);
    let position = this.frame.needle[channel], speed = this.needleSpeed[channel];
    for (let left = snap ? 0 : dt; left > 0; left -= NEEDLE_STEP_MS) {
      const step = Math.min(left, NEEDLE_STEP_MS);
      speed += (NEEDLE_RATE * NEEDLE_RATE * (target - position) - 2 * NEEDLE_DAMPING * NEEDLE_RATE * speed) * step;
      position += speed * step;
      if (position <= 0 || position >= NEEDLE_STOP) { position = Math.max(0, Math.min(NEEDLE_STOP, position)); speed = 0; }
    }
    if (snap || (Math.abs(target - position) < .0005 && Math.abs(speed) < .00001)) { position = target; speed = 0; }
    this.frame.needle[channel] = position; this.needleSpeed[channel] = speed;
    return position !== target;
  }
  setTarget(levels: AudioLevelFrame, active: boolean) {
    if (!active) { this.meterHolds.fill(0); this.holds.fill(0); }
    this.target.rms[0] = active ? unitLevel(levels.leftRms) : 0;
    this.target.rms[1] = active ? unitLevel(levels.rightRms) : 0;
    this.target.peak[0] = active ? Math.max(this.target.rms[0], unitLevel(levels.leftPeak)) : 0;
    this.target.peak[1] = active ? Math.max(this.target.rms[1], unitLevel(levels.rightPeak)) : 0;
    for (let i = 0; i < INSTRUMENT_BANDS; i++) this.target.spectrum[i] = active ? unitLevel(levels.spectrum[i] ?? 0) : 0;
  }
  step(milliseconds: number, snap = false): boolean {
    const dt = Number.isFinite(milliseconds) ? Math.max(0, Math.min(250, milliseconds)) : 16.67;
    // Fast attack removes the previous stacked visual delays. Release is intentionally slower.
    const smooth = (current: number, target: number) => {
      const value = snap ? target : current + (target - current) * (1 - Math.exp(-dt / (target > current ? 10 : 135)));
      return Math.abs(target - value) < .0005 ? target : value;
    };
    let moving = false;
    for (let i = 0; i < 2; i++) {
      this.frame.rms[i] = smooth(this.frame.rms[i], this.target.rms[i]);
      moving = this.moveNeedle(i, dt, snap) || moving;
      if (snap) {
        this.frame.peak[i] = this.target.peak[i]; this.meterHolds[i] = 0;
      } else if (this.target.peak[i] >= this.frame.peak[i]) {
        this.frame.peak[i] = this.target.peak[i]; this.meterHolds[i] = this.target.peak[i] > 0 ? 760 : 0;
      } else {
        const held = Math.min(dt, this.meterHolds[i]);
        this.meterHolds[i] = Math.max(0, this.meterHolds[i] - dt);
        this.frame.peak[i] = Math.max(this.target.peak[i], this.frame.peak[i] - (dt - held) * .0018);
      }
      moving ||= this.frame.rms[i] !== this.target.rms[i] || this.frame.peak[i] !== this.target.peak[i] || this.meterHolds[i] > 0;
    }
    for (let i = 0; i < INSTRUMENT_BANDS; i++) {
      const target = this.target.spectrum[i];
      this.frame.spectrum[i] = smooth(this.frame.spectrum[i], target);
      if (snap || target >= this.frame.spectrumPeaks[i]) {
        this.frame.spectrumPeaks[i] = target; this.holds[i] = snap ? 0 : 360;
      } else {
        this.holds[i] = Math.max(0, this.holds[i] - dt);
        if (this.holds[i] === 0) this.frame.spectrumPeaks[i] = Math.max(target, this.frame.spectrumPeaks[i] - dt * .00135);
      }
      moving ||= this.frame.spectrum[i] !== target || this.frame.spectrumPeaks[i] > target + .0005;
    }
    return moving;
  }
}
