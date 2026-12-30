import type { VoxletCamera, VoxletStageHandle } from '@voxlet/web';
import { portScale, trainAt, footfall } from '../../../registries/featured/nightport.ts';
import { ease, ramp } from './light.ts';

export const cityView = (x: number,y: number,z: number,h: number,yaw: number,pitch: number): VoxletCamera => ({
  target:[x,y,z],ortho_height_voxels:h,yaw_rad:yaw,pitch_rad:pitch,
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
