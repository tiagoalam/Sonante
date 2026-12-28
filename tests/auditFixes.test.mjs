import { remoteSource } from "./support/remoteSource.mjs";
import { passiveQueueInsertion } from "./support/passiveQueueInsertion.mjs";
import test from 'node:test';import assert from 'node:assert/strict';import {readFileSync,existsSync} from 'node:fs';import path from 'node:path';import {fileURLToPath} from 'node:url';import ts from 'typescript';import React from 'react';import * as jsx from 'react/jsx-runtime';import * as icons from 'lucide-react';import i18next from 'i18next';import * as intents from '../src/utils/playbackIntent.ts';
const W=path.resolve(path.dirname(fileURLToPath(import.meta.url)),'..'),root=process.env.AUDIT_BEFORE?path.join(W,'dev-before'):W;
const i18n=i18next.createInstance();await i18n.init({lng:'en',resources:{en:{translation:JSON.parse(readFileSync(path.join(W,'src/locales/en.json')))}}});
const deferred=()=>{let resolve,reject;const promise=new Promise((a,b)=>{resolve=a;reject=b});return{resolve,reject,promise}};const flush=async()=>{for(let i=0;i<50;i++)await Promise.resolve()};let current;
const equal=(a,b)=>a&&b&&a.length===b.length&&a.every((v,i)=>Object.is(v,b[i]));
const hooks={...React,useState(initial){const h=current,i=h.cursor++;h.slots[i]??={value:typeof initial==='function'?initial():initial};return[h.slots[i].value,v=>{h.writes++;h.slots[i].value=typeof v==='function'?v(h.slots[i].value):v}]},useRef(value){const h=current,i=h.cursor++;return h.slots[i]??={current:value}},useMemo(fn,deps){const h=current,i=h.cursor++,s=h.slots[i]??={};if(!equal(s.deps,deps)){s.value=fn();s.deps=deps}return s.value},useEffect(fn,deps){const h=current,i=h.cursor++,s=h.slots[i]??={};if(!equal(s.deps,deps))h.effects.push(()=>{s.cleanup?.();s.deps=deps;s.cleanup=fn()})}};
class Host{slots=[];cursor=0;effects=[];writes=0;render(component,props){this.cursor=0;this.effects=[];current=this;const tree=component(props);current=null;this.effects.forEach(f=>f());return tree}unmount(){this.slots.forEach(s=>s.cleanup?.())}}
const nodes=(tree,p)=>Array.isArray(tree)?tree.flatMap(n=>nodes(n,p)):!tree||typeof tree!=='object'?[]:[...(p(tree)?[tree]:[]),...nodes(tree.props?.children,p)];
const calls=[],errors=[];let navidromeStatus={connection_id:null},jellyfinStatus={connection_id:null},remoteFavorites=async()=>[];const remoteChanged={};let navidromeReads=0;let favorites=[],readTracks=async()=>[],readAlbums=async()=>[],readLocalTracks=async()=>[],readDirectory=async()=>[];
const audio={playTracks:async(...args)=>calls.push(['play',...args]),setVolume:async n=>calls.push(['volume',n]),setSharedMute:async r=>calls.push(['mute',r]),getLocalAlbums:()=>readAlbums(),getLocalAlbumTracks:id=>readLocalTracks(id),listLocalDirectory:p=>readDirectory(p)};
const deps={'./source/RemoteSource':remoteSource(),'../services/navidrome':{remoteLibraries:{navidrome:{status:async()=>{navidromeReads++;return navidromeStatus},favorites:async id=>remoteFavorites('navidrome',id),subscribeConfiguration:async changed=>{remoteChanged.navidrome=changed;return()=>{}}},jellyfin:{status:async()=>jellyfinStatus,favorites:async id=>remoteFavorites('jellyfin',id),subscribeConfiguration:async changed=>{remoteChanged.jellyfin=changed;return()=>{}}}}},'./deferredViews':{NavidromeView:()=>null},'./SleepTimerControl':{SleepTimerControl:()=>null},'./playerBar.css':{},...passiveQueueInsertion,'react':{__esModule:true,...hooks,default:React},'react/jsx-runtime':jsx,'react-i18next':{useTranslation:()=>({t:i18n.t.bind(i18n)})},'lucide-react':icons,'../services/audio':{audioService:audio},'../services/plex':{plexService:{getAlbumTracks:key=>readTracks(key)}},'../services/favorites':{favoritesService:{getFavorites:async()=>favorites,toggleFavorite:async()=>true}},'../utils/frontendDiagnostics':{logError:(...args)=>errors.push(args)},'./FavoriteLocalArtwork':{FavoriteLocalArtwork:()=>null},'./PlaybackRequestNotice':{PlaybackRequestNotice:()=>null},'./PlaylistPickerModal':{PlaylistPickerModal:()=>null},'./PlexImage':{PlexImage:()=>null},'./SignalPath':{SignalPath:()=>null},'./SourceAudioBadges':{SourceAudioBadges:()=>null},'./PlaybackOptionsControls':{PlaybackOptionsControls:()=>null}};
const cache=new Map();function load(file){file=path.resolve(file);if(cache.has(file))return cache.get(file);const out={};cache.set(file,out);const code=ts.transpileModule(readFileSync(file,'utf8'),{compilerOptions:{module:ts.ModuleKind.CommonJS,jsx:ts.JsxEmit.ReactJSX,target:ts.ScriptTarget.ES2020}}).outputText;new Function('require','exports',code)(name=>{if(name in deps)return deps[name];if(name.endsWith('/frontendDiagnostics'))return deps['../utils/frontendDiagnostics'];if(name.endsWith('/playbackIntent'))return intents;let resolved=path.resolve(path.dirname(file),name);if(name.startsWith('.')){if(!existsSync(resolved)){resolved+=existsSync(resolved+'.tsx')?'.tsx':'.ts'}return load(resolved)}throw Error(name)},out);return out}
const Favorites=load(path.join(root,'src/components/FavoritesView.tsx')).FavoritesView;
const SourceTabs=load(path.join(root,'src/components/LibrarySourceTabs.tsx')).LibrarySourceTabs;
const fa=(id,source='plex')=>({id,source,title:`Album ${id}`,artist:`Artist ${id}`,path_or_key:id,exists:true,thumb:null,plex_image:null});
const pt=(id)=>({title:`Track ${id}`,artist:`Track artist ${id}`,album_title:`Album ${id}`,duration_ms:123456,media_locator:{kind:'plex',server_id:'fixture',part_key:`/library/parts/${id}/file`}});
const props={config:{},isPlaybackAvailable:true};const button=(tree,label)=>nodes(tree,n=>n.type==='button'&&(n.props.title===label||n.props['aria-label']===label||n.props.children===label))[0];
async function start(){calls.length=0;errors.length=0;favorites=[fa('A'),fa('B')];const h=new Host();let tree=h.render(Favorites,props);await flush();tree=h.render(Favorites,props);nodes(tree,n=>n.type===SourceTabs)[0].props.onChange('plex');tree=h.render(Favorites,props);return{h,tree}}
function open(tree,id){const card=nodes(tree,n=>n.props.onClick&&nodes(n,x=>x.type==='span'&&x.props.children===`Album ${id}`).length)[0];assert(card,`card ${id}`);return card.props.onClick()}
test('favorites: A→Back→B never exposes or plays stale tracks/cover, old finally cannot finish B loading',async()=>{const a=deferred(),b=deferred();readTracks=id=>id==='A'?a.promise:b.promise;const{h,tree}=await start();const pendingA=open(tree,'A');let view=h.render(Favorites,props);button(view,i18n.t('favorites.back')).props.onClick();view=h.render(Favorites,props);const pendingB=open(view,'B');h.render(Favorites,props);a.resolve([pt('A')]);await pendingA;view=h.render(Favorites,props);assert.equal(nodes(view,n=>n.props.children==='Track A').length,0);assert(nodes(view,n=>n.props.children===i18n.t('plex.loading')).length);assert.equal(calls.length,0);b.resolve([pt('B')]);await pendingB;view=h.render(Favorites,props);const row=nodes(view,n=>n.props.onClick&&n.props['aria-disabled']!==undefined&&nodes(n,x=>x.props.children==='Track B').length)[0];row.props.onClick();await flush();assert.equal(calls[0][1][0].title,'Track B');assert.equal(calls[0][1][0].album,'Album B');assert.equal(calls[0][1][0].duration,123.456);h.unmount()});
test('favorites: obsolete errors, tab exit and unmount cannot publish or clear a later context',async()=>{const a=deferred();readTracks=()=>a.promise;const{h,tree}=await start();const pending=open(tree,'A');let view=h.render(Favorites,props);button(view,i18n.t('favorites.back')).props.onClick();view=h.render(Favorites,props);a.reject(Error('OLD'));await pending;assert.equal(errors.length,0);const b=deferred();readTracks=()=>b.promise;const p=open(h.render(Favorites,props),'B');h.unmount();const writes=h.writes;b.resolve([pt('B')]);await p;assert.equal(h.writes,writes)});
test('favorites: reopening clears previous playlist/track actions before new load resolves',async()=>{readTracks=async id=>[pt(id)];const{h,tree}=await start();await open(tree,'A');let v=h.render(Favorites,props);button(v,i18n.t('favorites.back')).props.onClick();v=h.render(Favorites,props);const b=deferred();readTracks=()=>b.promise;const pending=open(v,'B');v=h.render(Favorites,props);assert.equal(nodes(v,n=>n.props.children==='Track A').length,0);const play=button(v,i18n.t('plex.playAll'));play?.props.onClick();await flush();assert.equal(calls.length,0);b.resolve([]);await pending;h.unmount()});
test('favorites source tabs preserve source identity, search and counts without fetching tracks or changing playback',async()=>{
 calls.length=0;errors.length=0;let trackReads=0;readTracks=async()=>{trackReads++;return[]};
 favorites=[{...fa('shared','local'),title:'Local kept'},{...fa('shared','plex'),title:'Plex kept'},{...fa('other','plex'),title:'Other album'}];
 const before=favorites.slice(),h=new Host();h.render(Favorites,props);await flush();let tree=h.render(Favorites,props);
 const search=nodes(tree,n=>n.type==='input'&&n.props.placeholder===i18n.t('favorites.filterPlaceholder'))[0];
 search.props.onChange({target:{value:'kept'}});tree=h.render(Favorites,props);
 for(const source of ['local','plex','local']){
  const tabs=nodes(tree,n=>n.type===SourceTabs);assert.equal(tabs.length,1);
  assert.equal(tabs[0].props.idPrefix,'favorites-source');assert.equal(tabs[0].props.label,i18n.t('favorites.sourceTabs'));
  assert.deepEqual(tabs[0].props.labels,{local:i18n.t('favorites.tabLocal')+' (1)',plex:i18n.t('favorites.tabPlex')+' (2)'});
  tabs[0].props.onChange(source);tree=h.render(Favorites,props);
  assert.equal(nodes(tree,n=>n.type===SourceTabs)[0].props.source,source);
  assert.equal(nodes(tree,n=>n.type==='input')[0].props.value,'kept');
  const titles=nodes(tree,n=>n.type==='span'&&n.props.title&&n.props.className?.includes('font-semibold')&&typeof n.props.children==='string').map(n=>n.props.children);
  assert.deepEqual(titles,[source==='local'?'Local kept':'Plex kept']);
  assert.equal(nodes(tree,n=>n.type==='p'&&n.props.children===i18n.t('favorites.count',{count:1})).length,1);
  const panel=nodes(tree,n=>n.props.id==='favorites-source-panel')[0];assert.equal(panel.props.role,'tabpanel');assert.equal(panel.props['aria-labelledby'],`favorites-source-${source}`);
 }
 assert.deepEqual(favorites,before);assert.equal(trackReads,0);assert.deepEqual(calls,[]);h.unmount();
});
test('Plex duration contract keeps milliseconds, legacy seconds (including >1000s), and unknown distinct',()=>{const{plexTrackDurationSeconds:duration,plexTrackArtist:artist}=load(path.join(W,'src/utils/plexTrackMetadata.ts'));assert.equal(duration(pt('A')),123.456);assert.equal(duration({duration:1801}),1801);assert.equal(duration({duration_ms:0,duration:50}),undefined);assert.equal(duration({duration_ms:NaN}),undefined);assert.equal(duration({}),undefined);assert.equal(artist({artist:'Artist Y',album_title:'Album Z'}),'Artist Y');assert.equal(artist({album_title:'Album Z'}),'')});
test('local favorite resolves multidisc and CUE virtual tracks by existing catalog identity and ordering',async()=>{const{favoriteLocalTracks:loadTracks}=load(path.join(W,'src/utils/favoriteTracks.ts'));const fav=fa('root/Album','local');fav.title='Album';const groups=[{disc:{number:1},tracks:[{item_type:'file',path:'root/Album/CD1/disc.cue/track0001',name:'Cue 1',duration:1801}]},{disc:{number:2},tracks:[{item_type:'file',path:'root/Album/CD2/02.flac',name:'Track 2',duration:241}]}];const seen=[];const service={getLocalAlbums:async()=>[{id:'canonical-id',folder_path:fav.path_or_key,title:'Album'}],getLocalAlbumTracks:async id=>{seen.push(id);return groups},listLocalDirectory:async()=>assert.fail('shallow directory loses multidisc/CUE')};const result=await loadTracks(fav,service);assert.deepEqual(seen,['canonical-id']);assert.deepEqual(result.map(t=>t.uri),groups.flatMap(g=>g.tracks.map(t=>t.path)));assert.equal(result[0].duration,1801);const legacy=await loadTracks({...fav,path_or_key:'legacy'}, {...service,listLocalDirectory:async()=>[{item_type:'directory',path:'dir'},{item_type:'file',path:'legacy/x',name:'x'}]});assert.equal(legacy.length,1);assert.equal(legacy[0].uri,'legacy/x')});
test('PlayerBar unmute after another surface muted never falls back to 100%',async()=>{const Player=load(path.join(root,'src/components/PlayerBar.tsx')).PlayerBar;const status={state:'play',title:'Track',artist:'Artist',album:'Album',duration:30,elapsed:1,current_media:null,volume:{value:0,muted:true,writable:true,available:true,backend:'mpd_software',shared_token:'context-A'}};calls.length=0;const h=new Host(),tree=h.render(Player,{status,health:{state:'available'},route:null,onToggleQueue(){},isQueueOpen:false});await button(tree,i18n.t('player.unmute')).props.onClick();assert.deepEqual(calls,[['mute',{muted:false,token:'context-A'}]]);h.unmount()});
function appExpression(name){const source=readFileSync(path.join(root,'src/App.tsx'),'utf8'),file=ts.createSourceFile('App.tsx',source,ts.ScriptTarget.Latest,true,ts.ScriptKind.TSX);let result;function visit(n){if(ts.isVariableDeclaration(n)&&n.name.getText(file)===name)result=n.initializer.getText(file);ts.forEachChild(n,visit)}visit(file);assert(result,name);return result}
function expression(source,bindings){const out={},code=ts.transpileModule('export const action='+source,{compilerOptions:{module:ts.ModuleKind.CommonJS,target:ts.ScriptTarget.ES2020}}).outputText;new Function('exports',...Object.keys(bindings),code)(out,...Object.values(bindings));return out.action}
function collections(){const pending=new Map(),state={active:null,albums:[],loading:false,errors:[]},generation={current:0},context={},contextRef={current:context},alive={current:true};const bindings={collectionGeneration:generation,collectionContext:context,collectionContextRef:contextRef,collectionAlive:alive,setActiveCollection:v=>state.active=v,setCollectionAlbums:v=>state.albums=v,setLoading:v=>state.loading=v,setLoadingCollection:v=>state.loading=v,logError:(...args)=>state.errors.push(args),getCachedCollectionAlbums:(_s,key)=>{const p=deferred();pending.set(key,p);return p.promise}};const select=expression(appExpression('handleSelectCollection'),bindings);const clear=process.env.AUDIT_BEFORE?()=>{state.active=null}:expression(appExpression('clearCollection'),bindings);return{state,pending,select,clear,contextRef,alive}}
test('collections: A slow/B fast plus obsolete errors cannot overwrite inventory or finish current loading',async()=>{const c=collections();const a=c.select({server_id:'s',rating_key:'A'}),b=c.select({server_id:'s',rating_key:'B'});c.pending.get('B').resolve([{title:'B inventory'}]);await b;c.pending.get('A').resolve([{title:'A stale'}]);await a;assert.deepEqual(c.state.albums,[{title:'B inventory'}]);const old=c.select({server_id:'s',rating_key:'OLD'}),next=c.select({server_id:'s',rating_key:'NEW'});c.pending.get('OLD').reject(Error('obsolete'));await old;assert.equal(c.state.loading,true);assert.deepEqual(c.state.errors,[]);c.pending.get('NEW').resolve([{title:'New'}]);await next;assert.deepEqual(c.state.albums,[{title:'New'}])});
test('collections: Back, changed library/account visit and unmount fence success/error/finally',async()=>{for(const exit of ['back','library','unmount']){const c=collections(),p=c.select({server_id:'s',rating_key:'A'});if(exit==='back')c.clear();if(exit==='library')c.contextRef.current={};if(exit==='unmount')c.alive.current=false;c.state.albums=[{title:'Valid current inventory'}];c.state.loading=true;c.pending.get('A').resolve([{title:'stale'}]);await p;assert.deepEqual(c.state.albums,[{title:'Valid current inventory'}],exit);assert.equal(c.state.loading,true,exit)}});
test('Plex search sends track artist, never album-as-artist, and preserves locator/artwork/duration',async()=>{const source=readFileSync(path.join(root,'src/App.tsx'),'utf8'),file=ts.createSourceFile('App.tsx',source,ts.ScriptTarget.Latest,true,ts.ScriptKind.TSX);let action;function visit(n){if(ts.isJsxAttribute(n)&&n.name.getText(file)==='onClick'&&n.initializer&&ts.isJsxExpression(n.initializer)){const expr=n.initializer.expression,text=expr?.getText(file)??'';if(text.includes('const meta = [')&&text.includes('track.album_title'))action=text}ts.forEachChild(n,visit)}visit(file);assert(action);const meta=load(path.join(W,'src/utils/plexTrackMetadata.ts'));for(const artist of ['Artist Y',undefined]){const track={...pt('X'),title:'Track X',artist,album_title:'Album Z',thumb:{server_id:'s',path:'/image'}};let sent;expression(action,{track,isPlaybackAvailable:true,appPlayback:{run:fn=>fn({current:()=>true})},audioService:{playTracks:async tracks=>sent=tracks},...meta})();await flush();assert.equal(sent[0].artist,artist??'');assert.equal(sent[0].album,'Album Z');assert.equal(sent[0].media_locator,track.media_locator);assert.equal(sent[0].plex_image,track.thumb);assert.equal(sent[0].duration,123.456)}});
test('local Favorites UI plays both ordered discs/CUE tracks with duration, instead of a shallow lsinfo listing',async()=>{const fav=fa('root/Album','local');favorites=[fav];readAlbums=async()=>[{id:'canonical-album',folder_path:fav.path_or_key,title:fav.title}];readDirectory=async()=>[];readLocalTracks=async id=>{assert.equal(id,'canonical-album');return[{disc:{number:1},tracks:[{item_type:'file',name:'Cue One',path:'root/Album/CD1/image.cue/track0001',duration:1801}]},{disc:{number:2},tracks:[{item_type:'file',name:'Disc Two',path:'root/Album/CD2/two.flac',duration:233}]}]};calls.length=0;const h=new Host();h.render(Favorites,props);await flush();let view=h.render(Favorites,props);await open(view,'root/Album');view=h.render(Favorites,props);const row=nodes(view,n=>n.props.onClick&&n.props['aria-disabled']!==undefined&&nodes(n,x=>x.props.children==='Cue One').length)[0];assert(row,'catalog album tracks should be present');row.props.onClick();await flush();assert.deepEqual(calls[0][1].map(t=>t.uri),['root/Album/CD1/image.cue/track0001','root/Album/CD2/two.flac']);assert.equal(calls[0][1][0].duration,1801);h.unmount()});

