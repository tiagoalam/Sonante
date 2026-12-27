import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import ts from "typescript";

const appSource = readFileSync(new URL("../src-tauri/remote-web-ui/src/App.tsx", import.meta.url), "utf8");
const styles = readFileSync(new URL("../src-tauri/remote-web-ui/src/styles.css", import.meta.url), "utf8");

test("Remote pairing guidance uses the current desktop settings location in both locales", () => {
  assert.match(appSource, /Preferences → Network & Services → Sonante Remote/u);
  assert.match(appSource, /Preferências → Rede e serviços → Sonante Remote/u);
});

const deviceNameStart = appSource.indexOf("function suggestedDeviceName");
const deviceNameEnd = appSource.indexOf("\n\nfunction errorCode", deviceNameStart);
assert.ok(deviceNameStart >= 0 && deviceNameEnd > deviceNameStart, "suggestedDeviceName remains a local, testable helper");
const deviceNameModule = ts.transpileModule(
  `type Locale = "en" | "pt-BR";\n${appSource.slice(deviceNameStart, deviceNameEnd)}\nexport { suggestedDeviceName };`,
  { compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2020 } },
).outputText;
const { suggestedDeviceName } = await import(
  `data:text/javascript;base64,${Buffer.from(deviceNameModule).toString("base64")}`
);

test("suggested Remote device names use browser and platform labels without a hostname", () => {
  for (const [agent, portuguese, english] of [
    ["Mozilla/5.0 (Linux; Android 14) AppleWebKit/537.36 Chrome/123.0.0.0 Mobile Safari/537.36", "Chrome no Android", "Chrome on Android"],
    ["Mozilla/5.0 (X11; Linux x86_64; rv:135.0) Gecko/20100101 Firefox/135.0", "Firefox no Linux", "Firefox on Linux"],
    ["Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 Version/18.0 Mobile/15E148 Safari/604.1", "Safari no iPhone", "Safari on iPhone"],
    ["Mozilla/5.0 (Windows NT 10.0; Win64; x64) Chrome/130.0.0.0 Safari/537.36 Edg/130.0.0.0", "Edge no Windows", "Edge on Windows"],
  ]) {
    assert.equal(suggestedDeviceName(agent, "pt-BR"), portuguese);
    assert.equal(suggestedDeviceName(agent, "en"), english);
  }
  assert.equal(suggestedDeviceName("", "pt-BR"), "Navegador no dispositivo");
});

test("Remote navigation keeps the primary destinations and exposes settings and audio", () => {
  assert.match(appSource, /<nav className="bottom-nav"/u);
  assert.match(appSource, /\["queue", t\.queue, ListMusic\]/u);
  assert.match(appSource, /\["now", t\.player, Disc3\]/u);
  assert.match(appSource, /homeShortcuts/u);
  assert.match(appSource, /className="remote-navigation-drawer"/u);
  assert.match(styles, /\.bottom-nav \{ display: grid; grid-template-columns: repeat\(4, minmax\(0, 1fr\)\); \}/u);
  assert.match(appSource, /onClick=\{\(\) => setViewMode\("settings"\)\}/u);
  assert.match(appSource, /audio: t\.signalPath/u);
  assert.match(appSource, /setViewMode\("audio"\)/u);
  assert.match(appSource, /<HomeDashboard[\s\S]*?searchTerm=\{searchTerm\}/u);
  assert.doesNotMatch(appSource, /<footer className="app-footer">/u);
});

