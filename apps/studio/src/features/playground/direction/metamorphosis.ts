import type { VoxletEffectTrack, VoxletStageHandle, VoxletParticleMotion, VoxletCamera, VoxletEffects, VoxletObservedFrame } from '@voxlet/web';
import { type Spirit, type Age, perches, spirits, placement } from '../../../registries/featured/bestiary.ts';
import { onBank } from '../../../registries/featured/qingqiu.ts';
import { framing } from '../../../playback/framing.ts';
import { dot, ease, flare, glow, hex, pulse, ramp, seed, turn } from './light.ts';

// The shader clocks are not interchangeable. For example, eclipse closes
// at .615 while wind has already dispersed by .50 and ripple moves one way.
const span:Record<VoxletParticleMotion,[number,number,number]>={
  wind:[.166,.5,.73], sand:[.13,.493,.56], eclipse:[.172,.618,.91],
  transit:[.078,.312,.64], levitate:[.14,.794,.63], breathe:[.14,.753,.64],
  scan:[.09,.476,.6], ripple:[.07,.578,.67],
};

export function presence(engine:VoxletStageHandle, actor_id:string, value:number) {
  engine.sendPacket({cmd:'setAgentParam',actor_id,name:'presence',value});
}

// A reversible clock. During the last grains the noise threshold removes
// the remaining coat, then releases the effect on the two clean key poses.
export function disperse(engine:VoxletStageHandle,actor_id:string,motion:VoxletParticleMotion,away:number) {
  const [begin,end,dissolve]=span[motion];
  const progress=away<=0||away>=1?0:begin+(end-begin)*away;
  // Visibility below one selects the culled surface path. Keep the full
  // sample set for motions which carry their own opacity envelope.
  const native=motion==='wind'||motion==='eclipse'||motion==='scan';
  presence(engine,actor_id,native ? Number(away<1) : 1-ease(away,dissolve,1));
  engine.sendPacket({cmd:'setActorParticles',actor_id,motion,progress});
}

export function groupPose(engine:VoxletStageHandle,s:Spirit,f:number) {
  disperse(engine,s.id+'_cub',s.motion,ramp(f,0,.55));
  const actor_id=s.id+'_guardian';
  presence(engine,actor_id,ease(f,.46,.886));
  engine.sendPacket({cmd:'setAgentParam',actor_id,name:'unfurl',value:ramp(f,.478,1)});
}

export function spiritAt(view:VoxletCamera,x:number,y:number) {
  const {project}=framing(view);
  const near=spirits.map(s=>{
    const [u,v,depth,w]=perches[s.id];
    const [a,b]=project(onBank(u,v-84,depth));
    const d=Math.hypot((a-x)*340/w,(b-y)*1.29)*view.ortho_height_voxels;
    return {s,d};
  }).sort((a,b)=>a.d-b.d);
  return near[0].d<17.4?near[0].s:undefined;
}

export function ageAt(view:VoxletCamera,s:Spirit,x:number,y:number) {
  const {project}=framing(view);
  for(const age of ['cub','guardian'] as const) {
    const {u,v,width,height}=placement(s,age);
    const [a,b]=project(onBank(u,v-height/2));
    const h=view.ortho_height_voxels;
    if(Math.abs(a-x)*h<width/20+1.1 && Math.abs(b-y)*h<height/20+1.1) return age;
  }
}

// Short-lived sparks sit at named joints on the moving animals. These
// accents never take ownership of the surfaces or replace the native pass.
export function ember(fx:VoxletEffects,frame:VoxletObservedFrame,view:VoxletCamera,s:Spirit,actor:Age,t:number,alpha:number,hit=0) {
  if(alpha<.02)return;
  const spark=frame.actors.find(a=>a.id===actor)?.bones.find(b=>b.id==='spark');
  if(!spark)return;
  const [x,y]=framing(view).project(spark.position);
  const h=view.ortho_height_voxels;
  const color=hex(s.colors[actor==='cub'?0:1]);
  glow(fx,x,-y,(8+hit*20+1.25*Math.sin(t*5))/h,color,(.25+.5*hit)*alpha);
  if(hit>.06) flare(fx,x,-y,26/h,color,hit*.76);
  for(let i=0;i<22;i++){
    const q=(t*(.44+.45*seed(i))+seed(i+3))%1;
    const k=.08+.14*seed(i+7);
    const a=turn*seed(i-34)+t*1.48;
    dot(fx,x+q*(5+9*hit)*Math.sin(a)/h,-y-q*(7+4*Math.cos(a))/h,k/h,i%3?color:0xfff8d9,alpha*Math.sin(q*Math.PI));
  }
}

