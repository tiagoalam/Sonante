import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import ts from 'typescript';
import React from 'react';
import * as jsx from 'react/jsx-runtime';
import * as instrumentMotion from '../src/utils/instrumentMotion.ts';
import {InstrumentMotion,isFreshAnalyzerFrame,levelDbfs,meterPosition,vuPosition,vuMarkPosition} from '../src/utils/instrumentMotion.ts';
const read=file=>readFileSync(new URL('../src/'+file,import.meta.url),'utf8');
function compile(file,deps){const out={};new Function('require','exports',ts.transpileModule(read(file),{compilerOptions:{jsx:ts.JsxEmit.ReactJSX,module:ts.ModuleKind.CommonJS,target:ts.ScriptTarget.ES2020}}).outputText)(key=>{assert.ok(key in deps,key);return deps[key]},out);return out;}
const drawing=compile('utils/instrumentDrawing.ts',{'./instrumentMotion':instrumentMotion});
const frame=(value,extra={})=>({leftRms:value,rightRms:value,leftPeak:value,rightPeak:value,spectrum:Array(48).fill(value),...extra});

test('instrument attacks reach current RMS and spectrum together within two 60Hz frames without frame-rate-dependent lag',()=>{
 for(const hz of [30,60,120]){
  const motion=new InstrumentMotion();motion.setTarget(frame(.8),true);
  let elapsed=0;while(elapsed<1000/30-.001){motion.step(1000/hz);elapsed+=1000/hz;}
  assert.ok(motion.frame.rms[0]>.8*.95);assert.equal(motion.frame.rms[0],motion.frame.spectrum[10]);
  assert.equal(motion.frame.peak[0],.8,'new peaks have no animated attack delay');
 }
});
test('latest analyzer packet replaces older targets and display never mutates telemetry or invents stale peaks',()=>{
 const m=new InstrumentMotion();const old=frame(1),latest=frame(.2);m.setTarget(old,true);m.setTarget(latest,true);m.step(1000/60);
 assert.ok(m.frame.rms[0]<.2);assert.equal(m.frame.peak[0],.2);assert.deepEqual(old,frame(1));assert.deepEqual(latest,frame(.2));
 m.setTarget(frame(NaN,{leftPeak:Infinity,rightPeak:-1,spectrum:[NaN,Infinity,-1]}),false);for(let i=0;i<150;i++)m.step(16.67);
 assert.ok([...m.frame.rms,...m.frame.peak,...m.frame.spectrum,...m.frame.spectrumPeaks].every(v=>v===0));
});
test('frame freshness is measured from the moment it is due, including time spent in IPC',()=>{
 assert.equal(isFreshAnalyzerFrame(frame(1,{pcmReadAtMs:850}),1000),false);
 assert.equal(isFreshAnalyzerFrame(frame(1,{pcmReadAtMs:851}),1000),true);
 assert.equal(isFreshAnalyzerFrame(frame(1,{pcmReadAtMs:1001}),1000),false);
 assert.equal(isFreshAnalyzerFrame(frame(0),1000),true);
});
test('pausing releases both instruments gradually and stops drawing at rest',()=>{
 const motion=new InstrumentMotion();
 motion.setTarget(frame(.8),true);motion.step(17,true);motion.step(17);
 motion.setTarget(frame(.8),false);
 assert.equal(motion.step(17),true);
 for(const value of [motion.frame.rms[0],motion.frame.peak[0],motion.frame.spectrum[0],motion.frame.spectrumPeaks[0]]){
  assert.ok(value>0&&value<.8);
 }
 let frames=0;
 while(motion.step(17)&&frames<150)frames++;
 assert.ok(frames<90,'release must settle and permit requestAnimationFrame to stop');
 assert.equal(motion.step(17),false);
 assert.ok(Object.values(motion.frame).flat().every(value=>value===0));
 motion.setTarget(frame(.4),true);assert.equal(motion.step(17),true);
 assert.equal(motion.frame.peak[0],.4);
});
test('RMS and peak stay distinct per channel, digital zero is bounded and silence is not a positive measurement',()=>{
 assert.equal(levelDbfs(1),0);assert.ok(Math.abs(levelDbfs(.5)+6.0206)<.0001);assert.equal(meterPosition(0),0);assert.equal(meterPosition(NaN),0);
 const m=new InstrumentMotion();m.setTarget(frame(.2,{rightRms:.4,leftPeak:.5,rightPeak:.8}),true);m.step(16.67,true);
 assert.deepEqual(m.frame.rms,[.2,.4]);assert.deepEqual(m.frame.peak,[.5,.8]);
});
test('cached instrument faces and all dynamic modes draw finite bounded geometry with honest scales',()=>{
 const calls=[],gradient={addColorStop(){}};
 const ctx=new Proxy({createLinearGradient:()=>gradient,createRadialGradient:()=>gradient},{get:(obj,key)=>obj[key]??((...args)=>calls.push([key,...args])),set:(obj,key,value)=>{obj[key]=value;return true}});
 const m=new InstrumentMotion();m.setTarget(frame(.4),true);m.step(16.67);
 for(const mode of ['vu-amber','vu-blue','vu-radial','combo','spectrum-neon','spectrum-segmented','levels'])for(const [w,h] of [[600,180],[240,100]]){
  calls.length=0;drawing.drawInstrumentBackground(ctx,w,h,mode,{left:'LEFT',right:'RIGHT',relative:'Relative'});drawing.drawInstrumentForeground(ctx,w,h,mode,m.frame);
  assert.ok(calls.length<800);for(const[, ...args]of calls)for(const n of args)if(typeof n==='number')assert.ok(Number.isFinite(n));
  if(mode==='vu-amber'||mode==='vu-blue')assert.ok(calls.some(([name,text])=>name==='fillText'&&text==='VU')&&calls.some(([name,text])=>name==='fillText'&&text==='0 VU = -14 dBFS'));
 }
 assert.deepEqual(drawing.instrumentCanvasSize(7680,4320,3),{width:1422,height:800,ratio:800/4320,logicalWidth:7680,logicalHeight:4320});
});

