import * as numbers from '../src/components/eqNumbers.ts';
import * as presetLabels from '../src/utils/equalizerBuiltinLabel.ts';
import test from 'node:test';import assert from 'node:assert/strict';import {readFileSync} from 'node:fs';import ts from 'typescript';import React from 'react';import * as jsx from 'react/jsx-runtime';import * as icons from 'lucide-react';import i18next from 'i18next';import {flatPreset,validDraft} from '../src/utils/equalizer.ts';
const i18n=i18next.createInstance();await i18n.init({lng:'en',resources:Object.fromEntries(['en','pt-BR'].map(l=>[l,{translation:JSON.parse(readFileSync(new URL(`../src/locales/${l}.json`,import.meta.url)))}]))});
function compile(file,deps){const s=ts.transpileModule(readFileSync(new URL('../src/'+file,import.meta.url),'utf8'),{compilerOptions:{jsx:ts.JsxEmit.ReactJSX,module:ts.ModuleKind.CommonJS,target:ts.ScriptTarget.ES2020}}).outputText;const ex={};new Function('require','exports',s)(n=>{if(n==='./eqNumbers')return numbers;if(n==='./EqHelp')return {EqHelp:({title})=>React.createElement('button',{'aria-label':title},'?')};if(n==='../../utils/equalizerBuiltinLabel'||n==='../utils/equalizerBuiltinLabel')return presetLabels;if(n==='./EqGraph')return {EqGraph:function EqGraph(){return null}};if(n==='./OpraCatalogBrowser')return {OpraCatalogBrowser:()=>null};if(n==='../utils/equalizer')return {protection:()=>null,validDraft};if(n==='./EqNumberInput')return compile('components/EqNumberInput.tsx',{'react':React,'react/jsx-runtime':jsx,'./eqNumbers':numbers});assert.ok(n in deps,n);return deps[n]},ex);return ex;}
const nodes=(t,p)=>Array.isArray(t)?t.flatMap(n=>nodes(n,p)):!t||typeof t!=='object'?[]:[...(p(t)?[t]:[]),...nodes(t.props?.children,p)];
function host(service,onEdit=async()=>true){let states=[],refs=[],si=0,ri=0,effects=[],mounted=false;const hooks={...React,useState:v=>{const i=si++;if(!(i in states))states[i]=typeof v==='function'?v():v;return[states[i],v=>states[i]=typeof v==='function'?v(states[i]):v]},useRef:v=>refs[ri++]??={current:v},useEffect:f=>effects.push(f)};
 const {EqLibrary}=compile('components/EqLibrary.tsx',{'react':hooks,'react/jsx-runtime':jsx,'lucide-react':icons,'react-i18next':{useTranslation:()=>({t:i18n.t.bind(i18n)})},'../services/equalizer':{equalizerService:service}});
 let props={catalog:{config:{active_preset:{kind:'built_in',id:'flat'},user_presets:[],equipment_profiles:[]}},draft:flatPreset(),disabled:false,exportAllowed:true,onEdit};const clean=[];return{render(extra={}){props={...props,...extra};si=ri=0;effects=[];const tree=EqLibrary(props);if(!mounted){mounted=true;for(const f of effects){const c=f();if(c)clean.push(c)}}return tree},states,unmount(){clean.forEach(f=>f())}};}
