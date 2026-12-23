import { expandSource } from "../../tests/support/sourceBrowser.mjs";
import { passiveQueueInsertion } from "../../tests/support/passiveQueueInsertion.mjs";
import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync,existsSync} from 'node:fs';
import {fileURLToPath} from 'node:url';
import {dirname,resolve,extname} from 'node:path';
import {createRequire} from 'node:module';
import ts from 'typescript';
import React from 'react';
import {renderToStaticMarkup} from 'react-dom/server';
import * as icons from 'lucide-react';
import i18next from 'i18next';
const root=resolve(dirname(fileURLToPath(import.meta.url)),'../..');
const nativeRequire=createRequire(import.meta.url);
const equal=(a,b)=>a?.length===b?.length&&a.every((v,i)=>Object.is(v,b[i]));
const deferred=()=>{let resolve,reject;const promise=new Promise((a,b)=>{resolve=a;reject=b;});return{promise,resolve,reject};};
const flush=async()=>{for(let i=0;i<40;i++)await Promise.resolve();};
let host,language;
const hooks={
 useState(initial){const h=host,index=h.cursor++,slot=h.slots[index]??={value:typeof initial==='function'?initial():initial};return[slot.value,value=>{h.writes++;slot.value=typeof value==='function'?value(slot.value):value;}];},
 useRef(initial){return host.slots[host.cursor++]??={current:initial};},
 useMemo(fn,deps){const h=host,index=h.cursor++,old=h.slots[index];if(!old||!equal(old.deps,deps))h.slots[index]={deps,value:fn()};return h.slots[index].value;},
 useEffect(fn,deps){const h=host,index=h.cursor++,old=h.slots[index];if(!old||!equal(old.deps,deps))h.effects.push(()=>{old?.cleanup?.();h.slots[index]={deps,cleanup:fn()};});},
 useLayoutEffect(fn,deps){hooks.useEffect(fn,deps);},
 useSyncExternalStore(_subscribe,get){host.cursor++;return get();},
};
let snapshot,confirmedRevision,requests,logs,coverRead;
const album={id:'album-a',title:'Fixture album',artist:'Synthetic artist',folder_path:'Synthetic',discs:[{number:1,label:'Disc 1',folder_path:'Synthetic',track_count:1}],track_count:1,source_id:null};
const track={name:'fixture.m4a',path:'Synthetic/fixture.m4a',title:'Fixture track',artist:'Synthetic artist',album:'Fixture album',item_type:'file',duration:1};
const groups=[{disc:album.discs[0],tracks:[track]}];
const catalog={subscribe:()=>()=>{},getSnapshot:()=>snapshot,getConfirmedRevision:()=>confirmedRevision,setUpdating(){},requestRefresh(){},waitForMpd(){}};
const audioService={playTracks:(...args)=>{const d=deferred();requests.push({...d,args});return d.promise;},getLocalAlbumTracks:async()=>groups,resolveLocalLibraryPath:async()=>'/synthetic/folder',listLocalDirectory:async()=>[track,{name:'Subfolder',path:'Synthetic/Subfolder',item_type:'directory'}],getLocalCover:async()=>null};
const artwork={get:()=>null,subscribe:()=>()=>{},resolveLocalOnly:(...a)=>coverRead(...a),resolve:async()=>null};
const replacements={...passiveQueueInsertion,
 react:{__esModule:true,...React,...hooks,default:React},'react/jsx-runtime':await import('react/jsx-runtime'),'react-i18next':{useTranslation:()=>({t:language.t.bind(language),i18n:language})},'lucide-react':icons,
 '../services/audio':{audioService},'../services/favorites':{favoritesService:{getFavorites:async()=>[]}},
 '../utils/frontendDiagnostics':{logError:(op,error)=>logs.push({op,error})}, './frontendDiagnostics':{logError:(op,error)=>logs.push({op,error})},
 '../utils/localAlbumCatalogSession':{localAlbumCatalog:catalog},
 '../utils/localArtworkSession':{localAlbumThumbnails:{setOpeningOrder(){},get:()=>null},localArtworkResolver:{...artwork,resolve:()=>Object.assign(Promise.resolve(null),{cancel(){}})},localArtworkEnrichment:{subscribe:()=>()=>{},getOnlineActivitySnapshot:()=>undefined,getSnapshot:()=>({active:0,queued:0,inFlight:0,blocked:false}),setCatalog(){}}},
};
const cache=new Map();
function load(path){
 if(cache.has(path))return cache.get(path);
 const module={};cache.set(path,module);
 const source=readFileSync(path,'utf8');
 // The component uses Vite's import.meta.env.DEV gate. This focused CommonJS
 // harness runs under Node, so model the production build as non-development.
 const harnessSource=source.replaceAll('import.meta.env?.DEV','false').replaceAll('import.meta.env.DEV','false');
 const js=ts.transpileModule(harnessSource,{compilerOptions:{module:ts.ModuleKind.CommonJS,jsx:ts.JsxEmit.ReactJSX,target:ts.ScriptTarget.ES2022}}).outputText;
 const localRequire=name=>{
  if(name in replacements)return replacements[name];
  if(!name.startsWith('.'))return nativeRequire(name);
  const base=resolve(dirname(path),name);const file=[base,base+'.ts',base+'.tsx',base+'.js'].find(p=>existsSync(p));
  assert.ok(file,`dependency ${name}`);
  if(extname(file)==='.tsx'&&!file.endsWith('/LibraryActivityPanel.tsx')&&!file.endsWith('/source/SourceBrowser.tsx'))return new Proxy({},{get:()=>()=>null});
  return load(file);
 };
 new Function('require','exports',js)(localRequire,module);return module;
}
const sourceBrowser=load(resolve(root,'src/components/source/SourceBrowser.tsx'));
const {LocalBrowserView,LocalBrowserEntry}=load(resolve(root,'src/components/LocalBrowserView.tsx'));
const nodes=(tree,p)=>Array.isArray(tree)?tree.flatMap(n=>nodes(n,p)):!tree||typeof tree!=='object'?[]:[...(p(tree)?[tree]:[]),...nodes(tree.props?.children,p)];
const markup=tree=>renderToStaticMarkup(tree);
class Harness{
 slots=[];cursor=0;writes=0;effects=[];
 constructor(props,component=LocalBrowserView){this.props=props;this.component=component;}
 render(props=this.props){this.props=props;this.cursor=0;this.effects=[];host=this;let tree=this.component(props);if(tree?.type===LocalBrowserView)tree=LocalBrowserView(tree.props);host=null;tree=expandSource(tree,sourceBrowser);this.tree=tree;this.effects.splice(0).forEach(fn=>fn());return tree;}
 async settle(){for(let i=0;i<3;i++){this.render();await flush();}return this.render();}
 close(){this.slots.forEach(s=>s?.cleanup?.());}
 click(label){const button=nodes(this.tree,n=>n.type==='button'&&markup(n).includes(label))[0];assert.ok(button,`button ${label}`);return button.props.onClick();}
 alerts(){return nodes(this.render(),n=>n.props?.role==='alert').map(markup);}
 async folders(){this.render({...this.props,initialAlbumId:undefined});this.click(language.t('localBrowser.back'));await this.settle();this.click(language.t('sourceBrowser.folders'));await this.settle();}
 folderClick(){const row=nodes(this.tree,n=>n.type==='div'&&n.props?.onClick&&n.props?.className?.includes('justify-between')&&markup(n).includes('Fixture track'))[0];assert.ok(row,'folder file row');return row.props.onClick();}
}

