import { volumeHookFrom } from "../src/utils/volumeHookForTests.mjs";
import { sourceEnabled } from "../src/utils/musicSources.ts";
import { NowPlayingFullscreen } from "../src/utils/nowPlayingFullscreen.ts";
import { NowPlayingIdle } from "../src/utils/nowPlayingIdle.ts";
import * as instrumentModels from "../src/utils/instrumentModels.ts";
import * as instrumentMotion from "../src/utils/instrumentMotion.ts";
import * as layoutHelpers from "../src/utils/nowPlayingLayout.ts";
import * as psychoScene from "../src/utils/psychoScene.ts";
import * as psychoPalette from "../src/utils/psychoPalette.ts";
import { passiveQueueInsertion } from "./support/passiveQueueInsertion.mjs";
import * as queuePresentationHelpers from "../src/utils/queuePresentation.ts";
import { LocalPlaybackThumbnail } from "../src/utils/localPlaybackThumbnail.ts";
import { createLocalCoverBatch } from "../src/utils/localCoverBatch.ts";
import { createLocalSourceReadQueue } from "../src/utils/localSourceReadQueue.ts";
import * as directVolumeHelpers from "../src/utils/signalPath.ts";
import * as playbackIntents from "../src/utils/playbackIntent.ts";
import * as playbackNoticeHelpers from "../src/utils/playbackNoticePresentation.ts";
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';
import ts from 'typescript';
import React from 'react';
import * as jsx from 'react/jsx-runtime';
import { renderToStaticMarkup } from 'react-dom/server';
import * as icons from 'lucide-react';
import i18next from 'i18next';
import { nowPlayingWindowBounds, queueItemArtwork, queueItemIsCurrent, queueVisibleRange, QueuePreviewReader, playConfirmedQueuePosition } from '../src/utils/nowPlayingPresentation.ts';
import { analyzerOwnerMatches } from '../src/utils/nowPlayingHosting.ts';
import { signalPathInformation, requiresDeviceVolumeControl } from '../src/utils/signalPath.ts';
const i18n=i18next.createInstance();await i18n.init({lng:'en',resources:Object.fromEntries(['en','pt-BR'].map(l=>[l,{translation:JSON.parse(readFileSync(new URL(`../src/locales/${l}.json`,import.meta.url)))}]))});
globalThis.window={localStorage:{getItem:()=>null,setItem(){}},screen:{availWidth:1920,availHeight:1040},crypto:{randomUUID:()=> 'synthetic-session'},setTimeout,clearTimeout,addEventListener(){},removeEventListener(){}};
const dependencies={'../../utils/instrumentModels':instrumentModels,'../utils/instrumentMotion':instrumentMotion,'../utils/nowPlayingFullscreen':{NowPlayingFullscreen},'./TrackLyrics':{TrackLyrics:()=>null},'./DirectVolumeChoiceDialog':{DirectVolumeChoiceDialog:()=>null},'./SleepTimerControl':{SleepTimerControl:()=>null},'./playerBar.css':{},'../utils/nowPlayingLayout':layoutHelpers,'../utils/playbackNoticePresentation':playbackNoticeHelpers,'../../utils/psychoScene':psychoScene,'../../utils/psychoPalette':psychoPalette,'../../utils/psychoPainter':{createPsychoPainter:()=>({busy:false,separate:true,ask:()=>true,dispose(){}})},...passiveQueueInsertion,'../utils/queuePresentation':queuePresentationHelpers,'../utils/localCoverBatch':{createLocalCoverBatch},'../utils/localSourceReadQueue':{createLocalSourceReadQueue,localSourceReadQueue:createLocalSourceReadQueue()},'../utils/sqliteExperimentalMode':{isSqliteCatalogEnabled:()=>true},'./config':{ensureDirectOutputChoice:async()=>{}},'../utils/playbackIntent':{...playbackIntents,beginPlaybackIntent:()=>({current:()=>true,confirmCurrent:async()=>true,token:Promise.resolve(null),cancel(){}}),configurePlaybackIntents(){}},'../utils/useNavidromeQueueArtwork':{useNavidromeQueueArtwork:()=>item=>item},'../utils/useLocalQueueArtwork':{useLocalQueueArtwork:()=>item=>item},'react':{...React,default:React},'react/jsx-runtime':jsx,'lucide-react':icons,'react-i18next':{useTranslation:()=>({t:i18n.t.bind(i18n)})},'../utils/nowPlayingHosting':{analyzerOwnerMatches},'../utils/signalPath':{...directVolumeHelpers,signalPathInformation,requiresDeviceVolumeControl},'../utils/nowPlayingPresentation':{nowPlayingWindowBounds,queueItemArtwork,queueItemIsCurrent,queueVisibleRange,QueuePreviewReader,playConfirmedQueuePosition},'./nowPlaying.css':{},'../utils/frontendDiagnostics':{logError(){}}};
const compile=(file,extra={})=>{const js=ts.transpileModule(readFileSync(new URL(`../src/${file}`,import.meta.url),'utf8'),{fileName:file,compilerOptions:{jsx:ts.JsxEmit.ReactJSX,module:ts.ModuleKind.CommonJS,target:ts.ScriptTarget.ES2020}}).outputText;const ex={};new Function('require','exports',js)(name=>{if(name==='../utils/useVolumeControl')return volumeHookFrom({...dependencies,...extra});assert.ok(name in extra||name in dependencies,name);return extra[name]??dependencies[name];},ex);return ex;};
dependencies['./PlexImage']={PlexImage:({alt,className})=>React.createElement('div',{'data-plex-artwork':true,'aria-label':alt,className})};
dependencies['./TrackArtwork']=compile('components/TrackArtwork.tsx');
dependencies['../TrackArtwork']=dependencies['./TrackArtwork'];
dependencies['./AnalyzerUnavailableNotice']=compile('components/visualizer/AnalyzerUnavailableNotice.tsx');
dependencies['./SignalPath']=compile('components/SignalPath.tsx');
dependencies['./PlaybackOptionsControls']=compile('components/PlaybackOptionsControls.tsx',{'../services/audio':{audioService:{changePlaybackOption:async()=>{throw new Error('unexpected option request');}}}});
const graph=name=>({[name]:props=>React.createElement('svg',{'aria-label':props.label??name,role:'img',viewBox:'0 0 480 120',preserveAspectRatio:'none',style:{width:'100%',height:name==='VuHorizontal'?28:'100%'}},Array.from({length:40},(_,i)=>React.createElement('rect',{key:i,x:i*12,y:120-(25+(i*17)%85),width:8,height:25+(i*17)%85,rx:1,fill:'#E5A00D',opacity:.6})))});
for(const name of ['InstrumentCanvas','AnalogVu','SpectrumCanvas','SpectrumNeon','SpectrumSegmented','VuHorizontal']) dependencies[`./${name}`]=graph(name);
dependencies['./visualizer/VisualizerPanel']=compile('components/visualizer/VisualizerPanel.tsx',{'../../utils/instrumentModels':instrumentModels});
dependencies['../utils/playerNavigation']={currentMediaKey:media=>JSON.stringify(media)};
dependencies['./SourceAudioBadges']={SourceAudioBadges:()=>null};
dependencies['./NowPlayingImmersive']=compile('components/NowPlayingImmersive.tsx',{'../utils/nowPlayingIdle':{NowPlayingIdle}});
dependencies['./NowPlayingLayoutPicker']=compile('components/NowPlayingLayoutPicker.tsx');
dependencies['./visualizer/PsychoVisualizer']=compile('components/visualizer/PsychoVisualizer.tsx');
const {NowPlayingPresentation:View}=compile('components/NowPlayingPresentation.tsx');
const snapshot={route:{mode:'shared',endpoint:'default'},health:{state:'available'},playback:{state:'play',elapsed:57,duration:185,audio_format:'96000:24:2',current_media:{kind:'local',uri:'synthetic.flac',queue_index:1},title:'A synthetic song with a deliberately long title that remains above the playback controls',artist:'Synthetic artist',album:'Synthetic album',volume:{value:43,muted:false,writable:true,available:true,backend:'pipewire'},is_updating:false}};
const props={snapshot,levels:{leftRms:.2,rightRms:.3,leftPeak:.4,rightPeak:.5,spectrum:Array(48).fill(.2)},fullscreen:false,queueOpen:false,queue:null,analyzerAvailable:true,analyzerInactiveLabel:'Unavailable',controlFailed:false,isSeeking:false,seekValue:57};
for(const name of ['onSeekStart','onSeekChange','onSeekCommit','onPrevious','onTogglePlay','onNext','onVolume','onMute','onQueue','onFullscreen','onClose'])props[name]=()=>{};
const nodes=(tree,pred)=>Array.isArray(tree)?tree.flatMap(n=>nodes(n,pred)):!tree||typeof tree!=='object'?[]:[...(pred(tree)?[tree]:[]),...nodes(tree.props?.children,pred)];
test('presentation renders long metadata, all controls and confirmed horizontal signal in both languages/window modes',async()=>{
 for(const lng of ['en','pt-BR']){await i18n.changeLanguage(lng);for(const fullscreen of [false,true]){
  const html=renderToStaticMarkup(React.createElement(View,{...props,fullscreen,queueOpen:true,queue:React.createElement('aside',{id:'now-playing-queue'},'Synthetic queue')}));
  assert.match(html,/Synthetic artist/);assert.match(html,/Synthetic album/);assert.doesNotMatch(html,/aria-haspopup="dialog"|data-signal-info/);assert.match(html,/96 kHz/);assert.match(html,/24-bit/);assert.match(html,/np-signal-stages/);assert.doesNotMatch(html,/data-route-conditions|data-alsa-observation/);assert.match(html,/aria-controls="now-playing-queue"/);assert.match(html,/aria-expanded="true"/);assert.doesNotMatch(html,/nowPlaying\.|player\.seek/i);assert.match(html,/data-signal-summary/);assert.doesNotMatch(html,/data-bitperfect/);
  for(const label of [i18n.t('player.previous'),i18n.t('player.pause'),i18n.t('player.next'),i18n.t('nowPlaying.seek'),i18n.t('signalPath.volume')])assert.ok(html.includes(label),label);
 }}await i18n.changeLanguage('en');
});
test('Simple mode keeps the selected live visualizer accessible in the standard layout without changing playback controls',()=>{
 const simple={...props,snapshot:{...snapshot,usageMode:'simple'}};
 const audiophile=renderToStaticMarkup(React.createElement(View,simple));
  assert.match(audiophile,/class="np-audiophile-meta"/);
 assert.doesNotMatch(audiophile,/data-usage-mode/);
 assert.match(audiophile,/data-visualizer-density="standard"/);
 assert.match(audiophile,/aria-label="Level meters \+ Spectrum"/);
 assert.ok(audiophile.includes(i18n.t('nowPlaying.visualizer.previousMode')));
 assert.ok(audiophile.includes(i18n.t('nowPlaying.visualizer.nextMode')));
 for(const label of [i18n.t('player.previous'),i18n.t('player.pause'),i18n.t('player.next'),i18n.t('nowPlaying.seek')])assert.ok(audiophile.includes(label));
 const simplePsycho=renderToStaticMarkup(React.createElement(View,{...simple,layout:'psycho'}));
 assert.doesNotMatch(simplePsycho,/data-psycho-density="compact"/);
 assert.doesNotMatch(simplePsycho,/data-usage-mode/);
 const full=renderToStaticMarkup(React.createElement(View,{...props,layout:'audiophile'}));
 assert.match(full,/data-visualizer-density="standard"/);
 assert.doesNotMatch(full,/data-psycho-density="compact"/);
 const css=readFileSync(new URL('../src/components/nowPlaying.css',import.meta.url),'utf8');
 assert.match(css,/data-visualizer-density="compact"[\s\S]*?height: clamp\(104px,14cqh,132px\)/);
 assert.match(css,/np-psycho-stage-compact[\s\S]*?height: clamp\(150px,22cqh,200px\)/);
 assert.match(css,/data-usage-mode="simple"\]\.np-look-psycho \.np-media[\s\S]*?grid-template-rows: minmax\(150px,1fr\) auto/);
});
test('queue/fullscreen/close are distinct callbacks; only playback controls submit playback actions',()=>{
 const calls=[];const p={...props};for(const name of Object.keys(p).filter(n=>n.startsWith('on')))p[name]=(...args)=>calls.push([name,...args]);
 const tree=View(p);const byLabel=label=>nodes(tree,n=>n.type==='button'&&n.props['aria-label']===label)[0];
 byLabel(i18n.t('nowPlaying.showQueue')).props.onClick();byLabel(i18n.t('nowPlaying.enterFullscreen')).props.onClick();byLabel(i18n.t('nowPlaying.close')).props.onClick();assert.deepEqual(calls,[['onQueue'],['onFullscreen'],['onClose']]);
 byLabel(i18n.t('player.pause')).props.onClick();byLabel(i18n.t('player.next')).props.onClick();byLabel(i18n.t('player.previous')).props.onClick();assert.deepEqual(calls.slice(3),[['onTogglePlay'],['onNext'],['onPrevious']]);
 const seek=nodes(tree,n=>n.type==='input'&&n.props['aria-label']===i18n.t('nowPlaying.seek'))[0];seek.props.onChange({target:{value:'60'}});seek.props.onKeyUp({key:'ArrowRight',currentTarget:{value:'60'}});assert.deepEqual(calls.slice(-3),[['onSeekStart'],['onSeekChange',60],['onSeekCommit',60]]);
});
test('Now Playing progress thumb and rail share one centered control at 0, 50 and 100 percent',()=>{
 for(const elapsed of [0,92.5,185]){
  const tree=View({...props,snapshot:{...snapshot,playback:{...snapshot.playback,elapsed}},layout:'psycho'});
  const control=nodes(tree,n=>n.props?.className==='np-progress-control')[0];
  assert.ok(control,'the rail and range share a fixed-height control box');
  const range=nodes(control,n=>n.type==='input'&&n.props['aria-label']===i18n.t('nowPlaying.seek'))[0];
  const rail=nodes(control,n=>n.props?.className==='np-progress-track')[0];
  const fill=nodes(rail,n=>n.props?.className==='np-progress-fill')[0];
  assert.equal(Number(range.props.value),elapsed);
  assert.equal(fill.props.style.width,`${elapsed/185*100}%`);
 }
 const css=readFileSync(new URL('../src/components/nowPlaying.css',import.meta.url),'utf8');
 assert.match(css,/\.np-progress-control \{[^}]*height: 16px/);
 assert.match(css,/\.np-progress-track \{[^}]*top: 50%; height: 16px/);
 assert.match(css,/\.np-progress-control input\[type="range"\] \{[^}]*height: 16px; margin: 0/);
 assert.match(css,/::-webkit-slider-runnable-track \{ height: 3px/);
 assert.match(css,/::-webkit-slider-thumb \{[^}]*height: 10px; margin-top: -3\.5px/);
});
test('unavailable playback disables seek, transport and volume and shows neutral failure',()=>{
 const p={...props,snapshot:{...snapshot,health:{state:'unavailable',reason:'socket_unavailable'}},controlFailed:true};const tree=View(p);
 for(const n of nodes(tree,n=>n.type==='input'||n.type==='button'&&[i18n.t('player.previous'),i18n.t('player.pause'),i18n.t('player.next'),i18n.t('player.mute')].includes(n.props['aria-label'])))assert.equal(n.props.disabled,true);
 const html=renderToStaticMarkup(React.createElement(View,p));assert.match(html,/could not be completed|failed|unavailable/i);assert.doesNotMatch(html,/96 kHz/);
});
test('virtual queue shares artwork/actions and retains duplicate positions/current paused identity',async()=>{
 const local={title:'Duplicated song',artist:'Artist',media_locator:{kind:'local',uri:'same.flac'}};
 let stateIndex=0;const calls=[],states=[{items:[local,local],phase:'ready'},{top:0,height:480},false,false];
 const hooks={...React,default:React,useState:initial=>[states[stateIndex++]??initial,()=>{}],useEffect(){},useLayoutEffect(){},useId:()=> "queue-filter-test",useMemo:fn=>fn(),useRef:initial=>({current:initial})};
 const {NowPlayingQueue}=compile('components/NowPlayingQueue.tsx',{'react':hooks,'../services/audio':{audioService:{getQueue:async()=>{calls.push('read');return[local,local];},playQueueIndex:async index=>calls.push(['play',index]),clearQueue:async()=>calls.push('clear')}}});
 const tree=NowPlayingQueue({open:true,available:true,status:{...snapshot.playback,state:'pause',current_media:{kind:'local',uri:'same.flac',queue_index:1}}});
 const rows=nodes(tree,n=>n.type==='li');assert.equal(rows.length,2);assert.equal(rows[0].props['aria-current'],undefined);assert.equal(rows[1].props['aria-current'],'true');assert.equal(rows[1].props['aria-posinset'],2);assert.deepEqual(calls,[]);
 nodes(rows[1],n=>n.props?.className==='np-queue-track')[0].props.onClick({});nodes(rows[1],n=>n.props?.className==='np-queue-track')[0].props.onClick({});for(let i=0;i<12;i++)await Promise.resolve();assert.deepEqual(calls,['read',['play',1]]);
 nodes(tree,n=>n.type==='button'&&n.props['aria-label']===i18n.t('queue.clear'))[0].props.onClick();for(let i=0;i<12;i++)await Promise.resolve();assert.equal(calls.at(-1),'clear');
});
const flush=async()=>{for(let i=0;i<20;i++)await Promise.resolve();};
const owner={host:'main',sessionId:'synthetic-session',generation:1};
test('seek gesture submits once through the real service, in both hosts, with the slider seconds unchanged',async()=>{
 for(const embedded of [true,false]){
  const calls=[];
  const {audioService}=compile('services/audio.ts',{'@tauri-apps/api/core':{invoke:async(command,args)=>calls.push([command,args])},'../utils/frontendDiagnostics':{diagnosticInvoke:(invoke,command,args)=>invoke(command,args)},'../types/audio':{},'../types/local':{},'../utils/localArtwork':{}});
  const hooks={...React,default:React,useEffect(){},useState:value=>[value,()=>{}],useRef:value=>({current:value})};
  const {NowPlayingHost}=compile('components/NowPlayingHost.tsx',{'react':hooks,'./NowPlayingPresentation':{NowPlayingPresentation:View},'./NowPlayingQueue':{NowPlayingQueue:()=>null},'@tauri-apps/api/event':{},'@tauri-apps/api/window':{},'../services/audio':{audioService},'../services/nowPlayingWindow':{}});
  const host=NowPlayingHost({snapshot,owner:{...owner,host:embedded?'main':'now-playing'},embedded,onReady(){}});
  const tree=View(host.props);const seek=nodes(tree,node=>node.type==='input'&&node.props['aria-label']===i18n.t('nowPlaying.seek'))[0];
  assert.equal(seek.props.max,snapshot.playback.duration);
  seek.props.onPointerDown();seek.props.onChange({target:{value:'60'}});seek.props.onChange({target:{value:'62.5'}});assert.deepEqual(calls,[]);
  seek.props.onPointerUp({currentTarget:{value:'62.5'}});await flush();assert.deepEqual(calls,[['seek_playback',{seconds:62.5}]]);
  seek.props.onKeyUp({key:'Tab',currentTarget:{value:'62.5'}});await flush();assert.equal(calls.length,1);
  seek.props.onKeyUp({key:'ArrowRight',currentTarget:{value:'63'}});await flush();assert.deepEqual(calls.at(-1),['seek_playback',{seconds:63}]);
 }
});

test('seek handlers keep unavailable or transferring hosts from submitting transport commands',async()=>{
 const calls=[];const hooks={...React,default:React,useEffect(){},useState:value=>[value,()=>{}],useRef:value=>({current:value})};
 const {NowPlayingHost}=compile('components/NowPlayingHost.tsx',{'react':hooks,'./NowPlayingPresentation':{NowPlayingPresentation:View},'./NowPlayingQueue':{NowPlayingQueue:()=>null},'@tauri-apps/api/event':{},'@tauri-apps/api/window':{},'../services/audio':{audioService:{seek:async()=>calls.push('seek')}},'../services/nowPlayingWindow':{}});
 for(const extra of [{busy:true},{owner:null},{snapshot:{...snapshot,health:{state:'unavailable',reason:'socket_unavailable'}}}]){
  const host=NowPlayingHost({snapshot,owner,embedded:true,onReady(){},...extra});host.props.onSeekCommit(62.5);await flush();
 }
 assert.deepEqual(calls,[]);
});

// Explicit hook renders model local state and playback updates. Native range
// event ordering/WebKitGTK and actual PCM consumption are not simulated here.
function seekControlHarness(kind,invoke){
 const slots=[],effects=[];let cursor=0,effectIndex=0;
 const hooks={...React,default:React,
  useState:initial=>{const i=cursor++;slots[i]??={value:initial};return[slots[i].value,value=>{slots[i].value=value;}];},
  useRef:initial=>{const i=cursor++;return slots[i]??={current:initial};},
  useEffect:(fn,deps)=>{const i=cursor++;const index=effectIndex++;const previous=slots[i];
   if(!previous||deps.some((value,n)=>!Object.is(value,previous[n]))){slots[i]=deps;if(index<2)effects.push(fn);}
  },
 };
 const {audioService}=compile('services/audio.ts',{'@tauri-apps/api/core':{invoke},'../utils/frontendDiagnostics':{diagnosticInvoke:(native,command,args)=>native(command,args)},'../types/audio':{},'../types/local':{},'../utils/localArtwork':{}});
 const component=kind==='bar'
  ?compile('components/PlayerBar.tsx',{'react':hooks,'../services/audio':{audioService}}).PlayerBar
  :compile('components/NowPlayingHost.tsx',{'react':hooks,'./NowPlayingPresentation':{NowPlayingPresentation:View},'./NowPlayingQueue':{NowPlayingQueue:()=>null},'@tauri-apps/api/event':{},'@tauri-apps/api/window':{},'../services/audio':{audioService},'../services/nowPlayingWindow':{}}).NowPlayingHost;
 return playback=>{
  cursor=0;effectIndex=0;effects.length=0;
  const rendered=kind==='bar'?component({status:playback,health:snapshot.health,route:snapshot.route,onToggleQueue(){},isQueueOpen:false})
   :component({snapshot:{...snapshot,playback},owner:{...owner,host:kind==='embedded'?'main':'now-playing'},embedded:kind==='embedded',onReady(){}});
  for(const effect of effects)effect();
  const tree=kind==='bar'?rendered:View(rendered.props);
  return nodes(tree,n=>n.type==='input'&&n.props.type==='range')[0];
 };
}

test('PlayerBar and both Now Playing controls send identical single seeks across drag, playback updates and delayed ACK',async()=>{
 for(const kind of ['bar','embedded','detached']){
  const calls=[];let acknowledge;
  const render=seekControlHarness(kind,(command,args)=>{calls.push([command,args]);return new Promise(resolve=>acknowledge=resolve);});
  let playback={...snapshot.playback,duration:445.215};
  for(const target of [260,312,342]){
   let seek=render(playback);
   seek.props.onPointerDown(kind==='bar'?{pointerId:1,currentTarget:{value:String(seek.props.value)}}:undefined);seek=render(playback);
   seek.props.onChange({target:{value:String(target)}});seek=render(playback);
   playback={...playback,elapsed:playback.elapsed+1};seek=render(playback);
   assert.equal(seek.props.value,target,'normal telemetry does not overwrite the drag');
   const count=calls.length;
   const release={target:{value:String(target)},currentTarget:{value:String(target)}};
   seek.props.onPointerUp(kind==='bar'?{...release,pointerId:1}:release);
   await flush();assert.deepEqual(calls.slice(count),[['seek_playback',{seconds:target}]]);
   assert.equal(typeof seek.props.onPointerUp,'function');
   assert.equal(seek.props.onMouseUp,undefined);
   playback={...playback,elapsed:target+.073};render(playback);
   playback={...playback,elapsed:target+.157};render(playback);
   acknowledge();await flush();render(playback);
   for(const elapsed of [target+.482,target+.482]){
    playback={...playback,elapsed};seek=render(playback);assert.equal(seek.props.value,elapsed);
   }
   assert.equal(calls.length,count+1,'ACK and frozen telemetry issue no implicit transport commands');
  }
  assert.deepEqual(calls,[260,312,342].map(seconds=>['seek_playback',{seconds}]));
 }
});

test('all three seek controls preserve paused/stopped state and never compensate a rejected IPC with transport',async()=>{
 for(const kind of ['bar','embedded','detached'])for(const state of ['pause','stop']){
  const calls=[];const render=seekControlHarness(kind,async(command,args)=>{calls.push([command,args]);throw new Error('synthetic seek rejection');});
  const playback={...snapshot.playback,state};let seek=render(playback);
  seek.props.onPointerDown(kind==='bar'?{pointerId:1,currentTarget:{value:String(seek.props.value)}}:undefined);seek=render(playback);
  seek.props.onChange({target:{value:'62.5'}});seek=render(playback);
  const release={target:{value:'62.5'},currentTarget:{value:'62.5'}};
  seek.props.onPointerUp(kind==='bar'?{...release,pointerId:1}:release);
  await flush();render(playback);
  assert.deepEqual(calls,[['seek_playback',{seconds:62.5}]]);assert.equal(playback.state,state);
 }
});

test('shared host filters old generations, stops on cleanup and ignores disposed events',async()=>{
 const effects=[],listeners=new Map(),calls=[],setters=[];let lease;
 const hooks={...React,default:React,useEffect:fn=>effects.push(fn),useState:v=>[v,value=>setters.push(value)],useRef:v=>({current:v})};
 const event={listen:async(name,fn)=>{listeners.set(name,fn);return ()=>{listeners.delete(name);calls.push('unlisten');};}};
 const services={AUDIO_LEVEL_EVENT:'level',ANALYZER_STATUS_EVENT:'analyzer',startAudioAnalyzer:async (received,leaseId)=>{lease=leaseId;assert.equal(received,owner);calls.push('start');},stopAudioAnalyzer:async received=>{assert.equal(received,owner);calls.push('stop');}};
 const {NowPlayingHost}=compile('components/NowPlayingHost.tsx',{'react':hooks,'./NowPlayingPresentation':{NowPlayingPresentation:View},'./NowPlayingQueue':{NowPlayingQueue:()=>null},'@tauri-apps/api/event':event,'@tauri-apps/api/window':{getCurrentWindow:()=>({isFullscreen:async()=>false})},'../services/audio':{audioService:{}},'../services/nowPlayingWindow':services});
 NowPlayingHost({snapshot,owner,embedded:true,onReady:()=>calls.push('ready')});const cleanup=effects[2]();await flush();assert.deepEqual(calls,['start','ready']);
 const old=listeners.get('level');const before=setters.length;old({payload:{owner:{...owner,generation:0,leaseId:lease},data:props.levels}});assert.equal(setters.length,before);old({payload:{owner:{...owner,leaseId:'obsolete-cycle'},data:props.levels}});assert.equal(setters.length,before);old({payload:{owner:{...owner,leaseId:lease},data:props.levels}});assert.equal(setters.at(-1),props.levels);
 cleanup();await flush();assert.equal(calls.at(-1),'stop');const after=setters.length;old({payload:{owner:{...owner,leaseId:lease},data:props.levels}});assert.equal(setters.length,after);assert.equal(listeners.size,0);
});
test('closing before listener readiness never starts a reader and removes late listeners',async()=>{
 const effects=[],calls=[];let resolve;const pending=new Promise(r=>resolve=r);const hooks={...React,default:React,useEffect:fn=>effects.push(fn),useState:v=>[v,()=>{}],useRef:v=>({current:v})};
 const {NowPlayingHost}=compile('components/NowPlayingHost.tsx',{'react':hooks,'./NowPlayingPresentation':{NowPlayingPresentation:View},'./NowPlayingQueue':{NowPlayingQueue:()=>null},'@tauri-apps/api/event':{listen:async()=>{await pending;return()=>calls.push('unlisten');}},'@tauri-apps/api/window':{},'../services/audio':{audioService:{}},'../services/nowPlayingWindow':{startAudioAnalyzer:async()=>calls.push('start'),stopAudioAnalyzer:async()=>calls.push('stop')}});
 NowPlayingHost({snapshot,owner,embedded:true,onReady(){}});const cleanup=effects[2]();cleanup();resolve();await flush();assert.deepEqual(calls,['unlisten','unlisten']);
});
test('window service reuses one window, waits for nonce readiness and sizes the main monitor',async()=>{
 let existing={setFocus:async()=>calls.push('focus'),once:async()=>()=>{}};let options;const calls=[],listeners=new Map();
 class WebviewWindow{static async getByLabel(){return existing;}constructor(label,o){assert.equal(label,'now-playing');options=o;existing=this;calls.push('create');}async once(name,fn){if(name==='tauri://created')fn();return()=>{};}}
 const area={position:{x:-1920,y:0},size:{width:1920,height:1040}};
 const ex=compile('services/nowPlayingWindow.ts',{'@tauri-apps/api/event':{listen:async(name,fn)=>{listeners.set(name,fn);return()=>listeners.delete(name);},emitTo:async(label,event,data)=>{listeners.get('now-playing://host-reply')?.({payload:{requestId:data.requestId,runtime:'synthetic-runtime',ok:true}});}},'@tauri-apps/api/core':{invoke:async()=>{}},'@tauri-apps/api/webviewWindow':{WebviewWindow},'@tauri-apps/api/window':{currentMonitor:async()=>({workArea:area,scaleFactor:1.25})}});
 assert.equal(await ex.openNowPlayingWindow('Synthetic'),'synthetic-runtime');assert.deepEqual(calls,['focus']);existing=null;
 await Promise.all([ex.openNowPlayingWindow('Synthetic'),ex.openNowPlayingWindow('Synthetic')]);assert.deepEqual(calls,['focus','create']);assert.equal(options.fullscreen,false);assert.deepEqual(Object.fromEntries(Object.keys(nowPlayingWindowBounds(area,1.25)).map(k=>[k,options[k]])),nowPlayingWindowBounds(area,1.25));assert.equal(listeners.size,0);
});
test('all visualizer modes and circular selection remain available and do not request audio',()=>{
 const modes=['combo',...instrumentModels.SPECTRUM_MODEL_IDS,'vu-amber','vu-blue','vu-radial',...Object.keys(instrumentModels.VU_MODELS).slice(3)];
 for(let index=0;index<modes.length;index++){
  const selected=[];const hooks={...React,default:React,useState:()=>[modes[index],v=>selected.push(v)],useEffect(){}};
  const {VisualizerPanel}=compile('components/visualizer/VisualizerPanel.tsx',{'react':hooks});
  const tree=VisualizerPanel({levels:props.levels,active:true,fullscreen:true});
  assert.equal(tree.props['aria-label'],i18n.t(`nowPlaying.visualizer.modes.${modes[index]}`));
  if (modes[index] === 'spectrum-contour' || modes[index] === 'spectrum-orbit') {
   const canvas = nodes(tree, n => n.type === dependencies['./SpectrumCanvas'].SpectrumCanvas)[0];
   assert.equal(canvas.props.style, instrumentModels.SPECTRUM_MODELS[modes[index]]);
  }
  const buttons=nodes(tree,n=>n.type==='button');buttons[0].props.onClick();buttons[1].props.onClick();
  assert.deepEqual(selected,[modes[(index+modes.length-1)%modes.length],modes[(index+1)%modes.length]]);
 }
});
test('artwork forwards Plex references unchanged and local errors retain the fallback',()=>{
 const reference={server_id:'synthetic',path:'/library/metadata/1/thumb',width:100,height:100};
 const {TrackArtwork}=dependencies['./TrackArtwork'];
 const {TrackArtwork:Stubbed}=compile('components/TrackArtwork.tsx',{'react':{...React,default:React,useState:()=>[null,()=>{}]}});
 const tree=Stubbed({track:{plex_image:reference,thumb:'ignored'},alt:'Album'});
 const node=nodes(tree,n=>n.type===dependencies['./PlexImage'].PlexImage)[0];assert.equal(node.props.image,reference);assert.ok(node.props.fallback);
 let failed;const {TrackArtwork:Local}=compile('components/TrackArtwork.tsx',{'react':{...React,default:React,useState:()=>[null,v=>failed=v]}});
 const image=nodes(Local({track:{thumb:'synthetic-cover'},alt:'Album'}),n=>n.type==='img')[0];image.props.onError();assert.equal(failed,'synthetic-cover');assert.equal(image.props.loading,'lazy');
 const {TrackArtwork:Fallback}=compile('components/TrackArtwork.tsx',{'react':{...React,default:React,useState:()=>['synthetic-cover',()=>{}]}});
 assert.equal(nodes(Fallback({track:{thumb:'synthetic-cover'}}),n=>n.type==='img').length,0);
});
// Optional artifact uses the actual presentation/component structure with synthetic
// metadata and canvas placeholders. It is not a browser or WebKitGTK validation.
if(process.env.SONANTE_SYNTHETIC_PREVIEW){
 await i18n.changeLanguage('pt-BR');
 const cover='data:image/svg+xml,'+encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 600 600"><defs><linearGradient id="c" x2="1" y2="1"><stop stop-color="#31474B"/><stop offset="1" stop-color="#76513A"/></linearGradient></defs><rect width="600" height="600" fill="url(#c)"/><circle cx="300" cy="270" r="170" fill="none" stroke="#E5A00D" stroke-width="3"/><circle cx="300" cy="270" r="80" fill="#101010"/><text x="300" y="510" text-anchor="middle" fill="white" font-family="sans-serif" font-size="32">SONANTE · SINTÉTICO</text></svg>');
 const previewProps={...props,snapshot:{...snapshot,playback:{...snapshot.playback,thumb:cover}}};
 const css=readFileSync(process.env.SONANTE_PREVIEW_CSS,'utf8');
 const frames=[[1280,720,false,false],[1280,720,true,false],[1920,1080,true,false],[1280,800,false,true],[1280,800,true,true],[640,800,true,true]].map(([w,h,open,embedded])=>{
  const items=Array.from({length:8},(_,i)=>({title:`Faixa sintética ${i+1}`,artist:'Artista sintético',thumb:cover,media_locator:{kind:'local',uri:i===1?'synthetic.flac':`synthetic-${i}.flac`}}));
  let queueState=0;
  const PreviewQueue=compile('components/NowPlayingQueue.tsx',{'react':{...React,default:React,useEffect(){},useState:initial=>[[{items,phase:'ready'},{top:0,height:600},false,false][queueState++]??initial,()=>{}],useRef:value=>({current:value})},'../services/audio':{audioService:{getQueue:async()=>items}}}).NowPlayingQueue;
  const queue=React.createElement(PreviewQueue,{open,available:true,status:snapshot.playback});
  const content=renderToStaticMarkup(React.createElement(View,{...previewProps,embedded,fullscreen:w===1920,queueOpen:open,queue}));
  const html=embedded ? `<div style="height:100dvh;display:flex"><aside style="width:224px;flex:none;background:#181818;padding:24px">SONANTE<br><br>Biblioteca sintética</aside><div style="flex:1;min-width:0;height:100%">${content}</div></div>` : content;
  return `<h2 style="margin:24px">${w} × ${h} · ${embedded?'incorporado':'destacado'} · fila ${open?'aberta':'fechada'}</h2><iframe title="Preview ${w} ${h}" style="width:${w}px;height:${h}px;border:1px solid #555" srcdoc="${(`<!doctype html><html><head><meta charset='utf-8'><style>${css}</style></head><body>${html}</body></html>`).replaceAll('&','&amp;').replaceAll('"','&quot;')}"></iframe>`;
 });writeFileSync(process.env.SONANTE_SYNTHETIC_PREVIEW,`<!doctype html><meta charset="utf-8"><title>Sonante · preview sintético</title><body style="background:#151515;color:white;font-family:system-ui">${frames.join('')}</body>`);
}

test('detached requests require runtime/transition and reject delayed activation after suspension',async()=>{
 const effects=[],slots=[],handlers=new Map(),replies=[];let cursor=0;
 const hooks={...React,default:React,useEffect:fn=>effects.push(fn),useRef:value=>{const i=cursor++;return slots[i]??={current:value};},useState:value=>{const i=cursor++;if(!(i in slots))slots[i]=value;return[slots[i],next=>slots[i]=next];}};
 const {NowPlayingWindow}=compile('components/NowPlayingWindow.tsx',{'react':hooks,'./NowPlayingHost':{NowPlayingHost:()=>null},'@tauri-apps/api/event':{listen:async(name,fn)=>{handlers.set(name,fn);return()=>handlers.delete(name);},emitTo:async(target,event,payload)=>replies.push([event,payload])},'../services/nowPlayingWindow':{HOST_REQUEST_EVENT:'request',HOST_REPLY_EVENT:'reply',NAVIGATE_EVENT:'navigate',NOW_PLAYING_READY_EVENT:'ready',NOW_PLAYING_SNAPSHOT_EVENT:'snapshot',OPEN_AUDIO_SETTINGS_EVENT:'open-audio-settings',REINCORPORATE_EVENT:'reincorporate'}});
 const render=()=>{cursor=0;return NowPlayingWindow();};render();const cleanup=effects[0]();await flush();
 handlers.get('snapshot')({payload:snapshot});
 const hostElement=tree=>Array.isArray(tree.props.children)?tree.props.children[0]:tree;
 const request=data=>handlers.get('request')({payload:data});const target={...owner,host:'now-playing'};
 request({action:'activate',requestId:'a',runtime:'wrong',owner:target,transition:1});assert.equal(replies.at(-1)[1].ok,false);
 request({action:'activate',requestId:'b',runtime:'synthetic-session',owner:target,transition:2});const active=hostElement(render());assert.equal(active.props.owner,target);active.props.onReady(target);await flush();assert.equal(replies.at(-1)[1].requestId,'b');assert.equal(replies.at(-1)[1].ok,true);
 active.props.onOpenAudioSettings();await flush();assert.deepEqual(replies.at(-1),['open-audio-settings',{runtime:'synthetic-session'}]);
 const app=readFileSync(new URL('../src/App.tsx',import.meta.url),'utf8');assert.match(app,/register<\{ runtime: string \}>\(OPEN_AUDIO_SETTINGS_EVENT/);
 request({action:'suspend',requestId:'c',runtime:'synthetic-session',transition:3});assert.equal(hostElement(render()).props.owner,null);
 active.props.onReady(target);request({action:'activate',requestId:'d',runtime:'synthetic-session',owner:target,transition:2});assert.equal(hostElement(render()).props.owner,null);assert.equal(replies.at(-1)[1].ok,false);cleanup();assert.equal(handlers.size,0);
});
test('App uses one visible primary control set, keeps previous page mounted and gates the shared drawer',()=>{
 const source=readFileSync(new URL('../src/App.tsx',import.meta.url),'utf8');const ast=ts.createSourceFile('App.tsx',source,ts.ScriptTarget.Latest,true,ts.ScriptKind.TSX);let bar,embedded,page;
 const hasAttr=(node,name)=>node.attributes.properties.some(p=>ts.isJsxAttribute(p)&&p.name.getText(ast)===name);
 const walk=node=>{if(ts.isJsxElement(node)){if(hasAttr(node.openingElement,'data-now-playing-player-bar'))bar=node;if(hasAttr(node.openingElement,'data-now-playing-embedded'))embedded=node;if(hasAttr(node.openingElement,'data-now-playing-previous-page'))page=node;}ts.forEachChild(node,walk);};walk(ast);assert.ok(bar&&embedded&&page);
 const hidden=bar.openingElement.attributes.properties.find(p=>p.name?.getText(ast)==='hidden').initializer.expression.getText(ast);assert.equal(hidden,'nowPlayingEmbedded');
 assert.ok(page.children.some(n=>ts.isJsxElement(n)||ts.isJsxExpression(n)));assert.match(page.openingElement.getText(ast),/inert=\{nowPlayingEmbedded/);
 assert.equal(embedded.parent.left.getText(ast),'nowPlayingEmbedded');
 for(const isEmbedded of [false,true]){const barVisible=!new Function('nowPlayingEmbedded',`return ${hidden}`)(isEmbedded);const npVisible=isEmbedded;assert.equal(Number(barVisible)+Number(npVisible),1);}
 assert.match(source,/isOpen=\{queueTargets\.drawer\}/);assert.match(source,/onOpenNowPlaying=\{showNowPlaying\}/);
 const drawer=readFileSync(new URL('../src/components/QueueDrawer.tsx',import.meta.url),'utf8');assert.match(drawer,/<NowPlayingQueue/);assert.doesNotMatch(drawer,/audioService|fetchQueue|playQueueIndex|clearQueue/);
});
test('embedded presentation retains detach/back and album/artist navigation alongside fullscreen',()=>{
 const calls=[];const tree=View({...props,embedded:true,onDetach:()=>calls.push('detach'),onNavigate:view=>calls.push(view),onClose:()=>calls.push('back')});
 const buttons=nodes(tree,n=>n.type==='button');assert.equal(buttons.some(n=>n.props['aria-label']===i18n.t('nowPlaying.enterFullscreen')),true);
 buttons.find(n=>n.props['aria-label']===i18n.t('nowPlaying.detach')).props.onClick();buttons.find(n=>n.props['aria-label']===i18n.t('nowPlaying.collapse')).props.onClick();
 buttons.find(n=>n.props.children==='Synthetic artist').props.onClick();buttons.find(n=>n.props.children==='Synthetic album').props.onClick();assert.deepEqual(calls,['detach','back','artist','album']);
});

test('analyzer start/stop is serialized across StrictMode replay and carries generation to IPC',async()=>{
 const calls=[];let release;const first=new Promise(r=>release=r);
 const ex=compile('services/nowPlayingWindow.ts',{'@tauri-apps/api/event':{},'@tauri-apps/api/core':{invoke:async(command,args)=>{calls.push([command,args.generation,args.sessionId,args.leaseId]);if(calls.length===1)await first;}},'@tauri-apps/api/webviewWindow':{},'@tauri-apps/api/window':{}});
 const a=ex.startAudioAnalyzer(owner,"first");const stop=ex.stopAudioAnalyzer(owner,"first");const b=ex.startAudioAnalyzer({...owner,generation:2},"second");await flush();assert.equal(calls.length,1);release();await Promise.all([a,stop,b]);assert.deepEqual(calls.map(c=>c.slice(0,2)),[['start_audio_analyzer',1],['stop_audio_analyzer',1],['start_audio_analyzer',2]]);assert.deepEqual(calls.map(c=>c[3]),['first','first','second']);
});
test('late readiness listener registration after timeout is immediately cleaned, without polling',async()=>{
 const saved={setTimeout:globalThis.setTimeout,clearTimeout:globalThis.clearTimeout,setInterval:globalThis.setInterval};let resolveRegistration,cleaned=0;
 try{
  globalThis.setTimeout=fn=>{queueMicrotask(fn);return 1;};globalThis.clearTimeout=()=>{};globalThis.setInterval=()=>assert.fail('late poll');
  const ex=compile('services/nowPlayingWindow.ts',{'@tauri-apps/api/event':{listen:()=>new Promise(resolve=>resolveRegistration=resolve)},'@tauri-apps/api/core':{},'@tauri-apps/api/webviewWindow':{},'@tauri-apps/api/window':{}});
  await assert.rejects(ex.exchangeDetachedHost('ready'));resolveRegistration(()=>cleaned++);await flush();assert.equal(cleaned,1);
 }finally{Object.assign(globalThis,saved);}
});
test('queue count distinguishes confirmed empty, populated, and uncertain states in both languages', async () => {
 const items=[{title:'One',media_locator:{kind:'local',uri:'one.flac'}},{title:'Two',media_locator:{kind:'local',uri:'two.flac'}}];
 const makeQueueRenderer=queueItems=>{
  let cursor=0;const slots=[{items:queueItems,phase:'ready'},{top:0,height:480},false,false];
  const hooks={...React,default:React,useState:initial=>{const i=cursor++;if(!(i in slots))slots[i]=initial;return[slots[i],value=>slots[i]=value];},useEffect(){},useLayoutEffect(){},useId:()=> 'queue-count-test',useMemo:fn=>fn(),useRef:initial=>{const i=cursor++;return slots[i]??={current:initial};}};
  const {NowPlayingQueue}=compile('components/NowPlayingQueue.tsx',{'react':hooks,'../services/audio':{audioService:{getQueue:async()=>queueItems}}});
  return status=>{cursor=0;return renderToStaticMarkup(React.createElement(NowPlayingQueue,{open:true,available:true,status}));};
 };
 const uncertain={...snapshot.playback,playback_error:{code:'queue_uncertain'}};
 const confirmed=snapshot.playback;
 for(const [lng,empty,singular,populated,unknown] of [['en','0 tracks','1 track','2 tracks','Track count unknown'],['pt-BR','0 faixas','1 faixa','2 faixas','Quantidade de faixas desconhecida']]){
  await i18n.changeLanguage(lng);
  assert.ok(makeQueueRenderer([])(confirmed).includes(empty));
  assert.ok(makeQueueRenderer(items.slice(0,1))(confirmed).includes(singular));
  const renderQueue=makeQueueRenderer(items);
  assert.ok(renderQueue(confirmed).includes(populated));
  const uncertainHtml=renderQueue(uncertain);assert.match(uncertainHtml,/<span[^>]*aria-label="[^"]+"[^>]*>—<\/span>/);assert.ok(uncertainHtml.includes(unknown),uncertainHtml);assert.ok(uncertainHtml.includes(i18n.t('player.playbackError.queue_uncertain')),'existing uncertain-queue warning remains visible');assert.doesNotMatch(uncertainHtml,/0 tracks|0 faixas/);
  assert.ok(renderQueue(confirmed).includes(populated),'confirmed count returns after uncertainty clears');
 }
 await i18n.changeLanguage('en');
});

test('uncertain reader state is never rendered as an empty or actionable queue',async()=>{
 const stale={title:'Old confirmed row',media_locator:{kind:'local',uri:'old.flac'}};let cursor=0;
 const slots=[{items:[stale],phase:'uncertain'},{top:0,height:480},false,false];
 const hooks={...React,default:React,useState:initial=>{const i=cursor++;if(!(i in slots))slots[i]=initial;return[slots[i],value=>slots[i]=value];},useEffect(){},useLayoutEffect(){},useId:()=> 'queue-uncertain-test',useMemo:fn=>fn(),useRef:initial=>{const i=cursor++;return slots[i]??={current:initial};}};
 const {NowPlayingQueue}=compile('components/NowPlayingQueue.tsx',{'react':hooks,'../services/audio':{audioService:{getQueue:async()=>[]}}});
 const html=renderToStaticMarkup(React.createElement(NowPlayingQueue,{open:true,available:true,status:snapshot.playback}));
 assert.match(html,/<span[^>]*aria-label="Track count unknown"[^>]*>—<\/span>/);
 assert.ok(html.includes(i18n.t('player.playbackError.queue_uncertain')));
 assert.doesNotMatch(html,/Old confirmed row|0 tracks|queue\.clear/);
});

test('queue clear failure stays visible and preserves the displayed items',async()=>{
 const local={title:'Preserved',artist:'Artist',media_locator:{kind:'local',uri:'fixture.flac'}};let cursor=0;const slots=[{items:[local],phase:'ready'},{top:0,height:480},false,false],refs=[];
 const hooks={...React,default:React,useState:initial=>{const i=cursor++;if(!(i in slots))slots[i]=initial;return[slots[i],v=>slots[i]=v];},useEffect(){},useLayoutEffect(){},useId:()=> 'queue-filter-test',useMemo:fn=>fn(),useRef:initial=>{const i=cursor++;return refs[i]??={current:initial};}};
 const {NowPlayingQueue}=compile('components/NowPlayingQueue.tsx',{'react':hooks,'../services/audio':{audioService:{clearQueue:async()=>{throw Error('private backend message');}}}});
 const render=()=>{cursor=0;return NowPlayingQueue({open:true,available:true,status:snapshot.playback});};let tree=render();nodes(tree,n=>n.type==='button'&&n.props['aria-label']===i18n.t('queue.clear'))[0].props.onClick();await flush();tree=render();assert.equal(slots[0].items[0],local);const alerts=nodes(tree,n=>n.props?.role==='alert');assert.equal(alerts.length,1);assert.equal(alerts[0].props.children,i18n.t('nowPlaying.queueActionFailed'));
});

test('embedded and detached hosting actions resolve in pt-BR/en without changing confirmed signal metadata',async()=>{
 for(const lng of ['pt-BR','en']){
  await i18n.changeLanguage(lng);
  for(const embedded of [false,true]){
   const html=renderToStaticMarkup(React.createElement(View,{...props,embedded,hostingError:true,controlsDisabled:true}));
   assert.ok(html.includes(i18n.t(embedded?'nowPlaying.detach':'nowPlaying.reincorporate')));
   assert.ok(html.includes(i18n.t(embedded?'nowPlaying.collapse':'nowPlaying.close')));
   assert.match(html,/96 kHz/);assert.match(html,/24-bit/);assert.match(html,/np-signal-stages/);assert.doesNotMatch(html,/data-route-conditions|data-alsa-observation/);assert.doesNotMatch(html,/nowPlaying\./i);assert.match(html,/data-signal-summary/);assert.doesNotMatch(html,/data-bitperfect/);
  }
 }await i18n.changeLanguage('en');
});


test('shared option controls render MPD snapshots, reject overlapping clicks and expose failure without optimistic mode',async()=>{
 const slots=[];let cursor=0;const calls=[];let resolve,reject;
 const hooks={...React,default:React,useState:initial=>{const i=cursor++;slots[i]??={value:initial};return[slots[i].value,v=>{slots[i].value=v;}];},useRef:initial=>{const i=cursor++;return slots[i]??={current:initial};}};
 const {PlaybackOptionsControls,repeatMode}=compile('components/PlaybackOptionsControls.tsx',{'react':hooks,'../services/audio':{audioService:{changePlaybackOption:(action,expected)=>{calls.push({action,expected});return new Promise((a,b)=>{resolve=a;reject=b;});}}}});
 const off={repeat:false,single:'off',random:false};const all={...off,repeat:true};const one={...all,single:'on'};
 assert.equal(repeatMode(off),'off');assert.equal(repeatMode(all),'all');assert.equal(repeatMode(one),'one');assert.equal(repeatMode({...off,single:'oneshot'}),'custom');
 const render=options=>{cursor=0;return PlaybackOptionsControls({options,disabled:false});};
 let tree=render(off);let buttons=nodes(tree,n=>n.type==='button');
 buttons[0].props.onClick();buttons[0].props.onClick();buttons[1].props.onClick();assert.equal(calls.length,1);
 tree=render(off);assert.ok(nodes(tree,n=>n.type==='button').every(n=>n.props.disabled));assert.equal(nodes(tree,n=>n.type==='button')[0].props['aria-pressed'],false);
 resolve(all);await flush();tree=render(off);assert.equal(nodes(tree,n=>n.type==='button')[0].props['aria-pressed'],false,'ACK does not paint requested mode over an older status');
 tree=render(all);assert.equal(nodes(tree,n=>n.type==='button')[0].props['aria-pressed'],true);
 nodes(tree,n=>n.type==='button')[0].props.onClick();reject(new Error('partial ACK'));await flush();tree=render({...off,single:'on'});assert.equal(nodes(tree,n=>n.props?.role==='alert').length,1);assert.match(nodes(tree,n=>n.type==='button')[0].props.title,/MPD/);
 for(const options of [one,{...one,random:true},off]){
  tree=render(options);buttons=nodes(tree,n=>n.type==='button');assert.equal(buttons[1].props['aria-pressed'],options.random);
  const html=renderToStaticMarkup(tree);assert.equal(html.includes('>1</span>'),options===one || options.single==='on'&&options.repeat);assert.doesNotMatch(html,/player\.repeat|player\.random/);
 }
 tree=render(null);assert.ok(nodes(tree,n=>n.type==='button').every(n=>n.props.disabled));
 assert.deepEqual(calls.map(x=>x.action),['cycle_repeat','cycle_repeat']);
});

test('all three players forward the same confirmed options; both languages resolve labels and indicator',async()=>{
 const options={repeat:true,single:'on',random:true};
 const hooks={...React,default:React,useState:initial=>[initial,()=>{}],useRef:initial=>({current:initial}),useEffect(){}};
 const {PlayerBar}=compile('components/PlayerBar.tsx',{'react':hooks,'../services/audio':{audioService:{}}});
 const {NowPlayingHost}=compile('components/NowPlayingHost.tsx',{'react':hooks,'./NowPlayingPresentation':{NowPlayingPresentation:View},'./NowPlayingQueue':{NowPlayingQueue:()=>null},'@tauri-apps/api/event':{},'@tauri-apps/api/window':{},'../services/audio':{audioService:{}},'../services/nowPlayingWindow':{}});
 const Controls=dependencies['./PlaybackOptionsControls'].PlaybackOptionsControls;
 const current={...snapshot.playback,options};
 const bar=PlayerBar({status:current,health:snapshot.health,route:snapshot.route,onToggleQueue(){},isQueueOpen:false});
 assert.equal(nodes(bar,n=>n.type===Controls)[0].props.options,options);
 for(const embedded of [true,false]){
  const host=NowPlayingHost({snapshot:{...snapshot,playback:current},owner,embedded,onReady(){}});
  assert.equal(host.props.optionsControls.type,Controls);assert.equal(host.props.optionsControls.props.options,options);
  assert.equal(host.props.queueOpen,true,'default-visible queue is retained');
 }
 for(const language of ['en','pt-BR']){
  await i18n.changeLanguage(language);
  const html=renderToStaticMarkup(React.createElement(Controls,{options}));
  assert.match(html,/aria-pressed="true"/);assert.match(html,/>1<\/span>/);assert.doesNotMatch(html,/player\.repeat|player\.random/);
 }
 await i18n.changeLanguage('en');
});


test('recovered current Local artwork reaches PlayerBar, both Now Playing hosts and the exact mixed-queue row without changing queue metadata',()=>{
 const cover='data:image/png;base64,c3ludGhldGlj';
 const current={...snapshot.playback,state:'pause',elapsed:19.5,thumb:cover,current_media:{kind:'local',uri:'Source/Album/one.flac',queue_index:0}};
 const hooks={...React,default:React,useEffect(){},useRef:v=>({current:v}),useState:v=>[v,()=>{}]};
 const {PlayerBar}=compile('components/PlayerBar.tsx',{'react':hooks,'../services/audio':{audioService:{}}});
 assert.equal(nodes(PlayerBar({status:current,health:snapshot.health,route:snapshot.route,onToggleQueue(){},isQueueOpen:false}),n=>n.type==='img')[0].props.src,cover);
 const {NowPlayingHost}=compile('components/NowPlayingHost.tsx',{'react':hooks,'./NowPlayingPresentation':{NowPlayingPresentation:View},'./NowPlayingQueue':{NowPlayingQueue:()=>null},'@tauri-apps/api/event':{},'@tauri-apps/api/window':{},'../services/audio':{audioService:{}},'../services/nowPlayingWindow':{}});
 for(const embedded of [true,false]){
   const host=NowPlayingHost({snapshot:{...snapshot,playback:current},owner,embedded,onReady(){}});
   const html=renderToStaticMarkup(React.createElement(View,host.props));assert.ok(html.includes(cover));assert.equal(host.props.snapshot.playback.elapsed,19.5);
 }
 const items=[{title:'One',artist:'Fixture',album:'Album',uri:'Source/Album/one.flac',thumb:null},{title:'Plex',artist:'Fixture',album:'Other',media_locator:{kind:'plex',server_id:'s',part_key:'p'},plex_image:{server_id:'s',path:'/thumb'}}];
 const before=structuredClone(items);let state=0;
 const queueHooks={...hooks,useId:()=> "queue-filter-test",useLayoutEffect(){},useMemo:fn=>fn(),useState:v=>[[{items,phase:'ready'},{top:0,height:600},false,false][state++]??v,()=>{}]};
 const {NowPlayingQueue}=compile('components/NowPlayingQueue.tsx',{'react':queueHooks,'../services/audio':{audioService:{}}});
 const queue=NowPlayingQueue({open:true,available:true,status:current});const art=nodes(queue,n=>n.type===dependencies['./TrackArtwork'].TrackArtwork);
 assert.equal(art[0].props.track.thumb,cover);assert.equal(art[1].props.track,items[1]);assert.deepEqual(items,before);
 assert.equal(queueItemArtwork(items[0],1,current),items[0],'duplicate URI at a different queue index stays untouched');
 assert.equal(queueItemArtwork(items[0],0,{...current,current_media:{kind:'plex',server_id:'s',part_key:'p',queue_index:0}}),items[0]);
});


test('idle instruments stay visible in every mode alongside guidance for actual failures',async()=>{
 const Notice=dependencies['./AnalyzerUnavailableNotice'].AnalyzerUnavailableNotice;
 for(const language of ['en','pt-BR']){
  await i18n.changeLanguage(language);
  for(const mode of ['combo',...instrumentModels.SPECTRUM_MODEL_IDS,'vu-amber','vu-blue','vu-radial']){
   const hooks={...React,default:React,useState:()=>[mode,()=>{}],useEffect(){}};
   const {VisualizerPanel}=compile('components/visualizer/VisualizerPanel.tsx',{'react':hooks});
   const label=i18n.t('nowPlaying.analyzerReason.current_audio_format_is_dsd'),help=i18n.t('nowPlaying.visualizer.helpDsdDirect');
   const tree=VisualizerPanel({levels:props.levels,active:false,showUnavailable:true,inactiveLabel:label,inactiveHelp:help,fullscreen:false,artworkTrack:{thumb:'/fixture/cover.jpg'}});
   assert.equal(nodes(tree,n=>n.type===Notice).length,1);
   const message=Notice({label,help,artworkTrack:{thumb:'/fixture/cover.jpg'}});
   assert.equal(message.props.role,'status');
   const messageHtml=renderToStaticMarkup(message);assert.ok(messageHtml.includes(label));assert.ok(messageHtml.includes(help));assert.ok(messageHtml.includes('data-visualizer-static-art'));assert.doesNotMatch(messageHtml,/truncate|text-\[8px\]/);
   const stillHtml=renderToStaticMarkup(Notice({label,help}));assert.match(stillHtml,/data-visualizer-still-mark/);assert.doesNotMatch(stillHtml,/<img/);
   assert.match(renderToStaticMarkup(tree),/<svg[^>]*role="img"/);
   const idle=VisualizerPanel({levels:props.levels,active:false,fullscreen:false});
   assert.equal(nodes(idle,n=>n.type===Notice).length,0);
   assert.match(renderToStaticMarkup(idle),/<svg[^>]*role="img"/);
   const details=nodes(tree,n=>n.type==='details')[0];const summary=nodes(details,n=>n.type==='summary')[0];assert.equal(summary.props['aria-label'],i18n.t('nowPlaying.visualizer.howItWorks'));
   const html=renderToStaticMarkup(details);for(const key of ['helpOverview','worksPcm','worksDsd','directDsd'])assert.ok(html.includes(i18n.t('nowPlaying.visualizer.'+key)));
   let focused=false,prevented=false,stopped=false;const target={open:true,querySelector:()=>({focus(){focused=true;}})};
   details.props.onKeyDown({key:'Escape',currentTarget:target,preventDefault(){prevented=true;},stopPropagation(){stopped=true;}});assert.equal(target.open,false);assert.ok(focused&&prevented&&stopped);
   const active=VisualizerPanel({levels:props.levels,active:true,fullscreen:false});assert.equal(nodes(active,n=>n.props['data-visualizer-inactive']!==undefined).length,0);assert.equal(nodes(active,n=>n.type==='details').length,1);
  }
 }
 await i18n.changeLanguage('en');
});

test('both player hosts distinguish silent instruments in Pause and Stop from an engine failure',()=>{
 const panel=dependencies['./visualizer/VisualizerPanel'].VisualizerPanel;
 for(const embedded of [true,false]){
  const cases=[
   [{analyzerAvailable:true,snapshot:{...snapshot,playback:{...snapshot.playback,state:'pause'}}},'nowPlaying.visualizer.paused','nowPlaying.visualizer.helpPaused'],
   [{analyzerAvailable:false,snapshot:{...snapshot,playback:{...snapshot.playback,state:'stop'}}},'nowPlaying.analyzerReason.stopped','nowPlaying.visualizer.helpStopped'],
   [{analyzerAvailable:false,snapshot:{...snapshot,health:{state:'unavailable'}}},'nowPlaying.analyzerReason.mpd_unavailable','nowPlaying.visualizer.helpUnavailable'],
  ];
  for(const [change,label,help]of cases){
   const tree=View({...props,...change,embedded,analyzerInactiveLabel:'old DSD reason',analyzerInactiveHelp:'old DSD help'});
   const visualizer=nodes(tree,n=>n.type===panel)[0];assert.equal(visualizer.props.active,false);assert.equal(visualizer.props.showUnavailable,change.snapshot.health.state==='unavailable');assert.equal(visualizer.props.inactiveLabel,i18n.t(label));assert.equal(visualizer.props.inactiveHelp,i18n.t(help));
  }
 }
});

test('host guidance distinguishes blocked DSD in Direct from unavailable DSD in Shared without audio actions',()=>{
 for(const embedded of [true,false])for(const mode of ['direct','shared'])for(const reason of ['current_audio_format_is_dsd','current_file_is_dsd','reader_error',null,'unknown/private?token=fixture']){
  let cursor=0;const states=[false,false,false,0,false,props.levels,false,reason];
  const hooks={...React,default:React,useState:initial=>[states[cursor++]??initial,()=>{}],useEffect(){},useRef:initial=>({current:initial})};
  const {NowPlayingHost}=compile('components/NowPlayingHost.tsx',{'react':hooks,'./NowPlayingPresentation':{NowPlayingPresentation:()=>null},'./NowPlayingQueue':{NowPlayingQueue:()=>null},'@tauri-apps/api/event':{},'@tauri-apps/api/window':{},'../services/audio':{audioService:{}},'../services/nowPlayingWindow':{startAudioAnalyzer:()=>assert.fail('unexpected read'),stopAudioAnalyzer:()=>assert.fail('unexpected stop')}});
  const tree=NowPlayingHost({snapshot:{...snapshot,route:{mode,endpoint:mode==='shared'?'default':'hw:Fixture,0'}},owner,embedded,onReady(){}});
  const key=reason?.startsWith('current_')?(mode==='shared'?'helpDsdShared':'helpDsdDirect'):reason?'helpRetry':'helpPreparing';
  assert.equal(tree.props.analyzerInactiveHelp,i18n.t('nowPlaying.visualizer.'+key));assert.ok(!tree.props.analyzerInactiveLabel.includes('token='));
 }
});

test('analyzer start rejection produces an explanatory failure state without retrying or changing playback',async()=>{
 const effects=[],values=[],calls=[];const hooks={...React,default:React,useState:initial=>[initial,value=>values.push(value)],useEffect:fn=>effects.push(fn),useRef:initial=>({current:initial})};
 const {NowPlayingHost}=compile('components/NowPlayingHost.tsx',{'react':hooks,'./NowPlayingPresentation':{NowPlayingPresentation:()=>null},'./NowPlayingQueue':{NowPlayingQueue:()=>null},'@tauri-apps/api/event':{listen:async()=>()=>{}},'@tauri-apps/api/window':{},'../services/audio':{audioService:{}},'../services/nowPlayingWindow':{AUDIO_LEVEL_EVENT:'level',ANALYZER_STATUS_EVENT:'analyzer',startAudioAnalyzer:async()=>{calls.push('start');throw new Error('synthetic');},stopAudioAnalyzer:async()=>calls.push('stop')}});
 NowPlayingHost({snapshot,owner,embedded:true,onReady(){}});const cleanup=effects[2]();await flush();assert.ok(values.includes('initial_reconcile_failed'));assert.deepEqual(calls,['start']);cleanup();await flush();assert.deepEqual(calls,['start','stop']);
});

test('Now Playing hides gradual volume for all Direct transports and retains mute',async()=>{
 for(const lng of ['en','pt-BR']){await i18n.changeLanguage(lng);
  for(const embedded of [false,true])for(const [mode,audio_format,backend,slider] of [
   ['direct','96000:24:2','direct_equipment',false],['direct','dsd64:2','direct_equipment',false],
   ['direct','705600:dsd:2','direct_equipment',false],['direct','dsd128:2','direct_equipment',false],['shared','dsd64:2','pipewire',true]]){
   let muted=0;const tree=View({...props,embedded,onMute:()=>{muted++},snapshot:{...snapshot,route:{mode,endpoint:mode==='direct'?'hw:Fixture,0':'default'},playback:{...snapshot.playback,audio_format,volume:{...snapshot.playback.volume,backend,...(mode==='direct'?{value:100,writable:false,direct_gain:'unity',direct_token:'1:65'}:{})}}}});
   const ranges=nodes(tree,n=>n.type==='input'&&n.props['aria-label']===i18n.t('signalPath.volume'));assert.equal(ranges.length,slider?1:0);
   const mute=nodes(tree,n=>n.type==='button'&&n.props['aria-label']===i18n.t('player.mute'))[0];assert.ok(mute);mute.props.onClick();assert.equal(muted,1);
   if(!slider)assert.ok(renderToStaticMarkup(tree).includes(i18n.t('player.volumeOnDevice')));
  }
 }await i18n.changeLanguage('en');
});

test('embedded and detached hosts use explicit mute without an independent preparation flow',async()=>{
 const hooks={...React,default:React,useState:initial=>[initial,()=>{}],useEffect(){},useRef:initial=>({current:initial})};
 for(const embedded of [true,false])for(const [gain,value,muted]of [['pending',0,false],['unity',100,false],['muted',0,true],['changed',43,false]]){
  const calls=[];window.confirm=()=>assert.fail('no prepare ritual');
  const {NowPlayingHost}=compile('components/NowPlayingHost.tsx',{'react':hooks,'./NowPlayingPresentation':{NowPlayingPresentation:()=>null},'./NowPlayingQueue':{NowPlayingQueue:()=>null},'@tauri-apps/api/event':{},'@tauri-apps/api/window':{},'../services/audio':{audioService:{setDirectMute:async r=>calls.push(r),setVolume:()=>assert.fail()}},'../services/nowPlayingWindow':{}});
  const tree=NowPlayingHost({snapshot:{...snapshot,route:{mode:'direct',endpoint:'hw:Fixture,0'},playback:{...snapshot.playback,volume:{backend:'direct_equipment',available:true,writable:false,value,muted,direct_gain:gain,direct_token:'old:1'}}},owner,embedded,onReady(){}});
  tree.props.onMute();await flush();assert.deepEqual(calls,[{muted:!muted,token:'old:1'}]);
 }delete window.confirm;
});

 test('Now Playing Shared unmute uses backend context instead of an independent default volume',async()=>{
  const calls=[];
  const hooks={...React,default:React,useState:initial=>[initial,()=>{}],useEffect(){},useRef:initial=>({current:initial})};
  const {NowPlayingHost}=compile('components/NowPlayingHost.tsx',{'react':hooks,'./NowPlayingPresentation':{NowPlayingPresentation:()=>null},'./NowPlayingQueue':{NowPlayingQueue:()=>null},'@tauri-apps/api/event':{},'@tauri-apps/api/window':{},'../services/audio':{audioService:{setSharedMute:async request=>calls.push(request),setVolume:()=>assert.fail('must not choose a level')}},'../services/nowPlayingWindow':{}});
  const owner={host:'main',session:'fixture',generation:1};
  const tree=NowPlayingHost({snapshot:{...snapshot,playback:{...snapshot.playback,volume:{value:0,muted:true,writable:true,available:true,backend:'mpd_software',shared_token:'shared-session'}}},owner,embedded:true,onReady(){}});
  tree.props.onMute();await flush();assert.deepEqual(calls,[{muted:false,token:'shared-session'}]);
 });


test('actual App and PlayerBar callbacks retain a decoded cover across reopening and same-image track changes',()=>{
 const source=readFileSync(new URL('../src/App.tsx',import.meta.url),'utf8');
 const ast=ts.createSourceFile('App.tsx',source,ts.ScriptTarget.Latest,true,ts.ScriptKind.TSX);
 let player,configure;
 const walk=node=>{
  if(ts.isJsxSelfClosingElement(node)&&node.tagName.getText(ast)==='PlayerBar')player=node;
  if(ts.isVariableDeclaration(node)&&node.name.getText(ast)==='setConfig')configure=node.initializer.arguments[0].getText(ast);
  ts.forEachChild(node,walk);
 };walk(ast);assert.ok(player&&configure);
 const jpeg='data:image/jpeg;base64,'+Buffer.from([255,216,255,192,0,11,8,0,80,0,80,1,1,17,0,255,217]).toString('base64');
 let value=null,reductions=0;
 const storage={getItem:()=>value,setItem:(_key,next)=>{value=next},removeItem:()=>{value=null}};
 const cache=new LocalPlaybackThumbnail(()=>storage,()=>{reductions++;return jpeg});
 const configFn=ts.transpileModule('exports.configure = '+configure,{compilerOptions:{module:ts.ModuleKind.CommonJS}}).outputText;
 const configExports={};new Function('sourceEnabled','exports','localPlaybackThumbnail','localAlbumThumbnails','localAlbumCatalog','setConfigState','sqliteMode','sqliteArtworkContextRequest','setSqliteSourcesLoaded','sqliteLibrary','sqliteAlbumThumbnailContext',configFn)(sourceEnabled,configExports,cache,{setContext(){},setPersistenceEnabled(){}},{setPresentationContext(){}},()=>{},false,{current:0},()=>{},{sources:async()=>[]},()=>[]);
 configExports.configure({first_run:false,local_folders:['/music']});
 const callback=name=>new Function('localPlaybackThumbnail','return ('+player.attributes.properties.find(p=>p.name?.getText(ast)===name).initializer.expression.getText(ast)+')')(cache);
 const loaded=callback('onArtworkLoaded'),failed=callback('onArtworkFailed');
 const hooks={...React,default:React,useEffect(){},useRef:v=>({current:v}),useState:v=>[v,()=>{}]};
 const {PlayerBar}=compile('components/PlayerBar.tsx',{'react':hooks,'../services/audio':{audioService:{}}});
 const image={src:'data:image/png;base64,AAAA',complete:true,naturalWidth:80,naturalHeight:80};
 let current={...snapshot.playback,current_media:{kind:'local',uri:'Source/Album/one.flac',queue_index:0},thumb:image.src};
 const render=()=>nodes(PlayerBar({status:current,health:snapshot.health,route:snapshot.route,isQueueOpen:false,onToggleQueue(){},onArtworkLoaded:loaded,onArtworkFailed:failed}),n=>n.type==='img')[0];
 render().props.onLoad({currentTarget:image});assert.equal(cache.get(current.current_media),jpeg);
 const restored=new LocalPlaybackThumbnail(()=>storage);restored.setContext(['/music']);
 assert.equal(restored.get(current.current_media),jpeg,'the next session needs no image or metadata lookup');
 current={...current,current_media:{...current.current_media,uri:'Source/Album/two.flac',queue_index:1}};
 render().props.ref(image);assert.equal(cache.get(current.current_media),jpeg,'already decoded unchanged src is retained for the new track too');
 for(let n=0;n<10;n++)render().props.ref(image);
 assert.equal(reductions,2,'status renders do not redraw canvas or write storage repeatedly');
 current={...current,thumb:jpeg};render().props.onError();assert.equal(cache.get(current.current_media),null);
 configExports.configure({first_run:true,local_folders:['/music']});assert.equal(cache.get(current.current_media),null);
});

test('Now Playing hides the generic MPD notice after playback but keeps it actionable while paused or stopped',()=>{
 for(const state of ['play','pause','stop']) {
  const html=renderToStaticMarkup(React.createElement(View,{...props,snapshot:{...snapshot,playback:{...snapshot.playback,state,playback_error:{code:'playback_error'}}}}));
  assert.equal(html.includes(i18n.t('player.playbackError.playback_error')),state!=='play');
 }
 for(const code of ['queue_uncertain','persistence_failed','format_unsupported']) {
  const html=renderToStaticMarkup(React.createElement(View,{...props,snapshot:{...snapshot,playback:{...snapshot.playback,playback_error:{code}}}}));
  assert.ok(html.includes(i18n.t(`player.playbackError.${code}`)));
 }
});


test('Now Playing suppresses stale DAC output notices only after confirmed playback resumes',()=>{
 for(const code of ['output_busy','output_unavailable'])for(const state of ['stop','play']) {
  const html=renderToStaticMarkup(React.createElement(View,{...props,snapshot:{...snapshot,playback:{...snapshot.playback,state,playback_error:{code}}}}));
  assert.equal(html.includes(i18n.t(`player.playbackError.${code}`)),state==='stop');
 }
});

test('the Now Playing Direct DAC message names the device and exposes audio settings',()=>{
 let opened=0;
 const viewProps={...props,onOpenAudioSettings:()=>opened++,snapshot:{
  ...snapshot,selectedOutputName:'USB DAC',route:{mode:'direct',endpoint:'hw:USB,0'},
  playback:{...snapshot.playback,state:'stop',playback_error:{code:'output_unavailable'}},
 }};
 const tree=View(viewProps);
 const html=renderToStaticMarkup(tree);
 assert.ok(html.includes(i18n.t('player.directDeviceUnavailableNamed',{deviceName:'USB DAC'})));
 const action=nodes(tree,n=>n.type==='button'&&n.props.children===i18n.t('player.openAudioSettings'))[0];
 assert.ok(action);action.props.onClick();assert.equal(opened,1);
});

test('Radio presentation is live/nonseekable in both players and never offers album navigation',async()=>{
 const radio={...snapshot.playback,current_media:{kind:'radio',station_id:'rb:01234567-89ab-cdef-0123-456789abcdef',queue_index:0},title:'Live song',artist:'Synthetic Station',album:'Live artist',duration:999};
 const hooks={...React,default:React,useState:v=>[v,()=>{}],useEffect(){},useRef:v=>({current:v})};
 const {PlayerBar}=compile('components/PlayerBar.tsx',{react:hooks,'../services/audio':{audioService:{}}});
 for(const language of ['en','pt-BR']){
  await i18n.changeLanguage(language);let navigations=0;
  const full=View({...props,snapshot:{...snapshot,playback:radio},onNavigate:()=>navigations++});
  assert.equal(nodes(full,n=>n.type==='input'&&n.props['aria-label']===i18n.t('nowPlaying.seek'))[0].props.disabled,true);assert.equal(nodes(full,n=>n.type==='button'&&n.props['aria-label']===i18n.t('radio.stop')).length,1);
  assert.equal(nodes(full,n=>n.type==='button'&&['Live artist','Synthetic Station'].includes(n.props.children)).length,0);
  const bar=PlayerBar({status:radio,health:snapshot.health,route:snapshot.route,onToggleQueue(){},isQueueOpen:false,onNavigateToAlbum:()=>navigations++,onNavigateToArtist:()=>navigations++});
  assert.equal(nodes(bar,n=>n.type==='input'&&n.props.type==='range')[0].props.disabled,true);assert.equal(nodes(bar,n=>n.type==='button'&&n.props.title===i18n.t('radio.stop')).length,1);
  assert.ok(renderToStaticMarkup(full).includes(i18n.t('radio.live')));assert.equal(i18n.exists('player.source.radio'),true);assert.equal(navigations,0);
 }
 await i18n.changeLanguage('en');
});

test('Now Playing uses the same Radio Direct message without changing Local or Plex diagnostics',async()=>{
 for(const language of ['en','pt-BR']) {await i18n.changeLanguage(language);
  for(const kind of ['radio','local','plex']) {
   const html=renderToStaticMarkup(React.createElement(View,{...props,snapshot:{...snapshot,playback:{...snapshot.playback,state:'stop',current_media:{kind},playback_error:{code:'format_unsupported'}}}}));
   assert.ok(html.includes(i18n.t(kind==='radio'?'radio.directError':'player.playbackError.format_unsupported')));
   if(kind==='radio')assert.ok(!html.includes(i18n.t('player.playbackError.format_unsupported')));
  }
 }await i18n.changeLanguage('en');
});

test('Audiophile Now Playing keeps observed ALSA inside the main signal card as one responsive line',()=>{
 const endpoint='hw:CARD=Fixture,DEV=0';
 const output={state:'observed',configured_endpoint:endpoint,card:2,device:0,subdevice:0,format:'S32_LE',rate:192000,channels:2};
 const viewProps={...props,layout:'audiophile',snapshot:{...snapshot,route:{mode:'direct',endpoint},playback:{...snapshot.playback,output_observation:output}}};
 const html=renderToStaticMarkup(React.createElement(View,viewProps));
 const mainStart=html.indexOf('data-signal-summary');
 const mainEnd=html.indexOf('</section>',mainStart);
 const observation=html.indexOf('data-alsa-observation="observed"');
 assert.ok(mainStart>=0&&mainEnd>=0&&observation<mainEnd,'observed output remains inside the main signal card');
 assert.match(html,/<p[^>]*data-alsa-observation="observed"[^>]*class="[^"]*np-signal-observation[^"]*break-words/);
 assert.doesNotMatch(html,/<div[^>]*data-alsa-observation="observed"/);
 assert.match(html,/hw:2,0 · S32_LE · 192 kHz/);
 assert.equal((html.match(/data-signal-summary/g)||[]).length,1,'the Audiophile view renders one full signal path');
});


test('each layout preserves real transport/seek/queue callbacks and keeps instruments exclusive to Audiophile',async()=>{
 for(const language of ['en','pt-BR']) { await i18n.changeLanguage(language);
  for(const layout of layoutHelpers.NOW_PLAYING_LAYOUTS)for(const embedded of [true,false]) {
   const calls=[];
   const tree=View({...props,layout,embedded,onTogglePlay:()=>calls.push('play'),onSeekCommit:value=>calls.push(['seek',value]),onQueue:()=>calls.push('queue')});
   const html=renderToStaticMarkup(React.createElement(View,{...props,layout,embedded}));
   assert.match(html,new RegExp('data-now-playing-layout="'+layout+'"'));
   assert.ok(!html.includes('nowPlaying.look.')&&!html.includes('nowPlaying.layouts.'));
   nodes(tree,n=>n.type==='button'&&n.props['aria-label']===i18n.t('player.pause'))[0].props.onClick();
   nodes(tree,n=>n.type==='input'&&n.props['aria-label']===i18n.t('nowPlaying.seek'))[0].props.onPointerUp({currentTarget:{value:'72.5'}});
   nodes(tree,n=>n.type==='button'&&n.props['aria-label']===i18n.t('nowPlaying.showQueue'))[0].props.onClick();
   assert.deepEqual(calls,['play',['seek',72.5],'queue']);
   assert.equal(nodes(tree,n=>n.type===dependencies['./visualizer/VisualizerPanel'].VisualizerPanel).length,layout==='audiophile'?1:0);
   assert.equal(nodes(tree,n=>n.type===dependencies['./visualizer/PsychoVisualizer'].PsychoVisualizer).length,layout==='psycho'?1:0);
   assert.equal(nodes(tree,n=>n.props.className==='np-signal').length,layout==='audiophile'?1:0);
   if(layout==='sleeve')assert.ok(html.includes(i18n.t('nowPlaying.look.recordDetails')));
  }
 }
 await i18n.changeLanguage('en');
});

test('all layouts retain actionable errors and nonseekable live Radio',()=>{
 for(const layout of layoutHelpers.NOW_PLAYING_LAYOUTS){
  const radio={...snapshot.playback,current_media:{kind:'radio',station_id:'station',queue_index:0},playback_error:{code:'format_unsupported'}};
  const tree=View({...props,layout,snapshot:{...snapshot,playback:radio}});
  assert.equal(nodes(tree,n=>n.type==='input'&&n.props['aria-label']===i18n.t('nowPlaying.seek'))[0].props.disabled,true);
  const html=renderToStaticMarkup(React.createElement(View,{...props,layout,snapshot:{...snapshot,playback:radio}}));
  assert.ok(html.includes(i18n.t('radio.directError')));
  const unavailable=View({...props,layout,snapshot:{...snapshot,health:{state:'unavailable'}}});
  assert.equal(nodes(unavailable,n=>n.type==='button'&&n.props['aria-label']===i18n.t('player.pause'))[0].props.disabled,true);
 }
});

test('look preference validates damaged/unknown values and survives host remounts with blocked storage fallback',()=>{
 const original=window.localStorage;let saved=null;
 window.localStorage={getItem:()=>saved,setItem:(_key,value)=>{saved=value}};
 try {
  for(const value of [null,'broken','null','[]','{"layout":"unknown","psychoPlacement":"bad"}'])assert.deepEqual(layoutHelpers.parseNowPlayingLook(value),{layout:'audiophile',psychoPlacement:'frame'});
  layoutHelpers.saveNowPlayingLook({layout:'psycho',psychoPlacement:'background'});
  assert.deepEqual(layoutHelpers.readNowPlayingLook(),{layout:'psycho',psychoPlacement:'background'});
  window.localStorage={getItem(){throw Error('blocked');},setItem(){throw Error('blocked');}};
  assert.deepEqual(layoutHelpers.readNowPlayingLook(),{layout:'audiophile',psychoPlacement:'frame'});
  assert.doesNotThrow(()=>layoutHelpers.saveNowPlayingLook({layout:'poster',psychoPlacement:'frame'}));
 }finally{window.localStorage=original;}
});

test('layout and placement selectors change only visual preferences in both hosts and sync storage safely',()=>{
 const stored=window.localStorage;const add=window.addEventListener,remove=window.removeEventListener;
 let value=null;window.localStorage={getItem:()=>value,setItem:(_key,next)=>{value=next}};
 try{
  for(const embedded of [true,false]){
   let stateIndex=0;const states=[],effects=[],listeners=new Map();
   const hooks={...React,default:React,useState:initial=>{const index=stateIndex++;states[index]=typeof initial==='function'?initial():initial;return[states[index],next=>{states[index]=typeof next==='function'?next(states[index]):next;}]},useEffect:fn=>effects.push(fn),useRef:initial=>({current:initial})};
   window.addEventListener=(name,fn)=>listeners.set(name,fn);window.removeEventListener=(name,fn)=>{if(listeners.get(name)===fn)listeners.delete(name)};
   const {NowPlayingHost}=compile('components/NowPlayingHost.tsx',{'react':hooks,'./NowPlayingPresentation':{NowPlayingPresentation:()=>null},'./NowPlayingQueue':{NowPlayingQueue:()=>null},'@tauri-apps/api/event':{},'@tauri-apps/api/window':{},'../services/audio':{audioService:new Proxy({},{get(){assert.fail('visual preference must not submit audio requests')}})},'../services/nowPlayingWindow':{}});
   const render=()=>{stateIndex=0;effects.length=0;return NowPlayingHost({snapshot,owner,embedded,onReady(){}})};
   let tree=render();tree.props.onLayoutChange('poster');assert.equal(JSON.parse(value).layout,'poster');
   // A new window/host reads the persisted preference without touching playback.
   tree=render();assert.equal(tree.props.layout,'poster');
   tree.props.onLayoutChange('psycho');tree=render();tree.props.onPsychoPlacementChange('background');assert.equal(JSON.parse(value).psychoPlacement,'background');
   // Exercise the actual storage subscription only, without acquiring an analyzer.
   const storageEffect=effects.find(effect=>effect.toString().includes('syncLook'));assert.ok(storageEffect);
   const cleanup=storageEffect();assert.ok(listeners.has('storage'));
   listeners.get('storage')({key:layoutHelpers.NOW_PLAYING_LOOK_KEY,newValue:'{"layout":"sleeve","psychoPlacement":"frame"}'});
   assert.deepEqual(states.at(-1),{layout:'sleeve',psychoPlacement:'frame'});
   cleanup();assert.ok(!listeners.has('storage'));
  }
 }finally{window.localStorage=stored;window.addEventListener=add;window.removeEventListener=remove;}
});


function mountPsycho({reduced=false,levels=props.levels}={}){
 // A browser small enough to follow: one frame clock, one painter answered by hand.
 const before={window:globalThis.window,document:globalThis.document,resize:globalThis.ResizeObserver,intersection:globalThis.IntersectionObserver,image:globalThis.ImageData,performance:Object.getOwnPropertyDescriptor(globalThis,'performance')};
 const raf=new Map(),doc=new Map(),win=new Map(),motionEvents=new Map(),slots=[],pending=[],asked=[],painted=[];let clock=0,cursor=0,nextId=0,stored=null,intersect,resize,painter,created=0;
 const motion={matches:reduced,addEventListener:(k,f)=>motionEvents.set(k,f),removeEventListener:k=>motionEvents.delete(k)};
 globalThis.window={localStorage:{getItem:()=>stored,setItem:(_k,v)=>{stored=v}},matchMedia:()=>motion,requestAnimationFrame:f=>{raf.set(++nextId,f);return nextId},cancelAnimationFrame:id=>raf.delete(id),addEventListener:(k,f)=>win.set(k,f),removeEventListener:k=>win.delete(k),setTimeout:()=>0,clearTimeout(){}};
 globalThis.document={hidden:false,addEventListener:(k,f)=>doc.set(k,f),removeEventListener:k=>doc.delete(k)};
 globalThis.ResizeObserver=class{constructor(f){resize=f}observe(){}disconnect(){resize=null}};globalThis.IntersectionObserver=class{constructor(f){intersect=f}observe(){}disconnect(){intersect=null}};
 globalThis.ImageData=class{constructor(data,width,height){Object.assign(this,{data,width,height})}};
 Object.defineProperty(globalThis,'performance',{configurable:true,value:{now:()=>clock}});
 const changed=(a,b)=>!a||a.length!==b.length||a.some((v,i)=>!Object.is(v,b[i]));
 const hooks={...React,default:React,useRef:initial=>slots[cursor++]??=({current:initial}),useState:initial=>{const i=cursor++;if(!(i in slots))slots[i]=typeof initial==='function'?initial():initial;return[slots[i],next=>{slots[i]=typeof next==='function'?next(slots[i]):next}]},useEffect:(fn,deps)=>{const i=cursor++,old=slots[i];if(changed(old?.deps,deps))pending.push(()=>{old?.cleanup?.();slots[i]={deps,cleanup:fn()}})}};
 const createPsychoPainter=done=>{created++;let request=null;painter={separate:true,get busy(){return !!request},ask(value){if(request)return false;request=value;asked.push(value);return true},dispose(){painter.disposed=true;request=null},answer(ms=5){const value=request;request=null;done({width:value.width,height:value.height,pixels:new ArrayBuffer(value.width*value.height*4),ms})}};return painter};
 const {PsychoVisualizer}=compile('components/visualizer/PsychoVisualizer.tsx',{'react':hooks,'../../utils/psychoPainter':{createPsychoPainter}});
 const canvas={clientWidth:3840,clientHeight:2160,width:0,height:0,closest:()=>null,getContext:()=>({putImageData:image=>painted.push(image)})};
 const render=(change={})=>{cursor=0;const tree=PsychoVisualizer({levels,active:true,inactiveLabel:'Inactive',...change});nodes(tree,n=>n.type==='canvas')[0].props.ref.current=canvas;pending.splice(0).forEach(fn=>fn());return tree};
 return {render,asked,painted,canvas,raf,motion,motionEvents,doc,get painter(){return painter},get created(){return created},get stored(){return stored},intersect:value=>intersect([{isIntersecting:value}]),resize:()=>resize(),
  tick:time=>{clock=time;for(const [id,fn]of [...raf]){raf.delete(id);fn(time)}},
  unmount(){for(const slot of slots)slot?.cleanup?.();assert.equal(raf.size,0);assert.equal(doc.size,0);assert.equal(win.size,0);assert.equal(motionEvents.size,0);assert.equal(resize,null);assert.equal(intersect,null);assert.equal(painter.disposed,true)},
  restore(){Object.assign(globalThis,{window:before.window,document:before.document,ResizeObserver:before.resize,IntersectionObserver:before.intersection,ImageData:before.image});Object.defineProperty(globalThis,'performance',before.performance)}};
}

test('Psycho asks for one picture at a time and never makes the interface wait for it',()=>{
 const view=mountPsycho();
 try{
  view.render();for(let time=1;time<=1000;time+=1000/120){view.tick(time);if(view.painter.busy)view.painter.answer();}
  assert.ok(view.asked.length>=27&&view.asked.length<=32,`${view.asked.length} pictures in a second`);
  assert.ok(view.asked.every(request=>request.steps===1&&request.width<=512&&request.seconds<=.1));
  assert.equal(view.canvas.width,view.asked.at(-1).width);
  const count=view.asked.length;for(let time=1001;time<=3000;time+=1000/60)view.tick(time);
  assert.equal(view.asked.length,count+1,'a slow picture is waited for without a queue');assert.equal(view.raf.size,1);
  view.painter.answer(90);view.tick(3020);assert.equal(view.asked.length,count+2);
  view.unmount();
 }finally{view.restore();}
});
test('Psycho stops asking while hidden, offscreen, paused, frozen or with reduced motion, and keeps its picture',()=>{
 const view=mountPsycho();
 try{
  let tree=view.render();view.tick(1);view.painter.answer();const still=()=>{const count=view.asked.length;for(let time=5000;time<6000;time+=16)view.tick(time);assert.equal(view.raf.size,0);assert.equal(view.asked.length,count)};
  document.hidden=true;view.doc.get('visibilitychange')();still();document.hidden=false;view.doc.get('visibilitychange')();assert.equal(view.raf.size,1);
  view.intersect(false);still();view.intersect(true);assert.equal(view.raf.size,1);
  view.render({active:false});still();view.render();assert.equal(view.raf.size,1);
  nodes(tree,n=>n.type==='button')[0].props.onClick();view.render();still();
  assert.equal(view.created,1,'pausing keeps the same worker');
  // A new choice is still visible while nothing moves: one repaint of the same moment.
  const count=view.asked.length;nodes(tree,n=>n.type==='select')[0].props.onChange({target:{value:'mandala'}});tree=view.render();
  assert.equal(view.asked.length,count+1);assert.deepEqual([view.asked.at(-1).scene,view.asked.at(-1).seconds],['mandala',0]);assert.ok(view.asked.at(-1).steps>1);
  nodes(tree,n=>n.type==='input')[0].props.onChange({target:{value:'0.5'}});view.render();assert.equal(view.asked.length,count+1);
  view.painter.answer();assert.equal(view.asked.at(-1).intensity,.5,'a change made meanwhile is painted next');view.painter.answer();
  view.unmount();
 }finally{view.restore();}
 const reduced=mountPsycho({reduced:true});
 try{reduced.render();assert.equal(reduced.raf.size,0);assert.equal(reduced.asked.length,1);reduced.painter.answer();assert.equal(reduced.painted.length,1);assert.equal(reduced.raf.size,0);reduced.unmount();}finally{reduced.restore();}
});


test('the visible layout picker exposes five translated choices and scopes Effects to Psycho',async()=>{
 const Picker=dependencies['./NowPlayingLayoutPicker'].NowPlayingLayoutPicker;
 for(const language of ['en','pt-BR']) {await i18n.changeLanguage(language);
  for(const layout of layoutHelpers.NOW_PLAYING_LAYOUTS){
   const changes=[];const tree=Picker({layout,placement:'frame',onLayout:value=>changes.push(value),onPlacement:value=>changes.push(value)});
   const selects=nodes(tree,n=>n.type==='select');assert.equal(selects.length,layout==='psycho'?2:1);
   assert.deepEqual(nodes(selects[0],n=>n.type==='option').map(n=>n.props.children),layoutHelpers.NOW_PLAYING_LAYOUTS.map(value=>i18n.t('nowPlaying.layouts.'+value)));
   selects[0].props.onChange({target:{value:'poster'}});selects[0].props.onChange({target:{value:'invalid'}});assert.deepEqual(changes,['poster']);
   if(layout==='psycho'){selects[1].props.onChange({target:{value:'background'}});assert.deepEqual(changes,['poster','background']);selects[1].props.onChange({target:{value:'fullscreen'}});selects[1].props.onChange({target:{value:'other'}});assert.deepEqual(changes,['poster','background','fullscreen']);}
  }
 }await i18n.changeLanguage('en');
});

test('resume ignores old capture leases and accepts the new PCM stream',async()=>{
 const savedCrypto=window.crypto;
 const effects=[], listeners=new Map(), forwarded=[], leases=[];
 let id=0;
 window.crypto={randomUUID:()=>`lease-${++id}`};
 const hooks={...React,default:React,useState:initial=>[typeof initial==='function'?initial():initial,()=>{}],useEffect:fn=>effects.push(fn),useRef:initial=>({current:initial})};
 const {NowPlayingHost}=compile('components/NowPlayingHost.tsx',{'react':hooks,'./NowPlayingPresentation':{NowPlayingPresentation:()=>null},'./NowPlayingQueue':{NowPlayingQueue:()=>null},'@tauri-apps/api/event':{listen:async(name,fn)=>{listeners.set(name,fn);return()=>listeners.delete(name)}},'@tauri-apps/api/window':{},'../services/audio':{audioService:{}},'../services/nowPlayingWindow':{AUDIO_LEVEL_EVENT:'levels',ANALYZER_STATUS_EVENT:'status',startAudioAnalyzer:async(_owner,lease)=>{leases.push(lease)},stopAudioAnalyzer:async()=>{}}});
 const render=state=>{
  effects.length=0;
  NowPlayingHost({snapshot:{...snapshot,playback:{...snapshot.playback,state}},owner,embedded:true,onReady(){},onAnalyzerFrame:frame=>forwarded.push(frame)});
  return effects[2]();
 };
 const event=leaseId=>({payload:{owner:{...owner,leaseId},data:{...props.levels,pcmReadAtMs:Date.now()}}});
 try{
  const stop=render('play');await flush();const oldListener=listeners.get('levels');
  oldListener(event(leases[0]));assert.equal(forwarded.length,1);
  stop();assert.equal(render('pause'),undefined);oldListener(event(leases[0]));assert.equal(forwarded.length,1);
  const stopResumed=render('play');await flush();const currentListener=listeners.get('levels');
  currentListener(event(leases[0]));assert.equal(forwarded.length,1);
  currentListener(event(leases[1]));assert.equal(forwarded.length,2);
  stopResumed();
 } finally {window.crypto=savedCrypto;}
});

test('Encarte and Poster skip analyzer subscriptions while visual layouts still paint incoming frames',async()=>{
 const original=window.localStorage;
 try{
  for(const layout of layoutHelpers.NOW_PLAYING_LAYOUTS){
   window.localStorage={getItem:()=>JSON.stringify({layout,psychoPlacement:'frame'}),setItem(){}};
   const listeners=new Map(),effects=[],writes=[];let index=0;
   const hooks={...React,default:React,useState:initial=>{const at=index++;return[typeof initial==='function'?initial():initial,next=>writes.push([at,next])]},useEffect:fn=>effects.push(fn),useRef:value=>({current:value})};
   const {NowPlayingHost}=compile('components/NowPlayingHost.tsx',{'react':hooks,'./NowPlayingPresentation':{NowPlayingPresentation:()=>null},'./NowPlayingQueue':{NowPlayingQueue:()=>null},'@tauri-apps/api/event':{listen:async(name,fn)=>{listeners.set(name,fn);return()=>listeners.delete(name)}},'@tauri-apps/api/window':{},'../services/audio':{audioService:{}},'../services/nowPlayingWindow':{AUDIO_LEVEL_EVENT:'levels',ANALYZER_STATUS_EVENT:'analyzer',startAudioAnalyzer:async()=>{},stopAudioAnalyzer:async()=>{}}});
   NowPlayingHost({snapshot,owner,embedded:true,onReady(){}});const cleanup=effects[2]();await flush();writes.length=0;
   const visualizersEnabled=['audiophile','psycho'].includes(layout);
   assert.equal(listeners.has('levels'),visualizersEnabled);
   if(visualizersEnabled)listeners.get('levels')({payload:{owner:{...owner,leaseId:'synthetic-session'},data:props.levels}});
   assert.equal(writes.filter(([at])=>at===5).length,visualizersEnabled?1:0);
   if(typeof cleanup==='function')cleanup();await flush();assert.equal(listeners.size,0);
  }
 }finally{window.localStorage=original;}
});


test('Psycho quality follows the time each picture takes, without swinging',()=>{
 const run=(costAt512,quality)=>{const control=new psychoScene.PsychoQualityControl(quality);const bases=[];for(let i=0;i<1500;i++){control.observe(costAt512*(control.base/512)**2,control.interval);bases.push(control.base);}return{control,bases}};
 const fast=run(8);assert.equal(fast.control.base,512);
 const board=run(75);assert.ok(board.control.base>=160&&board.control.base<=240);assert.ok(75*(board.control.base/512)**2<=17);
 for(const cost of [8,22,40,75,130]){const {bases}=run(cost);const settled=bases.slice(700);assert.equal(new Set(settled).size,1,`settles at ${cost}`);}
 assert.ok(run(500).control.interval>60,'the slowest machine gets fewer pictures');
 const economy=run(1,'economy').control;assert.equal(economy.base,240);assert.equal(economy.interval,50);
 const alone=new psychoScene.PsychoQualityControl('auto');alone.confine();assert.equal(alone.base,192);assert.equal(alone.interval,50);
 const screen=new psychoScene.PsychoQualityControl();for(let i=0;i<20;i++)screen.observe(3,140);assert.ok(screen.interval>60,'a screen that cannot keep up also slows down');
});

test('Psycho scene preferences validate unknown values, survive remount and remain usable without storage',()=>{
 const old=window.localStorage;let stored=null;
 try{
  window.localStorage={getItem:()=>stored,setItem:(_key,value)=>{stored=value}};
  for(const scene of psychoScene.PSYCHO_SCENES){psychoScene.savePsychoPreferences({scene,quality:'economy',intensity:.6});assert.deepEqual(psychoScene.readPsychoPreferences(),{scene,quality:'economy',intensity:.6});}
  for(const value of [null,'invalid','{"scene":"unknown","quality":"ultra"}','null'])assert.deepEqual(psychoScene.parsePsychoPreferences(value),{scene:'kaleidoscope',quality:'auto',intensity:1});
  // Choices saved by 0.9.2 or restored from its backup.
  for(const [old,scene]of [['aurora','oil'],['mandala','mandala'],['cosmos','tunnel']])assert.deepEqual(psychoScene.parsePsychoPreferences(JSON.stringify({scene:old,quality:'economy'})),{scene,quality:'economy',intensity:1});
  for(const [value,intensity]of [[9,1.5],[-3,.2],['x',1],[null,1]])assert.equal(psychoScene.parsePsychoPreferences(JSON.stringify({scene:'oil',intensity:value})).intensity,intensity);
  window.localStorage={getItem(){throw Error('blocked')},setItem(){throw Error('blocked')}};
  assert.deepEqual(psychoScene.readPsychoPreferences(),{scene:'kaleidoscope',quality:'auto',intensity:1});
  assert.doesNotThrow(()=>psychoScene.savePsychoPreferences({scene:'mandala',quality:'auto',intensity:1}));
 }finally{window.localStorage=old;}
});

test('Psycho scene controls are translated and save only artistic preferences',async()=>{
 const original=window.localStorage;let saved=null;
 try{
  window.localStorage={getItem:()=>null,setItem:(_key,value)=>{saved=value}};
  for(const language of ['en','pt-BR']){await i18n.changeLanguage(language);
   const hooks={...React,default:React,useState:initial=>[typeof initial==='function'?initial():initial,()=>{}],useEffect(){},useRef:value=>({current:value})};
   const {PsychoVisualizer}=compile('components/visualizer/PsychoVisualizer.tsx',{'react':hooks});
   const tree=PsychoVisualizer({levels:props.levels,active:true,inactiveLabel:'Inactive'});
   const selects=nodes(tree,n=>n.type==='select');assert.equal(selects.length,2);
   assert.equal(selects[0].props['aria-label'],i18n.t('nowPlaying.psycho.scene'));
   assert.deepEqual(nodes(selects[0],n=>n.type==='option').map(n=>n.props.children),psychoScene.PSYCHO_SCENES.map(scene=>i18n.t('nowPlaying.psycho.scenes.'+scene)));
   selects[0].props.onChange({target:{value:'tunnel'}});assert.deepEqual(JSON.parse(saved),{scene:'tunnel',quality:'auto',intensity:1});
   selects[1].props.onChange({target:{value:'economy'}});assert.deepEqual(JSON.parse(saved),{scene:'kaleidoscope',quality:'economy',intensity:1});
   const slider=nodes(tree,n=>n.type==='input')[0];assert.equal(slider.props['aria-label'],i18n.t('nowPlaying.psycho.intensity'));slider.props.onChange({target:{value:'1.3'}});assert.equal(JSON.parse(saved).intensity,1.3);
  }
 }finally{window.localStorage=original;await i18n.changeLanguage('en');}
});




test('fullscreen immersion is enabled only for healthy uninterrupted playback, keeping errors and interactions visible',()=>{
 const full={...props,fullscreen:true,embedded:false};assert.equal(View(full).props.enabled,true);
 for(const change of [{fullscreen:false},{embedded:true},{busy:true},{isSeeking:true},{hostingError:true},{controlFailed:true},
  {snapshot:{...snapshot,health:{state:'unavailable'}}},{snapshot:{...snapshot,playback:{...snapshot.playback,state:'pause'}}},
  {snapshot:{...snapshot,playback:{...snapshot.playback,state:'stop'}}},{snapshot:{...snapshot,playback:{...snapshot.playback,playback_error:{code:'queue_uncertain'}}}}])assert.equal(View({...full,...change}).props.enabled,false);
 assert.equal(View({...full,queueOpen:true}).props.enabled,true,'visible queue content is not closed or reset by immersion');
});

test('queue panel memory stays separate for each layout and survives host remounts without any playback command',()=>{
 const savedWindow=window,savedDocument=globalThis.document,storage=new Map(),events=new Map();
 globalThis.window={...window,localStorage:{getItem:key=>storage.get(key)??null,setItem:(key,value)=>storage.set(key,value)},addEventListener:(key,fn)=>events.set(key,fn),removeEventListener:(key,fn)=>{if(events.get(key)===fn)events.delete(key)}};
 try{
  const mount=embedded=>{
   const slots=[],effects=[];let cursor=0;
   const hooks={...React,default:React,useState:initial=>{const index=cursor++;if(!(index in slots))slots[index]=typeof initial==='function'?initial():initial;return[slots[index],next=>{slots[index]=typeof next==='function'?next(slots[index]):next}]},useEffect:fn=>effects.push(fn),useRef:initial=>({current:initial})};
   const {NowPlayingHost}=compile('components/NowPlayingHost.tsx',{'react':hooks,'./NowPlayingPresentation':{NowPlayingPresentation:()=>null},'./NowPlayingQueue':{NowPlayingQueue:()=>null},'@tauri-apps/api/event':{},'@tauri-apps/api/window':{},'../services/audio':{audioService:new Proxy({},{get(){assert.fail('panel preferences cannot read/change playback')}})},'../services/nowPlayingWindow':{}});
   return {render(){cursor=0;effects.length=0;return NowPlayingHost({snapshot,owner,embedded,onReady(){}})},effects};
  };
  const host=mount(true);let tree=host.render();assert.equal(tree.props.queueOpen,true);
  tree.props.onQueue();tree=host.render();assert.equal(tree.props.queueOpen,false);
  tree.props.onLayoutChange('psycho');tree=host.render();assert.equal(tree.props.queueOpen,true,'new layouts retain the existing default until explicitly chosen');tree.props.onQueue();tree=host.render();assert.equal(tree.props.queueOpen,false);
  tree.props.onLayoutChange('audiophile');tree=host.render();assert.equal(tree.props.queueOpen,false);tree.props.onQueue();tree=host.render();assert.equal(tree.props.queueOpen,true);
  tree.props.onLayoutChange('psycho');tree=host.render();assert.equal(tree.props.queueOpen,false);
  const detached=mount(false);assert.equal(detached.render().props.queueOpen,false);
  const sync=detached.effects.find(fn=>fn.toString().includes('syncLook'));const cleanup=sync();
  const beforeWrites=storage.get(layoutHelpers.NOW_PLAYING_QUEUE_PANELS_KEY);
  events.get('storage')({key:layoutHelpers.NOW_PLAYING_QUEUE_PANELS_KEY,newValue:'{"psycho":true,"audiophile":true,"sleeve":false,"poster":true}'});
  assert.equal(detached.render().props.queueOpen,true);assert.equal(storage.get(layoutHelpers.NOW_PLAYING_QUEUE_PANELS_KEY),beforeWrites,'storage sync does not echo writes');cleanup();
  const remembered=JSON.parse(storage.get(layoutHelpers.NOW_PLAYING_QUEUE_PANELS_KEY));assert.equal(remembered.audiophile,true);assert.equal(remembered.psycho,false);
  let focus=0;globalThis.document={getElementById:()=>({focus(){focus++}})};
  const esc=detached.effects.find(fn=>fn.toString().includes('const escape'));const closeEsc=esc();
  events.get('keydown')({key:'Escape',defaultPrevented:false,preventDefault(){},stopPropagation(){}});
  assert.equal(detached.render().props.queueOpen,false);assert.equal(focus,1);assert.equal(JSON.parse(storage.get(layoutHelpers.NOW_PLAYING_QUEUE_PANELS_KEY)).psycho,false);closeEsc();
 }finally{globalThis.window=savedWindow;globalThis.document=savedDocument;}
});


test('local lyrics mount only in the fifth Lyrics layout in embedded and detached hosts',()=>{
 const localLyrics=({track})=>React.createElement('section',{'data-local-lyrics':true,'data-track-uri':track?.current_media?.uri??'', 'data-snapshot-consistent':String(track?.snapshot_consistent)},track?.current_media?.kind??'no-track');
 const {NowPlayingPresentation:LyricsView}=compile('components/NowPlayingPresentation.tsx',{'./TrackLyrics':{TrackLyrics:localLyrics}});
 for(const embedded of [true,false])for(const layout of layoutHelpers.NOW_PLAYING_LAYOUTS){
  const playback={...snapshot.playback,current_media:{kind:'local',uri:'sqlite-track://first-album-track',queue_index:0},snapshot_consistent:true};
  const tree=LyricsView({...props,embedded,layout,snapshot:{...snapshot,playback}});
  assert.equal(nodes(tree,n=>n.type===localLyrics).length,layout==='lyrics'?1:0);
  if(layout==='lyrics'){
   const lyricsNode=nodes(tree,n=>n.type===localLyrics)[0];
   assert.equal(lyricsNode.props.track.current_media.uri,'sqlite-track://first-album-track','the actual presentation forwards the confirmed first queue identity unchanged');
   assert.equal(lyricsNode.props.track.snapshot_consistent,true,'the lyrics component receives the queue confirmation state');
  }
  const html=renderToStaticMarkup(React.createElement(LyricsView,{...props,embedded,layout}));
  assert.equal(html.includes('data-local-lyrics="true"'),layout==='lyrics');
  assert.doesNotMatch(html,/LRCLIB|Buscar letras online|Find lyrics online/);
  if(layout==='sleeve')assert.ok(html.includes(i18n.t('nowPlaying.look.recordDetails')));
  assert.ok(nodes(tree,n=>n.type==='button'&&n.props['aria-label']===i18n.t('player.pause')).length);
 }
});


test('cover double-click and visible fullscreen button share one window action in every layout and host',()=>{
 for(const layout of layoutHelpers.NOW_PLAYING_LAYOUTS)for(const embedded of [true,false]){
  const calls=[];const tree=View({...props,layout,embedded,onFullscreen:()=>calls.push('fullscreen'),onTogglePlay:()=>assert.fail('cover must not toggle playback')});
  const cover=nodes(tree,n=>n.props?.className==='np-cover')[0];assert.equal(cover.props.onClick,undefined);
  let prevented=0;cover.props.onDoubleClick({button:0,preventDefault(){prevented++}});
  nodes(tree,n=>n.type==='button'&&n.props['aria-label']===i18n.t('nowPlaying.enterFullscreen'))[0].props.onClick();
  assert.deepEqual(calls,['fullscreen','fullscreen']);assert.equal(prevented,1);assert.equal(cover.props.title,i18n.t('nowPlaying.coverFullscreen'));
  for(const change of [{busy:true},{controlsDisabled:true}]){
   const disabled=View({...props,layout,embedded,...change,onFullscreen:()=>assert.fail('handoff cannot toggle fullscreen')});
   nodes(disabled,n=>n.props?.className==='np-cover')[0].props.onDoubleClick({button:0,preventDefault(){assert.fail('unhandled click should not be consumed')}});
   assert.equal(nodes(disabled,n=>n.type==='button'&&n.props['aria-label']===i18n.t('nowPlaying.enterFullscreen'))[0].props.disabled,true);
  }
 }
 const {NowPlayingLayoutPicker}=dependencies['./NowPlayingLayoutPicker'];const picker=NowPlayingLayoutPicker({layout:'audiophile',placement:'frame'});
 const select=nodes(picker,n=>n.type==='select')[0];assert.equal(select.props['aria-keyshortcuts'],'1 2 3 4 5');assert.equal(select.props.title,i18n.t('nowPlaying.look.shortcuts'));assert.equal(select.props.className,'np-look-picker-select');assert.equal(select.props.value,'audiophile');
 const pickerLabel=nodes(picker,n=>n.type==='label'&&n.props.className?.includes('np-look-picker-control'))[0];assert.ok(pickerLabel);assert.ok(nodes(pickerLabel,n=>n.props.className==='np-look-picker-current').some(n=>n.props.children===i18n.t('nowPlaying.layouts.audiophile')));
 const styles=readFileSync(new URL('../src/components/nowPlaying.css',import.meta.url),'utf8');assert.match(styles,/\.np-look-picker-control > \.np-look-picker-select\s*\{[^}]*position:\s*absolute[^}]*inset:\s*0[^}]*width:\s*100%[^}]*height:\s*100%[^}]*opacity:\s*0/s);
});

