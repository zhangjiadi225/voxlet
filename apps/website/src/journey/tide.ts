import { anchor, poses } from '../landscape/layout';
import { screenPoint, type Frame } from '../story/shots';
import type { VoxletCompositor } from '@voxlet/web/runtime';
import { width, height } from '../landscape/geometry';
import { random } from './random';

// Keep the lens level. The waterline follows the hull in the projected
// landscape. Only the reflected scanlines move relative to the shore.
export function tide(c: VoxletCompositor, sea: number, f: Frame){
  const {width:w,height:h,view,finale:{wide}}=f;
  if(!wide)return;
  const boat=poses.get('boat')!;
  const [x,level]=screenPoint(view,boat.hidden?anchor('river',[1090,710]):anchor('boat',[1138,736]));
  if(level>=h)return;
  const time=f.reduced?0:f.time;
  const depth=h-level;
  const skyline=level-view.y;
  const size=width*view.scale;
  const projectedHeight = height * view.scale;
  const ripple=Math.max(1.2,h/440);
  c.quad(0, level, w, depth, { color: 0x152d55, alpha: wide,
    gradient: { axis: 'v', middle: 0x0b1c43, middleAlpha: wide, stop: .41, end: 0x030b1e, endAlpha: wide },
  });
  for(let i=0;i<Math.min(skyline*.66,depth);i+=ripple){
    const k=i/depth;
    const shift=(Math.sin(i*.49+time*.003)*1.6+Math.sin(i*.122-time*.0017)*3)*(1+3*k);
    c.quad(view.x+shift, level+i, size, ripple+.5, {
      texture: sea, alpha: wide*(1-k)*(.46+.19*Math.sin(i*.49)),
      uv: [0, (skyline-(i+ripple)/.66)/projectedHeight, 1, ripple/(.66*projectedHeight)],
    });
  }
  for(let i=0;i<375;i++){
    const k=random(i+377);
    const phase=time*.0018+i*3.7;
    const warm=i%4===0&&!boat.hidden;
    const u=warm?x+(random(i)-.5)*size*.16:random(i)*w;
    c.quad(u+Math.cos(phase*.53)*7,level+depth*k*k,1+random(i)*14,1.1+k, {
      color: warm ? 0xffb174 : 0x9fc6ff, alpha: wide*(.5+.5*Math.sin(phase))*(1-k)*(warm?.83:.42),
    });
  }
}