test('SQLite Local favorites open by exact catalog identity and remain source-scoped beside Plex',async()=>{
 const local=fa('sqlite:42:YWxidW0','local');local.path_or_key='sqlite-album://sqlite:42:YWxidW0';
 const plex={...local,source:'plex',path_or_key:'plex-rating-key'};favorites=[local,plex];
 readAlbums=async()=>[{id:local.id,folder_path:local.path_or_key,title:local.title}];
 readLocalTracks=async id=>{assert.equal(id,local.id);return[{disc:{number:1},tracks:[{item_type:'file',name:'Synthetic Track',path:'sqlite-track://42/YWxidW0vMDEud2F2',title:'Synthetic Track',artist:'Fixture Artist',duration:12}]}]};
 readDirectory=async()=>assert.fail('SQLite favorite must not fall back to a physical or MPD directory lookup');
 const h=new Host();h.render(Favorites,props);await flush();let view=h.render(Favorites,props);
 assert.equal(nodes(view,n=>n.props.children===i18n.t('favorites.missingDisk')).length,0);
 await open(view,local.id);view=h.render(Favorites,props);
 assert.equal(nodes(view,n=>n.props.children==='Synthetic Track').length,1);
 assert.equal(nodes(view,n=>n.props.children===i18n.t('favorites.missingDisk')).length,0);
 button(view,i18n.t('favorites.back')).props.onClick();view=h.render(Favorites,props);
 const remove=nodes(view,n=>n.type==='button'&&n.props.title===i18n.t('favorites.removeFavorite'))[0];assert.ok(remove);
 remove.props.onClick({stopPropagation(){}});await flush();view=h.render(Favorites,props);
 assert.equal(nodes(view,n=>n.props.children===local.title).length,0);
 nodes(view,n=>n.type===SourceTabs)[0].props.onChange('plex');view=h.render(Favorites,props);
 assert.equal(nodes(view,n=>n.props.children===local.title).length,1,'removing a Local favorite with the same ID must not remove Plex');
 h.unmount();
});

