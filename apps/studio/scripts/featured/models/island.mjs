import { island, islandCamera, islandScale } from '../../../src/registries/featured/island.ts';
import { sculpture } from './surface.mjs';
import { valley } from './valley/index.mjs';
import { fox } from './spirits/fox/index.mjs';
import { huodou } from './spirits/wild/huodou.mjs';
import { feifei } from './spirits/wild/feifei.mjs';
import { baize } from './spirits/wild/baize.mjs';
import { bifang } from './spirits/sky/bifang.mjs';
import { kun } from './spirits/sky/kun.mjs';
import { feiyi } from './spirits/sky/feiyi.mjs';
import { yinglong } from './spirits/sky/yinglong.mjs';
import { danfeng } from './spirits/sky/danfeng.mjs';
import { dijiang } from './spirits/sky/dijiang.mjs';

const species = { jiuwei:fox, huodou, feifei, baize, bifang, kun, feiyi, yinglong, danfeng, dijiang };

// Compile each animal independently. Stage placement, picking and motion
// use the same perch, even when a character has left the ground.
export function creature(pet) {
  const scene=sculpture(pet.id,pet.en,islandCamera);
  // Keep the root marker at its own perch. A marker at the world origin
  // would stretch every animal's computed bounds across half the valley.
  const [x,y,z]=pet.at;
  scene.joint('shore').dot([x,y,z-.047],[0,0,1],.003,'2c5226');
  species[pet.id](scene,pet,island.indexOf(pet));
  return scene.source;
}

export function sanctuary() {
  const scene=sculpture('valley-of-the-ten','Ten Spirits',islandCamera);
  valley(scene,island);
  const { cast }=scene;
  const extra={};
  cast.actors.subject.scale=islandScale;
  for (const pet of island) {
    extra[pet.id]=()=>creature(pet);
    cast.assets[pet.id]={directory:pet.id,rep:'solid'};
    cast.actors[pet.id]={asset:pet.id,action:'idle',scale:islandScale};
  }
  return { source:scene.source, cast, extra };
}
