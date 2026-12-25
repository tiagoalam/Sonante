import { remoteSource } from "./support/remoteSource.mjs";
import * as musicSources from "../src/utils/musicSources.ts";
import { passiveTrackSelection } from "./support/passiveQueueInsertion.mjs";
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import React from 'react';
import * as jsx from 'react/jsx-runtime';
import * as icons from 'lucide-react';
import ts from 'typescript';
import i18next from 'i18next';
import { renderToStaticMarkup } from 'react-dom/server';
import * as intents from '../src/utils/playbackIntent.ts';
import * as notices from '../src/utils/queueNotice.ts';
import * as metadata from '../src/utils/queueActions.ts';
import { createLocalSourceReadQueue } from '../src/utils/localSourceReadQueue.ts';
import { localAlbumForMedia } from '../src/utils/playerNavigation.ts';
import { activityWindow, dailyActivity, dailyActivityCounts, summarizeActivity } from '../src/utils/musicInsights.ts';
import { flattenAlbumDiscs } from '../src/utils/localAlbumDiscs.ts';
const read = path => readFileSync(new URL(`../src/${path}`, import.meta.url), 'utf8');
const compile = (path, deps, env = {}) => {
  const exports = {};
  const code = ts.transpileModule(read(path), { fileName: path, compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText;
  new Function('require', 'exports', ...Object.keys(env), code)(id => { if(id==="../utils/musicSources")return musicSources; assert.ok(id in deps, id); return deps[id]; }, exports, ...Object.values(env));
  return exports;
};
const flush = async () => { for (let i = 0; i < 70; i++) await Promise.resolve(); };
const deferred = () => { let resolve, reject; const promise = new Promise((yes, no) => { resolve = yes; reject = no; }); return { promise, resolve, reject }; };
const nodes = (tree, pred) => Array.isArray(tree) ? tree.flatMap(n => nodes(n, pred)) : !tree || typeof tree !== 'object' ? [] : [...(pred(tree) ? [tree] : []), ...nodes(tree.props?.children, pred)];
const text=tree=>tree==null||typeof tree==='boolean'?'':typeof tree==='string'||typeof tree==='number'?String(tree):Array.isArray(tree)?tree.map(text).join(' '):text(tree.props?.children);
const local = (title = 'Synthetic track', path = 'Source/Album/track.flac') => ({ title, artist: 'Synthetic artist', album: 'Synthetic album', media_locator: { kind: 'local', uri: path }, duration: 182 });
const eq = (a,b) => a?.length === b?.length && a.every((v,i) => Object.is(v,b[i]));

let generation = 0;
async function fixture(language = 'en') {
  let current;
  const calls = [], errors = [], events = new Map(), doc = { body: {}, activeElement: null };
  const i18n = i18next.createInstance(); await i18n.init({ lng: language, resources: { [language]: { translation: JSON.parse(read(`locales/${language}.json`)) } } });
  intents.configurePlaybackIntents(async () => String(++generation), async token => { if (String(generation) === token) generation++; }, async token => String(generation) === token);
  const hooks = {
    useState(value) { const host = current, n = host.cursor++; const slot = host.slots[n] ??= { value: typeof value === 'function' ? value() : value }; return [slot.value, next => { assert.ok(!host.disposed, 'no post-unmount writes'); slot.value = typeof next === 'function' ? next(slot.value) : next; }]; },
    useRef(value) { return current.slots[current.cursor++] ??= { current: value }; },
    useMemo(fn,deps) { const host = current,n=host.cursor++; if (!eq(host.slots[n]?.deps,deps))host.slots[n]={deps,value:fn()};return host.slots[n].value; },
    useEffect(fn,deps) { const host=current,n=host.cursor++,old=host.slots[n];if(!eq(old?.deps,deps))host.effects.push(()=>{old?.cleanup?.();host.slots[n]={deps,cleanup:fn()};}); },
  };
  hooks.useLayoutEffect = hooks.useEffect;
  class Harness {
    cursor=0; slots=[]; effects=[]; disposed=false;
    constructor(render) { this.render=render; }
    paint(commit=true) { current=this; this.cursor=0;this.effects=[];this.tree=this.render();current=null;if(commit)this.commit();return this.tree; }
    commit() { this.effects.splice(0).forEach(fn=>fn()); }
    close() { this.slots.forEach(slot=>slot?.cleanup?.());this.disposed=true; }
  }
  const win = { innerWidth: 600, innerHeight: 400, addEventListener: (name,fn) => events.set(name,fn), removeEventListener: name => events.delete(name) };
  const audioService = { enqueueTracks: async (...args) => { calls.push(args); return args[0].length; } };
  const { useQueueInsertion } = compile('components/QueueInsertionMenu.tsx', {
    react: { ...React,...hooks }, 'react/jsx-runtime': jsx, 'react-dom': { createPortal: tree => tree }, 'lucide-react': icons,
    'react-i18next': { useTranslation: () => ({ t:i18n.t.bind(i18n) }) }, '../utils/playbackIntent': intents,
    '../services/audio': { audioService }, '../utils/frontendDiagnostics': { logError: (...args) => errors.push(args) }, '../utils/queueNotice': notices,
  }, { window: win, document: doc });
  notices.queueNotice.reset();
  const { QueueNotice } = compile('components/QueueNotice.tsx', { react: { ...React, useSyncExternalStore: (_s, snapshot) => snapshot() }, 'react/jsx-runtime': jsx, 'lucide-react': icons,
    'react-i18next': { useTranslation: () => ({ t:i18n.t.bind(i18n) }) }, '../utils/queueNotice': notices });
  const notice = () => renderToStaticMarkup(QueueNotice());
  const f = { notice,context:{},available:true,calls,errors,events,doc,audioService,Harness,react:{...React,...hooks},useQueueInsertion,t:i18n.t.bind(i18n) };
  f.host = new Harness(()=>useQueueInsertion(f.context,f.available));f.paint=()=>f.host.paint();f.paint();
  f.origin={isConnected:true,focused:0,focus(){this.focused++;},querySelector(){return null;},getBoundingClientRect:()=>({left:20,bottom:40})};
  f.event = (x=0,y=0)=>({currentTarget:f.origin,clientX:x,clientY:y,preventDefault(){this.prevented=true;},stopPropagation(){this.stopped=true;}});
  f.open = request => { const event=f.event();f.host.tree.open(event,request);f.paint();assert.equal(event.prevented,true);assert.equal(event.stopped,true);return f.host.tree.menu; };
  f.choose = async action => { const menu=f.host.tree.menu;assert.ok(menu);menu.props.choose(action);await flush();return f.paint(); };
  return f;
}

for (const language of ['en','pt-BR']) test(`queue menu opens without effects, supports all actions and reports only confirmed counts (${language})`,async()=>{
  const f=await fixture(language);let albums=0;const track=local(),full=[track,local('Second disc','Source/Disc2/2.flac')];
  const request={track,album:async()=>{albums++;return full;}};
  const trigger=f.host.tree.trigger(request),event=f.event();trigger.props.onClick(event);f.paint();assert.equal(event.stopped,true);assert.deepEqual(f.calls,[]);assert.equal(albums,0);
  let tree=await f.choose('next');assert.equal(f.calls.length,1);assert.deepEqual(f.calls[0].slice(0,2),[[track],'next']);assert.equal(tree.notice,undefined);assert.match(f.notice(),/role="status"/);assert.ok(f.notice().includes(f.t('queueActions.added',{count:1})));
  f.open(request);await f.choose('end');assert.equal(f.calls[1][1],'end');assert.equal(albums,0);
  f.open(request);tree=await f.choose('album');assert.equal(albums,1);assert.deepEqual(f.calls[2].slice(0,2),[full,'end']);assert.ok(f.notice().includes(f.t('queueActions.added',{count:2})));
  assert.deepEqual(f.errors,[]);f.host.close();
});

test('queue action blocks double submission and drops preparation after navigation, availability loss, unmount or a newer playback intent',async()=>{
  for(const mode of ['double','navigation','availability','unmount','newer','request']) {
    const f=await fixture(),slow=deferred();let current=true,reads=0;
    f.open({track:local(),album:()=>{reads++;return slow.promise;},current:()=>current});
    const menu=f.host.tree.menu;menu.props.choose('album');menu.props.choose('album');await flush();assert.equal(reads,1);assert.equal(f.calls.length,0);
    if(mode==='navigation'){f.context={};f.paint();}
    if(mode==='availability'){f.available=false;f.paint();}
    if(mode==='unmount')f.host.close();
    if(mode==='newer')intents.beginPlaybackIntent();
    if(mode==='request')current=false;
    slow.resolve([local()]);await flush();
    assert.equal(f.calls.length,mode==='double'?1:0,mode);
    if(mode!=='unmount'){const result=f.paint();assert.equal(f.notice().includes('role="status"'),mode==='double',mode);assert.ok(result);f.host.close();}
  }
});

test('late success and failure cannot write feedback after cancellation; unknown album has no effect',async()=>{
  for(const fail of [false,true]){
    const f=await fixture(),pending=deferred();f.audioService.enqueueTracks=async(...args)=>{f.calls.push(args);return pending.promise;};
    f.open({track:local()});const menu=f.host.tree.menu;menu.props.choose('album');await flush();assert.equal(f.calls.length,0);menu.props.choose('end');await flush();assert.equal(f.calls.length,1);
    f.host.close();if(fail)pending.reject('private failure');else pending.resolve(1);await flush();assert.deepEqual(f.errors,[]);
  }
});

test('failures are translated, distinguish uncertain/persistence/receiver outcomes, never retry and hide private diagnostics',async()=>{
  for(const error of ['PLAYBACK_QUEUE_UNCERTAIN','PLAYBACK_PERSISTENCE_FAILED','QUEUE_INSERT_UPNP_ACTIVE','ACK [50@1] /private/source?token=SECRET']){
    const f=await fixture('pt-BR');f.audioService.enqueueTracks=async(...args)=>{f.calls.push(args);throw error;};f.open({track:local()});const result=await f.choose('end');
    assert.equal(f.calls.length,1);assert.equal(result.notice,undefined);const html=f.notice();assert.match(html,/role="alert"/);assert.doesNotMatch(html,/SECRET|ACK|\/private|queueActions\./);
    const key=error==='PLAYBACK_QUEUE_UNCERTAIN'?'uncertain':error==='PLAYBACK_PERSISTENCE_FAILED'?'persistence':error==='QUEUE_INSERT_UPNP_ACTIVE'?'receiver':'failed';assert.ok(html.includes(f.t(`queueActions.${key}`)));assert.equal(f.errors.length,1);f.host.close();
  }
});

test('the floating notice takes no layout space, success expires by itself and a failure stays until closed', async context => {
  context.mock.timers.enable({ apis: ['setTimeout'] });
  const f = await fixture();
  assert.match(f.notice(), /^<div class="relative z-\[70\] h-0 shrink-0"/);
  notices.queueNotice.failed('failed'); notices.queueNotice.added(2);
  context.mock.timers.tick(notices.QUEUE_NOTICE_SUCCESS_MS - 1);
  assert.match(f.notice(), /role="status"/);
  context.mock.timers.tick(1);
  assert.doesNotMatch(f.notice(), /role="status"/);
  context.mock.timers.tick(600000);
  assert.match(f.notice(), /role="alert"/);
  assert.ok(f.notice().includes(f.t('queueActions.dismiss')));
  notices.queueNotice.dismiss();
  assert.doesNotMatch(f.notice(), /role=/);
  assert.equal(read('App.tsx').split('<QueueNotice />').length, 2);
  f.host.close();
});

test('unavailable/stale trigger performs no admission and the menu restores focus, clamps bounds, navigates keys and closes without playback',async()=>{
  const f=await fixture();f.available=false;f.paint();const request={track:local()};assert.equal(f.host.tree.trigger(request).props.disabled,true);assert.equal(f.open(request),null);
  f.available=true;f.paint();assert.equal(f.open({...request,current:()=>false}),null);f.open(request);
  const entry=f.host.tree.menu;const menuHost=new f.Harness(()=>entry.type(entry.props));let menu=menuHost.paint(false);
  const panel=nodes(menu,n=>n.props?.role==='menu')[0],buttons=nodes(panel,n=>n.type==='button');assert.equal(buttons.length,3);assert.equal(buttons[2].props.disabled,true);
  const domButtons=buttons.filter(n=>!n.props.disabled).map(()=>({focus(){f.doc.activeElement=this;}}));
  panel.props.ref.current={getBoundingClientRect:()=>({width:280,height:160}),querySelector:()=>domButtons[0],querySelectorAll:()=>domButtons,contains:()=>false};menuHost.commit();assert.equal(f.doc.activeElement,domButtons[0]);
  let stopped=0,prevented=0;const key=key=>panel.props.onKeyDown({key,currentTarget:panel.props.ref.current,preventDefault(){prevented++;},stopPropagation(){stopped++;}});
  key('ArrowDown');assert.equal(f.doc.activeElement,domButtons[1]);key('ArrowDown');assert.equal(f.doc.activeElement,domButtons[0]);key('End');assert.equal(f.doc.activeElement,domButtons[1]);key('Home');assert.equal(f.doc.activeElement,domButtons[0]);
  key('Escape');assert.equal(stopped,5);assert.equal(prevented,5);assert.equal(f.paint().menu,null);menuHost.close();assert.equal(f.origin.focused,1);assert.equal(f.events.size,0);
  f.open(request);const second=f.host.tree.menu,child=new f.Harness(()=>second.type(second.props));menu=child.paint();const backdrop=menu;const e={target:{},currentTarget:{},stopPropagation(){this.stopped=true;},preventDefault(){this.prevented=true;}};e.target=e.currentTarget;backdrop.props.onMouseDown(e);assert.equal(e.stopped,true);assert.equal(e.prevented,true);assert.equal(f.paint().menu,null);assert.equal(f.calls.length,0);child.close();f.host.close();
});

test('enqueue service passes the explicit token once, bypasses gain/playback preparation and rejects canceled work before IPC',async()=>{
  const calls=[],queue=createLocalSourceReadQueue();let backend=0;intents.configurePlaybackIntents(async()=>String(++backend),async()=>{});
  const {audioService}=compile('services/audio.ts',{
    './config':{ensureDirectOutputChoice:async()=>assert.fail('queue editing cannot authorize gain')},
    '../utils/localCoverBatch':{createLocalCoverBatch:()=>()=>assert.fail('no artwork read')},
    '../utils/localSourceReadQueue':{localSourceReadQueue:queue},'../utils/playbackIntent':{...intents,configurePlaybackIntents(){}},
    '../utils/sqliteExperimentalMode':{isSqliteCatalogEnabled:()=>true},
    '@tauri-apps/api/core':{invoke:async(cmd,args)=>{calls.push([cmd,args]);return 1;}},'../utils/frontendDiagnostics':{diagnosticInvoke:(invoke,...args)=>invoke(...args)},
  });
  const intent=intents.beginPlaybackIntent();assert.equal(await audioService.enqueueTracks([local()],'next',intent),1);assert.deepEqual(calls,[['enqueue_tracks',{tracks:[local()],placement:'next',intent:'1'}]]);
  const slow=deferred();void queue(()=>slow.promise);await flush();const obsolete=intents.beginPlaybackIntent();const pending=audioService.enqueueTracks([local()],'end',obsolete);await flush();intents.beginPlaybackIntent();slow.resolve();await assert.rejects(pending,e=>e==='PLAYBACK_SUPERSEDED');assert.equal(calls.length,1);
});

test('metadata and whole-album loading preserve exact source identities, CUE/disc order and Plex occurrence; ambiguous names are never guessed',async()=>{
  const cue={name:'Movement',path:'Source/Disc1/image.cue/track0001',duration:120},album={id:'a',title:'Synthetic album',artist:'Synthetic artist',folder_path:'Source',discs:[{folder_path:'Source/Disc1/image.cue'}]};
  assert.deepEqual(metadata.localQueueTrack(cue,album).media_locator,{kind:'local',uri:cue.path});
  const plex={title:'Plex track',duration_ms:182000,artist:'Track artist',media_locator:{kind:'plex',server_id:'server',part_key:'/library/parts/1'}};
  assert.equal(metadata.plexQueueTrack(plex).duration,182);assert.equal(metadata.plexQueueTrack(plex).artist,'Track artist');
  const calls=[],snapshot={loaded:true,albums:[album]},disc2={name:'Disc2',path:'Source/Disc2/2.flac'};
  const {loadQueuedAlbum}=compile('utils/queueAlbumLoader.ts',{
    '../services/audio':{audioService:{getLocalAlbums:async()=>{calls.push('index');return snapshot.albums;},getLocalAlbumTracks:async id=>{calls.push(['tracks',id]);return [{disc:{number:1},tracks:[cue]},{disc:{number:2},tracks:[disc2]}];}}},
    '../services/plex':{plexService:{resolvePlayerNavigation:async media=>{calls.push(['resolve',media]);return {navigation:{album:{rating_key:'plex-album'}}};},getAlbumTracks:async id=>{calls.push(['plex-tracks',id]);return [plex];}}},
    '../services/sqliteLibrary':{sqliteLibrary:{albumForTrack:async()=>null}},
    './localAlbumCatalogSession':{localAlbumCatalog:{getSnapshot:()=>snapshot}},'./playerNavigation':{localAlbumForMedia},'./localAlbumDiscs':{flattenAlbumDiscs},'./queueActions':metadata,
  });
  const tracks=await loadQueuedAlbum(metadata.localQueueTrack(cue,album));assert.deepEqual(tracks.map(t=>t.media_locator.uri),[cue.path,disc2.path]);assert.deepEqual(calls,[['tracks','a']]);
  snapshot.albums=[album,{...album,id:'ambiguous'}];await assert.rejects(loadQueuedAlbum(metadata.localQueueTrack(cue)),e=>e==='QUEUE_INSERT_ALBUM_UNAVAILABLE');assert.equal(calls.length,1);
  await loadQueuedAlbum(metadata.plexQueueTrack(plex),7);assert.equal(calls[1][1].queue_index,7);assert.deepEqual(calls[2],['plex-tracks','plex-album']);
  await assert.rejects(loadQueuedAlbum({...local(),media_locator:{kind:'upnp',session_id:'owned'}}),e=>e==='QUEUE_INSERT_ALBUM_UNAVAILABLE');
});

test('real Plex album context menu and ellipsis insert exact ordered album references without invoking row playback',async()=>{
 const f=await fixture();f.host.close();
 const tracks=[{title:'Disc 1',rating_key:'1',duration_ms:182000,media_locator:{kind:'plex',server_id:'server',part_key:'/library/parts/1'}},{title:'Disc 2',rating_key:'2',duration_ms:1000,media_locator:{kind:'plex',server_id:'server',part_key:'/library/parts/2'}}];
 let plays=0;
 const {AlbumView}=compile('components/AlbumView.tsx',{
  './AlbumEditionsButton':{AlbumEditionsButton:()=>null},
  react:f.react,'react/jsx-runtime':jsx,'react-i18next':{useTranslation:()=>({t:f.t})},'lucide-react':icons,
  './TrackSelection':passiveTrackSelection, './QueueInsertionMenu':{useQueueInsertion:f.useQueueInsertion},'../utils/queueActions':metadata,
  '../utils/usePlaybackAttempt':{usePlaybackAttempt:()=>({failure:null,run:async()=>{plays++;}})},'./PlaybackRequestNotice':{PlaybackRequestNotice:()=>null},
  '../utils/frontendDiagnostics':{logError:()=>{}},'../services/plex':{plexService:{getAlbumTracks:async()=>tracks}},
  '../services/audio':{audioService:f.audioService},'../services/favorites':{favoritesService:{getFavorites:async()=>[]}},
  './PlexImage':{PlexImage:()=>null},'./PlexFileInfoModal':{PlexFileInfoModal:()=>null},'./PlaylistPickerModal':{PlaylistPickerModal:()=>null},
 });
 const props={album:{rating_key:'album',server_id:'server',title:'Synthetic',artist:'Artist'},active:true,isPlaybackAvailable:true,onBack(){}};
 const host=new f.Harness(()=>AlbumView(props));host.paint();await flush();let tree=host.paint();const row=nodes(tree,n=>n.props?.onContextMenu)[0];assert.ok(row);row.props.onContextMenu(f.event());tree=host.paint();
 let menu=nodes(tree,n=>n.props?.choose&&n.props?.target)[0];assert.ok(menu);menu.props.choose('album');await flush();tree=host.paint();
 assert.equal(plays,0);assert.equal(f.calls.length,1);assert.deepEqual(f.calls[0][0].map(track=>track.media_locator),tracks.map(track=>track.media_locator));assert.equal(f.calls[0][1],'end');
 const trigger=nodes(tree,n=>n.props?.['data-queue-trigger'])[1];trigger.props.onClick(f.event());tree=host.paint();menu=nodes(tree,n=>n.props?.choose&&n.props?.target)[0];menu.props.choose('next');await flush();host.paint();
 assert.equal(f.calls.length,2);assert.deepEqual(f.calls[1][0][0].media_locator,tracks[1].media_locator);assert.equal(f.calls[1][1],'next');assert.equal(plays,0);host.close();
});

test('album-card scope loads the complete album only after an explicit next/end action; custom edits reuse the admitted intent', async () => {
 const f=await fixture();let reads=0,edits=0;
 const tracks=[local('Disc 1'),local('Disc 2','Source/Disc2/2.flac')];
 const request={track:local('Album'),scope:'album',load:async()=>{reads++;return tracks},actions:[{id:'move-next',label:'Move next',run:async intent=>{assert.equal(await intent.confirmCurrent(),true);edits++}}]};
 f.open(request);assert.equal(reads,0);await f.choose('next');assert.equal(reads,1);assert.deepEqual(f.calls[0].slice(0,2),[tracks,'next']);
 f.open(request);await f.choose('move-next');assert.equal(reads,1);assert.equal(f.calls.length,1);assert.equal(edits,1);f.host.close();
});

test('real multi-selection preserves displayed order and duplicate occurrences, supports Shift and batches queue/playlist actions without playback', async () => {
 const f=await fixture();f.host.close();
 const selectionModel=await import('../src/utils/trackSelection.ts');
 let currentContext={},available=true;
 const tracks=[local('First'),local('Duplicate','Source/dup.flac'),local('Duplicate','Source/dup.flac'),local('Last','Source/last.flac')];
 const {useTrackSelection}=compile('components/TrackSelection.tsx',{
  react:f.react,'react/jsx-runtime':jsx,'react-i18next':{useTranslation:()=>({t:f.t})},'../utils/trackSelection':selectionModel,
  './QueueInsertionMenu':{useQueueInsertion:f.useQueueInsertion},'./PlaylistPickerModal':{PlaylistPickerModal:()=>null},'lucide-react':icons,
 });
 const host=new f.Harness(()=>useTrackSelection(currentContext,tracks,available));let view=host.paint();
 assert.equal(view.selecting,false);assert.equal(view.checkbox(0),null);
 let modeButton=nodes(view.toolbar,n=>n.type==='button'&&n.props.children?.[1]===f.t('selection.start'))[0];assert.ok(modeButton);assert.equal(modeButton.props['aria-pressed'],false);modeButton.props.onClick();view=host.paint();
 assert.equal(view.selecting,true);assert.ok(view.checkbox(0));
 assert.equal(view.click({target:{closest:()=>null},currentTarget:{},preventDefault(){},stopPropagation(){}},0),true);view=host.paint();assert.equal(view.checked(0),true);assert.deepEqual(f.calls,[]);
 modeButton=nodes(view.toolbar,n=>n.type==='button'&&n.props.children?.[1]===f.t('selection.done'))[0];assert.ok(modeButton);modeButton.props.onClick();view=host.paint();assert.equal(view.selecting,false);assert.equal(view.checked(0),false);assert.equal(view.checkbox(0),null);
 assert.equal(view.click({},1),false);assert.deepEqual(f.calls,[]);
 assert.equal(view.click({ctrlKey:true,preventDefault(){},stopPropagation(){}},1),true);view=host.paint();assert.equal(view.checked(1),true);assert.equal(view.checked(2),false);
 view.click({shiftKey:true,preventDefault(){},stopPropagation(){}},3);view=host.paint();assert.deepEqual(tracks.map((_,i)=>view.checked(i)),[false,true,true,true]);
 const all=nodes(view.toolbar,n=>n.type==='button'&&n.props.children===f.t('selection.all'))[0];all.props.onClick();view=host.paint();
 const queueButton=nodes(view.toolbar,n=>n.props?.['data-queue-trigger'])[0];queueButton.props.onClick(f.event());view=host.paint();
 let menu=nodes(view.toolbar,n=>typeof n.props?.choose==='function')[0];menu.props.choose('end');await flush();view=host.paint();
 assert.deepEqual(f.calls[0].slice(0,2),[tracks,'end']);
 nodes(view.toolbar,n=>n.type==='button'&&n.props.children===f.t('selection.playlist'))[0].props.onClick();view=host.paint();
 const picker=nodes(view.toolbar,n=>n.props?.items?.length===4)[0];assert.ok(picker);assert.deepEqual(picker.props.items.map(item=>item.media_locator),tracks.map(track=>track.media_locator));assert.equal(f.calls.length,1);
 // Metadata/artwork changes retain selection; a source/order change discards it.
 tracks[0]={...tracks[0],thumb:'new-cover'};view=host.paint();assert.equal(view.checked(0),true);
 currentContext={};view=host.paint();assert.equal(view.checked(0),false);assert.equal(nodes(view.toolbar,n=>n.props?.items).length,0);
 available=false;host.paint();host.close();
});

test('contexts without album-detail selection can hide and disable the shared selection command', async () => {
 const f=await fixture();f.host.close();const model=await import('../src/utils/trackSelection.ts');
 const {useTrackSelection}=compile('components/TrackSelection.tsx',{react:f.react,'react/jsx-runtime':jsx,'react-i18next':{useTranslation:()=>({t:f.t})},'../utils/trackSelection':model,'./QueueInsertionMenu':{useQueueInsertion:f.useQueueInsertion},'./PlaylistPickerModal':{PlaylistPickerModal:()=>null},'lucide-react':icons});
 const host=new f.Harness(()=>useTrackSelection({},[local()],true,false));const view=host.paint();
 assert.equal(view.toolbar,null);assert.equal(view.checkbox(0),null);assert.equal(view.checked(0),false);
 assert.equal(view.click({ctrlKey:true,preventDefault(){},stopPropagation(){}},0),false);assert.deepEqual(f.calls,[]);host.close();
});

test('multi-selection queued payload is discarded after its view becomes unavailable or changes source', async () => {
 for(const mode of ['unavailable','source','unmount']) {
  const f=await fixture();f.host.close();const model=await import('../src/utils/trackSelection.ts');let context={},available=true;
  const {useTrackSelection}=compile('components/TrackSelection.tsx',{react:f.react,'react/jsx-runtime':jsx,'react-i18next':{useTranslation:()=>({t:f.t})},'../utils/trackSelection':model,'./QueueInsertionMenu':{useQueueInsertion:f.useQueueInsertion},'./PlaylistPickerModal':{PlaylistPickerModal:()=>null},'lucide-react':icons});
  const host=new f.Harness(()=>useTrackSelection(context,[local()],available));let view=host.paint();nodes(view.toolbar,n=>n.type==='button'&&n.props.children?.[1]===f.t('selection.start'))[0].props.onClick();view=host.paint();view.checkbox(0).props.onClick({stopPropagation(){}});view=host.paint();nodes(view.toolbar,n=>n.props?.['data-queue-trigger'])[0].props.onClick(f.event());view=host.paint();
  const menu=nodes(view.toolbar,n=>typeof n.props?.choose==='function')[0];menu.props.choose('next');
  if(mode==='unavailable'){available=false;host.paint()}if(mode==='source'){context={};host.paint()}if(mode==='unmount')host.close();
  await flush();assert.deepEqual(f.calls,[],mode);if(mode!=='unmount')host.close();
 }
});

async function historyFixture(f, initial) {
 const calls=[],service={
  list:async()=>{calls.push(['list']);return initial;},configure:async(enabled,clear)=>{calls.push(['configure',enabled,clear]);return{...initial,enabled:enabled??initial.enabled,entries:clear?[]:initial.entries};},
  activity:async(start,end,source)=>{const rows=initial.entries.filter(entry=>entry.played_at>=start&&entry.played_at<=end&&(!source||(entry.track.media_locator?.kind??'local')===source));const sourceCounts={};const dailyCounts={};for(const row of rows){const kind=row.track.media_locator?.kind??'local';sourceCounts[kind]=(sourceCounts[kind]??0)+1;const day=new Date(row.played_at).toISOString().slice(0,10);dailyCounts[day]=(dailyCounts[day]??0)+1;}return{coverageStartedAt:rows.length?Math.min(...rows.map(row=>row.played_at)):Date.now(),plays:rows.length,distinctTracks:new Set(rows.map(row=>row.id)).size,activeDays:Object.keys(dailyCounts).length,sourceCounts,dailyCounts,topLocalAlbums:[],recentEvents:rows};},
  plexNavigation:async id=>{calls.push(['navigate',id]);return {album:{rating_key:'album-1',server_id:'server',title:'Album',artist:'Artist'}};},
  subscribe:async callback=>{service.changed=callback;return()=>calls.push(['unlisten']);},
 };
 const LocalEntry=()=>null,localBrowserCatalogContext={sqliteBacked:false};
 const album={id:'album-local',title:'Album',artist:'Artist',folder_path:'Source/Album',discs:[],track_count:1};
 const audio={playTracks:async(...args)=>calls.push(['play',...args]),getLocalAlbums:async()=>{calls.push(['albums']);return[album];}};
 const playback=compile('utils/usePlaybackAttempt.ts',{react:f.react,'./playbackIntent':intents,'./frontendDiagnostics':{logError(){}}});
 const {HistoryView}=compile('components/HistoryView.tsx',{
  react:f.react,'react/jsx-runtime':jsx,'react-i18next':{useTranslation:()=>({t:f.t,i18n:{language:'en'}})},'lucide-react':icons,
  '../services/history':{historyService:service},'../services/audio':{audioService:audio},'../utils/localAlbumCatalogSession':{localAlbumCatalog:{getSnapshot:()=>({loaded:true,albums:[album]})}},
  '../utils/musicInsights':{activityWindow, dailyActivity,dailyActivityCounts,summarizeActivity},
  '../utils/queueAlbumLoader':{loadQueuedAlbum:async()=>{throw Error('unexpected album queue action');},resolveSqliteAlbumForTrack:async()=>{throw Error('unexpected SQLite album resolution');}},
  '../utils/playerNavigation':{localAlbumForMedia},'../utils/usePlaybackAttempt':playback,'./PlaybackRequestNotice':{PlaybackRequestNotice:()=>null},'./QueueInsertionMenu':{useQueueInsertion:f.useQueueInsertion},
  './LocalBrowserView':{LocalBrowserEntry:LocalEntry,LocalBrowserView:()=>null},'./AlbumView':{AlbumView:()=>null},'./NavidromeView':{NavidromeView:()=>null},'./source/RemoteSource':remoteSource(),'../services/navidrome':{remoteLibraries:{navidrome:{songNavigation:async locator=>{calls.push(['navNavigate',locator]);return{account_id:'a'.repeat(64),album_id:'nav-album'};}}}},
 });
 const props={config:{local_folders:['synthetic'],plex_token:'configured',online_artwork_enabled:false},plexIdentity:{},status:{state:'stop',is_updating:false},active:true,isPlaybackAvailable:true,catalogRefreshRevision:0,localBrowserCatalogContext};
 const host=new f.Harness(()=>HistoryView(props));host.paint();await flush();host.paint();return{host,service,calls,props,LocalEntry,paint:()=>host.paint()};
}

test('Listening activity uses distinct latest-play records, period filters and touch-accessible summaries in Appliance',async()=>{
 const f=await fixture();f.host.close();const now=Date.now();
 const entries=[{id:'recent-local',played_at:now-86_400_000,track:local('Recent Local')},
  {id:'older-plex',played_at:now-40*86_400_000,track:{...local('Older Plex'),media_locator:{kind:'plex',server_id:'server',part_key:'/library/parts/2/file.flac',rating_key:'2'}}}];
 const h=await historyFixture(f,{version:1,enabled:true,entries});h.props.appliance=true;let tree=h.paint();
 const region=()=>nodes(tree,n=>n.props?.['data-music-activity']==='appliance')[0];assert.ok(region());
 const metric=(key)=>nodes(region(),n=>n.props?.['data-activity-count']===key)[0];
 assert.equal(nodes(metric('tracks'),n=>n.props?.['data-activity-value'])[0].props.children,1,'the 30-day filter includes only the recent distinct track');
 const seven=nodes(region(),n=>n.type==='button'&&n.props.children===f.t('history.period.sevenDays'))[0];seven.props.onClick();tree=h.paint();
 assert.equal(nodes(metric('tracks'),n=>n.props?.['data-activity-value'])[0].props.children,1);
 const all=nodes(region(),n=>n.type==='button'&&n.props.children===f.t('history.period.all'))[0];all.props.onClick();tree=h.paint();
 assert.equal(nodes(metric('tracks'),n=>n.props?.['data-activity-value'])[0].props.children,2);
 assert.ok(nodes(region(),n=>n.type==='figure'&&n.props['aria-label']===f.t('history.lastSevenDays')).length);
 h.props.appliance=false;tree=h.paint();assert.ok(nodes(tree,n=>n.props?.['data-music-activity']==='desktop')[0]);
 h.props.config={...h.props.config,sources:{local:true,plex:false,navidrome:true}};tree=h.paint();
 assert.equal(nodes(nodes(tree,n=>n.props?.['data-music-activity']==='desktop')[0],n=>n.props?.['data-activity-count']==='sources')[0].props.children[1].props.children,1,'disabled sources are excluded from activity statistics');
 h.host.close();
});

test('Recent history is source-filtered, plays only on explicit request and opens exact Local/Plex albums without touching transport',async()=>{
 const f=await fixture();f.host.close();
 const entries=[{id:'local-id',played_at:1720000000000,track:local()},{id:'plex-id',played_at:1720000001000,track:{...local('Plex track'),media_locator:{kind:'plex',server_id:'server',part_key:'/library/parts/2/file.flac',rating_key:'2'}}}];
 const h=await historyFixture(f,{version:1,enabled:true,entries});let tree=h.paint();assert.equal(nodes(tree,n=>n.type==='li').length,2);assert.deepEqual(h.calls,[['list']]);
 let rows=nodes(tree,n=>n.type==='li');nodes(rows[0],n=>n.type==='button'&&n.props['aria-label']===f.t('history.openAlbum'))[0].props.onClick();await flush();tree=h.paint();const localDetail=nodes(tree,n=>n.type===h.LocalEntry&&n.props.initialAlbumId==='album-local')[0];assert.ok(localDetail);assert.equal(localDetail.props.catalogContext,h.props.localBrowserCatalogContext);assert.deepEqual(h.calls,[['list']]);
 nodes(tree,n=>n.type==='button')[0].props.onClick();tree=h.paint();rows=nodes(tree,n=>n.type==='li');nodes(rows[1],n=>n.type==='button'&&n.props['aria-label']===f.t('history.openAlbum'))[0].props.onClick();await flush();tree=h.paint();assert.ok(nodes(tree,n=>n.props?.album?.rating_key==='album-1').length);assert.equal(h.calls.at(-1)[0],'navigate');
 nodes(tree,n=>n.props?.album?.rating_key==='album-1')[0].props.onBack();tree=h.paint();nodes(tree,n=>n.type==='button'&&n.props.children===f.t('history.plex'))[0].props.onClick();tree=h.paint();rows=nodes(tree,n=>n.type==='li');assert.equal(rows.length,1);
 nodes(rows[0],n=>n.type==='button'&&n.props['aria-label']===f.t('history.play',{title:'Plex track'}))[0].props.onClick();await flush();const play=h.calls.find(call=>call[0]==='play');assert.deepEqual(play[1],[entries[1].track]);assert.equal(play[2],0);h.host.close();
});

test('Recent Local history can replay an opaque SQLite track locator explicitly', async()=>{
 const f=await fixture();f.host.close();
 const track={...local('SQLite track'),media_locator:{kind:'local',uri:'sqlite-track://7/QWxidW0vMDEud2F2'}};
 const h=await historyFixture(f,{version:1,enabled:true,entries:[{id:'sqlite-id',played_at:1720000000000,track}]});
 const tree=h.paint();
 nodes(tree,n=>n.type==='button'&&n.props['aria-label']===f.t('history.play',{title:'SQLite track'}))[0].props.onClick();
 await flush();
 const play=h.calls.find(call=>call[0]==='play');
 assert.deepEqual(play[1],[track]);
 assert.equal(play[2],0);
 h.host.close();
});

test('Recent clear requires confirmation, disabling persists independently of playback and status events read only on change',async()=>{
 const f=await fixture();f.host.close();const h=await historyFixture(f,{version:1,enabled:true,entries:[{id:'a',played_at:1720000000000,track:local()}]});let tree=h.paint();
 nodes(tree,n=>n.type==='input')[0].props.onChange({target:{checked:false}});await flush();tree=h.paint();assert.deepEqual(h.calls.at(-1),['configure',false,false]);assert.equal(nodes(tree,n=>n.type==='input')[0].props.checked,false);
 nodes(tree,n=>n.type==='button'&&Array.isArray(n.props.children)&&n.props.children.includes(f.t('history.clear')))[0].props.onClick();tree=h.paint();assert.equal(h.calls.filter(call=>call[0]==='configure').length,1);
 nodes(tree,n=>n.type==='button'&&n.props.children===f.t('history.clear'))[0].props.onClick();await flush();tree=h.paint();assert.deepEqual(h.calls.at(-1),['configure',undefined,true]);assert.equal(nodes(tree,n=>n.type==='li').length,0);assert.equal(h.calls.some(call=>call[0]==='play'),false);
 const previous=h.calls.length;h.paint();h.paint();assert.equal(h.calls.length,previous);h.service.changed();await flush();assert.deepEqual(h.calls.at(-1),['list']);h.host.close();assert.deepEqual(h.calls.at(-1),['unlisten']);
});

test('Recent drops pending navigation/read replies after source change or unmount and never leaks raw errors',async()=>{
 for(const mode of ['navigation','read','error']) {
  const f=await fixture();f.host.close();const h=await historyFixture(f,{version:1,enabled:true,entries:[{id:'plex',played_at:1720000000000,track:{...local(),media_locator:{kind:'plex',server_id:'server',part_key:'/library/parts/2/file.flac',rating_key:'2'}}}]});const slow=deferred();
  if(mode==='navigation'){h.service.plexNavigation=()=>slow.promise;const tree=h.paint();nodes(tree,n=>n.type==='button'&&n.props['aria-label']===f.t('history.openAlbum'))[0].props.onClick();h.props.plexIdentity={};h.paint();slow.resolve({album:{rating_key:'old'}});await flush();assert.equal(nodes(h.paint(),n=>n.props?.album?.rating_key==='old').length,0);}
  if(mode==='read'){h.service.list=()=>slow.promise;h.service.changed();h.host.close();slow.resolve({version:1,enabled:true,entries:[]});await flush();}
  if(mode==='error'){h.service.configure=async()=>{throw Error('PRIVATE_TOKEN /private/path')};nodes(h.paint(),n=>n.type==='input')[0].props.onChange({target:{checked:false}});await flush();const html=renderToStaticMarkup(h.paint());assert.match(html,/History could not/);assert.doesNotMatch(html,/PRIVATE_TOKEN|private\/path/);assert.equal(nodes(h.paint(),n=>n.type==='input')[0].props.checked,false);}
  if(mode!=='read')h.host.close();
 }
});

test('Recent Navidrome entries open an account-bound album and disappear when the source is disabled',async()=>{
 const f=await fixture();f.host.close();const track={title:'Nav history',artist:'Artist',album:'Album',media_locator:{kind:'navidrome',connection_id:'',account_id:'a'.repeat(64),song_id:'song-a'}};
 const h=await historyFixture(f,{version:1,enabled:true,entries:[{id:'nav-history',played_at:1720000000000,track}]});
 try{let tree=h.paint();const source=nodes(tree,n=>n.type==='button'&&text(n)===f.t('history.navidrome'))[0];assert.ok(source);source.props.onClick();tree=h.paint();const open=nodes(tree,n=>n.type==='button'&&n.props['aria-label']===f.t('history.openAlbum'))[0];await open.props.onClick();await flush();tree=h.paint();assert.ok(nodes(tree,n=>n.props.initialAlbum?.id==='nav-album'&&n.props.initialAlbum?.account_id==='a'.repeat(64)).length);assert.equal(h.calls.filter(c=>c[0]==='albums'||c[0]==='navigate'||c[0]==='play').length,0);
  h.props.config={...h.props.config,sources:{local:true,plex:true,navidrome:false}};tree=h.paint();await flush();tree=h.paint();assert.ok(!text(tree).includes('Nav history'));assert.equal(nodes(tree,n=>n.type==='button'&&text(n)===f.t('history.navidrome')).length,0);assert.equal(h.calls.filter(c=>c[0]==='navNavigate').length,1);
 }finally{h.host.close();}
});
