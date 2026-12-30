import { useEffect, useRef, useState, type ChangeEvent, type KeyboardEvent, type PointerEvent } from "react";
import { Activity, BarChart3, ChevronLeft, ChevronRight, Disc3, Info, ListMusic, Pause, Play, Repeat, Shuffle, SkipBack, SkipForward, Volume2, VolumeX } from "lucide-react";
import { useTranslation } from "react-i18next";
import { audioService } from "../../services/audio";
import type { ConfiguredSignalRoute, MpdHealth, PlaybackOptionAction, PlaybackStatus } from "../../types/audio";
import type { PlayerSourceInfo } from "../../types/sourceAudio";
import { audioModeForRoute, equalizerIsActive } from "../../utils/audioExperience";
import { logError } from "../../utils/frontendDiagnostics";
import { currentMediaKey } from "../../utils/playerNavigation";
import { observedAlsaOutput, observedDsdTransport, bitPerfectEvidence, suggestsOtherUsbPort, muteLabel } from "../../utils/signalPath";
import { useVolumeControl } from "../../utils/useVolumeControl";
import { SleepTimerControl } from "../SleepTimerControl";
import { BitPerfectBadge } from "../SignalPath";
import { APPLIANCE_INSTRUMENT_MODELS, type ApplianceInstrumentModel, applianceAnalyzerDemand as getAnalyzerDemand, formatApplianceMpdAudio, formatApplianceObservedOutput, formatApplianceSourceAudio, type AppliancePlayerView } from "../../utils/appliancePlayerPresentation";
import { repeatMode } from "../PlaybackOptionsControls";
import { TrackArtwork } from "../TrackArtwork";
import { TrackLyrics } from "../TrackLyrics";
import { ApplianceAnalyzerVisual } from "./ApplianceAnalyzerVisual";

export interface AppliancePlayerProps {
  immersiveView: AppliancePlayerView;
  onChooseImmersiveView: (view: AppliancePlayerView) => void;
  status: PlaybackStatus;
  health: MpdHealth;
  route: ConfiguredSignalRoute | null;
  selectedOutputName?: string | null;
  sourceInfo?: PlayerSourceInfo | null;
  onOpenLibrary: () => void;
  /** The drawings in use; the phone can choose them too, so the App keeps them. */
  vuModel: ApplianceInstrumentModel<"vu">;
  spectrumModel: ApplianceInstrumentModel<"spectrum">;
  onChooseInstrument: (view: "vu" | "spectrum", model: string) => void;
  onAnalyzerDemandChange?: (active: boolean) => void;
  interactionDisabled?: boolean;
}

const formatTime = (seconds: number) => {
  if (!Number.isFinite(seconds) || seconds < 0) return "0:00";
  const total = Math.floor(seconds);
  return String(Math.floor(total / 60)) + ":" + String(total % 60).padStart(2, "0");
};

// One seek behaviour for the player screen and the bottom bar: the value follows the finger
// while dragging and is sent once, on release or on a key.
function useSeekBar(status: PlaybackStatus, available: boolean, hasTrack: boolean) {
  const [preview, setPreview] = useState(status.elapsed);
  const seeking = useRef(false);

  useEffect(() => {
    if (!seeking.current) setPreview(status.elapsed);
  }, [status.elapsed]);

  const commit = async (value: number) => {
    seeking.current = false;
    if (!available || !hasTrack) return;
    try {
      await audioService.seek(value);
    } catch (error) {
      logError("player.seek", error);
    }
  };

  return {
    preview,
    input: {
      type: "range" as const,
      min: 0,
      max: Math.max(status.duration, 0),
      step: 1,
      value: Math.min(preview, Math.max(status.duration, 0)),
      disabled: !(available && hasTrack) || status.duration <= 0,
      onChange: (event: ChangeEvent<HTMLInputElement>) => { seeking.current = true; setPreview(Number(event.currentTarget.value)); },
      onPointerUp: (event: PointerEvent<HTMLInputElement>) => void commit(Number(event.currentTarget.value)),
      onPointerCancel: () => { seeking.current = false; setPreview(status.elapsed); },
      onKeyUp: (event: KeyboardEvent<HTMLInputElement>) => { if (["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End", "PageUp", "PageDown"].includes(event.key)) void commit(Number(event.currentTarget.value)); },
    },
  };
}

