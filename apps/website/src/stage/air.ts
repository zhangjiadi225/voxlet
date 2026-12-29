import {canvas,local,origin,apply,type Cast,type Brush} from './parts';
import type {Frame} from '../story/shots';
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

// Composite only at the corresponding depth, preserving the independent
// landscape and rig targets. The texture and pivot come from the library.
export function atmosphere(c:Brush,cast:Cast,id:string,x:number,y:number,w:number,h:number){
  const part=cast.sources.get(id)!;
  const tile=part.tiles[0];
  const p=apply(local(origin,x,y,0,w/tile.width),cast.edits[id]);
  if(p.hidden)return;
  c.save();
  c.translate(p.x,p.y);
  c.rotate(p.angle*Math.PI/180);
  c.scale(p.scale,p.scale*h*tile.width/(tile.height*w));
  c.drawImage(tile,-part.pivot[0],-part.pivot[1]);
  c.restore();
}

const masks=new WeakMap<HTMLCanvasElement,string>();
export function reveal(layer:HTMLCanvasElement,cast:Cast,f:Frame){
  const a=f.road;
  if(!a||!a.native||a.arrival<=0||a.arrival>=1||cast.edits.arrival?.hidden){
    if(layer.style.maskImage)layer.style.maskImage='';
    return;
  }
  // Rank in screen space *after* posing. The surface shader ranks each
  // joint in its own bind space, including the hair and boot joints.
  const part=cast.sources.get('arrival')!;
  const tile=part.tiles[0];
  if(!masks.has(tile))masks.set(tile,'url('+tile.toDataURL()+')');
  layer.style.maskImage=masks.get(tile)!;
  const p=apply(local(origin,a.x,a.feet+(4-71*a.arrival)*a.scale,0,2*f.height/tile.height),cast.edits.arrival);
  layer.style.maskSize=f.width+'px '+tile.height*p.scale+'px';
  layer.style.maskPosition=(p.x-f.width*.5)+'px '+(p.y-part.pivot[1]*p.scale)+'px';
  layer.style.maskRepeat='repeat-x';
}
