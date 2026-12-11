import {
  createContext,
  useContext,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type FormEvent,
  type KeyboardEvent,
  type MutableRefObject,
  type PointerEvent,
  type ReactNode,
} from "react";
import {
  AudioLines,
  Check,
  ChevronLeft,
  ChevronRight,
  Grid2X2,
  Image,
  Info,
  Languages,
  LoaderCircle,
  Compass,
  Disc3,
  Heart,
  GripVertical,
  Ellipsis,
  House,
  Library,
  ListMusic,
  Maximize2,
  Pause,
  Play,
  Radio,
  RefreshCw,
  Repeat,
  Repeat1,
  Shuffle,
  Search,
  Server,
  Settings2,
  SkipBack,
  SkipForward,
  Volume2,
} from "lucide-react";
import { VirtuosoGrid } from "react-virtuoso";
import sonanteIcon from "../../icons/icon.png?inline";
import {
  RemoteApiClient,
  RemoteApiError,
  type LibrarySource,
  type LibraryPage,
  type QueueTrack,
  type LibraryAlbum,
  type LibraryArtistReference,
  type LibraryFolder,
  type FavoriteTrack,
  type CurrentTrackFavorite,
  type RecentListening,
  type PlaylistEdit,
  type TrackSelection,
  type LibraryTrack,
  type RadioFilters,
  type RadioStation,
  type RemoteAudioInfo,
  type RemoteCapabilities,
  type RemotePlaylist,
  type RemotePlaylistDetail,
  type RemoteCommand,
  type RemoteErrorCode,
  type RemoteSnapshot,
} from "./remoteApi.ts";
import {
  collectionSources,
  primarySourceChoices,
  searchSources,
  type SearchGroups,
  CurrentArtworkLoader,
  LibraryArtworkPool,
  QueueArtworkLoader,
  RemoteQueueController,
  StatePoller,
  resolveRemoteBackAction,
  type QueueViewState,
} from "./remoteAsync.ts";
import { albumCardOpenHandler, artistNavigationDetail, beginAlbumNavigation, libraryDetailSurface, returnFromAlbum, type RemoteView } from "./remoteNavigation.ts";
import {
  formatAudioFormat,
  formatNowPlayingArtist,
  formatTime,
  makePlaybackCommand,
  makeQueuePlayCommand,
  makeSeekCommand,
  makeVolumeCommand,
  playbackEnabled,
  queuePresentation,
  remoteConnectionFailureState,
  requestId,
  startSacdPlaybackFeedback,
  transitionSacdPlaybackFeedback,
  type SacdPlaybackFeedback,
  volumeEnabled,
} from "./remoteModel.ts";
import "./styles.css";

const copy = {
  en: {
    product: "Sonante",
    remote: "REMOTE",
    beta: "LOCAL NETWORK",
    language: "Language",
    disconnect: "Disconnect",
    connectionActive: "Connected",
    connectionPending: "Connecting",
    connectionReconnecting: "Reconnecting",
    pairEyebrow: "YOUR MUSIC, CLOSE AT HAND",
    connectionDisconnected: "Disconnected · showing the last received state",
    retryConnection: "Tap to retry the connection",
    pairTitle: "Connect to Sonante",
    pairHelp: "On your computer, open Preferences → Network & Services → Remote control and generate a pairing code.",
    code: "6-digit pairing code",
    device: "Name this device",
    connect: "Pair and connect",
    pairNote: "Audio stays on Sonante Desktop. Keep both devices on the same trusted local network.",
    now: "Now playing",
    queue: "Queue",
    collection: "Collection",
    search: "Search albums, artists, or tracks",
    artists: "Artists",
    albums: "Albums",
    folders: "Folders",
    years: "Years",
    sortBy: "Sort by",
    sortTitle: "Album title",
    sortArtist: "Artist",
    sortYear: "Year",
    unknownYear: "Unknown year",
    matches: "Tracks",
    noAlbums: "No albums are available in this source.",
    noSearch: "No matches. Try another title, artist, or track.",
    limitedResults: "Showing a limited set of results. Refine your search for more matches.",
    openAlbum: "Open album",
    playAlbum: "Play album",
    goToArtist: "Go to artist",
    playTrack: "Play track",
    selectSource: "Music source",
    allLibraries: "All libraries",
    browseAlbums: "Albums",
    favorites: "Favorites",
    explore: "Explore",
    playlists: "Playlists",
    radio: "Radio",
    audio: "Audio",
    sources: "Sources",
    settings: "Settings",
    homeTitle: "Your listening room",
    homeSubtitle: "Control Sonante from anywhere on your local network.",
    serverName: "Connected equipment",
    connectionLabel: "Connection",
    outputSummary: "Output summary",
    openHome: "Home",
    searchNav: "Search",
    noTrackSummary: "Nothing is playing right now.",
    openSection: "Open section",
    noFavoritesAll: "No saved albums are available from the configured sources.",
    removeFavorite: "Remove favorite",
    addFavorite: "Add favorite",
    noPlaylists: "No playlists are available.",
    playlistCount: "playable tracks",
    playPlaylist: "Play playlist",
    unavailableTracks: "Some tracks are unavailable from their source.",
    noPlaylistTracks: "This playlist has no tracks.",
    back: "Back",
    noRadioStations: "No stations match these filters.",
    stationSearch: "Find stations",
    stationName: "Station name",
    country: "Country code",
    genre: "Genre",
    anyCountry: "Any country",
    anyGenre: "Any genre",
    searchStations: "Search stations",
    radioFavorites: "Favorite stations",
    playStation: "Play station on Sonante Desktop",
    addStationFavorite: "Save station",
    removeStationFavorite: "Remove station favorite",
    moreStations: "Load more stations",
    audioTitle: "Audio information",
    outputTransport: "Confirmed output transport",
    inputFormat: "Input format",
    musicSource: "Music source",
    playbackEngine: "Playback engine",
    mpdFormat: "Format reported by MPD",
    routeState: "Output route state",
    accessMode: "Access mode",
    destination: "Destination",
    processing: "Processing",
    dspState: "CamillaDSP state",
    dspProfile: "DSP profile",
    playbackModes: "Playback modes",
    repeat: "Repeat",
    shuffle: "Shuffle",
    signalPathInfo: "The full Signal Path is not available through the remote interface yet.",
    signalPath: "Signal Path",
    audioUnknown: "Not available or not confirmed",
    refreshInfo: "Refresh information",
    sourceCapabilities: "Available functions",
    sourceUnavailable: "No music source is currently available.",
    sourceBrowseHint: "Choose a source to browse. Playback starts from the albums or tracks you select.",
    settingsTitle: "Remote settings",
    appearance: "Interface",
    playbackSettings: "Playback & audio",
    deviceSettings: "Server",
    layoutCollection: "Collection layout",
    standardCollection: "Standard",
    compactCollection: "Compact",
    connectionDetails: "Connection details",
    aboutSonante: "About Sonante",
    security: "Connection security",
    essentialAudio: "Essential audio information",
    securitySettings: "Security",
    about: "About Sonante",
    localPreference: "This preference is stored only in this browser or app.",
    sessionState: "Session state",
    sessionExpiry: "Session expiration is not provided by the current protocol.",
    serverAddress: "Server origin",
    protocolVersion: "Remote protocol",
    desktopVersion: "Desktop version",
    settingsHttp: "Remote uses HTTP, which is not encrypted. Use it only on a trusted local network.",
    currentMode: "Current mode",
    actionUnavailable: "The action could not be confirmed. Refresh and try again.",
    favoriteUpdated: "Favorite updated",
    modeOn: "On",
    modeOff: "Off",
    singleMode: "Single track",
    singleOnce: "Single once",
    manualStation: "Manual station",
    radioDirectory: "Radio directory",
    pcm: "PCM",
    nativeDsd: "Native DSD",
    verified: "verified",
    suggested: "Suggested for you",
    recentlyAdded: "Recently added",
    recentlyListened: "Recently played",
    noFavorites: "No Subsonic favorites are saved.",
    artistFilter: "Artist",
    genreFilter: "Genre",
    allArtists: "All artists",
    allGenres: "All genres",
    loadMoreAlbums: "Load more albums",
    libraryUnavailable: "The collection is unavailable right now.",
    albumUnavailable: "This album changed or is unavailable. Refresh the collection.",
    retry: "Try again",
    cover: "Artwork",
    poster: "Poster",
    layout: "Player layout",
    fullscreen: "Fullscreen",
    exitFullscreen: "Exit fullscreen",
    connected: "Connected to Sonante",
    connecting: "Connecting to Sonante…",
    offline: "Connection interrupted. Reconnecting…",
    unavailable: "The player is busy or unavailable. Controls will return when it is ready.",
    emptyTitle: "Your next song",
    preparingSacd: "Preparing SACD…",
    sacdPreparationFailed: "Could not prepare SACD playback.",
    sacdPreparationCancelled: "SACD preparation was cancelled.",
    emptyArtist: "Choose a track in the queue or on Sonante Desktop.",
    source: "SOURCE",
    audioFormat: "AUDIO FORMAT",
    position: "Playback position",
    elapsed: "Elapsed time",
    duration: "Duration",
    play: "Play",
    pause: "Pause",
    previous: "Previous track",
    next: "Next track",
    volume: "Volume",
    muted: "Muted",
    volumeUnavailable: "Volume is controlled by the selected output.",
    queueTitle: "Playback queue",
    refresh: "Refresh queue",
    loadMore: "Load more tracks",
    tracks: "tracks",
    track: "track",
    emptyQueue: "The queue is empty.",
    queueUnavailable: "The queue could not be loaded.",
    loading: "Loading…",
    noArtwork: "Album artwork",
    pairAgain: "Pair again using a code generated on Sonante Desktop.",
    footer: "The phone is a controller. Audio continues to play on Sonante Desktop.",
    httpWarning: "Use Sonante Remote on a trusted local network. HTTP communication is not encrypted.",
    errorUnauthorized: "This access expired or was revoked. Generate a new pairing code on Sonante Desktop.",
    errorInvalid: "Check the pairing code and try again.",
    errorPairingClosed: "Generate a new pairing code in Sonante preferences.",
    errorPairingFailed: "The code did not match. Check the code shown on Sonante Desktop.",
    errorDeviceLimit: "The device limit was reached. Review paired devices in Sonante preferences.",
    errorBusy: "Sonante is busy. Wait a moment and try again.",
    errorChanged: "The track or queue changed. Refresh the queue and try again.",
    errorDesktopRequired: "Confirm the output and volume policy on Sonante Desktop before continuing.",
    errorOrigin: "Open the remote using the IP address shown in Sonante preferences.",
    errorArtwork: "Artwork is unavailable for this track.",
    errorUnavailable: "The request could not be completed. Check the connection and try again.",
    volumeValue: "Volume level",
    currentTrack: "Current track",
    library: "Library",
    player: "Player",
    searchMusic: "Search music",
    localSource: "Local",
    genres: "Genres",
    disc: "Disc",
    albumDetail: "Album",
    noCatalogItems: "Nothing to show in this source.",
    searchSourceUnavailable: "These sources couldn't be searched:",
    changeServer: "Change server",
    moreActions: "More actions",
    moveUp: "Move up",
    moveDown: "Move down",
    dragToReorder: "Drag to reorder",
    removeTrack: "Remove track",
    playNext: "Play next",
    addToQueue: "Add to queue",
    addToPlaylist: "Add to playlist",
    noFavoriteTracks: "No favorite tracks in Subsonic.",
    createPlaylist: "New playlist",
    renamePlaylist: "Rename playlist",
    deletePlaylist: "Delete playlist",
    deletePlaylistQuestion: "Permanently delete this playlist?",
    playlistName: "Playlist name",
    playlistOwner: "Sonante · Local playlist",
    save: "Save",
    cancel: "Cancel",
    confirmedOutput: "Confirmed output",
    systemDefault: "System default",
    outputDevice: "Selected output device",
    sharedAccess: "Shared",
    exclusiveAccess: "Exclusive",
  },
  "pt-BR": {
    product: "Sonante",
    remote: "REMOTE",
    beta: "REDE LOCAL",
    language: "Idioma",
    disconnect: "Desconectar",
    connectionActive: "Conectado",
    connectionPending: "Conectando",
    connectionReconnecting: "Reconectando",
    pairEyebrow: "SUA MÚSICA, POR PERTO",
    connectionDisconnected: "Desconectado · exibindo o último estado recebido",
    retryConnection: "Toque para tentar a conexão novamente",
    pairTitle: "Conecte-se ao Sonante",
    pairHelp: "No computador, abra Preferências → Rede e serviços → Controle remoto e gere um código de pareamento.",
    code: "Código de pareamento de 6 dígitos",
    device: "Nome deste dispositivo",
    connect: "Parear e conectar",
    pairNote: "O áudio continua no Sonante Desktop. Mantenha os dois dispositivos na mesma rede local confiável.",
    now: "Tocando agora",
    queue: "Fila",
    collection: "Coleção",
    search: "Pesquisar álbuns, artistas ou faixas",
    artists: "Artistas",
    albums: "Álbuns",
    folders: "Pastas",
    years: "Anos",
    sortBy: "Ordenar por",
    sortTitle: "Título do álbum",
    sortArtist: "Artista",
    sortYear: "Ano",
    unknownYear: "Ano desconhecido",
    matches: "Faixas",
    noAlbums: "Não há álbuns disponíveis nesta fonte.",
    noSearch: "Nenhum resultado. Tente outro título, artista ou faixa.",
    limitedResults: "Exibindo uma seleção limitada. Refine a pesquisa para encontrar mais resultados.",
    openAlbum: "Abrir álbum",
    playAlbum: "Tocar álbum",
    goToArtist: "Ir para artista",
    playTrack: "Tocar faixa",
    selectSource: "Fonte musical",
    allLibraries: "Todas as bibliotecas",
    browseAlbums: "Álbuns",
    favorites: "Favoritos",
    explore: "Explorar",
    playlists: "Playlists",
    radio: "Rádio",
    audio: "Áudio",
    sources: "Fontes",
    settings: "Configurações",
    homeTitle: "Sua sala de música",
    homeSubtitle: "Controle o Sonante pela sua rede local.",
    serverName: "Equipamento conectado",
    connectionLabel: "Conexão",
    outputSummary: "Resumo da saída",
    openHome: "Início",
    searchNav: "Pesquisa",
    noTrackSummary: "Nada está tocando agora.",
    openSection: "Abrir seção",
    noFavoritesAll: "Nenhum álbum favorito está disponível nas fontes configuradas.",
    removeFavorite: "Remover favorito",
    addFavorite: "Adicionar favorito",
    noPlaylists: "Nenhuma playlist disponível.",
    playlistCount: "faixas reproduzíveis",
    playPlaylist: "Tocar playlist",
    unavailableTracks: "Algumas faixas estão indisponíveis na fonte de origem.",
    noPlaylistTracks: "Esta playlist não tem faixas.",
    back: "Voltar",
    noRadioStations: "Nenhuma estação corresponde aos filtros.",
    stationSearch: "Encontrar estações",
    stationName: "Nome da estação",
    country: "Código do país",
    genre: "Gênero",
    anyCountry: "Qualquer país",
    anyGenre: "Qualquer gênero",
    searchStations: "Pesquisar estações",
    radioFavorites: "Estações favoritas",
    playStation: "Tocar estação no Sonante Desktop",
    addStationFavorite: "Salvar estação",
    removeStationFavorite: "Remover estação favorita",
    moreStations: "Carregar mais estações",
    audioTitle: "Informações de áudio",
    outputTransport: "Transporte de saída confirmado",
    inputFormat: "Formato de entrada",
    musicSource: "Fonte musical",
    playbackEngine: "Motor de reprodução",
    mpdFormat: "Formato reportado pelo MPD",
    routeState: "Estado da rota de saída",
    accessMode: "Modo de acesso",
    destination: "Destino",
    processing: "Processamento",
    dspState: "Estado do CamillaDSP",
    dspProfile: "Perfil do DSP",
    playbackModes: "Modos de reprodução",
    repeat: "Repetição",
    shuffle: "Aleatório",
    signalPathInfo: "O Signal Path completo ainda não está disponível na interface remota.",
    signalPath: "Signal Path",
    audioUnknown: "Indisponível ou não confirmado",
    refreshInfo: "Atualizar informações",
    sourceCapabilities: "Funções disponíveis",
    sourceUnavailable: "Nenhuma fonte musical está disponível no momento.",
    sourceBrowseHint: "Escolha uma fonte para navegar. A reprodução começa pelo álbum ou faixa selecionado.",
    settingsTitle: "Configurações do Remote",
    appearance: "Interface",
    playbackSettings: "Reprodução e áudio",
    deviceSettings: "Servidor",
    layoutCollection: "Layout da coleção",
    standardCollection: "Padrão",
    compactCollection: "Compacto",
    connectionDetails: "Detalhes da conexão",
    aboutSonante: "Sobre o Sonante",
    security: "Segurança da conexão",
    essentialAudio: "Informações essenciais de áudio",
    securitySettings: "Segurança",
    about: "Sobre o Sonante",
    localPreference: "Esta preferência fica somente neste navegador ou aplicativo.",
    sessionState: "Estado da sessão",
    sessionExpiry: "O protocolo atual não informa a expiração da sessão.",
    serverAddress: "Origem do servidor",
    protocolVersion: "Protocolo remoto",
    desktopVersion: "Versão do Desktop",
    settingsHttp: "O Remote usa HTTP, que não é criptografado. Use somente em uma rede local confiável.",
    currentMode: "Modo atual",
    actionUnavailable: "Não foi possível confirmar a ação. Atualize e tente novamente.",
    favoriteUpdated: "Favorito atualizado",
    modeOn: "Ligado",
    modeOff: "Desligado",
    singleMode: "Faixa única",
    singleOnce: "Uma faixa",
    manualStation: "Estação manual",
    radioDirectory: "Diretório de rádio",
    pcm: "PCM",
    nativeDsd: "DSD nativo",
    verified: "verificado",
    suggested: "Sugestões para você",
    recentlyAdded: "Adicionados recentemente",
    recentlyListened: "Ouvidos recentemente",
    noFavorites: "Nenhum favorito do Subsonic foi salvo.",
    artistFilter: "Artista",
    genreFilter: "Gênero",
    allArtists: "Todos os artistas",
    allGenres: "Todos os gêneros",
    loadMoreAlbums: "Carregar mais álbuns",
    libraryUnavailable: "A coleção está indisponível no momento.",
    albumUnavailable: "Este álbum mudou ou está indisponível. Atualize a coleção.",
    retry: "Tentar novamente",
    cover: "Capa",
    poster: "Pôster",
    layout: "Layout do player",
    fullscreen: "Tela cheia",
    exitFullscreen: "Sair da tela cheia",
    connected: "Conectado ao Sonante",
    connecting: "Conectando ao Sonante…",
    offline: "Conexão interrompida. Reconectando…",
    unavailable: "O player está ocupado ou indisponível. Os controles voltarão quando estiver pronto.",
    emptyTitle: "Sua próxima música",
    preparingSacd: "Preparando SACD…",
    sacdPreparationFailed: "Não foi possível preparar a reprodução do SACD.",
    sacdPreparationCancelled: "A preparação do SACD foi cancelada.",
    emptyArtist: "Escolha uma faixa na fila ou no Sonante Desktop.",
    source: "FONTE",
    audioFormat: "FORMATO DE ÁUDIO",
    position: "Posição da reprodução",
    elapsed: "Tempo decorrido",
    duration: "Duração",
    play: "Tocar",
    pause: "Pausar",
    previous: "Faixa anterior",
    next: "Próxima faixa",
    volume: "Volume",
    muted: "Mudo",
    volumeUnavailable: "O volume é controlado pela saída selecionada.",
    queueTitle: "Fila de reprodução",
    refresh: "Atualizar fila",
    loadMore: "Carregar mais faixas",
    tracks: "faixas",
    track: "faixa",
    emptyQueue: "A fila está vazia.",
    queueUnavailable: "Não foi possível carregar a fila.",
    loading: "Carregando…",
    noArtwork: "Capa do álbum",
    pairAgain: "Conecte-se novamente usando um código gerado no Sonante Desktop.",
    footer: "O celular funciona como controle. O áudio continua no Sonante Desktop.",
    httpWarning: "Utilize o Sonante Remote em uma rede local confiável. A comunicação HTTP não é criptografada.",
    errorUnauthorized: "Este acesso expirou ou foi revogado. Gere outro código no Sonante Desktop.",
    errorInvalid: "Confira o código de pareamento e tente novamente.",
    errorPairingClosed: "Gere um novo código de pareamento nas preferências do Sonante.",
    errorPairingFailed: "O código não confere. Confira o código exibido no Sonante Desktop.",
    errorDeviceLimit: "O limite de dispositivos foi atingido. Revise os dispositivos pareados nas preferências do Sonante.",
    errorBusy: "O Sonante está ocupado. Aguarde um instante e tente novamente.",
    errorChanged: "A faixa ou a fila mudou. Atualize a fila e tente novamente.",
    errorDesktopRequired: "Confirme a saída e a política de volume no Sonante Desktop antes de continuar.",
    errorOrigin: "Acesse o controle remoto pelo IP exibido nas preferências do Sonante.",
    errorArtwork: "A capa desta faixa está indisponível.",
    errorUnavailable: "Não foi possível concluir. Confira a conexão e tente novamente.",
    volumeValue: "Nível do volume",
    currentTrack: "Faixa atual",
    library: "Biblioteca",
    player: "Player",
    searchMusic: "Buscar música",
    localSource: "Local",
    genres: "Gêneros",
    disc: "Disco",
    albumDetail: "Álbum",
    noCatalogItems: "Não há itens nesta fonte.",
    searchSourceUnavailable: "Não foi possível pesquisar nestas fontes:",
    changeServer: "Trocar servidor",
    moreActions: "Mais ações",
    moveUp: "Mover para cima",
    moveDown: "Mover para baixo",
    dragToReorder: "Arraste para reordenar",
    removeTrack: "Remover faixa",
    playNext: "Reproduzir a seguir",
    addToQueue: "Adicionar à fila",
    addToPlaylist: "Adicionar à playlist",
    noFavoriteTracks: "Nenhuma faixa favorita no Subsonic.",
    createPlaylist: "Nova playlist",
    renamePlaylist: "Renomear playlist",
    deletePlaylist: "Excluir playlist",
    deletePlaylistQuestion: "Excluir esta playlist definitivamente?",
    playlistName: "Nome da playlist",
    playlistOwner: "Sonante · Playlist local",
    save: "Salvar",
    cancel: "Cancelar",
    confirmedOutput: "Saída confirmada",
    systemDefault: "Padrão do sistema",
    outputDevice: "Dispositivo de saída selecionado",
    sharedAccess: "Compartilhado",
    exclusiveAccess: "Exclusivo",
  },
} as const;