test('SQLite favorite cover click opens album details, not Now Playing, and bounds its artwork to the cover frame',async()=>{
 const local=fa('sqlite:42:YWxidW0','local');local.path_or_key='sqlite-album://sqlite:42:YWxidW0';
 favorites=[local];readAlbums=async()=>[{id:local.id,folder_path:local.path_or_key,title:local.title}];
 readLocalTracks=async()=>[{disc:{number:1},tracks:[{item_type:'file',name:'Synthetic Track',path:'sqlite-track://42/YWxidW0vMDEud2F2',title:'Synthetic Track'}]}];
 const h=new Host();h.render(Favorites,props);await flush();let view=h.render(Favorites,props);
 const coverCard=nodes(view,n=>n.props.onClick&&nodes(n,x=>x.type==='img'||x.type==='div'&&x.props.className?.includes('aspect-square')).length)[0];
 assert.ok(coverCard,'favorite cover is inside an album card with a click handler');
 await coverCard.props.onClick();view=h.render(Favorites,props);
 assert.equal(nodes(view,n=>n.type==='h1'&&n.props.children===local.title).length,1,'the click enters album details');
 assert.equal(nodes(view,n=>n.props['data-now-playing-embedded']).length,0,'Favorites has no Now Playing expansion action');
 const coverFrame=nodes(view,n=>n.type==='div'&&n.props.className?.includes('w-52 h-52'))[0];
 assert.ok(coverFrame?.props.className.includes('relative'),'absolute artwork content is contained by the detail cover frame');
 assert.equal(nodes(view,n=>n.type==='img'&&n.props.src==='sqlite-track://42/YWxidW0vMDEud2F2').length,0,'a track locator is never treated as an artwork URL');
 h.unmount();
});

