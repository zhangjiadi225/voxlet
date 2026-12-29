import type {VoxletAuthorRequest,VoxletEntitySource,VoxletTrsKey,VoxletLiveLayers} from '@voxlet/web-full/runtime';
import {type Cast,local,origin,type Pose} from '../parts';
import { greetingSection } from './art';
import { greet } from './motion';
import { beats } from './timing';
import type { Point } from '../../story/curves';

// The web director addresses independent actors. Reconstruct parent-local
// joints so a new production can play the performance with no web host.
const parents:Record<string,string>={
  face:'girl',window_tail:'girl',rest_arm:'girl',sleeve:'girl',cuff:'sleeve',
  chin_hand:'cuff',wave:'cuff',offer:'cuff',seed:'offer',
};
function parentOf(id:string){
  if(id==='girl')return;
  if(id.startsWith('digit_'))return 'wave';
  return parents[id]??'face';
}
function key(ms:number,p:Pose,parent:Pose):VoxletTrsKey{
  const r=parent.angle*Math.PI/180;
  const x=(p.x-parent.x)/parent.scale,y=(p.y-parent.y)/parent.scale;
  const spin=(p.angle-parent.angle)*Math.PI/360;
  const s=p.scale/parent.scale;
  return {ms,translation:[x*Math.cos(r)+y*Math.sin(r),y*Math.cos(r)-x*Math.sin(r),0],
    rotation_quat:[0,0,Math.sin(spin),Math.cos(spin)],scale:[s,s,1]};
}

export function performanceScene(live:Cast):Extract<VoxletAuthorRequest,{op:'scene'}>{
  const width=1400,height=1140;
  const pivot:Point=[700,622];
  const root={...origin,x:pivot[0],y:pivot[1]};
  const rep:VoxletLiveLayers={kind:'pixels',canvas:[width,height],live:{tiles:{},layers:[]}};
  const actions:NonNullable<VoxletEntitySource['actions']>={};
  const actor:VoxletEntitySource={schema_version:5,entity_id:'greeting',display_name:'窗边的龙女孩',
    license:'MIT',parts:{},actions,representations:{window:rep}};
  for(const a of live.actors.values()){
    if(a.section!==greetingSection)continue;
    const {id,tiles,pivot:[u,v]}=live.sources.get(a.asset)!;
    actor.parts[id]={role:id,parent:parentOf(id)};
    const frames=tiles.map((tile,j)=>{
      const name=id+'_'+j;
      rep.live.tiles[name]={origin:[pivot[0]-u,pivot[1]-v],png:tile.toDataURL().split(',')[1]};
      return name;
    });
    rep.live.layers.push({part:id,pivot,sampling:'linear',frames,keys:{}});
  }
  const mark=local(origin,730,925);
  const takes=[
    ['notice',0,beats.wave],['wave',beats.wave,beats.hold],
    ['offer',beats.hold,beats.end],['greet',0,beats.end],
  ] as const;
  for(const [id,from,to] of takes){
    const beats_ms=Array.from({length:Math.ceil((to-from)*.03)+1},(_,i)=>Math.min(to-from,Math.round(i*1000/30)));
    const window:Record<string,{kind:'trs';keys:VoxletTrsKey[]}>={};
    actions[id]={beats_ms,looped:false,representation_tracks:{window}};
    const frames=beats_ms.map(ms=>{
      // Each sampled map is read again when building the parent-local keys.
      const cast=live.fork();
      const time=from+ms;
      const {spark,glow}=greet(cast,mark,{ms:time,time,reduced:false,pointer:[0,0]});
      if(glow)cast.put('seed',{...spark,scale:spark.scale*glow});
      return cast.poses;
    });
    for(const layer of rep.live.layers){
      const part=layer.part;
      const parent=actor.parts[part].parent;
      const keys:VoxletTrsKey[]=[];
      layer.keys![id]=frames.map((frame,i)=>{
        const pose=frame.get(part);
        const base=parent?frame.get(parent):root;
        if(pose&&base)keys.push(key(beats_ms[i],pose,base));
        return {frame:pose?.frame??0,hidden:!pose};
      });
      if(keys.length){
        if(keys[0].ms!==0)keys.unshift({...keys[0],ms:0});
        if(keys.at(-1)!.ms!==to-from)keys.push({...keys.at(-1)!,ms:to-from});
        window[part]={kind:'trs',keys};
      }
    }
  }
  return {op:'scene',sources:{greeting:actor},cast:{id:'greeting',
    assets:{greeting:{directory:'greeting',rep:'window'}},
    actors:{courier:{asset:'greeting',action:'greet'}},
    cameras:[{id:'portrait',name:'Portrait',target:[0,0,600],yaw_rad:0,pitch_rad:0,ortho_height_voxels:1070}]}};
}
