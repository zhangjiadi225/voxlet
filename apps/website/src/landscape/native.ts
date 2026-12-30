import * as wasm from '#voxlet-engine';
import { authorEntity, stepObserved, type VoxletAuthorRequest, type VoxletHostPacket } from '@voxlet/web/runtime';
import { frameSkipped } from '../story/assets';
import { catalog } from './catalog';
import { entity, width, height, type Model } from './geometry';
import { poses, growth, restPose, type Pose } from './layout';

type Scene = Extract<VoxletAuthorRequest,{op:'scene'}>;
const target: [number,number,number] = [width/2,0,height/2];
const camera = {target, yaw_rad:0,pitch_rad:0,ortho_height_voxels:height};
function transform(a:Pose) {
  const position:[number,number,number]=[a.x,a.depth,height-a.y];
  return {position,scale:a.scale};
}

export function source(models: Model[]):Scene {
  const cast:Scene['cast']={
    id:'after_rain_islands', assets:{}, actors:{},
    environment:{ base_ground_z:0,world_min:[-2048,-500,-1024],world_max:[4000,500,2500],
      staging:{surfaces:models.map(({asset,mask})=>({actor:asset.id,param:'growth',reveal:mask}))}},
    cameras:[{id:'landscape',name:'Islands',...camera}],
  };
  const sources:Scene['sources']={};
  for(const model of models){
    const {id}=model.asset;
    const pose=restPose(id);
    sources[id]=entity(model);
    if(pose.hidden)sources[id].params!.growth.default_value=0;
    cast.assets[id]={directory:id,rep:'relief'};
    cast.actors[id]={asset:id,...transform(pose)};
  }
  return {op:'scene',cast,sources};
}

export function compose(models:Model[]) {
  const file=authorEntity(wasm,source(models)).files.get('scene.vxc');
  if(!file) throw Error('远景合成失败');
  return file;
}

// A dedicated orthographic camera lets the hero and the islands travel
// independently in world units. Reuse the last exposure during a hold.
export async function open(bytes: Uint8Array) {
  const canvas=document.createElement('canvas');
  canvas.width=width;
  canvas.height=height;
  const engine=await wasm.WasmVoxletEngine.createOnCanvas(canvas,1);
  const send=(packet:VoxletHostPacket)=>engine.sendPacket(JSON.stringify(packet));
  try {
    engine.loadVxc(bytes);
    engine.resize(width,height);
    send({cmd:'setRenderStyle',transparent_bg:true,sprite_lighting:0,parallax_strength:0,dof_strength:0});
    send({cmd:'setSurfelStyle',outline:false,lod_bias:1,use_compute_skin:true});
    engine.setRawSurfelColor(true);
    engine.setSurfelSampling('full');
    send({cmd:'setCamera',...camera});
  } catch(error) { engine.free(); throw error; }
  const previous=new Map<string,Pose>();
  const levels=new Map<string,number>();
  const cache=document.createElement('canvas');
  cache.width=width;
  cache.height=height;
  const c=cache.getContext('2d')!;
  return {
    close(){ engine.free(); },
    render(progress:number) {
      let update=false;
      for(const {id} of catalog){
        const pose=poses.get(id)!;
        if(previous.get(id)!==pose){
          send({cmd:'setActorTransform',actor_id:id,...transform(pose),yaw:0,duration_ms:0});
          previous.set(id,pose);
          update=true;
        }
        const value=growth(pose,progress);
        if(levels.get(id)!==value){
          send({cmd:'setAgentParam',actor_id:id,name:'growth',value});
          levels.set(id,value);
          update=true;
        }
      }
      if(update){
        if(!stepObserved(engine,0).frame) {levels.clear();throw frameSkipped;}
        c.clearRect(0,0,width,height);
        c.drawImage(canvas,0,0);
      }
      return cache;
    },
  };
}
