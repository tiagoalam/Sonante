import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { headphonesService } from "../../services/headphones";
import type { HeadphoneEdit, HeadphoneListing } from "../../types/headphones";

export const headphoneErrorCode = (reason: unknown) => {
  const code = typeof reason === "string" ? reason : reason instanceof Error ? reason.message : "";
  return /^[A-Z][A-Z0-9_]+$/.test(code) ? code : "HEADPHONES_FAILED";
};

/** Saved headphones. Changes run one after another, each on the newest revision. */
export function useHeadphones(appliedPresetId: string | null) {
  const [listing, setListing] = useState<HeadphoneListing | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(0);
  const newest = useRef<HeadphoneListing | null>(null);
  const queue = useRef<Promise<unknown>>(Promise.resolve());
  const alive = useRef(true);

  const accept = useCallback((value: HeadphoneListing) => {
    newest.current = value;
    if (alive.current) { setListing(value); setError(null); }
  }, []);
  const enqueue = useCallback(<T,>(work: () => Promise<T>): Promise<T> => {
    const next = queue.current.then(work, work);
    queue.current = next.catch(() => undefined);
    return next;
  }, []);
  const reload = useCallback(() => enqueue(async () => {
    try { accept(await headphonesService.get()); }
    catch (reason) { if (alive.current) setError(headphoneErrorCode(reason)); }
  }), [accept, enqueue]);

  useEffect(() => {
    alive.current = true;
    return () => { alive.current = false; };
  }, []);
  // The manual equalizer or the Remote may have taken over since the last read.
  useEffect(() => { void reload(); }, [reload, appliedPresetId]);

  // The engine lowered the level of the adjustment in use.
  useEffect(() => {
    const listener = listen("headphones-level-changed", () => { void reload(); });
    return () => { void listener.then(stop => stop(), () => undefined); };
  }, [reload]);

  const edit = useCallback((change: HeadphoneEdit): Promise<HeadphoneListing | null> => {
    setPending(count => count + 1);
    return enqueue(async () => {
      try {
        const base = newest.current ?? await headphonesService.get();
        const value = await headphonesService.edit(base.revision, change).catch(async reason => {
          if (reason !== "HEADPHONES_CHANGED") throw reason;
          return headphonesService.edit((await headphonesService.get()).revision, change);
        });
        accept(value);
        return value;
      } catch (reason) {
        if (alive.current) setError(headphoneErrorCode(reason));
        return null;
      } finally {
        if (alive.current) setPending(count => count - 1);
      }
    });
  }, [accept, enqueue]);
  const clearError = useCallback(() => setError(null), []);

  return { listing, error, busy: pending > 0, edit, reload, clearError };
}
export type Headphones = ReturnType<typeof useHeadphones>;
