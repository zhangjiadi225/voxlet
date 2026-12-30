import type {
  VoxletCamera, VoxletParticleMotion, VoxletParticleParams, VoxletStoryboardEvent as Cue,
  VoxletStoryboardEventKind as Event,
} from '@voxlet/web';
import { featuredPresentation, visitorCamera } from '../../registries/featured/presentation.ts';
import { scaleShot } from '../../registries/featured/nightport.ts';
import type { StudioExample } from '../../registries/showcaseRegistry.ts';
import { parseStoryboard, type SceneState } from '../../playback/index.ts';

type Point = VoxletCamera['target'];
type Colour = VoxletParticleParams['color_rgba'];
const gold: Colour = [255, 205, 87, 255];
const ice: Colour = [85, 236, 255, 255];
const rose: Colour = [255, 101, 68, 255];

function sparks(origin: Point, color: Colour, speed: number, size: number, lifetime: number,
  gravity: number, spread = Math.PI): VoxletParticleParams {
  return {
    origin, color_rgba: color, speed, size, spread, gravity, lifetime_sec: lifetime,
    end_color_rgba: color === ice ? [52, 119, 255, 0] : [255, 73, 39, 0],
    drag: 1.3, emissive: .86, bounce: 0,
  };
}

// Author each opening against its cast's actual world units. Cuts, pose changes
// and lights are ordinary editor cues, resolved identically for preview and export.
export function makeBoard(spec: StudioExample, title: string, initial: SceneState) {
  const look = featuredPresentation(spec.subject);
  const scene: SceneState = {
    ...initial, night: look?.night ?? 0, fitFrame: false,
    style: { ...initial.style, sprite_lighting: 0, transparent_bg: true },
  };
  if (look?.raw) scene.surface = { outline: false, lod_bias: 1, use_compute_skin: true };
  const events: Cue[] = [];
  const add = (time_ms: number, event: Event) => events.push({ time_ms, event });
  const motion = (at: number, id: VoxletParticleMotion, duration_ms: number) =>
    add(at, { kind: 'play_actor_particles', actor_id: scene.actor, motion: id, duration_ms });
  const burst = (at: number, count: number, light: VoxletParticleParams) =>
    add(at, { kind: 'spawn_particle_burst', count, ...light });
  const stream = (start: number, stop: number, rate: number, light: VoxletParticleParams) => {
    add(start, { kind: 'set_particle_emitter', enabled: true, rate, ...light });
    add(stop, { kind: 'set_particle_emitter', enabled: false, rate, ...light });
  };
  const cut = (at: number, id = 'study') => add(at, { kind: 'camera_preset', id });

  switch (spec.id) {
    case 'foxfire': {
      // Start between the raised paw and the guardian's bell. The returning
      // flame lights the fan from the low left brush to the far right rim.
      scene.camera = { target: [-34, -3, 23], pitch_rad: .115, yaw_rad: -.045, ortho_height_voxels: 59 };
      stream(60, 1290, 48, sparks([-38.4, -9, 21.8], ice, 9, 0.47, 1.18, 3, .61));
      burst(1140, 73, sparks([-32, -9, 6.8], gold, 13, 0.68, 1.14, 4, .64));
      motion(1650, 'breathe', 1230);
      burst(1830, 54, sparks([-10.6, -14, 23], gold, 8, 0.56, 1.05, -8));
      cut(2190);
      motion(3040, 'wind', 2950);
      const tips: Point[] = [
        [-42, 12, 33], [-44, 2, 43], [-30, 7, 61], [25, 10, 69], [33, -1, 74],
        [52, 8, 67], [79, 1, 36], [81, 12, 22], [76, -6, 10],
      ];
      tips.forEach((origin, i) => burst(3580 + 176 * i, 61, sparks(origin, i % 2 ? rose : gold, 19, 1.3, 1.34, -6)));
      burst(5530, 90, sparks([-39, -9, 18], ice, 13, 0.99, 1.08, -5));
      break;
    }
    case 'tide': {
      // A neon fish leaves its sign. The camera clears the two towers before
      // the migrating stream fans out. The harbour remains solid throughout.
      scene.camera = scaleShot({ target: [38, -6, 55], pitch_rad: .052, yaw_rad: .013, ortho_height_voxels: 53 });
      motion(170, 'ripple', 1260);
      burst(520, 84, sparks([228, -41, 301], ice, 55, 3.2, 1.16, -43));
      cut(1440);
      motion(1930, 'transit', 2820);
      burst(2910, 53, sparks([166, -78, 135], rose, 48, 3.8, 1.08, -61, 1.2));
      burst(3730, 92, sparks([0, -70, 170], gold, 69, 3.9, 1.35, -51, 1.3));
      burst(4590, 53, sparks([-166, -78, 135], rose, 48, 3.8, 1.08, -61, 1.2));
      motion(5170, 'scan', 1450);
      stream(5240, 6110, 93, sparks([231, -42, 173], ice, 67, 3.6, 1.08, -75, 1.3));
      break;
    }
    case 'lamplight': {
      scene.camera = { ...visitorCamera, target: [19, -97, 197], ortho_height_voxels: 452 };
      scene.transition = { ...scene.transition, p1x: .34, p1y: 0, p2x: .45, duration_ms: 250,
        subframe_smooth: true, arc_strength: 0 };
      // The lantern clip holds the flame still between .9 and 2.4 seconds.
      stream(650, 1780, 84, sparks([93, -178, 184], gold, 154, 5.6, 1.42, 38, .6));
      motion(1360, 'sand', 1380);
      burst(1380, 110, sparks([92, -178, 181], gold, 180, 7.5, 1.32, -60));
      add(1750, { kind: 'play_clip', actor_id: scene.actor, clip_id: 'daydream' });
      burst(2130, 137, sparks([5, -142, 22], gold, 267, 7.3, 1.45, -110, 1.02));
      cut(2670, 'low_hero');
      // The left of this low shot is open. Trace the constellation there
      // while the traveller settles, then let it fall before the reverse.
      const stars: Point[] = [
        [-105, -106, 68], [-168, -105, 122], [-221, -117, 126], [-287, -135, 212], [-342, -131, 246],
      ];
      stars.forEach((origin, i) => burst(2840 + 235 * i, 36, sparks(origin, i % 2 ? ice : gold, 61, 7, 1.34, -61)));
      motion(3080, 'levitate', 1960);
      burst(3570, 129, sparks([5, -142, 18], ice, 329, 8.5, 1.91, -53, .81));
      cut(5000, 'surface_overview');
      add(5090, { kind: 'play_clip', actor_id: scene.actor, clip_id: 'rise' });
      burst(5480, 76, sparks([95, -139, 135], gold, 95, 6.8, .96, -32));
      break;
    }
    case 'corona':
      // Pin the original spread through the dark central beat of the lunar clip.
      scene.params = { ...initial.params, pulse: 1 };
      scene.camera = { ...scene.camera, ortho_height_voxels: 30.2, yaw_rad: .12 };
      motion(0, 'eclipse', spec.duration);
      burst(1250, 64, sparks([-10, -2, 7], ice, 7, 0.28, 1.51, -4));
      burst(1580, 64, sparks([10, -2, 7], gold, 7, 0.28, 1.51, -4));
      burst(5660, 115, sparks([0, -1, 0], gold, 13, 0.3, 1.25, 0));
      burst(5920, 175, sparks([0, -2, 0], ice, 23, 0.25, 1.42, 0));
      cut(7350);
      break;
    case 'stardust': {
      // The night painting and enamel share a clock. Pin both so a replay
      // opens on the gilded surface, clear of the daytime easel.
      scene.time = 15300;
      scene.actors = { vista: { clip: 'idle', time: scene.time, equipment: {}, params: {}, layers: {} } };
      scene.timeline = { timeMs: scene.time, scale: .32, tour: false };
      scene.camera = { ...scene.camera, target: [-4, -3, 22], ortho_height_voxels: 22,
        yaw_rad: -.15, pitch_rad: .093 };
      // Follow the inlay on the rotating model, then free the sparks beyond
      // its muzzle. The barrel itself keeps its original enamel and relief.
      stream(100, 820, 47, sparks([-4.2, -7, 22.8], gold, 4.7, 0.2, .86, -6));
      burst(650, 51, sparks([-4.1, -7, 22.8], ice, 6, 0.2, .96, -4));
      cut(1210);
      const filigree: Point[] = [
        [-3.8, -6, 22.7], [1, -8, 23.3], [7, -11, 24.4], [12, -14, 26], [18, -15, 27.3], [23, -17, 28],
      ];
      filigree.forEach((origin, i) => burst(1900 + 165 * i, 24, sparks(origin, i % 2 ? ice : gold, 5, 0.24, .72, -6)));
      burst(2790, 180, sparks([29, -17, 29.2], gold, 29, 0.45, 1.32, -16));
      burst(2930, 140, sparks([29.2, -16, 29.4], ice, 21, 0.4, 1.18, -16));
      stream(3410, 4270, 54, sparks([-4.8, -12, 24], gold, 8, 0.27, .83, -12));
      break;
    }
  }
  const board = parseStoryboard({
    id: spec.id, title, events, duration_ms: spec.duration, fps: 30,
    aspect: 'landscape16x9', transparent_bg: true,
  });
  return { scene, board };
}
