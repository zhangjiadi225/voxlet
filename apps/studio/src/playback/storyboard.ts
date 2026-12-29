import type {
  VoxletCamera, VoxletHostPacket, VoxletParticleParams,
  VoxletStoryboardEventKind as Event, VoxletStoryboardSequence as Storyboard,
} from '@voxlet/web';
import { MOTION_IDS } from '../registries/particleMotions.ts';
import { framing } from './framing.ts';

export const AGENT_STATES = ['idle', 'thinking', 'coding', 'talking', 'celebrate', 'error', 'sleeping'] as const;
export const EMPTY_STORYBOARD: Storyboard = {
  id: 'untitled', title: 'Untitled', fps: 30, duration_ms: 2400,
  aspect: 'square1x1', transparent_bg: false, events: [],
};

// These checks are also used for downloaded projects. Never pass an imported object
// straight through to sendPacket, even when its event kind is recognized.
export function record(value: unknown, key: string): Record<string, unknown> {
  if (!value || typeof value !== 'object' || Array.isArray(value)) throw Error(key);
  return value as Record<string, unknown>;
}

export function name(value: unknown, key: string): string {
  if (typeof value !== 'string' || !value.trim()) throw Error(key);
  return value;
}

export function flag(value: unknown, key: string): boolean {
  if (typeof value !== 'boolean') throw Error(key);
  return value;
}

export function scalar(value: unknown, key: string, min = -3.4e38, max = 3.4e38): number {
  if (typeof value !== 'number' || !Number.isFinite(value) || value < min || value > max) throw Error(key);
  return value;
}

export function integer(value: unknown, key: string, min = 0, max = 0xffffffff): number {
  if (!Number.isInteger(value)) throw Error(key);
  return scalar(value, key, min, max);
}

export function choice<T extends string>(value: unknown, options: readonly T[], key: string): T {
  if (!options.includes(value as T)) throw Error(key);
  return value as T;
}

export function vector(value: unknown, key: string): [number, number, number] {
  if (!Array.isArray(value) || value.length !== 3) throw Error(key);
  return [scalar(value[0], key), scalar(value[1], key), scalar(value[2], key)];
}

export function parseCamera(raw: unknown): VoxletCamera {
  const c = record(raw, 'camera');
  return {
    target: vector(c.target, 'target'), yaw_rad: scalar(c.yaw_rad, 'yaw_rad'),
    pitch_rad: scalar(c.pitch_rad, 'pitch_rad'), ortho_height_voxels: scalar(c.ortho_height_voxels, 'height', Number.EPSILON),
  };
}

function rgba(value: unknown, key: string): VoxletParticleParams['color_rgba'] {
  if (!Array.isArray(value) || value.length !== 4) throw Error(key);
  const channel = (i: number) => integer(value[i], key, 0, 255);
  return [channel(0), channel(1), channel(2), channel(3)];
}

function particle(e: Record<string, unknown>): VoxletParticleParams {
  return {
    origin: vector(e.origin, 'origin'), speed: scalar(e.speed, 'speed'),
    spread: scalar(e.spread, 'spread', 0, Math.fround(Math.PI)),
    lifetime_sec: scalar(e.lifetime_sec, 'lifetime_sec', 0.001),
    gravity: scalar(e.gravity, 'gravity'), size: scalar(e.size, 'size', 0),
    color_rgba: rgba(e.color_rgba, 'color_rgba'), end_color_rgba: rgba(e.end_color_rgba, 'end_color_rgba'),
    emissive: scalar(e.emissive, 'emissive', 0), drag: scalar(e.drag, 'drag', 0),
    bounce: scalar(e.bounce, 'bounce', 0, 1),
  };
}

function parseEvent(value: unknown): Event {
  const e = record(value, 'event');
  const kind = e.kind;
  const actor = () => e.actor_id === '' ? '' : name(e.actor_id, 'actor_id');
  switch (kind) {
    case 'play_clip': return { kind, actor_id: actor(), clip_id: name(e.clip_id, 'clip_id') };
    case 'camera_preset': return { kind, id: name(e.id, 'id') };
    case 'night_blend': return { kind, value: scalar(e.value, 'value', 0, 1) };
    case 'pixel_upscale': return { kind, upscale: integer(e.upscale, 'upscale', 1, 8) };
    case 'agent_state': return { kind, actor_id: actor(), state: choice(e.state, AGENT_STATES, 'state') };
    case 'speech_bubble': return {
      kind, actor_id: actor(), text: name(e.text, 'text'), emoji: e.emoji == null || e.emoji === '' ? null : name(e.emoji, 'emoji'),
      duration_ms: integer(e.duration_ms, 'duration_ms', 1),
    };
    case 'trigger_shatter':
    case 'trigger_implode': return { kind };
    case 'play_actor_particles': return {
      kind, actor_id: actor(), motion: choice(e.motion, MOTION_IDS, 'motion'),
      duration_ms: integer(e.duration_ms, 'duration_ms', 1),
    };
    case 'set_shatter': return { kind, amount: scalar(e.amount, 'amount', 0, 1) };
    case 'cross_form_morph': return {
      kind, target_bundle_path: name(e.target_bundle_path, 'target_bundle_path').trim(),
      duration_ms: scalar(e.duration_ms, 'duration_ms', 1), style: integer(e.style, 'style', 0, 2),
    };
    case 'set_socket_part': return {
      kind, actor_id: actor(), socket_id: name(e.socket_id, 'socket_id'),
      part_id: e.part_id == null ? null : name(e.part_id, 'part_id'),
    };
    case 'spawn_particle_burst': return { kind, count: integer(e.count, 'count', 1, 16384), ...particle(e) };
    case 'set_particle_emitter': return { kind, enabled: flag(e.enabled, 'enabled'), rate: scalar(e.rate, 'rate', 0), ...particle(e) };
    case 'set_render_style': return {
      kind, transparent_bg: flag(e.transparent_bg, 'transparent_bg'),
      parallax_strength: scalar(e.parallax_strength ?? 0, 'parallax_strength', 0, 1),
      dof_strength: scalar(e.dof_strength ?? 0, 'dof_strength', 0, 1),
      sprite_lighting: scalar(e.sprite_lighting ?? 0, 'sprite_lighting', 0, 1),
    };
    case 'set_emotion': return {
      kind, actor_id: actor(), emotion: name(e.emotion, 'emotion'), intensity: scalar(e.intensity, 'intensity', 0, 1),
    };
    default: throw Error('event.kind');
  }
}

