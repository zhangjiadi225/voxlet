import type { VoxletCamera, VoxletStageHandle } from '@voxlet/web';
import { island, islandPoint, islandScale } from '../../../registries/featured/island.ts';
import { portScale, trainAt, footfall } from '../../../registries/featured/nightport.ts';
import { ease, pulse, ramp } from './light.ts';

export const cityView = (x: number,y: number,z: number,h: number,yaw: number,pitch: number): VoxletCamera => ({
  target:[x,y,z],ortho_height_voxels:h,yaw_rad:yaw,pitch_rad:pitch,
});
export const valleyView = (x: number,y: number,z: number,h: number,yaw: number,pitch: number): VoxletCamera => ({
  target:islandPoint(x,y,z),ortho_height_voxels:h*islandScale,yaw_rad:yaw,pitch_rad:pitch,
});

// The same schedule drives the physical locks, hoist, train and signal lamps.
// Leave the rail unoccupied until the underside of the market is clear.
export function railCue(t: number) {
  return {
    unlock: ease(t,4.25,5.56)-ease(t,16.6,17.54),
    lift: ease(t,5.88,9.06)-ease(t,12.92,16.58),
    train: ramp(t,8.8,12.9),
  };
}
export function dispatch(engine: VoxletStageHandle, actor: string, t: number, previous=t) {
  const {train,lift,unlock}=railCue(t);
  for (const [actor_id,name,value] of [[actor,'unlock',unlock],[actor,'lift',lift],['yard','lift',lift],['yard','train',train]] as const) {
    engine.sendPacket({cmd:'setAgentParam',actor_id,name,value});
  }
  // The illuminated sign pulses before the brakes open. Reset the native
  // particle override immediately on rewind and after the crest has passed.
  if(t===0 || (t>=4.13 && previous<=6.04)){
    const phase=ramp(t,4.13,6.04);
    engine.sendPacket({cmd:'setActorParticles',actor_id:'koi',motion:'ripple',progress:phase===1?0:phase});
  }
  if(previous>=t)return;
  const emit=(at:number,x:number,y:number,z:number,size:number,speed:number,spray=false)=>{
    if(previous>=at||at>t)return;
    engine.sendPacket({cmd:'spawnParticleBurst',origin:[x*portScale,y*portScale,z*portScale],
      count:spray?44:112,speed:speed*portScale,spread:Math.PI,gravity:-portScale*(spray?14:27),
      drag:spray?1.7:1.24,size:size*portScale,emissive:.88,bounce:.17,lifetime_sec:spray?.36:.61,
      color_rgba:spray?[158,238,255,230]:[255,244,188,255],
      end_color_rgba:spray?[87,187,233,0]:[255,63,12,0]});
  };
  for(let i=0;i<5;i++){
    const {x,y,z,t:at}=footfall(i);
    emit(at+.025,x,y,z+.024,.027,3.7,true);
  }
  for(const side of [-1,1]){
    emit(6.18,side*40,-19.75,40,.07,12);
    emit(9.04,side*40,-18,59,.08,17);
    emit(16.62,side*40,-18,33,.074,11);
  }
  // The front axle strikes the expansion joints in travel order.
  for(let i=0;i<12;i++){
    const at=9.6+i*.181;
    emit(at,trainAt(railCue(at).train).x+6,-15.6,30.48,.046,9.8);
  }
}

export const gathering = valleyView(0,0,6.28,28.08,0,.397);
export const transformation = 5;
export const flights: Record<string,number> = {
  jiuwei:8.26, huodou:11.33, feifei:11.68, baize:12.09, feiyi:12.36,
  danfeng:14.38, bifang:14.74, dijiang:15.12, yinglong:16.73, kun:17.28,
};

export function dragonFlight(f: number): VoxletCamera['target'] {
  if(f<=.16||f>=.987)return [0,0,0];
  const leap=ease(f,.16,.553)*(1-ease(f,.58,.987));
  const sweep=Math.sin(Math.PI*ease(f,.361,.91));
  return [leap*3.82-sweep*.415, leap*4.43,leap*3.23+sweep*1.591];
}

// Account for creatures launching away from their original perch. The
// co-ordinates also drive the local light source and the inspection camera.
export function positionOf(id: string, f: number): [number,number,number] {
  const [x,y,z]=island.find(p=>p.id===id)!.at;
  const form=ease(f,.2,.81);
  if (id==='kun') {
    const flow=ease(f,.28,.866);
    return [x-2.06*flow,y+3.22*flow,z+1.05+7.17*flow-.65*pulse(f,.202,.089)];
  }
  if (id==='danfeng') return [x+3.3*form,y-1.2*form,z+1.6+6.56*form];
  if (id==='bifang') return [x-.88*form,y-.56*form,z+1.52+1.79*form];
  if (id==='dijiang') return [x,y,z+1.48+1.24*form];
  if (id==='yinglong') {
    const [dx,dy,dz]=dragonFlight(f);
    return [x+dx,y+dy,z+1.39+2.25*form+dz];
  }
  if (id==='feiyi') return [x,y,z+1.33+1.22*form];
  const leap=ease(f,.24,.525)*(1-ease(f,.67,.808));
  const fox=id==='jiuwei';
  return [x+(fox?.64:0)*form, y-(fox?1:.65)*form, z+1.58+(fox?1.86:1.15)*form+leap*(fox?2.27:1.4)];
}

export function petView(id: string, camera: VoxletCamera, f=0): VoxletCamera {
  const pet=island.find(p=>p.id===id);
  if (!pet) return camera;
  const [x,y,z]=positionOf(id,f);
  const width: Record<string,number>={jiuwei:9.32,huodou:6.98,feifei:8.6,baize:8.95,kun:15.3,
    danfeng:10.46,yinglong:9.72,bifang:8.88,dijiang:7.5,feiyi:7.82};
  const aerial=id==='kun'||id==='danfeng';
  const adult=ease(f,.18,.74);
  const h=5.4+(width[id]-5.4)*adult;
  const yaw=pet.yaw*Math.PI/180*.69*(aerial?1-adult:1);
  const peek: Record<string, [number,number,number]>={
    baize:[-.33,.473,.93],feifei:[.114,.276,.54],yinglong:[-.024,.421,.53],
    feiyi:[.07,.547,.35],bifang:[-.26,.344,.18],dijiang:[-.149,.455,.31],
    huodou:[-.435,.241,.12],jiuwei:[.183,.267,.31],kun:[.03,.165,.14],danfeng:[-.187,.268,.22],
  };
  const [orbit,pitch,rise]=peek[id];
  return valleyView(x,y-.18,z+rise*adult,h,
    (yaw-.175)*(1-adult)+orbit*adult+.187*Math.sin(f*Math.PI),
    (pitch-.041)+.046*adult);
}
