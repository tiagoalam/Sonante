import { drawRemoteAlbum } from "./remoteSurprise.ts";
import { bitPerfectLines } from "./remoteBitPerfect";
import { RemoteNoticeToast } from "./RemoteNotice";
import { reconcileScreen, type ScreenSelection } from "./screenSelection";
import { SPECTRUM_MODEL_IDS, VU_MODEL_IDS } from "../../../src/utils/instrumentModels.ts";
import {
  Fragment,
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
import { Dices,
  AudioLines,
  Check,
  ChevronLeft,
  ChevronRight,
  Clock3,
  Grid2X2,
  Image,
  Info,
  Languages,
  LoaderCircle,
  Compass,
  Disc3,
  Heart,
  Equal,
  Menu,
  X,
  GripVertical,
  Ellipsis,
  House,
  Library,
  ListMusic,
  Maximize2,
  MicVocal,
  Monitor,
  Pause,
  Play,
  Power,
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
  VolumeX,
} from "lucide-react";
import { ListMemory, localFolderKey, pushRoute, readPages, ScrollRestorer } from "./remoteListMemory.ts";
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
  type RecentListening,
  type PlaylistEdit,
  type TrackSelection,
  type LibraryTrack,
  type RadioFilters,
  type RadioStation,
  type AudioPresetRef,
  type RemoteAudioInfo,
  type RemoteAudioControls,
  type RemoteAudioMode,
  type RemoteCapabilities,
  type RemotePlaylist,
  type RemotePlaylistDetail,
  type CollectionEdit,
  type PersonalCollection,
  type PersonalCollectionDetail,
  type PersonalCollectionMember,
  screenLayouts,
  type ScreenLayout,
  type RemoteCommand,
  type RemoteErrorCode,
  type RemoteSnapshot,
  type RemoteBitPerfect,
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
  retryUntilRead,
  type QueueViewState, panelPoll, watchReturn, followPending, stateWatch, STATE_STALE_MS, reloadStuckPage, reloadedView, outageEnded, connectionLost } from "./remoteAsync.ts";
import { ConnectionRetry, watchOnScreen } from "../../../src/utils/connectionRetry.ts";
import { albumCardOpenHandler, artistNavigationDetail, beginAlbumNavigation, libraryDetailSurface, returnFromAlbum, type RemoteView } from "./remoteNavigation.ts";
import { audioRetryOffered, type RemoteFolderProblem, makePowerCommand, makeSleepCommand, sleepChoices, sleepEnds, sleepMinutesLeft, type PowerAction, type RemotePower } from "./remoteDevice.ts";
import { albumSortApplies, albumSortFor, albumSortLabelKey, albumSortModesFor, parseAlbumSorts, withAlbumSort, type AlbumSorts } from "./remoteSort.ts";
import { defaultRemoteHomeShortcuts, homeSuggestions, parseRemoteHomeShortcuts, reorderRemoteHomeShortcut, updateRemoteHomeShortcut, type RemoteHomeShortcut, HOME_TAB_STORAGE, homeRecentSources, homeServerNames, openHomeTab, type HomeSourceKind, homeFavoriteShelves, homeFavorites, type HomeFavoriteShelf } from "./remoteHome.ts";
import { EqNumberInput } from "../../../src/components/EqNumberInput.tsx";
import type { EqFilterType, EqPreset } from "../../../src/types/equalizer";
import { flatPreset, responseDb, sameSettings, validDraft } from "../../../src/utils/equalizer";
import {
  remoteEqHeadphoneToRelease, remoteEqPresetChoice, remoteEqSoundingHeadphone, remoteHeadphoneName, buildRemoteEqApplyDraftCommand, buildRemoteEqCompareCommand, buildRemoteEqEquipmentPresetCommand, buildRemoteEqSaveCommand, cloneRemoteEqPreset, reconcileRemotePresetApply, remoteBuiltInPresetGroups, remoteEqAppliedPreset, remoteEqAppliedPresetReference, remoteEqApplyDraftConfirmed, remoteEqBandPage, remoteEqCompareConfirmed, remoteEqDraftProtection, remoteEqEquipmentPresetConfirmed, remoteEqPresetReferenceMatches, remoteEqSaveConfirmed, remoteEqSaveFailureDisposition, type RemoteEqEquipmentPresetCommand, type RemoteEqSaveCommand, type RemoteEqEditorTarget, type RemotePresetApplyIntent } from "./remoteEqualizer.ts";
import {
  formatAudioFormat,
  formatNowPlayingArtist,
  formatTime,
  makePlaybackCommand,
  makeQueuePlayCommand,
  mayAutoLoadMore,
  queueRemovalProtected,
  makeSeekCommand,
  makeVolumeCommand,
  makeSharedMuteCommand,
  ACTION_ERROR_READING_MS,
  actionErrorStep,
  playbackEnabled,
  playbackNotice,
  queueUncertain,
  startMusicEnabled,
  queuePresentation,
  remoteConnectionFailureState,
  remoteConnectionProblem, remoteConnectionNotice,
  requestId,
  startSacdPlaybackFeedback,
  transitionSacdPlaybackFeedback,
  type SacdPlaybackFeedback,
  volumeEnabled,
} from "./remoteModel.ts";
import { RemoteLyrics } from "./RemoteLyrics.tsx";
import { outputChoices, outputCommand, parseOutput, type OutputChoice, type OutputState } from "./remoteOutput.ts";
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
    connectionNoNetwork: "This device has no network. The Remote reconnects when it returns.",
    connectionClosed: "Sonante is closed or out of reach. Open it and check that this device is on the same network.",
    pairTitle: "Connect to Sonante",
    pairHelp: "On your computer, open Preferences → Network & Services → Sonante Remote and generate a pairing code.",
    code: "6-digit pairing code",
    device: "Name this device",
    connect: "Pair and connect",
    pairNote: "Audio stays on your Sonante. Keep both devices on the same trusted local network.",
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
    sortAlbumAsc: "Album A–Z",
    sortAlbumDesc: "Album Z–A",
    sortArtistAsc: "Artist A–Z",
    sortArtistDesc: "Artist Z–A",
    sortYearNewest: "Year — newest",
    sortYearOldest: "Year — oldest",
    sortAddedNewest: "Added — newest",
    sortAddedOldest: "Added — oldest",
    sortAddedRecent: "Recently added",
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
    rediscover: "Rediscover",
    collectionSuggestions: "Suggestions from your collection",
    playlists: "Playlists",
    radio: "Radio",
    audio: "Audio",
    sources: "Sources",
    settings: "Settings",
    homeTitle: "Your listening room",
    homeSubtitle: "Control Sonante from anywhere on your local network.",
    menu: "Menu",
    closeMenu: "Close menu",
    musicGroup: "Music",
    musicSourcesGroup: "Music sources",
    myCollectionGroup: "My collection",
    playbackGroup: "Audio & playback",
    settingsGroup: "Settings",
    deviceTypeDesktop: "Desktop",
    deviceTypeAppliance: "Appliance",
    customizeHome: "Customize Home",
    homeShortcuts: "Home shortcuts",
    restoreDefaults: "Restore defaults",
    done: "Done",
    moveShortcutUp: "Move up",
    moveShortcutDown: "Move down",
    removeShortcut: "Remove shortcut",
    addShortcutHint: "Choose and arrange up to six shortcuts.",
    equalizer: "Equalizer",
    equalizerTitle: "Equalizer",
    equalizerActive: "Equalizer active",
    equalizerInactive: "Inactive",
    currentlyApplied: "NOW PLAYING THROUGH",
    noPresetApplied: "No preset applied",
    customApplied: "Custom EQ settings",
    comparisonReference: "A/B · Reference",
    confirmedResponse: "Confirmed frequency response",
    referenceResponse: "Reference response",
    yourPresets: "Your presets",
    factoryPresets: "Sonante presets",
    presetSearch: "Find a preset",
    groupReference: "Reference",
    groupStyles: "Styles",
    groupMoods: "Moods",
    groupTonal: "Tonal options",
    groupOther: "Other",
    associatedWith: "For {equipment}",
    preferredBadge: "Preferred",
    advancedEditor: "Advanced Equalizer",
    backToPresets: "Back to presets",
    presetSelectOnly: "The Equalizer is off. Choosing a preset saves your selection without changing playback.",
    presetApplyPending: "Applying preset…",
    presetBusy: "Finish the A/B comparison before choosing another preset.",
    equalizerLocalModes: "Other audio modes and output selection remain on the equipment.",
    confirmed: "Confirmed by the equipment",
    directMode: "Direct",
    sharedMode: "Shared",
    presetApplied: "DSP-applied preset",
    appliedDiffers: "The selected preset differs from the preset currently applied by the DSP.",
    createPreset: "Create preset",
    editPreset: "Edit selected preset",
    newPreset: "New preset",
    presetName: "Preset name",
    copyFrom: "Start from a saved preset",
    flatStart: "Flat settings",
    draftOnly: "Changes stay in this draft until you save. Saving does not apply DSP settings.",
    savePreset: "Save preset",
    cancelDraft: "Cancel editing",
    presetSaving: "Saving preset…",
    presetAwaiting: "Waiting for the equipment to confirm the saved preset…",
    presetConflict: "The preset list changed before confirmation. Review the draft and save again if needed.",
    presetSaveFailed: "The preset could not be saved. The draft is still available.",
    presetSaved: "Preset saved and selected. Apply it separately to change the DSP.",
    currentDraft: "Unsaved draft",
    selectedSavedPreset: "Selected saved preset",
    equipmentProfiles: "Equipment profiles",
    preferredPreset: "Preferred",
    appliedPreset: "Applied preset",
    filterType: "Filter type",
    peakFilter: "Peak",
    lowShelfFilter: "Low shelf",
    highShelfFilter: "High shelf",
    frequency: "Frequency",
    gain: "Gain",
    qFactor: "Q factor",
    band: "Band",
    bandPage: "Bands {start}–{end} of {total}",
    previousBandPage: "Previous bands",
    nextBandPage: "Next bands",
    addFilter: "Add filter",
    removeFilter: "Remove filter",
    editorBack: "Back",
    discardDraftConfirm: "Discard this unsaved preset draft?",
    bandEnabled: "Filter enabled",
    preamp: "Preamp",
    dbUnit: "dB",
    hzUnit: "Hz",
    draftProtection: "Protected preamp: requested {requested} dB · effective {effective} dB · automatic reduction {attenuation} dB.",
    protectionUnavailable: "This draft does not pass the Equalizer safety validation.",
    responsePreview: "Draft response using the protected preamp.",
    applySavedPreset: "Apply selected saved preset",
    applyDraft: "Apply draft to Equalizer",
    draftApplied: "The draft is confirmed in the signal path.",
    compareReference: "Hear reference",
    compareEqualized: "Hear equalized",
    finishComparison: "Finish comparison",
    comparisonInterrupted: "A/B comparison was interrupted. Apply a preset to return to normal Equalizer playback.",
    equipmentPresetLink: "Link preset",
    addEquipmentPreset: "Add link",
    removeEquipmentPreset: "Remove link",
    clearPreferredPreset: "No preferred preset",
    presetNameCopy: " copy",
    suggestedAlbums: "A place to start",
    screenPanelTitle: "Appliance display",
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
    personalCollections: "Personal collections",
    noPersonalCollections: "No personal collections are available.",
    loadMorePersonalCollections: "Load more collections",
    emptyPersonalCollection: "This collection has no albums.",
    collectionMemberUnavailable: "Unavailable",
    collectionMemberUnresolved: "Unresolved reference",
    playlistCount: "playable tracks",
    playPlaylist: "Play playlist",
    unavailableTracks: "Some tracks are unavailable from their source.",
    surprise: "Surprise record",
    surpriseAgain: "Draw another",
    surpriseSource: "Source",
    surpriseNone: "There is no record to draw here.",
    surpriseFailed: "Could not draw a record.",
    playCollection: "Play",
    skippedAlbums: "Unavailable records skipped: {count}.",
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
    playStation: "Play station on your Sonante",
    addStationFavorite: "Save station",
    removeStationFavorite: "Remove station favorite",
    moreStations: "Load more stations",
    audioTitle: "Audio information",
    outputTransport: "Observed output transport",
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
    sleepTimer: "Sleep timer",
    sleepTimerHelp: "Stops playback at the chosen moment. Your queue is preserved.",
    sleepTimerOption: "Stop in {n} minutes",
    sleepTimerLeft: "Stops in {n} min",
    sleepTimerCancel: "Cancel timer",
    sleepUntilTrack: "Stop at the end of the track",
    sleepUntilDisc: "Stop at the end of the record",
    sleepTimerFailed: "The timer could not be confirmed. Playback may still be running.",
    deviceChanged: "This changed on the device. Check and try again.",
    deviceFailed: "The device did not accept the request.",
    powerOff: "Turn off the device",
    restart: "Restart the device",
    powerOffConfirm: "Turn off {name}? Playback stops, and it can only be turned on again at the device.",
    restartConfirm: "Restart {name}? Playback stops. The Remote connects again when Sonante opens.",
    powerOffSent: "{name} is turning off.",
    restartSent: "{name} is restarting.",
    powerKeep: "Cancel",
    shuffle: "Shuffle",
    signalPathInfo: "The full Signal Path is not available through the remote interface yet.",
    signalPath: "Signal Path",
    audioControls: "Audio controls",
    activeMode: "Active mode",
    selectedPreset: "Selected preset",
    enableEqualizer: "Activate Equalizer",
    applyPreset: "Apply selected preset",
    audioLocalModes: "Use Sonante on the equipment to switch to Direct or Shared or change outputs.",
    audioPauseFirst: "Pause playback before changing the audio mode.",
    audioChangeLocal: "This change needs confirmation on the equipment.",
    audioAwaiting: "The equipment has not confirmed this change yet.",
    audioRejected: "The equipment could not apply this change.",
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
    homeNotUpdated: "Could not update.",
    recentTrackUnavailable: "Track unavailable",
    noFavorites: "No Subsonic favorites are saved.",
    artistFilter: "Artist",
    genreFilter: "Genre",
    allArtists: "All artists",
    allGenres: "All genres",
    loadMoreAlbums: "Load more albums",
    libraryUnavailable: "The collection is unavailable right now.",
    menuUnavailable: "Sources and menu items could not be loaded.",
    albumUnavailable: "This album changed or is unavailable. Refresh the collection.",
    retry: "Try again",
    refreshList: "Refresh the list",
    viewAll: "View all",
    closeDialog: "Close",
    outputTitle: "Audio output",
    outputShared: "Shared",
    outputEqualizer: "Shared with equalizer",
    outputDirect: "Exclusive (Direct)",
    outputUse: "Use",
    outputConfirmVolume: "Confirm the volume of Direct",
    outputSwitching: "Changing the output…",
    outputDone: "The output was changed.",
    outputUnknown: "The PC has not confirmed the current output.",
    outputRefused: "The output cannot be changed now.",
    outputNoDevice: "No DAC is present.",
    outputChanged: "The output changed on the PC. Check it and choose again.",
    outputFailed: "The change failed; the previous mode was kept.",
    outputReason_device_busy: "Another program is using the device.",
    outputReason_device_unavailable: "The device is not available.",
    outputReason_busy: "Sonante is busy with another operation.",
    outputReason_equalizer: "The equalizer could not start.",
    outputReason_revoked: "This phone lost access before the change.",
    outputReason_failed: "Sonante could not open the new output.",
    directVolumeChoiceTitle: "Enable Exclusive mode?",
    directVolumeChoiceDescription: "The device may become exclusive to Sonante. Set the volume on the DAC or amplifier. If the switch succeeds, you can resume playback.",
    directVolumeChoiceResumeDescription: "The device may become exclusive to Sonante. Playback will resume after the switch. Check the volume on the DAC or amplifier before continuing.",
    directVolumeChoiceSafety: "Sonante does not lower volume gradually. Turn down the equipment before continuing.",
    directVolumeChoiceCancel: "Cancel",
    directVolumeChoiceContinue: "Continue",
    bypassConfirmTitle: "Return to the original Shared level?",
    bypassConfirmHelp: "Bypass removes about {{db}} dB of DSP attenuation. Sound can become louder. Keep your system/DAC at a comfortable level. Confirming removes Camilla and resumes only if this transition remains valid.",
    confirmBypass: "Bypass at original level",
    lyrics: "Lyrics",
    lyricsLoading: "Looking for the lyrics…",
    lyricsInstrumental: "This track is instrumental.",
    lyricsOnline: "From LRCLIB",
    lyricsLocal: "From the .lrc file",
    lyricsFollow: "Follow the song",
    lyricsRetry: "Try again",
    lyrics_none: "Nothing is playing.",
    lyrics_unsupported: "Lyrics are not available for this source.",
    lyrics_not_found: "No lyrics for this track.",
    lyrics_offline: "No connection.",
    lyrics_service: "The lyrics service did not answer. Try again in a moment.",
    lyrics_read_error: "The lyrics could not be read.",
    lyrics_changed: "The track changed.",
    errorListChanged: "This list changed on Sonante. Refresh it and choose again.",
    sourcesOffline: "Not answering right now:",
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
    openingTrack: "Preparing playback…",
    sacdPreparationFailed: "Could not prepare SACD playback.",
    sacdPreparationCancelled: "SACD preparation was cancelled.",
    folderTitle: "A music folder cannot be used",
    folderCause_not_mounted: "This network folder is not mounted. Connect it, or remove it.",
    folderCause_missing: "This folder is not there.",
    folderCause_unreadable: "Sonante cannot read this folder.",
    folderCause_changed: "This is not the folder Sonante registered: it was deleted and created again, or another disk is there.",
    folderRefusal_empty: "It is empty, so it cannot be used.",
    folderRefusal_no_known_files: "None of the music Sonante knows from it is there, so it cannot be used.",
    folderUse: "Use the current folder",
    folderRemove: "Remove the folder",
    folderConfirmUse: "Use what is in this folder now? The library, queue and favorites stay as they are. Playback stops while the audio restarts.",
    folderConfirmRemove: "Remove this folder from Sonante? Its tracks leave the library and the queue, after a copy of the queue is kept. No music file is deleted. Playback stops while the audio restarts.",
    folderCancel: "Cancel",
    folderFailed: "That could not be done. Check the folder and try again.",
    audioStarting: "Sonante is starting the audio. Wait a moment.",
    foldersMissing: "A network music folder was not mounted in time. Check that the server is on; then close and reopen Sonante on the device it runs on.",
    foldersMissingRestart: "A network music folder was not mounted in time. Check that the server is on; then use “Restart the device” here, or reopen Sonante on it.",
    audioWaitingSource: "The audio is waiting for a music folder that did not answer. Check that its disk or server is on. Sonante keeps trying by itself.",
    audioFailed: "Sonante's audio did not start. Check that the equipment is on and connected, then try again. Nothing plays by itself.",
    audioNotResponding: "Sonante's audio stopped answering. Try again: only Sonante's audio is restarted, and the queue comes back stopped.",
    audioRetry: "Try the audio again",
    outputUnavailable: "The audio output did not answer. Check that the equipment is on and connected, then tap Play.",
    formatUnsupported: "The audio equipment did not accept the format of this track. Tap Next or choose other music.",
    trackFailed: "The track could not be played. Check that its source is on and tap Play.",
    outputBusy: "Audio output is busy. Direct mode requires exclusive access. Release the device in other apps and try again.",
    dsdRefused: "The Equalizer did not accept this DSD track. Tap Next or choose other music.",
    dopRefused: "The audio output in use does not accept this DSD track (DoP). Tap Next or choose other music.",
    queueUncertain: "Sonante could not confirm the queue. Play an album, a playlist or a radio to go on.",
    queueNotSaved: "The music goes on and the buttons work, but the queue was not saved. Check whether the disk of your Sonante is full. Until the queue is saved, closing Sonante loses its last changes.",
    dsdConversion: "DSD converted to PCM for Equalizer",
    emptyArtist: "Choose a track in the queue or on your Sonante.",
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
    mute: "Mute",
    unmute: "Unmute",
    volumeUnavailable: "Volume is controlled by the selected output.",
    queueTitle: "Playback queue",
    refresh: "Refresh queue",
    loadMore: "Load more tracks",
    tracks: "tracks",
    track: "track",
    emptyQueue: "The queue is empty.",
    clearQueue: "Clear queue",
    clearQueueConfirm: "The music stops and all tracks leave the queue. Your files and playlists stay as they are.",
    clearQueueKeep: "Cancel",
    clearQueueChanged: "The queue changed in the meantime. Nothing was cleared.",
    queueUnavailable: "The queue could not be loaded.",
    loading: "Loading…",
    noArtwork: "Album artwork",
    pairAgain: "Pair again using a code generated on your Sonante.",
    screen: "Screen",
    screenConflict: "The Appliance screen changed. Select the layout again.",
    screenUnconfirmed: "The Appliance has not confirmed the layout.",
    screenCommunication: "Could not confirm the layout because communication was interrupted.",
    screenRefused: "The Appliance refused the layout change.",
    screenUnavailable: "Open Appliance on Sonante to control its screen.",
    screenLayouts: { cover: "Cover", vu: "VU Meter", spectrum: "Spectrum", technical: "Technical", lyrics: "Lyrics" },
    screenModel: "Model",
    screenModels: { "vu-amber": "Amber level meters", "vu-blue": "Blue level meters", "vu-radial": "Circular level meters", "vu-studio-silver": "Studio Silver", "vu-broadcast-green": "Broadcast Green", "spectrum-neon": "Neon Spectrum", "spectrum-segmented": "Segmented Spectrum", "spectrum-contour": "Contour", "spectrum-orbit": "Orbit" },
    footer: "The phone is a controller. Audio continues to play on your Sonante.",
    httpWarning: "Use Sonante Remote on a trusted local network. HTTP communication is not encrypted.",
    errorUnauthorized: "This access expired or was revoked. Generate a new pairing code on your Sonante.",
    errorInvalid: "Check the pairing code and try again.",
    errorPairingClosed: "Generate a new pairing code in Sonante preferences.",
    errorPairingFailed: "The code did not match. Check the code shown on your Sonante.",
    errorDeviceLimit: "The device limit was reached. Review paired devices in Sonante preferences.",
    errorBusy: "Sonante is busy. Wait a moment and try again.",
    errorChanged: "The track or queue changed. Refresh the queue and try again.",
    errorDesktopRequired: "Confirm the output and volume policy on your Sonante before continuing.",
    errorOrigin: "Open the remote using the IP address shown in Sonante preferences.",
    errorArtwork: "Artwork is unavailable for this track.",
    headphoneInUse: "Headphone in use",
    headphoneRelease: "This headphone will no longer be in use. Its saved adjustment is kept.",
    headphoneReleaseOff: "This headphone will no longer be in use, and the preset will play when you turn the equalizer on. The saved adjustment is kept.",
    headphoneUsePreset: "Use the preset",
    headphoneChosen: "Chosen for when the equalizer is on:",
    headphoneBack: "Back to the headphone:",
    errorSourceSession: "The session with this server ended. Sign in again on your Sonante.",
    errorSourceOffline: "This source did not answer. Check the server; the other sources keep working.",
    errorNothingPlayable: "No tracks in this playlist can be played now. The current queue was kept.",
    errorTrackUnavailable: "This track is unavailable now. The current queue was kept.",
    skippedOne: "1 unavailable track was skipped.",
    skippedMany: "{count} unavailable tracks were skipped.",
    unavailableTrack: "Unavailable",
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
    changeServer: "Choose equipment",
    moreActions: "More actions",
    moveUp: "Move up",
    moveDown: "Move down",
    dragToReorder: "Drag to reorder",
    removeTrack: "Remove track",
    playNext: "Play next",
    addToQueue: "Add to queue",
    addToPlaylist: "Add to playlist",
    addToCollection: "Add to a collection",
    collectionAdded: "Album added to",
    collectionHasAlbum: "This album was already in",
    collectionCreateHint: "Create the first collection on the computer.",
    collectionRemove: "Remove from the collection",
    collectionRemoveQuestion: "Remove this album from the collection? The music is not deleted.",
    createPlaylist: "New playlist",
    renamePlaylist: "Rename playlist",
    deletePlaylist: "Delete playlist",
    deletePlaylistQuestion: "Permanently delete this playlist?",
    playlistName: "Playlist name",
    playlistOwner: "Sonante · Local playlist",
    save: "Save",
    cancel: "Cancel",
    observedOutput: "Observed ALSA output",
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
    connectionNoNetwork: "Este aparelho está sem rede. O Remote reconecta quando ela voltar.",
    connectionClosed: "O Sonante está fechado ou fora de alcance. Abra-o e confira se este aparelho está na mesma rede.",
    pairTitle: "Conecte-se ao Sonante",
    pairHelp: "No computador, abra Preferências → Rede e serviços → Sonante Remote e gere um código de pareamento.",
    code: "Código de pareamento de 6 dígitos",
    device: "Nome deste dispositivo",
    connect: "Parear e conectar",
    pairNote: "O áudio continua no seu Sonante. Mantenha os dois dispositivos na mesma rede local confiável.",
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
    sortAlbumAsc: "Álbum A–Z",
    sortAlbumDesc: "Álbum Z–A",
    sortArtistAsc: "Artista A–Z",
    sortArtistDesc: "Artista Z–A",
    sortYearNewest: "Ano — mais recente",
    sortYearOldest: "Ano — mais antigo",
    sortAddedNewest: "Adicionados — mais recentes",
    sortAddedOldest: "Adicionados — mais antigos",
    sortAddedRecent: "Adicionados recentemente",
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
    rediscover: "Redescobrir",
    collectionSuggestions: "Sugestões da coleção",
    playlists: "Playlists",
    radio: "Rádio",
    audio: "Áudio",
    sources: "Fontes",
    settings: "Configurações",
    homeTitle: "Sua sala de música",
    homeSubtitle: "Controle o Sonante pela sua rede local.",
    menu: "Menu",
    closeMenu: "Fechar menu",
    musicGroup: "Música",
    musicSourcesGroup: "Fontes de música",
    myCollectionGroup: "Minha coleção",
    playbackGroup: "Áudio e reprodução",
    settingsGroup: "Configurações",
    deviceTypeDesktop: "Desktop",
    deviceTypeAppliance: "Appliance",
    customizeHome: "Personalizar Início",
    homeShortcuts: "Atalhos do Início",
    restoreDefaults: "Restaurar padrões",
    done: "Concluir",
    moveShortcutUp: "Mover para cima",
    moveShortcutDown: "Mover para baixo",
    removeShortcut: "Remover atalho",
    addShortcutHint: "Escolha e organize até seis atalhos.",
    equalizer: "Equalizador",
    equalizerTitle: "Equalizador",
    equalizerActive: "Equalizador ativo",
    equalizerInactive: "Inativo",
    currentlyApplied: "TOCANDO COM",
    noPresetApplied: "Nenhum preset aplicado",
    customApplied: "Equalização personalizada",
    comparisonReference: "A/B · Referência",
    confirmedResponse: "Resposta em frequência confirmada",
    referenceResponse: "Resposta da referência",
    yourPresets: "Seus presets",
    factoryPresets: "Presets Sonante",
    presetSearch: "Buscar preset",
    groupReference: "Referência",
    groupStyles: "Estilos",
    groupMoods: "Climas",
    groupTonal: "Ajustes tonais",
    groupOther: "Outros",
    associatedWith: "Para {equipment}",
    preferredBadge: "Preferido",
    advancedEditor: "Equalizador avançado",
    backToPresets: "Voltar aos presets",
    presetSelectOnly: "O Equalizador está inativo. Escolher um preset salva sua seleção sem alterar a reprodução.",
    presetApplyPending: "Aplicando preset…",
    presetBusy: "Encerre a comparação A/B antes de escolher outro preset.",
    equalizerLocalModes: "Os outros modos de áudio e a seleção da saída permanecem no equipamento.",
    confirmed: "Confirmado pelo equipamento",
    directMode: "Direct",
    sharedMode: "Shared",
    presetApplied: "Preset aplicado pelo DSP",
    appliedDiffers: "O preset selecionado difere daquele que está aplicado no DSP.",
    createPreset: "Criar preset",
    editPreset: "Editar preset selecionado",
    newPreset: "Novo preset",
    presetName: "Nome do preset",
    copyFrom: "Começar de um preset salvo",
    flatStart: "Configuração Flat",
    draftOnly: "As mudanças ficam neste rascunho até serem salvas. Salvar não aplica o DSP.",
    savePreset: "Salvar preset",
    cancelDraft: "Cancelar edição",
    presetSaving: "Salvando preset…",
    presetAwaiting: "Aguardando confirmação do preset salvo pelo equipamento…",
    presetConflict: "A lista de presets mudou antes da confirmação. Revise o rascunho e salve novamente se necessário.",
    presetSaveFailed: "Não foi possível salvar o preset. O rascunho continua disponível.",
    presetSaved: "Preset salvo e selecionado. Aplique-o separadamente para alterar o DSP.",
    currentDraft: "Rascunho não salvo",
    selectedSavedPreset: "Preset salvo selecionado",
    equipmentProfiles: "Perfis de equipamento",
    preferredPreset: "Preferido",
    appliedPreset: "Preset aplicado",
    filterType: "Tipo de filtro",
    peakFilter: "Pico",
    lowShelfFilter: "Prateleira baixa",
    highShelfFilter: "Prateleira alta",
    frequency: "Frequência",
    gain: "Ganho",
    qFactor: "Fator Q",
    band: "Banda",
    bandPage: "Bandas {start}–{end} de {total}",
    previousBandPage: "Bandas anteriores",
    nextBandPage: "Próximas bandas",
    addFilter: "Adicionar filtro",
    removeFilter: "Remover filtro",
    editorBack: "Voltar",
    discardDraftConfirm: "Descartar este rascunho de preset?",
    bandEnabled: "Filtro habilitado",
    preamp: "Pré-amplificação",
    dbUnit: "dB",
    hzUnit: "Hz",
    draftProtection: "Pré-amplificação protegida: solicitada {requested} dB · efetiva {effective} dB · redução automática {attenuation} dB.",
    protectionUnavailable: "Este rascunho não passou pela validação de segurança do Equalizador.",
    responsePreview: "Resposta do rascunho com a pré-amplificação protegida.",
    applySavedPreset: "Aplicar preset salvo selecionado",
    applyDraft: "Aplicar rascunho ao Equalizador",
    draftApplied: "O rascunho foi confirmado no caminho do sinal.",
    compareReference: "Ouvir referência",
    compareEqualized: "Ouvir equalizado",
    finishComparison: "Encerrar comparação",
    comparisonInterrupted: "A comparação A/B foi interrompida. Aplique um preset para retornar à reprodução normal do Equalizador.",
    equipmentPresetLink: "Vincular preset",
    addEquipmentPreset: "Adicionar vínculo",
    removeEquipmentPreset: "Remover vínculo",
    clearPreferredPreset: "Sem preset preferido",
    presetNameCopy: " cópia",
    suggestedAlbums: "Um bom começo",
    screenPanelTitle: "Visor do Appliance",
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
    personalCollections: "Coleções pessoais",
    noPersonalCollections: "Nenhuma coleção pessoal disponível.",
    loadMorePersonalCollections: "Carregar mais coleções",
    emptyPersonalCollection: "Esta coleção não tem álbuns.",
    collectionMemberUnavailable: "Indisponível",
    collectionMemberUnresolved: "Referência não resolvida",
    playlistCount: "faixas reproduzíveis",
    playPlaylist: "Tocar playlist",
    unavailableTracks: "Algumas faixas estão indisponíveis na fonte de origem.",
    surprise: "Disco surpresa",
    surpriseAgain: "Sortear outro",
    surpriseSource: "Fonte",
    surpriseNone: "Não há disco para sortear aqui.",
    surpriseFailed: "Não foi possível sortear um disco.",
    playCollection: "Tocar",
    skippedAlbums: "Discos indisponíveis pulados: {count}.",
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
    playStation: "Tocar estação no seu Sonante",
    addStationFavorite: "Salvar estação",
    removeStationFavorite: "Remover estação favorita",
    moreStations: "Carregar mais estações",
    audioTitle: "Informações de áudio",
    outputTransport: "Transporte de saída observado",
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
    sleepTimer: "Temporizador",
    sleepTimerHelp: "Para a reprodução no momento escolhido. A fila será preservada.",
    sleepTimerOption: "Parar em {n} minutos",
    sleepTimerLeft: "Para em {n} min",
    sleepTimerCancel: "Cancelar temporizador",
    sleepUntilTrack: "Parar no fim da faixa",
    sleepUntilDisc: "Parar no fim do disco",
    sleepTimerFailed: "Não foi possível confirmar o temporizador. A reprodução pode continuar ativa.",
    deviceChanged: "Isso mudou no aparelho. Confira e tente de novo.",
    deviceFailed: "O aparelho não aceitou o pedido.",
    powerOff: "Desligar o aparelho",
    restart: "Reiniciar o aparelho",
    powerOffConfirm: "Desligar {name}? A reprodução para, e só dá para ligar de novo no próprio aparelho.",
    restartConfirm: "Reiniciar {name}? A reprodução para. O Remote volta a conectar quando o Sonante abrir.",
    powerOffSent: "{name} está desligando.",
    restartSent: "{name} está reiniciando.",
    powerKeep: "Cancelar",
    shuffle: "Aleatório",
    signalPathInfo: "O Signal Path completo ainda não está disponível na interface remota.",
    signalPath: "Signal Path",
    audioControls: "Controles de áudio",
    activeMode: "Modo ativo",
    selectedPreset: "Preset selecionado",
    enableEqualizer: "Ativar Equalizador",
    applyPreset: "Aplicar preset selecionado",
    audioLocalModes: "Use o Sonante no equipamento para mudar para Direct ou Shared ou trocar a saída.",
    audioPauseFirst: "Pause a reprodução antes de alterar o áudio.",
    audioChangeLocal: "Esta mudança precisa ser confirmada no equipamento.",
    audioAwaiting: "O equipamento ainda não confirmou esta mudança.",
    audioRejected: "O equipamento não conseguiu aplicar esta mudança.",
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
    homeNotUpdated: "Não foi possível atualizar.",
    recentTrackUnavailable: "Faixa indisponível",
    noFavorites: "Nenhum favorito do Subsonic foi salvo.",
    artistFilter: "Artista",
    genreFilter: "Gênero",
    allArtists: "Todos os artistas",
    allGenres: "Todos os gêneros",
    loadMoreAlbums: "Carregar mais álbuns",
    libraryUnavailable: "A coleção está indisponível no momento.",
    menuUnavailable: "Não foi possível carregar as fontes e o menu.",
    albumUnavailable: "Este álbum mudou ou está indisponível. Atualize a coleção.",
    retry: "Tentar novamente",
    refreshList: "Atualizar a lista",
    viewAll: "Ver todos",
    closeDialog: "Fechar",
    outputTitle: "Saída de áudio",
    outputShared: "Compartilhado",
    outputEqualizer: "Compartilhado com equalizador",
    outputDirect: "Exclusivo (Direct)",
    outputUse: "Usar",
    outputConfirmVolume: "Confirmar o volume do Direct",
    outputSwitching: "Trocando a saída…",
    outputDone: "A saída foi trocada.",
    outputUnknown: "O PC não confirmou a saída atual.",
    outputRefused: "Não dá para trocar a saída agora.",
    outputNoDevice: "Nenhum DAC presente.",
    outputChanged: "A saída mudou no PC. Confira e escolha de novo.",
    outputFailed: "A troca falhou; o modo anterior foi mantido.",
    outputReason_device_busy: "Outro programa está usando o dispositivo.",
    outputReason_device_unavailable: "O dispositivo não está disponível.",
    outputReason_busy: "O Sonante está ocupado com outra operação.",
    outputReason_equalizer: "O equalizador não pôde iniciar.",
    outputReason_revoked: "Este celular perdeu o acesso antes da troca.",
    outputReason_failed: "O Sonante não conseguiu abrir a nova saída.",
    directVolumeChoiceTitle: "Ativar modo Exclusivo?",
    directVolumeChoiceDescription: "O dispositivo pode ficar exclusivo para o Sonante. Ajuste o volume no DAC ou amplificador. Se a troca der certo, você poderá retomar a reprodução.",
    directVolumeChoiceResumeDescription: "O dispositivo pode ficar exclusivo para o Sonante. A reprodução vai retomar depois da troca. Confira o volume no DAC ou amplificador antes de continuar.",
    directVolumeChoiceSafety: "O Sonante não reduz o volume gradualmente. Abaixe o volume do equipamento antes de continuar.",
    directVolumeChoiceCancel: "Cancelar",
    directVolumeChoiceContinue: "Continuar",
    bypassConfirmTitle: "Voltar ao nível original do Shared?",
    bypassConfirmHelp: "O bypass remove cerca de {{db}} dB de atenuação do DSP. O som pode ficar mais alto. Mantenha sistema/DAC em nível confortável. Confirmar remove o Camilla e retoma somente se a transição continuar válida.",
    confirmBypass: "Bypass no nível original",
    lyrics: "Letra",
    lyricsLoading: "Procurando a letra…",
    lyricsInstrumental: "Esta faixa é instrumental.",
    lyricsOnline: "Do LRCLIB",
    lyricsLocal: "Do arquivo .lrc",
    lyricsFollow: "Acompanhar a música",
    lyricsRetry: "Tentar de novo",
    lyrics_none: "Nada está tocando.",
    lyrics_unsupported: "Não há letras para esta fonte.",
    lyrics_not_found: "Esta faixa não tem letra.",
    lyrics_offline: "Sem conexão.",
    lyrics_service: "O serviço de letras não respondeu. Tente de novo em instantes.",
    lyrics_read_error: "Não foi possível ler a letra.",
    lyrics_changed: "A faixa mudou.",
    errorListChanged: "Esta lista mudou no Sonante. Atualize-a e escolha de novo.",
    sourcesOffline: "Não está respondendo agora:",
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
    openingTrack: "Preparando reprodução…",
    sacdPreparationFailed: "Não foi possível preparar a reprodução do SACD.",
    sacdPreparationCancelled: "A preparação do SACD foi cancelada.",
    folderTitle: "Uma pasta de música não pode ser usada",
    folderCause_not_mounted: "Esta pasta de rede não está montada. Conecte-a ou remova-a.",
    folderCause_missing: "Esta pasta não está no lugar.",
    folderCause_unreadable: "O Sonante não consegue ler esta pasta.",
    folderCause_changed: "Esta não é a pasta que o Sonante registrou: ela foi apagada e criada de novo, ou há outro disco no lugar.",
    folderRefusal_empty: "Ela está vazia, por isso não pode ser usada.",
    folderRefusal_no_known_files: "Nenhuma das músicas que o Sonante conhece dela está ali, por isso não pode ser usada.",
    folderUse: "Usar a pasta atual",
    folderRemove: "Remover a pasta",
    folderConfirmUse: "Usar o que está nesta pasta agora? A biblioteca, a fila e os favoritos continuam como estão. A reprodução para enquanto o áudio reinicia.",
    folderConfirmRemove: "Remover esta pasta do Sonante? As faixas dela saem da biblioteca e da fila, depois de guardada uma cópia da fila. Nenhum arquivo de música é apagado. A reprodução para enquanto o áudio reinicia.",
    folderCancel: "Cancelar",
    folderFailed: "Não foi possível fazer isso. Confira a pasta e tente de novo.",
    audioStarting: "O Sonante está iniciando o áudio. Aguarde um instante.",
    foldersMissing: "Uma pasta de música da rede não foi montada a tempo. Confira se o servidor está ligado; depois, feche e reabra o Sonante no aparelho em que ele roda.",
    foldersMissingRestart: "Uma pasta de música da rede não foi montada a tempo. Confira se o servidor está ligado; depois, use “Reiniciar o aparelho” por aqui ou reabra o Sonante nele.",
    audioWaitingSource: "O áudio espera uma pasta de música que não respondeu. Confira se o disco ou o servidor dela está ligado. O Sonante continua tentando sozinho.",
    audioFailed: "O áudio do Sonante não iniciou. Confira se o equipamento está ligado e conectado e tente de novo. Nada toca sozinho.",
    audioNotResponding: "O áudio do Sonante parou de responder. Tente de novo: só o áudio do Sonante é reiniciado, e a fila volta parada.",
    audioRetry: "Tentar o áudio de novo",
    outputUnavailable: "A saída de áudio não respondeu. Confira se o equipamento está ligado e conectado e toque em Tocar.",
    formatUnsupported: "O equipamento de som não aceitou o formato desta faixa. Toque em Próxima ou escolha outra música.",
    trackFailed: "A faixa não pôde ser tocada. Confira se a fonte dela está ligada e toque em Tocar.",
    outputBusy: "Saída de áudio ocupada. O modo Direct requer acesso exclusivo. Libere o dispositivo em outros aplicativos e tente novamente.",
    dsdRefused: "O Equalizador não aceitou esta faixa DSD. Toque em Próxima ou escolha outra música.",
    dopRefused: "A saída de áudio em uso não aceita esta faixa DSD (DoP). Toque em Próxima ou escolha outra música.",
    queueUncertain: "O Sonante não conseguiu confirmar a fila. Toque um álbum, uma playlist ou uma rádio para continuar.",
    queueNotSaved: "A música continua e os botões funcionam, mas a fila não foi gravada. Confira se o disco do seu Sonante está cheio. Enquanto a fila não for gravada, fechar o Sonante perde as últimas mudanças dela.",
    dsdConversion: "DSD convertido para PCM pelo Equalizador",
    emptyArtist: "Escolha uma faixa na fila ou no seu Sonante.",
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
    mute: "Silenciar",
    unmute: "Reativar som",
    volumeUnavailable: "O volume é controlado pela saída selecionada.",
    queueTitle: "Fila de reprodução",
    refresh: "Atualizar fila",
    loadMore: "Carregar mais faixas",
    tracks: "faixas",
    track: "faixa",
    emptyQueue: "A fila está vazia.",
    clearQueue: "Limpar fila",
    clearQueueConfirm: "A música para e todas as faixas saem da fila. Seus arquivos e playlists continuam como estão.",
    clearQueueKeep: "Cancelar",
    clearQueueChanged: "A fila mudou nesse meio-tempo. Nada foi limpo.",
    queueUnavailable: "Não foi possível carregar a fila.",
    loading: "Carregando…",
    noArtwork: "Capa do álbum",
    pairAgain: "Conecte-se novamente usando um código gerado no seu Sonante.",
    screen: "Tela",
    screenConflict: "A tela do Appliance mudou. Selecione o layout novamente.",
    screenUnconfirmed: "O Appliance ainda não confirmou o layout.",
    screenCommunication: "Não foi possível confirmar o layout porque a comunicação foi interrompida.",
    screenRefused: "O Appliance recusou a mudança de layout.",
    screenUnavailable: "Abra o Appliance no Sonante para controlar a tela.",
    screenLayouts: { cover: "Capa", vu: "VU Meter", spectrum: "Espectro", technical: "Informações técnicas", lyrics: "Letras" },
    screenModel: "Modelo",
    screenModels: { "vu-amber": "Medidores âmbar", "vu-blue": "Medidores azuis", "vu-radial": "Medidores circulares", "vu-studio-silver": "Studio Silver", "vu-broadcast-green": "Broadcast Green", "spectrum-neon": "Espectro neon", "spectrum-segmented": "Espectro segmentado", "spectrum-contour": "Contour", "spectrum-orbit": "Orbit" },
    footer: "O celular funciona como controle. O áudio continua no seu Sonante.",
    httpWarning: "Utilize o Sonante Remote em uma rede local confiável. A comunicação HTTP não é criptografada.",
    errorUnauthorized: "Este acesso expirou ou foi revogado. Gere outro código no seu Sonante.",
    errorInvalid: "Confira o código de pareamento e tente novamente.",
    errorPairingClosed: "Gere um novo código de pareamento nas preferências do Sonante.",
    errorPairingFailed: "O código não confere. Confira o código exibido no seu Sonante.",
    errorDeviceLimit: "O limite de dispositivos foi atingido. Revise os dispositivos pareados nas preferências do Sonante.",
    errorBusy: "O Sonante está ocupado. Aguarde um instante e tente novamente.",
    errorChanged: "A faixa ou a fila mudou. Atualize a fila e tente novamente.",
    errorDesktopRequired: "Confirme a saída e a política de volume no seu Sonante antes de continuar.",
    errorOrigin: "Acesse o controle remoto pelo IP exibido nas preferências do Sonante.",
    errorArtwork: "A capa desta faixa está indisponível.",
    headphoneInUse: "Fone em uso",
    headphoneRelease: "Este fone sai de uso. O ajuste salvo continua guardado.",
    headphoneReleaseOff: "Este fone sai de uso e o preset toca quando você ligar o equalizador. O ajuste salvo continua guardado.",
    headphoneUsePreset: "Usar o preset",
    headphoneChosen: "Escolhido para quando o equalizador estiver ligado:",
    headphoneBack: "Voltar ao fone:",
    errorSourceSession: "A sessão com este servidor terminou. Entre de novo no seu Sonante.",
    errorSourceOffline: "Esta fonte não respondeu. Confira o servidor; as outras fontes continuam funcionando.",
    errorNothingPlayable: "Nenhuma faixa desta playlist pode tocar agora. A fila atual foi preservada.",
    errorTrackUnavailable: "Esta faixa está indisponível agora. A fila atual foi preservada.",
    skippedOne: "1 faixa indisponível foi pulada.",
    skippedMany: "{count} faixas indisponíveis foram puladas.",
    unavailableTrack: "Indisponível",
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
    changeServer: "Escolher equipamento",
    moreActions: "Mais ações",
    moveUp: "Mover para cima",
    moveDown: "Mover para baixo",
    dragToReorder: "Arraste para reordenar",
    removeTrack: "Remover faixa",
    playNext: "Reproduzir a seguir",
    addToQueue: "Adicionar à fila",
    addToPlaylist: "Adicionar à playlist",
    addToCollection: "Adicionar a uma coleção",
    collectionAdded: "Álbum adicionado a",
    collectionHasAlbum: "Este álbum já estava em",
    collectionCreateHint: "Crie a primeira coleção no computador.",
    collectionRemove: "Remover da coleção",
    collectionRemoveQuestion: "Remover este álbum da coleção? A música não é apagada.",
    createPlaylist: "Nova playlist",
    renamePlaylist: "Renomear playlist",
    deletePlaylist: "Excluir playlist",
    deletePlaylistQuestion: "Excluir esta playlist definitivamente?",
    playlistName: "Nome da playlist",
    playlistOwner: "Sonante · Playlist local",
    save: "Salvar",
    cancel: "Cancelar",
    observedOutput: "Saída ALSA observada",
    systemDefault: "Padrão do sistema",
    outputDevice: "Dispositivo de saída selecionado",
    sharedAccess: "Compartilhado",
    exclusiveAccess: "Exclusivo",
  },
} as const;

