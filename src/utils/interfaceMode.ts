export type InterfaceMode = "desktop" | "appliance";
export const INTERFACE_MODE_KEY = "sonante_interface_mode_v1";

type ModeStorage = Pick<Storage, "getItem" | "setItem">;

const browserStorage = (): ModeStorage | null => {
  try {
    return typeof window === "undefined" ? null : window.localStorage;
  } catch {
    return null;
  }
};

export const isInterfaceMode = (value: unknown): value is InterfaceMode =>
  value === "desktop" || value === "appliance";

export function readInterfaceMode(storage: ModeStorage | null = browserStorage()): InterfaceMode {
  try {
    const value = storage?.getItem(INTERFACE_MODE_KEY);
    return isInterfaceMode(value) ? value : "desktop";
  } catch {
    return "desktop";
  }
}

/** The browser-side value, or null when absent or invalid (never defaults). */
export function readStoredInterfaceMode(storage: ModeStorage | null = browserStorage()): InterfaceMode | null {
  try {
    const value = storage?.getItem(INTERFACE_MODE_KEY);
    return isInterfaceMode(value) ? value : null;
  } catch {
    return null;
  }
}

export interface ResolvedInterfaceMode {
  mode: InterfaceMode;
  /** True when config.json lacks the mode and the old browser value must be written there once. */
  migrate: boolean;
}

/**
 * config.json wins whenever it has a mode. Otherwise the old browser value is
 * used and, for a finished profile, written to config.json once. During first
 * run it only suggests the wizard's initial choice. `legacy` is read once at
 * start-up and never again after config.json holds the mode.
 */
export function resolveInterfaceMode(
  config: { first_run: boolean; interface_mode?: string | null } | null,
  legacy: InterfaceMode | null,
): ResolvedInterfaceMode {
  if (!config) return { mode: "desktop", migrate: false };
  if (isInterfaceMode(config.interface_mode)) return { mode: config.interface_mode, migrate: false };
  if (!legacy) return { mode: "desktop", migrate: false };
  return { mode: legacy, migrate: !config.first_run };
}

export function saveInterfaceMode(
  mode: InterfaceMode,
  storage: ModeStorage | null = browserStorage(),
): void {
  if (!isInterfaceMode(mode)) return;
  try {
    storage?.setItem(INTERFACE_MODE_KEY, mode);
  } catch {
    // The current session can still switch modes if storage is unavailable.
  }
}
