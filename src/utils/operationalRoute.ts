import type { AppConfig, ConfigSaveOperation, ConfigSaveResponse, ConfigSaveWarning } from "../types/config";
import type { AudioDevice } from "../types/audio";
import { confirmDirectVolumeConfig } from "./directVolumeChoice.ts";

// AUDIO-RELIABILITY-04A: the one flow behind every operational route change
// (Preferences cards, Appliance shortcut, Equalizer screen). Consent, the
// transaction gate, the backend Save and the failure classification live here
// once; callers only supply the surrounding UI.

export type RouteSaveOutcome =
  | { status: "cancelled" }                               // consent refused: nothing changed
  | { status: "blocked" }                                 // another operation owns the gate
  | { status: "accepted" }                                // handed to the Save monitor
  | { status: "confirmed"; warning?: ConfigSaveWarning }             // backend confirmed the route
  | { status: "failed"; error: unknown; stage: "prepare" | "save" };

export interface RouteSaveIo {
  askConsent: () => boolean | Promise<boolean>;
  /** Claims the transaction gate; false means a concurrent operation owns it. */
  begin: (restartExpected: boolean) => boolean;
  save: (config: AppConfig) => Promise<ConfigSaveResponse>;
  accepted: (operation: ConfigSaveOperation) => void;
  /** Released unless the Save was handed to the monitor, after `settle` ran. */
  finished: () => void;
  /** True while the gate is held and the backend Save is in flight or settling. */
  onSaving?: (saving: boolean) => void;
}

/** Runs with the gate still held, so the caller can adopt the confirmed route atomically. */
export type RouteSaveSettle = (outcome: RouteSaveOutcome) => void | Promise<void>;

/**
 * Consent is asked first, while the presenting UI is still mounted (a prompt
 * requested after the gate flips the app into its restarting state would never
 * reach the user). Nothing is claimed or sent when consent is refused.
 */
export async function saveRouteWithConsent(
  candidate: AppConfig, restartExpected: boolean, io: RouteSaveIo, settle?: RouteSaveSettle,
): Promise<RouteSaveOutcome> {
  let toSave = candidate;
  try {
    toSave = await confirmDirectVolumeConfig(candidate, io.askConsent);
  } catch (error) {
    const outcome: RouteSaveOutcome = error === "DIRECT_CHOICE_CANCELLED"
      ? { status: "cancelled" } : { status: "failed", error, stage: "prepare" };
    await settle?.(outcome);
    return outcome;
  }
  if (!io.begin(restartExpected)) {
    const outcome: RouteSaveOutcome = { status: "blocked" };
    await settle?.(outcome);
    return outcome;
  }
  io.onSaving?.(true);
  let transferred = false;
  try {
    let outcome: RouteSaveOutcome;
    try {
      const response = await io.save(toSave);
      if (response.status === "accepted") {
        transferred = true;
        io.accepted(response.operation);
        outcome = { status: "accepted" };
      } else {
        outcome = { status: "confirmed", warning: response.warning };
      }
    } catch (error) {
      outcome = error === "DIRECT_CHOICE_CANCELLED" ? { status: "cancelled" } : { status: "failed", error, stage: "save" };
    }
    await settle?.(outcome);
    return outcome;
  } finally {
    io.onSaving?.(false);
    if (!transferred) io.finished();
  }
}

/** User-facing alert for a backend route-Save failure (same wording as the Preferences Save). */
export function routeSaveFailureMessage(diagnostic: string, t: (key: string) => string): string {
  const summary = diagnostic.startsWith("CONFIG_PERSISTENCE_UNCERTAIN:") ? t("settings.configPersistenceUncertain")
    : diagnostic.startsWith("Falha ao persistir configuração:") ? t("settings.configPersistenceError")
      : diagnostic.startsWith("Falha ao iniciar nova saída:") ? t("settings.outputStartError")
        : t("settings.outputConfigChangeError");
  return `${summary}\n\n${t("settings.backendReportedStep")}\n${diagnostic}`;
}

/** A saved endpoint that is not enumerated now (e.g. an unplugged DAC) is never re-proposed. */
export function directEndpointIsPresent(config: AppConfig, devices: readonly AudioDevice[]): boolean {
  return config.alsa_device !== "default" && Boolean(config.alsa_device)
    && devices.some(device => device.id === config.alsa_device);
}

export type DirectSwitchPlan =
  | { kind: "ready"; candidate: AppConfig }
  | { kind: "choose-device" };

/** Direct from the confirmed configuration: only the output fields change. */
export function planDirectSwitch(confirmed: AppConfig, devices: readonly AudioDevice[]): DirectSwitchPlan {
  return directEndpointIsPresent(confirmed, devices)
    ? { kind: "ready", candidate: { ...confirmed, audio_output_type: "alsa" } }
    : { kind: "choose-device" };
}

export interface DirectSwitchIo extends RouteSaveIo {
  getConfig: () => Promise<AppConfig>;
  getDevices: () => Promise<AudioDevice[]>;
  /** Resolves the chosen device id, or null when the user cancels. */
  chooseDevice: (devices: AudioDevice[], current: string) => Promise<string | null>;
  rememberDevice?: (device: AudioDevice) => void;
}

/**
 * Shared -> Direct (or EQ -> Direct) with no Preferences and no Save click:
 * missing endpoint -> choose a present device, then consent, then the single
 * transactional Save, continuing the original intent automatically. Declining
 * either prompt leaves the previous mode untouched.
 */
export async function switchToDirectOperationally(io: DirectSwitchIo, settle?: RouteSaveSettle): Promise<RouteSaveOutcome> {
  let confirmed: AppConfig;
  let devices: AudioDevice[];
  try {
    [confirmed, devices] = await Promise.all([io.getConfig(), io.getDevices()]);
  } catch (error) {
    const outcome: RouteSaveOutcome = { status: "failed", error, stage: "prepare" };
    await settle?.(outcome);
    return outcome;
  }
  const plan = planDirectSwitch(confirmed, devices);
  let candidate: AppConfig;
  if (plan.kind === "ready") {
    candidate = plan.candidate;
  } else {
    const id = await io.chooseDevice(devices, confirmed.alsa_device);
    const chosen = id === null ? undefined : devices.find(device => device.id === id);
    if (!chosen) {
      const outcome: RouteSaveOutcome = { status: "cancelled" };
      await settle?.(outcome);
      return outcome;
    }
    io.rememberDevice?.(chosen);
    candidate = { ...confirmed, audio_output_type: "alsa", alsa_device: chosen.id };
  }
  return saveRouteWithConsent(candidate, true, io, settle);
}
