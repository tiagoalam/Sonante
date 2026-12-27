import type { InterfaceMode } from "./interfaceMode";

export const KEEP_SCREEN_ON_KEY = "sonante.keepScreenOn";
export const KEEP_SCREEN_ON_EVENT = "sonante:keep-screen-on";

type Store = Pick<Storage, "getItem" | "setItem">;

function browserStore(): Store | null {
  try { return typeof window === "undefined" ? null : window.localStorage; }
  catch { return null; }
}

/** Until the listener chooses, the Appliance keeps its screen on and the Desktop does not. */
export function readKeepScreenOn(mode: InterfaceMode, store: Store | null = browserStore()): boolean {
  try {
    const value = store?.getItem(KEEP_SCREEN_ON_KEY);
    if (value === "true" || value === "false") return value === "true";
  } catch { /* the default of the interface mode */ }
  return mode === "appliance";
}

export function writeKeepScreenOn(enabled: boolean, store: Store | null = browserStore()): void {
  try { store?.setItem(KEEP_SCREEN_ON_KEY, String(enabled)); } catch { return; }
  if (typeof window !== "undefined") window.dispatchEvent?.(new Event(KEEP_SCREEN_ON_EVENT));
}

/** Tells the player what to do now and whenever the choice changes. */
export function publishKeepScreenOn(
  mode: InterfaceMode,
  send: (enabled: boolean) => Promise<unknown>,
  target: Pick<Window, "addEventListener" | "removeEventListener" | "localStorage">,
): () => void {
  const publish = () => {
    let store: Store | null = null;
    try { store = target.localStorage; } catch { /* the default of the interface mode */ }
    void send(readKeepScreenOn(mode, store)).catch(() => { /* Only Linux has this; the screen then follows the system. */ });
  };
  publish();
  target.addEventListener(KEEP_SCREEN_ON_EVENT, publish);
  return () => target.removeEventListener(KEEP_SCREEN_ON_EVENT, publish);
}
