import { tide } from './tide';
import type { LightBrush } from '../engine/brush';
import { direction, dolly, ease, mix, worldAt, type Frame } from '../story/shots';
import { sailHome, train } from '../landscape/layout';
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

export function sky(c:Brush,f:Frame,a:Crossing,landscape:Landscape,cast:Cast){
  const {width:w,height:h}=f;
  const view=worldCamera(f,a);
  const progress=a.progress**(1/direction.worldPace);
  f.view=view;
  train(progress,direction.train);
  sailHome(f.finale.home);
  const mist=1-f.finale.wide;
  const {rise}=f.finale;
  c.save();
  let sea:HTMLCanvasElement|undefined;
  if (progress > 0) {
    c.save();
    c.translate(view.x, view.y);
    c.scale(view.scale, view.scale);
    sea=landscape.render(c,progress,!!f.finale.wide);
    c.globalAlpha = 1;
    if(view.x>0||view.x+1672*view.scale<w){
      const side=c.createLinearGradient(0,0,1672,0);
      side.addColorStop(0,'transparent');
      side.addColorStop(.063,'black');
      side.addColorStop(.923,'black');
      side.addColorStop(1,'transparent');
      c.globalCompositeOperation='destination-in';
      c.fillStyle=side;
      c.fillRect(0,0,1672,941);
    }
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
  c.globalAlpha = mist;
  atmosphere(c,cast,'haze',0,0,w,h);
  atmosphere(c,cast,'dawn',w*.68,a.ground,h*1.1,h*1.1);
  c.globalAlpha=mist*ease(-820,-200,a.age);
  atmosphere(c,cast,'shade',a.x,a.feet-29*a.scale,85*a.scale,85*a.scale);
  const time=f.reduced?0:f.time;
  if(rise){
    c.globalAlpha=rise*.81;
    atmosphere(c,cast,'dawn',w*.5,h*.93,w*.84,h*1.15);
  }
  c.globalAlpha=.46+.54*mist+.36*rise;
  const drift=w*.12*a.progress;
  atmosphere(c,cast,'stars',-drift,-6+5*Math.sin(time/1870),w*1.15,h+12);
  if(sea)tide(c,sea,f);
  const reveal=ease(worldAt,worldAt+883,f.ms);
  if(reveal<1){
    const radius=Math.hypot(w,h)*.5;
    const front=radius*1.64*reveal;
    const glow=c.createRadialGradient(w*.5,h*.5,0,w*.5,h*.5,Math.max(1,front));
    glow.addColorStop(0,'black');
    glow.addColorStop(.63,'black');
    glow.addColorStop(1,'transparent');
    c.globalAlpha=1;
    c.globalCompositeOperation='destination-in';
    c.fillStyle=glow;
    c.fillRect(0,0,w,h);
  }
  c.restore();
  if (progress > 0 && !f.reduced) {
    const strength = ease(0, .034, progress);
    return (batch: LightBrush) => assemble(batch, view, progress, strength, time, landscape.models);
  }
}
