import type { AudioRoute, AudioRouteSnapshot } from "./audioRoute";
import type { AudioRouteProjection } from "../types/audio";
import type { DspSnapshot } from "../types/equalizer";
import type { AppConfig } from "../types/config";
import type { AudioExperienceMode } from "../components/AudioModeSelector";

export function audioModeConfig(config: AppConfig) {
  const { audio_output_type, alsa_device, direct_muted, direct_volume_choice,
    coordinated_audio_mode, dsd_to_pcm_authorized } = config;
  return { audio_output_type, alsa_device, direct_muted, direct_volume_choice,
    coordinated_audio_mode, dsd_to_pcm_authorized };
}

export function audioModeFailureKey(error: unknown): string {
  switch (error) {
    case "CONFIG_SAVE_BUSY":
    case "DSP_REQUEST_PENDING":
      return "audioExperience.coordinated.busy";
    case "AUDIO_TRANSITION_DIRECT_DEVICE_NOT_SELECTED":
    case "AUDIO_DIRECT_REQUIRES_CONFIGURATION_SAVE":
      return "audioExperience.coordinated.chooseDevice";
    case "EQ_DOP_REQUIRES_DIRECT":
      return "audioExperience.coordinated.dopDirect";
    case "EQ_MPD_COORDINATED_MODE_UNSUPPORTED":
    case "EQ_MPD_RUNTIME_UNAVAILABLE":
      return "audioExperience.coordinated.unavailable";
    case "EQ_PULSEAUDIO_UNSUPPORTED":
      return "equalizer.pulseAudioNotice";
    default:
      return "audioExperience.coordinated.failed";
  }
}

export type AudioRouteStatusKind = "requested" | "transitioning" | "confirmed" | "failed" | "failed_recovered" | "uncertain";

export function audioModeForRoute(route: AudioRoute | null | undefined): AudioExperienceMode {
  if (!route) return "shared";
  if (route.processing === "equalizer") return "equalized";
  return route.access === "exclusive" && route.destination.kind === "device" ? "direct" : "shared";
}

export function audioRouteStatusKind(projection: AudioRouteProjection | null | undefined): AudioRouteStatusKind {
  if (!projection) return "uncertain";
  const route: AudioRouteSnapshot | null = projection.route;
  if (projection.operation === "transitioning" || route?.state === "transitioning") return "transitioning";
  if (projection.operation === "failed") return route?.confirmed ? "failed_recovered" : "failed";
  if (projection.operation === "uncertain" || !route || route.state === "uncertain") return "uncertain";
  if (route.state === "confirmed" && route.confirmed) return "confirmed";
  if (route.state === "requested") return "requested";
  return "uncertain";
}

export function audioRouteDiagnosticKey(projection: AudioRouteProjection | null | undefined): string | null {
  const diagnostic = projection?.diagnostic;
  return diagnostic ? `audioExperience.diagnostic.${diagnostic}` : null;
}

/** Preferences alone never imply that the DSP route is active. */
export function equalizerIsActive(
  runtime: DspSnapshot | null | undefined,
  projection?: AudioRouteProjection | null,
): boolean {
  if (projection?.coordinatedMode) return projection.coordinatedMode.confirmed === "equalizer";
  const runtimeActive = runtime?.verified === true && runtime.in_path === true
    && (runtime.phase === "active" || runtime.phase === "ready" && Boolean(runtime.applied || runtime.comparison)
      || runtime.phase === "updating" && Boolean(runtime.applied || runtime.comparison));
  const confirmedRouteActive = projection?.route?.confirmed?.access === "shared"
    && projection.route.confirmed.processing === "equalizer"
    && projection.route.state !== "uncertain";
  return runtimeActive || confirmedRouteActive;
}

/** Newer DSP observations win; late polling responses must not revive stale Off. */
export function latestEqualizerSnapshot(
  ...snapshots: Array<DspSnapshot | null | undefined>
): DspSnapshot | null {
  return snapshots.filter((snapshot): snapshot is DspSnapshot => Boolean(snapshot))
    .reduce<DspSnapshot | null>((latest, snapshot) => !latest || snapshot.revision >= latest.revision ? snapshot : latest, null);
}
