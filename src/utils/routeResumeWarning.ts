import type { AppConfig } from "../types/config";
import { interpretLegacyAudioRoute } from "./audioRoute.ts";

/** What the app knows right now: is music playing, and which route is confirmed. */
export type PlaybackResumeProbe = () => Promise<{ playing: boolean; confirmed: AppConfig | null }>;

let probe: PlaybackResumeProbe | null = null;

export function setPlaybackResumeProbe(next: PlaybackResumeProbe | null): void { probe = next; }

const access = (config: AppConfig) => interpretLegacyAudioRoute(config.audio_output_type, config.alsa_device).route.access;

/** The destination is Direct (coming from elsewhere) or a different DAC. */
export function changesToDirectOrAnotherDac(confirmed: AppConfig | null, next: AppConfig): boolean {
  const direct = access(next) !== "shared";
  if (!confirmed) return direct;
  if (next.alsa_device !== confirmed.alsa_device && next.alsa_device !== "default") return true;
  return direct && access(confirmed) === "shared";
}

export async function playbackWillResume(next: AppConfig): Promise<boolean> {
  if (!probe) return false;
  const { playing, confirmed } = await probe();
  return playing && changesToDirectOrAnotherDac(confirmed, next);
}