test('SQLite favorite album playback sends canonical media_locator without legacy virtual uri',async()=>{
 const local=fa('sqlite:42:YWxidW0','local');local.path_or_key='sqlite-album://sqlite:42/YWxidW0';favorites=[local];
 readAlbums=async()=>[{id:local.id,folder_path:local.path_or_key,title:local.title}];
 readLocalTracks=async()=>[{disc:{number:1},tracks:[{item_type:'file',name:'Synthetic Track',path:'sqlite-track://42/YWxidW0vMDEud2F2',title:'Synthetic Track',artist:'Fixture',duration:12}]}];
 calls.length=0;const h=new Host();h.render(Favorites,props);await flush();let view=h.render(Favorites,props);await open(view,local.id);view=h.render(Favorites,props);
 const playAlbum=nodes(view,n=>n.type==='button'&&nodes(n,x=>x.type==='span'&&x.props.children===i18n.t('favorites.playAlbum')).length)[0];assert.ok(playAlbum);await playAlbum.props.onClick();await flush();
 assert.equal(calls.length,1);assert.deepEqual(calls[0][1].map(track=>track.media_locator),[{kind:'local',uri:'sqlite-track://42/YWxidW0vMDEud2F2'}]);
 assert.equal(calls[0][1][0].uri,undefined,'the legacy uri field would be rejected before SQLite resolution');
 assert.equal(calls[0][2],0);h.unmount();
});