type Locale = keyof typeof copy;
type TextKey = keyof (typeof copy)["en"];
type View = RemoteView;
type Connection = "connecting" | "connected" | "reconnecting" | "disconnected";

const SacdPreparationContext = createContext<SacdPlaybackFeedback | null>(null);

const ERROR_KEYS: Partial<Record<RemoteErrorCode, TextKey>> = {
  unauthorized: "errorUnauthorized",
  invalid: "errorInvalid",
  origin: "errorOrigin",
  pairing_closed: "errorPairingClosed",
  pairing_failed: "errorPairingFailed",
  device_limit: "errorDeviceLimit",
  busy: "errorBusy",
  changed: "errorChanged",
  desktop_required: "errorDesktopRequired",
  unavailable: "errorUnavailable",
  artwork_missing: "errorArtwork",
};

const TOKEN = /^[a-f0-9]{64}$/u;

function storageGet(key: string): string | null {
  try {
    return globalThis.localStorage.getItem(key);
  } catch {
    return null;
  }
}

function storageSet(key: string, value: string | null): void {
  try {
    if (value === null) globalThis.localStorage.removeItem(key);
    else globalThis.localStorage.setItem(key, value);
  } catch {
    // The remote remains usable for this page session if storage is unavailable.
  }
}

function connectionDiagnostic(event: string, values: Record<string, string | number> = {}): void {
  try {
    if (globalThis.localStorage?.getItem("sonante.remote.connectionDiagnostics") !== "1") return;
    console.debug("[RemoteConnection]", { event, ...values });
  } catch { /* diagnostics stay unavailable in restricted storage contexts */ }
}

function preferredLocale(): Locale {
  const saved = storageGet("sonante.remote.language");
  if (saved === "en" || saved === "pt-BR") return saved;
  return (globalThis.navigator?.language || "").toLowerCase().startsWith("pt") ? "pt-BR" : "en";
}

function suggestedDeviceName(agent: string, locale: Locale): string {
  const browser = /Edg(?:e|A|iOS)?\//u.test(agent)
    ? "Edge"
    : /(?:OPR|OPiOS)\//u.test(agent)
      ? "Opera"
      : /(?:Firefox|FxiOS)\//u.test(agent)
        ? "Firefox"
        : /(?:Chrome|CriOS)\//u.test(agent)
          ? "Chrome"
          : /Safari\//u.test(agent)
            ? "Safari"
            : locale === "pt-BR"
              ? "Navegador"
              : "Browser";
  const platform = /Android/u.test(agent)
    ? "Android"
    : /iPad/u.test(agent) || /Macintosh.*Mobile/u.test(agent)
      ? "iPad"
      : /iPhone|iPod/u.test(agent)
        ? "iPhone"
        : /Windows/u.test(agent)
          ? "Windows"
          : /Macintosh|Mac OS X/u.test(agent)
            ? "macOS"
            : /Linux/u.test(agent)
              ? "Linux"
              : locale === "pt-BR"
                ? "dispositivo"
                : "device";
  return browser + (locale === "pt-BR" ? " no " : " on ") + platform;
}

function errorCode(error: unknown): RemoteErrorCode {
  if (error instanceof RemoteApiError) return error.code;
  return "unavailable";
}

function errorText(locale: Locale, code: RemoteErrorCode | null): string | null {
  if (!code || code === "cancelled" || code === "artwork_missing") return null;
  return copy[locale][ERROR_KEYS[code] || "errorUnavailable"];
}

function QueueArtwork({
  artwork,
  url,
  loader,
  alt,
}: {
  artwork: string | null | undefined;
  url: string | undefined;
  loader: QueueArtworkLoader;
  alt: string;
}) {
  const slot = useRef<HTMLSpanElement>(null);

  useEffect(() => {
    const node = slot.current;
    if (!node || !artwork) return;
    if (typeof IntersectionObserver === "undefined") {
      loader.request(artwork);
      return;
    }
    const observer = new IntersectionObserver(
      (entries) => {
        if (!entries.some((entry) => entry.isIntersecting)) return;
        loader.request(artwork);
        observer.disconnect();
      },
      { rootMargin: "280px" },
    );
    observer.observe(node);
    return () => observer.disconnect();
  }, [artwork, loader]);

  return (
    <span className="queue-art" ref={slot} aria-hidden={!artwork}>
      {url ? (
        <img src={url} alt={alt} loading="lazy" onError={() => artwork && loader.failed(artwork)} />
      ) : (
        <Disc3 size={21} strokeWidth={1.5} aria-hidden="true" />
      )}
    </span>
  );
}

function SeekSlider({
  snapshot,
  disabled,
  label,
  onCommit,
}: {
  snapshot: RemoteSnapshot | null;
  disabled: boolean;
  label: string;
  onCommit: (media: string, seconds: number) => void;
}) {
  const [preview, setPreview] = useState<number | null>(null);
  const activeMedia = useRef<string | null>(null);
  const current = Math.min(snapshot?.duration || 0, snapshot?.elapsed || 0);

  const begin = useCallback(() => {
    if (!snapshot) return;
    activeMedia.current = snapshot.media;
  }, [snapshot]);

  const finish = useCallback(
    (value: number) => {
      const media = activeMedia.current;
      activeMedia.current = null;
      setPreview(null);
      if (media) onCommit(media, value);
    },
    [onCommit],
  );

  const cancel = useCallback(() => {
    activeMedia.current = null;
    setPreview(null);
  }, []);

  const onKeyDown = useCallback(
    (event: KeyboardEvent<HTMLInputElement>) => {
      if (["ArrowLeft", "ArrowRight", "Home", "End", "PageUp", "PageDown"].includes(event.key)) {
        begin();
      }
    },
    [begin],
  );

  const onPointerDown = useCallback(
    (_event: PointerEvent<HTMLInputElement>) => begin(),
    [begin],
  );

  return (
    <div className="timeline">
      <label className="sr-only" htmlFor="remote-seek">
        {label}
      </label>
      <input
        id="remote-seek"
        type="range"
        min="0"
        max={Math.max(snapshot?.duration || 0, 1)}
        step="1"
        value={preview ?? current}
        disabled={disabled || !snapshot?.duration}
        onPointerDown={onPointerDown}
        onKeyDown={onKeyDown}
        onChange={(event) => {
          if (activeMedia.current === null) begin();
          setPreview(Number(event.currentTarget.value));
        }}
        onPointerUp={(event) => finish(Number(event.currentTarget.value))}
        onKeyUp={(event) => finish(Number(event.currentTarget.value))}
        onPointerCancel={cancel}
        onBlur={(event) => {
          if (activeMedia.current !== null) finish(Number(event.currentTarget.value));
        }}
      />
      <div className="time-labels">
        <span>{formatTime(preview ?? snapshot?.elapsed ?? 0)}</span>
        <span>{formatTime(snapshot?.duration || 0)}</span>
      </div>
    </div>
  );
}

function VolumeSlider({
  snapshot,
  disabled,
  locale,
  label,
  onCommit,
}: {
  snapshot: RemoteSnapshot | null;
  disabled: boolean;
  locale: Locale;
  label: string;
  onCommit: (value: number) => void;
}) {
  const [preview, setPreview] = useState<number | null>(null);
  const active = useRef(false);
  const finish = useCallback(
    (value: number) => {
      if (!active.current) return;
      active.current = false;
      setPreview(null);
      onCommit(value);
    },
    [onCommit],
  );

  return (
    <div className="volume-control">
      <Volume2 size={18} aria-hidden="true" />
      <label className="sr-only" htmlFor="remote-volume">
        {label}
      </label>
      <input
        id="remote-volume"
        type="range"
        min="0"
        max="100"
        step="1"
        value={preview ?? snapshot?.volume ?? 0}
        disabled={disabled}
        onPointerDown={() => {
          active.current = true;
        }}
        onKeyDown={(event) => {
          if (["ArrowLeft", "ArrowRight", "Home", "End", "PageUp", "PageDown"].includes(event.key)) {
            active.current = true;
          }
        }}
        onChange={(event) => {
          active.current = true;
          setPreview(Number(event.currentTarget.value));
        }}
        onPointerUp={(event) => finish(Number(event.currentTarget.value))}
        onKeyUp={(event) => finish(Number(event.currentTarget.value))}
        onPointerCancel={() => {
          active.current = false;
          setPreview(null);
        }}
        onBlur={(event) => {
          if (active.current) finish(Number(event.currentTarget.value));
        }}
      />
      <span className="volume-value">
        {snapshot?.muted ? copy[locale].muted : (preview ?? snapshot?.volume ?? 0) + "%"}
      </span>
    </div>
  );
}

function ActionMenu({ label, disabled, actions }: {
  label: string;
  disabled?: boolean;
  actions: Array<{ label: string; run: () => void; disabled?: boolean }>;
}) {
  const node = useRef<HTMLDetailsElement>(null);
  const summary = useRef<HTMLElement>(null);
  const [open, setOpen] = useState(false);
  useEffect(() => {
    if (!open) return;
    const close = (event: globalThis.PointerEvent) => {
      if (node.current?.open && !node.current.contains(event.target as Node)) node.current.open = false;
    };
    document.addEventListener("pointerdown", close);
    return () => document.removeEventListener("pointerdown", close);
  }, [open]);
  if (!actions.length) return null;
  return <details className="action-menu" ref={node} onToggle={(event) => setOpen(event.currentTarget.open)} onKeyDown={(event) => {
    if (event.key === "Escape" && node.current?.open) {
      node.current.open = false;
      summary.current?.focus();
    }
  }}>
    <summary className="icon-button" aria-label={label} ref={(element) => { summary.current = element; }}
      aria-disabled={disabled || undefined} onClick={(event) => { if (disabled) event.preventDefault(); }}>
      <Ellipsis size={19} aria-hidden="true" />
    </summary>
    <div className="action-menu-items">{actions.map((action) => <button type="button" key={action.label}
      disabled={disabled || action.disabled} onClick={() => {
        if (node.current) node.current.open = false;
        summary.current?.focus();
        action.run();
      }}>{action.label}</button>)}</div>
  </details>;
}

function LibrarySelector({ items, value, onChange, label, allLabel, includeAll = false, className = "library-select", formatName = (item) => item.name }: {
  items: Array<{ id: string; name: string }>;
  value: string | null;
  onChange: (value: string | null) => void;
  label: string;
  allLabel?: string;
  includeAll?: boolean;
  className?: string;
  formatName?: (item: { id: string; name: string }) => string;
}) {
  const selected = value ?? (includeAll ? "" : items[0]?.id ?? "");
  return <label className={className}>
    <span className="sr-only">{label}</span>
    <select aria-label={label} value={selected} onChange={(event) => onChange(event.currentTarget.value || null)}>
      {includeAll ? <option value="">{allLabel}</option> : null}
      {items.map((item) => <option key={item.id} value={item.id}>{formatName(item)}</option>)}
    </select>
  </label>;
}

function captureRemoteGridLayout(): void {
  const selectors = [".app-shell", ".topbar", ".main-content", ".controller", ".now-view", ".track-title-row", ".track-title-row h2", ".track-favorite", ".remote-dock", ".bottom-nav"];
  const elements = selectors.flatMap((selector) => {
    const element = document.querySelector<HTMLElement>(selector);
    if (!element) return [];
    const style = getComputedStyle(element);
    const rect = element.getBoundingClientRect();
    return [{ selector, width: rect.width, scrollWidth: element.scrollWidth, minWidth: style.minWidth,
      maxWidth: style.maxWidth, gridTemplateColumns: style.gridTemplateColumns, gridAutoColumns: style.gridAutoColumns }];
  });
  console.info("[RemoteGridLayout]", { viewport: window.visualViewport?.width ?? document.documentElement.clientWidth, elements });
}

function NowPlaying({
  client,
  snapshot,
  connected,
  busy,
  artwork,
  artworkLoader,
  locale,
  layout,
  onControl,
  onSeek,
  onVolume,
  onOpenQueue,
  onOpenCurrentNavigation,
  onUnauthorized,
  optionsSupported,
}: {
  client: RemoteApiClient;
  snapshot: RemoteSnapshot | null;
  connected: boolean;
  busy: boolean;
  artwork: { key: string; url: string | null };
  artworkLoader: CurrentArtworkLoader;
  locale: Locale;
  layout: "cover" | "poster";
  onControl: (command: RemoteCommand) => void;
  onSeek: (media: string, seconds: number) => void;
  onVolume: (value: number) => void;
  onOpenQueue: () => void;
  onOpenCurrentNavigation: (media: string, destination: "artist" | "album") => void;
  onUnauthorized: () => void;
  optionsSupported: boolean;
}) {
  const root = useRef<HTMLElement>(null);
  const [fullscreen, setFullscreen] = useState(false);
  const [trackFavorite, setTrackFavorite] = useState<CurrentTrackFavorite | null>(null);
  const [trackFavoriteBusy, setTrackFavoriteBusy] = useState(false);
  const [trackFavoriteError, setTrackFavoriteError] = useState<RemoteErrorCode | null>(null);
  const t = copy[locale];
  const artist = formatNowPlayingArtist(snapshot?.artist || "", snapshot?.title || "", t.emptyArtist);
  const enabled = playbackEnabled(snapshot, connected, busy);
  const options = optionsSupported ? snapshot?.playback_options : null;
  const repeatLabel = options?.single === "oneshot" ? t.singleOnce
    : [t.repeat, options?.repeat ? options.single === "on" ? t.singleMode : t.modeOn : t.modeOff].join(" · ");
  const volumeAllowed = volumeEnabled(snapshot, connected, busy);
  const playing = snapshot?.state === "play";

  useEffect(() => {
    if (!(import.meta as ImportMeta & { env: { DEV: boolean } }).env.DEV) return;
    try {
      if (globalThis.localStorage?.getItem("sonante.remote.layoutDiagnostics") !== "1") return;
    } catch { return; }
    const debugWindow = window as Window & { sonanteRemoteLayoutDiagnostics?: () => void };
    const measure = () => captureRemoteGridLayout();
    debugWindow.sonanteRemoteLayoutDiagnostics = measure;
    return () => {
      if (debugWindow.sonanteRemoteLayoutDiagnostics === measure) delete debugWindow.sonanteRemoteLayoutDiagnostics;
    };
  }, [layout, snapshot?.media]);

  useEffect(() => {
    setTrackFavorite(null);
    setTrackFavoriteError(null);
    if (snapshot?.source !== "Subsonic" || !snapshot.media) return;
    const controller = new AbortController();
    void client.getCurrentTrackFavorite(snapshot.media, controller.signal).then((value) => {
      if (!controller.signal.aborted) setTrackFavorite(value);
    }).catch((reason: unknown) => {
      if (controller.signal.aborted) return;
      const code = errorCode(reason);
      if (code === "unauthorized") onUnauthorized();
      else if (code !== "cancelled") setTrackFavoriteError(code);
    });
    return () => controller.abort();
  }, [client, onUnauthorized, snapshot?.media, snapshot?.source]);

  const toggleTrackFavorite = async () => {
    if (!trackFavorite || trackFavoriteBusy || !connected) return;
    const next = !trackFavorite.favorite;
    setTrackFavoriteBusy(true);
    setTrackFavoriteError(null);
    try {
      await client.toggleTrackFavorite(trackFavorite.album, trackFavorite.track, next);
      if (snapshot?.media) setTrackFavorite({ ...trackFavorite, favorite: next });
    } catch (reason) {
      const code = errorCode(reason);
      setTrackFavoriteError(code);
      if (code === "unauthorized") onUnauthorized();
    } finally { setTrackFavoriteBusy(false); }
  };

  useEffect(() => {
    const update = () => setFullscreen(document.fullscreenElement === root.current);
    document.addEventListener("fullscreenchange", update);
    return () => document.removeEventListener("fullscreenchange", update);
  }, []);

  const toggleFullscreen = useCallback(() => {
    if (!root.current || !document.fullscreenEnabled) return;
    if (document.fullscreenElement) {
      void document.exitFullscreen().catch(() => undefined);
    } else {
      void root.current.requestFullscreen().catch(() => undefined);
    }
  }, []);

  const commitSeek = useCallback(
    (media: string, seconds: number) => onSeek(media, seconds),
    [onSeek],
  );

  return (
    <section className={"now-view layout-" + layout} ref={root} aria-label={t.now}>
      <div className="art-slot">
        <div className="album-art">
          {artwork.url && artwork.key === snapshot?.media ? (
            <img
              src={artwork.url}
              alt={snapshot?.album || t.noArtwork}
              onError={() => artworkLoader.failed(artwork.key)}
            />
          ) : (
            <div className="art-placeholder" aria-label={t.noArtwork} role="img">
              <Disc3 size={96} strokeWidth={1} aria-hidden="true" />
            </div>
          )}
        </div>
      </div>

      <div className="track-info">
        <div className="track-title-row"><h2>{snapshot?.title || t.emptyTitle}</h2>
          {trackFavorite ? <button className="icon-button track-favorite" type="button" disabled={!enabled || trackFavoriteBusy}
            aria-label={trackFavorite.favorite ? t.removeFavorite : t.addFavorite} aria-pressed={trackFavorite.favorite}
            onClick={() => void toggleTrackFavorite()}><Heart size={20} fill={trackFavorite.favorite ? "currentColor" : "none"} aria-hidden="true" /></button> : null}
        </div>
        {artist ? <p className="artist-name">{snapshot?.media && ["Local", "Plex", "Subsonic"].includes(snapshot.source)
          ? <button type="button" className="artist-inline" onClick={() => onOpenCurrentNavigation(snapshot.media, "artist")}>{artist}</button> : artist}</p> : null}
        {snapshot?.album ? <p className="album-name">{snapshot.media && ["Local", "Plex", "Subsonic"].includes(snapshot.source)
          ? <button type="button" className="artist-inline" onClick={() => onOpenCurrentNavigation(snapshot.media, "album")}>{snapshot.album}</button> : snapshot.album}
          {snapshot.audio_format ? ` · ${formatAudioFormat(snapshot.audio_format, locale) || snapshot.audio_format}` : ""}</p> : null}
        {trackFavoriteError ? <p className="track-favorite-error" role="status">{errorText(locale, trackFavoriteError) || t.actionUnavailable}</p> : null}
      </div>

      <div className="transport">
        <SeekSlider
          snapshot={snapshot}
          disabled={!enabled}
          label={t.position}
          onCommit={commitSeek}
        />
        <div className="play-controls">
          <button
            className="transport-side"
            type="button"
            disabled={!enabled}
            onClick={() => {
              const command = makePlaybackCommand("previous", snapshot);
              if (command) onControl(command);
            }}
            aria-label={t.previous}
            title={t.previous}
          >
            <SkipBack size={23} aria-hidden="true" />
          </button>
          <button
            className="play-button"
            type="button"
            disabled={!enabled}
            onClick={() => {
              const command = makePlaybackCommand(playing ? "pause" : "play", snapshot);
              if (command) onControl(command);
            }}
            aria-label={playing ? t.pause : t.play}
            title={playing ? t.pause : t.play}
          >
            {playing ? <Pause size={27} fill="currentColor" aria-hidden="true" /> : <Play size={27} fill="currentColor" aria-hidden="true" />}
          </button>
          <button
            className="transport-side"
            type="button"
            disabled={!enabled}
            onClick={() => {
              const command = makePlaybackCommand("next", snapshot);
              if (command) onControl(command);
            }}
            aria-label={t.next}
            title={t.next}
          >
            <SkipForward size={23} aria-hidden="true" />
          </button>
        </div>
        {options ? <div className="player-tools playback-options">
          <button className="icon-button" type="button" disabled={!enabled} aria-label={t.shuffle} aria-pressed={options.random}
            title={t.shuffle} onClick={() => onControl({ action: "toggle_random", expected: options })}>
            <Shuffle size={21} aria-hidden="true" />
          </button>
          <button className="icon-button" type="button" disabled={!enabled} aria-label={repeatLabel}
            aria-pressed={options.repeat || options.single !== "off"} title={repeatLabel}
            onClick={() => onControl({ action: "cycle_repeat", expected: options })}>
            {options.single === "off" ? <Repeat size={21} aria-hidden="true" /> : <Repeat1 size={21} aria-hidden="true" />}
          </button>
        </div> : null}
        <VolumeSlider
          snapshot={snapshot}
          disabled={!volumeAllowed}
          locale={locale}
          label={t.volume}
          onCommit={onVolume}
        />
        {!snapshot?.volume_writable ? (
          <p className="volume-note">{t.volumeUnavailable}</p>
        ) : null}
        <div className="player-tools">
          <button className="icon-button" type="button" onClick={onOpenQueue} aria-label={t.queue} title={t.queue}>
            <ListMusic size={22} aria-hidden="true" />
          </button>
          {document.fullscreenEnabled ? <button className="icon-button" type="button" onClick={toggleFullscreen}
            aria-label={fullscreen ? t.exitFullscreen : t.fullscreen} title={fullscreen ? t.exitFullscreen : t.fullscreen}>
            <Maximize2 size={20} aria-hidden="true" />
          </button> : null}
        </div>
      </div>
    </section>
  );
}

