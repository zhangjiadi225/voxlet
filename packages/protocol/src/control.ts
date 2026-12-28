import type { VoxletHostPacket, VoxletPoint3, VoxletResolvedParamValue } from './index.js';
import type { VoxletEffectCommand, VoxletEffectRequest } from './effects.js';

export const VOXLET_AGENT_STATES = [
  'idle', 'thinking', 'coding', 'talking', 'celebrate', 'error', 'sleeping',
] as const;
export type VoxletAgentState = typeof VOXLET_AGENT_STATES[number];

/** Trusted hosts retain the controller, the clock and membership changes.
 * Give an individual agent a scoped turn, never a raw renderer handle. */
export const VOXLET_AGENT_COMMANDS = [
  'setActorTransform', 'resetActorTransform', 'playActorClip', 'playActorSequence',
  'seekActorTimeMs', 'setAgentState', 'setAgentParam', 'clearAgentParam',
] as const;
export type VoxletAgentPacket = Extract<VoxletHostPacket, { cmd: typeof VOXLET_AGENT_COMMANDS[number] }>;

export interface VoxletActorObservation {
  id: string;
  /** Absolute placement before clip offsets, secondary motion and director cues. */
  position: VoxletPoint3;
  yaw: number;
  scale: number;
  state: VoxletAgentState;
  parameters?: Required<VoxletResolvedParamValue>[];
  sequence?: { index: number; length: number; priority: number };
  movement?: { position: VoxletPoint3; yaw: number; scale: number; remainingMs: number };
  /** 3D world distance from the requested anchor, only for a near query. */
  distance?: number;
  requestedClip: string;
  clockMs: number;
  /** Placement is writable. A path-controlled actor may still accept actions. */
  controllable: boolean;
  spawned: boolean;
  clips?: string[];
  bones?: string[];
  sockets?: string[];
}

export interface VoxletNearbyActors {
  actorId: string;
  /** Inclusive 3D radius in world units. Excludes the anchor. */
  radius: number;
  limit?: number;
}

export interface VoxletObservationOptions {
  /** Omit to include every actor. An empty list returns just the cursor and clock. */
  actorIds?: string[];
  /** Restrict to the nearest allowed actors, preserving input order on ties. */
  near?: VoxletNearbyActors;
  catalog?: boolean;
}

export interface VoxletControlSnapshot {
  ok: true;
  /** Opaque, valid only on the originating mounted engine and current load. */
  cursor: string;
  paused: boolean;
  timeMs: number;
  actors: VoxletActorObservation[];
}

export interface VoxletActionReceipt {
  index: number;
  targets: {
    actor_id: string;
    status: 'changed' | 'retriggered' | 'queued' | 'unchanged' | 'skipped' | 'unresolved' | 'unverified';
    reason?: string;
  }[];
}
export interface VoxletControlError {
  ok: false;
  reason: string;
  failedIndex?: number;
  receipts?: VoxletActionReceipt[];
}

export type VoxletObservation = VoxletControlSnapshot | VoxletControlError;
export type VoxletActionCheck = VoxletControlError | { ok: true; cursor: string };
export type VoxletActionResult = VoxletControlError | {
  ok: true;
  cursor: string;
  complete: boolean;
  applied: number;
  accepted: number;
  receipts: VoxletActionReceipt[];
};
export type VoxletControlRequest =
  | ({ op: 'observeActors' } & VoxletObservationOptions)
  | { op: 'act' | 'checkActions'; cursor: string; packets: VoxletAgentPacket[] };

/** JSON turns non-finite numbers into null. That would reset a clock or
 * silently discard a field that the caller expected the engine to apply. */
export function encodeVoxletCommand(command: VoxletControlRequest | VoxletEffectCommand | VoxletEffectRequest): string {
  return JSON.stringify(command, (key, value) => {
    if ((key === 'scale' && value === null) || (typeof value === 'number' &&
        (!Number.isFinite(value) || (['timeMs', 'startMs', 'time_ms'].includes(key) && !Number.isSafeInteger(value))))) {
      throw new RangeError('Invalid command number at ' + key);
    }
    return value;
  });
}

export interface VoxletController {
  observeActors(options?: VoxletObservationOptions): VoxletObservation;
  checkActions(cursor: string, packets: VoxletAgentPacket[]): VoxletActionCheck;
  act(cursor: string, packets: VoxletAgentPacket[]): VoxletActionResult;
}

