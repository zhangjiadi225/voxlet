import type { Point } from '../story/curves';
import defaults from './placement.json';

export type Brush = CanvasRenderingContext2D;
type Tile = HTMLCanvasElement;
export type Source = { id:string; title:string; pivot:Point; tiles:Tile[] };
export type Actor = { id:string; title:string; asset:string; section:string; depth:number };
export type Pose = { x:number; y:number; scale:number; angle:number; frame:number; hidden:boolean };
type Edit = Omit<Pose, 'frame'>;
type Placement = Record<string,Edit>;
export const origin:Pose={x:0,y:0,scale:1,angle:0,hidden:false,frame:0};

export function canvas(w:number,h:number,draw:(ctx:Brush)=>void){
  const tile=document.createElement('canvas');
  tile.width=w;
  tile.height=h;
  const ctx=tile.getContext('2d')!;
  ctx.save();draw(ctx);ctx.restore();
  return tile;
}
export type Box=[number,number,number,number];
export function cut(image:CanvasImageSource,[x,y,w,h]:Box,path?:string){
  return canvas(w,h,c=>{
    c.translate(-x,-y);
    if(path)c.clip(new Path2D(path));
    c.drawImage(image,0,0);
  });
}
export function local(base:Pose,x:number,y:number,angle=0,scale=1,frame=0):Pose {
  const r=base.angle*Math.PI/180;
  const cos=base.scale*Math.cos(r),sin=base.scale*Math.sin(r);
  return {x:base.x+cos*x-sin*y,y:base.y+sin*x+cos*y,angle:base.angle+angle,
    scale:base.scale*scale,frame,hidden:base.hidden};
}
export function apply(p:Pose,e?:Edit):Pose {
  if(!e)return p;
  const pose=local(p,e.x,e.y,e.angle,e.scale,p.frame);
  pose.hidden ||= e.hidden;
  return pose;
}

export class Cast {
  readonly poses=new Map<string,Pose>();
  section='';

  constructor(
    readonly sources=new Map<string,Source>(),
    readonly actors=new Map<string,Actor>(),
    readonly edits:Placement=defaults,
  ){}

  // An export can re-pose the same assets without changing the live frame.
  fork(){
    return new Cast(this.sources,this.actors,this.edits);
  }
  add(id:string,title:string,tiles:Tile|Tile[],pivot:Point=[0,0]){
    this.sources.set(id,{id,title,tiles:Array.isArray(tiles)?tiles:[tiles],pivot});
    this.instance(id,id,title);
  }
  instance(id:string,asset:string,title:string){
    this.actors.set(id,{id,title,asset,section:this.section,depth:360-this.actors.size*2});
  }
  // The resolved transform of a part is also the parent frame of its children.
  put(id:string,pose:Pose){
    const result=apply(pose,this.edits[id]);
    if(!result.hidden && result.scale>.0001)this.poses.set(id,result);
    return result;
  }
  validate(){
    const values=this.edits;
    if(!values || Array.isArray(values) || typeof values!=='object')throw Error('摆放参数无效');
    for(const [id,e] of Object.entries(values)){
      if(!this.actors.has(id)||typeof e?.hidden!=='boolean'||
        ![e.x,e.y,e.angle,e.scale].every(Number.isFinite)||e.scale<=0)throw Error('摆放参数无效 · '+id);
    }
  }
  paint(c:Brush,skipSection?:string){
    for(const {id,asset,section} of this.actors.values()){
      if(section===skipSection)continue;
      const p=this.poses.get(id);
      if(!p)continue;
      const {tiles,pivot}=this.sources.get(asset)!;
      c.save();
      c.translate(p.x,p.y);
      c.rotate(p.angle*Math.PI/180);
      c.scale(p.scale,p.scale);
      c.drawImage(tiles[p.frame],-pivot[0],-pivot[1]);
      c.restore();
    }
  }
}
