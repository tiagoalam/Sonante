import { useCallback, useState } from "react";
import { useTranslation } from "react-i18next";
import { Plus } from "lucide-react";
import type { DspPhase } from "../../types/equalizer";
import type { Headphones } from "./useHeadphones";
import type { TrialKind } from "../../types/headphones";
import { HeadphoneAdd } from "./HeadphoneAdd";
import { HeadphoneCard } from "./HeadphoneCard";
import { ConfirmDialog, NameDialog } from "./HeadphoneDialogs";
import { HeadphoneRoom } from "./HeadphoneRoom";
import "./headphones.css";

export function HeadphonesTab({ headphones, active, playing, trial, phase, transitioning, onTrial, onFineTune }: {
  headphones: Headphones; active: boolean; /** A song is really passing through the Shared EQ. */ playing: boolean; trial: string | null; phase: DspPhase | null; transitioning: boolean; onTrial: (kind: TrialKind | null) => void;
  onFineTune: (headphone: string, tune: string) => Promise<string | null>;
}) {
  const { t } = useTranslation();
  const { listing, error, busy, edit, reload, clearError } = headphones;
  const [open, setOpen] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
  const [dialog, setDialog] = useState<{ kind: "rename" | "remove"; id: string } | null>(null);
  const [localError, setLocalError] = useState<string | null>(null);
  const problem = localError ?? error;
  const room = listing?.headphones.find(h => h.id === open);
  const target = listing?.headphones.find(h => h.id === dialog?.id);
  const report = useCallback((code: string) => setLocalError(code), []);
  return <div className="hp-tab">
    {problem && <div role="alert" className="hp-error"><div><p>{t(`headphones.errors.${problem}`, { defaultValue: t("headphones.errors.HEADPHONES_FAILED") })}</p>
      <details><summary>{t("equalizer.technicalDetails")}</summary><code>{problem}</code></details></div>
      <button type="button" className="hp-button" onClick={() => { setLocalError(null); clearError(); void reload(); }}>{t("equalizer.reload")}</button></div>}
    {!listing ? !problem && <p className="hp-note">{t("headphones.loading")}</p>
      : room ? <HeadphoneRoom key={room.id} headphone={room} headphones={headphones} active={active} playing={playing} trial={trial} phase={phase} transitioning={transitioning} onTrial={onTrial} onBack={() => setOpen(null)} onError={report}
        onFineTune={(headphone, tune) => void onFineTune(headphone, tune).then(code => { if (code) report(code); })} />
      : <>
        <div className="hp-row"><div><h2>{t("headphones.title")}</h2><p className="hp-note">{t("headphones.subtitle")}</p></div>
          {!adding && <button type="button" className="hp-primary" onClick={() => setAdding(true)}><Plus size={16} aria-hidden="true" />{t("headphones.add")}</button>}</div>
        {adding && <HeadphoneAdd headphones={headphones} onError={report} onClose={() => setAdding(false)} onAdded={id => { setAdding(false); setOpen(id); }} />}
        {!listing.headphones.length && !adding && <p className="hp-empty">{t("headphones.empty")}</p>}
        <div className="hp-cards">{listing.headphones.map(h => <HeadphoneCard key={h.id} headphone={h} inUse={listing.in_use} sounding={active} disabled={busy || transitioning}
          onUse={tune => void edit({ action: "use", headphone: h.id, tune })} onOpen={() => setOpen(h.id)}
          onRename={() => setDialog({ kind: "rename", id: h.id })} onRemove={() => setDialog({ kind: "remove", id: h.id })} />)}</div>
        {listing.headphones.length > 0 && <ul className="hp-legend">
          <li><i data-line="without" />{t("headphones.legend.without")}</li><li><i data-line="with" />{t("headphones.legend.with")}</li><li><i data-line="target" />{t("headphones.legend.target")}</li></ul>}
        <p className="hp-note">{t("headphones.credits")}</p>
      </>}
    {dialog?.kind === "rename" && target && <NameDialog title={t("headphones.renameHeadphone")} value={target.name} action={t("headphones.rename")} onClose={() => setDialog(null)}
      onConfirm={name => void edit({ action: "rename_headphone", headphone: target.id, name })} />}
    {dialog?.kind === "remove" && target && <ConfirmDialog title={t("headphones.removeTitle", { name: target.name })}
      text={t(listing?.in_use?.headphone === target.id ? "headphones.removeAllUsedText" : "headphones.removeAllText")} action={t("headphones.remove")}
      onClose={() => setDialog(null)} onConfirm={() => void edit({ action: "remove_headphone", headphone: target.id })} />}
  </div>;
}