test('Navidrome favorites tab exists only for a configured connection and leaves Local/Plex counts and actions intact',async()=>{
 navidromeStatus={connection_id:'configured'};
 try{
  const h=new Host();let tree=h.render(Favorites,props);await flush();tree=h.render(Favorites,props);
  const tabs=nodes(tree,n=>n.type===SourceTabs)[0];assert.deepEqual(tabs.props.sources,['local','plex','navidrome']);assert.equal(tabs.props.labels.navidrome,'Subsonic (0)');
  tabs.props.onChange('navidrome');tree=h.render(Favorites,props);
  const content=nodes(tree,n=>n.props.favoritesOnly&&n.props.embedded)[0];assert.ok(content);assert.equal(content.props.available,true);content.props.onFavoritesChange(3,'configured');tree=h.render(Favorites,props);assert.equal(nodes(tree,n=>n.type===SourceTabs)[0].props.labels.navidrome,'Subsonic (3)');
  nodes(tree,n=>n.type===SourceTabs)[0].props.onChange('local');tree=h.render(Favorites,props);assert.equal(nodes(tree,n=>n.props.favoritesOnly).length,0);h.unmount();
 }finally{navidromeStatus={connection_id:null};}
});

const remoteProps={config:{sources:{local:true,plex:true,navidrome:true,jellyfin:true}},isPlaybackAvailable:true};
const albumsOf=n=>Array.from({length:n},(_,i)=>({id:String(i)}));
async function favoritesScreen(run){
 const h=new Host();const render=async()=>{h.render(Favorites,remoteProps);await flush();await flush();return h.render(Favorites,remoteProps);};
 const tabs=tree=>nodes(tree,n=>n.type===SourceTabs)[0].props;
 navidromeStatus={connection_id:'sub-1'};jellyfinStatus={connection_id:'jelly-1'};
 try{await run({h,render,tabs});}finally{h.unmount();navidromeStatus={connection_id:null};jellyfinStatus={connection_id:null};remoteFavorites=async()=>[];}
}

