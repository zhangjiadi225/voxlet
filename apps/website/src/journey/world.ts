import type { LightBrush } from '../engine/brush';
import { direction, dolly, ease, mix, type Frame } from '../story/shots';
import { train } from '../landscape/layout';
import { atmosphere } from '../stage/air';
import type { Cast } from '../stage/parts';
import { assemble } from './islands';
import type { Landscape } from '../landscape';
import type { Crossing } from './motion';

type Brush = CanvasRenderingContext2D;
function rect(c: Brush, color: string, x: number, y: number, w: number, h: number) {
  c.fillStyle = color;
  c.fillRect(x, y, w, h);
}
export function worldCamera(f:Frame,a:Crossing){
  const {width:w,height:h}=f;
  // The same camera projects the landing sites and the airborne fragments.
  // A narrow frame follows the old town first and reaches the falls later.
  // Keep the skyline independent of the runner's framing.
  const wide = Math.min(w*2.25,Math.max(w*1.025,h*1.32))*direction.islandZoom;
  const pan = ease(.08, .94, a.progress);
  const view = dolly({
    scale: wide / 1672,
    x: (w - wide) * mix(.09, f.portrait ? .956 : .91, pan),
    y: (h - wide * 941 / 1672) * (f.portrait ? .24 : .19) - h * .067 * (1 - ease(.12, .53, a.progress)),
  }, f.view, ease(3, 3.57, f.position));
  return view;
}

export function sky(c:Brush,f:Frame,a:Crossing,landscape:Landscape,cast:Cast){
  const {width:w,height:h}=f;
  if(!a.dawn){
    rect(c,'#000',0,0,w,h);
    return;
  }
  const view=worldCamera(f,a);
  const progress = mix(a.progress ** (1 / direction.worldPace), 1, ease(3, 3.42, f.position));
  f.view=view;
  train(progress,direction.train);
  const mist = 1 - ease(3, 3.62, f.position);
  const {rise}=f.finale;
  c.save();
  c.globalAlpha = a.dawn;
  if (progress > 0) {
    c.save();
    c.translate(view.x, view.y);
    c.scale(view.scale, view.scale);
    landscape.render(c, progress);
    c.globalAlpha = 1;
    if (f.portrait) {
      const edge = c.createLinearGradient(0, 0, 0, 941);
      edge.addColorStop(0, 'transparent');
      edge.addColorStop(.12, 'black');
      edge.addColorStop(.84, 'black');
      edge.addColorStop(1, 'transparent');
      c.globalCompositeOperation = 'destination-in';
      c.fillStyle = edge;
      c.fillRect(0, 0, 1672, 941);
    }
    c.restore();
  }
  c.globalCompositeOperation = 'destination-over';
  if(rise){
    const tile=cast.sources.get('horizon')!.tiles[0];
    const scale=Math.max(w/tile.width,h/tile.height)*direction.horizonZoom;
    c.globalAlpha=rise;
    atmosphere(c,cast,'horizon',(w-tile.width*scale)/2,(h-tile.height*scale)/2,
      tile.width*scale,tile.height*scale);
    c.globalAlpha=1;
  }
  atmosphere(c,cast,'night',0,0,w,h);
  c.globalAlpha = 1;
  rect(c, '#000', 0, 0, w, h);
  c.globalCompositeOperation = 'source-over';
  c.globalAlpha = a.dawn * mist;
  atmosphere(c,cast,'haze',0,0,w,h);
  atmosphere(c,cast,'dawn',w*.68,a.ground,h*1.1,h*1.1);
  atmosphere(c,cast,'shade',a.x,a.ground-29*a.scale,85*a.scale,85*a.scale);
  const time=f.reduced?0:f.time;
  if(rise){
    c.globalAlpha=rise*.81;
    atmosphere(c,cast,'dawn',w*.5,h*.93,w*.84,h*1.15);
  }
  c.globalAlpha=(.46+.54*mist+.36*rise)*a.dawn;
  const drift=w*.12*a.progress;
  atmosphere(c,cast,'stars',-drift,-6+5*Math.sin(time/1870),w*1.15,h+12);
  c.restore();
  if (progress > 0 && !f.reduced) {
    const strength = a.dawn * ease(0, .034, progress);
    return (batch: LightBrush) => assemble(batch, view, progress, strength, time, landscape.models);
  }
}
