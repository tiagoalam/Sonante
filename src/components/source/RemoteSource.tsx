import { createContext, useContext, useMemo, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { remoteLibraries, type RemoteKind } from "../../services/navidrome";
import { logError } from "../../utils/frontendDiagnostics";

/**
 * The Subsonic screens also draw Jellyfin: same components, another service.
 * Outside a provider they are the Subsonic ones, exactly as before.
 */
const Kind = createContext<RemoteKind>("navidrome");
export function RemoteSource({ kind, children }: { kind: RemoteKind; children: ReactNode }) {
  return <Kind.Provider value={kind}>{children}</Kind.Provider>;
}

const OWN_KEYS: Record<string, string> = {
  "sources.names.navidrome": "sources.names.jellyfin",
  "explore.sources.navidrome": "explore.sources.jellyfin",
  "sources.navidromeConfigureHint": "sources.jellyfinConfigureHint",
  "sourceHeaders.subsonicDescription": "sourceHeaders.jellyfinDescription",
  "fileInfo.subsonicProvenance": "fileInfo.jellyfinProvenance",
};
/** A text that names Subsonic has its own Jellyfin version; the others are shared. */
export function remoteTextKeys(kind: RemoteKind, key: string): string | string[] {
  if (kind === "navidrome") return key;
  return key.startsWith("navidrome.") ? [`jellyfin.${key.slice(10)}`, key] : OWN_KEYS[key] ?? key;
}

/** Every diagnostic name stays a literal of the allowed list. */
export function logRemoteError(kind: RemoteKind, what: "catalog" | "play" | "search", cause: unknown) {
  const jellyfin = kind === "jellyfin";
  if (what === "catalog") { if (jellyfin) logError("jellyfin.catalog", cause); else logError("navidrome.catalog", cause); }
  else if (what === "play") { if (jellyfin) logError("jellyfin.play", cause); else logError("navidrome.play", cause); }
  else if (jellyfin) logError("search.jellyfin", cause); else logError("search.navidrome", cause);
}

export function useRemoteSource() {
  const kind = useContext(Kind);
  const { t: translate, i18n } = useTranslation();
  const t = useMemo(() => kind === "navidrome" ? translate
    : ((key: string, options?: object) => translate(remoteTextKeys(kind, key) as string, options as never)) as typeof translate, [kind, translate]);
  return { kind, service: remoteLibraries[kind], t, i18n };
}
