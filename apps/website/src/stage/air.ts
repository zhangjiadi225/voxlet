import type { VoxletCompositor } from '@voxlet/web/runtime';
import {canvas,local,origin,apply,type Cast} from './parts';
import {random} from '../journey/random';

export function skyAssets(cast:Cast){
  cast.section='夜空与光';
  const gradient=(colors:[number,string][])=>canvas(256,256,c=>{
    const g=c.createLinearGradient(0,0,0,256);
    for(const [at,hex] of colors)g.addColorStop(at,hex);
    c.fillStyle=g;
    c.fillRect(0,0,256,256);
  });
  cast.add('night','夜幕',gradient([[0,'#001039'],[.48,'#011846'],[1,'#072357']]));
  cast.add('haze','薄雾',gradient([[0,'#060d2b12'],[.34,'#1916432b'],[.58,'#38407874'],[.79,'#482f62bc'],[1,'#030826']]));
  for(const [id,title,color] of [['dawn','天边霞光','#e8795647'],['shade','人物背光','#121339be']]){
    cast.add(id,title,canvas(256,256,c=>{
      const g=c.createRadialGradient(128,128,0,128,128,128);
      g.addColorStop(0,color);g.addColorStop(1,color.slice(0,7)+'00');
      c.fillStyle=g;c.fillRect(0,0,256,256);
    }),[128,128]);
  }
  cast.add('stars','星群',canvas(1672,941,c=>{
    for(let i=0;i<150;i++){
      const d=1.4+2.7*random(i+26)**6;
      c.fillStyle=i%5?'#caf7ff7b':'#ffda94dd';
      c.fillRect(random(i)*1672,random(i+11)*941,d,d);
    }
  }));
  cast.add('arrival','自下而上 · 显现遮罩',canvas(384,512,c=>{
    c.fillStyle='#fff';
    for(let x=0;x<384;x++){
      c.fillRect(x,272,1,240);
      for(let y=240;y<272;y++)
        if(random(x+384*y)<(y-240)/32)c.fillRect(x,y,1,1);
    }
  }),[192,256]);
}

// The moving landscape occupies slot 1. These static drawing slots retain
// the original cels, even when the camera pans or the window changes size.
const plates = { horizon: 2, night: 3, haze: 4, dawn: 5, shade: 6, stars: 7 };

export function uploadSky(c: VoxletCompositor, cast: Cast) {
  for (const [id, slot] of Object.entries(plates)) c.upload(slot, cast.sources.get(id)!.tiles[0]);
}

export function atmosphere(c: VoxletCompositor, cast: Cast, id: keyof typeof plates,
  x: number, y: number, w: number, h: number, alpha = 1, blend: 'behind' | 'over' = 'over') {
  const part = cast.sources.get(id)!;
  const tile = part.tiles[0];
  const p = apply(local(origin, x, y, 0, w / tile.width), cast.edits[id]);
  if (p.hidden || alpha <= 0) return;
  const angle = p.angle * Math.PI / 180;
  const sx = p.scale, sy = sx * h * tile.width / (tile.height * w);
  // Rotate the pivot offset as well as the rectangle.
  const dx = part.pivot[0] * sx, dy = part.pivot[1] * sy;
  const left = p.x - Math.cos(angle) * dx + Math.sin(angle) * dy;
  const top = p.y - Math.sin(angle) * dx - Math.cos(angle) * dy;
  c.quad(left, top, tile.width * sx, tile.height * sy, { texture: plates[id], angle, alpha, blend });
}
