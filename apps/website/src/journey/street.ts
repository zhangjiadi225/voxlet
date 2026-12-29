import { flatBrush, type LightBrush } from '../engine/brush';
import { direction, ease, mix, type Frame } from '../story/shots';
import type { Crossing } from './motion';
import { probeSteps } from '../dragon/timing';
import { random } from './random';

import {canvas,local,origin,type Cast} from '../stage/parts';

// Paint in world units once. The resulting tiles are shared among the
// bridge instances, with an individual transform for every occurrence.
function prop(batch: LightBrush, left: number, top: number, scale: number, alpha = 1) {
  return {
    rect(color: number, x: number, y: number, w: number, h: number, opacity = 1) {
      batch.rect(left + (x + w / 2) * scale, top + (y + h / 2) * scale,
        w * scale, h * scale, { color, depth: .98, alpha: alpha * opacity });
    },
    halo(x: number, y: number, radius: number, color: number, opacity: number) {
      batch.ellipse(left + x * scale, top + y * scale, radius * scale, radius * scale,
        { color, depth: .98, alpha: alpha * opacity * direction.light, falloff: 1.9 });
    },
  };
}
type Prop = ReturnType<typeof prop>;

// Generate the clusters from each stone's world index. Pausing, seeking or
// changing the screen size leaves the arrangement of the flowers intact.
function garden(c: Prop, i: number, growth: number) {
  if (!growth) return;
  const seed = random(i + 500);
  const count = Math.floor(4 + 9 * seed);
  for (let j = 0; j < count; j++) {
    const r = random(33 * i + j);
    const x = random(15 * i + 770 + j) * 8;
    const high = growth * (.5 + r * r * (2 + 5 * seed));
    const y = -high - 2;
    c.rect(0x142443, x - .2, y, .68, high);
    c.rect(0x336470, x, y, .32, high * .9);
    c.rect(0x4d897c, x + .27, y + high * .28, .48, .48);
    c.rect(0xbba96a, x, y, .48, .28);
    if (r > .76 && growth > .46) {
      const size = (.28 + .58 * seed) * growth;
      c.rect(i % 4 ? 0xf26c42 : 0x859bee, x - size * .5, y - size, size * 1.9, size);
      c.rect(0xffe8a0, x, y - 1.35 * size, size * .84, size * .83);
      c.halo(x, y, 2.4, 0xff7f26, .42);
    }
  }
}

// The underside materialises in smaller, delayed pieces. Leave gaps between
// ledges so the last few particles are still visible beneath the bridge.
function stone(c: Prop, i: number, rise: number, heat: number, growth: number) {
  const n = random(i + 481);
  const depth = 3.5 + (1 + Math.cos(i * .69)) * 2.5 + 3 * n;
  c.rect(0x0c1532, 0, 2, 8.1, depth);
  for (let j = 0; j < 4; j++) {
    const r = random(i * 4 + j);
    const x = j * 2;
    const y = 2.8 + (1 - rise) * (r + .1) * 13;
    const len = depth + r * (3 + 6 * n);
    c.rect(0x0c112c, x, y, 2.09, len);
    c.rect(r < .45 ? 0x1a2045 : 0x21264b, x, y, 1.88, len * .83);
    c.rect(0x39416c, x, y, .6, len * .61);
    c.rect(0x596086, x, y, 1.6, 1 + r);
    if (r > .72) {
      c.rect(0x133445, x, 2.2, 1.6, len * growth);
      c.rect(0x286154, x, 2, .76, len * growth * .86);
      c.rect(0x517467, x + .49, 2 + len * growth * .65, .94, .57);
    }
    if (r < .34) c.rect(0xfdb176, x + .36, y + 4, .45, .79, .78);
  }
  c.rect(0x131533, 0, -2.4, 8.04, 6.1);
  c.rect(0x373561, 0, 1.48, 7.91, 1.64);
  c.rect(0x84505a, .14, 1.75, 7.61, .84);
  c.rect(0xffb059, .14, 1.74, 7.65, .32, .48 + heat * .52);
  c.rect(0x505274, 0, -2.4, 7.92, 3.94);
  for (let j = 0; j < 4; j++) {
    const r = random(13 * i + j);
    const top = -2.4 + j * .99;
    const cut = .8 + r * 5;
    c.rect(r < .34 ? 0x797298 : 0x675c81, 0, top, cut, .93);
    c.rect(r < .67 ? 0x9b7a88 : 0x716886, cut + .1, top, 7.9 - cut, .93);
    c.rect(0xffcf87, r * 3, top, 3 + r * 1.8, .2, .36 + heat * .6);
    c.rect(0xfff2b5, .14 + r * 5.6, top + .14, .4 + r * 1.5, .34, .38 + heat);
  }
  c.rect(0xffd581, 0, -2.53, 7.85, .24);
  c.rect(0xffac49, 0, 1.35, 7.86, .23);
  if (heat > 0) {
    c.rect(0xffb24b, 0, -2.4, 7.94, 4.2, heat * .67);
    c.rect(0xffeda2, 0, -.53, 7.7, .85, heat * .94);
    c.halo(4, 0, 12, 0xff8225, heat * .68);
  }
}