test('Navidrome artwork reaches PlayerBar and all four Now Playing layouts in embedded and detached hosts',()=>{
 const cover='data:image/png;base64,bmF2aWRyb21l';
 const current={...snapshot.playback,state:'play',thumb:cover,plex_image:null,current_media:{kind:'navidrome',connection_id:'fixture-nav',song_id:'fixture-song',queue_index:0}};
 const hooks={...React,default:React,useEffect(){},useRef:value=>({current:value}),useState:value=>[value,()=>{}]};
 const {PlayerBar}=compile('components/PlayerBar.tsx',{'react':hooks,'../services/audio':{audioService:{}}});
 assert.equal(nodes(PlayerBar({status:current,health:snapshot.health,route:snapshot.route,onToggleQueue(){},isQueueOpen:false}),node=>node.type==='img')[0].props.src,cover);
 const {NowPlayingHost}=compile('components/NowPlayingHost.tsx',{'react':hooks,'./NowPlayingPresentation':{NowPlayingPresentation:View},'./NowPlayingQueue':{NowPlayingQueue:()=>null},'@tauri-apps/api/event':{},'@tauri-apps/api/window':{},'../services/audio':{audioService:{}},'../services/nowPlayingWindow':{}});
 for(const embedded of [true,false])for(const layout of layoutHelpers.NOW_PLAYING_LAYOUTS){
  const host=NowPlayingHost({snapshot:{...snapshot,playback:current,sourceInfo:null},owner,embedded,onReady(){}});
  const html=renderToStaticMarkup(React.createElement(View,{...host.props,layout}));assert.ok(html.includes(cover),`${layout}/${embedded}`);assert.equal(host.props.snapshot.playback.current_media.connection_id,'fixture-nav');
 }
});

