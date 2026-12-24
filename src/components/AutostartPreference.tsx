import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useTranslation } from "react-i18next";

interface Autostart { entry: "off" | "on" | "changed"; path: string; installed: boolean }

export function AutostartPreference({ disabled = false }: { disabled?: boolean }) {
  const { t } = useTranslation();
  const [status, setStatus] = useState<Autostart | null>(null);
  const [saving, setSaving] = useState(false);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let active = true;
    void invoke<Autostart>("get_autostart").then(value => { if (active) setStatus(value); })
      .catch(() => { if (active) setFailed(true); });
    return () => { active = false; };
  }, []);

  const change = async (enabled: boolean) => {
    setSaving(true);
    setFailed(false);
    try { setStatus(await invoke<Autostart>("set_autostart", { enabled })); }
    catch {
      setFailed(true);
      try { setStatus(await invoke<Autostart>("get_autostart")); } catch { /* the message above stays */ }
    }
    setSaving(false);
  };

  const note = status?.entry === "changed" ? t("autostart.changed", { path: status.path })
    : status && !status.installed ? t("autostart.notInstalled") : null;
  return (
    <fieldset className="settings-section" data-settings-section="autostart">
      <legend className="settings-section-title">{t("autostart.title")}</legend>
      <label className="flex max-w-2xl items-start gap-3 rounded-lg border border-[color:var(--theme-border-soft,#2B2B2B)] bg-[var(--theme-surface-base,#121212)] p-3 text-xs">
        <input type="checkbox" checked={status?.entry === "on"} disabled={disabled || saving || !status || note !== null}
          onChange={event => void change(event.target.checked)}
          className="mt-0.5 size-4 accent-[var(--theme-control-accent,#E5A00D)] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--theme-fg-accent,#E5A00D)]" />
        <span className="min-w-0">
          <span className="block font-semibold text-[color:var(--theme-fg-primary,#ffffff)]">{t("autostart.option")}</span>
          <span className="mt-1 block leading-relaxed text-[color:var(--theme-fg-muted,#888888)]">{t("autostart.help")}</span>
          {note && <span role="status" className="mt-1 block break-words leading-relaxed text-[color:var(--theme-fg-warning,#ffcc66)]">{note}</span>}
        </span>
      </label>
      {failed && <p role="alert" className="mt-2 max-w-2xl text-xs text-[color:var(--theme-fg-error,#f87171)]">{t("autostart.error")}</p>}
    </fieldset>
  );
}
