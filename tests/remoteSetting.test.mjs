import test from 'node:test';import assert from 'node:assert/strict';import {readFileSync} from 'node:fs';import React from 'react';import * as jsx from 'react/jsx-runtime';import * as icons from 'lucide-react';import ts from 'typescript';import {hasOnlyLoopbackRemoteAddress} from '../src/utils/remoteAvailability.ts';
const nodes=(tree,p)=>Array.isArray(tree)?tree.flatMap(n=>nodes(n,p)):!tree||typeof tree!=='object'?[]:[...(p(tree)?[tree]:[]),...nodes(tree.props?.children,p)];
const text=tree=>Array.isArray(tree)?tree.map(text).join(''):typeof tree==='string'?tree:text(tree?.props?.children??[]);
const flush=async()=>{for(let i=0;i<60;i++)await Promise.resolve()};
const off=()=>({enabled:false,requested_enabled:false,port:8787,urls:['http://192.168.1.20:8787'],public_address_detected:false,code:null,expires_in:0,devices:[]});
function fixture(options={}){let current,serial=0;const calls=[],timers=new Map(),slots=[],effects=[];let cursor=0,closed=false,status=options.status??off();const t=(key,args={})=>key+(args.count===undefined?'':`:${args.count}`);
 const same=(a,b)=>a?.length===b?.length&&a.every((v,i)=>Object.is(v,b[i]));const hooks={...React,useState(initial){const i=cursor++;slots[i]??={value:typeof initial==='function'?initial():initial};return[slots[i].value,value=>{assert.equal(closed,false);slots[i].value=typeof value==='function'?value(slots[i].value):value}]},useRef(value){return slots[cursor++]??={current:value}},useId(){return slots[cursor++]??='remote-fixture'},useEffect(fn,deps){const i=cursor++,old=slots[i];if(!same(old?.deps,deps))effects.push(()=>{old?.cleanup?.();slots[i]={deps,cleanup:fn()}})}};
 const deps={react:hooks,'react/jsx-runtime':jsx,'lucide-react':icons,'react-i18next':{useTranslation:()=>({t})},'./ExperimentalFeatures':{BetaBadge:()=>null},'./RemotePowerPreference':{RemotePowerPreference:()=>null},'../utils/remoteAvailability':{hasOnlyLoopbackRemoteAddress},'@tauri-apps/api/core':{invoke:async(command,args)=>{calls.push([command,args]);if(options.invoke)return options.invoke(command,args);if(command==='remote_control_qr')return'<svg/>';if(command==='set_remote_control')status={...status,enabled:args.enabled,requested_enabled:args.enabled,port:args.port};if(command==='pair_remote_control')status={...status,code:'123456',expires_in:120};if(command==='revoke_remote_control')status={...status,code:null,devices:[]};return structuredClone(status)}}};
 const exported={};new Function('require','exports','setInterval','clearInterval','btoa',ts.transpileModule(readFileSync(new URL('../src/components/RemoteControlSetting.tsx',import.meta.url),'utf8'),{fileName:'RemoteControlSetting.tsx',compilerOptions:{jsx:ts.JsxEmit.ReactJSX,module:ts.ModuleKind.CommonJS,target:ts.ScriptTarget.ES2022}}).outputText)(id=>{assert.ok(id in deps,id);return deps[id]},exported,fn=>{const id=++serial;timers.set(id,fn);return id},id=>timers.delete(id),value=>Buffer.from(value).toString('base64'));
 const host={tree:null,paint(){for(let i=0;i<3;i++){cursor=0;host.tree=exported.RemoteControlSetting();effects.splice(0).forEach(fn=>fn())}return host.tree},async settle(){await flush();host.paint();await flush();return host.paint()},button(key){const button=nodes(host.tree,n=>n.type==='button'&&text(n)===key)[0];assert.ok(button,key);return button},close(){slots.forEach(s=>s?.cleanup?.());closed=true}};host.paint();return{host,calls,timers};}