test('Navidrome lower player and Now Playing expose artist and album links while radio remains non-navigable',()=>{
 const text=node=>node==null?'':typeof node==='string'?node:Array.isArray(node)?node.map(text).join(''):text(node.props?.children);
 const current={...snapshot.playback,state:'play',title:'Nav Track',artist:'Nav Artist',album:'Nav Album',current_media:{kind:'navidrome',connection_id:'nav',song_id:'song',queue_index:0}};
 const hooks={...React,default:React,useEffect(){},useRef:value=>({current:value}),useState:value=>[value,()=>{}]};
 const {PlayerBar}=compile('components/PlayerBar.tsx',{'react':hooks,'../services/audio':{audioService:{}}});let albums=0,artists=0;
 const bar=PlayerBar({status:current,health:snapshot.health,route:snapshot.route,onToggleQueue(){},isQueueOpen:false,onNavigateToAlbum:()=>albums++,onNavigateToArtist:()=>artists++});
 for(const label of ['Nav Track','Nav Album','Nav Artist']){const button=nodes(bar,n=>n.type==='button'&&text(n).trim()===label)[0];assert.ok(button,label);button.props.onClick();}
 assert.equal(albums,2);assert.equal(artists,1);
 const navigations=[];const tree=View({...props,snapshot:{...snapshot,playback:current},onNavigate:view=>navigations.push(view)});
 for(const label of ['Nav Album','Nav Artist'])nodes(tree,n=>n.type==='button'&&text(n).trim()===label)[0].props.onClick();assert.deepEqual(navigations,['album','artist']);
});

