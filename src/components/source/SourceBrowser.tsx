import type { MouseEvent as ReactMouseEvent, ReactNode, Ref } from "react";
import { ArrowLeft, CalendarDays, Check, CloudOff, Disc3, Grid, Heart, Layers, ListPlus, ListTree, LoaderCircle, Play, RefreshCw, Search, Server, Tags, TriangleAlert, Users, X } from "lucide-react";
import { useTranslation } from "react-i18next";

import { SOURCE_SEARCH } from "../../utils/sourceSearchFocus";
import type { SourceView } from "../../utils/sourceCapabilities";
import { LOCAL_ALBUM_INDEX_BUCKETS, type LocalAlbumIndexBucket } from "../../utils/localAlbumNavigation";
import { ToolbarSelect, type ToolbarSelectOption } from "../ToolbarSelect";

// Pieces shared by the Local, Plex and Subsonic screens, in Desktop and
// Appliance. They only draw: data, identity and actions stay with each source,
// and what a source cannot do is simply not passed.

const VIEW_ICONS = { albums: Grid, artists: Users, years: CalendarDays, genres: Tags, collections: Layers, folders: ListTree } as const;

export function SourceTabs({ views, value, onChange, counts, appliance = false }: {
  views: readonly SourceView[];
  value: SourceView;
  onChange: (view: SourceView) => void;
  /** Totals per view; null or absent draws the tab without a number. */
  counts?: Partial<Record<SourceView, number | null>> | null;
  appliance?: boolean;
}) {
  const { t } = useTranslation();
  const labels: Record<SourceView, string> = {
    albums: t("sourceBrowser.albums"), artists: t("sourceBrowser.artists"), years: t("sourceBrowser.years"),
    genres: t("sourceBrowser.genres"), collections: t("sourceBrowser.collections"), folders: t("sourceBrowser.folders"),
  };
  const tabs = views.map(view => {
    const Icon = VIEW_ICONS[view], count = counts?.[view] ?? null, selected = view === value;
    return appliance
      ? <button key={view} type="button" data-source-tab={view} aria-pressed={selected} onClick={() => onChange(view)} className="appliance-library-category">
        <Icon size={17} aria-hidden="true" /><span>{labels[view]}{count !== null && <span className="ml-1 tabular-nums opacity-70">{count}</span>}</span>
      </button>
      : <button key={view} type="button" data-source-tab={view} aria-pressed={selected} onClick={() => onChange(view)}
        className={`flex items-center space-x-1.5 rounded-md px-3 py-1.5 text-xs font-semibold transition-all cursor-pointer ${selected
          ? "bg-[#E5A00D] text-black shadow"
          : "text-[color:var(--theme-fg-secondary,#999999)] hover:bg-[var(--theme-surface-raised,#1E1E1E)] hover:text-[color:var(--theme-fg-primary,#ffffff)]"}`}>
        <Icon size={14} aria-hidden="true" /><span>{labels[view]}{count !== null && <span className="ml-1 tabular-nums opacity-75">({count})</span>}</span>
      </button>;
  });
  return appliance ? <>{tabs}</>
    : <div data-source-tabs className="flex flex-wrap gap-1 border-b border-[color:var(--theme-border-soft,#222222)] px-8 pb-3">{tabs}</div>;
}

/** Desktop bar. The slots have one order for every source: library, search, sort, filters │ view and covers, refresh. */
export function SourceToolbar({ library, search, sort, filters, view, refresh, children }: {
  library?: ReactNode; search?: ReactNode; sort?: ReactNode; filters?: ReactNode; view?: ReactNode; refresh?: ReactNode;
  /** A line under the bar, for what the current filter left out. */
  children?: ReactNode;
}) {
  return <div className="grid shrink-0 grid-cols-1 gap-y-2 border-b border-[color:var(--theme-border-soft,#222222)] px-4 py-3 sm:px-8">
    <div data-source-toolbar className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-2">
      <div data-source-toolbar-filters className="flex min-w-0 flex-[1_1_auto] flex-wrap items-center gap-x-2 gap-y-2">
        {library}
        {search}
        <div data-source-toolbar-sort className="flex shrink-0 items-center gap-2">{sort}{filters}</div>
      </div>
      <div data-source-toolbar-view className="ml-auto flex shrink-0 items-center gap-2">{view}{refresh}</div>
    </div>
    {children}
  </div>;
}

