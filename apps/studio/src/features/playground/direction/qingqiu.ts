import type { VoxletCamera, VoxletEffects, VoxletStageHandle, VoxletObservedFrame } from '@voxlet/web';
import { onBank, plumeStart, qingqiuCamera } from '../../../registries/featured/qingqiu.ts';
import { framing } from '../../../playback/framing.ts';
import { viewBetween } from '../stage.ts';
import { dot, ease, flare, glow, gold, hex, ice, pulse, ramp, seed, turn, type Ink } from './light.ts';

import { placement, portrait, spirits, type Spirit } from '../../../registries/featured/bestiary.ts';
import { ember, disperse, presence, groupPose, lakeLight, processionTime } from './metamorphosis.ts';
type Point = VoxletCamera['target'];

const shot=(u:number,v:number,h:number,yaw:number,pitch=.115): VoxletCamera =>
  ({target:onBank(u,v),yaw_rad:yaw,pitch_rad:pitch,ortho_height_voxels:h});

// Match the two bells across the wind, then open the frame for the tails.
// At the second push-in the left bank is clear for the younger self to return.
export const encounterSeconds = 16;
export function encounterView(t: number,s:Spirit) {
  const fox=s.id==='jiuwei';
  const {face:[u,v]}=placement(s,'guardian');
  const {u:x,v:ground,height}=placement(s,'cub');
  const y=ground-height*.5;
  const push=fox?shot(390,609,34.4,.054):shot(x+24,y,Math.max(height*.117,39),.04);
  const gust=shot((x+u)/2,(v+y)/2,Math.max(49,Math.abs(v-y)/10+31),.015);
  const rise=fox?shot(792,514,60,-.072,.12):shot(u+86,v+16,61,-.072);
  const mark=fox?shot(746,447,48,-.135,.105):shot(u+48,v,46,-.11);
  const lift=shot(1097,411,94,.112,.151);
  const glance=shot((x+u)/2+6,(v+y)/2,Math.max(60,Math.abs(v-y)/10+37),-.053,.127);
  const move=(from:number,to:number,a:VoxletCamera,b:VoxletCamera) => viewBetween(a,b,ease(t,from,to));
  if(t<2.23) return move(-.14,2.23,fox?shot(324,610,43.5,-.15):portrait(s,'cub'),push);
  if(t<3.59) return move(2.23,3.59,push,gust);
  if(t<4.77) return move(3.59,4.77,gust,rise);
  if(t<5.65) return move(4.77,5.65,rise,mark);
  if(t<7.32) return move(5.65,7.32,mark,lift);
  const turn=shot(1070,410,93,-.093,.122);
  if(t<9.95) return move(7.32,9.95,lift,turn);
  if(t<11.85) return move(9.95,11.85,turn,glance);
  return move(13.55,15.78,glance,qingqiuCamera);
}

// Sample real sockets so breath, tilting ears, camera turns and scale all
// agree with the location of a flame. The host only adds radiance and sparks.
export function foxLight(fx: VoxletEffects, frame: VoxletObservedFrame, view: VoxletCamera, t: number,
  cub=1, guardian=1, fan=1) {
  const {project}=framing(view);
  const h=view.ortho_height_voxels;
  function sparks(p:Point, color:Ink, strength:number, phase:number, count:number) {
    const [x,v]=project(p);
    if(Math.abs(x)>1 || Math.abs(v)>.67) return;
    const y=-v;
    const col=hex(color);
    glow(fx,x,y,(8.5+.85*Math.sin(9*t+phase))/h,col,strength*.39);
    for (let n=0;n<count;n++) {
      const k=n+phase;
      const a=(t*(.43+seed(k+78)*.53)+seed(k*7))%1;
      const dx=(seed(k)-.5)*(3+11*a)+.87*Math.sin(t*6.1+k);
      const dy=a*(5+8*seed(k+93));
      const r=(.081+seed(k+2)*.19)/h;
      dot(fx,x+dx/h,y-dy/h,r,n%3===1?0xfff6ce:col,strength*Math.sin(Math.PI*a)**1.5);
    }
  }
  for(const actor of ['cub','guardian'] as const){
    const alpha=actor==='cub'?cub:guardian;
    if(alpha<=0) continue;
    const pose=frame.actors.find(a=>a.id===actor);
    if(!pose) continue;
    const socket=(key:string)=>pose.bones.find(b=>b.id===key)?.position;
    const flame=socket('flame');
    if(flame) sparks(flame,actor==='cub'?ice:gold,alpha,actor==='cub'?37:12,19);
    if(actor==='cub') {
      const pad=socket('pad');
      if(!flame || !pad) continue;
      // Use the same baked contact that flexes the pads and the flame.
      const contact=pose.resolvedParams?.find(p=>p.id==='touch')?.value ?? 0;
      const [x,y]=project(pad);
      glow(fx,x,-y,6/h,ice,contact*alpha*.44);
    } else {
      for(let i=0;i<9;i++){
        const p=socket('tip_'+i);
        if(!p)continue;
        const onset=plumeStart[i];
        const spark=pulse(fan,onset+.24,.067);
        const amount=(.24+.13*Math.sin(4*t+i)+.62*spark)*ease(fan,onset+.12,onset+.24);
        sparks(p,0xff762d,amount*alpha,i*26+101,13);
        const [x,y]=project(p);
        glow(fx,x,-y,19/h,0xff6521,spark*.54*alpha);
        if(spark>.056) {
          for(let j=0;j<19;j++){
            const age=(t*1.6+seed(i*53+j))%1;
            const a=seed(70*j+i)*turn;
            const radius=age*(3.8+seed(j)*8);
            const dx=x+radius*Math.cos(a)/h,dy=-y+radius*(Math.sin(a)-.31)/h;
            glow(fx,dx,dy,(.58+seed(j)*.41)/h,j%2?0xff8140:0xffb33e,spark*.87*(1-age));
          }
        }
      }
    }
  }
}