function QueuePanel({
  state,
  urls,
  loader,
  locale,
  enabled,
  currentIndex,
  onLoadMore,
  onSelect,
  onEdit,
}: {
  state: QueueViewState;
  urls: Record<string, string>;
  loader: QueueArtworkLoader;
  locale: Locale;
  enabled: boolean;
  currentIndex: number | null;
  onLoadMore: () => void;
  onSelect: (track: QueueTrack, revision: string) => void;
  onEdit?: (command: RemoteCommand) => void;
}) {
  const t = copy[locale];
  const page = state.page;
  const phase = state.loading ? (page ? "ready" : "loading") : page ? "ready" : "idle";
  const presentation = queuePresentation(phase, state.error, page?.total || 0);
  const count = page?.total || 0;
  const drag = useRef<{ occurrence: string; revision: string; pointer: number } | null>(null);
  const [dragged, setDragged] = useState<string | null>(null);
  const canEdit = enabled && !state.loading && !state.error;
  const countText =
    locale === "pt-BR"
      ? count + (count === 1 ? " faixa" : " faixas")
      : count + (count === 1 ? " track" : " tracks");

  return (
    <section className="queue-view" aria-label={t.queueTitle}>
      {page && count > 0 ? <p className="queue-count muted" aria-live="polite">{countText}</p> : null}

      {presentation === "loading" ? (
        <p className="queue-message" role="status">{t.loading}</p>
      ) : null}
      {presentation === "empty" ? (
        <p className="queue-message">{t.emptyQueue}</p>
      ) : null}
      {presentation === "error" ? (
        <p className="queue-message error-message" role="alert">{t.queueUnavailable}</p>
      ) : null}

      {page ? (
        <ol className="queue-list">
          {page.tracks.map((track, position) => {
            const selected = track.index === currentIndex;
            const occurrence = track.occurrence;
            const above = page.tracks[position - 1]?.occurrence;
            const below = page.tracks[position + 1]?.occurrence;
            const move = (target: string) => {
              if (occurrence && target !== occurrence) onEdit?.({ action: "queue_move", occurrence, target, revision: page.revision });
            };
            return <li className={"queue-item" + (selected ? " current" : "") + (dragged && dragged === occurrence ? " dragging" : "")}
              key={occurrence || track.index} data-occurrence={occurrence}>
              <button type="button" className="queue-row" disabled={!enabled} onClick={() => onSelect(track, page.revision)}
                aria-current={selected ? "true" : undefined}>
                <QueueArtwork artwork={track.artwork} url={track.artwork ? urls[track.artwork] : undefined} loader={loader} alt="" />
                <span className="queue-description"><strong>{track.title}</strong><small>{[track.artist, track.album].filter(Boolean).join(" · ")}</small></span>
                <span className="queue-duration">{track.duration ? formatTime(track.duration) : ""}</span>
              </button>
              {onEdit && occurrence ? <>
                <span className="drag-handle" title={t.dragToReorder} aria-hidden="true"
                  onPointerDown={(event) => {
                    if (!canEdit || !event.isPrimary || event.button !== 0) return;
                    drag.current = { occurrence, revision: page.revision, pointer: event.pointerId };
                    setDragged(occurrence);
                    event.currentTarget.setPointerCapture(event.pointerId);
                  }}
                  onPointerUp={(event) => {
                    const active = drag.current;
                    if (!active || active.pointer !== event.pointerId) return;
                    drag.current = null;
                    setDragged(null);
                    if (!enabled || state.error || active.occurrence !== occurrence || active.revision !== page.revision) return;
                    const target = document.elementFromPoint(event.clientX, event.clientY)
                      ?.closest<HTMLElement>(".queue-item[data-occurrence]")?.dataset.occurrence;
                    if (target) move(target);
                  }}
                  onLostPointerCapture={() => { drag.current = null; setDragged(null); }}>
                  <GripVertical size={20} />
                </span>
                <ActionMenu label={`${t.moreActions} · ${track.title}`} disabled={!canEdit} actions={[
                  { label: t.playNext, run: () => onEdit({ action: "queue_next", occurrence, revision: page.revision }), disabled: selected || currentIndex === null },
                  { label: t.moveUp, run: () => { if (above) move(above); }, disabled: !above },
                  { label: t.moveDown, run: () => { if (below) move(below); }, disabled: !below },
                  { label: t.removeTrack, run: () => onEdit({ action: "queue_remove", occurrence, revision: page.revision }) },
                ]} />
              </> : null}
            </li>;
          })}
        </ol>
      ) : null}

      {page && page.tracks.length < page.total ? (
        <button
          className="load-more"
          type="button"
          onClick={onLoadMore}
          disabled={state.loading}
        >
          {state.loading ? t.loading : t.loadMore}
          <span aria-hidden="true">· {page.tracks.length} / {page.total}</span>
        </button>
      ) : null}
    </section>
  );
}

const libraryArtworkPools = new WeakMap<RemoteApiClient, LibraryArtworkPool>();
function remoteArtworkSource(sourceId: string | null | undefined): string {
  return sourceId?.startsWith("sqlite-") ? "local" : sourceId?.startsWith("plex-") ? "plex" : sourceId === "navidrome" ? "subsonic" : "unknown";
}
function remoteArtworkViewDiagnostic(source: string, stage: string): void {
  try {
    if (globalThis.localStorage?.getItem("sonante.remote.artworkDiagnostics") === "1") console.debug("[RemoteArtwork]", { source, stage });
  } catch { /* diagnostics are opt-in and may be blocked */ }
}
function libraryArtworkPool(client: RemoteApiClient): LibraryArtworkPool {
  let pool = libraryArtworkPools.get(client);
  if (!pool) { pool = new LibraryArtworkPool((key, signal) => {
    const [, source, artwork] = key.split("\0");
    return client.getLibraryArtwork(artwork || "", signal, source || "unknown");
  }); libraryArtworkPools.set(client, pool); }
  return pool;
}

function AlbumArtwork({
  client,
  artwork,
  source = "unknown",
  alt,
  className = "",
}: {
  client: RemoteApiClient;
  artwork: string;
  source?: string;
  alt: string;
  className?: string;
}) {
  const node = useRef<HTMLSpanElement>(null);
  const [url, setUrl] = useState<string | null>(null);
  const [decodeAttempt, setDecodeAttempt] = useState(0);
  const pool = libraryArtworkPool(client);

  useEffect(() => {
    const target = node.current;
    if (!target || !artwork) return;
    setUrl(null);
    const controller = new AbortController();
    let objectUrl: string | null = null;
    let timer: ReturnType<typeof setTimeout> | null = null;
    let attempts = 0;
    const load = (prioritize = false) => {
      if (controller.signal.aborted) return;
      attempts += 1;
      const poolKey = `${globalThis.location?.origin || "remote"}\0${source}\0${artwork}`;
      void pool.load(poolKey, controller.signal, prioritize).then((blob) => {
        if (controller.signal.aborted) return;
        objectUrl = URL.createObjectURL(blob);
        setUrl(objectUrl);
      }).catch((reason: unknown) => {
        if (controller.signal.aborted || attempts >= 3 || ["artwork_missing", "changed", "invalid", "unauthorized", "cancelled"].includes(errorCode(reason))) return;
        pool.invalidate(poolKey);
        timer = globalThis.setTimeout(load, attempts * 600);
      });
    };
    if (typeof IntersectionObserver === "undefined") load(true);
    else {
      const observer = new IntersectionObserver((entries) => {
        if (entries.some((entry) => entry.isIntersecting)) {
          observer.disconnect();
          const rect = target.getBoundingClientRect();
          load(rect.top < globalThis.innerHeight && rect.bottom > 0);
        }
      }, { rootMargin: "220px" });
      observer.observe(target);
      return () => {
        observer.disconnect();
        controller.abort();
        if (timer !== null) globalThis.clearTimeout(timer);
        if (objectUrl) URL.revokeObjectURL(objectUrl);
      };
    }
    return () => {
      controller.abort();
      if (timer !== null) globalThis.clearTimeout(timer);
      if (objectUrl) URL.revokeObjectURL(objectUrl);
    };
  }, [artwork, client, decodeAttempt, pool, source]);

  return (
    <span className={"library-art " + className} ref={node}>
      {url ? <img src={url} alt={alt} loading="lazy" onLoad={() => remoteArtworkViewDiagnostic(source, "decoded")} onError={() => { remoteArtworkViewDiagnostic(source, "decode-failed"); pool.invalidate(`${globalThis.location?.origin || "remote"}\0${source}\0${artwork}`); setDecodeAttempt((attempt) => attempt < 2 ? attempt + 1 : attempt); }} /> : <Disc3 size={24} strokeWidth={1.4} aria-hidden="true" />}
    </span>
  );
}

type CatalogSection = "albums" | "artists" | "genres" | "folders" | "years";
type CatalogItem = { album: LibraryAlbum } | { folder: LibraryFolder } | { label: string; id?: string; count?: number };
type CollectionNavigationMemory = { section: CatalogSection; filter: { kind: "artist" | "genre" | "year"; value: string; label: string } | null; folderTrail: LibraryFolder[]; sort: "title" | "artist" | "year" };
type ArtistSelection = LibraryArtistReference & { sourceId: string | null; sourceName?: string; albumCount?: number };

function requestArtistNavigation(artist: LibraryArtistReference, sourceId: string | null, sourceName?: string, albumCount?: number): void {
  window.dispatchEvent(new CustomEvent("sonante-remote-open-artist", {
    detail: artistNavigationDetail(artist, sourceId, sourceName, albumCount),
  }));
}

function CollectionPanel({
  client,
  capabilities,
  locale,
  enabled,
  query,
  onQueryChange,
  onPlay,
  onUnauthorized,
  selected,
  onAlbumSelect,
  searchView,
  source,
  onSourceChange,
  onBrowse,
  onAddToQueue,
  playlistEdit,
  scrollParent,
  navigationMemory,
}: {
  client: RemoteApiClient;
  capabilities: RemoteCapabilities | null;
  locale: Locale;
  enabled: boolean;
  query: string;
  onQueryChange: (query: string) => void;
  onPlay: (album: string, index?: number, preparation?: LibraryAlbum["preparation"]) => void;
  onUnauthorized: () => void;
  selected: string | null;
  onAlbumSelect: (id: string) => void;
  searchView: boolean;
  source: string | null;
  onSourceChange: (source: string | null) => void;
  onBrowse: () => void;
  onAddToQueue?: (album: string, selection: TrackSelection, placement: "end" | "next") => void;
  playlistEdit: boolean;
  scrollParent: HTMLElement | null;
  navigationMemory: MutableRefObject<CollectionNavigationMemory>;
}) {
  const t = copy[locale];
  const sacdPreparation = useContext(SacdPreparationContext);
  const albumPreparing = sacdPreparation?.albumId === selected
    && sacdPreparation.trackIndex === null
    && (sacdPreparation.phase === "preparing" || sacdPreparation.phase === "confirming");
  const [legacySources, setLegacySources] = useState<LibrarySource[]>([]);
  const sources = capabilities?.sources ?? legacySources;
  const sourceChoices = useMemo(() => collectionSources(sources, t.localSource), [sources, t.localSource]);
  const localLibraries = sources.filter((item) => item.id.startsWith("sqlite-"));
  const plexLibraries = sourceChoices.filter((item) => item.id?.startsWith("plex-") === true);
  const visibleSourceChoices = primarySourceChoices(sourceChoices);
  const activeSource = useMemo(() => {
    const exact = sources.find((item) => item.id === source);
    return exact?.id.startsWith("sqlite-")
      ? { ...exact, capabilities: exact.capabilities ?? ["albums", "artists", "genres", "search"] }
      : sourceChoices.find((item) => item.id === source) ?? sourceChoices[0];
  }, [source, sourceChoices, sources]);
  const [section, setSection] = useState<CatalogSection>(() => navigationMemory.current.section);
  const [sort, setSort] = useState<"title" | "artist" | "year">(() => navigationMemory.current.sort);
  const [folderTrail, setFolderTrail] = useState<LibraryFolder[]>(() => navigationMemory.current.folderTrail);
  const folderCount = useRef(0);
  const [filter, setFilter] = useState<CollectionNavigationMemory["filter"]>(() => navigationMemory.current.filter);
  const [catalog, setCatalog] = useState<{ items: CatalogItem[]; offset: number; total: number } | null>(null);
  const [groups, setGroups] = useState<SearchGroups | null>(null);
  const [detail, setDetail] = useState<{ album: LibraryAlbum; tracks: LibraryTrack[] } | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<RemoteErrorCode | null>(null);
  const [favoriteBusy, setFavoriteBusy] = useState<string | null>(null);
  const favoriteRequest = useRef<AbortController | null>(null);
  useEffect(() => () => favoriteRequest.current?.abort(), []);
  useEffect(() => { navigationMemory.current = { section, filter, folderTrail, sort }; }, [filter, folderTrail, navigationMemory, section, sort]);
  useEffect(() => {
    const onBackLayer = (event: Event) => {
      const back = event as CustomEvent<{ handled: boolean }>;
      if (filter) {
        setSection(filter.kind === "artist" ? "artists" : filter.kind === "year" ? "years" : "genres");
        setFilter(null);
        back.detail.handled = true;
      } else if (folderTrail.length) {
        setFolderTrail((trail) => trail.slice(0, -1));
        back.detail.handled = true;
      } else if (section !== "albums") {
        setSection("albums");
        back.detail.handled = true;
      }
    };
    window.addEventListener("sonante-remote-back-layer", onBackLayer);
    return () => window.removeEventListener("sonante-remote-back-layer", onBackLayer);
  }, [filter, folderTrail.length, section]);
  const requestRef = useRef<AbortController | null>(null);
  const searchInput = useRef<HTMLInputElement>(null);
  const [playlistSelection, setPlaylistSelection] = useState<TrackSelection | null>(null);
  const nextPage = useRef<HTMLDivElement>(null);

  const reportError = useCallback((reason: unknown) => {
    const code = errorCode(reason);
    if (code === "unauthorized") onUnauthorized();
    else if (code !== "cancelled") setError(code);
  }, [onUnauthorized]);

  useEffect(() => {
    if (capabilities) return;
    const controller = new AbortController();
    void client.getLibrarySources(controller.signal).then((items) => {
      if (!controller.signal.aborted) setLegacySources(items);
    }).catch((reason: unknown) => {
      if (!controller.signal.aborted) reportError(reason);
    });
    return () => controller.abort();
  }, [capabilities, client, reportError]);

  useEffect(() => {
    if (searchView && !selected) searchInput.current?.focus();
  }, [searchView, selected]);

  const availableSections = (["albums", "artists", "genres", "folders", "years"] as const).filter(
    (kind) => kind === "albums" || (kind === "folders"
      ? activeSource?.id === null || activeSource?.id?.startsWith("sqlite-") === true
      : activeSource?.capabilities.includes(kind)),
  );
  const activeSection = availableSections.includes(section) && !filter ? section : "albums";

  const loadCatalog = useCallback(async (controller: AbortController, offset: number) => {
    if (!activeSource) return;
    const id = activeSource.id;
    setLoading(true);
    try {
      const readPage = async (signal: AbortSignal): Promise<LibraryPage<CatalogItem>> => {
        if (activeSection === "folders") {
          const folderPage = await client.getLocalFolders(folderTrail.at(-1)?.id, offset, signal, id);
          folderCount.current = folderPage.total;
          const albumOffset = Math.max(0, offset - folderPage.total);
          if (offset < folderPage.total) {
            const albumCount = await client.getLibraryAlbums(id, 0, signal, folderTrail.length ? { folder: folderTrail.at(-1)!.id } : {});
            return { items: folderPage.items.map((folder) => ({ folder })), offset: offset + folderPage.items.length, limit: 50, total: folderPage.total + albumCount.total };
          }
          const albumPage = await client.getLibraryAlbums(id, albumOffset, signal, folderTrail.length ? { folder: folderTrail.at(-1)!.id } : {});
          return {
            items: albumPage.items.map((album) => ({ album })),
            offset: offset + albumPage.items.length,
            limit: 36,
            total: folderPage.total + albumPage.total,
          };
        }
        if (activeSection === "years") {
          const page = await client.getLibraryYears(id, offset, signal);
          return { ...page, items: page.items.map(({ year, count }) => ({ label: year === "unknown" ? t.unknownYear : year, id: year, count })) };
        }
        if (activeSection === "artists") {
          const page = await client.getLibraryArtists(id, offset, signal);
          return { ...page, items: page.items.map(({ name, id, albumCount }) => ({ label: name, id, count: albumCount })) };
        }
        if (activeSection === "genres") {
          const page = await client.getLibraryGenres(id, offset, signal);
          return { ...page, items: page.items.map((label) => ({ label })) };
        }
        const filters: { artist?: string; genre?: string; year?: string; sort?: "title" | "artist" | "year" } = {
          ...(filter ? { [filter.kind]: filter.value } : {}), ...(activeSource.capabilities.includes("sort") ? { sort } : {}),
        };
        const page = await client.getLibraryAlbums(id, offset, signal, filters);
        return { ...page, items: page.items.map((album) => ({ album })) };
      };
      const page = await readPage(controller.signal);
      if (controller.signal.aborted) return;
      setCatalog((previous) => ({
        items: offset && previous ? [...previous.items, ...page.items] : page.items,
        offset: activeSection === "folders" ? page.offset : offset + page.items.length,
        total: page.items.length ? page.total : offset,
      }));
    } catch (reason) {
      if (!controller.signal.aborted) reportError(reason);
    } finally {
      if (requestRef.current === controller) requestRef.current = null;
      if (!controller.signal.aborted) setLoading(false);
    }
  }, [activeSection, activeSource, client, filter, folderTrail, reportError, sort]);

  useEffect(() => {
    requestRef.current?.abort();
    requestRef.current = null;
    if (searchView) return;
    setCatalog(null);
    setError(null);
    if (!activeSource) {
      setLoading(false);
      return;
    }
    const controller = new AbortController();
    requestRef.current = controller;
    void loadCatalog(controller, 0);
    return () => {
      requestRef.current?.abort();
      requestRef.current = null;
    };
  }, [activeSource, activeSection, attempt, loadCatalog, searchView, folderTrail]);

  const loadMore = useCallback(() => {
    if (requestRef.current || !catalog || catalog.offset >= catalog.total || error || searchView || selected) return;
    const controller = new AbortController();
    requestRef.current = controller;
    void loadCatalog(controller, catalog.offset);
  }, [catalog, error, loadCatalog, searchView, selected]);

  useEffect(() => {
    const target = nextPage.current;
    if (!target || !scrollParent) return;
    if (typeof IntersectionObserver === "undefined") {
      const check = () => {
        if (target.getBoundingClientRect().top - scrollParent.getBoundingClientRect().bottom < 320) loadMore();
      };
      scrollParent.addEventListener("scroll", check, { passive: true });
      check();
      return () => scrollParent.removeEventListener("scroll", check);
    }
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((entry) => entry.isIntersecting)) loadMore();
    }, { root: scrollParent, rootMargin: "320px" });
    observer.observe(target);
    return () => observer.disconnect();
  }, [loadMore, scrollParent]);

  useEffect(() => {
    if (!searchView) return;
    const term = query.trim();
    setGroups(null);
    setError(null);
    setLoading(term.length >= 2 && sourceChoices.length > 0);
    if (term.length < 2 || !sourceChoices.length) return;
    const controller = new AbortController();
    const timer = globalThis.setTimeout(() => {
      void searchSources(
        sourceChoices.filter((item) => item.capabilities.includes("search")),
        (id, signal) => client.searchLibrary(term, id, signal),
        controller.signal,
      ).then((value) => {
        if (!controller.signal.aborted) setGroups(value);
      }).catch((reason: unknown) => {
        if (!controller.signal.aborted) reportError(reason);
      }).finally(() => {
        if (!controller.signal.aborted) setLoading(false);
      });
    }, 240);
    return () => {
      globalThis.clearTimeout(timer);
      controller.abort();
    };
  }, [attempt, client, query, reportError, searchView, sourceChoices]);

  useEffect(() => {
    if (!selected) {
      setDetail(null);
      setPlaylistSelection(null);
      return;
    }
    const controller = new AbortController();
    setDetail(null);
    setLoading(true);
    setError(null);
    void client.getLibraryAlbum(selected, controller.signal).then((value) => {
      if (!controller.signal.aborted) setDetail(value);
    }).catch((reason: unknown) => {
      if (!controller.signal.aborted) reportError(reason);
    }).finally(() => {
      if (!controller.signal.aborted) setLoading(false);
    });
    return () => controller.abort();
  }, [attempt, client, reportError, selected]);

  const changeFavorite = async (albumId: string, value: boolean, trackId?: string) => {
    if (favoriteRequest.current) return;
    const controller = new AbortController();
    favoriteRequest.current = controller;
    setFavoriteBusy(trackId ?? albumId);
    setError(null);
    const update = (album: LibraryAlbum) => album.id === albumId ? { ...album, favorite: value } : album;
    try {
      if (trackId) {
        await client.toggleTrackFavorite(albumId, trackId, value, controller.signal);
        if (controller.signal.aborted) return;
        setDetail((current) => current?.album.id === albumId ? {
          ...current,
          tracks: current.tracks.map((track) => track.favoriteId === trackId ? { ...track, favorite: value } : track),
        } : current);
      } else {
        await client.toggleFavorite(albumId, value, controller.signal);
        if (controller.signal.aborted) return;
        setDetail((current) => current ? { ...current, album: update(current.album) } : current);
        setCatalog((current) => current ? { ...current, items: current.items.map(
          (item) => "album" in item ? { album: update(item.album) } : item,
        ) } : current);
        setGroups((current) => current ? { ...current, results: current.results.map(
          (entry) => ({ ...entry, data: { ...entry.data, albums: entry.data.albums.map(update) } }),
        ) } : current);
      }
    } catch (reason) {
      if (!controller.signal.aborted) reportError(reason);
    } finally {
      if (favoriteRequest.current === controller) favoriteRequest.current = null;
      if (!controller.signal.aborted) setFavoriteBusy(null);
    }
  };

  const showAlbums = (kind: "artist" | "genre" | "year", value: string, sourceId?: string | null, label = value) => {
    if (sourceId !== undefined) onSourceChange(sourceId);
    setFilter({ kind, value, label });
    setSection("albums");
    if (searchView) onBrowse();
    scrollParent?.scrollTo(0, 0);
  };

  const renderAlbum = (album: LibraryAlbum, sourceName?: string) => (
    <AlbumCard key={album.id} client={client} album={album} t={t}
      sourceName={sourceName} onOpen={albumCardOpenHandler(album.id, onAlbumSelect)} onPlay={onPlay}
      onFavorite={typeof album.favorite === "boolean" ? changeFavorite : undefined}
      enabled={enabled} favoriteBusy={favoriteBusy !== null} locale={locale} onUnauthorized={onUnauthorized}
      onAddToQueue={onAddToQueue} playlistEdit={playlistEdit} />
  );
  const status = error
    ? <p className="collection-message error-message" role="alert">
      {selected ? t.albumUnavailable : errorText(locale, error) || t.libraryUnavailable}
      <button className="secondary-button" type="button" onClick={() => setAttempt((value) => value + 1)}>{t.retry}</button>
    </p>
    : loading ? <p className="collection-message" role="status">{t.loading}</p> : null;

  if (selected) {
    if (!detail || detail.album.id !== selected) return <section className="collection-view">{status}</section>;
    const album = detail.album;
    const primaryArtist = album.artistRefs?.[0];
    const albumActions = (selection: TrackSelection) => [
      ...(album.playable && album.queueable !== false && onAddToQueue ? [
        { label: t.addToQueue, run: () => onAddToQueue(album.id, selection, "end") },
        { label: t.playNext, run: () => onAddToQueue(album.id, selection, "next") },
      ] : []),
      ...(album.playable && album.playlistable !== false && playlistEdit ? [
        { label: t.addToPlaylist, run: () => setPlaylistSelection(selection) },
      ] : []),
    ];
    return <section className="album-detail" aria-label={album.title}>
      <div className="album-hero">
        <AlbumArtwork client={client} artwork={album.artwork} source={remoteArtworkSource(album.sourceId)} alt="" className="detail-art" />
        <div className="album-hero-copy">
          <h2>{album.title}</h2>
          <p>{primaryArtist ? <button type="button" className="artist-inline"
            onClick={() => requestArtistNavigation(primaryArtist, album.sourceId, album.sourceName || undefined)}>{primaryArtist.name}</button> : album.artist}
            {album.year ? ` · ${album.year}` : ""}</p>
          <small>{[album.sourceName, `${detail.tracks.length} ${t.tracks}`, ...album.genres.slice(0, 3)].filter(Boolean).join(" · ")}</small>
          <div className="album-detail-actions">
            <button className="primary-button album-play-button" type="button" disabled={!enabled || !album.playable}
              aria-busy={albumPreparing || undefined} onClick={() => onPlay(album.id, undefined, album.preparation)}>
              {albumPreparing ? <LoaderCircle className="play-preparing" size={17} aria-hidden="true" /> : <Play size={17} fill="currentColor" aria-hidden="true" />} {t.playAlbum}</button>
            {typeof album.favorite === "boolean" ? <button className="icon-button favorite-toggle" type="button"
              disabled={!enabled || favoriteBusy !== null} onClick={() => void changeFavorite(album.id, !album.favorite)}
              aria-pressed={album.favorite} aria-label={album.favorite ? t.removeFavorite : t.addFavorite}>
              <Heart size={19} fill={album.favorite ? "currentColor" : "none"} aria-hidden="true" />
            </button> : null}
            <ActionMenu label={t.moreActions} disabled={!enabled} actions={albumActions({})} />
          </div>
        </div>
      </div>
      <ol className="album-track-list">
        {detail.tracks.map((track) => (
          <li key={track.id || `${track.disc}:${track.index}`} className="track-action-row">
            <button type="button" disabled={!enabled || !album.playable}
              aria-busy={sacdPreparation?.albumId === album.id && sacdPreparation.trackIndex === track.index
                && (sacdPreparation.phase === "preparing" || sacdPreparation.phase === "confirming") || undefined}
              onClick={() => onPlay(album.id, track.index, album.preparation)}>
              <span className="album-track-number">{track.index + 1}</span>
              <span className="album-track-copy"><strong>{track.title}</strong><small>{[track.artist || album.artist, track.disc > 1 && `${t.disc} ${track.disc}`].filter(Boolean).join(" · ")}</small></span>
              {sacdPreparation?.albumId === album.id && sacdPreparation.trackIndex === track.index
                && (sacdPreparation.phase === "preparing" || sacdPreparation.phase === "confirming")
                ? <LoaderCircle className="track-preparing play-preparing" size={17} aria-hidden="true" /> : null}
              <span className="album-track-duration">{track.duration ? formatTime(track.duration) : ""}</span>
            </button>
            {track.favoriteId && typeof track.favorite === "boolean" ? <button type="button" className="icon-button favorite-toggle"
              disabled={!enabled || favoriteBusy !== null} aria-pressed={track.favorite}
              aria-label={track.favorite ? t.removeFavorite : t.addFavorite}
              onClick={() => void changeFavorite(album.id, !track.favorite, track.favoriteId)}>
              <Heart size={19} fill={track.favorite ? "currentColor" : "none"} aria-hidden="true" />
            </button> : null}
            {track.id ? <ActionMenu label={`${t.moreActions} · ${track.title}`} disabled={!enabled}
              actions={albumActions({ index: track.index, track: track.id })} /> : null}
          </li>
        ))}
      </ol>
      {status}
      {playlistSelection ? <PlaylistPicker client={client} locale={locale}
        selection={{ album: album.id, ...playlistSelection }} onClose={() => setPlaylistSelection(null)}
        onUnauthorized={onUnauthorized} /> : null}
    </section>;
  }

  if (searchView) {
    const hasMatches = groups?.results.some(({ data }) => data.artists.length || data.albums.length || data.tracks.length);
    return <section className="collection-view">
      <label className="collection-search">
        <Search size={22} aria-hidden="true" />
        <span className="sr-only">{t.search}</span>
        <input ref={searchInput} type="search" value={query} onChange={(event) => onQueryChange(event.currentTarget.value)}
          placeholder={t.search} maxLength={120} />
      </label>
      {status}
      {groups?.failed.length ? <p className="collection-message" role="status">{t.searchSourceUnavailable} {groups.failed.join(", ")}</p> : null}
      {groups?.limited ? <p className="collection-message">{t.limitedResults}</p> : null}
      {groups && !hasMatches && !loading ? <p className="collection-message">{t.noSearch}</p> : null}
      {groups?.results.map(({ source: group, data }) => {
        if (!data.artists.length && !data.albums.length && !data.tracks.length) return null;
        return <section className="search-group" key={group.id ?? "local"}>
          <h2>{group.name}</h2>
          {data.artists.length ? <section><h3>{t.artists}</h3><ul className="catalog-list">
            {data.artists.map((artist) => (
              <li key={artist.id || artist.name}>
                {group.capabilities.includes("artists")
                  ? <button type="button" onClick={() => artist.id && requestArtistNavigation({ id: artist.id, name: artist.name }, group.id, group.name)}><span>{artist.name}</span><ChevronRight size={18} aria-hidden="true" /></button>
                  : <span>{artist.name}</span>}
              </li>
            ))}
          </ul></section> : null}
          {data.albums.length ? <section><h3>{t.albums}</h3><div className="library-grid">
            {data.albums.map((album) => renderAlbum(album, album.sourceName || group.name))}
          </div></section> : null}
          {data.tracks.length ? <section><h3>{t.matches}</h3><ol className="album-track-list">
            {data.tracks.map((track) => <li key={`${track.album}:${track.index}`}>
              <button type="button" disabled={!enabled} onClick={() => onPlay(track.album, track.index)}>
                <Play size={16} aria-hidden="true" />
                <span className="album-track-copy"><strong>{track.title}</strong><small>{[track.artist, track.albumTitle, group.name].filter(Boolean).join(" · ")}</small></span>
                <span className="album-track-duration">{track.duration ? formatTime(track.duration) : ""}</span>
              </button>
            </li>)}
          </ol></section> : null}
        </section>;
      })}
    </section>;
  }

  return <section className="collection-view">
    {sourceChoices.length > 0 ? <div className="collection-mode-switch source-chips" role="group" aria-label={t.selectSource}>
      {visibleSourceChoices.map((item) => {
        const isPlex = item.id === "plex";
        const selected = isPlex ? activeSource?.id?.startsWith("plex-") === true
          : item.id === activeSource?.id || (item.id === null && activeSource?.id?.startsWith("sqlite-") === true);
        return <button type="button" key={item.id ?? "local"} aria-pressed={selected}
          onClick={() => { onSourceChange(isPlex ? (selected ? activeSource?.id ?? plexLibraries[0]?.id ?? null : plexLibraries[0]?.id ?? null) : item.id); setSection("albums"); setFilter(null); setFolderTrail([]); folderCount.current = 0; }}>{item.name}</button>;
      })}
    </div> : null}
    {(activeSource?.id === null || activeSource?.id?.startsWith("sqlite-") === true) && localLibraries.length ? <LibrarySelector
      className="library-select"
      items={localLibraries}
      value={activeSource.id}
      label={t.selectSource}
      includeAll
      allLabel={t.allLibraries}
      onChange={(value) => {
        onSourceChange(value);
        setSection("albums");
        setFilter(null);
        setFolderTrail([]);
        folderCount.current = 0;
      }}
    /> : null}
    {activeSource?.id?.startsWith("plex-") && plexLibraries.length > 1 ? <LibrarySelector
      className="library-select"
      items={plexLibraries.map((item) => ({ id: item.id!, name: item.name }))}
      value={activeSource.id}
      label={t.selectSource}
      formatName={(item) => item.name.replace(/^Plex\s*[·:]\s*/u, "")}
      onChange={(value) => { if (value) { onSourceChange(value); setSection("albums"); setFilter(null); } }}
    /> : null}
    {activeSection === "albums" && !searchView && activeSource?.capabilities.includes("sort") ? <label className="catalog-sort">
      <span>{t.sortBy}</span><select value={sort} onChange={(event) => setSort(event.currentTarget.value as "title" | "artist" | "year")}>
        <option value="title">{t.sortTitle}</option><option value="artist">{t.sortArtist}</option><option value="year">{t.sortYear}</option>
      </select>
    </label> : null}
    {availableSections.length > 1 && activeSource ? <div className="collection-mode-switch catalog-tabs" role="group" aria-label={t.collection}>
        {availableSections.map((kind) => <button type="button" key={kind} aria-pressed={kind === activeSection}
        onClick={() => { setSection(kind); setFilter(null); }}>{kind === "genres" ? t.genres : kind === "folders" ? t.folders : t[kind]}</button>)}
    </div> : null}
    {activeSection === "folders" && folderTrail.length ? <button className="secondary-button filter-back" type="button" onClick={() => setFolderTrail((trail) => trail.slice(0, -1))}>
      <ChevronLeft size={17} aria-hidden="true" />{folderTrail.at(-1)?.name}
    </button> : null}
    {filter ? <button className="secondary-button filter-back" type="button" onClick={() => {
      setFilter(null);
      setSection(filter.kind === "artist" ? "artists" : filter.kind === "year" ? "years" : "genres");
    }}><ChevronLeft size={17} aria-hidden="true" />{filter.label}</button> : null}
    {activeSection === "folders" && catalog?.items.some((item) => "folder" in item) ? <ul className="catalog-list folder-list">{catalog.items.filter((item): item is { folder: LibraryFolder } => "folder" in item).map(({ folder }) => <li key={folder.id}>
      <button type="button" onClick={() => setFolderTrail((trail) => [...trail, folder])}><span>{folder.name}</span><ChevronRight size={18} aria-hidden="true" /></button>
    </li>)}</ul> : null}
    {(activeSection === "albums" || activeSection === "folders") && catalog?.items.some((item) => "album" in item) ? (
      scrollParent ? <VirtuosoGrid
        customScrollParent={scrollParent} data={catalog.items.filter((item): item is { album: LibraryAlbum } => "album" in item)} listClassName="library-grid" itemClassName="library-grid-cell"
        computeItemKey={(index, item) => "album" in item ? item.album.id : index}
        itemContent={(_index, item) => "album" in item ? renderAlbum(item.album) : null}
        increaseViewportBy={280} />
        : <div className="library-grid">{catalog.items.filter((item): item is { album: LibraryAlbum } => "album" in item).map((item) => renderAlbum(item.album))}</div>
    ) : activeSection !== "albums" && catalog?.items.length ? (
      <ul className="catalog-list">{catalog.items.map((item) => "label" in item ? <li key={item.id || item.label}>
        <button type="button" onClick={() => activeSection === "artists" && item.id
          ? requestArtistNavigation({ id: item.id, name: item.label }, activeSource?.id ?? null, activeSource?.name, item.count)
          : showAlbums(activeSection === "years" ? "year" : "genre", item.id || item.label, undefined, item.label)}>
          <span>{item.label}</span>{item.count !== undefined ? <small>{item.count}</small> : null}<ChevronRight size={18} aria-hidden="true" />
        </button>
      </li> : null)}</ul>
    ) : null}
    {status}
    {!loading && !error && !catalog?.items.length ? <p className="collection-message">{activeSource ? activeSection === "albums" ? t.noAlbums : t.noCatalogItems : t.sourceUnavailable}</p> : null}
    {catalog && catalog.offset < catalog.total && !error ? <div ref={nextPage} className="catalog-sentinel" aria-hidden="true" /> : null}
  </section>;
}

