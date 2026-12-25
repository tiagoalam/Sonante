import {useEffect,useState} from 'react';
import {remoteLibraries,type RemoteKind} from '../services/navidrome';
/** Small local configuration read only. Never opens a proxy or contacts the server. */
export function useNavidromeConfiguration(enabled:boolean,kind:RemoteKind='navidrome'){
 const service=remoteLibraries[kind];
 const [state,setState]=useState({configured:false,revision:0,resolved:false});
 useEffect(()=>{
  let live=true,stop:(()=>void)|undefined,request=0;
  setState(previous=>({...previous,configured:false,resolved:false}));
  if(!enabled)return;
  const refresh=()=>{const own=++request;void service.configuration().then(configured=>{if(live&&own===request)setState(previous=>({...previous,configured,resolved:true}));}).catch(()=>{if(live&&own===request)setState(previous=>({...previous,configured:false,resolved:false}));});};
  void service.subscribeConfiguration(()=>{if(!live)return;setState(previous=>({...previous,revision:previous.revision+1}));refresh();}).then(unlisten=>{if(live){stop=unlisten;refresh();}else unlisten();}).catch(()=>{if(live)refresh();});
  return()=>{live=false;request++;stop?.();};
 },[enabled,service]);
 return enabled?state:{...state,configured:false,resolved:true};
}