// The stem extends first. The glass and the roof assemble at their own
// proportions once the pole is almost up, then the wick catches.
function lantern(c: Prop, lift: number, scale: number) {
  const ink = 0x0d112c;
  const h = 29 * lift;
  c.rect(ink, -2.7, -1.2, 5.4, 1.6);
  c.rect(ink, -1.14, -h, 2.28, h);
  c.rect(0x444575, -.46, -h, .48, h);
  c.rect(0xbd7157, .58, -h, .29, h);
  for (const y of [-h, -h + 1.4, -4, -2.3]) {
    if (y < -h || y > -1) continue;
    c.rect(ink, -1.88, y, 3.76, 1.1);
    c.rect(0xe59351, -.82, y, 2.56, .33);
  }
  c.halo(0, -h, 7, 0xffbf57, 1 - lift);
  if (lift < .62) return;
  const glass = ease(.62, .9, lift);
  const lit = ease(.82, 1, lift);
  const y = -h - 8.8;
  c.rect(ink, -3.86, y, 7.72, 8.8, glass);
  c.rect(0x773844, -3.14, y + .2, 6.28, 7.8, glass);
  c.rect(0xff9438, -2.88, y + .4, 5.76, 7.4, lit);
  c.rect(0xffe380, -2.47, y + 1.1, 4.94, 6.5, lit);
  c.rect(0xfff5c4, -1.24, y + 2.1, 2.48, 4.8, lit);
  for (const x of [-2.2, 1.9]) c.rect(0x713f32, x, y, .3, 8, glass);
  c.rect(0xffbe56, -3.52, y + 8.2, 7.04, .28, glass);
  for (let i = 0; i < 6; i++) {
    const width = 5.6 - i * .82;
    const alpha = ease(.6 + .04 * i, .8 + .04 * i, lift);
    c.rect(i % 2 ? 0x222847 : ink, -width, y - i * .86, width * 2, .91, alpha);
    c.rect(0xf5974e, width - 1.36, y - i * .86, 1.36, .34, alpha);
  }
  c.rect(0xffae51, -5.54, y + .62, 11.08, .38, glass);
  c.rect(0xffdb78, -.73, y - 5.8, 1.46, 1.55, lit);
  c.halo(0, y + 4, 17, 0xff822a, .71 * lit);
  c.halo(0, y + 4, 8, 0xffcb62, .41 * lit);
  c.halo(0, -2, 15 / scale, 0xffae52, .48 * lit);
}

