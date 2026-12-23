import type { PlaybackDiagnostic } from "../types/audio";

type RouteMode = "shared" | "direct" | null | undefined;
type MediaKind = "navidrome" | "jellyfin" | "radio" | string | null | undefined;

export interface PlaybackNoticePresentation {
  key: string;
  openAudioSettings: boolean;
  values?: { deviceName: string };
}

export function playbackNoticePresentation(
  diagnostic: PlaybackDiagnostic | null | undefined,
  routeMode: RouteMode,
  mediaKind: MediaKind,
  selectedDeviceName?: string | null,
): PlaybackNoticePresentation | null {
  if (!diagnostic) return null;
  if (diagnostic.code === "output_busy" && routeMode === "direct") {
    const deviceName = selectedDeviceName?.trim();
    return deviceName
      ? { key: "player.directDeviceBusyNamed", openAudioSettings: false, values: { deviceName } }
      : { key: "player.directDeviceBusy", openAudioSettings: false };
  }
  if (diagnostic.code === "output_unavailable" && routeMode === "direct") {
    const deviceName = selectedDeviceName?.trim();
    return deviceName
      ? { key: "player.directDeviceUnavailableNamed", openAudioSettings: true, values: { deviceName } }
      : { key: "player.directDeviceUnavailable", openAudioSettings: true };
  }
  if (diagnostic.code === "format_unsupported" && mediaKind === "navidrome") {
    return { key: "navidrome.streamError", openAudioSettings: false };
  }
  if (diagnostic.code === "format_unsupported" && mediaKind === "jellyfin") {
    return { key: "jellyfin.streamError", openAudioSettings: false };
  }
  if (diagnostic.code === "format_unsupported" && mediaKind === "radio") {
    return { key: "radio.directError", openAudioSettings: false };
  }
  return { key: `player.playbackError.${diagnostic.code}`, openAudioSettings: false };
}
