import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Server } from "lucide-react";
import { serverListensService, type ServerListensStatus } from "../services/serverListens";
import type { ServerSource } from "../services/serverListens";

const SOURCES: [ServerSource, string][] = [["plex", "Plex"], ["navidrome", "Subsonic"], ["jellyfin", "Jellyfin"]];
const muted = "text-xs leading-relaxed text-[color:var(--theme-fg-muted,#aaaaaa)]";

/** One key per server, off from the factory: telling it what was listened to. */
export function ServerListensSetting() {
  const { t } = useTranslation();
  const id = useId();
  const [status, setStatus] = useState<ServerListensStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    void serverListensService.status().then((next) => { if (mounted.current) setStatus(next); })
      .catch(() => { if (mounted.current) setFailed(true); });
    return () => { mounted.current = false; };
  }, []);
  const change = async (source: ServerSource, enabled: boolean) => {
    setBusy(true);
    setFailed(false);
    try {
      const next = await serverListensService.setEnabled(source, enabled);
      if (mounted.current) setStatus(next);
    } catch {
      if (mounted.current) setFailed(true);
    } finally {
      if (mounted.current) setBusy(false);
    }
  };
  return <fieldset data-settings-section="server-listens" className="settings-section" aria-describedby={`${id}-help`}>
    <legend className="settings-section-title"><Server size={14} />{t("serverListens.title")}</legend>
    <p id={`${id}-help`} className={muted}>{t("serverListens.help")}</p>
    <p className={muted}>{t("serverListens.double")}</p>
    {SOURCES.map(([source, name]) => <div key={source} className="space-y-1">
      <label className="flex items-center gap-2 text-xs">
        <input type="checkbox" className="accent-[var(--theme-control-accent,#E5A00D)]" checked={status?.[source].enabled ?? false}
          disabled={busy || !status?.available} onChange={(event) => void change(source, event.target.checked)} />
        {t("serverListens.enable", { server: name })}
      </label>
      {source === "plex" && <p className={muted}>{t("serverListens.plex")}</p>}
      {status?.[source].enabled && status[source].pending > 0 && <p className={muted} role="status">
        {t("serverListens.pending", { number: status[source].pending })}</p>}
    </div>)}
    {(failed || status?.available === false) && <p role="alert" className="text-xs text-[color:var(--theme-fg-accent,#E5A00D)]">{t("serverListens.unavailable")}</p>}
  </fieldset>;
}
