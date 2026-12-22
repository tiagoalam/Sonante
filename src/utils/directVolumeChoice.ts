import type { AppConfig } from '../types/config';
import { interpretLegacyAudioRoute } from './audioRoute.ts';
import { playbackWillResume } from './routeResumeWarning.ts';
export const directVolumeContext=(c:AppConfig)=>interpretLegacyAudioRoute(c.audio_output_type,c.alsa_device).route.access==='shared'?null:{version:1,endpoint:c.alsa_device,dop_enabled:c.dop_enabled};
export function hasDirectVolumeChoice(c:AppConfig){const x=directVolumeContext(c),p=c.direct_volume_choice;return !x||!!p&&p.version===x.version&&p.endpoint===x.endpoint&&p.dop_enabled===x.dop_enabled;}
/** `consent`: the Direct choice is not recorded yet. `resume`: music is playing and will resume. */
export type VolumeChoiceRequest = { consent: boolean; resume: boolean };

// A candidate the user already answered for is not asked about twice on its way to the backend.
const answered = new WeakSet<AppConfig>();

export async function confirmDirectVolumeConfig(c:AppConfig,ask:(request?:VolumeChoiceRequest)=>boolean|Promise<boolean>):Promise<AppConfig>{
  if (answered.has(c)) return c;
  const x=directVolumeContext(c);
  const consent=!hasDirectVolumeChoice(c);
  const resume=await playbackWillResume(c);
  let next=c;
  if (!x) next=c.direct_volume_choice?{...c,direct_volume_choice:null}:c;
  if (consent||resume) {
    // One dialog carries both messages.
    if (!await ask({consent,resume})) throw 'DIRECT_CHOICE_CANCELLED';
    if (x&&consent) next={...c,direct_volume_choice:x};
    answered.add(next);
  }
  return next;
}
