import { useEffect, useMemo, useState } from "react";
import { navidromeError } from "../../services/navidrome";
import type { NavidromeAlbumFilter } from "../../types/navidrome";
import { compareLocalNavigationText, normalizeLocalNavigationText } from "../../utils/localAlbumNavigation";
import { VirtualList } from "../VirtualList";
import { SourceArtistRow, SourceState, SourceTiles, SourceYears } from "./SourceBrowser";
import { logRemoteError, useRemoteSource } from "./RemoteSource";

export type NavidromeCategory = "artists" | "years" | "genres";
/** Where the person is inside Years or Genres. */
export interface NavidromePlace { genre?: string; decade?: number; year?: number }

export function navidromeFilter(place: NavidromePlace): NavidromeAlbumFilter | undefined {
  if (place.genre !== undefined) return { genre: place.genre };
  return place.year === undefined ? undefined : { years: { from: place.year, to: place.year } };
}

/** Lists already read, so that going back does not ask the server again. */
export type NavidromeCategoryCache = Map<string, { revision: number; rows: Rows }>;
type Rows = { id: string; name: string; album_count: number | null }[] | number[];

/** Artists, decades, years or genres of a Subsonic or Jellyfin server, read when the tab opens. */
export function NavidromeCategories({ connectionId, category, place, search, revision, cache, scrollContainer, onPlace, onArtist, onCount, onBusy, onAvailability }: {
  connectionId: string; category: NavidromeCategory; place: NavidromePlace; search: string;
  /** Changes when the person asks to update the library. */
  revision: number;
  cache: NavidromeCategoryCache;
  scrollContainer: HTMLElement | null;
  onPlace: (place: NavidromePlace) => void; onArtist: (id: string) => void;
  onCount: (count: number | null) => void; onBusy: (busy: boolean) => void;
  /** The server answered or did not, as the album list tells. */
  onAvailability?: (phase: "ready" | "error") => void;
}) {
  const { kind, service: navidromeService, t } = useRemoteSource();
  const [retry, setRetry] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const key = JSON.stringify([connectionId, category, place.decade ?? null]);
  const [, setRead] = useState(0);
  useEffect(() => {
    let live = true;
    setError(null);
    if (cache.get(key)?.revision === revision) return;
    onBusy(true);
    const read: Promise<Rows> = category === "artists" ? navidromeService.artists(connectionId)
      : category === "genres" ? navidromeService.genres(connectionId).then(rows => rows.map(row => ({ id: row.name, ...row })))
        : navidromeService.years(connectionId, place.decade);
    read.then(rows => { if (live) { onAvailability?.("ready"); cache.set(key, { revision, rows }); setRead(value => value + 1); } })
      .catch(cause => { if (live) { onAvailability?.("error"); setError(navidromeError(cause)); logRemoteError(kind, "catalog", cause); } })
      .finally(() => { if (live) onBusy(false); });
    return () => { live = false; onBusy(false); };
  }, [key, revision, retry]);
  // While the library is being updated the previous list stays on screen.
  const rows = cache.get(key)?.rows ?? null;
  const named = useMemo(() => {
    if (!rows || category === "years") return [];
    const query = normalizeLocalNavigationText(search);
    return (rows as Exclude<Rows, number[]>).filter(row => normalizeLocalNavigationText(row.name).includes(query))
      .sort((a, b) => compareLocalNavigationText(a.name, b.name));
  }, [rows, category, search]);
  useEffect(() => { onCount(rows && category === "artists" ? named.length : null); }, [rows, category, named.length]);
  if (error) return <SourceState kind={error === "offline" ? "offline" : "error"} message={t(`navidrome.errors.${error}`)}
    action={{ label: t("sourceBrowser.retry"), onClick: () => setRetry(value => value + 1) }} />;
  if (!rows) return <SourceState kind="loading" message={t(category === "artists" ? "sourceBrowser.loadingArtists" : category === "genres" ? "sourceBrowser.loadingGenres" : "sourceBrowser.loadingYears")} />;
  if (category === "years") {
    const years = rows as number[];
    if (!years.length) return <SourceState kind="empty" message={t("sourceBrowser.emptyYears")} />;
    const decade = place.decade ?? null;
    return <SourceYears decade={decade} onDecade={value => onPlace({ decade: value })} onYear={year => onPlace({ ...place, year })} onUnknown={() => {}}
      navigation={{ unknownCount: 0, decades: decade === null ? years.map(value => ({ decade: value, albumCount: null, years: [] }))
        : [{ decade, albumCount: null, years: years.map(year => ({ year, albumCount: null })) }] }} />;
  }
  if (!named.length) return <SourceState kind="empty" message={t(category === "artists" ? "sourceBrowser.emptyArtists" : "sourceBrowser.emptyGenres")} />;
  if (category === "artists") return <VirtualList items={named} rowHeight={56} getItemKey={artist => artist.id} scrollContainer={scrollContainer}
    resetKey={JSON.stringify([key, search])} renderItem={artist => <SourceArtistRow name={artist.name} albumCount={artist.album_count} onOpen={() => onArtist(artist.id)} />} />;
  return <SourceTiles onSelect={genre => onPlace({ genre })} tiles={named.map(genre => ({ key: genre.id, label: genre.name,
    detail: genre.album_count === null ? undefined : t("sourceBrowser.albumsCount", { count: genre.album_count }) }))} />;
}
