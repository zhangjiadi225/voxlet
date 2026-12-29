import type { VoxletEntitySource, VoxletTrsKey } from '@voxlet/web-full/runtime';
import { leg, mix, rad, rhythm, tau, type Beat } from './gait';
import { duration, type Clip } from '../timing';
import { runner } from './runner';

type Tracks = Record<string,{kind:'trs';keys:VoxletTrsKey[]}>;
const pivots = new Map(runner.parts.map(part=>[part[0],part]));

function armPose({phase,intensity:w,breath,anticipate,settle}:Beat){
  const step=tau*(phase-.914);
  const swing=w*Math.cos(step);
  const rebound=w*Math.sin(step*2);
  // Pitch the chest about the pelvis. Let it lead the push-off, recover
  // over the support foot and ease upright as she brakes. Hip positions
  // and boot targets stay in world space throughout the change.
  const drive=1.6*w*Math.sin(step*2-.35);
  const roll=mix(-15,13,w)+anticipate*13-settle*4+1.3*swing+drive+.8*breath;
  const sleeve=mix(-50,-30,w)+42*swing-3*anticipate;
  const cuff=mix(-65,-71,w)+59*swing+7*rebound-5*anticipate;
  const palm=mix(-44,-51,w)+45*swing-2*breath;
  const handle=-18+16*w*Math.cos(step-.64)+3.5*rebound+2.4*breath-8*anticipate;
  return {step,swing,rebound,roll,sleeve,cuff,palm,handle};
}

// A live local joint correction rides on top of the same action sample.
// Seeking the next pose clears it, including on reverse or direct entry.
export function flightJoint(clip:Clip,ms:number,wind:number,look:number){
  if(!wind&&!look)return;
  const b=rhythm(clip,ms);
  const {step,roll}=armPose(b);
  const angle=wind?scarf(b,step)-roll+wind:nod(b,step)-roll+look;
  const theta=rad*angle*.5;
  const rotation_quat:[number,number,number,number]=[0,Math.sin(theta),0,Math.cos(theta)];
  return {bone_id:wind?'scarf':'head',rotation_quat};
}

function scarf(b:Beat,step:number){
  return -25*(1-b.intensity)+6*b.intensity*Math.sin(step*2-2)+2.8*b.breath;
}
function nod(b:Beat,step:number){
  const gaze=b.clip==='glance'?-8*Math.sin(b.u*Math.PI)**2:
    b.clip==='probe'?10*Math.sin(Math.PI*Math.min(1,b.u*1.65))**2:0;
  return gaze+mix(-8,1.25,b.intensity)+1.8*b.intensity*Math.sin(step*2-.75)+1.15*b.breath+3.2*b.anticipate;
}

// The baked sheet has no live skeleton. Follow its sampled hinge angles
// through the same pivots, in the drawing's own top-left coordinate system.
export function wickOffset(beat:Beat){
  const {roll,sleeve,cuff,palm,handle}=armPose(beat);
  let x=beat.rootX-runner.origin[0],y=beat.rootY-runner.origin[1];
  function link(id:string,angle:number){
    const [ ,parent,u,v]=pivots.get(id)!;
    const [ , ,a,b]=pivots.get(parent!)!;
    const sin=Math.sin(rad*angle),cos=Math.cos(rad*angle);
    x+=(u-a)*cos-(v-b)*sin;
    y+=(u-a)*sin+(v-b)*cos;
  }
  link('sleeve',roll);
  link('cuff',sleeve);
  link('hand',cuff);
  link('handle',palm);
  link('wick',handle);
  return [x/runner.unit,y/runner.unit] as const;
}

// Motion is laid out in screen-facing degrees. Store only parent-local
// tracks in Voxlet. The parent transform carries each attached child.
function sample(tracks:Tracks,b:Beat){
  const {ms,rootX,rootY,intensity:w,breath,anticipate}=b;
  const {step,swing,rebound,roll,sleeve,cuff,palm,handle}=armPose(b);
  const joint=(id:string,angle:number,dx=0,dy=0)=>{
    const track=tracks[id]??={kind:'trs',keys:[]};
    const theta=.5*rad*angle;
    track.keys.push({ms,rotation_quat:[0,Math.sin(theta),0,Math.cos(theta)],
      translation:[dx/runner.unit,0,-dy/runner.unit],scale:[1,1,1]});
  };
  joint('body',roll,rootX-1167,rootY-503);
  for(const near of [true,false]){
    const side=near?'':'_far';
    const lower=leg(b,near);
    const [,,x,y]=pivots.get('trouser'+side)!;
    const off=lower.hipX-rootX;
    joint('trouser'+side,lower.thigh-roll,off*Math.cos(roll*rad)-(x-1167),-off*Math.sin(roll*rad)-(y-503));
    joint('leg'+side,lower.shin-lower.thigh);
    joint('boot'+side,lower.boot-lower.shin);
  }

  // The lamp stays in the near hand across the whole take. Its hinge
  // compensates the wrist rotation, then lags behind the shoulder.
  joint('sleeve',sleeve-roll);
  joint('cuff',cuff-sleeve);
  joint('hand',palm-cuff);
  joint('handle',handle-palm);
  const rear=mix(29,41,w)-41*swing+5*anticipate;
  const fore=mix(97,58,w)-52*swing+4*rebound;
  joint('sleeve_far',rear-roll);
  joint('cuff_far',fore-rear);
  joint('hand_far',.66*fore-fore);
  joint('bag',-3+6*w*Math.sin(step*2-.78)+4*swing+1.4*breath);

  const tilt=nod(b,step);
  joint('head',tilt-roll,0,2*rebound);
  joint('ear',-3.1*rebound+.8*breath);
  for(const [suffix,shift] of [['near',0],['far',1.16]] as const){
    const fly=w*Math.sin(step*2-1-shift);
    joint('plait_'+suffix,(-24-10*shift)*(1-w)+6*fly+2*breath-tilt);
    joint('bow_'+suffix,11*w*Math.sin(step*2-2-shift)+4.1*breath-4*anticipate);
  }
  joint('ribbon',-29*(1-w)+6*w*Math.sin(step*2-1.33)-roll+2*breath);
  joint('scarf',scarf(b,step)-roll);
  joint('scarf_tip',9*w*Math.sin(step*2-2.3)+3*breath);
  joint('stream',-38*(1-w)+7*w*Math.sin(step*2-.44)-roll+3.15*breath);
  joint('tail',-7*(1-w)+3.8*w*Math.sin(step*2-.64)+2.5*breath-roll);
  joint('tail_curve',-38*(1-w)+5*w*Math.sin(step*2-1.36)+3.1*breath);
  joint('tail_tip',-35*(1-w)+7.2*w*Math.sin(step*2-2.19)+4*breath);
}

function action(clip:Clip){
  const tracks:Tracks={};
  const length=duration[clip];
  for(let ms=0;ms<=length;ms+=clip==='rest'?80:10)sample(tracks,rhythm(clip,ms));
  return {beats_ms:[0,length],looped:clip==='rest'||clip==='run',representation_tracks:{street:tracks}};
}

export function locomotion(): VoxletEntitySource['actions'] {
  return Object.fromEntries((Object.keys(duration) as Clip[]).map(clip=>[clip,action(clip)]));
}
