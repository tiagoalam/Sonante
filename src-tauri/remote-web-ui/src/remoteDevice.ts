// The sleep timer, the power of the device that plays and the trouble of its audio. All come from
// the state; an older Sonante sends none, and then nothing is shown.
import type { RemoteCommand, RemoteSnapshot } from "./remoteApi.ts";

export type SleepMinutes = 15 | 30 | 60;
export const sleepChoices: readonly SleepMinutes[] = [15, 30, 60];
export type SleepEnd = "track" | "disc";
export const sleepEnds: readonly SleepEnd[] = ["track", "disc"];
/** `until` is absent when the device cannot stop at an end. */
export type RemoteSleep = { revision: number; phase: "idle" | "armed" | "expired" | "failed"; remaining_ms: number; until?: SleepEnd | null };
export type PowerAction = "power_off" | "restart";
export type RemotePower = { ticket: string; actions: PowerAction[] };

/** Why there is no audio; the last two offer another try, in the others Sonante is still at it. */
export type RemoteAudio = "starting" | "waiting_source" | "failed" | "not_responding";
export const validAudio = (value: unknown): RemoteAudio | undefined =>
  (["starting", "waiting_source", "failed", "not_responding"] as const).find((state) => state === value);
export const audioRetryOffered = (snapshot: RemoteSnapshot | null): boolean =>
  snapshot?.audio === "failed" || snapshot?.audio === "not_responding";

export function validSleep(value: unknown): RemoteSleep | undefined {
  const sleep = value as RemoteSleep | null;
  return sleep && typeof sleep === "object" && Number.isSafeInteger(sleep.revision) && sleep.revision >= 0
    && ["idle", "armed", "expired", "failed"].includes(sleep.phase)
    && (sleep.until == null || sleepEnds.includes(sleep.until))
    && Number.isFinite(sleep.remaining_ms) && sleep.remaining_ms >= 0 && sleep.remaining_ms <= 3_600_000 ? sleep : undefined;
}

export function validPower(value: unknown): RemotePower | undefined {
  const power = value as RemotePower | null;
  return power && typeof power === "object" && typeof power.ticket === "string" && /^[a-f0-9]{32}$/u.test(power.ticket)
    && Array.isArray(power.actions) && power.actions.length > 0
    && power.actions.every((action) => action === "power_off" || action === "restart") ? power : undefined;
}

/** Whole minutes left, never 0 while armed; null when no timer is running. */
export const sleepMinutesLeft = (snapshot: RemoteSnapshot | null): number | null =>
  snapshot?.sleep?.phase === "armed" && !snapshot.sleep.until ? Math.max(1, Math.ceil(snapshot.sleep.remaining_ms / 60_000)) : null;

export const makeSleepCommand = (sleep: RemoteSleep, choice: SleepMinutes | SleepEnd | null): RemoteCommand =>
  typeof choice === "string" ? { action: "sleep_timer", minutes: null, until: choice, revision: sleep.revision }
    : { action: "sleep_timer", minutes: choice, revision: sleep.revision };

/** The confirmation keeps the ticket it was opened with: it is good for one command, in this run of Sonante. */
export const makePowerCommand = (power: RemotePower, operation: PowerAction): RemoteCommand | null =>
  power.actions.includes(operation) ? { action: "power", operation, ticket: power.ticket } : null;

/** A music folder of the device that plays which cannot be used. Named, never by its path. */
export type RemoteFolderProblem = {
  key: string; name: string; cause: "not_mounted" | "missing" | "unreadable" | "changed";
  refusal: "empty" | "no_known_files" | null; can_use_current: boolean;
};

export function validFolderProblems(value: unknown): RemoteFolderProblem[] | undefined {
  if (!Array.isArray(value)) return undefined;
  const problems = (value as RemoteFolderProblem[]).filter((problem) => problem && typeof problem === "object"
    && typeof problem.key === "string" && /^[a-f0-9]{64}$/u.test(problem.key) && typeof problem.name === "string"
    && ["not_mounted", "missing", "unreadable", "changed"].includes(problem.cause)
    && [null, "empty", "no_known_files"].includes(problem.refusal) && typeof problem.can_use_current === "boolean");
  return problems.length ? problems : undefined;
}
