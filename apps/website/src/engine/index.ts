import init, { WasmVoxletEngine } from '@voxlet/web-full/wasm';
import binary from '@voxlet/web-full/wasm/voxlet_ffi_bg.wasm?url';
import {
  sendEffectCommand, stepObserved, VoxletEffects,
  type VoxletHostPacket,
} from '@voxlet/web-full/runtime';
import { image, sceneFile } from '../story/assets';
import { arrival, direction, ease, seedAt, sideActor, type Frame } from '../story/shots';
import { pixelX, prepareScene, walkX } from './source';
import { lanternGlow } from '../dragon/light';
import { flightJoint } from '../dragon/study/tracks';
import { leftFacing } from './brush';
import { inLantern, voyage } from './voyage';
import { footlights } from './footlights';
import { paintLight } from './light';

export type LiveStage = Awaited<ReturnType<typeof mount>>;
type Rendering = 'scene' | 'lights';

function camera(f: Frame): VoxletHostPacket {
  const actor = sideActor(f);
  if (actor) {
    const { feet, scale } = actor;
    const x=f.flight?f.width-actor.x:actor.x;
    const travel=f.flight?0:f.road?.travel??0;
    // Keep the side view registered to the boot contact. The world-space
    // actor, the camera and the stones all advance by the same distance.
    return {
      cmd: 'setCamera', yaw_rad: 0, pitch_rad: 0, ortho_height_voxels: f.height / scale,
      target: [walkX + travel + (f.width / 2 - x) / scale, 0, (feet - f.height / 2) / scale],
    };
  }
  if(f.ms>=seedAt&&f.ms<arrival){
    return {cmd:'setCamera',target:[pixelX,0,0],yaw_rad:.25+(f.ms-seedAt)*.003,
      pitch_rad:.48,ortho_height_voxels:120};
  }
  if ((!f.intro && !f.gift) || f.cubeSize < 2) {
    return {
      cmd: 'setCamera', target: [0,0,0],
      yaw_rad: 0, pitch_rad: 0, ortho_height_voxels: 120,
    };
  }
  const pitch = .55;
  const span = f.height * 20 / f.cubeSize;
  // Offset along camera-up so the model sits exactly over its accessible button.
  const offset = (f.cubeY / f.height - .5) * span;
  const right = (f.width*.5 - f.cubeX) * span/f.height;
  return {
    cmd: 'setCamera', yaw_rad: f.yaw, pitch_rad: pitch, ortho_height_voxels: span,
    target: [
      pixelX - Math.sin(f.yaw) * Math.sin(pitch) * offset + Math.cos(f.yaw)*right,
      Math.cos(f.yaw) * Math.sin(pitch) * offset + Math.sin(f.yaw)*right,
      Math.cos(pitch) * offset,
    ],
  };
}

