const STORAGE_KEY = "sonante.audioDeviceNames.v1";
const MAX_REMEMBERED_DEVICES = 16;
const MAX_DEVICE_ID_LENGTH = 256;
const MAX_DEVICE_NAME_LENGTH = 160;

type NameStorage = Pick<Storage, "getItem" | "setItem">;

function availableStorage(): NameStorage | null {
  try {
    return typeof window === "undefined" ? null : window.localStorage;
  } catch {
    return null;
  }
}

function validPair(id: unknown, name: unknown): id is string {
  return typeof id === "string" && id.trim().length > 0 && id.length <= MAX_DEVICE_ID_LENGTH
    && typeof name === "string" && name.trim().length > 0 && name.length <= MAX_DEVICE_NAME_LENGTH;
}

export function rememberAudioDeviceName(id: string, name: string, storage = availableStorage()): void {
  const cleanId = id.trim();
  const cleanName = name.trim();
  if (!storage || !validPair(cleanId, cleanName)) return;
  try {
    const parsed: unknown = JSON.parse(storage.getItem(STORAGE_KEY) ?? "[]");
    const rows = Array.isArray(parsed) ? parsed.filter((row): row is [string, string] =>
      Array.isArray(row) && row.length === 2 && validPair(row[0], row[1])) : [];
    const next = [...rows.filter(([knownId]) => knownId !== cleanId), [cleanId, cleanName] as [string, string]]
      .slice(-MAX_REMEMBERED_DEVICES);
    storage.setItem(STORAGE_KEY, JSON.stringify(next));
  } catch {
    // This is presentation-only state; a storage failure must not block audio settings.
  }
}

export function getRememberedAudioDeviceName(id: string | null | undefined, storage = availableStorage()): string | null {
  const cleanId = id?.trim();
  if (!storage || !cleanId || cleanId.length > MAX_DEVICE_ID_LENGTH) return null;
  try {
    const parsed: unknown = JSON.parse(storage.getItem(STORAGE_KEY) ?? "[]");
    if (!Array.isArray(parsed)) return null;
    for (let index = parsed.length - 1; index >= 0; index -= 1) {
      const row: unknown = parsed[index];
      if (Array.isArray(row) && row.length === 2 && validPair(row[0], row[1]) && row[0] === cleanId) {
        return row[1].trim();
      }
    }
  } catch {
    // Missing or malformed optional presentation state is ignored.
  }
  return null;
}
