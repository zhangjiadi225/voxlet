import type {Cast} from './parts';
import {direction, end, hello, landing, departure, overlook, referenceScreen, release, sample, walkerScale} from '../story/shots';
import {layout} from './index';
import {crossing} from '../journey/motion';
import {worldCamera} from '../journey/world';
import {layout as islands} from '../landscape/layout';
import {footsteps} from '../engine/footlights';
import {catalog} from '../landscape/catalog';

// Export a read-only sample of the same choreography the visitor sees.
export function record(live:Cast){
  const cast=live.fork();
  const screen=referenceScreen;
  const rate=30;
  const frames=[];
  for(let i=0;i<=Math.ceil(end*rate/1000);i++){
    const ms=Math.min(Math.round(i*1000/rate),end);
    const f=sample(screen,ms,ms,false,[0,0]);
    if(ms>=release){
      f.road={...crossing(f,true),native:true};
      f.view=worldCamera(f,f.road);
    }
    layout(cast,f);
    const finale=f.finale.rise?{...f.finale,cubeY:f.cubeY,cubeSize:f.cubeSize}:undefined;
    frames.push({
      ms,view:f.view,finale,lantern:f.lantern,star:f.star,light:f.light,
      road:f.road,actors:Object.fromEntries(cast.poses),
    });
  }
  return {
    screen,rate,direction,islands,effects:footsteps(walkerScale(screen)),
    landmarks:catalog.map(({id,parent,pivot,begin,end,along})=>({id,parent,pivot,begin,end,along})),
    cues:{hello,release,landing,departure,overlook,end},frames,
  };
}