type Locale = keyof typeof copy;
type TextKey = Exclude<keyof (typeof copy)["en"], "screenLayouts" | "screenModels">;
type View = RemoteView;
const tabStore: Pick<Storage, "getItem" | "setItem" | "removeItem"> = {
  getItem: (key) => { try { return globalThis.sessionStorage?.getItem(key) ?? null; } catch { return null; } },
  setItem: (key, value) => { try { globalThis.sessionStorage?.setItem(key, value); } catch { /* the screen is not restored */ } },
  removeItem: (key) => { try { globalThis.sessionStorage?.removeItem(key); } catch { /* nothing kept */ } },
};
type Connection = "connecting" | "connected" | "reconnecting" | "disconnected";

/** How long the Remote reconnects before the page says so. */
const RECONNECTING_NOTICE_MS = 10_000;

function PhoneBitPerfect({ badge, locale }: { badge: RemoteBitPerfect; locale: Locale }) {
  const text = bitPerfectLines(badge, locale);
  return <details className="bit-perfect" data-bitperfect>
    <summary aria-label={text.title}>{text.label}</summary>
    <strong>{text.title}</strong>
    <p>{text.help}</p>
    <ul>{text.checks.map(check => <li key={check}>{check}</li>)}</ul>
  </details>;
}

/** True once `on` has held for `milliseconds` without a break. */
function useLasting(on: boolean, milliseconds: number): boolean {
  const [lasted, setLasted] = useState(false);
  useEffect(() => {
    if (!on) return;
    const timer = globalThis.setTimeout(() => setLasted(true), milliseconds);
    return () => { globalThis.clearTimeout(timer); setLasted(false); };
  }, [on, milliseconds]);
  return on && lasted;
}

/** Lists already on screen, so that going back does not start them again. */
const ListMemoryContext = createContext(new ListMemory());
/** Which local folders the PC has; lists that mix them depend on it. Empty until the sources are read. */
const LocalFoldersContext = createContext("");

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
  screen_changed: "screenConflict",
  screen_communication: "screenCommunication",
  desktop_required: "errorDesktopRequired",
  unavailable: "errorUnavailable",
  artwork_missing: "errorArtwork",
  source_session: "errorSourceSession",
  source_offline: "errorSourceOffline",
  nothing_playable: "errorNothingPlayable",
  track_unavailable: "errorTrackUnavailable",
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

/** "changed" and "invalid" mean different things in the queue, in the pairing form and in a list. */
function errorText(locale: Locale, code: RemoteErrorCode | null, scope: "list" | "queue" | "pairing" = "list"): string | null {
  if (!code || code === "cancelled" || code === "artwork_missing") return null;
  if (code === "changed" && scope === "list") return copy[locale].errorListChanged;
  if (code === "invalid" && scope !== "pairing") return copy[locale].actionUnavailable;
  return copy[locale][ERROR_KEYS[code] || "errorUnavailable"];
}

/** Discards every list read before Sonante restarted; their items are no longer known to it. */
const RefreshListsContext = createContext<() => void>(() => undefined);

function ListError({ locale, code, message, disabled, reloaded = false, onRetry }: {
  locale: Locale; code: RemoteErrorCode; message: string | null; disabled?: boolean; reloaded?: boolean; onRetry: () => void;
}) {
  const t = copy[locale];
  const refreshLists = useContext(RefreshListsContext);
  // Repeating a request for an item that Sonante no longer knows would fail for ever.
  const stale = code === "changed" && !reloaded;
  return <p className="collection-message error-message" role="alert">{message || t.actionUnavailable}
    <button className="secondary-button" type="button" disabled={disabled} onClick={stale ? refreshLists : onRetry}>
      {stale ? t.refreshList : t.retry}</button></p>;
}

/** The message of an action that failed. It can always be closed. */
function ActionError({ locale, message, onClose, children }: { locale: Locale; message: string; onClose: () => void; children?: ReactNode }) {
  const t = copy[locale];
  return <div className="error-message action-error" role="alert">
    <p>{message}{children}</p>
    <button className="icon-button" type="button" onClick={onClose} aria-label={t.closeDialog} title={t.closeDialog}><X size={18} aria-hidden="true" /></button>
  </div>;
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
        if (entries.at(-1)?.isIntersecting) loader.request(artwork); else loader.leave(artwork);
      },
      { rootMargin: "280px" },
    );
    observer.observe(node);
    return () => { observer.disconnect(); loader.forget(artwork); };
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
  onControl,
}: {
  snapshot: RemoteSnapshot | null;
  disabled: boolean;
  locale: Locale;
  label: string;
  onCommit: (value: number) => void;
  onControl: (command: RemoteCommand) => void;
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

  const muteCommand = makeSharedMuteCommand(snapshot, true, false);
  const muteLabel = copy[locale][muteCommand?.muted ? "mute" : "unmute"];
  return (
    <div className="volume-control">
      {muteCommand ? (
        <button className="icon-button" type="button" disabled={disabled} aria-label={muteLabel} title={muteLabel}
          onClick={() => onControl(muteCommand)}>
          {muteCommand.muted ? <Volume2 size={18} aria-hidden="true" /> : <VolumeX size={18} aria-hidden="true" />}
        </button>
      ) : <Volume2 size={18} aria-hidden="true" />}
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
  const selectors = [".app-shell", ".topbar", ".main-content", ".controller", ".now-view", ".track-title-row", ".track-title-row h2", ".remote-dock", ".bottom-nav"];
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
  optionsSupported,
  onDevice,
  loadLyrics,
}: {
  loadLyrics: (signal: AbortSignal) => Promise<unknown>;
  onDevice: DeviceAction;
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
  optionsSupported: boolean;
}) {
  const root = useRef<HTMLElement>(null);
  const [fullscreen, setFullscreen] = useState(false);
  const t = copy[locale];
  const artist = formatNowPlayingArtist(snapshot?.artist || "", snapshot?.title || "", t.emptyArtist);
  const enabled = playbackEnabled(snapshot, connected, busy);
  const options = optionsSupported ? snapshot?.playback_options : null;
  const repeatLabel = options?.single === "oneshot" ? t.singleOnce
    : [t.repeat, options?.repeat ? options.single === "on" ? t.singleMode : t.modeOn : t.modeOff].join(" · ");
  const volumeAllowed = volumeEnabled(snapshot, connected, busy);
  const playing = snapshot?.state === "play" || snapshot?.opening === true;
  const [lyricsOpen, setLyricsOpen] = useState(false);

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
        {snapshot?.opening ? <p className="mini-status" role="status" aria-live="polite">{t.openingTrack}</p> : null}
        <div className="track-title-row"><h2>{snapshot?.title || t.emptyTitle}</h2>
        </div>
        {artist ? <p className="artist-name">{snapshot?.media && ["Local", "Plex", "Subsonic", "Jellyfin"].includes(snapshot.source)
          ? <button type="button" className="artist-inline" onClick={() => onOpenCurrentNavigation(snapshot.media, "artist")}>{artist}</button> : artist}</p> : null}
        {snapshot?.album ? <p className="album-name">{snapshot.media && ["Local", "Plex", "Subsonic", "Jellyfin"].includes(snapshot.source)
          ? <button type="button" className="artist-inline" onClick={() => onOpenCurrentNavigation(snapshot.media, "album")}>{snapshot.album}</button> : snapshot.album}
          {snapshot.audio_format ? ` · ${formatAudioFormat(snapshot.audio_format, locale) || snapshot.audio_format}` : ""}</p> : null}
        {connected && snapshot?.bit_perfect ? <PhoneBitPerfect badge={snapshot.bit_perfect} locale={locale} /> : null}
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
          onControl={onControl}
        />
        {!snapshot?.volume_writable ? (
          <p className="volume-note">{t.volumeUnavailable}</p>
        ) : null}
        <div className="player-tools">
          <button className="icon-button" type="button" onClick={onOpenQueue} aria-label={t.queue} title={t.queue}>
            <ListMusic size={22} aria-hidden="true" />
          </button>
          <button className="icon-button" type="button" disabled={!connected} onClick={() => setLyricsOpen(true)} aria-label={t.lyrics} title={t.lyrics}>
            <MicVocal size={21} aria-hidden="true" />
          </button>
          <SleepTimerButton snapshot={snapshot} connected={connected} locale={locale} onDevice={onDevice} />
          {document.fullscreenEnabled ? <button className="icon-button" type="button" onClick={toggleFullscreen}
            aria-label={fullscreen ? t.exitFullscreen : t.fullscreen} title={fullscreen ? t.exitFullscreen : t.fullscreen}>
            <Maximize2 size={20} aria-hidden="true" />
          </button> : null}
        </div>
      </div>
      {lyricsOpen ? <RemoteDialog title={t.lyrics} onClose={() => setLyricsOpen(false)}>
        <RemoteLyrics load={loadLyrics} track={[snapshot?.media, snapshot?.title, snapshot?.artist].join("\u0000")}
          elapsed={snapshot?.elapsed ?? 0} playing={playing}
          soundDelayMs={snapshot?.sound_delay_ms} ageMs={snapshot?.age_ms} t={t} />
        <button type="button" onClick={() => setLyricsOpen(false)}>{t.closeDialog}</button>
      </RemoteDialog> : null}
    </section>
  );
}

