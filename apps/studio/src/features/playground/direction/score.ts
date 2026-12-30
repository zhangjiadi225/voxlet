import type { VoxletCamera, VoxletStageHandle } from '@voxlet/web';
import { ECLIPSE_SECONDS } from './eclipse/timing';
import { island } from '../../../registries/featured/island';
import { awaken } from '../stage';
import { ease, flare, gold, pulse, ramp, type Pen } from './light';
import { scaleShot } from '../../../registries/featured/nightport';
import { spiritOf } from '../../../registries/featured/bestiary';
import { encounter, encounterSeconds, gatheringScene } from './qingqiu';
import { starfield } from './sky';
import { dispatch, flights, transformation } from './world';
import { nightTrain, neon } from './port';
import { awakening, forest, halo, weather } from './realm';
import { aura, foxFire, playInGrass, procession, wake } from './spirits';
import { bridge, lift, stride } from './bridge';

interface Score { name: [string, string]; duration: number }
export const scores: Record<string, Score> = {
  particle: { name: ['Solar collapse', '日冕坍缩'], duration: ECLIPSE_SECONDS },
  anime: { name: ['Across the stars', '逐星而行'], duration: 11.72 },
  isometric: { name: ['2:17 AM', '凌晨两点十七分'], duration: 18 },
  'hibit-3d': { name: ['Star forge', '繁星落墨'], duration: 8.7 },
  qingqiu: { name: ['Nine tails', '三尾化九'], duration: encounterSeconds },
  shanhai: { name: ['Awakening', '万灵初醒'], duration: 25 },
};

export function featureScore(id:string, spirit?:string):Score {
  if(id!=='qingqiu')return scores[id];
  return {name:spirit==='lake'?['Starfall','万灵同醒']:spiritOf(spirit??'').score,duration:encounterSeconds};
}

export interface Stage {
  spirit?:string;
  player: VoxletStageHandle;
  camera: VoxletCamera;
  actor: string;
}

// Both clocks below are in seconds. Edge-triggered events cannot be skipped
// by a slow frame or repeated by a pause at the peak of an impact.
export function direct(id: string, stage: Stage, c: Pen, previous: number, t: number) {
  const { player, actor, camera } = stage;
  const hit = (mark: number) => previous < mark && t >= mark;
  const setView = (view: VoxletCamera) => player.sendPacket({ cmd: 'setCamera', ...view });
  const lens = (zoom: number, yaw: number, pitch: number) => setView({
    ...camera, yaw_rad: camera.yaw_rad + yaw, pitch_rad: camera.pitch_rad + pitch,
    ortho_height_voxels: camera.ortho_height_voxels / zoom,
  });
  if (id === 'anime') {
    const play = (clip_id: string) => player.sendPacket({ cmd: 'playActorClip', actor_id: actor, clip_id });
    if (hit(0)) play('glance');
    if (hit(3.16)) play('fly');
    if (hit(9.36)) play('celebrate');
    const flight = lift(t-3.16);
    const x = stride(t) + 460*ease(t,4.09,8.36);
    const z = flight*122;
    player.sendPacket({ cmd: 'setActorTransform', actor_id: actor, yaw: 0, scale: 1, duration_ms: 0, position: [x,0,z] });
    const run = ease(t,.04,.89)*(1-ease(t,1.75,3.16));
    const view = { ...camera, target: [x+52*run,-97,202+z*.82+36*flight] as VoxletCamera['target'],
      ortho_height_voxels: 493 + 54*ease(t,9.15,9.8) + 83*run + 193*ease(t,3.25,4.59)*(1-ease(t,7.59,9.18)),
      yaw_rad: -.19*run + flight*.75*Math.sin((t-5.94)*1.14),
      pitch_rad:.106+.12*flight };
    setView(view);
    const [clip,elapsed] = t<3.16 ? ['glance',t] as const : t<9.36 ? ['fly',t-3.16] as const : ['celebrate',t-9.36] as const;
    bridge(c,view,t,x,z,clip,elapsed);
    flare(c,0,.354,.48,gold,pulse(t,4.24,.19)+pulse(t,8.24,.21));
  } else if (id === 'isometric') {
    const view=scaleShot(nightTrain(t));
    setView(view);
    dispatch(player,actor,t,previous);
    neon(c,view,t,t,1);
  } else if (id === 'hibit-3d') {
    // Both actors, the tip reveal and the light track share the inspection clock.
    const ms = 6800 + 5550 * ramp(t, 0, 3.47) + 2040 * ease(t, 3.47, 4.68) + 2630 * ramp(t, 4.68, 8.7);
    player.sendPacket({ cmd: 'seekTimeline', group: 'inspection', time_ms: Math.round(ms) });
    const orbit = ease(t, 4.7, 8.4);
    lens(1 + .28 * pulse(t, .2, 1.13) - .09 * pulse(t, 4.32, .9) - .20 * pulse(t, 6.75, 1.15), -.18 * (1 - ease(t, 0, 2))
      + Math.sin(orbit * Math.PI) * 1.05, .22 * Math.sin(orbit * 6.28));
    starfield(c, t);
    flare(c, -.105, -.066, .39, gold, pulse(t, 4.5, .23));
  } else if (id === 'qingqiu') {
    if(stage.spirit==='lake') gatheringScene(c,player,previous,t);
    else encounter(c,player,previous,t,spiritOf(stage.spirit??''));
  } else if (id === 'shanhai') {
    const view=awakening(t);
    setView(view);
    const form=(id:string)=>ramp(t,flights[id],flights[id]+transformation);
    procession(player,t);
    playInGrass(player,t,form);
    forest(c,view,t);
    wake(c,view,t);
    foxFire(c,player,view,form('jiuwei'),t);
    weather(c,t);
    island.forEach((pet,i)=>{
      const start=flights[pet.id];
      if (t < start || previous >= start+transformation) return;
      const progress=ramp(t,start,start+transformation);
      player.sendPacket({cmd:'setAgentParam',actor_id:pet.id,name:pet.id,value:progress});
      halo(c,view,i,progress);
      aura(c,view,i,progress,t);
      if (hit(start+(i===0?4.2:4.036))) awaken(player,pet.id,view);
    });
  }
}
