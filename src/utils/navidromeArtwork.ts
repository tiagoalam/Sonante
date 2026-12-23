import { jellyfinService, navidromeService } from '../services/navidrome';
import { navidromeCovers } from './navidromeCovers';

// One bounded image cache per server kind, shared by the catalog and
// current-player projection.
// It is scoped to an ephemeral connection and never persisted.
function remoteArtwork(service: Pick<typeof navidromeService, 'cover' | 'songCoverId'>) {
    const albumCover = navidromeCovers(service.cover);
    const pending = new Map<string, Promise<string | null>>();
    const songCover = async (connection: string, song: string, current: () => boolean): Promise<string | null> => {
        if (!current()) return null;
        const key = JSON.stringify([connection, song]);
        let reference = pending.get(key);
        if (!reference) {
            if (pending.size >= 16) throw 'NAVIDROME_UNAVAILABLE';
            reference = service.songCoverId(connection, song);
            pending.set(key, reference);
            const own = reference;
            void reference.finally(() => { if (pending.get(key) === own) pending.delete(key); }).catch(() => {});
        }
        const id = await reference;
        if (!id || !current()) return null;
        const image = await albumCover(connection, id, current);
        return current() ? image : null;
    };
    return { albumCover, songCover };
}
const navidrome = remoteArtwork(navidromeService), jellyfin = remoteArtwork(jellyfinService);
export const navidromeAlbumCover = navidrome.albumCover;
export const remoteAlbumCover = { navidrome: navidrome.albumCover, jellyfin: jellyfin.albumCover };
export const remoteSongCover = { navidrome: navidrome.songCover, jellyfin: jellyfin.songCover };
