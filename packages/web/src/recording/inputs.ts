import {
  VOXLET_AGENT_STATES, type VoxletAgentPacket, type VoxletEffectAnchor, type VoxletEffectCommand,
  type VoxletEffectKind, type VoxletEffectTrack, type VoxletColorGrade, type VoxletLightField,
  type VoxletLightSample, type VoxletLightEmitter, type VoxletLightFlare,
} from '@voxlet/protocol';
import { hasAgentPacketFields } from '../turnTools.js';

export function concreteId(value: unknown): value is string {
  return typeof value === 'string' && !!value.trim() && value.trim() !== '*';
}

export function onlyFields(value: object, ...allowed: string[]) {
  return !!value && typeof value === 'object' && !Array.isArray(value) &&
    Object.keys(value).every(key => allowed.includes(key));
}

export const uint = (n: number, max = Number.MAX_SAFE_INTEGER) => Number.isSafeInteger(n) && n >= 0 && n <= max;
export const scalar = (n: number) => Number.isFinite(n) && Number.isFinite(Math.fround(n));
const positive = (n: number) => scalar(n) && Math.fround(n) > 0;
const unit = (n: number) => scalar(n) && n >= 0 && n <= 1;
const u32 = (n: number) => uint(n, 0xffffffff);
export const point = (p: number[]) => Array.isArray(p) && p.length === 3 && scalar(p[0]) && scalar(p[1]) && scalar(p[2]);

// A reopened file can be inspected without a renderer. Validate the portable
// values here. Runtime binding, budgets and priority still belong to the engine.
export function validPacket(p: VoxletAgentPacket) {
  if (!hasAgentPacketFields(p)) return false;
  switch (p.cmd) {
    case 'setActorTransform':
      return point(p.position) && scalar(p.yaw) && (p.scale === undefined || positive(p.scale)) &&
        (p.duration_ms === undefined || u32(p.duration_ms));
    case 'resetActorTransform': return true;
    case 'playActorClip': return concreteId(p.clip_id);
    case 'playActorSequence':
      return Array.isArray(p.clips) && p.clips.length > 0 && p.clips.every(concreteId) &&
        (p.priority === undefined || uint(p.priority, 255));
    case 'seekActorTimeMs': return concreteId(p.clip_id) && uint(p.time_ms);
    case 'setAgentState': return VOXLET_AGENT_STATES.includes(p.state);
    case 'setAgentParam': return concreteId(p.name) && scalar(p.value);
    case 'clearAgentParam': return concreteId(p.name);
  }
}

function anchor(a: VoxletEffectAnchor, actors: Set<string>) {
  if (a?.world !== undefined) return onlyFields(a, 'world') && point(a.world);
  return onlyFields(a, 'actor', 'bone', 'socket', 'offset') && actors.has(a.actor) &&
    (a.bone === undefined || (concreteId(a.bone) && a.socket === undefined)) &&
    (a.socket === undefined || concreteId(a.socket)) && (a.offset === undefined || point(a.offset));
}

