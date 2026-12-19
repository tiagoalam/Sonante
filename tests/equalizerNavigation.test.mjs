import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import ts from 'typescript';
import {createMainSectionPreference, disabledAutoEqFallback, initialMediaSource} from '../src/utils/appBootstrap.ts';
import {finishAudioModeRequest} from '../src/utils/audioModeRequest.ts';

const source=readFileSync(new URL('../src/App.tsx',import.meta.url),'utf8');
const ast=ts.createSourceFile('App.tsx',source,ts.ScriptTarget.Latest,true,ts.ScriptKind.TSX);
const walk=fn=>{const visit=n=>{fn(n);ts.forEachChild(n,visit)};visit(ast)};
function expression(name){let value;walk(n=>{if(ts.isVariableDeclaration(n)&&n.name.getText(ast)===name)value=n.initializer.getText(ast)});assert.ok(value,name);return value;}
function navItem(label){let item;walk(n=>{
 if(ts.isJsxSelfClosingElement(n)&&n.tagName.getText(ast)==='SidebarNavItem'
  &&n.attributes.properties.some(p=>p.name?.getText(ast)==='label'&&p.initializer?.getText(ast)===`{t("${label}")}`))item=n;
 });return item;
}

test('sidebar utilities put Equalizer before Preferences without changing route availability',()=>{
 const start=source.indexOf('<nav aria-label={t("sidebar.utilitiesGroup")}');
 const end=source.indexOf('</nav>',start);
 assert.ok(start>=0&&end>start);
 const utilities=source.slice(start,end);
 assert.equal(utilities.includes('autoeq.title'),false,'AutoEQ is an internal Equalizer tab, not a sidebar entry');
 assert.ok(utilities.indexOf('equalizer.title')<utilities.indexOf('sidebar.preferences'));
 assert.ok(utilities.indexOf('sidebar.preferences')<utilities.indexOf('sidebar.about'));
 assert.doesNotMatch(utilities,/<KeyboardShortcutsHelp\s*\/>/);
 const item=navItem('equalizer.title');assert.ok(item);
 assert.match(item.attributes.properties.map(p=>p.getText(ast)).join(' '),/sourceEnabled=\{equalizerActive \|\| Boolean\(coordinatedAudio\)\}/);
});

test('Equalizer remains an independent sidebar route and legacy stored route restores it',()=>{
 const item=navItem('equalizer.title');assert.ok(item);
 assert.equal(navItem('settings.pages.audio'),undefined);
 const saved=[],published=[];
 const preference=createMainSectionPreference(section=>published.push(section),()=>({getItem:()=>"equalizer",setItem:(_key,value)=>saved.push(value)}),undefined,initialMediaSource);
 preference.restore({first_run:false,plex_token:'fixture',usage_mode:'full'});
 assert.equal(published.at(-1),'equalizer');assert.deepEqual(saved,[]);
 preference.navigate('equalizer');assert.equal(published.at(-1),'equalizer');assert.deepEqual(saved,['equalizer']);
});

test('Equalizer shows one manual page and legacy AutoEQ navigation falls back to it',()=>{
 assert.equal(navItem('autoeq.title'),undefined);
 assert.doesNotMatch(source,/role="tablist"|autoeq-tab|AutoEqView|OpraCatalogBrowser|data-autoeq-page/);
 assert.doesNotMatch(readFileSync(new URL('../src/components/deferredViews.tsx',import.meta.url),'utf8'),/AutoEqView|OpraCatalogBrowser/);
 assert.match(source,/const showManualEqualizer = mediaSource === "equalizer" \|\| mediaSource === "autoeq"/);
 const saved=[],published=[];
 const preference=createMainSectionPreference(section=>published.push(section),()=>({getItem:()=>"autoeq",setItem:(_key,value)=>saved.push(value)}),undefined,initialMediaSource);
 preference.restore({first_run:false,plex_token:'fixture',usage_mode:'full'});
 assert.equal(published.at(-1),'autoeq');assert.deepEqual(saved,[]);
 preference.navigate('autoeq');assert.equal(published.at(-1),'autoeq');assert.deepEqual(saved,['autoeq']);
 assert.match(source,/mediaSource === "equalizer" \|\| mediaSource === "autoeq"/);
 assert.match(source,/!showManualEqualizer \? "hidden"/);
});

