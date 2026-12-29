import {
  decodeVoxletControl,
  type VoxletActionReceipt, type VoxletAgentPacket, type VoxletControlSnapshot,
  type VoxletEffectCommand, type VoxletSessionEdit,
} from '@voxlet/protocol';
import { confirmsEdit, validEdit } from './edits.js';
import { checkEffect, concreteId, onlyFields, validPacket } from './inputs.js';

type Status = VoxletActionReceipt['targets'][number]['status'];
type Act = { op: 'act'; packets: VoxletAgentPacket[] };
type Effect = { op: 'effect'; command: VoxletEffectCommand };
type Host = { op: 'host'; actorId: string; edit: VoxletSessionEdit };
export type VoxletSessionReplacement = Act | Effect | Host;
export type VoxletSessionEntry = { seq: number } & (
  | Act & { statuses: Status[] }
  | Effect
  | Host & { timeMs: number; applied: VoxletSessionEdit }
  | { op: 'step'; dtMs: number }
);

/** Trusted host history. Version 2 adds confirmed edits, without granting
 * host privileges to agent packets or persisting engine cursors and seats. */
export interface VoxletSessionRecording {
  version: 1 | 2;
  sourceId: string;
  initial: Pick<VoxletControlSnapshot, 'paused' | 'actors'>;
  count: number;
  entries: VoxletSessionEntry[];
}

export function checkStep(dtMs: number) {
  if (typeof dtMs !== 'number' || dtMs < 0 || !Number.isFinite(Math.fround(dtMs))) {
    throw RangeError('Expected finite non-negative step milliseconds');
  }
}

// JSON object keys can move during a round trip. Array indices still identify
// roster order, vector components and the other ordered fields of the cast.
export function sameValue(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (typeof a !== 'object' || a === null || typeof b !== 'object' || b === null) return false;
  if (Array.isArray(a) || Array.isArray(b)) {
    if (!Array.isArray(a) || !Array.isArray(b) || a.length !== b.length) return false;
  }
  const keys = Object.keys(a);
  return keys.length === Object.keys(b).length && keys.every(key =>
    Object.hasOwn(b, key) && sameValue(Reflect.get(a, key), Reflect.get(b, key)));
}

/** The same input bytes, host setup and runtime contract must be available on
 * reopen. Include the setup version in the JSON. This ID is not a permission. */
export async function voxletSessionSourceId(bytes: Uint8Array, setup: unknown): Promise<string> {
  const json = JSON.stringify(setup, (_, value) => {
    if (typeof value === 'number' && !Number.isFinite(value)) throw Error('Invalid session setup number');
    if (!value || typeof value !== 'object' || Array.isArray(value)) return value;
    return Object.fromEntries(Object.keys(value).sort().map(key => [key, value[key]]));
  });
  if (!bytes.byteLength || !json) throw Error('Missing session bytes or setup');
  // The legacy relay hashed bundle || UTF-8(JSON(setup)). Build that input
  // once, without materializing both a Blob and a full-size ArrayBuffer.
  const suffix = new TextEncoder().encode(json);
  const input = new Uint8Array(bytes.byteLength + suffix.byteLength);
  input.set(bytes);
  input.set(suffix, bytes.byteLength);
  const digest = await crypto.subtle.digest('SHA-256', input);
  return Array.from(new Uint8Array(digest), n => n.toString(16).padStart(2, '0')).join('');
}

export function atEntry<T>(seq: number, time: number, action: () => T): T {
  try {
    return action();
  } catch (reason) {
    const detail = reason instanceof Error ? reason.message : String(reason);
    throw Error(`Session entry ${seq} at ${time} ms · ${detail}`, { cause: reason });
  }
}

function checkEntry(entry: VoxletSessionEntry, version: number, actors: Set<string>) {
  switch (entry.op) {
    case 'act':
      if (!onlyFields(entry, 'seq', 'op', 'packets', 'statuses') ||
          !Array.isArray(entry.packets) || !Array.isArray(entry.statuses) ||
          entry.statuses.length !== entry.packets.length ||
          entry.packets.some((p, i) => !validPacket(p) || !actors.has(p.actor_id) ||
            !['changed', 'queued', 'retriggered', 'unchanged'].includes(entry.statuses[i]))) {
        throw Error('Invalid recorded action');
      }
      break;
    case 'host':
      if (version !== 2 || !onlyFields(entry, 'seq', 'op', 'actorId', 'edit', 'timeMs', 'applied') ||
          !concreteId(entry.actorId) || !actors.has(entry.actorId) || !validEdit(entry.edit) ||
          !confirmsEdit(entry.edit, entry.applied, entry.timeMs)) throw Error('Invalid recorded host edit');
      break;
    case 'effect':
      if (!onlyFields(entry, 'seq', 'op', 'command')) throw Error('Invalid recorded effect');
      checkEffect(entry.command, actors);
      break;
    case 'step':
      if (!onlyFields(entry, 'seq', 'op', 'dtMs')) throw Error('Invalid recorded step');
      checkStep(entry.dtMs);
      break;
    default:
      throw Error('Unknown recorded operation');
  }
}

// Use the original deltas for simulation. A compensated presentation clock
// keeps e.g. 360 × (1000 / 30) from acquiring an extra output frame.
export function timeline(recording: VoxletSessionRecording) {
  const times = [0];
  let sum = 0;
  let remainder = 0;
  for (const entry of recording.entries) {
    if (entry.op === 'step' && entry.dtMs > 0) {
      const delta = entry.dtMs - remainder;
      const next = sum + delta;
      remainder = (next - sum) - delta;
      sum = next;
    }
    const round = Math.round(sum);
    times.push(Math.abs(round - sum) <= Number.EPSILON * sum ? round : sum);
  }
  return { times, durationMs: times[times.length - 1] };
}

/** Validate and detach a JSON recording. Replay additionally checks the
 * actual source, cast, capabilities, cue bindings and execution receipts. */
export function validateVoxletSession(input: unknown): VoxletSessionRecording {
  const data = structuredClone(input) as VoxletSessionRecording;
  if (!onlyFields(data, 'version', 'sourceId', 'initial', 'count', 'entries') ||
      (data.version !== 1 && data.version !== 2) ||
      typeof data.sourceId !== 'string' || !data.sourceId.trim()) throw Error('Invalid session source or version');
  if (!Array.isArray(data.entries) || data.entries.length !== data.count) throw Error('Incomplete recording');
  if (!onlyFields(data.initial, 'paused', 'actors') || !decodeVoxletControl('observeActors',
    JSON.stringify({ ...data.initial, cursor: 'initial', ok: true, timeMs: 0 })).ok) throw Error('Invalid initial cast');
  const actors = new Set(data.initial.actors.map(a => a.id));
  let time = 0;
  for (const [seq, entry] of data.entries.entries()) {
    atEntry(seq, time, () => {
      if (entry?.seq !== seq) throw Error('Invalid session order');
      checkEntry(entry, data.version, actors);
      if (entry.op === 'step') time += entry.dtMs;
      if (time > Number.MAX_SAFE_INTEGER) throw Error('Session duration exceeds exact clock range');
    });
  }
  return data;
}
