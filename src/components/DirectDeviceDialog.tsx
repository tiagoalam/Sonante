import { useEffect, useId, useRef, useState, useSyncExternalStore } from "react";
import { useTranslation } from "react-i18next";
import {
  getDirectDevicePromptSnapshot,
  respondToDirectDevicePrompt,
  subscribeDirectDevicePrompt,
} from "../utils/directDevicePrompt";

// Asks which present device Direct should use when the saved endpoint is absent.
// The choice only feeds the same consent + transactional Save as every route change.
export function DirectDeviceDialog() {
  const { t } = useTranslation();
  const id = useId();
  const dialog = useRef<HTMLDialogElement>(null);
  const state = useSyncExternalStore(subscribeDirectDevicePrompt, getDirectDevicePromptSnapshot, getDirectDevicePromptSnapshot);
  const [selected, setSelected] = useState("");

  useEffect(() => {
    const element = dialog.current;
    if (!element) return;
    if (state.open && !element.open) element.showModal();
    else if (!state.open && element.open) element.close();
    if (state.open) setSelected(state.devices.find(device => device.id === state.current)?.id ?? state.devices[0]?.id ?? "");
  }, [state.open]);

  return <dialog ref={dialog} aria-labelledby={`${id}-title`} aria-describedby={`${id}-description`}
    onCancel={event => { event.preventDefault(); respondToDirectDevicePrompt(null); }}
    className="m-auto w-[min(92vw,28rem)] rounded-2xl border border-[color:var(--theme-border-soft,#333333)] bg-[var(--theme-surface-panel,#1B1C1F)] p-5 text-[color:var(--theme-fg-primary,#ffffff)] shadow-2xl backdrop:bg-black/65">
    {state.open && <>
      <h2 id={`${id}-title`} className="text-base font-bold">{t("player.directDeviceTitle")}</h2>
      <p id={`${id}-description`} className="mt-3 text-sm leading-relaxed text-[color:var(--theme-fg-secondary,#BBBBBB)]">
        {t(state.devices.length ? "player.directDeviceDescription" : "player.directDeviceNone")}
      </p>
      {state.devices.length > 0 && <select aria-label={t("settings.alsaDevice")} value={selected} autoFocus
        onChange={event => setSelected(event.target.value)}
        className="mt-3 w-full cursor-pointer rounded-lg border border-[color:var(--theme-border-soft,#333333)] bg-[var(--theme-surface-base,#121212)] px-3 py-2 text-sm text-[color:var(--theme-fg-primary,#ffffff)] outline-none focus:border-[color:var(--theme-border-accent,#E5A00D)]">
        {state.devices.map(device => <option key={device.id} value={device.id}>{device.name}</option>)}
      </select>}
      <div className="mt-5 flex justify-end gap-2">
        <button type="button" onClick={() => respondToDirectDevicePrompt(null)}
          className="rounded-lg border border-[color:var(--theme-border-soft,#444444)] px-4 py-2 text-xs font-semibold hover:bg-[var(--theme-surface-hover,#292929)]">
          {t("player.directDeviceCancel")}
        </button>
        {state.devices.length > 0 && <button type="button" disabled={!selected} onClick={() => respondToDirectDevicePrompt(selected)}
          className="rounded-lg bg-[var(--theme-control-accent,#E5A00D)] px-4 py-2 text-xs font-bold text-[color:var(--theme-control-on-accent,#000000)] hover:brightness-110 disabled:opacity-50">
          {t("player.directDeviceContinue")}
        </button>}
      </div>
    </>}
  </dialog>;
}
