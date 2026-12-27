import React, { useCallback, useEffect, useState, useSyncExternalStore } from "react";
import { HardDrive, Search, RefreshCw, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { sqliteLibrary, type Source, type SqliteIndexProgress, type TrashResult, type TrashSource } from "../services/sqliteLibrary";
import { localizedSqliteError } from "../utils/catalogErrorText";
import { LibraryDetailsNotice } from "./LibraryDetailsNotice";
import { MigrationBackupsNotice } from "./MigrationBackupsNotice";
import { logError } from "../utils/frontendDiagnostics";
import { localArtworkEnrichment } from "../utils/localArtworkSession";

interface Props {
  sources: Source[];
  progress: SqliteIndexProgress | null;
  busy: boolean;
  onAddFolder: () => void;
  onVerify: (sourceId: string) => Promise<boolean>;
  onReindex: (sourceId: string) => Promise<void>;
  onRemove: (sourceId: string) => Promise<void>;
  onCatalogChanged?: () => Promise<void>;
  onlineArtworkEnabled: boolean;
  onOnlineArtworkEnabledChange: (enabled: boolean) => void;
  onSearchMissingArtwork: () => void;
  artworkCatalogReady: boolean;
}

/** Settings entry point for SQLite source maintenance and the unavailable-file trash. */
export const SqliteSourcesSettings: React.FC<Props> = ({
  sources, progress, busy, onAddFolder, onVerify, onReindex, onRemove, onCatalogChanged,
  onlineArtworkEnabled = false, onOnlineArtworkEnabledChange = () => {},
  onSearchMissingArtwork = () => {}, artworkCatalogReady = false,
}) => {
  const { t } = useTranslation();
  const artworkSearch = useSyncExternalStore(localArtworkEnrichment.subscribe, localArtworkEnrichment.getSnapshot, localArtworkEnrichment.getSnapshot);
  const [confirmRemoval, setConfirmRemoval] = useState<number | null>(null);
  const [trash, setTrash] = useState<TrashResult | null>(null);
  const [trashLoading, setTrashLoading] = useState(false);
  const [trashError, setTrashError] = useState<string | null>(null);
  const [trashFeedback, setTrashFeedback] = useState<string | null>(null);
  const [purgingSource, setPurgingSource] = useState<number | null>(null);
  const [missing, setMissing] = useState<number[]>([]);
  const [locating, setLocating] = useState<number | null>(null);
  const [locateFeedback, setLocateFeedback] = useState<{ source: number; text: string } | null>(null);
  const operationError = progress?.phase === "failed" ? localizedSqliteError(t, progress.errorMessage) : null;
  const sourceIds = sources.map(source => source.id).join(",");

  const reloadTrash = useCallback(async () => {
    setTrashLoading(true);
    setTrashError(null);
    try {
      setTrash(await sqliteLibrary.trash());
    } catch (error) {
      setTrashError(t("sqliteLibrary.trashLoadFailed"));
      logError("sqlite-library.trash", error);
    } finally {
      setTrashLoading(false);
    }
  }, [t]);

  useEffect(() => { void reloadTrash(); }, [reloadTrash, sourceIds]);

  const sourceState = sources.map(source => `${source.id}:${source.generation}`).join(",");
  const reloadMissing = useCallback(async () => {
    try { setMissing(await sqliteLibrary.missingFolders()); }
    catch (error) { logError("sqlite-library.missing-folders", error); }
  }, []);
  useEffect(() => { void reloadMissing(); }, [reloadMissing, sourceState]);

  const locateFolder = async (source: Source) => {
    if (busy || locating !== null) return;
    setLocating(source.id);
    setLocateFeedback(null);
    let token: string | undefined;
    try {
      token = (await sqliteLibrary.chooseFolder())?.token;
      if (!token) return;
      const found = await sqliteLibrary.relocationMatches(source.id, token);
      if (found.matched === 0) {
        setLocateFeedback({ source: source.id, text: t("sqliteLibrary.locateNoMatch", found) });
        return;
      }
      if (!window.confirm(t("sqliteLibrary.locateConfirm", found))) return;
      await sqliteLibrary.relocate(source.id, token);
      token = undefined;
      await reloadMissing();
      await reloadTrash();
      try { await onCatalogChanged?.(); }
      catch (error) { logError("sqlite-library.locate-refresh", error); }
    } catch (error) {
      logError("sqlite-library.locate", error);
      const message = error instanceof Error ? error.message : String(error);
      setLocateFeedback({ source: source.id, text: message.startsWith("SQLITE_SOURCE_OVERLAP")
        ? localizedSqliteError(t, message) ?? t("sqliteLibrary.locateFailed") : t("sqliteLibrary.locateFailed") });
    } finally {
      if (token) await sqliteLibrary.cancelFolderSelection(token).catch(() => {});
      setLocating(null);
    }
  };

  // `key` names one entry; without it, every entry of the source that may leave.
  const removeFromCatalog = async (source: TrashSource, key?: string) => {
    if (busy || purgingSource !== null) return;
    const keys = key === undefined ? undefined : [key];
    setPurgingSource(source.sourceId);
    setTrashFeedback(null);
    try {
      // The disk is read again now: the question tells what is true at this moment.
      const effects = await sqliteLibrary.removalEffects(source.sourceId, keys);
      if (effects.blocked || effects.count === 0) {
        setTrashFeedback(effects.blocked ? t(`sqliteLibrary.removalBlocked.${effects.blocked}`) : t("sqliteLibrary.removalNothing"));
        await reloadTrash();
        return;
      }
      const question = [
        t("sqliteLibrary.purgeConfirm", { count: effects.count }),
        t("sqliteLibrary.purgeEffects", effects),
        t(effects.sameStorage ? "sqliteLibrary.sameStorage" : "sqliteLibrary.unknownStorage"),
      ].join("\n\n");
      if (!window.confirm(question)) return;
      const result = await sqliteLibrary.purgeTrash(source.sourceId, keys);
      setTrashFeedback([t("sqliteLibrary.purgeResult", result),
        result.reason ? t(`sqliteLibrary.removalBlocked.${result.reason}`) : ""].filter(Boolean).join(" "));
      await reloadTrash();
      try { await onCatalogChanged?.(); }
      catch (error) { logError("sqlite-library.trash-refresh", error); }
    } catch (error) {
      setTrashFeedback(t("sqliteLibrary.purgeFailed"));
      logError("sqlite-library.purge-trash", error);
      await reloadTrash();
    } finally {
      setPurgingSource(null);
    }
  };

  const operationLabel = progress?.operation === "verify" ? t("sqliteLibrary.incrementalUpdate")
    : progress?.operation === "reindex" ? t("sqliteLibrary.fullReindex") : null;

  return <section data-settings-section="sqlite-sources" className="settings-section" aria-label={t("sqliteLibrary.sources")}>
    <div className="flex flex-wrap items-center justify-between gap-2">
      <h3 className="settings-section-title">
        <HardDrive size={14} />{t("sqliteLibrary.sources")}
      </h3>
      <button type="button" onClick={onAddFolder} disabled={busy}
        className="rounded bg-[#E5A00D] px-3 py-1.5 text-xs font-bold text-black disabled:cursor-not-allowed disabled:opacity-50">
        {busy ? t("sqliteLibrary.indexing") : t("sqliteLibrary.addFolder")}
      </button>
    </div>

    <MigrationBackupsNotice />
    <LibraryDetailsNotice />
    {operationError && <p role="alert" className="text-[11px] text-[color:var(--theme-fg-error,var(--color-red-400))]">{operationError}</p>}
    {progress && progress.phase !== "failed" && progress.phase !== "completed" &&
      <p role="status" className="text-[11px] text-[color:var(--theme-fg-secondary,#999)]">
        {progress.sourceName}{operationLabel ? ` · ${operationLabel}` : ""} · {t(`sqliteLibrary.activity.phase.${progress.phase}`)}
      </p>}

    <div className="max-h-72 space-y-2 overflow-y-auto rounded-lg border border-[color:var(--theme-border-soft,#2B2B2B)] bg-[var(--theme-surface-base,#121212)] p-2.5">
      {sources.length === 0 ? <p className="py-3 text-center text-[11px] text-[color:var(--theme-fg-muted,#777)]">{t("sqliteLibrary.openHint")}</p> : sources.map(source =>
        <article key={source.id} className="rounded-lg border border-[color:var(--theme-border-soft,#242424)] bg-[var(--theme-surface-panel,#181818)] p-3">
          <div className="flex min-w-0 items-start justify-between gap-3">
            <div className="min-w-0">
              <h4 className="truncate text-xs font-semibold text-[color:var(--theme-fg-primary,#fff)]" title={source.displayName}>{source.displayName}</h4>
              <p className="mt-1 text-[11px] text-[color:var(--theme-fg-muted,#888)]">
                {source.trackCount} {t("sqliteLibrary.sourceTrackCount")} · {t("sqliteLibrary.generation", { generation: source.generation })}
              </p>
            </div>
            <button type="button" disabled={busy} onClick={() => setConfirmRemoval(source.id)}
              title={t("sqliteLibrary.removeSource")} className="shrink-0 rounded px-2 py-1 text-[11px] text-[color:var(--theme-fg-error,#f87171)] hover:bg-[var(--theme-surface-raised,#242424)] disabled:opacity-50">
              <Trash2 size={12} className="mr-1 inline" />{t("sqliteLibrary.removeShort")}
            </button>
          </div>

          {missing.includes(source.id) && <div className="mt-2 flex flex-wrap items-center justify-between gap-2">
            <p role="alert" className="text-[11px] text-[color:var(--theme-fg-error,var(--color-red-400))]">{t("sqliteLibrary.folderMissing")}</p>
            <button type="button" disabled={busy || locating !== null} onClick={() => void locateFolder(source)}
              className="shrink-0 rounded border border-[color:var(--theme-border-soft,#383838)] px-3 py-1.5 text-[11px] text-[color:var(--theme-fg-secondary,#bbb)] disabled:opacity-40">
              {t("sqliteLibrary.locateFolder")}</button>
          </div>}
          {locateFeedback?.source === source.id && <p role="status" className="mt-2 text-[11px] text-[color:var(--theme-fg-secondary,#bbb)]">{locateFeedback.text}</p>}

          <div className="mt-3 rounded border border-[color:var(--theme-border-soft,#292929)] p-3" role="group" aria-label={t("sqliteLibrary.libraryMaintenance")}>
            <h5 className="text-[11px] font-semibold text-[color:var(--theme-fg-secondary,#ccc)]">{t("sqliteLibrary.libraryMaintenance")}</h5>
            <div className="mt-2 grid gap-3 sm:grid-cols-2">
              <div className="flex items-center justify-between gap-3">
                <div><p className="text-xs text-[color:var(--theme-fg-primary,#fff)]">{t("sqliteLibrary.incrementalUpdate")}</p>
                  <p className="text-[10px] text-[color:var(--theme-fg-muted,#888)]">{t("sqliteLibrary.incrementalUpdateDescription")}</p></div>
                <button type="button" disabled={busy} title={t("sqliteLibrary.incrementalUpdateDescription")}
                  onClick={() => void onVerify(`sqlite-${source.id}`).catch(() => {})}
                  className="shrink-0 rounded px-2 py-1 text-[11px] text-[color:var(--theme-fg-secondary,#bbb)] hover:bg-[var(--theme-surface-raised,#242424)] disabled:opacity-50">
                  <RefreshCw size={12} className="mr-1 inline" />{t("sqliteLibrary.incrementalUpdateAction")}
                </button>
              </div>
              <div className="flex items-center justify-between gap-3">
                <div><p className="text-xs text-[color:var(--theme-fg-primary,#fff)]">{t("sqliteLibrary.fullReindex")}</p>
                  <p className="text-[10px] text-[color:var(--theme-fg-muted,#888)]">{t("sqliteLibrary.fullReindexDescription")}</p></div>
                <button type="button" disabled={busy} title={t("sqliteLibrary.fullReindexDescription")}
                  onClick={() => void onReindex(`sqlite-${source.id}`).catch(() => {})}
                  className="shrink-0 rounded px-2 py-1 text-[11px] text-[color:var(--theme-fg-secondary,#bbb)] hover:bg-[var(--theme-surface-raised,#242424)] disabled:opacity-50">
                  <RefreshCw size={12} className="mr-1 inline" />{t("sqliteLibrary.fullReindexAction")}
                </button>
              </div>
            </div>
          </div>

          {confirmRemoval === source.id && <div role="alertdialog" aria-label={t("sqliteLibrary.removeSource")} className="mt-3 rounded border border-[color:var(--theme-border-soft,#333)] p-3 text-[11px]">
            <p>{t("sqliteLibrary.removeConfirm", { source: source.displayName })}</p>
            <div className="mt-2 flex justify-end gap-2">
              <button type="button" disabled={busy} onClick={() => setConfirmRemoval(null)} className="rounded px-2 py-1 hover:bg-[var(--theme-surface-raised,#242424)]">{t("settings.cancel")}</button>
              <button type="button" disabled={busy} onClick={() => {
                void onRemove(`sqlite-${source.id}`).then(() => setConfirmRemoval(null)).catch(() => {});
              }} className="rounded bg-[var(--theme-surface-raised,#242424)] px-2 py-1 text-[color:var(--theme-fg-error,#f87171)] disabled:opacity-50">{t("sqliteLibrary.removeShort")}</button>
            </div>
          </div>}
        </article>)
      }
    </div>
    <p className="text-[10px] leading-relaxed text-[color:var(--theme-fg-muted,#777)]">{t("sqliteLibrary.sourceRemovalFilesPreserved")}</p>

    <section className="settings-section" data-settings-section="sqlite-trash" aria-label={t("sqliteLibrary.trashTitle")}>
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div><h3 className="settings-section-title"><Trash2 size={14} />{t("sqliteLibrary.trashTitle")}</h3>
          <p className="text-[11px] text-[color:var(--theme-fg-secondary,#aaa)]">{t("sqliteLibrary.trashCount", { count: trash?.total ?? 0 })}</p>
          <p className="mt-1 text-[10px] leading-relaxed text-[color:var(--theme-fg-muted,#888)]">{t("sqliteLibrary.trashNoPhysicalDelete")}</p></div>
        <button type="button" onClick={() => void reloadTrash()} disabled={busy || trashLoading || purgingSource !== null}
          className="rounded border border-[color:var(--theme-border-soft,#383838)] px-3 py-1.5 text-[11px] text-[color:var(--theme-fg-secondary,#bbb)] disabled:opacity-50">
          {trashLoading ? t("sqliteLibrary.trashLoading") : t("sqliteLibrary.refreshTrashList")}
        </button>
      </div>
      {trashError && <p role="alert" className="mt-2 text-[11px] text-[color:var(--theme-fg-error,var(--color-red-400))]">{trashError}</p>}
      {trashFeedback && <p role="status" className="mt-2 text-[11px] text-[color:var(--theme-fg-secondary,#bbb)]">{trashFeedback}</p>}
      {trash && trash.total === 0 && <p className="mt-2 text-[11px] text-[color:var(--theme-fg-muted,#888)]">{t("sqliteLibrary.trashEmpty")}</p>}
      <div className="mt-3 space-y-2">{sources.map(source => {
        const sourceTrash = trash?.sources.find(item => item.sourceId === source.id);
        if (!sourceTrash || sourceTrash.total === 0) return null;
        const eligible = sourceTrash.files.filter(file => file.eligible).length;
        return <article key={source.id} className="rounded-lg border border-[color:var(--theme-border-soft,#2B2B2B)] bg-[var(--theme-surface-base,#121212)] p-3">
          <div className="flex flex-wrap items-start justify-between gap-3">
            <div><h4 className="text-xs font-semibold text-[color:var(--theme-fg-primary,#fff)]">{source.displayName}</h4>
              <p className="mt-1 text-[10px] text-[color:var(--theme-fg-muted,#888)]">
                {t(sourceTrash.originStatus === "confirmed" ? "sqliteLibrary.sameStorage" : "sqliteLibrary.unknownStorage")}
              </p>
              <p className="mt-1 text-[11px] text-[color:var(--theme-fg-secondary,#bbb)]">
                {t("sqliteLibrary.trashSourceCount", { count: sourceTrash.total, eligible })}
              </p></div>
            <button type="button" disabled={!eligible || busy || purgingSource !== null || trashLoading}
              onClick={() => void removeFromCatalog(sourceTrash)}
              className="shrink-0 rounded border border-[color:var(--theme-border-soft,#383838)] px-3 py-1.5 text-[11px] text-[color:var(--theme-fg-secondary,#bbb)] disabled:cursor-not-allowed disabled:opacity-40">
              {purgingSource === source.id ? t("sqliteLibrary.purging") : t("sqliteLibrary.purgeSource")}
            </button>
          </div>
          {sourceTrash.blocked && <p role="alert" className="mt-2 text-[11px] text-[color:var(--theme-fg-error,var(--color-red-400))]">
            {t(`sqliteLibrary.removalBlocked.${sourceTrash.blocked}`)}</p>}
          {!sourceTrash.blocked && sourceTrash.files.some(file => file.recovered) &&
            <p className="mt-2 text-[10px] text-[color:var(--theme-fg-muted,#888)]">{t("sqliteLibrary.recoveredHelp")}</p>}
          {!sourceTrash.blocked && sourceTrash.files.some(file => !file.eligible && !file.recovered) &&
            <p className="mt-2 text-[10px] text-[color:var(--theme-fg-muted,#888)]">{t("sqliteLibrary.removalBlocked.cue_in_use")}</p>}
          <ul className="mt-2 max-h-36 space-y-1 overflow-y-auto text-[10px] text-[color:var(--theme-fg-muted,#999)]">
            {sourceTrash.files.map(file => <li key={file.key} className="flex items-start justify-between gap-2">
              <span className="min-w-0 break-all">
                <span>{file.relativePath}</span><span> · {t("sqliteLibrary.trashFileImpact", { albums: file.albumIds.length, tracks: file.trackLocators.length })}</span>
                <span> · {file.recovered ? t("sqliteLibrary.recovered") : file.eligible ? t("sqliteLibrary.eligible") : t("sqliteLibrary.blocked")}</span>
              </span>
              {file.eligible && <button type="button" disabled={busy || purgingSource !== null || trashLoading}
                onClick={() => void removeFromCatalog(sourceTrash, file.key)}
                className="shrink-0 rounded px-2 py-0.5 text-[color:var(--theme-fg-secondary,#bbb)] hover:bg-[var(--theme-surface-raised,#242424)] disabled:opacity-40">
                {t("sqliteLibrary.removeEntry")}</button>}
            </li>)}
          </ul>
        </article>;
      })}</div>
    </section>

    <section className="settings-section" data-settings-section="sqlite-online-artwork" aria-label={t("settings.onlineArtwork")}>
      <h3 className="settings-section-title"><Search size={14} />{t("settings.onlineArtwork")}</h3>
      <label className="flex items-start gap-2 cursor-pointer">
        <input type="checkbox" checked={onlineArtworkEnabled} onChange={event => onOnlineArtworkEnabledChange(event.target.checked)}
          className="mt-0.5 accent-[var(--theme-control-accent,#E5A00D)]" />
        <span className="text-[11px] leading-relaxed text-[color:var(--theme-fg-secondary,#bbb)]">{t("settings.onlineArtworkDescription")}</span>
      </label>
      <div className="flex flex-wrap items-center gap-3">
        <button type="button" onClick={onSearchMissingArtwork}
          disabled={!onlineArtworkEnabled || !artworkCatalogReady || sources.length === 0 || busy || artworkSearch.active}
          className="flex items-center gap-1.5 rounded bg-[var(--theme-surface-raised,#242424)] px-2.5 py-1.5 text-[11px] text-[color:var(--theme-fg-secondary,#ccc)] hover:text-[color:var(--theme-fg-primary,#fff)] disabled:cursor-not-allowed disabled:opacity-50">
          <Search size={13} />{t("settings.searchMissingArtwork")}
        </button>
        {artworkSearch.active && <span role="status" className="text-[11px] text-[color:var(--theme-fg-secondary,#bbb)]">
          {t("settings.onlineArtworkProgress", { processed: Math.min(artworkSearch.processed, Math.max(0, artworkSearch.total - 1)), total: artworkSearch.total })}
          {artworkSearch.onlineFound > 0 ? ` · ${t("settings.onlineArtworkFound", { count: artworkSearch.onlineFound })}` : ""}
          {artworkSearch.failed > 0 ? ` · ${t("settings.onlineArtworkFailed", { count: artworkSearch.failed })}` : ""}
        </span>}
        {!artworkSearch.active && artworkSearch.outcome !== "idle" && artworkSearch.outcome !== "running" &&
          <span role="status" className="text-[11px] text-[color:var(--theme-fg-muted,#888)]">
            {t(artworkSearch.outcome === "completed" ? "settings.onlineArtworkCompleted"
              : artworkSearch.outcome === "partial" ? "settings.onlineArtworkPartial" : "settings.onlineArtworkCancelled", {
              processed: Math.min(artworkSearch.processed, artworkSearch.total), total: artworkSearch.total,
              found: artworkSearch.onlineFound, failed: artworkSearch.failed,
            })}
          </span>}
      </div>
    </section>
  </section>;
};
