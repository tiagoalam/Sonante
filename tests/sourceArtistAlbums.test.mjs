import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import ts from 'typescript';
import React from 'react';
import * as jsx from 'react/jsx-runtime';
import * as presentation from '../src/utils/albumPresentation.ts';

const store=new Map();globalThis.localStorage={getItem:key=>store.get(key)??null,setItem:(key,value)=>store.set(key,value)};
const Catalog=function Catalog(){},Controls=function Controls(){};
function mount(props){
 let state;const react={...React,useState:initial=>{state??={value:initial()};return[state.value,next=>{state.value=next;}];}};
 const deps={react,'react/jsx-runtime':jsx,'../../utils/albumPresentation':presentation,'../AlbumCatalog':{AlbumCatalog:Catalog},'../AlbumViewControls':{AlbumViewControls:Controls}};
 const exports={};new Function('require','exports',ts.transpileModule(readFileSync(new URL('../src/components/source/SourceArtistAlbums.tsx',import.meta.url),'utf8'),{compilerOptions:{module:ts.ModuleKind.CommonJS,jsx:ts.JsxEmit.ReactJSX,target:ts.ScriptTarget.ES2022}}).outputText)(name=>{assert.ok(name in deps,name);return deps[name];},exports);
 const find=(node,type)=>Array.isArray(node)?node.map(n=>find(n,type)).find(Boolean):!node||typeof node!=='object'?undefined:node.type===type?node:find(node.props?.children,type);
 return()=>{const tree=exports.SourceArtistAlbums(props);return{key:find(tree,Catalog).key,catalog:find(tree,Catalog).props,controls:find(tree,Controls).props};};
}
const base={source:'plex',sourceLabel:'Plex',items:[{id:'a'}],getItemKey:item=>item.id,scrollContainer:null,resetKey:'k'};
const layouts=[['grid','grid'],['carousel','grid'],['list','list'],['details','details']];

test('the four library views reach the artist albums, each with its own card, and the choice is kept for the source',()=>{
 store.clear();const keys=new Set();const render=mount({...base,appliance:true,renderItem:(_item,layout)=>layout});
 for(const [layout,card] of layouts){render().controls.onChange({layout,coverSize:'large'});const {catalog,key}=render();keys.add(key);
  assert.equal(catalog.presentation.layout,layout);assert.equal(catalog.renderItem({id:'a'}),card);assert.equal(catalog.applianceGrid,true);
  assert.deepEqual(presentation.readAlbumPresentation('plex'),{layout,coverSize:'large'});}
 assert.equal(keys.size,4,'a new view does not scroll the screen away from the controls');
 assert.equal(presentation.readAlbumPresentation('navidrome').layout,'grid');
});
test('inside the library the artist uses and changes the view of the library',()=>{
 store.clear();const changed=[];const render=mount({...base,library:{presentation:{layout:'details',coverSize:'small'},onPresentation:next=>changed.push(next)},renderItem:(_item,layout)=>layout});
 const {catalog,controls}=render();assert.equal(catalog.presentation.layout,'details');assert.equal(catalog.renderItem({id:'a'}),'details');controls.onChange({layout:'list',coverSize:'small'});
 assert.deepEqual(changed,[{layout:'list',coverSize:'small'}]);assert.equal(store.size,0);
});
