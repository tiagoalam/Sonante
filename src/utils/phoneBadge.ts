import type { ConfiguredSignalRoute, MpdHealth, PlaybackStatus } from "../types/audio";
import { bitPerfectEvidence } from "./signalPath";

/** What the phone repeats: the badge this screen is showing, or nothing. */
export function phoneBadge(route: ConfiguredSignalRoute | null, status: PlaybackStatus, health: MpdHealth) {
  const evidence = bitPerfectEvidence(route, status, health);
  return evidence && {
    media: evidence.media,
    audio_format: evidence.audio_format,
    server: ["plex", "jellyfin", "navidrome"].includes(evidence.media.kind),
    bits: evidence.bits,
    rate: evidence.rate,
    output_format: evidence.output_format,
    device_model: evidence.device_model,
    usb_controller: evidence.usb_controller,
    engine: evidence.engine_sha256.slice(0, 8),
  };
}
