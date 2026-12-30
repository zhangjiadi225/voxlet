import type { LightBrush } from '../engine/brush';
import { clamp, direction, ease, mix, type View } from '../story/shots';
import { growth, poses } from '../landscape/layout';
import { fragmentStep, noise, type Fragment } from '../landscape/geometry';
import { catalog } from '../landscape/catalog';

const depth=.995;
export function flights(samples:Record<string,Fragment[]>) {
  return catalog.map(asset=>{
    const points=samples[asset.id];
    if(!points?.length)throw Error('缺少远景粒子 · '+asset.id);
    const pieces=points.map(([x,y,rgb,threshold,shade],i)=>{
      const seed=noise(i*fragmentStep(asset)+asset.pivot[0]);
      const cool=asset.id==='falls' || shade && seed<.76;
      return {x,y,rgb,rank:threshold/255,seed,ember:cool?0x93e4ff:seed>.65?0xffeec2:0xffbd64};
    });
    return {id:asset.id,pieces};
  });
}

export function assemble(batch: LightBrush, view: View, progress: number, power: number, time: number, models: ReturnType<typeof flights>) {
  for(const {id,pieces} of models){
    const a=poses.get(id)!;
    const water=id==='falls';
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
    for(const p of pieces){
      const {seed,ember}=p;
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
