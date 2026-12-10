export const APPLIANCE_QUEUE_OPEN_KEY = "sonante.appliance.queue-open.v1";

type QueuePreferenceStorage = Pick<Storage, "getItem" | "setItem">;

function browserStorage(): QueuePreferenceStorage | null {
  try {
    return typeof window === "undefined" ? null : window.localStorage;
  } catch {
    return null;
  }
}

export function readApplianceQueueOpen(storage: QueuePreferenceStorage | null = browserStorage()): boolean {
  try { return storage?.getItem(APPLIANCE_QUEUE_OPEN_KEY) === "true"; }
  catch { return false; }
}

export function saveApplianceQueueOpen(open: boolean, storage: QueuePreferenceStorage | null = browserStorage()): void {
  try { storage?.setItem(APPLIANCE_QUEUE_OPEN_KEY, String(open)); }
  catch { /* A storage failure must not prevent access to the queue in this session. */ }
}

export function queuePresentationTargets(
  interfaceMode: "desktop" | "appliance",
  page: string,
  nowPlayingEmbedded: boolean,
  open: boolean,
): { integrated: boolean; drawer: boolean } {
  return {
    integrated: open && interfaceMode === "appliance" && page === "player",
    drawer: open && (interfaceMode === "appliance" ? page !== "player" : !nowPlayingEmbedded),
  };
}