function ArtistPage({
  client, artist, locale, enabled, onOpenAlbum, onPlay, onUnauthorized, playlistEdit, onAddToQueue, scrollParent,
}: {
  client: RemoteApiClient;
  artist: ArtistSelection;
  locale: Locale;
  enabled: boolean;
  onOpenAlbum: (id: string) => void;
  onPlay: (album: string, index?: number, preparation?: LibraryAlbum["preparation"]) => void;
  onUnauthorized: () => void;
  playlistEdit: boolean;
  onAddToQueue?: (album: string, selection: TrackSelection, placement: "end" | "next") => void;
  scrollParent: HTMLElement | null;
}) {
  const t = copy[locale];
  const [albums, setAlbums] = useState<LibraryAlbum[]>([]);
  const [total, setTotal] = useState(artist.albumCount ?? 0);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<RemoteErrorCode | null>(null);
  const [favoriteBusy, setFavoriteBusy] = useState<string | null>(null);
  const sentinel = useRef<HTMLDivElement>(null);
  const activeRequest = useRef<AbortController | null>(null);
  const genres = useMemo(() => Array.from(new Set(albums.flatMap((album) => album.genres))).slice(0, 3), [albums]);
  const sourceName = artist.sourceName || albums.find((album) => album.sourceName)?.sourceName;

  const load = useCallback(async (offset: number) => {
    if (activeRequest.current) return;
    const controller = new AbortController();
    activeRequest.current = controller;
    setLoading(true);
    setError(null);
    try {
      const page = await client.getLibraryAlbums(artist.sourceId, offset, controller.signal, { artist: artist.id, sort: "title" });
      if (controller.signal.aborted) return;
      setAlbums((previous) => offset === 0 ? page.items : [...previous, ...page.items]);
      setTotal(page.total);
    } catch (reason) {
      if (!controller.signal.aborted) {
        const code = errorCode(reason);
        if (code === "unauthorized") onUnauthorized();
        else if (code !== "cancelled") setError(code);
      }
    } finally {
      if (activeRequest.current === controller) activeRequest.current = null;
      if (!controller.signal.aborted) setLoading(false);
    }
  }, [artist.id, artist.sourceId, client, onUnauthorized]);

  useEffect(() => {
    setAlbums([]);
    setTotal(artist.albumCount ?? 0);
    void load(0);
    return () => { activeRequest.current?.abort(); activeRequest.current = null; };
  }, [artist.id, artist.sourceId, load]);

  const loadMore = useCallback(() => {
    if (!loading && !activeRequest.current && albums.length < total) void load(albums.length);
  }, [albums.length, load, loading, total]);
  useEffect(() => {
    const target = sentinel.current;
    if (!target) return;
    if (typeof IntersectionObserver === "undefined") return;
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((entry) => entry.isIntersecting)) loadMore();
    }, { root: scrollParent, rootMargin: "320px" });
    observer.observe(target);
    return () => observer.disconnect();
  }, [loadMore, scrollParent]);

  const toggleFavorite = async (id: string, favorite: boolean) => {
    if (favoriteBusy) return;
    setFavoriteBusy(id);
    try {
      await client.toggleFavorite(id, favorite);
      setAlbums((previous) => previous.map((album) => album.id === id ? { ...album, favorite } : album));
    } catch (reason) {
      const code = errorCode(reason);
      if (code === "unauthorized") onUnauthorized();
      else if (code !== "cancelled") setError(code);
    } finally { setFavoriteBusy(null); }
  };

  return <section className="artist-detail">
    <header className="artist-hero">
      <span className="artist-hero-art" aria-hidden="true">{artist.sourceId?.startsWith("plex-")
        ? <AlbumArtwork client={client} artwork={artist.id} source={remoteArtworkSource(artist.sourceId)} alt={artist.name} className="artist-portrait" />
        : <Disc3 size={46} strokeWidth={1.3} />}</span>
      <div className="artist-hero-copy"><h2>{artist.name}</h2>
        <small>{[sourceName, `${total} ${t.albums}`, ...genres].filter(Boolean).join(" · ")}</small>
      </div>
    </header>
    {albums.length ? <div className="library-grid">{albums.map((album) => <AlbumCard key={album.id}
      client={client} album={album} t={t} sourceName={sourceName || undefined} onOpen={albumCardOpenHandler(album.id, onOpenAlbum)} onPlay={onPlay}
      onFavorite={typeof album.favorite === "boolean" ? toggleFavorite : undefined} enabled={enabled}
      favoriteBusy={favoriteBusy === album.id} locale={locale} onUnauthorized={onUnauthorized}
      onAddToQueue={onAddToQueue} playlistEdit={playlistEdit} />)}</div> : null}
    {error ? <p className="collection-message error-message" role="alert">{errorText(locale, error) || t.libraryUnavailable}
      <button className="secondary-button" type="button" onClick={() => void load(albums.length ? albums.length : 0)}>{t.retry}</button></p> : null}
    {loading && !albums.length ? <p className="collection-message" role="status">{t.loading}</p> : null}
    {!loading && !error && !albums.length ? <p className="collection-message">{t.noAlbums}</p> : null}
    {albums.length < total ? <div ref={sentinel} className="catalog-sentinel" aria-hidden="true" /> : null}
  </section>;
}

function AlbumCard({
  client,
  album,
  t,
  sourceName,
  onOpen,
  onPlay,
  onFavorite,
  enabled,
  favoriteBusy = false,
  locale,
  onUnauthorized,
  onAddToQueue,
  playlistEdit,
}: {
  client: RemoteApiClient;
  album: LibraryAlbum;
  t: (typeof copy)[Locale];
  sourceName?: string;
  onOpen: () => void;
  onPlay: (album: string, index?: number, preparation?: LibraryAlbum["preparation"]) => void;
  onFavorite?: (album: string, enabled: boolean) => void;
  enabled: boolean;
  favoriteBusy?: boolean;
  locale: Locale;
  onUnauthorized: () => void;
  onAddToQueue?: (album: string, selection: TrackSelection, placement: "end" | "next") => void;
  playlistEdit: boolean;
}) {
  const sacdPreparation = useContext(SacdPreparationContext);
  const [playlistOpen, setPlaylistOpen] = useState(false);
  const primaryArtist = album.artistRefs?.[0];
  const preparing = album.preparation === "sacd" && sacdPreparation?.albumId === album.id
    && sacdPreparation.trackIndex === null
    && (sacdPreparation.phase === "preparing" || sacdPreparation.phase === "confirming");
  const actions = [
    ...(album.playable ? [{ label: preparing ? t.preparingSacd : t.playAlbum, run: () => onPlay(album.id, undefined, album.preparation) }] : []),
    { label: t.openAlbum, run: onOpen },
    ...(primaryArtist ? [{ label: t.goToArtist, run: () => requestArtistNavigation(primaryArtist, album.sourceId, sourceName || album.sourceName || undefined) }] : []),
    ...(onFavorite ? [{ label: album.favorite ? t.removeFavorite : t.addFavorite, run: () => onFavorite(album.id, !album.favorite) }] : []),
    ...(album.playable && album.queueable !== false && onAddToQueue ? [
      { label: t.addToQueue, run: () => onAddToQueue(album.id, {}, "end") },
      { label: t.playNext, run: () => onAddToQueue(album.id, {}, "next") },
    ] : []),
    ...(album.playable && album.playlistable !== false && playlistEdit ? [
      { label: t.addToPlaylist, run: () => setPlaylistOpen(true) },
    ] : []),
  ];
  return (
    <article className="library-card">
      <div className="library-cover">
        <button type="button" className="library-card-open" onClick={onOpen} aria-label={`${t.openAlbum}: ${album.title}`}>
          <AlbumArtwork client={client} artwork={album.artwork} source={remoteArtworkSource(album.sourceId)} alt="" className="card-art" />
        </button>
        {onFavorite ? <button type="button" className={"cover-action cover-favorite" + (album.favorite ? " active" : "")}
          disabled={!enabled || favoriteBusy} onClick={() => onFavorite(album.id, !album.favorite)} aria-pressed={Boolean(album.favorite)}
          aria-label={album.favorite ? t.removeFavorite : t.addFavorite} title={album.favorite ? t.removeFavorite : t.addFavorite}>
          <Heart size={19} fill={album.favorite ? "currentColor" : "none"} aria-hidden="true" />
        </button> : null}
        {album.playable ? <button type="button" className={"cover-action cover-play" + (preparing ? " is-preparing" : "")} disabled={!enabled} onClick={() => onPlay(album.id, undefined, album.preparation)}
          aria-busy={preparing || undefined} aria-label={preparing ? t.preparingSacd : `${t.playAlbum}: ${album.title}`} title={preparing ? t.preparingSacd : t.playAlbum}>
          {preparing ? <LoaderCircle className="play-preparing" size={19} aria-hidden="true" /> : <Play size={19} fill="currentColor" aria-hidden="true" />}
        </button> : null}
        <div className="cover-more"><ActionMenu label={`${t.moreActions} · ${album.title}`} disabled={!enabled} actions={actions} /></div>
      </div>
      <div className="library-card-title"><strong title={album.title}>{album.title}</strong>
        <small>{primaryArtist ? <button type="button" className="artist-inline"
          onClick={() => requestArtistNavigation(primaryArtist, album.sourceId, sourceName || album.sourceName || undefined)}>{primaryArtist.name}</button> : album.artist}
          {[album.year, sourceName || album.sourceName].filter(Boolean).map((value) => <span key={String(value)}> · {value}</span>)}</small></div>
      {playlistOpen ? <PlaylistPicker client={client} locale={locale} selection={{ album: album.id }}
        onClose={() => setPlaylistOpen(false)} onUnauthorized={onUnauthorized} /> : null}
    </article>
  );
}

