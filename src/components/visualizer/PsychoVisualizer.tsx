import React, { useEffect, useRef, useState } from "react";
import { Pause, Play } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { AudioLevelFrame, TrackMetadata } from "../../types/audio";
import { AnalyzerUnavailableNotice } from "./AnalyzerUnavailableNotice";
import { createPsychoPainter } from "../../utils/psychoPainter";
import { paletteFromPixels, paletteFromText, type PsychoPalette } from "../../utils/psychoPalette";
import {
  PSYCHO_INTENSITY, PSYCHO_SCENES, PsychoQualityControl, psychoPictureSize, psychoSceneName, readPsychoPreferences,
  savePsychoPreferences, parsePsychoPreferences, PSYCHO_PREFERENCES_KEY, type PsychoPreferences, type PsychoQuality,
} from "../../utils/psychoScene";

interface Props {
  levels: AudioLevelFrame;
  active: boolean;
  inactiveLabel: string;
  inactiveHelp?: string;
  artworkTrack?: Pick<TrackMetadata, "thumb" | "plex_image"> & Partial<Pick<TrackMetadata, "title" | "artist" | "album">>;
  compact?: boolean;
}
const COVER_WAIT_MS = 1500;
const COVER_SAMPLE = 32;

/** Colours of the cover already on this screen; null while it is not there or cannot be read. */
function visibleCoverPalette(media: Element | null): PsychoPalette | null {
  const image = media?.querySelector<HTMLImageElement>(".np-cover img");
  if (!image?.complete || !image.naturalWidth) return null;
  try {
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = COVER_SAMPLE;
    const context = canvas.getContext("2d", { willReadFrequently: true });
    if (!context) return null;
    context.drawImage(image, 0, 0, COVER_SAMPLE, COVER_SAMPLE);
    return paletteFromPixels(context.getImageData(0, 0, COVER_SAMPLE, COVER_SAMPLE).data);
  } catch { return null; } // A cover from another address cannot be read by the page.
}

