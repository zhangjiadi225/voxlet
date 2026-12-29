import type { LightBrush } from '../engine/brush';
import { clamp, direction, ease, mix, type View } from '../story/shots';
import { growth, poses } from '../landscape/layout';
import { noise, type Model } from '../landscape/geometry';

const depth=.995;
function fragments(model:Model){
  const water=model.asset.id==='falls';
  // Every flying piece finishes on a point of its own actor, at that
  // point's reveal threshold. Replacing an actor also replaces its debris.
  const pieces=[];
  for(let i=0;i<model.dots.length;i+=model.asset.detail?19:7){
    const p=model.dots[i];
    const seed=noise(i+model.asset.pivot[0]);
    const cool=water || p.patch==='shade' && seed<.76;
    pieces.push({p,seed,ember:cool?0x93e4ff:seed>.65?0xffeec2:0xffbd64});
  }
  return pieces;
}
const flights=new WeakMap<Model,ReturnType<typeof fragments>>();

export function assemble(batch: LightBrush, view: View, progress: number, power: number, time: number, models: Model[]) {
  for(const model of models){
    const a=poses.get(model.asset.id)!;
    const water=model.asset.id==='falls';
    if(a.hidden || progress<a.begin-.132 || (!water && progress>a.end+.02)) continue;
    const x=view.x+a.x*view.scale, y=view.y+a.y*view.scale, scale=a.scale*view.scale;
    if(water && progress>a.begin) {
      const front=growth(a,progress);
      for (let i = 0; i < 28; i++) {
        const t = (time / 1280 + i * .618) % 1;
        const alpha = ease(0,.17,front-t*t)*Math.sin(t*Math.PI)*power*direction.light;
        batch.rect(x+scale*(1+9*Math.sin(i*7.87)+6*t), y+scale*(10+190*t*t),2.4*scale,(3+5*t)*scale,
          {color:0xa0faff,alpha,depth});
      }
    }
    if(progress>=1 || progress>a.end+.02)continue;
    let pieces=flights.get(model);
    if(!pieces)flights.set(model,pieces=fragments(model));
    for(const {p,seed,ember} of pieces){
      const at=mix(a.begin,a.end,p.rank);
      const remaining=at-progress;
      const flight=Math.min(at,.064+.068*seed);
      if(!flight || remaining<-.02 || remaining>flight)continue;
      const t=clamp(1-remaining/flight);
      const fall=(1-t)**2, wave=Math.sin(t*Math.PI);
      const bend=Math.sin(p.y*.027+p.x*.017+2.5*t);
      const reach=water?-Math.max(0,p.y):direction.rise*(111+239*seed**2);
      const u=x+scale*(p.x*(1-.53*fall)+(water?8:67)*wave*(seed-.5+bend*.6));
      const v=y+scale*(p.y+reach*fall);
      const size=scale*5*mix(.2+.4*seed,1,ease(.64,1,t));
      const alpha=power*ease(0,.24,t)*ease(-.02,0,remaining);
      const solid=ease(.68,1,t);
      if(solid>0)batch.rect(u,v,size,size,{color:p.rgb,alpha:alpha*solid,depth});
      const light=alpha*(1-.8*solid)*(.28+.72*seed)*direction.light;
      batch.rect(u,v,size,size,{color:ember,alpha:light,depth,rotation:wave*seed});
      if(seed>.93 || (p.rgb>>16)>190)
        batch.ellipse(u,v,size*5,size*5,{color:ember,alpha:light*.46,depth,falloff:2});
    }
  }
}
