import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { InterfaceMode } from "../utils/interfaceMode";
import { readKeepScreenOn, writeKeepScreenOn } from "../utils/keepScreenOn";

export function KeepScreenOnPreference({ interfaceMode, disabled = false }: { interfaceMode: InterfaceMode; disabled?: boolean }) {
  const { t } = useTranslation();
  // The default follows the interface mode, so it is read on every draw.
  const [, redraw] = useState(0);
  return (
    <fieldset className="settings-section" data-settings-section="keep-screen-on">
      <legend className="settings-section-title">{t("keepScreenOn.title")}</legend>
      <label className="flex max-w-2xl items-start gap-3 rounded-lg border border-[color:var(--theme-border-soft,#2B2B2B)] bg-[var(--theme-surface-base,#121212)] p-3 text-xs">
        <input type="checkbox" checked={readKeepScreenOn(interfaceMode)} disabled={disabled}
          onChange={event => { writeKeepScreenOn(event.target.checked); redraw(value => value + 1); }}
          className="mt-0.5 size-4 accent-[var(--theme-control-accent,#E5A00D)] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--theme-fg-accent,#E5A00D)]" />
        <span className="min-w-0">
          <span className="block font-semibold text-[color:var(--theme-fg-primary,#ffffff)]">{t("keepScreenOn.option")}</span>
          <span className="mt-1 block leading-relaxed text-[color:var(--theme-fg-muted,#888888)]">{t("keepScreenOn.help")}</span>
        </span>
      </label>
    </fieldset>
  );
}
