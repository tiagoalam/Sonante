import { useEffect, useId, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useTranslation } from "react-i18next";

/** Off from the factory. Kept by the backend: it is what continues the queue. */
export function ContinueSimilarSetting() {
  const { t } = useTranslation();
  const id = useId();
  const [enabled, setEnabled] = useState<boolean | null>(null);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    let mounted = true;
    void invoke<boolean>("get_continue_similar").then(value => { if (mounted) setEnabled(value === true); })
      .catch(() => { if (mounted) setFailed(true); });
    return () => { mounted = false; };
  }, []);
  const change = async (next: boolean) => {
    setBusy(true); setFailed(false);
    try { setEnabled(await invoke<boolean>("set_continue_similar", { enabled: next })); }
    catch { setFailed(true); }
    finally { setBusy(false); }
  };
  return <fieldset data-settings-section="continue-similar" className="settings-section" aria-describedby={`${id}-help`}>
    <legend className="settings-section-title">{t("continueSimilar.title")}</legend>
    <label className="flex items-center gap-2 text-xs">
      <input type="checkbox" className="accent-[var(--theme-control-accent,#E5A00D)]" checked={enabled ?? false}
        disabled={busy || enabled === null} onChange={event => void change(event.target.checked)} />
      {t("continueSimilar.enable")}
    </label>
    <p id={`${id}-help`} className="text-xs leading-relaxed text-[color:var(--theme-fg-muted,#aaaaaa)]">{t("continueSimilar.help")}</p>
    {failed && <p role="alert" className="text-xs text-[color:var(--theme-fg-accent,#E5A00D)]">{t("continueSimilar.failed")}</p>}
  </fieldset>;
}
