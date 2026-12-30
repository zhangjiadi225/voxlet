import type { VoxletCompositor } from '@voxlet/web/runtime';
import { width, height } from '../landscape/geometry';
import { tide } from './tide';
import type { LightBrush } from '../engine/brush';
import { direction, dolly, ease, mix, worldAt, type Frame } from '../story/shots';
import { sailHome, train } from '../landscape/layout';
import { atmosphere } from '../stage/air';
import type { Cast } from '../stage/parts';
import { assemble } from './islands';
import type { Landscape } from '../landscape';
import type { Crossing } from './motion';

export function worldCamera(f:Frame,a:Crossing){
  const {width:w,height:h}=f;
  // Track to the right, then widen the same view to admit the sail.
  const wide=Math.min(w*2.22,Math.max(w*1.09,h*1.42))*direction.islandZoom;
  const pan=ease(0,1,a.progress);
  const track={
    scale:wide/1672,
    x:(w-wide)*mix(.01,f.portrait?.405:.79,pan),
    y:(h-wide*941/1672)*(f.portrait?.29:.38)-h*.071*(1-pan),
  };
  return dolly(track,f.view,f.finale.wide);
}

export function sky(c:VoxletCompositor,f:Frame,a:Crossing,landscape:Landscape,cast:Cast){
  const {width:w,height:h}=f;
  const view=worldCamera(f,a);
  const progress=a.progress**(1/direction.worldPace);
  f.view=view;
  train(progress,direction.train);
  sailHome(f.finale.home);
  const mist=1-f.finale.wide;
  const {rise}=f.finale;
  const sea = 1;
  if (progress > 0) {
    landscape.render(c, sea, progress);
    const { x, y, scale } = view;
    c.quad(x, y, width * scale, height * scale, { texture: sea });
    softenEdges(c, x, y, width * scale, height * scale, w, f.portrait);
  }
  if(rise){
    const tile=cast.sources.get('horizon')!.tiles[0];
    const scale=Math.max(w/tile.width,h/tile.height)*direction.horizonZoom;
    atmosphere(c,cast,'horizon',(w-tile.width*scale)/2,(h-tile.height*scale)/2,
      tile.width*scale,tile.height*scale,rise,'behind');
  }
  atmosphere(c,cast,'night',0,0,w,h,1,'behind');
  c.quad(0, 0, w, h, { color: 0, blend: 'behind' });
  atmosphere(c,cast,'haze',0,0,w,h,mist);
  atmosphere(c,cast,'dawn',w*.68,a.ground,h*1.1,h*1.1,mist);
  atmosphere(c,cast,'shade',a.x,a.feet-29*a.scale,85*a.scale,85*a.scale,mist*ease(-820,-200,a.age));
  const time=f.reduced?0:f.time;
  if(rise) atmosphere(c,cast,'dawn',w*.5,h*.93,w*.84,h*1.15,rise*.81);
  const drift=w*.12*a.progress;
  atmosphere(c,cast,'stars',-drift,-6+5*Math.sin(time/1870),w*1.15,h+12,.46+.54*mist+.36*rise);
  if(progress > 0)tide(c,sea,f);
  const reveal=ease(worldAt,worldAt+883,f.ms);
  if(reveal<1) revealSky(c, w, h, Math.max(1, Math.hypot(w,h)*.82*reveal));
  if (progress > 0 && !f.reduced) {
    const strength = ease(0, .034, progress);
    return (batch: LightBrush) => assemble(batch, view, progress, strength, time, landscape.fragments);
  }
}

// Apply the original four-stop edge masks to the landscape before placing
// the sky behind it. Each pair of ramps leaves the centre untouched.
function softenEdges(c: VoxletCompositor, x: number, y: number, w: number, h: number,
  viewport: number, portrait: boolean) {
  function fade(axis: 'u' | 'v', start: number) {
    return { blend: 'out', alpha: start, gradient: {
      axis, middle: 0, middleAlpha: .5, stop: .5, end: 0, endAlpha: 1 - start,
    } } as const;
  }
  if (x > 0 || x + w < viewport) {
    c.quad(x, y, w * .063, h, fade('u', 1));
    c.quad(x + w * .923, y, w * .077, h, fade('u', 0));
  }
  if (portrait) {
    c.quad(x, y, w, h * .12, fade('v', 1));
    c.quad(x, y + h * .84, w, h * .16, fade('v', 0));
  }
}

function revealSky(c: VoxletCompositor, w: number, h: number, radius: number) {
  const left = w / 2 - radius, top = h / 2 - radius;
  c.quad(left, top, 2 * radius, 2 * radius, { blend: 'in',
    gradient: { axis: 'radial', middle: 0, stop: .63, end: 0, endAlpha: 0 } });
  if (left > 0) {
    c.quad(0, 0, left, h, { blend: 'out' });
    c.quad(w - left, 0, left, h, { blend: 'out' });
  }
  if (top > 0) {
    c.quad(0, 0, w, top, { blend: 'out' });
    c.quad(0, h - top, w, top, { blend: 'out' });
  }
}
