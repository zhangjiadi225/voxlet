import type {
  VoxletInspectionMeta as Meta, VoxletParticleParams, VoxletStoryboardEvent as Cue,
  VoxletStoryboardEventKind as Event, VoxletStoryboardSequence as Board,
} from '@voxlet/web';
import { BOT_LOOKS, EFFECTS, type EffectId } from '../../registries/showcaseRegistry.ts';
import { ProjectProblem } from './problem.ts';
import { framing } from './framing.ts';
import { equipmentPackets, type Equipment } from './equipment.ts';
import { parseStoryboard, sparkParams } from './storyboard.ts';

export type EffectOptions = {
  effect: EffectId;
  color: string;
  duration: number;
  target?: string;
  destination?: Meta;
};

/** Fill the example controls from a saved copy without re-expanding it on load. */
export function effectDefaults(board: Board, assetId: string) {
  const fallback = assetId === 'voxbot-3d-stage' ? 'roles' : assetId === 'shanhai-jiuwei' ? 'evolve' : 'sparks';
  const saved = EFFECTS.find(s => s.id === board.id);
  const spec = saved ?? EFFECTS.find(s => s.id === fallback)!;
  const tint = saved && board.events.map(c => c.event).find(e =>
    e.kind === 'spawn_particle_burst' || e.kind === 'set_particle_emitter');
  const morph = board.events.map(c => c.event).find(e => e.kind === 'cross_form_morph');
  return {
    effect: spec.id,
    duration: saved && board.duration_ms >= 500 && board.duration_ms <= 10000 ? board.duration_ms : spec.duration,
    color: tint ? '#' + tint.color_rgba.slice(0, 3).map(v => v.toString(16).padStart(2, '0')).join('') : spec.color,
    target: morph?.target_bundle_path ?? 'shanhai-yinglong',
  };
}

/** Only enumerate the accessories declared by the registered looks. Keep other slots untouched. */
export function lookbookChoices(looks: (typeof BOT_LOOKS)[number][]): Equipment[] {
  if (looks.length !== BOT_LOOKS.length) return [];
  let rows: Equipment[] = [{}];
  for (const id of Object.keys(BOT_LOOKS[0].equipment) as Array<keyof typeof BOT_LOOKS[0]['equipment']>) {
    const parts = [...new Set([null, ...looks.map(look => look.equipment[id])])];
    rows = rows.flatMap(row => parts.map(part => ({ ...row, [id]: part })));
  }
  return rows;
}

export function supportsRoles(meta: Meta): boolean {
  try {
    for (const look of BOT_LOOKS) {
      equipmentPackets(meta, look.equipment);
      if (!meta.clips.some(c => c.id === look.clip)) return false;
    }
    return true;
  } catch {
    return false;
  }
}

