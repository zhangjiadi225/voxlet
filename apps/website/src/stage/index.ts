import {Cast,canvas,type Brush} from './parts';
import * as native from './native';
import {skyAssets} from './air';
import {opening,windowScene,distantWindow,harborSection} from './home';
import {overlookAssets,foreground,panorama,returnLight} from './overlook';
import {bridge,pave} from '../journey/street';
import {drawExposure} from '../dragon/frames';
import {image,sceneFile} from '../story/assets';
import {direction,referenceScreen,sample,pushMs,release,type Frame} from '../story/shots';
import type {VoxletEntitySource} from '@voxlet/web-full/runtime';

export function layout(cast:Cast,f:Frame){
  cast.poses.clear();
  if(f.ms<release){
    windowScene(cast,f);
    return;
  }
  const a=f.road;
  if(a?.dawn){
    distantWindow(cast,f,a.progress**(1/direction.worldPace));
    pave(cast,f,a);
    panorama(cast,f,a);
    returnLight(cast,f);
  }
}

export class Stage {
  cast=new Cast();
  private city?:HTMLCanvasElement;
  bytes?:Uint8Array;
  private still=new Set<string>();
  private renderer?:Awaited<ReturnType<typeof native.open>>;
  private fallback?:HTMLImageElement;
  private closed=false;
  status='舞台准备中';
  constructor(private surface:HTMLCanvasElement,private curtain:HTMLCanvasElement){}
  async prepare(){
    const art=[image('harbor'),image('home'),image('greeting'),image('horizon')];
    await Promise.all(art.map(img=>img.decode()));
    opening(this.cast,art[0],art[1],art[2]);
    skyAssets(this.cast);
    bridge(this.cast);
    overlookAssets(this.cast,art[2],art[3],art[1]);
    const edits=import.meta.glob<VoxletEntitySource>('./edits/*.json',{eager:true,import:'default'});
    for(const [id,part] of this.cast.sources){
      const source=edits['./edits/'+id+'.json'];
      if(source)this.cast.sources.set(id,await native.readEntity(part,source));
    }
    this.cast.validate();
    for(const actor of this.cast.actors.values()){
      if(actor.section===harborSection&&actor.id!=='bough'&&actor.id!=='sail')this.still.add(actor.id);
    }
  }
  source(){
    const first=this.cast.fork();
    layout(first,sample(referenceScreen,0,0,false,[0,0]));
    return native.source(first);
  }
  async mount(editing:boolean){
    const bytes=editing?native.compose(this.source()):await sceneFile('welcome');
    const next=await native.open(bytes);
    if(this.closed){next.close();return;}
    if(editing)this.bytes=bytes;
    this.renderer=next;
    next.target.hidden=true;
    this.surface.after(next.target);
    this.status='引擎舞台 · '+this.cast.actors.size+' 个实体';
  }
  prepareFallback(){this.fallback??=image('stride');}
  fallbackMode(e:unknown){
    this.renderer?.close();
    this.renderer=undefined;
    this.status='舞台兼容模式 · '+String(e);
  }
  close(){this.closed=true;this.renderer?.close();}
  // A source change reloads the stage. Until then, the camera can reuse
  // the static harbor while each live actor keeps its own pose.
  private harbor(ctx:Brush,f:Frame){
    const {cast,renderer}=this;
    if(!renderer||f.ms>=release)return;
    if(!this.city){
      const still=cast.fork();
      const frame=sample(referenceScreen,0,0,false,[0,0]);
      frame.view={x:0,y:0,scale:1};
      layout(still,frame);
      for(const id of still.poses.keys())if(!this.still.has(id))still.poses.delete(id);
      const target=renderer.draw(still,frame,1);
      if(!target)return;
      this.city=canvas(frame.width,frame.height,c=>c.drawImage(target,0,0));
    }
    const {x,y,scale}=f.view;
    ctx.drawImage(this.city,x,y,this.city.width*scale,this.city.height*scale);
    for(const id of this.still)cast.poses.delete(id);
  }
  private paint(ctx:Brush,f:Frame,density:number,capture=false){
    const {cast}=this;
    layout(cast,f);
    if(!cast.poses.size){if(this.renderer)this.renderer.target.hidden=true;return;}
    try{
      this.harbor(ctx,f);
      // At distance, project the same sub-pixel tiles into the harbor
      // buffer. The close view resolves each layer in the live card pass.
      if(this.renderer&&f.ms<pushMs*.58){
        this.renderer.target.hidden=true;
        cast.paint(ctx);
        return;
      }
      // Switch sampling while the column covers the turn. Fine hair and
      // distant window frames need more than one sample per display pixel.
      const rearDensity=Math.min(1.5,1920/Math.max(f.width,f.height));
      const surface=this.renderer?.draw(cast,f,f.road?.rear?Math.max(rearDensity,density):density);
      if(surface){
        if(capture)ctx.drawImage(surface,0,0,f.width,f.height);
        else{
          surface.hidden=false;
        }
        return;
      }
    }catch(e){this.fallbackMode(e);}
    if(this.renderer)this.renderer.target.hidden=true;
    cast.paint(ctx);
  }
  freeze(f:Frame,density:number){
    const held=sample(f,release-.001,f.time-(f.ms-release),f.reduced,f.pointer);
    return canvas(Math.round(f.width*density),Math.round(f.height*density),ctx=>{
      ctx.scale(density,density);
      this.paint(ctx,held,density,true);
    });
  }
  draw(f:Frame,density:number){
    const {width:w,height:h,road:a}=f;
    const {surface,curtain}=this;
    if(surface.width!==Math.round(w*density)||surface.height!==Math.round(h*density)){
      surface.width=Math.round(w*density);
      surface.height=Math.round(h*density);
    }
    const ctx=surface.getContext('2d')!;
    ctx.setTransform(surface.width/w,0,0,surface.height/h,0,0);
    ctx.clearRect(0,0,w,h);
    this.paint(ctx,f,density);
    if(!a)return;
    if(!a.native&&!a.rear&&a.arrival>0){
      ctx.save();
      ctx.beginPath();
      ctx.rect(0,a.feet-a.scale*(a.arrival*65+1),w,h);
      ctx.clip();
      this.prepareFallback();
      drawExposure(ctx,this.fallback!,a.x,a.feet,a.scale,a.exposure);
      ctx.restore();
    }
    if(Math.abs(f.position-3.43)*direction.turn<.22){
      const fore=curtain.getContext('2d')!;
      fore.clearRect(0,0,w,h);
      curtain.hidden=false;
      curtain.style.zIndex='1';
      foreground(fore,this.cast,f,a);
    }
  }
}
