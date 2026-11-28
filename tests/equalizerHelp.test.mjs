import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import React from 'react';
import * as jsx from 'react/jsx-runtime';
import ts from 'typescript';

const en=JSON.parse(readFileSync(new URL('../src/locales/en.json',import.meta.url),'utf8'));
const t=key=>key.split('.').reduce((value,part)=>value?.[part],en)??key;
const nodes=(tree,predicate)=>Array.isArray(tree)
  ? tree.flatMap(node=>nodes(node,predicate))
  : !tree||typeof tree!=='object'
    ? []
    : [...(predicate(tree)?[tree]:[]),...nodes(tree.props?.children,predicate)];
const compile=(file,deps)=>{
  const source=readFileSync(new URL(`../src/${file}`,import.meta.url),'utf8');
  const code=ts.transpileModule(source,{compilerOptions:{jsx:ts.JsxEmit.ReactJSX,module:ts.ModuleKind.CommonJS,target:ts.ScriptTarget.ES2020}}).outputText;
  const exports={};new Function('require','exports',code)(name=>{assert.ok(name in deps,name);return deps[name]},exports);return exports;
};

function fixture(){
  let cursor=0,states=[],refs=[],pendingEffects=[],committedEffects=[];
  const hooks={
    ...React,
    useState(initial){const index=cursor++;if(!(index in states))states[index]=typeof initial==='function'?initial():initial;return[states[index],value=>{states[index]=typeof value==='function'?value(states[index]):value}]},
    useRef(initial){const index=cursor++;return refs[index]??=( {current:initial} )},
    useEffect(effect,deps){const index=cursor++,previous=committedEffects[index];const changed=!previous||!deps||deps.some((value,i)=>value!==previous.deps?.[i])||deps.length!==previous.deps?.length;pendingEffects.push({index,effect,deps,changed})},
  };
  const SignalPathInfo=compile('components/SignalPath.tsx',{
    react:hooks,'react/jsx-runtime':jsx,'lucide-react':{CircleHelp:'help-icon',X:'x-icon'},
    'react-i18next':{useTranslation:()=>({t})},'../utils/signalPath':{},
  }).SignalPathInfo;
  const EqHelp=compile('components/EqHelp.tsx',{
    react:React,'react/jsx-runtime':jsx,'react-i18next':{useTranslation:()=>({t})},'./SignalPath':{SignalPathInfo},
  }).EqHelp;
  const dialogNode={open:false,shown:0,closed:0,showModal(){this.open=true;this.shown++},close(){this.open=false;this.closed++}};
  const triggerNode={focused:0,focus(){this.focused++}};
  let infoProps;
  function render(children){
    cursor=0;pendingEffects=[];
    const wrapper=EqHelp({title:t('equalizer.protectionDetails'),children});
    const element=nodes(wrapper,node=>node.type===SignalPathInfo)[0];assert.ok(element);infoProps=element.props;
    const tree=SignalPathInfo(element.props);
    const trigger=nodes(tree,node=>node.props?.['data-signal-info']!==undefined)[0];assert.ok(trigger);
    trigger.props.ref.current=triggerNode;
    const dialog=nodes(tree,node=>node.type==='dialog')[0];
    if(dialog)dialog.props.ref.current=dialogNode;
    else refs[1].current=null;
    for(const pending of pendingEffects){
      if(!pending.changed)continue;
      committedEffects[pending.index]?.cleanup?.();
      const cleanup=pending.effect();
      committedEffects[pending.index]={deps:pending.deps,cleanup};
    }
    return{tree,trigger,dialog,wrapper};
  }
  return{render,dialogNode,triggerNode,getInfoProps:()=>infoProps};
}

const helpBody=()=>jsx.jsxs('div',{className:'eq-help-content',children:[
  jsx.jsx('p',{children:'Manual gain: -24 dB. Automatic safety applies no additional reduction.'}),
  jsx.jsxs('details',{children:[jsx.jsx('summary',{children:t('equalizer.technicalDetails')}),jsx.jsx('p',{children:'Technical description'})]}),
]});