export function SourceSearch({ value, onChange, placeholder, onSubmit, appliance = false }: {
  value: string;
  onChange: (value: string) => void;
  placeholder: string;
  /** Enter: only a source that asks a server needs it, to skip the typing delay. */
  onSubmit?: () => void;
  appliance?: boolean;
}) {
  const { t } = useTranslation();
  return <form role="search" className={appliance ? "relative min-w-56 flex-1" : "relative flex w-0 min-w-24 max-w-64 flex-1 items-center"}
    onSubmit={event => { event.preventDefault(); onSubmit?.(); }}>
    <Search size={appliance ? 16 : 14} aria-hidden="true" className={`pointer-events-none absolute left-3 text-[color:var(--theme-fg-muted,#666666)] ${appliance ? "top-4" : ""}`} />
    <input {...SOURCE_SEARCH} type="text" value={value} onChange={event => onChange(event.target.value)} placeholder={placeholder} aria-label={placeholder} maxLength={256}
      className={`w-full rounded-lg border border-[color:var(--theme-border-soft,#2B2B2B)] bg-[var(--theme-surface-panel,#1A1A1A)] text-[color:var(--theme-fg-primary,#ffffff)] outline-none focus:border-[color:var(--theme-border-accent,#E5A00D)] ${appliance
        ? "min-h-12 pl-10 pr-12 text-sm placeholder-[color:var(--theme-fg-muted,#888888)]" : "py-1.5 pl-9 pr-8 text-xs placeholder-[color:var(--theme-fg-muted,#666666)]"}`} />
    {value && <button type="button" title={t("sourceBrowser.clearSearch")} aria-label={t("sourceBrowser.clearSearch")} onClick={() => onChange("")}
      className={`absolute text-[color:var(--theme-fg-muted,#666666)] hover:text-[color:var(--theme-fg-primary,#ffffff)] cursor-pointer ${appliance ? "right-0 top-0" : "right-2.5"}`}>
      <X size={appliance ? 16 : 14} aria-hidden="true" /></button>}
  </form>;
}

export function SourceSort({ value, options, onChange, disabled, appliance = false }: {
  value: string; options: readonly ToolbarSelectOption[]; onChange: (value: string) => void; disabled?: boolean; appliance?: boolean;
}) {
  const { t } = useTranslation();
  return <div className={appliance ? "appliance-library-sort" : "flex min-w-0 items-center gap-2 text-xs text-[color:var(--theme-fg-muted,#888888)]"}>
    <span>{t("sourceBrowser.sort")}</span>
    <ToolbarSelect value={value} options={options} onChange={onChange} label={t("sourceBrowser.sort")} disabled={disabled}
      className="max-w-52" minWidthClass="min-w-[8.5rem]" />
  </div>;
}

export function SourceRefresh({ label, title, busy, disabled, onRefresh, compactLabel = false, appliance = false, children }: {
  label: string; title?: string; busy: boolean; disabled?: boolean; onRefresh: () => void;
  /** Narrow windows keep only the icon. */
  compactLabel?: boolean;
  appliance?: boolean;
  /** Result of the last refresh, over the content so that nothing moves. */
  children?: ReactNode;
}) {
  if (appliance) return <><button type="button" data-source-refresh onClick={onRefresh} disabled={disabled} aria-busy={busy} title={title ?? label}
    className="min-h-12 rounded-lg border border-[color:var(--theme-border-soft,#383838)] px-4 text-sm text-[color:var(--theme-fg-secondary,#ccc)] disabled:opacity-50">
    <span className="inline-flex items-center gap-2"><RefreshCw size={16} aria-hidden="true" className={busy ? "animate-spin motion-reduce:animate-none" : ""} />{label}</span></button>{children}</>;
  return <div className="relative flex min-w-0 shrink-0 items-center">
    <button type="button" data-source-refresh onClick={onRefresh} disabled={disabled} aria-busy={busy} aria-label={label} title={title ?? label}
      className="inline-flex shrink-0 items-center gap-1.5 rounded px-2 py-1 text-xs text-[color:var(--theme-fg-muted,#888888)] hover:text-[color:var(--theme-fg-primary,#ffffff)] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)] disabled:cursor-default disabled:opacity-50">
      <RefreshCw size={12} aria-hidden="true" className={busy ? "animate-spin motion-reduce:animate-none" : ""} />
      <span className={compactLabel ? "max-[1359px]:hidden" : undefined}>{label}</span>
    </button>
    {children}
  </div>;
}