function effect(e: VoxletEffectKind, actors: Set<string>) {
  switch (e?.kind) {
    case 'preset':
      return onlyFields(e, 'kind', 'motion', 'from', 'to', 'cycles', 'ease', 'glow') &&
        ['eclipse', 'transit', 'ripple', 'wind', 'sand', 'levitate', 'scan', 'breathe'].includes(e.motion) &&
        (e.from === undefined || unit(e.from)) && (e.to === undefined || unit(e.to)) &&
        (e.cycles === undefined || (u32(e.cycles) && e.cycles > 0)) &&
        (e.glow === undefined || (scalar(e.glow) && e.glow >= 0)) &&
        (e.ease === undefined || ['linear', 'smooth', 'in', 'out'].includes(e.ease));
    case 'field': {
      const s = e.source;
      return onlyFields(e, 'kind', 'count', 'size', 'seed', 'source', 'to', 'targetModel', 'velocity',
        'acceleration', 'wind', 'curve', 'attraction', 'vortex', 'turbulence', 'spread', 'glow',
        'material', 'endSize', 'endColor', 'endAlpha', 'release', 'stagger', 'flow', 'cycles', 'ease') &&
        u32(e.count) && e.count > 0 && positive(e.size) && (e.seed === undefined || u32(e.seed)) &&
        (s === undefined || (s?.kind === 'point' && onlyFields(s, 'kind')) ||
          (s?.kind === 'line' && onlyFields(s, 'kind', 'end') && point(s.end)) ||
          (s?.kind === 'plane' && onlyFields(s, 'kind', 'u', 'v') && point(s.u) && point(s.v)) ||
          (s?.kind === 'model' && onlyFields(s, 'kind', 'asset') && concreteId(s.asset))) &&
        (e.to === undefined || anchor(e.to, actors)) &&
        (e.targetModel === undefined || (e.to !== undefined && concreteId(e.targetModel))) &&
        [e.velocity, e.acceleration, e.wind, e.curve].every(v => v === undefined || point(v)) &&
        [e.vortex, e.attraction].every(v => v === undefined || scalar(v)) &&
        [e.turbulence, e.spread, e.glow, e.release, e.stagger].every(v => v === undefined || (scalar(v) && v >= 0)) &&
        Math.fround(Math.fround(e.stagger ?? 0) + Math.fround(e.release ?? 0)) < 1 &&
        (e.flow === undefined || typeof e.flow === 'boolean') &&
        (e.cycles === undefined || (u32(e.cycles) && e.cycles > 0)) &&
        (e.endSize === undefined || positive(e.endSize)) && (e.endColor === undefined || uint(e.endColor, 0xffffff)) &&
        (e.endAlpha === undefined || unit(e.endAlpha)) &&
        (e.material === undefined || ['disc', 'pixel', 'mist'].includes(e.material)) &&
        (e.ease === undefined || ['linear', 'smooth', 'in', 'out'].includes(e.ease));
    }
    case 'shadow':
      return onlyFields(e, 'kind', 'width', 'length', 'height', 'light', 'groundZ', 'falloff') &&
        positive(e.width) && (e.length === undefined || positive(e.length)) &&
        (e.height === undefined || (scalar(e.height) && e.height >= 0)) &&
        (e.light === undefined || (point(e.light) && e.light[2] < 0)) &&
        (e.groundZ === undefined || scalar(e.groundZ)) &&
        (e.falloff === undefined || (scalar(e.falloff) && e.falloff >= 0));
    case 'beam':
      return onlyFields(e, 'kind', 'to', 'width', 'glow') && positive(e.width) && anchor(e.to, actors) &&
        (e.glow === undefined || (scalar(e.glow) && e.glow >= 0));
    case 'trail':
      return onlyFields(e, 'kind', 'width', 'historyMs', 'breakDistance') && positive(e.width) &&
        u32(e.historyMs) && e.historyMs > 0 && (e.breakDistance === undefined || positive(e.breakDistance));
    case 'burst':
      return onlyFields(e, 'kind', 'width', 'radius', 'count', 'seed') && positive(e.radius) &&
        positive(e.width) && u32(e.count) && e.count > 0 && (e.seed === undefined || u32(e.seed));
    case 'glow': return onlyFields(e, 'kind', 'radius') && positive(e.radius);
    case 'shockwave': return onlyFields(e, 'kind', 'radius', 'width') && positive(e.width) && positive(e.radius);
    default: return false;
  }
}

function track(t: VoxletEffectTrack, actors: Set<string>) {
  return onlyFields(t, 'at', 'color', 'alpha', 'depth', 'durationMs', 'fadeInMs', 'fadeOutMs', 'delayMs', 'effect') &&
    anchor(t.at, actors) && uint(t.color, 0xffffff) && (t.alpha === undefined || unit(t.alpha)) &&
    (t.depth === undefined || unit(t.depth)) && u32(t.durationMs) && t.durationMs > 0 &&
    (t.fadeInMs === undefined || uint(t.fadeInMs, t.durationMs)) &&
    (t.fadeOutMs === undefined || uint(t.fadeOutMs, t.durationMs)) &&
    (t.delayMs === undefined || u32(t.delayMs)) && effect(t.effect, actors) &&
    (t.effect.kind !== 'preset' || t.at.actor !== undefined) &&
    ((t.effect.kind !== 'field' && t.effect.kind !== 'preset') || (t.effect.cycles ?? 1) <= t.durationMs);
}

const nonnegative = (n: number) => scalar(n) && n >= 0;
const tuple = (v: readonly number[], size: number, check = scalar) =>
  Array.isArray(v) && v.length === size && v.every(check);
const rgb = (v: readonly number[]) => tuple(v, 3, nonnegative);
const colors = (v: readonly (readonly number[])[], size: number) =>
  Array.isArray(v) && v.length === size && v.every(rgb);

function grade(g: VoxletColorGrade) {
  return onlyFields(g, 'brightness', 'saturation', 'contrast', 'sepia', 'feather', 'frameFeather', 'crop', 'shadows') &&
    [g.brightness, g.saturation, g.contrast].every(v => v === undefined || nonnegative(v)) &&
    (g.sepia === undefined || unit(g.sepia)) &&
    [g.feather, g.frameFeather, g.crop].every(v => v === undefined || tuple(v, 4, unit)) &&
    (g.shadows === undefined || (Array.isArray(g.shadows) && g.shadows.length <= 3 &&
      g.shadows.every(s => tuple(s, 3) && positive(s[0]) && uint(s[1], 0xffffff) && unit(s[2]))));
}

