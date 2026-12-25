import { LYRICS_ENABLED_KEY, LYRICS_PREFERENCE_EVENT } from "./trackLyrics.ts";

/** Tells the program whether lyrics may be searched online, for the phone. A
 * storage that cannot be read says nothing, and then nothing is searched. */
export function publishLyricsPreference(
  send: (enabled: boolean) => Promise<unknown>,
  target: Pick<Window, "addEventListener" | "removeEventListener" | "localStorage">,
): () => void {
  const publish = () => {
    let value: string | null;
    try { value = target.localStorage.getItem(LYRICS_ENABLED_KEY); } catch { return; }
    void send(value !== "false").catch(() => { /* The phone then keeps the previous answer. */ });
  };
  publish();
  target.addEventListener(LYRICS_PREFERENCE_EVENT, publish);
  target.addEventListener("storage", publish);
  return () => {
    target.removeEventListener(LYRICS_PREFERENCE_EVENT, publish);
    target.removeEventListener("storage", publish);
  };
}