const unit=6;
const code=(i:number)=>i<0?'west_'+(-i):String(i);
const alias=(id:string,i:number)=>i===0?id:id+'_'+code(i);
// A lower, wider tracking shot exposes both approaches to the bridge.
const first=-60,last=202;
export function bridge(cast:Cast){
  const variations=(plant:boolean)=>Array.from({length:12},(_,i)=>
    canvas(84,228,c=>{
      const pen=prop(flatBrush(c),18,84,unit);
      if(plant)garden(pen,i+1,1);else stone(pen,i+1,1,0,1);
    }));
  cast.section='桥上灯柱';
  cast.add('post','花灯',canvas(216,408,c=>lantern(prop(flatBrush(c),108,306,unit),1,1)),[108,306]);
  for(let i=1;i<36;i++)cast.instance('post_'+i,'post','花灯 '+i);
  for(const plant of [true,false]){
    const id=plant?'sprig':'stone';
    const title=plant?'花草':'桥面';
    cast.section=plant?'路边花草':'悬桥石板';
    cast.add(id,title+' 0',variations(plant),[18,84]);
    for(let i=first;i<=last;i++)if(i)cast.instance(alias(id,i),id,title+' '+i);
  }
}
export function pave(cast:Cast,f:Frame,a:Crossing){
  const { x, ground, travel, scale } = a;
  if (a.bloom <= 0 || ground > f.height + 12 * scale) return;
  const front = Math.max(8, (a.edge - x) / scale + travel);
  const back = 16+ease(470,1380,a.age) * (x / scale + 30);
  const start = Math.max(first,Math.floor((travel - x / scale) / 8) - 2);
  const fall = Math.max(8, (f.height - ground) / scale);
  for(let i=start;i<front/8 && i<=last;i++){
    const mid=i*8+4;
    const gap=i<0?back+mid:front-mid;
    const r=random(79*i+630);
    const rise=i===-1||i===0?a.bloom:i===-2||i===1?ease(-1330,-730,a.sinceLanding):
      ease(0,Math.min(5+Math.abs(i)*1.3,15)/direction.road,gap+r*2);
    if(!rise)continue;
    const left=x+(i*8-travel)*scale;
    const y=ground+(1-rise)**1.4*(fall+5+r*10)*scale;
    const frame=Math.floor(r*12);
    const slab=cast.put(alias('stone',i),local(origin,left,y,0,scale*rise/unit,frame));
    const growth=ease(4,19,gap)*rise;
    const wind=Math.sin(f.time/532+i)*2+9*Math.exp(-((mid-travel)**2)/200)*a.intensity;
    cast.put(alias('sprig',i),local(slab,0,0,wind,growth*direction.grass,frame));
    const index=(i+6)/direction.spacing+2;
    if(Number.isInteger(index)&&index>=0&&index<36){
      const size=ease(12,45,gap)*direction.lantern;
      cast.put(alias('post',index),local(slab,0,-13,0,size));
    }
  }
}
export function impact(batch:LightBrush,a:Crossing){
  const {x,ground,scale}=a;
  const impact=(1-ease(0,.24,a.phase%.5))*a.intensity;
  const [near,far]=probeSteps;
  const pulse=a.clip==='probe'?Math.max(0,1-Math.abs(a.age-near[1])/160,1-Math.abs(a.age-far[1])/160):
    a.clip==='land'?Math.max(0,1-Math.abs(a.sinceLanding)/210):0;
  if(pulse||impact){
    const contact=x+scale*(impact?6:a.age<0?0:a.age<far[0]?2:6);
    const strength=Math.max(pulse,impact)*direction.light;
    batch.ellipse(contact,ground,scale*17,scale*4,{color:0xff9e3c,alpha:strength*.7,falloff:2});
    for(let i=0;i<28;i++){
      const angle=2*Math.PI*i/28;
      const u=pulse?1-pulse:Math.min(1,a.phase%.5/.24);
      const r=(4+u*12)*scale;
      const s=.34*scale;
      batch.rect(contact+r*Math.cos(angle),ground+r*.15*Math.sin(angle),s,s,{color:0xffdb7d,alpha:strength*.71});
    }
  }
  batch.ellipse(x, ground, 14 * scale, 1.7 * scale,
    { color: 0x0a0823, depth: .97, alpha: .82 * a.bloom, falloff: 1.7 });
  // First contact sends a pulse down the leading edge of the sole.
  if (impact > 0) {
    const foot = x + (10 - a.step * (a.phase % .5)) * scale;
    batch.ellipse(foot, ground, 11 * scale, 1.45 * scale,
      { color: 0xffcd74, depth: .96, alpha: .87 * impact * direction.light, falloff: 1.6 });
  }
}
