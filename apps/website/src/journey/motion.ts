import { exposureIndex, exposures } from '../dragon/frames';
import { rhythm, probeTravel, travel as stride } from '../dragon/study/gait';
import { duration, settleMs, type Clip } from '../dragon/timing';
import { runner } from '../dragon/study/runner';
import { direction, clamp, ease, descentMs, gatherMs, mix, cycles, runMs, release, probeMs, walkerScale, type Frame } from '../story/shots';

// The root motion drives both the road and the growth of the islands.
// A look up replaces exactly one stride, including its contact velocities.
function pace(age:number,native:boolean){
  const run=(age-probeMs)*direction.strideRate;
  const lap=Math.floor((run-duration.start)/duration.run);
  const total=probeTravel+(cycles+1)*stride;
  let clip:Clip, time:number, base:number;
  if(age<0){
    clip='land';time=Math.max(0,age+duration.land);base=0;
  }else if(age<probeMs){
    clip='probe';time=age;base=0;
  }else if(run<duration.start){
    clip='start';time=run;base=probeTravel;
  }else if(lap<cycles){
    clip=lap===7||lap===11?'glance':'run';
    time=run-duration.start-lap*duration.run;base=probeTravel+(.5+lap)*stride;
  }else if(run<runMs){
    clip='stop';time=run-runMs+duration.stop;base=total-stride/2;
  }else{
    clip='rest';time=(run-runMs)%duration.rest;base=total;
  }
  const exposure=exposureIndex(clip,time);
  const clipTime=native?Math.round(time):exposures[exposure].ms;
  const beat=rhythm(clip,clipTime);
  const distance=base+beat.distance;
  return {clip,clipTime,exposure,travel:distance/runner.unit,progress:distance/total,
    phase:beat.phase,intensity:beat.intensity,step:stride/runner.unit,run};
}

export function crossing(f:Frame,native:boolean){
  const {width:w,height:h,portrait,walkMs:age,position:p}=f;
  const walk=pace(age,native);
  const gather=clamp((f.ms-release)/gatherMs);
  // Anchor effects to contact, independent of the duration of the recovery.
  const sinceLanding=age+settleMs;
  const dawn=ease(-descentMs,170,sinceLanding);
  const seed=ease(-descentMs,-1510,sinceLanding);
  const bloom=ease(-1620,-1060,sinceLanding);
  const arrival=ease(-1260,-65,sinceLanding);
  const turn=ease(3.03,3.9,p);
  const pan=ease(0,1450,walk.run)*(1-ease(runMs-1300,runMs,walk.run));
  const wide=walkerScale(f);
  const pull=ease(-1310*direction.pull,180,sinceLanding);
  const close=(portrait?1.31:1.46)*direction.finalScale;
  const scale=wide*mix(1.08,1,pull)*mix(1,portrait?.94:.84,pan)*mix(1,.62,turn)*mix(1,close,f.finale.rise);
  const x=w*mix(mix(portrait?.46:.395,.51,walk.progress),portrait?.53:.515+.035*f.finale.rise,turn);
  // Keep the runner below the skyline, clear of the portrait controls.
  const baseline=direction.bridgeY-(portrait?.065:0);
  const ground=h*(baseline-.012*pan+.031*turn+(portrait?.012:-.022)*f.finale.rise);
  const feet=ground-8*scale*(1-ease(-300,0,sinceLanding));
  const ahead=mix(16+12*ease(10,150,age)+9*ease(490,580,age),
    Math.max(27,.34*w/wide),ease(810,1070,age));
  const edge=mix(x+scale*ahead,w+36*scale,ease(runMs-1080,runMs,walk.run));
  const rear=p>=3.43;
  return {...walk,rear,gather,dawn,arrival,x,ground,feet,scale,edge,seed,bloom,age,sinceLanding,turn};
}
export type Crossing=ReturnType<typeof crossing>;
