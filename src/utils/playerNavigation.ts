import type { CurrentMedia } from "../types/audio";
import type { LocalAlbum, LocalAlbumDiscTracks } from "../types/local";
import type { PlayerPlexNavigation, PlexAlbum, SelectedArtist } from "../types/plex";
import type { NavidromePlayerNavigation } from "../types/navidrome";
import type { MainSection } from "./appBootstrap";
import { localArtistIdentity } from "./localArtistNavigation.ts";

export type PlayerNavigationTarget =
  | { kind: "local"; view: "album" | "artist"; albumId: string; artistName?: string;
      verified: { groups: LocalAlbumDiscTracks[]; catalog: readonly LocalAlbum[] } }
  | { kind: "plex"; view: "album" | "artist"; album: PlexAlbum; artist: SelectedArtist; returnToArtist?: boolean }
  | { kind: "navidrome"; view: "album" | "artist"; accountId: string; albumId: string; artistId: string | null }
  | { kind: "jellyfin"; view: "album" | "artist"; accountId: string; albumId: string; artistId: string | null };

export interface PlayerNavigationSession {
  target: PlayerNavigationTarget;
  returnSection: MainSection;
  revision: number;
}

export function visitPlayerTarget(
  previous: PlayerNavigationSession | null, target: PlayerNavigationTarget, section: MainSection,
): PlayerNavigationSession {
  return { target, returnSection: previous?.returnSection ?? section, revision: (previous?.revision ?? 0) + 1 };
}

export function currentMediaKey(media: CurrentMedia | null): string {
  if (!media) return "none";
  if (media.kind === "navidrome" || media.kind === "jellyfin") return JSON.stringify([media.kind, media.connection_id, media.song_id, media.queue_index]);
  if (media.kind === "radio") return JSON.stringify([media.kind, media.station_id, media.queue_index]);
  if (media.kind === "upnp") return JSON.stringify([media.kind, media.session_id, media.queue_index]);
  return JSON.stringify(media.kind === "local"
    ? [media.kind, media.uri, media.queue_index]
    : [media.kind, media.server_id, media.part_key, media.queue_index]);
}

export function localAlbumForMedia(media: CurrentMedia | null, albums: readonly LocalAlbum[]): LocalAlbum | null {
  if (media?.kind !== "local") return null;
  const parts = media.uri.split("/");
  if (parts.length < 2 || parts.some(part => !part || part === "." || part === "..")
    || /[\0\r\n]/.test(media.uri) || media.uri.includes("://")) return null;
  const directory = parts.slice(0, -1).join("/");
  // Exact disc directories also cover MPD virtual CUE tracks. Never use title/artist matching,
  // ancestor prefixes, or a CUE physical-folder fallback that could select a suppressed group.
  const candidates = albums.filter(album => (album.discs.length
    ? album.discs.map(disc => disc.folder_path)
    : [album.folder_path]).includes(directory));
  return candidates.length === 1 ? candidates[0] : null;
}

export function createPlayerAlbumLookup(
  target: Extract<PlayerNavigationTarget, { kind: "local" }> | undefined,
  catalog: () => readonly LocalAlbum[],
  load: (id: string) => Promise<LocalAlbumDiscTracks[]>,
): (id: string) => Promise<LocalAlbumDiscTracks[]> {
  let verified = target;
  return id => {
    if (verified && verified.verified.catalog !== catalog()) verified = undefined;
    // Also reusable across StrictMode effect replay, while this exact catalogue stays confirmed.
    if (verified?.albumId === id) return Promise.resolve(verified.verified.groups);
    return load(id);
  };
}

export class PlayerNavigationRequests {
  private generation = 0;
  private context = "";

  setContext(context: string): void {
    if (context === this.context) return;
    this.context = context;
    this.invalidate();
  }

  invalidate(): void { this.generation += 1; }

  async open(
    media: CurrentMedia | null,
    view: "album" | "artist",
    albums: readonly LocalAlbum[],
    lookup: (media: Extract<CurrentMedia, { kind: "plex" }>) => Promise<PlayerPlexNavigation>,
    publish: (target: PlayerNavigationTarget) => void,
    failed: () => void,
    displayedArtist?: string,
    lookupLocal?: (albumId: string) => Promise<LocalAlbumDiscTracks[]>,
    lookupNavidrome?: (media: Extract<CurrentMedia, { kind: "navidrome" | "jellyfin" }>) => Promise<NavidromePlayerNavigation>,
    lookupSqliteAlbum?: (locator: string) => Promise<string | null>,
  ): Promise<void> {
    const generation = ++this.generation;
    try {
      let target: PlayerNavigationTarget;
      if (media?.kind === "local") {
        // SQLite queue items deliberately expose an opaque, source-bound
        // locator instead of an MPD path. Resolve that exact identity through
        // the catalog; never parse it as a path or fall back to title matching.
        const sqliteLocator = media.uri.startsWith("sqlite-track://") || media.uri.startsWith("sqlite-cue://") ? media.uri : null;
        const sqliteAlbumId = sqliteLocator && lookupSqliteAlbum
          ? await lookupSqliteAlbum(sqliteLocator) : null;
        const album = sqliteLocator
          ? albums.find(candidate => candidate.id === sqliteAlbumId) ?? null
          : localAlbumForMedia(media, albums);
        if (!album || (view === "artist" && (!album.artist.trim() || !album.source_id
          || (displayedArtist !== undefined && localArtistIdentity(displayedArtist) !== localArtistIdentity(album.artist)
            && !album.artist_names?.some(name => localArtistIdentity(name) === localArtistIdentity(displayedArtist)))))) {
          throw new Error("unresolved");
        }
        if (!lookupLocal) throw new Error("unverified URI");
        const groups = await lookupLocal(album.id);
        if (!groups.length || (!sqliteLocator && !groups.some(group => group.tracks.some(track => track.item_type === "file" && track.path === media.uri)))) {
          throw new Error("URI absent from album");
        }
        const artistName = view === "artist" && displayedArtist
          ? album.artist_names?.find(name => localArtistIdentity(name) === localArtistIdentity(displayedArtist)) ?? album.artist
          : undefined;
        target = { kind: "local", view, albumId: album.id, ...(artistName ? { artistName } : {}), verified: { groups, catalog: albums } };
      } else if (media?.kind === "plex") {
        const result = await lookup(media);
        if (currentMediaKey(result.media) !== currentMediaKey(media)
          || !result.navigation?.album?.rating_key || !result.navigation.artist_rating_key
          || result.navigation.album.artist_rating_key !== result.navigation.artist_rating_key
          || !result.navigation.artist_name) throw new Error("unresolved identity");
        target = {
          kind: "plex", view, album: result.navigation.album,
          artist: { rating_key: result.navigation.artist_rating_key, name: result.navigation.artist_name },
        };
      } else if (media?.kind === "navidrome" || media?.kind === "jellyfin") {
        if (!lookupNavidrome) throw new Error("unresolved");
        const result = await lookupNavidrome(media);
        if (result.connection_id !== media.connection_id || result.song_id !== media.song_id
          || !/^[a-f0-9]{64}$/.test(result.account_id) || !result.album_id || (view === "artist" && !result.artist_id)) throw new Error("unresolved identity");
        target = { kind: media.kind, view, accountId: result.account_id, albumId: result.album_id, artistId: result.artist_id };
      } else { throw new Error("unresolved"); }
      if (generation === this.generation) publish(target);
    } catch {
      if (generation === this.generation) failed();
    }
  }
}
