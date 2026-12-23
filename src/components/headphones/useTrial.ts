import { useCallback, useEffect, useRef, useState } from "react";
import { headphonesService } from "../../services/headphones";
import type { DspPhase } from "../../types/equalizer";
import type { TrialEnd, TrialKind, TrialStep, TrialView } from "../../types/headphones";
import { headphoneErrorCode } from "./useHeadphones";

const OVER = ["HEADPHONES_TRIAL_ENDED", "HEADPHONES_TRIAL_NOT_SHARED"];

/** A comparison or test that is playing. Whatever closes the screen ends it. */
export function useTrial(headphone: string, phase: DspPhase | null, sounding: string | null, onError: (code: string) => void) {
  const [view, setView] = useState<TrialView | null>(null);
  const [pending, setPending] = useState(false);
  const newest = useRef<TrialView | null>(null);
  /** The test that the engine has already published. */
  const seen = useRef<string | null>(null);
  const busy = useRef(false);
  const alive = useRef(true);
  const show = useCallback((value: TrialView | null) => { newest.current = value; if (alive.current) setView(value); }, []);

  const run = useCallback(async (work: () => Promise<TrialView | null>) => {
    if (busy.current) return;
    busy.current = true;
    setPending(true);
    try {
      const value = await work();
      // The screen closed while the sound was changing.
      if (!alive.current && value && !value.outcome) void headphonesService.trial(value.token, { action: "finish", why: "closed" }).catch(() => undefined);
      show(value);
    } catch (reason) {
      const code = headphoneErrorCode(reason);
      if (OVER.includes(code)) show(null);
      if (alive.current) onError(code);
    } finally {
      busy.current = false;
      if (alive.current) setPending(false);
    }
  }, [onError, show]);
  const start = useCallback((kind: TrialKind, tune: string, other: string | null, sound: 1 | 2 = 1) =>
    run(() => headphonesService.startTrial(headphone, tune, other, kind, sound)), [headphone, run]);
  const step = useCallback((value: TrialStep) => {
    const current = newest.current;
    return current && !current.outcome ? run(() => headphonesService.trial(current.token, value)) : Promise.resolve();
  }, [run]);
  const end = useCallback((why: TrialEnd) => {
    const current = newest.current;
    show(null);
    if (current && !current.outcome) void headphonesService.trial(current.token, { action: "finish", why }).catch(() => undefined);
  }, [show]);
  const finish = useCallback(() => end("button"), [end]);

  useEffect(() => {
    alive.current = true;
    return () => { end("closed"); alive.current = false; };
  }, [end]);
  // Direct, a lost DAC or another choice of sound ended it. While the sound is being swapped
  // the route is briefly unconfirmed, so only the engine's own words count here.
  useEffect(() => {
    const current = newest.current;
    if (!current || current.outcome || busy.current || phase === null) return;
    const stopped = phase === "off" || phase === "stopping" || phase === "error";
    if (!stopped && sounding === current.token) { seen.current = current.token; return; }
    if (!stopped && (phase === "updating" || seen.current !== current.token)) return;
    // Asking to finish too: the screen never gives up on a sound the engine still has.
    end(stopped ? "engine_stopped" : "engine_dropped");
    onError("HEADPHONES_TRIAL_ENDED");
  }, [phase, sounding, view, pending, onError, end]);
  return { view, pending, start, step, finish };
}
