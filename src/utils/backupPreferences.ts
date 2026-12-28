import { APPEARANCE_KEY, appearanceRecord, isAppearance } from "./appearance";
import { INTERFACE_MODE_KEY, isInterfaceMode } from "./interfaceMode";

/** Choices of the interface that go inside a personal backup. The same list as in portable_backup.rs. */
export const BACKUP_PREFERENCE_KEYS = [
  "sonante.album-presentation.v1.local", "sonante.album-presentation.v1.plex", "sonante.album-presentation.v1.navidrome",
  "sonante.album-presentation.v1.jellyfin", "sonante.album-presentation.v1.collections",
  "sonante.appliance.immersive-view", "sonante.appliance.instrument.vu.v1", "sonante.appliance.instrument.spectrum.v1",
  "sonante.appliance.queue-open.v1", "sonante.appliance.shortcuts",
  "sonante.nowPlaying.look.v1", "sonante.nowPlaying.lyrics.enabled.v1", "sonante.nowPlaying.psycho.v2",
  "sonante.nowPlaying.queuePanels.v1", "sonante.nowPlaying.visualizerMode", "sonante.listeningSessions.v1",
  "sonante.listeningSessions.jellyfin.v1",
] as const;
const LANGUAGE_KEY = "sonante_lang";
type Store = Pick<Storage, "getItem" | "setItem" | "removeItem">;
export interface BackupPreferences {
  appearance: string | null; language: string | null; interface_mode: string | null;
  /** Absent in the first backup format, which says nothing about them. */
  values?: Record<string, string>;
}

function savedAppearance(storage: Store) {
  try { return appearanceRecord(JSON.parse(storage.getItem(APPEARANCE_KEY) ?? "null")); } catch { return null; }
}

export function readBackupPreferences(storage: Store): BackupPreferences {
  const mode = storage.getItem(INTERFACE_MODE_KEY), language = storage.getItem(LANGUAGE_KEY);
  const values: Record<string, string> = {};
  for (const key of BACKUP_PREFERENCE_KEYS) { const value = storage.getItem(key); if (value !== null) values[key] = value; }
  return { appearance: savedAppearance(storage)?.value ?? null, language: language === "en" || language === "pt-BR" ? language : null, interface_mode: isInterfaceMode(mode) ? mode : null, values };
}

/** Writes what the backup has. A choice it says was never made goes back to the default. */
export function writeBackupPreferences(preferences: BackupPreferences, storage: Store) {
  if (isAppearance(preferences.appearance)) {
    const counter = (savedAppearance(storage)?.revision.counter ?? 0) + 1;
    storage.setItem(APPEARANCE_KEY, JSON.stringify({ version: 1, value: preferences.appearance, revision: { counter, origin: "backup" } }));
  } else if (preferences.values) storage.removeItem(APPEARANCE_KEY);
  if (preferences.language === "en" || preferences.language === "pt-BR") storage.setItem(LANGUAGE_KEY, preferences.language);
  if (isInterfaceMode(preferences.interface_mode)) storage.setItem(INTERFACE_MODE_KEY, preferences.interface_mode);
  else if (preferences.values) storage.removeItem(INTERFACE_MODE_KEY);
  if (!preferences.values) return;
  for (const key of BACKUP_PREFERENCE_KEYS) {
    const value = preferences.values[key];
    if (typeof value === "string") storage.setItem(key, value);
    // A backup from before 0.9.5 does not know these, so it does not take them away.
    else if (key !== "sonante.listeningSessions.jellyfin.v1") storage.removeItem(key);
  }
}

type Invoke = (command: string, args?: Record<string, unknown>) => Promise<unknown>;
/**
 * After a restore, or after undoing one, puts the choices of the interface in place.
 * What was there is kept first, so that undoing brings it back; a cut in the middle
 * repeats the whole thing at the next start. Returns whether anything changed.
 */
export async function takeRestoredPreferences(invoke: Invoke, storage: Store): Promise<boolean> {
  const restored = await invoke("restored_preferences") as BackupPreferences | null;
  if (!restored) return false;
  await invoke("keep_interface_preferences", { current: JSON.stringify(readBackupPreferences(storage)) });
  writeBackupPreferences(restored, storage);
  await invoke("restored_preferences_done");
  return true;
}

/** An item that came from a backup of another computer and was not recognized here yet. */
export const unresolvedBackupReference = (reference: string) => /^sonante-unresolved-(local|plex):\/\//.test(reference);
