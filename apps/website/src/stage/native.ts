import * as wasm from '#voxlet-engine';
import binary from '#voxlet-binary?url';
import { authorEntity, stepObserved, type VoxletHostPacket, type VoxletInspectionMeta, type VoxletAuthorRequest, type VoxletEntitySource } from '@voxlet/web/runtime';
import { frameSkipped } from '../story/assets';
import type { Cast, Actor, Pose, Source } from './parts';
import { canvas } from './parts';
import {release,type Frame} from '../story/shots';

type Request=Extract<VoxletAuthorRequest,{op:'scene'}>;
export function entity(part:Source):VoxletEntitySource{
  const {id,title,pivot,tiles}=part;
  const names=tiles.map((_,i)=>'cel_'+i);
  return {schema_version:5,entity_id:id,display_name:title,license:'MIT',
    parts:{art:{role:'body'}},
    representations:{stage:{kind:'pixels',canvas:[tiles[0].width,tiles[0].height],
      live:{tiles:Object.fromEntries(tiles.map((tile,i)=>[names[i],{png:tile.toDataURL('image/png').split(',')[1]}])),
        layers:[{part:'art',pivot,sampling:'linear',frames:names}]}}}};
}

// Canvas compositing and native playback share the same VXC drawings.
type WindowLayer={section:string;actor:string;id:string;title:string;canvas:[number,number]};
function readPart(engine:wasm.WasmVoxletEngine,{actor,id,title,canvas:size}:WindowLayer,readPixels:boolean):Source{
  const [layer]=JSON.parse(engine.getLiveLayersJson(actor));
  if(layer?.part!=='art'||!layer.frames)throw Error('缺少舞台分件 · '+id);
  const [w,h]=size;
  const tiles=readPixels?Array.from({length:layer.frames},(_,i)=>{
    const rgba=engine.getLayerFrameRgba(actor,layer.part,i);
    const image=new ImageData(new Uint8ClampedArray(rgba),w,h);
    return canvas(w,h,c=>c.putImageData(image,0,0));
  }):[];
  return {id,title,pivot:layer.pivot,size,tiles};
}

// Bind to the same renderer that owns the live layers. Only read back
// sources sampled by the moving sky, train and sail compositors.
function bindScene(engine:wasm.WasmVoxletEngine,cast:Cast,instances:Record<string,Actor>){
  const meta:VoxletInspectionMeta=JSON.parse(engine.getInspectionMetaJson());
  if(!meta.actors?.length)throw Error('缺少舞台实体');
  const sizes=new Map(meta.actors.map(a=>[a.id,a.layerCanvas]));
  const sampled=new Set(['sail','city_train','night','haze','dawn','shade','stars','horizon']);
  for(const actor of Object.values(instances)){
    const id=key(actor);
    const size=sizes.get(id);
    if(!size)throw Error('缺少舞台实体 · '+id);
    cast.actors.set(actor.id,actor);
    if(!cast.sources.has(actor.asset)){
      const spec={section:actor.section,actor:id,id:actor.asset,title:actor.title,canvas:size};
      cast.sources.set(actor.asset,readPart(engine,spec,sampled.has(actor.asset)));
    }
  }
  if(cast.actors.size!==sizes.size)throw Error('舞台实体与场景不一致');
  cast.validate();
}

export async function windowParts(bytes:Uint8Array,files:WindowLayer[]){
  await wasm.default({module_or_path:binary});
  const engine=wasm.WasmVoxletEngine.createHeadless();
  try{
    engine.loadVxc(bytes);
    return files.map(file=>({section:file.section,part:readPart(engine,file,true)}));
  }finally{engine.free();}
}

export async function readEntity(data:VoxletEntitySource,base?:Source):Promise<Source>{
  const rep=data.representations?.stage;
  const id=data.entity_id;
  if(!id || (base&&id!==base.id) || rep?.kind!=='pixels'||!rep.live) throw Error('请选择对应的场景实体');
  const title=base?.title??data.display_name??id;
  const {tiles,layers}=rep.live;
  const layer=layers.find(l=>l.part==='art');
  if(!layer||!layer.frames.length||(base&&layer.frames.length!==base.tiles.length)||!layer.pivot.every((v,i)=>
    Number.isInteger(v)&&v>=0&&v<=rep.canvas[i]))
    throw Error('请保留画格数量和支点 · '+title);
  const images=await Promise.all(layer.frames.map(async name=>{
    const image=new Image();
    image.src='data:image/png;base64,'+tiles[name].png;
    await image.decode();
    if(image.naturalWidth!==rep.canvas[0]||image.naturalHeight!==rep.canvas[1])throw Error('画格尺寸不一致');
    return canvas(...rep.canvas,c=>c.drawImage(image,0,0));
  }));
  return {id,title,pivot:layer.pivot,size:rep.canvas,tiles:images};
}
// The live card pass composites transparent cels in cast order. Stable
// padded keys preserve painter order when the scene map is serialized.
function key(a:Actor){return 'c'+String((360-a.depth)/2).padStart(4,'0')+'_'+a.id;}
function transform(part:Source,actor:Actor,p:Pose){
  const [u,v]=part.pivot;
  const [width,height]=part.size;
  const position:[number,number,number]=[p.x+(width/2-u)*p.scale,actor.depth*2,941-p.y-(height-v)*p.scale];
  return {position,scale:p.scale};
}

