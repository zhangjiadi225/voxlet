import { exposureIndex, exposures } from '../dragon/frames';
import { duration, prep, ramp, type Clip } from '../dragon/timing';
import { runner } from '../dragon/study/runner';
import { travel } from '../dragon/study/gait';
import { clamp, contact, contacts, dark, ease, exitAt, lastStep, leap, mix, stepMs, turnAt, type Frame } from '../story/shots';

const stride=travel/runner.unit;
const toeOff=duration.run*.31;
export type Flight=ReturnType<typeof ascent>;

// A single projection handles the window, all six steps and the exit.
// The camera follows the climb. In her local frame adjacent stones are
// always a half stride apart, even when the screen is very narrow.
function ascent(f:Frame,native:boolean){
  const {ms:t,width:w,height:h,portrait}=f;
  const [u,v]=f.sill!;
  const size=Math.min(h/326,w/191);
  const startX=Math.min(w*(portrait?.653:.6),u-w*.108);
  const startY=Math.min(v-h*.071,h*.576);
  const lastX=w*(portrait?.179:.151);
  const lastY=Math.max(h*(portrait?.246:.268),size*76);
  const run=t-contact;
  const count=contacts.length-1;
  const half=stride/2;
  const speed=half*size/stepMs;
  const q=clamp(run/stepMs,0,count);
  const lead=ease(0,count,q);
  const pan=(startX-lastX-count*half*size)*lead;
  const trackX=startX-half*size*q-pan;
  const trackY=mix(startY,lastY,q/count);
  const lift=Math.min((startY-lastY)/count,size*6);
  const n=Math.floor(q);
  const level=n+ease(toeOff/stepMs,1,q-n);
  const age=t-lastStep;
  const push=clamp((age-toeOff)/(exitAt-lastStep-toeOff));
  const pads=contacts.map((at,i)=>{
    const age=t-at;
    const load=ease(0,68,age)*(1-ease(68,toeOff,age));
    const appear=ease(-385,-95,age);
    return {age,load,size,lift:appear,solid:appear*(1-ease(202,313,age)),x:trackX+(q-i-.32)*half*size,
      y:trackY+(q-i)*lift+size*(load*(i===count?3.2:1.5)+9*(1-appear))};
  });
  // The leap begins behind the real sill. Ease the spatial scale, but
  // meet the first stone with the exact horizontal velocity of the run.
  const jump=clamp((t-leap)/(contact-leap));
  let x:number,feet:number,scale=size;
  let clip:Clip='run',phase:number;
  if(t<contact){
    clip='start';
    phase=t<leap?prep*clamp((t-leap+260)/260):
      prep+mix(ramp*jump,ramp-(contact-t),jump*jump);
    const atWindow=Math.min(f.view.scale*2.84,h/83);
    scale=mix(atWindow,size,ease(0,.88,jump));
    const rise=Math.min(h*.156,Math.max(0,(v+startY)*.5-70*scale));
    const depth=62*atWindow*(1-ease(turnAt-48,leap-104,t));
    x=mix(u,startX,ease(0,1,jump))+speed*(contact-leap)*jump*jump*(1-jump);
    feet=mix(v,startY,jump)-4*jump*(1-jump)*rise+depth;
  }else{
    // Continue through the final support, then stretch the airborne
    // part of this stride. Her trailing scarf clears the left edge too.
    phase=age<toeOff?run%duration.run:stepMs+toeOff+54*(1-Math.exp(-(age-toeOff)/54));
    const after=Math.max(0,age);
    x=trackX-speed*after-(lastX+size*46-speed*(exitAt-lastStep))*push*push;
    feet=trackY+(q-level)*lift+pads[n].load*size*(n===count?3.2:1.5)
      -(lastY+size*8)*push*(1.53-.53*push);
  }
  const exposure=exposureIndex(clip,phase);
  const clipTime=native?Math.min(duration[clip]-1,Math.round(phase)):exposures[exposure].ms;
  if(!native&&run>=0&&age<toeOff)x+=speed*(phase-clipTime);
  return {x,feet,scale,clip,clipTime,exposure,pads,push};
}

export function across(f:Frame,native:boolean){
  if(!f.sill||f.ms<turnAt||f.ms>=dark)return;
  return ascent(f,native);
}
