import {canvas,cut,type Cast} from './parts';
import type {Point} from '../story/shots';

const parts:[string,string,Point,string][]=[
  ['tail_back','尾巴',[294,463],'M303 413L290 428L267 473L275 502L231 513L212 580L196 694H0V415L220 418Z'],
  ['silk_high','围巾 · 上',[244,270],'M237 257L188 250L125 196H9V307L101 296L170 289L239 299Z'],
  ['silk_low','围巾 · 下',[244,313],'M248 288L158 296L39 312L2 311V437L81 417L211 342L251 338Z'],
  ['braid_left','发辫 · 左',[199,331],'M193 328L194 344L125 342L103 384L121 419L187 413L214 338Z'],
  ['braid_right','发辫 · 右',[293,335],'M280 334L228 360L219 414L276 421L306 393L304 342Z'],
  ['hand_light','手提星灯',[519,469],'M492 452L486 493L467 513V648H610V443L545 445L534 467L501 466Z'],
];
// Keep the existing view and foreground assets in the editable cast.
// Their indices are part of welcome.vxc, even when the live camera
// stays on the runner all the way through the last shot.
// Keep the unused angle's actor IDs in their original slots. Only the
// director needs its source cels to author the complete cast.
export function reserveOverlook(cast:Cast){
  cast.section='望向远方';
  for(const [id,title] of [...parts].reverse())cast.instance(id,id,title);
  cast.instance('back','back','龙女孩 · 斜后方');
  cast.instance('pillar','pillar','观景台 · 近景铜管');
}
export function overlookAssets(cast:Cast,sheet:HTMLImageElement,house:HTMLImageElement){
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
}
export function horizonAsset(cast:Cast,horizon:HTMLImageElement){
  cast.section='片尾';
  const sky=canvas(1672,941,()=>{});
  const fill=()=>sky.getContext('2d')!.drawImage(horizon,0,0);
  if(horizon.naturalWidth)fill();else horizon.addEventListener('load',fill,{once:true});
  cast.add('horizon','地平线',sky);
}