test('Favorites numbers all four sources on opening, without a tab being clicked, and keeps them across tabs and visits',async()=>{
 favorites=[fa('L','local'),fa('P1'),fa('P2')];remoteFavorites=async(kind)=>albumsOf(kind==='navidrome'?3:4);
 const reads=[];
 await favoritesScreen(async({render,tabs})=>{
  remoteFavorites=async(kind,id)=>{reads.push([kind,id]);return albumsOf(kind==='navidrome'?3:4);};
  let tree=await render();
  const numbers=()=>Object.fromEntries(Object.entries(tabs(tree).labels).map(([k,v])=>[k,v.match(/\((\d+)\)/)?.[1]]));
  assert.deepEqual(numbers(),{navidrome:'3',jellyfin:'4',local:'1',plex:'2'});
  assert.deepEqual(reads,[['navidrome','sub-1'],['jellyfin','jelly-1']]);
  for(const tab of ['navidrome','plex','jellyfin','local']){tabs(tree).onChange(tab);tree=await render();assert.deepEqual(numbers(),{navidrome:'3',jellyfin:'4',local:'1',plex:'2'},tab);}
 });
 await favoritesScreen(async({render,tabs})=>{remoteFavorites=async()=>albumsOf(2);const tree=await render();assert.equal(tabs(tree).labels.jellyfin,'Jellyfin (2)');});
});

