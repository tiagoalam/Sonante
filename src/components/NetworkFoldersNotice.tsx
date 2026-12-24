import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useTranslation } from "react-i18next";

/** Opened with the system, Sonante waited for a network folder of music and it did not come. */
export function NetworkFoldersNotice() {
  const { t } = useTranslation();
  const [missing, setMissing] = useState(false);
  useEffect(() => {
    let current = true, told = false, stop: (() => void) | undefined;
    void listen<boolean>("network-folders-missing", event => { told = true; if (current) setMissing(event.payload); })
      .then(unlisten => { if (current) stop = unlisten; else unlisten(); })
      .then(() => invoke<boolean>("network_folders_missing"))
      .then(value => { if (current && !told) setMissing(value); })
      .catch(() => { /* An optional notice never interferes with playback. */ });
    return () => { current = false; stop?.(); };
  }, []);
  if (!missing) return null;
  return <div role="alert" data-network-folders-notice className="flex items-center justify-between gap-3 border-t border-[color:var(--theme-border-soft,#383838)] px-4 py-2 text-xs">
    <span>{t("player.networkFoldersMissing")}</span>
    <button type="button" className="shrink-0 rounded border px-3 py-1" onClick={() => setMissing(false)}>{t("settings.dismissStatus")}</button>
  </div>;
}