export type SourceStateKind = "loading" | "empty" | "error" | "offline" | "setup";
const STATE_ICONS = { loading: LoaderCircle, empty: Disc3, error: TriangleAlert, offline: CloudOff, setup: Server } as const;

/** One look for loading, empty, failed, unreachable and not configured. */
export function SourceState({ kind, message, action, compact = false }: {
  kind: SourceStateKind; message: string; compact?: boolean;
  action?: { label: string; onClick: () => void; disabled?: boolean };
}) {
  const Icon = STATE_ICONS[kind], failed = kind === "error" || kind === "offline";
  return <div data-source-state={kind} role={failed ? "alert" : "status"} aria-busy={kind === "loading"}
    className={`flex flex-col items-center justify-center gap-3 text-center text-sm text-[color:var(--theme-fg-secondary,#aaaaaa)] ${compact
      ? "my-4 rounded-xl border border-[color:var(--theme-border-soft,#333333)] p-5" : "min-h-60 p-6"}`}>
    <Icon size={compact ? 22 : 32} aria-hidden="true" className={kind === "loading" ? "animate-spin motion-reduce:animate-none text-[color:var(--theme-fg-accent,#e5a00d)]"
      : failed || kind === "setup" ? "text-[color:var(--theme-fg-accent,#e5a00d)]" : "opacity-40"} />
    <p className="max-w-xl">{message}</p>
    {action && <button type="button" onClick={action.onClick} disabled={action.disabled}
      className="inline-flex items-center gap-2 rounded-lg border border-[color:var(--theme-border-soft,#444444)] px-4 py-2 text-xs text-[color:var(--theme-fg-primary,#eeeeee)] hover:bg-[var(--theme-surface-raised,#252525)] focus-visible:outline focus-visible:outline-[color:var(--theme-border-accent,#e5a00d)] disabled:cursor-not-allowed disabled:opacity-40">
      {failed && <RefreshCw size={14} aria-hidden="true" />}{action.label}</button>}
  </div>;
}

/** A–Z. Only for a list in alphabetical order whose items are all known here. */
export function SourceLetterIndex({ label, indices, onJump, appliance = false }: {
  label: string; indices: ReadonlyMap<LocalAlbumIndexBucket, number>; onJump: (index: number) => void; appliance?: boolean;
}) {
  const { t } = useTranslation();
  return <nav data-source-letters aria-label={label} className={appliance ? "appliance-library-index flex items-center gap-1 overflow-x-auto px-8 py-1"
    : "flex flex-wrap items-center gap-1 border-b border-[color:var(--theme-border-soft,#222222)] px-8 py-2"}>
    {LOCAL_ALBUM_INDEX_BUCKETS.map(bucket => {
      const index = indices.get(bucket), jump = t("sourceBrowser.jumpTo", { bucket });
      return <button key={bucket} type="button" disabled={index === undefined} title={jump} aria-label={jump}
        onClick={() => { if (index !== undefined) onJump(index); }}
        className={`${appliance ? "min-h-10 min-w-10" : "h-6 min-w-6"} rounded px-1 text-[11px] font-semibold text-[color:var(--theme-fg-secondary,#999999)] transition-colors hover:bg-[var(--theme-surface-hover,#282828)] hover:text-[color:var(--theme-fg-accent,#E5A00D)] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)] disabled:cursor-default disabled:text-[color:var(--theme-fg-faint,#444444)] disabled:hover:bg-transparent`}>
        {bucket}</button>;
    })}
  </nav>;
}

/** Cards for decades, years or genres. Without a count the card has only its name. */
export function SourceTiles({ tiles, onSelect, narrow = false }: {
  tiles: readonly { key: string; label: string; detail?: string; description?: string }[];
  onSelect: (key: string) => void; narrow?: boolean;
}) {
  return <div className={`grid gap-4 ${narrow ? "grid-cols-[repeat(auto-fill,minmax(130px,1fr))]" : "grid-cols-[repeat(auto-fill,minmax(170px,1fr))]"}`}>
    {tiles.map(tile => <button key={tile.key} type="button" onClick={() => onSelect(tile.key)} aria-label={tile.description}
      className="rounded-xl border border-[color:var(--theme-border-soft,#2B2B2B)] bg-[var(--theme-surface-panel,#181818)] p-5 text-left transition-colors hover:border-[color:var(--theme-border-accent,#E5A00D)] hover:bg-[var(--theme-surface-raised,#1E1E1E)] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)]">
      <span className="block break-words text-xl font-bold text-[color:var(--theme-fg-primary,#ffffff)]">{tile.label}</span>
      {tile.detail && <span className="mt-1 block text-xs text-[color:var(--theme-fg-muted,#777777)]">{tile.detail}</span>}
    </button>)}
  </div>;
}

