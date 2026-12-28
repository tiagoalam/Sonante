const names = ['Baile de Exemplo', 'Canções da Varanda', 'Domingo Azul', 'Estação Norte', 'Frevo de Papel', 'Ilha do Sossego', 'Jardim de Metal', 'Manhã Lenta', 'Noite de Vidro', 'Rua do Porto'];
export const day = 86_400_000;
export const albums = names.map((title, i) => ({ id: `sqlite:1:${i}`, title, artist: `Artista ${i % 4 + 1}`, year: String(1992 + i), folder_path: `sqlite-folder://1/${i}`,
  source_id: 'sqlite-1', source_label: 'Música', track_count: 2, discs: [{ number: 1, title: null, folder_path: `sqlite-folder://1/${i}`, track_count: 2 }],
  genres: ['Samba'], composers: ['Compositora Exemplo'], playback_available: true }));
const credit = { labels: ['Selo Exemplo'], original_year: 1968, conductors: ['Regente Fictício'], performers: [['Ana Exemplo', 'piano']], producers: ['Produtora Imaginária'], lyricists: ['Letrista Inventado'], arrangers: [] };
const tracks = [1, 2].map(n => ({ item_type: 'file', name: `${n}.flac`, title: `Faixa ${n}`, path: `sqlite-track://1/${n}`, duration: 200, artist: 'Artista 1', album: names[0] }));

export function scenario(mode = 'desktop') {
  const now = Date.now();
  return {
    mode,
    config: { sources: { local: true, plex: false, jellyfin: false, navidrome: false } },
    playback: { current_media: { kind: 'local', uri: 'sqlite-track://1/1', queue_index: 0 } },
    commands: {
      sqlite_library_sources: [{ id: 1, path: '/demo/Music', display_name: 'Música', generation: 1, last_checked_ns: 1, track_count: 20 }],
      sqlite_library_local_albums: albums,
      sqlite_library_local_album_tracks: [{ disc: albums[0].discs[0], tracks }],
      sqlite_library_album_for_track: albums[0].id,
      sqlite_library_search_tracks: { tracks, limited: false },
      record_credits: { reading: false, done: 0, total: 0, albums: Object.fromEntries(albums.slice(0, 3).map(album => [album.id, credit])) },
      forgotten_history: { enabled: true, since: now - 400 * day, albums: { [albums[1].id]: now - 200 * day, [albums[2].id]: now - 120 * day, [albums[3].id]: now - 3 * day } },
      listening_history: { version: 1, enabled: true, entries: [] }, listening_recent_events: [], add_to_queue: null, play_tracks: null,
    },
  };
}

/** The four sources at once, each with the Explore page that has play buttons over covers. */
export function fourSources(mode = 'desktop') {
  const value = scenario(mode);
  const names = ['Baile de Exemplo', 'Canções da Varanda', 'Domingo Azul', 'Estação Norte'];
  value.config = { sources: { local: true, plex: true, jellyfin: true, navidrome: true }, plex_token: 'demo', plex_url: 'http://plex.invalid', plex_server_id: 'server' };
  const plexAlbums = names.map((title, i) => ({ rating_key: `p${i}`, title, artist: `Artista ${i + 1}`, year: 1992 + i }));
  const hubs = [{ id: 'recent', title: 'Adicionados', partial: false, library_id: '1', items: plexAlbums.map(album => (
    { server_id: 'server', library_id: '1', kind: 'album', rating_key: album.rating_key, title: album.title, subtitle: album.artist, thumb: null, album })) }];
  const remoteAlbums = names.map((title, i) => ({ id: `r${i}`, title, artist: `Artista ${i + 1}`, year: 1992 + i, cover_id: null, song_count: 2 }));
  Object.assign(value.commands, {
    get_plex_libraries: [{ key: '1', title: 'Música' }],
    get_plex_discover: { server_id: 'server', library_id: '1', language: 'pt-BR', hubs, partial: false },
    get_plex_discover_recent: { server_id: 'server', library_id: '1', language: 'pt-BR', items: [], partial: false, dates_missing: false },
    get_plex_album_tracks: [],
  });
  for (const kind of ['navidrome', 'jellyfin']) Object.assign(value.commands, {
    [`${kind}_configuration`]: true,
    [`${kind}_status`]: { connection_id: `${kind}-1`, account_id: `${kind}-account`, server: 'http://server.invalid', username: 'demo' },
    [`${kind}_explore`]: { suggested: remoteAlbums, added: [] },
    [`${kind}_favorites`]: [],
    [`${kind}_album`]: { album: remoteAlbums[0], songs: [] },
  });
  return value;
}
