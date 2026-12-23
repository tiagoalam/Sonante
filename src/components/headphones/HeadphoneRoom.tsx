import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { headphoneErrorCode, type Headphones } from "./useHeadphones";
import { headphonesService } from "../../services/headphones";
import type { Headphone, HeadphoneGraphData, HeadphoneMeasurement, HeadphoneTaste, TrialKind, TuneSettings } from "../../types/headphones";
import { freeName, latestOnly, latestOnlyBy, otherCurve, sameTaste, sameTuneSettings, targetLabel, TASTE_LIMITS, TASTE_STARTS, withMeasurement } from "../../utils/headphones";
import type { DspPhase } from "../../types/equalizer";
import { ChevronRight } from "lucide-react";
import { EqHelp } from "../EqHelp";
import { formatEqNumber } from "../eqNumbers";
import { ConfirmDialog, NameDialog } from "./HeadphoneDialogs";
import { HeadphoneGraph } from "./HeadphoneGraph";
import { BlindTest } from "./BlindTest";
import { useTrial } from "./useTrial";

const SAVE_AFTER_MS = 400;

function Slider({ label, value, text, min, max, step, onChange }: { label: string; value: number; text: string; min: number; max: number; step: number; onChange: (value: number) => void }) {
  return <label className="hp-slider"><span>{label}<output>{text}</output></span>
    <input type="range" min={min} max={max} step={step} value={value} aria-label={label} aria-valuetext={text} onChange={event => onChange(Number(event.target.value))} />
  </label>;
}

