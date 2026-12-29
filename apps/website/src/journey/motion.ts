import { exposureIndex, exposures } from '../dragon/frames';
import { rhythm, travel as stride } from '../dragon/study/gait';
import { duration, type Clip } from '../dragon/timing';
import { runner } from '../dragon/study/runner';
import { arrival, bridgeStart, direction, clamp, ease, landing, mix, cycles, runMs, type Frame } from '../story/shots';

// A contact is always time zero. Unfold the last swing in the air, then
// meet the first running frame at exactly one millisecond per millisecond.
function pace(age:number,native:boolean,breath:number){
  const run=age*direction.strideRate;
  const lap=Math.floor(run/duration.run);
  const total=(cycles+.5)*stride;
  let clip:Clip, time:number, base:number;
  if(run<0){
    clip='run';
    time=duration.run+Math.max(-306,run*.17-100*(1-Math.exp(run*.0083)));
    base=0;
  }else if(lap<cycles){
    clip=lap===3?'glance':'run';
    time=run-lap*duration.run;base=lap*stride;
  }else if(run<runMs){
    clip='stop';time=run-runMs+duration.stop;base=total-stride/2;
  }else{
    clip='rest';time=(run-runMs+breath+duration.rest)%duration.rest;base=total;
  }
  const exposure=exposureIndex(clip,time);
  const clipTime=native?Math.min(duration[clip]-1,Math.round(time)):exposures[exposure].ms;
  const beat=rhythm(clip,clipTime);
  const distance=run<0?0:base+beat.distance;
  return {clip,clipTime,exposure,travel:distance/runner.unit,progress:clamp(distance/total),
    phase:beat.phase,intensity:beat.intensity,step:stride/runner.unit,run};
}

export function crossing(f:Frame,native:boolean,breath=0){
  const {width:w,height:h,portrait,walkMs:age,finale:{wide,rise}}=f;
  const walk=pace(age,native,breath);
  const start=bridgeStart(f);
  const bloom=ease(-1140,-410,age);
  const pan=ease(0,1740,walk.run);
  const scale=start.scale*mix(1,.91,pan)*mix(1,portrait?.81:.76,wide)*mix(1,direction.finalScale,rise);
  const cushion=ease(0,84,age)*(1-ease(84,286,age));
  const ground=start.ground+scale*1.7*cushion+h*(-.025*pan-.044*wide+(portrait?.104:.116)*rise);
  const speed=walk.step*start.scale*direction.strideRate/duration.run;
  // Start with a stationary slab. The camera takes over from the boot
  // gradually, leaving the first support motionless at touchdown.
  const distance=w*.061;
  const follow=clamp(age*speed/(2*distance));
  const origin=mix(start.x+distance*follow*(2-follow),w*(portrait?.356:.365),wide);
  const span=landing-arrival;
  const t=clamp(1+age/span);
  const behind=start.x+start.scale*32;
  // Match the incoming tangent to the tracking camera. The first
  // visible edge of the scarf and the very last heel strike share a clock.
  const x=origin-behind*(1-ease(0,1,t))+t*(1-t)*(.7*behind*(1-t)-speed*span*t);
  const drop=ground-h*(portrait?.31:.365);
  // Start arresting the drop as she unfolds her legs. The support
  // then sinks with her weight, never independently of the sole.
  const brake=Math.max(0,-age)*ease(-230,0,age)*h*.00055;
  const feet=ground-drop*(1-t*t)-h*.054*Math.sin(Math.PI*t)+brake;
  // The first slab is waiting for her, then the advancing lip stays
  // ahead of the supporting boot as the camera follows to the right.
  const ahead=mix(30,Math.max(44,w*.32/start.scale),ease(0,1040,walk.run));
  const edge=mix(origin+scale*ahead,w+scale*42,ease(runMs-1750,runMs-240,walk.run));
  return {...walk,posts:[] as [number,number,number][],x,origin,ground,feet,scale,edge,bloom,age};
}
export type Crossing=ReturnType<typeof crossing>;
