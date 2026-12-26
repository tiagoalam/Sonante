import { canToggleMute, directMuteRequest, sharedMuteRequest } from "../utils/signalPath";
import { PlaybackOptionsControls } from "./PlaybackOptionsControls";
import { NowPlayingPresentation } from "./NowPlayingPresentation";
import { NOW_PLAYING_LAYOUTS, NOW_PLAYING_LOOK_KEY, nowPlayingLayout, nowPlayingVisualizersEnabled, placePsycho, leavePsychoFullscreen, readNowPlayingLook, saveNowPlayingLook, parseNowPlayingLook, NOW_PLAYING_QUEUE_PANELS_KEY, readQueuePanels, saveQueuePanels, normalizeQueuePanels, parseQueuePanels, type NowPlayingLook, type PsychoPlacement } from "../utils/nowPlayingLayout";
import { NowPlayingFullscreen } from "../utils/nowPlayingFullscreen";
import { NowPlayingQueue } from "./NowPlayingQueue";
import { logError } from "../utils/frontendDiagnostics";
import React, { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useTranslation } from "react-i18next";

import { audioService } from "../services/audio";
import { isPlaybackSuperseded } from "../utils/playbackIntent";
import {
  ANALYZER_STATUS_EVENT,
  AUDIO_LEVEL_EVENT,
  startAudioAnalyzer,
  stopAudioAnalyzer,
} from "../services/nowPlayingWindow";
import { ANALYZER_FRAME_TIMEOUT_MS, isFreshAnalyzerFrame } from "../utils/instrumentMotion";
import { analyzerOwnerMatches } from "../utils/nowPlayingHosting";
import type { AnalyzerOwner, AnalyzerEvent, AnalyzerStatus, AudioLevelFrame, NowPlayingSnapshot } from "../types/audio";

const zeroLevels = (): AudioLevelFrame => ({
  leftRms: 0,
  rightRms: 0,
  leftPeak: 0,
  rightPeak: 0,
  spectrum: [],
});

