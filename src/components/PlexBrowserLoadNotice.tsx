import { useTranslation } from "react-i18next";
import type { PlexBrowserLoadState } from "../utils/plexBrowserLoadState";
import { SourceState } from "./source/SourceBrowser";

export function PlexBrowserLoadNotice({ state, compact, onRetry, offline = false }: {
  state: PlexBrowserLoadState | null;
  compact: boolean;
  onRetry: () => void;
  /** The last failure was the connection itself. */
  offline?: boolean;
}) {
  const { t } = useTranslation();
  if (!state) return null;
  const loading = state === "libraries_loading" || state === "catalog_loading";
  const failed = state === "libraries_error" || state === "catalog_error";
  return <div data-plex-load-state={state}><SourceState compact={compact}
    kind={loading ? "loading" : failed ? offline ? "offline" : "error" : "empty"}
    message={failed && offline ? t("sourceBrowser.offline")
      : t(state === "libraries_loading" ? "plex.loadingLibraries" : state === "libraries_error" ? "plex.librariesUnavailable"
        : state === "catalog_loading" ? "plex.loadingCatalog" : state === "catalog_error" ? "plex.catalogUnavailable" : "plex.noLibraries")}
    action={loading ? undefined : { label: t("sourceBrowser.retry"), onClick: onRetry }} /></div>;
}
