import type {
  VoxletHostPacket,
  VoxletParticleParams,
  VoxletSocketMeta,
  VoxletStoryboardEvent,
  VoxletStoryboardEventKind,
} from '@voxlet/web';
import { AGENT_STATE_OPTIONS, EMOTION_BURST_OPTIONS } from '../../registries';

export interface StoryboardAssetOption {
  id: string;
  title: string;
  bundleUrl?: string;
}

export type EventKind = VoxletStoryboardEventKind['kind'];
export type LaneId = 'motion' | 'morph' | 'camera' | 'look_fx' | 'agent';

// Frame zero is at 0 ms. Events use whole milliseconds and must be due by the last sample.
export function lastStoryboardSampleMs(durationMs: number, fps: number): number {
  const frameCount = Math.max(1, Math.ceil(durationMs * fps / 1000));
  return Math.floor((frameCount - 1) * 1000 / fps);
}

// The three omitted events use the stage's bundle/scale methods or Studio's bubble overlay.
type PacketEvent = Exclude<VoxletStoryboardEventKind, {
  kind: 'cross_form_morph' | 'pixel_upscale' | 'speech_bubble';
}>;

export function storyboardPacket(ev: PacketEvent, defaultActor: string): VoxletHostPacket {
  switch (ev.kind) {
    case 'play_clip':
      return { cmd: 'playActorClip', actor_id: ev.actor_id || defaultActor, clip_id: ev.clip_id };
    case 'camera_preset':
      return { cmd: 'selectPreset', id: ev.id };
    case 'night_blend':
      return { cmd: 'setNightBlend', value: ev.value };
    case 'agent_state':
      return { cmd: 'setAgentState', actor_id: ev.actor_id || defaultActor, state: ev.state };
    case 'trigger_shatter':
      return { cmd: 'triggerShatter' };
    case 'trigger_implode':
      return { cmd: 'triggerImplode' };
    case 'set_shatter':
      return { cmd: 'setShatter', amount: ev.amount };
    case 'set_socket_part':
      return {
        cmd: 'setSocketPart', actor_id: ev.actor_id || defaultActor,
        socket_id: ev.socket_id, part_id: ev.part_id ?? null,
      };
    case 'spawn_particle_burst': {
      const { kind, ...burst } = ev;
      return { ...burst, cmd: 'spawnParticleBurst' };
    }
    case 'set_particle_emitter': {
      const { kind, ...emitter } = ev;
      return { ...emitter, cmd: 'setParticleEmitter' };
    }
    case 'set_render_style':
      return {
        cmd: 'setRenderStyle',
        transparent_bg: ev.transparent_bg,
        parallax_strength: ev.parallax_strength ?? 0,
        dof_strength: ev.dof_strength ?? 0,
        sprite_lighting: ev.sprite_lighting ?? 0,
      };
    case 'set_emotion':
      return {
        cmd: 'setEmotion', actor_id: ev.actor_id || defaultActor,
        emotion: ev.emotion, intensity: ev.intensity,
      };
  }
}

export const EVENT_TYPES: Record<EventKind, {
  label: string;
  labelZh: string;
  color: string;
  lane: LaneId;
}> = {
  play_clip: { label: 'Play clip', labelZh: '播放动作', color: '#0A84FF', lane: 'motion' },
  cross_form_morph: { label: 'Morph', labelZh: '跨形态变形', color: '#BF5AF2', lane: 'morph' },
  camera_preset: { label: 'Camera', labelZh: '镜头预设', color: '#5E5CE6', lane: 'camera' },
  night_blend: { label: 'Day / night', labelZh: '昼夜过渡', color: '#FF9F0A', lane: 'look_fx' },
  pixel_upscale: { label: 'Pixel scale', labelZh: '像素倍率', color: '#64D2FF', lane: 'look_fx' },
  agent_state: { label: 'Agent state', labelZh: '智能体状态', color: '#30D158', lane: 'agent' },
  speech_bubble: { label: 'Speech bubble', labelZh: '对话气泡', color: '#FF375F', lane: 'agent' },
  trigger_shatter: { label: 'Shatter', labelZh: '粒子炸开', color: '#FF9F0A', lane: 'look_fx' },
  trigger_implode: { label: 'Implode', labelZh: '粒子聚拢', color: '#64D2FF', lane: 'look_fx' },
  set_shatter: { label: 'Shatter amount', labelZh: '炸开程度', color: '#FF9F0A', lane: 'look_fx' },
  set_socket_part: { label: 'Socket part', labelZh: '挂点换装', color: '#30D158', lane: 'agent' },
  spawn_particle_burst: { label: 'Particle burst', labelZh: '粒子爆发', color: '#FF9F0A', lane: 'look_fx' },
  set_particle_emitter: { label: 'Particle emitter', labelZh: '粒子发射器', color: '#64D2FF', lane: 'look_fx' },
  set_render_style: { label: 'Render style', labelZh: '渲染风格', color: '#FF9F0A', lane: 'look_fx' },
  set_emotion: { label: 'Emotion', labelZh: '情绪特效', color: '#FF375F', lane: 'agent' },
};