function HomeDashboard({
  client,
  capabilities,
  enabled,
  onOpenAlbum,
  onPlay,
  onUnauthorized,
  locale,
  onNavigate,
  searchTerm,
  onSearchChange,
  onSearchSubmit,
  currentMedia,
  onAddToQueue,
  playlistEdit,
}: {
  client: RemoteApiClient;
  capabilities: RemoteCapabilities | null;
  enabled: boolean;
  onOpenAlbum: (id: string) => void;
  onPlay: (id: string, index?: number, preparation?: LibraryAlbum["preparation"]) => void;
  onUnauthorized: () => void;
  locale: Locale;
  onNavigate: (view: View) => void;
  searchTerm: string;
  onSearchChange: (value: string) => void;
  onSearchSubmit: () => void;
  currentMedia: string;
  onAddToQueue?: (album: string, selection: TrackSelection, placement: "end" | "next") => void;
  playlistEdit: boolean;
}) {
  const t = copy[locale];
  const hasSource = (capability: string) => capabilities?.sources.some((source) => source.capabilities?.includes(capability)) ?? false;
  const feature = (name: string) => capabilities?.features[name] === true;
  const cards: Array<{ view: View; label: string; icon: typeof Library; available: boolean }> = [
    { view: "library", label: t.collection, icon: Library, available: feature("collection") },
    { view: "explore", label: t.explore, icon: Compass, available: hasSource("explore") },
    { view: "favorites", label: t.favorites, icon: Heart, available: feature("favorites") },
    { view: "playlists", label: t.playlists, icon: ListMusic, available: feature("playlists") },
    { view: "radio", label: t.radio, icon: Radio, available: feature("radio") },
    { view: "sources", label: t.sources, icon: Server, available: (capabilities?.sources.length ?? 0) > 0 },
  ];
  const recentSource = capabilities?.sources.find((source) => source.capabilities?.includes("explore"))?.id;
  const favoritesAvailable = feature("favorites");
  const [recent, setRecent] = useState<LibraryAlbum[]>([]);
  const [favorites, setFavorites] = useState<LibraryAlbum[]>([]);
  const [listening, setListening] = useState<RecentListening[]>([]);
  const [favoriteBusy, setFavoriteBusy] = useState<string | null>(null);
  const toggleHomeFavorite = async (id: string, favorite: boolean) => {
    if (favoriteBusy || !enabled) return;
    setFavoriteBusy(id);
    try {
      await client.toggleFavorite(id, favorite);
      const album = [...recent, ...favorites].find((item) => item.id === id);
      setRecent((items) => items.map((item) => item.id === id ? { ...item, favorite } : item));
      setFavorites((items) => favorite
        ? album ? [{ ...album, favorite: true }, ...items.filter((item) => item.id !== id)] : items
        : items.filter((item) => item.id !== id));
    } catch (reason) {
      if (errorCode(reason) === "unauthorized") onUnauthorized();
    } finally { setFavoriteBusy(null); }
  };
  useEffect(() => {
    setRecent([]);
    setFavorites([]);
    if (!recentSource && !favoritesAvailable) return;
    const controller = new AbortController();
    if (recentSource) void client.getLibraryExplore(controller.signal, recentSource).then(({ added }) => {
      if (!controller.signal.aborted) setRecent(added.slice(0, 6));
    }).catch((reason: unknown) => { if (!controller.signal.aborted && errorCode(reason) === "unauthorized") onUnauthorized(); });
    if (favoritesAvailable) void client.getLibraryFavorites(0, controller.signal, "all").then(({ items }) => {
      if (!controller.signal.aborted) setFavorites(items.slice(0, 6));
    }).catch((reason: unknown) => { if (!controller.signal.aborted && errorCode(reason) === "unauthorized") onUnauthorized(); });
    return () => controller.abort();
  }, [client, favoritesAvailable, onUnauthorized, recentSource]);
  useEffect(() => {
    const controller = new AbortController();
    void client.getRecentListening(6, controller.signal).then((items) => {
      if (!controller.signal.aborted) setListening(items);
    }).catch((reason: unknown) => {
      if (!controller.signal.aborted && errorCode(reason) === "unauthorized") onUnauthorized();
    });
    return () => controller.abort();
  }, [client, currentMedia, onUnauthorized]);
  return (
    <section className="home-view" aria-label={t.openHome}>
      <form className="home-search" onSubmit={(event) => { event.preventDefault(); onSearchSubmit(); }}>
        <Search size={20} aria-hidden="true" />
        <label className="sr-only" htmlFor="remote-global-search">{t.searchMusic}</label>
        <input id="remote-global-search" type="search" value={searchTerm} onChange={(event) => onSearchChange(event.currentTarget.value)} placeholder={t.searchMusic} maxLength={120} />
        <button type="submit" aria-label={t.searchNav} title={t.searchNav}><ChevronRight size={20} aria-hidden="true" /></button>
      </form>
      <div className="home-section-heading"><h2>{t.library}</h2></div>
      <div className="home-card-grid">
        {cards.filter((card) => card.available).map(({ view, label, icon: Icon }) => (
          <button className="home-action-card" type="button" key={view} onClick={() => onNavigate(view)}>
            <span className="home-card-icon"><Icon size={30} strokeWidth={1.7} aria-hidden="true" /></span>
            <strong>{label}</strong>
          </button>
        ))}
      </div>
      {recent.length ? <section className="remote-subsection">
        <h2>{t.recentlyAdded}</h2>
        <div className="recent-grid">{recent.map((album) => <AlbumCard key={album.id}
          client={client} album={album} t={t} onOpen={albumCardOpenHandler(album.id, onOpenAlbum)} onPlay={onPlay}
          onFavorite={toggleHomeFavorite} favoriteBusy={favoriteBusy === album.id} enabled={enabled} locale={locale}
          onUnauthorized={onUnauthorized} onAddToQueue={onAddToQueue} playlistEdit={playlistEdit} />)}</div>
      </section> : null}
      {listening.length ? <section className="remote-subsection">
        <h2>{t.recentlyListened}</h2>
        <ol className="recent-listening">{listening.map((item, index) => <li key={`${item.playedAt}:${index}`}>
          <span className="recent-listening-copy"><strong>{item.title}</strong>
            <small>{[item.artist, item.album, item.source].filter(Boolean).join(" · ")}</small></span>
          <time dateTime={new Date(item.playedAt).toISOString()}>{new Date(item.playedAt).toLocaleDateString(locale, { month: "short", day: "numeric" })}</time>
        </li>)}</ol>
      </section> : null}
      {favorites.length ? <section className="remote-subsection">
        <div className="section-heading"><h2>{t.favorites}</h2><button type="button" className="text-action" onClick={() => onNavigate("favorites")}>{t.moreActions}</button></div>
        <div className="recent-grid">{favorites.map((album) => <AlbumCard key={album.id}
          client={client} album={album} t={t} onOpen={albumCardOpenHandler(album.id, onOpenAlbum)} onPlay={onPlay}
          onFavorite={toggleHomeFavorite} favoriteBusy={favoriteBusy === album.id} enabled={enabled} locale={locale}
          onUnauthorized={onUnauthorized} onAddToQueue={onAddToQueue} playlistEdit={playlistEdit} />)}</div>
      </section> : null}
    </section>
  );
}

function TrackFavorites({ client, locale, enabled, onPlay, onOpenAlbum, onUnauthorized }: {
  client: RemoteApiClient;
  locale: Locale;
  enabled: boolean;
  onPlay: (id: string, index?: number, preparation?: LibraryAlbum["preparation"]) => void;
  onOpenAlbum: (id: string) => void;
  onUnauthorized: () => void;
}) {
  const t = copy[locale];
  const [page, setPage] = useState<LibraryPage<FavoriteTrack> | null>(null);
  const [error, setError] = useState<RemoteErrorCode | null>(null);
  const [busy, setBusy] = useState(true);
  const request = useRef<AbortController | null>(null);
  const load = useCallback(async (offset: number, favorite?: FavoriteTrack) => {
    if (request.current) return;
    const controller = new AbortController();
    request.current = controller;
    setBusy(true);
    setError(null);
    try {
      if (favorite) {
        await client.toggleTrackFavorite(favorite.album, favorite.favoriteId, false, controller.signal);
        if (controller.signal.aborted) return;
        setPage((current) => current ? { ...current, items: current.items.filter(({ favoriteId }) => favoriteId !== favorite.favoriteId) } : null);
      }
      const next = await client.getTrackFavorites(offset, controller.signal);
      if (controller.signal.aborted) return;
      setPage((current) => offset && current ? { ...next, items: [...current.items, ...next.items] } : next);
    } catch (reason) {
      if (controller.signal.aborted) return;
      const code = errorCode(reason);
      if (code === "unauthorized") onUnauthorized();
      else if (code !== "cancelled") setError(code);
    } finally {
      if (request.current === controller) request.current = null;
      if (!controller.signal.aborted) setBusy(false);
    }
  }, [client, onUnauthorized]);
  useEffect(() => {
    void load(0);
    return () => { request.current?.abort(); request.current = null; };
  }, [load]);
  return <>
    <h2>Subsonic</h2>
    {error ? <p className="collection-message error-message" role="alert">{errorText(locale, error) || t.actionUnavailable}
      <button className="secondary-button" type="button" onClick={() => void load(0)}>{t.retry}</button></p> : null}
    {busy ? <p className="collection-message" role="status">{t.loading}</p> : null}
    {!busy && !error && !page?.items.length ? <p className="collection-message">{t.noFavoriteTracks}</p> : null}
    <ol className="album-track-list">{page?.items.map((track) => <li key={track.favoriteId} className="track-action-row">
      <button type="button" disabled={!enabled} onClick={() => onPlay(track.album, track.index)}>
        <Play size={17} aria-hidden="true" />
        <span className="album-track-copy"><strong>{track.title}</strong><small>{[track.artist, track.albumTitle].filter(Boolean).join(" · ")}</small></span>
        <span className="album-track-duration">{track.duration ? formatTime(track.duration) : ""}</span>
      </button>
      <ActionMenu label={`${t.moreActions} · ${track.title}`} actions={[
        { label: t.openAlbum, run: () => onOpenAlbum(track.album) },
        { label: t.removeFavorite, disabled: busy || !enabled, run: () => void load(0, track) },
      ]} />
    </li>)}</ol>
    {page && page.items.length < page.total && !error ? <button className="load-more" type="button"
      disabled={busy} onClick={() => void load(page.items.length)}>{busy ? t.loading : t.loadMore}</button> : null}
  </>;
}

function FavoritesPanel({ client, capabilities, locale, enabled, onPlay, onOpenAlbum, onUnauthorized, onAddToQueue, playlistEdit }: {
  client: RemoteApiClient; capabilities: RemoteCapabilities | null; locale: Locale; enabled: boolean;
  onPlay: (id: string, index?: number, preparation?: LibraryAlbum["preparation"]) => void; onOpenAlbum: (id: string) => void; onUnauthorized: () => void;
  onAddToQueue?: (album: string, selection: TrackSelection, placement: "end" | "next") => void; playlistEdit: boolean;
}) {
  const t = copy[locale];
  const trackFavorites = capabilities?.sources.some(({ capabilities: flags }) => flags?.includes("trackFavorites"));
  const [showTracks, setShowTracks] = useState(false);
  const [albums, setAlbums] = useState<LibraryAlbum[]>([]);
  const [offset, setOffset] = useState(0);
  const [total, setTotal] = useState(0);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<RemoteErrorCode | null>(null);
  const [attempt, setAttempt] = useState(0);
  const moreController = useRef<AbortController | null>(null);
  useEffect(() => {
    const controller = new AbortController();
    moreController.current?.abort(); moreController.current = null;
    setLoading(true); setError(null);
    void client.getLibraryFavorites(0, controller.signal, "all").then((page) => {
      if (controller.signal.aborted) return;
      setAlbums(page.items); setOffset(page.items.length); setTotal(page.total);
    }).catch((reason: unknown) => {
      if (!controller.signal.aborted) { const code = errorCode(reason); setError(code); if (code === "unauthorized") onUnauthorized(); }
    }).finally(() => { if (!controller.signal.aborted) setLoading(false); });
    return () => { controller.abort(); moreController.current?.abort(); moreController.current = null; };
  }, [attempt, client, onUnauthorized]);
  const remove = async (album: LibraryAlbum) => {
    if (busy || !enabled) return;
    setBusy(album.id); setError(null);
    try {
      await client.toggleFavorite(album.id, false);
      setAlbums((items) => items.filter((item) => item.id !== album.id));
      setOffset((value) => Math.max(0, value - 1));
      setTotal((value) => Math.max(0, value - 1));
    } catch (reason) { const code = errorCode(reason); setError(code); if (code === "unauthorized") onUnauthorized(); }
    finally { setBusy(null); }
  };
  const loadMore = async () => {
    if (loading || offset >= total) return;
    moreController.current?.abort();
    const controller = new AbortController(); moreController.current = controller; setLoading(true);
    try { const page = await client.getLibraryFavorites(offset, controller.signal, "all"); if (!controller.signal.aborted) { setAlbums((items) => [...items, ...page.items]); setOffset(page.offset + page.items.length); setTotal(page.total); } }
    catch (reason) { if (!controller.signal.aborted) { const code = errorCode(reason); setError(code); if (code === "unauthorized") onUnauthorized(); } }
    finally { if (!controller.signal.aborted) setLoading(false); }
  };
  return <section className="remote-section">
    {trackFavorites ? <div className="collection-mode-switch" role="group" aria-label={t.favorites}>
      <button type="button" aria-pressed={!showTracks} onClick={() => setShowTracks(false)}>{t.albums}</button>
      <button type="button" aria-pressed={showTracks} onClick={() => setShowTracks(true)}>{t.matches}</button>
    </div> : null}
    {showTracks && trackFavorites ? <TrackFavorites client={client} locale={locale} enabled={enabled}
      onPlay={onPlay} onOpenAlbum={onOpenAlbum} onUnauthorized={onUnauthorized} /> : <>
    {error && error !== "cancelled" ? <p className="collection-message error-message" role="alert">{errorText(locale, error) || t.actionUnavailable}
      <button className="secondary-button" type="button" onClick={() => setAttempt((value) => value + 1)}>{t.retry}</button></p> : null}
    {loading && albums.length === 0 ? <p className="collection-message" role="status">{t.loading}</p> : null}
    {!loading && !error && albums.length === 0 ? <p className="collection-message">{t.noFavoritesAll}</p> : null}
    <div className="library-grid">{albums.map((album) => <AlbumCard key={album.id} client={client}
      album={{ ...album, favorite: true }} t={t} sourceName={album.sourceName || t.localSource}
      onOpen={albumCardOpenHandler(album.id, onOpenAlbum)} onPlay={onPlay} onFavorite={() => void remove(album)}
      enabled={enabled} favoriteBusy={busy !== null || loading} locale={locale} onUnauthorized={onUnauthorized}
      onAddToQueue={onAddToQueue} playlistEdit={playlistEdit} />)}</div>
    {offset < total ? <button className="load-more" type="button" disabled={loading || busy !== null} onClick={() => void loadMore()}>
      {loading ? t.loading : t.loadMoreAlbums}</button> : null}
    </>}
  </section>;
}

function ExplorePanel({ client, capabilities, locale, enabled, source, onSourceChange, onPlay, onOpenAlbum, onUnauthorized, onAddToQueue, playlistEdit }: {
  client: RemoteApiClient;
  capabilities: RemoteCapabilities | null;
  locale: Locale;
  enabled: boolean;
  source: string | null;
  onSourceChange: (source: string) => void;
  onPlay: (id: string, index?: number, preparation?: LibraryAlbum["preparation"]) => void;
  onOpenAlbum: (id: string) => void;
  onUnauthorized: () => void;
  onAddToQueue?: (album: string, selection: TrackSelection, placement: "end" | "next") => void;
  playlistEdit: boolean;
}) {
  const t = copy[locale];
  const choices = capabilities?.sources.filter(({ capabilities: supported }) => supported?.includes("explore")) ?? [];
  const sourceGroups = useMemo(() => collectionSources(choices, t.localSource), [choices, t.localSource]);
  const visibleSourceChoices = useMemo(() => primarySourceChoices(sourceGroups), [sourceGroups]);
  const localSources = choices.filter(({ id }) => id.startsWith("sqlite-"));
  const plexLibraries = choices.filter(({ id }) => id.startsWith("plex-"));
  const active = choices.find(({ id }) => id === source)?.id ?? choices[0]?.id;
  const selectedFamily = active?.startsWith("sqlite-") ? "local"
    : active?.startsWith("plex-") ? "plex" : active;
  const [data, setData] = useState<{ suggested: LibraryAlbum[]; added: LibraryAlbum[] } | null>(null);
  const [error, setError] = useState<RemoteErrorCode | null>(null);
  const [loading, setLoading] = useState(true);
  const [favoriteBusy, setFavoriteBusy] = useState<string | null>(null);
  useEffect(() => {
    setData(null);
    setError(null);
    setLoading(Boolean(active));
    if (!active) return;
    const controller = new AbortController();
    void client.getLibraryExplore(controller.signal, active).then((value) => {
      if (!controller.signal.aborted) setData(value);
    }).catch((reason: unknown) => {
      if (controller.signal.aborted) return;
      const code = errorCode(reason);
      if (code === "unauthorized") onUnauthorized();
      else if (code !== "cancelled") setError(code);
    }).finally(() => {
      if (!controller.signal.aborted) setLoading(false);
    });
    return () => controller.abort();
  }, [active, client, onUnauthorized]);
  const groups = data ? [
    { key: "suggested", title: t.suggested, albums: data.suggested },
    { key: "added", title: t.recentlyAdded, albums: data.added },
  ].filter(({ albums }) => albums.length) : [];
  const toggleExploreFavorite = async (id: string, favorite: boolean) => {
    if (favoriteBusy || !enabled) return;
    setFavoriteBusy(id);
    try {
      await client.toggleFavorite(id, favorite);
      setData((current) => current ? {
        ...current,
        suggested: current.suggested.map((album) => album.id === id ? { ...album, favorite } : album),
        added: current.added.map((album) => album.id === id ? { ...album, favorite } : album),
      } : current);
    } catch (reason) {
      const code = errorCode(reason);
      if (code === "unauthorized") onUnauthorized(); else setError(code);
    } finally { setFavoriteBusy(null); }
  };
  return <section className="remote-section">
    {visibleSourceChoices.length > 1 ? <div className="collection-mode-switch source-chips" role="group" aria-label={t.selectSource}>
      {visibleSourceChoices.map((item) => {
        const family = item.id === null ? "local" : item.id;
        const current = family === "local" ? selectedFamily === "local"
          : family === "plex" ? selectedFamily === "plex" : item.id === active;
        return <button type="button" key={item.id ?? "local"} onClick={() => {
          if (family === "local") onSourceChange(active?.startsWith("sqlite-") ? active : localSources[0]?.id ?? "");
          else if (family === "plex") onSourceChange(active?.startsWith("plex-") ? active : plexLibraries[0]?.id ?? "");
          else if (item.id) onSourceChange(item.id);
        }} aria-pressed={current}>{item.name}</button>;
      })}
    </div> : null}
    {selectedFamily === "local" && localSources.length > 1 ? <LibrarySelector
      className="library-select"
      items={localSources}
      value={active ?? localSources[0].id}
      label={t.selectSource}
      onChange={(value) => { if (value) onSourceChange(value); }}
    /> : null}
    {selectedFamily === "plex" && plexLibraries.length > 1 ? <LibrarySelector
      className="library-select"
      items={plexLibraries}
      value={active ?? plexLibraries[0].id}
      label={t.selectSource}
      formatName={(item) => item.name.replace(/^Plex\s*[·:]\s*/u, "")}
      onChange={(value) => { if (value) onSourceChange(value); }}
    /> : null}
    {loading ? <p className="collection-message" role="status">{t.loading}</p> : null}
    {error ? <p className="collection-message error-message" role="alert">{errorText(locale, error) || t.actionUnavailable}</p> : null}
    {!loading && !error && !groups.length ? <p className="collection-message">{active ? t.noAlbums : t.sourceUnavailable}</p> : null}
    {groups.map(({ key, title, albums }) => <section key={key} className="remote-subsection"><h2>{title}</h2>
      <div className="library-grid">{albums.map((album) => <AlbumCard key={album.id} client={client} album={album} t={t}
        onOpen={albumCardOpenHandler(album.id, onOpenAlbum)} onPlay={onPlay} onFavorite={toggleExploreFavorite}
        favoriteBusy={favoriteBusy === album.id} enabled={enabled} locale={locale} onUnauthorized={onUnauthorized}
        onAddToQueue={onAddToQueue} playlistEdit={playlistEdit} />)}</div>
    </section>)}
  </section>;
}

function RemoteDialog({ title, onClose, children }: {
  title: string;
  onClose: () => void;
  children: ReactNode;
}) {
  const element = useRef<HTMLDialogElement>(null);
  const onCloseRef = useRef(onClose);
  useEffect(() => { onCloseRef.current = onClose; }, [onClose]);
  useEffect(() => {
    const dialog = element.current;
    if (!dialog) return;
    const back = () => onCloseRef.current();
    window.addEventListener("sonante-remote-dialog-back", back);
    dialog.showModal();
    return () => { window.removeEventListener("sonante-remote-dialog-back", back); dialog.close(); };
  }, []);
  return <dialog className="remote-dialog" ref={element} aria-label={title}
    onCancel={(event) => { event.preventDefault(); onClose(); }}>
    <h2>{title}</h2>
    {children}
  </dialog>;
}