test('SQLite Local album entry keeps opaque track identity through full-album and selected-track playback',async()=>{
 language=i18next.createInstance();await language.init({lng:'pt-BR',resources:{'pt-BR':{translation:JSON.parse(readFileSync(resolve(root,'src/locales/pt-BR.json'),'utf8'))}}});
 const original={album:{...album},groups:[...groups],snapshot};
 const first={...album,id:'sqlite:source-a:album-a',source_id:'source-a',source_label:'Source A',title:'Homonymous release',artist:'Artist A'};
 const homonym={...album,id:'sqlite:source-b:album-a',source_id:'source-b',source_label:'Source B',title:'Homonymous release',artist:'Artist B'};
 const cue='sqlite-cue://source-a/QWxidW0vZmlsZS5jdWU/track-';
 const tracks=[0,1,2].map(index=>({...track,name:`track-${index+1}.flac`,title:`Track ${index+1}`,artist:'Artist A',path:`${cue}${index+1}`,duration:30}));
 const trackGroups=[{disc:first.discs[0],tracks}];
 album.id=first.id;album.source_id=first.source_id;album.source_label=first.source_label;album.title=first.title;album.artist=first.artist;
 groups.splice(0,groups.length,...trackGroups);
 snapshot={albums:[first,homonym],loaded:true,loading:false,saveBlocked:false,mpdBusy:false,error:null};
 const playerTarget={kind:'local',view:'album',albumId:first.id,verified:{groups:trackGroups,catalog:snapshot.albums}};
 const catalogContext={sqliteBacked:true,sqliteIndexing:false,sqliteSources:[
  {id:'source-a',displayName:'Source A',trackCount:3},{id:'source-b',displayName:'Source B',trackCount:3}],sqliteSourcesLoaded:true};
 const h=new Harness({playerTarget,isPlaybackAvailable:true,isLibraryUpdating:false,onlineArtworkEnabled:false,configuredLocalFolders:[],catalogRefreshRevision:0,catalogContext},LocalBrowserEntry);
 try{
  requests=[];logs=[];coverRead=async()=>null;confirmedRevision=1;await h.settle();
  const fullAlbumPending=h.click(language.t('localBrowser.playAlbum'));assert.ok(fullAlbumPending instanceof Promise);await flush();
  assert.equal(requests.length,1);assert.equal(requests[0].args[1],0);
  assert.deepEqual(requests[0].args[0].map(item=>item.media_locator),tracks.map(item=>({kind:'local',uri:item.path})));
  assert.ok(requests[0].args[0].every(item=>item.uri===undefined));
  requests[0].resolve();await flush();

  const selected=nodes(h.tree,n=>n.type==='div'&&n.props?.onClick&&markup(n).includes('Track 3'))[0];assert.ok(selected,'third track row');
  selected.props.onClick({shiftKey:false,ctrlKey:false,metaKey:false,button:0,preventDefault(){},stopPropagation(){}});await flush();
  assert.equal(requests.length,2);assert.equal(requests[1].args[1],2);
  assert.deepEqual(requests[1].args[0].map(item=>item.media_locator),tracks.map(item=>({kind:'local',uri:item.path})));
  assert.equal(requests[1].args[0][2].title,'Track 3');
  assert.equal(requests[1].args[0][2].artist,'Artist A');
  requests[1].resolve();await flush();h.close();

  // Explore, History and Editions open the same album by its canonical ID.
  // This is the same LocalBrowserEntry composition used by those callers.
  const detail=new Harness({initialAlbumId:first.id,isPlaybackAvailable:true,isLibraryUpdating:false,onlineArtworkEnabled:false,
   configuredLocalFolders:[],catalogRefreshRevision:0,catalogContext},LocalBrowserEntry);
  try{
   await detail.settle();const pending=detail.click(language.t('localBrowser.playAlbum'));await flush();
   assert.equal(requests.length,3);assert.equal(requests[2].args[1],0);
   assert.deepEqual(requests[2].args[0].map(item=>item.media_locator),tracks.map(item=>({kind:'local',uri:item.path})));
   assert.equal(requests[2].args[0][0].artist,'Artist A');requests[2].resolve();await pending;
  }finally{detail.close();}

  for(const route of ['grid','artist-navigation']){
   const target=route==='artist-navigation'?{kind:'local',view:'artist',albumId:first.id,verified:{groups:trackGroups,catalog:snapshot.albums}}:undefined;
   const entry=new Harness({playerTarget:target,catalogContext,isPlaybackAvailable:true,isLibraryUpdating:false,onlineArtworkEnabled:false,
    configuredLocalFolders:[],catalogRefreshRevision:0},LocalBrowserEntry);
   try{
    await entry.settle();
    const collection=nodes(entry.tree,node=>typeof node.props?.renderItem==='function'&&node.props.items?.some(item=>item.id===first.id))[0];assert.ok(collection,`${route} album collection`);
    const card=collection.props.renderItem(first);assert.equal(card.props.album.id,first.id);card.props.onClick();await entry.settle();
    const requestIndex=requests.length,pending=entry.click(language.t('localBrowser.playAlbum'));await flush();
    assert.equal(requests.length,requestIndex+1);assert.equal(requests[requestIndex].args[1],0);
    assert.deepEqual(requests[requestIndex].args[0].map(item=>item.media_locator),tracks.map(item=>({kind:'local',uri:item.path})));
    assert.equal(requests[requestIndex].args[0][0].artist,'Artist A');requests[requestIndex].resolve();await pending;
   }finally{entry.close();}
  }
 }finally{
  h.close();Object.assign(album,original.album);groups.splice(0,groups.length,...original.groups);snapshot=original.snapshot;
 }
});

