import init, { WasmVoxletEngine } from '@voxlet/web-full/wasm';
import binary from '@voxlet/web-full/wasm/voxlet_ffi_bg.wasm?url';
import {
  sendEffectCommand, stepObserved, VoxletEffects,
  type VoxletHostPacket,
} from '@voxlet/web-full/runtime';
import { image, sceneFile } from '../story/assets';
import { direction, ease, type Frame } from '../story/shots';
import { pixelX, prepareScene, walkX } from './source';
import { lanternGlow } from '../dragon/light';
import { footlights } from './footlights';
import { paintLight } from './light';

export type LiveStage = Awaited<ReturnType<typeof mount>>;
type Rendering = 'scene' | 'lights';

function camera(f: Frame): VoxletHostPacket {
  if (f.road && !f.road.rear) {
    const { x, feet, scale, travel } = f.road;
    // Keep the side view registered to the boot contact. The world-space
    // actor, the camera and the stones all advance by the same distance.
    return {
      cmd: 'setCamera', yaw_rad: 0, pitch_rad: 0, ortho_height_voxels: f.height / scale,
      target: [walkX + travel + (f.width / 2 - x) / scale, 0, (feet - f.height / 2) / scale],
    };
  }
  if (f.shot !== 5) {
    return {
      cmd: 'setCamera', target: [0,0,0],
      yaw_rad: 0, pitch_rad: 0, ortho_height_voxels: 120,
    };
  }
  const pitch = .55;
  const span = f.height * 20 / f.cubeSize;
  // Offset along camera-up so the model sits exactly over its accessible button.
  const offset = (f.cubeY / f.height - .5) * span;
  return {
    cmd: 'setCamera', yaw_rad: f.yaw, pitch_rad: pitch, ortho_height_voxels: span,
    target: [
      pixelX - Math.sin(f.yaw) * Math.sin(pitch) * offset,
      Math.cos(f.yaw) * Math.sin(pitch) * offset,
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
  let arrival = 1;
  function perform(f: Frame) {
    if (f.road && !f.road.rear) {
      const { travel, clip, clipTime } = f.road;
      const amount=ease(0,.34,f.road.arrival);
      if (arrival !== amount) {
        arrival=amount;
        send({ cmd: 'setAgentParam', actor_id: 'walker', name: 'arrival', value: arrival });
      }
      send({ cmd: 'setActorTransform', actor_id: 'walker', position: [walkX + travel, 0, 0],
        yaw: 0, scale: 1, duration_ms: 0 });
      send({ cmd: 'seekActorTimeMs', actor_id: 'walker', clip_id: clip, time_ms: clipTime });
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
      if (lights.width !== f.width || lights.height !== f.height) {
        lights = new VoxletEffects(f.width, f.height);
        canvas.width = Math.max(16, Math.round(f.width * density));
        canvas.height = Math.max(16, Math.round(f.height * density));
        engine.resize(canvas.width, canvas.height);
      }
      if (lastShot !== f.shot) {
        sendEffectCommand(engine, { op: 'clear' });
        send({ cmd: 'setSurfelStyle', outline: f.shot === 5, lod_bias: 1, use_compute_skin: true });
        lastShot = f.shot;
      }
      send(camera(f));
      if (loaded) perform(f);
      const timeMs = Math.floor(f.ms);
      sendEffectCommand(engine, { op: 'clock', timeMs });
      if(loaded)sparks(f,density);
      paintLight(lights, f);
      // One submission owns pose, effects and camera. A lost surface does not
      // count as a frame and the next tick samples the current playhead again.
      const { frame } = stepObserved(engine, 0, observed => {
        if (f.road && !f.road.rear) lanternGlow(observed, lights, 'walker', f.road.scale, .66 * direction.light * direction.wick * f.road.arrival);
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