function PlaylistPicker({ client, locale, selection, onClose, onUnauthorized }: {
  client: RemoteApiClient;
  locale: Locale;
  selection: TrackSelection & { album: string };
  onClose: () => void;
  onUnauthorized: () => void;
}) {
  const t = copy[locale];
  const [items, setItems] = useState<RemotePlaylist[]>([]);
  const [total, setTotal] = useState(0);
  const [busy, setBusy] = useState(true);
  const [error, setError] = useState<RemoteErrorCode | null>(null);
  const request = useRef<AbortController | null>(null);
  const run = useCallback(async (operation: (signal: AbortSignal) => Promise<void>) => {
    if (request.current) return;
    const controller = new AbortController();
    request.current = controller;
    setBusy(true);
    setError(null);
    try {
      await operation(controller.signal);
    } catch (reason) {
      if (controller.signal.aborted) return;
      const code = errorCode(reason);
      if (code === "unauthorized") onUnauthorized();
      else if (code !== "cancelled") setError(code);
    } finally {
      if (request.current === controller) request.current = null;
      if (!controller.signal.aborted) setBusy(false);
    }
  }, [onUnauthorized]);

  const load = useCallback((offset: number) => run(async (signal) => {
    const page = await client.getPlaylists(offset, signal);
    if (signal.aborted) return;
    setItems((current) => offset ? [...current, ...page.items] : page.items);
    setTotal(page.total);
  }), [client, run]);
  useEffect(() => {
    void load(0);
    return () => { request.current?.abort(); request.current = null; };
  }, [load]);

  const add = (id: string) => run(async (signal) => {
    const { revision } = await client.getPlaylist(id, 0, signal);
    if (signal.aborted) return;
    await client.editPlaylist({ action: "add", playlist: id, revision, ...selection }, signal);
    if (!signal.aborted) onClose();
  });

  return <RemoteDialog title={t.addToPlaylist} onClose={onClose}>
    {error ? <p className="error-message" role="alert">{errorText(locale, error) || t.actionUnavailable}</p> : null}
    {busy ? <p className="muted" role="status">{t.loading}</p> : null}
    {!items.length && !busy && !error ? <p className="muted">{t.noPlaylists}</p> : null}
    <ul className="catalog-list">{items.map((item) => <li key={item.id}><button type="button" disabled={busy}
      onClick={() => void add(item.id)}><span>{item.name}</span></button></li>)}</ul>
    <div className="section-actions">
      {items.length < total || error && !items.length ? <button className="secondary-button" type="button" disabled={busy}
        onClick={() => void load(items.length)}>{error ? t.retry : t.loadMore}</button> : null}
      <button className="secondary-button" type="button" disabled={busy} onClick={onClose}>{t.cancel}</button>
    </div>
  </RemoteDialog>;
}

function PlaylistsPanel({ client, locale, enabled, editable, selected, onSelect, onPlay, onUnauthorized }: {
  client: RemoteApiClient;
  locale: Locale;
  enabled: boolean;
  editable: boolean;
  selected: string | null;
  onSelect: (id: string | null) => void;
  onPlay: (id: string, revision: string, index?: number) => void;
  onUnauthorized: () => void;
}) {
  const t = copy[locale];
  const [list, setList] = useState<LibraryPage<RemotePlaylist> | null>(null);
  const [detail, setDetail] = useState<RemotePlaylistDetail | null>(null);
  const [dialog, setDialog] = useState<"create" | "rename" | "delete" | null>(null);
  const [name, setName] = useState("");
  const [loading, setLoading] = useState(true);
  const [mutation, setMutation] = useState(false);
  const [error, setError] = useState<RemoteErrorCode | null>(null);
  const reads = useRef<AbortController | null>(null);
  const edit = useRef<AbortController | null>(null);

  const reportError = useCallback((reason: unknown) => {
    const code = errorCode(reason);
    if (code === "unauthorized") onUnauthorized();
    else if (code !== "cancelled") setError(code);
  }, [onUnauthorized]);

  const load = useCallback(async (id: string | null, offset = 0, expectedRevision?: string) => {
    reads.current?.abort();
    const controller = new AbortController();
    reads.current = controller;
    setLoading(true);
    setError(null);
    try {
      if (id) {
        let next = await client.getPlaylist(id, offset, controller.signal);
        if (controller.signal.aborted) return;
        if (offset && next.revision !== expectedRevision) {
          next = await client.getPlaylist(id, 0, controller.signal);
          if (!controller.signal.aborted) setDetail(next);
        } else {
          setDetail((current) => current && offset ? { ...next, items: [...current.items, ...next.items] } : next);
        }
      } else {
        const next = await client.getPlaylists(offset, controller.signal);
        if (!controller.signal.aborted) setList((current) =>
          offset && current ? { ...next, items: [...current.items, ...next.items] } : next);
      }
    } catch (reason) {
      if (!controller.signal.aborted) reportError(reason);
    } finally {
      if (reads.current === controller) reads.current = null;
      if (!controller.signal.aborted) setLoading(false);
    }
  }, [client, reportError]);

  useEffect(() => {
    setDialog(null);
    setDetail(null);
    setMutation(false);
    void load(selected);
    return () => {
      reads.current?.abort();
      reads.current = null;
      edit.current?.abort();
      edit.current = null;
    };
  }, [load, selected]);

  const mutate = async (command: PlaylistEdit) => {
    if (!enabled || !editable || edit.current) return;
    const controller = new AbortController();
    edit.current = controller;
    setMutation(true);
    setError(null);
    try {
      const id = await client.editPlaylist(command, controller.signal);
      if (controller.signal.aborted) return;
      setDialog(null);
      if (command.action === "create") onSelect(id);
      else if (command.action === "delete") onSelect(null);
      else await load(id);
    } catch (reason) {
      if (controller.signal.aborted) return;
      if (errorCode(reason) === "changed") {
        setDialog(null);
        await load(selected);
        if (!controller.signal.aborted) setError("changed");
      } else reportError(reason);
    } finally {
      if (edit.current === controller) edit.current = null;
      if (!controller.signal.aborted) setMutation(false);
    }
  };

  const available = enabled && !mutation;
  const canManage = available && editable && !loading;
  const title = dialog === "create" ? t.createPlaylist : dialog === "rename" ? t.renamePlaylist : t.deletePlaylist;
  const itemKey = detail ? { playlist: detail.id, revision: detail.revision } : null;
  const metadata = list?.items.find(({ id }) => id === selected);
  const playableAll = detail && detail.total > 0 && (metadata
    ? metadata.playableCount === metadata.trackCount
    : detail.items.length === detail.total && detail.items.every(({ playable }) => playable));

  return <section className="remote-section">
    {selected ? detail && itemKey ? <>
      <div className="section-heading">
        <div><h2>{detail.name}</h2><p className="muted">{detail.total} {t.tracks} · {t.playlistOwner}</p></div>
        {editable ? <ActionMenu label={t.moreActions} disabled={!canManage} actions={[
          { label: t.renamePlaylist, run: () => { setName(detail.name); setDialog("rename"); } },
          { label: t.deletePlaylist, run: () => setDialog("delete") },
        ]} /> : null}
      </div>
      {detail.total ? <button className="primary-button playlist-play-all" type="button" disabled={!available || !playableAll}
        onClick={() => onPlay(detail.id, detail.revision)}><Play size={17} fill="currentColor" aria-hidden="true" />{t.playPlaylist}</button>
        : <p className="collection-message">{t.noPlaylistTracks}</p>}
      {metadata && metadata.playableCount !== metadata.trackCount ? <p className="collection-message">{t.unavailableTracks}</p> : null}
      <ol className="album-track-list">{detail.items.map((item, index) => {
        const above = detail.items[index - 1]?.id;
        const below = detail.items[index + 1]?.id;
        const move = (target: string) => void mutate({ action: "move", ...itemKey, item: item.id, target });
        return <li className="track-action-row" key={item.id}>
          <button type="button" disabled={!available || !item.playable} onClick={() => onPlay(detail.id, detail.revision, item.index)}>
            <span className="album-track-number">{item.index + 1}</span>
            <span className="album-track-copy"><strong>{item.title}</strong><small>{[item.artist, item.album, item.source].filter(Boolean).join(" · ")}</small></span>
            <span className="album-track-duration">{item.duration ? formatTime(item.duration) : ""}</span>
          </button>
          {editable ? <ActionMenu label={`${t.moreActions} · ${item.title}`} disabled={!canManage} actions={[
            { label: t.moveUp, disabled: !above, run: () => { if (above) move(above); } },
            { label: t.moveDown, disabled: !below, run: () => { if (below) move(below); } },
            { label: t.removeTrack, run: () => void mutate({ action: "remove", ...itemKey, item: item.id }) },
          ]} /> : null}
        </li>;
      })}</ol>
      {detail.items.length < detail.total ? <button className="load-more" type="button" disabled={loading || mutation}
        onClick={() => void load(selected, detail.items.length, detail.revision)}>{t.loadMore}</button> : null}
    </> : null : <>
      <div className="section-actions">
        {editable ? <button className="primary-button" type="button" disabled={!canManage} onClick={() => {
          setName(""); setDialog("create");
        }}>{t.createPlaylist}</button> : null}
        <button className="icon-button" type="button" disabled={loading || mutation} aria-label={t.refreshInfo}
          onClick={() => void load(null)}><RefreshCw size={18} aria-hidden="true" /></button>
      </div>
      {!loading && !error && !list?.items.length ? <p className="collection-message">{t.noPlaylists}</p> : null}
      <div className="playlist-grid">{list?.items.map((playlist) => <button className="playlist-card" key={playlist.id}
        type="button" onClick={() => onSelect(playlist.id)}>
        <span className="home-card-icon"><ListMusic size={23} aria-hidden="true" /></span>
        <span className="playlist-card-copy"><strong>{playlist.name}</strong>
          <small>{playlist.trackCount} {t.tracks} · {t.playlistOwner}</small></span>
        <ChevronRight size={18} aria-hidden="true" />
      </button>)}</div>
      {list && list.items.length < list.total ? <button className="load-more" type="button" disabled={loading || mutation}
        onClick={() => void load(null, list.items.length)}>{t.loadMore}</button> : null}
    </>}
    {loading || mutation ? <p className="collection-message" role="status">{t.loading}</p> : null}
    {error && !dialog ? <p className="collection-message error-message" role="alert">{errorText(locale, error) || t.actionUnavailable}
      <button className="secondary-button" type="button" disabled={loading || mutation} onClick={() => void load(selected)}>{t.retry}</button></p> : null}
    {dialog ? <RemoteDialog title={title} onClose={() => { if (!mutation) setDialog(null); }}>
      <form onSubmit={(event) => {
        event.preventDefault();
        if (dialog === "create") void mutate({ action: "create", name: name.trim() });
        else if (itemKey && dialog === "rename") void mutate({ action: "rename", ...itemKey, name: name.trim() });
        else if (itemKey) void mutate({ action: "delete", ...itemKey, confirmed: true });
      }}>
        {dialog === "delete" ? <p>{t.deletePlaylistQuestion} <strong>{detail?.name}</strong></p>
          : <label>{t.playlistName}<input required maxLength={128} value={name} disabled={mutation}
            onChange={(event) => setName(event.currentTarget.value)} /></label>}
        {error ? <p className="error-message" role="alert">{errorText(locale, error) || t.actionUnavailable}</p> : null}
        <div className="section-actions">
          <button className="secondary-button" type="button" disabled={mutation} onClick={() => setDialog(null)}>{t.cancel}</button>
          <button className="primary-button" type="submit" disabled={mutation || !available || (dialog !== "delete" && !name.trim())}>
            {mutation ? t.loading : dialog === "delete" ? t.deletePlaylist : t.save}
          </button>
        </div>
      </form>
    </RemoteDialog> : null}
  </section>;
}

function RadioPanel({ client, locale, enabled, busy, onPlay, onUnauthorized }: {
  client: RemoteApiClient; locale: Locale; enabled: boolean; busy: boolean; onPlay: (id: string) => void; onUnauthorized: () => void;
}) {
  const t = copy[locale];
  const [filters, setFilters] = useState<RadioFilters | null>(null);
  const [favorites, setFavorites] = useState<RadioStation[]>([]);
  const [results, setResults] = useState<RadioStation[]>([]);
  const [name, setName] = useState(""); const [country, setCountry] = useState(""); const [genre, setGenre] = useState("");
  const [mode, setMode] = useState<"search" | "favorites">("search");
  const [offset, setOffset] = useState(0); const [hasMore, setHasMore] = useState(false);
  const [loading, setLoading] = useState(true); const [searching, setSearching] = useState(false); const [error, setError] = useState<RemoteErrorCode | null>(null);
  const [attempt, setAttempt] = useState(0);
  const searchGeneration = useRef(0);
  const searchController = useRef<AbortController | null>(null);
  useEffect(() => () => searchController.current?.abort(), []);
  useEffect(() => {
    const controller = new AbortController(); setLoading(true); setError(null);
    const handleFailure = (reason: unknown) => {
      if (controller.signal.aborted) return;
      const code = errorCode(reason); setError(code); if (code === "unauthorized") onUnauthorized();
    };
    void client.getRadioFilters(controller.signal).then((value) => { if (!controller.signal.aborted) setFilters(value); }).catch(handleFailure);
    void Promise.all([
      client.searchRadio({ offset: 0 }, controller.signal),
      client.getRadioFavorites(0, controller.signal),
    ]).then(([directory, favoritePage]) => {
      if (controller.signal.aborted) return;
      setResults(directory.items);
      setOffset(directory.offset + directory.items.length);
      setHasMore(directory.hasMore === true);
      setFavorites(favoritePage.items);
    }).catch(handleFailure).finally(() => { if (!controller.signal.aborted) setLoading(false); });
    return () => controller.abort();
  }, [attempt, client, onUnauthorized]);
  const runSearch = async (event?: FormEvent<HTMLFormElement>, nextOffset = 0, append = false) => {
    event?.preventDefault();
    if (searching) return;
    searchController.current?.abort();
    const controller = new AbortController(); searchController.current = controller;
    const generation = ++searchGeneration.current;
    setSearching(true); setError(null);
    try { const page = await client.searchRadio({ name, country, genre, offset: nextOffset }, controller.signal); if (controller.signal.aborted || generation !== searchGeneration.current) return; setResults((items) => append ? [...items, ...page.items] : page.items); setOffset(nextOffset + page.limit); setHasMore(page.hasMore === true); setMode("search"); }
    catch (reason) { if (controller.signal.aborted || generation !== searchGeneration.current) return; const code = errorCode(reason); setError(code); if (code === "unauthorized") onUnauthorized(); }
    finally { if (generation === searchGeneration.current) setSearching(false); }
  };
  const toggle = async (station: RadioStation) => {
    if (busy) return;
    const next = !station.favorite;
    try { await client.toggleRadioFavorite(station.id, next); const value = { ...station, favorite: next }; setResults((items) => items.map((item) => item.id === station.id ? value : item)); setFavorites((items) => next ? [value, ...items.filter((item) => item.id !== station.id)] : items.filter((item) => item.id !== station.id)); }
    catch (reason) { const code = errorCode(reason); setError(code); if (code === "unauthorized") onUnauthorized(); }
  };
  const stations = mode === "favorites" ? favorites : results;
  return <section className="remote-section"><div className="section-actions"><button className="icon-button" type="button" onClick={() => setAttempt((value) => value + 1)} aria-label={t.refresh}><RefreshCw size={17}/></button></div>
    <div className="collection-mode-switch"><button type="button" aria-pressed={mode === "search"} onClick={() => setMode("search")}>{t.stationSearch}</button><button type="button" aria-pressed={mode === "favorites"} onClick={() => setMode("favorites")}>{t.radioFavorites}</button></div>
    {mode === "search" ? <form className="radio-search-form" onSubmit={(event) => void runSearch(event)}><label><span>{t.stationName}</span><input value={name} maxLength={120} onChange={(event) => setName(event.currentTarget.value)} /></label><label><span>{t.country}</span><select value={country} onChange={(event) => setCountry(event.currentTarget.value)}><option value="">{t.anyCountry}</option>{filters?.countries.map((item) => <option key={item.name} value={item.name}>{item.name}</option>)}</select></label><label><span>{t.genre}</span><select value={genre} onChange={(event) => setGenre(event.currentTarget.value)}><option value="">{t.anyGenre}</option>{filters?.genres.map((item) => <option key={item.name} value={item.name}>{item.name}</option>)}</select></label><button className="primary-button" type="submit" disabled={searching || loading}><Search size={16}/>{searching ? t.loading : t.searchStations}</button></form> : null}
    {error ? <p className="collection-message error-message" role="alert">{errorText(locale,error) || t.actionUnavailable}</p> : null}{loading && !filters ? <p className="collection-message">{t.loading}</p> : null}
    {!loading && stations.length === 0 && !searching && !error ? <p className="empty-card"><Radio size={22}/>{mode === "favorites" ? t.noFavoritesAll : t.noRadioStations}</p> : null}
    <div className="station-list">{stations.map((station) => <article className="station-row" key={station.id}><span className="station-icon"><Radio size={19}/></span><span className="station-copy"><strong>{station.name}</strong><small>{[station.countryCode, station.tags.slice(0,3).join(" · "), station.codec && `${station.codec} ${station.bitrate ? `${station.bitrate} kbps` : ""}`].filter(Boolean).join(" · ") || (station.manual ? t.manualStation : t.radioDirectory)}</small></span><button className="icon-button favorite-toggle" type="button" disabled={!enabled || busy} onClick={() => void toggle(station)} aria-label={station.favorite ? t.removeStationFavorite : t.addStationFavorite} title={station.favorite ? t.removeStationFavorite : t.addStationFavorite}><Heart size={17} fill={station.favorite ? "currentColor" : "none"}/></button><button className="mini-play" type="button" disabled={!enabled || busy} onClick={() => onPlay(station.id)} aria-label={t.playStation} title={t.playStation}><Play size={17} fill="currentColor"/></button></article>)}</div>
    {mode === "search" && hasMore ? <button className="load-more" type="button" disabled={searching} onClick={() => void runSearch(undefined, offset, true)}>{searching ? t.loading : t.moreStations}</button> : null}
  </section>;
}

function AudioPanel({ client, locale, snapshot, onUnauthorized }: {
  client: RemoteApiClient;
  locale: Locale;
  snapshot: RemoteSnapshot | null;
  onUnauthorized: () => void;
}) {
  const t = copy[locale];
  const [info, setInfo] = useState<RemoteAudioInfo | null>(null);
  const [error, setError] = useState<RemoteErrorCode | null>(null);
  const [loading, setLoading] = useState(true);
  const [attempt, setAttempt] = useState(0);
  const media = snapshot?.media;
  const hasMedia = Boolean(media) && snapshot?.state !== "stop";
  const transportEpoch = snapshot?.output_transport?.epoch;

  useEffect(() => {
    const controller = new AbortController();
    setLoading(true);
    setInfo(null);
    setError(null);
    void client.getAudioInfo(controller.signal).then((value) => {
      if (!controller.signal.aborted) setInfo(value);
    }).catch((reason: unknown) => {
      if (controller.signal.aborted) return;
      const code = errorCode(reason);
      if (code === "unauthorized") onUnauthorized();
      else if (code !== "cancelled") setError(code);
    }).finally(() => {
      if (!controller.signal.aborted) setLoading(false);
    });
    return () => controller.abort();
  }, [attempt, client, media, onUnauthorized, snapshot?.state, transportEpoch]);

  const details = info?.signalPathDetails;
  const transport = details?.transport;
  const rate = (value: number) => value >= 1_000_000
    ? `${(value / 1_000_000).toLocaleString(locale, { maximumFractionDigits: 6 })} MHz`
    : value >= 1000 ? `${(value / 1000).toLocaleString(locale, { maximumFractionDigits: 3 })} kHz` : `${value} Hz`;

  const stages: Array<[string, string | null | undefined]> = [
    [t.musicSource, snapshot?.source || null],
    [t.playbackEngine, hasMedia ? "MPD" : null],
    [t.mpdFormat, (snapshot?.audio_format || details?.inputFormat) ? formatAudioFormat(snapshot?.audio_format || details?.inputFormat || "", locale) || snapshot?.audio_format || details?.inputFormat : null],
    [t.dspState, info?.dsp?.verified && info.dsp.inPath ? `CamillaDSP${info.dsp.profile ? ` · ${info.dsp.profile}` : ` · ${t.verified}`}` : null],
    [t.outputTransport, transport ? [
      transport.kind === "pcm" ? t.pcm : transport.kind === "native_dsd" ? t.nativeDsd : "DoP",
      transport.source_rate === transport.output_rate ? rate(transport.output_rate)
        : `${rate(transport.source_rate)} → ${rate(transport.output_rate)}`,
      `${transport.channels} ch`,
    ].join(" · ") : null],
    [t.confirmedOutput, details?.output ? `${details.output.format} · ${rate(details.output.rate)} · ${details.output.channels} ch` : null],
    [t.accessMode, details?.confirmedAccess === "shared" ? t.sharedAccess : details?.confirmedAccess === "exclusive" ? t.exclusiveAccess : null],
    [t.destination, details?.confirmedDestination === "system_default" ? t.systemDefault : details?.confirmedDestination === "device" ? t.outputDevice : null],
  ];
  const visible = (hasMedia ? stages : []).filter((stage): stage is [string, string] => Boolean(stage[1]));

  return <section className="remote-section">
    <div className="section-actions"><button className="secondary-button" type="button" disabled={loading}
      onClick={() => setAttempt((value) => value + 1)}><RefreshCw size={17} aria-hidden="true" />{t.refreshInfo}</button></div>
    {loading ? <p className="collection-message" role="status">{t.loading}</p> : null}
    {error ? <p className="collection-message error-message" role="alert">{errorText(locale, error) || t.actionUnavailable}</p> : null}
    {visible.length ? <ol className="signal-stages">{visible.map(([label, value]) => (
      <li className="info-card" key={label}><small>{label}</small><strong>{value}</strong></li>
    ))}</ol> : !loading && !error ? <p className="collection-message">{t.audioUnknown}</p> : null}
  </section>;
}

function SourcesPanel({ capabilities, locale, onSource }: { capabilities: RemoteCapabilities | null; locale: Locale; onSource: (id: string) => void }) {
  const t = copy[locale];
  const labels: Record<string,string> = { albums: t.albums, artists: t.artists, genres: t.genreFilter, search: t.searchNav, favorites: t.favorites, playlists: t.playlists, explore: t.explore };
  return <section className="remote-section">
    <p className="source-browse-hint">{t.sourceBrowseHint}</p>
    {!capabilities?.sources.length ? <p className="collection-message">{t.sourceUnavailable}</p> : <div className="source-list">{capabilities.sources.map((source) => (
      <button className="source-card" type="button" key={source.id} onClick={() => onSource(source.id)}>
        <span className="station-icon"><Server size={21} aria-hidden="true" /></span>
        <span className="station-copy"><strong>{source.name}</strong>
          <small>{[source.trackCount === null ? "" : `${source.trackCount} ${t.tracks}`, ...(source.capabilities ?? []).map((key) => labels[key]).filter(Boolean)].join(" · ")}</small>
        </span>
        <ChevronRight size={20} aria-hidden="true" />
      </button>
    ))}</div>}
  </section>;
}

