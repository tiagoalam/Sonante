import {useEffect,useRef,useState} from 'react';
import {ArrowLeft,LoaderCircle,User} from 'lucide-react';
import {navidromeError} from '../services/navidrome';
import {useRemoteSource} from './source/RemoteSource';
import type {NavidromeAlbum,NavidromeArtistDetail,NavidromeStatus} from '../types/navidrome';
import type {PlaybackStatus} from '../types/audio';
import {NavidromeView} from './NavidromeView';
import {Artwork} from './NavidromeArtwork';
import {AlbumCatalogRow} from './AlbumCatalogRow';
import {SourceAlbumCard} from './source/SourceBrowser';
import {SourceArtistAlbums,type SourceArtistLibrary} from './source/SourceArtistAlbums';
import {usePlaybackAttempt} from '../utils/usePlaybackAttempt';
import {PlaybackRequestNotice} from './PlaybackRequestNotice';
const button='rounded-lg border border-[color:var(--theme-border-soft,#333)] px-3 py-2 text-xs';
export function NavidromeArtistView({artist,onBack,backLabel,available,active=true,revision=0,appliance=false,playbackStatus,library}:{library?:SourceArtistLibrary<NavidromeAlbum>;artist:{account_id:string;id:string};onBack:()=>void;backLabel?:string;available:boolean;active?:boolean;revision?:number;appliance?:boolean;playbackStatus?:PlaybackStatus}){
 const {kind,service:navidromeService,t}=useRemoteSource();
 const [data,setData]=useState<NavidromeArtistDetail|null>(null),[connection,setConnection]=useState<NavidromeStatus|null>(null),[error,setError]=useState<string|null>(null),[loading,setLoading]=useState(true),[retry,setRetry]=useState(0);
 const [album,setAlbum]=useState<string|null>(null),[container,setContainer]=useState<HTMLDivElement|null>(null);const position=useRef(0);
 const key=JSON.stringify(artist);const loaded=useRef<string|null>(null);
 const request=usePlaybackAttempt(key+String(active)+String(available)+String(album)+String(retry)+String(revision),'player.request',connection);
 useEffect(()=>{
  const visit=JSON.stringify([key,retry,revision]);if(!active||loaded.current===visit)return;
  let live=true;setLoading(true);setError(null);setData(null);setAlbum(null);setConnection(null);position.current=0;
  void (async()=>{const status=await navidromeService.status();if(!live)return;if(!status.connection_id||status.account_id!==artist.account_id)throw 'NAVIDROME_CONTEXT_CHANGED';const detail=await navidromeService.artist(status.connection_id,artist.id);if(live){setConnection(status);setData(detail);}})().catch(cause=>{if(live)setError(navidromeError(cause));}).finally(()=>{if(live){loaded.current=visit;setLoading(false);}});
  return()=>{live=false;};
 },[key,retry,revision,active]);
 useEffect(()=>{if(!album&&container)container.scrollTop=position.current;},[album,container]);
 if(album&&connection)return <NavidromeView appliance={appliance} playbackStatus={playbackStatus} embedded available={available&&active} initialAlbum={{account_id:artist.account_id,id:album}} onAlbumBack={()=>setAlbum(null)} backLabel={data?.artist.name}/>;
 return <section data-appliance-detail={appliance ? "artist" : undefined} className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden bg-[var(--theme-surface-base,#121212)]">
  <header data-appliance-artist-hero className="shrink-0 border-b border-[color:var(--theme-border-soft,#262626)] px-8 py-5"><button data-appliance-detail-back type="button" onClick={onBack} className="mb-5 flex items-center gap-2 text-sm text-[color:var(--theme-fg-secondary,#aaa)]"><ArrowLeft size={17}/>{backLabel??t('navidrome.back')}</button><div className="flex items-center gap-6"><div data-appliance-detail-art className="flex h-28 w-28 shrink-0 items-center justify-center overflow-hidden rounded-full bg-[var(--theme-surface-panel,#1C1C1C)] text-[color:var(--theme-fg-faint,#555)]"><User size={42}/></div><div data-appliance-detail-info><p className="text-xs font-semibold uppercase tracking-wider text-[color:var(--theme-fg-accent,#E5A00D)]">{t('explore.sources.navidrome')}</p><h1 className="mt-2 text-2xl font-bold">{data?.artist.name??t('plex.artists')}</h1>{data&&<p className="mt-1 text-sm text-[color:var(--theme-fg-secondary,#aaa)]">{t('plex.albumsCount',{count:data.albums.length})}</p>}</div></div></header>
  <div data-appliance-detail-scroll ref={setContainer} onScroll={event=>{position.current=event.currentTarget.scrollTop;}} className="min-h-0 flex-1 overflow-y-auto p-8">
   <PlaybackRequestNotice failure={request.failure}/>{loading&&<p role="status" className="flex items-center gap-2 text-sm"><LoaderCircle size={16} className="animate-spin"/>{t('navidrome.loading')}</p>}
   {error&&<div role="alert" className="space-y-3 text-sm"><p>{t(`navidrome.errors.${error}`)}</p><button type="button" className={button} onClick={()=>setRetry(v=>v+1)}>{t('navidrome.retry')}</button></div>}
   {data&&!!data.albums.length&&connection?.connection_id&&<SourceArtistAlbums source={kind} sourceLabel={t('sources.names.navidrome')} items={data.albums} getItemKey={a=>a.id} scrollContainer={container} resetKey={key} appliance={appliance} library={library} renderItem={(a,layout='grid')=>{
    const onOpen=()=>setAlbum(a.id),onPlay=()=>{if(!available||!active)return;void request.run(async intent=>{await navidromeService.album(connection.connection_id!,a.id);if(intent.current())await navidromeService.play(connection.connection_id!,a.id,0,intent);});};
    if(library)return library.renderAlbum(a,{onOpen,onPlay},layout);
    const playable=available&&active&&(a.song_count??0)<=500,artwork=<Artwork connection={connection.connection_id!} id={a.cover_id}/>;
    return layout==='grid'?<SourceAlbumCard title={a.title} artist={a.artist} artwork={artwork} detail={[a.year,a.song_count!=null&&t('navidrome.tracks',{count:a.song_count})].filter(Boolean).join(' • ')} playable={playable} onOpen={onOpen} onPlay={onPlay}/>
     :<AlbumCatalogRow title={a.title} artist={a.artist} year={a.year?String(a.year):undefined} trackCount={a.song_count} detailed={layout==='details'} artwork={layout==='list'?artwork:undefined} readable playable={playable} queueAction={null} onOpen={onOpen} onPlay={onPlay}/>;
   }}/>}
   {data&&!data.albums.length&&<p className="text-sm text-[color:var(--theme-fg-muted,#888)]">{t('navidrome.empty')}</p>}
  </div>
 </section>;
}