test('Local entry with SQLite disabled preserves legacy path playback',async()=>{
 language=i18next.createInstance();await language.init({lng:'pt-BR',resources:{'pt-BR':{translation:JSON.parse(readFileSync(resolve(root,'src/locales/pt-BR.json'),'utf8'))}}});
 const previous={...album},legacyPath='Legacy Library/Album/01.flac';
 album.id='legacy-album';album.source_id=null;album.title='Legacy album';album.artist='Legacy artist';
 const legacyTrack={...track,path:legacyPath,title:'Legacy track',artist:'Legacy artist'};groups.splice(0,groups.length,{disc:album.discs[0],tracks:[legacyTrack]});
 snapshot={albums:[album],loaded:true,loading:false,saveBlocked:false,mpdBusy:false,error:null};requests=[];logs=[];confirmedRevision=1;
 const target={kind:'local',view:'album',albumId:album.id,verified:{groups:[{disc:album.discs[0],tracks:[legacyTrack]}],catalog:snapshot.albums}};
 const h=new Harness({playerTarget:target,catalogContext:{sqliteBacked:false},isPlaybackAvailable:true,isLibraryUpdating:false,onlineArtworkEnabled:false,configuredLocalFolders:[],catalogRefreshRevision:0},LocalBrowserEntry);
 try{
  await h.settle();const pending=h.click(language.t('localBrowser.playAlbum'));await flush();
  assert.equal(requests.length,1);assert.equal(requests[0].args[0][0].uri,legacyPath);assert.equal(requests[0].args[0][0].media_locator,undefined);
  requests[0].resolve();await pending;
 }finally{h.close();Object.assign(album,previous);groups.splice(0,groups.length,{disc:album.discs[0],tracks:[track]});snapshot={albums:[album],loaded:true,loading:false,saveBlocked:false,mpdBusy:false,error:null};}
});
function setup(){
 requests=[];logs=[];coverRead=async()=>null;confirmedRevision=1;snapshot={albums:[album],loaded:true,loading:false,saveBlocked:false,mpdBusy:false,error:null};
 return new Harness({initialAlbumId:'album-a',isPlaybackAvailable:true,isLibraryUpdating:false,onlineArtworkEnabled:false,configuredLocalFolders:[],catalogRefreshRevision:0});
}
const sensitive='ACK [50@2] {play} /private/file.m4a https://private.invalid/?token=SECRET';
for(const lng of ['pt-BR','en']){
 const i18n=i18next.createInstance();await i18n.init({lng,resources:{[lng]:{translation:JSON.parse(readFileSync(resolve(root,`src/locales/${lng}.json`),'utf8'))}}});
 test(`Local real component catches album and folder rejections with one translated private alert (${lng})`,async()=>{
  language=i18n;const h=setup();try{
   await h.settle();h.click(language.t('localBrowser.playAlbum'));await flush();assert.equal(requests.length,1);requests[0].reject(sensitive);await flush();
   let alerts=h.alerts();assert.equal(alerts.length,1);assert.ok(alerts[0].includes(language.t('player.requestError.failed')));for(const raw of ['ACK','SECRET','/private','https://'])assert.ok(!alerts[0].includes(raw));assert.equal(logs.length,1);
   await h.folders();assert.equal(h.alerts().length,0);assert.equal(h.folderClick(),undefined);await flush();assert.equal(requests.length,2);requests[1].reject(sensitive);await flush();
   alerts=h.alerts();assert.equal(alerts.length,1);assert.ok(alerts[0].includes(language.t('player.requestError.failed')));assert.equal(logs.length,2);assert.deepEqual(requests[1].args[1],0);
  }finally{h.close();}
 });
 test(`Local success and a new attempt clear previous feedback without duplicate commands (${lng})`,async()=>{
  language=i18n;const h=setup();try{
   await h.settle();h.click(language.t('localBrowser.playAlbum'));await flush();requests[0].reject(sensitive);await flush();assert.equal(h.alerts().length,1);
   h.click(language.t('localBrowser.playAlbum'));await flush();assert.equal(h.alerts().length,0);requests[1].resolve();await flush();assert.equal(h.alerts().length,0);
   await h.folders();h.folderClick();await flush();requests[2].resolve();await flush();assert.equal(h.alerts().length,0);assert.equal(requests.length,3);
  }finally{h.close();}
 });
 test(`Local ignores stale failures after newer success, context return, and unmount (${lng})`,async()=>{
  language=i18n;const h=setup();try{
   await h.settle();h.click(language.t('localBrowser.playAlbum'));await flush();h.click(language.t('localBrowser.playAlbum'));await flush();requests[1].resolve();await flush();requests[0].reject(sensitive);await flush();assert.equal(h.alerts().length,0);
   h.click(language.t('localBrowser.playAlbum'));await flush();const original=h.props;
   h.render({...original,subview:'metadata'});requests[2].reject(sensitive);await flush();h.render(original);assert.equal(h.alerts().length,0);
   h.click(language.t('localBrowser.playAlbum'));await flush();const pending=requests.at(-1);h.close();const writes=h.writes;pending.reject(sensitive);await flush();assert.equal(h.writes,writes);
  }finally{h.close();}
 });
 test(`Local folder feedback cannot reappear after folder navigation or availability change (${lng})`,async()=>{
  language=i18n;const h=setup();try{
   await h.settle();await h.folders();h.folderClick();await flush();requests[0].reject(sensitive);await flush();assert.equal(h.alerts().length,1);
   const directory=nodes(h.tree,n=>n.type==='div'&&n.props?.onClick&&n.props?.className?.includes('justify-between')&&markup(n).includes('Subfolder'))[0];assert.ok(directory);directory.props.onClick();await h.settle();assert.equal(h.alerts().length,0);
   h.click(language.t('localBrowser.upOneLevel'));await h.settle();h.click(language.t('localBrowser.upOneLevel'));await h.settle();assert.equal(h.alerts().length,0);
   h.folderClick();await flush();const original=h.props;h.render({...original,isPlaybackAvailable:false});requests[1].reject(sensitive);await flush();h.render(original);assert.equal(h.alerts().length,0);assert.equal(requests.length,2);
  }finally{h.close();}
 });
 test(`Local playback and catalog guards retain zero-IPC behavior (${lng})`,async()=>{
  language=i18n;const h=setup();try{
   await h.settle();h.render({...h.props,isPlaybackAvailable:false});h.click(language.t('localBrowser.playAlbum'));await flush();assert.equal(requests.length,0);assert.equal(h.alerts().length,0);
   await h.settle();h.render({...h.props,isPlaybackAvailable:true});await h.settle();const cover=deferred();coverRead=()=>cover.promise;
   h.click(language.t('localBrowser.playAlbum'));await flush();confirmedRevision++;snapshot={...snapshot,albums:[...snapshot.albums]};cover.resolve(null);await flush();assert.equal(requests.length,0);assert.equal(h.alerts().length,0);
  }finally{h.close();}
 });
}

