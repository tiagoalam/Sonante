import { useEffect, useRef } from "react";
import type { AppConfig } from "../types/config";
import { accountMark, pruneHomeCache, purgeHomeSource } from "./homeCache";
import { sourceEnabled } from "./musicSources";

type Server = { configured: boolean; resolved: boolean; revision: number };

/**
 * Forgets what the Home kept of a source once it is turned off, disconnected or signed into again.
 * It runs with the app, so that it also happens while the Home is not on screen.
 */
export function useHomeCachePrune(config: AppConfig | null, navidrome: Server, jellyfin: Server): void {
  useEffect(() => {
    if (!config) return;
    pruneHomeCache({
      ...(sourceEnabled(config, "local") ? {} : { local: false as const }),
      plex: sourceEnabled(config, "plex") && config.plex_token?.trim()
        ? `${config.plex_server_id ?? ""}:${accountMark(config.plex_token)}` : false,
      ...(!sourceEnabled(config, "navidrome") || (navidrome.resolved && !navidrome.configured) ? { navidrome: false as const } : {}),
      ...(!sourceEnabled(config, "jellyfin") || (jellyfin.resolved && !jellyfin.configured) ? { jellyfin: false as const } : {}),
    });
  }, [config?.sources, config?.plex_token, config?.plex_server_id, navidrome.configured, navidrome.resolved, jellyfin.configured, jellyfin.resolved]);
  // A new connection or a disconnection may be another account.
  const seen = useRef({ navidrome: 0, jellyfin: 0 });
  useEffect(() => {
    for (const [kind, revision] of [["navidrome", navidrome.revision], ["jellyfin", jellyfin.revision]] as const) {
      if (seen.current[kind] !== revision) purgeHomeSource(kind);
      seen.current[kind] = revision;
    }
  }, [navidrome.revision, jellyfin.revision]);
}
