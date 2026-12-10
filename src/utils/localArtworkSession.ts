import { audioService } from "../services/audio";
import { artworkProgressService } from "../services/artworkProgress";
import { LocalArtworkResolver } from "./localArtwork";
import { LocalArtworkEnrichment } from "./localArtworkEnrichment";
import { LocalAlbumThumbnails } from "./localAlbumThumbnails";
import { logLocalThumbnailDiagnostic } from "./frontendDiagnostics";
import { sqliteLibrary } from "../services/sqliteLibrary";
import { isSqliteCatalogEnabled } from "./sqliteExperimentalMode";
import { sqliteArtworkThumbnails } from "./sqliteArtworkThumbnails";
import { recordArtworkIpcEnd, recordArtworkIpcStart } from "./gridDiagnostics";

function artworkIpc<T>(operation: () => Promise<T>): Promise<T> {
  if (!import.meta.env?.DEV) return operation();
  recordArtworkIpcStart();
  let failed = true;
  let request: Promise<T>;
  try { request = operation(); } catch (error) {
    recordArtworkIpcEnd(true);
    return Promise.reject(error);
  }
  return request.then(value => {
    failed = false;
    return value;
  }).finally(() => recordArtworkIpcEnd(failed));
}

const getLocalCover = (path: string) => artworkIpc(() => {
  if (isSqliteCatalogEnabled() && path.startsWith("sqlite-sacd-album://")) return sqliteLibrary.albumCover(path);
  if (isSqliteCatalogEnabled() && path.startsWith("sqlite-album://")) return sqliteLibrary.albumCover(path);
  return audioService.getLocalCover(path);
});

export const localArtworkResolver = new LocalArtworkResolver(
  getLocalCover,
  request => artworkIpc(() => audioService.getOnlineAlbumCover(request)),
  150,
  audioService.getOnlineCoverCacheStatus,
  (album, cover, source) => {
    if (source !== "online" || !album || !isSqliteCatalogEnabled() || !album.id.startsWith("sqlite:")) return;
    void artworkIpc(() => sqliteLibrary.storeOnlineArtworkThumbnail(album.id, cover)).catch(() => {});
  },
);

export const localArtworkEnrichment = new LocalArtworkEnrichment(localArtworkResolver, undefined, undefined, artworkProgressService);

// Separate from the resolver: a saved thumbnail is never a resolved artwork hit.
export const localAlbumThumbnails = new LocalAlbumThumbnails(() => window.localStorage, undefined, undefined,
  import.meta.env?.DEV ? logLocalThumbnailDiagnostic : undefined);
if (typeof window !== "undefined") {
  window.addEventListener("pagehide", () => localAlbumThumbnails.finishDiagnostics(), { once: true });
}

if (typeof window !== "undefined" && import.meta.env?.DEV) {
  Object.defineProperty(window, "__sonanteLibraryDiagnostics", {
    configurable: true,
    enumerable: false,
    value: () => {
      const browserPerformance = performance as Performance & {
        memory?: { usedJSHeapSize: number; totalJSHeapSize: number; jsHeapSizeLimit: number };
      };
      const memory = browserPerformance.memory;
      return {
        artwork: localArtworkResolver.getDiagnostics(),
        thumbnails: localAlbumThumbnails.getDiagnostics(),
        sqliteArtwork: sqliteArtworkThumbnails.diagnostics(),
        jsHeap: memory ? {
          usedBytes: memory.usedJSHeapSize,
          totalBytes: memory.totalJSHeapSize,
          limitBytes: memory.jsHeapSizeLimit,
        } : null,
      };
    },
  });
  Object.defineProperty(window, "__sonantePersistentArtworkDiagnostics", {
    configurable: true,
    enumerable: false,
    value: () => sqliteLibrary.artworkDiagnostics(),
  });
}