async function libraryCheckHarness(folders, lng='pt-BR') {
 language=i18next.createInstance();await language.init({lng,resources:{[lng]:{translation:JSON.parse(readFileSync(resolve(root,`src/locales/${lng}.json`),'utf8'))}}});
 const h=setup();h.props={...h.props,initialAlbumId:undefined,configuredLocalFolders:folders};
 snapshot={...snapshot,albums:folders.map((_,i)=>({...album,id:`album-${i}`,source_id:`source-${i}`,source_label:`Library ${i}`}))};
 await h.settle();return h;
}
function selectLibrary(h,id) {
 const selector=nodes(h.tree,n=>n.props?.label===language.t('localBrowser.libraryScope')&&typeof n.props.onChange==='function')[0];
 assert.ok(selector);selector.props.onChange(id);h.render();
}

test('library toolbar checks All only on demand and prevents duplicate submissions without playback actions',async()=>{
 const folders=['/fixture/one','/fixture/two'],h=await libraryCheckHarness(folders),gate=deferred(),calls=[];
 const original=catalog.requestRefresh;let refreshes=0;catalog.requestRefresh=()=>refreshes++;
 audioService.checkLocalLibrary=(...args)=>{calls.push(args);return gate.promise;};
 try {
  const rows=snapshot.albums;await h.settle();assert.deepEqual(calls,[]);
  const pending=h.click(language.t('localBrowser.checkLibrary.button'));
  h.click(language.t('localBrowser.checkLibrary.button'));h.render();
  assert.deepEqual(calls,[[undefined,folders]]);
  const button=nodes(h.tree,n=>n.type==='button'&&n.props['aria-busy']===true)[0];assert.ok(button?.props.disabled);
  assert.equal(snapshot.albums,rows);assert.deepEqual(requests,[]);
  gate.resolve(true);await pending;await h.settle();
  assert.equal(refreshes,1);assert.equal(snapshot.albums,rows);assert.deepEqual(requests,[]);
  assert.ok(markup(h.tree).includes(language.t('localBrowser.checkLibrary.updated')));
 }finally{catalog.requestRefresh=original;h.close();}
});

