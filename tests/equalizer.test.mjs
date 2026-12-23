import * as unsaved from '../src/utils/unsavedEqualizer.ts';
import * as numbers from '../src/components/eqNumbers.ts';
import * as equalizerError from '../src/utils/equalizerError.ts';
import * as equalizerAvailability from '../src/utils/equalizerAvailability.ts';
import * as headphoneUtils from '../src/utils/headphones.ts';
import * as audioExperience from '../src/utils/audioExperience.ts';
import test from 'node:test';import assert from 'node:assert/strict';import {readFileSync,writeFileSync,readdirSync} from 'node:fs';import ts from 'typescript';import React from 'react';import * as jsx from 'react/jsx-runtime';import * as icons from 'lucide-react';import i18next from 'i18next';import {renderToStaticMarkup} from 'react-dom/server';import * as math from '../src/utils/equalizer.ts';import * as graphMath from '../src/utils/equalizerGraph.ts';
const i18n=i18next.createInstance();await i18n.init({lng:'en',resources:Object.fromEntries(['en','pt-BR'].map(l=>[l,{translation:JSON.parse(readFileSync(new URL(`../src/locales/${l}.json`,import.meta.url)))}]))});
const compile=(file,deps)=>{const code=ts.transpileModule(readFileSync(new URL(`../src/${file}`,import.meta.url),'utf8'),{compilerOptions:{jsx:ts.JsxEmit.ReactJSX,module:ts.ModuleKind.CommonJS,target:ts.ScriptTarget.ES2020}}).outputText;const ex={};new Function('require','exports',code)(n=>{if(n==='./eqNumbers')return numbers;if(n==='../utils/equalizerGraph')return graphMath;if(n==='../utils/equalizerAvailability')return equalizerAvailability;if(n==='../../utils/equalizerAvailability')return equalizerAvailability;if(n==='./EqHelp')return {EqHelp:({title})=>React.createElement('button',{'aria-label':title},'?')};if(n==='./OpraCatalogBrowser')return {OpraCatalogBrowser:()=>null};if(n==='./EqNumberInput')return compile('components/EqNumberInput.tsx',{'react':React,'react/jsx-runtime':jsx,'./eqNumbers':numbers});if(n==='../../components/AudioModeSelector'||n==='./AudioModeSelector')return compile('components/AudioModeSelector.tsx',{'react-i18next':{useTranslation:()=>({t:i18n.t.bind(i18n)})},'lucide-react':icons,'react/jsx-runtime':jsx});if(n==='../../utils/audioExperience'||n==='../utils/audioExperience')return audioExperience;if(n==='../../utils/equalizerBuiltinLabel'||n==='../utils/equalizerBuiltinLabel')return compile('utils/equalizerBuiltinLabel.ts',{});assert.ok(n in deps,n);return deps[n]},ex);return ex;};
const off={in_path:false,revision:0,phase:'off',applied:null,error:null,pcm_rate:48000,pcm_channels:2,verified:false};const catalog=()=>({config:{schema_version:1,enabled:false,active_preset:{kind:'built_in',id:'flat'},user_presets:[]},revision:'fixture',built_ins:[math.flatPreset()],runtime:off,shared:true,runtime_available:true});
const nodes=(tree,p)=>Array.isArray(tree)?tree.flatMap(n=>nodes(n,p)):!tree||typeof tree!=='object'?[]:[...(p(tree)?[tree]:[]),...nodes(tree.props?.children,p)];
function host(service,props={}){let states=[],refs=[],effects=[],si=0,ri=0;const cleanups=[];const hooks={...React,default:React,useState:v=>{const i=si++;if(!(i in states))states[i]=typeof v==='function'?v():v;return[states[i],n=>states[i]=typeof n==='function'?n(states[i]):n]},useRef:v=>refs[ri++]??={current:v},useMemo:f=>f(),useCallback:f=>f,useEffect:f=>effects.push(f)};const graph=compile('components/EqGraph.tsx',{'react':{...React,useMemo:f=>f(),useRef:v=>({current:v})},'react/jsx-runtime':jsx,'react-i18next':{useTranslation:()=>({t:i18n.t.bind(i18n)})},'../utils/equalizer':math});const {EqualizerView}=compile('components/EqualizerView.tsx',{'react':hooks,'react-dom':{createPortal:node=>node},'../utils/unsavedEqualizer':unsaved,'react/jsx-runtime':jsx,'lucide-react':icons,'react-i18next':{useTranslation:()=>({t:i18n.t.bind(i18n)})},'../services/equalizer':{equalizerService:service},'../utils/equalizer':math,'../utils/equalizerError':equalizerError,'../utils/headphones':headphoneUtils,'./equalizer.css':{},'./EqGraph':graph,'./EqComparison':compile('components/EqComparison.tsx',{'react':React,'react/jsx-runtime':jsx,'react-i18next':{useTranslation:()=>({t:i18n.t.bind(i18n)})},'../services/equalizer':{equalizerService:service}}),'./EqLibrary':compile('components/EqLibrary.tsx',{'react':React,'react/jsx-runtime':jsx,'lucide-react':icons,'react-i18next':{useTranslation:()=>({t:i18n.t.bind(i18n)})},'../services/equalizer':{equalizerService:service},'../utils/equalizer':math,'./EqGraph':graph})});let mounted=false;return{render(extra={}){si=ri=0;effects=[];const tree=EqualizerView({shared:true,available:true,runtime:off,onConfigure(){},...props,...extra});if(!mounted){mounted=true;for(const f of effects){const cleanup=f();if(typeof cleanup==='function')cleanups.push(cleanup)}}return tree},unmount(){for(const f of cleanups)f()},states};}
const flush=async()=>{for(let i=0;i<20;i++)await Promise.resolve()};const touch=tree=>nodes(tree,n=>n.type==='input'&&n.props.type==='range'&&n.props['aria-label']===i18n.t('equalizer.preamp'))[0].props.onChange({target:{value:'-0.5'}});const by=(tree,text)=>nodes(tree,n=>n.type==='button'&&n.props.children===text)[0];
test('retired built-in IDs resolve to one canonical option in the editor',()=>{
 const {canonicalBuiltinId,canonicalPresetRef,groupPresetRefsByCanonical}=compile('utils/equalizerBuiltinLabel.ts',{});
 const catalog={builtin_aliases:{style_reggae_v2:'style_deep_bass_v1',tone_dance_v3:'style_bass_v1'}};
 assert.equal(canonicalBuiltinId(catalog,'style_reggae_v2'),'style_deep_bass_v1');
 assert.deepEqual(canonicalPresetRef(catalog,{kind:'built_in',id:'tone_dance_v3'}),{kind:'built_in',id:'style_bass_v1'});
 assert.deepEqual(canonicalPresetRef(catalog,{kind:'user',id:'personal'}),{kind:'user',id:'personal'});
 assert.equal(canonicalBuiltinId(catalog,'style_rock_v2'),'style_rock_v2');
 const groups=groupPresetRefsByCanonical(catalog,[{kind:'built_in',id:'style_reggae_v2'},{kind:'built_in',id:'style_deep_bass_v1'},{kind:'user',id:'personal'}]);
 assert.deepEqual(groups.map(group=>[group.key,group.references.length]),[['built_in:style_deep_bass_v1',2],['user:personal',1]]);
});
test('graph uses an adaptive dB scale, shares pointer and point coordinates, and honestly expands protected gain',()=>{
 const ref={current:null},changes=[],added=[];const {EqGraph}=compile('components/EqGraph.tsx',{'react':{useRef:()=>ref,useMemo:f=>f(),useState:v=>[v,()=>{}],useEffect:()=>{}},'react/jsx-runtime':jsx,'react-i18next':{useTranslation:()=>({t:i18n.t.bind(i18n)})},'../utils/equalizer':math});
 const p=math.flatPreset();p.bands[0].enabled=true;p.bands[0].gain_db=12;
 const props={preset:p,budget:math.protection(p),selected:null,onSelect(){},onChange:(...v)=>changes.push(v),onAdd:(...v)=>added.push(v)};
 let tree=EqGraph(props);let texts=nodes(tree,n=>n.type==='text').map(n=>n.props.children).flat().join(' ');assert.match(texts,/-15/);assert.doesNotMatch(texts,/-24/);let circle=nodes(tree,n=>n.type==='circle')[0];assert.ok(Math.abs(circle.props.cy-54.8)<1e-8);
 const svg=nodes(tree,n=>n.type==='svg')[0],target={getBoundingClientRect:()=>({left:0,top:0,width:1000,height:350})};svg.props.onDoubleClick({clientX:500,clientY:162,currentTarget:target,target});assert.equal(added.at(-1)[1],0);svg.props.onDoubleClick({clientX:500,clientY:28,currentTarget:target,target});assert.equal(added.at(-1)[1],15);
 circle.props.onPointerDown({button:0,pointerId:1,preventDefault(){},currentTarget:{setPointerCapture(){},focus(){}}});svg.props.onPointerMove({clientX:500,clientY:269.2,currentTarget:target});assert.ok(Math.abs(changes.at(-1)[1].gain_db+12)<1e-8);svg.props.onPointerCancel();assert.deepEqual(changes.at(-1)[1],p.bands[0]);
 const flat=math.flatPreset();tree=EqGraph({...props,preset:flat,budget:{...math.protection(flat),effective_preamp_db:-23},showGain:true});texts=nodes(tree,n=>n.type==='text').map(n=>n.props.children).flat().join(' ');assert.match(texts,/-30/);assert.match(renderToStaticMarkup(tree),/expanded/);const line=nodes(tree,n=>n.type==='path'&&n.props.strokeDasharray)[0];const ys=line.props.d.split(' ').map(v=>Number(v.split(',')[1]));assert.ok(ys.every(y=>Math.abs(y-(162+23*268/60))<1e-8));assert.equal(line.props.strokeWidth,'2.6');
 const modest=math.flatPreset();modest.bands[0].enabled=true;modest.bands[0].gain_db=3;tree=EqGraph({...props,preset:modest,budget:math.protection(modest)});texts=nodes(tree,n=>n.type==='text').map(n=>n.props.children).flat().join(' ');assert.match(texts,/-4/);assert.match(texts,/-2/);assert.doesNotMatch(texts,/\d\.\d/);assert.doesNotMatch(texts,/-15/);assert.equal(nodes(tree,n=>n.type==='text'&&n.props.x===41&&n.props.textAnchor==='end').length,5);
 const peak=nodes(tree,n=>n.type==='circle'&&n.props['data-eq-point'])[0];assert.equal(peak.props.r,9);assert.equal(peak.props.cy,61.5);const requested=nodes(tree,n=>n.type==='path'&&n.props.stroke==='#f0b429')[0];assert.equal(requested.props.strokeWidth,'3.2');
 const stacked=math.flatPreset();for(const b of stacked.bands){b.enabled=true;b.frequency_hz=1000;b.gain_db=12;}tree=EqGraph({...props,preset:stacked,budget:null});assert.match(renderToStaticMarkup(tree),/expanded/);for(const path of nodes(tree,n=>n.type==='path'))assert.ok(path.props.d.split(' ').every(v=>{const y=Number(v.split(',')[1]);return y>=28-1e-7&&y<=296+1e-7}));
});
test('graph safely maps per-filter gains through ±15 dB and expands for stacked combined response',()=>{
 for(const gain of [-15,-12,0,12,15]){
  const preset=math.flatPreset();preset.bands[0].enabled=true;preset.bands[0].gain_db=gain;
  assert.equal(math.validDraft(preset),true);const sampled=graphMath.sampleEqualizerGraph(preset,null,false);
  const range=graphMath.equalizerGraphRange([...sampled.individual,sampled.requested,preset.bands.filter(b=>b.enabled).map(b=>b.gain_db)]);
  assert.ok(range>=Math.abs(gain));const y=graphMath.equalizerGraphY(gain,28,268,range);
  assert.ok(y>=28&&y<=296);assert.ok(Math.abs(graphMath.equalizerGraphGain(y,28,268,range)-gain)<1e-8);
  const path=graphMath.equalizerGraphPath(sampled.requested,48,904,28,268,range);
  assert.ok(path.length>0&&!/NaN|Infinity/.test(path));
 }
 const stacked=math.flatPreset();for(const band of stacked.bands){band.enabled=true;band.frequency_hz=1000;band.gain_db=15;}
 const sampled=graphMath.sampleEqualizerGraph(stacked,math.protection(stacked)?.effective_preamp_db??null,true);
 const individualMaximum=Math.max(...sampled.individual.flatMap(curve=>curve??[]));
 const combinedMaximum=Math.max(...sampled.requested);
 assert.ok(individualMaximum<=15+1e-7);assert.ok(combinedMaximum>15);
 const range=graphMath.equalizerGraphRange([...sampled.individual,sampled.requested,...(sampled.combined?[sampled.combined]:[])]);
 assert.ok(range>15);for(const curve of [...sampled.individual,sampled.requested,...(sampled.combined?[sampled.combined]:[])])if(curve){
  const path=graphMath.equalizerGraphPath(curve,48,904,28,268,range);assert.ok(path.length>0&&!/NaN|Infinity/.test(path));
  for(const pair of path.replace(/[ML]/g,' ').trim().split(/\s+/)){const [x,y]=pair.split(',').map(Number);assert.ok(Number.isFinite(x)&&Number.isFinite(y));assert.ok(y>=28-1e-7&&y<=296+1e-7);}
 }
});
test('catalog shows 19 canonical built-ins and displays a saved alias as its destination',async()=>{
 const visibleIds=['flat','style_rock_v2','style_metal_v1','style_jazz_v2','style_acoustic_v2','style_pop_v2','tone_classic_v3','style_electronic_v2','tone_hip_hop_v3','style_bass_v1','style_deep_bass_v1','voices_v2','style_clear_v1','smooth_v2','style_movie_v1','mood_balanced_v2','mood_relaxing_v2','mood_energetic_v2','mood_cozy_v2'];
 const names=JSON.parse(readFileSync(new URL('../src/locales/en.json',import.meta.url),'utf8')).equalizer.builtin;
 const makePreset=id=>({...math.flatPreset(),id,name:names[id]});
 const data=catalog();data.built_ins=visibleIds.map(makePreset);data.builtin_aliases={style_reggae_v2:'style_deep_bass_v1',tone_dance_v3:'style_bass_v1'};
 data.builtin_groups=[{id:'reference',preset_ids:['flat']},{id:'styles',preset_ids:visibleIds.filter(id=>id!=='flat'&&id!=='smooth_v2'&&!id.startsWith('mood_'))},{id:'moods',preset_ids:visibleIds.filter(id=>id.startsWith('mood_'))},{id:'tonal',preset_ids:['smooth_v2']}];
 data.config.active_preset={kind:'built_in',id:'style_reggae_v2'};data.config.user_presets=[{...math.flatPreset(),id:'user_rock',name:'Rock'}];
 const originalReference={...data.config.active_preset};const calls=[];
 const h=host({get:async()=>data,edit:async(revision,edit)=>{calls.push(edit);assert.equal(edit.action,'select');data.config.active_preset=edit.reference;return data},apply:async()=>{throw Error('Selection must not apply')}});h.render();await flush();
 for(const lang of ['en','pt-BR']){
  await i18n.changeLanguage(lang);let tree=h.render();
  const select=nodes(tree,n=>n.type==='select'&&n.props['aria-label']===i18n.t('equalizer.preset'))[0];
  const expectedActiveId=lang==='en'?'style_deep_bass_v1':'style_metal_v1';
  assert.equal(select.props.value,JSON.stringify({kind:'built_in',id:expectedActiveId}));
  assert.equal(h.states[1].id,expectedActiveId,'the draft resolves with the canonical curve');
  const groups=nodes(tree,n=>n.type==='optgroup');
  assert.deepEqual(groups.map(g=>g.props.label),['reference','styles','moods','tonal','user'].map(id=>i18n.t('equalizer.groups.'+id)));
  const options=nodes(tree,n=>n.type==='option'&&n.props.value?.startsWith('{'));
  const builtinOptions=options.filter(option=>JSON.parse(option.props.value).kind==='built_in');
  assert.equal(builtinOptions.length,19);assert.equal(new Set(builtinOptions.map(option=>option.props.value)).size,19);
  assert.equal(builtinOptions.filter(option=>JSON.parse(option.props.value).id==='mood_balanced_v2').length,1);
  assert.equal(groups.find(group=>group.props.label===i18n.t('equalizer.groups.moods')).props.children.length,4);
  assert.equal(builtinOptions.filter(option=>option.props.children===i18n.t('equalizer.builtin.style_rock_v2')).length,1);
  assert.equal(options.filter(option=>option.props.children==='Rock').length,2,'the personal homonym remains separate from the built-in');
  assert.equal(options.some(option=>String(option.props.children).includes('style_reggae_v2')),false);
  if(lang==='en')assert.equal(data.config.active_preset.id,'style_reggae_v2','catalog display does not rewrite the saved reference');
  assert.equal(nodes(tree,node=>node.props?.['data-eq-preset-description']!==undefined).length,1);
  select.props.onChange({target:{value:JSON.stringify({kind:'built_in',id:'style_metal_v1'})}});await flush();tree=h.render();
  assert.equal(data.config.active_preset.id,'style_metal_v1','only explicit selection saves a canonical ID');
 }
 assert.equal(calls.length,2);assert.ok(calls.every(call=>call.action==='select'));assert.notEqual(originalReference.id,data.config.active_preset.id);
 h.unmount();await i18n.changeLanguage('en');
});
test('natural factory collection preserves identities and moderate shapes with the exact Rust budget',()=>{
 const cases=JSON.parse(readFileSync(new URL('fixtures/equalizer-collection.json',import.meta.url),'utf8'));assert.equal(cases.length,14);const signatures=[];
 for(const c of cases){const p=c.preset;assert.ok(math.validDraft(p));assert.equal(p.bands.length,10);assert.ok(p.bands.filter(b=>b.enabled).length<=10);const budget=math.protection(p);assert.ok(budget);for(const key of ['effective_preamp_db','filter_bound_db','attenuation_db'])assert.ok(Math.abs(budget[key]-c.protection[key])<1e-7,`${p.id} ${key}`);
 const shape={...p,preamp_db:0};const curve=Array.from({length:1001},(_,i)=>math.responseDb(shape,20*1000**(i/1000)));assert.ok(curve.every(Number.isFinite));assert.ok(Math.max(...curve)<=5&&Math.min(...curve)>=-5,p.id);assert.equal(p.preamp_db,0);assert.ok(budget.effective_preamp_db+budget.filter_bound_db+budget.resampler_bound_db<=-1+1e-7,p.id+' protected output budget');signatures.push(curve.filter((_,i)=>i%50===0));
 for(let i=0;i<10;i++){const b=math.coefficients(p.bands[i],48000),got=[b[0]/b[3],b[1]/b[3],b[2]/b[3],b[4]/b[3],b[5]/b[3]];for(let k=0;k<5;k++)assert.ok(Math.abs(got[k]-c.coefficients[i][k])<1e-12);}
 }for(let i=0;i<signatures.length;i++)for(let j=i+1;j<signatures.length;j++)assert.ok(Math.max(...signatures[i].map((v,k)=>Math.abs(v-signatures[j][k])))>.2,`${cases[i].preset.id}/${cases[j].preset.id}`);
});
test('curve: unit Flat, peak center, preamp, disabled band, shelf ends and safe bounds',()=>{const p=math.flatPreset();assert.equal(p.bands.length,10);assert.ok(math.validDraft(p));for(const hz of [20,997,20000])assert.ok(Math.abs(math.responseDb(p,hz))<1e-8);p.bands[0]={...p.bands[0],enabled:true,frequency_hz:997,gain_db:6};assert.ok(Math.abs(math.responseDb(p,997)-6)<1e-8);p.preamp_db=-6;assert.ok(Math.abs(math.responseDb(p,997))<1e-8);p.bands[0].enabled=false;assert.ok(Math.abs(math.responseDb(p,997)+6)<1e-8);p.preamp_db=0;p.bands[0].enabled=true;p.bands[0].filter_type='low_shelf';assert.ok(math.responseDb(p,20)>5.9);assert.ok(Math.abs(math.responseDb(p,20000))<.01);p.bands[0].filter_type='high_shelf';assert.ok(math.responseDb(p,20000)>5.9);p.bands[0].q=NaN;assert.equal(math.validDraft(p),false);p.bands.pop();assert.equal(math.validDraft(p),false);});
test('EqualizerView exposes ±15 dB, associates inline gain errors outside the stable band row, and preserves the independent preamp range',async()=>{
 const h=host({get:async()=>catalog()});h.render();await flush();
 const add=tree=>nodes(tree,n=>n.type==='button'&&Array.isArray(n.props.children)&&n.props.children.includes(i18n.t('equalizer.addBand')))[0];
 add(h.render()).props.onClick();let tree=h.render();
 const gain=nodes(tree,n=>typeof n.type==='function'&&n.props['aria-label']===i18n.t('equalizer.gain'))[0];
 const preamp=nodes(tree,n=>typeof n.type==='function'&&n.props['aria-label']===i18n.t('equalizer.preampValue'))[0];
 assert.ok(gain&&preamp);assert.equal(gain.props.min,-15);assert.equal(gain.props.max,15);
 assert.equal(preamp.props.min,-24);assert.equal(preamp.props.max,12);
 for(const language of ['en','pt-BR']){
  await i18n.changeLanguage(language);tree=h.render();let control=nodes(tree,n=>typeof n.type==='function'&&n.props['aria-label']===i18n.t('equalizer.gain'))[0];
  assert.equal(control.props.min,-15);assert.equal(control.props.max,15);assert.equal(control.props['aria-describedby'],undefined);assert.equal(typeof control.props.onValidityChange,'function');
  control.props.onValidityChange(true);tree=h.render();control=nodes(tree,n=>typeof n.type==='function'&&n.props['aria-label']===i18n.t('equalizer.gain'))[0];
  const error=nodes(tree,n=>n.props['data-eq-field-error']!==undefined)[0],row=nodes(tree,n=>n.props['data-eq-band-fields']!==undefined)[0],q=nodes(tree,n=>typeof n.type==='function'&&n.props['aria-label']===i18n.t('equalizer.q'))[0];
  assert.ok(error);assert.equal(control.props['aria-describedby'],error.props.id);assert.equal(error.props.role,'alert');assert.match(error.props.children,/-15.*15/);assert.equal(error.props.children,language==='en'?'Allowed gain: -15 to +15 dB.':'Ganho permitido: -15 a +15 dB.');assert.ok(q);
  assert.equal(row.props.children.length,4,'feedback renders outside the flex row, leaving its controls in the same geometry');
  control.props.onValidityChange(false);assert.equal(nodes(h.render(),n=>n.props['data-eq-field-error']!==undefined).length,0);
 }
 h.unmount();await i18n.changeLanguage('en');
});
test('load and draft edits do not activate; explicit Apply sends one complete draft',async()=>{const calls=[];const data=catalog();const h=host({get:async()=>{calls.push('get');return data},apply:async(...v)=>{calls.push(['apply',...v]);return{runtime:{...off,revision:2,phase:'ready',applied:v[1],verified:true},audioRoute:null}}});h.render();await flush();let tree=h.render();assert.deepEqual(calls,['get']);nodes(tree,n=>n.type==='button'&&Array.isArray(n.props.children)&&n.props.children.includes(i18n.t('equalizer.addBand')))[0].props.onClick();tree=h.render();nodes(tree,n=>n.props.min===-15&&n.props.max===15&&n.props.onValueChange)[0].props.onValueChange(3);tree=h.render();assert.deepEqual(calls,['get']);by(tree,i18n.t('equalizer.apply')).props.onClick();await flush();assert.deepEqual(calls.map(v=>Array.isArray(v)?v[0]:v),['get','apply','get']);assert.equal(calls[1][1],true);assert.equal(calls[1][2].bands[0].gain_db,3);h.render({runtime:off});assert.equal(h.states[6].revision,2);h.unmount();});
test('saved personal preamp at -24 dB remains editable and unlocks after Apply before catalog refresh',async()=>{
 const data=catalog(),saved={...math.flatPreset(),id:'personal-low-gain',name:'Personal low gain',preamp_db:-24};
 data.config.active_preset={kind:'user',id:saved.id};data.config.user_presets=[saved];let reads=0,finishRefresh;const applied=[];
 const service={get:async()=>{reads++;if(reads===1)return data;return new Promise(resolve=>{finishRefresh=resolve})},apply:async(...args)=>{applied.push(args);return{runtime:{...off,revision:4,phase:'ready',applied:args[1],verified:true},audioRoute:null}}};
 const h=host(service);h.render();await flush();let tree=h.render();
 const slider=()=>nodes(h.render(),n=>n.type==='input'&&n.props.type==='range'&&n.props['aria-label']===i18n.t('equalizer.preamp'))[0];
 assert.equal(slider().props.value,-24);assert.equal(slider().props.disabled,false);
 const summary=nodes(tree,n=>n.props?.['data-eq-protection']!==undefined)[0];
 assert.equal(summary.props.children,i18n.t('equalizer.manualGainNoReduction',{requested:'-24'}));
 slider().props.onChange({target:{value:'-23.5'}});tree=h.render();assert.equal(h.states[1].preamp_db,-23.5);
 const preampLabel=nodes(tree,n=>n.type==='label'&&n.props.htmlFor==='equalizer-preamp-range')[0];
 const numberField=nodes(tree,n=>typeof n.type==='function'&&n.props?.['aria-label']===i18n.t('equalizer.preampValue'))[0];
 assert.ok(preampLabel);assert.equal(numberField.props.disabled,false);assert.equal(numberField.props.min,-24);assert.equal(numberField.props.max,12);
 numberField.props.onValueChange(-23.25);assert.equal(h.states[1].preamp_db,-23.25);tree=h.render();
 assert.equal(data.config.user_presets[0].preamp_db,-24,'draft editing does not rewrite the saved personal preset');
 by(tree,i18n.t('equalizer.apply')).props.onClick();await flush();tree=h.render();
 assert.equal(applied.length,1);assert.equal(applied[0][1].preamp_db,-23.25);assert.equal(h.states[6].applied.preamp_db,-23.25);
 assert.equal(slider().props.disabled,false,'catalog refresh is not part of the audio-apply lock');
 slider().props.onChange({target:{value:'-22.5'}});assert.equal(h.states[1].preamp_db,-22.5);
 finishRefresh(data);await flush();assert.equal(h.states[1].preamp_db,-22.5,'a late catalog refresh must not replace the newer editable draft');
 assert.equal(data.config.user_presets[0].preamp_db,-24);h.unmount();
});
test('editing an embedded preset changes only its draft and leaves the embedded entry read-only',async()=>{
 const data=catalog(),calls=[];const h=host({get:async()=>data,apply:async(...args)=>{calls.push(args);return{runtime:{...off,revision:2,phase:'ready',applied:args[1],verified:true}}}});
 h.render();await flush();let tree=h.render();const slider=nodes(tree,n=>n.type==='input'&&n.props.type==='range'&&n.props['aria-label']===i18n.t('equalizer.preamp'))[0];
 slider.props.onChange({target:{value:'-2'}});tree=h.render();assert.equal(h.states[1].preamp_db,-2);assert.equal(data.built_ins[0].preamp_db,0);
 assert.equal(by(tree,i18n.t('equalizer.save')).props.disabled,true,'the built-in definition cannot be overwritten');
 by(tree,i18n.t('equalizer.apply')).props.onClick();await flush();assert.equal(calls[0][1].preamp_db,-2);assert.equal(data.built_ins[0].preamp_db,0);h.unmount();
});
test('gain status separates manual gain from automatic protection only when it applies',async()=>{
 const h=host({get:async()=>catalog()});h.render();await flush();let tree=h.render(),summary=nodes(tree,n=>n.props?.['data-eq-protection']!==undefined)[0];
 assert.equal(summary.props.children,i18n.t('equalizer.manualAndAutomaticGain',{requested:'0',attenuation:'1',effective:'-1'}));
 const slider=nodes(tree,n=>n.type==='input'&&n.props.type==='range'&&n.props['aria-label']===i18n.t('equalizer.preamp'))[0];slider.props.onChange({target:{value:'6'}});tree=h.render();summary=nodes(tree,n=>n.props?.['data-eq-protection']!==undefined)[0];
 assert.equal(summary.props.children,i18n.t('equalizer.manualAndAutomaticGain',{requested:'6',attenuation:'7',effective:'-1'}));
 assert.doesNotMatch(summary.props.children,/After Apply|Após Aplicar/);h.unmount();
});
test('Direct disables activation; ten accessible bands and translated UI in both languages',async()=>{const calls=[];const h=host({get:async()=>catalog(),apply:async()=>calls.push('apply')},{shared:false});h.render();await flush();assert.equal(by(h.render(),i18n.t('equalizer.apply')),undefined);touch(h.render());for(const lang of ['en','pt-BR']){await i18n.changeLanguage(lang);const tree=h.render();assert.equal(by(tree,i18n.t('equalizer.apply')).props.disabled,true);assert.equal(nodes(tree,n=>n.type==='input'&&n.props.type==='checkbox'&&n.props['aria-label']!==i18n.t('equalizer.showGlobalGain')).length,0);assert.ok(nodes(tree,n=>n.type==='select'&&n.props['aria-label']===i18n.t('equalizer.selectBand')).length);const html=renderToStaticMarkup(tree);assert.doesNotMatch(html,/equalizer\.[a-z]/);assert.match(html,/aria-label/);}assert.deepEqual(calls,[]);h.unmount();await i18n.changeLanguage('en');});
test('unmount ignores late catalog; corrupt store never defaults into writable catalog',async()=>{let done;const h=host({get:()=>new Promise(r=>done=r)});h.render();h.unmount();done(catalog());await flush();assert.equal(h.states[0],null);const broken=host({get:async()=>{throw Error('broken')}});broken.render();await flush();assert.equal(broken.states[0],null);assert.equal(broken.states[5],'EQ_UNCONFIRMED');assert.equal(nodes(broken.render(),n=>n.type==='select').length,0);broken.unmount();});
test('IPC service uses explicit payloads without reads or transport commands',async()=>{const calls=[];const {equalizerService:s}=compile('services/equalizer.ts',{'@tauri-apps/api/core':{invoke:async(...args)=>calls.push(args)}});await s.apply(true,math.flatPreset());await s.edit('rev',{action:'select',reference:{kind:'built_in',id:'flat'}});assert.deepEqual(calls.map(c=>c[0]),['apply_equalizer','edit_equalizer']);assert.equal(calls[1][1].expectedRevision,'rev');});

