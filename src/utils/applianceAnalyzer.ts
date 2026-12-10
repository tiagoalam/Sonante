import { useSyncExternalStore } from "react";
import { isFreshAnalyzerFrame } from "./instrumentMotion.ts";
import type { AnalyzerOwner, AnalyzerStatus, AudioLevelFrame } from "../types/audio";

export interface ApplianceAnalyzerSnapshot {
  levels: AudioLevelFrame;
  status: AnalyzerStatus;
}

const EMPTY_LEVELS: AudioLevelFrame = Object.freeze({
  leftRms: 0,
  rightRms: 0,
  leftPeak: 0,
  rightPeak: 0,
  spectrum: Object.freeze([]) as unknown as number[],
});
const EMPTY_SNAPSHOT: ApplianceAnalyzerSnapshot = Object.freeze({
  levels: EMPTY_LEVELS,
  status: Object.freeze({ available: false, reason: null }),
});
let snapshot = EMPTY_SNAPSHOT;
const listeners = new Set<() => void>();

export const getApplianceAnalyzerSnapshot = () => snapshot;
const getEmptySnapshot = () => EMPTY_SNAPSHOT;
export const subscribeApplianceAnalyzer = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};
const subscribeNothing = () => () => {};

const publish = (next: ApplianceAnalyzerSnapshot) => {
  snapshot = next;
  listeners.forEach(listener => listener());
};

export const publishApplianceAnalyzerFrame = (levels: AudioLevelFrame, playingSince: number | null = 0) => {
  if (playingSince === null || (levels.pcmReadAtMs !== undefined && levels.pcmReadAtMs < playingSince)) return;
  if (isFreshAnalyzerFrame(levels)) publish({ ...snapshot, levels });
};

export const publishApplianceAnalyzerStatus = (status: AnalyzerStatus) =>
  publish({ ...snapshot, status, levels: status.available ? snapshot.levels : EMPTY_LEVELS });

export const resetApplianceAnalyzer = () => {
  if (snapshot === EMPTY_SNAPSHOT) return;
  snapshot = EMPTY_SNAPSHOT;
  listeners.forEach(listener => listener());
};

/** Subscribe only the visual component that needs analyzer frames. */
export const useApplianceAnalyzer = (enabled: boolean) =>
  useSyncExternalStore(enabled ? subscribeApplianceAnalyzer : subscribeNothing,
    enabled ? getApplianceAnalyzerSnapshot : getEmptySnapshot,
    getEmptySnapshot);

export interface ApplianceAnalyzerRelay<T> {
  runtime: string;
  consumerId: string;
  owner: { host: "now-playing"; sessionId: string; generation: number; leaseId?: string };
  data: T;
}

export const applianceAnalyzerRelayMatches = <T,>(
  relay: ApplianceAnalyzerRelay<T>, runtime: string | null, consumerId: string | null,
  expectedOwner: AnalyzerOwner | null,
): boolean => Boolean(
  runtime && consumerId
  && relay.runtime === runtime
  && relay.consumerId === consumerId
  && relay.owner.host === "now-playing"
  && relay.owner.sessionId.length > 0
  && Number.isSafeInteger(relay.owner.generation)
  && relay.owner.generation > 0
  && expectedOwner?.host === "now-playing"
  && expectedOwner.sessionId === relay.owner.sessionId
  && expectedOwner.generation === relay.owner.generation,
);