test('library toolbar binds the selected source and never labels a different scope with its late result',async()=>{
 const folders=['/fixture/one','/fixture/two'],h=await libraryCheckHarness(folders),gate=deferred(),calls=[];
 audioService.checkLocalLibrary=(...args)=>{calls.push(args);return gate.promise;};
 try {
  selectLibrary(h,'source-0');const pending=h.click(language.t('localBrowser.checkLibrary.button'));
  selectLibrary(h,'source-1');assert.deepEqual(calls,[['source-0',folders]]);
  gate.resolve(false);await pending;await h.settle();
  assert.ok(!markup(h.tree).includes(language.t('localBrowser.checkLibrary.unchanged')));
  selectLibrary(h,'source-0');assert.ok(markup(h.tree).includes(language.t('localBrowser.checkLibrary.unchanged')));
 }finally{h.close();}
});

test('single-library no-change check retains the catalog and needs no album-derived source ID',async()=>{
 const folders=['/fixture/empty'],h=await libraryCheckHarness(folders),calls=[];
 snapshot={...snapshot,albums:[]};await h.settle();
 const original=catalog.requestRefresh;catalog.requestRefresh=()=>assert.fail('unchanged check must not reload');
 audioService.checkLocalLibrary=async(...args)=>{calls.push(args);return false;};
 try {
  await h.click(language.t('localBrowser.checkLibrary.button'));await h.settle();
  assert.deepEqual(calls,[[undefined,folders]]);
  assert.ok(markup(h.tree).includes(language.t('localBrowser.checkLibrary.unchanged')));
 }finally{catalog.requestRefresh=original;h.close();}
});

