import { useCallback, useEffect, useMemo, useState } from 'react';
import type { AppConfig, MusicSource } from '../types/config';
import type { LocalAlbumCatalogState } from './localAlbumCatalog';
import { localAlbumCatalog } from './localAlbumCatalogSession';
import { sourceEnabled } from './musicSources';
import { remoteLibraries, type RemoteKind } from '../services/navidrome';
import { localSourceReadiness, remoteSourceReadiness, type SourceReadiness } from './sourceReadiness';
interface Inputs {
  config: AppConfig | null; available: boolean; unavailable: boolean; updating: boolean; catalog: LocalAlbumCatalogState;
  sqliteMode?: boolean;
  plexIdentity: object; plexCurrent: boolean; plexLoading: boolean; plexError: boolean; plexAttempt: number; retryPlex: () => void;
  navConfigured: boolean; navRevision: number; jellyfinConfigured?: boolean; jellyfinRevision?: number;
}
/** One bounded page proves catalog availability, including an empty catalog.
 *  It does not enumerate the collection or prepare tracks/playback. */
function useRemoteProbe(kind: RemoteKind, enabled: boolean, configured: boolean, revision: number, available: boolean) {
  const [attempt, setAttempt] = useState(0);
  const context = useMemo(() => ({}), [enabled, configured, revision, attempt]);
  const [probe, setProbe] = useState<{ context: object; phase: SourceReadiness } | null>(null);
  useEffect(() => {
    if (!enabled || !configured || !available) return;
    let current = true;
    const service = remoteLibraries[kind];
    setProbe({ context, phase: 'checking' });
    void (async () => {
      const connection = await service.status();
      if (!current) return;
      if (!connection.connection_id || !connection.account_id) { setProbe({ context, phase: 'error' }); return; }
      await service.albums(connection.connection_id, '', 'name', 0, 18);
      if (!current) return;
      const confirmed = await service.status();
      if (!current) return;
      setProbe({ context, phase: confirmed.connection_id === connection.connection_id && confirmed.account_id === connection.account_id ? 'ready' : 'error' });
    })().catch(() => { if (current) setProbe({ context, phase: 'error' }); });
    return () => { current = false; };
  }, [context, enabled, configured, available]);
  const status: SourceReadiness = !enabled ? 'disabled' : !configured ? 'unconfigured' : probe?.context === context ? probe.phase : 'checking';
  return { status, context, retry: () => setAttempt(value => value + 1) };
}
export function useSourceReadiness(input: Inputs) {
  const { config, available, unavailable, updating, catalog, sqliteMode = false, plexIdentity, plexCurrent, plexLoading, plexError, plexAttempt, retryPlex, navConfigured, navRevision, jellyfinConfigured = false, jellyfinRevision = 0 } = input;
  const local = sourceEnabled(config, 'local') && !config?.first_run;
  const plex = sourceEnabled(config, 'plex') && !config?.first_run;
  const nav = useRemoteProbe('navidrome', sourceEnabled(config, 'navidrome') && !config?.first_run, navConfigured, navRevision, available);
  const jellyfin = useRemoteProbe('jellyfin', sourceEnabled(config, 'jellyfin') && !config?.first_run, jellyfinConfigured, jellyfinRevision, available);
  const plexContext = useMemo(() => ({}), [plexIdentity, plexAttempt]);
  const [observed, setObserved] = useState<Partial<Record<MusicSource, { context: object; phase: 'ready' | 'error' }>>>({});
  useEffect(() => { if (!sqliteMode && local && config?.local_folders.length) localAlbumCatalog.ensureLoaded(updating, available); }, [sqliteMode, local, config?.local_folders, updating, available, catalog.loaded, catalog.loading]);
  const localStatus: SourceReadiness = sqliteMode
    ? !local ? 'disabled' : catalog.error ? 'error' : catalog.loading ? 'busy' : catalog.loaded ? 'ready' : 'checking'
    : localSourceReadiness(local, !!config?.local_folders.length, available, unavailable, updating, catalog);
  const statuses: Record<MusicSource, SourceReadiness> = {
    local: localStatus,
    plex: remoteSourceReadiness(plex, !!config?.plex_server_id && !!config?.plex_token, plexCurrent, plexLoading, plexError),
    navidrome: nav.status,
    jellyfin: jellyfin.status,
  };
  const contexts = { plex: plexContext, navidrome: nav.context, jellyfin: jellyfin.context };
  for (const source of ['plex', 'navidrome', 'jellyfin'] as const) {
    const context = contexts[source];
    if ((statuses[source] === 'ready' || statuses[source] === 'error') && observed[source]?.context === context) statuses[source] = observed[source]!.phase;
  }
  const report = useCallback((source: MusicSource, phase: 'ready' | 'error') => {
    if (source === 'local') return;
    const context = source === 'plex' ? plexContext : source === 'navidrome' ? nav.context : jellyfin.context;
    setObserved(previous => previous[source]?.context === context && previous[source]?.phase === phase ? previous : { ...previous, [source]: { context, phase } });
  }, [plexContext, nav.context, jellyfin.context]);
  const retry = (source: MusicSource) => {
    if (!sourceEnabled(config, source)) return;
    if (source === 'local') { if (available && !updating && !catalog.saveBlocked && !catalog.mpdBusy) localAlbumCatalog.requestRefresh(); }
    else if (source === 'plex') retryPlex();
    else (source === 'jellyfin' ? jellyfin : nav).retry();
  };
  return { statuses, retry, report };
}