test('wide Appliance canvas keeps equal-axis scaling and gives each RMS meter a horizontal face',()=>{
 const calls=[],gradient={addColorStop(){}};
 const ctx=new Proxy({createLinearGradient:()=>gradient,createRadialGradient:()=>gradient},{get:(obj,key)=>obj[key]??((...args)=>calls.push([key,...args])),set:(obj,key,value)=>{obj[key]=value;return true}});
 for(const [viewportWidth,viewportHeight,playerContentWidth,cap]of [[1280,720,1152,1.3],[1920,1080,1504,1.36]]){
  const width=Math.min(playerContentWidth*.9,1600,viewportHeight*cap),height=width/4;
  const size=drawing.instrumentCanvasSize(width,height,2);
  assert.ok(Math.abs(size.width/size.height-4)<.01,`${viewportWidth}x${viewportHeight} bitmap keeps the 4:1 aspect ratio`);
  assert.equal(size.width/size.logicalWidth,size.height/size.logicalHeight,'device scaling is uniform on both axes');
  calls.length=0;drawing.drawInstrumentBackground(ctx,size.logicalWidth,size.logicalHeight,'vu-amber',{left:'LEFT',right:'RIGHT',relative:'RMS · dBFS'});
  const dialArcs=calls.filter(([name])=>name==='arc');
  assert.equal(dialArcs.length,4,'both channels retain their original meter and warning-zone arcs');
  assert.ok(Math.abs(dialArcs[0][3]-height*.62)<.01,'meter radius follows the canvas height without stretching');
  assert.ok(Math.abs(dialArcs[2][3]-height*.62)<.01,'right meter uses the same undistorted scale geometry');
  const gap=Math.max(8,width*.025),faceWidth=(width-gap)/2;
  const faceRatio=faceWidth/height;
  assert.ok(faceRatio>=1.8&&faceRatio<=2,`${viewportWidth}x${viewportHeight} each meter face is near 2:1`);
 }
});