test('library check reports a concise failure and discards late UI work after unmount',async()=>{
 const h=await libraryCheckHarness(['/fixture/one']),gate=deferred();
 audioService.checkLocalLibrary=()=>gate.promise;
 const pending=h.click(language.t('localBrowser.checkLibrary.button'));h.close();const writes=h.writes;
 gate.reject(new Error('private /fixture/file X-Plex-Token=SECRET'));await pending;
 assert.equal(h.writes,writes);assert.equal(logs.at(-1).op,'library.check-changes');assert.deepEqual(requests,[]);
 const next=await libraryCheckHarness(['/fixture/one']);audioService.checkLocalLibrary=async()=>{throw new Error('private /fixture/file X-Plex-Token=SECRET');};
 try {
  await next.click(language.t('localBrowser.checkLibrary.button'));await next.settle();
  const html=markup(next.tree);assert.ok(html.includes(language.t('localBrowser.checkLibrary.failed')));
  assert.doesNotMatch(html,/SECRET|X-Plex-Token|private \/fixture/);
 }finally{next.close();}
});

test('library check keeps an unconfirmed scan distinct from a generic failure',async()=>{
 for(const lng of ['pt-BR','en']){
  const h=await libraryCheckHarness(['/fixture/one'],lng);
  audioService.checkLocalLibrary=async()=>{throw 'windows_library_check_unconfirmed';};
  try{
   await h.click(language.t('localBrowser.checkLibrary.button'));await h.settle();
   const specific=language.t('windowsPort.errors.windows_library_check_unconfirmed');
   const html=markup(h.tree);
   assert.ok(html.includes(specific),lng);
   assert.ok(!html.includes(language.t('localBrowser.checkLibrary.failed')),lng);
  }finally{h.close();}
 }
});


