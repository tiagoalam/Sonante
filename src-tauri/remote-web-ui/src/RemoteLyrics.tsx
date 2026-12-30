import { useEffect, useRef, useState } from "react";
import { activeLrcEventIndex, lyricsPosition } from "../../../src/utils/lrcPlayback.ts";
import { lyricsView, type LyricsMessage, type LyricsView } from "./remoteLyrics.ts";

export type LyricsCopy = Record<`lyrics_${LyricsMessage}`, string>
  & Record<"lyricsLoading" | "lyricsInstrumental" | "lyricsOnline" | "lyricsLocal" | "lyricsFollow" | "lyricsRetry", string>;

export function RemoteLyrics({ load, track, elapsed, playing, soundDelayMs = 0, ageMs = 0, t }: {
  load: (signal: AbortSignal) => Promise<unknown>;
  /** Changes with the current track: the lyrics are read again. */
  track: string;
  elapsed: number;
  /** How far `elapsed` runs ahead of the sound, and how old it was when it arrived. */
  soundDelayMs?: number;
  ageMs?: number;
  playing: boolean;
  t: LyricsCopy;
}) {
  const [state, setState] = useState<{ track: string; view: LyricsView } | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [following, setFollowing] = useState(true);
  const [now, setNow] = useState(() => Date.now());
  // The age counts while the music plays: the player has moved on since that observation.
  const seen = () => ({ elapsed, at: Date.now() - (playing ? ageMs : 0) });
  const observed = useRef({ ...seen(), playing });
  // Resuming restarts the count too: the first reading may still carry the elapsed of the pause.
  if (observed.current.elapsed !== elapsed || (playing && !observed.current.playing)) observed.current = { ...seen(), playing };
  observed.current.playing = playing;
  const loader = useRef(load);
  loader.current = load;
  const container = useRef<HTMLDivElement>(null);
  const activeLine = useRef<HTMLParagraphElement>(null);
  const retried = useRef("");

  useEffect(() => {
    const controller = new AbortController();
    let timer: number | undefined;
    setState(null);
    setFollowing(true);
    void loader.current(controller.signal).then((raw) => {
      if (controller.signal.aborted) return;
      const view = lyricsView(raw) ?? { kind: "message" as const, message: "read_error" as const };
      // The PC saw the track change while it answered: ask once more.
      if (view.kind === "message" && view.message === "changed" && retried.current !== track) {
        retried.current = track;
        timer = window.setTimeout(() => setAttempt((value) => value + 1), 1200);
        return;
      }
      setState({ track, view });
    }).catch(() => {
      if (!controller.signal.aborted) setState({ track, view: { kind: "message", message: "offline" } });
    });
    return () => { controller.abort(); window.clearTimeout(timer); };
  }, [track, attempt]);

  const view = state?.track === track ? state.view : null;
  const parsed = view?.kind === "text" ? view.parsed : null;
  const synchronized = parsed?.kind === "synchronized" ? parsed : null;
  useEffect(() => {
    if (!synchronized || !playing) return;
    const timer = window.setInterval(() => setNow(Date.now()), 250);
    return () => window.clearInterval(timer);
  }, [synchronized, playing]);
  const active = synchronized
    ? activeLrcEventIndex(synchronized, lyricsPosition(observed.current.elapsed, observed.current.at, now, playing, soundDelayMs)) : null;

  useEffect(() => {
    const line = activeLine.current, box = container.current;
    if (!following || !line || !box) return;
    const reduced = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;
    const top = box.scrollTop + line.getBoundingClientRect().top - box.getBoundingClientRect().top
      - box.clientHeight / 2 + line.clientHeight / 2;
    box.scrollTo({ top, behavior: reduced ? "auto" : "smooth" });
  }, [active, following]);

  if (!view) return <p className="lyrics-state" role="status">{t.lyricsLoading}</p>;
  if (view.kind === "instrumental") return <p className="lyrics-state" role="status">{t.lyricsInstrumental}</p>;
  if (view.kind === "message") {
    return <div className="lyrics-state">
      <p role="status">{t[`lyrics_${view.message}`]}</p>
      {["offline", "service", "read_error", "changed"].includes(view.message)
        ? <button type="button" onClick={() => setAttempt((value) => value + 1)}>{t.lyricsRetry}</button> : null}
    </div>;
  }
  const pause = () => { if (synchronized) setFollowing(false); };
  return <>
    <p className="lyrics-credit">{view.online ? t.lyricsOnline : t.lyricsLocal}</p>
    <div className="lyrics-text" ref={container} tabIndex={0} onTouchStart={pause} onWheel={pause} onPointerDown={pause}>
      {view.parsed.kind === "plain" ? view.parsed.text : view.parsed.events.map((event, index) =>
        <p key={event.order} ref={index === active ? activeLine : null} className={index === active ? "is-active" : undefined}
          aria-current={index === active ? "true" : undefined}>{event.text || "\u00a0"}</p>)}
    </div>
    {synchronized && !following ? <button type="button" onClick={() => setFollowing(true)}>{t.lyricsFollow}</button> : null}
  </>;
}