function SettingsPanel({ capabilities, androidRemote, locale, setLocale, layout, setLayout, collectionLayout, setCollectionLayout, connection, snapshot, onDisconnect, onAudio }: {
  capabilities: RemoteCapabilities | null; androidRemote: boolean; locale: Locale; setLocale: (locale: Locale) => void;
  layout: "cover" | "poster"; setLayout: (layout: "cover" | "poster") => void;
  collectionLayout: "standard" | "compact"; setCollectionLayout: (layout: "standard" | "compact") => void;
  connection: Connection; snapshot: RemoteSnapshot | null; onDisconnect: () => void; onAudio: () => void;
}) {
  const t = copy[locale];
  const [dialog, setDialog] = useState<"language" | "collection" | "presentation" | "connection" | "about" | "security" | null>(null);
  const connectionText = connection === "connected" ? t.connected
    : connection === "reconnecting" ? t.connectionReconnecting
      : connection === "disconnected" ? t.connectionDisconnected : t.connecting;
  const row = (Icon: typeof Server, label: string, value: string, onClick: () => void) => <button className="settings-action" type="button" onClick={onClick}>
    <Icon size={19} aria-hidden="true" /><span className="settings-row-copy"><strong>{label}</strong><small>{value}</small></span><ChevronRight size={18} aria-hidden="true" />
  </button>;
  const title = dialog === "language" ? t.language : dialog === "collection" ? t.layoutCollection
    : dialog === "presentation" ? t.layout : dialog === "connection" ? t.connectionDetails
      : dialog === "about" ? t.aboutSonante : t.security;
  const choice = (label: string, current: boolean, apply: () => void) => <button className="settings-choice" type="button" aria-pressed={current} onClick={apply}>
    <span>{label}</span>{current ? <Check size={18} aria-hidden="true" /> : <ChevronRight size={18} aria-hidden="true" />}
  </button>;
  return <section className="remote-section settings-screen">
    <div className="settings-groups">
      <section className="settings-group"><h2>{t.appearance}</h2>
        {row(Languages, t.language, locale === "en" ? "English" : "Português (Brasil)", () => setDialog("language"))}
        {row(Grid2X2, t.layoutCollection, collectionLayout === "compact" ? t.compactCollection : t.standardCollection, () => setDialog("collection"))}
        {row(Image, t.layout, layout === "poster" ? t.poster : t.cover, () => setDialog("presentation"))}
      </section>
      <section className="settings-group"><h2>{t.deviceSettings}</h2>
        {row(Server, t.serverName, capabilities?.serverName || connectionText, () => setDialog("connection"))}
        {androidRemote ? <a className="settings-action" href="/remote/select-server"><Server size={19} aria-hidden="true" /><span className="settings-row-copy"><strong>{t.changeServer}</strong></span><ChevronRight size={18} aria-hidden="true" /></a>
          : row(Server, t.disconnect, t.serverName, onDisconnect)}
      </section>
      <section className="settings-group"><h2>{t.playbackSettings}</h2>
        {row(AudioLines, t.signalPath, snapshot?.audio_format ? formatAudioFormat(snapshot.audio_format, locale) || snapshot.audio_format : t.audioUnknown, onAudio)}
      </section>
      <section className="settings-group"><h2>{t.about}</h2>
        {row(Info, t.aboutSonante, capabilities?.desktopVersion || t.audioUnknown, () => setDialog("about"))}
        {row(Server, t.security, "HTTP", () => setDialog("security"))}
      </section>
    </div>
    {dialog ? <RemoteDialog title={title} onClose={() => setDialog(null)}>
      {dialog === "language" ? <div className="settings-dialog-options">
        {choice("English", locale === "en", () => { setLocale("en"); setDialog(null); })}
        {choice("Português (Brasil)", locale === "pt-BR", () => { setLocale("pt-BR"); setDialog(null); })}
      </div> : dialog === "collection" ? <div className="settings-dialog-options">
        {choice(t.standardCollection, collectionLayout === "standard", () => { setCollectionLayout("standard"); setDialog(null); })}
        {choice(t.compactCollection, collectionLayout === "compact", () => { setCollectionLayout("compact"); setDialog(null); })}
      </div> : dialog === "presentation" ? <div className="settings-dialog-options">
        {choice(t.cover, layout === "cover", () => { setLayout("cover"); setDialog(null); })}
        {choice(t.poster, layout === "poster", () => { setLayout("poster"); setDialog(null); })}
      </div> : dialog === "connection" ? <div className="settings-dialog-details">
        <p><strong>{capabilities?.serverName || t.serverName}</strong><span>{connectionText}</span></p>
        <p><strong>{t.serverAddress}</strong><span>{globalThis.location?.origin || "—"}</span></p>
      </div> : dialog === "about" ? <div className="settings-dialog-details">
        <p><strong>{t.desktopVersion}</strong><span>{capabilities?.desktopVersion || t.audioUnknown}</span></p>
        <p><strong>{t.protocolVersion}</strong><span>{capabilities?.protocolVersion || t.audioUnknown}</span></p>
      </div> : <p className="settings-dialog-copy">{t.settingsHttp}</p>}
      <button className="secondary-button settings-dialog-close" type="button" onClick={() => setDialog(null)}>{t.cancel}</button>
    </RemoteDialog> : null}
  </section>;
}

function SacdPreparationNotice({ feedback, locale }: { feedback: SacdPlaybackFeedback; locale: Locale }) {
  const t = copy[locale];
  const preparing = feedback.phase === "preparing" || feedback.phase === "confirming";
  const message = preparing ? t.preparingSacd
    : feedback.phase === "cancelled" ? t.sacdPreparationCancelled : t.sacdPreparationFailed;
  return <p className="sacd-preparation-status" role="status" aria-live="polite">
    {preparing ? <LoaderCircle className="play-preparing" size={16} aria-hidden="true" /> : null}{message}
  </p>;
}

function MiniPlayer({
  snapshot,
  preparation,
  artwork,
  locale,
  enabled,
  onToggle,
  onNext,
  onOpenNow,
}: {
  snapshot: RemoteSnapshot | null;
  preparation: SacdPlaybackFeedback | null;
  artwork: string | null;
  locale: Locale;
  enabled: boolean;
  onToggle: () => void;
  onNext: () => void;
  onOpenNow: () => void;
}) {
  const t = copy[locale];
  const playing = snapshot?.state === "play";
  const artist = formatNowPlayingArtist(snapshot?.artist || "", snapshot?.title || "", "");
  const preparationText = preparation?.visible
    ? preparation.phase === "preparing" || preparation.phase === "confirming" ? t.preparingSacd
      : preparation.phase === "cancelled" ? t.sacdPreparationCancelled : t.sacdPreparationFailed
    : null;
  return (
    <aside className="mini-player" aria-label={t.currentTrack}>
      <button className="mini-track" type="button" onClick={onOpenNow}>
        <span className="mini-art">
          {artwork ? <img src={artwork} alt="" /> : <Disc3 size={20} aria-hidden="true" />}
        </span>
        <span className="mini-info">
          <strong>{snapshot?.title || t.emptyTitle}</strong>
          {artist ? <small>{artist}</small> : null}
          {preparationText ? <small className="mini-status" role="status" aria-live="polite">
            {preparation?.phase === "preparing" || preparation?.phase === "confirming" ? <LoaderCircle className="play-preparing" size={14} aria-hidden="true" /> : null}
            {preparationText}
          </small> : null}
        </span>
      </button>
      <button
        type="button"
        className="mini-play"
        disabled={!enabled || !snapshot?.media}
        onClick={onToggle}
        aria-label={playing ? t.pause : t.play}
        title={playing ? t.pause : t.play}
      >
        {playing ? <Pause size={21} fill="currentColor" aria-hidden="true" /> : <Play size={21} fill="currentColor" aria-hidden="true" />}
      </button>
      <button type="button" className="mini-play" disabled={!enabled || !snapshot?.media} onClick={onNext}
        aria-label={t.next} title={t.next}><SkipForward size={22} aria-hidden="true" /></button>
    </aside>
  );
}

