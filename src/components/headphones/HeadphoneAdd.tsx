import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { headphoneErrorCode, type Headphones } from "./useHeadphones";
import { headphonesService } from "../../services/headphones";
import type { HeadphoneModel } from "../../types/headphones";
import { ConfirmDialog } from "./HeadphoneDialogs";

export function HeadphoneAdd({ headphones, onAdded, onClose, onError }: { headphones: Headphones; onAdded: (id: string) => void; onClose: () => void; onError: (code: string) => void }) {
  const { t } = useTranslation();
  const { listing, edit, busy } = headphones;
  const [query, setQuery] = useState("");
  const [found, setFound] = useState<HeadphoneModel[] | null>(null);
  const [asking, setAsking] = useState<HeadphoneModel | null>(null);
  const [adding, setAdding] = useState<string | null>(null);
  const [name, setName] = useState("");
  const latest = useRef(0);
  useEffect(() => {
    const id = ++latest.current;
    if (query.trim().length < 2) { setFound(null); return; }
    const timer = setTimeout(() => {
      void headphonesService.search(query).then(
        value => { if (latest.current === id) setFound(value); },
        reason => { if (latest.current === id) onError(headphoneErrorCode(reason)); },
      );
    }, 120);
    return () => clearTimeout(timer);
  }, [query, onError]);

  const known = new Set(listing?.headphones.map(h => h.id));
  const opened = (value: Awaited<ReturnType<typeof edit>>) => {
    const added = value?.headphones.find(h => !known.has(h.id));
    if (added) onAdded(added.id);
  };
  const addModel = async (model: HeadphoneModel, allow: boolean) => {
    setAdding(model.key);
    if (!allow || await edit({ action: "allow_downloads" })) opened(await edit({ action: "add_model", key: model.key, tune_name: t("headphones.reference") }));
    setAdding(null);
  };
  const addNamed = async (document: string | null, tune: string) =>
    opened(await edit({ action: "add_named", name: name.trim(), tune_name: tune, document }));
  const importFile = async () => {
    try {
      const file = await headphonesService.pickFile();
      if (file) await addNamed(file.document, file.name || t("headphones.imported"));
    } catch (reason) { onError(headphoneErrorCode(reason)); }
  };

  return <section className="hp-panel" aria-label={t("headphones.add")} onKeyDown={event => { if (event.key === "Escape" && !asking) { event.stopPropagation(); onClose(); } }}>
    <div className="hp-row"><h3>{t("headphones.add")}</h3><button type="button" className="hp-button" onClick={onClose}>{t("headphones.close")}</button></div>
    <label className="hp-field">{t("headphones.search")}
      <input type="search" autoFocus value={query} maxLength={80} placeholder={t("headphones.searchHint")} onChange={event => setQuery(event.target.value)} />
    </label>
    <p className="hp-note">{t("headphones.downloadNotice")}</p>
    {found && <ul className="hp-results" aria-label={t("headphones.results")}>
      {found.map(model => {
        const saved = listing?.headphones.some(h => h.name === model.name && h.form === model.form);
        return <li key={model.key}>
          <span><strong>{model.name}</strong><small>{t(`headphones.form.${model.form}`)} · {t("headphones.measurements", { count: model.measurements })}</small></span>
          <button type="button" className="hp-button" disabled={saved || busy} aria-label={t("headphones.addNamed", { name: model.name })}
            onClick={() => listing?.downloads_allowed ? void addModel(model, false) : setAsking(model)}>
            {t(saved ? "headphones.alreadyAdded" : adding === model.key ? "headphones.downloading" : "headphones.addShort")}
          </button>
        </li>;
      })}
    </ul>}
    <p role="status" className="hp-note">{found && !found.length ? t("headphones.noResults") : ""}</p>
    <div className="hp-unlisted">
      <h4>{t("headphones.unlistedTitle")}</h4>
      <p className="hp-note">{t("headphones.unlisted")}</p>
      <div className="hp-actions">
        <label className="hp-field">{t("headphones.name")}<input value={name} maxLength={80} onChange={event => setName(event.target.value)} /></label>
        <button type="button" className="hp-button" disabled={!name.trim() || busy} onClick={() => void addNamed(null, t("headphones.myTaste"))}>{t("headphones.addTasteOnly")}</button>
        <button type="button" className="hp-button" disabled={!name.trim() || busy} onClick={() => void importFile()}>{t("headphones.importFile")}</button>
      </div>
    </div>
    {asking && <ConfirmDialog title={t("headphones.consentTitle")} text={t("headphones.consentText")} action={t("headphones.consentAction")}
      onClose={() => setAsking(null)} onConfirm={() => void addModel(asking, true)} />}
  </section>;
}