if(process.env.SONANTE_EQ_PREVIEW_DIR)test('render private fixture preview',async()=>{const dir=process.env.SONANTE_EQ_PREVIEW_DIR;assert.ok(dir.endsWith('/outputs/sonante-eq-interaction'));const css=readdirSync(new URL('../dist/assets/',import.meta.url)).find(f=>f.endsWith('.css'));for(const lang of ['pt-BR','en']){await i18n.changeLanguage(lang);const h=host({get:async()=>catalog()});h.render();await flush();const html=renderToStaticMarkup(h.render());writeFileSync(`${dir}/preview-${lang}.html`,`<!doctype html><html lang="${lang}"><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><style>${readFileSync(new URL(`../dist/assets/${css}`,import.meta.url),'utf8')}body{margin:0;background:#131313;color:white;font-family:Arial,sans-serif}main{height:100vh}</style><body>${html}</body></html>`);h.unmount();}await i18n.changeLanguage('en');});

test('points have log coordinates, keyboard fine steps, ten reusable identities and finite gain protection',()=>{
 for(const x of [0,.1,.5,.9,1])assert.ok(Math.abs(math.frequencyX(math.xFrequency(x))-x)<1e-12);
 assert.equal(math.xFrequency(-10),20);assert.equal(math.xFrequency(10),20000);
 const p=math.flatPreset();let b=p.bands[0];assert.ok(math.movePoint(b,'ArrowRight',true).frequency_hz>b.frequency_hz);assert.ok(math.movePoint(b,'ArrowRight',true).frequency_hz<math.movePoint(b,'ArrowRight').frequency_hz);assert.equal(math.movePoint({...b,gain_db:15},'ArrowUp').gain_db,15);
 let budget=math.protection(p);assert.ok(budget.effective_preamp_db<=-1);const flatGain=budget.effective_preamp_db;p.preamp_db=12;budget=math.protection(p);assert.equal(budget.effective_preamp_db,flatGain);assert.equal(budget.attenuation_db,12-flatGain);for(const b of p.bands){b.enabled=true;b.frequency_hz=997;b.gain_db=12;}assert.equal(math.protection(p),null);
});