test('manual check keeps Local album playback available and a refused optional cover cannot reject music', async () => {
 language=i18next.createInstance();await language.init({lng:'pt-BR',resources:{'pt-BR':{translation:JSON.parse(readFileSync(resolve(root,'src/locales/pt-BR.json'),'utf8'))}}});
 const h=setup();
 try {
  snapshot={...snapshot,manualCheckPlayback:true};
  h.props={...h.props,isLibraryUpdating:true};
  coverRead=async()=>{throw 'SOURCE_AVAILABILITY_BUSY';};
  await h.settle();h.click(language.t('localBrowser.playAlbum'));await flush();
  assert.equal(requests.length,1);assert.equal(requests[0].args[0][0].uri,track.path);
  requests[0].resolve();await flush();assert.equal(h.alerts().length,0);
  const info=nodes(h.render(),n=>n.type==='button'&&n.props['aria-label']===language.t('fileInfo.forTrack',{title:track.title}));
  assert.equal(info.length,1);assert.equal(info[0].props.disabled,true);
  assert.equal(logs.at(-1).op,'local.album-artwork');
 }finally{h.close();}
});


test('unavailable retained source guides All explicitly without widening scope, refreshing or touching playback',async()=>{
 for(const lng of ['pt-BR','en']){
  const folders=['/fixture/one','/fixture/two'],h=await libraryCheckHarness(folders,lng),calls=[];
  const rows=snapshot.albums,original=catalog.requestRefresh;let refreshes=0;catalog.requestRefresh=()=>refreshes++;
  audioService.checkLocalLibrary=async(...args)=>{calls.push(args);throw 'LOCAL_INCREMENTAL_CHECK_OTHER_SOURCE_UNAVAILABLE';};
  try{
   selectLibrary(h,'source-0');await h.click(language.t('localBrowser.checkLibrary.button'));await h.settle();
   const html=markup(h.tree);
   assert.ok(html.includes(language.t('localBrowser.checkLibrary.otherSourceUnavailable')));
   assert.ok(html.includes(language.t('localBrowser.checkLibrary.otherSourceUnavailableHelp')));
   assert.doesNotMatch(html,/LOCAL_INCREMENTAL_CHECK_|\/fixture\//);
   assert.deepEqual(calls,[['source-0',folders]]);assert.equal(refreshes,0);assert.equal(snapshot.albums,rows);assert.deepEqual(requests,[]);
   const scope=nodes(h.tree,n=>n.props?.label===language.t('localBrowser.libraryScope'))[0];
   assert.equal(scope.props.value,'source-0','error must not silently change the chosen library');
   // Only an explicit scope change and new click may run a general check.
   audioService.checkLocalLibrary=async(...args)=>{calls.push(args);return false;};
   selectLibrary(h,'');await h.click(language.t('localBrowser.checkLibrary.button'));await h.settle();
   assert.deepEqual(calls,[['source-0',folders],[undefined,folders]]);
   assert.ok(markup(h.tree).includes(language.t('localBrowser.checkLibrary.unchanged')));assert.equal(refreshes,0);
  }finally{catalog.requestRefresh=original;h.close();}
 }
});

test('compound cleanup failure is not reduced to an ordinary unavailable-source instruction',async()=>{
 const h=await libraryCheckHarness(['/fixture/one','/fixture/two']);
 audioService.checkLocalLibrary=async()=>{throw 'LOCAL_INCREMENTAL_CHECK_OTHER_SOURCE_UNAVAILABLE; cleanup da staging também falhou';};
 try{
  selectLibrary(h,'source-0');await h.click(language.t('localBrowser.checkLibrary.button'));await h.settle();
  assert.ok(markup(h.tree).includes(language.t('localBrowser.checkLibrary.failed')));
  assert.ok(!markup(h.tree).includes(language.t('localBrowser.checkLibrary.otherSourceUnavailable')));
 }finally{h.close();}
});

test('Local track context menu and ellipsis prepare exact album metadata without invoking playback or artwork',async()=>{
 const saved=passiveQueueInsertion['./QueueInsertionMenu'].useQueueInsertion;
 const dictionary=i18next.createInstance();await dictionary.init({lng:'en',resources:{en:{translation:JSON.parse(readFileSync(resolve(root,'src/locales/en.json'),'utf8'))}}});language=dictionary;
 const opened=[];
 passiveQueueInsertion['./QueueInsertionMenu'].useQueueInsertion=(_context,available)=>({notice:null,menu:null,open:(event,request)=>{event.preventDefault();event.stopPropagation();if(available)opened.push(request)},trigger:request=>React.createElement('button',{'data-test-queue-trigger':true,onClick:event=>{event.preventDefault();event.stopPropagation();if(available)opened.push(request)}})});
 const h=setup();coverRead=()=>assert.fail('queue metadata must not read artwork');
 try{
  // Existing view loading may resolve its optional cover; keep that path neutral.
  coverRead=async()=>null;await h.settle();const baseline=requests.length;
  const row=nodes(h.tree,n=>n.props?.onContextMenu&&markup(n).includes('Fixture track'))[0];assert.ok(row);
  const event=()=>({preventDefault(){this.prevented=true},stopPropagation(){this.stopped=true}});
  let e=event();row.props.onContextMenu(e);assert.equal(e.prevented,true);assert.equal(e.stopped,true);
  const trigger=nodes(row,n=>n.props?.['data-test-queue-trigger'])[0];e=event();trigger.props.onClick(e);assert.equal(e.stopped,true);assert.equal(opened.length,2);
  assert.deepEqual(opened[0].track.media_locator,{kind:'local',uri:track.path});assert.equal(opened[0].track.duration,track.duration);
  const full=await opened[0].album();assert.deepEqual(full.map(item=>item.media_locator.uri),groups.flatMap(group=>group.tracks.map(item=>item.path)));assert.equal(requests.length,baseline);
 }finally{h.close();passiveQueueInsertion['./QueueInsertionMenu'].useQueueInsertion=saved;}
});

test("Local renders initial progress and retry ahead of empty-catalog feedback on Desktop and Appliance", async () => {
 language = i18next.createInstance();
 await language.init({lng:"en",resources:{en:{translation:JSON.parse(readFileSync(resolve(root,"src/locales/en.json"),"utf8"))}}});
 snapshot={albums:[],loaded:true,loading:false,saveBlocked:false,mpdBusy:false,error:null};
 requests=[];logs=[];coverRead=async()=>null;confirmedRevision=1;
 const progress={
  operationId:"initial-local-1",operation:"add",sourceName:"Fixture source",phase:"metadata",
  entriesVisited:8,filesExamined:8,audioFilesFound:6,metadataProcessed:3,metadataTotal:6,
  identifiedAlbums:1,identifiedArtists:1,countsProvisional:true,
 };
 for (const appliance of [false,true]) {
  let retries=0;
  const props={appliance,isPlaybackAvailable:false,isLibraryUpdating:false,onlineArtworkEnabled:false,configuredLocalFolders:[],catalogRefreshRevision:0};
  const sqlite={sqliteBacked:true,sqliteSourcesLoaded:true};
  const h=new Harness({...props,catalogContext:sqlite},LocalBrowserEntry);
  try {
   const empty=markup(await h.settle());
   assert.ok(empty.includes(language.t("localBrowser.emptyAlbums")));
   const active=markup(h.render({...props,catalogContext:{...sqlite,sqliteIndexing:true,sqliteInitialIndexRunning:true,sqliteProgress:progress}}));
   assert.match(active,/data-library-activity="metadata"/);
   assert.match(active,/aria-valuenow="50"/);
   assert.ok(!active.includes(language.t("localBrowser.emptyAlbums")));
   const errorMessage=language.t("sqliteLibrary.initialIndexFailed");
   const failed=markup(h.render({...props,catalogContext:{
    ...sqlite,sqliteProgress:{...progress,phase:"failed",errorMessage},
    onSqliteRetryInitialIndex:()=>{retries++;},
   }}));
   assert.ok(failed.includes(errorMessage));
   assert.ok(!failed.includes(language.t("localBrowser.emptyAlbums")));
   const panel=nodes(h.tree,n=>n.type?.name==="LibraryActivityPanel")[0];
   const rendered=panel.type(panel.props);
   const retry=nodes(rendered,n=>n.props?.["aria-label"]===language.t("sqliteLibrary.activity.retry"))[0];
   retry.props.onClick();
   assert.equal(retries,1);
   const reselect=markup(h.render({...props,catalogContext:{
    ...sqlite,sqliteProgress:{...progress,phase:"failed",errorMessage},
    onSqliteRetryInitialIndex:()=>{retries++;},sqliteInitialIndexNeedsSelection:true,
   }}));
   assert.ok(reselect.includes(language.t("sqliteLibrary.initialIndexReselect")));
   assert.ok(reselect.includes(language.t("sqliteLibrary.activity.reselectFolder")));
  } finally { h.close(); }
 }
});