test('real combo has one animation loop, uses the latest frame, caches its face and releases hidden/unmounted work',()=>{
 const before={window:globalThis.window,document:globalThis.document,resize:globalThis.ResizeObserver,intersection:globalThis.IntersectionObserver};
 try{
  const raf=new Map(),docEvents=new Map(),motionEvents=new Map(),slots=[],pending=[],draws=[];let nextId=0,cursor=0,faces=0,resize,intersect;
  const canvas={clientWidth:600,clientHeight:180,width:0,height:0,getContext:()=>ctx};const ctx={setTransform(){},drawImage(){}};
  const motion={matches:false,addEventListener:(key,fn)=>motionEvents.set(key,fn),removeEventListener:key=>motionEvents.delete(key)};
  globalThis.window={devicePixelRatio:2,matchMedia:()=>motion,requestAnimationFrame:fn=>{raf.set(++nextId,fn);return nextId},cancelAnimationFrame:id=>raf.delete(id)};
  globalThis.document={hidden:false,createElement:()=>{faces++;return{width:0,height:0,getContext:()=>ctx}},addEventListener:(key,fn)=>docEvents.set(key,fn),removeEventListener:key=>docEvents.delete(key)};
  globalThis.ResizeObserver=class{constructor(fn){resize=fn}observe(){}disconnect(){resize=null}};
  globalThis.IntersectionObserver=class{constructor(fn){intersect=fn}observe(){}disconnect(){intersect=null}};
  const hooks={...React,default:React,useRef:initial=>{const index=cursor++;return slots[index]??={current:initial}},useEffect:(fn,deps)=>{const index=cursor++,old=slots[index];if(!old||deps.some((value,i)=>!Object.is(value,old.deps[i])))pending.push(()=>{old?.cleanup?.();slots[index]={deps,cleanup:fn()}})}};
  const {InstrumentCanvas}=compile('components/visualizer/InstrumentCanvas.tsx',{react:hooks,'react/jsx-runtime':jsx,'../../utils/instrumentMotion':{InstrumentMotion},'../../utils/instrumentDrawing':{...drawing,drawInstrumentBackground(){},drawInstrumentForeground:(_ctx,_w,_h,mode,value)=>draws.push({mode,rms:value.rms[0],spectrum:value.spectrum[0]})}});
  const render=(levels,mode='combo')=>{cursor=0;const tree=InstrumentCanvas({levels,active:true,mode,label:'Instrument'});tree.props.ref.current=canvas;pending.splice(0).forEach(fn=>fn());return tree;};
  const tick=time=>{for(const [id,fn]of [...raf]){raf.delete(id);fn(time)}};
  render(frame(1));render(frame(.4));assert.equal(raf.size,1);tick(1);assert.equal(draws.length,1);assert.equal(draws[0].rms,draws[0].spectrum);assert.ok(draws[0].rms<.4);assert.equal(faces,1);
  tick(18);assert.equal(faces,1);assert.ok(draws.at(-1).rms>.4*.95);
  document.hidden=true;docEvents.get('visibilitychange')();assert.equal(raf.size,0);render(frame(.6));assert.equal(raf.size,0);
  document.hidden=false;docEvents.get('visibilitychange')();tick(60);assert.equal(faces,1);
  intersect([{isIntersecting:false}]);assert.equal(raf.size,0);intersect([{isIntersecting:true}]);assert.equal(raf.size,1);
  motion.matches=true;motionEvents.get('change')();tick(100);assert.equal(raf.size,0);assert.equal(draws.at(-1).rms,.6);
  canvas.clientWidth=500;resize();tick(120);assert.equal(faces,2,'static face rebuilt only for resize/mode/labels');
  motion.matches=false;motionEvents.get('change')();const count=draws.length;
  for(let i=0;i<60;i++){render(frame(i%2?.3:.6));tick(200+i*1000/60);}
  assert.ok(draws.length-count>=58,'floating-point RAF timestamps must not halve the drawing cadence');
  for(const hz of [59.94,90,120,144]){
   document.hidden=true;docEvents.get('visibilitychange')();
   document.hidden=false;docEvents.get('visibilitychange')();
   const start=draws.length;
   for(let i=0;i<Math.ceil(hz);i++){render(frame(i%2?.3:.6));tick(2000+i*1000/hz);}
   assert.ok(Math.abs(draws.length-start-60)<=1,`${hz} Hz produced ${draws.length-start} draws`);
  }
  render(frame(.4),'spectrum-contour');assert.equal(raf.size,1);tick(3500);assert.equal(draws.at(-1).mode,'spectrum-contour');
  render(frame(.6),'spectrum-orbit');assert.equal(raf.size,1);tick(3520);assert.equal(draws.at(-1).mode,'spectrum-orbit');
  for(const slot of slots)slot?.cleanup?.();assert.equal(raf.size,0);assert.equal(docEvents.size,0);assert.equal(motionEvents.size,0);assert.equal(resize,null);assert.equal(intersect,null);
 }finally{globalThis.window=before.window;globalThis.document=before.document;globalThis.ResizeObserver=before.resize;globalThis.IntersectionObserver=before.intersection;}
});