export function makeEffect(options: EffectOptions, meta: Meta, base: Board): Board {
  const { effect, duration, target, color } = options;
  if (!Number.isInteger(duration) || duration < 500 || duration > 10000) throw Error('500–10000 ms');
  const events: Cue[] = [];
  const actor_id = meta.actorId;
  const add = (time_ms: number, event: Event) => events.push({ time_ms, event });
  const camera = meta.cameraGoal ?? meta.camera;
  const p = sparkParams(effect === 'evolve' ? options.destination?.camera ?? camera : camera);
  const rgb = parseInt(color.slice(1), 16);
  p.color_rgba = [rgb >> 16, (rgb >> 8) & 255, rgb & 255, 255];
  p.end_color_rgba = [p.color_rgba[0], p.color_rgba[1], p.color_rgba[2], 0];
  const flash = (at: number, count: number, extra?: Partial<VoxletParticleParams>) =>
    add(at, { kind: 'spawn_particle_burst', count, ...p, ...extra });

  switch (effect) {
    case 'roles': {
      if (!supportsRoles(meta)) throw Error('Missing costume slots or clips');
      const clips = BOT_LOOKS.map(l => meta.clips.find(c => c.id === l.clip)!);
      const sum = clips.reduce((s, c) => s + c.durationMs, 0);
      let time = 0;
      BOT_LOOKS.forEach((look, index) => {
        const at = Math.round(time * duration / sum);
        for (const [socket_id, part_id] of Object.entries(look.equipment)) {
          add(at, { kind: 'set_socket_part', actor_id, socket_id, part_id });
        }
        add(at, { kind: 'play_clip', actor_id, clip_id: look.clip });
        const tint: VoxletParticleParams['color_rgba'] =
          index === 0 ? p.color_rgba : index === 1 ? [255, 223, 113, 255] : [108, 201, 255, 255];
        flash(at, index === 1 ? 300 : 140, {
          color_rgba: tint, end_color_rgba: [tint[0], tint[1], tint[2], 0], lifetime_sec: 0.68,
        });
        time += clips[index].durationMs;
      });
      break;
    }
    case 'evolve': {
      if (!target) throw Error('Choose a target');
      const start = Math.round(duration / 8);
      const end = Math.round(duration / 2);
      if (meta.clips.some(c => c.id === 'idle')) add(0, { kind: 'play_clip', actor_id, clip_id: 'idle' });
      add(start, { kind: 'cross_form_morph', target_bundle_path: target, duration_ms: end - start, style: 1 });
      if (options.destination?.clips.some(c => c.id === 'celebrate'))
        add(end, { kind: 'play_clip', actor_id: options.destination.actorId, clip_id: 'celebrate' });
      flash(end, 360, { lifetime_sec: duration * 0.0004 });
      break;
    }
    case 'orbit': {
      if (!camera) throw Error('Camera unavailable');
      const { point } = framing(camera);
      const h = camera.ortho_height_voxels;
      const seconds = duration / 1000;
      // Two opposing arcs converge above the subject. Each trail is just a
      // sequence of editable bursts. The simulator handles all ageing and motion.
      const steps = 42;
      for (let i = 0; i < steps; i++) {
        const u = i / steps;
        const phase = u * 2.25 * Math.PI;
        const radius = 0.34 * Math.min(1, (1 - u) * 4);
        for (const side of [1, -1]) {
          const tint: VoxletParticleParams['color_rgba'] = side === 1 ? p.color_rgba : [255, 186, 78, 255];
          flash(Math.round(duration * 0.65 * u), 22, {
            origin: point(
              side * radius * Math.cos(phase),
              -0.28 + 0.60 * u - side * radius * 0.26 * Math.sin(phase),
              side * radius * Math.sin(phase) + 0.035,
            ),
            size: h * 0.021, speed: h * 0.39 / seconds, drag: 1.12 / seconds,
            gravity: -h * 0.42 / (seconds ** 2), lifetime_sec: seconds * 0.25,
            color_rgba: tint, end_color_rgba: [tint[0], tint[1], tint[2], 0],
          });
        }
      }
      const summit = Math.round(duration * 0.65);
      flash(summit, 150, {
        origin: point(0, 0.32, 0.18), speed: h * 1.32 / seconds, drag: 3.8 / seconds,
        gravity: -h * 3 / (seconds ** 2), lifetime_sec: seconds * 0.30,
      });
      // Dots come into focus as the flash clears, before drifting up together.
      const crown = [
        [-4, 2], [-3, 1], [-2, 0], [-1, 1], [0, 3], [1, 1], [2, 0], [3, 1], [4, 2],
        [-3.5, 0], [3.5, 0], [-3, -1.5], [-1.5, -1.5], [0, -1.5], [1.5, -1.5], [3, -1.5],
      ];
      for (const [x, y] of crown) {
        flash(Math.round(duration * 0.73), 1, {
          origin: point(x * 0.021, 0.334 + y * 0.021, 0.23), spread: 0.12,
          size: h * (y > 1 ? 0.044 : 0.036), speed: h * 0.10 / seconds, drag: 0, gravity: 0,
          color_rgba: [255, 173, 36, 255], end_color_rgba: [255, 222, 94, 192],
          lifetime_sec: seconds * 0.27,
        });
      }
      break;
    }
    case 'fountain': {
      if (!camera) throw Error('Camera unavailable');
      const h = camera.ortho_height_voxels;
      const seconds = duration / 1000;
      const { point } = framing(camera);
      // Sweep the emitter under the subject. Existing fireflies keep their
      // own velocity and color while the next cluster rises from a new point.
      const emitter: Event = {
        kind: 'set_particle_emitter', ...p, enabled: true, rate: 700 / seconds, spread: 0.24,
        size: h * 0.032, gravity: -h * 4 / (seconds ** 2), speed: h * 2.05 / seconds,
        drag: 0.18 / seconds, lifetime_sec: seconds * 0.44, end_color_rgba: [255, 235, 145, 0],
      };
      for (let i = 0; i < 24; i++) {
        const phase = i / 23 * Math.PI * 2;
        add(Math.round(duration * 0.48 * i / 24), {
          ...emitter, origin: point(-0.27 * Math.cos(phase), -0.3 + 0.055 * Math.sin(phase), 0.24),
        });
      }
      add(Math.round(duration * 0.48), { ...emitter, enabled: false });
      break;
    }
    case 'reform':
      // The simulator owns the 900 + 650 + 1250 ms pulse. Do not cut off its return.
      if (duration < 2800) throw Error('Shatter · 2800–10000 ms');
      add(0, { kind: 'trigger_shatter' });
      flash(950, 220);
      add(2799, { kind: 'set_shatter', amount: 0 });
      break;
    case 'sparks': {
      const h = camera?.ortho_height_voxels ?? 64;
      const seconds = duration / 1000;
      flash(0, 400, { lifetime_sec: seconds * 5 / 6, speed: h * 0.99 / seconds,
        gravity: -h * 0.24 / (seconds ** 2), drag: 1.7 / seconds, size: h * 0.024 });
      break;
    }
  }
  return parseStoryboard({
    ...base, id: effect, title: EFFECTS.find(x => x.id === effect)!.en, events, duration_ms: duration,
  });
}

export function appendEffect(base: Board, effect: Board, at: number) {
  const incoming = effect.events.map(e => ({ ...e, time_ms: at + e.time_ms }));
  const events = [...base.events, ...incoming].sort((a, b) => a.time_ms - b.time_ms);
  // The simulator has a single persistent emitter. Updates in the same track
  // are valid, but an overlapping track would replace or turn off its owner.
  const inserted = new Set(incoming);
  let owner: boolean | undefined;
  for (const cue of events) {
    if (cue.event.kind === 'cross_form_morph') owner = undefined;
    if (cue.event.kind !== 'set_particle_emitter') continue;
    const source = inserted.has(cue);
    if (owner !== undefined && source !== owner) throw new ProjectProblem(
      `Emitter in use at ${cue.time_ms} ms. Move the effect or use a burst.`,
      `${cue.time_ms} 毫秒时已有持续发射，请错开时间或改用瞬发粒子。`);
    owner = cue.event.enabled ? source : undefined;
  }
  return parseStoryboard({ ...base, duration_ms: Math.max(base.duration_ms, at + effect.duration_ms), events });
}
