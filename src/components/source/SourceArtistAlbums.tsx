import { useState, type Key, type ReactNode } from "react";
import { readAlbumPresentation, saveAlbumPresentation, type AlbumPresentation } from "../../utils/albumPresentation";
import { AlbumCatalog } from "../AlbumCatalog";
import { AlbumViewControls } from "../AlbumViewControls";

export type SourceAlbumLayout = "grid" | "list" | "details";
/** What the library screen lends to the artist's screen: its view and its card. */
export interface SourceArtistLibrary<T> {
  presentation: AlbumPresentation;
  onPresentation: (next: AlbumPresentation) => void;
  renderAlbum: (album: T, actions: { onOpen: () => void; onPlay: () => void }, layout: SourceAlbumLayout) => ReactNode;
}

/** The albums of one artist, in the same views as the library of the source. */
export function SourceArtistAlbums<T>({ source, sourceLabel, title, items, getItemKey, scrollContainer, resetKey, appliance = false, library, renderItem }: {
  source: "plex" | "navidrome" | "jellyfin"; sourceLabel: string; title?: ReactNode;
  items: readonly T[]; getItemKey: (item: T) => Key; scrollContainer: HTMLElement | null; resetKey: string; appliance?: boolean;
  /** Absent when the artist was opened from outside the library: the choice is then read and saved here. */
  library?: Pick<SourceArtistLibrary<T>, "presentation" | "onPresentation">;
  renderItem: (item: T, layout: SourceAlbumLayout) => ReactNode;
}) {
  const [own, setOwn] = useState<AlbumPresentation>(() => readAlbumPresentation(source));
  const presentation = library?.presentation ?? own;
  const change = library?.onPresentation ?? ((next: AlbumPresentation) => { setOwn(next); saveAlbumPresentation(source, next); });
  const layout = presentation.layout === "list" || presentation.layout === "details" ? presentation.layout : "grid";
  return <>
    <div className="mb-4 flex flex-wrap items-center justify-between gap-4"><div>{title}</div><AlbumViewControls value={presentation} onChange={change} /></div>
    {/* A new view starts anew: the catalog would otherwise scroll to its first album and hide these controls. */}
    <AlbumCatalog key={JSON.stringify(presentation)} sourceLabel={sourceLabel} presentation={presentation} applianceGrid={appliance} items={items} getItemKey={getItemKey}
      scrollContainer={scrollContainer} resetKey={resetKey} renderItem={item => renderItem(item, layout)} />
  </>;
}
