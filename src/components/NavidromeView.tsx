import { normalizeLocalNavigationText } from "../utils/localAlbumNavigation";
import { AlbumEditionsButton } from './AlbumEditionsButton';
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { ArrowLeft, Heart, Info, LoaderCircle, ListPlus, Play, Server } from 'lucide-react';
import { navidromeError } from '../services/navidrome';
import { logRemoteError, useRemoteSource } from './source/RemoteSource';
import { beginPlaybackIntent, isPlaybackSuperseded, playbackFailure } from '../utils/playbackIntent';
import type { NavidromeStatus, NavidromeAlbum, NavidromeDetail, NavidromeSong, NavidromeSort } from '../types/navidrome';
import type { PlaybackStatus } from '../types/audio';

import { PlaylistPickerModal } from './PlaylistPickerModal';
import { useQueueInsertion } from './QueueInsertionMenu';
import { useTrackSelection } from './TrackSelection';
import { SubsonicFileInfoModal } from './SubsonicFileInfoModal';
import { isWindowsPreview } from '../utils/platform';
import type { NewPlaylistItem } from '../types/playlist';
import { navidromeQueueTrack } from '../utils/navidromeTracks';
import { NavidromeArtistLink } from './NavidromeArtistLink';
import { NavidromeArtistView } from './deferredViews';
import { AlbumCatalog } from './AlbumCatalog';
import { AlbumCatalogRow } from './AlbumCatalogRow';
import { AlbumViewControls } from './AlbumViewControls';
import { ApplianceLibraryToolbar } from './appliance/ApplianceLibraryToolbar';
import { SOURCE_CAPABILITIES, sourceViews, type SourceView } from '../utils/sourceCapabilities';
import { sourceAlbumSort } from '../utils/sourceSort';
import { NavidromeCategories, navidromeFilter, type NavidromeCategoryCache, type NavidromePlace } from './source/NavidromeCategories';
import type { SourceAlbumLayout } from './source/SourceArtistAlbums';
import { SourceAlbumCard, SourceBack, SourceRefresh, SourceSearch, SourceSort, SourceState, SourceTabs, SourceToolbar } from './source/SourceBrowser';
import { SourceHeader } from './SourceHeader';
import { readAlbumPresentation, saveAlbumPresentation, type AlbumPresentation } from '../utils/albumPresentation';
import { NavidromeAlbumFeed, emptyNavidromeFeed } from '../utils/navidromeAlbumFeed';
import { usePersonalCollectionSelection } from './PersonalCollectionSelection';
import { Artwork } from './NavidromeArtwork';
import { SurpriseAlbum } from './SurpriseAlbum';
import { remoteSurprise } from './surpriseSources';

export { Artwork } from './NavidromeArtwork';

