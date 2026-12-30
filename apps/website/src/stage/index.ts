import * as wasm from '#voxlet-engine';
import { createVoxletCompositor, type VoxletCompositor } from '@voxlet/web/runtime';
import {Cast,canvas} from './parts';
import * as native from './native';
import {harborBacking,traffic} from './harbor';
import {skyAssets} from './air';
import {greetingSection} from './greeting/art';
import {opening,roomAssets,returnWindow,windowScene,distantWindow,harborSection} from './home';
import {overlookAssets,horizonAsset} from './overlook';
import {bridge,pave} from '../journey/street';
import {dissolve} from '../journey/dissolve';
import {entities,frameSkipped,localArtwork,localScenery,original,sceneFile} from '../story/assets';
import {direction,referenceScreen,sample,release,crouch,sillClip,turnAt,dark,type Frame} from '../story/shots';
import type {VoxletEntitySource} from '@voxlet/web/runtime';

async function authorStage(cast:Cast){
  const [bytes,files]=await Promise.all([
    sceneFile('welcome'),entities('__edit/window.json'),
  ]);
  const parts=await native.windowParts(bytes,files);
  function add(...sections:string[]){
    for(const {section,part} of parts){
      if(!sections.includes(section))continue;
      cast.section=section;
      cast.add(part.id,part.title,part.tiles,part.pivot);
    }
  }
  if(localScenery)opening(cast,await original('harbor'));
  else add(harborSection);
  const room=localArtwork?await Promise.all([original('home'),original('greeting')]):undefined;
  if(room)roomAssets(cast,...room);
  else add('窗与房间',greetingSection);
  returnWindow(cast);
  skyAssets(cast);
  bridge(cast);
  if(room)overlookAssets(cast,room[1],room[0]);
  else add('望向远方');
  if(localScenery)horizonAsset(cast,await original('horizon'));
  else add('片尾');
  const edits=import.meta.glob<VoxletEntitySource>('./edits/*.json',{eager:true,import:'default'});
  for(const [id,part] of cast.sources){
    const source=edits['./edits/'+id+'.json'];
    if(source)cast.sources.set(id,await native.readEntity(source,part));
  }
  cast.validate();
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

// Stable texture slots. The two native draws can come from the same canvas
// on a single frame; retain the room before rendering the portrait above it.
const city = 1, roomLayer = 2, live = 3, mask = 4, trafficStart = 5;

export class Stage {
  cast=new Cast();
  private compositor?: VoxletCompositor;
  private drawTraffic?: ReturnType<typeof traffic>;
  private hasCity = false;
  private capturedRoom = false;
  private capturedLive = false;
  bytes?:Uint8Array;
  private still=new Set<string>();
  private renderer?:Awaited<ReturnType<typeof native.open>>;
  private closed=false;
  status='舞台准备中';
  private disintegrate=dissolve(mask);
  constructor(private surface:HTMLCanvasElement){}
  async mount(editing:boolean){
    let bytes:Uint8Array;
    let instances;
    if(editing){
      await authorStage(this.cast);
      if(this.closed)return;
      bytes=native.compose(this.source());
      this.bytes=bytes;
    }else{
      [bytes,instances]=await Promise.all([sceneFile('welcome'),entities('art/instances.json')]);
      if(this.closed)return;
    }
    const next=await native.open(bytes,this.cast,instances);
    if(this.closed){next.close();return;}
    for(const actor of this.cast.actors.values()){
      if(actor.section===harborSection&&!['bough','sail','city_train'].includes(actor.id))this.still.add(actor.id);
    }
    this.renderer=next;
    const compositor = await createVoxletCompositor(this.surface, wasm);
    if (this.closed) { compositor.free(); return; }
    this.compositor = compositor;
    this.drawTraffic = traffic(compositor, this.cast, trafficStart);
    next.target.hidden=true;
    this.surface.after(next.target);
    this.status='引擎舞台 · '+this.cast.actors.size+' 个实体';
  }
  source(){
    const first=this.cast.fork();
    layout(first,sample(referenceScreen,0,0,false,[0,0]));
    return native.source(first);
  }
  close(){
    this.closed = true;
    this.renderer?.close();
    this.compositor?.free();
    this.renderer = this.compositor = this.drawTraffic = undefined;
    this.disintegrate = dissolve(mask);
  }
  // A source change reloads the stage. Until then, the camera can reuse
  // the static harbor while each live actor keeps its own pose.
  private harbor(ctx:VoxletCompositor,f:Frame){
    const {cast}=this;
    if(f.ms>=dark)return;
    if(!this.hasCity){
      const still=cast.fork();
      const frame=sample(referenceScreen,0,0,false,[0,0]);
      frame.view={x:0,y:0,scale:1};
      layout(still,frame);
      for(const id of still.poses.keys())if(!this.still.has(id))still.poses.delete(id);
      const target=this.renderer!.draw(still,frame,1);
      ctx.upload(city,canvas(frame.width,frame.height,c=>{
        c.drawImage(target,0,0);
        c.drawImage(harborBacking(target),0,0);
      }));
      this.hasCity = true;
    }
    const {x,y,scale}=f.view;
    ctx.quad(x,y,referenceScreen.width*scale,referenceScreen.height*scale,{texture:city});
    for(const id of this.still)cast.poses.delete(id);
    this.drawTraffic!();
  }
  private paint(ctx:VoxletCompositor,f:Frame,density:number){
    const {cast}=this;
    const renderer=this.renderer!;
    layout(cast,f);
    renderer.target.hidden=true;
    const clip = !!f.sill && f.ms >= crouch && f.ms < turnAt;
    const capture = clip || (f.ms >= release && f.ms < dark);
    if (!clip && this.capturedRoom) { ctx.remove(roomLayer); this.capturedRoom = false; }
    if (!capture && this.capturedLive) { ctx.remove(live); this.capturedLive = false; }
    if(!cast.poses.size)return;
    this.harbor(ctx,f);
    if(clip){
      // Composite the window beneath the live portrait so the sill can
      // occlude the actor without clipping the rest of the room.
      const room=cast.fork();
      for(const [id,pose] of cast.poses){
        if(cast.actors.get(id)!.section===greetingSection)continue;
        room.poses.set(id,pose);
        cast.poses.delete(id);
      }
      ctx.upload(roomLayer, renderer.draw(room,f,density));
      this.capturedRoom = true;
      ctx.quad(0, 0, f.width, f.height, { texture: roomLayer });
    }
    const target=renderer.draw(cast,f,density);
    if (capture) {
      // Crop just the portrait. Keep the combined set live for the transition.
      const h = clip ? f.height * sillClip(f) : f.height;
      if (h > 0) {
        ctx.upload(live, target);
        this.capturedLive = true;
        ctx.quad(0, 0, f.width, h, { texture: live, uv: [0, 0, 1, h / f.height] });
      }
      return;
    }
    target.hidden=false;
  }
  draw(f:Frame,density:number){
    const {width:w,height:h}=f;
    const {surface}=this;
    const ctx = this.compositor!;
    const pastHarbor = f.ms >= dark;
    surface.hidden = pastHarbor;
    if(!pastHarbor && (surface.width!==Math.round(w*density)||surface.height!==Math.round(h*density))){
      surface.width=Math.round(w*density);
      surface.height=Math.round(h*density);
    }
    ctx.frame(w, h);
    this.paint(ctx,f,density);
    this.disintegrate(ctx,surface,f);
    if (!pastHarbor && !ctx.draw()) throw frameSkipped;
    return surface;
  }
}