function QueuePanel({
  state,
  urls,
  loader,
  locale,
  enabled,
  playback,
  onLoadMore,
  onSelect,
  onRetry,
  onEdit,
  onClear,
}: {
  state: QueueViewState;
  urls: Record<string, string>;
  loader: QueueArtworkLoader;
  locale: Locale;
  enabled: boolean;
  playback: Pick<RemoteSnapshot, "state" | "index"> | null;
  onLoadMore: () => void;
  onSelect: (track: QueueTrack, revision: string) => void;
  onRetry: () => void;
  onEdit?: (command: RemoteCommand) => void;
  onClear?: (revision: string) => void;
}) {
  const t = copy[locale];
  const page = state.page;
  // The queue the person saw when asked: another one is not cleared.
  const [clearing, setClearing] = useState<string | null>(null);
  const currentIndex = playback?.index ?? null;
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
      {page && count > 0 ? <div className="queue-heading"><p className="queue-count muted" aria-live="polite">{countText}</p>
        {onClear ? <button type="button" className="text-action" disabled={!canEdit} onClick={() => setClearing(page.revision)}>{t.clearQueue}</button> : null}
      </div> : null}
      {clearing && onClear ? <RemoteDialog title={t.clearQueue} onClose={() => setClearing(null)}>
        <p className="settings-dialog-copy">{t.clearQueueConfirm}</p>
        {clearing !== page?.revision ? <p className="error-message" role="alert">{t.clearQueueChanged}</p>
          : <button className="secondary-button" type="button" disabled={!canEdit} onClick={() => { setClearing(null); onClear(clearing); }}>{t.clearQueue}</button>}
        <button className="secondary-button settings-dialog-close" type="button" onClick={() => setClearing(null)}>{clearing !== page?.revision ? t.closeDialog : t.clearQueueKeep}</button>
      </RemoteDialog> : null}

      {presentation === "loading" ? (
        <p className="queue-message" role="status">{t.loading}</p>
      ) : null}
      {presentation === "empty" ? (
        <p className="queue-message">{t.emptyQueue}</p>
      ) : null}
      {presentation === "error" ? (
        <p className="queue-message error-message" role="alert">{t.queueUnavailable}
          <button className="secondary-button" type="button" disabled={state.loading} onClick={onRetry}>{t.retry}</button></p>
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
                  { label: t.removeTrack, run: () => onEdit({ action: "queue_remove", occurrence, revision: page.revision }),
                    disabled: queueRemovalProtected(track.index, page.protected_index, playback) },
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
  return sourceId?.startsWith("sqlite-") ? "local" : sourceId?.startsWith("plex-") ? "plex" : sourceId === "navidrome" ? "subsonic" : sourceId === "jellyfin" ? "jellyfin" : "unknown";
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
    const retry = new ConnectionRetry(() => load(), watchOnScreen(target, "220px"), connectionLost);
    const load = (prioritize = false) => {
      if (controller.signal.aborted) return;
      const poolKey = `${globalThis.location?.origin || "remote"}\0${source}\0${artwork}`;
      void pool.load(poolKey, controller.signal, prioritize).then((blob) => {
        if (controller.signal.aborted) return;
        retry.stop();
        objectUrl = URL.createObjectURL(blob);
        setUrl(objectUrl);
      }).catch((reason: unknown) => { if (!controller.signal.aborted) retry.failed(reason); });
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
        retry.stop();
        if (objectUrl) URL.revokeObjectURL(objectUrl);
      };
    }
    return () => {
      controller.abort();
      retry.stop();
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
type CollectionNavigationMemory = { section: CatalogSection; filter: { kind: "artist" | "genre" | "year"; value: string; label: string } | null; folderTrail: LibraryFolder[] };
const ALBUM_SORTS_KEY = "sonante.remote.album-sorts.v1";
type LoadedCatalog = { key: string; items: CatalogItem[]; offset: number; total: number };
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
  onRestoreScroll,
}: {
  client: RemoteApiClient;
  capabilities: RemoteCapabilities | null;
  locale: Locale;
  enabled: boolean;
  query: string;
  onQueryChange: (query: string) => void;
  onPlay: (album: string, index?: number, preparation?: LibraryAlbum["preparation"], track?: string) => void;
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
  onRestoreScroll: (top: number) => void;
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
  const chosenSource = useMemo(() => {
    const exact = sources.find((item) => item.id === source);
    return exact?.id.startsWith("sqlite-")
      ? { ...exact, capabilities: exact.capabilities ?? ["albums", "artists", "genres", "search"] }
      : sourceChoices.find((item) => item.id === source) ?? sourceChoices[0];
  }, [source, sourceChoices, sources]);
  // The menu is read again on every reconnection; only a real change may restart the open list.
  const localFolders = useContext(LocalFoldersContext);
  const activeSource = useMemo(() => chosenSource,
    [chosenSource && JSON.stringify([chosenSource.id, chosenSource.name, chosenSource.capabilities,
      chosenSource.id === null ? localFolders : ""])]);
  useEffect(() => {
    if (!capabilities || !source?.startsWith("sqlite-") || capabilities.sources.some(({ id }) => id === source)) return;
    setFolderTrail([]);
    setFilter(null);
    onSourceChange(null);
  }, [capabilities, source]);
  const memory = useContext(ListMemoryContext);
  const [section, setSection] = useState<CatalogSection>(() => navigationMemory.current.section);
  const [sorts, setSorts] = useState<AlbumSorts>(() => parseAlbumSorts(storageGet(ALBUM_SORTS_KEY)));
  const sort = albumSortFor(sorts, activeSource?.id);
  const chooseSort = (mode: string) => {
    const next = withAlbumSort(sorts, activeSource?.id, mode);
    storageSet(ALBUM_SORTS_KEY, JSON.stringify(next));
    goForward(() => setSorts(next));
  };
  const [folderTrail, setFolderTrail] = useState<LibraryFolder[]>(() => navigationMemory.current.folderTrail);
  const folderCount = useRef(0);
  const [filter, setFilter] = useState<CollectionNavigationMemory["filter"]>(() => navigationMemory.current.filter);
  const [catalog, setCatalog] = useState<LoadedCatalog | null>(null);
  const [groups, setGroups] = useState<SearchGroups | null>(null);
  const [detail, setDetail] = useState<{ album: LibraryAlbum; tracks: LibraryTrack[] } | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<RemoteErrorCode | null>(null);
  // The open album has its own state, so nothing of it is left on the list when the user goes back.
  const [detailAttempt, setDetailAttempt] = useState(0);
  const [detailError, setDetailError] = useState<RemoteErrorCode | null>(null);
  const [favoriteBusy, setFavoriteBusy] = useState<string | null>(null);
  const favoriteRequest = useRef<AbortController | null>(null);
  useEffect(() => () => favoriteRequest.current?.abort(), []);
  useEffect(() => { navigationMemory.current = { section, filter, folderTrail }; }, [filter, folderTrail, navigationMemory, section]);
  useEffect(() => {
    const onBackLayer = (event: Event) => {
      const back = event as CustomEvent<{ handled: boolean }>;
      returning.current = true;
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
  // Set when a level inside the collection is left: "back" reuses what was loaded, "forward" loads again.
  const returning = useRef(false);
  const fresh = useRef(false);
  const requestRef = useRef<AbortController | null>(null);
  const searchInput = useRef<HTMLInputElement>(null);
  const [playlistSelection, setPlaylistSelection] = useState<TrackSelection | null>(null);
  const collectionEdit = useContext(CollectionEditContext);
  const [collectionAlbum, setCollectionAlbum] = useState<string | null>(null);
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
  }, [attempt, capabilities, client, reportError]);

  useEffect(() => {
    if (searchView && !selected) searchInput.current?.focus();
  }, [searchView, selected]);

  const availableSections = (["albums", "artists", "genres", "folders", "years"] as const).filter(
    (kind) => kind === "albums" || (kind === "folders"
      ? activeSource?.id === null || activeSource?.id?.startsWith("sqlite-") === true
      : activeSource?.capabilities.includes(kind)),
  );
  const activeSection = availableSections.includes(section) && !filter ? section : "albums";
  const catalogKey = "library:" + JSON.stringify([activeSource?.id ?? "local", activeSection, filter, folderTrail.map(({ id }) => id), sort]);
  const goBackLevel = (change: () => void) => { returning.current = true; change(); };
  const goForward = (change: () => void) => {
    memory.setScroll(catalogKey, scrollParent?.scrollTop ?? 0);
    fresh.current = true;
    change();
    onRestoreScroll(0);
  };
  const reload = () => {
    memory.forget(catalogKey);
    setAttempt((value) => value + 1);
  };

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
          return { ...page, items: page.items.map(({ name, id, albumCount }) => ({ label: name, id, count: albumCount ?? undefined })) };
        }
        if (activeSection === "genres") {
          const page = await client.getLibraryGenres(id, offset, signal);
          return { ...page, items: page.items.map((label) => ({ label })) };
        }
        const filters: { artist?: string; genre?: string; year?: string; sort?: string } = {
          ...(filter ? { [filter.kind]: filter.value } : {}), ...(sort && activeSource.capabilities.includes("sort") ? { sort } : {}),
        };
        const page = await client.getLibraryAlbums(id, offset, signal, filters);
        return { ...page, items: page.items.map((album) => ({ album })) };
      };
      const page = await readPage(controller.signal);
      if (controller.signal.aborted) return;
      setCatalog((previous) => ({
        key: catalogKey,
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
  }, [activeSection, activeSource, catalogKey, client, filter, folderTrail, reportError, sort]);

  useEffect(() => { if (catalog) memory.set(catalog.key, catalog); }, [catalog, memory]);

  useEffect(() => {
    requestRef.current?.abort();
    requestRef.current = null;
    if (searchView) return;
    const remembered = fresh.current ? undefined : memory.get<LoadedCatalog>(catalogKey);
    if (returning.current) onRestoreScroll(memory.scroll(catalogKey));
    fresh.current = false;
    returning.current = false;
    setCatalog(remembered ?? null);
    setError(null);
    if (!activeSource || remembered) {
      setLoading(false);
      return () => { requestRef.current?.abort(); requestRef.current = null; };
    }
    const controller = new AbortController();
    requestRef.current = controller;
    void loadCatalog(controller, 0);
    return () => {
      requestRef.current?.abort();
      requestRef.current = null;
    };
  }, [activeSource, activeSection, attempt, catalogKey, loadCatalog, memory, onRestoreScroll, searchView, folderTrail]);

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
    const remembered = memory.get<SearchGroups>(`search:${term}`);
    setGroups(remembered ?? null);
    setError(null);
    if (remembered) { setLoading(false); return; }
    setLoading(term.length >= 2 && sourceChoices.length > 0);
    if (term.length < 2 || !sourceChoices.length) return;
    const controller = new AbortController();
    const timer = globalThis.setTimeout(() => {
      void searchSources(
        sourceChoices.filter((item) => item.capabilities.includes("search")),
        (id, signal) => client.searchLibrary(term, id, signal),
        controller.signal,
      ).then((value) => {
        if (controller.signal.aborted) return;
        setGroups(value);
        if (!value.failed.length) memory.set(`search:${term}`, value);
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
  }, [attempt, client, memory, query, reportError, searchView, sourceChoices]);

  useEffect(() => {
    setDetail(null);
    setDetailError(null);
    if (!selected) {
      setPlaylistSelection(null);
      return;
    }
    const controller = new AbortController();
    void client.getLibraryAlbum(selected, controller.signal).then((value) => {
      if (!controller.signal.aborted) setDetail(value);
    }).catch((reason: unknown) => {
      if (controller.signal.aborted) return;
      const code = errorCode(reason);
      if (code === "unauthorized") onUnauthorized();
      else setDetailError(code);
    });
    return () => controller.abort();
  }, [client, detailAttempt, onUnauthorized, selected]);

  const changeFavorite = async (albumId: string, value: boolean) => {
    if (favoriteRequest.current) return;
    const controller = new AbortController();
    favoriteRequest.current = controller;
    const showError = selected ? setDetailError : setError;
    setFavoriteBusy(albumId);
    showError(null);
    const update = (album: LibraryAlbum) => album.id === albumId ? { ...album, favorite: value } : album;
    try {
      await client.toggleFavorite(albumId, value, controller.signal);
      if (controller.signal.aborted) return;
      setDetail((current) => current ? { ...current, album: update(current.album) } : current);
      setCatalog((current) => current ? { ...current, items: current.items.map(
        (item) => "album" in item ? { album: update(item.album) } : item,
      ) } : current);
      setGroups((current) => current ? { ...current, results: current.results.map(
        (entry) => ({ ...entry, data: { ...entry.data, albums: entry.data.albums.map(update) } }),
      ) } : current);
    } catch (reason) {
      if (controller.signal.aborted) return;
      const code = errorCode(reason);
      if (code === "unauthorized") onUnauthorized();
      else if (code !== "cancelled") showError(code);
    } finally {
      if (favoriteRequest.current === controller) favoriteRequest.current = null;
      if (!controller.signal.aborted) setFavoriteBusy(null);
    }
  };

  const showAlbums = (kind: "artist" | "genre" | "year", value: string, sourceId?: string | null, label = value) => {
    goForward(() => {
      if (sourceId !== undefined) onSourceChange(sourceId);
      setFilter({ kind, value, label });
      setSection("albums");
      if (searchView) onBrowse();
    });
  };

  const renderAlbum = (album: LibraryAlbum, sourceName?: string) => (
    <AlbumCard key={album.id} client={client} album={album} t={t}
      sourceName={sourceName} onOpen={albumCardOpenHandler(album.id, onAlbumSelect)} onPlay={onPlay}
      onFavorite={typeof album.favorite === "boolean" ? changeFavorite : undefined}
      enabled={enabled} favoriteBusy={favoriteBusy !== null} locale={locale} onUnauthorized={onUnauthorized}
      onAddToQueue={onAddToQueue} playlistEdit={playlistEdit} />
  );
  // After a failed later page, keep what is on screen and ask only for the missing page.
  const retryCatalog = () => {
    if (!searchView && catalog?.items.length) {
      setError(null);
      if (catalog.offset >= catalog.total || requestRef.current) return;
      const controller = new AbortController();
      requestRef.current = controller;
      void loadCatalog(controller, catalog.offset);
    } else reload();
  };
  const status = error
    ? <ListError locale={locale} code={error} message={errorText(locale, error) || t.libraryUnavailable} onRetry={retryCatalog} />
    : loading ? <p className="collection-message" role="status">{t.loading}</p> : null;

  if (selected) {
    const albumOpen = detail?.album.id === selected;
    const detailStatus = detailError
      ? <ListError locale={locale} code={detailError} message={albumOpen ? errorText(locale, detailError) : t.albumUnavailable}
        onRetry={() => albumOpen ? setDetailError(null) : setDetailAttempt((value) => value + 1)} />
      : albumOpen ? null : <p className="collection-message" role="status">{t.loading}</p>;
    if (!detail || !albumOpen) return <section className="collection-view">{detailStatus}</section>;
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
      ...(collectionEdit && album.playlistable !== false && selection.index === undefined ? [
        { label: t.addToCollection, run: () => setCollectionAlbum(album.id) },
      ] : []),
    ];
    return <section className="album-detail" aria-label={album.title}>
      <div className="album-hero">
        <AlbumArtwork client={client} artwork={album.artwork} source={remoteArtworkSource(album.sourceId)} alt="" className="detail-art" />
        <div className="album-hero-copy">
          <h2>{album.title}</h2>
          <p>{primaryArtist ? <button type="button" className="artist-inline"
            onClick={() => requestArtistNavigation(primaryArtist, album.sourceId, album.sourceName || undefined)}>{primaryArtist.credit ?? primaryArtist.name}</button> : album.artist}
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
              onClick={() => onPlay(album.id, track.index, album.preparation, track.id)}>
              <span className="album-track-number">{track.index + 1}</span>
              <span className="album-track-copy"><strong>{track.title}</strong><small>{[track.artist || album.artist, track.disc > 1 && `${t.disc} ${track.disc}`].filter(Boolean).join(" · ")}</small></span>
              {sacdPreparation?.albumId === album.id && sacdPreparation.trackIndex === track.index
                && (sacdPreparation.phase === "preparing" || sacdPreparation.phase === "confirming")
                ? <LoaderCircle className="track-preparing play-preparing" size={17} aria-hidden="true" /> : null}
              <span className="album-track-duration">{track.duration ? formatTime(track.duration) : ""}</span>
            </button>
            {track.id ? <ActionMenu label={`${t.moreActions} · ${track.title}`} disabled={!enabled}
              actions={albumActions({ index: track.index, track: track.id })} /> : null}
          </li>
        ))}
      </ol>
      {detailStatus}
      {playlistSelection ? <PlaylistPicker client={client} locale={locale}
        selection={{ album: album.id, ...playlistSelection }} onClose={() => setPlaylistSelection(null)}
        onUnauthorized={onUnauthorized} /> : null}
      {collectionAlbum === album.id ? <CollectionPicker client={client} locale={locale} album={album.id}
        onClose={() => setCollectionAlbum(null)} onUnauthorized={onUnauthorized} /> : null}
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
          onClick={() => goForward(() => { onSourceChange(isPlex ? (selected ? activeSource?.id ?? plexLibraries[0]?.id ?? null : plexLibraries[0]?.id ?? null) : item.id); setSection("albums"); setFilter(null); setFolderTrail([]); folderCount.current = 0; })}>{item.name}</button>;
      })}
    </div> : null}
    {(activeSource?.id === null || activeSource?.id?.startsWith("sqlite-") === true) && localLibraries.length ? <LibrarySelector
      className="library-select"
      items={localLibraries}
      value={activeSource.id}
      label={t.selectSource}
      includeAll
      allLabel={t.allLibraries}
      onChange={(value) => goForward(() => {
        onSourceChange(value);
        setSection("albums");
        setFilter(null);
        setFolderTrail([]);
        folderCount.current = 0;
      })}
    /> : null}
    {activeSource?.id?.startsWith("plex-") && plexLibraries.length > 1 ? <LibrarySelector
      className="library-select"
      items={plexLibraries.map((item) => ({ id: item.id!, name: item.name }))}
      value={activeSource.id}
      label={t.selectSource}
      formatName={(item) => item.name.replace(/^Plex\s*[·:]\s*/u, "")}
      onChange={(value) => { if (value) goForward(() => { onSourceChange(value); setSection("albums"); setFilter(null); }); }}
    /> : null}
    {activeSection === "albums" && !searchView && albumSortApplies(activeSource?.id, filter?.kind) && activeSource?.capabilities.includes("sort") ? <label className="catalog-sort">
      <span>{t.sortBy}</span><select value={sort} onChange={(event) => chooseSort(event.currentTarget.value)}>
        {albumSortModesFor(activeSource.id).map((mode) => <option key={mode} value={mode}>{t[albumSortLabelKey[mode]]}</option>)}
      </select>
    </label> : null}
    {availableSections.length > 1 && activeSource ? <div className="collection-mode-switch catalog-tabs" role="group" aria-label={t.collection}>
        {availableSections.map((kind) => <button type="button" key={kind} aria-pressed={kind === activeSection}
        onClick={() => goForward(() => { setSection(kind); setFilter(null); })}>{kind === "genres" ? t.genres : kind === "folders" ? t.folders : t[kind]}</button>)}
    </div> : null}
    {activeSection === "folders" && folderTrail.length ? <button className="secondary-button filter-back" type="button" onClick={() => goBackLevel(() => setFolderTrail((trail) => trail.slice(0, -1)))}>
      <ChevronLeft size={17} aria-hidden="true" />{folderTrail.at(-1)?.name}
    </button> : null}
    {filter ? <button className="secondary-button filter-back" type="button" onClick={() => goBackLevel(() => {
      setFilter(null);
      setSection(filter.kind === "artist" ? "artists" : filter.kind === "year" ? "years" : "genres");
    })}><ChevronLeft size={17} aria-hidden="true" />{filter.label}</button> : null}
    {activeSection === "folders" && catalog?.items.some((item) => "folder" in item) ? <ul className="catalog-list folder-list">{catalog.items.filter((item): item is { folder: LibraryFolder } => "folder" in item).map(({ folder }) => <li key={folder.id}>
      <button type="button" onClick={() => goForward(() => setFolderTrail((trail) => [...trail, folder]))}><span>{folder.name}</span><ChevronRight size={18} aria-hidden="true" /></button>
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
  const memory = useContext(ListMemoryContext);
  const memoryKey = `artist:${artist.sourceId ?? "local"}:${artist.id}`;
  const shownKey = useRef<string | null>(null);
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
      shownKey.current = memoryKey;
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
  }, [artist.id, artist.sourceId, client, memoryKey, onUnauthorized]);

  useEffect(() => {
    if (albums.length && shownKey.current === memoryKey) memory.set(memoryKey, { albums, total });
  }, [albums, memory, memoryKey, total]);

  useEffect(() => {
    const remembered = memory.get<{ albums: LibraryAlbum[]; total: number }>(memoryKey);
    shownKey.current = remembered ? memoryKey : null;
    setAlbums(remembered?.albums ?? []);
    setTotal(remembered?.total ?? artist.albumCount ?? 0);
    setError(null);
    if (remembered) setLoading(false);
    else void load(0);
    return () => { activeRequest.current?.abort(); activeRequest.current = null; };
  }, [artist.id, artist.sourceId, load, memory, memoryKey]);

  const loadMore = useCallback(() => {
    if (mayAutoLoadMore(loading, error, albums.length, total) && !activeRequest.current) void load(albums.length);
  }, [albums.length, error, load, loading, total]);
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
    {error ? <ListError locale={locale} code={error} message={errorText(locale, error) || t.libraryUnavailable} onRetry={() => void load(albums.length)} /> : null}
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
  moreActions = [],
}: {
  client: RemoteApiClient;
  album: LibraryAlbum;
  t: (typeof copy)[Locale];
  sourceName?: string;
  onOpen: () => void;
  onPlay?: (album: string, index?: number, preparation?: LibraryAlbum["preparation"]) => void;
  onFavorite?: (album: string, enabled: boolean) => void;
  enabled: boolean;
  favoriteBusy?: boolean;
  locale: Locale;
  onUnauthorized: () => void;
  onAddToQueue?: (album: string, selection: TrackSelection, placement: "end" | "next") => void;
  playlistEdit: boolean;
  /** Actions of the list the card is in. */
  moreActions?: { label: string; disabled?: boolean; run: () => void }[];
}) {
  const sacdPreparation = useContext(SacdPreparationContext);
  const [playlistOpen, setPlaylistOpen] = useState(false);
  const collectionEdit = useContext(CollectionEditContext);
  const [collectionOpen, setCollectionOpen] = useState(false);
  const primaryArtist = album.artistRefs?.[0];
  const preparing = album.preparation === "sacd" && sacdPreparation?.albumId === album.id
    && sacdPreparation.trackIndex === null
    && (sacdPreparation.phase === "preparing" || sacdPreparation.phase === "confirming");
  const actions = [
    ...(album.playable && onPlay ? [{ label: preparing ? t.preparingSacd : t.playAlbum, run: () => onPlay(album.id, undefined, album.preparation) }] : []),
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
    ...(collectionEdit && album.playlistable !== false ? [{ label: t.addToCollection, run: () => setCollectionOpen(true) }] : []),
    ...moreActions,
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
        {album.playable && onPlay ? <button type="button" className={"cover-action cover-play" + (preparing ? " is-preparing" : "")} disabled={!enabled} onClick={() => onPlay(album.id, undefined, album.preparation)}
          aria-busy={preparing || undefined} aria-label={preparing ? t.preparingSacd : `${t.playAlbum}: ${album.title}`} title={preparing ? t.preparingSacd : t.playAlbum}>
          {preparing ? <LoaderCircle className="play-preparing" size={19} aria-hidden="true" /> : <Play size={19} fill="currentColor" aria-hidden="true" />}
        </button> : null}
        <div className="cover-more"><ActionMenu label={`${t.moreActions} · ${album.title}`} disabled={!enabled} actions={actions} /></div>
      </div>
      <div className="library-card-title"><strong title={album.title}>{album.title}</strong>
        <small>{primaryArtist ? <button type="button" className="artist-inline"
          onClick={() => requestArtistNavigation(primaryArtist, album.sourceId, sourceName || album.sourceName || undefined)}>{primaryArtist.credit ?? primaryArtist.name}</button> : album.artist}
          {[album.year, sourceName || album.sourceName].filter(Boolean).map((value) => <span key={String(value)}> · {value}</span>)}</small></div>
      {playlistOpen ? <PlaylistPicker client={client} locale={locale} selection={{ album: album.id }}
        onClose={() => setPlaylistOpen(false)} onUnauthorized={onUnauthorized} /> : null}
      {collectionOpen ? <CollectionPicker client={client} locale={locale} album={album.id}
        onClose={() => setCollectionOpen(false)} onUnauthorized={onUnauthorized} /> : null}
    </article>
  );
}

type ShelvesBySource = Partial<Record<HomeSourceKind, LibraryAlbum[]>>;
type FavoriteShelves = Partial<Record<HomeFavoriteShelf, LibraryAlbum[]>>;
type HomeShelves = {
  recent: ShelvesBySource; favorites: FavoriteShelves; suggested: LibraryAlbum[]; listening: RecentListening[] | null;
  rediscovery: Awaited<ReturnType<RemoteApiClient["getRediscovery"]>> | null;
};

function RemoteSurprise({ client, capabilities, locale, preferred, enabled, onPlay }: {
  client: RemoteApiClient;
  capabilities: RemoteCapabilities | null;
  locale: Locale;
  preferred: string | null;
  enabled: boolean;
  onPlay: (id: string, preparation?: LibraryAlbum["preparation"]) => void;
}) {
  const t = copy[locale];
  const sources = capabilities?.sources.filter((source) => source.capabilities?.includes("albums")) ?? [];
  const [open, setOpen] = useState(false);
  const [chosen, setChosen] = useState<string | null>(null);
  const [album, setAlbum] = useState<LibraryAlbum | null>(null);
  const [state, setState] = useState<"drawing" | "ready" | "failed">("ready");
  const request = useRef(0);
  const last = useRef<Record<string, string>>({});
  // The source open on the phone, or the first one.
  const source = sources.find((item) => item.id === (chosen ?? preferred))?.id ?? sources[0]?.id;
  useEffect(() => () => { request.current++; }, []);
  if (!source) return null;
  const draw = async (from: string) => {
    const own = ++request.current;
    setOpen(true); setState("drawing"); setAlbum(null);
    try {
      const drawn = await drawRemoteAlbum(client, from, last.current[from] ?? null);
      if (request.current !== own) return;
      if (drawn) last.current[from] = drawn.id;
      setAlbum(drawn); setState("ready");
    } catch {
      if (request.current === own) setState("failed");
    }
  };
  const close = () => { request.current++; setOpen(false); };
  return <>
    <button className="secondary-button home-surprise" type="button" onClick={() => void draw(source)}><Dices size={18} aria-hidden="true" />{t.surprise}</button>
    {open ? <RemoteDialog title={t.surprise} onClose={close}>
      {sources.length > 1 ? <label className="home-surprise-source">{t.surpriseSource}
        <select value={source} onChange={(event) => { setChosen(event.target.value); void draw(event.target.value); }}>
          {sources.map((item) => <option key={item.id} value={item.id}>{item.name}</option>)}
        </select></label> : null}
      {album ? <div className="home-surprise-album">
        <AlbumArtwork client={client} artwork={album.artwork} source={remoteArtworkSource(album.sourceId)} alt="" className="detail-art" />
        <strong>{album.title}</strong><small>{album.artist}</small>
      </div> : <p className="collection-message" role="status">{state === "drawing" ? t.loading : state === "failed" ? t.surpriseFailed : t.surpriseNone}</p>}
      <div className="home-surprise-actions">
        {album ? <button className="primary-button" type="button" disabled={!enabled} onClick={() => { close(); onPlay(album.id, album.preparation); }}>
          <Play size={17} fill="currentColor" aria-hidden="true" />{t.playCollection}</button> : null}
        <button className="secondary-button" type="button" disabled={state === "drawing"} onClick={() => void draw(source)}>{t.surpriseAgain}</button>
      </div>
      <button className="secondary-button settings-dialog-close" type="button" onClick={close}>{t.closeDialog}</button>
    </RemoteDialog> : null}
  </>;
}