export function AppliancePlayer({ immersiveView, onChooseImmersiveView, status, health, route, selectedOutputName, sourceInfo, onOpenLibrary, vuModel, spectrumModel, onChooseInstrument, onAnalyzerDemandChange = () => {}, interactionDisabled = false }: AppliancePlayerProps) {
  const { t, i18n } = useTranslation();
  const available = health.state === "available";
  const hasTrack = Boolean(status.current_media);
  const seek = useSeekBar(status, available, hasTrack);
  const volume = useVolumeControl(status, route, available, interactionDisabled);
  const [optionBusy, setOptionBusy] = useState(false);
  const [optionFailed, setOptionFailed] = useState(false);
  const instrumentNavigation = immersiveView === "vu" || immersiveView === "spectrum"
    ? { view: immersiveView, model: immersiveView === "vu" ? vuModel : spectrumModel } : null;
  const moveInstrument = (direction: -1 | 1) => {
    if (!instrumentNavigation) return;
    const { view, model } = instrumentNavigation;
    const choices = Object.keys(APPLIANCE_INSTRUMENT_MODELS[view]);
    const next = choices[(choices.indexOf(model) + direction + choices.length) % choices.length];
    onChooseInstrument(view, next);
  };
  const optionPending = useRef(false);

  const analyzerDemand = available && getAnalyzerDemand(immersiveView, hasTrack, status.state);
  useEffect(() => {
    onAnalyzerDemandChange(analyzerDemand);
    return () => onAnalyzerDemandChange(false);
  }, [analyzerDemand, onAnalyzerDemandChange]);

  const run = async (action: "previous" | "togglePlay" | "next") => {
    if (!available || !hasTrack) return;
    try {
      await audioService[action]();
    } catch (error) {
      if (action === "previous") logError("player.previous", error);
      else if (action === "next") logError("player.next", error);
      else logError("player.toggle", error);
    }
  };

  const changeOption = async (action: PlaybackOptionAction) => {
    if (!available || !hasTrack || !status.options || optionPending.current) return;
    optionPending.current = true;
    setOptionBusy(true);
    try {
      await audioService.changePlaybackOption(action, status.options);
      setOptionFailed(false);
    } catch (error) {
      setOptionFailed(true);
      logError("player.options", error);
    } finally {
      optionPending.current = false;
      setOptionBusy(false);
    }
  };

  const viewOptions: Array<{ id: AppliancePlayerView; label: string; Icon: typeof Disc3 }> = [
    { id: "cover", label: t("appliance.views.cover"), Icon: Disc3 },
    { id: "vu", label: t("appliance.views.vu"), Icon: Activity },
    { id: "spectrum", label: t("appliance.views.spectrum"), Icon: BarChart3 },
    { id: "technical", label: t("appliance.views.technical"), Icon: Info },
    { id: "lyrics", label: t("appliance.views.lyrics"), Icon: ListMusic },
  ];
  const analyzerView = immersiveView === "vu" || immersiveView === "spectrum";
  const viewSelector = <div className="appliance-view-selector" role="group" aria-label={t("appliance.views.label")}>
    {viewOptions.map(({ id, label, Icon }) => <button key={id} type="button" aria-pressed={immersiveView === id}
      aria-label={label} onClick={() => onChooseImmersiveView(id)} title={label}><Icon aria-hidden="true" /><span>{label}</span></button>)}
  </div>;

  const sourceFacts = sourceInfo && currentMediaKey(sourceInfo.media) === currentMediaKey(status.current_media)
    ? formatApplianceSourceAudio(sourceInfo.info, i18n.resolvedLanguage || i18n.language)
    : null;
  const engineFacts = available && status.state !== "stop"
    ? formatApplianceMpdAudio(status.audio_format, i18n.resolvedLanguage || i18n.language, {
      mono: t("appliance.mono"), stereo: t("equalizer.stereo"),
      channels: count => t("signalPath.observation.channelCount", { count }),
      pcm: "PCM", pcmFloat: "PCM float", dsd: "DSD",
    })
    : null;
  const observedOutput = observedAlsaOutput(route, status, health);
  const bitPerfect = bitPerfectEvidence(route, status, health);
  const observedTransport = observedOutput ? observedDsdTransport(status, observedOutput) : undefined;
  const observedFacts = observedOutput
    ? formatApplianceObservedOutput(observedOutput, observedTransport, i18n.resolvedLanguage || i18n.language, {
      mono: t("appliance.mono"), stereo: t("equalizer.stereo"),
      channels: count => t("signalPath.observation.channelCount", { count }),
      nativeDsd: t("signalPath.transport.native_dsd"), dop: t("signalPath.transport.dop"),
    })
    : null;

  const confirmedRoute = status.audio_route?.route?.confirmed ?? status.audio_route?.applied ?? null;
  const isEqualized = equalizerIsActive(status.shared_dsp, status.audio_route);
  const mode = isEqualized ? t("equalizer.title")
    : confirmedRoute ? t(`signalPath.${audioModeForRoute(confirmedRoute)}`)
      : route ? t(`signalPath.${route.mode}`) : null;
  const cleanedOutputName = selectedOutputName?.trim()
    .replace(/\s*\((?:plug)?hw:[^)]*\)/gi, "")
    .replace(/\s+(?:plug)?hw:\S+/gi, "")
    .trim();
  const friendlyOutputName = cleanedOutputName && !/^(?:plug)?hw:/i.test(cleanedOutputName) ? cleanedOutputName : null;
  const deviceName = route?.mode === "shared" ? t("signalPath.system")
    : route?.mode === "direct" ? friendlyOutputName || t("appliance.outputUnavailable") : null;
  const repeat = repeatMode(status.options);
  const repeatActive = repeat !== "off" && repeat !== "unavailable";
  const randomLabel = t(!status.options ? "player.random.unavailable" : status.options.random ? "player.random.on" : "player.random.off");
  const repeatLabel = t(`player.repeat.${repeat}`);
  const canControl = available && hasTrack;
  const canChangeOptions = canControl && Boolean(status.options) && !optionBusy;
  const titleIsLong = (status.title?.trim().length ?? 0) > 48;

  const artwork = <div className={hasTrack || analyzerView || immersiveView === "lyrics" ? "appliance-player-art" : "appliance-idle-art"} aria-label={immersiveView === "cover" ? status.album || status.title || t("appliance.nowPlaying") : t(`appliance.views.${immersiveView}`)} aria-hidden={!hasTrack && !analyzerView && immersiveView !== "lyrics" ? true : undefined}>
      {immersiveView === "cover" && (hasTrack
        ? <TrackArtwork track={status} alt={status.album || status.title || t("appliance.nowPlaying")} />
        : <Disc3 aria-hidden="true" />)}
      {(immersiveView === "vu" || immersiveView === "spectrum") && <ApplianceAnalyzerVisual view={immersiveView} active={analyzerDemand} vuModel={vuModel} spectrumModel={spectrumModel} status={status} health={health} route={route} />}
      {immersiveView === "lyrics" && <div className="appliance-lyrics-panel"><TrackLyrics track={hasTrack ? status : null} presentation="appliance" /></div>}
      {immersiveView === "technical" && <div className="appliance-technical-hero" data-appliance-technical-hero={hasTrack || undefined}>
        <span>{t("appliance.format")}</span>
        <strong>{(hasTrack && engineFacts?.primary) || t("appliance.formatUnavailable")}</strong>
        {hasTrack && engineFacts?.secondary && <small>{engineFacts.secondary}</small>}
        {hasTrack && mode && <em>{mode}</em>}
      </div>}
    </div>;

  return <main className={`appliance-player appliance-player-immersive${hasTrack ? "" : " appliance-player-idle"}`} data-appliance-immersive data-appliance-view={immersiveView} aria-label={t("appliance.nowPlaying")}>
    <div className="appliance-immersive-toolbar">
      {viewSelector}
      <div className="appliance-volume" role="group" aria-label={t("player.volume")}>
        <button type="button" onClick={volume.toggleMute} disabled={interactionDisabled || !volume.isVolumeAvailable}
          aria-label={t(muteLabel(status))} title={t(muteLabel(status))}>
          {volume.isVolumeAvailable && volume.isMuted ? <VolumeX aria-hidden="true" /> : <Volume2 aria-hidden="true" />}
        </button>
        {!volume.deviceVolume && volume.isVolumeAvailable ? <>
          <input type="range" data-appliance-volume-slider min={0} max={100} value={volume.displayedVolume} disabled={interactionDisabled}
            aria-label={t("player.volume")} onChange={event => void volume.setVolume(Number(event.currentTarget.value))} />
          <output aria-live="off">{Math.round(volume.displayedVolume)}%</output>
        </> : <span data-appliance-volume-status>{volume.deviceVolume ? t("player.volumeOnDeviceShort") : t("player.volumeBackendCompact.unavailable")}</span>}
      </div>
      <SleepTimerControl compact disabled={interactionDisabled} />
    </div>
    {instrumentNavigation ? <div className="appliance-instrument-model" aria-label={t(`appliance.views.${immersiveView}`)} role="group">
        <button type="button" onClick={() => moveInstrument(-1)}
          aria-label={t("nowPlaying.visualizer.previousMode")} title={t("nowPlaying.visualizer.previousMode")}>
          <ChevronLeft size={20} aria-hidden="true" />
        </button>
        {artwork}
        <span className="sr-only" aria-live="polite" data-instrument-model={instrumentNavigation.model}>
          {t(`nowPlaying.visualizer.modes.${instrumentNavigation.model}`)}
        </span>
        <button type="button" onClick={() => moveInstrument(1)}
          aria-label={t("nowPlaying.visualizer.nextMode")} title={t("nowPlaying.visualizer.nextMode")}>
          <ChevronRight size={20} aria-hidden="true" />
        </button>
      </div> : artwork}
    {!hasTrack ? <section className="appliance-player-info appliance-idle-info">
      <p className="appliance-eyebrow">{t("appliance.brand")}</p>
      <h1 className="appliance-idle-title">{t("appliance.idleTitle")}</h1>
      <p className="appliance-idle-description">{t("appliance.idleDescription")}</p>
      <button type="button" className="appliance-collection-button" onClick={onOpenLibrary}>
        <ListMusic aria-hidden="true" />
        <span>{t("appliance.openCollection")}</span>
      </button>
    </section> : <section className={`appliance-player-info appliance-immersive-info${analyzerView ? " appliance-analyzer-info" : ""}`}>
      <p className="appliance-eyebrow">{t("appliance.nowPlaying")}</p>
      <h1 className={"appliance-track-title" + (titleIsLong ? " appliance-track-title-long" : "")} title={status.title || undefined}>{status.title || t("appliance.trackTitleUnavailable")}</h1>
      {analyzerView
        ? (status.artist || status.album) && <p className="appliance-analyzer-subtitle">{[status.artist, status.album].filter(Boolean).join(" · ")}</p>
        : <>{status.artist && <p className="appliance-track-artist">{status.artist}</p>}{status.album && <p className="appliance-track-album">{status.album}</p>}</>}
      <div className={`appliance-transport${analyzerView ? " appliance-analyzer-transport" : ""}`}>
        <div className="appliance-progress-labels"><span>{formatTime(seek.preview)}</span><span>{formatTime(status.duration)}</span></div>
        <input {...seek.input} className="appliance-progress" aria-label={t("nowPlaying.seek")} />
        <div className="appliance-playback-controls">
          <button type="button" className="appliance-control-button appliance-option-button" disabled={!canChangeOptions} aria-label={randomLabel} aria-pressed={Boolean(status.options?.random)} onClick={() => void changeOption("toggle_random")}><Shuffle aria-hidden="true" /></button>
          <button type="button" className="appliance-control-button" disabled={!canControl} aria-label={t("player.previous")} onClick={() => void run("previous")}><SkipBack aria-hidden="true" /></button>
          <button type="button" className="appliance-play-button" disabled={!canControl} aria-label={status.state === "play" ? t("player.pause") : t("player.play")} onClick={() => void run("togglePlay")}>
            {status.state === "play" || status.opening ? <Pause fill="currentColor" aria-hidden="true" /> : <Play fill="currentColor" aria-hidden="true" />}
          </button>
          <button type="button" className="appliance-control-button" disabled={!canControl} aria-label={t("player.next")} onClick={() => void run("next")}><SkipForward aria-hidden="true" /></button>
          <button type="button" className="appliance-control-button appliance-option-button" disabled={!canChangeOptions} aria-label={repeatLabel} aria-pressed={repeatActive} onClick={() => void changeOption("cycle_repeat")}><Repeat aria-hidden="true" />{repeat === "one" && <span className="appliance-repeat-one" aria-hidden="true">1</span>}</button>
        </div>
        {optionFailed && <p className="appliance-options-error" role="alert">{t("player.optionsFailed")}</p>}
      </div>
      {immersiveView === "technical" ? <div className="appliance-technical-facts" aria-label={t("signalPath.title")}>
        {sourceFacts && <div data-audio-format="source"><span>{t(sourceInfo?.info.provenance === "plex" ? "appliance.sourceProvenance.plex" : "appliance.sourceProvenance.local")}</span><strong>{sourceFacts}</strong></div>}
        {engineFacts && <div data-audio-format="engine"><span>{t("appliance.format")}</span><strong>{engineFacts.primary}</strong>{engineFacts.secondary && <small>{engineFacts.secondary}</small>}</div>}
        {observedFacts && <div data-audio-format="observed"><span>{t("signalPath.observation.observedTitle")}</span><strong>{observedFacts.primary}</strong>{observedFacts.secondary && <small>{observedFacts.secondary}</small>}</div>}
        {deviceName && <div><span>{t("appliance.output")}</span><strong>{deviceName}</strong></div>}
        {route?.mode === "direct" && route.endpoint && <div data-audio-format="endpoint"><span>{t("signalPath.endpointShort")}</span><strong>{route.endpoint}</strong></div>}
        {bitPerfect && <BitPerfectBadge evidence={bitPerfect} />}
        {suggestsOtherUsbPort(route, status, health) && <div data-bitperfect-port><span>{t("signalPath.bitPerfect.label")}</span><small>{t("signalPath.bitPerfect.otherPort")}</small></div>}
      </div> : <div className={`appliance-immersive-facts${analyzerView ? " appliance-analyzer-facts" : ""}`}>
        {mode && <span>{mode}</span>}{deviceName && <span>{deviceName}</span>}
        {bitPerfect && <BitPerfectBadge evidence={bitPerfect} />}
        {engineFacts && <span>{engineFacts.primary}{engineFacts.secondary ? ` · ${engineFacts.secondary}` : ""}</span>}
      </div>}
    </section>}
  </main>;

}