function lightField(f: VoxletLightField) {
  return onlyFields(f, 'tracks', 'anchors', 'diffusion', 'referenceHeight', 'response') &&
    (f.tracks === undefined || (Array.isArray(f.tracks) &&
      f.tracks.every(t => tuple(t, 7) && unit(t[0]) && unit(t[1]) && unit(t[2])))) &&
    (f.anchors === undefined || (Array.isArray(f.anchors) && f.anchors.every(p => tuple(p, 2)))) &&
    (f.diffusion === undefined || (Array.isArray(f.diffusion) && f.diffusion.length <= 6 &&
      f.diffusion.every(b => tuple(b, 2, nonnegative) && b[0] <= 31))) &&
    (f.referenceHeight === undefined || (scalar(f.referenceHeight) && f.referenceHeight >= 1)) &&
    (f.response === undefined || positive(f.response));
}

function emitter(e: VoxletLightEmitter) {
  const kind = e?.kind;
  if (!['stars', 'filaments', 'dust', 'rim', 'shell', 'fan', 'streaks', 'release', 'gather'].includes(kind)) return false;
  const anchored = kind === 'release' || kind === 'gather';
  const sampled = anchored || kind === 'streaks';
  return onlyFields(e, 'kind', 'colors', 'count', 'seed', 'gain',
    ...(sampled ? ['samples'] : []), ...(kind === 'rim' ? [] : ['controls'])) &&
    u32(e.count) && e.count >= (kind === 'filaments' ? 2 : 1) &&
    (e.seed === undefined || u32(e.seed)) && (e.gain === undefined || nonnegative(e.gain)) &&
    (!sampled || (u32(e.samples) && e.samples >= 2)) &&
    colors(e.colors, anchored || kind === 'filaments' ? 6 : kind === 'rim' ? 4 : 2) &&
    (kind === 'rim' || (tuple(e.controls, 4) && (kind === 'stars' ||
      (e.controls[3] === 0 && (kind === 'filaments' || e.controls[2] === 0)))));
}

function flare(f: VoxletLightFlare) {
  return onlyFields(f, 'center', 'color', 'rays', 'glow') && tuple(f.center, 2) && rgb(f.color) &&
    Array.isArray(f.rays) && f.rays.length <= 6 &&
    f.rays.every(r => tuple(r, 4) && positive(r[1]) && positive(r[2]) && nonnegative(r[3])) &&
    Array.isArray(f.glow) && f.glow.length === 2 &&
    f.glow.every(g => tuple(g, 2, nonnegative) && positive(g[0]));
}

function lightSample(s: VoxletLightSample) {
  const a = s?.atmosphere;
  return onlyFields(s, 'time', 'center', 'radius', 'angle', 'tilt', 'stretch', 'flatten', 'collapse',
    'emitters', 'atmosphere', 'flares') && scalar(s.time) &&
    (s.center === undefined || tuple(s.center, 2)) && (s.radius === undefined || nonnegative(s.radius)) &&
    [s.angle, s.tilt].every(v => v === undefined || scalar(v)) &&
    [s.stretch, s.flatten, s.collapse].every(v => v === undefined || unit(v)) &&
    Array.isArray(s.emitters) && s.emitters.length <= 8 && s.emitters.every(emitter) &&
    (s.flares === undefined || (Array.isArray(s.flares) && s.flares.length <= 4 && s.flares.every(flare))) &&
    (a === undefined || (onlyFields(a, 'intensity', 'power', 'gradient', 'horizon', 'cloud', 'penumbra', 'accents') &&
      nonnegative(a.intensity) && nonnegative(a.power) && colors(a.gradient, 2) && rgb(a.horizon) &&
      rgb(a.cloud) && colors(a.penumbra, 2) && colors(a.accents, 3)));
}

export function checkEffect(command: VoxletEffectCommand, actors: Set<string>) {
  switch (command?.op) {
    case 'grade':
      if (onlyFields(command, 'op', 'grade') && (command.grade === null || grade(command.grade))) return;
      break;
    case 'lightField':
      if (onlyFields(command, 'op', 'field') && (command.field === null || lightField(command.field))) return;
      break;
    case 'lightSample':
      if (onlyFields(command, 'op', 'sample') && lightSample(command.sample)) return;
      break;
    case 'play':
      if (onlyFields(command, 'op', 'id', 'startMs', 'tracks') && concreteId(command.id) &&
          uint(command.startMs) && Array.isArray(command.tracks) && command.tracks.length > 0 &&
          command.tracks.every(t => track(t, actors))) return;
      break;
    case 'clear':
      if (onlyFields(command, 'op')) return;
      break;
    case 'cancel':
      if (onlyFields(command, 'op', 'id') && concreteId(command.id)) return;
      break;
    case 'clock':
      if (onlyFields(command, 'op', 'timeMs') && (command.timeMs === null || uint(command.timeMs))) return;
      break;
  }
  throw Error('Invalid recorded effect');
}
