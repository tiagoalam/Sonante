import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useTranslation } from "react-i18next";
import { folderActionCommand, folderFailureReason, type FolderAction, type FolderProblem } from "../utils/folderProblems";

const button = "min-h-9 rounded border border-[color:var(--theme-border-soft,#444444)] px-3 py-1 disabled:opacity-50";

/** Says why a music folder cannot be used and offers the two answers, each confirmed first. */
export function LocalFolderProblems({ health, onChanged }: { health: string; onChanged: () => void }) {
  const { t } = useTranslation();
  const [problems, setProblems] = useState<FolderProblem[]>([]);
  const [asking, setAsking] = useState<{ folder: string; action: FolderAction } | null>(null);
  const [working, setWorking] = useState(false);
  const [failure, setFailure] = useState<"busy" | "other" | null>(null);
  const refresh = useCallback(() => {
    void invoke<FolderProblem[]>("local_folder_problems").then(found => setProblems(Array.isArray(found) ? found : []), () => {});
  }, []);
  useEffect(refresh, [refresh, health]);
  useEffect(() => {
    let disposed = false;
    let stop: (() => void) | undefined;
    void listen("local-folders-changed", () => { refresh(); onChanged(); }).then(unlisten => { if (disposed) unlisten(); else stop = unlisten; });
    return () => { disposed = true; stop?.(); };
  }, [refresh, onChanged]);

  const run = async () => {
    if (!asking || working) return;
    setWorking(true);
    setFailure(null);
    try { await invoke(folderActionCommand(asking.action), { folder: asking.folder }); }
    catch (error) { setFailure(folderFailureReason(error)); }
    finally { setWorking(false); setAsking(null); refresh(); }
  };

  if (!problems.length && !failure) return null;
  return <section aria-label={t("folderProblems.title")} className="max-h-[40vh] shrink-0 overflow-y-auto border-t border-[color:var(--theme-border-soft,#383838)] px-4 py-2 text-xs">
    {problems.map(problem => <div key={problem.folder} className="flex flex-wrap items-center justify-between gap-2 py-1">
      <div role="alert" className="min-w-0 flex-1 basis-72">
        <p className="break-all font-semibold">{problem.folder}</p>
        <p>{t(`folderProblems.cause.${problem.cause}`)}{problem.refusal && ` ${t(`folderProblems.refusal.${problem.refusal}`)}`}</p>
      </div>
      {asking?.folder === problem.folder
        ? <div role="alertdialog" aria-label={t(`folderProblems.${asking.action}`)} className="flex basis-full flex-wrap items-center justify-end gap-2">
          <p className="min-w-0 flex-1 basis-72">{t(`folderProblems.confirm.${asking.action}`)}</p>
          <button type="button" autoFocus className={button} disabled={working} onClick={() => setAsking(null)}>{t("folderProblems.cancel")}</button>
          <button type="button" className={button} disabled={working} onClick={() => void run()}>{t(working ? "folderProblems.working" : `folderProblems.${asking.action}`)}</button>
        </div>
        : <div className="flex flex-wrap gap-2">
          {problem.canUseCurrent && <button type="button" className={button} disabled={working} onClick={() => setAsking({ folder: problem.folder, action: "use" })}>{t("folderProblems.use")}</button>}
          <button type="button" className={button} disabled={working} onClick={() => setAsking({ folder: problem.folder, action: "remove" })}>{t("folderProblems.remove")}</button>
        </div>}
    </div>)}
    {failure && <p role="alert" className="py-1 text-[color:var(--theme-fg-error,#f87171)]">{t(`folderProblems.failed.${failure}`)}</p>}
  </section>;
}