test("Equalizer retains its manual page independently of the legacy preferences", () => {
 assert.doesNotMatch(source,/AutoEqView|OpraCatalogBrowser|opra_catalog|fullModeEnabled|experimentalFeaturesEnabled/);
});
test('Equalizer navigation remembers the source page and stays clickable while EQ is off',()=>{
 const item=navItem('equalizer.title');assert.ok(item);
 const attrs=Object.fromEntries(item.attributes.properties.map(p=>[p.name.getText(ast),p.initializer?.getText(ast)]));
 assert.match(attrs.sourceEnabled,/equalizerActive/);
 const click=item.attributes.properties.find(p=>p.name?.getText(ast)==='onClick').initializer.expression.getText(ast);
 const code=ts.transpileModule(`const open=${click}; open();`,{compilerOptions:{target:ts.ScriptTarget.ES2020}}).outputText;
 const events=[],ref={current:'local'};
 new Function('mediaSource','eqReturnSectionRef','resetAllNavigation','mainSectionPreference',code)('favorites',ref,()=>events.push('reset'),{navigate:section=>events.push(section)});
 assert.equal(ref.current,'favorites');assert.deepEqual(events,['reset','equalizer']);
 const html=source;
 assert.match(html,/sourceEnabled=\{equalizerActive \|\| Boolean\(coordinatedAudio\)\}/);assert.match(html,/data-equalizer-disabled/);
});

