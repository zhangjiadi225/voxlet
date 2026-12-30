import type { VoxletStageHandle, VoxletParticleMotion, VoxletCamera } from '@voxlet/web';
import { type Spirit, type Age, perches, spirits, placement } from '../../../registries/featured/bestiary.ts';
import { onBank } from '../../../registries/featured/qingqiu.ts';
import { framing } from '../../../playback/framing.ts';
import { ease, flare, glow, pulse, ramp, seed, turn, type Pen } from './light.ts';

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
export function ember(c:Pen,engine:VoxletStageHandle,view:VoxletCamera,s:Spirit,actor:Age,t:number,alpha:number,hit=0) {
  if(alpha<.02)return;
  const pose=engine.getActorPose(actor);
  if(!pose.ok)return;
  const spark=pose.bones.find(b=>b.id==='spark');
  if(!spark)return;
  const [x,y]=framing(view).project(spark.world);
  const h=view.ortho_height_voxels;
  const color=s.colors[actor==='cub'?0:1];
  glow(c,x,-y,(8+hit*20+1.25*Math.sin(t*5))/h,color,(.25+.5*hit)*alpha);
  if(hit>.06) flare(c,x,-y,26/h,color,hit*.76);
  for(let i=0;i<22;i++){
    const q=(t*(.44+.45*seed(i))+seed(i+3))%1;
    const k=.08+.14*seed(i+7);
    const a=turn*seed(i-34)+t*1.48;
    c.fillStyle=i%3?color:'#fff8d9';
    c.globalAlpha=alpha*Math.sin(q*Math.PI);
    c.fillRect(x+q*(5+9*hit)*Math.sin(a)/h,-y-q*(7+4*Math.cos(a))/h,k/h,k/h);
  }
}

export function lakeLight(c:Pen,view:VoxletCamera,t:number,form:(id:string)=>number) {
  const {project}=framing(view);
  const h=view.ortho_height_voxels;
  for(let i=0;i<spirits.length;i++){
    const s=spirits[i];
    const [u,v,d]=perches[s.id], f=form(s.id);
    const [x,y]=project(onBank(u,v-45,d));
    const hit=pulse(f,.54,.15);
    const hue=s.colors[Number(f>.5)];
    glow(c,x,-y,(8+12*hit)/h,hue,.126+.058*Math.sin(t*3+i)+.76*hit);
    if(hit>.025)flare(c,x,-y,22/h,hue,.68*hit);
    for(let k=0;k<16;k++){
      const n=71*i+k;
      const a=turn*seed(n+9)+t*.8;
      const q=(t*(.24+seed(n)*.64)+seed(n+1))%1;
      const r=(7+7*seed(n+13)+hit*5)/h;
      const px=x+Math.sin(a)*r, py=-y+(.29-q)*r;
      const life=Math.sin(q*Math.PI);
      c.fillStyle=hue;
      c.globalAlpha=(.52+.4*hit)*life;
      const size=(.09+seed(n+4)*.17)/h;
      c.fillRect(px,py,size,size);
      if(k%3===1)glow(c,px,py,.92/h,hue,.46*life);
    }
  }
}

export function processionTime(t:number,i:number) {
  // The front centre fox starts the wave, then both banks, then the sky.
  const onset=[1.32,3.6,3.05,5.97,10.7,6.77,5.15,12.2,9.31,7.4][i];
  return ramp(t,onset,onset+2.43);
}
