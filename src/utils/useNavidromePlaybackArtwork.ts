import { useLayoutEffect, useState } from 'react';
import type { PlaybackStatus } from '../types/audio';
import { currentMediaKey } from './playerNavigation';
import { remoteSongCover } from './navidromeArtwork';
import { logError } from './frontendDiagnostics';

// Presentation only: raw telemetry, logical queue and native queue cache remain unchanged.
export function useNavidromePlaybackArtwork(status: PlaybackStatus, available: boolean, active: boolean): PlaybackStatus {
    const media = status.current_media;
    const kind = media?.kind === 'navidrome' || media?.kind === 'jellyfin' ? media.kind : null;
    const remote = media?.kind === 'navidrome' || media?.kind === 'jellyfin' ? media : null;
    const connection = remote?.connection_id ?? null;
    const song = remote?.song_id ?? null;
    const key = currentMediaKey(media);
    const [resolved, setResolved] = useState<{ key: string; thumb: string } | null>(null);
    useLayoutEffect(() => {
        if (!kind || !connection || !song || !active || !available || status.thumb || status.plex_image) return;
        let live = true;
        void remoteSongCover[kind](connection, song, () => live).then(thumb => {
            if (live && thumb) setResolved({ key, thumb });
        }).catch(error => { if (live) logError('artwork.album-load', error); });
        return () => { live = false; };
    }, [kind, connection, song, key, active, available, status.thumb, status.plex_image]);
    if (!connection || status.thumb || status.plex_image || resolved?.key !== key) return status;
    return { ...status, thumb: resolved.thumb };
}
