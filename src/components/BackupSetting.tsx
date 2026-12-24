import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useTranslation } from "react-i18next";
import { readBackupPreferences } from "../utils/backupPreferences";
import { logError } from "../utils/frontendDiagnostics";

interface Part { id: string; size: number; items: number | null }
interface Summary { sonanteVersion: string; createdAt: number; totalBytes: number; components: Part[]; digest: string }
interface Omitted { id: string; reason: "unreadable" | "unsafe" | "too_large"; items: number | null }
export interface CreatedBackup { fileName: string; summary: Summary; omitted: Omitted[]; localWithoutProof: number }
export interface InspectedBackup { summary: Summary; absent: string[]; sameLibrary: boolean; localReferences: number; localWithProof: number }
export interface BackupStatus {
  kind: "restore" | "undo" | "relink" | null;
  phase: "armed" | "applying" | "committed" | "rolled_back" | "refused" | "seen" | null;
  reason: string | null; relinked: number; waiting: number; found: number;
  undo: { appliedAt: number; backupCreatedAt: number } | null;
}
type Busy = "create" | "inspect" | "confirm" | "find" | null;

const box = "rounded-lg border border-[color:var(--theme-border-soft,#2B2B2B)] bg-[var(--theme-surface-base,#121212)] p-3";
const plain = "min-h-9 rounded-lg border border-[color:var(--theme-border-soft,#383838)] px-3 py-1.5 font-medium text-[color:var(--theme-fg-primary,#fff)] hover:bg-[var(--theme-surface-raised,#1e1e1e)] disabled:opacity-50";
const main = "min-h-9 rounded-lg bg-[var(--theme-control-accent,#E5A00D)] px-3 py-1.5 font-semibold text-[color:var(--theme-control-on-accent,#000)] disabled:opacity-50";
/** The interface and the backend name the parts differently: `Favorites` and `favorites`. */
const partKey = (id: string) => id.replace(/[A-Z]/g, (letter, index) => (index ? "_" : "") + letter.toLowerCase());
// Settings and proofs are not things that a person counts.
const uncounted = new Set(["portable_settings", "interface_preferences", "local_references"]);

export function suggestedBackupName(now = new Date()) {
  const two = (value: number) => String(value).padStart(2, "0");
  return `sonante-${now.getFullYear()}-${two(now.getMonth() + 1)}-${two(now.getDate())}-${two(now.getHours())}${two(now.getMinutes())}.snb`;
}

/** Creates and restores a file with everything personal. A restore only happens at the next start. */
export function BackupSetting({ readOnly = false }: { readOnly?: boolean }) {
  const { t } = useTranslation();
  const [status, setStatus] = useState<BackupStatus | null>(null);
  const [busy, setBusy] = useState<Busy>(null);
  const [progress, setProgress] = useState<[number, number] | null>(null);
  const [created, setCreated] = useState<CreatedBackup | null>(null);
  const [inspected, setInspected] = useState<InspectedBackup | null>(null);
  const [asking, setAsking] = useState<"restore" | "undo" | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let current = true, unlisten: (() => void) | undefined;
    void invoke<BackupStatus>("personal_backup_status").then(next => { if (current) setStatus(next); }).catch(cause => logError("backup.status", cause));
    void listen<[number, number]>("personal-backup-progress", event => { if (current) setProgress(event.payload); })
      .then(stop => { if (current) unlisten = stop; else stop(); }).catch(cause => logError("backup.status", cause));
    return () => { current = false; unlisten?.(); };
  }, []);

  const run = async (kind: Exclude<Busy, null>, action: () => Promise<void>) => {
    setBusy(kind); setError(null);
    try { await action(); }
    catch (cause) { logError("backup.operation", cause); setError(String(cause)); }
    finally { setBusy(null); setProgress(null); }
  };
  const refresh = async () => setStatus(await invoke<BackupStatus>("personal_backup_status"));
  const create = () => void run("create", async () => {
    setCreated(null);
    setCreated(await invoke<CreatedBackup | null>("create_personal_backup", { interfacePreferences: JSON.stringify(readBackupPreferences(localStorage)), suggestedName: suggestedBackupName() }));
  });
  const inspect = () => void run("inspect", async () => {
    setAsking(null);
    const next = await invoke<InspectedBackup | null>("inspect_personal_backup");
    if (next) { setInspected(next); setCreated(null); }
  });
  const confirm = () => void run("confirm", async () => {
    if (asking === "undo") await invoke("undo_personal_restore");
    else if (inspected) await invoke("confirm_personal_restore", { expectedDigest: inspected.summary.digest });
    setAsking(null); setInspected(null); await refresh();
  });
  const cancel = () => void run("confirm", async () => { await invoke("cancel_personal_restore"); await refresh(); });
  const dismiss = () => void run("confirm", async () => { await invoke("acknowledge_personal_restore"); await refresh(); });
  const find = () => void run("find", async () => { setStatus(await invoke<BackupStatus>("find_restored_music")); });

  return <BackupPanel {...{ readOnly, status, busy, progress, created, inspected, asking, error, create, inspect, confirm, cancel, dismiss, find }}
    ask={setAsking} close={() => { setInspected(null); setAsking(null); }} errorText={error === null ? null : t(`backup.errors.${error}`, { defaultValue: t("backup.errors.generic") })} />;
}