function crossing(fx: VoxletEffects, view: VoxletCamera, t:number,s:Spirit) {
  if(t<1.5 || t>5) return;
  const {project}=framing(view);
  const h=view.ortho_height_voxels;
  const {face:[u1,v1]}=placement(s,'guardian');
  const fox=s.id==='jiuwei';
  const from=fox?[497,578]:[443,568];
  const to=fox?[779,578]:[u1+32,v1+36];
  const path=(q:number,dx=0,dy=0)=>project(onBank(from[0]+(to[0]-from[0])*q+dx,
    from[1]+(to[1]-from[1])*q-117*Math.sin(q*Math.PI)+dy,-7));
  const transfer=ease(t,2.36,4.03);
  const pulseAtClaw=pulse(t,1.82,.16);
  const burn=pulse(t,3.61,.28);
  const [x,y]=path(transfer);
  const power=pulseAtClaw+burn+.91*pulse(t,2.4,.21)+.21*pulse(t,3.15,.51);
  const color0=hex(s.colors[0]), color1=hex(s.colors[1]);
  const color=t>=3.19?color1:color0;
  const [headX,headY]=project(onBank(372,577,-7));
  glow(fx,headX,-headY,28/h,color0,.94*pulse(t,2.414,.19));
  flare(fx,x,-y,24/h,color,power*.76);
  glow(fx,x,-y,21/h,color,power*.55);
  if (t>3.39) {
    // A second hotter beat catches the bell as the adult coat condenses.
    const [bx,by]=path(1);
    const flash=pulse(t,4.013,.273);
    glow(fx,bx,-by,46/h,color1,flash*.79);
    flare(fx,bx,-by,31/h,gold,flash*.69);
  }
  // Two curved ribbons follow the same wind as the native grains.
  for(let i=0;i<145;i++) {
    const a=(t*.79+seed(i+86))%1;
    const u=ease(t-a*.47,2.25,4.42);
    const angle=u*turn*1.26+i%2*Math.PI;
    const r=(36+43*seed(i+10))*Math.sin(Math.PI*u);
    const [px,py]=path(u,r*Math.sin(angle),r*Math.cos(angle));
    const w=(.6+2*seed(i+90))*.1/h;
    dot(fx,px,-py,w,i%4?0xfffada:color,Math.sin(Math.PI*a)*.83*Math.sin(Math.PI*u));
  }
}

export function encounter(fx:VoxletEffects,engine:VoxletStageHandle,last:number,t:number,s:Spirit) {
  const view=encounterView(t,s);
  engine.sendPacket({cmd:'setCamera',...view});
  const cub=ramp(t,2.31,3.66)*(1-ramp(t,11.06,12.57));
  const guardian=ease(t,3.54,4.54);
  const fan=ramp(t,5.43,8.45);
  if(t>2.31 && last<3.66) disperse(engine,'cub',s.motion,cub);
  if(t>11.06 && last<12.57) disperse(engine,'cub',s.id==='jiuwei'||s.motion==='scan'?'wind':'scan',cub);
  if(last<0 || (t>3.54 && last<4.54)) presence(engine,'guardian',guardian);
  if(last<0 || (t>5.43 && last<8.45)) {
    engine.sendPacket({cmd:'setAgentParam',actor_id:'guardian',name:'unfurl',value:fan});
    const [x,y]=framing(view).project(onBank(1150,372,3));
    glow(fx,x,-y,28/view.ortho_height_voxels,s.colors[1],pulse(t,6.57,.55)*.8);
  }
  // Finish the batch inside the presentation callback, once this frame's
  // animation, view drivers and joint transforms have been evaluated.
  return (frame: VoxletObservedFrame) => {
    const baby=1-ease(cub,.05,.43);
    if(s.id==='jiuwei')foxLight(fx,frame,view,t,baby,ease(guardian,.4,.95),fan);
    else {
      ember(fx,frame,view,s,'cub',t,baby,pulse(t,1.95,.24)+pulse(t,13.5,.29));
      ember(fx,frame,view,s,'guardian',t,guardian,pulse(t,5.53,.25)+pulse(t,7.29,.49));
    }
    crossing(fx,view,t,s);
    if(t>11){
      const [x,y]=framing(view).project(onBank(442,554,-4));
      flare(fx,x,-y,.31,s.colors[0],.82*pulse(t,12.07,.25)+.56*pulse(t,13.56,.19));
    }
    return fx;
  };
}

export function gatheringScene(fx:VoxletEffects,engine:VoxletStageHandle,last:number,t:number) {
  const low=shot(887,526,94,-.041,.127),mid=shot(894,478,101,.071,.136);
  const high=shot(880,387,101,-.069,.104);
  const view=t<3.6?viewBetween(low,mid,ease(t,0,3.6)):
    t<10.3 ?viewBetween(mid,high,ease(t,5.1,10.3)):
    viewBetween(high,qingqiuCamera,ease(t,12,15.27));
  engine.sendPacket({cmd:'setCamera',...view});
  for(const [i,s] of spirits.entries()) {
    const f=processionTime(t,i);
    if(processionTime(last,i)!==f)groupPose(engine,s,f);
  }
  lakeLight(fx,view,t,id=>processionTime(t,spirits.findIndex(s=>s.id===id)));
}