interface Props {
  snapshot: NowPlayingSnapshot | null;
  owner: AnalyzerOwner | null;
  embedded: boolean;
  busy?: boolean;
  hostingError?: boolean;
  onReady: (owner: AnalyzerOwner) => void;
  onCollapse?: () => void;
  onDetach?: () => void;
  onReincorporate?: () => void;
  onNavigate?: (view: "album" | "artist") => void;
  onOpenAudioSettings?: () => void;
  analyzerRequested?: boolean;
  analyzerOnly?: boolean;
  onAnalyzerFrame?: (data: AudioLevelFrame) => void;
  onAnalyzerStatus?: (data: AnalyzerStatus) => void;
}
export const NowPlayingHost: React.FC<Props> = ({ snapshot, owner, embedded, busy = false, hostingError = false, onReady, onCollapse, onDetach, onReincorporate, onNavigate, onOpenAudioSettings, analyzerRequested = false, analyzerOnly = false, onAnalyzerFrame, onAnalyzerStatus }) => {
  const { t } = useTranslation();
  const [queuePanels, setQueuePanels] = useState(readQueuePanels);
  const [isFullscreen, setIsFullscreen] = useState(false);
  const [isSeeking, setIsSeeking] = useState(false);
  const [seekValue, setSeekValue] = useState(0);
  const [controlFailure, setControlFailure] = useState<"queue-empty" | "failed" | null>(null);
  const controlSequenceRef = useRef(0);
  const [levels, setLevels] = useState<AudioLevelFrame>(zeroLevels);
  const [analyzerAvailable, setAnalyzerAvailable] = useState(false);
  const [analyzerReason, setAnalyzerReason] = useState<string | null>(null);
  const [look, setLook] = useState<NowPlayingLook>(readNowPlayingLook);
  const layout = nowPlayingLayout(look.layout);
  const visualizersEnabled = snapshot !== null && nowPlayingVisualizersEnabled(layout);
  const shouldAnalyze = snapshot?.health.state === "available" && snapshot.playback.state === "play"
    && (visualizersEnabled || analyzerRequested);
  const captureAllowedRef = useRef(shouldAnalyze);
  captureAllowedRef.current = shouldAnalyze;
  const analyzerCallbacksRef = useRef({ frame: onAnalyzerFrame, status: onAnalyzerStatus });
  analyzerCallbacksRef.current = { frame: onAnalyzerFrame, status: onAnalyzerStatus };
  const analyzerOnlyRef = useRef(analyzerOnly);
  analyzerOnlyRef.current = analyzerOnly;
  const queueOpen = normalizeQueuePanels(queuePanels)[layout];
  const changeQueuePanel = (open: boolean) => {
    const next = { ...normalizeQueuePanels(queuePanels), [layout]: open };
    setQueuePanels(next); saveQueuePanels(next);
  };
  const isSeekingRef = useRef(false);
  const levelTimeoutRef = useRef<number | undefined>(undefined);
  const showVisualsRef = useRef(true);
  const fullscreenController = useRef<NowPlayingFullscreen | null>(null);
  showVisualsRef.current = nowPlayingVisualizersEnabled(layout);

  const status = snapshot?.playback;
  const health = snapshot?.health;
  const isAvailable = health?.state === "available" && !busy && !!owner;
  const isVolumeAvailable = Boolean(
    isAvailable && canToggleMute(status),
  );

  useEffect(() => {
    isSeekingRef.current = isSeeking;
  }, [isSeeking]);

  useEffect(() => {
    if (status && !isSeekingRef.current) setSeekValue(status.elapsed);
  }, [status?.elapsed]);

  const readyRef = useRef(onReady);
  readyRef.current = onReady;
  useEffect(() => {
    let disposed = false;
    let startRequested = false;
    const cleanups: Array<() => void> = [];
    setLevels(zeroLevels()); setAnalyzerAvailable(false); setAnalyzerReason(null);
    analyzerCallbacksRef.current.status?.({ available: false, reason: null });
    if (!owner) return;
    if (!shouldAnalyze) { readyRef.current(owner); return; }
    const leaseId = window.crypto.randomUUID();
    const captureOwner = { ...owner, leaseId };
    const register = async <T,>(name: string, callback: (data: T) => void) => {
      const cleanup = await listen<AnalyzerEvent<T>>(name, event => {
        if (!disposed && analyzerOwnerMatches(captureOwner, event.payload.owner)) callback(event.payload.data);
      });
      if (disposed) cleanup(); else cleanups.push(cleanup);
    };
    void Promise.all([
      register<AudioLevelFrame>(AUDIO_LEVEL_EVENT, data => {
        const now = Date.now();
        if (!captureAllowedRef.current || !isFreshAnalyzerFrame(data, now)) return;
        analyzerCallbacksRef.current.frame?.(data);
        // Non-animated layouts and the analyzer-only host keep frame updates out
        // of the full Now Playing component tree.
        if (showVisualsRef.current && !analyzerOnlyRef.current) setLevels(data);
        window.clearTimeout(levelTimeoutRef.current);
        levelTimeoutRef.current = window.setTimeout(() => {
          const silent = zeroLevels();
          analyzerCallbacksRef.current.frame?.(silent);
          if (showVisualsRef.current && !analyzerOnlyRef.current) setLevels(silent);
        }, ANALYZER_FRAME_TIMEOUT_MS - (now - (data.pcmReadAtMs ?? now)));
      }),
      register<AnalyzerStatus>(ANALYZER_STATUS_EVENT, data => {
        if (!data.available) window.clearTimeout(levelTimeoutRef.current);
        analyzerCallbacksRef.current.status?.(data);
        if (analyzerOnlyRef.current) return;
        setAnalyzerAvailable(data.available); setAnalyzerReason(data.reason);
        if (!data.available) setLevels(zeroLevels());
      }),
    ]).then(() => {
      if (disposed || !captureAllowedRef.current) return;
      startRequested = true;
      // Listener readiness is separate from PCM availability (DSD/paused/error).
      // The reserved generation already prevents a second effective capture.
      const start = startAudioAnalyzer(owner, leaseId);
      readyRef.current(owner);
      return start;
    }).catch(err => {
      if (!disposed) {
        const unavailable = { available: false, reason: "initial_reconcile_failed" };
        analyzerCallbacksRef.current.status?.(unavailable);
        if (!analyzerOnlyRef.current) { setAnalyzerAvailable(false); setAnalyzerReason(unavailable.reason); }
        logError("now-playing.analyzer-start", err);
      }
    });
    return () => {
      disposed = true;
      window.clearTimeout(levelTimeoutRef.current);
      cleanups.forEach(cleanup => cleanup());
      if (startRequested) void stopAudioAnalyzer(owner, leaseId).catch(err => logError("now-playing.analyzer-stop", err));
    };
  }, [owner?.generation, owner?.sessionId, shouldAnalyze]);
  useEffect(() => {
    const controller = new NowPlayingFullscreen({
      window: { isFullscreen: () => getCurrentWindow().isFullscreen(), setFullscreen: value => getCurrentWindow().setFullscreen(value) },
      changed: setIsFullscreen, restoreOnDispose: embedded,
      failed: (operation, error) => {
        if (operation === "status") logError("now-playing.fullscreen-status", error);
        else logError("now-playing.fullscreen-toggle", error);
      },
    });
    fullscreenController.current = controller;
    void controller.refresh();
    return () => { if (fullscreenController.current === controller) fullscreenController.current = null; controller.dispose(); };
  }, [embedded]);
  useEffect(() => {
    const escape = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || analyzerOnly || busy || event.defaultPrevented) return;
      event.preventDefault(); event.stopPropagation();
      if (queueOpen) { changeQueuePanel(false); document.getElementById("now-playing-queue-toggle")?.focus(); }
      else if (isFullscreen) void fullscreenController.current?.exit();
      else if (layout === "psycho" && look.psychoPlacement === "fullscreen") setLook(leavePsychoFullscreen(look));
      else if (embedded) onCollapse?.();
    };
    window.addEventListener("keydown", escape);
    return () => window.removeEventListener("keydown", escape);
  }, [queueOpen, queuePanels, layout, look, embedded, isFullscreen, busy, analyzerOnly, onCollapse]);

  useEffect(() => {
    if (status?.state !== "play" || !isAvailable || !analyzerAvailable) {
      window.clearTimeout(levelTimeoutRef.current);
      setLevels(zeroLevels());
    }
  }, [status?.state, isAvailable, analyzerAvailable]);

  useEffect(() => {
    // Both WebViews use the same origin. A handoff also reads this preference on mount.
    const syncLook = (event: StorageEvent) => {
      if (event.key === NOW_PLAYING_LOOK_KEY || event.key === null) setLook(parseNowPlayingLook(event.newValue));
      if (event.key === NOW_PLAYING_QUEUE_PANELS_KEY || event.key === null) setQueuePanels(parseQueuePanels(event.newValue));
    };
    window.addEventListener("storage", syncLook);
    return () => window.removeEventListener("storage", syncLook);
  }, []);
  const keepLook = (next: NowPlayingLook) => { setLook(next); saveNowPlayingLook(next); };
  const changeLook = (patch: Pick<NowPlayingLook, "layout">) => keepLook({ ...leavePsychoFullscreen(look), ...patch });
  const changePsychoPlacement = (placement: PsychoPlacement) => {
    const wasFull = look.psychoPlacement === "fullscreen";
    keepLook(placePsycho(look, placement));
    // The effects fill the window at once; the window fills the screen when the system allows.
    if (placement === "fullscreen" && !isFullscreen) void fullscreenController.current?.toggle();
    else if (placement !== "fullscreen" && wasFull && isFullscreen) void fullscreenController.current?.exit();
  };
  const wasFullscreenRef = useRef(false);
  useEffect(() => {
    // Leaving full screen by any way also brings the effects back to their place.
    if (wasFullscreenRef.current && !isFullscreen && look.psychoPlacement === "fullscreen") setLook(leavePsychoFullscreen(look));
    wasFullscreenRef.current = isFullscreen;
  }, [isFullscreen, look]);

  useEffect(() => {
    if (busy || hostingError || isSeeking || !owner || owner.host !== (embedded ? "main" : "now-playing")) return;
    const layoutShortcut = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.repeat || event.isComposing || event.keyCode === 229
        || event.ctrlKey || event.altKey || event.metaKey || event.shiftKey || !/^[1-5]$/.test(event.key)) return;
      const root = document.querySelector(".np-shell");
      if (!root) return;
      const target = event.target as HTMLElement | null;
      if (target && typeof target.closest === "function") {
        if (target !== document.body && target !== document.documentElement && !root.contains(target)) return;
        if (target.isContentEditable || target.closest('input,textarea,select,[contenteditable]:not([contenteditable="false"]),[role="textbox"],[role="combobox"],[role="slider"],[role="spinbutton"]')) return;
      }
      if (document.querySelector('dialog[open],[aria-modal="true"],[role="dialog"],[role="menu"],[role="listbox"],details[open]')) return;
      const next = NOW_PLAYING_LAYOUTS[Number(event.key) - 1];
      event.preventDefault(); event.stopPropagation();
      if (next !== look.layout) changeLook({ layout: next });
    };
    window.addEventListener("keydown", layoutShortcut);
    return () => window.removeEventListener("keydown", layoutShortcut);
  }, [look, busy, hostingError, isSeeking, embedded, owner?.host, owner?.generation, owner?.sessionId]);

  const runControl = async (control: () => Promise<void>) => {
    if (!isAvailable) return;
    const sequence = ++controlSequenceRef.current;
    try {
      await control();
      if (sequence === controlSequenceRef.current) setControlFailure(null);
    } catch (err) {
      if (sequence !== controlSequenceRef.current || isPlaybackSuperseded(err)) return;
      setControlFailure(err === "PLAYBACK_QUEUE_EMPTY" ? "queue-empty" : "failed");
      logError("now-playing.control", err);
    }
  };

  const handleSeekCommit = (value: number) => {
    setIsSeeking(false);
    void runControl(() => audioService.seek(value));
  };

  const handleToggleMute = () => {
    if (!status || !isVolumeAvailable) return;
    if (status.volume.backend === "direct_equipment") {
      const request = directMuteRequest(status);
      if (request) void runControl(() => audioService.setDirectMute(request));
      return;
    }
    const request=sharedMuteRequest(status);
    if(request) void runControl(()=>audioService.setSharedMute(request));
  };

  const handleFullscreen = () => {
    if (!busy && owner) void fullscreenController.current?.toggle();
  };

  const analyzerInactiveLabel = analyzerReason
    ? t(`nowPlaying.analyzerReason.${analyzerReason}`, {
        defaultValue: t("nowPlaying.vuUnavailable"),
      })
    : t("nowPlaying.visualizer.preparing");
  const dsdUnavailable = analyzerReason === "current_audio_format_is_dsd" || analyzerReason === "current_file_is_dsd";
  const analyzerInactiveHelp = dsdUnavailable
    ? snapshot?.route?.mode === "shared" ? t("nowPlaying.visualizer.helpDsdShared") : t("nowPlaying.visualizer.helpDsdDirect")
    : analyzerReason === "mpd_unavailable" ? t("nowPlaying.visualizer.helpUnavailable")
      : analyzerReason === "stopped" ? t("nowPlaying.visualizer.helpStopped")
        : analyzerReason ? t("nowPlaying.visualizer.helpRetry") : t("nowPlaying.visualizer.helpPreparing");

  return <NowPlayingPresentation layout={look.layout} psychoPlacement={look.psychoPlacement}
    onLayoutChange={layout => changeLook({ layout })} onPsychoPlacementChange={changePsychoPlacement}
    snapshot={snapshot} controlsDisabled={busy || !owner} embedded={embedded} busy={busy} hostingError={hostingError}
    onDetach={onDetach} onReincorporate={onReincorporate} onNavigate={onNavigate} onOpenAudioSettings={onOpenAudioSettings} levels={levels} fullscreen={isFullscreen}
    optionsControls={<PlaybackOptionsControls options={status?.options ?? null} disabled={!isAvailable || status?.current_media?.kind === "radio"} />}
    queueOpen={queueOpen} queue={<NowPlayingQueue open={queueOpen} available={isAvailable} status={status} artworkContext={snapshot?.queueArtwork} detached={!embedded} />}
    analyzerAvailable={analyzerAvailable} analyzerFailed={!!analyzerReason && analyzerReason !== "stopped"} analyzerInactiveLabel={analyzerInactiveLabel} analyzerInactiveHelp={analyzerInactiveHelp} controlFailed={controlFailure !== null} controlFailureKind={controlFailure}
    isSeeking={isSeeking} seekValue={seekValue} onSeekStart={() => setIsSeeking(true)} onSeekChange={setSeekValue} onSeekCommit={handleSeekCommit}
    onPrevious={() => void runControl(audioService.previous)} onTogglePlay={() => void runControl(audioService.togglePlay)}
    onNext={() => void runControl(audioService.next)} onVolume={value => void runControl(() => audioService.setVolume(value))}
    onMute={handleToggleMute} onQueue={() => changeQueuePanel(!queueOpen)} onFullscreen={() => void handleFullscreen()}
    onClose={() => embedded ? onCollapse?.() : void getCurrentWindow().close().catch(err => logError("now-playing.close", err))} />;
};
