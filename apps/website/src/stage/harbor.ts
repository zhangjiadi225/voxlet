import type { VoxletCompositor } from '@voxlet/web/runtime';
import { canvas, cut, local, type Cast, type Pose } from './parts';
import { clamp, ease, introMs, mix, type Frame, type Point } from '../story/shots';

// Fill the strips exposed by the moving sail and train with adjacent
// pixels sampled directly from the rendered harbor.
export function harborBacking(source:HTMLCanvasElement){
  return canvas(1672,941,c=>{
    c.drawImage(source,994,80,48,74,1048,80,48,74);
    c.save();
    c.clip(new Path2D('M209 784 L217 723 L418 701 L432 745 L272 788Z'));
    c.drawImage(source,428,644,171,79,207,698,226,99);
    for(let i=0;i<226;i++){
      const y=787-i*.227;
      c.drawImage(source,433+i%35,720-Math.floor(i%35*.23),1,43,207+i,y-16,1,43);
    }
    c.restore();
  });
}

// These clips are specific to the moving camera, not the source cutouts.
const paths={
  sail:'M8 36L24 11L37 36L42 36L35 41L27 68L17 42L5 36Z',
  city_train:'M10 87L11 34L17 29L40 28L200 6L218 8L219 42L63 86Z',
};
export function traffic(c: VoxletCompositor, cast: Cast, firstTexture: number) {
  // Clip the two source drawings once, keeping every edited animation cel.
  const layers = (['city_train', 'sail'] as const).map(id => {
    const frames = cast.sources.get(id)!.tiles.map(source => {
      const { width, height } = source;
      const texture = firstTexture++;
      c.upload(texture, cut(source, [0, 0, width, height], paths[id]));
      return { texture, width, height };
    });
    return { id, frames };
  });
  return () => {
    for (const { id, frames } of layers) {
      const actor = cast.poses.get(id);
      if (!actor) continue;
      const { texture, width, height } = frames[actor.frame];
      c.quad(actor.x, actor.y, width * actor.scale, height * actor.scale, {
        texture, angle: actor.angle * Math.PI / 180,
      });
      cast.poses.delete(id);
    }
  };
}

// A close framing can crop the boat completely. Preserve its place on
// the sky's waterline until the camera approaches the window.
export function sail(cast:Cast,base:Pose,f:Frame,approach:number){
  const {width:w,height:h,pointer,reduced}=f;
  const clock=reduced?0:f.time;
  const q=1-approach;
  const x=f.portrait?w*.51:clamp(base.x+1072*base.scale,.16*w,.86*w);
  const y=clamp(base.y+115*base.scale,Math.min(92,h*.21),.29*h);
  const offset=5*Math.sin(clock/1790)+(reduced?0:pointer[0]*3);
  const size=Math.max(.72,base.scale);
  const actor=cast.put('sail',local(base,
    mix(1072,(x-base.x)/base.scale,q)-24+offset,
    mix(115,(y-base.y)/base.scale,q)-35+1.1*Math.sin(clock/720),
    0,mix(1,size/base.scale,q)));
  if(actor.hidden)return;
  const p=local(actor,24,35);
  f.sail=[p.x,p.y];
}

export function rail(cast:Cast,root:Pose,f:Frame){
  const age=f.intro?.age??introMs;
  const dx=f.reduced?0:105*(1-ease(1120,3120,age));
  const actor=cast.put('city_train',local(root,207+dx,698-.229*dx));
  if(actor.hidden)return;
  const head=local(actor,31,69);
  f.train=[head.x,head.y];
}

export function windowLamp(base:Pose):Point{
  const bulb=local(base,0,54);
  return [bulb.x,bulb.y];
}