export default function App() {
  const client = useMemo(() => new RemoteApiClient(), []);
  const queueController = useMemo(
    () => new RemoteQueueController((offset, signal) => client.getQueue(offset, signal)),
    [client],
  );
  const queueState = useSyncExternalStore(
    queueController.subscribe,
    queueController.getSnapshot,
    queueController.getSnapshot,
  );
  const [locale, setLocale] = useState<Locale>(preferredLocale);
  const [paired, setPaired] = useState(false);
  const [connection, setConnection] = useState<Connection>("connecting");
  const [snapshot, setSnapshot] = useState<RemoteSnapshot | null>(null);
  const [view, setView] = useState<View>("home");
  const [capabilities, setCapabilities] = useState<RemoteCapabilities | null>(null);
  const [selectedAlbum, setSelectedAlbum] = useState<string | null>(null);
  const [selectedArtist, setSelectedArtist] = useState<ArtistSelection | null>(null);
  const [selectedPlaylist, setSelectedPlaylist] = useState<string | null>(null);
  const [librarySource, setLibrarySource] = useState<string | null>(null);
  const [exploreSource, setExploreSource] = useState<string | null>(null);
  const [scrollParent, setScrollParent] = useState<HTMLElement | null>(null);
  const [searchTerm, setSearchTerm] = useState("");
  const [layout, setLayoutState] = useState<"cover" | "poster">(
    storageGet("sonante.remote.layout") === "poster" ? "poster" : "cover",
  );
  const [collectionLayout, setCollectionLayoutState] = useState<"standard" | "compact">(
    storageGet("sonante.remote.collection-layout") === "compact" ? "compact" : "standard",
  );
  const [currentArtwork, setCurrentArtwork] = useState({ key: "", url: null as string | null });
  const [queueArtwork, setQueueArtwork] = useState<Record<string, string>>({});
  const [remoteError, setRemoteError] = useState<RemoteErrorCode | null>(null);
  const [pairCode, setPairCode] = useState(() => {
    const fragment = new URLSearchParams(globalThis.location?.hash.slice(1) || "");
    const value = fragment.get("code") || "";
    if (/^\d{6}$/u.test(value)) {
      globalThis.history?.replaceState(null, "", globalThis.location.pathname);
      return value;
    }
    return "";
  });
  const [deviceName, setDeviceName] = useState(
    () =>
      storageGet("sonante.remote.device.v1") ||
      suggestedDeviceName(globalThis.navigator?.userAgent || "", preferredLocale()),
  );
  const [pairing, setPairing] = useState(false);
  const [controlBusy, setControlBusy] = useState(false);
  const [sacdFeedback, setSacdFeedback] = useState<SacdPlaybackFeedback | null>(null);
  const sacdRevealTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const sacdDismissTimer = useRef<ReturnType<typeof setTimeout> | null>(null);

  const clearSacdFeedbackTimers = () => {
    if (sacdRevealTimer.current !== null) clearTimeout(sacdRevealTimer.current);
    if (sacdDismissTimer.current !== null) clearTimeout(sacdDismissTimer.current);
    sacdRevealTimer.current = null;
    sacdDismissTimer.current = null;
  };

  const dismissSacdFeedbackLater = (request: string) => {
    if (sacdDismissTimer.current !== null) clearTimeout(sacdDismissTimer.current);
    sacdDismissTimer.current = setTimeout(() => {
      setSacdFeedback((current) => transitionSacdPlaybackFeedback(current, { type: "clear", requestId: request }));
      sacdDismissTimer.current = null;
    }, 5_000);
  };

  useEffect(() => () => {
    if (sacdRevealTimer.current !== null) clearTimeout(sacdRevealTimer.current);
    if (sacdDismissTimer.current !== null) clearTimeout(sacdDismissTimer.current);
  }, []);

  const tokenRef = useRef("");
  const authGeneration = useRef(0);
  const controlInFlight = useRef(false);
  const viewRef = useRef<View>("home");
  const backStack = useRef<View[]>([]);
  const albumReturn = useRef<{ view: View; scroll: number } | null>(null);
  const artistReturn = useRef<Array<{ artist: ArtistSelection | null; album: string | null; view: View; librarySource: string | null; scroll: number; albumReturn: { view: View; scroll: number } | null }>>([]);
  const scrollPositions = useRef<Partial<Record<View, number>>>({});
  const collectionNavigationMemory = useRef<CollectionNavigationMemory>({ section: "albums", filter: null, folderTrail: [], sort: "title" });
  const lastQueueRefresh = useRef(0);
  const pollerRef = useRef<StatePoller | null>(null);
  const stateFailureCount = useRef(0);

  const refreshQueue = useCallback((force = true) => {
    lastQueueRefresh.current = Date.now();
    void queueController.refresh(force);
  }, [queueController]);

  const currentArtworkLoader = useMemo(
    () =>
      new CurrentArtworkLoader(
        (key, signal) => client.getArtwork(key, signal),
        (url, key) => setCurrentArtwork({ key, url }),
      ),
    [client],
  );

  const queueArtworkLoader = useMemo(
    () =>
      new QueueArtworkLoader(
        (key, signal) => client.getQueueArtwork(key, signal),
        (key, url) => {
          setQueueArtwork((previous) => {
            if (url) return { ...previous, [key]: url };
            if (!(key in previous)) return previous;
            const next = { ...previous };
            delete next[key];
            return next;
          });
        },
      ),
    [client],
  );

  const stopSession = useCallback(
    (reason: RemoteErrorCode | null) => {
      authGeneration.current += 1;
      tokenRef.current = "";
      controlInFlight.current = false;
      stateFailureCount.current = 0;
      setControlBusy(false);
      clearSacdFeedbackTimers();
      setSacdFeedback(null);
      client.setToken("");
      libraryArtworkPool(client).clear();
      pollerRef.current?.stop();
      queueController.clear();
      currentArtworkLoader.setKey("");
      queueArtworkLoader.retain([]);
      storageSet("sonante.remote.token.v1", null);
      setSnapshot(null);
      backStack.current = [];
      albumReturn.current = null;
      viewRef.current = "home";
      setView("home");
      setSelectedAlbum(null);
      setSelectedArtist(null);
      artistReturn.current = [];
      setSelectedPlaylist(null);
      setLibrarySource(null);
      setExploreSource(null);
      setSearchTerm("");
      setPaired(false);
      setConnection("connecting");
      setRemoteError(reason);
    },
    [client, currentArtworkLoader, queueArtworkLoader, queueController],
  );

  const t = copy[locale];
  const enabled = playbackEnabled(snapshot, connection === "connected", controlBusy);
  const displayedError = errorText(locale, remoteError);
  const librarySurface = libraryDetailSurface(selectedAlbum, selectedArtist !== null);
  const currentArtworkURL =
    currentArtwork.key === snapshot?.media ? currentArtwork.url : null;

  const updateView = useCallback((next: View) => {
    viewRef.current = next;
    setView(next);
    if (next === "queue") refreshQueue();
  }, [refreshQueue]);

  const setViewMode = useCallback((next: View) => {
    if (scrollParent) scrollPositions.current[viewRef.current] = scrollParent.scrollTop;
    if (next !== viewRef.current) backStack.current.push(viewRef.current);
    setSelectedAlbum(null);
    setSelectedPlaylist(null);
    albumReturn.current = null;
    updateView(next);
    scrollParent?.scrollTo(0, 0);
  }, [scrollParent, updateView]);

  const openAlbum = useCallback((id: string) => {
    const current = viewRef.current;
    const transition = beginAlbumNavigation(current, scrollParent?.scrollTop ?? 0, id);
    albumReturn.current = transition.returnTo;
    if (transition.view !== current) updateView(transition.view);
    setSelectedAlbum(transition.selectedAlbum);
    scrollParent?.scrollTo(0, 0);
  }, [scrollParent, updateView]);

  const openArtist = useCallback((reference: LibraryArtistReference, sourceId: string | null, sourceName?: string, albumCount?: number) => {
    if (!/^[a-f0-9]{64}$/u.test(reference.id) || !reference.name.trim()) return;
    artistReturn.current.push({
      artist: selectedArtist,
      album: selectedAlbum,
      view: viewRef.current,
      librarySource,
      scroll: scrollParent?.scrollTop ?? 0,
      albumReturn: albumReturn.current,
    });
    setSelectedArtist({ ...reference, sourceId, sourceName, albumCount });
    setSelectedAlbum(null);
    albumReturn.current = null;
    if (sourceId) setLibrarySource(sourceId);
    updateView("library");
    scrollParent?.scrollTo(0, 0);
  }, [librarySource, scrollParent, selectedAlbum, selectedArtist, updateView]);

  useEffect(() => {
    const handler = (event: Event) => {
      const detail = (event as CustomEvent<{ artist?: LibraryArtistReference; sourceId?: string | null; sourceName?: string; albumCount?: number }>).detail;
      if (!detail?.artist || (detail.sourceId !== null && detail.sourceId !== undefined
        && !/^(?:sqlite-[1-9][0-9]{0,8}|navidrome|plex-[a-f0-9]{64})$/u.test(detail.sourceId))) return;
      openArtist(detail.artist, detail.sourceId ?? null, detail.sourceName, detail.albumCount);
    };
    window.addEventListener("sonante-remote-open-artist", handler);
    return () => window.removeEventListener("sonante-remote-open-artist", handler);
  }, [openArtist]);

  const navigateBack = useCallback(() => {
    if (selectedAlbum && albumReturn.current) {
      const transition = returnFromAlbum(albumReturn.current);
      albumReturn.current = null;
      setSelectedAlbum(transition.selectedAlbum);
      updateView(transition.view);
      requestAnimationFrame(() => scrollParent?.scrollTo(0, transition.scroll));
      return;
    }
    if (selectedArtist && viewRef.current === "library") {
      const previous = artistReturn.current.pop();
      if (previous) {
        setSelectedArtist(previous.artist);
        setSelectedAlbum(previous.album);
        albumReturn.current = previous.albumReturn;
        setLibrarySource(previous.librarySource);
        updateView(previous.view);
        requestAnimationFrame(() => scrollParent?.scrollTo(0, previous.scroll));
      } else {
        setSelectedArtist(null);
      }
      return;
    }
    if (viewRef.current === "playlists" && selectedPlaylist) {
      setSelectedPlaylist(null);
      requestAnimationFrame(() => scrollParent?.scrollTo(0, scrollPositions.current.playlists ?? 0));
      return;
    }
    const previousView = backStack.current.pop() ?? "home";
    updateView(previousView);
    requestAnimationFrame(() => scrollParent?.scrollTo(0, scrollPositions.current[previousView] ?? 0));
  }, [scrollParent, selectedAlbum, selectedArtist, selectedPlaylist, updateView]);

  const performRemoteBack = useCallback((): boolean => {
    if (document.querySelector("dialog[open]")) {
      window.dispatchEvent(new Event("sonante-remote-dialog-back"));
      return true;
    }
    const openMenu = Array.from(document.querySelectorAll("details[open]")).at(-1) as HTMLDetailsElement | undefined;
    if (openMenu) { openMenu.open = false; return true; }
    if (selectedArtist && viewRef.current === "library") { navigateBack(); return true; }
    const collectionLevelOpen = (viewRef.current === "library" || viewRef.current === "search")
      && (collectionNavigationMemory.current.filter !== null || collectionNavigationMemory.current.folderTrail.length > 0 || collectionNavigationMemory.current.section !== "albums");
    const action = resolveRemoteBackAction({
      dialogOpen: false,
      menuOpen: false,
      collectionLevelOpen,
      albumDetailOpen: Boolean(selectedAlbum && albumReturn.current),
      playlistDetailOpen: viewRef.current === "playlists" && selectedPlaylist !== null,
      routeDepth: backStack.current.length,
    });
    if (action === "collection-level") {
      const event = new CustomEvent<{ handled: boolean }>("sonante-remote-back-layer", { detail: { handled: false } });
      window.dispatchEvent(event);
      return event.detail.handled;
    }
    if (action === "album-detail" || action === "playlist-detail" || action === "route") {
      navigateBack();
      return true;
    }
    return false;
  }, [navigateBack, selectedAlbum, selectedArtist, selectedPlaylist]);

  useEffect(() => {
    const nativeWindow = window as Window & { __sonanteRemoteHandleBack?: () => boolean };
    nativeWindow.__sonanteRemoteHandleBack = performRemoteBack;
    return () => { delete nativeWindow.__sonanteRemoteHandleBack; };
  }, [performRemoteBack]);

  const openSearch = () => setViewMode("search");
  const openDestination = (next: View) => {
    if (scrollParent) scrollPositions.current[viewRef.current] = scrollParent.scrollTop;
    backStack.current = next === "home" ? [] : ["home"];
    if (next === "library") setSearchTerm("");
    setSelectedAlbum(null);
    setSelectedArtist(null);
    artistReturn.current = [];
    setSelectedPlaylist(null);
    albumReturn.current = null;
    if (next !== view || selectedAlbum) scrollParent?.scrollTo(0, 0);
    updateView(next);
  };

  const changeLayout = useCallback((next: "cover" | "poster") => {
    setLayoutState(next);
    storageSet("sonante.remote.layout", next);
  }, []);

  const changeCollectionLayout = useCallback((next: "standard" | "compact") => {
    setCollectionLayoutState(next);
    storageSet("sonante.remote.collection-layout", next);
  }, []);

  const runPlaybackAction = useCallback(async (
    operation: (isCurrent: () => boolean) => Promise<unknown>,
    queueChanged = false,
    feedback?: { onSuccess?: (result: unknown) => void; onFailure?: (code: RemoteErrorCode) => void },
  ) => {
    if (controlInFlight.current || !playbackEnabled(snapshot, connection === "connected", false)) return;
    controlInFlight.current = true;
    setControlBusy(true);
    setRemoteError(null);
    const ownAuth = authGeneration.current;
    try {
      const result = await operation(() => ownAuth === authGeneration.current);
      if (ownAuth !== authGeneration.current) return;
      feedback?.onSuccess?.(result);
      pollerRef.current?.refresh();
      if (queueChanged || viewRef.current === "queue") refreshQueue();
    } catch (error) {
      if (ownAuth !== authGeneration.current) return;
      const code = errorCode(error);
      feedback?.onFailure?.(code);
      if (code === "unauthorized") stopSession(code);
      else {
        if (!feedback?.onFailure) setRemoteError(code);
        if (code === "changed") {
          pollerRef.current?.refresh();
          if (queueChanged || viewRef.current === "queue") refreshQueue();
        }
      }
    } finally {
      if (ownAuth === authGeneration.current) {
        controlInFlight.current = false;
        setControlBusy(false);
      }
    }
  }, [connection, refreshQueue, snapshot, stopSession]);

  const issueControl = useCallback((command: RemoteCommand) =>
    runPlaybackAction(() => client.sendControl(command, requestId())), [client, runPlaybackAction]);

  const addToQueue = (album: string, selection: TrackSelection, placement: "end" | "next") =>
    runPlaybackAction(async (isCurrent) => {
      const { revision } = await client.getQueue(0);
      if (!isCurrent()) return;
      await client.sendControl({ action: "queue_add", album, placement, revision, ...selection }, requestId());
    }, true);

  const playFromCollection = (album: string, index?: number, preparation?: LibraryAlbum["preparation"]) => {
    if (preparation !== "sacd") {
      void runPlaybackAction(() => client.playLibraryAlbum(album, index), true);
      return;
    }
    if (controlInFlight.current || !playbackEnabled(snapshot, connection === "connected", false)) return;
    clearSacdFeedbackTimers();
    const request = requestId();
    setSacdFeedback(startSacdPlaybackFeedback(request, album, index ?? null, snapshot?.media ?? ""));
    sacdRevealTimer.current = setTimeout(() => {
      setSacdFeedback((current) => transitionSacdPlaybackFeedback(current, { type: "reveal", requestId: request }));
      sacdRevealTimer.current = null;
    }, 400);
    void runPlaybackAction(() => client.playLibraryAlbum(album, index), true, {
      onSuccess: (result) => {
        if (sacdRevealTimer.current !== null) clearTimeout(sacdRevealTimer.current);
        sacdRevealTimer.current = null;
        const expectedMedia = typeof result === "string" ? result : null;
        setSacdFeedback((current) => transitionSacdPlaybackFeedback(current, { type: "accepted", requestId: request, expectedMedia }));
        if (!expectedMedia) dismissSacdFeedbackLater(request);
      },
      onFailure: (code) => {
        if (sacdRevealTimer.current !== null) clearTimeout(sacdRevealTimer.current);
        sacdRevealTimer.current = null;
        const terminal = code === "changed" || code === "cancelled" ? "cancelled" : "failed";
        setSacdFeedback((current) => transitionSacdPlaybackFeedback(current, { type: terminal, requestId: request }));
        dismissSacdFeedbackLater(request);
      },
    });
  };
  const playPlaylist = (playlist: string, revision: string, index?: number) =>
    runPlaybackAction(() => client.playPlaylist(playlist, revision, index), true);
  const playRadioStation = (station: string) =>
    runPlaybackAction(() => client.playRadio(station), true);

  const handleLibraryUnauthorized = useCallback(() => stopSession("unauthorized"), [stopSession]);
  const openCurrentNavigation = useCallback(async (media: string, destination: "artist" | "album") => {
    if (media !== snapshot?.media) return;
    try {
      const navigation = await client.getCurrentNavigation(media);
      if (media !== snapshot?.media || !navigation.album) return;
      if (destination === "album") {
        openAlbum(navigation.album.id);
      } else {
        const artist = navigation.album.artistRefs?.[0];
        if (artist) openArtist(artist, navigation.album.sourceId, navigation.album.sourceName || undefined);
      }
    } catch (reason) {
      if (errorCode(reason) === "unauthorized") handleLibraryUnauthorized();
    }
  }, [client, handleLibraryUnauthorized, openAlbum, openArtist, snapshot?.media]);

  useEffect(() => {
    if (!paired) {
      setCapabilities(null);
      return;
    }
    if (connection !== "connected") return;
    const controller = new AbortController();
    void client.getCapabilities(controller.signal).then((value) => {
      if (!controller.signal.aborted) setCapabilities(value);
    }).catch((reason: unknown) => {
      if (!controller.signal.aborted && errorCode(reason) === "unauthorized") handleLibraryUnauthorized();
    });
    return () => controller.abort();
  }, [client, connection, handleLibraryUnauthorized, paired]);

  const commitSeek = useCallback(
    (media: string, seconds: number) => {
      const command = makeSeekCommand(media, seconds);
      if (command) void issueControl(command);
    },
    [issueControl],
  );

  const commitVolume = useCallback(
    (value: number) => {
      const command = makeVolumeCommand(snapshot, value, connection === "connected", controlBusy);
      if (command) void issueControl(command);
    },
    [connection, controlBusy, issueControl, snapshot],
  );

  const handlePair = useCallback(
    async (event: FormEvent<HTMLFormElement>) => {
      event.preventDefault();
      if (pairing) return;
      const code = pairCode.trim();
      const name = deviceName.trim().slice(0, 48);
      if (!/^\d{6}$/u.test(code) || !name) {
        setRemoteError("invalid");
        return;
      }
      setPairing(true);
      setRemoteError(null);
      try {
        const token = await client.pair(code, name);
        authGeneration.current += 1;
        tokenRef.current = token;
        client.setToken(token);
        storageSet("sonante.remote.token.v1", token);
        storageSet("sonante.remote.device.v1", name);
        setDeviceName(name);
        setPairCode("");
        setPaired(true);
        setConnection("connecting");
        pollerRef.current?.start();
      } catch (error) {
        const codeValue = errorCode(error);
        if (codeValue !== "cancelled") setRemoteError(codeValue);
      } finally {
        setPairing(false);
      }
    },
    [client, deviceName, pairCode, pairing],
  );

  useEffect(() => {
    document.documentElement.lang = locale;
    storageSet("sonante.remote.language", locale);
  }, [locale]);

  useEffect(() => {
    const poller = new StatePoller(
      (signal) => client.getState(signal),
      () => TOKEN.test(tokenRef.current),
      (next) => {
        if (stateFailureCount.current > 0) {
          connectionDiagnostic("state-restored", { previousFailures: stateFailureCount.current });
        }
        stateFailureCount.current = 0;
        setSnapshot(next);
        setConnection("connected");
        if (
          viewRef.current === "queue" &&
          Date.now() - lastQueueRefresh.current >= 5_000
        ) {
          refreshQueue(false);
        }
      },
      (error) => {
        const code = errorCode(error);
        if (code === "unauthorized") stopSession(code);
        else if (code !== "cancelled") {
          stateFailureCount.current += 1;
          const status = remoteConnectionFailureState(stateFailureCount.current);
          setConnection(status);
          connectionDiagnostic("state-failed", { consecutiveFailures: stateFailureCount.current, code, status });
        }
      },
    );
    pollerRef.current = poller;
    const savedToken = storageGet("sonante.remote.token.v1") || "";
    if (TOKEN.test(savedToken)) {
      tokenRef.current = savedToken;
      client.setToken(savedToken);
      setPaired(true);
      setConnection("connecting");
      poller.start();
    }
    const visibility = () => {
      if (document.hidden) poller.pause();
      else {
        if (TOKEN.test(tokenRef.current)) {
          setConnection("reconnecting");
          connectionDiagnostic("foreground-check");
        }
        poller.resume();
      }
    };
    const online = () => {
      if (TOKEN.test(tokenRef.current)) {
        setConnection("reconnecting");
        connectionDiagnostic("network-online");
      }
      poller.refresh();
    };
    const offline = () => {
      if (!TOKEN.test(tokenRef.current)) return;
      setConnection("reconnecting");
      connectionDiagnostic("network-offline");
    };
    document.addEventListener("visibilitychange", visibility);
    window.addEventListener("online", online);
    window.addEventListener("offline", offline);
    window.addEventListener("pagehide", visibility);
    window.addEventListener("pageshow", online);
    return () => {
      document.removeEventListener("visibilitychange", visibility);
      window.removeEventListener("online", online);
      window.removeEventListener("offline", offline);
      window.removeEventListener("pagehide", visibility);
      window.removeEventListener("pageshow", online);
      poller.stop();
      client.close();
      queueController.clear();
      currentArtworkLoader.dispose();
      queueArtworkLoader.dispose();
      pollerRef.current = null;
    };
  }, [client, currentArtworkLoader, queueArtworkLoader, queueController, refreshQueue, stopSession]);

  useEffect(() => {
    const current = sacdFeedback;
    if (!current || !snapshot || (current.phase !== "preparing" && current.phase !== "confirming")) return;
    const next = transitionSacdPlaybackFeedback(current, {
      type: "snapshot",
      requestId: current.requestId,
      media: snapshot.media,
      state: snapshot.state,
      available: snapshot.available,
    });
    if (next === current) return;
    setSacdFeedback(next);
    if (next?.phase === "cancelled") {
      if (sacdRevealTimer.current !== null) clearTimeout(sacdRevealTimer.current);
      sacdRevealTimer.current = null;
      dismissSacdFeedbackLater(current.requestId);
    }
  }, [sacdFeedback, snapshot]);

  useEffect(() => {
    currentArtworkLoader.setKey(snapshot?.index !== null && snapshot ? snapshot.media : "");
  }, [currentArtworkLoader, snapshot?.index, snapshot?.media]);

  useEffect(() => {
    queueArtworkLoader.retain(
      (queueState.page?.tracks || [])
        .map((track) => track.artwork)
        .filter((key): key is string => typeof key === "string"),
    );
  }, [queueArtworkLoader, queueState.page]);

  useEffect(() => {
    if (queueState.error === "unauthorized") stopSession("unauthorized");
  }, [queueState.error, stopSession]);

  const androidRemote = globalThis.navigator?.userAgent.includes("SonanteRemoteAndroid");
  const viewTitles: Record<View, string> = {
    home: t.product, now: t.now, queue: t.queue, library: t.collection, search: t.searchNav,
    explore: t.explore, favorites: t.favorites, playlists: t.playlists, radio: t.radio,
    audio: t.signalPath, sources: t.sources, settings: t.settings,
  };
  const connectionLabel = connection === "connected" ? t.connectionActive
    : connection === "reconnecting" ? t.connectionReconnecting
      : connection === "disconnected" ? t.connectionDisconnected : t.connectionPending;
  const nowCommand = (action: "play" | "pause" | "next") => {
    const command = makePlaybackCommand(action, snapshot);
    if (command) void issueControl(command);
  };
  const retryConnection = () => {
    if (connection === "connected" || connection === "connecting") return;
    stateFailureCount.current = 0;
    setConnection("reconnecting");
    connectionDiagnostic("manual-retry");
    pollerRef.current?.refresh();
  };

  const changeLocale = useCallback(() => {
    setLocale((value) => (value === "en" ? "pt-BR" : "en"));
  }, []);

  return (
    <SacdPreparationContext.Provider value={sacdFeedback}>
    <div className={"app-shell" + (androidRemote ? " android-remote" : "") + (collectionLayout === "compact" ? " collection-compact" : "")}>
      {paired ? <header className="topbar paired">
        <div className="screen-heading">
          {view !== "home" ? <button className="header-icon" type="button" onClick={() => { performRemoteBack(); }}
            aria-label={t.back} title={t.back}><ChevronLeft size={24} aria-hidden="true" /></button> : null}
          <h1>{selectedAlbum && (view === "library" || view === "search") ? t.albumDetail
            : selectedArtist && view === "library" ? selectedArtist.name : viewTitles[view]}</h1>
        </div>
        <div className="header-actions">
          <button className={"connection-indicator " + connection} type="button" role="status"
            disabled={connection === "connected" || connection === "connecting"}
            onClick={retryConnection}
            aria-label={connection === "connected" || connection === "connecting" ? connectionLabel : `${connectionLabel}. ${t.retryConnection}`}
            title={connection === "connected" || connection === "connecting" ? connectionLabel : t.retryConnection}>
            {connection === "connected" ? <Check size={20} aria-hidden="true" /> : null}
            <span className="sr-only">{connectionLabel}</span>
          </button>
          {view === "home" ? <>
            <button className="header-icon" type="button" onClick={() => setViewMode("settings")} aria-label={t.settings} title={t.settings}>
              <Settings2 size={23} aria-hidden="true" />
            </button>
          </> : view === "library" && !selectedAlbum ? <button className="header-icon" type="button"
            onClick={openSearch} aria-label={t.searchNav} title={t.searchNav}><Search size={23} aria-hidden="true" /></button>
          : view === "queue" ? <button className="header-icon" type="button" onClick={() => refreshQueue()} disabled={queueState.loading}
            aria-label={t.refresh} title={t.refresh}><RefreshCw size={21} aria-hidden="true" /></button>
          : view === "now" ? <>
            <button className="header-icon" type="button" onClick={() => changeLayout(layout === "cover" ? "poster" : "cover")}
              aria-label={layout === "cover" ? t.poster : t.cover} title={layout === "cover" ? t.poster : t.cover}><Settings2 size={21} aria-hidden="true" /></button>
            <button className="header-icon" type="button" onClick={() => setViewMode("audio")}
              aria-label={t.signalPath} title={t.signalPath}><AudioLines size={23} aria-hidden="true" /></button>
          </> : null}
        </div>
      </header> : <header className="topbar pairing-header">
        <div className="brand-lockup" aria-label="Sonante Remote">
          <span className="brand-mark"><img src={sonanteIcon} alt="" /></span>
          <span className="brand-type"><strong>{t.product}</strong><small>{t.remote}</small></span>
        </div>
        <div className="header-actions">
          {androidRemote ? <a className="header-icon" href="/remote/select-server" aria-label={t.changeServer} title={t.changeServer}><Server size={21} aria-hidden="true" /></a> : null}
          <button className="language-button" type="button" onClick={changeLocale} aria-label={t.language} title={t.language}>
            {locale === "en" ? "PT" : "EN"}
          </button>
        </div>
      </header>}

      <main className={"main-content" + (paired ? " paired-content" : "")} ref={setScrollParent} id="remote-content">
        {!paired ? (
          <section className="pair-card">
            <span className="eyebrow">{t.pairEyebrow}</span>
            <h1>{t.pairTitle}</h1>
            <p className="pair-help">{t.pairHelp}</p>
            <form onSubmit={(event) => void handlePair(event)}>
              <label htmlFor="pair-code">{t.code}</label>
              <input
                id="pair-code"
                name="code"
                type="text"
                inputMode="numeric"
                autoComplete="one-time-code"
                pattern="[0-9]{6}"
                maxLength={6}
                value={pairCode}
                onChange={(event) => setPairCode(event.currentTarget.value.replace(/\D/gu, "").slice(0, 6))}
                required
              />
              <label htmlFor="device-name">{t.device}</label>
              <input
                id="device-name"
                name="device"
                type="text"
                autoComplete="nickname"
                maxLength={48}
                value={deviceName}
                onChange={(event) => setDeviceName(event.currentTarget.value)}
                required
              />
              {displayedError ? <p className="error-message" role="alert">{displayedError}</p> : null}
              <button className="primary-button pair-submit" type="submit" disabled={pairing}>
                {pairing ? t.connecting : t.connect}
              </button>
            </form>
            <p className="pair-note">{t.pairNote}</p>
            <p className="http-warning">{t.httpWarning}</p>
          </section>
        ) : (
          <div className={"controller" + (view === "now" ? " now-controller" : "")}>
            {displayedError ? <p className="error-message action-error" role="alert">{displayedError}</p> : null}
            {view === "now" && sacdFeedback?.visible ? <SacdPreparationNotice feedback={sacdFeedback} locale={locale} /> : null}

            {view === "home" ? (
              <HomeDashboard client={client} capabilities={capabilities} locale={locale} onNavigate={setViewMode} searchTerm={searchTerm} currentMedia={snapshot?.media ?? ""}
                onSearchChange={setSearchTerm} onSearchSubmit={openSearch} onOpenAlbum={openAlbum}
                onPlay={(id, index, preparation) => playFromCollection(id, index, preparation)} enabled={enabled} onUnauthorized={handleLibraryUnauthorized}
                playlistEdit={capabilities?.features.playlistEdit === true}
                onAddToQueue={capabilities?.features.queueAdd ? (album, selection, placement) => void addToQueue(album, selection, placement) : undefined} />
            ) : view === "now" ? (
              <NowPlaying
                client={client}
                snapshot={snapshot}
                connected={connection === "connected"}
                busy={controlBusy}
                artwork={currentArtwork}
                artworkLoader={currentArtworkLoader}
                locale={locale}
                layout={layout}
                onControl={(command) => void issueControl(command)}
                onSeek={commitSeek}
                onVolume={commitVolume}
                onOpenQueue={() => setViewMode("queue")}
                onOpenCurrentNavigation={openCurrentNavigation}
                onUnauthorized={handleLibraryUnauthorized}
                optionsSupported={capabilities?.features.playbackOptions === true}
              />
            ) : view === "queue" ? (
              <QueuePanel
                state={queueState}
                urls={queueArtwork}
                loader={queueArtworkLoader}
                locale={locale}
                enabled={enabled}
                currentIndex={snapshot?.index ?? null}
                onLoadMore={() => void queueController.loadMore()}
                onEdit={capabilities?.features.queueEdit ? (command) => void issueControl(command) : undefined}
                onSelect={(track, revision) => {
                  const command = makeQueuePlayCommand(track.index, revision);
                  if (command) void issueControl(command);
                }}
              />
            ) : view === "library" && librarySurface === "artist" && selectedArtist ? (
              <ArtistPage client={client} artist={selectedArtist} locale={locale} enabled={enabled && !controlBusy}
                onOpenAlbum={openAlbum} onPlay={(album, index, preparation) => playFromCollection(album, index, preparation)}
                onUnauthorized={handleLibraryUnauthorized} playlistEdit={capabilities?.features.playlistEdit === true}
                onAddToQueue={capabilities?.features.queueAdd ? (album, selection, placement) => void addToQueue(album, selection, placement) : undefined}
                scrollParent={scrollParent} />
            ) : view === "library" || view === "search" ? (
              <CollectionPanel
                client={client}
                locale={locale}
                enabled={enabled}
                capabilities={capabilities}
                query={searchTerm}
                onQueryChange={setSearchTerm}
                onPlay={(album, index, preparation) => playFromCollection(album, index, preparation)}
                onUnauthorized={handleLibraryUnauthorized}
                selected={selectedAlbum}
                onAlbumSelect={openAlbum}
                source={librarySource}
                onSourceChange={setLibrarySource}
                onBrowse={() => setViewMode("library")}
                searchView={view === "search"}
                navigationMemory={collectionNavigationMemory}
                playlistEdit={capabilities?.features.playlistEdit === true}
                onAddToQueue={capabilities?.features.queueAdd ? (album, selection, placement) => void addToQueue(album, selection, placement) : undefined}
                scrollParent={scrollParent}
              />
            ) : view === "favorites" ? (
              <FavoritesPanel client={client} capabilities={capabilities} locale={locale} enabled={enabled && !controlBusy} onOpenAlbum={openAlbum} onPlay={(album, index, preparation) => playFromCollection(album, index, preparation)} onUnauthorized={handleLibraryUnauthorized}
                playlistEdit={capabilities?.features.playlistEdit === true}
                onAddToQueue={capabilities?.features.queueAdd ? (album, selection, placement) => void addToQueue(album, selection, placement) : undefined} />
            ) : view === "explore" ? (
              <ExplorePanel client={client} capabilities={capabilities} locale={locale} enabled={enabled && !controlBusy}
                source={exploreSource} onSourceChange={setExploreSource} onPlay={(album, index, preparation) => playFromCollection(album, index, preparation)} onOpenAlbum={openAlbum} onUnauthorized={handleLibraryUnauthorized}
                playlistEdit={capabilities?.features.playlistEdit === true}
                onAddToQueue={capabilities?.features.queueAdd ? (album, selection, placement) => void addToQueue(album, selection, placement) : undefined} />
            ) : view === "playlists" ? (
              <PlaylistsPanel client={client} locale={locale} enabled={enabled}
                editable={capabilities?.features.playlistEdit === true} selected={selectedPlaylist}
                onSelect={(id) => { setSelectedPlaylist(id); scrollParent?.scrollTo(0, 0); }} onPlay={(id, revision, index) => void playPlaylist(id, revision, index)} onUnauthorized={handleLibraryUnauthorized} />
            ) : view === "radio" ? (
              <RadioPanel client={client} locale={locale} enabled={enabled} busy={controlBusy} onPlay={(station) => void playRadioStation(station)} onUnauthorized={handleLibraryUnauthorized} />
            ) : view === "audio" ? (
              <AudioPanel client={client} locale={locale} snapshot={snapshot} onUnauthorized={handleLibraryUnauthorized} />
            ) : view === "sources" ? (
              <SourcesPanel capabilities={capabilities} locale={locale} onSource={(id) => {
                setLibrarySource(id);
                setViewMode("library");
              }} />
            ) : (
              <SettingsPanel capabilities={capabilities} androidRemote={androidRemote} locale={locale} setLocale={setLocale} layout={layout} setLayout={changeLayout} collectionLayout={collectionLayout} setCollectionLayout={changeCollectionLayout} connection={connection} snapshot={snapshot} onDisconnect={() => stopSession(null)} onAudio={() => setViewMode("audio")} />
            )}

          </div>
        )}
      </main>
      {paired ? <footer className="remote-dock">
        {view !== "now" && (snapshot?.media || sacdFeedback?.visible) ? <MiniPlayer
          snapshot={snapshot}
          preparation={sacdFeedback}
          artwork={currentArtworkURL}
          locale={locale}
          enabled={enabled}
          onToggle={() => nowCommand(snapshot?.state === "play" ? "pause" : "play")}
          onNext={() => nowCommand("next")}
          onOpenNow={() => setViewMode("now")}
        /> : null}
        <nav className="bottom-nav" aria-label={t.remote}>
          {([
            ["home", t.openHome, House],
            ["library", t.collection, Library],
            ["now", t.player, Disc3],
            ["queue", t.queue, ListMusic],
          ] as const).map(([destination, label, Icon]) => {
            const active = view === destination || (destination === "library" && view === "search");
            return <button type="button" key={destination} onClick={() => openDestination(destination)}
              aria-current={active ? "page" : undefined}><Icon size={23} aria-hidden="true" />{label}</button>;
          })}
        </nav>
      </footer> : null}
    </div>
    </SacdPreparationContext.Provider>
  );
}
