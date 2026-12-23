import { expandSource, loadSourceBrowser } from "./support/sourceBrowser.mjs";
import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import React from 'react';
import * as jsx from 'react/jsx-runtime';
import * as icons from 'lucide-react';
import {renderToStaticMarkup} from 'react-dom/server';
import ts from 'typescript';
import i18next from 'i18next';
import * as presentation from '../src/utils/albumPresentation.ts';
import {plexAlbumArtistTarget} from '../src/utils/plexArtistNavigation.ts';
const read=path=>readFileSync(new URL('../src/'+path,import.meta.url),'utf8');
function nodes(tree,predicate){if(Array.isArray(tree))return tree.flatMap(node=>nodes(node,predicate));if(!tree||typeof tree!=='object')return[];return[...(predicate(tree)?[tree]:[]),...nodes(tree.props?.children,predicate)];}
const ast=ts.createSourceFile('App.tsx',read('App.tsx'),ts.ScriptTarget.Latest,true,ts.ScriptKind.TSX);
let cardSource;function visit(node){if(ts.isVariableDeclaration(node)&&node.name.getText(ast)==='PlexAlbumCard')cardSource=node.initializer.getText(ast);ts.forEachChild(node,visit)}visit(ast);assert.ok(cardSource);
function compile(source,scope){const code=ts.transpileModule(source,{compilerOptions:{module:ts.ModuleKind.CommonJS,jsx:ts.JsxEmit.ReactJSX,target:ts.ScriptTarget.ES2022}}).outputText,exports={};new Function('require','exports',...Object.keys(scope),code)(name=>{assert.equal(name,'react/jsx-runtime');return jsx},exports,...Object.values(scope));return exports;}
for(const locale of ['en','pt-BR'])test(`Plex row views preserve source actions and identities without per-album metadata reads or hidden artwork (${locale})`,async()=>{
 const i18n=i18next.createInstance();await i18n.init({lng:locale,resources:{[locale]:{translation:JSON.parse(read(`locales/${locale}.json`))}}});
 const deps={'react/jsx-runtime':jsx,'lucide-react':icons,'react-i18next':{useTranslation:()=>({t:i18n.t.bind(i18n),i18n})},'../utils/albumPresentation':presentation};
 const rowExports={};new Function('require','exports',ts.transpileModule(read('components/AlbumCatalogRow.tsx'),{compilerOptions:{module:ts.ModuleKind.CommonJS,jsx:ts.JsxEmit.ReactJSX}}).outputText)(id=>{assert.ok(id in deps,id);return deps[id]},rowExports);
 const calls=[],queueRequests=[];let coverReads=0;
 let collectionSelection={enabled:false,isSelected:()=>false,toggle(){}};
 const PlexImage=()=>{coverReads++;return jsx.jsx('img',{alt:'Fixture cover'});};
 const sourceBrowser=loadSourceBrowser({t:i18n.t.bind(i18n)});
 const {Card:RawCard}=compile(`export const Card=${cardSource}`,{SourceAlbumCard:sourceBrowser.SourceAlbumCard,Disc3:icons.Disc3,Heart:icons.Heart,Play:icons.Play,CheckCircle2:icons.CheckCircle2,ListPlus:icons.ListPlus,memo:fn=>fn,useTranslation:()=>({t:i18n.t.bind(i18n)}),usePersonalCollectionSelection:()=>collectionSelection,useMemo:fn=>fn(),useQueueInsertion:()=>({menu:null,notice:null,trigger:request=>{queueRequests.push(request);return null},open:(_event,request)=>queueRequests.push(request)}),plexAlbumArtistTarget,plexService:{getAlbumTracks:async key=>{calls.push(['tracks',key]);return[]}},plexQueueTrack:()=>assert.fail('no catalog track reads'),PlexImage,AlbumCatalogRow:rowExports.AlbumCatalogRow});
 const Card=props=>expandSource(RawCard(props),sourceBrowser);
 const album={rating_key:'opaque:album/4',server_id:'fixture-server',library_id:'library-a',library_title:'Collection A',title:'Synthetic album',artist:'Synthetic artist',year:1998,thumb:{server_id:'fixture-server',path:'/fixture'},genres:['Jazz'],added_at:1762000000};
 const props={album,isFav:false,isPlaybackAvailable:true,onSelect:a=>calls.push(['open',a]),onPlayQuick:(_event,a)=>calls.push(['play',a]),onToggleFav:(_event,a)=>calls.push(['favorite',a]),onSelectArtist:()=>{}};
 let tree=Card({...props,layout:'details'});const html=renderToStaticMarkup(tree);assert.equal(coverReads,0);assert.doesNotMatch(html,/<img|0 tracks|0 faixas|albumViews\./);assert.ok(html.includes('Collection A'));assert.ok(html.includes('Jazz'));assert.deepEqual(calls,[]);
 const row=tree.props.children.at(-1);row.props.onOpen();row.props.onPlay({});row.props.onFavorite({});assert.deepEqual(calls.map(c=>c[0]),['open','play','favorite']);assert.ok(calls.every(c=>c[1]===album));assert.equal(queueRequests[0].scope,'album');
 await queueRequests[0].load();assert.deepEqual(calls.at(-1),['tracks','opaque:album/4']);
 renderToStaticMarkup(Card({...props,layout:'list'}));assert.equal(coverReads,1);
 collectionSelection={enabled:true,isSelected:()=>false,toggle:value=>calls.push(['collection-select',value])};
 tree=Card({...props,layout:'grid'});const select=nodes(tree,n=>n.type==='button'&&n.props['aria-label']===i18n.t('collections.selectAlbum',{title:album.title}))[0];assert.ok(select);
 let stopped=false;select.props.onClick({stopPropagation(){stopped=true;}});assert.equal(stopped,true);assert.deepEqual(calls.at(-1),['collection-select',{source:'plex',serverId:'fixture-server',libraryId:'library-a',ratingKey:album.rating_key,title:album.title,artist:album.artist}]);
 tree.props.onClick();assert.deepEqual(calls.at(-1),['open',album]);
});