test('visualizer capture follows the selected layout in both modes and stops when hidden', async () => {
 const storage=window.localStorage;
 try { for (const embedded of [true,false]) for (const usageMode of ['simple','full']) for (const layout of layoutHelpers.NOW_PLAYING_LAYOUTS) for (const analyzerRequested of [false,true]) for (const state of ['play','pause','stop']) {
  window.localStorage={getItem:key=>key===layoutHelpers.NOW_PLAYING_LOOK_KEY?JSON.stringify({layout,psychoPlacement:'frame'}):null,setItem(){}};
  const effects=[],calls=[],ready=[];
  const hooks={...React,default:React,useEffect:effect=>effects.push(effect),useRef:value=>({current:value}),useState:initial=>[typeof initial==='function'?initial():initial,()=>{}]};
  const {NowPlayingHost}=compile('components/NowPlayingHost.tsx',{'react':hooks,'./NowPlayingPresentation':{NowPlayingPresentation:View},'./NowPlayingQueue':{NowPlayingQueue:()=>null},'@tauri-apps/api/event':{listen:async name=>{calls.push(['listen',name]);return()=>calls.push(['unlisten',name])}},'@tauri-apps/api/window':{},'../services/audio':{audioService:{}},'../services/nowPlayingWindow':{AUDIO_LEVEL_EVENT:'levels',ANALYZER_STATUS_EVENT:'status',startAudioAnalyzer:async()=>calls.push(['start']),stopAudioAnalyzer:async()=>calls.push(['stop'])}});
  const currentOwner={...owner,host:embedded?'main':'now-playing'};
  const rendered=NowPlayingHost({snapshot:{...snapshot,usageMode,playback:{...snapshot.playback,state}},owner:currentOwner,embedded,analyzerRequested,onReady:value=>ready.push(value)});
  const cleanup=effects[2]();for(let i=0;i<12;i++)await Promise.resolve();
  const shouldCapture=state==='play'&&(layoutHelpers.nowPlayingVisualizersEnabled(layout)||analyzerRequested);
  assert.deepEqual(ready,[currentOwner]);assert.equal(rendered.props.snapshot.usageMode,usageMode);
  assert.equal(calls.filter(([kind])=>kind==='start').length,shouldCapture?1:0);
  assert.equal(calls.filter(([kind])=>kind==='listen').length,shouldCapture?2:0);
  cleanup?.();for(let i=0;i<12;i++)await Promise.resolve();
  assert.equal(calls.filter(([kind])=>kind==='stop').length,shouldCapture?1:0);
 } } finally {window.localStorage=storage;}
});
test('Simple keeps the selected visualizer and playback controls; layouts without visuals stay off', () => {
 for(const embedded of [true,false])for(const layout of layoutHelpers.NOW_PLAYING_LAYOUTS){
  const tree=View({...props,embedded,layout,snapshot:{...snapshot,usageMode:'simple'}});
  assert.equal(nodes(tree,node=>node.type===dependencies['./visualizer/VisualizerPanel'].VisualizerPanel).length,layout==='audiophile'?1:0);
  assert.equal(nodes(tree,node=>node.props?.className==='np-cover').length,1);
  assert.equal(nodes(tree,node=>node.type==='button'&&node.props['aria-label']===i18n.t('player.pause')).length,1);
 }
});


