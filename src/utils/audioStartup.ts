import type { MpdHealth } from "../types/audio";

/**
 * The global "starting" screen belongs to the real startup of the audio engine.
 * Once the engine has been observed resolved (available or unavailable) in a
 * configured profile, a later "starting" health value is a transition (output
 * Save, restart, late status response): it is shown by the local transition
 * state and never unmounts the application tree.
 */
export function audioStartupSettled(settled: boolean, health: MpdHealth["state"], configured: boolean): boolean {
  return settled || (configured && health !== "starting");
}

export function awaitingAudioStartup(input: {
  bootstrapError: unknown;
  firstRun: boolean | undefined;
  retrying: boolean;
  health: MpdHealth["state"];
  settled: boolean;
}): boolean {
  return !input.bootstrapError && !input.firstRun && !input.retrying
    && input.health === "starting" && !input.settled;
}