interface PanelProps {
  readOnly: boolean; status: BackupStatus | null; busy: Busy; progress: [number, number] | null; created: CreatedBackup | null; inspected: InspectedBackup | null;
  asking: "restore" | "undo" | null; errorText: string | null;
  create: () => void; inspect: () => void; confirm: () => void; cancel: () => void; dismiss: () => void; find: () => void; ask: (what: "restore" | "undo" | null) => void; close: () => void;
}

export function BackupPanel({ readOnly, status, busy, progress, created, inspected, asking, errorText, create, inspect, confirm, cancel, dismiss, find, ask, close }: PanelProps) {
  const { t, i18n } = useTranslation();
  const date = (seconds: number) => new Date(seconds * 1000).toLocaleString(i18n.resolvedLanguage, { dateStyle: "medium", timeStyle: "short" });
  const number = (value: number) => value.toLocaleString(i18n.resolvedLanguage);
  const part = (id: string) => t(`backup.parts.${partKey(id)}`);
  const armed = status?.phase === "armed", disabled = readOnly || busy !== null;
  const notice = armed ? t(status.kind === "undo" ? "backup.status.undoArmed" : "backup.status.armed")
    : status?.phase === "committed" ? (status.kind === "relink" ? t("backup.status.relinked", { count: status.relinked }) : t(status.kind === "undo" ? "backup.status.undone" : "backup.status.restored"))
    : status?.phase === "rolled_back" || status?.phase === "refused" ? t("backup.status.notDone", { reason: t(`backup.errors.${status.reason}`, { defaultValue: t("backup.errors.generic") }) }) : null;
  const parts = (summary: Summary) => <ul className="grid gap-x-6 gap-y-1 sm:grid-cols-2">
    {summary.components.filter(item => partKey(item.id) !== "local_references").map(item => <li key={item.id} className="flex justify-between gap-3">
      <span>{part(item.id)}</span>{!uncounted.has(partKey(item.id)) && item.items !== null && <span className="tabular-nums text-[color:var(--theme-fg-muted,#888)]">{number(item.items)}</span>}
    </li>)}
  </ul>;
  const question = <div role="alertdialog" aria-label={t(asking === "undo" ? "backup.undo" : "backup.restore")} className={`${box} space-y-2`}>
    <p className="text-[color:var(--theme-fg-primary,#fff)]">{t(asking === "undo" ? "backup.confirmUndo" : "backup.confirmRestore")}</p>
    <div className="flex flex-wrap gap-2">
      <button type="button" disabled={disabled} onClick={confirm} className={main}>{t(asking === "undo" ? "backup.undoYes" : "backup.restoreYes")}</button>
      <button type="button" disabled={disabled} onClick={() => ask(null)} className={plain}>{t("backup.cancel")}</button>
    </div>
  </div>;

  return <div className="settings-section space-y-3 text-xs text-[color:var(--theme-fg-secondary,#aaa)]" data-settings-section="backup">
    <h3 className="text-sm font-bold text-[color:var(--theme-fg-primary,#fff)]">{t("backup.title")}</h3>
    <p>{t("backup.description")}</p>
    <p>{t("backup.leftOut")}</p>

    {notice && <div role="status" data-backup-notice className={`${box} flex flex-wrap items-center justify-between gap-2`}>
      <p className="min-w-0 flex-1 text-[color:var(--theme-fg-primary,#fff)]">{notice}</p>
      <button type="button" disabled={disabled} onClick={armed ? cancel : dismiss} className={plain}>{t(armed ? "backup.giveUp" : "backup.dismiss")}</button>
    </div>}
    {errorText && <p role="alert" className={`${box} text-[color:var(--theme-fg-error,#fca5a5)]`}>{errorText}</p>}

    <div className="flex flex-wrap gap-2">
      <button type="button" disabled={disabled} onClick={create} className={main}>{t(busy === "create" ? "backup.creating" : "backup.create")}</button>
      <button type="button" disabled={disabled || armed} onClick={inspect} className={plain}>{t(busy === "inspect" ? "backup.opening" : "backup.open")}</button>
      {status?.undo && !armed && <button type="button" disabled={disabled} onClick={() => { close(); ask("undo"); }} className={plain}>{t("backup.undo")}</button>}
    </div>
    {busy === "create" && progress && progress[1] > 0 && <p role="status">{t("backup.proving", { done: number(progress[0]), total: number(progress[1]) })}</p>}
    {asking === "undo" && question}

    {created && <section data-backup-created className={`${box} space-y-2`}>
      <p className="font-semibold text-[color:var(--theme-fg-primary,#fff)] break-all">{t("backup.created", { name: created.fileName })}</p>
      {parts(created.summary)}
      {created.omitted.length > 0 && <div role="alert"><p className="font-semibold text-[color:var(--theme-fg-primary,#fff)]">{t("backup.omitted")}</p>
        <ul>{created.omitted.map(item => <li key={`${item.id}-${item.reason}`}>{item.items === null ? t(`backup.reasons.${item.reason}`, { part: part(item.id) }) : t("backup.reasons.some", { part: part(item.id), count: item.items })}</li>)}</ul></div>}
      {created.localWithoutProof > 0 && <p>{t("backup.withoutProof", { count: created.localWithoutProof })}</p>}
    </section>}

    {inspected && <section data-backup-inspected className={`${box} space-y-2`}>
      <p className="font-semibold text-[color:var(--theme-fg-primary,#fff)]">{t("backup.from", { date: date(inspected.summary.createdAt), version: inspected.summary.sonanteVersion })}</p>
      {parts(inspected.summary)}
      {inspected.absent.length > 0 && <p>{t("backup.absent", { parts: inspected.absent.map(part).join(", ") })}</p>}
      {!inspected.sameLibrary && inspected.localReferences > 0 && <p>{t("backup.otherLibrary", { total: number(inspected.localReferences), proved: number(inspected.localWithProof) })}</p>}
      {asking === "restore" ? question : <div className="flex flex-wrap gap-2">
        <button type="button" disabled={disabled} onClick={() => ask("restore")} className={main}>{t("backup.restore")}</button>
        <button type="button" disabled={disabled} onClick={close} className={plain}>{t("backup.close")}</button>
      </div>}
    </section>}

    {!!status?.waiting && <div data-backup-waiting className={`${box} flex flex-wrap items-center justify-between gap-2`}>
      <div className="min-w-0 flex-1 space-y-1">
        <p className="text-[color:var(--theme-fg-primary,#fff)]">{t("backup.waiting", { count: status.waiting })}</p>
        <p>{status.found > 0 ? t("backup.found", { count: status.found }) : t("backup.waitingHelp")}</p>
      </div>
      <button type="button" disabled={disabled || armed} onClick={find} className={plain}>{t(busy === "find" ? "backup.finding" : "backup.find")}</button>
    </div>}
  </div>;
}
