import React, { useEffect, useMemo, useState } from "react";
import { ArrowLeft, Folder } from "lucide-react";
import { useTranslation } from "react-i18next";
import { sqliteLibrary } from "../services/sqliteLibrary";
import type { LocalAlbum } from "../types/local";
import { logError } from "../utils/frontendDiagnostics";
import type { AlbumPresentation } from "../utils/albumPresentation";
import { localFolderLevel, parentFolder, type FolderEntry, type FolderPlace } from "../utils/localFolderTree";
import { AlbumCatalog } from "./AlbumCatalog";

type Item = { folder: FolderEntry; album?: undefined } | { album: LocalAlbum; folder?: undefined };
interface Props {
  albums: readonly LocalAlbum[];
  sources: readonly { id: string; label: string }[];
  place: FolderPlace;
  onPlace: (place: FolderPlace) => void;
  renderAlbum: (album: LocalAlbum, context?: { focused: boolean }) => React.ReactNode;
  presentation: AlbumPresentation;
  scrollContainer: HTMLElement | null;
  applianceGrid: boolean;
  empty: React.ReactNode;
}

/** The catalog by folders: opening, playing and queueing a record are the ones of its card. */
export function LocalFolderBrowser({ albums, sources, place, onPlace, renderAlbum, presentation, scrollContainer, applianceGrid, empty }: Props) {
  const { t } = useTranslation();
  const [missing, setMissing] = useState<number[]>([]);
  useEffect(() => {
    let active = true;
    sqliteLibrary.missingFolders().then(ids => { if (active) setMissing(ids ?? []); })
      .catch(error => logError("sqlite-library.missing-folders", error));
    return () => { active = false; };
  }, [albums]);
  const level = useMemo(() => localFolderLevel(albums, place, id => sources.find(source => source.id === id)?.label ?? id),
    [albums, place, sources]);
  const items = useMemo<Item[]>(() => [...level.folders.map(folder => ({ folder })), ...level.albums.map(album => ({ album }))], [level]);
  const away = sources.filter(source => missing.some(id => source.id === `sqlite-${id}`));
  const row = presentation.layout === "list" || presentation.layout === "details";

  return <div className="space-y-3" data-local-folders>
    {away.map(source => <p key={source.id} role="alert" className="text-xs text-[color:var(--theme-fg-error,#f87171)]">
      {source.label}: {t("sqliteLibrary.folderMissing")}</p>)}
    {place.source !== null && <button type="button" data-folder-up onClick={() => onPlace(parentFolder(place))}
      className="flex min-h-11 cursor-pointer items-center gap-2 text-xs font-semibold text-[color:var(--theme-fg-muted,#888)] hover:text-[color:var(--theme-fg-primary,#fff)]">
      <ArrowLeft size={14} aria-hidden="true" /><span>{t("localBrowser.upOneLevel")}</span></button>}
    {items.length === 0 ? empty : <AlbumCatalog sourceLabel={t("sources.names.local")} presentation={presentation} applianceGrid={applianceGrid}
      items={items} getItemKey={item => item.folder ? `folder:${item.folder.place.source}/${item.folder.place.segments.join("/")}` : item.album.id}
      scrollContainer={scrollContainer} resetKey={JSON.stringify(["folders", place])}
      renderItem={(item, context) => item.folder
        ? <button type="button" data-folder={item.folder.name} onClick={() => onPlace(item.folder.place)} title={item.folder.name}
            className={`flex w-full min-w-0 cursor-pointer rounded-xl border border-[color:var(--theme-border-soft,#303030)] bg-[var(--theme-surface-panel,#191919)] text-left hover:border-[color:var(--theme-border-accent,#E5A00D)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)] ${row ? "h-[72px] items-center gap-3 px-4" : "flex-col p-2"}`}>
            <span className={`flex shrink-0 items-center justify-center rounded-lg bg-[var(--theme-surface-raised,#242424)] text-[color:var(--theme-fg-accent,#E5A00D)] ${row ? "h-12 w-12" : "mb-2 aspect-square w-full"}`}>
              <Folder size={row ? 22 : 44} aria-hidden="true" /></span>
            <span className="min-w-0 max-w-full"><span className="block truncate text-sm font-semibold">{item.folder.name}</span>
              <span className="block truncate text-xs text-[color:var(--theme-fg-secondary,#999)]">{t("localBrowser.albumsCount", { count: item.folder.albumCount })}</span></span>
          </button>
        : renderAlbum(item.album, context)} />}
  </div>;
}