// The default camera is the harbor. Other actors are parked beyond its
// right edge until the director moves them into the same view.
export function source(cast:Cast):Request{
  // Reserve depth for all the parked bridge pieces without squeezing the sky layers together.
  const minDepth=Math.min(-1200,...Array.from(cast.actors.values(),a=>a.depth*2-4));
  const request:Request={op:'scene',sources:{},cast:{id:'welcome',actors:{},assets:{},
    cameras:[{id:'harbor',name:'Harbor',target:[836,0,470.5],yaw_rad:0,pitch_rad:0,ortho_height_voxels:941}],
    environment:{base_ground_z:0,world_min:[-6000,minDepth,-4000],world_max:[9000,1200,5000]}}};
  for(const [id,part] of cast.sources){
    const base=entity(part);
    base.actions={directed:{beats_ms:[0,1000],looped:true}};
    request.sources[id]=base;
    request.cast.assets[id]={directory:id,rep:'stage'};
  }
  for(const [id,actor] of cast.actors){
    const {asset}=actor;
    const p=cast.poses.get(id);
    const base=request.sources[asset];
    if(!p){
      request.cast.actors[key(actor)]={asset,position:[3600+((360-actor.depth)/2%20)*245,actor.depth*2,0],action:'directed'};
      continue;
    }
    // A standalone card sits on the ground before a host takes control.
    // Encode its elevation in its own planar track for the initial preset.
    const {position,scale}=transform(cast.sources.get(asset)!,actor,p);
    const t=p.angle*Math.PI/360;
    const rep=base.representations.stage;
    if(rep.kind==='pixels'&&rep.live){
      rep.live.layers[0].keys={harbor:[{frame:p.frame},{frame:p.frame}]};
    }
    base.actions!.harbor={beats_ms:[0,1000],looped:true,representation_tracks:{stage:{
      art:{kind:'trs',keys:[0,1000].map(ms=>({ms,translation:[0,-position[2]/scale,0],
        rotation_quat:[0,0,Math.sin(t),Math.cos(t)],scale:[1,1,1]}))},
    }}};
    request.cast.actors[key(actor)]={asset,position:[position[0],position[1],0],scale,action:'harbor'};
  }
  return request;
}
export function compose(request:Request){
  const bytes=authorEntity(wasm,request).files.get('scene.vxc');
  if(!bytes)throw Error('场景没有返回实体');
  return bytes;
}

export async function open(bytes:Uint8Array,cast:Cast,instances?:Record<string,Actor>){
  const target=document.createElement('canvas');
  const engine=await wasm.WasmVoxletEngine.createOnCanvas(target,1);
  const send=(p:VoxletHostPacket)=>engine.sendPacket(JSON.stringify(p));
  try{
    engine.loadVxc(bytes);
    if(instances)bindScene(engine,cast,instances);
    send({cmd:'setRenderStyle',transparent_bg:true,sprite_lighting:0,parallax_strength:0,dof_strength:0});
  }catch(e){engine.free();throw e;}
  let last=new Map<string,Pose>();
  let dirty=true,aspect='';
  let camera='';
  target.className='live-set';
  target.setAttribute('aria-hidden','true');
  return {
    target,
    close:()=>{target.remove();engine.free();},
    draw(cast:Cast,f:Frame,density:number){
      const {width,height}=f;
      const next=[width,height,density].join('/');
      if(aspect!==next){
        aspect=next;
        target.width=Math.round(width*density);
        target.height=Math.round(height*density);
        engine.resize(target.width,target.height);
        camera='';
      }
      const view=f.ms<release?f.view:{x:0,y:0,scale:1};
      const lens=[view.x,view.y,view.scale].join('/');
      if(lens!==camera){
        camera=lens;
        send({cmd:'setCamera',target:[(width/2-view.x)/view.scale,0,941-(height/2-view.y)/view.scale],
          yaw_rad:0,pitch_rad:0,ortho_height_voxels:height/view.scale});
      }
      // Move one camera through the set. Camera-only changes must not
      // rewrite the stationary scenery or invalidate the whole cast.
      const poses=new Map<string,Pose>();
      for(const [id,actor] of cast.actors){
        if(dirty)send({cmd:'seekActorTimeMs',actor_id:key(actor),clip_id:'directed',time_ms:0});
        const raw=cast.poses.get(id),prior=last.get(id);
        if(!raw){
          if(dirty||prior)engine.setLayerOverrideJson(key(actor),'art','{"hidden":true}');
          continue;
        }
        const p=f.ms<release?{...raw,x:(raw.x-view.x)/view.scale,y:(raw.y-view.y)/view.scale,scale:raw.scale/view.scale}:raw;
        poses.set(id,p);
        if(!prior||Math.abs(prior.x-p.x)>1e-7||Math.abs(prior.y-p.y)>1e-7||Math.abs(prior.scale-p.scale)>1e-7)
          send({cmd:'setActorTransform',actor_id:key(actor),...transform(cast.sources.get(actor.asset)!,actor,p),yaw:0,duration_ms:0});
        if(!prior||prior.frame!==p.frame||prior.angle!==p.angle)
          engine.setLayerOverrideJson(key(actor),'art',JSON.stringify({frame:p.frame,angle:p.angle,hidden:false}));
      }
      dirty=false;
      last=poses;
      if(!stepObserved(engine,0).frame)throw frameSkipped;
      return target;
    },
  };
}