test('gain explanation stays closed until requested and keeps technical details collapsed',()=>{
  const f=fixture();let view=f.render(helpBody());
  assert.equal(nodes(view.tree,node=>node.type==='dialog').length,0);
  assert.equal(view.trigger.props['aria-expanded'],false);
  assert.equal(f.dialogNode.shown,0);
  view=f.render(helpBody());
  assert.equal(nodes(view.tree,node=>node.type==='dialog').length,0,'a content update such as a gain change does not open help');
  view.trigger.props.onClick({stopPropagation(){}});
  view=f.render(helpBody());
  const dialog=nodes(view.tree,node=>node.type==='dialog')[0];
  assert.ok(dialog);assert.equal(dialog.props['aria-modal'],'true');assert.equal(view.trigger.props['aria-expanded'],true);
  const details=nodes(dialog,node=>node.type==='details')[0];assert.ok(details);assert.equal(details.props.open,undefined);
  assert.equal(nodes(dialog,node=>node.type==='summary')[0].props.children,t('equalizer.technicalDetails'));
  assert.equal(f.dialogNode.shown,1);
});

test('X and Escape close the native help dialog, restore focus, and allow reopening',()=>{
  const f=fixture();let view=f.render(helpBody());
  view.trigger.props.onClick({stopPropagation(){}});view=f.render(helpBody());
  const close=nodes(view.dialog,node=>node.type==='button'&&node.props['aria-label']===t('equalizer.closeHelp'))[0];
  assert.ok(close);assert.equal(close.props.type,'button');assert.equal(close.props.disabled,undefined);assert.equal(close.props.autoFocus,true);
  let prevented=0,stopped=0;close.props.onClick({preventDefault(){prevented++},stopPropagation(){stopped++}});
  view=f.render(helpBody());assert.equal(nodes(view.tree,node=>node.type==='dialog').length,0);
  assert.equal(f.dialogNode.closed,1);assert.equal(f.triggerNode.focused,1);assert.equal(view.trigger.props['aria-expanded'],false);
  assert.equal(prevented,1);assert.equal(stopped,1);

  view.trigger.props.onClick({stopPropagation(){}});view=f.render(helpBody());
  let cancelPrevented=0;view.dialog.props.onCancel({preventDefault(){cancelPrevented++}});
  view=f.render(helpBody());assert.equal(nodes(view.tree,node=>node.type==='dialog').length,0);
  assert.equal(cancelPrevented,1);assert.equal(f.dialogNode.closed,2);assert.equal(f.triggerNode.focused,2);
  view.trigger.props.onClick({stopPropagation(){}});view=f.render(helpBody());
  assert.equal(nodes(view.tree,node=>node.type==='dialog').length,1);assert.equal(view.trigger.props['aria-expanded'],true);
  assert.equal(f.dialogNode.shown,3,'a closed help dialog can be reopened');
});

test('help trigger and close control retain native keyboard-accessible button semantics',()=>{
  const f=fixture(),view=f.render(helpBody()),trigger=view.trigger;
  assert.equal(trigger.type,'button');assert.equal(trigger.props['aria-haspopup'],'dialog');assert.match(trigger.props['aria-label'],/Help:/);
  assert.equal(trigger.props['aria-expanded'],false);assert.equal(trigger.props.tabIndex,undefined);
  view.trigger.props.onClick({stopPropagation(){}});const opened=f.render(helpBody());
  const close=nodes(opened.dialog,node=>node.type==='button'&&node.props['aria-label']===t('equalizer.closeHelp'))[0];
  assert.equal(close.props.type,'button');assert.equal(close.props.tabIndex,undefined);assert.equal(close.props['aria-label'],t('equalizer.closeHelp'));
});