export function ApplianceMiniPlayer({ status, health, onOpenPlayer, onOpenQueue }: Pick<AppliancePlayerProps, "status" | "health"> & { onOpenPlayer: () => void; onOpenQueue: () => void }) {
  const { t } = useTranslation();
  const available = health.state === "available";
  const hasTrack = Boolean(status.current_media);
  const seek = useSeekBar(status, available, hasTrack);
  const duration = status.current_media?.kind !== "radio" && Number.isFinite(status.duration) && status.duration > 0 ? status.duration : null;
  const position = duration === null ? status.elapsed : seek.preview;
  const elapsed = Number.isFinite(position) && position > 0
    ? duration === null ? position : Math.min(position, duration)
    : 0;
  const playbackState = !available ? "unavailable" : status.state === "play" ? "playing" : status.state === "pause" ? "paused" : "stopped";
  const playbackStateLabel = available && status.opening ? t("navidrome.preparing") : t(`signalPath.${playbackState}Compact`);
  return <div className="appliance-mini-player" data-playback-state={playbackState}>
    <button type="button" className="appliance-mini-track" onClick={onOpenPlayer} aria-label={t("appliance.openPlayer")}>
      <span className="appliance-mini-art"><TrackArtwork track={status} alt="" /></span>
      <span className="appliance-mini-copy">
        <strong>{status.title || t("player.noTrack")}</strong>
        <span>{status.artist || t("appliance.artistUnavailable")}</span>
        <span className="appliance-mini-state" data-playback-state={playbackState} role="status">
          <span className="appliance-mini-state-dot" aria-hidden="true" />{playbackStateLabel}
        </span>
      </span>
    </button>
    <div className="appliance-mini-progress" role="group" aria-label={t("appliance.progress")}>
      {hasTrack && <div className="appliance-mini-times"><span>{formatTime(elapsed)}</span>{duration !== null && <span>{formatTime(duration)}</span>}</div>}
      {hasTrack && duration !== null && <input {...seek.input} className="appliance-progress appliance-mini-seek" aria-label={t("nowPlaying.seek")} />}
    </div>
    <div className="appliance-mini-actions">
      <div className="appliance-mini-controls">
        <button type="button" disabled={!available} aria-label={t("player.previous")} onClick={() => void audioService.previous().catch(error => logError("player.previous", error))}><SkipBack aria-hidden="true" /></button>
        <button type="button" disabled={!available} aria-label={status.state === "play" ? t("player.pause") : t("player.play")} onClick={() => void audioService.togglePlay().catch(error => logError("player.toggle", error))}>
          {status.state === "play" || status.opening ? <Pause fill="currentColor" aria-hidden="true" /> : <Play fill="currentColor" aria-hidden="true" />}
        </button>
        <button type="button" disabled={!available} aria-label={t("player.next")} onClick={() => void audioService.next().catch(error => logError("player.next", error))}><SkipForward aria-hidden="true" /></button>
      </div>
      <button type="button" className="appliance-mini-queue" aria-label={t("appliance.queue")} title={t("appliance.queue")} onClick={onOpenQueue}>
        <ListMusic aria-hidden="true" />
      </button>
    </div>
  </div>;
}
