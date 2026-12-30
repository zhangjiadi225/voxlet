import {Cast,canvas,type Brush} from './parts';
import * as native from './native';
import {harborBacking,traffic} from './harbor';
import {skyAssets} from './air';
import {greetingSection} from './greeting/art';
import {opening,roomAssets,roomPreview,returnWindow,windowScene,distantWindow,harborSection} from './home';
import {overlookAssets,reserveOverlook,horizonAsset} from './overlook';
import {bridge,pave} from '../journey/street';
import {dissolve} from '../journey/dissolve';
import {entities,image,localArtwork,original,sceneFile} from '../story/assets';
import {direction,referenceScreen,sample,pushMs,crouch,sillClip,turnAt,dark,type Frame} from '../story/shots';
import type {VoxletEntitySource} from '@voxlet/web/runtime';

async function windowArt(cast:Cast,editing:boolean){
  if(editing&&localArtwork){
    const [room,girl]=await Promise.all([original('home'),original('greeting')]);
    return {
      room:()=>roomAssets(cast,room,girl),
      overlook:()=>overlookAssets(cast,girl,room),
    };
  }
  const [bytes,files]=await Promise.all([
    sceneFile('welcome'),entities(import.meta.env.DEV&&editing?'__edit/window.json':'art/window.json'),
  ]);
  const parts=await native.windowParts(bytes,files);
  function add(overlook:boolean){
    for(const {section,part} of parts){
      if((section==='望向远方')!==overlook)continue;
      cast.section=section;
      cast.add(part.id,part.title,part.tiles,part.pivot);
    }
  }
  return {bytes:editing?undefined:bytes,room:()=>add(false),overlook:()=>editing?add(true):reserveOverlook(cast)};
}

export function layout(cast:Cast,f:Frame){
  cast.poses.clear();
  if(f.ms<dark){
    windowScene(cast,f);
    return;
  }
  const a=f.road;
  if(a){
    distantWindow(cast,f,a.progress**(1/direction.worldPace));
    pave(cast,f,a);
  }
}

