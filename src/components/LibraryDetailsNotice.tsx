import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { listen } from "@tauri-apps/api/event";
import { sqliteLibrary, type LibraryDetails } from "../services/sqliteLibrary";
import { logError } from "../utils/frontendDiagnostics";

/** Shown only while bit depth and composers are still being read. */
export function LibraryDetailsNotice() {
  const [details, setDetails] = useState<LibraryDetails | null>(null);
  useEffect(() => {
    let current = true, unlisten: (() => void) | undefined;
    const receive = (next: LibraryDetails) => { if (current) setDetails(next); };
    void listen<LibraryDetails>("sqlite-library-details", event => receive(event.payload))
      .then(stop => { if (current) unlisten = stop; else stop(); })
      .then(() => sqliteLibrary.details()).then(receive)
      .catch(error => logError("sqlite-library.details", error));
    return () => { current = false; unlisten?.(); };
  }, []);
  if (!details || details.phase === "idle") return null;
  return <LibraryDetailsPanel details={details} onPause={paused => {
    void sqliteLibrary.pauseDetails(paused).then(setDetails).catch(error => logError("sqlite-library.details", error));
  }} />;
}

export function LibraryDetailsPanel({ details, onPause }: { details: LibraryDetails; onPause: (paused: boolean) => void }) {
  const { t, i18n } = useTranslation();
  const number = (value: number) => value.toLocaleString(i18n.resolvedLanguage), paused = details.phase === "paused";
  return <div role="note" data-library-details className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-[color:var(--theme-border-soft,#2B2B2B)] bg-[var(--theme-surface-base,#121212)] p-2.5 text-[11px] text-[color:var(--theme-fg-secondary,#999)]">
    <div className="min-w-0 flex-1 space-y-1">
      <p className="font-semibold text-[color:var(--theme-fg-primary,#fff)]">{t(`sqliteLibrary.details.${details.phase}`, { done: number(details.done), total: number(details.total) })}</p>
      <p>{t("sqliteLibrary.details.help")}</p>
    </div>
    <button type="button" onClick={() => onPause(!paused)}
      className="shrink-0 rounded-lg border border-[color:var(--theme-border-soft,#383838)] px-3 py-1.5 font-medium text-[color:var(--theme-fg-primary,#fff)] hover:bg-[var(--theme-surface-raised,#1e1e1e)]">
      {t(paused ? "sqliteLibrary.details.continue" : "sqliteLibrary.details.pause")}
    </button>
  </div>;
}