test('remote preference never enables a server from opening Settings; Apply is explicit and independent of audio config',async()=>{const f=fixture();await f.host.settle();assert.deepEqual(f.calls.map(c=>c[0]),['get_remote_control']);const toggle=nodes(f.host.tree,n=>n.type==='input'&&n.props.type==='checkbox')[0];toggle.props.onChange({target:{checked:true}});f.host.paint();assert.equal(f.calls.length,1);f.host.button('remote.apply').props.onClick();await f.host.settle();assert.deepEqual(f.calls.find(c=>c[0]==='set_remote_control')[1],{enabled:true,port:8787});assert.ok(f.host.button('remote.pair'));assert.ok(!f.calls.some(c=>c[0]==='save_config'||c[0]==='play_tracks'));f.host.close();assert.equal(f.timers.size,0)});
test('invalid ports cannot be applied',async()=>{const f=fixture();await f.host.settle();nodes(f.host.tree,n=>n.type==='input'&&n.props.type==='number')[0].props.onChange({target:{value:'80'}});f.host.paint();assert.equal(f.host.button('remote.apply').props.disabled,true);assert.equal(f.calls.some(c=>c[0]==='set_remote_control'),false);f.host.close()});
test('pairing creates the QR locally only on demand, and revoking clears the displayed code and access list',async()=>{const f=fixture({status:{...off(),enabled:true,requested_enabled:true,devices:[{id:'fixture-device-12345678',name:'Fixture phone',expires_at:1800000000,last_used_at:1797408000,expired:false}]}});await f.host.settle();assert.equal(f.calls.some(c=>c[0]==='remote_control_qr'),false);f.host.button('remote.pair').props.onClick();await f.host.settle();assert.ok(text(f.host.tree).includes('123456'));assert.ok(nodes(f.host.tree,n=>n.type==='img'&&n.props.src.startsWith('data:image/svg+xml;base64,')).length);assert.deepEqual(f.calls.find(c=>c[0]==='remote_control_qr')[1],{url:'http://192.168.1.20:8787'});f.host.button('remote.revoke').props.onClick();await f.host.settle();assert.ok(!text(f.host.tree).includes('123456'));assert.ok(!text(f.host.tree).includes('Fixture phone'));f.host.close()});
test('port bind failures remain actionable and raw native errors cannot enter the UI',async()=>{const f=fixture({invoke:async command=>{if(command==='set_remote_control')throw'REMOTE_PORT_UNAVAILABLE';return off()}});await f.host.settle();nodes(f.host.tree,n=>n.type==='input'&&n.props.type==='checkbox')[0].props.onChange({target:{checked:true}});f.host.paint();f.host.button('remote.apply').props.onClick();await f.host.settle();assert.ok(text(f.host.tree).includes('remote.errors.port'));assert.ok(!text(f.host.tree).includes('REMOTE_PORT_UNAVAILABLE'));f.host.close()});
test('unmount discards late reads and clears the optional settings timer',async()=>{let resolve;const wait=new Promise(yes=>resolve=yes);const f=fixture({invoke:()=>wait});f.host.close();resolve(off());await flush();assert.equal(f.timers.size,0)});

test('a failed initial status read can be retried without leaving a stale error',async()=>{let attempts=0;const f=fixture({invoke:async()=>{if(++attempts===1)throw Error('private');return off()}});await f.host.settle();assert.ok(text(f.host.tree).includes('remote.errors.unavailable'));f.host.button('remote.retry').props.onClick();await f.host.settle();assert.ok(!text(f.host.tree).includes('remote.errors.unavailable'));assert.ok(f.host.button('remote.apply'));f.host.close()});
test("network controls require an admitted writable interface and exclude null-output tests", () => {
 const source=readFileSync(new URL('../src/components/SettingsModal.tsx',import.meta.url),'utf8');
 assert.match(source,/!readOnly && !nullOutputTestMode && <><UpnpSetting \/><RemoteControlSetting \/><\/>/);
 assert.doesNotMatch(source,/saveBetaFirst|fullModeEnabled/);
});

test('loopback-only status distinguishes a running server from network availability and preserves controls',async()=>{const f=fixture({status:{...off(),enabled:true,requested_enabled:true,urls:['http://127.0.0.1:8787']}});await f.host.settle();const rendered=text(f.host.tree);assert.ok(rendered.includes('remote.serverRunning'));assert.ok(rendered.includes('remote.localOnly'));assert.ok(!rendered.includes('remote.available'));assert.ok(f.host.button('remote.pair'));assert.ok(f.host.button('remote.revoke'));assert.ok(nodes(f.host.tree,n=>n.type==='select'&&n.props['aria-label']==='remote.address').length);f.host.close()});

test('network address is available and disabled status has no loopback warning',async()=>{const f=fixture({status:{...off(),enabled:true,requested_enabled:true,urls:['http://192.168.1.20:8787']}});await f.host.settle();assert.ok(text(f.host.tree).includes('remote.serverRunning'));assert.ok(text(f.host.tree).includes('remote.available'));assert.ok(!text(f.host.tree).includes('remote.localOnly'));f.host.close();const disabled=fixture();await disabled.host.settle();assert.ok(text(disabled.host.tree).includes('remote.inactive'));assert.ok(!text(disabled.host.tree).includes('remote.localOnly'));disabled.host.close()});

test('the main Remote description is neutral and HTTP details remain available', async () => {
  const f = fixture({status: {...off(), public_address_detected: true}});
  await f.host.settle();
  const advice = nodes(f.host.tree, node => node.type === 'p' && text(node) === 'remote.trustedNetwork')[0];
  assert.match(advice.props.className, /fg-muted/);
  const details = nodes(f.host.tree, node => node.type === 'details')[0];
  assert.ok(text(details).includes('remote.httpWarning'));
  assert.ok(text(f.host.tree).includes('remote.publicNetworkWarning'));
  f.host.close();
});

