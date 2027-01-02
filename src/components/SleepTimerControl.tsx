import React, { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { Clock3, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { sleepTimer } from "../services/sleepTimer";
import { remainingSleepMinutes, type SleepChoice } from "../utils/sleepTimer";
import "./sleepTimer.css";
export const SleepTimerControl: React.FC<{ compact?: boolean; disabled?: boolean }> = ({ compact = false, disabled = false }) => {
  const { t } = useTranslation();
  const view = useSyncExternalStore(sleepTimer.subscribe, sleepTimer.getSnapshot, sleepTimer.getSnapshot);
  const [now, setNow] = useState(() => performance.now());
  const menu = useRef<HTMLDetailsElement>(null);
  const active = view.timer?.phase === "armed";
  const failed = view.error || view.timer?.phase === "failed";
  useEffect(() => {
    if (disabled) return;
    const visible = () => { if (!document.hidden) { setNow(performance.now()); void sleepTimer.refresh(); } };
    const outside = (event: PointerEvent) => { if (menu.current?.open && !menu.current.contains(event.target as Node)) menu.current.open = false; };
    document.addEventListener("pointerdown", outside);
    document.addEventListener("visibilitychange", visible);
    let interval: number | undefined;
    if (active) interval = window.setInterval(() => { if (!document.hidden) setNow(performance.now()); }, 1000);
    return () => { window.clearInterval(interval); document.removeEventListener("visibilitychange", visible); document.removeEventListener("pointerdown", outside); };
  }, [active, disabled]);
  const change = (choice: SleepChoice) => { if (disabled) return; if (menu.current) menu.current.open = false; void sleepTimer.change(choice); };
  const minutes = remainingSleepMinutes(view, Math.max(now, view.receivedAt));
  const until = active ? view.timer?.until : null;
  const failure = view.error === "nothing" ? t("sleepTimer.nothing") : t("sleepTimer.error");
  return <div data-player-action={compact ? "timer" : undefined} inert={disabled || undefined} aria-disabled={disabled || undefined} className={`sleep-timer${compact ? " sleep-timer-compact" : ""}${active ? " sleep-timer-active" : ""}`}>
    <details ref={menu} onKeyDown={event => { if (event.key === "Escape" && menu.current?.open) { event.preventDefault(); event.stopPropagation(); menu.current.open = false; menu.current.querySelector("summary")?.focus(); } }}>
      <summary className={compact && active ? "sleep-timer-summary-active" : undefined} title={t("sleepTimer.title")} aria-label={until ? t(`sleepTimer.until.${until}`) : active ? t("sleepTimer.remaining", { count: minutes }) : t("sleepTimer.title")}><Clock3 size={17} />{until ? <span>{t(`sleepTimer.short.${until}`)}</span> : active && <span>{minutes > 0 ? compact ? `${minutes}m` : `${minutes} min` : t("sleepTimer.stopping")}</span>}{failed && <span className="sleep-timer-dot" aria-label={failure} />}</summary>
      <div className="sleep-timer-menu"><strong>{t("sleepTimer.title")}</strong><p>{t("sleepTimer.help")}</p>
        {([15, 30, 60] as const).map(minutes => <button type="button" key={minutes} disabled={view.changing || !view.timer} onClick={() => change(minutes)}>{t("sleepTimer.option", { count: minutes })}</button>)}
        {view.timer?.until !== undefined && (["track", "disc"] as const).map(end => <button type="button" key={end} aria-pressed={until === end} disabled={view.changing} onClick={() => change(end)}>{t(`sleepTimer.until.${end}`)}</button>)}
        {(active || failed) && <button type="button" disabled={view.changing} onClick={() => change(null)}>{t(active ? "sleepTimer.cancel" : "sleepTimer.dismiss")}</button>}
        {failed && <p role="alert">{failure}</p>}
      </div>
    </details>
    {active && <button type="button" className="sleep-timer-cancel" disabled={view.changing} onClick={() => change(null)} aria-label={t("sleepTimer.cancel")} title={t("sleepTimer.cancel")}><X size={13} /></button>}
  </div>;
};
