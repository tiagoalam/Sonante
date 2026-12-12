import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import ts from 'typescript';
import React from 'react';
import * as jsx from 'react/jsx-runtime';
import * as icons from 'lucide-react';
import { renderToStaticMarkup } from 'react-dom/server';
function compile(file,deps={}){const exports={};new Function('require','exports',ts.transpileModule(readFileSync(new URL('../src/'+file,import.meta.url),'utf8'),{fileName:file,compilerOptions:{jsx:ts.JsxEmit.ReactJSX,target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS}}).outputText)(name=>{assert.ok(name in deps,name);return deps[name]},exports);return exports;}
const {createExperimentalSessionObserver}=compile('utils/experimentalFeatures.ts',{'./usageMode.ts':compile('utils/usageMode.ts')});
const deferred=()=>{let resolve,reject;const promise=new Promise((yes,no)=>{resolve=yes;reject=no});return{promise,resolve,reject}};

test('ordinary playback never loads session code or reads progress when the option is off',async()=>{let loads=0;const observer=createExperimentalSessionObserver(async()=>{loads++;throw Error('must not load')});for(let i=0;i<20;i++)await observer.update(false,{state:'play'});observer.dispose();assert.equal(loads,0)});
test('enabled progress shares one lazy load, processes only the latest pending status, and stops without changing saved sessions or audio',async()=>{const hold=deferred(),calls=[];let loads=0;const observer=createExperimentalSessionObserver(()=>{loads++;return hold.promise});const a=observer.update(true,{position:1}),b=observer.update(true,{position:2});hold.resolve({observeSessionProgress:async status=>calls.push(['observe',status.position]),suspendSessionProgress:()=>calls.push(['suspend'])});await Promise.all([a,b]);assert.equal(loads,1);assert.deepEqual(calls,[['observe',2]]);await observer.update(false,{position:3});assert.deepEqual(calls.at(-1),['suspend']);await observer.update(false,{position:4});assert.equal(calls.some(c=>c[1]===3||c[1]===4),false);await observer.update(true,{position:5});assert.equal(loads,1);assert.deepEqual(calls.at(-1),['observe',5]);observer.dispose();assert.deepEqual(calls.at(-1),['suspend'])});
test('disabling or disposing fences a late import before it can observe or persist progress',async()=>{for(const dispose of [false,true]){const hold=deferred(),calls=[],observer=createExperimentalSessionObserver(()=>hold.promise),pending=observer.update(true,{state:'play'});if(dispose)observer.dispose();else await observer.update(false,{});hold.resolve({observeSessionProgress:async()=>calls.push('observe'),suspendSessionProgress:()=>calls.push('suspend')});await pending;assert.deepEqual(calls,['suspend'])}});
test('a failed optional load does not retry on every status poll, and an explicit re-enable can retry',async()=>{let loads=0;const observer=createExperimentalSessionObserver(async()=>{loads++;throw Error('unavailable')});await observer.update(true,{});await observer.update(true,{});assert.equal(loads,1);await observer.update(false,{});await observer.update(true,{});assert.equal(loads,2);observer.dispose()});
const text=tree=>Array.isArray(tree)?tree.map(text).join(''):typeof tree==='string'?tree:text(tree?.props?.children??[]);
function ui(){const dictionary=JSON.parse(readFileSync(new URL('../src/locales/pt-BR.json',import.meta.url),'utf8')),t=key=>key.split('.').reduce((v,p)=>v?.[p],dictionary)??key;const shared={react:React,'react/jsx-runtime':jsx,'lucide-react':icons,'react-i18next':{useTranslation:()=>({t})}};const features=compile('components/ExperimentalFeatures.tsx',shared),availability=compile('utils/albumEditionAvailability.ts',{}),button=compile('components/AlbumEditionsButton.tsx',{...shared,'./ExperimentalFeatures':features,'../utils/albumEditions':{validEditionAnchor:()=>true,openAlbumEditions(){}},'../utils/albumEditionAvailability':availability});return{...features,...availability,...button,t};}
test('album editions action requires a verified alternative and retains the Beta label',()=>{
 const f=ui(), album={title:'Album', artist:'Artist', source:'local', albumId:'album-1'};
 const render=()=>renderToStaticMarkup(React.createElement(f.AlbumEditionsButton,{album,source:album.source,albumId:album.albumId}));
 assert.equal(render(),'');
 const context={};
 f.activateEditionAvailability('local',context);
 f.publishVerifiedEditionAvailability('local',context,['album-1']);
 assert.match(render(),/Ver edições/);
 assert.match(render(),/Beta/);
});
test('SQLite Local Doctor and tag editing retain catalog and SACD protections',()=>{
 const source=readFileSync(new URL('../src/components/LocalBrowserView.tsx',import.meta.url),'utf8');
 assert.match(source,/sqliteBacked && !selectedAlbumIsSacd && <button[\s\S]*?canDiagnoseAlbum/);
 assert.match(source,/sqliteBacked && sqliteTagEditorEarlyAccessEnabled && !selectedAlbumIsSacd && <button[\s\S]*?openMetadataEditor/);
});
test('App exposes sessions and editions and keeps the session engine deferred until setup',()=>{
 const source=readFileSync(new URL('../src/App.tsx',import.meta.url),'utf8');
 assert.match(source,/centralSection === "editions" \? \([\s\S]*?<AlbumEditionsView/);
 assert.match(source,/centralSection === "sessions" \? \([\s\S]*?<ListeningSessionsView/);
 assert.match(source,/sessionProgress.update\(Boolean\(config && !config.first_run\)/);
 assert.match(source,/import\('\.\/utils\/listeningSessionProgress'\)/);
 assert.doesNotMatch(source,/experimentalFeaturesEnabled|fullModeEnabled/);
});
test('global playback and search shortcuts remain active in SQLite mode',()=>{const source=readFileSync(new URL('../src/App.tsx',import.meta.url),'utf8'),start=source.indexOf('const handleKeyDown = (e: KeyboardEvent) => {'),end=source.indexOf('window.addEventListener("keydown", handleKeyDown)',start);assert.ok(start>0&&end>start);const handler=source.slice(start,end);assert.doesNotMatch(handler,/sqlite-experimental/);assert.match(handler,/audioService\.togglePlay\(\)/);assert.match(handler,/audioService\.next\(\)/);assert.match(handler,/audioService\.previous\(\)/);assert.match(handler,/sonante:focus-unified-search/)})
