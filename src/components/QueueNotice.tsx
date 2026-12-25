import { useSyncExternalStore } from "react";
import { X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { queueNotice } from "../utils/queueNotice";

const toast = "pointer-events-auto flex max-w-[min(36rem,calc(100vw-2rem))] items-center gap-3 rounded-lg border border-[color:var(--theme-border-soft,#444444)] bg-[var(--theme-surface-panel,#181818)] px-4 py-2.5 text-sm text-[color:var(--theme-fg-primary,#e0e0e0)] shadow-2xl";

/** Mounted once, just above the player. The anchor has no height, so no screen moves. */
export function QueueNotice() {
  const { t } = useTranslation();
  const { added, error } = useSyncExternalStore(queueNotice.subscribe, queueNotice.snapshot, queueNotice.snapshot);
  return <div className="relative z-[70] h-0 shrink-0" data-queue-notice>
    <div className="pointer-events-none absolute inset-x-0 bottom-2 flex flex-col items-center gap-2">
      {error && <div role="alert" className={toast}>
        <span>{error === "receiver" ? t("queueActions.receiver") : error === "uncertain" ? t("queueActions.uncertain") : error === "persistence" ? t("queueActions.persistence") : t("queueActions.failed")}</span>
        <button type="button" onClick={() => queueNotice.dismiss()} aria-label={t("queueActions.dismiss")} title={t("queueActions.dismiss")}
          className="-my-1 -mr-2 flex size-9 shrink-0 items-center justify-center rounded-md text-[color:var(--theme-fg-muted,#999999)] hover:bg-[var(--theme-surface-hover,#333333)]"><X size={16} aria-hidden="true" /></button>
      </div>}
      {added && <div role="status" className={toast}>{t("queueActions.added", { count: added.count })}</div>}
    </div>
  </div>;
}