export function lakeLight(fx:VoxletEffects,view:VoxletCamera,t:number,form:(id:string)=>number) {
  const {project}=framing(view);
  const h=view.ortho_height_voxels;
  for(let i=0;i<spirits.length;i++){
    const s=spirits[i];
    const [u,v,d]=perches[s.id], f=form(s.id);
    const [x,y]=project(onBank(u,v-45,d));
    const hit=pulse(f,.54,.15);
    const hue=hex(s.colors[Number(f>.5)]);
    glow(fx,x,-y,(8+12*hit)/h,hue,.126+.058*Math.sin(t*3+i)+.76*hit);
    if(hit>.025)flare(fx,x,-y,22/h,hue,.68*hit);
    for(let k=0;k<16;k++){
      const n=71*i+k;
      const a=turn*seed(n+9)+t*.8;
      const q=(t*(.24+seed(n)*.64)+seed(n+1))%1;
      const r=(7+7*seed(n+13)+hit*5)/h;
      const px=x+Math.sin(a)*r, py=-y+(.29-q)*r;
      const life=Math.sin(q*Math.PI);
      const size=(.09+seed(n+4)*.17)/h;
      dot(fx,px,py,size,hue,(.52+.4*hit)*life);
      if(k%3===1)glow(fx,px,py,.92/h,hue,.46*life);
    }
  }
}

// The front centre fox starts the wave, then both banks, then the sky.
const onsets=[1.32,3.6,3.05,5.97,10.7,6.77,5.15,12.2,9.31,7.4];
export function processionTime(t:number,i:number) {
  const onset=onsets[i];
  return ramp(t,onset,onset+2.43);
}

// Bind to both solved skeletons. Every lane starts on the young animal and
// settles on the adult, including when either actor moves during the handoff.
export function transfer(s: Spirit, grouped: boolean, durationMs: number, reverse = false): VoxletEffectTrack {
  const bone = s.id === 'jiuwei' ? 'flame' : 'spark';
  const joint = (age: Age) => ({ actor: (grouped ? s.id + '_' : '') + age, bone });
  const from = reverse ? 1 : 0;
  const arc = grouped ? 2.8 : 11.7;
  return {
    at: joint(reverse ? 'guardian' : 'cub'), color: hex(s.colors[from]), alpha: grouped ? .66 : .55,
    durationMs, fadeInMs: Math.round(durationMs * .21), fadeOutMs: Math.round(durationMs * .26),
    effect: {
      kind: 'field', count: grouped ? 42 : 112, seed: 71 * spirits.indexOf(s),
      to: joint(reverse ? 'cub' : 'guardian'), endColor: hex(s.colors[1 - from]),
      size: grouped ? 1.5 : 2.2, endSize: .9, material: 'disc', glow: .46,
      release: .023, stagger: .37, curve: [0, 0, arc], ease: 'smooth',
      wind: [reverse ? -2 : 2, 0, 0], turbulence: .12 * arc, spread: .64 * arc,
    },
  };
}

export function evolutionTracks(spirit: string | undefined): VoxletEffectTrack[] {
  if (spirit === 'lake') return spirits.map((s, i) => ({
    ...transfer(s, true, 1710), delayMs: Math.round((onsets[i] + .12) * 1000),
  }));
  const s = spirits.find(s => s.id === spirit) ?? spirits[0];
  return [{...transfer(s, false, 1850), delayMs: 2280}, {...transfer(s, false, 1510, true), delayMs: 11060}];
}
