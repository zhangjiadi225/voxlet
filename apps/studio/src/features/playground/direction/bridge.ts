import type { VoxletCamera } from '@voxlet/web';
import paths from '../../../../art/featured/lamp.json';
import { framing } from '../../../playback/framing';
import { ease, flare, glow, gold, ice, pulse, seed, stroke, turn, white, type Pen } from './light';

// Integral of the velocity ramp in the courier's three running strides (382
// voxels per 1005 artwork units). The foot and the paving share this clock.
export function stride(t: number) {
  const elapsed = t-.48;
  const remaining = 2.24-elapsed;
  const ramp = (e: number) => {
    const x = Math.max(0,e/.32);
    return .32*x**3*(1-x/2);
  };
  const seconds = elapsed<.32 ? ramp(elapsed) : remaining<.32 ? 1.92-ramp(remaining) : elapsed-.16;
  return seconds/1.92*2700*382/1005;
}

export const lift = (t: number) => ease(t,.93,1.56)*(1-ease(t,4.52,5.2));

function lampAt(clip: string, elapsed: number) {
  const {durationMs,track} = paths[clip as keyof typeof paths] ?? paths.idle;
  const u = Math.min(track.length-1,Math.max(0,elapsed*1000/durationMs*(track.length-1)));
  const i = Math.min(track.length-2, Math.floor(u));
  return track[i].map((v,k)=>v+(track[i+1][k]-v)*(u-i));
}

export function bridge(c: Pen, camera: VoxletCamera, t: number, x: number, z: number, clip: string, elapsed: number) {
  const { project } = framing(camera);
  const [foot,bottom] = project([x,-97,0]);
  const flight = clip==='fly' ? lift(elapsed) : 0;
  const running = clip==='glance' ? ease(elapsed,.48,.8)*(1-ease(elapsed,2.4,2.72)) : 0;
  const hue = '#80baff';
  c.save();
  c.translate(foot,-bottom);
  c.scale(1,.13);
  glow(c,0,0,.46,hue,.36*(1-flight));
  c.restore();
  // Tiles, rails and their star-shaped joints stay fixed in world space.
  for (const y of [-239,-218,32,80]) {
    c.beginPath();
    for (const i of [-1,1]) {
      const [a,b]=project([x+1000*i,y,0]);
      c.lineTo(a,-b);
    }
    stroke(c,hue,.00163,.38);
  }
  const first = Math.floor(x/103)-9;
  for (let i=first;i<first+20;i++) {
    const [a,b]=project([103*i,-239,0]);
    const [d,e]=project([103*i,80,0]);
    c.beginPath();
    c.moveTo(a,-b);
    c.lineTo(d,-e);
    stroke(c,hue,.001,.19);
    flare(c,a,-b,.057,gold,.41+.51*pulse(a,foot,.087));
  }

  for(let i=1;i<=176;i++){
    const a=(seed(i)*2.2+2.2-x*.00028+t*.009)%2.2-1.08;
    const b=.55-(seed(i+7)+t*(.014+.02*seed(i+27)))%1.1;
    const k = .34+.35*Math.sin(t*1.61+i);
    if(i%9===0) flare(c,a,b,.031,i%3?ice:gold,k);
    else {
      c.fillStyle=i%2===0?white:ice;
      c.globalAlpha=Math.abs(k);
      const d=.001+.003*seed(i+27);
      c.fillRect(a,b,d,d);
    }
  }

  // Meteor shower sweeps down in counterpoint to take-off.
  if(flight+running>0) {
    for(let i=1;i<=44;i++) {
      const a = (seed(i*29)+t*(.26+seed(i*3)*.86))%1;
      const u = seed(i*7)*2.7-.52-a;
      const v = seed(i*31)*1.01-.65+a*.41*flight;
      const hue = i%4===0 ? '#ff9642' : '#86cdff';
      const k = Math.sin(a*Math.PI)*(flight+.51*running)*ease(Math.abs(u),.12,.42);
      glow(c,u,v,.018,hue,k*.62);
      c.beginPath();
      c.moveTo(u,v);
      c.lineTo(u+.064,v-.026*flight);
      stroke(c,hue,.00195,k*.79);
      c.lineTo(u+.24,v-.098*flight);
      stroke(c,hue,.00132,k*.36);
    }
  }
  const [lx,ly,lz] = lampAt(clip,elapsed);
  const [u,v] = project([lx+x,ly,lz+z]);
  const power = .38 + .32*(clip==='lantern' ? 1:0) + .11*Math.sin(t*4.712);
  glow(c,u,-v,84/camera.ortho_height_voxels,'#ff9422',power);
  for(let j=0;j<25;j++) {
    const a=(j*.398+t*.93)%1;
    const [dx,dy,dz]=lampAt(clip,elapsed-a*.47);
    const [sx,sy]=project([x+dx+29*Math.sin(j*44+a*6)-a*(running*243+flight*102),dy,z+dz+86*a]);
    const k=Math.sin(a*Math.PI);
    glow(c,sx,-sy,.011,'#ffaf30',k*.91);
  }
  if(clip==='lantern' || clip==='celebrate'){
    const beat = clip==='lantern' ? 1.8 : 1.37;
    const strength = pulse(elapsed,beat,.48);
    for(let i=0;i<64;i++) {
      const a=i*turn/64;
      const r=(1+Math.cos(5*a)*.27)*.152*ease(elapsed,beat-.86,beat+.47);
      const x1=u+r*Math.sin(a), y1=-v-r*Math.cos(a);
      glow(c,x1,y1,.018,gold,strength);
    }
    flare(c,u,-v,.36,gold,pulse(elapsed,beat-.31,.24));
  }
}
