import type { RemoteCommand } from "./remoteApi.ts";

export type OutputMode = "shared" | "equalizer" | "direct";
export type OutputDevice = { key: string; name: string };
export type OutputState = {
  revision: string; mode: OutputMode | null; device: OutputDevice | null; devices: OutputDevice[];
  playing: boolean; confirmPending: boolean; bypassDb: number | null; refusal: string | null;
  phase: "idle" | "switching" | "done" | "failed"; reason: OutputReason | null;
};
export const outputReasons = ["device_busy", "device_unavailable", "busy", "equalizer", "revoked", "failed"] as const;
export type OutputReason = typeof outputReasons[number];
export type OutputTarget = "direct" | "shared" | "equalizer" | "confirm_direct";
/** The warning the PC shows before this change, when it shows one. */
export type OutputWarning = "direct" | "direct_resume" | "bypass" | null;
export type OutputChoice = { target: OutputTarget; device: OutputDevice | null; warning: OutputWarning; revision: string };

const KEY = /^[a-f0-9]{64}$/u;
const device = (value: unknown): OutputDevice | null => {
  const item = value as OutputDevice | null;
  return item && typeof item.key === "string" && KEY.test(item.key) && typeof item.name === "string" && item.name.length <= 240
    ? { key: item.key, name: item.name } : null;
};

export function parseOutput(raw: unknown): OutputState | null {
  const value = raw as Record<string, unknown> | null;
  if (!value || typeof value.revision !== "string" || !KEY.test(value.revision) || !Array.isArray(value.devices)) return null;
  const mode = ["shared", "equalizer", "direct"].includes(value.mode as string) ? value.mode as OutputMode : null;
  const phase = ["idle", "switching", "done", "failed"].includes(value.phase as string) ? value.phase as OutputState["phase"] : "idle";
  return {
    revision: value.revision, mode, phase,
    device: device(value.device),
    devices: value.devices.slice(0, 32).map(device).filter((item): item is OutputDevice => item !== null),
    playing: value.playing === true,
    confirmPending: value.confirmPending === true,
    bypassDb: typeof value.bypassDb === "number" && Number.isFinite(value.bypassDb) ? value.bypassDb : null,
    refusal: typeof value.refusal === "string" ? value.refusal : null,
    reason: phase === "failed" ? (outputReasons.find((item) => item === value.reason) ?? "failed") : null,
  };
}

/** The changes offered now. Direct always carries the warning of the PC. */
export function outputChoices(state: OutputState): OutputChoice[] {
  if (state.refusal !== null || state.phase === "switching") return [];
  const choices: OutputChoice[] = [];
  const add = (target: OutputTarget, chosen: OutputDevice | null, warning: OutputWarning) =>
    choices.push({ target, device: chosen, warning, revision: state.revision });
  if (state.confirmPending) add("confirm_direct", state.device, "direct");
  if (state.mode === null) return choices;
  if (state.mode !== "shared") add("shared", null, state.mode === "equalizer" ? "bypass" : null);
  if (state.mode !== "equalizer") add("equalizer", null, null);
  for (const item of state.devices) {
    if (state.mode === "direct" && state.device?.key === item.key) continue;
    add("direct", item, state.playing ? "direct_resume" : "direct");
  }
  return choices;
}

/** The command of an accepted choice; it carries the state the person saw. */
export function outputCommand(choice: OutputChoice): RemoteCommand {
  return { action: "output", target: choice.target, revision: choice.revision,
    device: choice.target === "direct" ? choice.device?.key ?? null : null };
}