export class Stage {
  cast=new Cast();
  private city?:HTMLCanvasElement;
  private backing?:HTMLCanvasElement;
  bytes?:Uint8Array;
  private still=new Set<string>();
  private renderer?:Awaited<ReturnType<typeof native.open>>;
  private fallback?:HTMLImageElement;
  private closed=false;
  status='舞台准备中';
  private disintegrate=dissolve();
  constructor(private surface:HTMLCanvasElement){}
  async prepare(preview:(image:HTMLImageElement,room?:HTMLCanvasElement)=>void,editing=false){
    const city=image('harbor');
    await city.decode();
    preview(city);
    this.backing=harborBacking(city);
    const art=windowArt(this.cast,editing);
    const horizon=image('horizon');
    opening(this.cast,city);
    const windows=await art;
    this.bytes=windows.bytes;
    windows.room();
    preview(city,roomPreview(this.cast));
    returnWindow(this.cast);
    skyAssets(this.cast);
    await new Promise<void>(resolve=>requestAnimationFrame(()=>resolve()));
    bridge(this.cast);
    // Reserve the existing horizon actor, even on a slow or missing late image.
    windows.overlook();
    horizonAsset(this.cast,horizon);
    const edits=import.meta.glob<VoxletEntitySource>('./edits/*.json',{eager:true,import:'default'});
    for(const [id,part] of this.cast.sources){
      const source=edits['./edits/'+id+'.json'];
      if(source)this.cast.sources.set(id,await native.readEntity(source,part));
    }
    this.cast.validate();
    for(const actor of this.cast.actors.values()){
      if(actor.section===harborSection&&!['bough','sail','city_train'].includes(actor.id))this.still.add(actor.id);
    }
  }
  source(){
    const first=this.cast.fork();
    layout(first,sample(referenceScreen,0,0,false,[0,0]));
    return native.source(first);
  }
  async mount(editing:boolean){
    const bytes=editing?native.compose(this.source()):this.bytes;
    if(!bytes)throw Error('缺少窗口场景');
    if(!editing)this.bytes=undefined;
    const next=await native.open(bytes);
    if(this.closed){next.close();return;}
    if(editing)this.bytes=bytes;
    this.renderer=next;
    this.city=undefined;
    next.target.hidden=true;
    this.surface.after(next.target);
    this.status='引擎舞台 · '+this.cast.actors.size+' 个实体';
  }
  prepareFallback(){this.fallback??=image('stride');return this.fallback}
  fallbackMode(e:unknown){
    this.renderer?.close();
    this.renderer=undefined;
    this.bytes=undefined;
    this.status='舞台兼容模式 · '+String(e);
  }
  close(){this.closed=true;this.renderer?.close();}
  // A source change reloads the stage. Until then, the camera can reuse
  // the static harbor while each live actor keeps its own pose.
  private harbor(ctx:Brush,f:Frame){
    const {cast,renderer}=this;
    if(f.ms>=dark)return;
    if(!this.city){
      const still=cast.fork();
      const frame=sample(referenceScreen,0,0,false,[0,0]);
      frame.view={x:0,y:0,scale:1};
      layout(still,frame);
      for(const id of still.poses.keys())if(!this.still.has(id))still.poses.delete(id);
      const target=renderer?.draw(still,frame,1);
      this.city=canvas(frame.width,frame.height,c=>{
        if(target)c.drawImage(target,0,0);
        else still.paint(c);
        if(this.backing)c.drawImage(this.backing,0,0);
      });
    }
    const {x,y,scale}=f.view;
    ctx.drawImage(this.city,x,y,this.city.width*scale,this.city.height*scale);
    for(const id of this.still)cast.poses.delete(id);
    traffic(ctx,cast);
  }
  private paint(ctx:Brush,f:Frame,density:number){
    const {cast}=this;
    layout(cast,f);
    if(!cast.poses.size){if(this.renderer)this.renderer.target.hidden=true;return;}
    try{
      this.harbor(ctx,f);
      if(this.renderer?.target.style.clipPath)this.renderer.target.style.clipPath='';
      if(f.sill&&f.ms>=crouch&&f.ms<turnAt){
        // The room is opaque. Clip just the portrait at the ledge, keeping
        // the rig on its own surface without a GPU readback during the turn.
        cast.paint(ctx,greetingSection);
        for(const id of cast.poses.keys()){
          if(cast.actors.get(id)!.section!==greetingSection)cast.poses.delete(id);
        }
        const portrait=this.renderer?.draw(cast,f,density);
        if(portrait){
          portrait.style.clipPath=sillClip(f);
          portrait.hidden=false;
        }else{
          if(this.renderer)this.renderer.target.hidden=true;
          ctx.save();
          ctx.beginPath();ctx.rect(0,0,f.width,f.sill[1]);ctx.clip();
          cast.paint(ctx);
          ctx.restore();
        }
        return;
      }
      // At distance, project the same sub-pixel tiles into the harbor
      // buffer. The close view resolves each layer in the live card pass.
      if(this.renderer&&f.ms<dark&&(f.ms>=turnAt||f.ms<pushMs*.58||f.view.scale<Math.max(f.width/1672,f.height/941)*1.4)){
        this.renderer.target.hidden=true;
        cast.paint(ctx);
        return;
      }
      const surface=this.renderer?.draw(cast,f,density);
      if(surface){surface.hidden=false;return;}
    }catch(e){this.fallbackMode(e);}
    if(this.renderer)this.renderer.target.hidden=true;
    cast.paint(ctx);
  }
  draw(f:Frame,density:number){
    const {width:w,height:h}=f;
    const {surface}=this;
    if(surface.width!==Math.round(w*density)||surface.height!==Math.round(h*density)){
      surface.width=Math.round(w*density);
      surface.height=Math.round(h*density);
    }
    const ctx=surface.getContext('2d')!;
    ctx.setTransform(surface.width/w,0,0,surface.height/h,0,0);
    ctx.clearRect(0,0,w,h);
    this.paint(ctx,f,density);
    this.disintegrate(ctx,f);
  }
}