interface YearNavigation {
  /** The count is null when the source does not know it. */
  decades: readonly { decade: number; albumCount: number | null; years: readonly { year: number; albumCount: number | null }[] }[];
  unknownCount: number;
}
/** Decades, then the years of one decade. */
export function SourceYears({ navigation, decade, onDecade, onYear, onUnknown }: {
  navigation: YearNavigation; decade: number | null;
  onDecade: (decade: number) => void; onYear: (year: number) => void; onUnknown: () => void;
}) {
  const { t } = useTranslation();
  const count = (value: number | null) => value === null ? undefined : t("sourceBrowser.albumsCount", { count: value });
  const selected = decade === null ? undefined : navigation.decades.find(item => item.decade === decade);
  if (selected) return <SourceTiles narrow onSelect={key => onYear(Number(key))}
    tiles={selected.years.map(item => ({ key: String(item.year), label: String(item.year), detail: count(item.albumCount) }))} />;
  return <SourceTiles onSelect={key => { if (key === "unknown") onUnknown(); else onDecade(Number(key)); }}
    tiles={[...navigation.decades.map(item => ({ key: String(item.decade), label: t("sourceBrowser.decade", { decade: item.decade }),
      detail: count(item.albumCount), description: t("sourceBrowser.decadeAlbums", { decade: item.decade }) })),
      ...(navigation.unknownCount > 0 ? [{ key: "unknown", label: t("sourceBrowser.unknownYear"), detail: count(navigation.unknownCount) }] : [])]} />;
}

export function SourceArtistRow({ name, albumCount, onOpen }: { name: string; albumCount?: number | null; onOpen: () => void }) {
  const { t } = useTranslation();
  return <button type="button" onClick={onOpen}
    className="flex h-full w-full items-center justify-between border-b border-[color:var(--theme-border-soft,#1D1D1D)] px-4 text-left transition-colors hover:bg-[var(--theme-surface-raised,#1E1E1E)] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-inset focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)]">
    <span className="truncate pr-4 text-sm font-semibold text-[color:var(--theme-fg-primary,#ffffff)]">{name}</span>
    {albumCount != null && <span className="shrink-0 text-xs text-[color:var(--theme-fg-muted,#777777)]">{t("sourceBrowser.albumsCount", { count: albumCount })}</span>}
  </button>;
}

export function SourceBack({ label, onBack, detail = false }: { label: string; onBack: () => void; detail?: boolean }) {
  return <button type="button" data-appliance-detail-back={detail ? "true" : undefined} onClick={onBack} title={label} aria-label={label}
    className="mr-1 cursor-pointer rounded-lg border border-[color:var(--theme-border-soft,#333333)] bg-[var(--theme-surface-raised,#1E1E1E)] p-1.5 text-[color:var(--theme-fg-primary,#ffffff)] transition-colors hover:bg-[var(--theme-surface-hover,#2A2A2A)]">
    <ArrowLeft size={16} aria-hidden="true" /></button>;
}

