export type NavidromeAuthMethod = 'password' | 'api_key';
export interface NavidromeExtension {
    name: string;
    versions: number[];
}
export interface NavidromeStatus {
    connection_id: string | null;
    account_id?: string | null;
    server: string | null;
    username: string | null;
    auth_method?: NavidromeAuthMethod | null;
    server_type?: string | null;
    server_version?: string | null;
    api_version?: string | null;
    open_subsonic?: boolean;
    extensions?: NavidromeExtension[];
}
export interface NavidromeAlbum {
    id: string;
    title: string;
    artist: string;
    year: number | null;
    cover_id: string | null;
    song_count: number | null;
}
export interface NavidromeSong {
    id: string;
    title: string;
    artist: string;
    album: string;
    duration: number | null;
    disc: number;
    track: number;
}
/** Declared by the server; null is what it did not say. */
export interface NavidromeSongFile {
    container: string | null; content_type: string | null; sample_rate: number | null; bit_depth: number | null;
    channels: number | null; bitrate_kbps: number | null; size: number | null; duration: number | null;
}
export interface NavidromeDetail {
    album: NavidromeAlbum;
    songs: NavidromeSong[];
    artist_id?: string | null;
}
export interface NavidromePlayerNavigation {
    connection_id: string; song_id: string; account_id: string; album_id: string; artist_id: string | null;
}
export interface NavidromePage {
    albums: NavidromeAlbum[];
    offset: number;
    more: boolean;
    total?: number | null;
}
/** Subsonic offers the first two; Jellyfin all of them. */
export type NavidromeSort = 'recent' | 'name' | 'artist' | 'year';

export interface NavidromeArtist {id:string;name:string;album_count:number|null}
/** Narrows the album list; the server decides the order inside it. */
export type NavidromeAlbumFilter = {genre:string}|{years:{from:number;to:number}};
export interface NavidromeGenre {name:string;album_count:number|null}
export interface NavidromeSearchSong extends NavidromeSong {album_id:string|null}
export interface NavidromeSearchResults {connection_id:string;account_id:string;artists:NavidromeArtist[];albums:NavidromeAlbum[];songs:NavidromeSearchSong[]}
export interface NavidromeArtistDetail {artist:NavidromeArtist;albums:NavidromeAlbum[]}
export interface NavidromeExplore {suggested:NavidromeAlbum[];added:NavidromeAlbum[]}
