// Stands in for src/components/source/RemoteSource.tsx in the harnesses that
// compile screens by hand and have no React context. `kind` chooses the screen.
export function remoteSource({ t = key => key, i18n, service, kind = "navidrome", logError = () => {} } = {}) {
  return {
    RemoteSource: ({ children }) => children ?? null,
    useRemoteSource: () => ({ kind, service, t, i18n }),
    logRemoteError: (source, what, cause) => logError(what === "search" ? `search.${source}` : `${source}.${what}`, cause),
  };
}
