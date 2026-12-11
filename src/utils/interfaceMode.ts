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
