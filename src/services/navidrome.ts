import type { MediaLocator } from '../types/audio';
import { invoke } from '@tauri-apps/api/core';
import { ensureDirectOutputChoice } from './config';
import { localSourceReadQueue } from '../utils/localSourceReadQueue';
import { playbackIntentToken, type PlaybackIntent } from '../utils/playbackIntent';
import type { NavidromeAuthMethod, NavidromeStatus, NavidromePage, NavidromeDetail, NavidromeSongFile, NavidromeSort, NavidromeAlbum, NavidromeAlbumFilter, NavidromeArtist, NavidromeGenre, NavidromeSearchResults, NavidromeArtistDetail, NavidromeExplore, NavidromePlayerNavigation } from '../types/navidrome';
export type RemoteKind = 'navidrome' | 'jellyfin';
/** Both servers answer the same commands with the same shapes; only the prefix differs. */
const remoteLibrary = (kind: RemoteKind) => ({
    configuration: () => invoke<boolean>(`${kind}_configuration`),
    subscribeConfiguration: async (changed: () => void) => (await import('@tauri-apps/api/event')).listen<void>(`${kind}-configuration-changed`, changed),
    search: (connectionId:string,query:string) => invoke<NavidromeSearchResults>(`${kind}_search`,{connectionId,query}),
    artist: (connectionId:string,id:string) => invoke<NavidromeArtistDetail>(`${kind}_artist`,{connectionId,id}),
    explore: (connectionId:string) => invoke<NavidromeExplore>(`${kind}_explore`,{connectionId}),
    status: () => invoke<NavidromeStatus>(`${kind}_status`),
    connect: (server: string, username: string, password: string, authMethod: NavidromeAuthMethod = 'password') => invoke<NavidromeStatus>(`${kind}_connect`, { server, username, password, ...(kind === 'navidrome' ? { authMethod } : {}) }),
    disconnect: () => invoke<NavidromeStatus>(`${kind}_disconnect`),
    albums: (connectionId: string, query: string, sort: NavidromeSort, offset: number, pageSize = 36, filter?: NavidromeAlbumFilter) => invoke<NavidromePage>(`${kind}_albums`, { connectionId, query, sort, offset, pageSize, ...(filter ? { filter } : {}) }),
    artists: (connectionId: string) => invoke<NavidromeArtist[]>(`${kind}_artists`, { connectionId }),
    genres: (connectionId: string) => invoke<NavidromeGenre[]>(`${kind}_genres`, { connectionId }),
    /** Decades with albums, or the years of one decade. Newest first. */
    years: (connectionId: string, decade?: number) => invoke<number[]>(`${kind}_years`, { connectionId, ...(decade === undefined ? {} : { decade }) }),
    favorites: (connectionId: string) => invoke<NavidromeAlbum[]>(`${kind}_favorites`, { connectionId }),
    setFavorite: (connectionId: string, id: string, enabled: boolean) => invoke<NavidromeAlbum[]>(`${kind}_set_favorite`, { connectionId, id, enabled }),
    album: (connectionId: string, id: string) => invoke<NavidromeDetail>(`${kind}_album`, { connectionId, id }),
    songFile: (connectionId: string, id: string) => invoke<NavidromeSongFile>(`${kind}_song_file`, { connectionId, id }),
    resolvePlayerNavigation: (media: {connection_id:string;song_id:string}) => invoke<NavidromePlayerNavigation>(`${kind}_player_navigation`, {connectionId:media.connection_id,songId:media.song_id}),
    songNavigation: (locator: MediaLocator) => invoke<{account_id:string;album_id:string}>(`${kind}_song_navigation`, {locator}),
    songCoverId: (connectionId: string, songId: string) => invoke<string | null>(`${kind}_song_cover_id`, { connectionId, songId }),
    cover: (connectionId: string, id: string) => invoke<string>(`${kind}_cover`, { connectionId, id }),
    async play(connectionId: string, id: string, startIndex: number, intent: PlaybackIntent) {
        const token = await playbackIntentToken(intent);
        return localSourceReadQueue.control(async () => { if (!intent.current())
            throw 'PLAYBACK_SUPERSEDED'; await ensureDirectOutputChoice(intent); if (!intent.current())
            throw 'PLAYBACK_SUPERSEDED'; return invoke<void>(`${kind}_play_album`, { connectionId, id, startIndex, intent: token }); });
    },
});
export const navidromeService = remoteLibrary('navidrome');
export const jellyfinService = remoteLibrary('jellyfin');
export const remoteLibraries = { navidrome: navidromeService, jellyfin: jellyfinService };
const ERRORS: Record<string, string> = { AUTH: 'auth', AUTH_METHOD_UNSUPPORTED: 'authMethodUnsupported', API_KEY_UNSUPPORTED: 'apiKeyUnsupported', PERMISSION: 'permission', CONTEXT_CHANGED: 'changed', DETAILS_EXPIRED: 'details', INVALID: 'invalid', STORAGE: 'storage', PROTOCOL: 'protocol', RATE_LIMITED: 'limited', OFFLINE: 'offline', SESSION: 'session', TLS: 'tls', REDIRECT: 'redirect', NOT_JELLYFIN: 'notServer', VERSION_UNSUPPORTED: 'version', DATA_NOT_FOUND: 'notFound' };
export function navidromeError(error: unknown): string {
    return typeof error === 'string' ? ERRORS[error.replace(/^(?:NAVIDROME|JELLYFIN)_/, '')] ?? 'unavailable' : 'unavailable';
}
