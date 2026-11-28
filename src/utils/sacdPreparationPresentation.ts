export const SACD_PREPARATION_INDICATOR_DELAY_MS = 400;

export function scheduleSacdProgressReveal(
  reveal: () => void,
  schedule: typeof globalThis.setTimeout = globalThis.setTimeout,
  cancel: typeof globalThis.clearTimeout = globalThis.clearTimeout,
): () => void {
  const timer = schedule(reveal, SACD_PREPARATION_INDICATOR_DELAY_MS);
  return () => cancel(timer);
}