const PARTICLE_DEFAULTS: VoxletParticleParams = {
  origin: [0, 0, 12],
  speed: 16,
  spread: 1.2,
  lifetime_sec: 1.5,
  gravity: -24,
  size: 0.45,
  color_rgba: [255, 208, 100, 255],
  end_color_rgba: [255, 108, 32, 0],
  emissive: 1,
  drag: 0.2,
  bounce: 0.3,
};

export function buildDefaultEvent(
  kind: EventKind,
  actorId: string,
  clips: string[],
  presets: string[],
  assets: StoryboardAssetOption[],
  sockets: VoxletSocketMeta[]
): VoxletStoryboardEventKind | null {
  switch (kind) {
    case 'play_clip':
      return { kind, actor_id: actorId, clip_id: clips[0] ?? 'idle' };
    case 'cross_form_morph': {
      const target = assets.find((a) => a.bundleUrl) ?? assets[0];
      return target
        ? { kind, target_bundle_path: target.bundleUrl || target.id, duration_ms: 850, style: 0 }
        : null;
    }
    case 'camera_preset':
      return presets.length ? { kind, id: presets[0] } : null;
    case 'night_blend':
      return { kind, value: 1 };
    case 'pixel_upscale':
      return { kind, upscale: 2 };
    case 'agent_state':
      return { kind, actor_id: actorId, state: 'talking' };
    case 'speech_bubble':
      return { kind, actor_id: actorId, text: 'Hello from Voxlet!', emoji: null, duration_ms: 1800 };
    case 'trigger_shatter':
    case 'trigger_implode':
      return { kind };
    case 'set_shatter':
      return { kind, amount: 0.5 };
    case 'set_socket_part': {
      const socket = sockets[0];
      return socket
        ? { kind, actor_id: actorId, socket_id: socket.id, part_id: socket.options[0]?.id ?? null }
        : null;
    }
    case 'spawn_particle_burst':
      return { kind, count: 128, ...PARTICLE_DEFAULTS };
    case 'set_particle_emitter':
      return { kind, enabled: true, rate: 60, ...PARTICLE_DEFAULTS };
    case 'set_render_style':
      return { kind, transparent_bg: false, parallax_strength: 0, dof_strength: 0, sprite_lighting: 0.5 };
    case 'set_emotion':
      return { kind, actor_id: actorId, emotion: EMOTION_BURST_OPTIONS[0].id, intensity: 1 };
  }
}

function isUint(value: number, max = 0xffffffff): boolean {
  return Number.isInteger(value) && value >= 0 && value <= max;
}

function isRgba(value: number[]): boolean {
  return Array.isArray(value) && value.length === 4 && value.every((channel) => isUint(channel, 255));
}

// Check incoming JSON before indexing a lane or sending an event to the renderer.
// Socket IDs and camera names remain editable across bundles, including after a morph.
export function isStoryboardEvent(item: VoxletStoryboardEvent): boolean {
  if (!item?.event || !isUint(item.time_ms, Number.MAX_SAFE_INTEGER)) return false;
  const ev = item.event;
  switch (ev.kind) {
    case 'play_clip':
      return typeof ev.actor_id === 'string' && typeof ev.clip_id === 'string';
    case 'camera_preset':
      return typeof ev.id === 'string';
    case 'night_blend':
      return Number.isFinite(ev.value);
    case 'pixel_upscale':
      return isUint(ev.upscale);
    case 'agent_state':
      return typeof ev.actor_id === 'string' && AGENT_STATE_OPTIONS.some(({ id }) => id === ev.state);
    case 'speech_bubble':
      return typeof ev.actor_id === 'string' && typeof ev.text === 'string' &&
        (ev.emoji == null || typeof ev.emoji === 'string') && isUint(ev.duration_ms);
    case 'trigger_shatter':
    case 'trigger_implode':
      return true;
    case 'set_shatter':
      return Number.isFinite(ev.amount);
    case 'cross_form_morph':
      return typeof ev.target_bundle_path === 'string' && !!ev.target_bundle_path.trim() &&
        Number.isFinite(ev.duration_ms) && isUint(ev.style, 255);
    case 'set_socket_part':
      return typeof ev.actor_id === 'string' && typeof ev.socket_id === 'string' &&
        (ev.part_id == null || typeof ev.part_id === 'string');
    case 'spawn_particle_burst':
    case 'set_particle_emitter':
      return (ev.kind === 'spawn_particle_burst'
        ? isUint(ev.count)
        : typeof ev.enabled === 'boolean' && Number.isFinite(ev.rate)) &&
        Array.isArray(ev.origin) && ev.origin.length === 3 && ev.origin.every(Number.isFinite) &&
        isRgba(ev.color_rgba) && isRgba(ev.end_color_rgba) &&
        [ev.speed, ev.spread, ev.lifetime_sec, ev.gravity, ev.size, ev.emissive, ev.drag, ev.bounce]
          .every(Number.isFinite);
    case 'set_render_style':
      return typeof ev.transparent_bg === 'boolean' &&
        [ev.parallax_strength, ev.dof_strength, ev.sprite_lighting]
          .every((value) => value === undefined || Number.isFinite(value));
    case 'set_emotion':
      return typeof ev.actor_id === 'string' && typeof ev.emotion === 'string' && Number.isFinite(ev.intensity);
    default:
      return false;
  }
}
