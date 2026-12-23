import { useCallback, useId, useMemo, useRef, useState, type ComponentProps, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";
import { useHeadphones, headphoneErrorCode, type Headphones } from "./headphones/useHeadphones";
import { equalizerService } from "../services/equalizer";
import { headphonesService } from "../services/headphones";
import { equalizerIsActive } from "../utils/audioExperience";
import { findTune, freeName } from "../utils/headphones";
import type { TrialKind } from "../types/headphones";
import { EqualizerView } from "./EqualizerView";
import { HeadphoneSelect } from "./headphones/HeadphoneSelect";
import { HeadphonesTab } from "./headphones/HeadphonesTab";

const TABS = ["manual", "headphones"] as const;
type Tab = typeof TABS[number];

/** The manual equalizer and "Meus fones", under the same header. */
export function EqualizerPage(props: ComponentProps<typeof EqualizerView>) {
  const { t } = useTranslation();
  const [tab, setTab] = useState<Tab>("manual");
  const [trial, setTrial] = useState<TrialKind | null>(null);
  const id = useId();
  const buttons = useRef<Partial<Record<Tab, HTMLButtonElement | null>>>({});
  const { runtime, coordinated, shared, transitioning = false } = props;
  const saved = useHeadphones(runtime?.applied?.id ?? runtime?.comparison?.source.id ?? null);
  // Another adjustment never replaces edits of the manual one without asking.
  const leaveDraft = useRef<(() => Promise<boolean>) | null>(null);
  const editSaved = saved.edit;
  const edit = useCallback<Headphones["edit"]>(async change =>
    change.action === "use" && await leaveDraft.current?.() === false ? null : editSaved(change), [editSaved]);
  const headphones = useMemo(() => ({ ...saved, edit }), [saved, edit]);
  const [fineTuneError, setFineTuneError] = useState<string | null>(null);
  const changing = transitioning || coordinated?.busy === true;
  // While the engine swaps filters the route is briefly unconfirmed; that is not leaving the Shared EQ.
  const swapping = !changing && runtime?.phase === "updating" && Boolean(runtime.applied);
  const active = swapping || (coordinated?.active ?? equalizerIsActive(runtime ?? undefined));

  const playing = active && (runtime?.phase === "active" || runtime?.phase === "updating");

  const fineTune = async (headphone: string, tune: string): Promise<string | null> => {
    if (await leaveDraft.current?.() === false) return null;
    try {
      // What is on screen may be older than the change that was just saved.
      const found = findTune((await headphonesService.get()).headphones, { headphone, tune });
      if (!found) return "HEADPHONES_NOT_FOUND";
      const catalog = await equalizerService.get();
      const name = freeName(found.tune.preset.name, [...catalog.config.user_presets, ...catalog.built_ins].map(preset => preset.name));
      await equalizerService.edit(catalog.revision, { action: "create", name, source: catalog.config.active_preset, preset: found.tune.preset });
    } catch (reason) { return headphoneErrorCode(reason); }
    window.dispatchEvent(new Event("sonante:eq-preset-opened"));
    setTab("manual");
    return null;
  };
  const used = saved.listing?.in_use ?? null;
  const fineTuneUsed = used ? () => void fineTune(used.headphone, used.tune).then(setFineTuneError) : undefined;
  const move = (event: KeyboardEvent) => {
    const step = event.key === "ArrowRight" || event.key === "ArrowLeft" ? 1 : 0;
    const next = event.key === "Home" ? TABS[0] : event.key === "End" ? TABS[TABS.length - 1] : step ? TABS[(TABS.indexOf(tab) + step) % TABS.length] : null;
    if (!next) return;
    event.preventDefault();
    setTab(next);
    buttons.current[next]?.focus();
  };

  // Said once, above both tabs; the button of the mode is in the header.
  const notice = active || changing ? undefined : coordinated && !shared ? t("headphones.directNotice")
    : shared && tab === "headphones" ? t("headphones.offNotice") : undefined;
  return <EqualizerView {...props}
    coordinated={coordinated && { ...coordinated, active }}
    notice={fineTuneError && tab === "manual" ? t(`headphones.errors.${fineTuneError}`, { defaultValue: t("headphones.errors.HEADPHONES_FAILED") }) : notice}
    leaveDraft={leaveDraft}
    onFineTune={fineTuneUsed}
    hideLevel={trial !== null}
    playing={(manual, sounding) => trial ? <p className="hp-quick">{t(trial === "compare" ? "headphones.trial.comparing" : trial === "blind" ? "headphones.trial.running" : "headphones.trial.taste")}</p> : <HeadphoneSelect headphones={headphones} manual={manual} sounding={sounding} disabled={changing} />}
    navigation={<div role="tablist" aria-label={t("equalizer.title")} className="eq-tabs" onKeyDown={move}>
        {TABS.map(item => <button key={item} ref={element => { buttons.current[item] = element; }} type="button" role="tab" id={`${id}-${item}`} aria-controls={`${id}-panel`}
          aria-selected={tab === item} tabIndex={tab === item ? 0 : -1} onClick={() => setTab(item)}>{t(`headphones.tab.${item}`)}</button>)}
      </div>}
    panelProps={{ id: `${id}-panel`, role: "tabpanel", "aria-labelledby": `${id}-${tab}` }}
    replacement={tab === "headphones" ? <HeadphonesTab headphones={headphones} active={active} playing={playing} trial={runtime?.trial?.token ?? null} phase={runtime?.phase ?? null} transitioning={changing} onTrial={setTrial} onFineTune={fineTune} /> : undefined} />;
}