function HomeDashboard({
  client,
  capabilities,
  enabled,
  onOpenAlbum,
  onPlay,
  onListError, onUnauthorized,
  locale,
  onNavigate,
  searchTerm,
  onSearchChange,
  onSearchSubmit,
  currentMedia,
  onAddToQueue,
  playlistEdit,
  shortcuts,
  onShortcutsChange,
  onOpenScreen,
  surpriseSource, onPlayRecent,
}: {
  client: RemoteApiClient;
  capabilities: RemoteCapabilities | null;
  enabled: boolean;
  onOpenAlbum: (id: string) => void;
  onPlay: (id: string, index?: number, preparation?: LibraryAlbum["preparation"]) => void;
  onListError: (code: RemoteErrorCode | null) => void; onUnauthorized: () => void;
  locale: Locale;
  onNavigate: (view: View) => void;
  searchTerm: string;
  onSearchChange: (value: string) => void;
  onSearchSubmit: () => void;
  currentMedia: string;
  onAddToQueue?: (album: string, selection: TrackSelection, placement: "end" | "next") => void;
  playlistEdit: boolean;
  shortcuts: RemoteHomeShortcut[];
  onShortcutsChange: (shortcuts: RemoteHomeShortcut[]) => void;
  onOpenScreen: () => void;
  surpriseSource: string | null;
  onPlayRecent: (selection: string) => void;
}) {
  const t = copy[locale];
  const hasSource = (capability: string) => capabilities?.sources.some((source) => source.capabilities?.includes(capability)) ?? false;
  const feature = (name: string) => capabilities?.features[name] === true;
  const cards: Array<{ view: RemoteHomeShortcut; label: string; icon: typeof Library; available: boolean }> = [
    { view: "library", label: t.collection, icon: Library, available: feature("collection") },
    { view: "explore", label: t.explore, icon: Compass, available: hasSource("explore") },
    { view: "favorites", label: t.favorites, icon: Heart, available: feature("favorites") },
    { view: "playlists", label: t.playlists, icon: ListMusic, available: feature("playlists") },
    { view: "radio", label: t.radio, icon: Radio, available: feature("radio") },
    { view: "sources", label: t.sources, icon: Server, available: (capabilities?.sources.length ?? 0) > 0 },
    { view: "equalizer", label: t.equalizer, icon: Equal, available: feature("audio") },
    { view: "audio", label: t.signalPath, icon: AudioLines, available: feature("audio") },
    { view: "now", label: t.player, icon: Disc3, available: feature("queue") },
    { view: "queue", label: t.queue, icon: ListMusic, available: feature("queue") },
    { view: "screen", label: t.screen, icon: Monitor, available: capabilities?.equipmentMode === "appliance" },
  ];
  const recentSources = homeRecentSources(capabilities);
  const recentSourceKey = recentSources.join();
  const firstSource = capabilities?.sources.find((source) => source.capabilities?.includes("explore"))?.id;
  // Only the servers suggest albums; a local folder's answer has none.
  const suggestionSource = firstSource === "navidrome" || firstSource === "jellyfin" ? firstSource : null;
  const favoritesAvailable = feature("favorites");
  const rediscoveryAvailable = hasSource("rediscovery");
  const memory = useContext(ListMemoryContext);
  const localFolders = useContext(LocalFoldersContext);
  const [kept] = useState(() => memory.get<HomeShelves>("home"));
  const [recentBySource, setRecent] = useState<ShelvesBySource>(kept?.recent ?? {});
  const [favoritesBySource, setFavorites] = useState<FavoriteShelves>(kept?.favorites ?? {});
  const [suggested, setSuggested] = useState<LibraryAlbum[]>(kept?.suggested ?? []);
  const [rediscovery, setRediscovery] = useState<HomeShelves["rediscovery"]>(kept?.rediscovery ?? null);
  const [listening, setListening] = useState<RecentListening[] | null>(kept?.listening ?? null);
  const [preferredTab, setPreferredTab] = useState(() => storageGet(HOME_TAB_STORAGE));
  const tab = openHomeTab(recentSources, preferredTab);
  const [recentFailed, setRecentFailed] = useState<HomeSourceKind | null>(null);
  const [recentAttempt, setRecentAttempt] = useState(0);
  const [favoritesPending, setFavoritesPending] = useState(true);
  const [favoritesFailed, setFavoritesFailed] = useState(false);
  const [favoritesAttempt, setFavoritesAttempt] = useState(0);
  // A list that the connection kept away asks again by itself, with the limit of the covers.
  const recentRepeat = useRef<ConnectionRetry | null>(null), favoritesRepeat = useRef<ConnectionRetry | null>(null);
  useEffect(() => () => { recentRepeat.current?.stop(); recentRepeat.current = null; }, [tab]);
  useEffect(() => () => { favoritesRepeat.current?.stop(); favoritesRepeat.current = null; }, []);
  useEffect(() => { memory.set("home", { recent: recentBySource, favorites: favoritesBySource, suggested, rediscovery, listening } satisfies HomeShelves); },
    [favoritesBySource, listening, memory, recentBySource, rediscovery, suggested]);
  const recent = tab ? recentBySource[tab] : undefined;
  const favoriteSources = homeFavoriteShelves(recentSources);
  const favorites = homeFavorites(favoriteSources, favoritesBySource);
  const [favoriteBusy, setFavoriteBusy] = useState<string | null>(null);
  const [customizing, setCustomizing] = useState(false);
  const toggleHomeFavorite = async (id: string, favorite: boolean) => {
    if (favoriteBusy || !enabled) return;
    setFavoriteBusy(id);
    onListError(null);
    try {
      await client.toggleFavorite(id, favorite);
      const marked = (items: LibraryAlbum[]) => items.map((item) => item.id === id ? { ...item, favorite } : item);
      setRecent((bySource) => Object.fromEntries(Object.entries(bySource).map(([kind, items]) => [kind, marked(items)])));
      setRediscovery((shelf) => shelf && { ...shelf, items: marked(shelf.items) });
      const owner = favorite ? undefined : favoriteSources.find((kind) => favoritesBySource[kind]?.some((item) => item.id === id));
      const album = [...recent ?? [], ...favorites, ...(rediscovery?.items ?? [])].find((item) => item.id === id);
      const source: HomeFavoriteShelf | undefined = !favorite || !album ? owner
        : album.sourceId === "navidrome" || album.sourceId === "jellyfin" ? album.sourceId : "desktop";
      if (source) setFavorites((bySource) => ({ ...bySource, [source]: favorite
        ? album ? [{ ...album, favorite: true }, ...(bySource[source] ?? []).filter((item) => item.id !== id)] : bySource[source] ?? []
        : (bySource[source] ?? []).filter((item) => item.id !== id) }));
    } catch (reason) {
      const code = errorCode(reason);
      if (code === "unauthorized") onUnauthorized();
      else if (code !== "cancelled") onListError(code);
    } finally { setFavoriteBusy(null); }
  };
  // A source that left takes what was kept of it along.
  useEffect(() => {
    if (!capabilities) return;
    const only = <T extends object>(bySource: T, kinds: readonly string[]): T =>
      Object.keys(bySource).every((kind) => kinds.includes(kind)) ? bySource
        : Object.fromEntries(Object.entries(bySource).filter(([kind]) => kinds.includes(kind))) as T;
    setRecent((bySource) => only(bySource, recentSources));
    setFavorites((bySource) => only(bySource, favoritesAvailable ? favoriteSources : []));
    if (!suggestionSource) setSuggested([]);
  }, [capabilities, favoritesAvailable, recentSourceKey, suggestionSource]);
  // Only the open tab asks its source; what was on screen stays until the new answer arrives.
  useEffect(() => {
    // While it repeats by itself, what the shelf says does not blink.
    if (!recentRepeat.current) setRecentFailed(null);
    if (!tab) return;
    const controller = new AbortController();
    let shown = Boolean(memory.get<HomeShelves>("home")?.recent[tab]?.length);
    void followPending<LibraryAlbum>({
      read: (signal) => client.getLibraryExplore(signal, tab, tab !== "local").then(({ added, pending }) => ({ items: added.slice(0, 6), pending })),
      show: (items) => { shown = items.length > 0; setRecent((bySource) => ({ ...bySource, [tab]: items })); },
      shown: () => shown,
      signal: controller.signal,
    }).then(() => {
      if (controller.signal.aborted) return;
      recentRepeat.current?.stop(); recentRepeat.current = null;
      setRecentFailed(null);
    }).catch((reason: unknown) => {
      if (controller.signal.aborted) return;
      if (errorCode(reason) === "unauthorized") { onUnauthorized(); return; }
      (recentRepeat.current ??= new ConnectionRetry(() => setRecentAttempt((value) => value + 1), undefined, connectionLost)).failed(reason);
      setRecentFailed(tab);
    });
    return () => controller.abort();
  }, [client, memory, onUnauthorized, recentAttempt, tab, tab === "local" ? localFolders : ""]);
  // Suggestions are only shown before there is any listening history.
  const wantsSuggestions = listening !== null && listening.length === 0;
  useEffect(() => {
    if (!suggestionSource || !wantsSuggestions) return;
    const controller = new AbortController();
    void client.getLibraryExplore(controller.signal, suggestionSource, true).then(({ suggested: recommendations }) => {
      if (!controller.signal.aborted) setSuggested(recommendations.slice(0, 6));
    }).catch((reason: unknown) => { if (!controller.signal.aborted && errorCode(reason) === "unauthorized") onUnauthorized(); });
    return () => controller.abort();
  }, [client, onUnauthorized, suggestionSource, wantsSuggestions]);
  // Each source's favorites appear as they arrive.
  useEffect(() => {
    if (!favoritesAvailable || !capabilities) return;
    const controller = new AbortController();
    setFavoritesPending(true);
    if (!favoritesRepeat.current) setFavoritesFailed(false);
    let failed = false;
    const failure = (reason: unknown) => {
      failed = true;
      setFavoritesFailed(true);
      (favoritesRepeat.current ??= new ConnectionRetry(() => setFavoritesAttempt((value) => value + 1), undefined, connectionLost)).failed(reason);
    };
    void Promise.all(favoriteSources.map((kind) => client.getLibraryFavorites(0, controller.signal, kind, true).then(({ items, unavailable }) => {
      if (controller.signal.aborted) return;
      if (unavailable?.length) failure(new RemoteApiError("source_offline"));
      else setFavorites((bySource) => ({ ...bySource, [kind]: items.slice(0, 6) }));
    }).catch((reason: unknown) => {
      if (controller.signal.aborted) return;
      if (errorCode(reason) === "unauthorized") onUnauthorized();
      else failure(reason);
    }))).then(() => {
      if (controller.signal.aborted) return;
      setFavoritesPending(false);
      if (failed) return;
      favoritesRepeat.current?.stop(); favoritesRepeat.current = null;
      setFavoritesFailed(false);
    });
    return () => controller.abort();
  }, [capabilities, client, favoritesAttempt, favoritesAvailable, onUnauthorized, recentSourceKey]);
  useEffect(() => {
    const controller = new AbortController();
    void client.getRecentListening(6, controller.signal).then((items) => {
      if (!controller.signal.aborted) setListening(items);
    }).catch((reason: unknown) => {
      if (controller.signal.aborted) return;
      if (errorCode(reason) === "unauthorized") onUnauthorized();
      else setListening((items) => items ?? []);
    });
    return () => controller.abort();
  }, [client, currentMedia, onUnauthorized]);
  useEffect(() => {
    if (!rediscoveryAvailable) { setRediscovery(null); return; }
    const controller = new AbortController();
    void client.getRediscovery(controller.signal).then((shelf) => {
      if (!controller.signal.aborted) setRediscovery(shelf);
    }).catch((reason: unknown) => {
      if (!controller.signal.aborted && errorCode(reason) === "unauthorized") onUnauthorized();
    });
    return () => controller.abort();
  }, [client, onUnauthorized, rediscoveryAvailable]);
  const visibleSuggestions = listening ? homeSuggestions(listening.length > 0, recent ?? [], suggested) : [];
  const card = (album: LibraryAlbum) => <AlbumCard key={album.id}
    client={client} album={album} t={t} onOpen={albumCardOpenHandler(album.id, onOpenAlbum)} onPlay={onPlay}
    onFavorite={toggleHomeFavorite} favoriteBusy={favoriteBusy === album.id} enabled={enabled} locale={locale}
    onUnauthorized={onUnauthorized} onAddToQueue={onAddToQueue} playlistEdit={playlistEdit} />;
  /** A strip of covers; while it has none its place is kept and says why. */
  const strip = (name: string, albums: LibraryAlbum[] | undefined, loading: boolean, failed: boolean, retry: () => void) => <div className="home-shelf">
    <div className="recent-grid recent-grid-scroll" role="group" aria-label={name} tabIndex={albums?.length ? 0 : -1} aria-busy={loading && !albums}>
      {albums?.length ? albums.map(card) : [0, 1, 2].map((index) => <div key={index} className="library-card home-placeholder" aria-hidden="true">
        <div className="library-cover"><div className="card-art" /></div><div className="library-card-title" /></div>)}
    </div>
    {!albums?.length ? <div className="home-shelf-message" role="status"><p>{failed ? t.errorUnavailable : loading && !albums ? t.loading : t.noAlbums}</p>
      {failed ? <button type="button" className="secondary-button" onClick={retry}>{t.retry}</button> : null}</div>
      : failed ? <p className="home-shelf-note" role="status">{t.homeNotUpdated} <button type="button" className="text-action" onClick={retry}>{t.retry}</button></p> : null}
  </div>;
  return (
    <section className="home-view" aria-label={t.openHome}>
      <form className="home-search" onSubmit={(event) => { event.preventDefault(); onSearchSubmit(); }}>
        <Search size={20} aria-hidden="true" />
        <label className="sr-only" htmlFor="remote-global-search">{t.searchMusic}</label>
        <input id="remote-global-search" type="search" value={searchTerm} onChange={(event) => onSearchChange(event.currentTarget.value)} placeholder={t.searchMusic} maxLength={120} />
        <button type="submit" aria-label={t.searchNav} title={t.searchNav}><ChevronRight size={20} aria-hidden="true" /></button>
      </form>
      <RemoteSurprise client={client} capabilities={capabilities} locale={locale} preferred={surpriseSource} enabled={enabled}
        onPlay={(id, preparation) => onPlay(id, undefined, preparation)} />
      <div className="section-heading home-shortcuts-heading"><h2>{t.homeShortcuts}</h2><button className="text-action" type="button" onClick={() => setCustomizing(true)}>{t.customizeHome}</button></div>
      <div className="home-card-grid">
        {!capabilities ? shortcuts.map((shortcut) => <span className="home-action-card home-placeholder" key={shortcut} aria-hidden="true" />) : null}
        {shortcuts.flatMap((shortcut) => {
          const card = cards.find((item) => item.view === shortcut);
          return card?.available ? [card] : [];
        }).map(({ view, label, icon: Icon }) => (
          <button className="home-action-card" type="button" key={view} onClick={() => view === "screen" ? onOpenScreen() : onNavigate(view)}>
            <span className="home-card-icon"><Icon size={30} strokeWidth={1.7} aria-hidden="true" /></span>
            <strong>{label}</strong>
          </button>
        ))}
      </div>
      {!capabilities || tab ? <section className="remote-subsection" aria-labelledby="remote-recent-title">
        <h2 id="remote-recent-title">{t.recentlyAdded}</h2>
        {recentSources.length > 1 ? <div className="collection-mode-switch source-chips" role="group" aria-label={t.selectSource}>
          {recentSources.map((kind) => <button type="button" key={kind} aria-pressed={kind === tab}
            onClick={() => { setPreferredTab(kind); storageSet(HOME_TAB_STORAGE, kind); }}>{kind === "local" ? t.localSource : homeServerNames[kind]}</button>)}
        </div> : null}
        {strip(t.recentlyAdded, recent, !capabilities || recentFailed !== tab, recentFailed !== null && recentFailed === tab,
          () => { recentRepeat.current?.stop(); recentRepeat.current = null; setRecentAttempt((value) => value + 1); })}
      </section> : null}
      {listening === null || listening.length ? <section className="remote-subsection">
        <h2>{t.recentlyListened}</h2>
        <ol className={"album-track-list" + (listening ? "" : " home-listening-pending")} aria-busy={!listening}>{(listening ?? []).map((item, index) => <li key={item.selection ?? `${item.playedAt}:${index}`}>
          <button type="button" disabled={!enabled || !item.selection}
            onClick={() => { if (item.selection) onPlayRecent(item.selection); }}>
            <Play size={17} aria-hidden="true" />
            <span className="album-track-copy"><strong>{item.title}</strong>
              <small>{[item.artist, item.album, item.source, !item.selection && t.recentTrackUnavailable].filter(Boolean).join(" · ")}</small></span>
            <time className="album-track-duration" dateTime={new Date(item.playedAt).toISOString()}>{new Date(item.playedAt).toLocaleDateString(locale, { month: "short", day: "numeric" })}</time>
          </button>
        </li>)}</ol>
      </section> : null}
      {visibleSuggestions.length ? <section className="remote-subsection">
        <h2>{t.suggestedAlbums}</h2>
        <div className="recent-grid recent-grid-scroll" role="group" aria-label={t.suggestedAlbums} tabIndex={0}>{visibleSuggestions.map(card)}</div>
      </section> : null}
      {!capabilities || favoritesAvailable ? <section className="remote-subsection">
        <div className="section-heading"><h2>{t.favorites}</h2><button type="button" className="text-action" onClick={() => onNavigate("favorites")}>{t.viewAll}</button></div>
        {strip(t.favorites, favorites.length || !favoritesPending ? favorites : undefined, favoritesPending, favoritesFailed,
          () => { favoritesRepeat.current?.stop(); favoritesRepeat.current = null; setFavoritesAttempt((value) => value + 1); })}
      </section> : null}
      {rediscoveryAvailable && rediscovery?.items.length ? <section className="remote-subsection" aria-labelledby="remote-rediscovery-title">
        <h2 id="remote-rediscovery-title">{rediscovery.mode === "collection" ? t.collectionSuggestions : t.rediscover}</h2>
        <div className="recent-grid recent-grid-scroll" role="group" aria-labelledby="remote-rediscovery-title" tabIndex={0}>
          {rediscovery.items.map((album) => <AlbumCard key={album.id}
            client={client} album={album} t={t} onOpen={albumCardOpenHandler(album.id, onOpenAlbum)} onPlay={onPlay}
            onFavorite={toggleHomeFavorite} favoriteBusy={favoriteBusy === album.id} enabled={enabled} locale={locale}
            onUnauthorized={onUnauthorized} onAddToQueue={onAddToQueue} playlistEdit={playlistEdit} />)}
        </div>
      </section> : null}
      {customizing ? <RemoteDialog title={t.customizeHome} onClose={() => setCustomizing(false)}>
        <p className="shortcut-help">{t.addShortcutHint}</p>
        <p className="shortcut-count">{shortcuts.length} / 6</p>
        <ol className="shortcut-order">{shortcuts.map((shortcut, index) => {
          const card = cards.find((item) => item.view === shortcut);
          if (!card?.available) return null;
          const Icon = card.icon;
          return <li key={shortcut}><span className="shortcut-order-name"><Icon size={18} aria-hidden="true" />{card.label}</span>
            <span className="shortcut-order-actions">
              <button type="button" className="icon-button" disabled={index === 0} onClick={() => onShortcutsChange(reorderRemoteHomeShortcut(shortcuts, shortcut, -1))} aria-label={t.moveShortcutUp}><ChevronLeft size={18} aria-hidden="true" /></button>
              <button type="button" className="icon-button" disabled={index === shortcuts.length - 1} onClick={() => onShortcutsChange(reorderRemoteHomeShortcut(shortcuts, shortcut, 1))} aria-label={t.moveShortcutDown}><ChevronRight size={18} aria-hidden="true" /></button>
              <button type="button" className="icon-button shortcut-remove" onClick={() => onShortcutsChange(updateRemoteHomeShortcut(shortcuts, shortcut, false))} aria-label={`${t.removeShortcut}: ${card.label}`}><X size={17} aria-hidden="true" /></button>
            </span>
          </li>;
        })}</ol>
        <div className="shortcut-add-list">{cards.filter((card) => card.available && !shortcuts.includes(card.view)).map((card) => {
          const Icon = card.icon;
          return <button type="button" className="shortcut-add" key={card.view} disabled={shortcuts.length >= 6}
            onClick={() => onShortcutsChange(updateRemoteHomeShortcut(shortcuts, card.view, true))}>
            <Icon size={18} aria-hidden="true" /><span>{card.label}</span><span aria-hidden="true">+</span>
          </button>;
        })}</div>
        <div className="shortcut-dialog-actions">
          <button type="button" className="text-action" onClick={() => onShortcutsChange([...defaultRemoteHomeShortcuts])}>{t.restoreDefaults}</button>
          <button type="button" className="primary-button" onClick={() => setCustomizing(false)}>{t.done}</button>
        </div>
      </RemoteDialog> : null}
    </section>
  );
}

function FavoritesPanel({ client, locale, enabled, onPlay, onOpenAlbum, onUnauthorized, onAddToQueue, playlistEdit }: {
  client: RemoteApiClient; locale: Locale; enabled: boolean;
  onPlay: (id: string, index?: number, preparation?: LibraryAlbum["preparation"]) => void; onOpenAlbum: (id: string) => void; onUnauthorized: () => void;
  onAddToQueue?: (album: string, selection: TrackSelection, placement: "end" | "next") => void; playlistEdit: boolean;
}) {
  const t = copy[locale];
  const memory = useContext(ListMemoryContext);
  // An album removed from the favorites on its own page is no longer part of this list.
  const [remembered] = useState(() => {
    const kept = memory.get<{ albums: LibraryAlbum[]; offset: number; total: number }>("favorites");
    if (!kept) return null;
    const albums = kept.albums.filter((album) => album.favorite !== false);
    const removed = kept.albums.length - albums.length;
    return { albums, offset: kept.offset - removed, total: kept.total - removed };
  });
  const [albums, setAlbums] = useState<LibraryAlbum[]>(remembered?.albums ?? []);
  const [offset, setOffset] = useState(remembered?.offset ?? 0);
  const [total, setTotal] = useState(remembered?.total ?? 0);
  const [offline, setOffline] = useState<string[]>([]);
  const [loading, setLoading] = useState(!remembered);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<RemoteErrorCode | null>(null);
  const [attempt, setAttempt] = useState(0);
  const moreController = useRef<AbortController | null>(null);
  useEffect(() => {
    if (remembered && attempt === 0) return () => { moreController.current?.abort(); moreController.current = null; };
    const controller = new AbortController();
    moreController.current?.abort(); moreController.current = null;
    setLoading(true); setError(null);
    void client.getLibraryFavorites(0, controller.signal, "all").then((page) => {
      if (controller.signal.aborted) return;
      setAlbums(page.items); setOffset(page.items.length); setTotal(page.total); setOffline(page.unavailable ?? []);
    }).catch((reason: unknown) => {
      if (!controller.signal.aborted) { const code = errorCode(reason); setError(code); if (code === "unauthorized") onUnauthorized(); }
    }).finally(() => { if (!controller.signal.aborted) setLoading(false); });
    return () => { controller.abort(); moreController.current?.abort(); moreController.current = null; };
  }, [attempt, client, onUnauthorized, remembered]);
  useEffect(() => { if (albums.length) memory.set("favorites", { albums, offset, total }); }, [albums, memory, offset, total]);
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
    {error && error !== "cancelled" ? <ListError locale={locale} code={error} message={errorText(locale, error)} onRetry={() => setAttempt((value) => value + 1)} /> : null}
    {offline.length ? <p className="collection-message" role="status">{t.sourcesOffline} {offline.join(", ")}</p> : null}
    {loading && albums.length === 0 ? <p className="collection-message" role="status">{t.loading}</p> : null}
    {!loading && !error && !offline.length && albums.length === 0 ? <p className="collection-message">{t.noFavoritesAll}</p> : null}
    <div className="library-grid">{albums.map((album) => <AlbumCard key={album.id} client={client}
      album={{ ...album, favorite: true }} t={t} sourceName={album.sourceName || t.localSource}
      onOpen={albumCardOpenHandler(album.id, onOpenAlbum)} onPlay={onPlay} onFavorite={() => void remove(album)}
      enabled={enabled} favoriteBusy={busy !== null || loading} locale={locale} onUnauthorized={onUnauthorized}
      onAddToQueue={onAddToQueue} playlistEdit={playlistEdit} />)}</div>
    {offset < total ? <button className="load-more" type="button" disabled={loading || busy !== null} onClick={() => void loadMore()}>
      {loading ? t.loading : t.loadMoreAlbums}</button> : null}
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
  const memory = useContext(ListMemoryContext);
  const [data, setData] = useState<{ suggested: LibraryAlbum[]; added: LibraryAlbum[] } | null>(null);
  const [error, setError] = useState<RemoteErrorCode | null>(null);
  const [loading, setLoading] = useState(true);
  const [attempt, setAttempt] = useState(0);
  const [favoriteBusy, setFavoriteBusy] = useState<string | null>(null);
  useEffect(() => {
    const remembered = active ? memory.get<{ suggested: LibraryAlbum[]; added: LibraryAlbum[] }>(`explore:${active}`) : undefined;
    setData(remembered ?? null);
    setError(null);
    setLoading(Boolean(active) && !remembered);
    if (!active || remembered) return;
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
  }, [active, attempt, client, memory, onUnauthorized]);
  useEffect(() => { if (data && active) memory.set(`explore:${active}`, data); }, [data]);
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
    {error ? <ListError locale={locale} code={error} message={errorText(locale, error)}
      onRetry={() => data ? setError(null) : setAttempt((value) => value + 1)} /> : null}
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

function FolderProblems({ problems, locale, onDevice }: {
  problems: RemoteFolderProblem[];
  locale: Locale;
  onDevice: (command: RemoteCommand) => Promise<RemoteErrorCode | null>;
}) {
  const t = copy[locale];
  const [asking, setAsking] = useState<{ problem: RemoteFolderProblem; operation: "use" | "remove" } | null>(null);
  const [working, setWorking] = useState(false);
  const [failed, setFailed] = useState(false);
  const run = async () => {
    if (!asking || working) return;
    setWorking(true);
    setFailed(false);
    const code = await onDevice({ action: "music_folder", key: asking.problem.key, operation: asking.operation });
    setWorking(false);
    setAsking(null);
    // "changed": the folder was dealt with meanwhile, and the state just read again says so.
    if (code && code !== "changed" && code !== "unauthorized") setFailed(true);
  };
  return <section className="folder-problems" aria-label={t.folderTitle}>
    {problems.map((problem) => <div key={problem.key} className="collection-message" role="alert">
      <strong>{problem.name}</strong>
      <p>{t[`folderCause_${problem.cause}`]}{problem.refusal ? ` ${t[`folderRefusal_${problem.refusal}`]}` : ""}</p>
      {problem.can_use_current ? <button className="secondary-button" type="button" disabled={working}
        onClick={() => setAsking({ problem, operation: "use" })}>{t.folderUse}</button> : null}
      <button className="secondary-button" type="button" disabled={working}
        onClick={() => setAsking({ problem, operation: "remove" })}>{t.folderRemove}</button>
    </div>)}
    {failed ? <p className="error-message" role="alert">{t.folderFailed}</p> : null}
    {asking ? <RemoteDialog title={asking.operation === "use" ? t.folderUse : t.folderRemove} onClose={() => { if (!working) setAsking(null); }}>
      <p><strong>{asking.problem.name}</strong></p>
      <p>{asking.operation === "use" ? t.folderConfirmUse : t.folderConfirmRemove}</p>
      <button className="secondary-button" type="button" disabled={working} onClick={() => setAsking(null)}>{t.folderCancel}</button>
      <button className="secondary-button" type="button" disabled={working} onClick={() => void run()}>{asking.operation === "use" ? t.folderUse : t.folderRemove}</button>
    </RemoteDialog> : null}
  </section>;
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

/** True while the computer accepts changes to the personal collections. */
const CollectionEditContext = createContext(false);

function CollectionPicker({ client, locale, album, onClose, onUnauthorized }: {
  client: RemoteApiClient; locale: Locale; album: string; onClose: () => void; onUnauthorized: () => void;
}) {
  const t = copy[locale];
  const memory = useContext(ListMemoryContext);
  const [items, setItems] = useState<PersonalCollection[]>([]);
  const [total, setTotal] = useState(0);
  const [busy, setBusy] = useState(true);
  const [error, setError] = useState<RemoteErrorCode | null>(null);
  const [done, setDone] = useState<string | null>(null);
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
    const page = await client.getPersonalCollections(offset, signal);
    if (signal.aborted) return;
    setItems((current) => offset ? [...current, ...page.items] : page.items);
    setTotal(page.total);
  }), [client, run]);
  useEffect(() => {
    void load(0);
    return () => { request.current?.abort(); request.current = null; };
  }, [load]);
  const add = (collection: PersonalCollection) => run(async (signal) => {
    const added = await client.editPersonalCollection({ action: "add", collection: collection.id, album }, signal);
    memory.forget(`personalCollections:${collection.id}`);
    if (!signal.aborted) setDone(`${added ? t.collectionAdded : t.collectionHasAlbum} ${collection.name}`);
  });

  return <RemoteDialog title={t.addToCollection} onClose={onClose}>
    {error ? <p className="error-message" role="alert">{errorText(locale, error) || t.actionUnavailable}</p> : null}
    {busy ? <p className="muted" role="status">{t.loading}</p> : null}
    {done ? <p role="status">{done}</p> : <>
      {!items.length && !busy && !error ? <p className="muted">{t.noPersonalCollections} {t.collectionCreateHint}</p> : null}
      <ul className="catalog-list">{items.map((item) => <li key={item.id}><button type="button" disabled={busy}
        onClick={() => void add(item)}><span>{item.name || t.personalCollections}</span></button></li>)}</ul>
    </>}
    <div className="section-actions">
      {!done && (items.length < total || error && !items.length) ? <button className="secondary-button" type="button" disabled={busy}
        onClick={() => void load(items.length)}>{error ? t.retry : t.loadMore}</button> : null}
      <button className="secondary-button" type="button" disabled={busy} onClick={onClose}>{done ? t.done : t.cancel}</button>
    </div>
  </RemoteDialog>;
}

