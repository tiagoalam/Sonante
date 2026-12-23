import { useMemo } from "react";
import { Grid2X2, List, Rows3, GalleryHorizontalEnd } from "lucide-react";
import { useTranslation } from "react-i18next";
import { ALBUM_COVER_SIZES, type AlbumPresentation, type AlbumCoverSize } from "../utils/albumPresentation";
import { ToolbarSelect } from "./ToolbarSelect";
export function AlbumViewControls({ value, onChange, collectionsOnly = false }: { value: AlbumPresentation; onChange: (next: AlbumPresentation) => void; collectionsOnly?: boolean }) {
  const { t }=useTranslation();
  // Kept between renders: a new list would move the highlight of an open select back.
  const sizes=useMemo(()=>ALBUM_COVER_SIZES.map(size=>({value:size,label:t(`albumViews.${size}`)})),[t]);
  return <div className="flex shrink-0 flex-wrap items-center gap-2">
    <div role="group" aria-label={t('albumViews.layout')} className="flex rounded-lg border border-[color:var(--theme-border-soft,#333)] bg-[var(--theme-surface-panel,#1a1a1a)] p-0.5">
      {([['grid',Grid2X2],['carousel',GalleryHorizontalEnd], ...(!collectionsOnly ? [['list',List],['details',Rows3]] as const : [])] as const).map(([layout,Icon])=><button key={layout} type="button"
        title={t(`albumViews.${layout}`)} aria-label={t(`albumViews.${layout}`)} aria-pressed={value.layout===layout}
        onClick={()=>onChange({...value,layout})}
        className={`rounded-md p-1.5 transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[color:var(--theme-border-accent,#E5A00D)] ${value.layout===layout?'bg-[var(--theme-surface-accent,#332b15)] text-[color:var(--theme-fg-accent,#E5A00D)]':'text-[color:var(--theme-fg-muted,#999)] hover:bg-[var(--theme-surface-raised,#252525)]'}`}><Icon size={16} aria-hidden="true" /></button>)}
    </div>
    {value.layout==='grid'&&<div className="flex items-center gap-2 text-xs text-[color:var(--theme-fg-muted,#888888)]"><span>{t('albumViews.covers')}</span>
      <ToolbarSelect value={value.coverSize} label={t('albumViews.coverSize')} minWidthClass="min-w-[6rem]" options={sizes}
        onChange={size=>onChange({...value,coverSize:size as AlbumCoverSize})} />
    </div>}
  </div>;
}