test('negative preamp reports only additional automatic attenuation and keeps the strict rate budget',()=>{
 const p=math.flatPreset();
 let budget=math.protection(p,48000);assert.ok(budget);assert.equal(budget.effective_preamp_db,-1);assert.equal(budget.attenuation_db,1);
 p.preamp_db=-6;budget=math.protection(p,48000);assert.ok(budget);assert.equal(budget.effective_preamp_db,-6);assert.equal(budget.attenuation_db,0);
 p.preamp_db=6;budget=math.protection(p,48000);assert.ok(budget);assert.equal(budget.effective_preamp_db,-1);assert.equal(budget.attenuation_db,7);
 p.preamp_db=-6;p.bands[0].enabled=true;p.bands[0].frequency_hz=1000;p.bands[0].q=.707;p.bands[0].gain_db=12;
 budget=math.protection(p,48000);assert.ok(budget);assert.ok(budget.effective_preamp_db < -6);assert.ok(budget.attenuation_db>0);
 p.preamp_db=-24;budget=math.protection(p,48000);assert.ok(budget);assert.equal(budget.effective_preamp_db,-24);assert.equal(budget.attenuation_db,0);
 for(const rate of [44100,48000,96000,192000]){const flat=math.flatPreset();flat.preamp_db=-6;const atRate=math.protection(flat,rate);assert.ok(atRate);assert.ok(atRate.effective_preamp_db<=-6);assert.ok(atRate.effective_preamp_db+atRate.filter_bound_db+atRate.resampler_bound_db<=atRate.ceiling_db+1e-9);assert.ok(Math.abs(atRate.attenuation_db-(-6-atRate.effective_preamp_db))<1e-10);}
});
test('actual editor adds/removes/reuses slots without IPC and discards back to applied settings',async()=>{
 const calls=[];const h=host({get:async()=>catalog(),apply:async()=>calls.push('unexpected')});h.render();await flush();const add=tree=>nodes(tree,n=>n.type==='button'&&Array.isArray(n.props.children)&&n.props.children.includes(i18n.t('equalizer.addBand')))[0];
 const originalIds=h.states[1].bands.map(b=>b.id);for(let i=0;i<10;i++){let tree=h.render();assert.equal(add(tree).props.disabled,false);add(tree).props.onClick()};let tree=h.render();assert.equal(add(tree).props.disabled,true);assert.equal(h.states[1].bands.filter(b=>b.enabled).length,10);assert.deepEqual(h.states[1].bands.map(b=>b.id),originalIds);assert.deepEqual(calls,[]);
 const remove=nodes(tree,n=>n.type==='button'&&Array.isArray(n.props.children)&&n.props.children.includes(i18n.t('equalizer.removeBand')))[0];remove.props.onClick();assert.equal(h.states[1].bands.filter(b=>b.enabled).length,9);add(h.render()).props.onClick();assert.deepEqual(h.states[1].bands.map(b=>b.id),originalIds);
 const applied=math.flatPreset();applied.id='personal_fixture';applied.bands[0].enabled=true;applied.bands[0].gain_db=-2;tree=h.render({runtime:{...off,revision:5,phase:'active',applied,verified:true,in_path:true}});by(tree,i18n.t('equalizer.discard')).props.onClick();assert.ok(math.sameSettings(h.states[1],applied));assert.equal(h.states[1].id,originalIds.length?"flat":"");assert.deepEqual(calls,[]);h.unmount();
});
test('graph uses actual SVG points, keyboard, drag/cancel and no wheel interception',()=>{
 const ref={current:null};const changes=[],selection=[];const {EqGraph}=compile('components/EqGraph.tsx',{'react':{useRef:()=>ref,useMemo:f=>f(),useState:v=>[v,()=>{}],useEffect:()=>{}},'react/jsx-runtime':jsx,'react-i18next':{useTranslation:()=>({t:i18n.t.bind(i18n)})},'../utils/equalizer':math});const preset=math.flatPreset();preset.bands[0].enabled=true;
 const props={preset,budget:math.protection(preset),selected:null,onSelect:id=>selection.push(id),onChange:(...v)=>changes.push(v),onAdd:(...v)=>changes.push(['add',...v])};let tree=EqGraph(props);const svg=nodes(tree,n=>n.type==='svg')[0],circle=nodes(tree,n=>n.type==='circle')[0];assert.equal(svg.props.onWheel,undefined);assert.equal(circle.props.role,'button');assert.equal(circle.props.tabIndex,0);circle.props.onKeyDown({key:'ArrowUp',shiftKey:false,preventDefault(){}});assert.equal(changes.at(-1)[1].gain_db,.5);
 circle.props.onPointerDown({button:0,pointerId:1,preventDefault(){},currentTarget:{setPointerCapture(){},focus(){}}});svg.props.onPointerMove({clientX:2000,clientY:-1000,currentTarget:{getBoundingClientRect:()=>({left:0,top:0,width:1000,height:350})}});assert.equal(changes.at(-1)[1].frequency_hz,20000);assert.equal(changes.at(-1)[1].gain_db,15);svg.props.onPointerCancel();assert.deepEqual(changes.at(-1)[1],preset.bands[0]);circle.props.onKeyDown({key:'Delete',preventDefault(){},currentTarget:{ownerSVGElement:{focus(){}}}});assert.deepEqual(changes.at(-1)[1],{enabled:false});assert.equal(selection.at(-1),null);
});
test('the Audio preferences show only the EQ switch while the independent page reuses the existing editor',()=>{const app=readFileSync(new URL('../src/App.tsx',import.meta.url),'utf8'),settings=readFileSync(new URL('../src/components/SettingsModal.tsx',import.meta.url),'utf8');assert.match(app,/label=\{t\("equalizer\.title"\)\}/);assert.doesNotMatch(app,/label=\{t\("settings\.pages\.audio"\)\}/);assert.match(app,/equalizerActive[\s\S]*?<EqualizerView/);assert.match(settings,/<EqualizerToggle/);assert.doesNotMatch(settings,/<EqualizerView/);});
test('curves and gain budget match the Rust coefficients exported for the real runtime proof',()=>{
 const cases=JSON.parse(readFileSync(new URL('fixtures/equalizer-collection.json',import.meta.url),'utf8'));
 for(const c of cases){const p=c.preset;const report=math.protection(p);assert.ok(report,p.id);for(const key of ['effective_preamp_db','filter_bound_db','attenuation_db'])assert.ok(Math.abs(report[key]-c.protection[key])<1e-7,`${p.id} ${key}`);for(let i=0;i<10;i++){const b=math.coefficients(p.bands[i],48000),got=[b[0]/b[3],b[1]/b[3],b[2]/b[3],b[4]/b[3],b[5]/b[3]];for(let k=0;k<5;k++)assert.ok(Math.abs(got[k]-c.coefficients[i][k])<1e-12,`${p.id} band ${i}`);}}
});
test('bypass level return needs explicit profile-bound confirmation, not the first click',async()=>{
 const p=math.flatPreset(),calls=[];const active={...off,revision:5,phase:'active',applied:p,verified:true,in_path:true,protection:math.protection(p)};const h=host({get:async()=>catalog(),apply:async(...args)=>{calls.push(args);return{...off,revision:6}}},{runtime:active});h.render();await flush();let tree=h.render();nodes(tree,n=>n.type==='button'&&Array.isArray(n.props.children)&&n.props.children.includes(i18n.t('equalizer.bypass')))[0].props.onClick();tree=h.render();assert.equal(calls.length,0);assert.equal(nodes(tree,n=>n.type==='dialog').length,1);by(tree,i18n.t('equalizer.confirmBypass')).props.onClick();await flush();assert.equal(calls.length,1);assert.equal(calls[0][0],false);assert.deepEqual(calls[0][2],p);h.unmount();
});
test('graph geometry accounts for letterboxing at narrow or tall aspect ratios',()=>{
 const p=math.graphPoint(28.8,23.8,{left:0,top:0,width:600,height:224});assert.ok(Math.abs(p.x-48)<1e-9);assert.ok(Math.abs(p.y-28)<1e-9);assert.equal(math.graphPoint(0,0,{left:0,top:0,width:0,height:0}),null);
 assert.equal(math.validDraft({...math.flatPreset(),bands:null}),false);assert.equal(math.validDraft({...math.flatPreset(),id:undefined}),false);
});
test('actual App shortcut caller cannot change volume or transport from EQ points/cards/dialog',()=>{
 const source=readFileSync(new URL('../src/App.tsx',import.meta.url),'utf8');const ast=ts.createSourceFile('App.tsx',source,ts.ScriptTarget.Latest,true,ts.ScriptKind.TSX);let handler;const visit=n=>{if(ts.isVariableDeclaration(n)&&n.name.getText(ast)==='handleKeyDown')handler=n.initializer.getText(ast);ts.forEachChild(n,visit)};visit(ast);assert.ok(handler);const code=ts.transpileModule(`const handler=${handler};`,{compilerOptions:{target:ts.ScriptTarget.ES2020}}).outputText;const invoke=new Function(`${code};return handler;`)();
 for(const key of ['ArrowUp','ArrowDown','ArrowLeft','ArrowRight',' ','m','Escape']){let checked=0;assert.doesNotThrow(()=>invoke({key,code:key,target:{closest:selector=>{assert.equal(selector,'[data-equalizer]');checked++;return{}}}}));assert.equal(checked,1);}
});

