import {useTranslation} from 'react-i18next';
import {NavidromeArtistLink} from './NavidromeArtistLink';
import {Artwork} from './NavidromeArtwork';
import {CoverPlay} from './source/CoverPlay';
import type {NavidromeAlbum} from '../types/navidrome';
export function NavidromeDiscoveryCard({album,connectionId,available,onOpen,onPlay,accountId,onArtist,active=true,appliance=false}:{album:NavidromeAlbum;connectionId:string;available:boolean;onOpen:()=>void;onPlay:()=>void;active?:boolean;accountId?:string;onArtist?:(artist:{account_id:string;id:string})=>void;appliance?:boolean}){
 const {t}=useTranslation();
 return <div data-appliance-album-card={appliance ? "true" : undefined} className="group relative flex min-w-0 flex-col">
  <div className="relative mb-2.5 aspect-square overflow-hidden rounded-lg"><button type="button" className="block w-full" aria-label={t('navidrome.openAlbum',{title:album.title})} onClick={onOpen}><Artwork connection={connectionId} id={album.cover_id}/></button>
   <CoverPlay touch={appliance?'corner':undefined} label={t('navidrome.quickPlay',{title:album.title})} disabled={!available||(album.song_count??0)>500} onPlay={onPlay}/></div>
  <button type="button" onClick={onOpen} className="truncate text-left text-sm font-semibold" title={album.title}>{album.title}</button>
  <p className="mt-0.5 truncate text-xs text-[color:var(--theme-fg-secondary,#999)]" title={album.artist}>{accountId&&onArtist?<NavidromeArtistLink artist={album.artist} albumId={album.id} connectionId={connectionId} accountId={accountId} onOpen={onArtist} disabled={!active}/>:album.artist}</p>
  <p className="mt-0.5 text-[11px] text-[color:var(--theme-fg-muted,#777)]">{album.year??''}{album.year&&album.song_count!=null?' · ':''}{album.song_count!=null?t('navidrome.tracks',{count:album.song_count}):''}</p>
 </div>;
}