test('Psycho uses analyzer availability in both modes and keeps its pause guidance', () => {
 for (const embedded of [true,false]) for (const usageMode of ['simple','full']) for (const analyzerAvailable of [false,true]) for (const state of ['play','pause','stop']) {
  const tree=View({...props,embedded,layout:'psycho',analyzerAvailable,snapshot:{...snapshot,usageMode,playback:{...snapshot.playback,state}}});
  const scene=nodes(tree,node=>node.type===dependencies['./visualizer/PsychoVisualizer'].PsychoVisualizer)[0];
  assert.equal(scene.props.active,state==='play'&&analyzerAvailable);
  assert.notEqual(scene.props.compact, true);
  const unavailable=View({...props,embedded,layout:'psycho',analyzerAvailable,snapshot:{...snapshot,usageMode,health:{state:'unavailable'},playback:{...snapshot.playback,state}}});
  assert.equal(nodes(unavailable,node=>node.type===dependencies['./visualizer/PsychoVisualizer'].PsychoVisualizer)[0].props.active,false);
 }
});

test('Desktop and Appliance expose edit-only Subsonic actions while Local and Plex keep insertion menus', async () => {
 const items = [
  {title:'Subsonic',media_locator:{kind:'navidrome',connection_id:'server',song_id:'one'}},
  {title:'Local',media_locator:{kind:'local',uri:'file:///local.flac'}},
  {title:'Plex',media_locator:{kind:'plex',server_id:'plex',rating_key:'two'}},
  {title:'Radio',media_locator:{kind:'radio',url:'radio'}},
  {title:'UPnP',media_locator:{kind:'upnp',uri:'receiver'}},
 ];
 const requests = [], edits = [];
 function render(appliance, available, status = snapshot.playback) {
  requests.length = 0;
  let cursor = 0;
  const slots = [{items, phase:'ready'}, {top:0,height:480}];
  const hooks = {...React, default:React, useEffect(){}, useLayoutEffect(){}, useMemo:fn=>fn(), useId:()=> 'queue-test',
   useRef:value=>({current:value}), useState:value=>[slots[cursor++]??value,()=>{}]};
  const {NowPlayingQueue} = compile('components/NowPlayingQueue.tsx', {
   react:hooks, './QueueInsertionMenu':{useQueueInsertion:()=>({trigger(request){requests.push(request);},open(){}})},
   '../services/audio':{audioService:{getQueueEditSnapshot:async()=>({tracks:items,revision:'rev'}),editQueue:async(revision,action)=>edits.push([revision,action])}},
  });
  return NowPlayingQueue({open:true, available, appliance, status});
 }
 for (const appliance of [false,true]) {
  const tree = render(appliance,true);
  assert.deepEqual(requests.map(request=>[request.track.media_locator.kind,request.editOnly]),[
   ['navidrome',true],['local',false],['plex',false],
  ]);
  assert.equal(nodes(tree,n=>n.type==='button'&&n.props.draggable===true).length,3);
  const subsonic = requests[0];
  const actions = Object.fromEntries(subsonic.actions.map(action=>[action.id,action]));
  assert.equal(actions['move-up'].disabled,true);
  const intent = {current:()=>true,confirmCurrent:async()=>true};
  await actions['move-down'].run(intent);
  await actions.remove.run(intent);
  assert.deepEqual(edits.slice(-2),[['rev',{kind:'move',from:0,to:1}],['rev',{kind:'remove',index:0}]]);
  render(appliance,true,{...snapshot.playback,state:'play',current_media:{kind:'navidrome',connection_id:'server',song_id:'one',queue_index:0}});
  assert.equal(requests[0].actions.find(action=>action.id==='remove').disabled,true);
 }
 render(false,false);
 assert.equal(requests.some(request=>request.track.media_locator.kind==='navidrome'),false);
});