test('an ineligible address keeps its diagnostic and restores the confirmed preference', async () => {
  const f = fixture({invoke: async command => {
    if (command === 'set_remote_control') throw 'REMOTE_NETWORK_ADDRESS';
    return off();
  }});
  await f.host.settle();
  const toggle = () => nodes(f.host.tree, node => node.type === 'input' && node.props.type === 'checkbox')[0];
  toggle().props.onChange({target: {checked: true}});
  f.host.paint();
  f.host.button('remote.apply').props.onClick();
  await f.host.settle();
  assert.equal(toggle().props.checked, false);
  assert.ok(text(f.host.tree).includes('remote.errors.address'));
  assert.ok(!text(f.host.tree).includes('remote.errors.port'));
  f.host.close();
});

test('loopback detection covers localhost, IPv4 and IPv6, and excludes empty lists',()=>{assert.equal(hasOnlyLoopbackRemoteAddress(['http://127.0.0.1:8787']),true);assert.equal(hasOnlyLoopbackRemoteAddress(['http://localhost:8787']),true);assert.equal(hasOnlyLoopbackRemoteAddress(['http://[::1]:8787']),true);assert.equal(hasOnlyLoopbackRemoteAddress(['http://192.168.1.20:8787']),false);assert.equal(hasOnlyLoopbackRemoteAddress([]),false)});

test('UPnP and Sonante Remote translations match and use distinct approved labels',()=>{const en=JSON.parse(readFileSync(new URL('../src/locales/en.json',import.meta.url),'utf8'));const pt=JSON.parse(readFileSync(new URL('../src/locales/pt-BR.json',import.meta.url),'utf8'));for(const section of ['upnp','remote'])assert.deepEqual(Object.keys(en[section]).sort(),Object.keys(pt[section]).sort());assert.equal(pt.upnp.title,'RECEPTOR UPnP/DLNA');assert.equal(pt.remote.title,'SONANTE REMOTE');assert.equal(pt.remote.enable,'Habilitar Sonante Remote');assert.ok(pt.remote.localOnly.includes('apenas neste computador'));assert.equal('active' in en.remote,false)});
test('each device shows its last use, and an expired one is named and not counted as authorized',async()=>{const f=fixture({status:{...off(),enabled:true,requested_enabled:true,devices:[{id:'fixture-device-12345678',name:'In use',expires_at:1800000000,last_used_at:1797408000,expired:false},{id:'fixture-device-87654321',name:'Old phone',expires_at:1700000000,last_used_at:1697408000,expired:true}]}});await f.host.settle();const shown=text(f.host.tree);assert.ok(shown.includes('remote.deviceExpires')&&shown.includes('remote.deviceExpired'));assert.ok(shown.includes('remote.devices:1'));f.host.close()});

test('turning the device off from the phone is a choice, starts off and says when the system refuses it',async()=>{
 const source=readFileSync(new URL('../src/components/RemotePowerPreference.tsx',import.meta.url),'utf8');
 const run=async power=>{const slots=[],calls=[];let cursor=0,tree;const hooks={...React,useState(v){const i=cursor++;slots[i]??={v};return[slots[i].v,n=>{slots[i].v=n}]},useEffect(fn){const i=cursor++;if(!slots[i]){slots[i]={};fn()}}};
  const deps={react:hooks,'react/jsx-runtime':jsx,'react-i18next':{useTranslation:()=>({t:key=>key})},'@tauri-apps/api/core':{invoke:async(command,args)=>{calls.push([command,args]);if(args)power={...power,enabled:args.enabled};return power}}};
  const exported={};new Function('require','exports',ts.transpileModule(source,{fileName:'x.tsx',compilerOptions:{jsx:ts.JsxEmit.ReactJSX,module:ts.ModuleKind.CommonJS,target:ts.ScriptTarget.ES2022}}).outputText)(id=>deps[id],exported);
  const paint=async()=>{for(let i=0;i<3;i++){cursor=0;tree=exported.RemotePowerPreference();await flush()}};await paint();return{calls,paint,box:()=>nodes(tree,n=>n.type==='input')[0].props,text:()=>text(tree)}};
 const off=await run({enabled:false,actions:['power_off','restart']});assert.equal(off.box().checked,false);assert.deepEqual(off.calls,[['get_remote_power',undefined]]);assert.ok(!off.text().includes('powerUnavailable'));
 off.box().onChange({target:{checked:true}});await off.paint();assert.deepEqual(off.calls[1],['set_remote_power',{enabled:true}]);assert.equal(off.box().checked,true);
 assert.ok((await run({enabled:true,actions:[]})).text().includes('remote.powerUnavailable'));assert.ok((await run({enabled:true,actions:['restart']})).text().includes('remote.powerPartial'));
});