function validActor(actor: VoxletActorObservation) {
  const seq = actor?.sequence;
  const move = actor?.movement;
  return typeof actor?.id === 'string' && !!actor.id && actor.id !== '*' &&
    Array.isArray(actor.position) && actor.position.length === 3 && actor.position.every(Number.isFinite) &&
    Number.isFinite(actor.yaw) && Number.isFinite(actor.scale) && Number.isFinite(actor.clockMs) &&
    VOXLET_AGENT_STATES.includes(actor.state) && typeof actor.requestedClip === 'string' &&
    typeof actor.controllable === 'boolean' && typeof actor.spawned === 'boolean' &&
    (move === undefined || (Array.isArray(move.position) && move.position.length === 3 &&
      move.position.every(Number.isFinite) && Number.isFinite(move.yaw) && Number.isFinite(move.scale) &&
      Number.isFinite(move.remainingMs) && move.remainingMs >= 0)) &&
    (seq === undefined || (Number.isInteger(seq.index) && Number.isInteger(seq.length) &&
      seq.index >= 0 && seq.index < seq.length &&
      Number.isInteger(seq.priority) && seq.priority >= 0 && seq.priority <= 255)) &&
    [actor.clips, actor.bones, actor.sockets].every(list => list === undefined ||
      (Array.isArray(list) && list.every(name => typeof name === 'string'))) &&
    (actor.parameters === undefined || (Array.isArray(actor.parameters) && actor.parameters.every(param =>
      typeof param?.id === 'string' && param.allow_host === true &&
      Number.isFinite(param.min) && Number.isFinite(param.max) && Number.isFinite(param.value) &&
      ['scalar', 'bool', 'discrete'].includes(param.kind) &&
      ['default', 'action_track', 'interaction', 'host_override'].includes(param.source))));
}

// Check each target as well as the aggregate totals. A truncated response or a
// receipt for another actor must never count as a successfully committed turn.
function validReceipts(rows: VoxletActionReceipt[], ids: readonly string[]) {
  return Array.isArray(rows) && rows.length === ids.length && rows.every((row, index) => {
    if (row?.index !== index || !Array.isArray(row.targets) || row.targets.length !== 1) return false;
    const target = row.targets[0];
    return target?.actor_id === ids[index] &&
      ['changed', 'retriggered', 'queued', 'unchanged', 'skipped', 'unresolved', 'unverified'].includes(target.status);
  });
}

function matchesObservation(actors: VoxletActorObservation[], ids?: readonly string[], near?: VoxletNearbyActors) {
  if (!near) {
    return actors.every(actor => actor.distance === undefined) &&
      (!ids || (actors.length === ids.length && actors.every((actor, i) => actor.id === ids[i])));
  }
  if (near.limit !== undefined && actors.length > near.limit) return false;
  const allowed = ids && new Set(ids);
  let previous = 0;
  for (const { id, distance } of actors) {
    if (id === near.actorId || (allowed && !allowed.has(id)) ||
        typeof distance !== 'number' || !Number.isFinite(distance) ||
        distance < previous || distance > near.radius) return false;
    previous = distance;
  }
  return true;
}

export function decodeVoxletControl(
  op: 'observeActors', raw: string, ids?: readonly string[], near?: VoxletNearbyActors,
): VoxletObservation;
export function decodeVoxletControl(
  op: 'act', raw: string, ids: readonly string[], previousCursor: string,
): VoxletActionResult;
export function decodeVoxletControl(op: 'checkActions', raw: string, ids: readonly string[]): VoxletActionCheck;
export function decodeVoxletControl(
  op: VoxletControlRequest['op'], raw: string, ids?: readonly string[], context?: string | VoxletNearbyActors,
): VoxletObservation | VoxletActionResult | VoxletActionCheck {
  const invalid = { ok: false, reason: 'invalidResponse' } as const;
  try {
    const value = JSON.parse(raw);
    if (value?.ok === false && typeof value.reason === 'string') {
      if (value.receipts !== undefined && (!ids || !validReceipts(value.receipts, ids.slice(0, value.receipts.length)))) {
        return invalid;
      }
      return value;
    }
    if (value?.ok !== true || typeof value.cursor !== 'string' || !value.cursor) return invalid;
    if (op === 'checkActions') return value;
    if (op === 'observeActors') {
      const { actors } = value as VoxletControlSnapshot;
      if (typeof value.paused !== 'boolean' || !Number.isFinite(value.timeMs) ||
          !Array.isArray(actors) || !actors.every(validActor) ||
          new Set(actors.map(actor => actor.id)).size !== actors.length ||
          !matchesObservation(actors, ids, typeof context === 'object' ? context : undefined)) return invalid;
    } else {
      // A successful act consumes the previous cursor even when all seats pass.
      if (typeof context !== 'string' || !context || value.cursor === context || !ids || !validReceipts(value.receipts, ids)) {
        return invalid;
      }
      let applied = 0, accepted = 0;
      for (const row of value.receipts as VoxletActionReceipt[]) {
        const { status } = row.targets[0];
        if (['changed', 'retriggered', 'queued'].includes(status)) {
          applied++;
          accepted++;
        } else if (status === 'unchanged') accepted++;
      }
      if (value.applied !== applied || value.accepted !== accepted ||
          value.complete !== (accepted === ids.length)) return invalid;
    }
    return value;
  } catch {
    return invalid;
  }
}
