import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { audioService } from "../services/audio";
import type { ConfiguredSignalRoute, PlaybackStatus } from "../types/audio";
import { logError } from "./frontendDiagnostics";
import { canToggleMute, directMuteRequest, requiresDeviceVolumeControl, sharedMuteRequest } from "./signalPath";

/** The volume rules of every player: a slider in Shared and EQ, the volume on the DAC in Direct. */
export function useVolumeControl(status: PlaybackStatus, route: ConfiguredSignalRoute | null | undefined, isAvailable: boolean, disabled = false) {
  const { t } = useTranslation();
  const [preview, setPreview] = useState<number | null>(null);
  const previewTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const clearPreview = () => {
    if (previewTimer.current) clearTimeout(previewTimer.current);
    previewTimer.current = null;
  };

  useEffect(() => {
    if (preview !== null && status.volume.available && status.volume.value === preview) {
      setPreview(null);
      clearPreview();
    }
  }, [status.volume.available, status.volume.value, preview]);
  useEffect(() => () => clearPreview(), []);

  const setVolume = async (value: number) => {
    if (disabled || !isAvailable) return;
    setPreview(value);
    clearPreview();
    previewTimer.current = setTimeout(() => {
      setPreview(null);
      previewTimer.current = null;
    }, 1200);
    try {
      await audioService.setVolume(value);
    } catch (error) {
      setPreview(null);
      clearPreview();
      logError("player.volume", error);
    }
  };

  const toggleMute = async () => {
    if (disabled || !isAvailable || !canToggleMute(status)) return;
    if (status.volume.backend === "direct_equipment") {
      const request = directMuteRequest(status);
      if (request) try { await audioService.setDirectMute(request); } catch (error) { logError("player.volume", error); window.alert(t("player.directControlFailed")); }
      return;
    }
    const request = sharedMuteRequest(status);
    if (request) try { await audioService.setSharedMute(request); } catch (error) { logError("player.volume", error); window.alert(t("player.sharedMuteFailed")); }
  };

  return {
    deviceVolume: requiresDeviceVolumeControl(route, status),
    isVolumeAvailable: isAvailable && status.volume.available && canToggleMute(status),
    isMuted: status.volume.muted || status.volume.value === 0,
    displayedVolume: preview ?? status.volume.value,
    setVolume,
    toggleMute,
  };
}
