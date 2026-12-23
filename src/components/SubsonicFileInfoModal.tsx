import { useEffect, useRef, useState } from "react";
import { X } from "lucide-react";
import type { NavidromeSong, NavidromeSongFile } from "../types/navidrome";
import { navidromeError } from "../services/navidrome";
import { useRemoteSource } from "./source/RemoteSource";

// Shows only what the server declares about one track. It asks once, when the
// dialog opens, and never opens the audio stream or changes playback.
export function SubsonicFileInfoModal({ connectionId, song, onClose }: { connectionId: string; song: NavidromeSong; onClose: () => void }) {
  const { service: navidromeService, t, i18n } = useRemoteSource();
  const dialog = useRef<HTMLDialogElement>(null);
  const [info, setInfo] = useState<NavidromeSongFile | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const element = dialog.current;
    if (element && !element.open) element.showModal();
    return () => { if (element?.open) element.close(); previous?.focus(); };
  }, []);
  useEffect(() => {
    let live = true;
    navidromeService.songFile(connectionId, song.id)
      .then(value => { if (live) setInfo(value); })
      .catch(cause => { if (live) setError(navidromeError(cause)); });
    return () => { live = false; };
  }, [connectionId, song.id]);
  const unknown = t("fileInfo.unknown");
  const dsd = info?.container === "DSF" || info?.container === "DFF";
  const number = (value: number, digits: number) => value.toLocaleString(i18n.resolvedLanguage, { maximumFractionDigits: digits });
  const rate = info?.sample_rate == null ? unknown : dsd
    ? t("fileInfo.dsdRate", { hz: info.sample_rate, mhz: number(info.sample_rate / 1_000_000, 6) }) : `${info.sample_rate} Hz`;
  const duration = info?.duration ?? song.duration;
  return <dialog ref={dialog} aria-labelledby="subsonic-file-info-title" aria-modal="true" tabIndex={-1}
    className="m-auto max-h-[85dvh] w-11/12 max-w-md overflow-y-auto rounded-xl border border-[color:var(--theme-border-soft,#333)] bg-[var(--theme-surface-panel,#181818)] p-5 text-[color:var(--theme-fg-primary,#ddd)] shadow-2xl backdrop:bg-black/70"
    onKeyDown={event => event.stopPropagation()}
    onCancel={event => { event.preventDefault(); onClose(); }}
    // Same as the Plex dialog: the close event queued by an effect replay must
    // not dismiss a dialog that is already open again.
    onClose={event => { if (!event.currentTarget.open) onClose(); }}
    onClick={event => { event.stopPropagation(); if (event.target === event.currentTarget) {
      const box = event.currentTarget.getBoundingClientRect();
      if (event.clientX < box.left || event.clientX > box.right || event.clientY < box.top || event.clientY > box.bottom) onClose();
    } }}>
    <header className="flex items-center justify-between gap-4">
      <h2 id="subsonic-file-info-title" className="text-lg font-semibold">{t("fileInfo.title")}</h2>
      <button type="button" autoFocus onClick={onClose} aria-label={t("fileInfo.close")}
        className="rounded p-2 hover:bg-[var(--theme-surface-hover,#333)] focus-visible:outline focus-visible:outline-[color:var(--theme-border-accent,#E5A00D)]"><X size={18} /></button>
    </header>
    <p className="my-3 break-words text-sm">{song.title}</p>
    {error ? <p role="alert" className="text-sm text-[color:var(--theme-fg-error,#f99)]">{t(`navidrome.errors.${error}`)}</p>
      : !info ? <p role="status" className="text-sm text-[color:var(--theme-fg-secondary,#aaa)]">{t("fileInfo.subsonicLoading")}</p> : <>
        <p className="mb-3 text-xs text-[color:var(--theme-fg-secondary,#aaa)]">{t("fileInfo.subsonicProvenance")}</p>
        <dl className="grid grid-cols-2 gap-2 text-sm">
          <dt>{t("fileInfo.format")}</dt><dd>{info.container ?? unknown}</dd>
          <dt>{t("fileInfo.type")}</dt><dd className="break-words">{info.content_type ?? unknown}</dd>
          <dt>{t("fileInfo.sampleRate")}</dt><dd>{rate}</dd>
          {!dsd && <><dt>{t("fileInfo.bitDepth")}</dt><dd>{info.bit_depth == null ? unknown : t("fileInfo.bitDepthValue", { bits: info.bit_depth })}</dd></>}
          <dt>{t("fileInfo.channels")}</dt><dd>{info.channels ?? unknown}</dd>
          <dt>{t("fileInfo.subsonicBitrate")}</dt><dd>{info.bitrate_kbps == null ? unknown : t("fileInfo.bitrateValue", { kbps: info.bitrate_kbps })}</dd>
          <dt>{t("fileInfo.size")}</dt><dd>{info.size == null ? unknown : t("fileInfo.sizeValue", { mb: number(info.size / 1_048_576, 1) })}</dd>
          <dt>{t("fileInfo.duration")}</dt><dd>{duration ? t("fileInfo.durationValue", { seconds: number(duration, 3) }) : unknown}</dd>
        </dl>
        <p className="mt-4 text-xs text-[color:var(--theme-fg-secondary,#aaa)]">{t("fileInfo.subsonicLimits")}</p>
      </>}
  </dialog>;
}
