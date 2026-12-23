import type { EqPreset, Protection } from "./equalizer";

export interface HeadphoneTaste { bass_db: number; treble_db: number; tilt_db: number }
export interface TuneSettings { measurement: string | null; target: string | null; taste: HeadphoneTaste; strength: number }
export interface HeadphoneTune { id: string; name: string; settings: TuneSettings | null; preset: EqPreset; /** dB the level came down because the sound saturated. */ cut_db?: number }
export interface HeadphoneMeasurement { id: string; source: string; rig: string | null; sample: string | null; targets: string[]; saved: boolean }
export type HeadphoneForm = "over-ear" | "in-ear" | "earbud";
export interface Headphone { id: string; name: string; form: HeadphoneForm | null; measurements: HeadphoneMeasurement[]; tunes: HeadphoneTune[] }
export interface TuneRef { headphone: string; tune: string }
export interface HeadphoneListing { revision: string; downloads_allowed: boolean; in_use: TuneRef | null; headphones: Headphone[] }
export interface HeadphoneModel { key: string; name: string; form: HeadphoneForm; measurements: number }
export interface HeadphoneGraphData {
  hz: number[]; without: number[] | null; with: number[]; low: number[] | null; high: number[] | null;
  compared: number; protection: Protection | null; treble_from_hz: number;
}
export type HeadphoneEdit =
  | { action: "allow_downloads" }
  | { action: "add_model"; key: string; tune_name: string }
  | { action: "add_named"; name: string; tune_name: string; document: string | null }
  | { action: "rename_headphone"; headphone: string; name: string }
  | { action: "remove_headphone"; headphone: string }
  | { action: "import_tune"; headphone: string; name: string; document: string }
  | { action: "copy_tune"; headphone: string; tune: string; name: string }
  | { action: "rename_tune"; headphone: string; tune: string; name: string }
  | { action: "remove_tune"; headphone: string; tune: string }
  | { action: "change_tune"; headphone: string; tune: string; settings: TuneSettings }
  | { action: "add_tune"; headphone: string; name: string; settings: TuneSettings }
  | { action: "restore_level"; headphone: string; tune: string }
  | { action: "use"; headphone: string; tune: string }
  | { action: "release" };

export type TrialKind = "compare" | "blind" | "taste";
/** Votes for the open adjustment, the other one and "no difference". Only known at the end. */
export interface TrialOutcome { first: number; second: number; none: number; taste: TuneSettings | null }
export interface TrialView { token: string; kind: TrialKind; round: number; rounds: number; sound: 1 | 2; heard: [boolean, boolean]; outcome: TrialOutcome | null }
export type TrialStep = { action: "hear"; sound: 1 | 2 } | { action: "answer"; choice: 0 | 1 | 2 } | { action: "finish"; why: TrialEnd };
/** Why the screen let a test go; written to the log. */
export type TrialEnd = "button" | "closed" | "engine_stopped" | "engine_dropped";
