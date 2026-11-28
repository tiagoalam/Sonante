import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { updateCheckerService } from "../services/updateChecker";

interface Props { disabled?: boolean }

export function UpdateCheckPreference({ disabled = false }: Props) {
  const { t } = useTranslation();
  const [enabled, setEnabled] = useState(true);
  const [loaded, setLoaded] = useState(false);
  const [saving, setSaving] = useState(false);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let active = true;
    void updateCheckerService.getSettings().then(settings => {
      if (active) { setEnabled(settings.auto_check_enabled); setLoaded(true); }
    }).catch(() => {
      if (active) { setFailed(true); setLoaded(true); }
    });
    return () => { active = false; };
  }, []);

  const change = async (next: boolean) => {
    setSaving(true);
    setFailed(false);
    try {
      const settings = await updateCheckerService.setEnabled(next);
      setEnabled(settings.auto_check_enabled);
    } catch {
      setFailed(true);
    } finally { setSaving(false); }
  };

  return (
    <fieldset className="settings-section" data-settings-section="updates">
      <legend className="settings-section-title">{t("updates.preferencesTitle")}</legend>
      <label className="flex max-w-2xl items-start gap-3 rounded-lg border border-[color:var(--theme-border-soft,#2B2B2B)] bg-[var(--theme-surface-base,#121212)] p-3 text-xs">
        <input type="checkbox" checked={enabled} disabled={disabled || saving || !loaded}
          onChange={event => void change(event.target.checked)}
          className="mt-0.5 size-4 accent-[var(--theme-control-accent,#E5A00D)] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--theme-fg-accent,#E5A00D)]" />
        <span className="min-w-0">
          <span className="block font-semibold text-[color:var(--theme-fg-primary,#ffffff)]">{t("updates.preference")}</span>
          <span className="mt-1 block leading-relaxed text-[color:var(--theme-fg-muted,#888888)]">{t("updates.privacy")}</span>
        </span>
      </label>
      {failed && <p role="alert" className="mt-2 max-w-2xl text-xs text-[color:var(--theme-fg-error,#f87171)]">{t("updates.preferenceError")}</p>}
    </fieldset>
  );
}