export function parseStoryboard(input: unknown, defaults = EMPTY_STORYBOARD): Storyboard {
  const s = record(input, 'storyboard');
  if (!Array.isArray(s.events)) throw Error('events[]');
  const duration_ms = integer(s.duration_ms ?? defaults.duration_ms, 'duration_ms', 1, 60000);
  const events = s.events.map((raw, index) => {
    try {
      const item = record(raw, 'event');
      return { time_ms: integer(item.time_ms, 'time_ms', 0, duration_ms - 1), event: parseEvent(item.event) };
    } catch (error) {
      throw Error(`#${index + 1} · ${(error as Error).message}`);
    }
  });
  return {
    id: name(s.id ?? defaults.id, 'id'), title: name(s.title ?? defaults.title, 'title'),
    duration_ms, fps: integer(s.fps ?? defaults.fps, 'fps', 1, 60),
    aspect: choice(s.aspect ?? defaults.aspect, ['landscape16x9', 'portrait9x16', 'square1x1', 'custom'], 'aspect'),
    transparent_bg: flag(s.transparent_bg ?? defaults.transparent_bg, 'transparent_bg'),
    events: events.sort((a, b) => a.time_ms - b.time_ms),
  };
}

/** Standalone JSON has no editor selection. Bind only the initial scene.
 * After a morph the destination's first actor is the default on both hosts. */
export function standaloneEvents(sorted: Storyboard['events'], actor: string): Storyboard['events'] {
  let initial = true;
  return sorted.map(cue => {
    const { event } = cue;
    if (event.kind === 'cross_form_morph') initial = false;
    if (initial && 'actor_id' in event && !event.actor_id) {
      return { ...cue, event: { ...event, actor_id: actor } };
    }
    return cue;
  });
}

export function eventPacket(e: Exclude<Event, { kind: 'cross_form_morph' }>, actor: string): VoxletHostPacket {
  const actor_id = ('actor_id' in e && e.actor_id) || actor;
  switch (e.kind) {
    case 'play_clip': return { cmd: 'playActorClip', actor_id, clip_id: e.clip_id };
    case 'camera_preset': return { cmd: 'selectPreset', id: e.id };
    case 'night_blend': return { cmd: 'setNightBlend', value: e.value };
    case 'pixel_upscale': return { cmd: 'setPixelUpscale', upscale: e.upscale };
    case 'agent_state': return { cmd: 'setAgentState', actor_id, state: e.state };
    case 'speech_bubble': return { cmd: 'setSpeechBubble', actor_id, text: e.text, emoji: e.emoji, duration_ms: e.duration_ms };
    case 'trigger_shatter': return { cmd: 'triggerShatter' };
    case 'trigger_implode': return { cmd: 'triggerImplode' };
    case 'play_actor_particles': return { cmd: 'playActorParticles', actor_id, motion: e.motion, duration_ms: e.duration_ms };
    case 'set_shatter': return { cmd: 'setShatter', amount: e.amount };
    case 'set_socket_part': return { cmd: 'setSocketPart', actor_id, socket_id: e.socket_id, part_id: e.part_id ?? null };
    case 'spawn_particle_burst': {
      const { kind, ...params } = e;
      return { ...params, cmd: 'spawnParticleBurst' };
    }
    case 'set_particle_emitter': {
      const { kind, ...params } = e;
      return { ...params, cmd: 'setParticleEmitter' };
    }
    case 'set_render_style': return {
      cmd: 'setRenderStyle', transparent_bg: e.transparent_bg, parallax_strength: e.parallax_strength ?? 0,
      dof_strength: e.dof_strength ?? 0, sprite_lighting: e.sprite_lighting ?? 0,
    };
    case 'set_emotion': return { cmd: 'setEmotion', actor_id, emotion: e.emotion, intensity: e.intensity };
  }
}

// Authored coordinates can differ by orders of magnitude between a card and a mesh.
export function sparkParams(camera?: VoxletCamera): VoxletParticleParams {
  const h = camera?.ortho_height_voxels || 64;
  // Emit in front of the subject. Sparks hidden inside a solid would be depth-tested away.
  const origin: VoxletCamera['target'] = camera ? framing(camera).point(0, 0, 0.25) : [0, 0, h / 2];
  return {
    origin, speed: h * 0.87, spread: Math.PI,
    lifetime_sec: 1, gravity: -h * 0.26, size: h * 0.016,
    color_rgba: [255, 208, 81, 255], end_color_rgba: [255, 71, 34, 0],
    emissive: 0.65, drag: 1.65, bounce: 0,
  };
}
