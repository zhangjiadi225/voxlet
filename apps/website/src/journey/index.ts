import { direction, ease, mix, type Frame } from '../story/shots';
import {impact} from './street';
import type { LightBrush } from '../engine/brush';
import { crossing, type Crossing } from './motion';
import { sky } from './world';
import { random } from './random';
import type { Cast } from '../stage/parts';
import type { Landscape } from '../landscape';
import { dissolve } from './dissolve';

type Dissolve = ReturnType<typeof dissolve>;
export type Road = Crossing & { native: boolean; fragments?: Dissolve; assemble?: (batch: LightBrush) => void };

export function street(canvas:HTMLCanvasElement,cover:HTMLCanvasElement,landscape:Landscape,cast:Cast){
  const c=canvas.getContext('2d')!;
  const plate=cover.getContext('2d')!;
  let fragments:Dissolve|undefined;
  let key='';
  return (f:Frame,native:boolean,density:number,freeze:()=>HTMLCanvasElement):Road|undefined=>{
    const {width:w,height:h}=f;
    canvas.hidden=f.shot<3;
    cover.hidden=true;
    cover.style.zIndex='';
    if(canvas.hidden){
      fragments=undefined;
      return;
    }
    const next=[w,h,density,direction.cells].join('/');
    if(key!==next){
      canvas.width=cover.width=Math.round(w*density);
      canvas.height=cover.height=Math.round(h*density);
      for(const ctx of [c,plate])ctx.setTransform(canvas.width/w,0,0,canvas.height/h,0,0);
      fragments=undefined;
      key=next;
    }
    const a=crossing(f,native);
    c.clearRect(0,0,w,h);
    if(a.dawn)landscape.prepare();
    const assemble=sky(c,f,a,landscape,cast);
    if(a.gather<1){
      fragments??=dissolve(freeze(),f);
      if(a.gather<.51){
        cover.hidden=false;
        fragments.uncover(plate,a.gather);
      }
    }else fragments=undefined;
    return {...a,native,assemble,fragments};
  };
}

export function embers(batch: LightBrush, f: Frame, a: Road) {
  if (a.gather < 1) {
    a.fragments?.gather(batch, a.gather);
    return;
  }
  if (!a.dawn) return;
  const { scale, ground } = a;
  const power = direction.light;
  const gold = 0xffbc5b;
  a.assemble?.(batch);
  impact(batch,a);
  if(a.arrival>0&&a.arrival<1){
    const y=a.feet-58*scale*a.arrival;
    for(let i=0;i<110;i++){
      const k=(random(i)+f.time*.0014)%1;
      const r=scale*(.2+random(i+2)*.5);
      batch.rect(a.x+scale*(random(i+125)-.58)*(28+14*k),y-scale*14*k,r,r,
        {color:i%4?gold:0xffffe1,alpha:power*Math.sin(k*Math.PI)*Math.sin(a.arrival*Math.PI),rotation:k*2});
    }
  }
  const pass=ease(.5,.615,a.progress)*(1-ease(.615,.72,a.progress))*direction.train;
  if(pass)batch.ellipse(a.x+scale*3,ground-43*scale,scale*24,scale*33,
    {color:0xffbc67,alpha:.39*pass*power,falloff:1.6});

  if (f.reduced) return;
  if (a.seed > 0 && a.bloom < 1) {
    const offset=f.width*.5-a.x;
    const x=a.x+offset*(1-a.seed);
    const y=mix(f.height*.49,ground,a.seed);
    const size = Math.max(4, f.height * (.006 + .009 * a.seed));
    const strength = power * ease(0, .21, a.seed) * (1 - ease(.55, 1, a.bloom));
    batch.ellipse(x, y, size * 9, size * 9, { color: gold, alpha: .85 * strength, falloff: 2 });
    batch.ellipse(x, y, size * 3, size * 3, { color: 0xffad2b, alpha: strength, falloff: 1.6 });
    batch.rect(x, y, size, size, { color: 0xfff4cb, alpha: strength, rotation: (1 - a.seed) * 2.3 });
    for (let k = 1; k <= 4; k++) {
      const t = Math.max(0, a.seed - k * .056);
      const d = size * (.58 - k * .095);
      batch.rect(a.x + offset * (1-t), mix(f.height*.49,ground,t),
        d, d, { color: 0xffca64, alpha: strength * (1 - k * .16) });
    }
  }
  for (let i = 0; i < direction.sparks * a.bloom; i++) {
    const seed = random(i + 533);
    const u = (random(i + 923) + f.time * (.00038 + seed * .00023)) % 1;
    const radius = (.2 + .92 * seed ** 5) * scale;
    const px = a.edge + (seed * 22 - 22 - u * 6 + Math.sin(u * 6 + i) * 5) * scale;
    const y = ground + (1 - u) ** 2 * (f.height - ground + 9 * scale) - 17 * scale * u;
    batch.rect(px, y, radius, radius, { color: i % 4 ? gold : 0xbce4ff, alpha: Math.sin(u * Math.PI) * power, rotation: u * 4 });
  }
}
