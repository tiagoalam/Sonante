import { useState } from "react";
import { ExternalLink, X } from "lucide-react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useTranslation } from "react-i18next";
import { officialReleaseUrl, type UpdateCheckResult } from "../services/updateChecker";

interface Props {
  update: UpdateCheckResult;
  onDismiss: () => void;
}

export function UpdateAvailableNotice({ update, onDismiss }: Props) {
  const { t } = useTranslation();
  const [opening, setOpening] = useState(false);
  const [openError, setOpenError] = useState(false);

  const openRelease = async () => {
    const url = officialReleaseUrl(update.release_tag);
    if (!url) { setOpenError(true); return; }
    setOpening(true);
    setOpenError(false);
    try { await openUrl(url); } catch { setOpenError(true); } finally { setOpening(false); }
  };

  if (!update.notification_available || !update.latest_version) return null;
  return (
    <aside role="status" aria-live="polite" aria-atomic="true"
      className="fixed left-3 right-3 top-3 z-40 mx-auto max-w-lg rounded-xl border border-[color:var(--theme-border-accent,#E5A00D)]/50 bg-[var(--theme-surface-panel,#1D1D1D)] p-4 text-sm text-[color:var(--theme-fg-primary,#ffffff)] shadow-xl sm:left-auto sm:right-5 sm:top-5 sm:mx-0">
      <div className="flex items-start gap-3">
        <div className="min-w-0 flex-1">
          <h2 className="font-semibold text-[color:var(--theme-fg-accent,#E5A00D)]">{t("updates.newVersion")}</h2>
          <p className="mt-1 text-xs leading-relaxed text-[color:var(--theme-fg-secondary,#BBBBBB)]">
            {t("updates.message", { latest: update.latest_version, installed: update.installed_version })}
          </p>
          <div className="mt-3 flex flex-wrap items-center gap-2">
            <button type="button" onClick={() => void openRelease()} disabled={opening}
              className="inline-flex min-h-9 items-center gap-2 rounded-lg bg-[var(--theme-control-accent,#E5A00D)] px-3 py-2 text-xs font-semibold text-[color:var(--theme-control-on-accent,#000)] hover:brightness-110 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--theme-fg-accent,#E5A00D)] disabled:opacity-60">
              {t("updates.viewRelease")} <ExternalLink size={13} aria-hidden="true" />
            </button>
            <button type="button" onClick={onDismiss}
              className="min-h-9 rounded-lg px-3 py-2 text-xs text-[color:var(--theme-fg-secondary,#BBBBBB)] hover:bg-[var(--theme-surface-raised,#252525)] hover:text-[color:var(--theme-fg-primary,#ffffff)] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--theme-fg-accent,#E5A00D)]">
              {t("updates.later")}
            </button>
          </div>
          {openError && <p role="alert" className="mt-2 text-xs text-[color:var(--theme-fg-error,#f87171)]">{t("updates.releaseOpenError")}</p>}
        </div>
        <button type="button" onClick={onDismiss} aria-label={t("updates.dismiss")}
          className="shrink-0 rounded-md p-1 text-[color:var(--theme-fg-secondary,#BBBBBB)] hover:bg-[var(--theme-surface-raised,#252525)] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--theme-fg-accent,#E5A00D)]">
          <X size={16} aria-hidden="true" />
        </button>
      </div>
    </aside>
  );
}