test('Favorites never lets a late or foreign reply replace a remote number, and shows none when it cannot know',async()=>{
 favorites=[];const waiting=[];
 await favoritesScreen(async({render,tabs})=>{
  remoteFavorites=(kind,id)=>{const d=deferred();waiting.push({kind,id,...d});return d.promise;};
  let tree=await render();
  assert.equal(tabs(tree).labels.navidrome,'Subsonic');assert.equal(tabs(tree).labels.jellyfin,'Jellyfin');
  tabs(tree).onChange('navidrome');tree=await render();
  const content=()=>nodes(tree,n=>n.props.favoritesOnly&&n.props.embedded)[0].props;
  content().onFavoritesChange(5,'sub-1');tree=await render();
  for(const read of waiting.filter(r=>r.kind==='navidrome'))read.resolve(albumsOf(9));tree=await render();
  assert.equal(tabs(tree).labels.navidrome,'Subsonic (5)','the open tab is newer');
  content().onFavoritesChange(1,'sub-0');tree=await render();
  assert.equal(tabs(tree).labels.navidrome,'Subsonic (5)','another connection is ignored');
  content().onFavoritesChange(4,'sub-1');tree=await render();
  assert.equal(tabs(tree).labels.navidrome,'Subsonic (4)','unfavoriting shows at once');

  // Jellyfin fails: no number, not a zero.
  for(const read of waiting.filter(r=>r.kind==='jellyfin'))read.reject(Error('offline'));tree=await render();
  assert.equal(tabs(tree).labels.jellyfin,'Jellyfin');

  // Another account: the old number goes, an old reply is dropped, the new one counts.
  tabs(tree).onChange('local');tree=await render();
  const old=waiting.filter(r=>r.kind==='navidrome').at(-1);
  navidromeStatus={connection_id:'sub-2'};waiting.length=0;remoteChanged.navidrome();tree=await render();
  assert.equal(tabs(tree).labels.navidrome,'Subsonic');
  old.resolve(albumsOf(7));tree=await render();
  assert.equal(tabs(tree).labels.navidrome,'Subsonic');
  assert.deepEqual(waiting.map(r=>r.id),['sub-2']);waiting[0].resolve(albumsOf(2));tree=await render();
  assert.equal(tabs(tree).labels.navidrome,'Subsonic (2)');

  // Disconnected: the tab goes away with its number.
  navidromeStatus={connection_id:null};remoteChanged.navidrome();tree=await render();
  assert.ok(!tabs(tree).sources.includes('navidrome'));
 });
});

test('Favorites follows enabled sources and discards an obsolete Navidrome status after disabling it',async()=>{
 const h=new Host(),pending=deferred();const disabled={config:{sources:{local:false,plex:false,navidrome:false}},isPlaybackAvailable:true},enabled={...disabled,config:{sources:{local:false,plex:false,navidrome:true}}};
 const before=navidromeReads;
 try{let tree=h.render(Favorites,disabled);await flush();tree=h.render(Favorites,disabled);assert.equal(navidromeReads,before);assert.equal(nodes(tree,n=>n.type===SourceTabs).length,0);
  navidromeStatus=pending.promise;h.render(Favorites,enabled);assert.equal(navidromeReads,before+1);h.render(Favorites,disabled);pending.resolve({connection_id:'obsolete'});await flush();tree=h.render(Favorites,disabled);assert.equal(nodes(tree,n=>n.type===SourceTabs).length,0);
  navidromeStatus={connection_id:'current'};h.render(Favorites,enabled);await flush();tree=h.render(Favorites,enabled);assert.deepEqual(nodes(tree,n=>n.type===SourceTabs)[0].props.sources,['navidrome']);
 }finally{h.unmount();navidromeStatus={connection_id:null};}
});