export async function mount(canvas: HTMLCanvasElement, editing: boolean) {
  await init({ module_or_path: binary });
  const engine = await WasmVoxletEngine.createOnCanvas(canvas, 1);
  const send = (packet: VoxletHostPacket) => engine.sendPacket(JSON.stringify(packet));
  let scene: ReturnType<typeof prepareScene> | undefined;
  let loaded = false;
  try {
    try {
      if (editing) {
        const courier=image('courier');
        await courier.decode();
        const composed=prepareScene(courier);
        engine.loadVxc(composed.bytes);
        scene = composed;
      } else {
        // Director exports the same bytes it loaded. Visitors only decode
        // the scene, never serialise the 320k individual painted points.
        engine.loadVxc(await sceneFile('after-rain'));
      }
      loaded = true;
    } catch (error) {
      console.warn('Voxlet artwork unavailable. Keeping the native light pass.', error);
      engine.loadEmptyStage();
    }
    send({ cmd: 'setRenderStyle', transparent_bg: true, sprite_lighting: 0, parallax_strength: 0, dof_strength: 0 });
  } catch (error) {
    engine.free();
    throw error;
  }

  let lastShot = -1;
  let moved=false,pitched=false;
  function perform(f: Frame) {
    const flight=f.flight;
    const actor=sideActor(f);
    const travel=flight?0:f.road?.travel??0;
    // The last stepping stone, the light in the dark and the final
    // punctuation are one rigid 3D actor, projected into three views.
    const pad=flight?.pads[flight.pads.length-1];
    const period=!!actor&&f.finale.lit>0&&!f.drawing?.custom;
    if(pitched&&!period){
      send({cmd:'setBonePreview',actor_id:'ember',bone_id:'core',rotation_quat:null});
      pitched=false;
    }
    if(flight&&pad&&pad.solid>0){
      const size=Math.max(.001,pad.solid);
      send({cmd:'setActorTransform',actor_id:'ember',yaw:.44*size,scale:size,
        position:[walkX+(flight.x-pad.x)/flight.scale,0,
          (flight.feet-pad.y)/flight.scale-6*size],duration_ms:0});
      moved=true;
    }else if(f.ms>=seedAt&&f.ms<arrival){
      const age=f.ms-seedAt;
      const size=ease(0,146,age)*(1-ease(157,368,age));
      send({cmd:'setActorTransform',actor_id:'ember',position:[pixelX,0,0],yaw:0,
        scale:Math.max(.001,.193*size*Math.min(1,f.width/f.height)),duration_ms:0});
      moved=true;
    }else if(actor&&period){
      // Tilt the cube into view locally, so orbiting the punctuation
      // never rolls the shared camera, the character or the sea.
      const s=Math.sin(.275),c=Math.cos(.275);
      const u=Math.sin(f.yaw*.5),v=Math.cos(f.yaw*.5);
      send({cmd:'setBonePreview',actor_id:'ember',bone_id:'core',rotation_quat:[s*v,-s*u,c*u,c*v]});
      pitched=true;
      send({cmd:'setActorTransform',actor_id:'ember',yaw:0,
        position:[walkX+travel+(f.cubeX-actor.x)/actor.scale,0,(actor.feet-f.cubeY)/actor.scale],
        scale:Math.max(.001,f.finale.lit*f.cubeSize/(18.5*actor.scale)),duration_ms:0});
      moved=true;
    }else if(moved){
      send({cmd:'resetActorTransform',actor_id:'ember'});
      moved=false;
    }
    if (actor) {
      const { clip, clipTime } = actor;
      send({ cmd: 'setActorTransform', actor_id: 'walker', position: [walkX + travel, 0, 0],
        yaw: 0, scale: 1, duration_ms: 0 });
      send({ cmd: 'seekActorTimeMs', actor_id: 'walker', clip_id: clip, time_ms: clipTime });
      const age=f.walkMs;
      const wind=flight?-21*flight.push:18*(1-ease(-245,95,age))-5*ease(0,92,age)*(1-ease(92,285,age));
      const look=f.road?11*Math.sin(Math.PI*ease(.02,.34,f.finale.carry))-6*f.finale.wide:0;
      const pose=flightJoint(clip,clipTime,wind,look);
      if(pose)send({cmd:'setBonePreview',actor_id:'walker',...pose});
    }
  }
  const sparks=footlights(command=>sendEffectCommand(engine,command));
  let frameId = 0;
  let submissions = 0;
  let lights = new VoxletEffects(1, 1);
  const mode: Rendering = loaded ? 'scene' : 'lights';
  return {
    mode,
    scene,
    inspect() {
      const perf = engine.getPerformanceJson();
      return {
        frameId, submissions, lights: lights.count, ...JSON.parse(perf || '{}'),
      };
    },
    draw(f: Frame) {
      const density = Math.min(devicePixelRatio, 1.75, 1680 / Math.max(f.width, f.height));
      if (!frameId || lights.width !== f.width || lights.height !== f.height) {
        lights = new VoxletEffects(f.width, f.height);
        canvas.width = Math.max(16, Math.round(f.width * density));
        canvas.height = Math.max(16, Math.round(f.height * density));
        engine.resize(canvas.width, canvas.height);
      }
      if (lastShot !== f.shot) {
        sendEffectCommand(engine, { op: 'clear' });
        if(lastShot<0)send({cmd:'setSurfelStyle',outline:false,lod_bias:1,use_compute_skin:true});
        lastShot = f.shot;
      }
      send(camera(f));
      if (loaded) perform(f);
      const timeMs = Math.floor(f.ms);
      sendEffectCommand(engine, { op: 'clock', timeMs });
      if(loaded)sparks(f,density);
      const actor=sideActor(f);
      const brush=f.flight?leftFacing(lights,f.width):lights;
      paintLight(brush, f,loaded);
      // One submission owns pose, effects and camera. A lost surface does not
      // count as a frame and the next tick samples the current playhead again.
      const { frame } = stepObserved(engine, 0, observed => {
        if (loaded && actor) {
          const {scale}=actor;
          const power=.66*direction.light*direction.wick;
          const wick=lanternGlow(observed, lights, 'walker', scale, power, f.drawing?.tint);
          if(wick){
            const point:[number,number]=[f.flight?f.width-wick[0]:wick[0],wick[1]];
            inLantern(brush,f,point);
            voyage(brush,f,point);
          }
        }
        return lights;
      });
      if (frame) {
        frameId = frame.frameId;
        submissions++;
      }
      return !!frame;
    },
    close: () => engine.free(),
  };
}