test('the header is the same on both tabs: back arrow first, tabs, then state, gain and the button of the mode',async()=>{
 const p=math.flatPreset();p.id='hp-t1';p.name='HD 650';const runtime={...off,revision:5,phase:'active',verified:true,in_path:true,applied:p,protection:{...math.protection(p),effective_preamp_db:-3.4}};let asked=0;
 for(const replacement of [undefined,'HEADPHONES']){
  const h=host({get:async()=>catalog()},{runtime,replacement,navigation:'TABS',notice:'NOTICE',onReturn(){},playing:(manual,sounding)=>`PLAYING ${manual} ${sounding}`,coordinated:{active:true,busy:false,switchMode:()=>{asked++}}});
  h.render();await flush();const tree=h.render();const header=nodes(tree,n=>n.type==='header')[0];const html=renderToStaticMarkup(header);
  assert.match(html,/^<header class="eq-header"><div class="eq-heading"><button[^>]*class="eq-return"[^>]*aria-label="Return to previous view"[^>]*><svg.*?<\/svg><\/button><h1.*TABS<\/div>/);
  assert.match(html,/data-eq-state=/);assert.match(html,/eq-current-gain">[^<]*<strong>[-−]3\.40? dB/);
  const all=renderToStaticMarkup(tree);assert.match(all,/PLAYING .* headphone/);
  for(const once of ['data-eq-state=','eq-current-gain','NOTICE','PLAYING '])assert.equal(all.split(once).length,2,once);
  nodes(header,n=>n.type==='button').at(-1).props.onClick();h.unmount();
 }
 assert.equal(asked,2);
});
test('reference route is labeled honestly; unsaved draft survives and global gain is only a graph view',async()=>{
 const p=math.flatPreset();p.name='Source';p.preamp_db=-4;const ref={...off,revision:8,phase:'ready',verified:true,in_path:true,applied:null,comparison:{token:'owned',side:'reference',source:p,effective_gain_db:-17.04,interrupted:false},protection:math.protection(p)};
 const calls=[];const h=host({get:async()=>catalog(),apply:async(...v)=>calls.push(v),compare:async(...v)=>calls.push(v)},{runtime:ref});h.render();await flush();let tree=h.render();const html=renderToStaticMarkup(tree);assert.match(html,/Reference A/);assert.match(html,/Comparison preset/);assert.doesNotMatch(html,/Routed preset: Source/);
 const graph=nodes(tree,n=>typeof n.type==='function'&&n.props.onAdd)[0];assert.equal(graph.props.showGain,false);graph.props.onToggleGain();tree=h.render();assert.equal(nodes(tree,n=>typeof n.type==='function'&&n.props.onAdd)[0].props.showGain,true);assert.deepEqual(calls,[]);h.unmount();
});


test('native PulseAudio explains and blocks both activation controls, but presets remain editable',async()=>{
 const calls=[];const data={...catalog(),pulse_audio:true};
 const h=host({get:async()=>data,apply:async()=>calls.push('apply')});
 h.render();await flush();touch(h.render());
 for(const lang of ['en','pt-BR']){
  await i18n.changeLanguage(lang);const tree=h.render();const html=renderToStaticMarkup(tree);
  assert.equal(i18n.t('equalizer.pulseAudioTitle'),lang==='en'?'Equalizer unavailable':'Equalizador indisponível');
  assert.equal(i18n.t('equalizer.pulseAudioNotice'),lang==='en'
   ?"Sonante's equalizer currently requires PipeWire. Your system is using native PulseAudio. Normal playback in Shared mode remains available, but EQ cannot be activated in this environment."
   :'O equalizador do Sonante atualmente requer PipeWire. Seu sistema está utilizando PulseAudio nativo. A reprodução normal no modo Compartilhado continua disponível, mas o EQ não pode ser ativado neste ambiente.');
  assert.ok(html.includes(i18n.t('equalizer.pulseAudioTitle')));
  assert.equal(nodes(tree,n=>n.props.id==='eq-pulseaudio-notice')[0].props.children[1].props.children,i18n.t('equalizer.pulseAudioNotice'));
  assert.ok(html.includes(i18n.t('equalizer.pulseAudioState')));
  assert.equal(nodes(tree,n=>n.props.id==='eq-pulseaudio-notice').length,1);
  const enable=nodes(tree,n=>n.type==='button'&&n.props.children?.includes?.(i18n.t('equalizer.enable')))[0];
  const apply=by(tree,i18n.t('equalizer.apply'));
  for(const button of [enable,apply]){
   assert.equal(button.props.disabled,true);assert.equal(button.props['aria-describedby'],'eq-pulseaudio-notice');
   button.props.onClick();await flush();
  }
  const library=nodes(tree,n=>n.type?.name==='EqLibrary')[0];assert.ok(library);assert.equal(library.props.disabled,false);
  assert.equal(nodes(tree,n=>n.props.role==='alert').length,0);assert.deepEqual(calls,[]);
 }
 h.unmount();await i18n.changeLanguage('en');
});

test('a server changed after loading is refused by backend and becomes an explicit UI block',async()=>{
 let data={...catalog(),pulse_audio:false};const calls=[];
 const h=host({get:async()=>data,apply:async()=>{calls.push('apply');throw 'EQ_PULSEAUDIO_UNSUPPORTED'}});
 h.render();await flush();touch(h.render());by(h.render(),i18n.t('equalizer.apply')).props.onClick();await flush();
 let tree=h.render();assert.equal(calls.length,1);assert.equal(by(tree,i18n.t('equalizer.apply')).props.disabled,true);
 assert.equal(nodes(tree,n=>n.props.id==='eq-pulseaudio-notice').length,1);
 assert.equal(nodes(tree,n=>n.props.role==='alert').length,0);
 // An explicit availability check removes the block after a compatible server is observed.
 data={...catalog(),pulse_audio:false};by(tree,i18n.t('equalizer.recheckAvailability')).props.onClick();await flush();tree=h.render();
 assert.equal(by(tree,i18n.t('equalizer.apply')).props.disabled,false);
 assert.equal(nodes(tree,n=>n.props.id==='eq-pulseaudio-notice').length,0);h.unmount();
});

test('availability recheck in the editor preserves draft changes and never activates EQ',async()=>{
 let reads=0,applyCalls=0;const service={async get(){reads++;return{...catalog(),pulse_audio:reads===1}},async apply(){applyCalls++}};
 const h=host(service);h.render();await flush();let tree=h.render();
 assert.ok(nodes(tree,n=>n.props.id==='eq-pulseaudio-notice').length);
 nodes(tree,n=>n.type==='button'&&Array.isArray(n.props.children)&&n.props.children.includes(i18n.t('equalizer.addBand')))[0].props.onClick();tree=h.render();
 assert.ok(h.states[1].bands.some(band=>band.enabled),'the editor has a local unsaved draft before rechecking');
 by(tree,i18n.t('equalizer.recheckAvailability')).props.onClick();await flush();tree=h.render();
 assert.equal(reads,2);assert.equal(nodes(tree,n=>n.props.id==='eq-pulseaudio-notice').length,0);
 assert.ok(h.states[1].bands.some(band=>band.enabled),'availability refresh must not replace the draft');
 assert.equal(by(tree,i18n.t('equalizer.apply')).props.disabled,false);assert.equal(applyCalls,0);
 h.unmount();
});

test('the Equalizer reports a socket gap as a transition and keeps terminal errors visible', async () => {
 const h = host({ get: async () => catalog() });
 h.render();
 await flush();

 const reload = i18n.t('equalizer.reload');
 const staleDsp = { ...off, revision: 1, phase: 'error', error: 'continuity_lost' };
 const changing = h.render({ transitioning: true, available: false, runtime: staleDsp });
 assert.equal(by(changing, reload), undefined);
 assert.equal(nodes(changing, n => n.props['data-eq-state'] === 'transitioning')[0]?.props.children,
  i18n.t('audioExperience.status.changing'));

 const active = { ...off, revision: 2, phase: 'active', in_path: true, verified: true };
 assert.equal(by(h.render({ transitioning: false, available: true, runtime: active }), reload), undefined);

 const unavailable = h.render({ transitioning: false, available: false });
 assert.ok(by(unavailable, reload), 'an unresolved observation remains visible after the operation');
 const failed = h.render({ transitioning: false, available: true, runtime: staleDsp });
 assert.equal(nodes(failed, n => n.props['data-eq-diagnostic'])[0]?.props.children,
  i18n.t('equalizer.diagnosticCode', { code: 'continuity_lost' }));
 h.unmount();
});

test('PulseAudio activation restriction preserves routed bypass and unrelated preset errors',async()=>{
 const calls=[];const p=math.flatPreset();
 const active={...off,revision:5,phase:'active',applied:p,verified:true,in_path:true};
 const h=host({get:async()=>({...catalog(),pulse_audio:true}),apply:async(...v)=>{calls.push(v);return{...off,revision:6}},edit:async()=>{throw Error('fixture store refusal')}},{runtime:active});
 h.render();await flush();let tree=h.render();
 const bypass=nodes(tree,n=>n.type==='button'&&n.props.children?.includes?.(i18n.t('equalizer.bypass')))[0];
 assert.equal(bypass.props.disabled,false);bypass.props.onClick();tree=h.render();
 by(tree,i18n.t('equalizer.confirmBypass')).props.onClick();await flush();assert.equal(calls.length,1);assert.equal(calls[0][0],false);
 tree=h.render();const library=nodes(tree,n=>n.type?.name==='EqLibrary')[0];
 await library.props.onEdit({action:'select',reference:{kind:'built_in',id:'flat'}});await flush();
 assert.equal(nodes(h.render(),n=>n.props.role==='alert').length,1);h.unmount();
});

test('Equalizer presents preset management in the single editor page and keeps drafts without applying DSP',async()=>{
 const applied=[],edits=[];const data=catalog();const userPreset={...math.flatPreset(),id:'user-1',name:'Existing'};const userReference={kind:'user',id:userPreset.id};data.config.active_preset=userReference;data.config.user_presets=[userPreset];const service={get:async()=>data,edit:async(_revision,action)=>{edits.push(action);return data},apply:async(...args)=>{applied.push(args);return{runtime:off}}};let returned=0;
 const h=host(service,{onReturn:()=>returned++});h.render();await flush();let tree=h.render();
 assert.equal(nodes(tree,n=>n.props?.role==='tab').length,0);
 const returnButton=nodes(tree,n=>n.type==='button'&&n.props.className?.includes('eq-return'))[0];assert.ok(returnButton);returnButton.props.onClick();assert.equal(returned,1);
 const editor=nodes(tree,n=>n.props?.['data-eq-area']==='editor')[0];assert.ok(editor);assert.equal(editor.props.hidden,undefined);
 const preamp=nodes(tree,n=>n.type==='input'&&n.props?.type==='range'&&n.props?.['aria-label']===i18n.t('equalizer.preamp'))[0];
 assert.ok(preamp);preamp.props.onChange({target:{value:'-4.5'}});tree=h.render();
 const library=nodes(tree,n=>n.type?.name==='EqLibrary')[0];assert.ok(library);
 assert.equal(library.props.draft.preamp_db,-4.5);
 assert.equal(library.props.draft, h.states[1]);
 const equalizerSource=readFileSync(new URL('../src/components/EqualizerView.tsx',import.meta.url),'utf8');
 assert.doesNotMatch(equalizerSource,/eq-library-tab|OpraCatalogBrowser|AutoEqView/);
 const order=[
  nodes(tree,n=>n.type==='header'&&n.props.className==='eq-header')[0],
  nodes(tree,n=>n.props?.className==='eq-route-actions')[0],
  nodes(tree,n=>n.props?.className==='eq-route-summary')[0],
  nodes(tree,n=>n.props?.className==='eq-toolbar')[0],
  nodes(tree,n=>n.type?.name==='EqComparison')[0],
  nodes(tree,n=>n.type?.name==='EqGraph')[0],
  nodes(tree,n=>n.type==='button'&&Array.isArray(n.props.children)&&n.props.children.includes(i18n.t('equalizer.addBand')))[0],
  nodes(tree,n=>n.props?.className?.includes('eq-preamp-section'))[0],
  nodes(tree,n=>n.type==='input'&&n.props?.['aria-label']===i18n.t('equalizer.name'))[0],
  nodes(tree,n=>n.type?.name==='EqLibrary')[0],
 ];
 assert.ok(order.every(Boolean),'all requested equalizer sections are rendered');
 const positions=order.map(node=>nodes(tree,n=>true).indexOf(node));assert.deepEqual(positions,[...positions].sort((a,b)=>a-b),'equalizer sections follow the requested top-to-bottom order');
 const librarySource=readFileSync(new URL('../src/components/EqLibrary.tsx',import.meta.url),'utf8');
 assert.match(librarySource,/equalizerService\.pickImport/);
 assert.match(librarySource,/equalizerService\.exportPreset/);
 assert.doesNotMatch(librarySource,/equalizer\.preset|equalizer\.saveAs/);
 assert.doesNotMatch(librarySource,/AutoEq|OPRA|pickAutoEq|import_autoeq/);
 const nameField=nodes(tree,n=>n.type==='input'&&n.props?.['aria-label']===i18n.t('equalizer.name'))[0];nameField.props.onChange({target:{value:'Copy'}});tree=h.render();
 by(tree,i18n.t('equalizer.saveAs')).props.onClick();await flush();
 tree=h.render();by(tree,i18n.t('equalizer.save')).props.onClick();await flush();
 tree=h.render();nodes(tree,n=>n.type==='input'&&n.props?.['aria-label']===i18n.t('equalizer.name'))[0].props.onChange({target:{value:'Renamed'}});tree=h.render();by(tree,i18n.t('equalizer.rename')).props.onClick();await flush();
 tree=h.render();nodes(tree,n=>n.type==='button'&&n.props?.['aria-label']===i18n.t('equalizer.delete'))[0].props.onClick();await flush();
 assert.deepEqual(edits.map(action=>action.action),['create','update','rename','delete']);
 assert.equal(applied.length,0);
 const restored=nodes(tree,n=>n.type==='input'&&n.props?.type==='range'&&n.props?.['aria-label']===i18n.t('equalizer.preamp'))[0];
 assert.equal(restored.props.value,0);assert.equal(applied.length,0);
 h.unmount();
});

test("coordinated editor applies a selected preset only after EQ is confirmed", async () => {
 const data=catalog(), preset={...math.flatPreset(),id:'saved',name:'Saved',preamp_db:-3};
 data.config.user_presets=[preset];
 const events=[];
 const h=host({get:async()=>data,
  edit:async(_revision,edit)=>{events.push(edit.action);data.config.active_preset=edit.reference;return data},
  apply:async(enabled,draft)=>{events.push([enabled,draft.id]);return {runtime:{...off,revision:2,verified:true,in_path:true,phase:'active',applied:draft}}}
 });
 const props=(active,busy=false)=>({shared:active,coordinated:{active,busy,switchMode:()=>events.push('switch')}});
 h.render(props(false));await flush();
 let tree=h.render(props(false));
 const presets=tree=>nodes(tree,n=>n.type==='select'&&n.props['aria-label']===i18n.t('equalizer.preset'))[0];
 const choose=(tree,reference)=>presets(tree).props.onChange({target:{value:JSON.stringify(reference)}});
 // In Direct a choice is only opened for editing.
 choose(tree,{kind:'user',id:preset.id});await flush();
 assert.deepEqual(events,['select']);
 tree=h.render(props(true,true));
 assert.equal(presets(tree).props.disabled,true);
 // In Shared EQ choosing is applying, once, and nothing is left pending.
 tree=h.render(props(true));
 choose(tree,{kind:'user',id:preset.id});await flush();
 assert.deepEqual(events,['select','select',[true,preset.id]]);
 tree=h.render(props(true));
 assert.equal(by(tree,i18n.t('equalizer.apply')),undefined);
 assert.equal(JSON.parse(presets(tree).props.value).id,preset.id);
 tree=h.render(props(false));
 assert.equal(h.states[0].config.active_preset.id,preset.id);
 h.unmount();
});

test('coordinate mode IPC sends the selected mode and optional explicit DSD authorization', async () => {
 const calls=[];
 const {equalizerService: service}=compile('services/equalizer.ts',{
  '@tauri-apps/api/core':{invoke:async (...args)=>calls.push(args)},
 });
 await service.coordinateMode('direct');
 await service.coordinateMode('equalizer',true);
 assert.deepEqual(calls,[
  ['coordinate_audio_mode',{mode:'direct',dsdToPcmAuthorized:null}],
  ['coordinate_audio_mode',{mode:'equalizer',dsdToPcmAuthorized:true}],
 ]);
});

const manual=(options={})=>{
 const jazz={...math.flatPreset(),id:'jazz',name:'Jazz',preamp_db:-3},mine={...math.flatPreset(),id:'u1',name:'Mine',preamp_db:-2},phone={...math.flatPreset(),id:'hp-t1',name:'HD 650'};
 phone.bands[0]={...phone.bands[0],enabled:true,gain_db:5};
 const data=catalog(),calls=[];data.built_ins=[math.flatPreset(),jazz];data.config.user_presets=[mine];data.config.active_preset=options.active??{kind:'built_in',id:'flat'};
 const sound=p=>({...off,revision:5,phase:'active',verified:true,in_path:true,applied:p,protection:math.protection(p)});let serial=5;
 const find=ref=>[...data.built_ins,...data.config.user_presets].find(p=>p.id===ref.id);
 const service={get:async()=>structuredClone(data),
  edit:async(_r,a)=>{calls.push(a.action==='select'?`select ${a.reference.id}`:`${a.action} ${a.id??a.name}`);
   if(options.refuse)throw 'EQ_PRESET_INVALID';
   if(a.action==='select')data.config.active_preset=a.reference;
   if(a.action==='create'){data.config.user_presets.push({...a.preset,id:'u'+(data.config.user_presets.length+1),name:a.name});data.config.active_preset={kind:'user',id:data.config.user_presets.at(-1).id}}
   if(a.action==='update')Object.assign(find({id:a.id}),a.preset);
   return structuredClone(data)},
  apply:async(on,p)=>{calls.push(`apply ${p.id} ${p.preamp_db}`);data.runtime={...sound(p),revision:++serial};return{runtime:data.runtime}}};
 const leaveDraft={current:null};
 const h=host(service,{leaveDraft,onFineTune:()=>calls.push('fine'),coordinated:{active:options.routed!==false,busy:false,switchMode(){}},runtime:options.routed===false?off:sound(options.playing==='phone'?phone:math.flatPreset())});
 if(options.routed!==false)data.runtime=sound(options.playing==='phone'?phone:math.flatPreset());
 const select=()=>nodes(h.render(),n=>n.type==='select'&&n.props['aria-label']===i18n.t('equalizer.preset'))[0];
 return{h,data,calls,leaveDraft,select,choose:async id=>{select().props.onChange({target:{value:JSON.stringify({kind:id.startsWith('u')?'user':'built_in',id})}});await flush()},open:async()=>{h.render();await flush();return h.render()},html:()=>renderToStaticMarkup(h.render()),press:async key=>{const all=nodes(nodes(h.render(),n=>n.type==='dialog')[0],n=>n.type==='button');all.find(b=>b.props.children===i18n.t(key)).props.onClick();await flush()},asking:()=>nodes(h.render(),n=>n.type==='dialog').length===1};
};
test('with a headphone in use nothing is pending: the preset asks for a choice and its curve is read-only',async()=>{
 const m=manual({playing:'phone'});await m.open();const html=m.html();
 assert.equal(m.select().props.value,'');assert.match(html,/<option value="" disabled="" selected="">Choose a preset/);
 for(const absent of ['equalizer.draftPending','equalizer.apply','equalizer.discard','equalizer.preampValue','equalizer.saveAs'])assert.ok(!html.includes(i18n.t(absent)),absent);
 assert.match(html,/Headphone adjustment in use: HD 650/);assert.doesNotMatch(html,/data-eq-point=/);
 nodes(m.h.render(),n=>n.type==='button'&&n.props.children===i18n.t('headphones.fineTune'))[0].props.onClick();assert.deepEqual(m.calls,['fine']);
 // Any preset can be chosen, Flat included, and it plays at once.
 m.calls.length=0;await m.choose('flat');assert.deepEqual(m.calls,['select flat','apply flat 0']);
 const after=m.html();assert.equal(JSON.parse(m.select().props.value).id,'flat');assert.ok(after.includes(i18n.t('equalizer.draftClean')));assert.ok(!after.includes(i18n.t('equalizer.apply')));
 m.h.unmount();
});
test('editing stays a draft and Apply changes only exists while there is one',async()=>{
 const m=manual();await m.open();assert.equal(by(m.h.render(),i18n.t('equalizer.apply')),undefined);
 touch(m.h.render());assert.deepEqual(m.calls,[]);by(m.h.render(),i18n.t('equalizer.apply')).props.onClick();await flush();
 assert.deepEqual(m.calls,['apply flat -0.5']);assert.equal(by(m.h.render(),i18n.t('equalizer.apply')),undefined);
 // Going back to where it started is not an edit either.
 touch(m.h.render());assert.equal(by(m.h.render(),i18n.t('equalizer.apply')),undefined);m.h.unmount();
 // Opened again, the applied edit is what this preset sounds like: not pending.
 const again=manual();again.data.runtime.applied.preamp_db=-1;await again.open();assert.equal(by(again.h.render(),i18n.t('equalizer.apply')),undefined);assert.equal(again.h.states[1].preamp_db,-1);again.h.unmount();
});
test('changing the preset with edits asks: cancel keeps them, discard drops them, apply saves them first',async()=>{
 let m=manual();await m.open();touch(m.h.render());await m.choose('jazz');
 assert.ok(m.asking());assert.deepEqual(m.calls,[]);await m.press('equalizer.cancel');
 assert.equal(m.asking(),false);assert.deepEqual(m.calls,[]);assert.equal(m.h.states[1].preamp_db,-0.5);
 await m.choose('jazz');await m.press('equalizer.discard');assert.deepEqual(m.calls,['select jazz','apply jazz -3']);m.h.unmount();
 // A preset of Sonante is never changed: the edit goes to a new one.
 m=manual();await m.open();touch(m.h.render());await m.choose('jazz');await m.press('equalizer.saveAndContinue');
 assert.deepEqual(m.calls,['create Flat 2','select jazz','apply jazz -3']);assert.equal(m.data.config.user_presets.at(-1).preamp_db,-0.5);m.h.unmount();
 m=manual({active:{kind:'user',id:'u1'},routed:false});await m.open();touch(m.h.render());await m.choose('jazz');await m.press('equalizer.saveAndContinue');
 assert.deepEqual(m.calls,['update u1','select jazz']);assert.equal(m.data.config.user_presets[0].preamp_db,-0.5);m.h.unmount();
 // When it cannot be saved nothing changes and the edit is still there.
 m=manual({refuse:true});await m.open();touch(m.h.render());await m.choose('jazz');await m.press('equalizer.saveAndContinue');
 assert.deepEqual(m.calls,['create Flat 2']);assert.equal(m.h.states[1].preamp_db,-0.5);assert.equal(m.asking(),false);m.h.unmount();
});
test('choosing a headphone with edits asks the same question',async()=>{
 const m=manual();await m.open();assert.equal(await m.leaveDraft.current(),true);touch(m.h.render());m.h.render();
 const answer=m.leaveDraft.current();await flush();assert.ok(m.asking());await m.press('equalizer.cancel');assert.equal(await answer,false);
 const other=m.leaveDraft.current();await flush();await m.press('equalizer.discard');assert.equal(await other,true);assert.equal(m.h.states[1].preamp_db,0);m.h.unmount();
});
test('saving the preset that plays is heard, and with a headphone in use saving never replaces it',async()=>{
 const m=manual({active:{kind:'user',id:'u1'}});await m.open();touch(m.h.render());by(m.h.render(),i18n.t('equalizer.save')).props.onClick();await flush();
 assert.deepEqual(m.calls,['update u1','apply u1 -0.5']);m.h.unmount();
 const p=manual({playing:'phone'});const tree=await p.open();await nodes(tree,n=>n.type?.name==='EqLibrary')[0].props.onEdit({action:'import',name:'File',document:'{}'});
 assert.deepEqual(p.calls,['import File']);p.h.unmount();
});
test('leaving the Equalizer with unsaved edits asks first, once, and only then',async()=>{
 const m=manual();await m.open();m.h.render();let gone=0;unsaved.leaveEqualizer(()=>gone++);assert.equal(gone,1,'nothing edited, nothing asked');
 touch(m.h.render());m.h.render();unsaved.leaveEqualizer(()=>gone++);unsaved.leaveEqualizer(()=>gone++);assert.equal(gone,1);assert.ok(m.asking());
 await m.press('equalizer.cancel');assert.equal(gone,1);assert.equal(m.h.states[1].preamp_db,-0.5);
 unsaved.leaveEqualizer(()=>gone++);await m.press('equalizer.discard');assert.equal(gone,2);assert.notEqual(m.h.states[1].preamp_db,-0.5);
 touch(m.h.render());m.h.render();unsaved.leaveEqualizer(()=>gone++);await m.press('equalizer.saveAndContinue');assert.equal(gone,3);assert.ok(m.calls.includes('create Flat 2'));
 m.h.unmount();assert.equal(unsaved.unsavedEqualizer.ask,null);
});
