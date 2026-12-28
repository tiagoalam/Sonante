// Answers for the pretend Tauri of the browser checks. Everything here is invented data.
(() => {
  const S = window.__SCENARIO__ || {};
  const mode = S.mode || 'appliance';
  const media = { kind: 'local', uri: 'Demo/01.flac', queue_index: 0 };
  const playback = Object.assign({ snapshot_consistent: true, state: 'play', elapsed: 74, duration: 251, audio_format: '96000:24:2', current_media: media,
    title: 'Faixa de demonstração', artist: 'Artista de Exemplo', album: 'Álbum de Exemplo', thumb: null, plex_image: null,
    options: { repeat: false, single: 'off', random: false }, volume: { value: 80, muted: false, writable: true, available: true, backend: 'mpd_software' }, is_updating: false }, S.playback || {});
  const config = Object.assign({ interface_mode: mode, first_run: false, alsa_device: 'default', audio_output_type: 'pipewire', local_folders: ['/demo/Music'],
    sources: { local: true, plex: false, jellyfin: false, subsonic: false }, online_artwork_enabled: false, plex_url: '', plex_token: '', playback_mode: 'http',
    local_mount_path: '', remote_share_path: '', dop_enabled: false, audio_buffer_size_kb: 16384, replay_gain: 'off', usage_mode: 'complete' }, S.config || {});
  const base = {
    get_config: () => config, get_app_version: () => '0.9.4', get_playback_status: () => playback,
    get_mpd_status_snapshot: () => ({ health: { state: 'available' }, playback, startup_playback: 'ready', startup_queue: 'ready' }),
    get_queue: () => [], get_audio_devices: () => [], get_favorites: () => [], list_playlists: () => [], get_autostart: () => ({ enabled: false, supported: true }),
    get_update_check_settings: () => ({ enabled: false }), check_for_updates: () => null, get_scrobbling: () => ({}), get_remote_power: () => ({}),
    get_remote_control: () => ({ enabled: false }), get_upnp_receiver: () => ({ enabled: false }), is_null_output_test_mode: () => false,
    network_folders_missing: () => false, navidrome_status: () => ({ configured: false, connected: false }), set_keep_screen_on: () => null, restored_preferences: () => null, set_lyrics_online_preference: () => null, get_config_save_operation: () => null, set_window_title: () => null, publish_appliance_screen: () => null, publish_remote_interface: () => null, local_folder_problems: () => [], get_local_watch_needs_check: () => false,
  };
  let next = 1; const calls = window.__CALLS__ = [];
  const callbacks = {};
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main', windowLabel: 'main' } },
    transformCallback: (cb) => { const id = next++; callbacks[id] = cb; return id; },
    unregisterCallback: () => {}, convertFileSrc: (p) => p,
    invoke: async (cmd, args) => {
      calls.push([cmd, args]);
      if (cmd.startsWith('plugin:')) return cmd.endsWith('|listen') ? next++ : cmd.includes('is_') ? false : null;
      const extra = S.commands || {};
      if (cmd in extra) return structuredClone(extra[cmd]);
      if (cmd in base) return structuredClone(base[cmd](args));
      console.warn('unmocked', cmd);
      throw 'UNMOCKED ' + cmd;
    },
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} };
  localStorage.setItem('i18nextLng', S.lang || 'pt-BR');
})();
