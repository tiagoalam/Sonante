/** Edits of the manual equalizer that leaving the screen would lose. */
export const unsavedEqualizer: { pending: null | (() => boolean); ask: null | (() => Promise<boolean>) } = { pending: null, ask: null };

/** Runs a way out of the Equalizer at once, or after the person answered about their edits. */
export function leaveEqualizer(go: () => void): void {
  if (!unsavedEqualizer.pending?.() || !unsavedEqualizer.ask) { go(); return; }
  void unsavedEqualizer.ask().then(leave => { if (leave) go(); });
}
