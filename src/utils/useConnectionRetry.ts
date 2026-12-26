import { useLayoutEffect, useRef, useState, type RefObject } from "react";
import { ConnectionRetry, watchOnScreen } from "./connectionRetry";

/** `attempt` belongs in the dependencies of the effect that asks; `key` is what is asked for.
 *  Without a `node` the caller itself stops asking, by changing the key, when nobody sees it. */
export function useConnectionRetry(node: RefObject<Element | null> | null, key: unknown, rootMargin = "0px") {
  const [attempt, setAttempt] = useState(0);
  const retry = useRef<ConnectionRetry | null>(null);
  // Before any effect asks for the next key, so its first failure is never thrown away.
  useLayoutEffect(() => () => { retry.current?.stop(); retry.current = null; }, [key]);
  return {
    attempt,
    failed: (error: unknown): boolean => (retry.current ??= new ConnectionRetry(
      () => setAttempt(value => value + 1), watchOnScreen(node?.current ?? null, rootMargin))).failed(error),
    settled: () => { retry.current?.stop(); retry.current = null; },
  };
}
