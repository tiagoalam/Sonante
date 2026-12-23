import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Check } from "lucide-react";
import type { TrialStep, TrialView } from "../../types/headphones";
import { formatEqNumber } from "../eqNumbers";
import { CLEAR_PREFERENCE, freeName } from "../../utils/headphones";
import { NameDialog } from "./HeadphoneDialogs";

/** Six rounds without saying what plays. The screen itself does not know it until the end. */
export function BlindTest({ view, pending, playing, first, second, names, onStep, onSave, onRepeat, onClose }: {
  view: TrialView; pending: boolean; playing: boolean; first: string; second: string; names: string[];
  onStep: (step: TrialStep) => void; onSave: (name: string) => Promise<boolean>; onRepeat: () => void; onClose: () => void;
}) {
  const { t, i18n } = useTranslation();
  const language = i18n?.resolvedLanguage ?? i18n?.language ?? "en";
  const title = useRef<HTMLHeadingElement>(null);
  const [naming, setNaming] = useState(false);
  const { outcome } = view;
  const taste = view.kind === "taste";
  useEffect(() => { title.current?.focus(); }, [outcome]);
  const db = (value: number) => `${value > 0 ? "+" : ""}${formatEqNumber(value, 1, language)} ${t("equalizer.dbUnit")}`;

  if (outcome) {
    const { none } = outcome;
    const most = Math.max(outcome.first, outcome.second);
    const winner = outcome.first === outcome.second ? null : outcome.first > outcome.second ? first : second;
    const loser = winner === first ? second : first;
    const result = taste
      ? none === view.rounds ? t("headphones.trial.tasteNone") : t("headphones.trial.tasteResult", { bass: db(outcome.taste?.taste.bass_db ?? 0), treble: db(outcome.taste?.taste.treble_db ?? 0) })
      : none === view.rounds ? t("headphones.trial.noneHeard")
        : !winner ? t("headphones.trial.tie")
          : t(most >= CLEAR_PREFERENCE ? "headphones.trial.clear" : "headphones.trial.unclear", { name: winner, count: most, rounds: view.rounds });
    return <section className="hp-blind" aria-label={t(`headphones.trial.${view.kind}`)}>
      <h2 ref={title} tabIndex={-1}>{t("headphones.trial.result")}</h2>
      <p className="hp-verdict" data-trial-result>{result}</p>
      {!taste && <ul className="hp-votes">
        <li><span>{winner ?? first}</span><strong>{winner ? most : outcome.first}</strong></li>
        <li><span>{winner ? loser : second}</span><strong>{winner ? Math.min(outcome.first, outcome.second) : outcome.second}</strong></li>
        <li><span>{t("headphones.trial.noDifference")}</span><strong>{none}</strong></li>
      </ul>}
      <p className="hp-note">{t(taste ? "headphones.trial.tasteNote" : most >= CLEAR_PREFERENCE ? most === view.rounds ? "headphones.trial.chanceSix" : "headphones.trial.chanceFive" : "headphones.trial.unclearNote")}</p>
      <div className="hp-actions">
        {taste && none < view.rounds && <button type="button" className="hp-primary" onClick={() => setNaming(true)}>{t("headphones.trial.save")}</button>}
        <button type="button" className="hp-button" disabled={pending} onClick={onRepeat}>{t("headphones.trial.repeat")}</button>
        <button type="button" className="hp-button" onClick={onClose}>{t("headphones.trial.back")}</button>
      </div>
      {naming && <NameDialog title={t("headphones.trial.save")} value={freeName(t("headphones.myTaste"), names)} action={t("headphones.create")} onClose={() => setNaming(false)}
        onConfirm={name => void onSave(name)} />}
    </section>;
  }

  // Never `disabled`: the focus must stay where it is while the sound changes.
  const waits = pending || !playing;
  const answers = !waits && view.heard[0] && view.heard[1];
  return <section className="hp-blind" aria-label={t(`headphones.trial.${view.kind}`)} onKeyDown={event => { if (event.key === "Escape") { event.preventDefault(); onClose(); } }}>
    <ol className="hp-rounds" aria-hidden="true">{Array.from({ length: view.rounds }, (_, i) => <li key={i} data-done={i < view.round - 1 || undefined} data-now={i === view.round - 1 || undefined} />)}</ol>
    <h2 ref={title} tabIndex={-1}>{t(taste ? "headphones.trial.tasteQuestion" : "headphones.trial.question")}</h2>
    <p className="hp-note">{t("headphones.trial.round", { round: view.round, rounds: view.rounds })}</p>
    <div className="hp-sounds">{([1, 2] as const).map(sound => <div key={sound} className="hp-sound" role="group" aria-label={t("headphones.trial.sound", { sound })} data-playing={view.sound === sound || undefined}>
      <h3>{t("headphones.trial.sound", { sound })}</h3>
      <button type="button" className="hp-button" aria-disabled={waits} aria-pressed={view.sound === sound} onClick={() => { if (!waits) onStep({ action: "hear", sound }); }}>
        {view.sound === sound && <Check size={16} aria-hidden="true" />}{t(view.sound === sound ? "headphones.trial.hearing" : "headphones.trial.hear")}</button>
      <button type="button" className="hp-primary" aria-disabled={!answers} onClick={() => { if (answers) onStep({ action: "answer", choice: sound }); }}>{t("headphones.trial.prefer")}</button>
    </div>)}</div>
    <div className="hp-actions hp-blind-actions">
      <button type="button" className="hp-button" aria-disabled={!answers} onClick={() => { if (answers) onStep({ action: "answer", choice: 0 }); }}>{t("headphones.trial.none")}</button>
      <button type="button" className="hp-button" onClick={onClose}>{t("headphones.trial.exit")}</button>
    </div>
    <p className="hp-note" role="status">{t(!playing ? "headphones.trial.paused" : view.heard[0] && view.heard[1] ? "headphones.trial.playingNow" : "headphones.trial.hearBoth", { sound: view.sound })}</p>
  </section>;
}