function PersonalCollectionsPanel({ client, locale, enabled, selected, onSelect, onOpenAlbum, onPlay, onUnauthorized }: {
  client: RemoteApiClient;
  locale: Locale;
  enabled: boolean;
  selected: string | null;
  onSelect: (id: string) => void;
  onOpenAlbum: (id: string) => void;
  onPlay: (id: string, revision: string) => void;
  onUnauthorized: () => void;
}) {
  const t = copy[locale];
  const memory = useContext(ListMemoryContext);
  const [list, setList] = useState<LibraryPage<PersonalCollection> | null>(null);
  const [detail, setDetail] = useState<PersonalCollectionDetail | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<RemoteErrorCode | null>(null);
  const pending = useRef<AbortController | null>(null);
  const editable = useContext(CollectionEditContext);
  const [removing, setRemoving] = useState<PersonalCollectionMember | null>(null);
  const [mutation, setMutation] = useState(false);
  const changing = useRef<AbortController | null>(null);
  useEffect(() => () => { changing.current?.abort(); changing.current = null; }, [selected]);

  const load = useCallback(async (id: string | null, offset = 0, revision?: string) => {
    pending.current?.abort();
    const controller = new AbortController();
    pending.current = controller;
    setLoading(true);
    setError(null);
    try {
      if (id) {
        let page = await client.getPersonalCollection(id, offset, controller.signal);
        if (offset && page.revision !== revision && !controller.signal.aborted) {
          page = await client.getPersonalCollection(id, 0, controller.signal);
        }
        if (!controller.signal.aborted) setDetail(previous =>
          page.offset && previous?.revision === page.revision ? { ...page, items: [...previous.items, ...page.items] } : page);
        return page;
      } else {
        const page = await client.getPersonalCollections(offset, controller.signal);
        if (!controller.signal.aborted) setList(previous =>
          offset && previous ? { ...page, items: [...previous.items, ...page.items] } : page);
      }
    } catch (reason) {
      if (!controller.signal.aborted) {
        const code = errorCode(reason);
        if (code === "unauthorized") onUnauthorized();
        else if (code !== "cancelled") setError(code);
      }
    } finally {
      if (pending.current === controller) {
        pending.current = null;
        setLoading(false);
      }
    }
  }, [client, onUnauthorized]);

  useEffect(() => {
    const open = selected ? memory.get<PersonalCollectionDetail>(`personalCollections:${selected}`) : undefined;
    const known = selected ? undefined : memory.get<LibraryPage<PersonalCollection>>("personalCollections");
    setDetail(open ?? null);
    if (known) setList(known);
    if (open || known) { setError(null); setLoading(false); }
    else void load(selected);
    return () => { pending.current?.abort(); pending.current = null; };
  }, [load, memory, selected]);
  useEffect(() => { if (detail) memory.set(`personalCollections:${detail.id}`, detail); }, [detail, memory]);
  useEffect(() => { if (list) memory.set("personalCollections", list); }, [list, memory]);

  const active = detail?.id === selected ? detail : null;
  // Sent once: after any answer the list is read again, never the command.
  const mutate = async (command: CollectionEdit) => {
    if (!enabled || !editable || changing.current) return;
    const controller = new AbortController();
    changing.current = controller;
    setMutation(true);
    let failed: RemoteErrorCode | null = null;
    try {
      await client.editPersonalCollection(command, controller.signal);
    } catch (reason) {
      failed = errorCode(reason);
    }
    if (controller.signal.aborted) return;
    setRemoving(null);
    if (failed === "unauthorized") onUnauthorized();
    else {
      // As many albums as were on the screen, so that the list stays where it was.
      const shown = detail?.items.length ?? 0;
      let page = await load(command.collection);
      while (page && page.offset + page.items.length < Math.min(shown, page.total) && page.items.length && !controller.signal.aborted) {
        page = await load(command.collection, page.offset + page.items.length, page.revision);
      }
      if (failed && !controller.signal.aborted) setError(failed);
    }
    if (changing.current === controller) changing.current = null;
    if (!controller.signal.aborted) setMutation(false);
  };
  const memberActions = (member: PersonalCollectionMember, index: number) => {
    if (!editable || !active) return [];
    const selection = { collection: active.id, revision: active.revision, item: member.id };
    const above = active.items[index - 1]?.id, below = active.items[index + 1]?.id;
    return [
      { label: t.moveUp, disabled: !above || mutation, run: () => { if (above) void mutate({ action: "move", ...selection, target: above }); } },
      { label: t.moveDown, disabled: !below || mutation, run: () => { if (below) void mutate({ action: "move", ...selection, target: below }); } },
      { label: t.collectionRemove, disabled: mutation, run: () => setRemoving(member) },
    ];
  };
  return <section className="remote-section" aria-label={t.personalCollections}>
    <div className="section-heading">
      <div><h2>{active?.name || t.personalCollections}</h2>
        {active ? <p className="muted">{t.personalCollections}</p> : null}</div>
      <button className="icon-button" type="button" disabled={loading} aria-label={t.refreshInfo}
        onClick={() => void load(selected)}><RefreshCw size={18} aria-hidden="true" /></button>
    </div>
    {selected ? active && <>
      {!active.total ? <p className="collection-message">{t.emptyPersonalCollection}</p>
        : <button className="primary-button playlist-play-all" type="button" disabled={!enabled || mutation || loading}
          onClick={() => onPlay(active.id, active.revision)}><Play size={17} fill="currentColor" aria-hidden="true" />{t.playCollection}</button>}
      <div className="library-grid">{active.items.map((member, index) => {
        const album = member.album;
        if (album) return <AlbumCard key={member.id} client={client} album={album} t={t} locale={locale}
          sourceName={member.source} enabled={enabled} onOpen={() => onOpenAlbum(album.id)}
          onUnauthorized={onUnauthorized} playlistEdit={false} moreActions={memberActions(member, index)} />;
        const status = member.status === "unresolved" ? t.collectionMemberUnresolved : t.collectionMemberUnavailable;
        return <article className="library-card" key={member.id}>
          <div className="library-cover"><AlbumArtwork client={client} artwork="" alt="" className="card-art" />
            {editable ? <div className="cover-more"><ActionMenu label={`${t.moreActions} · ${member.title || status}`} disabled={!enabled || mutation}
              actions={memberActions(member, index)} /></div> : null}</div>
          <div className="library-card-title">
            <strong>{member.title || status}</strong>
            <small>{[member.title && status, member.source, member.artist].filter(Boolean).join(" · ")}</small>
          </div>
        </article>;
      })}</div>
      {active.items.length < active.total ? <button className="load-more" type="button" disabled={loading}
        onClick={() => void load(active.id, active.items.length, active.revision)}>{t.loadMoreAlbums}</button> : null}
    </> : <>
      {!loading && !error && !list?.items.length ? <p className="collection-message">{t.noPersonalCollections}</p> : null}
      <div className="playlist-grid">{list?.items.map((collection) =>
        <button className="playlist-card" key={collection.id} type="button" onClick={() => onSelect(collection.id)}>
          <span className="home-card-icon"><Library size={23} aria-hidden="true" /></span>
          <span className="playlist-card-copy"><strong>{collection.name || t.personalCollections}</strong></span>
          <ChevronRight size={18} aria-hidden="true" />
        </button>)}</div>
      {list && list.items.length < list.total ? <button className="load-more" type="button" disabled={loading}
        onClick={() => void load(null, list.items.length)}>{t.loadMorePersonalCollections}</button> : null}
    </>}
    {loading ? <p className="collection-message" role="status">{t.loading}</p> : null}
    {removing && active ? <RemoteDialog title={t.collectionRemove} onClose={() => { if (!mutation) setRemoving(null); }}>
      <p>{t.collectionRemoveQuestion} <strong>{removing.title}</strong></p>
      <div className="section-actions">
        <button className="secondary-button" type="button" disabled={mutation} onClick={() => setRemoving(null)}>{t.cancel}</button>
        <button className="primary-button" type="button" disabled={mutation || !enabled}
          onClick={() => void mutate({ action: "remove", collection: active.id, revision: active.revision, item: removing.id, confirmed: true })}>{mutation ? t.loading : t.collectionRemove}</button>
      </div>
    </RemoteDialog> : null}
    {error ? <ListError locale={locale} code={error} message={errorText(locale, error)} disabled={loading} onRetry={() => void load(selected)} /> : null}
  </section>;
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
  const memory = useContext(ListMemoryContext);
  const [list, setList] = useState<LibraryPage<RemotePlaylist> | null>(() => memory.get("playlists") ?? null);
  const shown = useRef(0);
  useEffect(() => {
    shown.current = list?.items.length ?? 0;
    if (list) memory.set("playlists", list);
  }, [list, memory]);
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
        // Back from a playlist: refresh as many as were loaded, so the list keeps its length and position.
        const next = offset ? await client.getPlaylists(offset, controller.signal)
          : await readPages((start) => client.getPlaylists(start, controller.signal), shown.current);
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
  // Unavailable tracks are skipped; only a list without any other track cannot play.
  const playableAny = detail && detail.total > 0 && (metadata ? metadata.playableCount > 0
    : detail.items.length < detail.total || detail.items.some(({ playable }) => playable));

  return <section className="remote-section">
    {selected ? detail && itemKey ? <>
      <div className="section-heading">
        <div><h2>{detail.name}</h2><p className="muted">{detail.total} {t.tracks} · {t.playlistOwner}</p></div>
        {editable ? <ActionMenu label={t.moreActions} disabled={!canManage} actions={[
          { label: t.renamePlaylist, run: () => { setName(detail.name); setDialog("rename"); } },
          { label: t.deletePlaylist, run: () => setDialog("delete") },
        ]} /> : null}
      </div>
      {detail.total ? <button className="primary-button playlist-play-all" type="button" disabled={!available || !playableAny}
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
            <span className="album-track-copy"><strong>{item.title}</strong><small>{[!item.playable && t.unavailableTrack, item.artist, item.album, item.source].filter(Boolean).join(" · ")}</small></span>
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
    {error && !dialog ? <ListError locale={locale} code={error} message={errorText(locale, error)} disabled={loading || mutation}
      reloaded={selected !== null && detail !== null} onRetry={() => void load(selected)} /> : null}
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
    {error ? <ListError locale={locale} code={error} message={errorText(locale, error)} disabled={loading} onRetry={() => setAttempt((value) => value + 1)} /> : null}{loading && !filters ? <p className="collection-message">{t.loading}</p> : null}
    {!loading && stations.length === 0 && !searching && !error ? <p className="empty-card"><Radio size={22}/>{mode === "favorites" ? t.noFavoritesAll : t.noRadioStations}</p> : null}
    <div className="station-list">{stations.map((station) => <article className="station-row" key={station.id}><span className="station-icon"><Radio size={19}/></span><span className="station-copy"><strong>{station.name}</strong><small>{[station.countryCode, station.tags.slice(0,3).join(" · "), station.codec && `${station.codec} ${station.bitrate ? `${station.bitrate} kbps` : ""}`].filter(Boolean).join(" · ") || (station.manual ? t.manualStation : t.radioDirectory)}</small></span><button className="icon-button favorite-toggle" type="button" disabled={!enabled || busy} onClick={() => void toggle(station)} aria-label={station.favorite ? t.removeStationFavorite : t.addStationFavorite} title={station.favorite ? t.removeStationFavorite : t.addStationFavorite}><Heart size={17} fill={station.favorite ? "currentColor" : "none"}/></button><button className="mini-play" type="button" disabled={!enabled || busy} onClick={() => onPlay(station.id)} aria-label={t.playStation} title={t.playStation}><Play size={17} fill="currentColor"/></button></article>)}</div>
    {mode === "search" && hasMore ? <button className="load-more" type="button" disabled={searching} onClick={() => void runSearch(undefined, offset, true)}>{searching ? t.loading : t.moreStations}</button> : null}
  </section>;
}

type RemoteAudioMutationCommand = Extract<RemoteCommand, { action: "audio_preset" | "audio_headphone" | "audio_equalizer" | "audio_apply_preset" | "audio_apply_draft" | "audio_compare" | "audio_equipment_preset" | "audio_preset_create" | "audio_preset_update" }>;
type RemoteAudioOutcome = {
  command: RemoteAudioMutationCommand;
  failure: RemoteErrorCode | null;
  presetRevision?: string;
  applyRevision?: string | null;
  compareRevision?: string | null;
  baselineSource?: EqPreset | null;
  baselineUserPresetIds?: string[];
};

function OutputPanel({ client, locale, onUnauthorized }: {
  client: RemoteApiClient;
  locale: Locale;
  onUnauthorized: () => void;
}) {
  const t = copy[locale];
  const [state, setState] = useState<OutputState | null>(null);
  const [asking, setAsking] = useState<OutputChoice | null>(null);
  const [error, setError] = useState<RemoteErrorCode | null>(null);
  const [sending, setSending] = useState(false);
  const [attempt, setAttempt] = useState(0);

  // Not "fresh": what is shown may be old, and nothing can be changed from it.
  const [link, setLink] = useState<"fresh" | "asking" | "lost">("asking");

  useEffect(() => {
    const poll = panelPoll({
      read: async (signal) => parseOutput(await client.getOutput(signal)),
      onValue: (value) => {
        setState(value);
        setLink("fresh");
        return value?.phase === "switching" ? 1_000 : 5_000;
      },
      onFailure: (reason) => {
        setLink("lost");
        if (errorCode(reason) === "unauthorized") onUnauthorized();
        return 5_000;
      },
    });
    const unwatch = watchReturn(window, document, {
      lost: () => setLink("lost"),
      back: () => { setLink((value) => value === "fresh" ? "asking" : value); poll.restart(); },
    });
    return () => { unwatch(); poll.stop(); };
  }, [attempt, client, onUnauthorized]);

  const send = async (choice: OutputChoice) => {
    setAsking(null);
    setSending(true);
    setError(null);
    try {
      await client.sendControl(outputCommand(choice), requestId());
    } catch (reason) {
      const code = errorCode(reason);
      setError(code);
      if (code === "unauthorized") onUnauthorized();
    } finally {
      setSending(false);
      setLink("asking");
      setAttempt((value) => value + 1);
    }
  };

  if (!state) return error ? <p className="collection-message error-message" role="alert">{errorText(locale, error) || t.actionUnavailable}</p> : null;
  const modeName = (mode: OutputState["mode"]) => mode === "shared" ? t.outputShared : mode === "equalizer" ? t.outputEqualizer : mode === "direct" ? t.outputDirect : null;
  const label = (choice: OutputChoice) => choice.target === "shared" ? t.outputShared : choice.target === "equalizer" ? t.outputEqualizer
    : choice.target === "confirm_direct" ? t.outputConfirmVolume : choice.device?.name ?? "";
  const choices = outputChoices(state);
  const direct = choices.filter((choice) => choice.target === "direct");
  const others = choices.filter((choice) => choice.target !== "direct");
  const button = (choice: OutputChoice) => <button key={choice.target + (choice.device?.key ?? "")} type="button" className="secondary-button"
    disabled={sending || link !== "fresh"} onClick={() => setAsking(choice)}>{label(choice)}</button>;
  return <section className="output-panel info-card" aria-label={t.outputTitle}>
    <h3>{t.outputTitle}</h3>
    {state.phase === "switching" ? null
      : <p><strong>{modeName(state.mode) ?? t.outputUnknown}</strong>{state.mode === "direct" && state.device ? ` · ${state.device.name}` : ""}</p>}
    {state.phase === "switching" ? <p role="status">{t.outputSwitching}</p> : null}
    {state.phase === "done" && !error ? <p role="status">{t.outputDone}</p> : null}
    {state.phase === "failed" && state.reason ? <p className="error-message" role="alert">{t.outputFailed} {t[`outputReason_${state.reason}`]}</p> : null}
    {error ? <p className="error-message" role="alert">{error === "changed" ? t.outputChanged : errorText(locale, error) || t.actionUnavailable}</p> : null}
    {state.refusal ? <p role="status">{t.outputRefused}</p> : null}
    {others.length ? <div className="output-choices">{others.map(button)}</div> : null}
    {state.mode && !state.refusal && state.phase !== "switching" ? <>
      <small>{t.outputDirect}</small>
      {direct.length ? <div className="output-choices">{direct.map(button)}</div> : state.devices.length ? null : <p>{t.outputNoDevice}</p>}
    </> : null}
    {asking ? <RemoteDialog title={asking.warning === "bypass" ? t.bypassConfirmTitle : asking.warning ? t.directVolumeChoiceTitle : label(asking)}
      onClose={() => setAsking(null)}>
      {asking.target === "direct" || asking.target === "confirm_direct" ? <p><strong>{asking.device?.name}</strong></p> : null}
      {asking.warning === "bypass" ? <p>{t.bypassConfirmHelp.replace("{{db}}", Math.abs(state.bypassDb ?? 0).toFixed(1))}</p> : null}
      {asking.warning === "direct" || asking.warning === "direct_resume" ? <>
        <p>{asking.warning === "direct_resume" ? t.directVolumeChoiceResumeDescription : t.directVolumeChoiceDescription}</p>
        <p role="note">{t.directVolumeChoiceSafety}</p>
      </> : null}
      <button type="button" className="secondary-button" onClick={() => setAsking(null)}>{t.directVolumeChoiceCancel}</button>
      <button type="button" className="secondary-button" disabled={sending || link !== "fresh"} onClick={() => void send(asking)}>
        {asking.warning === "bypass" ? t.confirmBypass : asking.warning ? t.directVolumeChoiceContinue : t.outputUse}
      </button>
    </RemoteDialog> : null}
  </section>;
}

function AudioPanel({ client, locale, snapshot, onUnauthorized, showControls }: {
  client: RemoteApiClient;
  locale: Locale;
  snapshot: RemoteSnapshot | null;
  onUnauthorized: () => void;
  showControls: boolean;
}) {
  const t = copy[locale];
  const [info, setInfo] = useState<RemoteAudioInfo | null>(null);
  const [error, setError] = useState<RemoteErrorCode | null>(null);
  const [loading, setLoading] = useState(true);
  const [attempt, setAttempt] = useState(0);
  const [pending, setPending] = useState(false);
  const commandRef = useRef(false);
  const [outcome, setOutcome] = useState<RemoteAudioOutcome | null>(null);
  const [presetApplyIntent, setPresetApplyIntent] = useState<RemotePresetApplyIntent | null>(null);
  const [releasing, setReleasing] = useState<{ reference: AudioPresetRef } | { command: RemoteAudioMutationCommand } | null>(null);
  const presetApplyIntentRef = useRef<RemotePresetApplyIntent | null>(null);
  const updatePresetApplyIntent = (value: RemotePresetApplyIntent | null) => {
    presetApplyIntentRef.current = value;
    setPresetApplyIntent(value);
  };

  const changeAudio = async (command: RemoteAudioMutationCommand, currentControls = info?.controls): Promise<boolean> => {
    if (commandRef.current) return false;
    const controls = currentControls;
    const baselineUserPresetIds = controls?.userPresets?.map(({ id }) => id) ?? [];
    const baselineSource = controls?.runtime?.comparison?.source ?? remoteEqAppliedPreset(controls);
    const baseline = {
      presetRevision: controls?.presetRevision,
      applyRevision: controls?.applyRevision,
      compareRevision: controls?.compareRevision,
      baselineSource,
      baselineUserPresetIds,
    };
    commandRef.current = true;
    setPending(true);
    setOutcome(null);
    let failure: RemoteErrorCode | null = null;
    let accepted = false;
    try {
      await client.sendControl(command, requestId());
      accepted = true;
    } catch (reason) {
      failure = errorCode(reason);
      connectionDiagnostic("audio-command", { code: failure });
      if (failure === "unauthorized") onUnauthorized();
    } finally {
      commandRef.current = false;
      setOutcome({ command, failure, ...baseline });
      setLoading(true);
      setPending(false);
      setAttempt(value => value + 1);
    }
    return accepted;
  };

  const choosePreset = async (reference: AudioPresetRef): Promise<boolean> => {
    const controls = info?.controls;
    if (!controls || commandRef.current || pending || loading || presetApplyIntentRef.current) return false;
    const choice = remoteEqPresetChoice(info?.mode, controls, reference);
    if (choice === "blocked") return false;
    if (choice === "done") return true;
    if (choice === "apply") return changeAudio({ action: "audio_apply_preset", revision: controls.applyRevision! }, controls);
    if (choice === "select_and_apply") {
      const intent: RemotePresetApplyIntent = {
        reference,
        selectionRevision: controls.presetRevision,
        phase: "selecting",
      };
      updatePresetApplyIntent(intent);
      const accepted = await changeAudio({ action: "audio_preset", revision: controls.presetRevision, reference }, controls);
      if (!accepted) updatePresetApplyIntent(null);
      return accepted;
    }
    return changeAudio({ action: "audio_preset", revision: controls.presetRevision, reference }, controls);
  };

  // A headphone leaves use only after the person agrees; the revision is read again at that moment.
  const requestPreset = async (reference: AudioPresetRef): Promise<boolean> => {
    if (info?.controls && remoteEqHeadphoneToRelease(info.controls, "audio_preset")
      && !["blocked", "done"].includes(remoteEqPresetChoice(info.mode, info.controls, reference))) {
      setReleasing({ reference });
      return false;
    }
    return choosePreset(reference);
  };
  const requestAudio = async (command: RemoteAudioMutationCommand): Promise<boolean> => {
    if (remoteEqHeadphoneToRelease(info?.controls, command.action)) {
      setReleasing({ command });
      return false;
    }
    return changeAudio(command);
  };
  const releaseHeadphone = () => {
    const agreed = releasing;
    const controls = info?.controls;
    setReleasing(null);
    if (!agreed || !controls) return;
    if ("reference" in agreed) { void choosePreset(agreed.reference); return; }
    const revision = agreed.command.action === "audio_preset" ? controls.presetRevision : controls.applyRevision;
    if (revision) void changeAudio({ ...agreed.command, revision } as RemoteAudioMutationCommand, controls);
  };
  const media = snapshot?.media;
  const hasMedia = Boolean(media) && snapshot?.state !== "stop";
  const transportEpoch = snapshot?.output_transport?.epoch;

  const pollRef = useRef<ReturnType<typeof panelPoll> | null>(null);
  useEffect(() => watchReturn(window, document, { back: () => pollRef.current?.restart() }), []);

  useEffect(() => {
    if (pending) return;
    const poll = panelPoll({
      read: (signal) => client.getAudioInfo(signal),
      onValue: (value) => {
        // A command on its way decides what is read next.
        if (commandRef.current) return 8_000;
        setLoading(false);
        setInfo(value);
        setError(null);
        const presetIntent = presetApplyIntentRef.current;
        if (presetIntent) {
          const reconciliation = reconcileRemotePresetApply(presetIntent, value.mode, value.controls);
          if (reconciliation.state === "apply" && reconciliation.command && reconciliation.intent) {
            updatePresetApplyIntent(reconciliation.intent);
            void changeAudio(reconciliation.command, value.controls).then((accepted) => {
              if (!accepted) updatePresetApplyIntent(null);
            });
          } else if (reconciliation.state === "confirmed" || reconciliation.state === "cancelled") {
            updatePresetApplyIntent(null);
          }
        }
        setOutcome(previous => {
          if (!previous) return null;
          const { command } = previous;
          const selected = value.controls?.selectedPreset;
          const confirmed = command.action === "audio_equalizer" ? value.mode === "equalizer"
            : command.action === "audio_headphone" ? !!value.controls?.headphone
            : command.action === "audio_apply_preset" ? value.controls?.presetRevision === previous.presetRevision && value.controls?.appliedSelected === true
            : command.action === "audio_preset" ? !!selected && remoteEqPresetReferenceMatches(selected, command.reference)
            : command.action === "audio_apply_draft" ? remoteEqApplyDraftConfirmed(command, value.controls)
            : command.action === "audio_compare" ? remoteEqCompareConfirmed(command, value.controls, previous.baselineSource ?? null)
            : command.action === "audio_equipment_preset" ? remoteEqEquipmentPresetConfirmed(command, value.controls)
            : command.action === "audio_preset_create" || command.action === "audio_preset_update"
              ? !!value.controls && remoteEqSaveConfirmed(command, value.controls, previous.baselineUserPresetIds)
              : false;
          const revisionsMoved = command.action === "audio_apply_preset" || command.action === "audio_apply_draft"
            ? value.controls?.applyRevision !== command.revision
            : command.action === "audio_compare" ? value.controls?.compareRevision !== command.revision
              : command.action === "audio_headphone" || command.action === "audio_equipment_preset" || command.action === "audio_preset_create" || command.action === "audio_preset_update"
                ? value.controls?.presetRevision !== previous.presetRevision
                : command.action === "audio_preset" ? value.controls?.presetRevision !== previous.presetRevision
                  : false;
          if (previous.failure === "audio_changed") return null;
          return confirmed || revisionsMoved ? null : previous;
        });
        // Refresh only within this view, with no overlapping requests.
        return 8_000;
      },
      onFailure: (reason) => {
        const code = errorCode(reason);
        if (code === "unauthorized") onUnauthorized();
        else if (code !== "cancelled") setError(code);
        setLoading(false);
        return 8_000;
      },
    });
    pollRef.current = poll;
    return () => { pollRef.current = null; poll.stop(); };
  }, [attempt, client, media, onUnauthorized, pending, snapshot?.state, transportEpoch]);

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
    [t.processing, snapshot?.state === "play" && !snapshot.playback_error
      && info?.dsp?.verified && info.dsp.inPath
      && /^(?:dsd(?:32|64|128|256|512|1024):\d+|\d+:dsd:\d+)$/.test(snapshot.audio_format || "")
      ? t.dsdConversion : null],
    [t.outputDevice, info?.outputDevice || null],
    [t.outputTransport, transport ? [
      transport.kind === "pcm" ? t.pcm : transport.kind === "native_dsd" ? t.nativeDsd : "DoP",
      transport.source_rate === transport.output_rate ? rate(transport.output_rate)
        : `${rate(transport.source_rate)} → ${rate(transport.output_rate)}`,
      `${transport.channels} ch`,
    ].join(" · ") : null],
    [t.observedOutput, details?.output ? `${details.output.format} · ${rate(details.output.rate)} · ${details.output.channels} ch` : null],
    [t.accessMode, details?.confirmedAccess === "shared" ? t.sharedAccess : details?.confirmedAccess === "exclusive" ? t.exclusiveAccess : null],
    [t.destination, details?.confirmedDestination === "system_default" ? t.systemDefault : details?.confirmedDestination === "device" ? t.outputDevice : null],
  ];
  const visible = (hasMedia ? stages : []).filter((stage): stage is [string, string] => Boolean(stage[1]));

  const controlsPanel = <section className="remote-section equalizer-remote-page">
    {info?.controls ? <RemoteEqualizerControls controls={info.controls} mode={info.mode ?? null}
      outputDevice={info.outputDevice || (info.route?.confirmedDestination === "system_default" ? t.systemDefault : t.audioUnknown)}
      locale={locale} snapshot={snapshot} pending={pending || !!presetApplyIntent} applyingPreset={!!presetApplyIntent} loading={loading} outcome={outcome}
      onCommand={requestAudio} labels={{
        headphoneChosen: t.headphoneChosen, headphoneBack: t.headphoneBack,
        activeMode: t.activeMode, equalizerActive: t.equalizerActive, directMode: t.directMode, sharedMode: t.sharedMode,
        audioUnknown: t.audioUnknown, outputDevice: t.outputDevice, systemDefault: t.systemDefault,
        enableEqualizer: t.enableEqualizer, audioPauseFirst: t.audioPauseFirst, selectedPreset: t.selectedPreset,
        applyPreset: t.applyPreset, applySavedPreset: t.applySavedPreset, createPreset: t.createPreset,
        editPreset: t.editPreset, presetApplied: t.presetApplied, noPresetApplied: t.noPresetApplied,
        appliedDiffers: t.appliedDiffers, presetName: t.presetName, newPreset: t.newPreset, copyFrom: t.copyFrom,
        flatStart: t.flatStart, draftOnly: t.draftOnly, savePreset: t.savePreset, cancelDraft: t.cancelDraft,
        presetSaving: t.presetSaving, presetAwaiting: t.presetAwaiting, presetConflict: t.presetConflict,
        presetSaveFailed: t.presetSaveFailed, presetSaved: t.presetSaved, currentDraft: t.currentDraft,
        selectedSavedPreset: t.selectedSavedPreset, equipmentProfiles: t.equipmentProfiles, preferredPreset: t.preferredPreset,
        filterType: t.filterType, peakFilter: t.peakFilter,
        lowShelfFilter: t.lowShelfFilter, highShelfFilter: t.highShelfFilter, frequency: t.frequency,
        gain: t.gain, qFactor: t.qFactor, band: t.band, bandEnabled: t.bandEnabled, preamp: t.preamp,
        bandPage: t.bandPage, previousBandPage: t.previousBandPage, nextBandPage: t.nextBandPage,
        addFilter: t.addFilter, removeFilter: t.removeFilter, editorBack: t.editorBack,
        discardDraftConfirm: t.discardDraftConfirm,
        dbUnit: t.dbUnit, hzUnit: t.hzUnit, draftProtection: t.draftProtection, protectionUnavailable: t.protectionUnavailable,
        responsePreview: t.responsePreview, audioChangeLocal: t.audioChangeLocal, audioRejected: t.audioRejected,
        audioAwaiting: t.audioAwaiting, loading: t.loading, presetNameCopy: t.presetNameCopy,
        applyDraft: t.applyDraft, draftApplied: t.draftApplied, compareReference: t.compareReference,
        compareEqualized: t.compareEqualized, finishComparison: t.finishComparison,
        comparisonInterrupted: t.comparisonInterrupted, equipmentPresetLink: t.equipmentPresetLink,
        addEquipmentPreset: t.addEquipmentPreset, removeEquipmentPreset: t.removeEquipmentPreset,
        clearPreferredPreset: t.clearPreferredPreset,
        equalizerTitle: t.equalizerTitle, equalizerInactive: t.equalizerInactive, currentlyApplied: t.currentlyApplied,
        customApplied: t.customApplied, comparisonReference: t.comparisonReference, confirmedResponse: t.confirmedResponse,
        referenceResponse: t.referenceResponse, yourPresets: t.yourPresets, factoryPresets: t.factoryPresets,
        presetSearch: t.presetSearch, groupReference: t.groupReference, groupStyles: t.groupStyles,
        groupMoods: t.groupMoods, groupTonal: t.groupTonal, groupOther: t.groupOther, associatedWith: t.associatedWith,
        preferredBadge: t.preferredBadge, advancedEditor: t.advancedEditor, backToPresets: t.backToPresets,
        presetSelectOnly: t.presetSelectOnly, presetApplyPending: t.presetApplyPending, presetBusy: t.presetBusy,
      }} onChoosePreset={requestPreset} /> : <p className="collection-message">{t.audioUnknown}</p>}
    {releasing && info?.controls?.headphone ? <RemoteDialog title={t.headphoneInUse} onClose={() => setReleasing(null)}>
      <p><strong>{remoteHeadphoneName(info.controls.headphone)}</strong></p>
      <p>{info.mode === "equalizer" ? t.headphoneRelease : t.headphoneReleaseOff}</p>
      <div className="section-actions">
        <button className="secondary-button" type="button" onClick={() => setReleasing(null)}>{t.cancel}</button>
        <button className="primary-button" type="button" disabled={pending} onClick={releaseHeadphone}>{t.headphoneUsePreset}</button>
      </div>
    </RemoteDialog> : null}
    {loading && !info ? <p className="collection-message" role="status">{t.loading}</p> : null}
    {error && !info ? <p className="collection-message error-message" role="alert">{errorText(locale, error) || t.actionUnavailable}</p> : null}
  </section>;
  const signalPathPanel = <section className="remote-section signal-path-page">
    <div className="section-actions"><button className="secondary-button" type="button" disabled={loading}
      onClick={() => setAttempt((value) => value + 1)}><RefreshCw size={17} aria-hidden="true" />{t.refreshInfo}</button></div>
    {loading && !info ? <p className="collection-message" role="status">{t.loading}</p> : null}
    {error && !info ? <p className="collection-message error-message" role="alert">{errorText(locale, error) || t.actionUnavailable}</p> : null}
    {visible.length ? <ol className="signal-stages">{visible.map(([label, value]) => (
      <li className="info-card" key={label}><small>{label}</small><strong>{value}</strong></li>
    ))}</ol> : !loading && !error ? <p className="collection-message">{t.audioUnknown}</p> : null}
  </section>;
  return showControls ? controlsPanel : <>
    <OutputPanel client={client} locale={locale} onUnauthorized={onUnauthorized} />
    {signalPathPanel}
  </>;
}

type RemoteEqLabels = {
  headphoneChosen: string; headphoneBack: string;
  activeMode: string; equalizerActive: string; directMode: string; sharedMode: string; audioUnknown: string;
  outputDevice: string; enableEqualizer: string; audioPauseFirst: string; selectedPreset: string; applyPreset: string;
  applySavedPreset: string; createPreset: string; editPreset: string; presetApplied: string; noPresetApplied: string;
  appliedDiffers: string; equipmentProfiles: string; preferredPreset: string; presetName: string; newPreset: string; copyFrom: string; flatStart: string; draftOnly: string;
  savePreset: string; cancelDraft: string; presetSaving: string; presetAwaiting: string; presetConflict: string;
  presetSaveFailed: string; presetSaved: string; currentDraft: string; selectedSavedPreset: string; filterType: string;
  peakFilter: string; lowShelfFilter: string; highShelfFilter: string; frequency: string; gain: string; qFactor: string;
  band: string; bandEnabled: string; preamp: string; dbUnit: string; hzUnit: string; draftProtection: string;
  bandPage: string; previousBandPage: string; nextBandPage: string; addFilter: string; removeFilter: string; editorBack: string; discardDraftConfirm: string;
  protectionUnavailable: string; responsePreview: string; audioChangeLocal: string; audioRejected: string;
  audioAwaiting: string; loading: string; systemDefault: string; presetNameCopy: string;
  applyDraft: string; draftApplied: string; compareReference: string; compareEqualized: string; finishComparison: string;
  comparisonInterrupted: string; equipmentPresetLink: string; addEquipmentPreset: string; removeEquipmentPreset: string;
  clearPreferredPreset: string;
  equalizerTitle: string; equalizerInactive: string; currentlyApplied: string; customApplied: string;
  comparisonReference: string; confirmedResponse: string; referenceResponse: string;
  yourPresets: string; factoryPresets: string; presetSearch: string;
  groupReference: string; groupStyles: string; groupMoods: string; groupTonal: string; groupOther: string;
  associatedWith: string; preferredBadge: string; advancedEditor: string; backToPresets: string;
  presetSelectOnly: string; presetApplyPending: string; presetBusy: string;
};

type RemoteEqDraft = {
  target: RemoteEqEditorTarget;
  name: string;
  preset: EqPreset;
};

function RemoteEqResponse({ preset, caption, className = "" }: { preset: EqPreset; caption: string; className?: string }) {
  const samples = Array.from({ length: 161 }, (_, index) => {
    const x = index / 160;
    const frequency = 20 * 1000 ** x;
    return { x: 44 + x * 536, db: responseDb(preset, frequency) };
  });
  const peak = Math.max(0, ...samples.map(({ db }) => Math.abs(db)));
  const scale = Math.max(6, Math.ceil(peak / 6) * 6);
  const top = 22;
  const bottom = 190;
  const height = bottom - top;
  const y = (db: number) => top + (scale - db) / (2 * scale) * height;
  const points = samples.map(({ x, db }) => ({ x, y: y(db) }));
  const line = points.reduce((path, point, index) => {
    if (index === 0) return `M ${point.x.toFixed(2)} ${point.y.toFixed(2)}`;
    const previous = points[index - 1];
    const middle = (previous.x + point.x) / 2;
    return `${path} Q ${previous.x.toFixed(2)} ${previous.y.toFixed(2)} ${middle.toFixed(2)} ${((previous.y + point.y) / 2).toFixed(2)}`;
  }, "") + ` T ${points.at(-1)!.x.toFixed(2)} ${points.at(-1)!.y.toFixed(2)}`;
  const zero = y(0);
  const area = `${line} L ${points.at(-1)!.x.toFixed(2)} ${zero.toFixed(2)} L ${points[0].x.toFixed(2)} ${zero.toFixed(2)} Z`;
  const frequencies = [20, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000];
  const dbTicks = [-scale, -scale / 2, 0, scale / 2, scale];
  return <figure className={`remote-eq-response ${className}`.trim()} aria-label={caption}>
    <svg viewBox="0 0 600 244" role="img" aria-label={`${caption} · ±${scale} dB`}>
      <defs><linearGradient id="remote-eq-fill" x1="0" x2="0" y1="0" y2="1">
        <stop offset="0%" stopColor="var(--gold)" stopOpacity=".25" /><stop offset="100%" stopColor="var(--gold)" stopOpacity=".015" />
      </linearGradient></defs>
      {dbTicks.map((tick) => <g key={tick}>
        <line className={tick === 0 ? "response-zero-grid" : "response-db-grid"} x1="44" x2="580" y1={y(tick)} y2={y(tick)} />
        <text className="response-axis-label" x="38" y={y(tick) + 3} textAnchor="end">{tick > 0 ? "+" : ""}{tick}</text>
      </g>)}
      {frequencies.map((frequency, index) => {
        const x = 44 + Math.log(frequency / 20) / Math.log(1000) * 536;
        const anchor = index === 0 ? "start" : index === frequencies.length - 1 ? "end" : "middle";
        const label = frequency >= 1000 ? `${frequency / 1000}k` : `${frequency}`;
        return <g key={frequency}>
          <line className="response-frequency-grid" x1={x} x2={x} y1={top} y2={bottom} />
          <text className="response-axis-label" x={x} y="218" textAnchor={anchor}>{label}</text>
        </g>;
      })}
      <text className="response-axis-unit" x="3" y="15">dB</text>
      <path className="response-area" d={area} />
      <path className="response-curve" d={line} />
    </svg>
    <figcaption>{caption}</figcaption>
  </figure>;
}

function RemoteEqualizerControls({ controls, mode, outputDevice, locale, snapshot, pending, applyingPreset, loading, outcome, onCommand, onChoosePreset, labels: t }: {
  controls: RemoteAudioControls;
  mode: RemoteAudioMode | null;
  outputDevice: string;
  locale: Locale;
  snapshot: RemoteSnapshot | null;
  pending: boolean;
  applyingPreset: boolean;
  loading: boolean;
  outcome: RemoteAudioOutcome | null;
  onCommand: (command: RemoteAudioMutationCommand) => Promise<boolean>;
  onChoosePreset: (reference: AudioPresetRef) => Promise<boolean>;
  labels: RemoteEqLabels;
}) {
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [presetSearch, setPresetSearch] = useState("");
  const [editing, setEditing] = useState<RemoteEqDraft | null>(null);
  const [editorOpen, setEditorOpen] = useState(false);
  const [selectedBand, setSelectedBand] = useState<string | null>(null);
  const [bandPage, setBandPage] = useState(0);
  const [invalidFields, setInvalidFields] = useState<Set<string>>(() => new Set());
  const [saveCommand, setSaveCommand] = useState<RemoteEqSaveCommand | null>(null);
  const [saveAcknowledged, setSaveAcknowledged] = useState(false);
  const [saveConflict, setSaveConflict] = useState(false);
  const [locallySaved, setLocallySaved] = useState(false);
  const [saveBaselineUserPresetIds, setSaveBaselineUserPresetIds] = useState<string[]>([]);
  const [equipmentPresetChoices, setEquipmentPresetChoices] = useState<Record<string, string>>({});

  const builtIns = controls.builtIns ?? [];
  const userPresets = controls.userPresets ?? [];
  const presetChoices = [...builtIns.map((preset) => ({ kind: "built_in" as const, id: preset.id })),
    ...userPresets.map((preset) => ({ kind: "user" as const, id: preset.id }))];
  const canEditPresets = controls.builtIns !== undefined && controls.userPresets !== undefined;
  const savedPreset = controls.selectedPreset.kind === "built_in"
    ? builtIns.find((preset) => preset.id === controls.selectedPreset.id) ?? null
    : userPresets.find((preset) => preset.id === controls.selectedPreset.id) ?? null;
  const presetName = (reference: AudioPresetRef) => (reference.kind === "built_in" ? builtIns : userPresets)
    .find((preset) => preset.id === reference.id)?.name
    ?? controls.presets.find(({ reference: item }) => item.kind === reference.kind && item.id === reference.id)?.name;
  const appliedPreset = remoteEqAppliedPreset(controls);
  const draft = editing?.preset ?? null;
  const selectedBandValue = draft?.bands.find((band) => band.id === selectedBand) ?? draft?.bands[0] ?? null;
  const bandPageView = draft ? remoteEqBandPage(draft.bands, bandPage, 5) : { page: 0, pageCount: 1, start: 0, items: [] as readonly EqPreset["bands"][number][] };
  const budget = draft ? remoteEqDraftProtection(draft) : null;
  const draftValid = draft !== null && validDraft(draft) && budget !== null && invalidFields.size === 0;
  const dirty = editing?.target.kind === "update" && savedPreset?.id === editing.target.id
    ? !sameSettings(savedPreset, editing.preset) || savedPreset.name !== editing.name
    : editing !== null;
  const outcomeLocked = !!outcome && (!outcome.failure || ["unavailable", "cancelled"].includes(outcome.failure));
  const applyBlocked = pending || loading || !!editing || outcomeLocked || !controls.applyRevision;
  const comparison = controls.runtime?.comparison ?? null;
  const canCompare = mode === "equalizer" && controls.runtime?.verified === true
    && controls.runtime.inPath === true && !!controls.compareRevision && !comparison?.interrupted;
  const equalizerConfirmed = mode === "equalizer" && controls.runtime?.verified === true && controls.runtime.inPath === true;
  const equalizerInactive = mode !== "equalizer" || controls.runtime?.verified === true && controls.runtime.inPath === false;
  const comparisonReference = equalizerConfirmed && !comparison?.interrupted && comparison?.side === "reference" ? comparison : null;
  const comparisonEqualized = equalizerConfirmed && !comparison?.interrupted && comparison?.side === "equalized" ? comparison : null;
  const confirmedApplied = equalizerConfirmed && !comparisonReference ? remoteEqAppliedPreset(controls) : null;
  const confirmedCurve = comparisonReference
    ? { ...cloneRemoteEqPreset(comparisonReference.source), preamp_db: comparisonReference.effective_gain_db,
      bands: comparisonReference.source.bands.map((band) => ({ ...band, enabled: false })) }
    : comparisonEqualized
      ? { ...cloneRemoteEqPreset(comparisonEqualized.source), preamp_db: comparisonEqualized.effective_gain_db }
      : confirmedApplied ? { ...cloneRemoteEqPreset(confirmedApplied), preamp_db: controls.runtime?.protection?.effective_preamp_db ?? confirmedApplied.preamp_db } : null;
  const appliedReference = remoteEqAppliedPresetReference(controls, confirmedApplied);
  const appliedName = comparisonReference ? t.comparisonReference
    : confirmedApplied ? remoteEqSoundingHeadphone(controls, confirmedApplied) ?? (appliedReference ? presetName(appliedReference) ?? t.customApplied : t.customApplied)
      : t.noPresetApplied;
  const confirmedPreamp = comparisonReference || comparisonEqualized
    ? comparison?.effective_gain_db
    : controls.runtime?.protection?.effective_preamp_db ?? confirmedApplied?.preamp_db;
  const normalizedSearch = presetSearch.trim().toLocaleLowerCase(locale === "pt-BR" ? "pt-BR" : "en");
  const presetMatchesSearch = (name: string, equipmentNames: string[]) => !normalizedSearch
    || `${name} ${equipmentNames.join(" ")}`.toLocaleLowerCase(locale === "pt-BR" ? "pt-BR" : "en").includes(normalizedSearch);
  const profileAssociations = (reference: AudioPresetRef) => (controls.equipmentProfiles ?? []).flatMap((profile) => {
    const linked = profile.presets.some((item) => remoteEqPresetReferenceMatches(item, reference));
    const preferred = profile.preferred_preset !== null && remoteEqPresetReferenceMatches(profile.preferred_preset, reference);
    return linked ? [{ id: profile.id, name: profile.name, preferred }] : [];
  });
  const presetRow = (reference: AudioPresetRef, name: string, preset?: EqPreset) => {
    const associations = profileAssociations(reference);
    const applied = !!confirmedApplied && !!preset && !!appliedReference
      && remoteEqPresetReferenceMatches(appliedReference, reference) && sameSettings(confirmedApplied, preset);
    // The headphone in use has priority over the selected preset.
    const selected = !controls.headphone && remoteEqPresetReferenceMatches(controls.selectedPreset, reference);
    const disabled = pending || loading || !!editing || outcomeLocked || !canChoosePreset;
    return <button key={`${reference.kind}:${reference.id}`} type="button"
      className={`remote-preset-row${applied ? " is-applied" : ""}${selected && !applied ? " is-selected" : ""}`}
      aria-pressed={applied} disabled={disabled} onClick={() => void onChoosePreset(reference)}>
      <span className="remote-preset-row-copy"><strong>{name}</strong>
        {associations.length ? <small className="remote-preset-associations">{associations.map(({ id, name: equipment }) => <span key={id}>{t.associatedWith.replace("{equipment}", equipment)}</span>)}</small> : null}
      </span>
      <span className="remote-preset-row-meta">
        {associations.some(({ preferred }) => preferred) ? <small className="remote-preset-preferred">{t.preferredBadge}</small> : null}
        {applied ? <Check size={18} aria-label={t.presetApplied} /> : selected ? <small className="remote-preset-selected">{t.selectedSavedPreset}</small> : <ChevronRight size={18} aria-hidden="true" />}
      </span>
    </button>;
  };
  const canChoosePreset = !pending && !loading && !outcomeLocked
    && !(mode === "equalizer" && !equalizerConfirmed) && !comparison;
  const builtInGroups = remoteBuiltInPresetGroups(builtIns);
  const userPresetItems = userPresets.map((preset) => ({ preset, reference: { kind: "user" as const, id: preset.id } }))
    .filter(({ preset, reference }) => presetMatchesSearch(preset.name, profileAssociations(reference).map(({ name }) => name)));
  const filteredBuiltInGroups = builtInGroups.map((group) => ({
    ...group,
    presets: group.presets.filter((preset) => presetMatchesSearch(preset.name,
      profileAssociations({ kind: "built_in", id: preset.id }).map(({ name }) => name))),
  })).filter((group) => group.presets.length > 0);
  const groupTitle = (id: typeof builtInGroups[number]["id"]) => id === "reference" ? t.groupReference
    : id === "styles" ? t.groupStyles : id === "moods" ? t.groupMoods : id === "tonal" ? t.groupTonal : t.groupOther;
  const sendEquipmentPresetEdit = (id: string, edit: RemoteEqEquipmentPresetCommand["edit"], reference: AudioPresetRef | null) => {
    const command = buildRemoteEqEquipmentPresetCommand(controls.presetRevision, id, edit, reference);
    if (command) void onCommand(command);
  };

  useEffect(() => {
    if (!saveAcknowledged || !saveCommand) return;
    if (remoteEqSaveConfirmed(saveCommand, controls, saveBaselineUserPresetIds)) {
      setEditing(null);
      setEditorOpen(false);
      setSaveCommand(null);
      setSaveAcknowledged(false);
      setInvalidFields(new Set());
      setSaveBaselineUserPresetIds([]);
      setLocallySaved(true);
      setSaveConflict(false);
      return;
    }
    if (controls.presetRevision !== saveCommand.revision) {
      setSaveCommand(null);
      setSaveAcknowledged(false);
      setSaveConflict(true);
    }
  }, [controls, saveAcknowledged, saveBaselineUserPresetIds, saveCommand]);

  useEffect(() => {
    if (!saveCommand || !saveAcknowledged || !outcome || outcome.command !== saveCommand || !outcome.failure) return;
    const disposition = remoteEqSaveFailureDisposition(outcome.failure);
    if (disposition === "conflict") {
      setSaveCommand(null);
      setSaveAcknowledged(false);
      setSaveConflict(true);
    } else if (disposition === "rejected") {
      setSaveCommand(null);
      setSaveAcknowledged(false);
    }
    // Transport and availability failures are uncertain: keep this draft locked
    // until the normal catalog refresh confirms or conflicts with the write.
  }, [outcome, saveAcknowledged, saveCommand]);

  const beginCreate = () => {
    const sourceRef = controls.selectedPreset;
    const source = savedPreset ?? builtIns[0] ?? null;
    const preset = source ? cloneRemoteEqPreset(source) : flatPreset();
    const baseName = source?.name ?? t.newPreset;
    const name = `${baseName.slice(0, Math.max(0, 80 - Array.from(t.presetNameCopy).length))}${t.presetNameCopy}`;
    preset.name = name;
    setEditing({ target: { kind: "create", source: source ? sourceRef : null }, name, preset });
    setEditorOpen(true);
    setBandPage(0);
    setSelectedBand(preset.bands[0]?.id ?? null);
    setInvalidFields(new Set());
    setSaveConflict(false);
    setLocallySaved(false);
  };

  const beginUpdate = () => {
    if (controls.selectedPreset.kind !== "user" || !savedPreset) return;
    const preset = cloneRemoteEqPreset(savedPreset);
    setEditing({ target: { kind: "update", id: savedPreset.id }, name: savedPreset.name, preset });
    setEditorOpen(true);
    setBandPage(0);
    setSelectedBand(preset.bands[0]?.id ?? null);
    setInvalidFields(new Set());
    setSaveConflict(false);
    setLocallySaved(false);
  };

  const selectSource = (value: string) => {
    const sourceRef = value ? JSON.parse(value) as AudioPresetRef : null;
    const source = sourceRef ? [...builtIns, ...userPresets].find((preset) => {
      const kind = builtIns.some((item) => item.id === preset.id) ? "built_in" : "user";
      return kind === sourceRef.kind && preset.id === sourceRef.id;
    }) ?? null : null;
    const preset = source ? cloneRemoteEqPreset(source) : flatPreset();
    const name = source ? `${source.name.slice(0, Math.max(0, 80 - Array.from(t.presetNameCopy).length))}${t.presetNameCopy}` : t.newPreset;
    preset.name = name;
    setEditing((current) => current?.target.kind === "create" ? { target: { kind: "create", source: sourceRef }, name, preset } : current);
    setBandPage(0);
    setSelectedBand(preset.bands[0]?.id ?? null);
    setInvalidFields(new Set());
  };

  const updateDraft = (transform: (current: EqPreset) => EqPreset) => {
    setEditing((current) => current ? { ...current, preset: transform(current.preset) } : current);
    setSaveConflict(false);
    setLocallySaved(false);
  };

  const updateFieldValidity = (key: string, invalid: boolean) => {
    setInvalidFields((current) => {
      const next = new Set(current);
      if (invalid) next.add(key); else next.delete(key);
      return next;
    });
  };

  const submitDraft = async () => {
    if (!editing || !draftValid || pending || loading) return;
    const command = buildRemoteEqSaveCommand(controls.presetRevision, editing.target, editing.name, editing.preset);
    if (!command) return;
    setSaveConflict(false);
    setLocallySaved(false);
    setSaveBaselineUserPresetIds(userPresets.map(({ id }) => id));
    setSaveCommand(command);
    await onCommand(command);
    // A failed transport response can arrive after the backend persisted the
    // draft. Keep the intent pending and let the existing audio snapshot reconcile.
    setSaveAcknowledged(true);
  };

  const outcomeForSave = outcome && (outcome.command.action === "audio_preset_create" || outcome.command.action === "audio_preset_update");
  const outcomeForControl = outcome && !outcomeForSave && outcome.failure && !["audio_changed", "unauthorized", "cancelled"].includes(outcome.failure);
  const modeName = mode === "equalizer" ? t.equalizerActive : mode === "direct" ? t.directMode : mode === "shared" ? t.sharedMode : t.audioUnknown;

  const leaveEditor = () => {
    if (!editing || saveAcknowledged) return;
    if (dirty && !window.confirm(t.discardDraftConfirm)) return;
    setEditing(null);
    setEditorOpen(false);
    setInvalidFields(new Set());
    setSaveConflict(false);
  };
  const addFilter = () => {
    if (!draft || !selectedBandValue || pending || saveAcknowledged) return;
    const index = draft.bands.findIndex((band) => !band.enabled);
    if (index < 0) return;
    const band = draft.bands[index];
    updateDraft((preset) => ({ ...preset, bands: preset.bands.map((item) => item.id === band.id ? { ...item, enabled: true } : item) }));
    setSelectedBand(band.id);
    setBandPage(Math.floor(index / 5));
  };
  const removeFilter = () => {
    if (!draft || !selectedBandValue?.enabled || pending || saveAcknowledged) return;
    updateDraft((preset) => ({ ...preset, bands: preset.bands.map((band) => band.id === selectedBandValue.id ? { ...band, enabled: false } : band) }));
  };

  if (editorOpen && editing) return <div className="remote-eq-mobile-editor">
    <header className="remote-eq-mobile-editor-header">
      <button type="button" className="remote-eq-editor-back" onClick={leaveEditor} disabled={saveAcknowledged} aria-label={t.editorBack}>
        <ChevronLeft size={20} aria-hidden="true" /><span>{t.editorBack}</span>
      </button>
      <div className="remote-eq-editor-title"><small>{t.currentDraft}</small><strong>{editing.name || t.newPreset}</strong></div>
      <button type="button" className="remote-eq-save-header" disabled={!draftValid || !dirty || pending || loading || saveAcknowledged}
        onClick={() => void submitDraft()}>{saveAcknowledged ? t.presetSaving : t.savePreset}</button>
    </header>
    <label className="remote-eq-field remote-eq-editor-name"><span>{t.presetName}</span>
      <input type="text" maxLength={80} value={editing.name} disabled={saveAcknowledged || pending}
        onChange={(event) => {
          const name = event.currentTarget.value;
          setEditing((current) => current ? { ...current, name, preset: { ...current.preset, name } } : current);
          setLocallySaved(false);
        }} /></label>
    {editing.target.kind === "create" ? <label className="remote-eq-field remote-eq-editor-copy"><span>{t.copyFrom}</span>
      <select value={editing.target.source ? JSON.stringify(editing.target.source) : "flat"} disabled={pending || saveAcknowledged}
        onChange={(event) => selectSource(event.currentTarget.value)}>
        <option value="flat">{t.flatStart}</option>
        {controls.presets.map((preset) => <option key={JSON.stringify(preset.reference)} value={JSON.stringify(preset.reference)}>{preset.name}</option>)}
      </select></label> : null}
    <div className="remote-eq-editor-confirmed-state"><span className={equalizerConfirmed ? "active" : "inactive"}><i aria-hidden="true" />{equalizerConfirmed ? t.equalizerActive : equalizerInactive ? t.equalizerInactive : t.audioUnknown}</span>
      <small>{t.presetApplied}: {equalizerConfirmed ? appliedName : t.noPresetApplied}</small></div>
    <RemoteEqResponse preset={budget ? { ...editing.preset, preamp_db: budget.effective_preamp_db } : editing.preset}
      caption={t.responsePreview} className="remote-eq-editor-graph" />
    <section className="remote-eq-preamp-control" aria-label={t.preamp}>
      <div><span>{t.preamp}</span><strong>{editing.preset.preamp_db.toLocaleString(locale, { minimumFractionDigits: 1, maximumFractionDigits: 1 })} {t.dbUnit}</strong></div>
      <input type="range" min="-24" max="12" step="0.1" value={editing.preset.preamp_db} aria-label={t.preamp}
        disabled={pending || saveAcknowledged}
        onChange={(event) => { const value = Number(event.currentTarget.value); updateDraft((preset) => ({ ...preset, preamp_db: value })); updateFieldValidity("preamp", false); }} />
      <EqNumberInput locale={locale} digits={2} aria-label={t.preamp} min={-24} max={12} step={0.1} value={editing.preset.preamp_db} disabled={pending || saveAcknowledged} className="remote-eq-preamp-number"
        onValidityChange={(invalid) => updateFieldValidity("preamp", invalid)} onValueChange={(value) => updateDraft((preset) => ({ ...preset, preamp_db: value }))} />
    </section>
    <section className="remote-eq-band-console" aria-label={t.band}>
      <div className="remote-eq-band-toolbar">
        <span>{t.bandPage.replace("{start}", String(bandPageView.start + 1)).replace("{end}", String(bandPageView.start + bandPageView.items.length)).replace("{total}", String(editing.preset.bands.length))}</span>
        <div>
          <button type="button" className="remote-eq-filter-action" disabled={!editing.preset.bands.some((band) => !band.enabled) || pending || saveAcknowledged} onClick={addFilter}>{t.addFilter}</button>
          <button type="button" className="remote-eq-filter-action" disabled={!selectedBandValue?.enabled || pending || saveAcknowledged} onClick={removeFilter}>{t.removeFilter}</button>
        </div>
      </div>
      <div className="remote-eq-slider-row" role="group" aria-label={t.band}>
        {bandPageView.items.map((band, offset) => {
          const index = bandPageView.start + offset;
          return <label className={`remote-eq-band-slider${selectedBandValue?.id === band.id ? " selected" : ""}${band.enabled ? " enabled" : " disabled"}`} key={band.id}>
            <span className="remote-eq-slider-gain">{band.gain_db > 0 ? "+" : ""}{band.gain_db.toLocaleString(locale, { maximumFractionDigits: 1 })}</span>
            <input type="range" min="-15" max="15" step="0.1" value={band.gain_db} aria-label={`${t.band} ${index + 1}, ${band.frequency_hz} ${t.hzUnit}, ${t.gain}`}
              aria-valuetext={`${band.gain_db.toFixed(1)} ${t.dbUnit}`} disabled={pending || saveAcknowledged}
              onFocus={() => setSelectedBand(band.id)} onPointerDown={() => setSelectedBand(band.id)}
              onChange={(event) => { const value = Number(event.currentTarget.value); setSelectedBand(band.id); updateDraft((preset) => ({ ...preset, bands: preset.bands.map((item) => item.id === band.id ? { ...item, gain_db: value } : item) })); updateFieldValidity(`${band.id}:gain_db`, false); }} />
            <span className="remote-eq-slider-frequency">{band.frequency_hz >= 1000 ? `${(band.frequency_hz / 1000).toLocaleString(locale, { maximumFractionDigits: 1 })}k` : band.frequency_hz}</span>
            <small>{index + 1}</small>
          </label>;
        })}
      </div>
      {bandPageView.pageCount > 1 ? <nav className="remote-eq-band-paging" aria-label={t.band}>
        <button type="button" disabled={bandPageView.page <= 0} aria-label={t.previousBandPage} onClick={() => setBandPage(bandPageView.page - 1)}><ChevronLeft size={19} aria-hidden="true" />{t.previousBandPage}</button>
        <span>{bandPageView.page + 1} / {bandPageView.pageCount}</span>
        <button type="button" disabled={bandPageView.page >= bandPageView.pageCount - 1} aria-label={t.nextBandPage} onClick={() => setBandPage(bandPageView.page + 1)}>{t.nextBandPage}<ChevronRight size={19} aria-hidden="true" /></button>
      </nav> : null}
    </section>
    {selectedBandValue ? <section className="remote-eq-band-editor remote-eq-selected-band">
      <div className="remote-eq-band-heading"><strong>{t.band} {editing.preset.bands.findIndex((band) => band.id === selectedBandValue.id) + 1} · {selectedBandValue.frequency_hz.toLocaleString(locale)} {t.hzUnit}</strong>
        <label><input type="checkbox" checked={selectedBandValue.enabled} disabled={pending || saveAcknowledged}
          onChange={(event) => updateDraft((preset) => ({ ...preset, bands: preset.bands.map((band) => band.id === selectedBandValue.id ? { ...band, enabled: event.currentTarget.checked } : band) }))} />{t.bandEnabled}</label>
      </div>
      <label className="remote-eq-field"><span>{t.filterType}</span><select value={selectedBandValue.filter_type} disabled={pending || saveAcknowledged}
        onChange={(event) => updateDraft((preset) => ({ ...preset, bands: preset.bands.map((band) => band.id === selectedBandValue.id ? { ...band, filter_type: event.currentTarget.value as EqFilterType } : band) }))}>
        <option value="peak">{t.peakFilter}</option><option value="low_shelf">{t.lowShelfFilter}</option><option value="high_shelf">{t.highShelfFilter}</option>
      </select></label>
      <div className="remote-eq-number-grid">
        {(["frequency_hz", "gain_db", "q"] as const).map((key) => {
          const config = key === "frequency_hz" ? { label: t.frequency, min: 20, max: 20_000, step: 1, digits: 0, unit: t.hzUnit }
            : key === "gain_db" ? { label: t.gain, min: -15, max: 15, step: 0.1, digits: 2, unit: t.dbUnit }
              : { label: t.qFactor, min: 0.1, max: 30, step: 0.1, digits: 2, unit: "" };
          const validityKey = `${selectedBandValue.id}:${key}`;
          return <label className="remote-eq-field" key={key}><span>{config.label}</span><div className="remote-eq-number">
            <EqNumberInput locale={locale} digits={config.digits} aria-label={config.label} min={config.min} max={config.max} step={config.step} disabled={pending || saveAcknowledged} className="remote-eq-number-input"
              value={selectedBandValue[key]} onValidityChange={(invalid) => updateFieldValidity(validityKey, invalid)}
              onValueChange={(value) => { updateDraft((preset) => ({ ...preset, bands: preset.bands.map((band) => band.id === selectedBandValue.id ? { ...band, [key]: value } : band) })); updateFieldValidity(validityKey, false); }} />
            {config.unit ? <small>{config.unit}</small> : null}</div></label>;
        })}
      </div>
    </section> : null}
    {budget ? <p className="remote-eq-protection" role="status">{t.draftProtection.replace("{requested}", budget.requested_preamp_db.toFixed(2)).replace("{effective}", budget.effective_preamp_db.toFixed(2)).replace("{attenuation}", budget.attenuation_db.toFixed(2))}</p>
      : <p className="remote-eq-protection invalid" role="alert">{t.protectionUnavailable}</p>}
    {mode === "equalizer" && controls.applyRevision ? <button type="button" className="primary-button remote-eq-mobile-apply"
      disabled={!draftValid || pending || loading || outcomeLocked || saveAcknowledged}
      onClick={() => { const command = buildRemoteEqApplyDraftCommand(controls.applyRevision!, editing.preset); if (command) void onCommand(command); }}>{t.applyDraft}</button> : null}
    {mode !== "equalizer" ? <p className="remote-eq-note">{t.audioChangeLocal}</p> : null}
    {saveAcknowledged ? <p className="remote-eq-status" role="status">{t.presetAwaiting}</p> : null}
    {saveConflict ? <p className="remote-eq-status remote-eq-error" role="status">{t.presetConflict}</p> : null}
    {outcomeForSave && outcome?.failure && remoteEqSaveFailureDisposition(outcome.failure) !== "uncertain"
      ? <p className="remote-eq-status remote-eq-error" role="alert">{outcome.failure === "audio_changed" ? t.presetConflict : t.presetSaveFailed}</p> : null}
  </div>;

  if (!advancedOpen) return <div className="remote-eq-preset-page">
    <header className="remote-eq-preset-heading">
      <div><h1>{appliedName}</h1></div>
      <span className={`remote-eq-active-indicator${equalizerConfirmed ? " active" : ""}`}>
        <i aria-hidden="true" />{equalizerConfirmed ? t.equalizerActive : equalizerInactive ? t.equalizerInactive : t.audioUnknown}
      </span>
    </header>
    {confirmedCurve ? <RemoteEqResponse preset={confirmedCurve}
      caption={comparisonReference ? t.referenceResponse : t.confirmedResponse} className="remote-eq-confirmed-response" />
      : <div className="remote-eq-no-response"><Equal size={24} aria-hidden="true" /><span>{equalizerInactive ? t.equalizerInactive : t.audioUnknown}</span></div>}
    {confirmedPreamp !== undefined && confirmedPreamp !== null ? <p className="remote-eq-preamp-summary">{t.preamp} <strong>{confirmedPreamp.toLocaleString(locale, { maximumFractionDigits: 2 })} {t.dbUnit}</strong></p> : null}
    {equalizerInactive ? <p className="remote-eq-page-note">{t.presetSelectOnly}</p> : null}
    {controls.headphone && equalizerInactive ? <p className="remote-eq-page-note" role="status">{t.headphoneChosen} <strong>{remoteHeadphoneName(controls.headphone)}</strong></p> : null}
    {controls.lastHeadphone && !controls.headphone && !comparison ? <button type="button" className="secondary-button"
      disabled={pending || loading || outcomeLocked}
      onClick={() => void onCommand({ action: "audio_headphone", revision: controls.presetRevision })}>{t.headphoneBack} {remoteHeadphoneName(controls.lastHeadphone)}</button> : null}
    {applyingPreset ? <p className="remote-eq-page-note" role="status">{t.presetApplyPending}</p> : null}
    {mode === "equalizer" && !equalizerConfirmed && !applyingPreset ? <p className="remote-eq-page-note" role="status">{t.loading}</p> : null}
    {comparison ? <p className="remote-eq-page-note" role="status">{comparison.interrupted ? t.comparisonInterrupted : t.presetBusy}</p> : null}
    {controls.presets.length > 12 ? <label className="remote-eq-search"><Search size={17} aria-hidden="true" />
      <input type="search" value={presetSearch} placeholder={t.presetSearch} aria-label={t.presetSearch}
        onChange={(event) => setPresetSearch(event.currentTarget.value)} />
    </label> : null}
    {userPresetItems.length ? <section className="remote-eq-preset-section">
      <h2>{t.yourPresets}</h2>
      <div className="remote-preset-list">{userPresetItems.map(({ preset, reference }) => presetRow(reference, preset.name, preset))}</div>
    </section> : null}
    {filteredBuiltInGroups.length ? <section className="remote-eq-preset-section">
      <h2>{t.factoryPresets}</h2>
      {filteredBuiltInGroups.map((group) => <section className="remote-eq-preset-group" key={group.id}>
        <h3>{groupTitle(group.id)}</h3>
        <div className="remote-preset-list">{group.presets.map((preset) => presetRow({ kind: "built_in", id: preset.id }, preset.name, preset))}</div>
      </section>)}
    </section> : null}
    {!userPresetItems.length && !filteredBuiltInGroups.length ? <p className="collection-message">{t.audioUnknown}</p> : null}
    <button type="button" className="remote-eq-advanced-link" onClick={() => setAdvancedOpen(true)}>
      <Settings2 size={17} aria-hidden="true" />{t.advancedEditor}<ChevronRight size={17} aria-hidden="true" />
    </button>
  </div>;

  return <>
    <div className="remote-eq-advanced-nav"><button type="button" className="text-action" onClick={() => setAdvancedOpen(false)}>
      <ChevronLeft size={17} aria-hidden="true" />{t.backToPresets}
    </button></div>
    <section className="equalizer-control-card">
      <div className="equalizer-status-row"><span className="equalizer-symbol"><Equal size={22} aria-hidden="true" /></span><span><small>{t.activeMode}</small><strong>{modeName}</strong></span>
        {mode === "equalizer" ? <Check size={19} className="equalizer-confirmed" aria-hidden="true" /> : null}</div>
      <p>{t.outputDevice}: {outputDevice}</p>
      <div className="remote-eq-state-grid">
        <div><small>{t.selectedSavedPreset}</small><strong>{savedPreset?.name ?? t.audioUnknown}</strong></div>
        <div><small>{t.presetApplied}</small><strong>{appliedPreset?.name ?? t.noPresetApplied}</strong></div>
      </div>
      {controls.equipmentProfiles?.length ? <section className="remote-eq-profiles" aria-label={t.equipmentProfiles}>
        <h3>{t.equipmentProfiles}</h3>
        <ul>{controls.equipmentProfiles.map((profile) => {
          const names = profile.presets.map((reference) => ({ reference, name: presetName(reference) })).filter((item): item is { reference: AudioPresetRef; name: string } => !!item.name);
          const currentChoice = equipmentPresetChoices[profile.id] ?? JSON.stringify(presetChoices[0] ?? "");
          const alreadyLinked = (reference: AudioPresetRef) => profile.presets.some((item) => remoteEqPresetReferenceMatches(item, reference));
          return <li key={profile.id} className="remote-eq-profile">
            <strong>{profile.name}</strong>
            {names.length ? <div className="remote-eq-profile-links">{names.map(({ reference, name }) => <span key={`${reference.kind}:${reference.id}`}>
              {name}<button type="button" className="text-icon-button" aria-label={`${t.removeEquipmentPreset}: ${name}`}
                title={t.removeEquipmentPreset} disabled={pending || loading || outcomeLocked}
                onClick={() => sendEquipmentPresetEdit(profile.id, "remove", reference)}><X size={14} aria-hidden="true" /></button>
            </span>)}</div> : null}
            <label className="remote-eq-select"><span>{t.equipmentPresetLink}</span>
              <select value={currentChoice} disabled={!presetChoices.length || pending || loading || outcomeLocked}
                onChange={(event) => setEquipmentPresetChoices((current) => ({ ...current, [profile.id]: event.currentTarget.value }))}>
                {presetChoices.map((reference) => <option key={`${reference.kind}:${reference.id}`} value={JSON.stringify(reference)}>
                  {presetName(reference) ?? reference.id}
                </option>)}
              </select>
            </label>
            <button type="button" className="secondary-button" disabled={!presetChoices.length || pending || loading || outcomeLocked
              || (() => { try { return alreadyLinked(JSON.parse(currentChoice) as AudioPresetRef); } catch { return true; } })()}
              onClick={() => { try { sendEquipmentPresetEdit(profile.id, "add", JSON.parse(currentChoice) as AudioPresetRef); } catch { /* invalid local choice is ignored */ } }}>
              {t.addEquipmentPreset}
            </button>
            <label className="remote-eq-select"><span>{t.preferredPreset}</span>
              <select value={profile.preferred_preset ? JSON.stringify(profile.preferred_preset) : "none"}
                disabled={pending || loading || outcomeLocked}
                onChange={(event) => {
                  const reference = event.currentTarget.value === "none" ? null : JSON.parse(event.currentTarget.value) as AudioPresetRef;
                  sendEquipmentPresetEdit(profile.id, "prefer", reference);
                }}>
                <option value="none">{t.clearPreferredPreset}</option>
                {profile.presets.map((reference) => <option key={`${reference.kind}:${reference.id}`} value={JSON.stringify(reference)}>{presetName(reference) ?? reference.id}</option>)}
              </select>
            </label>
          </li>;
        })}</ul>
      </section> : null}
      {appliedPreset && savedPreset && !sameSettings(appliedPreset, savedPreset) ? <p className="remote-eq-note">{t.appliedDiffers}</p> : null}
      {controls.modeRevision ? <button type="button" className="secondary-button"
        disabled={pending || loading || !!editing || outcomeLocked || snapshot?.state === "play"}
        onClick={() => void onCommand({ action: "audio_equalizer", revision: controls.modeRevision! })}>{t.enableEqualizer}</button> : null}
      {controls.modeRevision && snapshot?.state === "play" ? <p className="remote-eq-note">{t.audioPauseFirst}</p> : null}
      {mode !== "equalizer" ? <p className="equalizer-local-note">{t.audioChangeLocal}</p> : null}
      {comparison?.interrupted ? <p className="remote-eq-note" role="status">{t.comparisonInterrupted}</p> : null}
      {canCompare && comparison ? <div className="remote-eq-comparison-actions">
        <button type="button" className="secondary-button" disabled={pending || loading || !!editing || outcomeLocked}
          onClick={() => { const command = buildRemoteEqCompareCommand(controls.compareRevision!, comparison.side === "reference" ? "equalized" : "reference", comparison.token); if (command) void onCommand(command); }}>
          {comparison.side === "reference" ? t.compareEqualized : t.compareReference}
        </button>
        <button type="button" className="secondary-button" disabled={pending || loading || !!editing || outcomeLocked}
          onClick={() => { const command = buildRemoteEqCompareCommand(controls.compareRevision!, "finish", comparison.token); if (command) void onCommand(command); }}>
          {t.finishComparison}
        </button>
      </div> : canCompare && !comparison ? <button type="button" className="secondary-button" disabled={pending || loading || !!editing || outcomeLocked}
        onClick={() => { const command = buildRemoteEqCompareCommand(controls.compareRevision!, "reference", null); if (command) void onCommand(command); }}>
        {t.compareReference}
      </button> : null}
      <label className="remote-eq-select"><span>{t.selectedPreset}</span>
        <select value={JSON.stringify(controls.selectedPreset)} disabled={pending || loading || !!editing || outcomeLocked}
          onChange={(event) => {
            const selected = controls.presets.find((preset) => JSON.stringify(preset.reference) === event.target.value);
            if (selected) void onCommand({ action: "audio_preset", revision: controls.presetRevision, reference: selected.reference });
          }}>
          {controls.presets.map((preset) => <option key={JSON.stringify(preset.reference)} value={JSON.stringify(preset.reference)}>{preset.name}</option>)}
        </select>
      </label>
      <div className="remote-eq-actions">
        {canEditPresets && !editing ? <>
          <button type="button" className="secondary-button" disabled={pending || loading || outcomeLocked} onClick={beginCreate}>{t.createPreset}</button>
          {controls.selectedPreset.kind === "user" ? <button type="button" className="secondary-button" disabled={pending || loading || outcomeLocked || !savedPreset} onClick={beginUpdate}>{t.editPreset}</button> : null}
        </> : null}
        {controls.applyRevision && (!controls.appliedSelected || comparison?.interrupted) && !editing ? <button type="button" className="primary-button"
          disabled={applyBlocked}
          onClick={() => void onCommand({ action: "audio_apply_preset", revision: controls.applyRevision! })}>{t.applySavedPreset}</button> : null}
      </div>
      {pending ? <p role="status" className="remote-eq-status">{t.loading}</p> : null}
      {outcomeForControl ? <p role="status" className="remote-eq-status">{
        outcome?.failure === "desktop_required" ? t.audioChangeLocal
          : outcome?.failure === "audio_playing" ? t.audioPauseFirst
          : ["audio_rejected", "invalid", "busy"].includes(outcome?.failure ?? "") ? t.audioRejected : t.audioAwaiting
      }</p> : null}
      {locallySaved ? <p role="status" className="remote-eq-status">{t.presetSaved}</p> : null}
    </section>
  </>;
}

function ScreenControls({ snapshot, connection, locale, notice, onChoose }: {
  snapshot: RemoteSnapshot | null;
  connection: Connection;
  locale: Locale;
  notice: string | null;
  onChoose: (layout: ScreenLayout, model?: string) => void;
}) {
  const t = copy[locale];
  const layout = snapshot?.screen?.layout;
  // Only a computer that says which drawing is in use can change it.
  const view = layout === "vu" || layout === "spectrum" ? layout : null;
  const model = view ? snapshot?.screen?.[view] : undefined;
  return <section className="screen-panel">
    {notice ? <p role="status">{notice}</p> : null}
    {!snapshot?.screen ? <p>{t.screenUnavailable}</p> : null}
    <div className="screen-options" aria-label={t.screen} role="group">
      {screenLayouts.map(layout => <button key={layout} type="button"
        disabled={!snapshot?.screen || connection !== "connected"}
        aria-pressed={snapshot?.screen?.layout === layout}
        onClick={() => onChoose(layout)}>{t.screenLayouts[layout]}</button>)}
    </div>
    {view && model ? <>
      <h3 className="screen-models-title">{t.screenModel}</h3>
      <div className="screen-options" aria-label={t.screenModel} role="group">
        {(view === "vu" ? VU_MODEL_IDS : SPECTRUM_MODEL_IDS).map(id => <button key={id} type="button"
          disabled={connection !== "connected"}
          aria-pressed={id === model}
          onClick={() => onChoose(view, id)}>{t.screenModels[id]}</button>)}
      </div>
    </> : null}
  </section>;
}

function SourcesPanel({ capabilities, locale, onSource }: { capabilities: RemoteCapabilities | null; locale: Locale; onSource: (id: string) => void }) {
  const t = copy[locale];
  const labels: Record<string,string> = { albums: t.albums, artists: t.artists, genres: t.genreFilter, search: t.searchNav, favorites: t.favorites, playlists: t.playlists, explore: t.explore };
  return <section className="remote-section">
    <p className="source-browse-hint">{t.sourceBrowseHint}</p>
    {capabilities?.unavailableSources?.length ? <p className="collection-message" role="status">{t.sourcesOffline} {capabilities.unavailableSources.join(", ")}</p> : null}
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

function AboutPanel({ capabilities, locale }: { capabilities: RemoteCapabilities | null; locale: Locale }) {
  const t = copy[locale];
  return <section className="remote-section about-panel">
    <div className="about-brand"><span className="brand-mark"><img src={sonanteIcon} alt="" /></span><strong>{t.product} Remote</strong></div>
    <dl className="about-details">
      <div><dt>{t.desktopVersion}</dt><dd>{capabilities?.desktopVersion || t.audioUnknown}</dd></div>
      <div><dt>{t.protocolVersion}</dt><dd>{capabilities?.protocolVersion || t.audioUnknown}</dd></div>
    </dl>
  </section>;
}

type DeviceAction = (command: RemoteCommand) => Promise<RemoteErrorCode | null>;

function SleepTimerButton({ snapshot, connected, locale, onDevice }: {
  snapshot: RemoteSnapshot | null; connected: boolean; locale: Locale; onDevice: DeviceAction;
}) {
  const t = copy[locale];
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const sleep = snapshot?.sleep;
  if (!sleep) return null;
  const left = sleepMinutesLeft(snapshot);
  const armed = sleep.phase === "armed";
  const until = armed ? sleep.until : null;
  const endName = { track: t.sleepUntilTrack, disc: t.sleepUntilDisc };
  const waiting = until ? endName[until] : left === null ? null : t.sleepTimerLeft.replace("{n}", String(left));
  const label = waiting === null ? t.sleepTimer : `${t.sleepTimer}: ${waiting}`;
  // Only something playing or paused, with a duration, has an end to wait for.
  const hasEnd = (snapshot?.state === "play" || snapshot?.state === "pause") && Number(snapshot.duration) > 0;
  const choose = async (minutes: (typeof sleepChoices)[number] | (typeof sleepEnds)[number] | null) => {
    setBusy(true);
    setError(null);
    const code = await onDevice(makeSleepCommand(sleep, minutes));
    setBusy(false);
    if (code === null) setOpen(false);
    else setError(code === "changed" ? t.deviceChanged : t.sleepTimerFailed);
  };
  return <>
    <button className={"icon-button sleep-button" + (armed ? " armed" : "")} type="button" disabled={!connected} aria-label={label} title={label}
      onClick={() => { setError(null); setOpen(true); }}>
      <Clock3 size={21} aria-hidden="true" />{left === null ? null : <span aria-hidden="true">{left}</span>}
    </button>
    {open ? <RemoteDialog title={t.sleepTimer} onClose={() => setOpen(false)}>
      <p className="settings-dialog-copy">{waiting ?? t.sleepTimerHelp}</p>
      <div className="settings-dialog-options">
        {sleepChoices.map((minutes) => <button className="settings-choice" type="button" key={minutes} disabled={busy || !connected} onClick={() => void choose(minutes)}>
          <span>{t.sleepTimerOption.replace("{n}", String(minutes))}</span><ChevronRight size={18} aria-hidden="true" />
        </button>)}
        {sleep.until === undefined ? null : sleepEnds.map((end) => <button className="settings-choice" type="button" key={end} aria-pressed={until === end} disabled={busy || !connected || !hasEnd} onClick={() => void choose(end)}>
          <span>{endName[end]}</span><ChevronRight size={18} aria-hidden="true" />
        </button>)}
        {!armed ? null : <button className="settings-choice" type="button" disabled={busy || !connected} onClick={() => void choose(null)}>
          <span>{t.sleepTimerCancel}</span><X size={18} aria-hidden="true" />
        </button>}
      </div>
      {error || sleep.phase === "failed" ? <p className="error-message" role="alert">{error || t.sleepTimerFailed}</p> : null}
      <button className="secondary-button settings-dialog-close" type="button" onClick={() => setOpen(false)}>{t.closeDialog}</button>
    </RemoteDialog> : null}
  </>;
}

/** Asks once, with the name of the device. The command is never sent again by itself. */
function PowerDialog({ power, operation, name, locale, onDevice, onClose }: {
  power: RemotePower; operation: PowerAction; name: string; locale: Locale; onDevice: DeviceAction; onClose: () => void;
}) {
  const t = copy[locale];
  const [outcome, setOutcome] = useState<"asking" | "sending" | "sent" | RemoteErrorCode>("asking");
  const off = operation === "power_off";
  const text = (value: string) => value.replace("{name}", name);
  const send = async () => {
    const command = makePowerCommand(power, operation);
    if (!command) return;
    setOutcome("sending");
    setOutcome(await onDevice(command) ?? "sent");
  };
  const asking = outcome === "asking" || outcome === "sending";
  return <RemoteDialog title={off ? t.powerOff : t.restart} onClose={onClose}>
    {asking ? <p className="settings-dialog-copy">{text(off ? t.powerOffConfirm : t.restartConfirm)}</p>
      : outcome === "sent" ? <p className="settings-dialog-copy" role="status">{text(off ? t.powerOffSent : t.restartSent)}</p>
        : <p className="error-message" role="alert">{outcome === "changed" ? t.deviceChanged : t.deviceFailed}</p>}
    {asking ? <button className="secondary-button" type="button" disabled={outcome === "sending"} onClick={() => void send()}>{off ? t.powerOff : t.restart}</button> : null}
    <button className="secondary-button settings-dialog-close" type="button" disabled={outcome === "sending"} onClick={onClose}>{asking ? t.powerKeep : t.closeDialog}</button>
  </RemoteDialog>;
}

function SettingsPanel({ onDevice, capabilities, androidRemote, locale, setLocale, layout, setLayout, collectionLayout, setCollectionLayout, connection, snapshot, onDisconnect, onAudio }: {
  capabilities: RemoteCapabilities | null; androidRemote: boolean; locale: Locale; setLocale: (locale: Locale) => void;
  layout: "cover" | "poster"; setLayout: (layout: "cover" | "poster") => void;
  collectionLayout: "standard" | "compact"; setCollectionLayout: (layout: "standard" | "compact") => void;
  connection: Connection; snapshot: RemoteSnapshot | null; onDisconnect: () => void; onAudio: () => void; onDevice: DeviceAction;
}) {
  const t = copy[locale];
  const [power, setPower] = useState<{ offer: RemotePower; operation: PowerAction } | null>(null);
  const offer = connection === "connected" ? snapshot?.power : undefined;
  const deviceName = capabilities?.serverName || t.serverName;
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
        {offer ? offer.actions.map((operation) => <Fragment key={operation}>
          {row(operation === "power_off" ? Power : RefreshCw, operation === "power_off" ? t.powerOff : t.restart, deviceName, () => setPower({ offer, operation }))}
        </Fragment>) : null}
      </section>
      <section className="settings-group"><h2>{t.playbackSettings}</h2>
        {row(AudioLines, t.signalPath, snapshot?.audio_format ? formatAudioFormat(snapshot.audio_format, locale) || snapshot.audio_format : t.audioUnknown, onAudio)}
      </section>
      <section className="settings-group"><h2>{t.about}</h2>
        {row(Info, t.aboutSonante, capabilities?.desktopVersion || t.audioUnknown, () => setDialog("about"))}
        {row(Server, t.security, "HTTP", () => setDialog("security"))}
      </section>
    </div>
    {power ? <PowerDialog power={power.offer} operation={power.operation} name={deviceName} locale={locale} onDevice={onDevice} onClose={() => setPower(null)} /> : null}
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
        <p><strong>{capabilities?.serverName || t.serverName}</strong>{capabilities?.equipmentMode === "appliance" ? <span>Appliance</span> : capabilities?.equipmentMode === "desktop" ? <span>Desktop</span> : null}<span>{connectionText}</span></p>
        <p><strong>{t.serverAddress}</strong><span>{globalThis.location?.origin || "—"}</span></p>
      </div> : dialog === "about" ? <div className="settings-dialog-details">
        <p><strong>{t.desktopVersion}</strong><span>{capabilities?.desktopVersion || t.audioUnknown}</span></p>
        <p><strong>{t.protocolVersion}</strong><span>{capabilities?.protocolVersion || t.audioUnknown}</span></p>
      </div> : <p className="settings-dialog-copy">{t.settingsHttp}</p>}
      <button className="secondary-button settings-dialog-close" type="button" onClick={() => setDialog(null)}>{t.closeDialog}</button>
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
  const playing = snapshot?.state === "play" || snapshot?.opening === true;
  const artist = formatNowPlayingArtist(snapshot?.artist || "", snapshot?.title || "", "");
  const preparationText = preparation?.visible
    ? preparation.phase === "preparing" || preparation.phase === "confirming" ? t.preparingSacd
      : preparation.phase === "cancelled" ? t.sacdPreparationCancelled : t.sacdPreparationFailed
    : snapshot?.opening ? t.openingTrack : null;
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
  const listMemory = useMemo(() => new ListMemory(), []);
  const scrollRestorer = useMemo(() => new ScrollRestorer(), []);
  useEffect(() => { client.onFavorite = (id, favorite) => listMemory.setFavorite(id, favorite); }, [client, listMemory]);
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
  const [offline, setOffline] = useState(globalThis.navigator?.onLine === false);
  const [snapshot, setSnapshot] = useState<RemoteSnapshot | null>(null);
  // Where the page was when it had to be loaded again to get the connection back.
  const [returned] = useState<View>(() => (reloadedView(tabStore) as View | null) ?? "home");
  const [view, setView] = useState<View>(returned);
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [screenOverlayOpen, setScreenOverlayOpen] = useState(false);
  const [homeShortcuts, setHomeShortcuts] = useState<RemoteHomeShortcut[]>(() =>
    parseRemoteHomeShortcuts(storageGet("sonante.remote.home-shortcuts.v1")));
  const [capabilities, setCapabilities] = useState<RemoteCapabilities | null>(null);
  const [capabilitiesFailed, setCapabilitiesFailed] = useState(false);
  const [capabilitiesAttempt, setCapabilitiesAttempt] = useState(0);
  const [selectedAlbum, setSelectedAlbum] = useState<string | null>(null);
  const [selectedArtist, setSelectedArtist] = useState<ArtistSelection | null>(null);
  const [selectedPlaylist, setSelectedPlaylist] = useState<string | null>(null);
  const [selectedPersonalCollection, setSelectedPersonalCollection] = useState<string | null>(null);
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
  const [listAction, setListAction] = useState(false);
  const [skippedTracks, setSkippedTracks] = useState(0);
  const [skippedAlbums, setSkippedAlbums] = useState(0);
  const [listRevision, setListRevision] = useState(0);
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
  const viewRef = useRef<View>(returned);
  const backStack = useRef<View[]>(returned === "home" ? [] : ["home"]);
  const albumReturn = useRef<{ view: View; scroll: number } | null>(null);
  const artistReturn = useRef<Array<{ artist: ArtistSelection | null; album: string | null; view: View; librarySource: string | null; scroll: number; albumReturn: { view: View; scroll: number } | null }>>([]);
  const scrollPositions = useRef<Partial<Record<View, number>>>({});
  const collectionNavigationMemory = useRef<CollectionNavigationMemory>({ section: "albums", filter: null, folderTrail: [] });
  const lastQueueRefresh = useRef(0);
  const pollerRef = useRef<StatePoller | null>(null);
  const connectionRef = useRef<Connection>("connecting");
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
      listMemory.clear();
      scrollRestorer.cancel();
      scrollPositions.current = {};
      collectionNavigationMemory.current = { section: "albums", filter: null, folderTrail: [] };
      albumReturn.current = null;
      viewRef.current = "home";
      setView("home");
      setSelectedAlbum(null);
      setSelectedArtist(null);
      artistReturn.current = [];
      setSelectedPlaylist(null);
      setSelectedPersonalCollection(null);
      setLibrarySource(null);
      setExploreSource(null);
      setSearchTerm("");
      setPaired(false);
      setConnection("connecting");
      setRemoteError(reason);
    },
    [client, currentArtworkLoader, listMemory, queueArtworkLoader, queueController, scrollRestorer],
  );

  const t = copy[locale];
  const enabled = playbackEnabled(snapshot, connection === "connected", controlBusy);
  const canStart = startMusicEnabled(snapshot, connection === "connected", controlBusy);
  const notice = connection === "connected" ? playbackNotice(snapshot) : null;
  const errorScope = !paired ? "pairing" : listAction ? "list" : "queue";
  const displayedError = view === "screen" ? null : errorText(locale, remoteError, errorScope);
  const librarySurface = libraryDetailSurface(selectedAlbum, selectedArtist !== null);
  const currentArtworkURL =
    currentArtwork.key === snapshot?.media ? currentArtwork.url : null;

  const scrollTo = useCallback((top: number) => {
    scrollRestorer.cancel();
    if (!scrollParent) return;
    if (top > 0) scrollRestorer.restore(scrollParent, top);
    else scrollParent.scrollTo(0, 0);
  }, [scrollParent, scrollRestorer]);
  useEffect(() => {
    if (!scrollParent) return;
    const cancel = () => scrollRestorer.cancel();
    const events = ["wheel", "touchstart", "pointerdown", "keydown"] as const;
    for (const event of events) scrollParent.addEventListener(event, cancel, { passive: true });
    return () => { for (const event of events) scrollParent.removeEventListener(event, cancel); };
  }, [scrollParent, scrollRestorer]);

  /** Keeps where the user was before leaving a screen. Behind an open album or playlist, that is the list's place. */
  const leaveScreen = useCallback((): View => {
    const from = albumReturn.current;
    if (from) {
      scrollPositions.current[from.view] = from.scroll;
      return from.view;
    }
    if (scrollParent && !selectedPlaylist && !selectedPersonalCollection) {
      scrollPositions.current[viewRef.current] = scrollParent.scrollTop;
    }
    return viewRef.current;
  }, [scrollParent, selectedPersonalCollection, selectedPlaylist]);

  const updateView = useCallback((next: View) => {
    if (next === "home") backStack.current = [];
    viewRef.current = next;
    setView(next);
    if (next === "queue") refreshQueue();
  }, [refreshQueue]);

  const setViewMode = useCallback((next: View) => {
    const from = leaveScreen();
    backStack.current = pushRoute(backStack.current, from, next);
    if (next !== viewRef.current) listMemory.forget(next);
    setSelectedAlbum(null);
    setSelectedPlaylist(null);
    setSelectedPersonalCollection(null);
    albumReturn.current = null;
    updateView(next);
    scrollTo(0);
  }, [leaveScreen, listMemory, scrollTo, updateView]);

  const openAlbum = useCallback((id: string) => {
    const current = viewRef.current;
    const transition = beginAlbumNavigation(current, scrollParent?.scrollTop ?? 0, id);
    albumReturn.current = transition.returnTo;
    if (transition.view !== current) updateView(transition.view);
    setSelectedAlbum(transition.selectedAlbum);
    scrollTo(0);
  }, [scrollParent, scrollTo, updateView]);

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
    listMemory.forget(`artist:${sourceId ?? "local"}:${reference.id}`);
    updateView("library");
    scrollTo(0);
  }, [librarySource, listMemory, scrollParent, scrollTo, selectedAlbum, selectedArtist, updateView]);

  useEffect(() => {
    const handler = (event: Event) => {
      const detail = (event as CustomEvent<{ artist?: LibraryArtistReference; sourceId?: string | null; sourceName?: string; albumCount?: number }>).detail;
      if (!detail?.artist || (detail.sourceId !== null && detail.sourceId !== undefined
        && !/^(?:sqlite-[1-9][0-9]{0,8}|navidrome|jellyfin|plex-[a-f0-9]{64})$/u.test(detail.sourceId))) return;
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
      scrollTo(transition.scroll);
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
        scrollTo(previous.scroll);
      } else {
        setSelectedArtist(null);
      }
      return;
    }
    if (viewRef.current === "playlists" && selectedPlaylist) {
      setSelectedPlaylist(null);
      scrollTo(scrollPositions.current.playlists ?? 0);
      return;
    }
    if (viewRef.current === "personalCollections" && selectedPersonalCollection) {
      setSelectedPersonalCollection(null);
      scrollTo(scrollPositions.current.personalCollections ?? 0);
      return;
    }
    const previousView = backStack.current.pop() ?? "home";
    updateView(previousView);
    scrollTo(scrollPositions.current[previousView] ?? 0);
  }, [scrollTo, selectedAlbum, selectedArtist, selectedPlaylist, selectedPersonalCollection, updateView]);

  const refreshLists = useCallback(() => {
    const next = albumReturn.current?.view ?? viewRef.current;
    listMemory.clear();
    scrollPositions.current = {};
    collectionNavigationMemory.current = { ...collectionNavigationMemory.current, section: "albums", filter: null, folderTrail: [] };
    albumReturn.current = null;
    artistReturn.current = [];
    setSelectedAlbum(null);
    setSelectedArtist(null);
    setSelectedPlaylist(null);
    setSelectedPersonalCollection(null);
    setRemoteError(null);
    setListRevision((value) => value + 1);
    updateView(next);
    scrollTo(0);
  }, [listMemory, scrollTo, updateView]);

  const performRemoteBack = useCallback((): boolean => {
    if (screenOverlayOpen) { setScreenOverlayOpen(false); return true; }
    if (drawerOpen) { setDrawerOpen(false); return true; }
    if (document.querySelector("dialog[open]")) {
      window.dispatchEvent(new Event("sonante-remote-dialog-back"));
      return true;
    }
    const openMenu = Array.from(document.querySelectorAll("details[open]")).at(-1) as HTMLDetailsElement | undefined;
    if (openMenu) { openMenu.open = false; return true; }
    if (selectedArtist && viewRef.current === "library") { navigateBack(); return true; }
    const collectionLevelOpen = (viewRef.current === "library" || viewRef.current === "search") && (collectionNavigationMemory.current.filter !== null || collectionNavigationMemory.current.folderTrail.length > 0 || collectionNavigationMemory.current.section !== "albums");
    const action = resolveRemoteBackAction({
      dialogOpen: false,
      menuOpen: false,
      collectionLevelOpen,
      albumDetailOpen: Boolean(selectedAlbum && albumReturn.current),
    playlistDetailOpen: (viewRef.current === "playlists" && selectedPlaylist !== null)
      || (viewRef.current === "personalCollections" && selectedPersonalCollection !== null),
      // Every screen has Home behind it, even when it was not opened from there.
      routeDepth: viewRef.current === "home" ? 0 : Math.max(1, backStack.current.length),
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
  }, [drawerOpen, navigateBack, screenOverlayOpen, selectedAlbum, selectedArtist, selectedPlaylist, selectedPersonalCollection]);

  useEffect(() => {
    const nativeWindow = window as Window & { __sonanteRemoteHandleBack?: () => boolean };
    nativeWindow.__sonanteRemoteHandleBack = performRemoteBack;
    return () => { delete nativeWindow.__sonanteRemoteHandleBack; };
  }, [performRemoteBack]);

  useEffect(() => {
    if (!drawerOpen && !screenOverlayOpen) return;
    const closeOverlay = (event: globalThis.KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      if (screenOverlayOpen) setScreenOverlayOpen(false);
      else setDrawerOpen(false);
    };
    window.addEventListener("keydown", closeOverlay);
    return () => window.removeEventListener("keydown", closeOverlay);
  }, [drawerOpen, screenOverlayOpen]);

  const openSearch = () => setViewMode("search");
  const openDestination = (next: View) => {
    leaveScreen();
    if (next !== viewRef.current || selectedAlbum || selectedArtist) listMemory.forget(next);
    backStack.current = next === "home" ? [] : ["home"];
    if (next === "library") setSearchTerm("");
    setSelectedAlbum(null);
    setSelectedArtist(null);
    artistReturn.current = [];
    setSelectedPlaylist(null);
    setSelectedPersonalCollection(null);
    albumReturn.current = null;
    if (next !== view || selectedAlbum) scrollTo(0);
    updateView(next);
  };

  const navigateFromDrawer = (next: View) => {
    setDrawerOpen(false);
    if (next === "screen") {
      setScreenOverlayOpen(true);
      return;
    }
    setViewMode(next);
  };

  const chooseSourceFromDrawer = (sourceId: string) => {
    setLibrarySource(sourceId);
    navigateFromDrawer("library");
  };

  const changeLayout = useCallback((next: "cover" | "poster") => {
    setLayoutState(next);
    storageSet("sonante.remote.layout", next);
  }, []);

  const changeCollectionLayout = useCallback((next: "standard" | "compact") => {
    setCollectionLayoutState(next);
    storageSet("sonante.remote.collection-layout", next);
  }, []);

  const changeHomeShortcuts = useCallback((next: RemoteHomeShortcut[]) => {
    setHomeShortcuts(next);
    storageSet("sonante.remote.home-shortcuts.v1", JSON.stringify(next));
  }, []);

  const runPlaybackAction = useCallback(async (
    operation: (isCurrent: () => boolean) => Promise<unknown>,
    queueChanged = false,
    feedback?: { onSuccess?: (result: unknown) => void; onFailure?: (code: RemoteErrorCode) => void },
    startsMusic = false,
    fromList = false,
  ) => {
    const controlEnabled = startsMusic ? startMusicEnabled : playbackEnabled;
    if (controlInFlight.current || !controlEnabled(snapshot, connection === "connected", false)) return;
    controlInFlight.current = true;
    setControlBusy(true);
    setRemoteError(null);
    setSkippedTracks(0);
    setSkippedAlbums(0);
    setListAction(fromList);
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

  // The timer and the power do not depend on playback. Sent once, and the state is read again.
  const sendDevice = useCallback(async (command: RemoteCommand): Promise<RemoteErrorCode | null> => {
    const ownAuth = authGeneration.current;
    try {
      await client.sendControl(command, requestId());
      return null;
    } catch (error) {
      const code = errorCode(error);
      if (ownAuth === authGeneration.current && code === "unauthorized") stopSession(code);
      return code;
    } finally {
      if (ownAuth === authGeneration.current) pollerRef.current?.refresh();
    }
  }, [client, stopSession]);

  const [audioRetrying, setAudioRetrying] = useState(false);
  const retryAudio = async () => {
    setAudioRetrying(true);
    const code = await sendDevice({ action: "audio_retry" });
    setAudioRetrying(false);
    // "changed": the audio came back meanwhile, and the state just read again says so.
    if (code && code !== "changed" && code !== "unauthorized") setRemoteError(code);
  };

  const issueControl = useCallback((command: RemoteCommand) =>
    runPlaybackAction(async () => {
      try {
        return await client.sendControl(command, requestId());
      } catch (error) {
        if (command.action === "shared_mute") pollerRef.current?.refresh();
        throw error;
      }
    }), [client, runPlaybackAction]);

  const screenSelection = useRef<(ScreenSelection & {
    auth: number;
    outcome?: RemoteErrorCode | "accepted";
  }) | null>(null);
  const [screenResponse, setScreenResponse] = useState(0);
  const [screenNotice, setScreenNotice] = useState<{
    intent: string;
    key: "screenConflict" | "screenUnconfirmed" | "screenCommunication" | "screenRefused";
  } | null>(null);

  const sendScreen = useCallback(async (layout: ScreenLayout, revision: string, model?: string) => {
    const intent = Array.from(crypto.getRandomValues(new Uint8Array(16)),
      byte => byte.toString(16).padStart(2, "0")).join("");
    const selection: NonNullable<typeof screenSelection.current> = {
      layout, latest: layout, latestModel: model, revision, intent, auth: authGeneration.current,
    };
    screenSelection.current = selection;
    setScreenNotice(null);
    try {
      await client.sendControl({ action: "screen_layout", layout, revision, intent, ...(model ? { model } : {}) }, requestId());
      selection.outcome = "accepted";
    } catch (error) {
      if (selection.auth !== authGeneration.current) return;
      const code = errorCode(error);
      connectionDiagnostic("screen-command", { code });
      if (code === "unauthorized") { stopSession(code); return; }
      selection.outcome = code;
    }
    if (selection.auth === authGeneration.current && screenSelection.current === selection) {
      setScreenResponse(value => value + 1);
      pollerRef.current?.refresh();
    }
  }, [client, stopSession]);

  const chooseScreen = (layout: ScreenLayout, model?: string) => {
    const screen = snapshot?.screen;
    if (!screen || connection !== "connected") return;
    const active = screenSelection.current;
    if (active?.auth === authGeneration.current) {
      active.latest = layout;
      active.latestModel = model;
      return;
    }
    void sendScreen(layout, screen.revision, model);
  };

  useEffect(() => {
    if (!paired) {
      screenSelection.current = null;
      setScreenNotice(null);
    }
  }, [paired]);

  useEffect(() => {
    const screen = snapshot?.screen;
    if (screen?.confirmation && screen.confirmation === screenNotice?.intent) setScreenNotice(null);
    const active = screenSelection.current;
    if (!active?.outcome || active.auth !== authGeneration.current) return;
    const result = reconcileScreen(active, screen);
    if (result.kind === "waiting") return;
    screenSelection.current = null;
    if (result.kind === "superseded") {
      connectionDiagnostic("screen-superseded");
    } else if (result.kind === "next" && screen) {
      void sendScreen(result.layout, screen.revision, result.model);
    }
  }, [snapshot, screenResponse, screenNotice, sendScreen]);

  useEffect(() => {
    const active = screenSelection.current;
    if (!active?.outcome) return;
    const timer = setTimeout(() => {
      if (screenSelection.current !== active || active.auth !== authGeneration.current) return;
      screenSelection.current = null;
      const key = active.outcome === "screen_changed" || active.outcome === "changed" ? "screenConflict"
        : active.outcome === "accepted" ? "screenUnconfirmed"
        : active.outcome === "screen_communication" || active.outcome === "cancelled" ? "screenCommunication"
        : "screenRefused";
      setScreenNotice({ intent: active.intent, key });
      connectionDiagnostic("screen-unconfirmed", { code: active.outcome ?? "unknown" });
    }, 6_000);
    return () => clearTimeout(timer);
  }, [screenResponse]);

  // The PC left the Appliance: there is no screen to control, so leave it quietly.
  useEffect(() => {
    if (!capabilities || capabilities.equipmentMode === "appliance") return;
    screenSelection.current = null;
    setScreenNotice(null);
    setScreenOverlayOpen(false);
    backStack.current = backStack.current.filter((item) => item !== "screen");
    if (viewRef.current === "screen") openDestination("home");
  }, [capabilities?.equipmentMode]);

  const addToQueue = (album: string, selection: TrackSelection, placement: "end" | "next") =>
    runPlaybackAction(async (isCurrent) => {
      const { revision } = await client.getQueue(0);
      if (!isCurrent()) return;
      await client.sendControl({ action: "queue_add", album, placement, revision, ...selection }, requestId());
    }, true);

  const addFromList = capabilities?.features.queueAdd && !queueUncertain(snapshot)
    ? (album: string, selection: TrackSelection, placement: "end" | "next") => void addToQueue(album, selection, placement) : undefined;

  const playFromCollection = (album: string, index?: number, preparation?: LibraryAlbum["preparation"], track?: string) => {
    if (preparation !== "sacd") {
      void runPlaybackAction(() => client.playLibraryAlbum(album, index, undefined, track), true, undefined, true, true);
      return;
    }
    if (controlInFlight.current || !startMusicEnabled(snapshot, connection === "connected", false)) return;
    clearSacdFeedbackTimers();
    const request = requestId();
    setSacdFeedback(startSacdPlaybackFeedback(request, album, index ?? null, snapshot?.media ?? ""));
    sacdRevealTimer.current = setTimeout(() => {
      setSacdFeedback((current) => transitionSacdPlaybackFeedback(current, { type: "reveal", requestId: request }));
      sacdRevealTimer.current = null;
    }, 400);
    void runPlaybackAction(() => client.playLibraryAlbum(album, index, undefined, track), true, {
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
    }, true);
  };
  const playPlaylist = (playlist: string, revision: string, index?: number) =>
    runPlaybackAction(() => client.playPlaylist(playlist, revision, index), true,
      { onSuccess: (skipped) => setSkippedTracks(Number(skipped) || 0) }, true, true);
  const playCollection = (collection: string, revision: string) =>
    runPlaybackAction(() => client.playPersonalCollection(collection, revision), true, { onSuccess: (result) => {
      const played = result as { skipped: number; albums: number };
      setSkippedTracks(played.skipped);
      setSkippedAlbums(played.albums);
    } }, true, true);
  const playRadioStation = (station: string) =>
    runPlaybackAction(() => client.playRadio(station), true, undefined, true, true);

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
    setCapabilitiesFailed(false);
    void retryUntilRead((signal) => client.getCapabilities(signal), {
      signal: controller.signal,
      onValue: (value) => {
        setCapabilitiesFailed(false);
        // An equal answer keeps the same object, so the open list is not loaded again.
        setCapabilities((current) => {
          if (JSON.stringify(current) === JSON.stringify(value)) return current;
          if (current && localFolderKey(current.sources) !== localFolderKey(value.sources)) {
            listMemory.forgetChangedFolders(value.sources.map(({ id }) => id));
          }
          return value;
        });
      },
      onFailure: (reason) => {
        if (errorCode(reason) !== "unauthorized") { setCapabilitiesFailed(true); return true; }
        handleLibraryUnauthorized();
        return false;
      },
    });
    return () => controller.abort();
  }, [capabilitiesAttempt, client, connection, handleLibraryUnauthorized, paired]);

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

  // The PC changed its mode, its name or its sources: ask for them once. An older PC does not say.
  const capabilitiesRevision = useRef<number | undefined>(undefined);
  useEffect(() => {
    const next = snapshot?.capabilities_revision;
    if (next === undefined) return;
    if (capabilitiesRevision.current !== undefined && next !== capabilitiesRevision.current) setCapabilitiesAttempt((value) => value + 1);
    capabilitiesRevision.current = next;
  }, [snapshot?.capabilities_revision]);

  // A source that did not answer comes back by itself: ask again once a minute.
  useEffect(() => {
    if (connection !== "connected" || !capabilities?.unavailableSources?.length) return;
    const timer = setTimeout(() => setCapabilitiesAttempt((value) => value + 1), 60_000);
    return () => clearTimeout(timer);
  }, [capabilities, capabilitiesAttempt, connection]);

  // The message of a failed action belongs to the screen where it happened...
  useEffect(() => {
    if (tokenRef.current) setRemoteError(null);
  }, [view, selectedAlbum, selectedArtist, selectedPlaylist, selectedPersonalCollection]);

  // ...and leaves by itself when its cause is over. A server is asked again until it answers.
  const errorContext = useRef({ snapshot, sources: capabilities?.sources });
  errorContext.current = { snapshot, sources: capabilities?.sources };
  useEffect(() => {
    if (!remoteError || !paired || connection !== "connected") return;
    const controller = new AbortController();
    let timer: ReturnType<typeof setTimeout>;
    const review = async () => {
      const { snapshot: current, sources } = errorContext.current;
      if (document.hidden) { timer = setTimeout(() => void review(), 5_000); return; }
      const step = actionErrorStep(remoteError, listAction, current);
      let over = step === "clear";
      if (step === "ask") {
        const servers = (sources ?? []).filter((source) => !source.id.startsWith("sqlite-"));
        over = await Promise.all(servers.map((source) => client.getLibraryAlbums(source.id, 0, controller.signal))).then(() => true, () => false);
      }
      if (controller.signal.aborted) return;
      if (over) setRemoteError(null);
      else timer = setTimeout(() => void review(), 5_000);
    };
    timer = setTimeout(() => void review(), ACTION_ERROR_READING_MS);
    return () => { controller.abort(); clearTimeout(timer); };
  }, [client, connection, listAction, paired, remoteError]);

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
        watch.fresh();
        outageEnded(tabStore);
        setSnapshot(next);
        setOffline(false);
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
    const wanted = () => TOKEN.test(tokenRef.current) && !document.hidden;
    const watch = stateWatch({
      wanted,
      stale: (silentFor) => {
        connectionDiagnostic("state-watch");
        client.abortStale(STATE_STALE_MS);
        // A return the page was not told about.
        if (poller.isPaused) poller.resume();
        else poller.kick(new RemoteApiError("unavailable"));
        void reloadStuckPage({ silentFor, online: navigator.onLine !== false,
          view: viewRef.current, store: tabStore, reachable: () => client.answers(), reload: () => window.location.reload() });
      },
    });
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
      setOffline(false);
      if (TOKEN.test(tokenRef.current)) {
        setConnection("reconnecting");
        connectionDiagnostic("network-online");
      }
      client.networkBack();
      poller.restart();
    };
    const lost = () => {
      client.networkLost();
      setOffline(true);
      if (!TOKEN.test(tokenRef.current)) return;
      setConnection("reconnecting");
      connectionDiagnostic("network-offline");
    };
    document.addEventListener("visibilitychange", visibility);
    window.addEventListener("online", online);
    window.addEventListener("offline", lost);
    window.addEventListener("pagehide", visibility);
    window.addEventListener("pageshow", online);
    return () => {
      document.removeEventListener("visibilitychange", visibility);
      window.removeEventListener("online", online);
      window.removeEventListener("offline", lost);
      window.removeEventListener("pagehide", visibility);
      window.removeEventListener("pageshow", online);
      watch.stop();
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
    explore: t.explore, favorites: t.favorites, playlists: t.playlists,
    personalCollections: t.personalCollections, radio: t.radio,
    audio: t.signalPath, equalizer: t.equalizer, sources: t.sources, settings: t.settings, about: t.aboutSonante, screen: t.screen,
  };
  connectionRef.current = connection;
  const reconnectingLong = useLasting(connection === "reconnecting", RECONNECTING_NOTICE_MS);
  const connectionProblem = remoteConnectionProblem(connection, offline);
  const connectionNotice = remoteConnectionNotice(connection, offline, reconnectingLong);
  const connectionLabel = connectionProblem === "network" ? t.connectionNoNetwork : connection === "connected" ? t.connectionActive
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
    client.abortStale(0);
    pollerRef.current?.restart();
  };

  const changeLocale = useCallback(() => {
    setLocale((value) => (value === "en" ? "pt-BR" : "en"));
  }, []);

  const hasCapability = (key: string) => capabilities?.features[key] === true;
  const supportsSearch = capabilities?.sources.some((source) => source.capabilities?.includes("search")) ?? false;
  const menuNotice = !capabilities && capabilitiesFailed && connection === "connected"
    ? <p className="collection-message error-message" role="alert">{t.menuUnavailable}
      <button className="secondary-button" type="button" onClick={() => setCapabilitiesAttempt((value) => value + 1)}>{t.retry}</button></p>
    : null;
  const isAppliance = capabilities?.equipmentMode === "appliance";
  const drawerLink = (destination: View, label: string, Icon: typeof House, active = view === destination) => (
    <button className="remote-drawer-link" type="button" key={destination + label} aria-current={active ? "page" : undefined}
      onClick={() => navigateFromDrawer(destination)}><Icon size={19} aria-hidden="true" /><span>{label}</span></button>
  );

  return (
    <ListMemoryContext.Provider value={listMemory}>
    <LocalFoldersContext.Provider value={localFolderKey(capabilities?.sources)}>
    <CollectionEditContext.Provider value={capabilities?.features.collectionEdit === true}>
    <RefreshListsContext.Provider value={refreshLists}>
    <SacdPreparationContext.Provider value={sacdFeedback}>
    <div className={"app-shell" + (androidRemote ? " android-remote" : "") + (collectionLayout === "compact" ? " collection-compact" : "")}>
      {paired ? <header className={`topbar paired${view === "equalizer" ? " equalizer-topbar" : ""}`}>
        <div className="screen-heading">
          <button className="header-icon menu-trigger" type="button" onClick={() => setDrawerOpen(true)} aria-label={t.menu} title={t.menu} aria-expanded={drawerOpen} aria-controls="remote-navigation-drawer"><Menu size={22} aria-hidden="true" /></button>
          {view !== "home" ? <button className="header-icon" type="button" onClick={() => { performRemoteBack(); }}
            aria-label={t.back} title={t.back}><ChevronLeft size={24} aria-hidden="true" /></button> : null}
          <h1>{selectedAlbum && (view === "library" || view === "search") ? t.albumDetail
            : selectedArtist && view === "library" ? selectedArtist.name : viewTitles[view]}</h1>
          {supportsSearch && (view !== "search" && (view !== "library" || !selectedAlbum)) ? <button className="header-icon header-search" type="button"
            onClick={openSearch} aria-label={t.searchNav} title={t.searchNav}><Search size={20} aria-hidden="true" /></button> : null}
        </div>
        <div className="header-actions">
          {androidRemote ? <a className="header-icon" href="/remote/select-server" aria-label={t.changeServer} title={t.changeServer}><Server size={19} aria-hidden="true" /></a> : null}
          {isAppliance && connection === "connected" ? <button className="header-icon" type="button" onClick={() => setScreenOverlayOpen(true)} aria-label={t.screenPanelTitle} title={t.screenPanelTitle}><Monitor size={20} aria-hidden="true" /></button> : null}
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
          </> : view === "queue" ? <button className="header-icon" type="button" onClick={() => refreshQueue()} disabled={queueState.loading}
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
          <div key={listRevision} className={"controller" + (view === "now" ? " now-controller" : "") + (connectionNotice ? " has-connection-notice" : "")}>
            {connectionNotice ? <p className="collection-message connection-problem" role="status">
              {connectionNotice === "network" ? t.connectionNoNetwork : connectionNotice === "closed" ? t.connectionClosed : t.connectionReconnecting}
              {connectionNotice === "reconnecting" ? null : <button className="secondary-button" type="button" onClick={retryConnection}>{t.retry}</button>}</p> : null}
            {displayedError && !connectionNotice ? <ActionError locale={locale} message={displayedError} onClose={() => setRemoteError(null)}>
              {remoteError === "changed" && listAction ? <button className="secondary-button" type="button" onClick={refreshLists}>{t.refreshList}</button> : null}</ActionError> : null}
            {skippedTracks && !connectionNotice ? <p className="collection-message" role="status">
              {skippedTracks === 1 ? t.skippedOne : t.skippedMany.replace("{count}", String(skippedTracks))}</p> : null}
            {skippedAlbums && !connectionNotice ? <p className="collection-message" role="status">{t.skippedAlbums.replace("{count}", String(skippedAlbums))}</p> : null}
            {notice && !connectionNotice ? <p className={notice === "outputBusy" ? "error-message action-error" : "collection-message"}
              role={notice === "outputBusy" ? "alert" : "status"}>{t[notice]}
              {audioRetryOffered(snapshot) ? <button className="secondary-button" type="button" disabled={audioRetrying} onClick={() => void retryAudio()}>{t.audioRetry}</button> : null}</p> : null}
            {snapshot?.folder_problems ? <FolderProblems problems={snapshot.folder_problems} locale={locale} onDevice={sendDevice} /> : null}
            {view === "now" && sacdFeedback?.visible ? <SacdPreparationNotice feedback={sacdFeedback} locale={locale} /> : null}

            {menuNotice}
            {view === "home" ? (
              <HomeDashboard client={client} capabilities={capabilities} locale={locale} onNavigate={setViewMode} searchTerm={searchTerm} currentMedia={snapshot?.media ?? ""}
                onSearchChange={setSearchTerm} onSearchSubmit={openSearch} onOpenAlbum={openAlbum}
                onPlay={(id, index, preparation) => playFromCollection(id, index, preparation)} enabled={canStart} onListError={(code) => { setListAction(true); setRemoteError(code); }} onUnauthorized={handleLibraryUnauthorized}
                playlistEdit={capabilities?.features.playlistEdit === true}
                onAddToQueue={addFromList}
                onPlayRecent={(selection) => void runPlaybackAction(() => client.playRecentListening(selection), true, undefined, true, true)}
                shortcuts={homeShortcuts} onShortcutsChange={changeHomeShortcuts} onOpenScreen={() => setScreenOverlayOpen(true)}
                surpriseSource={exploreSource} />
            ) : view === "now" ? (
              <NowPlaying
                snapshot={snapshot}
                connected={connection === "connected"}
                busy={controlBusy}
                artwork={currentArtwork}
                artworkLoader={currentArtworkLoader}
                locale={locale}
                layout={layout}
                loadLyrics={(signal) => client.getLyrics(signal)}
                onDevice={sendDevice}
                onControl={(command) => void issueControl(command)}
                onSeek={commitSeek}
                onVolume={commitVolume}
                onOpenQueue={() => setViewMode("queue")}
                onOpenCurrentNavigation={openCurrentNavigation}
                optionsSupported={capabilities?.features.playbackOptions === true}
              />
            ) : view === "screen" ? (
              <ScreenControls snapshot={snapshot} connection={connection} locale={locale}
                notice={screenNotice ? t[screenNotice.key] : null} onChoose={chooseScreen} />
            ) : view === "queue" ? (
              <QueuePanel
                state={queueState}
                urls={queueArtwork}
                loader={queueArtworkLoader}
                locale={locale}
                enabled={enabled}
                playback={snapshot}
                onLoadMore={() => void queueController.loadMore()}
                onRetry={() => refreshQueue()}
                onEdit={capabilities?.features.queueEdit ? (command) => void issueControl(command) : undefined}
                onClear={capabilities?.features.queueClear ? (revision) => void issueControl({ action: "queue_clear", revision }) : undefined}
                onSelect={(track, revision) => {
                  const command = makeQueuePlayCommand(track.index, revision);
                  if (command) void issueControl(command);
                }}
              />
            ) : view === "library" && librarySurface === "artist" && selectedArtist ? (
              <ArtistPage client={client} artist={selectedArtist} locale={locale} enabled={canStart}
                onOpenAlbum={openAlbum} onPlay={(album, index, preparation) => playFromCollection(album, index, preparation)}
                onUnauthorized={handleLibraryUnauthorized} playlistEdit={capabilities?.features.playlistEdit === true}
                onAddToQueue={addFromList}
                scrollParent={scrollParent} />
            ) : view === "library" || view === "search" ? (
              <CollectionPanel
                client={client}
                locale={locale}
                enabled={canStart}
                capabilities={capabilities}
                query={searchTerm}
                onQueryChange={setSearchTerm}
                onPlay={(album, index, preparation, track) => playFromCollection(album, index, preparation,
                  albumReturn.current?.view === "personalCollections" && selectedPersonalCollection ? track : undefined)}
                onUnauthorized={handleLibraryUnauthorized}
                selected={selectedAlbum}
                onAlbumSelect={openAlbum}
                source={librarySource}
                onSourceChange={setLibrarySource}
                onBrowse={() => setViewMode("library")}
                searchView={view === "search"}
                navigationMemory={collectionNavigationMemory}
                playlistEdit={capabilities?.features.playlistEdit === true}
                onAddToQueue={addFromList}
                scrollParent={scrollParent}
                onRestoreScroll={scrollTo}
              />
            ) : view === "favorites" ? (
              <FavoritesPanel key={localFolderKey(capabilities?.sources)} client={client} locale={locale} enabled={canStart} onOpenAlbum={openAlbum} onPlay={(album, index, preparation) => playFromCollection(album, index, preparation)} onUnauthorized={handleLibraryUnauthorized}
                playlistEdit={capabilities?.features.playlistEdit === true}
                onAddToQueue={addFromList} />
            ) : view === "explore" ? (
              <ExplorePanel client={client} capabilities={capabilities} locale={locale} enabled={canStart}
                source={exploreSource} onSourceChange={setExploreSource} onPlay={(album, index, preparation) => playFromCollection(album, index, preparation)} onOpenAlbum={openAlbum} onUnauthorized={handleLibraryUnauthorized}
                playlistEdit={capabilities?.features.playlistEdit === true}
                onAddToQueue={addFromList} />
            ) : view === "playlists" ? (
              <PlaylistsPanel key={localFolderKey(capabilities?.sources)} client={client} locale={locale} enabled={canStart}
                editable={capabilities?.features.playlistEdit === true} selected={selectedPlaylist}
                onSelect={(id) => {
                  if (!selectedPlaylist) scrollPositions.current.playlists = scrollParent?.scrollTop ?? 0;
                  setSelectedPlaylist(id);
                  scrollTo(0);
                }} onPlay={(id, revision, index) => void playPlaylist(id, revision, index)} onUnauthorized={handleLibraryUnauthorized} />
            ) : view === "personalCollections" ? (
              <PersonalCollectionsPanel key={localFolderKey(capabilities?.sources)} client={client} locale={locale} enabled={canStart}
                selected={selectedPersonalCollection}
                onSelect={(id) => {
                  scrollPositions.current.personalCollections = scrollParent?.scrollTop ?? 0;
                  listMemory.forget(`personalCollections:${id}`);
                  setSelectedPersonalCollection(id);
                  scrollTo(0);
                }}
                onOpenAlbum={openAlbum} onPlay={(id, revision) => void playCollection(id, revision)} onUnauthorized={handleLibraryUnauthorized} />
            ) : view === "radio" ? (
              <RadioPanel client={client} locale={locale} enabled={canStart} busy={controlBusy} onPlay={(station) => void playRadioStation(station)} onUnauthorized={handleLibraryUnauthorized} />
            ) : view === "audio" ? (
              <AudioPanel client={client} locale={locale} snapshot={snapshot} onUnauthorized={handleLibraryUnauthorized} showControls={false} />
            ) : view === "equalizer" ? (
              <AudioPanel client={client} locale={locale} snapshot={snapshot} onUnauthorized={handleLibraryUnauthorized} showControls />
            ) : view === "sources" ? (
              <SourcesPanel capabilities={capabilities} locale={locale} onSource={(id) => {
                setLibrarySource(id);
                setViewMode("library");
              }} />
            ) : view === "about" ? (
              <AboutPanel capabilities={capabilities} locale={locale} />
            ) : (
              <SettingsPanel onDevice={sendDevice} capabilities={capabilities} androidRemote={androidRemote} locale={locale} setLocale={setLocale} layout={layout} setLayout={changeLayout} collectionLayout={collectionLayout} setCollectionLayout={changeCollectionLayout} connection={connection} snapshot={snapshot} onDisconnect={() => stopSession(null)} onAudio={() => setViewMode("audio")} />
            )}
          </div>
        )}
      </main>
      {paired ? <RemoteNoticeToast notice={snapshot?.notice} locale={locale} /> : null}
      {paired ? <footer className="remote-dock">
        {view !== "now" && (snapshot?.media || sacdFeedback?.visible) ? <MiniPlayer
          snapshot={snapshot}
          preparation={sacdFeedback}
          artwork={currentArtworkURL}
          locale={locale}
          enabled={enabled}
          onToggle={() => nowCommand(snapshot?.state === "play" || snapshot?.opening ? "pause" : "play")}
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
      {paired && drawerOpen ? <div className="remote-overlay-backdrop drawer-backdrop" role="presentation" onClick={() => setDrawerOpen(false)}>
        <aside className="remote-navigation-drawer" id="remote-navigation-drawer" role="dialog" aria-modal="true" aria-label={t.menu} onClick={(event) => event.stopPropagation()}>
          <div className="drawer-device-card"><div className="drawer-device-icon">{isAppliance ? <Monitor size={22} aria-hidden="true" /> : <Server size={22} aria-hidden="true" />}</div>
            <div className="drawer-device-copy"><strong>{capabilities?.serverName || t.serverName}</strong><span>{capabilities?.equipmentMode === "appliance" ? t.deviceTypeAppliance : capabilities?.equipmentMode === "desktop" ? t.deviceTypeDesktop : t.product}</span>
              <small><i className={"connection-dot " + connection} aria-hidden="true" />{connectionLabel}</small></div>
            <button type="button" className="header-icon" onClick={() => setDrawerOpen(false)} aria-label={t.closeMenu}><X size={20} aria-hidden="true" /></button>
          </div>
          {androidRemote ? <a className="drawer-device-switch" href="/remote/select-server"><Server size={17} aria-hidden="true" />{t.changeServer}<ChevronRight size={17} aria-hidden="true" /></a> : null}
          {menuNotice}
          <nav className="drawer-groups" aria-label={t.menu}>
            <details className="drawer-group" open><summary>{t.musicGroup}</summary><div className="drawer-group-links">
              {drawerLink("home", t.openHome, House)}
              {supportsSearch ? drawerLink("search", t.searchNav, Search) : null}
              {hasCapability("collection") ? drawerLink("library", t.collection, Library, view === "library" || view === "search") : null}
              {capabilities?.sources.some((source) => source.capabilities?.includes("explore")) ? drawerLink("explore", t.explore, Compass) : null}
              {hasCapability("radio") ? drawerLink("radio", t.radio, Radio) : null}
            </div></details>
            {capabilities?.sources.length ? <details className="drawer-group"><summary>{t.musicSourcesGroup}</summary><div className="drawer-group-links">
              {capabilities.sources.map((source) => <button className="remote-drawer-link" key={source.id} type="button" aria-current={librarySource === source.id && view === "library" ? "page" : undefined} onClick={() => chooseSourceFromDrawer(source.id)}><Disc3 size={19} aria-hidden="true" /><span>{source.name}</span></button>)}
              {drawerLink("sources", t.sources, Server)}
            </div></details> : null}
            {hasCapability("favorites") || hasCapability("playlists") || hasCapability("personalCollections") ? <details className="drawer-group"><summary>{t.myCollectionGroup}</summary><div className="drawer-group-links">
              {hasCapability("favorites") ? drawerLink("favorites", t.favorites, Heart) : null}
              {hasCapability("playlists") ? drawerLink("playlists", t.playlists, ListMusic) : null}
              {hasCapability("personalCollections") ? drawerLink("personalCollections", t.personalCollections, Library) : null}
            </div></details> : null}
            <details className="drawer-group"><summary>{t.playbackGroup}</summary><div className="drawer-group-links">
              {hasCapability("queue") ? drawerLink("now", t.player, Disc3) : null}
              {hasCapability("queue") ? drawerLink("queue", t.queue, ListMusic) : null}
              {hasCapability("audio") ? drawerLink("equalizer", t.equalizer, Equal) : null}
              {hasCapability("audio") ? drawerLink("audio", t.signalPath, AudioLines) : null}
              {isAppliance ? <button className="remote-drawer-link" type="button" onClick={() => navigateFromDrawer("screen")}><Monitor size={19} aria-hidden="true" /><span>{t.screenPanelTitle}</span></button> : null}
            </div></details>
            <details className="drawer-group"><summary>{t.settingsGroup}</summary><div className="drawer-group-links">
              {drawerLink("settings", t.settings, Settings2)}
              {drawerLink("about", t.aboutSonante, Info)}
            </div></details>
          </nav>
        </aside>
      </div> : null}
      {paired && screenOverlayOpen && isAppliance ? <div className="remote-overlay-backdrop screen-backdrop" role="presentation" onClick={() => setScreenOverlayOpen(false)}>
        <section className="screen-overlay-panel" role="dialog" aria-modal="true" aria-label={t.screenPanelTitle} onClick={(event) => event.stopPropagation()}>
          <div className="screen-overlay-heading"><span className="screen-overlay-icon"><Monitor size={21} aria-hidden="true" /></span><h2>{t.screenPanelTitle}</h2><button className="header-icon" type="button" onClick={() => setScreenOverlayOpen(false)} aria-label={t.closeMenu}><X size={20} aria-hidden="true" /></button></div>
          <ScreenControls snapshot={snapshot} connection={connection} locale={locale}
            notice={screenNotice ? t[screenNotice.key] : null} onChoose={chooseScreen} />
        </section>
      </div> : null}
    </div>
    </SacdPreparationContext.Provider>
    </RefreshListsContext.Provider>
    </CollectionEditContext.Provider>
    </LocalFoldersContext.Provider>
    </ListMemoryContext.Provider>
  );
}