const flush=async()=>{for(let i=0;i<20;i++)await Promise.resolve()};const button=(tree,key)=>nodes(tree,n=>n.type==='button'&&(n.props.children===i18n.t('equalizer.library.'+key)||Array.isArray(n.props.children)&&n.props.children.includes(i18n.t('equalizer.library.'+key))))[0];
const actionButton=(tree,key)=>nodes(tree,n=>n.type==='button'&&(n.props.children===i18n.t('equalizer.'+key)||Array.isArray(n.props.children)&&n.props.children.includes(i18n.t('equalizer.'+key))))[0];
test('actual library previews import and saves a copy exactly once; cancellation and stale results do not save or apply',async()=>{
 const edits=[],document='validated data',preset=flatPreset();const h=host({pickImport:async()=>({document,preset})},async e=>{edits.push(e);return true});button(h.render(),'import').props.onClick();await flush();let tree=h.render();assert.equal(nodes(tree,n=>n.type==='dialog').length,1);assert.deepEqual(edits,[]);nodes(tree,n=>n.type==='input'&&n.props['aria-label']===i18n.t('equalizer.library.importName'))[0].props.onChange({target:{value:'Copy'}});tree=h.render();button(tree,'confirmImport').props.onClick();button(tree,'confirmImport').props.onClick();await flush();assert.deepEqual(edits,[{action:'import',document,name:'Copy'}]);assert.equal(nodes(h.render(),n=>n.type==='dialog').length,0);h.unmount();
 const cancel=host({pickImport:async()=>null});button(cancel.render(),'import').props.onClick();await flush();assert.equal(nodes(cancel.render(),n=>n.type==='dialog').length,0);cancel.unmount();let resolve;const late=host({pickImport:()=>new Promise(r=>resolve=r)});button(late.render(),'import').props.onClick();late.unmount();resolve({document,preset});await flush();assert.equal(late.states[2],null);
});
test('stable preset library keeps generic import/export and exposes no ParametricEQ importer',async()=>{
 const imported=[];let autoEqPickerCalls=0;
 const h=host({pickImport:async()=>({document:'valid preset',preset:flatPreset()}),pickAutoEqImport:async()=>{autoEqPickerCalls++;throw new Error('legacy importer must stay inaccessible')},exportPreset:async()=>true},async edit=>{imported.push(edit);return true});
 let tree=h.render();assert.ok(button(tree,'import'));assert.ok(button(tree,'export'));
 assert.equal(button(tree,'importAutoEq'),undefined);
 assert.equal(nodes(tree,n=>n.type==='button'&&/AutoEq|OPRA|ParametricEQ/i.test(String(n.props.children))).length,0);
 button(tree,'import').props.onClick();await flush();tree=h.render();assert.equal(nodes(tree,n=>n.type==='dialog').length,1);
 assert.equal(autoEqPickerCalls,0);h.unmount();
});
test('actual export uses current draft; existing export files produce an explicit preserved-file message',async()=>{
 const calls=[];const h=host({exportPreset:async p=>{calls.push(p);throw 'EQ_EXPORT_EXISTS'}});const draft={...flatPreset(),preamp_db:-7};button(h.render({draft}),'export').props.onClick();await flush();assert.equal(calls[0],draft);assert.equal(nodes(h.render(),n=>n.props?.role==='status')[0].props.children,i18n.t('equalizer.library.exportExists'));assert.equal(button(h.render({exportAllowed:false}),'export').props.disabled,true);h.unmount();
});
test('equipment load sends preferred select only; linking uses saved selection and removal preserves preset',async()=>{
 const edits=[],reference={kind:'built_in',id:'flat'},profile={id:'desk',name:'DAC + headphones',category:'headphones',manufacturer:null,opra_vendor_id:null,opra_product_id:null,presets:[reference],preferred_preset:reference};const catalog={config:{active_preset:reference,user_presets:[],equipment_profiles:[profile]}};const h=host({},async e=>{edits.push(e);return true});let tree=h.render({catalog});nodes(tree,n=>n.type==='select'&&n.props['aria-label']===i18n.t('equalizer.library.equipment'))[0].props.onChange({target:{value:'desk'}});tree=h.render();button(tree,'load').props.onClick();await flush();assert.deepEqual(edits[0],{action:'select',reference:profile.preferred_preset});button(h.render(),'link').props.onClick();await flush();assert.deepEqual(edits[1],{action:'link_equipment',id:'desk',name:profile.name,reference});button(h.render(),'unlink').props.onClick();await flush();assert.deepEqual(edits[2],{action:'unlink_equipment',id:'desk'});h.unmount();
});
test('preset selection and CRUD are kept out of the bottom library tools section',async()=>{
 const h=host({pickImport:async()=>null,exportPreset:async()=>true});
 const tree=h.render();
 assert.ok(button(tree,'import'));assert.ok(button(tree,'export'));
 assert.equal(nodes(tree,n=>n.type==='select'&&n.props['aria-label']===i18n.t('equalizer.preset')).length,0);
 assert.equal(actionButton(tree,'saveAs'),undefined);
 assert.equal(actionButton(tree,'save'),undefined);
 assert.equal(actionButton(tree,'rename'),undefined);
 h.unmount();
});
test('generic preset file IPC has no caller filesystem path and its messages resolve in both languages',async()=>{
 const calls=[];const s=compile('services/equalizer.ts',{'@tauri-apps/api/core':{invoke:async(...v)=>calls.push(v)}}).equalizerService;await s.pickImport();await s.exportPreset(flatPreset());assert.deepEqual(calls[0],['pick_equalizer_preset']);assert.deepEqual(Object.keys(calls[1][1]),['preset']);for(const lang of ['en','pt-BR']){await i18n.changeLanguage(lang);for(const key of ['title','previewHelp','equipmentHelp','fileError','exportExists','associatedPresets','noPresetAssigned','removeAssociation'])assert.notEqual(i18n.t('equalizer.library.'+key),'equalizer.library.'+key)}await i18n.changeLanguage('en');
});
