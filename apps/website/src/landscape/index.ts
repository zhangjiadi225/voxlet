import type { VoxletCompositor, VoxletEntitySource } from '@voxlet/web/runtime';
import { entities, localScenery, original, sceneFile } from '../story/assets';
import { flights } from '../journey/islands';
import { catalog } from './catalog';
import { extract, fragmentSamples, readEntity, type Model } from './geometry';
import { compose, open } from './native';

async function islandModels() {
  const edits=import.meta.glob<VoxletEntitySource>('./edits/*.json',{eager:true,import:'default'});
  const originals=localScenery?await extract(await original('islands'),catalog):undefined;
  const sources=originals?undefined:await entities('__edit/islands.json');
  return catalog.map((asset,i)=>{
    const edit=edits['./edits/'+asset.id+'.json'];
    if(edit)return readEntity(asset,edit);
    return originals?originals[i]:readEntity(asset,sources[asset.id]);
  });
}

export class Landscape {
  models:Model[]=[];
  fragments:ReturnType<typeof flights>=[];
  private renderer?:Awaited<ReturnType<typeof open>>;
  private closed=false;
  status='远景准备中';
  bytes?:Uint8Array;

  async mount(editing:boolean){
    let bytes:Uint8Array;
    if(editing){
      this.models=await islandModels();
      if(this.closed)return;
      this.fragments=flights(Object.fromEntries(this.models.map(model=>[model.asset.id,fragmentSamples(model)])));
      this.bytes=bytes=compose(this.models);
    }else{
      const [scene,samples]=await Promise.all([sceneFile('landscape'),entities('art/fragments.json')]);
      if(this.closed)return;
      this.fragments=flights(samples);
      bytes=scene;
    }
    const renderer=await open(bytes);
    if(this.closed){renderer.close();return;}
    this.renderer=renderer;
    this.status='引擎远景 · '+catalog.length+' 个独立资产';
  }

  render(c: VoxletCompositor, texture: number, progress: number) {
    const frame = this.renderer!.render(progress);
    if (frame) c.upload(texture, frame);
  }

  close(){this.closed=true;this.renderer?.close();}
}
