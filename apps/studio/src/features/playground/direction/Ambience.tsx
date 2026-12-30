import { useEffect, useRef } from 'react';
import type { Player } from '../usePerformance';
import { beginLights, resizeLights } from './light';
import { neon } from './port';
import { ember, lakeLight } from './metamorphosis';
import { foxLight } from './qingqiu';
import { forest, halo } from './realm';
import { trafficAt, rail, portScale } from '../../../registries/featured/nightport';
import { island } from '../../../registries/featured/island';
import { aura, foxFire, playInGrass } from './spirits';
import { bridge, lift } from './bridge';

export function Ambience({ player, id }: { player: Player; id: string }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const { stage, camera, follow, channels, stopFollow } = player;
  useEffect(() => {
    const engine = stage.current!;
    const c = canvas.current!.getContext('2d');
    if (!c) return;
    let frame = 0, height = 0, previous = 0;
    function draw() {
      frame = requestAnimationFrame(draw);
      const clock = engine.getPlaybackTelemetry();
      if (!c || !clock || document.hidden) return;
      resizeLights(c.canvas);
      if (!c.canvas.height) return;
      const t = (clock.sceneTimeMs ?? clock.clipClockMs) / 1000;
      const view = engine.getInspectionMeta()?.camera ?? camera.current!;
      if (follow !== undefined && !channels.current.has('view')) {
        const car = trafficAt(clock.clipClockMs / rail.duration,follow);
        if (car.scale < .3) stopFollow();
        else engine.sendPacket({cmd:'setCamera',...view,target:[car.x*portScale,car.y*portScale,(car.z+1)*portScale]});
      }
      beginLights(c);
      if (id === 'isometric') neon(c,view,t,channels.current.get('rail')?.value ?? 0,channels.current.get('light')?.value ?? 1);
      if (id === 'qingqiu') {
        const hidden=(key:string)=>channels.current.get(key)?.value ?? 0;
        if(player.book) lakeLight(c,view,t,hidden);
        else if(player.spirit.id==='jiuwei') foxLight(c,engine,view,t,1-hidden('cub'),1-hidden('guardian'));
        else for(const age of ['cub','guardian'] as const)ember(c,engine,view,player.spirit,age,t,1-hidden(age));
      }
      if (id === 'shanhai') {
        forest(c,view,t);
        const form=(id:string)=>channels.current.get(id)?.value ?? 0;
        playInGrass(engine,t,form);
        foxFire(c,engine,view,form('jiuwei'),t);
        island.forEach((pet,i)=>{
          const f=form(pet.id);
          aura(c,view,i,f,t);
          halo(c,view,i,f);
        });
      }
      if (id === 'anime') {
        const elapsed = clock.clipClockMs / 1000;
        const target = clock.clipId === 'fly' ? 72*lift(elapsed) : 0;
        if (height !== target) {
          // Bring the courier back down smoothly even when an action interrupts flight.
          const limit = Math.max(0,t-previous)*300;
          const z = clock.paused ? height : Math.max(target, height-limit);
          if (height !== z) {
            engine.sendPacket({ cmd:'setActorTransform', actor_id:clock.actorId, yaw:0, scale:1, duration_ms:0,
              position:[0,0,z] });
            const delta = z-height;
            view.target[2] += delta*1.14;
            view.ortho_height_voxels += delta*1.36;
            engine.sendPacket({ cmd: 'setCamera', ...view });
            height = z;
          }
        }
        previous = t;
        bridge(c,view,t,0,height,clock.clipId,elapsed);
      }
      c.restore();
    }
    frame = requestAnimationFrame(draw);
    return () => cancelAnimationFrame(frame);
  }, [stage,camera,id,follow,channels]);
  return <canvas className="pg-lights" aria-hidden="true" ref={canvas} />;
}
