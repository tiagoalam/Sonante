import React from "react";
import { ArrowRight, AudioLines, CircleHelp, Cpu, Music2, Speaker, Volume2, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { ConfiguredSignalRoute, MpdHealth, PlaybackStatus } from "../types/audio";
import { signalPathInformation, observedAlsaOutput, observedDsdTransport, requiresDeviceVolumeControl, bitPerfectEvidence, suggestsOtherUsbPort } from "../utils/signalPath";

interface Props {
  route: ConfiguredSignalRoute | null;
  status: PlaybackStatus;
  health: MpdHealth;
  compact?: boolean;
  horizontal?: boolean;
}

// Native dialog uses the browser top layer (also inside fullscreen/container
// layouts), traps focus and makes the background inert without global timers.
export function SignalPathInfo({ children, title, openLabel, closeLabel, trigger: content, triggerClassName }: {
  children: React.ReactNode; title: string; openLabel: string; closeLabel: string;
  trigger?: React.ReactNode; triggerClassName?: string;
}) {
  const [open, setOpen] = React.useState(false);
  const dialog = React.useRef<HTMLDialogElement>(null);
  const trigger = React.useRef<HTMLButtonElement>(null);
  const dismiss = () => {
    if (dialog.current?.open) dialog.current.close();
    setOpen(false);
  };
  React.useEffect(() => {
    if (!open || !dialog.current) return;
    const element = dialog.current;
    element.showModal();
    return () => { if (element.open) element.close(); trigger.current?.focus(); };
  }, [open]);
  return <>
    <button ref={trigger} type="button" data-signal-info aria-label={openLabel} title={content ? openLabel : undefined}
      aria-haspopup="dialog" aria-expanded={open} onKeyDown={event => { if (event.key === " " || event.key === "Enter") event.stopPropagation(); }} onClick={event => { event.stopPropagation(); setOpen(true); }}
      className={triggerClassName ?? "shrink-0 rounded-full p-1.5 text-[color:var(--theme-fg-secondary,rgb(255_255_255_/_0.6))] hover:bg-[var(--theme-surface-subtle,rgb(255_255_255_/_0.1))] hover:text-[color:var(--theme-fg-primary,#ffffff)] focus-visible:outline focus-visible:outline-[color:var(--theme-border-accent,#E5A00D)]"}>
      {content ?? <CircleHelp size={18} aria-hidden="true" />}
    </button>
    {open && <dialog ref={dialog} aria-label={title} aria-modal="true" tabIndex={-1}
      className="m-auto max-h-[85dvh] w-11/12 max-w-2xl overflow-y-auto rounded-xl border border-[color:var(--theme-border-soft,rgb(255_255_255_/_0.15))] bg-[var(--theme-surface-panel,#181818)] p-0 text-[color:var(--theme-fg-primary,rgb(255_255_255_/_0.85))] shadow-2xl backdrop:bg-black/75"
      onKeyDown={event => event.stopPropagation()}
      onCancel={event => { event.preventDefault(); dismiss(); }} onClose={() => setOpen(false)}
      onClick={event => { event.stopPropagation(); if (event.target === event.currentTarget) dismiss(); }}>
      <div className="p-5">
        <header className="mb-4 flex items-center justify-between gap-4">
          <h2 className="text-lg font-semibold">{title}</h2>
          <button type="button" autoFocus aria-label={closeLabel} onClick={event => { event.preventDefault(); event.stopPropagation(); dismiss(); }}
            className="rounded p-2 text-[color:var(--theme-fg-secondary,rgb(255_255_255_/_0.7))] hover:bg-[var(--theme-surface-subtle,rgb(255_255_255_/_0.1))] focus-visible:outline focus-visible:outline-[color:var(--theme-border-accent,#E5A00D)]"><X size={20} /></button>
        </header>
        {children}
      </div>
    </dialog>}
  </>;
}

// Shown only while the backend's evidence matches what is on screen. There is no
// "not bit-perfect" state: the technical details only suggest another USB port when
// the controller is all that is missing.
export function BitPerfectBadge({ evidence }: { evidence: NonNullable<PlaybackStatus["bit_perfect"]> }) {
  const { t } = useTranslation();
  // A server track says where the samples came from and what was watched on the way.
  const server = ["plex", "jellyfin", "navidrome"].includes(evidence.media.kind);
  const checks = [
    t("signalPath.bitPerfect.route", { device: evidence.device_model }),
    t("signalPath.bitPerfect.controller", { controller: evidence.usb_controller }),
    t("signalPath.bitPerfect.engine", { engine: evidence.engine_sha256.slice(0, 8) }),
    t(server ? "signalPath.bitPerfect.sourceServer" : "signalPath.bitPerfect.source", { bits: evidence.bits, rate: evidence.rate / 1000 }),
    ...(server ? [t("signalPath.bitPerfect.network")] : []),
    t("signalPath.bitPerfect.output", { format: evidence.output_format, rate: evidence.rate / 1000 }),
    t("signalPath.bitPerfect.volume"),
    t("signalPath.bitPerfect.processing"),
    t("signalPath.bitPerfect.capture"),
  ];
  return <span data-bitperfect className="inline-flex shrink-0">
    <SignalPathInfo title={t("signalPath.bitPerfect.title")} openLabel={t("signalPath.bitPerfect.open")} closeLabel={t("signalPath.bitPerfect.close")}
      trigger={t("signalPath.bitPerfect.label")}
      triggerClassName="inline-flex h-6 shrink-0 items-center rounded-md border border-[color:var(--theme-border-accent,#E5A00D)]/40 bg-[var(--theme-surface-accent,var(--color-amber-950))] px-1.5 text-[10px] font-semibold leading-none text-[color:var(--theme-fg-accent,#E5A00D)] focus-visible:outline focus-visible:outline-[color:var(--theme-border-accent,#E5A00D)]">
      <p className="text-sm">{t(server ? "signalPath.bitPerfect.helpServer" : "signalPath.bitPerfect.help")}</p>
      <ul className="mt-3 list-disc space-y-1 pl-5 text-sm text-[color:var(--theme-fg-secondary,rgb(255_255_255_/_0.75))]">
        {checks.map(check => <li key={check}>{check}</li>)}
      </ul>
    </SignalPathInfo>
  </span>;
}

export const SignalPath: React.FC<Props> = ({ route, status, health, compact = false, horizontal = false }) => {
  const { t } = useTranslation();
  const information = signalPathInformation(status, health);
  const observedOutput = observedAlsaOutput(route, status, health);
  const transport = observedOutput && observedDsdTransport(status, observedOutput);
  const bitPerfect = bitPerfectEvidence(route, status, health);
  const otherPort = suggestsOtherUsbPort(route, status, health);
  const format = information.format;
  const formatLabel = format.kind === "pcm"
    ? t("signalPath.pcm", { rate: format.rateKhz, bits: format.bits, channels: format.channels })
    : format.kind === "pcm_float"
      ? t("signalPath.pcmFloat", { rate: format.rateKhz, channels: format.channels })
    : format.kind === "dsd"
      ? t("signalPath.dsd", { level: format.level ?? "", rate: format.rateMhz, channels: format.channels })
      : t(format.kind === "unknown" ? "signalPath.unknownFormat" : "signalPath.noSignal");
  const mode = route ? t(`signalPath.${route.mode}`) : t("signalPath.unknownRoute");
  const compactMode = route?.mode === "shared" ? t("signalPath.sharedCompact") : mode;
  const source = information.source ? t(`player.source.${information.source}`) : t("signalPath.unknownSource");
  const state = t(`signalPath.${information.state}`);
  const compactState = t(`signalPath.${information.state}Compact`);
  const dsp = route?.mode === "shared" && status.shared_dsp?.in_path === true ? status.shared_dsp : null;
  const stages = [
    { label: "Sonante", icon: Music2 },
    { label: "MPD", icon: Cpu },
    ...(dsp ? [
      { label: "PCM 48 kHz", icon: AudioLines },
      { label: dsp.verified&&dsp.comparison?.side==="reference"?t("equalizer.compare.referenceInRoute"):t(`equalizer.state.${dsp.phase === "active" && (!dsp.verified || health.state !== "available" || status.state !== "play") ? "ready" : dsp.phase}`), icon: Cpu },
      { label: "PipeWire", icon: Volume2 },
    ] : [
      { label: route?.mode === "shared" ? "ALSA default" : route?.mode === "direct" && route.endpoint ? "ALSA hw" : "ALSA", icon: AudioLines },
      ...(route?.mode === "shared" ? [{ label: t("signalPath.system"), icon: Volume2 }] : []),
    ]),
    { label: route?.mode === "direct" ? "DAC" : t("signalPath.output"), icon: Speaker },
  ];
  if (compact) return <section aria-label={t("signalPath.title")} data-signal-summary
    className="flex min-w-0 flex-wrap items-center gap-1 text-[10px] leading-none">
    <span data-signal-route className="inline-flex h-6 min-w-0 max-w-full items-center truncate rounded-md border border-[color:var(--theme-border-soft,rgb(255_255_255_/_0.15))] bg-[var(--theme-surface-raised,rgb(255_255_255_/_0.05))] px-1.5 font-medium text-[color:var(--theme-fg-secondary,rgb(255_255_255_/_0.75))]" title={`${mode} · ${formatLabel} · ${state}`}>{compactMode}</span>
    <span data-signal-state title={state} className="inline-flex h-6 shrink-0 items-center rounded-md border border-[color:var(--theme-border-soft,rgb(255_255_255_/_0.15))] px-1.5 font-medium text-[color:var(--theme-fg-primary,rgb(255_255_255_/_0.85))]">{compactState}</span>
    {bitPerfect && <BitPerfectBadge evidence={bitPerfect} />}
  </section>;
  return <>
  <section aria-label={t("signalPath.title")} data-signal-summary
    className={`relative w-full min-w-0 rounded-xl border border-[color:var(--theme-border-accent,#E5A00D)]/20 bg-[var(--theme-surface-subtle,rgb(0_0_0_/_0.25))] p-4 ${horizontal ? "np-signal-path" : ""}`}>
    <div className="np-signal-heading flex flex-wrap items-center justify-between gap-2">
      <h3 className="text-xs font-semibold text-[color:var(--theme-fg-primary,rgb(255_255_255_/_0.85))]">{t("signalPath.title")}</h3>
      <div className="flex min-w-0 flex-wrap items-center gap-2">
        <span className="text-[11px] text-[color:var(--theme-fg-secondary,rgb(255_255_255_/_0.7))]">{mode} · {state}</span>
        {bitPerfect && <BitPerfectBadge evidence={bitPerfect} />}
      </div>
    </div>
      {route && (
        <ol className="np-signal-stages mt-3 grid items-start gap-3" style={{ gridTemplateColumns: `repeat(${stages.length}, minmax(0, 1fr))` }} aria-label={t("signalPath.configured")}>
          {stages.map(({ label, icon: Icon }, index) => (
            <li key={index} className="relative flex min-w-0 flex-col items-center gap-2 text-center">
              {index > 0 && <ArrowRight size={12} className="absolute -left-2 top-1.5 text-[color:var(--theme-fg-accent,color-mix(in_srgb,#E5A00D_65%,transparent))]" aria-hidden="true" />}
              <Icon size={24} className="shrink-0 text-[color:var(--theme-fg-accent,#E5A00D)]" aria-hidden="true" />
              <span className="w-full break-words text-xs font-medium leading-snug text-[color:var(--theme-fg-primary,rgb(255_255_255_/_0.85))]">{label}</span>
            </li>
          ))}
        </ol>
      )}
      {!horizontal && route?.mode === "direct" && route.endpoint &&
        <p className="mt-2 break-all text-[11px] text-[color:var(--theme-fg-secondary,rgb(255_255_255_/_0.7))]">{t("signalPath.endpointShort")}: {route.endpoint}</p>}
      <div className="np-signal-metadata mt-3 flex flex-wrap items-center gap-3 text-[11px] text-[color:var(--theme-fg-secondary,rgb(255_255_255_/_0.75))]">
        <div className="np-signal-format rounded-lg border border-[color:var(--theme-border-accent,#E5A00D)]/20 bg-[#E5A00D]/5 px-3 py-2" title={t("signalPath.reported")}>
          <p className="np-signal-format-heading mb-1 flex flex-wrap items-center gap-x-1 text-[10px] font-semibold text-[color:var(--theme-fg-accent,#D1B475)]">
            {information.source && <><span>{source}</span><span aria-hidden="true">·</span></>}
            <span>{t("signalPath.reported")}</span>
          </p>
          {format.kind === "pcm" || format.kind === "dsd" ? <dl className="grid grid-cols-3 gap-x-3 gap-y-2">
            {(format.kind === "pcm"
              ? [["rate", `${format.rateKhz} kHz`], ["depth", `${format.bits}-bit`], ["channels", String(format.channels)]]
              : [["format", `DSD${format.level ?? ""}`], ["rate", `${format.rateMhz} MHz`], ["channels", String(format.channels)]]).map(([key, value]) => <div key={key}>
              <dt className="text-[10px] text-[color:var(--theme-fg-secondary,rgb(255_255_255_/_0.6))]">{t(`signalPath.${key}`)}</dt><dd className="text-sm font-semibold tabular-nums text-[color:var(--theme-fg-primary,rgb(255_255_255_/_0.95))]">{value}</dd>
            </div>)}
          </dl> : <p className="text-xs text-[color:var(--theme-fg-secondary,rgb(255_255_255_/_0.75))]">{formatLabel}</p>}
          {transport && <p data-signal-transport={transport} className="mt-1 text-[11px] text-[color:var(--theme-fg-accent,#D1B475)]">{t(`signalPath.transport.${transport}`)}</p>}
          {requiresDeviceVolumeControl(route, status) ? <p className="np-signal-format-volume mt-1 border-t border-[color:var(--theme-border-soft,rgb(255_255_255_/_0.1))] pt-1 text-[11px] text-[color:var(--theme-fg-secondary,rgb(255_255_255_/_0.75))]">{t("player.volumeOnDevice")}{information.volumeBackend === "direct_equipment" && status.volume.available && <span data-direct-gain> · {t("signalPath.directGain", { value: status.volume.value })}</span>}</p> : information.volumeBackend !== "unavailable" && <p className="np-signal-format-volume mt-1 border-t border-[color:var(--theme-border-soft,rgb(255_255_255_/_0.1))] pt-1 text-[11px] leading-snug text-[color:var(--theme-fg-secondary,rgb(255_255_255_/_0.75))]">
            {t("signalPath.volume")}: {status.volume.available ? `${status.volume.value}% · ` : ""}{t(`player.volumeBackend.${information.volumeBackend}`)}
          </p>}
        </div>
        {observedOutput && !horizontal && <div data-alsa-observation="observed" className="min-w-0 rounded-lg border border-[color:var(--theme-border-soft,rgb(255_255_255_/_0.15))] px-3 py-2">
          <p className="mb-1 text-[10px] font-semibold text-[color:var(--theme-fg-secondary,rgb(255_255_255_/_0.7))]">{t("signalPath.observation.observedTitle")}</p>
          <p className="break-words text-sm font-semibold tabular-nums text-[color:var(--theme-fg-primary,rgb(255_255_255_/_0.95))]">hw:{observedOutput.card},{observedOutput.device} · {observedOutput.format}</p>
          <p className="text-[11px]">{observedOutput.rate / 1000} kHz · {t("signalPath.observation.channelCount", { count: observedOutput.channels })}</p>
        </div>}
      </div>
      {route?.mode === "shared" && <section data-shared-dsp className={horizontal ? "np-signal-dsp text-xs text-[color:var(--theme-fg-secondary,rgb(255_255_255_/_0.72))]" : "mt-3 rounded border border-[color:var(--theme-border-soft,rgb(255_255_255_/_0.1))] p-3 text-xs text-[color:var(--theme-fg-secondary,rgb(255_255_255_/_0.65))]"}>
        <div className="np-signal-dsp-summary">
          <p className="font-semibold text-[color:var(--theme-fg-primary,rgb(255_255_255_/_0.88))]">{t("equalizer.title")} · {t(`equalizer.state.${status.shared_dsp?.phase ?? "off"}`)}</p>
          {status.shared_dsp?.verified && status.shared_dsp.applied && <p>{status.shared_dsp.applied.name} · {t("equalizer.pcmFormat")} · {t("equalizer.stereo")}</p>}
          {status.shared_dsp?.verified && status.shared_dsp.applied && status.snapshot_consistent && status.state === "play"
            && !status.playback_error && format.kind === "dsd" && <p>{t("equalizer.dsdConversion")}</p>}
          {status.shared_dsp?.verified && status.shared_dsp.protection && <p>{t("equalizer.appliedGain", { effective: status.shared_dsp.protection.effective_preamp_db.toFixed(1), requested: status.shared_dsp.protection.requested_preamp_db.toFixed(1) })}</p>}
          {status.shared_dsp?.comparison && <p>{t(status.shared_dsp.comparison.interrupted ? "equalizer.compare.interrupted" : status.shared_dsp.comparison.side === "reference" ? "equalizer.compare.referenceInRoute" : "equalizer.compare.equalized")}</p>}
        </div>
        {horizontal
          ? <details className="np-signal-dsp-details">
              <summary>{t("settings.signal.details")}</summary>
              <p>{t("equalizer.sharedProcessingHelp")}</p>
            </details>
          : <p className="mt-1 text-[11px]">{t("equalizer.sharedProcessingHelp")}</p>}
      </section>}
      {horizontal && observedOutput && <p data-alsa-observation="observed" className="np-signal-observation min-w-0 break-words text-[11px] leading-relaxed text-[color:var(--theme-fg-secondary,rgb(255_255_255_/_0.7))]">
        <span className="font-medium">{t("signalPath.observation.observedTitle")}: </span>
        <span>hw:{observedOutput.card},{observedOutput.device} · {observedOutput.format} · {observedOutput.rate / 1000} kHz · {t("signalPath.observation.channelCount", { count: observedOutput.channels })}</span>
      </p>}
      {otherPort && <p data-bitperfect-port className={`${horizontal ? "np-signal-observation" : "mt-2"} min-w-0 break-words text-[11px] leading-relaxed text-[color:var(--theme-fg-secondary,rgb(255_255_255_/_0.7))]`}>{t("signalPath.bitPerfect.otherPort")}</p>}
  </section>
  </>;
};
