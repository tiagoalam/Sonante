import { useEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { Dices, LoaderCircle, Play } from "lucide-react";
import { useTranslation } from "react-i18next";
import { beginPlaybackIntent, isPlaybackSuperseded, type PlaybackIntent } from "../utils/playbackIntent";
import { logError } from "../utils/frontendDiagnostics";

export interface SurprisePick { id: string; title: string; artist: string; cover: ReactNode; play: (intent: PlaybackIntent) => Promise<unknown> }

/** What was drawn last in each list, so that closing the card does not bring it back. */
const drawn = new Map<string, string>();

/** The button and its card. Drawing only reads; nothing plays or enters the queue before "Play". */
export function SurpriseAlbum({ scope, draw, disabled = false, playable = true, compact = false }: {
  /** Names the list the records come from: the source and, inside one, the genre. */
  scope: string;
  draw: (last: string | null) => Promise<SurprisePick | null>;
  disabled?: boolean; playable?: boolean; compact?: boolean;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [pick, setPick] = useState<SurprisePick | null>(null);
  const [state, setState] = useState<"drawing" | "ready" | "none" | "failed" | "playFailed" | "playing">("ready");
  const request = useRef(0);
  const trigger = useRef<HTMLButtonElement>(null);
  const card = useRef<HTMLDivElement>(null);
  const close = () => { request.current++; setOpen(false); setPick(null); trigger.current?.focus(); };
  useEffect(() => () => { request.current++; }, []);
  useEffect(() => { if (open) close(); }, [scope]);
  useEffect(() => { if (open) card.current?.focus(); }, [open]);
  const next = async () => {
    const own = ++request.current;
    setOpen(true); setState("drawing");
    try {
      const result = await draw(drawn.get(scope) ?? null);
      if (request.current !== own) return;
      if (result) drawn.set(scope, result.id);
      setPick(result); setState(result ? "ready" : "none");
    } catch (error) {
      if (request.current !== own) return;
      logError("local.album-play", error);
      setPick(null); setState("failed");
    }
  };
  const play = async () => {
    if (!pick || !playable) return;
    const own = request.current, intent = beginPlaybackIntent();
    setState("playing");
    try { await pick.play(intent); if (request.current === own) close(); }
    catch (error) {
      if (request.current !== own) return;
      if (isPlaybackSuperseded(error) || !await intent.confirmCurrent()) { setState("ready"); return; }
      logError("local.album-play", error);
      setState("playFailed");
    }
  };
  const busy = state === "drawing" || state === "playing";
  return <>
    <button ref={trigger} type="button" disabled={disabled} onClick={() => void next()} aria-label={t("surprise.button")} title={t("surprise.button")}
      className={compact ? "appliance-explore-icon-button" : "inline-flex shrink-0 items-center gap-2 rounded-lg border border-[color:var(--theme-border-soft,#383838)] px-3 py-2 text-xs font-semibold hover:bg-[var(--theme-surface-raised,#252525)] disabled:opacity-40"}>
      <Dices size={compact ? 20 : 15} aria-hidden="true" />{!compact && t("surprise.button")}
    </button>
    {open && createPortal(<div className="fixed inset-0 z-[90] flex items-center justify-center bg-black/70 p-4" onClick={close}>
      <div ref={card} role="dialog" aria-modal="true" aria-label={t("surprise.button")} tabIndex={-1} onClick={event => event.stopPropagation()}
        onKeyDown={event => { if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); close(); } }}
        className="flex max-h-full w-full max-w-xs flex-col gap-3 overflow-y-auto rounded-2xl border border-[color:var(--theme-border-soft,#383838)] bg-[var(--theme-surface-panel,#191919)] p-5 text-center text-[color:var(--theme-fg-primary,#eee)] shadow-2xl">
        {pick && <>
          <div key={pick.id} className="mx-auto aspect-square w-full max-w-[min(16rem,42vh)] shrink-0 overflow-hidden rounded-xl bg-[var(--theme-surface-raised,#242424)] [&_img]:h-full [&_img]:w-full [&_img]:object-cover">{pick.cover}</div>
          <div className="min-w-0"><p className="break-words text-sm font-bold">{pick.title}</p><p className="mt-1 break-words text-xs text-[color:var(--theme-fg-secondary,#aaa)]">{pick.artist}</p></div>
        </>}
        {state === "drawing" && <p role="status" className="flex items-center justify-center gap-2 text-sm"><LoaderCircle size={16} className="animate-spin" />{t("surprise.drawing")}</p>}
        {state === "none" && <p role="status" className="text-sm">{t("surprise.none")}</p>}
        {(state === "failed" || state === "playFailed") && <p role="alert" className="text-xs text-[color:var(--theme-fg-error,#f99)]">{t(`surprise.${state}`)}</p>}
        <div className="flex flex-wrap justify-center gap-2">
          {pick && <button type="button" disabled={busy || !playable} onClick={() => void play()} className="inline-flex items-center gap-2 rounded-lg bg-[var(--theme-control-accent,#E5A00D)] px-4 py-2 text-xs font-bold text-[color:var(--theme-control-on-accent,#000)] disabled:opacity-40"><Play size={14} fill="currentColor" />{t("surprise.play")}</button>}
          <button type="button" disabled={busy} onClick={() => void next()} className="rounded-lg border border-[color:var(--theme-border-soft,#383838)] px-4 py-2 text-xs font-semibold disabled:opacity-40">{t("surprise.again")}</button>
          <button type="button" onClick={close} className="rounded-lg px-4 py-2 text-xs font-semibold text-[color:var(--theme-fg-secondary,#aaa)]">{t("surprise.close")}</button>
        </div>
      </div>
    </div>, document.body)}
  </>;
}
