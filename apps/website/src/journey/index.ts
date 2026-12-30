import * as wasm from '#voxlet-engine';
import { createVoxletCompositor } from '@voxlet/web/runtime';
import { uploadSky } from '../stage/air';
import { frameSkipped } from '../story/assets';
import { duration } from '../dragon/timing';
import { clamp, direction, ease, end, overlook, worldAt, type Frame } from '../story/shots';
import { stamp } from '../engine/beacon';
import {impact} from './street';
import type { LightBrush } from '../engine/brush';
import { crossing, type Crossing } from './motion';
import { sky } from './world';
import { random } from './random';
import type { Cast } from '../stage/parts';
import type { Landscape } from '../landscape';

export type Road = Crossing & { assemble?: (batch: LightBrush) => void };

export async function street(canvas: HTMLCanvasElement, landscape: Landscape, cast: Cast) {
  const c = await createVoxletCompositor(canvas, wasm);
  try { uploadSky(c, cast); } catch (error) { c.free(); throw error; }
  let heldAt=0,breath=0;
  function paint(f: Frame, density: number): Road | undefined {
    const {width:w,height:h}=f;
    // The page can wait at the links for any length of time. Keep
    // breathing, then unwind only the residual phase during a rewind.
    if(f.ms===end&&!f.reduced){
      heldAt ||= f.time;
      breath=(f.time-heldAt)%duration.rest;
    }else{
      heldAt=0;
      if(f.ms<=overlook||f.reduced)breath=0;
      if(breath>duration.rest/2)breath-=duration.rest;
    }
    canvas.hidden=f.ms<worldAt;
    if(canvas.hidden)return;
    if(canvas.width!==Math.round(w*density)||canvas.height!==Math.round(h*density)){
      canvas.width=Math.round(w*density);
      canvas.height=Math.round(h*density);
    }
    const a=crossing(f,breath*ease(overlook,end,f.ms));
    c.frame(w, h);
    const assemble=sky(c,f,a,landscape,cast);
    if (!c.draw()) throw frameSkipped;
    return {...a,assemble};
  }
  return { paint, close: () => c.free() };
}

export function embers(batch: LightBrush, f: Frame, a: Road) {
  const { scale, ground } = a;
  const power = direction.light;
  const gold = f.drawing?.tint??0xffbc5b;
  if(a.age<0){
    // Narrow the shadow onto the landing strip before the boot arrives.
    const k=ease(-420,0,a.age);
    const x=clamp(a.x,a.origin-4*scale,a.origin);
    batch.ellipse(x,ground,scale*(18-4*k),scale*(3.1-1.4*k),
      {color:0x0a0823,depth:.97,alpha:.82*k,falloff:1.7});
  }
  if(f.drawing?.custom)for(const [x,y,size] of a.posts){
    batch.ellipse(x,y,size*2,size*2,{color:gold,alpha:.63,falloff:2});
    stamp(batch,f.drawing,x,y,size);
  }
  a.assemble?.(batch);
  if(a.age>=0)impact(batch,a);
  const pass=ease(.5,.615,a.progress)*(1-ease(.615,.72,a.progress))*direction.train;
  if(pass)batch.ellipse(a.x+scale*3,ground-43*scale,scale*24,scale*33,
    {color:0xffbc67,alpha:.39*pass*power,falloff:1.6});

  if (f.reduced||a.edge>=f.width+22*scale) return;
  for (let i = 0; i < direction.sparks * a.bloom; i++) {
    const seed = random(i + 533);
    const u = (random(i + 923) + f.time * (.00038 + seed * .00023)) % 1;
    const radius = (.2 + .92 * seed ** 5) * scale;
    const px = a.edge + (seed * 22 - 22 - u * 6 + Math.sin(u * 6 + i) * 5) * scale;
    const y = ground + (1 - u) ** 2 * (f.height - ground + 9 * scale) - 17 * scale * u;
    batch.rect(px, y, radius, radius, { color: i % 4 ? gold : 0xbce4ff, alpha: Math.sin(u * Math.PI) * power * a.bloom, rotation: u * 4 });
  }
}
