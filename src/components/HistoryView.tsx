import { sourceEnabled, sourceLocatorEnabled } from "../utils/musicSources";
import { useEffect, useMemo, useRef, useState } from "react";
import { ArrowLeft, History, Play, Disc3, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { historyService, type ActivitySummary, type HistoryEntry, type HistoryFile } from "../services/history";
import { audioService } from "../services/audio";
import { localAlbumCatalog } from "../utils/localAlbumCatalogSession";
import { localAlbumForMedia } from "../utils/playerNavigation";
import { loadQueuedAlbum, resolveSqliteAlbumForTrack } from "../utils/queueAlbumLoader";
import { usePlaybackAttempt } from "../utils/usePlaybackAttempt";
import { PlaybackRequestNotice } from "./PlaybackRequestNotice";
import { useQueueInsertion } from "./QueueInsertionMenu";
import { LocalBrowserEntry, type LocalBrowserCatalogContext } from "./LocalBrowserView";
import { NavidromeView } from "./NavidromeView";
import { remoteLibraries, type RemoteKind } from "../services/navidrome";
import { RemoteSource } from "./source/RemoteSource";
import { AlbumView } from "./AlbumView";
import { activityWindow, dailyActivity, dailyActivityCounts, summarizeActivity, type ActivityPeriod } from "../utils/musicInsights";
import type { AppConfig } from "../types/config";
import type { PlexAlbum } from "../types/plex";
import type { PlaybackStatus } from "../types/audio";
export function HistoryView({ config, plexIdentity, status, active, isPlaybackAvailable, catalogRefreshRevision, localBrowserCatalogContext, appliance = false }: {
  config: AppConfig; plexIdentity: object; status: PlaybackStatus; active: boolean; isPlaybackAvailable: boolean; catalogRefreshRevision: number;
  localBrowserCatalogContext: LocalBrowserCatalogContext; appliance?: boolean;
}) {
  const { t, i18n } = useTranslation();
  const [data, setData] = useState<HistoryFile | null>(null), [error, setError] = useState(false), [busy, setBusy] = useState(false);
  const [source, setSource] = useState<"all" | "local" | "plex" | "navidrome" | "jellyfin">("all");
  const [period, setPeriod] = useState<ActivityPeriod>("thirtyDays");
  const [eventActivity, setEventActivity] = useState<ActivitySummary | null>(null), [eventActivityError, setEventActivityError] = useState(false);
  const [monthEventActivity, setMonthEventActivity] = useState<ActivitySummary | null>(null), [yearEventActivity, setYearEventActivity] = useState<ActivitySummary | null>(null);
  const [confirmClear, setConfirmClear] = useState(false);
  const [detail, setDetail] = useState<{ context: object; local?: string; plex?: PlexAlbum; remote?: {kind:RemoteKind;account_id:string;id:string} } | null>(null);
  const context = useMemo(() => ({}), [plexIdentity, JSON.stringify(config.local_folders), config.sources, active]);
  const live = useRef<object | null>(context); live.current = context;
  const owner = useRef(false);
  useEffect(() => { live.current = context; return () => { if (live.current === context) live.current = null; }; }, [context]);
  const loadVersion = useRef(0);
  useEffect(() => {
    if (!active) return;
    let current = true; let unlisten: (() => void) | undefined;
    const reload = () => {
      if (!current || owner.current) return;
      const version = ++loadVersion.current;
      void historyService.list().then(value => { if (current && loadVersion.current === version) { setData(value); setError(false); } })
        .catch(() => { if (current && loadVersion.current === version) setError(true); });
    };
    void historyService.subscribe(reload).then(stop => { if (current) { unlisten = stop; reload(); } else stop(); }).catch(() => { if (current) reload(); });
    return () => { current = false; loadVersion.current++; unlisten?.(); };
  }, [active, context]);
  const request = usePlaybackAttempt(context, "player.request");
  const actions = useQueueInsertion(context, active && isPlaybackAvailable);
  const now = Date.now();
  const visibleSource = source === "all" || sourceEnabled(config, source) ? source : "all";
  const sourceFilter = visibleSource === "all" ? undefined : visibleSource;
  const records = data?.entries.filter(entry => sourceLocatorEnabled(config, entry.track.media_locator)) ?? [];
  const legacyActivity = useMemo(() => summarizeActivity(records, period, now), [records, period]);
  const monthLegacyActivity = useMemo(() => summarizeActivity(records, "month", now), [records]);
  const yearLegacyActivity = useMemo(() => summarizeActivity(records, "year", now), [records]);
  const range = activityWindow(period, now), monthRange = activityWindow("month", now), yearRange = activityWindow("year", now);
  useEffect(() => {
    if (!active) return;
    let current = true;
    setEventActivity(null); setEventActivityError(false);
    void Promise.all([historyService.activity(range.start, range.end, sourceFilter), historyService.activity(monthRange.start, monthRange.end, sourceFilter), historyService.activity(yearRange.start, yearRange.end, sourceFilter)])
      .then(([selected, month, year]) => { if (current) { setEventActivity(selected); setMonthEventActivity(month); setYearEventActivity(year); } })
      .catch(() => { if (current) setEventActivityError(true); });
    return () => { current = false; };
  }, [active, period, sourceFilter, data?.enabled, data?.entries.length]);
  const activity = eventActivity;
  const days = useMemo(() => activity ? dailyActivityCounts(activity.dailyCounts, now) : dailyActivity(records, now), [activity, records]);
  const maxDay = Math.max(1, ...days.map(day => day.count));
  const configure = async (enabled?: boolean, clear = false) => {
    if (owner.current) return; owner.current = true; loadVersion.current++; setBusy(true); setError(false);
    try { const value = await historyService.configure(enabled, clear); if (live.current === context) { setData(value); setConfirmClear(false); } }
    catch { if (live.current === context) { setError(true); if (enabled === false) setData(value => value && ({ ...value, enabled: false })); } }
    finally { owner.current = false; if (live.current === context) setBusy(false); }
  };
  const openAlbum = async (entry: HistoryEntry) => {
    if (owner.current || !active || !isPlaybackAvailable) return; owner.current = true; setBusy(true); setError(false);
    try {
      const locator = entry.track.media_locator;
      if (!sourceLocatorEnabled(config, locator)) return;
      if (locator?.kind === "local") {
        const sqliteLocator = locator.uri.startsWith("sqlite-track://") || locator.uri.startsWith("sqlite-cue://");
        let albumId: string | null;
        if (sqliteLocator) albumId = (await resolveSqliteAlbumForTrack(locator.uri)).album.id;
        else {
          const catalog = localAlbumCatalog.getSnapshot();
          const albums = catalog.loaded ? catalog.albums : await audioService.getLocalAlbums();
          albumId = localAlbumForMedia({ kind: "local", uri: locator.uri, queue_index: 0 }, albums)?.id ?? null;
        }
        if (!albumId) throw "HISTORY_UNAVAILABLE";
        if (live.current === context) setDetail({ context, local: albumId });
      } else if (locator?.kind === "navidrome" || locator?.kind === "jellyfin") {
        const navigation = await remoteLibraries[locator.kind].songNavigation(locator);
        if (live.current === context) setDetail({context,remote:{kind:locator.kind,account_id:navigation.account_id,id:navigation.album_id}});
      } else if (locator?.kind === "plex") {
        const navigation = await historyService.plexNavigation(entry.id);
        if (live.current === context) setDetail({ context, plex: navigation.album });
      }
    } catch { if (live.current === context) setError(true); }
    finally { owner.current = false; if (live.current === context) setBusy(false); }
  };
  const currentDetail = detail?.context === context ? detail : null;
  if (currentDetail) return <div className="flex flex-1 min-w-0 min-h-0 flex-col">
    {currentDetail.local ? <><button type="button" className="px-8 py-3 text-left text-sm" onClick={() => setDetail(null)}><ArrowLeft className="inline mr-2" size={16} />{t("history.title")}</button>
      <LocalBrowserEntry catalogContext={localBrowserCatalogContext} initialAlbumId={currentDetail.local} onAlbumNavigationBack={() => setDetail(null)} catalogRefreshRevision={catalogRefreshRevision}
        isPlaybackAvailable={isPlaybackAvailable && active} isLibraryUpdating={status.is_updating} onlineArtworkEnabled={config.online_artwork_enabled} configuredLocalFolders={config.local_folders} /></>
      : currentDetail.remote ? <RemoteSource kind={currentDetail.remote.kind}><NavidromeView available={isPlaybackAvailable && active} embedded initialAlbum={currentDetail.remote} onAlbumBack={() => setDetail(null)} /></RemoteSource>
      : currentDetail.plex && <AlbumView album={currentDetail.plex} active={active} onBack={() => setDetail(null)} isPlaybackAvailable={isPlaybackAvailable} />}
  </div>;
  const entries = data?.entries.filter(entry => sourceLocatorEnabled(config, entry.track.media_locator) && (visibleSource === "all" || entry.track.media_locator?.kind === visibleSource)) ?? [];
  return <section className="flex min-w-0 flex-1 flex-col overflow-y-auto bg-[var(--theme-surface-base,#121212)]">
    <header className="flex flex-wrap items-center justify-between gap-4 border-b border-[color:var(--theme-border-soft,#333)] p-8">
      <div><h1 className="flex items-center gap-3 text-2xl font-bold"><History size={25} />{t("history.title")}</h1><p className="mt-2 text-xs text-[color:var(--theme-fg-muted,#888)]">{t("history.hint")}</p></div>
      <div className="flex flex-wrap items-center gap-4 text-sm"><label className="flex items-center gap-2"><input type="checkbox" checked={data?.enabled ?? false} disabled={!data || busy} onChange={event => void configure(event.target.checked)} />{t("history.record")}</label>
        <button type="button" disabled={!data?.entries.length || busy} onClick={() => setConfirmClear(true)}><Trash2 className="inline mr-2" size={15} />{t("history.clear")}</button></div>
    </header>
    {confirmClear && <div role="alert" className="m-6 rounded-lg border border-[color:var(--theme-border-soft,#444)] p-4 text-sm"><p>{t("history.confirmClear")}</p><div className="mt-3 flex gap-5"><button type="button" disabled={busy} onClick={() => void configure(undefined, true)}>{t("history.clear")}</button><button type="button" disabled={busy} onClick={() => setConfirmClear(false)}>{t("settings.cancel")}</button></div></div>}
    <PlaybackRequestNotice failure={request.failure} />{actions.notice}{actions.menu}
    {error && <p role="alert" className="m-6 text-sm">{t("history.failed")}</p>}
    {data && <section aria-labelledby="music-activity-title" className="mx-4 my-4 rounded-xl border border-[color:var(--theme-border-soft,#333)] bg-[var(--theme-surface-panel,#181818)] p-4 md:mx-8 md:p-6" data-music-activity={appliance ? "appliance" : "desktop"}>
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div><h2 id="music-activity-title" className="text-lg font-bold">{t("history.activityTitle")}</h2>
          <p className="mt-1 max-w-3xl text-xs text-[color:var(--theme-fg-muted,#999)]">{t(data.enabled ? "history.eventActivityHint" : "history.activityPaused")}</p>
          {activity && <p data-history-coverage className="mt-1 text-[11px] text-[color:var(--theme-fg-muted,#999)]">{t("history.coverageSince", { date: new Date(activity.coverageStartedAt).toLocaleDateString(i18n.language) })}</p>}</div>
        <div role="group" aria-label={t("history.activityPeriod")} className="flex flex-wrap gap-2">{(["sevenDays", "thirtyDays", "year", "all"] as const).map(value => <button key={value} type="button" aria-pressed={period === value}
          onClick={() => setPeriod(value)} className={`min-h-10 rounded-lg border px-3 py-2 text-xs focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[color:var(--theme-border-accent,#e5a00d)] ${period === value ? "border-[color:var(--theme-border-accent,#e5a00d)] bg-[var(--theme-surface-accent,#332b15)]" : "border-[color:var(--theme-border-soft,#333)]"}`}>{t(`history.period.${value}`)}</button>)}</div>
      </div>
      <div className="mt-4 grid grid-cols-1 gap-3 sm:grid-cols-3">
        <div data-activity-count="tracks" className="rounded-lg bg-[var(--theme-surface-base,#121212)] p-3"><p className="text-xs text-[color:var(--theme-fg-muted,#999)]">{t(activity ? "history.registeredPlays" : "history.distinctTracks")}</p><p data-activity-value className="mt-1 text-2xl font-semibold tabular-nums">{activity?.plays ?? legacyActivity.trackRecords}</p><p className="mt-1 text-xs text-[color:var(--theme-fg-muted,#999)]">{activity ? t("history.distinctTrackCount", { count: activity.distinctTracks }) : t("history.legacyCoverage")}</p></div>
        <div data-activity-count="sources" className="rounded-lg bg-[var(--theme-surface-base,#121212)] p-3"><p className="text-xs text-[color:var(--theme-fg-muted,#999)]">{t("history.sourcesRepresented")}</p><p data-activity-value className="mt-1 text-2xl font-semibold tabular-nums">{Object.keys(activity?.sourceCounts ?? legacyActivity.sourceCounts).length}</p><p className="mt-1 text-xs text-[color:var(--theme-fg-muted,#999)]">{Object.entries(activity?.sourceCounts ?? legacyActivity.sourceCounts).map(([key, count]) => `${t(`history.${key}`)} ${count}`).join(" · ") || t("history.noActivity")}</p></div>
        <div data-activity-count="days" className="rounded-lg bg-[var(--theme-surface-base,#121212)] p-3"><p className="text-xs text-[color:var(--theme-fg-muted,#999)]">{t("history.activeDays")}</p><p data-activity-value className="mt-1 text-2xl font-semibold tabular-nums">{activity?.activeDays ?? legacyActivity.activeDays}</p></div>
      </div>
      {eventActivityError && <p role="status" className="mt-3 text-xs text-[color:var(--theme-fg-muted,#999)]">{t("history.eventActivityUnavailable")}</p>}
      <div className="mt-4 grid grid-cols-1 gap-4 lg:grid-cols-[minmax(0,1.4fr)_minmax(240px,1fr)]">
        {(activity?.plays ?? legacyActivity.trackRecords) > 0 ? <figure aria-label={t("history.lastSevenDays")} className="min-w-0 rounded-lg bg-[var(--theme-surface-base,#121212)] p-3">
          <figcaption className="text-xs font-semibold">{t("history.lastSevenDays")}</figcaption>
          <div className="mt-3 flex h-20 items-end gap-2" role="img" aria-label={days.map(item => `${item.day}: ${item.count}`).join(", ")}>
            {days.map(item => <div key={item.day} title={`${item.day}: ${item.count}`} className="flex h-full min-w-0 flex-1 flex-col items-center justify-end gap-1">
              <div className="w-full max-w-8 rounded-t bg-[var(--theme-control-accent,#e5a00d)]" style={{ height: `${item.count ? Math.max(8, item.count / maxDay * 100) : 3}%` }} />
              <span className="text-[9px] text-[color:var(--theme-fg-muted,#999)]">{new Date(`${item.day}T00:00:00Z`).toLocaleDateString(i18n.language, { weekday: "short", timeZone: "UTC" })}</span>
            </div>)}
          </div>
        </figure> : <p role="status" className="min-w-0 rounded-lg bg-[var(--theme-surface-base,#121212)] p-3 text-sm text-[color:var(--theme-fg-muted,#999)]">{t("history.newUserActivity")}</p>}
        <aside className="grid grid-cols-1 gap-2 sm:grid-cols-2 lg:grid-cols-1">
          <div className="rounded-lg bg-[var(--theme-surface-base,#121212)] p-3"><p className="text-xs font-semibold">{t("history.monthlyRecap")}</p><p className="mt-1 text-sm tabular-nums">{monthEventActivity ? t("history.registeredPlaysCount", { count: monthEventActivity.plays }) : t("history.recordsInPeriod", { count: monthLegacyActivity.trackRecords })}</p></div>
          <div className="rounded-lg bg-[var(--theme-surface-base,#121212)] p-3"><p className="text-xs font-semibold">{t("history.yearlyRecap")}</p><p className="mt-1 text-sm tabular-nums">{yearEventActivity ? t("history.registeredPlaysCount", { count: yearEventActivity.plays }) : t("history.recordsInPeriod", { count: yearLegacyActivity.trackRecords })}</p></div>
          <div className="rounded-lg bg-[var(--theme-surface-base,#121212)] p-3"><p className="text-xs font-semibold">{t("history.topLocalAlbums")}</p>{activity?.topLocalAlbums.length ? <ol className="mt-2 space-y-1">{activity.topLocalAlbums.slice(0, 5).map((item, index) => <li key={`${index}:${item.album}`} className="flex min-w-0 justify-between gap-2 text-xs"><span className="truncate">{item.album || t("explore.untitled")}</span><span className="shrink-0 tabular-nums">{item.plays}</span></li>)}</ol> : <p className="mt-1 text-xs text-[color:var(--theme-fg-muted,#999)]">{t("history.noActivity")}</p>}</div>
        </aside>
      </div>
    </section>}
    <nav aria-label={t("history.sources")} className="flex gap-3 px-8 py-5">{(["all", "local", "plex", "navidrome", "jellyfin"] as const).filter(item => item === "all" || sourceEnabled(config, item)).map(item => <button key={item} type="button" aria-pressed={visibleSource === item} onClick={() => setSource(item)} className={`rounded-lg border px-5 py-2 text-sm ${visibleSource === item ? "border-[color:var(--theme-border-accent,#e5a00d)] bg-[var(--theme-surface-accent,#332b15)]" : "border-[color:var(--theme-border-soft,#333)]"}`}>{t(`history.${item}`)}</button>)}</nav>
    {!data && !error && <p role="status" className="px-8 text-sm">{t("plex.loading")}</p>}
    {data && !entries.length && <p className="px-8 py-10 text-sm text-[color:var(--theme-fg-muted,#888)]">{t("history.empty")}</p>}
    <ol className="px-8 pb-8">{entries.map(entry => <li key={entry.id} onContextMenu={event => actions.open(event, {
      track: entry.track,
      current: () => live.current === context && sourceLocatorEnabled(config, entry.track.media_locator),
      ...(entry.track.media_locator?.kind === "local" ? { album: () => loadQueuedAlbum(entry.track) } : {}),
    })} className="flex items-center gap-4 border-b border-[color:var(--theme-border-soft,#222)] py-3">
      <button type="button" className="shrink-0 rounded-lg p-3 hover:bg-[var(--theme-surface-raised,#252525)]" disabled={!active || !isPlaybackAvailable} aria-label={t("history.play", { title: entry.track.title })} onClick={() => void request.run(intent => audioService.playTracks([entry.track], 0, intent))}><Play size={17} /></button>
      <div className="min-w-0 flex-1"><p className="truncate text-sm font-semibold">{entry.track.title}</p><p className="truncate text-xs text-[color:var(--theme-fg-muted,#888)]">{entry.track.artist} · {entry.track.album}</p>
        <p className="mt-1 text-[11px] text-[color:var(--theme-fg-muted,#888)]">{t(`history.${entry.track.media_locator?.kind ?? "local"}`)} · {new Date(entry.played_at).toLocaleString(i18n.language)}</p></div>
      <button type="button" disabled={busy || !active || !isPlaybackAvailable} onClick={() => void openAlbum(entry)} title={t("history.openAlbum")} aria-label={t("history.openAlbum")}><Disc3 size={18} /></button>{actions.trigger({ track: entry.track })}
    </li>)}</ol>
  </section>;
}