/** Album in the grid, the carousel and the shelf. */
export function SourceAlbumCard({ title, artist, artwork, badge, detail, favorite = false, favoriteDisabled, readable = true, playable, collection,
  queueAction, overlays, rootRef, rootProps, onOpen, onPlay, onFavorite, onContextMenu }: {
  title: string;
  /** Text, or the button that opens the artist. */
  artist: ReactNode;
  artwork: ReactNode;
  badge?: ReactNode;
  /** Year and tracks, as far as the source knows. */
  detail?: ReactNode;
  favorite?: boolean; favoriteDisabled?: boolean;
  /** False while the catalog is only a preview: the card opens nothing. */
  readable?: boolean;
  playable: boolean;
  /** Present while albums are being chosen for a collection. */
  collection?: { selected: boolean; toggle: () => void } | null;
  queueAction?: ReactNode;
  overlays?: ReactNode;
  rootRef?: Ref<HTMLDivElement>;
  rootProps?: Record<`data-${string}`, unknown>;
  onOpen: () => void;
  onPlay: (event: ReactMouseEvent<HTMLElement>) => void;
  /** Absent where the favorites of the source are not loaded. */
  onFavorite?: (event: ReactMouseEvent<HTMLElement>) => void;
  onContextMenu?: (event: ReactMouseEvent<HTMLElement>) => void;
}) {
  const { t } = useTranslation();
  const favoriteLabel = t(favorite ? "favorites.removeFavorite" : "common.addFavorite");
  const collectionLabel = collection && t(collection.selected ? "collections.deselectAlbum" : "collections.selectAlbum", { title });
  return <div ref={rootRef} {...rootProps} data-album-open onContextMenu={onContextMenu} onClick={readable ? onOpen : undefined} aria-disabled={!readable}
    className={`group relative flex min-w-0 flex-col ${readable ? "cursor-pointer" : "cursor-default"}`}>
    {overlays}
    <div className="relative mb-2.5 aspect-square w-full overflow-hidden rounded-lg bg-[var(--theme-surface-raised,#202020)] shadow-md">
      {queueAction && <span className="album-queue-trigger">{queueAction}</span>}
      {artwork}
      {collection && <button type="button" data-theme-surface="contrast" aria-pressed={collection.selected} aria-label={collectionLabel!} title={collectionLabel!}
        onClick={event => { event.stopPropagation(); collection.toggle(); }}
        className={`absolute left-2 top-2 z-20 rounded-full p-1.5 shadow backdrop-blur-xs ${collection.selected ? "bg-[var(--theme-control-accent,#E5A00D)] text-[color:var(--theme-control-on-accent,#000)]" : "bg-black/60 text-white/85 hover:text-white"}`}>
        {collection.selected ? <Check size={14} aria-hidden="true" /> : <ListPlus size={14} aria-hidden="true" />}</button>}
      {onFavorite && <button type="button" data-theme-surface="contrast" onClick={event => { event.stopPropagation(); onFavorite(event); }} disabled={!readable || favoriteDisabled}
        aria-pressed={favorite} aria-label={favoriteLabel} title={favoriteLabel}
        className={`absolute top-2 right-2 z-20 cursor-pointer rounded-full p-1.5 shadow backdrop-blur-xs transition-transform active:scale-90 focus-visible:opacity-100 disabled:cursor-not-allowed ${favorite
          ? "bg-black/60 text-[color:var(--theme-fg-accent,#E5A00D)]"
          : "bg-[var(--theme-surface-subtle,rgb(0_0_0_/_0.4))] text-[color:var(--theme-fg-secondary,rgb(255_255_255_/_0.7))] opacity-0 hover:text-[color:var(--theme-fg-primary,#ffffff)] group-hover:opacity-100"}`}>
        <Heart size={14} aria-hidden="true" fill={favorite ? "#E5A00D" : "none"} /></button>}
      <div data-theme-surface="contrast" className="pointer-events-none absolute inset-0 flex items-center justify-center bg-[var(--theme-surface-subtle,rgb(0_0_0_/_0.4))] opacity-0 transition-opacity group-hover:opacity-100 group-focus-within:opacity-100">
        <button type="button" onClick={event => { event.stopPropagation(); onPlay(event); }} disabled={!playable || !readable}
          title={t("common.playAlbum")} aria-label={t("albumViews.play", { title })}
          className="pointer-events-auto flex h-12 w-12 cursor-pointer items-center justify-center rounded-full bg-[#E5A00D] text-black shadow-lg transition-transform hover:bg-[#F5B01D] active:scale-95 disabled:cursor-not-allowed disabled:opacity-50">
          <Play size={20} aria-hidden="true" className="ml-1" fill="black" /></button>
      </div>
    </div>
    <button type="button" disabled={!readable} title={title} onClick={event => { event.stopPropagation(); onOpen(); }}
      className="album-card-caption cursor-pointer truncate text-left text-sm font-semibold text-[color:var(--theme-fg-primary,#ffffff)] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)] disabled:cursor-default">{title}</button>
    {badge && <span className="album-card-caption mt-0.5 truncate text-[10px] font-semibold text-[color:var(--theme-fg-accent,#E5A00D)]">{badge}</span>}
    <span className="album-card-caption mt-0.5 block truncate text-xs text-[color:var(--theme-fg-secondary,#999999)]" title={typeof artist === "string" ? artist : undefined}>{artist}</span>
    {detail && <span className="album-card-caption album-card-detail mt-0.5 text-[11px] text-[color:var(--theme-fg-muted,#666666)]">{detail}</span>}
  </div>;
}
