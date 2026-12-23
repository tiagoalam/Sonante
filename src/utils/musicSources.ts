import type { AppConfig, EnabledSources, MusicSource } from '../types/config';
export const MUSIC_SOURCES: readonly MusicSource[] = ['local', 'plex', 'navidrome', 'jellyfin'];
/** What can be turned on here: Jellyfin is Linux only for now. */
export function availableMusicSources(windows: boolean): readonly MusicSource[] {
  return windows ? MUSIC_SOURCES.filter(source => source !== 'jellyfin') : MUSIC_SOURCES;
}
type SourceConfig = Pick<AppConfig, 'sources'>;
// Missing preferences preserve pre-switch installations, including existing Navidrome accounts.
export function sourceEnabled(config: SourceConfig | null | undefined, source: MusicSource): boolean {
  return !!config && (config.sources?.[source] ?? source !== 'jellyfin');
}
export function enabledSources(config: SourceConfig): EnabledSources {
  return { local: sourceEnabled(config, 'local'), plex: sourceEnabled(config, 'plex'), navidrome: sourceEnabled(config, 'navidrome'), ...(sourceEnabled(config, 'jellyfin') ? { jellyfin: true } : {}) };
}
export function withSourceEnabled(config: AppConfig, source: MusicSource, enabled: boolean): AppConfig {
  const { jellyfin, ...sources } = { ...enabledSources(config), [source]: enabled };
  return { ...config, sources: jellyfin ? { ...sources, jellyfin } : sources };
}

export function sourceLocatorEnabled(config: Pick<AppConfig,'sources'>, locator: {kind: string} | null | undefined): boolean {
  return !locator || !MUSIC_SOURCES.includes(locator.kind as MusicSource) || sourceEnabled(config, locator.kind as MusicSource);
}
