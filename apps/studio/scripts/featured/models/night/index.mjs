import { portCamera,portScale,rail } from '../../../../src/registries/featured/nightport.ts';
import { plate } from '../../images.mjs';
import { sculpture } from '../surface.mjs';
import { towers,skyline } from './gorge.mjs';
import { winch,skyTraffic } from './winch.mjs';
import { railYard } from './rail.mjs';
import { noodleHouse } from './noodle.mjs';
import { messenger } from './messenger.mjs';

export function nightPort(){
  const scene=sculpture('vertical-city','Night Port',portCamera,rail.duration);
  const {source,cast}=scene;
  const art=plate('gorge');
  const fish=sculpture('koi','Koi',portCamera,rail.duration);
  towers(scene,art,fish);
  skyTraffic(scene);
  winch(scene,plate('noodle'));
  const extra={koi:()=>fish.source};
  cast.assets.koi={directory:'koi',rep:'solid'};
  cast.actors.koi={asset:'koi',action:'idle'};
  const acts={
    skyline:part=>skyline(part,art),
    sunset:part=>skyline(part,plate('afterglow'),true),
    yard:railYard, shop:noodleHouse, courier:messenger,
  };
  for(const [id,model] of Object.entries(acts)){
    cast.assets[id]={directory:id,rep:'solid'};
    cast.actors[id]={asset:id,action:'idle',position:[0,id==='sunset'?-1.5*portScale:0,0]};
    extra[id]=()=>{
      const part=sculpture(id,id,portCamera,rail.duration);
      model(part);
      return part.source;
    };
  }
  for(const actor of Object.values(cast.actors)) actor.scale=portScale;
  cast.environment={base_ground_z:0,staging:{surfaces:[
    {actor:'sunset',param:'day',reveal:{kind:'noise',seed:283},keys:[{ms:0,progress:0}]},
  ]}};
  return {source,cast,extra};
}