/** One headphone. Moving a control draws at once; it is saved (and heard, when in use) after it rests. */
export function HeadphoneRoom({ headphone, headphones, active, playing, trial: sounding, phase, transitioning, onTrial, onBack, onFineTune, onError }: {
  headphone: Headphone; headphones: Headphones; active: boolean; playing: boolean; trial: string | null; phase: DspPhase | null; transitioning: boolean; onTrial: (kind: TrialKind | null) => void; onBack: () => void;
  onFineTune: (headphone: string, tune: string) => void; onError: (code: string) => void;
}) {
  const { t, i18n } = useTranslation();
  const language = i18n?.resolvedLanguage ?? i18n?.language ?? "en";
  const { listing, edit, busy } = headphones;
  const used = listing?.in_use?.headphone === headphone.id ? listing.in_use.tune : null;
  const [chosen, setChosen] = useState(used ?? headphone.tunes[0].id);
  const tune = headphone.tunes.find(item => item.id === chosen) ?? headphone.tunes[0];
  const [draft, setDraft] = useState<TuneSettings | null>(null);
  const [graph, setGraph] = useState<HeadphoneGraphData | null>(null);
  const [dialog, setDialog] = useState<"new" | "rename" | "remove" | null>(null);
  const [curves, setCurves] = useState(0);
  const [against, setAgainst] = useState("");
  const [otherGraph, setOtherGraph] = useState<HeadphoneGraphData | null | undefined>(undefined);
  const lastTest = useRef<Exclude<TrialKind, "compare"> | null>(null);
  const trials = useRef<HTMLElement>(null);
  const { view, pending, start, step, finish } = useTrial(headphone.id, phase, sounding, onError);
  // "" is no EQ. An adjustment that was removed, or is the open one, cannot be the other side.
  const other = headphone.tunes.find(item => item.id === against && item.id !== tune.id) ?? null;
  const comparing = view?.kind === "compare" ? view : null;
  const running = view && !view.outcome ? view.kind : null;
  useEffect(() => { onTrial(running); return () => onTrial(null); }, [onTrial, running]);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const unsaved = useRef<{ tune: string; settings: TuneSettings } | null>(null);
  const alive = useRef(true);
  const settings = draft ?? tune.settings;

  const draw = useMemo(() => latestOnly(async (request: { tune: string; draft: TuneSettings | null }) => {
    try {
      const value = await headphonesService.graph(headphone.id, request.tune, request.draft);
      if (alive.current) setGraph(value);
    } catch (reason) { if (alive.current && headphoneErrorCode(reason) !== "HEADPHONES_CURVE_MISSING") onError(headphoneErrorCode(reason)); }
  }), [headphone.id, onError]);
  const saving = useRef(0);
  // One line per adjustment: the newest change of one never drops the last change of another.
  const save = useMemo(() => latestOnlyBy(async (id: string, value: TuneSettings) => {
    await edit({ action: "change_tune", headphone: headphone.id, tune: id, settings: value });
  }), [edit, headphone.id]);
  const flush = useCallback(async (): Promise<void> => {
    clearTimeout(timer.current);
    const request = unsaved.current;
    unsaved.current = null;
    if (!request) return;
    saving.current += 1;
    try { await save(request.tune, request.settings); }
    finally {
      saving.current -= 1;
      // Newer changes keep their draft; otherwise the screen shows what was saved.
      if (alive.current && !unsaved.current && saving.current === 0) setDraft(null);
    }
  }, [save]);

  useEffect(() => {
    alive.current = true;
    return () => { alive.current = false; void flush(); };
  }, [flush]);
  useEffect(() => { void draw({ tune: tune.id, draft }); }, [draw, tune.id, tune.preset, tune.cut_db, draft, curves]);
  useEffect(() => {
    if (!listing?.downloads_allowed || headphone.measurements.every(m => m.saved)) return;
    let current = true;
    void headphonesService.fetchMeasurements(headphone.id).then(() => { if (current) setCurves(count => count + 1); }, () => undefined);
    return () => { current = false; };
    // Once per headphone: a failure only leaves the band out.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [headphone.id]);

  const comparingNow = comparing !== null, otherId = other?.id;
  useEffect(() => {
    if (!comparingNow || !otherId) { setOtherGraph(undefined); return; }
    let current = true;
    setOtherGraph(null);
    void headphonesService.graph(headphone.id, otherId).then(value => { if (current) setOtherGraph(value); }, () => undefined);
    return () => { current = false; };
  }, [comparingNow, otherId, headphone.id]);

  const begin = (kind: TrialKind, sound: 1 | 2 = 1) => {
    if (kind !== "compare") lastTest.current = kind;
    void flush().then(() => { if (alive.current) void start(kind, tune.id, kind === "taste" ? null : other?.id ?? null, sound); });
  };
  const listen = (sound: 1 | 2) => { if (comparing) void step({ action: "hear", sound }); else begin("compare", sound); };
  const stuck = !active || !playing || busy || pending || transitioning;
  const change = (next: TuneSettings) => {
    if (sameTuneSettings(next, settings)) return;
    finish();
    setDraft(next);
    unsaved.current = { tune: tune.id, settings: next };
    clearTimeout(timer.current);
    timer.current = setTimeout(() => void flush(), SAVE_AFTER_MS);
  };
  const taste = (value: Partial<HeadphoneTaste>) => settings && change({ ...settings, taste: { ...settings.taste, ...value } });
  const pick = (id: string) => { finish(); void flush(); setDraft(null); setChosen(id); };
  const db = (value: number, digits = 1) => `${value > 0 ? "+" : ""}${formatEqNumber(value, digits, language)} ${t("equalizer.dbUnit")}`;
  const measuredBy = (m: HeadphoneMeasurement, index: number) =>
    [m.source, m.rig, m.sample, index === 0 ? t("headphones.recommended") : null].filter(Boolean).join(" · ");
  const measurement = headphone.measurements.find(m => m.id === settings?.measurement) ?? null;
  const level = graph?.protection?.effective_preamp_db;
  const cut = draft ? 0 : tune.cut_db ?? 0;

  const otherName = other?.name ?? t("headphones.trial.withoutEq");
  if (view && view.kind !== "compare") return <BlindTest view={view} pending={pending || busy} playing={playing} first={tune.name} second={otherName} names={headphone.tunes.map(item => item.name)}
    onStep={value => void step(value)} onRepeat={() => { if (lastTest.current) begin(lastTest.current); }}
    onClose={() => { finish(); setTimeout(() => trials.current?.focus()); }}
    onSave={async name => {
      const found = view.outcome?.taste;
      if (!found) return false;
      const before = new Set(headphone.tunes.map(item => item.id));
      const value = await edit({ action: "add_tune", headphone: headphone.id, name, settings: found });
      const added = value?.headphones.find(h => h.id === headphone.id)?.tunes.find(item => !before.has(item.id));
      if (!added || !alive.current) return false;
      setDraft(null); setChosen(added.id); finish();
      return true;
    }} />;

  return <section aria-label={headphone.name} className="hp-room">
    <div className="hp-row">
      <div><nav className="hp-path" aria-label={t("headphones.path")}><button type="button" onClick={onBack}>{t("headphones.title")}</button><ChevronRight size={16} aria-hidden="true" /><h2 aria-current="page">{headphone.name}</h2></nav>
        <p className="hp-note">{headphone.measurements.length ? t("headphones.available", { count: headphone.measurements.length }) : t("headphones.withoutMeasurement")}</p></div>
      {tune.id === used ? <span className="hp-badge">{t(active ? "headphones.inUse" : "headphones.waiting")}</span>
        : <button type="button" className="hp-primary" disabled={busy} onClick={() => void flush().then(() => edit({ action: "use", headphone: headphone.id, tune: tune.id }))}>{t("headphones.use")}</button>}
    </div>
    <div className="hp-row">
      <div className="hp-chips" role="group" aria-label={t("headphones.tunesOf", { name: headphone.name })}>
        {headphone.tunes.map(item => <button key={item.id} type="button" className="hp-chip" aria-pressed={item.id === tune.id} onClick={() => pick(item.id)}>{item.name}</button>)}
      </div>
      <div className="hp-actions">
        <button type="button" className="hp-button" disabled={busy} onClick={() => setDialog("new")}>{t("headphones.newFrom")}</button>
        <button type="button" className="hp-button" disabled={busy} onClick={() => setDialog("rename")}>{t("headphones.rename")}</button>
        <button type="button" className="hp-button" disabled={busy || headphone.tunes.length < 2} onClick={() => setDialog("remove")}>{t("headphones.removeTune")}</button>
      </div>
    </div>
    <div className="hp-room-grid">
      <div className="hp-main"><figure className="hp-figure">
        <HeadphoneGraph data={graph} other={comparing ? otherCurve(graph, otherGraph) : null} />
        <figcaption>
          <ul className="hp-legend">
            {graph?.without && <li><i data-line="without" />{t("headphones.legend.without")}</li>}
            <li><i data-line="with" />{t(graph?.without ? "headphones.legend.with" : "headphones.legend.tasteOnly")}</li>
            {comparing && <li><i data-line="other" />{t("headphones.trial.legend", { name: otherName })}</li>}
            {graph?.without && <li><i data-line="target" />{t("headphones.legend.target")}</li>}
            {graph?.low && <li><i data-line="band" />{t("headphones.legend.band", { count: graph.compared })}</li>}
          </ul>
          <p className="hp-note">{t(graph?.low ? "headphones.graph.bandHelp" : graph?.without ? "headphones.graph.singleHelp" : "headphones.graph.tasteHelp")}</p>
        </figcaption>
      </figure>
    <section ref={trials} tabIndex={-1} className="hp-panel hp-trials" aria-label={t("headphones.trial.title")}>
      <div className="hp-row">
        <label className="hp-field">{t("headphones.trial.compareWith")}
          <select value={other?.id ?? ""} onChange={event => { finish(); setAgainst(event.target.value); }}>
            <option value="">{t("headphones.trial.withoutEq")}</option>
            {headphone.tunes.filter(item => item.id !== tune.id).map(item => <option key={item.id} value={item.id}>{item.name}</option>)}
          </select>
        </label>
        <div className="hp-actions">
          {([1, 2] as const).map(sound => <button key={sound} type="button" className="hp-chip" aria-pressed={comparing?.sound === sound} aria-disabled={stuck} onClick={() => { if (!stuck) listen(sound); }}>
            {t(sound === 1 ? "headphones.trial.hearA" : "headphones.trial.hearB", { name: sound === 1 ? tune.name : otherName })}</button>)}
          {comparing && <button type="button" className="hp-button" onClick={finish}>{t("headphones.trial.end")}</button>}
          <button type="button" className="hp-button" aria-disabled={stuck} onClick={() => { if (!stuck) begin("blind"); }}>{t("headphones.trial.blind")}</button>
          <button type="button" className="hp-button" aria-disabled={stuck || !settings} onClick={() => { if (!stuck && settings) begin("taste"); }}>{t("headphones.trial.taste")}</button>
        </div>
      </div>
      <p className="hp-note" role="status">{t(!active ? "headphones.trial.needsShared" : !playing ? "headphones.trial.needsMusic" : comparing ? "headphones.trial.comparingHelp" : "headphones.trial.help")}{!settings && ` ${t("headphones.trial.importedTaste")}`}</p>
    </section></div>
      <div className="hp-panel hp-controls">
        {!settings ? <p className="hp-note">{t("headphones.importedHelp")}</p> : <>
          {measurement && <>
            <label className="hp-field">{t("headphones.measurement")}
              <select value={measurement.id} onChange={event => { const m = headphone.measurements.find(item => item.id === event.target.value); if (m) change(withMeasurement(settings, m)); }}>
                {headphone.measurements.map((m, i) => <option key={m.id} value={m.id}>{measuredBy(m, i)}</option>)}
              </select>
            </label>
            <label className="hp-field">{t("headphones.target")}
              <select value={settings.target ?? ""} onChange={event => change({ ...settings, target: event.target.value })}>
                {measurement.targets.map(target => <option key={target} value={target}>{targetLabel(target)}</option>)}
              </select>
              <small>{t("headphones.targetHelp")}</small>
            </label>
          </>}
          <fieldset><legend>{t("headphones.taste")}</legend>
            <div className="hp-chips">
              {TASTE_STARTS.map(start => <button key={start.id} type="button" className="hp-chip" aria-pressed={sameTaste(start.taste, settings.taste)} onClick={() => taste(start.taste)}>{t(`headphones.start.${start.id}`)}</button>)}
            </div>
            <Slider label={t("headphones.bass")} {...TASTE_LIMITS.bass_db} value={settings.taste.bass_db} text={db(settings.taste.bass_db)} onChange={value => taste({ bass_db: value })} />
            <Slider label={t("headphones.treble")} {...TASTE_LIMITS.treble_db} value={settings.taste.treble_db} text={db(settings.taste.treble_db)} onChange={value => taste({ treble_db: value })} />
            <Slider label={t("headphones.tilt")} {...TASTE_LIMITS.tilt_db} value={settings.taste.tilt_db} text={t("headphones.perOctave", { value: db(settings.taste.tilt_db) })} onChange={value => taste({ tilt_db: value })} />
            {measurement && <Slider label={t("headphones.strength")} min={0} max={100} step={5} value={settings.strength} text={`${settings.strength}%`} onChange={value => change({ ...settings, strength: value })} />}
          </fieldset>
        </>}
        <div className="hp-reduction"><span>{t("headphones.reduction")} <EqHelp title={t("headphones.levelTitle")}><p>{t("headphones.levelHelp")}</p></EqHelp></span><strong>{level === undefined ? "—" : db(level < -0.05 ? level : 0)}</strong></div>
        {cut > 0 && <div className="hp-row hp-level" role="status"><p className="hp-note">{t("headphones.lowered", { value: `${formatEqNumber(cut, 1, language)} ${t("equalizer.dbUnit")}` })}</p>
          <button type="button" className="hp-button" disabled={busy} onClick={() => void edit({ action: "restore_level", headphone: headphone.id, tune: tune.id })}>{t("headphones.restoreLevel")}</button></div>}
        <button type="button" className="hp-button" disabled={busy} onClick={() => void flush().then(() => onFineTune(headphone.id, tune.id))}>{t("headphones.fineTune")}</button>
        <p className="hp-note">{t("headphones.fineTuneHelp")}</p>
        {measurement && <p className="hp-note">{t("headphones.credit", { source: measurement.source })}</p>}
      </div>
    </div>
    {dialog === "new" && <NameDialog title={t("headphones.newFrom")} value={freeName(tune.name, headphone.tunes.map(item => item.name))} action={t("headphones.create")} onClose={() => setDialog(null)}
      onConfirm={name => void flush().then(async () => {
        const before = new Set(headphone.tunes.map(item => item.id));
        const value = await edit({ action: "copy_tune", headphone: headphone.id, tune: tune.id, name });
        const added = value?.headphones.find(h => h.id === headphone.id)?.tunes.find(item => !before.has(item.id));
        if (added && alive.current) { setDraft(null); setChosen(added.id); }
      })} />}
    {dialog === "rename" && <NameDialog title={t("headphones.renameTune")} value={tune.name} action={t("headphones.rename")} onClose={() => setDialog(null)}
      onConfirm={name => void edit({ action: "rename_tune", headphone: headphone.id, tune: tune.id, name })} />}
    {dialog === "remove" && <ConfirmDialog title={t("headphones.removeTuneTitle", { name: tune.name })} text={t(tune.id === used ? "headphones.removeUsedText" : "headphones.removeText")} action={t("headphones.removeTune")} onClose={() => setDialog(null)}
      onConfirm={() => { clearTimeout(timer.current); unsaved.current = null; setDraft(null); void edit({ action: "remove_tune", headphone: headphone.id, tune: tune.id }); }} />}
  </section>;
}