test('full screen effects fill the window, are never remembered and give the old place back',()=>{
 const {placePsycho,leavePsychoFullscreen,parseNowPlayingLook,saveNowPlayingLook}=layoutHelpers;
 const look={layout:'psycho',psychoPlacement:'background'},full=placePsycho(look,'fullscreen');
 assert.equal(full.psychoPlacement,'fullscreen');assert.deepEqual(leavePsychoFullscreen(full),look);assert.deepEqual(leavePsychoFullscreen(placePsycho(full,'fullscreen')),look);
 const original=window.localStorage;let saved=null;
 try{window.localStorage={getItem:()=>saved,setItem:(_key,value)=>{saved=value}};saveNowPlayingLook(full);assert.deepEqual(parseNowPlayingLook(saved),look);}finally{window.localStorage=original;}
 assert.equal(parseNowPlayingLook('{"layout":"psycho","psychoPlacement":"fullscreen"}').psychoPlacement,'frame');
 for(const embedded of [true,false]){
  const tree=View({...props,embedded,layout:'psycho',psychoPlacement:'fullscreen'});
  assert.equal(tree.props['data-psycho-placement'],'fullscreen');assert.equal(tree.props.enabled,true,'controls fade in both hosts');
 }
 assert.equal(View({...props,embedded:true,layout:'poster',psychoPlacement:'fullscreen'}).props.enabled,false);
});
