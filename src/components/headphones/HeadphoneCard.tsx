import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Pencil, Trash2 } from "lucide-react";
import { headphonesService } from "../../services/headphones";
import type { Headphone, HeadphoneGraphData, TuneRef } from "../../types/headphones";
import { HeadphoneGraph } from "./HeadphoneGraph";

export function HeadphoneCard({ headphone, inUse, sounding, disabled, onUse, onOpen, onRename, onRemove }: {
  headphone: Headphone; inUse: TuneRef | null; sounding: boolean; disabled: boolean;
  onUse: (tune: string) => void; onOpen: () => void; onRename: () => void; onRemove: () => void;
}) {
  const { t } = useTranslation();
  const used = inUse?.headphone === headphone.id ? inUse.tune : null;
  const shown = headphone.tunes.find(tune => tune.id === used) ?? headphone.tunes[0];
  const [graph, setGraph] = useState<HeadphoneGraphData | null>(null);
  useEffect(() => {
    let current = true;
    void headphonesService.graph(headphone.id, shown.id).then(value => { if (current) setGraph(value); }, () => { if (current) setGraph(null); });
    return () => { current = false; };
  }, [headphone.id, shown.id, shown.preset]);
  return <article className="hp-card" data-in-use={used ? "" : undefined} aria-label={headphone.name}>
    <div className="hp-row">
      <div><h3>{headphone.name}</h3><p className="hp-note">{t("headphones.tunes", { count: headphone.tunes.length })}</p></div>
      {used && <span className="hp-badge">{t(sounding ? "headphones.inUse" : "headphones.waiting")}</span>}
    </div>
    <HeadphoneGraph data={graph} mini />
    <div className="hp-chips" role="group" aria-label={t("headphones.tunesOf", { name: headphone.name })}>
      {headphone.tunes.map(tune => <button key={tune.id} type="button" className="hp-chip" aria-pressed={tune.id === used} disabled={disabled}
        aria-label={t("headphones.useNamed", { name: tune.name })} onClick={() => { if (tune.id !== used) onUse(tune.id); }}>{tune.name}</button>)}
    </div>
    <div className="hp-row hp-card-actions">
      <button type="button" className="hp-button" onClick={onOpen} aria-label={t("headphones.openNamed", { name: headphone.name })}>{t("headphones.open")}</button>
      <span>
        <button type="button" className="hp-icon" disabled={disabled} title={t("headphones.rename")} aria-label={t("headphones.renameNamed", { name: headphone.name })} onClick={onRename}><Pencil size={16} aria-hidden="true" /></button>
        <button type="button" className="hp-icon" disabled={disabled} title={t("headphones.remove")} aria-label={t("headphones.removeNamed", { name: headphone.name })} onClick={onRemove}><Trash2 size={16} aria-hidden="true" /></button>
      </span>
    </div>
  </article>;
}