test('legacy inactive Equalizer links to settings; coordinated mode can open the editor before activating',()=>{
 assert.match(source,/\{equalizerActive \|\| coordinatedAudio[\s\S]*?<EqualizerView/);
 assert.match(source,/configuredSignalRoute\(config\)\?\.mode === "direct"[\s\S]*?equalizer\.disabledExclusive/);
 const button=Array.from(source.matchAll(/setSettingsInitialPage\("audio"\); setShowSettings\(true\)/g));
 assert.ok(button.length>=1);
 assert.doesNotMatch(source,/label=\{t\("settings\.pages\.audio"\)\}/);
 assert.match(source,/active=\{mediaSource === "equalizer" \|\| mediaSource === "autoeq"\} sourceEnabled=\{equalizerActive \|\| Boolean\(coordinatedAudio\)\}/);
 assert.match(source,/mediaSource === "equalizer" \|\| mediaSource === "autoeq" \? "hidden"/);
 assert.equal(expression('equalizerActive'),'equalizerIsActive(playbackStatus.shared_dsp, playbackStatus.audio_route)');
});

test('Equalizer goes directly to Local even when Local is the hidden return section',()=>{
 const handler=expression('navigateLocalSubview');
 const code=ts.transpileModule(`const navigate=${handler}; navigate("browser");`,{compilerOptions:{target:ts.ScriptTarget.ES2020}}).outputText;
 for(const equalizerActive of [true,false]){
  const events=[];
  new Function('playerTarget','mediaSource','centralSection','setLocalSubview','changePlayerLocalSubview','resetAllNavigation','mainSectionPreference',code)(
   null,'equalizer','local',view=>events.push(['subview',view]),view=>events.push(['player-subview',view]),()=>events.push(['reset']),{navigate:section=>events.push(['section',section])});
  assert.deepEqual(events,[['subview','browser'],['reset'],['section','local']],
   `Local navigation must leave the Equalizer page whether the editor is ${equalizerActive?'active':'inactive'}`);
 }
 assert.match(source,/if \(!playerTarget && mediaSource === "local"\)/);
 assert.doesNotMatch(handler,/audioService|configService|saveConfig/);
});

test('Equalizer can return to the previous section after opening from navigation',()=>{
 const item=navItem('equalizer.title');assert.ok(item);
 const click=item.attributes.properties.find(p=>p.name?.getText(ast)==='onClick').initializer.expression.getText(ast);
 const code=ts.transpileModule(`const open=${click}; open();`,{compilerOptions:{target:ts.ScriptTarget.ES2020}}).outputText;
 const events=[],ref={current:'radio'};
 new Function('mediaSource','eqReturnSectionRef','resetAllNavigation','mainSectionPreference',code)('local',ref,()=>events.push('reset'),{navigate:section=>events.push(section)});
 assert.equal(ref.current,'local');assert.deepEqual(events,['reset','equalizer']);
 let leave;
 walk(node => {
  if (ts.isJsxSelfClosingElement(node) && node.tagName.getText(ast)==='EqualizerView') {
   leave=node.attributes.properties.find(prop=>prop.name?.getText(ast)==='onReturn')?.initializer.expression.getText(ast);
  }
 });
 assert.ok(leave);
 const returnCode=ts.transpileModule(`(${leave})();`,{compilerOptions:{target:ts.ScriptTarget.ES2020}}).outputText;
 for (const mode of ['desktop','appliance']) {
  const result=[];
  new Function('mainSectionPreference','eqReturnSectionRef','interfaceMode','setAppliancePage',returnCode)(
   {navigate:section=>result.push(section)},ref,mode,page=>result.push(page));
  assert.deepEqual(result,mode==='desktop'?['local']:['local','home']);
 }
 const equalizer=readFileSync(new URL('../src/components/EqualizerView.tsx',import.meta.url),'utf8');
 assert.match(equalizer,/onReturn\&&<button[^>]+className="eq-return/);
 assert.match(equalizer,/t\('equalizer\.return'\)/);
});

test('legacy AutoEQ route only exposes the existing manual page and does not load catalog UI',()=>{
 assert.match(source,/\(mediaSource === "equalizer" \|\| mediaSource === "autoeq"\)/);
 assert.match(source,/data-equalizer-page/);
 assert.doesNotMatch(source,/data-autoeq-page|AutoEqView|OpraCatalogBrowser/);
 assert.match(source,/active=\{mediaSource === "equalizer" \|\| mediaSource === "autoeq"\} sourceEnabled=\{equalizerActive \|\| Boolean\(coordinatedAudio\)\}/);
 const equalizer=readFileSync(new URL('../src/components/EqualizerView.tsx',import.meta.url),'utf8');
 assert.doesNotMatch(equalizer,/OpraCatalogBrowser|apply_equalizer/);
});

test("mode requests reject a concurrent touch and read back actual backend state on failure", async () => {
  const code = ts.transpileModule(`return (${expression("requestAudioMode")});`, {
    compilerOptions: { target: ts.ScriptTarget.ES2020 },
  }).outputText;
  const events = [];
  const coordinated = { confirmed: "direct" };
  const busy = { current: false };
  let complete;
  const inFlight = new Promise((_, reject) => { complete = reject; });
  const request = new Function(
    "coordinatedAudio", "audioModeBusy", "audioModeBusyRef", "configSaveInProgressRef",
    "setAudioModeRequest", "setAudioModeError", "equalizerService", "window", "t",
    "logError", "audioModeFailureKey", "refreshAudioModeConfig", "refreshAudioStatusRef",
    "finishAudioModeRequest", "setSettingsInitialPage", "setShowSettings", "showSettings", "switchDirectOperationally", "routeRecoveryOpen", "operationalModeBusy", code,
  )(coordinated, false, busy, { current: false },
    mode => events.push(["pending", mode]), error => events.push(["error", error]),
    { coordinateMode: mode => { events.push(["invoke", mode]); return inFlight; } },
    {}, key => key, () => {}, () => "audioExperience.coordinated.failed",
    async () => events.push(["config"]), { current: async () => events.push(["status", "direct"]) },
    finishAudioModeRequest, page => events.push(["settings-page", page]), open => events.push(["settings-open", open]),
    false, async () => events.push(["direct-operational"]), false, false);
  const first = request("equalizer");
  await request("direct");
  await request("equalizer");
  assert.equal(busy.current, true);
  assert.deepEqual(events, [["pending", "equalizer"], ["error", null], ["invoke", "equalizer"]]);
  complete("failure");
  await first;
  assert.equal(busy.current, false);
  assert.deepEqual(events.slice(3), [
    ["error", "audioExperience.coordinated.failed"], ["pending", null], ["config"], ["status", "direct"],
  ]);

  // AUDIO-RELIABILITY-04A: Direct is requested operationally, never through Preferences.
  const before = events.length;
  await request("direct");
  assert.equal(events.length, before, "already Direct: nothing to do");
  coordinated.confirmed = "equalizer";
  await request("direct");
  assert.deepEqual(events.slice(before), [["direct-operational"]]);
});

test("Equalizer selection issues a single request without a DSD consent dialog", async () => {
  const code = ts.transpileModule(`return (${expression("requestAudioMode")});`, {
    compilerOptions: { target: ts.ScriptTarget.ES2020 },
  }).outputText;
  for (const reject of [true, false]) {
    const events = [];
    const request = new Function(
      "coordinatedAudio", "audioModeBusy", "audioModeBusyRef", "configSaveInProgressRef",
      "setAudioModeRequest", "setAudioModeError", "equalizerService", "window", "t",
      "logError", "audioModeFailureKey", "refreshAudioModeConfig", "refreshAudioStatusRef",
      "finishAudioModeRequest", "setSettingsInitialPage", "setShowSettings", "showSettings", "switchDirectOperationally", "routeRecoveryOpen", "operationalModeBusy", code,
    )({ confirmed: "direct" }, false, { current: false }, { current: false }, () => {}, () => {},
      { coordinateMode: async (mode, authorized) => {
        events.push([mode, authorized]);
        if (reject) throw "EQ_DSD_CONVERSION_REQUIRES_AUTHORIZATION";
      } },
      { confirm: message => { events.push(message); return true; } }, key => key,
      () => {}, () => {}, async () => {}, { current: async () => {} }, finishAudioModeRequest,
      () => {}, () => {}, false, async () => {}, false, false);
    await request("equalizer");
    assert.deepEqual(events, [
      ["equalizer", undefined],
    ]);
  }
});