for (const [mode, start, sweep] of [['vu-studio-silver', -152, 124], ['vu-broadcast-green', -158, 136]]) {
test(`${mode} uses the same VU mapping for ticks and stereo needles`, () => {
 const labels = [], rotations = [];
 let gradients = 0;
 const gradient = {addColorStop() {}};
 const ctx = new Proxy({
  createLinearGradient() { gradients++; return gradient; },
  createRadialGradient() { gradients++; return gradient; },
  fillText(label) { labels.push(label); },
  rotate(angle) { rotations.push(angle); },
 }, {get: (object,key)=>object[key] ?? (()=>{})});
 for (const [w,h] of [[240,100],[600,180],[1200,300]]) {
  labels.length = 0;
  drawing.drawInstrumentBackground(ctx,w,h,mode,{left:'LEFT',right:'RIGHT',relative:'Relative'});
  assert.ok(labels.includes('20') && labels.includes('0') && labels.includes('0 VU = -14 dBFS'));
  assert.ok(labels.includes('+3'));
  const count = gradients;
  for (const [left,right] of [[0,0],[.01,.1],[.25,.5],[.8,1]]) {
   rotations.length = 0;
   drawing.drawInstrumentForeground(ctx,w,h,mode,{rms:[0,0],needle:[left,right],peak:[left,right]});
   assert.deepEqual(rotations,[left,right].map(value=>(start + sweep*vuPosition(value))*Math.PI/180));
  }
  assert.equal(gradients,count,'dynamic frames reuse the cached face');
 }
});
}

test('Contour follows all band centers with bounded interpolation and no trace in silence', () => {
 const curves = [], starts = [];
 let gradients = 0;
 const ctx = new Proxy({
  canvas: {height: 180},
  createLinearGradient() { gradients++; return {addColorStop() {}}; },
  moveTo(x, y) { starts.push([x, y]); },
  bezierCurveTo(...values) { curves.push(values); },
 }, {get: (object, key) => object[key] ?? (() => {})});
 const render = spectrum => drawing.drawInstrumentForeground(ctx, 600, 180, 'spectrum-contour', {spectrum});
 render(Array(48).fill(0));
 assert.equal(starts.length, 0);
 for (const energy of [i => i < 9 ? .8 : 0, i => i === 24 ? 1 : .2, i => i > 36 ? .7 : .1, i => i % 2]) {
  const spectrum = Array.from({length: 48}, (_, i) => energy(i));
  curves.length = 0;
  render(spectrum);
  assert.equal(curves.length, 47);
  let [px, py] = starts.at(-1);
  assert.equal(py, 160 - 140 * spectrum[0]);
  for (const [[c1x, c1y, c2x, c2y, x, y], i] of curves.map((curve, i) => [curve, i])) {
   assert.ok(px < c1x && c1x < c2x && c2x < x);
   assert.equal(c1y, py);
   assert.equal(c2y, y);
   assert.equal(y, 160 - 140 * spectrum[i + 1]);
   px = x;
   py = y;
  }
 }
 assert.equal(gradients, 1);
});

test('Orbit draws one ordered spoke per active band and keeps radius proportional to energy', () => {
 const segments = [];
 let start;
 const ctx = {
  beginPath() {},
  moveTo(x, y) { start = [x, y]; },
  lineTo(x, y) { segments.push([start, [x, y]]); },
  stroke() {},
 };
 for (const [w, h] of [[240, 100], [520, 180], [1120, 280]]) {
  const render = spectrum => drawing.drawInstrumentForeground(ctx, w, h, 'spectrum-orbit', {spectrum});
  segments.length = 0;
  render(Array(48).fill(0));
  assert.equal(segments.length, 0);
  for (const band of [0, 8, 24, 39, 47]) {
   for (const level of [.1, .5, 1]) {
    segments.length = 0;
    render(Array.from({length: 48}, (_, i) => i === band ? level : 0));
    assert.equal(segments.length, 1);
    const [[[x1, y1], [x2, y2]]] = segments;
    const angle = (-72 + 324 * (band + .5) / 48) * Math.PI / 180;
    const radius = h * .44;
    assert.ok(Math.abs(Math.cos(angle) - (x1 - w / 2) / (radius * .38)) < 1e-10);
    assert.ok(Math.abs(Math.sin(angle) - (y1 - h / 2) / (radius * .38)) < 1e-10);
    assert.ok(Math.abs(Math.hypot(x2 - x1, y2 - y1) - radius * .62 * level) < 1e-10);
   }
  }
  segments.length = 0;
  render(Array(48).fill(.6));
  assert.equal(segments.length, 48);
 }
});

