import { invoke } from "@tauri-apps/api/core";
import { localSourceReadQueue } from "../utils/localSourceReadQueue.ts";
import { isServerRefusal, playbackIntentToken, type PlaybackIntent } from "../utils/playbackIntent";
import { ensureDirectOutputChoice } from "./config";

export interface CollectionPlayed { skipped_count: number; unavailable_albums: number }

export async function playPersonalCollection(id: number, intent: PlaybackIntent) {
  const token = await playbackIntentToken(intent);
  return localSourceReadQueue.control(async () => {
    if (!intent.current()) throw "PLAYBACK_SUPERSEDED";
    await ensureDirectOutputChoice(intent);
    if (!intent.current()) throw "PLAYBACK_SUPERSEDED";
    return invoke<CollectionPlayed>("play_personal_collection", { id, intent: token })
      .catch((error: unknown) => { throw isServerRefusal(error) ? "PLAYBACK_SUPERSEDED" : error; });
  });
}