const control = 'rounded-lg border border-[color:var(--theme-border-soft,#333)] bg-[var(--theme-surface-base,#121212)] px-3 py-1.5 text-xs disabled:opacity-40';
const durationLabel = (seconds: number | null | undefined) => {
    if (!Number.isFinite(seconds) || !seconds || seconds <= 0) return null;
    const total = Math.floor(seconds);
    return `${Math.floor(total / 3600) ? `${Math.floor(total / 3600)}:` : ""}${String(Math.floor(total / 60) % 60).padStart(2, "0")}:${String(total % 60).padStart(2, "0")}`;
};
interface Props {
    available: boolean;
    active?: boolean;
    onConfigure?: () => void;
    onCatalogAvailability?: (phase: 'ready' | 'error') => void;
    initialAlbum?: {account_id:string;id:string};
    onAlbumBack?: () => void;
    backLabel?: string;
    favoritesOnly?: boolean;
    embedded?: boolean;
    onFavoritesChange?: (count: number, connectionId: string) => void;
    appliance?: boolean;
    applianceSourceNavigation?: ReactNode;
    playbackStatus?: PlaybackStatus;
    /** Remembered album order; without it the view starts at the default and keeps its own. */
    albumSort?: string;
    onAlbumSortChange?: (order: string) => void;
}
export function NavidromeView({ available, albumSort, onAlbumSortChange, active = true, favoritesOnly = false, embedded = false, onFavoritesChange, onConfigure, onCatalogAvailability, initialAlbum, onAlbumBack, backLabel, appliance = false, applianceSourceNavigation, playbackStatus }: Props) {
    // The Subsonic screen, or the Jellyfin one inside its provider.
    const { kind, service: navidromeService, t } = useRemoteSource();
    const collectionSelection = usePersonalCollectionSelection();
    const [connection, setConnection] = useState<NavidromeStatus | null>(null);
    const [artistTarget,setArtistTarget] = useState<{account_id:string;id:string}|null>(null);
    const [libraryTotal, setLibraryTotal] = useState<number | null>(null);
    const [playlistItems, setPlaylistItems] = useState<NewPlaylistItem[] | null>(null);
    const [fileInfoSong, setFileInfoSong] = useState<NavidromeSong | null>(null);
    const [starting, setStarting] = useState(true);
    const [error, setError] = useState<string | null>(null);
    const [feed, setFeed] = useState(emptyNavidromeFeed);
    const feedRef = useRef<NavidromeAlbumFeed | null>(null);
    const [presentation, setPresentation] = useState<AlbumPresentation>(() => readAlbumPresentation(kind));
    const changePresentation = (next: AlbumPresentation) => { setPresentation(next); saveAlbumPresentation(kind, next); };
    const [query, setQuery] = useState('');
    const [view, setView] = useState<SourceView>('albums');
    const [place, setPlace] = useState<NavidromePlace>({});
    const [categoryCount, setCategoryCount] = useState<number | null>(null);
    const [categoryRevision, setCategoryRevision] = useState(0);
    const categoryCache = useRef<NavidromeCategoryCache>(new Map());
    const [categoryBusy, setCategoryBusy] = useState(false);
    const [artistQuery, setArtistQuery] = useState('');
    const filter = view === 'albums' ? undefined : navidromeFilter(place);
    const filterKey = filter ? JSON.stringify(filter) : '';
    // Artists, decades, years and genres are lists of their own, without albums.
    const category = view === 'artists' || view === 'years' || view === 'genres' ? (filter ? null : view) : null;
    const [draftQuery, setDraftQuery] = useState('');
    // Only the main Subsonic screen receives the remembered order.
    const [ownSort, setOwnSort] = useState<string | null>(null);
    const sort: NavidromeSort = sourceAlbumSort(kind, albumSort ?? ownSort);
    const setSort = (next: string) => { setOwnSort(next); onAlbumSortChange?.(next); };
    const [retry, setRetry] = useState(0);
    const [statusRetry, setStatusRetry] = useState(0);
    const [watchReady, setWatchReady] = useState(false);
    const [detail, setDetail] = useState<NavidromeDetail | null>(null);
    const [detailLoading, setDetailLoading] = useState(false);
    const [detailError, setDetailError] = useState<string | null>(null);
    const [albumId, setAlbumId] = useState<string | null>(null);
    const [playing, setPlaying] = useState(false);
    const [favorites, setFavorites] = useState<NavidromeAlbum[]>([]);
    const [favoritesReady, setFavoritesReady] = useState(false);
    const [favoriteError, setFavoriteError] = useState<string | null>(null);
    const [favoriteBusy, setFavoriteBusy] = useState(false);
    const [favoriteRevision, setFavoriteRevision] = useState(0);
    const alive = useRef(true), detailRequest = useRef(0);
    const favoritePending = useRef(false), playIntent = useRef<ReturnType<typeof beginPlaybackIntent> | null>(null);
    const favoriteChanged = useRef(onFavoritesChange);
    favoriteChanged.current = onFavoritesChange;
    const [scrollContainer, setScrollContainer] = useState<HTMLDivElement | null>(null);
    const moreMarker = useRef<HTMLDivElement>(null);
    const catalogPosition = useRef(0);
    const connectionId = connection?.connection_id ?? null;
    const catalogIdentity = connection?.account_id ?? connectionId;
    const displayedCatalogIdentity = useRef(catalogIdentity);
    const catalogCurrent = displayedCatalogIdentity.current === catalogIdentity;
    const albumAccount = useRef<string | null>(null);
    const statusRequest = useRef(0);
    const catalogIdentityRef = useRef(catalogIdentity); catalogIdentityRef.current = catalogIdentity;
    const connectionRef = useRef(connectionId);
    connectionRef.current = connectionId;
    useEffect(() => {
        alive.current = true;
        return () => { alive.current = false; detailRequest.current++; playIntent.current?.cancel(); };
    }, []);
    useEffect(() => {
        let live = true, stop: (() => void) | undefined;
        // Subscribe before the first status snapshot, so connecting in Settings
        // cannot leave a mounted library using the previous proxy/account.
        void navidromeService.subscribeConfiguration(() => {
            if (!live) return;
            statusRequest.current++; detailRequest.current++;
            playIntent.current?.cancel(); playIntent.current = null; setPlaying(false);
            setStarting(true);
            setStatusRetry(value => value + 1);
        }).then(unlisten => {
            if (!live) { unlisten(); return; }
            stop = unlisten; setWatchReady(true);
        }).catch(cause => {
            if (live) { logRemoteError(kind, 'catalog', cause); setWatchReady(true); }
        });
        return () => { live = false; stop?.(); };
    }, []);
    useEffect(() => {
        if (!watchReady) return;
        const own = ++statusRequest.current;
        let live = true;
        setStarting(true);
        void navidromeService.status().then(value => {
            if (!live || own !== statusRequest.current) return;
            setConnection(value); setError(null);
        }).catch(cause => { if (live && own === statusRequest.current) setError(navidromeError(cause)); })
            .finally(() => { if (live && own === statusRequest.current) setStarting(false); });
        return () => { live = false; };
    }, [statusRetry, watchReady]);
    useEffect(() => { playIntent.current?.cancel(); playIntent.current = null; setPlaying(false); setPlaylistItems(null); }, [connectionId]);
    useEffect(() => { setLibraryTotal(null); }, [catalogIdentity]);
    useEffect(() => {
        let live = true;
        setFavorites([]); setFavoritesReady(false); setFavoriteError(null);
        if (!connectionId) return;
        void navidromeService.favorites(connectionId).then(albums => {
            if (!live) return;
            setFavorites(albums); setFavoritesReady(true); favoriteChanged.current?.(albums.length, connectionId);
        }).catch(cause => { if (live) setFavoriteError(navidromeError(cause)); });
        return () => { live = false; };
    }, [connectionId, favoriteRevision]);
    useEffect(() => {
        displayedCatalogIdentity.current = catalogIdentity;
        setFeed(emptyNavidromeFeed()); setError(null);
        setDetail(null); setAlbumId(null); setDetailLoading(false); setDetailError(null); detailRequest.current++; albumAccount.current = null;
        catalogPosition.current = 0;
        scrollContainer?.scrollTo?.({ top: 0 });
        if (!connectionId || favoritesOnly || initialAlbum) return;
        const session = new NavidromeAlbumFeed(
            offset => {
                if (catalogIdentityRef.current !== catalogIdentity || !connectionRef.current) return Promise.reject('NAVIDROME_CONTEXT_CHANGED');
                return navidromeService.albums(connectionRef.current, filter ? '' : query, sort, offset, 36, ...(filter ? [filter] : []));
            },
            state => { if (state.error) onCatalogAvailability?.('error'); else if (!state.loading && (state.albums.length > 0 || !state.more)) onCatalogAvailability?.('ready'); setFeed(state); if (!query && !filter && state.total !== null) setLibraryTotal(state.total); if (state.error) logRemoteError(kind, 'catalog', state.error); },
        );
        feedRef.current = session;
        void session.loadMore();
        return () => { session.dispose(); if (feedRef.current === session) feedRef.current = null; };
        // The scroll element and presentation are deliberately not part of the catalog identity.
    }, [catalogIdentity, query, sort, filterKey, favoritesOnly, initialAlbum?.id, initialAlbum?.account_id]);
    useEffect(() => { setView('albums'); setPlace({}); setArtistQuery(''); }, [catalogIdentity]);
    useEffect(() => {
        const next = draftQuery.trim();
        if (next === query) return;
        const timer = setTimeout(() => setQuery(next), 300);
        return () => clearTimeout(timer);
    }, [draftQuery, query]);
    useEffect(() => {
        if (retry > 0) void feedRef.current?.refresh();
    }, [retry]);
    useEffect(() => {
        const marker = moreMarker.current;
        if (!scrollContainer || !marker || albumId || category || favoritesOnly || feed.loading || feed.error || !feed.more || typeof IntersectionObserver === 'undefined') return;
        let live = true;
        const observer = new IntersectionObserver(entries => {
            if (live && entries.some(entry => entry.isIntersecting)) void feedRef.current?.loadMore();
        }, { root: scrollContainer, rootMargin: '360px 0px' });
        observer.observe(marker);
        return () => { live = false; observer.disconnect(); };
    }, [scrollContainer, albumId, category, favoritesOnly, feed.albums.length, feed.loading, feed.error, feed.more]);
    useEffect(() => {
        if (!albumId && scrollContainer) scrollContainer.scrollTop = catalogPosition.current;
    }, [albumId, scrollContainer]);
    async function open(id: string) {
        if (!connectionId || starting || error) return;
        const source = connectionId;
        albumAccount.current = connection?.account_id ?? null;
        const own = ++detailRequest.current;
        if (!albumId) catalogPosition.current = scrollContainer?.scrollTop ?? 0;
        setAlbumId(id); setDetail(null); setDetailError(null); setDetailLoading(true);
        scrollContainer?.scrollTo?.({ top: 0 });
        try {
            const value = await navidromeService.album(connectionId, id);
            if (alive.current && detailRequest.current === own && connectionRef.current === source) setDetail(value);
        } catch (cause) { if (alive.current && detailRequest.current === own && connectionRef.current === source) setDetailError(navidromeError(cause)); }
        finally { if (alive.current && detailRequest.current === own && connectionRef.current === source) setDetailLoading(false); }
    }
    useEffect(() => {
        if (!initialAlbum || !connectionId || starting || error) return;
        if (initialAlbum.account_id !== connection?.account_id) { setAlbumId(initialAlbum.id); setDetailError('changed'); return; }
        void open(initialAlbum.id);
    }, [connectionId, starting, error, initialAlbum?.id, initialAlbum?.account_id]);
    useEffect(() => {
        // A successful same-account reconnect keeps the open destination and
        // scroll/query state; an account change is reset by the feed effect.
        if (!connectionId || starting || error || initialAlbum || !albumId || albumAccount.current !== connection?.account_id) return;
        void open(albumId);
    }, [connectionId, starting]);
    function addToPlaylist(songs: readonly import('../types/navidrome').NavidromeSong[]) {
        if (!connection?.account_id) return;
        setPlaylistItems(songs.map(song => {
            const track = navidromeQueueTrack(connection, song, kind);
            return {media_locator:track.media_locator!,metadata:{title:track.title,artist:track.artist,album:track.album,duration:track.duration}};
        }));
    }
    // Queue actions need the durable account identity; without it they are not offered.
    const queueReady = available && !starting && !error && /^[a-f0-9]{64}$/.test(connection?.account_id ?? '');
    const queueTracks = (songs: readonly NavidromeSong[]) => songs.map(song => navidromeQueueTrack(connection!, song, kind));
    const queueContext = useMemo(() => ({}), [catalogIdentity, detail, queueReady]);
    const queueActions = useQueueInsertion(queueContext, queueReady);
    const selection = useTrackSelection(queueContext, queueReady && detail ? queueTracks(detail.songs) : [], queueReady);
    const albumRequest = (item: NavidromeAlbum) => {
        const source = connectionId;
        return { track: { title: item.title, artist: item.artist, album: item.title }, scope: 'album' as const, current: () => connectionRef.current === source,
            load: async () => {
                const { songs } = await navidromeService.album(source!, item.id);
                if (!songs.length || songs.length > 500) throw 'NAVIDROME_INVALID';
                return queueTracks(songs);
            } };
    };
    const albumQueue = (item: NavidromeAlbum) => queueReady && (item.song_count ?? 0) <= 500 ? queueActions.trigger(albumRequest(item)) : null;
    const trackRequest = (song: NavidromeSong) => ({ track: navidromeQueueTrack(connection!, song, kind), album: async () => queueTracks(detail!.songs) });
    async function play(index: number, id = detail?.album.id, prepare = false) {
        if (!connectionId || !id || playIntent.current || !available || starting || error) return;
        const source = connectionId;
        const intent = beginPlaybackIntent();
        playIntent.current = intent; setPlaying(true); setDetailError(null);
        try {
            if (prepare) {
                const prepared = await navidromeService.album(connectionId, id);
                if (!intent.current() || playIntent.current !== intent || connectionRef.current !== source) return;
                if (!prepared.songs.length || prepared.songs.length > 500) throw 'NAVIDROME_INVALID';
            }
            if (!intent.current() || playIntent.current !== intent || connectionRef.current !== source) return;
            await navidromeService.play(source, id, index, intent);
        } catch (cause) {
            if (!isPlaybackSuperseded(cause) && await intent.confirmCurrent() && alive.current && playIntent.current === intent && connectionRef.current === source) {
                setDetailError(typeof cause === 'string' && /^(?:NAVIDROME|JELLYFIN)_/.test(cause) ? navidromeError(cause) : `play_${playbackFailure(cause)}`);
                logRemoteError(kind, 'play', cause);
            }
        } finally {
            if (playIntent.current === intent) { playIntent.current = null; if (alive.current) setPlaying(false); }
        }
    }
    async function favorite(album: NavidromeAlbum) {
        if (!connectionId || !favoritesReady || favoritePending.current || starting || error) return;
        const own = connectionId;
        favoritePending.current = true; setFavoriteBusy(true); setFavoriteError(null);
        try {
            const albums = await navidromeService.setFavorite(own, album.id, !favorites.some(item => item.id === album.id));
            // The saved total is reported even if the person already left this tab.
            if (connectionRef.current === own) {
                favoriteChanged.current?.(albums.length, own);
                if (alive.current) setFavorites(albums);
            }
        } catch (cause) { if (alive.current && connectionRef.current === own) setFavoriteError(navidromeError(cause)); }
        finally { favoritePending.current = false; if (alive.current) setFavoriteBusy(false); }
    }
    const isFavorite = (album: NavidromeAlbum) => favorites.some(item => item.id === album.id);
    const favoriteButton = (album: NavidromeAlbum) => <button type="button" disabled={!favoritesReady || favoriteBusy || !!error}
        aria-pressed={isFavorite(album)} title={t(isFavorite(album) ? 'favorites.removeFavorite' : 'common.addFavorite')}
        aria-label={t(isFavorite(album) ? 'favorites.removeFavorite' : 'common.addFavorite')}
        onClick={() => void favorite(album)} className={control + ' inline-flex items-center gap-2'}>
        <Heart size={17} fill={isFavorite(album) ? 'currentColor' : 'none'} />
        {t(isFavorite(album) ? 'favorites.removeFavorite' : 'common.addFavorite')}
    </button>;
    const queryLower = normalizeLocalNavigationText(query);
    const matchedFavorites = favorites.filter(album => normalizeLocalNavigationText(`${album.title}\n${album.artist}`).includes(queryLower));
    if (sort === 'name') matchedFavorites.sort((a, b) => a.title.localeCompare(b.title) || a.artist.localeCompare(b.artist));
    const visibleAlbums = favoritesOnly ? matchedFavorites : feed.albums;
    const busy = category ? categoryBusy : (!favoritesOnly && feed.loading) || (favoritesOnly && !favoritesReady && !favoriteError);
    const catalogError = !favoritesOnly && feed.error ? navidromeError(feed.error) : null;
    const countLabel = favoritesOnly ? t('favorites.count', { count: matchedFavorites.length }) : view === 'artists' ? categoryCount === null ? null : t('sourceBrowser.artistsCount', { count: categoryCount })
        : libraryTotal === null ? null : t('navidrome.libraryCount', { count: libraryTotal });
    const serverSummary = connection?.server_type
        ? t('navidrome.serverInfo', { name: connection.server_type, version: connection.server_version ? ` (${connection.server_version})` : '' })
        : null;
    const extensionSummary = connection?.extensions?.length
        ? t('navidrome.detectedExtensions', { names: connection.extensions.slice(0, 6).map(extension =>
            `${extension.name}${extension.versions.length ? ` v${extension.versions.join('/')}` : ''}`,
        ).join(', ') })
        : null;
    const sourceMeta = <>
        {countLabel && <span>{countLabel}</span>}
        {serverSummary && <span data-subsonic-server-info>{serverSummary}</span>}
        {connection?.api_version && <span>{t('navidrome.apiVersion', { version: connection.api_version })}</span>}
        {connection?.open_subsonic && <span>{t('navidrome.openSubsonic')}</span>}
        {extensionSummary && <span>{extensionSummary}</span>}
    </>;
    const placeTitle = place.genre ?? (place.year !== undefined ? String(place.year) : place.decade !== undefined ? t('sourceBrowser.decade', { decade: place.decade }) : null);
    const inPlace = view !== 'albums' && placeTitle !== null;
    const choosePlace = (next: NavidromePlace) => { catalogPosition.current = 0; scrollContainer?.scrollTo?.({ top: 0 }); setPlace(next); };
    const leavePlace = () => choosePlace(place.year !== undefined ? { decade: place.decade } : {});
    const chooseView = (next: SourceView) => { choosePlace({}); setCategoryCount(null); setView(next); };
    const isApplianceLibraryRoot = appliance && !favoritesOnly && !albumId && !artistTarget && !inPlace;
    // Search as you type, like the other sources; Enter does not wait.
    const submitSearch = () => { const next = draftQuery.trim(); if (query === next) setRetry(value => value + 1); else setQuery(next); };
    const refreshCatalog = () => { if (favoritesOnly) setFavoriteRevision(value => value + 1); else if (category) setCategoryRevision(value => value + 1); else setRetry(value => value + 1); };
    const sourceSearch = (forAppliance: boolean) => view === 'artists'
        ? <SourceSearch appliance={forAppliance} value={artistQuery} onChange={setArtistQuery} placeholder={t('sourceBrowser.searchArtists')} />
        : view !== 'albums' ? null : <SourceSearch appliance={forAppliance} value={draftQuery} onSubmit={submitSearch}
        onChange={value => { setDraftQuery(value); if (!value) setQuery(''); }} placeholder={t(favoritesOnly ? 'favorites.filterPlaceholder' : 'navidrome.search')} />;
    const sourceSort = (forAppliance: boolean) => view === 'albums' && <SourceSort appliance={forAppliance} value={sort} disabled={!!query && !favoritesOnly} onChange={setSort}
        options={SOURCE_CAPABILITIES[favoritesOnly ? 'navidrome' : kind].albumSorts.map(value => ({ value, label: t(value === 'recent' ? favoritesOnly ? 'navidrome.favoritesRecent' : 'navidrome.recent'
            : value === 'name' ? 'navidrome.name' : value === 'artist' ? 'plex.sortArtistAsc' : 'plex.sortYearNewest') }))} />;
    const sourceRefresh = (forAppliance: boolean) => <SourceRefresh appliance={forAppliance} label={t('navidrome.refresh')} busy={busy} disabled={busy} onRefresh={refreshCatalog} />;
    const sourceTabs = (forAppliance: boolean) => <SourceTabs appliance={forAppliance} views={sourceViews(kind, isWindowsPreview() ? ['artists', 'years', 'genres'] : [])} value={view} onChange={chooseView} />;
    const albumViewControls = !category && <>
        {inPlace && place.genre !== undefined && connectionId && <SurpriseAlbum compact={appliance} scope={`${connection?.account_id}:genre:${place.genre}`} disabled={!active} playable={available}
            draw={last => remoteSurprise(navidromeService, connectionId, place.genre!, last)} />}
        <AlbumViewControls value={presentation} onChange={changePresentation} />
    </>;
    const applianceFilters = <>
        {sourceSearch(true)}
        <div className="appliance-library-filter-view-controls">{albumViewControls}</div>
        {sourceRefresh(true)}
        <div className="basis-full text-sm text-[color:var(--theme-fg-secondary,#bbb)]">{serverSummary && <span>{serverSummary} · </span>}
            {connection?.api_version && <span>{t('navidrome.apiVersion', { version: connection.api_version })}</span>}
            {connection?.open_subsonic && <span> · {t('navidrome.openSubsonic')}</span>}
            {extensionSummary && <p className="mt-2">{extensionSummary}</p>}
        </div>
    </>;
    // An unreachable server is told apart from a refusal or an answer that made no sense.
    const failureState = (code: string) => code === 'offline' ? 'offline' as const : 'error' as const;
    const failureText = (code: string) => t(`navidrome.errors.${code}`);
    const failureNotice = detailError && <p role="alert" className="mb-4 text-sm text-[color:var(--theme-fg-error,#f99)]">{t(detailError.startsWith('play_') ? `player.requestError.${detailError.slice(5)}` : `navidrome.errors.${detailError}`)} {albumId && <button type="button" className={control} disabled={playing} onClick={() => void open(albumId)}>{t('navidrome.retry')}</button>}</p>;
    const detailDuration = detail ? durationLabel(detail.songs.reduce((sum, song) => sum + (song.duration ?? 0), 0)) : null;
    // The same card in the library and on the artist's screen, where the name is not a link to itself.
    const albumCard = (album: NavidromeAlbum, actions: { onOpen: () => void; onPlay: () => void }, layout: SourceAlbumLayout = 'grid', artistAction?: ReactNode) => {
        const collectionAlbum = connectionId && connection?.account_id ? { source: kind === 'jellyfin' ? "jellyfin" as const : "subsonic" as const, connectionId, accountId: connection.account_id, albumId: album.id, title: album.title, artist: album.artist } : null;
        const selectedForCollection = collectionAlbum ? collectionSelection.isSelected(collectionAlbum) : false;
        const playable = available && !error && !playing && (album.song_count ?? 0) <= 500;
        if (layout !== 'grid') return <AlbumCatalogRow title={album.title} artist={album.artist} year={album.year ? String(album.year) : undefined} trackCount={album.song_count}
            detailed={layout === 'details'} artistAction={artistAction} artwork={layout === 'list' ? <Artwork connection={connectionId!} id={album.cover_id} /> : undefined}
            favorite={isFavorite(album)} favoriteDisabled={!favoritesReady || favoriteBusy || !!error} readable={!error} playable={playable}
            onOpen={actions.onOpen} onPlay={actions.onPlay} onFavorite={() => void favorite(album)} queueAction={albumQueue(album)} />;
        return <SourceAlbumCard title={album.title}
            artist={artistAction ?? album.artist}
            artwork={<Artwork connection={connectionId!} id={album.cover_id} />}
            detail={[album.year, album.song_count != null && t('navidrome.tracks', { count: album.song_count })].filter(Boolean).join(' • ')}
            favorite={isFavorite(album)} favoriteDisabled={!favoritesReady || favoriteBusy || !!error} readable={!error}
            playable={playable}
            collection={collectionSelection.enabled && collectionAlbum ? { selected: selectedForCollection, toggle: () => collectionSelection.toggle(collectionAlbum) } : null}
            queueAction={albumQueue(album)} onContextMenu={event => { if (queueReady && (album.song_count ?? 0) <= 500) queueActions.open(event, albumRequest(album)); }}
            onOpen={actions.onOpen} onPlay={actions.onPlay} onFavorite={() => void favorite(album)} />;
    };
    return <>{artistTarget && <>{queueActions.menu}{favoriteError && <SourceState kind={failureState(favoriteError)} compact message={failureText(favoriteError)} />}</>}
    {artistTarget && <NavidromeArtistView library={{ presentation, onPresentation: changePresentation, renderAlbum: albumCard }} appliance={appliance} playbackStatus={playbackStatus} artist={artistTarget} available={available&&!starting&&!error} active={active&&!starting&&!error} revision={statusRetry} onBack={()=>setArtistTarget(null)} />}
    <section data-appliance-library={isApplianceLibraryRoot ? "true" : undefined} data-appliance-detail={appliance && albumId ? "album" : undefined} hidden={!!artistTarget} className={`${artistTarget ? 'hidden' : 'flex'} min-h-0 min-w-0 flex-1 flex-col overflow-hidden bg-[var(--theme-surface-base,#121212)]`}>
        {isApplianceLibraryRoot && <ApplianceLibraryToolbar title={t('appliance.library')} count={countLabel}
            sourceNavigation={applianceSourceNavigation} categories={sourceTabs(true)} sort={sourceSort(true)} filters={applianceFilters} />}
        {!embedded && !isApplianceLibraryRoot && <header className="flex flex-wrap items-center justify-between gap-4 px-8 pt-8 pb-4">
            {inPlace && !albumId ? <div className="flex min-w-0 items-start space-x-3">
                <SourceBack onBack={leavePlace} label={t('navidrome.back')} />
                <h2 className="text-2xl font-bold tracking-tight text-[color:var(--theme-fg-primary,#ffffff)]">{placeTitle}</h2>
            </div> : <SourceHeader icon={Server} title={t('sources.names.navidrome')} description={t('sourceHeaders.subsonicDescription')}
                meta={sourceMeta} accentClassName="text-sky-400" />}
        </header>}
        {(starting || (!!connectionId && !catalogCurrent)) && <SourceState kind="loading" message={t('navidrome.loading')} />}
        {error && <SourceState kind={failureState(error)} message={failureText(error)}
            action={{ label: t('sourceBrowser.retry'), disabled: starting, onClick: () => setStatusRetry(value => value + 1) }} />}
        {!starting && !error && !connectionId && <SourceState kind="setup" message={t('sources.navidromeConfigureHint')}
            action={{ label: t('sources.configure'), onClick: () => onConfigure?.() }} />}
        {connectionId && !starting && catalogCurrent && <>
            {!albumId && !isApplianceLibraryRoot && <>
                {!favoritesOnly && !embedded && !inPlace && sourceTabs(false)}
                <SourceToolbar search={sourceSearch(false)} sort={sourceSort(false)} view={albumViewControls} refresh={sourceRefresh(false)} />
            </>}
            <div data-appliance-detail-scroll={appliance && albumId ? "true" : undefined} ref={setScrollContainer} onScroll={event => {
                const element = event.currentTarget;
                if (!albumId) catalogPosition.current = element.scrollTop;
                if (!albumId && !category && !favoritesOnly && !feed.error && element.scrollHeight - element.scrollTop - element.clientHeight < 360) void feedRef.current?.loadMore();
            }} className={isApplianceLibraryRoot ? "appliance-library-content min-h-0 flex-1 overflow-y-auto" : "min-h-0 flex-1 overflow-y-auto px-8 py-6"}>
                {!artistTarget && <>{queueActions.menu}</>}
                {favoriteError && <div role="alert" className="mb-4 text-sm text-[color:var(--theme-fg-error,#f99)]"><p>{t('navidrome.favoritesFailed')} {t(`navidrome.errors.${favoriteError}`)}</p><button type="button" className={control + ' mt-2'} onClick={() => setFavoriteRevision(value => value + 1)}>{t('navidrome.retryFavorites')}</button></div>}
                {albumId ? <>
                    <button data-appliance-detail-back type="button" className={control + ' mb-5 inline-flex items-center gap-2'} onClick={() => { if (onAlbumBack) { onAlbumBack(); return; } detailRequest.current++; setAlbumId(null); setDetail(null); setDetailError(null); setDetailLoading(false); }}><ArrowLeft size={16} />{backLabel ?? t('navidrome.back')}</button>
                    {detailLoading && <SourceState kind="loading" message={t('sourceBrowser.loadingTracks')} />}{failureNotice}
                    {detail && <>
                        <div data-appliance-album-hero className="mb-7 flex flex-wrap items-end gap-6"><div data-appliance-detail-art className="w-52 shrink-0"><Artwork connection={connectionId} id={detail.album.cover_id} /></div><div data-appliance-detail-info className="min-w-0 flex-1 space-y-3"><p className="text-xs font-bold uppercase tracking-wider text-[color:var(--theme-fg-accent,#E5A00D)]">{t('navidrome.album')}</p><h2 className="text-3xl font-black">{detail.album.title}</h2><NavidromeArtistLink artist={detail.album.artist} albumId={detail.album.id} connectionId={connectionId} accountId={connection?.account_id??''} onOpen={setArtistTarget} disabled={!active||!!error||!!artistTarget} className="text-base text-[color:var(--theme-fg-secondary,#ccc)]" /><p className="text-xs text-[color:var(--theme-fg-muted,#777)]">{detail.album.year ? `${detail.album.year} · ` : ''}{t('navidrome.tracks', { count: detail.songs.length })}{detailDuration ? ` · ${detailDuration}` : ''}</p><div className="flex flex-wrap gap-3 pt-2"><button type="button" className="inline-flex items-center gap-2 rounded-xl bg-[#E5A00D] px-6 py-2.5 text-xs font-bold text-black disabled:opacity-50" disabled={!available || !!error || playing || !detail.songs.length || detail.songs.length > 500} onClick={() => void play(0)}><Play size={16} fill="currentColor" />{t(playing ? 'navidrome.preparing' : 'navidrome.playAlbum')}</button><button type="button" className={control + ' inline-flex items-center gap-2'} disabled={!connection?.account_id || !detail.songs.length || detail.songs.length > 500} onClick={() => addToPlaylist(detail.songs)}><ListPlus size={16} />{t('playlists.addAlbum')}</button>{favoriteButton(detail.album)}<AlbumEditionsButton album={detail.album} source={kind} albumId={detail.album.id} disabled={!active || !!error || !!artistTarget} /></div></div></div>
                        {detail.songs.length > 500 && <p className="mb-4 text-sm">{t('navidrome.albumLimit')}</p>}
                        <div data-appliance-detail-tracks className="overflow-hidden rounded-xl border border-[color:var(--theme-border-soft,#222)]">
                            <div className="flex items-center gap-4 bg-[var(--theme-surface-panel,#181818)] px-4 py-2.5 text-[11px] font-bold uppercase tracking-wider text-[color:var(--theme-fg-muted,#666)]"><span className="w-8">#</span><span className="flex-1">{t('plex.tracks')}</span>{detail.songs.length > 0 && selection.toolbar}</div>
                            {detail.songs.map((song, index) => { const current = playbackStatus?.current_media?.kind === kind && playbackStatus.current_media.connection_id === connectionId && playbackStatus.current_media.song_id === song.id; return <div data-appliance-track-row={appliance ? "true" : undefined} data-current-track={appliance && current ? "true" : undefined} aria-current={appliance && current ? "true" : undefined} key={song.id} onContextMenu={event => { if (queueReady) queueActions.open(event, trackRequest(song)); }} className={`${selection.checked(index) ? "track-selected " : ""}flex min-w-0 items-center`}>{selection.checkbox(index)}<button type="button" disabled={!available || !!error || playing || detail.songs.length > 500} onClick={event => { if (!selection.click(event, index)) void play(index); }} className="group flex min-w-0 flex-1 items-center gap-4 border-t border-[color:var(--theme-border-soft,#222)] px-4 py-3 text-left hover:bg-[var(--theme-surface-hover,#1E1E1E)] disabled:opacity-50"><span className="w-8 text-xs text-[color:var(--theme-fg-muted,#666)]">{song.disc > 1 ? `${song.disc}.` : ''}{song.track || index + 1}</span><span className="min-w-0 flex-1"><span className="block truncate text-xs font-semibold group-hover:text-[color:var(--theme-fg-accent,#E5A00D)]">{song.title}</span><span className="block truncate text-[11px] text-[color:var(--theme-fg-muted,#777)]">{song.artist}</span></span><span className="text-xs text-[color:var(--theme-fg-muted,#888)]">{song.duration ? `${Math.floor(song.duration / 60)}:${Math.floor(song.duration % 60).toString().padStart(2, '0')}` : '—'}</span><Play size={15} /></button><button type="button" className="shrink-0 rounded-lg p-3 text-[color:var(--theme-fg-muted,#888)] hover:text-[color:var(--theme-fg-accent,#E5A00D)] disabled:opacity-40" disabled={!connection?.account_id} aria-label={t('playlists.addTrack')} title={t('playlists.addTrack')} onClick={() => addToPlaylist([song])}><ListPlus size={16} /></button>{queueReady && queueActions.trigger(trackRequest(song))}{!isWindowsPreview() && <button type="button" data-subsonic-file-info disabled={!!error} onClick={() => setFileInfoSong(song)} title={t('fileInfo.title')} aria-label={t('fileInfo.forTrack', { title: song.title })}
                                className="mr-2 shrink-0 rounded-md p-1.5 text-[color:var(--theme-fg-muted,#777777)] hover:bg-[var(--theme-surface-hover,#2A2A2A)] hover:text-[color:var(--theme-fg-accent,#E5A00D)] disabled:opacity-40"><Info size={14} aria-hidden="true" /></button>}</div>;})}
                        </div>
                    </>}
                </> : category && connectionId ? <NavidromeCategories connectionId={connectionId} category={category} place={place} search={category === 'artists' ? artistQuery : ''}
                    revision={categoryRevision} cache={categoryCache.current} scrollContainer={scrollContainer} onPlace={choosePlace} onCount={setCategoryCount} onBusy={setCategoryBusy} onAvailability={onCatalogAvailability}
                    onArtist={id => { if (connection?.account_id) setArtistTarget({ account_id: connection.account_id, id }); }} /> : <>
                    {failureNotice}
                    {embedded && <p className="mb-5 text-sm font-semibold tabular-nums text-[color:var(--theme-fg-secondary,#aaa)]">{countLabel}</p>}
                    {busy && !visibleAlbums.length && <SourceState kind="loading" message={t('navidrome.loading')} />}
                    {!busy && !visibleAlbums.length && !error && !catalogError && !favoriteError && (favoritesOnly ? favoritesReady : !feed.more) && <SourceState kind="empty" message={t(query ? 'navidrome.noResults' : favoritesOnly ? 'navidrome.emptyFavorites' : 'navidrome.empty')} />}
                    {!!visibleAlbums.length && <AlbumCatalog sourceLabel={t("sources.names.navidrome")} items={visibleAlbums} presentation={presentation} applianceGrid={isApplianceLibraryRoot}
                        getItemKey={album => album.id} scrollContainer={scrollContainer} resetKey={JSON.stringify([connectionId, connection?.account_id, query, sort, filterKey, favoritesOnly])} onReachEnd={!favoritesOnly && feed.more && !feed.error ? () => void feedRef.current?.loadMore() : undefined}
                        renderItem={album => albumCard(album, { onOpen: () => void open(album.id), onPlay: () => void play(0, album.id, true) },
                            presentation.layout === 'list' || presentation.layout === 'details' ? presentation.layout : 'grid',
                            <NavidromeArtistLink artist={album.artist} albumId={album.id} connectionId={connectionId} accountId={connection?.account_id??''} onOpen={setArtistTarget} disabled={!active||!!error||!!artistTarget} className={presentation.layout === 'list' || presentation.layout === 'details' ? "text-xs text-[color:var(--theme-fg-secondary,#aaa)]" : undefined} />)} />}
                    {catalogError && <SourceState kind={failureState(catalogError)} compact={visibleAlbums.length > 0} message={failureText(catalogError)}
                        action={{ label: t('sourceBrowser.retry'), onClick: () => void feedRef.current?.loadMore() }} />}
                    {!favoritesOnly && !error && feed.more && !catalogError && (visibleAlbums.length > 0 || !feed.loading) && <div ref={moreMarker} className="flex min-h-16 items-center justify-center py-5">
                        {feed.loading ? <p role="status" className="flex items-center gap-2 text-xs text-[color:var(--theme-fg-muted,#999)]"><LoaderCircle size={15} className="animate-spin" />{t('navidrome.loading')}</p> : <button type="button" className={control} onClick={() => void feedRef.current?.loadMore()}>{t('navidrome.loadMore')}</button>}
                    </div>}

                </>}
            </div>

        </>}
    </section>{fileInfoSong && connectionId && detail?.songs.includes(fileInfoSong) && <SubsonicFileInfoModal connectionId={connectionId} song={fileInfoSong} onClose={() => setFileInfoSong(null)} />}{playlistItems && <PlaylistPickerModal items={playlistItems} title={t('playlists.addTrack')} onClose={() => setPlaylistItems(null)} />}</>;
}