test('needles have no running peak mark: one light per channel says that the peak reached full scale', () => {
 const lights = peak => {
  const lit = []; let style; let marks = 0;
  const ctx = new Proxy({ createLinearGradient: () => ({addColorStop() {}}), arc() { if (style === '#f2452a') lit.push(1); }, stroke() { marks++; } },
   { get: (object, key) => object[key] ?? (() => {}), set: (object, key, value) => { if (key === 'fillStyle') style = value; else object[key] = value; return true; } });
  return mode => { lit.length = 0; marks = 0; drawing.drawInstrumentForeground(ctx, 600, 180, mode, {rms: [.2, .2], needle: [.2, .2], peak}); return {lit: lit.length, marks}; };
 };
 for (const mode of ['vu-amber', 'vu-blue', 'vu-radial', 'vu-studio-silver', 'vu-broadcast-green']) {
  assert.equal(lights([.9, .9])(mode).lit, 0, mode);
  assert.equal(lights([.95, .9])(mode).lit, 1, mode);
  assert.equal(lights([1, 1])(mode).lit, 2, mode);
  assert.equal(lights([.3, .3])(mode).marks, lights([0, 0])(mode).marks, `${mode}: a peak adds no mark on the scale`);
 }
});

test('a VU face puts 0 VU at -14 dBFS RMS and keeps ordinary music in the middle of the scale', () => {
 const at = dbfs => vuPosition(10 ** (dbfs / 20));
 assert.ok(Math.abs(at(-14) - vuMarkPosition(0)) < 1e-9);
 assert.ok(Math.abs(vuMarkPosition(0) - .708) < .001, 'classic face: 0 VU at 71% of the way');
 assert.ok(at(-20) > .3 && at(-20) < .4 && at(-16) > .5 && at(-16) < .6);
 assert.equal(at(-11), 1); assert.equal(at(0), 1, 'the needle rests on its stop'); assert.equal(vuPosition(0), 0); assert.equal(vuPosition(NaN), 0);
});

test('needles move like a classic VU: 99% in about 300 ms up and down, about 1% over, at any frame rate', () => {
 for (const hz of [24, 60, 144]) {
  const motion = new InstrumentMotion(), level = .2;
  const run = target => {
   motion.setTarget(frame(target), true);
   let time = 0, reached = null, most = -1;
   while (time < 1000) {
    motion.step(1000 / hz); time += 1000 / hz;
    const done = 1 - Math.abs(target - motion.frame.needle[0]) / level;
    if (reached === null && done >= .99) reached = time;
    most = Math.max(most, motion.frame.needle[0] / level);
   }
   return {reached, most};
  };
  const up = run(level);
  assert.ok(up.reached > 265 && up.reached < 345, `${hz} Hz: ${up.reached}`);
  assert.ok(up.most > 1.004 && up.most < 1.02, `${hz} Hz: ${up.most}`);
  assert.ok(Math.abs(run(0).reached - up.reached) < 45);
  assert.equal(motion.frame.needle[0], 0);
  motion.setTarget(frame(1), true); for (let i = 0; i < hz; i++) motion.step(1000 / hz);
  motion.setTarget(frame(0), true); for (let i = 0; i < hz * .35; i++) motion.step(1000 / hz);
  assert.ok(vuPosition(motion.frame.needle[0]) < .03, 'the stop never delays the way back');
 }
 const reduced = new InstrumentMotion(); reduced.setTarget(frame(.2), true); reduced.step(16, true);
 assert.equal(reduced.frame.needle[0], .2);
});
