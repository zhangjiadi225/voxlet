import { sceneFile } from '../story/assets';
import { extract, width, height, type Model } from './geometry';
import { poses, growth } from './layout';

type Renderer = Awaited<ReturnType<typeof import('./native').open>>;
type Brush = CanvasRenderingContext2D;

// Same local points, staging and hierarchy on machines without WebGPU.
// Each layer only paints points whose growth threshold just changed.
function layer({bounds:[left,top,w,h],dots}: Model) {
  const canvas=document.createElement('canvas');
  canvas.width=Math.ceil(w)+6;
  canvas.height=Math.ceil(h)+6;
  const c=canvas.getContext('2d')!;
  const sorted=dots.slice().sort((a,b)=>a.rank-b.rank);
  let end=0;
  return (ctx: Brush,value:number)=>{
    if(end && sorted[end-1].rank>value){
      end=0;
      c.clearRect(0,0,canvas.width,canvas.height);
    }
    while(end<sorted.length && sorted[end].rank<=value) {
      const p=sorted[end++];
      const size=Math.ceil(p.radius);
      c.fillStyle='#'+p.rgb.toString(16).padStart(6,'0');
      c.fillRect(p.x-left+2,p.y-top+2,size,size);
    }
    ctx.drawImage(canvas,left-2,top-2);
  };
}

export class Landscape {
  private atlas!:HTMLImageElement;
  load(atlas:HTMLImageElement){this.atlas=atlas}
  models:Model[]=[];
  private renderer?:Renderer;
  private reflection?:Brush;
  private layers=new WeakMap<Model,ReturnType<typeof layer>>();
  private closed=false;
  status='远景准备中';
  bytes?:Uint8Array;

  async mount(native:boolean,editing:boolean,wake:()=>void){
    try{
      await this.atlas.decode();
      if(this.closed)return;
      this.models=await extract(this.atlas);
      if(this.closed)return;
      if(native){
        const api=await import('./native');
        const bytes=editing?api.compose(this.models):await sceneFile('landscape');
        const renderer=await api.open(bytes);
        if(this.closed){renderer.close();return;}
        this.renderer=renderer;
        if(editing)this.bytes=bytes;
        this.status='引擎远景 · '+this.models.length+' 个独立资产';
      }else this.status='兼容模式 · 独立远景';
    }catch(error){this.fallback(error);}
    wake();
  }

  private fallback(error:unknown) {
    this.renderer?.close();
    this.renderer=undefined;
    this.status='远景兼容模式 · '+String(error);
    console.warn(this.status);
  }

  render(ctx:Brush,progress:number,capture=false){
    if(this.renderer) {
      try {
        const frame=this.renderer.render(progress);
        if(frame){ctx.drawImage(frame,0,0);return frame;}
      } catch(error){this.fallback(error);}
    }
    // The reflection and the shore must share the same exposure.
    if(capture){
      if(!this.reflection){
        const canvas=document.createElement('canvas');
        canvas.width=width;
        canvas.height=height;
        this.reflection=canvas.getContext('2d')!;
      }
      this.reflection.clearRect(0,0,width,height);
      this.paint(this.reflection,progress);
      ctx.drawImage(this.reflection.canvas,0,0);
      return this.reflection.canvas;
    }
    this.paint(ctx,progress);
  }

  private paint(ctx:Brush,progress:number){
    for(const model of this.models){
      const a=poses.get(model.asset.id)!;
      const value=growth(a,progress);
      if(!value)continue;
      let draw=this.layers.get(model);
      if(!draw)this.layers.set(model,draw=layer(model));
      ctx.save();
      ctx.translate(a.x,a.y);
      ctx.scale(a.scale,a.scale);
      draw(ctx,value);
      ctx.restore();
    }
  }

  close(){this.closed=true;this.renderer?.close();}
}