export const PsychoVisualizer: React.FC<Props> = ({ levels, active, inactiveLabel, inactiveHelp, artworkTrack, compact = false }) => {
  const { t } = useTranslation();
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [frozen, setFrozen] = useState(false);
  const [reducedMotion, setReducedMotion] = useState(false);
  const [preferences, setPreferences] = useState<PsychoPreferences>(readPsychoPreferences);
  const { scene, intensity } = preferences;
  const quality: PsychoQuality = preferences.quality === "economy" ? "economy" : "auto";
  const track = [artworkTrack?.album || artworkTrack?.title, artworkTrack?.artist].filter(Boolean).join("\n");
  const artworkKey = JSON.stringify([artworkTrack?.thumb, artworkTrack?.plex_image, track]);
  const paletteRef = useRef<PsychoPalette | null>(null);
  if (!paletteRef.current) paletteRef.current = paletteFromText(track);
  const viewRef = useRef({ levels, scene, intensity, active, frozen, quality });
  viewRef.current = { levels, scene, intensity, active, frozen, quality };
  // Set by the drawing effect; a change of look repaints even while nothing moves.
  const repaintRef = useRef<() => void>(() => {});
  const reconcileRef = useRef<() => void>(() => {});

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const motion = window.matchMedia("(prefers-reduced-motion: reduce)");
    let reduced = motion.matches;
    setReducedMotion(reduced);
    let visible = !document.hidden, intersecting = true, disposed = false;
    let raf: number | undefined, asked: number | undefined, shown: number | undefined;
    let painted = false, stale = false, spare: ArrayBuffer | undefined;
    let controlled = viewRef.current.quality, control = new PsychoQualityControl(controlled);
    const onScreen = () => visible && intersecting;
    const moving = () => viewRef.current.active && !viewRef.current.frozen && !reduced && onScreen();
    const painter = createPsychoPainter(picture => {
      if (disposed) return;
      const context = canvas.getContext("2d", { alpha: false });
      if (canvas.width !== picture.width || canvas.height !== picture.height) { canvas.width = picture.width; canvas.height = picture.height; }
      context?.putImageData(new ImageData(new Uint8ClampedArray(picture.pixels), picture.width, picture.height), 0, 0);
      spare = picture.pixels; painted = true;
      const now = performance.now();
      if (moving() && shown !== undefined) control.observe(picture.ms, now - shown);
      shown = moving() ? now : undefined;
      if (stale) still();
    });
    const ask = (steps: number, seconds: number) => {
      if (!painter.separate) control.confine();
      const view = viewRef.current;
      const accepted = painter.ask({ steps, seconds, spectrum: view.levels.spectrum, scene: view.scene, intensity: view.intensity,
        palette: paletteRef.current ?? paletteFromText(""), pixels: spare,
        ...psychoPictureSize(canvas.clientWidth, canvas.clientHeight, control.base) });
      if (accepted) spare = undefined;
      return accepted;
    };
    // The first still image needs music time to form; a repaint keeps the moment.
    const still = () => { stale = onScreen() && !moving() && !ask(painted ? 14 : 20, painted ? 0 : .05); };
    const stop = () => { if (raf !== undefined) window.cancelAnimationFrame(raf); raf = asked = shown = undefined; };
    const animate = (now: number) => {
      raf = undefined;
      if (!moving()) return;
      const gap = asked === undefined ? 0 : now - asked;
      // A picture still being computed is never followed by a second request.
      if ((asked === undefined || gap >= control.interval - 2) && ask(1, Math.min(100, gap) / 1000)) asked = now;
      raf = window.requestAnimationFrame(animate);
    };
    const reconcile = () => {
      if (viewRef.current.quality !== controlled) { controlled = viewRef.current.quality; control = new PsychoQualityControl(controlled); }
      if (moving()) { stale = false; if (raf === undefined) raf = window.requestAnimationFrame(animate); }
      else { stop(); if (!painted) still(); }
    };
    const repaint = () => { if (!moving()) still(); };
    repaintRef.current = repaint; reconcileRef.current = reconcile;
    const visibility = () => { visible = !document.hidden; reconcile(); };
    const motionChanged = () => { reduced = motion.matches; setReducedMotion(reduced); reconcile(); };
    const resizeObserver = new ResizeObserver(repaint);
    const visibilityObserver = new IntersectionObserver(entries => { intersecting = entries[0]?.isIntersecting ?? false; reconcile(); });
    resizeObserver.observe(canvas); visibilityObserver.observe(canvas);
    document.addEventListener("visibilitychange", visibility);
    motion.addEventListener("change", motionChanged);
    reconcile();
    return () => {
      disposed = true; repaintRef.current = reconcileRef.current = () => {};
      stop(); painter.dispose(); resizeObserver.disconnect(); visibilityObserver.disconnect();
      document.removeEventListener("visibilitychange", visibility);
      motion.removeEventListener("change", motionChanged);
    };
  }, []);

  // A pause keeps the picture and the worker; only the requests stop.
  useEffect(() => { reconcileRef.current(); }, [active, frozen, quality]);

  useEffect(() => { repaintRef.current(); }, [scene, intensity]);

  useEffect(() => {
    const media = canvasRef.current?.closest(".np-media") ?? null;
    let found = false;
    const use = (palette: PsychoPalette) => { paletteRef.current = palette; repaintRef.current(); };
    const read = () => { const palette = visibleCoverPalette(media); if (palette) { found = true; use(palette); } };
    read();
    // The cover loads by itself, late or after a retry: `load` does not bubble, but is captured.
    media?.addEventListener("load", read, true);
    const timer = window.setTimeout(() => { if (!found) use(paletteFromText(track)); }, COVER_WAIT_MS);
    return () => { window.clearTimeout(timer); media?.removeEventListener("load", read, true); };
  }, [artworkKey]);

  useEffect(() => {
    const sync = (event: StorageEvent) => {
      if (event.key === PSYCHO_PREFERENCES_KEY || event.key === null) setPreferences(parsePsychoPreferences(event.newValue));
    };
    window.addEventListener("storage", sync);
    return () => window.removeEventListener("storage", sync);
  }, []);
  const changePreferences = (patch: Partial<PsychoPreferences>) => {
    const next = { scene, quality, intensity, ...patch };
    setPreferences(next); savePsychoPreferences(next);
  };
  const pauseLabel = t(reducedMotion ? "nowPlaying.look.reducedMotion" : frozen ? "nowPlaying.look.resumeEffects" : "nowPlaying.look.pauseEffects");
  return <section className={`np-psycho-stage${compact ? " np-psycho-stage-compact" : ""}`} data-psycho-density={compact ? "compact" : "standard"} data-psycho-scene={scene} aria-label={t("nowPlaying.layouts.psycho")}>
    <canvas ref={canvasRef} aria-hidden="true" />
    <div className="np-psycho-caption"><span>{t("nowPlaying.look.psychoCaption")}</span>
      <div className="np-psycho-toolbar">
        <label><span className="sr-only">{t("nowPlaying.psycho.scene")}</span>
          <select value={scene} aria-label={t("nowPlaying.psycho.scene")} onChange={event => {
            if (PSYCHO_SCENES.some(value => value === event.target.value)) changePreferences({ scene: psychoSceneName(event.target.value) });
          }}>{PSYCHO_SCENES.map(value => <option key={value} value={value}>{t(`nowPlaying.psycho.scenes.${value}`)}</option>)}</select>
        </label>
        <label className="np-psycho-intensity"><span>{t("nowPlaying.psycho.intensity")}</span>
          <input type="range" min={PSYCHO_INTENSITY.min} max={PSYCHO_INTENSITY.max} step={PSYCHO_INTENSITY.step} value={intensity}
            aria-label={t("nowPlaying.psycho.intensity")} aria-valuetext={`${Math.round(intensity * 100)}%`}
            onChange={event => { const value = Number(event.target.value); if (Number.isFinite(value)) changePreferences({ intensity: value }); }} />
        </label>
        <label><span className="sr-only">{t("nowPlaying.psycho.quality")}</span>
          <select value={quality} aria-label={t("nowPlaying.psycho.quality")} onChange={event => {
            if (event.target.value === "auto" || event.target.value === "economy") changePreferences({ quality: event.target.value });
          }}><option value="auto">{t("nowPlaying.psycho.auto")}</option><option value="economy">{t("nowPlaying.psycho.economy")}</option></select>
        </label>
        <button type="button" onClick={() => setFrozen(value => !value)} disabled={reducedMotion || !active}
          aria-pressed={frozen} aria-label={pauseLabel} title={pauseLabel}>
          {frozen ? <Play size={14} /> : <Pause size={14} />}<span>{pauseLabel}</span>
        </button>
      </div>
    </div>
    {!active && <AnalyzerUnavailableNotice label={inactiveLabel} help={inactiveHelp} artworkTrack={artworkTrack} className="np-psycho-inactive" />}
  </section>;
};
