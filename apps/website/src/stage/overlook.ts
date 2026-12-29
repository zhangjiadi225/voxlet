import {cut,local,origin,type Cast,type Brush} from './parts';
import {direction,ease,mix,screenPoint,windowLight,type Frame,type Point} from '../story/shots';
import {anchor,poses} from '../landscape/layout';
import type {Crossing} from '../journey/motion';

const parts:[string,string,Point,string][]=[
  ['tail_back','尾巴',[294,463],'M303 413L290 428L267 473L275 502L231 513L212 580L196 694H0V415L220 418Z'],
  ['silk_high','围巾 · 上',[244,270],'M237 257L188 250L125 196H9V307L101 296L170 289L239 299Z'],
  ['silk_low','围巾 · 下',[244,313],'M248 288L158 296L39 312L2 311V437L81 417L211 342L251 338Z'],
  ['braid_left','发辫 · 左',[199,331],'M193 328L194 344L125 342L103 384L121 419L187 413L214 338Z'],
  ['braid_right','发辫 · 右',[293,335],'M280 334L228 360L219 414L276 421L306 393L304 342Z'],
  ['hand_light','手提星灯',[519,469],'M492 452L486 493L467 513V648H610V443L545 445L534 467L501 466Z'],
];
export function overlookAssets(cast:Cast,sheet:HTMLImageElement,horizon:HTMLImageElement,house:HTMLImageElement){
  cast.section='望向远方';
  const base=cut(sheet,[1160,0,614,886]);
  const ctx=base.getContext('2d')!;
  // Take the tassels off first. Each child rotates around its own knot.
  for(const [id,title,pivot,path] of [...parts].reverse()){
    const shape=new Path2D(path);
    const tile=cut(base,[0,0,614,886],path);
    ctx.globalCompositeOperation='destination-out';
    ctx.fill(shape);
    cast.add(id,title,tile,pivot);
  }
  cast.add('back','龙女孩 · 斜后方',base,[329,857]);
  cast.add('pillar','观景台 · 近景铜管',cut(house,[1565,0,105,934]),[52,430]);
  cast.section='片尾';
  cast.add('horizon','地平线',cut(horizon,[0,0,horizon.width,horizon.height]));
}

export function panorama(cast:Cast,f:Frame,a:Crossing){
  if(!a.rear)return;
  const t=f.reduced?0:f.time;
  const base=cast.put('back',local(origin,a.x,a.feet,0,a.scale*59/847));
  for(const [i,[id,,[x,y]]] of parts.entries()){
    const angle=(i===5?2:3.2)*Math.sin(t/(540+i*23)+i*.43);
    const part=cast.put(id,local(base,x-329,y-857,angle,1.014));
    if(id==='hand_light'&&!part.hidden){
      const wick=local(part,12,110);
      f.lantern=[wick.x,wick.y];
    }
  }
}

// A single foreground column passes between the camera and the landing
// as the viewpoint changes. Project it over both independent GPU passes.
export function foreground(c:Brush,cast:Cast,f:Frame,a:Crossing){
  const part=cast.sources.get('pillar')!;
  const u=(f.position-3.43)*direction.turn/.22;
  if(Math.abs(u)>1)return;
  const size=f.portrait?f.width*.53:Math.max(f.height*.42,f.width*.197);
  const p=cast.put('pillar',local(origin,a.x-(f.width*.75+size*.68)*u,f.height*.52,0,size/105));
  if(!p.hidden){
    c.save();
    c.translate(p.x,p.y);
    c.rotate(p.angle*Math.PI/180);
    c.scale(p.scale,Math.max(p.scale,f.height/790));
    c.filter='brightness(.60) blur(2px)';
    c.drawImage(part.tiles[0],-part.pivot[0],-part.pivot[1]);
    c.restore();
  }
}

export function returningStar(f:Frame,flight:number):Point{
  const [x,y]=screenPoint(f.view,anchor('shop',windowLight));
  const arc=Math.sin(Math.PI*flight);
  const u=mix(x,f.width*.5,flight)-Math.min(f.width,f.height)*.091*arc;
  const v=mix(y,f.cubeY,flight)-f.height*.144*arc;
  return [u,v];
}

export function returnLight(cast:Cast,f:Frame){
  const {flight,lit}=f.finale;
  if(!flight||lit===1||poses.get('shop')!.hidden)return;
  const [u,v]=returningStar(f,flight);
  const strength=ease(0,.07,flight)*(1-lit);
  const scale=f.height*(.00038+.00033*flight)*strength;
  const star=cast.put('seed',local(origin,u,v,180*flight,scale));
  f.star=[star.x,star.y];
  f.light=star.hidden?0:strength;
}
