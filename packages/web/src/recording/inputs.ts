import {
  VOXLET_AGENT_STATES, type VoxletAgentPacket, type VoxletEffectAnchor, type VoxletEffectCommand,
  type VoxletEffectKind, type VoxletEffectTrack,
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
    (t.delayMs === undefined || u32(t.delayMs)) && effect(t.effect, actors);
}

export function checkEffect(command: VoxletEffectCommand, actors: Set<string>) {
  switch (command?.op) {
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
