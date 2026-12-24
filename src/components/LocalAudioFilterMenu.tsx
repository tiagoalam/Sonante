import React, { useEffect, useId, useMemo, useRef, useState } from "react";
import { SlidersHorizontal } from "lucide-react";
import { useTranslation } from "react-i18next";

import { audioFilterActive, audioFormatName, audioRateName, NO_AUDIO_FILTER, type AlbumAudioFilter } from "../utils/albumAudioFilter";
import { ToolbarSelect } from "./ToolbarSelect";

/** Desktop toolbar: format, sample rate and bit depth behind one button. */
export const LocalAudioFilterMenu: React.FC<{
  value: AlbumAudioFilter;
  options: { formats: string[]; rates: number[]; depths: number[] };
  onChange: (next: AlbumAudioFilter) => void;
}> = ({ value, options, onChange }) => {
  const { t, i18n } = useTranslation();
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const buttonRef = useRef<HTMLButtonElement>(null);
  const panelRef = useRef<HTMLDivElement>(null);
  const panelId = useId();
  const active = Number(value.format !== "") + Number(value.rate !== "") + Number(value.depth !== "");

  useEffect(() => {
    if (!open) return;
    panelRef.current?.querySelector("button")?.focus();
    const pointer = (event: PointerEvent) => {
      if (!rootRef.current?.contains(event.target as Node)) setOpen(false);
    };
    // For Escape pressed with the focus elsewhere; inside, the handler below takes it.
    const key = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented) return;
      event.preventDefault();
      event.stopPropagation();
      setOpen(false);
      buttonRef.current?.focus();
    };
    document.addEventListener("pointerdown", pointer);
    document.addEventListener("keydown", key);
    return () => {
      document.removeEventListener("pointerdown", pointer);
      document.removeEventListener("keydown", key);
    };
  }, [open]);

  // Kept between renders: a new list would move the highlight of an open select back.
  const formats = useMemo(() => [{ value: "", label: t("localBrowser.audioFilter.allFormats") },
    ...options.formats.map(format => ({ value: format, label: audioFormatName(format) }))], [options, t]);
  const rates = useMemo(() => [{ value: "", label: t("localBrowser.audioFilter.allRates") },
    ...options.rates.map(rate => ({ value: String(rate), label: audioRateName(rate, i18n.resolvedLanguage) }))], [options, t, i18n.resolvedLanguage]);
  const depths = useMemo(() => [{ value: "", label: t("localBrowser.audioFilter.allDepths") },
    ...options.depths.map(depth => ({ value: String(depth), label: t("localBrowser.audioFilter.depthValue", { count: depth }) }))], [options, t]);
  const field = "flex flex-col gap-1 text-xs text-[color:var(--theme-fg-muted,#888888)]";
  return <div ref={rootRef} className="relative shrink-0" onKeyDown={event => {
    // The app's global Escape would take the focus away: it stays here. An open list closes itself first.
    if (event.key !== "Escape" || !open) return;
    event.stopPropagation();
    if (event.defaultPrevented) return;
    event.preventDefault();
    setOpen(false);
    buttonRef.current?.focus();
  }} onBlur={event => {
    // Tabbing away closes it; a click that focuses nothing is left to the pointer handler.
    if (event.relatedTarget && !event.currentTarget.contains(event.relatedTarget as Node)) setOpen(false);
  }}>
    <button ref={buttonRef} type="button" aria-haspopup="dialog" aria-expanded={open} aria-controls={open ? panelId : undefined}
      onClick={() => setOpen(current => !current)}
      className={`flex items-center gap-2 rounded-lg border bg-[var(--theme-surface-panel,#1A1A1A)] px-3 py-1.5 text-xs outline-none transition-colors focus-visible:ring-1 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)] ${active
        ? "border-[color:var(--theme-border-accent,#E5A00D)] text-[color:var(--theme-fg-accent,#E5A00D)]"
        : "border-[color:var(--theme-border-soft,#2B2B2B)] text-[color:var(--theme-fg-primary,#ffffff)]"}`}>
      <SlidersHorizontal size={14} aria-hidden="true" />
      <span>{t("localBrowser.audioFilter.button")}</span>
      {active > 0 && <span data-filter-count className="rounded-full bg-[#E5A00D] px-1.5 text-[10px] font-bold leading-4 text-black">{active}</span>}
    </button>
    {open && <div ref={panelRef} id={panelId} role="dialog" aria-label={t("localBrowser.audioFilter.button")}
      className="absolute left-0 top-full z-50 mt-1 flex w-60 flex-col gap-3 rounded-lg border border-[color:var(--theme-border-soft,#333333)] bg-[var(--theme-surface-panel,#1A1A1A)] p-3 shadow-2xl">
      <div className={field}><span>{t("localBrowser.audioFilter.format")}</span>
        <ToolbarSelect value={value.format} label={t("localBrowser.audioFilter.format")}
          options={formats}
          onChange={format => onChange({ ...value, format })} />
      </div>
      {options.rates.length > 0 && <div className={field}><span>{t("localBrowser.audioFilter.rate")}</span>
        <ToolbarSelect value={value.rate} label={t("localBrowser.audioFilter.rate")}
          options={rates}
          onChange={rate => onChange({ ...value, rate })} />
      </div>}
      {options.depths.length > 0 && <div className={field}><span>{t("localBrowser.audioFilter.depth")}</span>
        <ToolbarSelect value={value.depth} label={t("localBrowser.audioFilter.depth")}
          options={depths}
          onChange={depth => onChange({ ...value, depth })} />
      </div>}
      <button type="button" disabled={!audioFilterActive(value)} onClick={() => {
        // This button disables itself: keep the focus inside the panel.
        panelRef.current?.querySelector("button")?.focus();
        onChange(NO_AUDIO_FILTER);
      }}
        className="self-start rounded px-2 py-1 text-xs text-[color:var(--theme-fg-accent,#E5A00D)] hover:text-[color:var(--theme-fg-primary,#ffffff)] disabled:cursor-default disabled:opacity-40">{t("localBrowser.audioFilter.clear")}</button>
    </div>}
  </div>;
};