test("Home search preserves the all-local collection scope", () => {
  assert.match(appSource, /searchSources\(/u);
  assert.match(appSource, /searchTerm=\{searchTerm\}/u);
  assert.match(appSource, /setViewMode\("search"\)/u);
  assert.match(appSource, /group\.name/u);
});

test("Remote touch layout keeps navigation and the mini player in the viewport grid", () => {
  assert.match(styles, /grid-template-rows:\s*auto minmax\(0,\s*1fr\) auto/u);
  assert.match(appSource, /<footer className="remote-dock">[\s\S]*?<nav className="bottom-nav"/u);
  assert.doesNotMatch(styles, /\.bottom-nav\s*\{[^}]*position:\s*fixed/u);
  assert.doesNotMatch(styles, /\.mini-player\s*\{[^}]*position:\s*fixed/u);
  assert.match(styles, /env\(safe-area-inset-bottom/u);
  assert.match(styles, /\.bottom-nav button\s*\{[\s\S]*?min-height:\s*57px/u);
  assert.match(styles, /\.home-search,[\s\S]*?min-height:\s*49px/u);
  assert.doesNotMatch(styles, /overflow-x:\s*scroll/u);
});

test("album actions use one high-contrast overlay and artist links keep opaque identities", () => {
  assert.match(appSource, /function AlbumCard\(/u);
  assert.match(appSource, /className="cover-more"/u);
  assert.match(styles, /\.cover-action\s*\{[\s\S]*?width:\s*48px;[\s\S]*?height:\s*48px;[\s\S]*?background:\s*transparent/u);
  assert.match(styles, /\.cover-action::before[\s\S]*?inset:\s*7px;[\s\S]*?background:\s*rgb\(8 9 12 \/ 84%\)/u);
  assert.match(appSource, /<Heart size=\{19\}/u);
  assert.match(appSource, /<Ellipsis size=\{19\}/u);
  assert.match(styles, /\.cover-more\s*\{[^}]*top:\s*4px/u);
  assert.match(styles, /\.cover-more \.action-menu-items\s*\{[^}]*top:\s*52px/u);
  assert.match(appSource, /\{ label: t\.openAlbum, run: onOpen \}/u);
  assert.match(appSource, /label: t\.goToArtist/u);
  assert.match(appSource, /album\.queueable !== false/u);
  assert.match(appSource, /function ArtistPage\(/u);
  assert.match(appSource, /sonante-remote-open-artist/u);
  assert.match(appSource, /getCurrentNavigation\(media\)/u);
  assert.match(appSource, /album\.artistRefs\?\.\[0\]/u);
});

test("collection tabs keep full labels in their own horizontal scroll area", () => {
  assert.match(appSource, /\["albums", "artists", "genres", "folders", "years"\]/u);
  assert.match(styles, /\.catalog-tabs\s*\{[^}]*overflow-x:\s*auto/u);
  assert.match(styles, /\.catalog-tabs button\s*\{[^}]*flex:\s*0 0 auto;[^}]*white-space:\s*nowrap/u);
  assert.match(styles, /\.catalog-tabs\s*\{[^}]*max-width:\s*100%;[^}]*min-width:\s*0/u);
});

test("SACD feedback uses the Remote request and confirmed media identity", () => {
  const bridge = readFileSync(new URL("../src-tauri/src/remote_bridge.rs", import.meta.url), "utf8");
  const http = readFileSync(new URL("../src-tauri/src/remote_http.rs", import.meta.url), "utf8");
  assert.match(bridge, /preparation: remote_sacd_stereo_playable\(album\)\.then\(\|\| "sacd"/u);
  assert.match(bridge, /expected_sacd_media_key\(track, play_index\)/u);
  assert.match(http, /"accepted":true,"media":media/u);
  assert.match(appSource, /\}, 400\)/u);
  assert.match(appSource, /type: "snapshot"[\s\S]*?media: snapshot\.media[\s\S]*?available: snapshot\.available/u);
  assert.match(appSource, /transitionSacdPlaybackFeedback/u);
});

test("Now Playing keeps opt-in development grid diagnostics and distinct presentations", () => {
  assert.match(appSource, /sonante\.remote\.layoutDiagnostics/u);
  assert.match(appSource, /import\.meta as ImportMeta & \{ env: \{ DEV: boolean \} \}\)\.env\.DEV/u);
  assert.match(appSource, /sonanteRemoteLayoutDiagnostics/u);
  assert.match(appSource, /gridTemplateColumns: style\.gridTemplateColumns, gridAutoColumns: style\.gridAutoColumns/u);
  assert.doesNotMatch(appSource, /window\.innerWidth|copyNowPlayingLayout|layout-diagnostic-copy|ClipboardCopy/u);
  assert.doesNotMatch(styles, /layout-diagnostic-copy/u);
  assert.match(styles, /grid-template-columns:\s*minmax\(0,\s*1fr\)/u);
  assert.match(styles, /\.app-shell > \.topbar,[\s\S]*?\.app-shell > \.main-content,[\s\S]*?\.app-shell > \.remote-dock\s*\{[^}]*min-width:\s*0;[^}]*max-width:\s*100%;/u);
  assert.match(styles, /\.screen-heading \{[^}]*flex:\s*1 1 auto;[^}]*min-width:\s*0/u);
  assert.match(styles, /\.screen-heading h1 \{ flex:\s*1 1 0; \}/u);
  assert.match(styles, /\.track-title-row h2 \{ flex:\s*1 1 0; min-width:\s*0/u);
  assert.doesNotMatch(styles, /\.track-favorite\b/u, "Now Playing has no per-track favorite control");
  assert.match(appSource, /className=\{"cover-action cover-favorite"/u, "favorites are attached to album artwork actions");
  assert.match(appSource, /onFavorite\(album\.id, !album\.favorite\)/u, "the album identity is passed to the favorite action");
  assert.match(styles, /\.now-view\.layout-cover \.album-art \{ aspect-ratio: 1/u);
  assert.match(styles, /\.now-view\.layout-poster \.art-slot::after/u);
  assert.match(styles, /\.now-view\.layout-poster \.track-info \{[^}]*text-align:\s*left/u);
  assert.match(styles, /\.timeline \{[^}]*grid-template-columns:\s*minmax\(0,\s*1fr\)[^}]*min-width:\s*0/u);
  assert.match(styles, /\.timeline > input\[type="range"\][\s\S]*?width:\s*100%;[\s\S]*?min-width:\s*0;[\s\S]*?max-width:\s*100%;[\s\S]*?margin:\s*0;[\s\S]*?padding:\s*0;/u);
  assert.match(styles, /\.time-labels \{[^}]*width:\s*100%;[^}]*min-width:\s*0;[^}]*max-width:\s*100%/u);
  assert.match(styles, /\.now-view > \* \{ min-width:\s*0; max-width:\s*100%; box-sizing:\s*border-box; \}/u);
  assert.match(styles, /\.controller\.now-controller \{[\s\S]*?grid-template-columns:\s*minmax\(0,\s*1fr\);[\s\S]*?min-width:\s*0;[\s\S]*?box-sizing:\s*border-box/u);
  assert.match(styles, /\.transport \{[\s\S]*?width:\s*100%;[\s\S]*?min-width:\s*0;[\s\S]*?box-sizing:\s*border-box;[\s\S]*?padding-inline:\s*var\(--gutter\);/u);
  assert.match(styles, /\.volume-control \{ width:\s*100%; min-width:\s*0; max-width:\s*100%; box-sizing:\s*border-box; \}/u);
  assert.match(styles, /\.volume-control input \{ flex:\s*1 1 0; width:\s*0; min-width:\s*0; max-width:\s*100%/u);
  assert.match(styles, /\.now-view\.layout-poster \.track-info \{[^}]*margin:\s*-36px 18px 0/u);
  assert.match(styles, /\.now-view\.layout-cover \.art-slot \{ width:\s*min\(100%, clamp\(224px, 42dvh, 420px\)\)/u);
});

test("Now Playing layouts share an inset control region sized inside the viewport", () => {
  assert.match(styles, /\.transport \{[\s\S]*?width:\s*100%;[\s\S]*?min-width:\s*0;[\s\S]*?max-width:\s*100%;[\s\S]*?box-sizing:\s*border-box;[\s\S]*?padding-inline:\s*var\(--gutter\);/u);
  assert.doesNotMatch(styles, /\.now-view\.layout-(?:cover|poster) \.transport \{[^}]*margin-inline/u);
  assert.match(styles, /\.now-view \{[\s\S]*?width:\s*100%;[\s\S]*?min-width:\s*0;[\s\S]*?max-width:\s*560px/u);
  assert.match(styles, /\.now-view\.layout-poster \{[\s\S]*?width:\s*100%;[\s\S]*?max-width:\s*100%;/u);
  assert.match(styles, /\.now-view\.layout-poster \.art-slot::after \{ position:\s*absolute; inset:\s*0/u);
  assert.match(styles, /\.now-view\.layout-poster \.track-info \{[^}]*margin:\s*-36px 18px 0/u);
  assert.equal((appSource.match(/function SeekSlider\(/gu) || []).length, 1, "both compositions use one seek component");
  assert.equal((appSource.match(/<div className="transport">/gu) || []).length, 1, "both compositions use one transport component");
});

test("outer Remote grid children are constrained by its single explicit column", () => {
  assert.match(styles, /\.app-shell\s*\{[^}]*grid-template-columns:\s*minmax\(0,\s*1fr\);[^}]*grid-template-rows:\s*auto minmax\(0,\s*1fr\) auto/u);
  assert.match(styles, /\.app-shell\.android-remote\s*\{[^}]*padding-top:\s*0/u);
  assert.match(styles, /\.app-shell > \.topbar,[\s\S]*?\.app-shell > \.main-content,[\s\S]*?\.app-shell > \.remote-dock\s*\{[^}]*width:\s*100%;[^}]*min-width:\s*0;[^}]*max-width:\s*100%;[^}]*box-sizing:\s*border-box/u);
});

test("Local collection library choices use one selector and scope folder browsing", () => {
  const bridge = readFileSync(new URL("../src-tauri/src/remote_bridge.rs", import.meta.url), "utf8");
  assert.match(appSource, /function LibrarySelector\(/u);
  assert.match(appSource, /allLibraries:\s*"All libraries"/u);
  assert.match(appSource, /allLibraries:\s*"Todas as bibliotecas"/u);
  assert.match(appSource, /const localLibraries = sources\.filter\(\(item\) => item\.id\.startsWith\("sqlite-"\)\)/u);
  assert.match(appSource, /includeAll[\s\S]*?allLabel=\{t\.allLibraries\}/u);
  assert.match(appSource, /client\.getLocalFolders\(folderTrail\.at\(-1\)\?\.id, offset, signal, id\)/u);
  assert.match(appSource, /client\.getLibraryAlbums\(id, albumOffset, signal/u);
  assert.match(bridge, /validate_local_source_available\(&library, source_key\.as_deref\(\)\)/u);
  assert.match(bridge, /validate_local_source_available\(&library, Some\(&source\)\)/u);
});

test("Remote source labels follow the Desktop Subsonic abstraction but retain Navidrome ids", () => {
  const bridge = readFileSync(new URL("../src-tauri/src/remote_bridge.rs", import.meta.url), "utf8");
  assert.match(appSource, /No Subsonic favorites/u);
  assert.doesNotMatch(appSource, /Navidrome favorites|favorite tracks in Navidrome|<h2>Navidrome/u);
  // Subsonic and Jellyfin share one path; each keeps one id and one label in the list of sources and in its albums.
  const servers = readFileSync(new URL("../src-tauri/src/remote_bridge/servers.rs", import.meta.url), "utf8");
  const names = (name) => new Map([...servers.matchAll(new RegExp(`fn ${name}\\(self\\)[^{]*\\{ match self \\{([^}]*)\\}`, "gu"))]
    .flatMap(([, arms]) => [...arms.matchAll(/Self::(\w+) => ("[^"]*")/gu)].map(([, kind, value]) => [kind, JSON.parse(value)])));
  assert.deepEqual([...names("id")], [["Subsonic", "navidrome"], ["Jellyfin", "jellyfin"]]);
  assert.deepEqual([...names("label")], [["Subsonic", "Subsonic"], ["Jellyfin", "Jellyfin"]]);
  assert.match(bridge, /items\.push\(serde_json::json!\(\{"id": server\.id\(\), "name": server\.label\(\), "trackCount": null,/u);
  assert.match(servers, /source_id: Some\(self\.id\(\)\.into\(\)\),\s*source_name: Some\(self\.label\(\)\.into\(\)\)/u);
});

test("settings use one equipment row and one Signal Path row without a scrolling header overlap", () => {
  assert.match(appSource, /row\(Server, t\.serverName[\s\S]*?setDialog\("connection"\)/u);
  assert.doesNotMatch(appSource, /row\(Info, t\.connectionDetails/u);
  assert.equal((appSource.match(/row\(AudioLines, t\.signalPath/g) || []).length, 1);
  assert.doesNotMatch(appSource, /row\(AudioLines, t\.essentialAudio/u);
  assert.match(appSource, /layout: "Player layout"/u);
  assert.match(appSource, /layout: "Layout do player"/u);
  assert.match(styles, /\.main-content\s*\{[^}]*overflow-y:\s*auto/u);
  assert.doesNotMatch(styles, /\.topbar\s*\{[^}]*position:\s*(?:fixed|sticky)/u);
});

test("state restoration does not reset the Remote route and unauthorized state clears the session", () => {
  assert.match(appSource, /setSnapshot\(next\);\s*setOffline\(false\);\s*setConnection\("connected"\)/u);
  assert.match(appSource, /if \(code === "unauthorized"\) stopSession\(code\)/u);
  assert.match(appSource, /stateFailureCount\.current >= 3|remoteConnectionFailureState\(stateFailureCount\.current\)/u);
});

test("Screen selection has a separate path from navigation and playback", () => {
  const remote = readFileSync("src-tauri/remote-web-ui/src/App.tsx", "utf8");
  const desktop = readFileSync("src/App.tsx", "utf8");
  const bridge = readFileSync("src-tauri/src/remote_bridge.rs", "utf8");
  const screen = remote.split("const sendScreen =")[1].split("const addToQueue")[0];
  assert.match(screen, /sendControl\(\{ action: "screen_layout", layout, revision, intent, \.\.\.\(model \? \{ model \} : \{\}\) \}/);
  assert.doesNotMatch(screen, /runPlaybackAction|setSnapshot|setView/);
  const navigation = remote.split("const openDestination =")[1].split("const changeLayout")[0];
  assert.doesNotMatch(navigation, /sendControl|chooseScreen/);
  assert.match(remote, /onClick=\{\(\) => setScreenOverlayOpen\(true\)\}/u);
  assert.match(remote, /navigateFromDrawer\("screen"\)/u);
  assert.match(remote, /if \(screenOverlayOpen\) \{ setScreenOverlayOpen\(false\); return true; \}/u);
  assert.match(desktop, /screenRevision.current !== revision\) return/);
  assert.match(desktop, /publish_appliance_screen/);
  // One place keeps the drawings: the screen draws it, publishes it and takes the phone's choice into it.
  assert.match(desktop, /vu: vuModel, spectrum: spectrumModel,/u);
  assert.match(desktop, /chooseApplianceInstrument\(layout, model\)/u);
  assert.match(desktop, /vuModel=\{vuModel\} spectrumModel=\{spectrumModel\} onChooseInstrument=\{chooseApplianceInstrument\}/u);
  assert.match(desktop, /screenListening, screenRequest, vuModel, spectrumModel\]\);/u);
  const dispatch = bridge.split("if let Command::ScreenLayout")[1].split("transactions.operations.reject_playback")[0];
  assert.match(dispatch, /authorized_effect/);
  assert.doesNotMatch(dispatch, /AudioState|Volume|\.play\(/);
});

test("Screen reconciles confirmed results without exposing playback errors", () => {
  const remote = readFileSync("src-tauri/remote-web-ui/src/App.tsx", "utf8");
  assert.match(remote, /view === "screen" \? null : errorText\(locale, remoteError, errorScope\)/);
  assert.match(remote, /screen\.confirmation === screenNotice\?\.intent\) setScreenNotice\(null\)/);
  assert.match(remote, /if \(!active\?\.outcome .*\) return/);
  assert.match(remote, /screen_changed: "screenConflict"/);
  assert.match(remote, /changed: "errorChanged"/);
});

test("the Android header opens the device picker and Screen shows only confirmed selections", () => {
  const remote = readFileSync("src-tauri/remote-web-ui/src/App.tsx", "utf8");
  const paired = remote.split('className={`topbar paired')[1].split('className="topbar pairing-header"')[0];
  assert.match(paired, /androidRemote \? <a [^>]*href="\/remote\/select-server"/);
  const screen = remote.split("function ScreenControls(")[1].split("function SourcesPanel(")[0];
  assert.doesNotMatch(screen, /screenOther/u);
  assert.match(screen, /aria-pressed=\{snapshot\?\.screen\?\.layout === layout\}/u);
  assert.match(remote, /screen-backdrop/u);
  assert.match(remote, /onClick=\{\(event\) => event\.stopPropagation\(\)\}/u);
});

test("Remote audio controls are separate from the informational Signal Path", () => {
  assert.match(appSource, /view === "equalizer" \? \([\s\S]*?showControls/u);
  assert.match(appSource, /view === "audio" \? \([\s\S]*?showControls=\{false\}/u);
  assert.match(appSource, /onShortcutsChange/);
  assert.match(appSource, /sonante\.remote\.home-shortcuts\.v1/u);
});

test("audio controls use confirmed backend data and never send screen or playback commands", () => {
  const source = readFileSync("src-tauri/remote-web-ui/src/App.tsx", "utf8");
  const audio = source.split("function AudioPanel(")[1].split("function SourcesPanel(")[0];
  assert.match(audio, /await client.sendControl\(command, requestId\(\)\)/);
  assert.match(audio, /if \(commandRef.current\) return/);
  assert.match(audio, /setInfo\(value\)/);
  assert.match(audio, /snapshot\?\.state === "play"/);
  assert.doesNotMatch(audio, /screen_layout|action: "play"|action: "volume"|setView/);
});

test("small icons and the five collection tabs can be touched and read on a narrow phone", () => {
  const css = readFileSync(new URL("../src-tauri/remote-web-ui/src/styles.css", import.meta.url), "utf8");
  // Measured in a 320 px page: these icons answered in 40 px or less and the fifth tab was out of sight.
  assert.match(css, /\.topbar\.paired :is\(\.header-icon, \.connection-indicator\)::after,[^{]*\{ content: ""; position: absolute; inset: -2px; \}/u);
  assert.match(css, /@media \(max-width: 380px\) \{[^@]*\.catalog-tabs button \{ padding-inline: 4px; min-width: max\(44px, max-content\); \}/u);
});
