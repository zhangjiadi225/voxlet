import { qingqiuCamera } from '../../../../src/registries/featured/qingqiu.ts';
import { spirits, spiritOf, perch, placement } from '../../../../src/registries/featured/bestiary.ts';
import { plate } from '../../images.mjs';
import { sculpture } from '../surface.mjs';
import { pairedPlate } from './plate.mjs';
import { guardian } from './guardian.mjs';
import { cub } from './cub.mjs';
import { shore } from './shore.mjs';
import { lake } from './lake.mjs';

// The sanctuary and individual sessions use the exact same actors. Only
// their sample spacing, initial visibility and blocking change with the shot.
export async function qingqiu(id='jiuwei') {
  const group=id==='lake';
  const world=sculpture(group?'wanling':'qingqiu',group?'Starfall Lake':'Qingqiu',qingqiuCamera);
  const {source,cast}=world;
  const extra={};
  const surfaces=[];
  cast.environment={base_ground_z:0,staging:{surfaces}};
  if (group) lake(world,plate('lake'));
  for(const pet of group ? spirits : [spiritOf(id)]) {
    const art=pairedPlate(pet.id);
    const fox=pet.id==='jiuwei';
    const rig=fox ? {cub,guardian} : await import('./'+pet.id+'.mjs');
    if(!group) shore(world,fox ? art : plate('qingqiu'),art);
    for (const age of ['cub','guardian']) {
      const key=group ? pet.id+'_'+age : age;
      const visible=Number(!group || age==='cub');
      extra[key]=()=>{
        const spacing=group?(age==='cub'?4:6):0;
        const actor=rig[age](sculpture(key,key,qingqiuCamera),{...art,stride:spacing});
        actor.params.presence={kind:'scalar',min:0,max:1,default_value:visible,allow_host:true};
        return actor;
      };
      surfaces.push({actor:key,param:'presence',reveal:{kind:'noise',seed:831},
        keys:[{ms:0,progress:visible}]});
      const {position,scale}=group?perch(pet,age):placement(pet,age);
      cast.assets[key]={directory:key,rep:'solid'};
      cast.actors[key]={asset:key,action:'idle',position,scale};
    }
  }
  return {source,cast,extra};
}
