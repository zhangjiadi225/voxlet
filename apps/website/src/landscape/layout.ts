import type { Point } from '../story/curves';
import { catalog, byId, type Asset } from './catalog';
import defaults from './layout.json';

type Edit = { x: number; y: number; scale: number; delay: number; hidden: boolean };
type Layout = Record<string,Edit>;
const identity: Edit = { x: 0, y: 0, scale: 1, delay: 0, hidden: false };
const limits = {
  x: [-1672,1672], y: [-941,941], scale: [.1,3], delay: [-.45,.45],
};
function validate(data: Layout) {
  if(!data || typeof data!=='object' || Array.isArray(data))throw Error('布局文件无效');
  for(const [id,e] of Object.entries(data)) {
    if(!byId.has(id) || typeof e?.hidden !== 'boolean') throw Error('未知资产 · '+id);
    for(const key of Object.keys(limits) as (keyof typeof limits)[]) {
      const [min,max]=limits[key];
      if(!Number.isFinite(e[key]) || e[key]<min || e[key]>max) throw Error('布局超出范围 · '+id);
    }
  }
  return data;
}

export const layout=validate(defaults);
export type Pose = Edit & { depth: number; begin: number; end: number; pivot: Point };
function resolvePoses() {
  const poses = new Map<string,Pose>();
  for (const [i,item] of catalog.entries()) {
    const {id,parent,pivot,begin,end} = item;
    const edit=layout[id] ?? identity;
    const base=parent ? poses.get(parent) : undefined;
    const scale=base?.scale ?? 1;
    const delay=Math.min(1-end,Math.max(-begin,edit.delay+(base?.delay ?? 0)));
    const at=(n:0|1,key:'x'|'y')=>base
      ? base[key]+scale*(pivot[n]-base.pivot[n]+edit[key]) : pivot[n]+edit[key];
    poses.set(id,{pivot, x:at(0,'x'), y:at(1,'y'), depth:200-i*7, scale:scale*edit.scale,
      hidden:edit.hidden||!!base?.hidden, delay, begin:begin+delay, end:end+delay});
  }
  return poses;
}

export const poses = resolvePoses();
const parked = poses.get('train')!;
const moored=poses.get('boat')!;
export const restPose=(id:string)=>id==='train'?parked:id==='boat'?moored:poses.get(id)!;

// The sail emerges above the bridge and slows in its painted berth.
// Recompute from the rest pose on every seek, including the return trip.
export function sailHome(t:number){
  const previous=poses.get('boat')!;
  const u=1-t;
  const river=poses.get('river')!;
  const x=moored.x+river.scale*243*u;
  const y=moored.y+river.scale*(74*u+18*u*u);
  const scale=moored.scale*(1+.12*u);
  if(previous.x!==x||previous.y!==y||previous.scale!==scale)poses.set('boat',{...moored,x,y,scale});
}

// Keep the authored station position intact. At any seek, re-evaluate the
// carriage from that position, including transformations of its parent.
export function train(progress:number,amount:number){
  const k=Math.min(1,Math.max(0,(progress-.50)/.31));
  const dx=-232*k*k*(3-2*k)*amount;
  const s=poses.get('track')!.scale;
  const x=parked.x+s*dx,y=parked.y-s*dx*.208;
  // Stable pose identity lets the renderer reuse the parked landscape
  // while the final camera, waterfall and sky lights keep moving.
  const previous=poses.get('train')!;
  if(previous.x!==x||previous.y!==y)poses.set('train',{...parked,x,y});
}

export function growth(pose:Pose, progress:number) {
  return pose.hidden || progress <= pose.begin ? 0 : progress >= pose.end ? 1
    : (progress-pose.begin)/(pose.end-pose.begin);
}
export function anchor(id: string, point: Point): Point {
  const a=poses.get(id)!;
  return [a.x+(point[0]-a.pivot[0])*a.scale,a.y+(point[1]-a.pivot[1])*a.scale];
}

// Resolve a cue only once in the unedited coordinate system.
const hit=document.createElement('canvas').getContext('2d')!;
export function owner(point:Point):Asset {
  for(let i=catalog.length-1;i>=0;i--) {
    const item=catalog[i];
    if(hit.isPointInPath(new Path2D(item.path),...point))return item;
  }
  return byId.get('town')!;
}
