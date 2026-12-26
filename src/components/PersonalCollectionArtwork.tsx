import { useEffect, useRef, useState } from "react";
import { Database, Folder, Server } from "lucide-react";
import { sqliteLibrary, type PersonalCollectionTarget, type PersonalCollectionArtwork as ArtworkMetadata } from "../services/sqliteLibrary";
import { localAlbumCatalog } from "../utils/localAlbumCatalogSession";
import { localArtworkResolver } from "../utils/localArtworkSession";
import { createCollectionArtworkFallback } from "../utils/collectionArtworkFallback.mjs";
import { useConnectionRetry } from "../utils/useConnectionRetry";
import { PlexImage } from "./PlexImage";
import { Artwork as SubsonicArtwork } from "./NavidromeArtwork";
import { RemoteSource } from "./source/RemoteSource";
import { resolvePersonalCollectionArtwork, type CollectionCover } from "../utils/personalCollectionArtwork.mjs";
// Opaque, bounded scope objects isolate Plex artwork across connection generations.
const plexScopes = new Map<string, object>();
function plexScope(key: string): object {
  let scope = plexScopes.get(key);
  if (!scope) { if (plexScopes.size >= 128) plexScopes.delete(plexScopes.keys().next().value!); scope = {}; plexScopes.set(key, scope); }
  return scope;
}
const localFallback = createCollectionArtworkFallback(sqliteLibrary.albumCover);

export function PersonalCollectionArtwork({ target, artwork, source, preferFullArtwork = false, onArtworkSettled }: {
  target: PersonalCollectionTarget | null; artwork: ArtworkMetadata | null; source: "local" | "plex" | "subsonic" | "jellyfin";
  preferFullArtwork?: boolean; onArtworkSettled?: (available: boolean) => void;
}) {
  const [cover, setCover] = useState<CollectionCover | null>(null);
  const key = JSON.stringify([target, artwork]);
  const ref = useRef<HTMLSpanElement>(null);
  const [near, setNear] = useState(false);
  // Plex, Subsonic and Jellyfin covers repeat in their own components; this is for the local ones.
  const retry = useConnectionRetry(ref, JSON.stringify([key, near]), "200px");
  const onArtworkSettledRef = useRef(onArtworkSettled);
  onArtworkSettledRef.current = onArtworkSettled;
  const reportArtworkRef = useRef<(available: boolean) => void>(() => {});
  useEffect(() => {
    const node = ref.current;
    if (!node || typeof IntersectionObserver === "undefined") { setNear(true); return; }
    const observer = new IntersectionObserver(entries => { setNear(entries.some(entry => entry.isIntersecting)) }, { rootMargin: "200px" });
    observer.observe(node);
    return () => observer.disconnect();
  }, []);
  useEffect(() => {
    let live = true;
    let settled: boolean | undefined;
    // A cover that failed for lack of connection may still arrive.
    const report = (available: boolean) => {
      if (!live || settled === available || settled) return;
      settled = available;
      onArtworkSettledRef.current?.(available);
    };
    reportArtworkRef.current = report;
    setCover(null);
    if (!target) { report(false); return () => { live = false; }; }
    if (!near) return () => { live = false; };
    void resolvePersonalCollectionArtwork(target, {
      local: async (path, current) => {
        const snapshot = localAlbumCatalog.getSnapshot();
        const album = snapshot.albums.find(item => path === `sqlite-album://${item.id}`);
        if (!album) return localFallback(path, current);
        return localArtworkResolver.resolve(album, false, () => localAlbumCatalog.getSnapshot().loading || Boolean(localAlbumCatalog.getSnapshot().error), undefined, current, false, preferFullArtwork);
      },
      artwork,
      failed: error => { retry.failed(error); },
    }, () => live).then(result => { if (live) { if (result) retry.settled(); setCover(result); if (!result) report(false); } }).catch(() => report(false));
    return () => { live = false; reportArtworkRef.current = () => {}; };
  }, [key, near, preferFullArtwork, retry.attempt]);
  const Icon = source === "plex" || source === "jellyfin" ? Server : source === "subsonic" ? Database : Folder;
  const fallback = <Icon size={34} />;
  return <span ref={ref} className="flex h-full w-full items-center justify-center overflow-hidden rounded-lg">
    {!cover ? fallback : cover.kind === "local" ? <img alt="" data-mosaic-art="true" src={cover.src} className="h-full w-full object-cover" onLoad={() => reportArtworkRef.current(true)} onError={() => { setCover(null); reportArtworkRef.current(false); }} /> : cover.kind === "plex" ? <PlexImage image={cover.image} cacheScope={plexScope(cover.scope)} alt="" data-mosaic-art="true" onLoad={() => reportArtworkRef.current(true)} onLoadError={() => reportArtworkRef.current(false)} className="h-full w-full object-cover" fallback={fallback} /> : <RemoteSource kind={cover.kind === "jellyfin" ? "jellyfin" : "navidrome"}><SubsonicArtwork connection={cover.connection} id={cover.id} mosaic className="flex h-full w-full items-center justify-center overflow-hidden rounded-none shadow-none" onLoaded={() => reportArtworkRef.current(true)} onLoadError={() => reportArtworkRef.current(false)} /></RemoteSource>}
  </span>;
}
