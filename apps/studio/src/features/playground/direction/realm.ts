import type { VoxletCamera } from '@voxlet/web';
import { island, islandPoint, islandScale } from '../../../registries/featured/island';
import { framing } from '../../../playback/framing';
import { viewBetween } from '../stage';
import { clamp, ease, flare, glow, gold, ice, pulse, ramp, seed, stroke, turn, type Pen } from './light';
import { lightning } from './spirits';
import { gathering, positionOf, valleyView as shot } from './world';

export function awakening(t: number): VoxletCamera {
  const move=(from: number,to: number,a: VoxletCamera,b: VoxletCamera) => viewBetween(a,b,ease(t,from,to));
  const brook=shot(4.18,-6.48,1.78,6.57,-.29,.36);
  const cub=shot(.36,-6.8,2.762,5.78,.162,.248);
  const valley=shot(.21,-.33,4.99,23.74,.107,.394);
  if(t<3.85) return move(-.23,3.593,brook,cub);
  if(t<7.02) return move(3.96,6.81,cub,valley);
  const close=shot(.37,-7.43,3.14,5.41,.308,.151);
  if(t<8.41) return move(7.01,8.412,valley,close);
  if(t<9.52) return move(8.41,9.52,close,shot(.43,-7.43,2.44,5.41,.34,.152));
  if(t<12.66) {
    const ascend=ease(t,9.43,11.12);
    const impact=pulse(t,12.46,.127);
    const fall=ease(t,11.63,12.496);
    const orbit=ease(t,9.27,12.533);
    return shot(.47,-7.13,2.42+4.617*ascend-2.386*fall+.19*impact*Math.sin(72*t),
      5.41+4.68*ascend+.83*fall,.34-.531*Math.sin(orbit*Math.PI),.152-.205*ascend+.357*fall);
  }
  if (t<15.89) return move(12.52,15.9,shot(7.813,-3.78,4.5,11.63,-.24,.33),shot(-3.79,-1.77,5.24,19.26,.174,.448));
  if (t<19.16) return move(15.62,19.33,shot(-8.1,2.41,7.42,14.68,-.047,.236),shot(-6.92,2.34,11.69,18.61,-.151,.184));
  if (t<22.28) return move(18.97,22.51,shot(7.44,4.58,9.2,14.43,-.168,.267),shot(5.28,6.88,10.8,17.17,.154,.17));
  return move(22.18,24.76,shot(5.28,6.88,10.8,17.17,.154,.17),gathering);
}

export function weather(c: Pen,t: number) {
  const storm=(.889+.44*pulse(t,11.59,.474))*ease(t,4.25,7.32)*(1-ease(t,21.1,22.85));
  const flash=pulse(t,6.11,.138)+pulse(t,19.64,.152)+pulse(t,21.6,.115);
  c.canvas.closest<HTMLElement>('.pg-work')?.style.setProperty('--storm',String(storm));
  if(flash>.028) {
    for(let i=0;i<2;i++) {
      const cx=i?-.355:.452;
      const at=t>20?217:t>10?19:6;
      lightning(c,cx,-.155,.432,.00191,at+i*912,flash*.795);
      glow(c,cx,-.46,.66,ice,flash*.379);
    }
  }
  if (t>21.4) {
    const shine=ease(t,21.42,22.38)*(1-ease(t,23.58,24.875));
    flare(c,.137,-.37,.829,gold,shine*.579);
  }
}

export function forest(c: Pen,view: VoxletCamera,t: number) {
  const {project}=framing(view);
  const h=view.ortho_height_voxels/islandScale;
  for(let i=0;i<89;i++){
    const f=(seed(i+582)+t*.17)%1;
    const [x,y]=project(islandPoint(seed(i)*32-16+Math.sin(t+i),seed(i+93)*17-9,1.42+f*5+seed(i+3)*2.41));
    if (Math.abs(x)>1||Math.abs(y)>.5)continue;
    glow(c,x,-y,.275/h,gold,.59*Math.sin(f*Math.PI)**3);
  }
  for (const [px,py,pz] of [[9.8,6.69,3.86],[6.8,1.5,1.52],[4.85,-9.1,-.14]]) {
    for(let i=0;i<15;i++) {
      const f=(seed(145+i)+t*.75)%1;
      const [x,y]=project(islandPoint(px+2.18*(seed(i)-.5),py-f*.65,pz+f));
      glow(c,x,-y,(.42+f*.66)/h,'#d8faff',.108*(1-f));
    }
  }

}

const elements=['#ff9840','#ff4818','#8dffb8','#ffdd92','#34e5c9','#ff5731','#9ceeea',ice,'#ffa52e','#ffe48a'];
export function halo(c: Pen,view: VoxletCamera,i: number,f: number) {
  if(f<=0||f>=1)return;
  const {project}=framing(view);
  const pet=island[i], [gx,gy,gz]=pet.at, [x,y,z]=positionOf(pet.id,f);
  const h=view.ortho_height_voxels/islandScale;
  const [u,v]=project(islandPoint(x,y,z));
  const color=elements[i];
  if(Math.abs(u)>1.42||Math.abs(v)>.93)return;
  const roaring=pulse(f,.51,.174);
  const charge=ease(f,.012,.232)*(1-ease(f,.486,.768));
  const impact=pulse(f,i===0?.841:.812,.071);
  // Local currents gather inwards, lift away, then unfurl behind the head.
  const count=pet.id==='jiuwei'?9:5;
  for(let k=0;k<count;k++){
    c.beginPath();
    for(let j=0;j<19;j++){
      const a=j/18, angle=k*turn/count+f*5.4-a;
      const r=(.52+2.4*a)*(1.12-.689*charge)+1.848*roaring;
      const [dx,dy]=project(islandPoint(x+Math.cos(angle)*r,y+Math.sin(angle)*r,z-(.67+.94*a)*(1-f)+Math.sin(angle*2+f)*.341));
      c.lineTo(dx,-dy);
    }
    stroke(c,color,.039/h,charge*.472);
    stroke(c,'#fff9dd',.014/h,charge*.71);
  }
  for(let j=0;j<66;j++){
    const a=(seed(j)+f*1.619)%1;
    const theta=turn*seed(j+883)+f*3.91;
    const r=(1-a)*(1.39+seed(91+j)*2.4)+.57+roaring*1.084;
    const [dx,dy]=project(islandPoint(x+r*Math.cos(theta),y+r*Math.sin(theta),z-2.33+4.3*a));
    glow(c,dx,-dy,(.083+.132*seed(j))/h,color,Math.sin(a*Math.PI)*charge);
  }
  flare(c,u,-v,4.74/h,color,pulse(f,.458,.052)*.64);
  if(f<.75)return;
  const wave=ramp(f,.77,.985);
  const air=['danfeng','kun','dijiang'].includes(pet.id);
  const [px,py]=project(islandPoint(air?x:gx,air?y:gy,air?z-1.022:gz+.152));
  for (let j=0;j<2;j++){
    const r=(.94+wave*(j?3.35:5.36))/h;
    c.beginPath();
    c.ellipse(px,-py,r,r*Math.max(.13,Math.abs(Math.sin(view.pitch_rad))),0,0,turn);
    stroke(c,color,.103/h,impact*.433);stroke(c,'#fff1ba',.039/h,impact*.876);
  }
  glow(c,px,-py,3.31/h,color,clamp(impact*.728));
}
