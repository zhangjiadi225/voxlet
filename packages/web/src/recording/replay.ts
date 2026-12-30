import type { VoxletAgentPacket, VoxletEffectCommand, VoxletEffectTrack, WasmVoxletEngineInstance } from '@voxlet/protocol';
import { checkEffect, onlyFields, validPacket } from './inputs.js';
import {
  atEntry, sameValue, timeline, validateVoxletSession,
  type VoxletSessionEntry, type VoxletSessionRecording, type VoxletSessionReplacement,
} from './format.js';
import { prepareReplay } from './session.js';

type Session = ReturnType<typeof prepareReplay>;
type Batch = { packets: VoxletAgentPacket[]; accepted: number; applied: number };

// Only a detached working copy can reissue receipts, starting at its edit.
// The original prefix and every ordinary replay must still match exactly.
export function dispatch(
  session: Session, entry: VoxletSessionEntry, time: number,
  mode: 'present' | 'advance' | 'recompute' = 'present',
) {
  const recompute = mode === 'recompute';
  return atEntry(entry.seq, time, () => {
    switch (entry.op) {
      case 'step':
        return session.step(entry.dtMs, mode === 'present');
      case 'effect':
        session.effect(entry.command);
        break;
      case 'host': {
        const reply = session.edit(entry.actorId, entry.edit);
        if (!reply.ok) throw Error(reply.reason);
        if (recompute) {
          entry.applied = reply.edit;
          entry.timeMs = reply.timeMs;
        } else if (reply.timeMs !== entry.timeMs || !sameValue(reply.edit, entry.applied)) {
          throw Error('Host receipt diverged');
        }
        break;
      }
      case 'act': {
        const reply = session.act(entry.packets);
        if (!reply.ok) throw Error(reply.reason);
        const statuses = reply.receipts.map(r => r.targets[0].status);
        if (!reply.complete || (!recompute && !sameValue(statuses, entry.statuses))) {
          throw Error('Session receipt diverged');
        }
        if (recompute) entry.statuses = statuses;
        return { packets: entry.packets, accepted: reply.accepted, applied: reply.applied };
      }
    }
  });
}

/** Use an independent engine with the same host setup. Advance once per
 * recorded step, including skipped presentations. No external decisions,
 * pointer picking or event handlers are invoked. Discard on failure. */
export function replayVoxletSession(
  engine: WasmVoxletEngineInstance, sourceId: string, recording: VoxletSessionRecording,
) {
  const data = validateVoxletSession(recording);
  const { times } = timeline(data);
  const session = prepareReplay(engine, sourceId, data, times);
  return (function* () {
    let batches: Batch[] = [];
    for (const entry of data.entries) {
      const result = dispatch(session, entry, times[entry.seq]);
      if (!result) continue;
      if ('packets' in result) batches.push(structuredClone(result));
      else if (entry.op === 'step') {
        yield { ...result, dtMs: entry.dtMs, batches };
        batches = [];
      }
    }
    session.checkCurrent();
  })();
}

// An effect may target multiple actors or a world point. Editing its timing
// or appearance must not redirect a beam, cancel another clip, or clear a scene.
function sameEffectScope(before: VoxletEffectCommand, after: VoxletEffectCommand) {
  if (before.op !== after.op) return false;
  if ('id' in before && (!('id' in after) || before.id !== after.id)) return false;
  if (before.op !== 'play' || after.op !== 'play') return true;
  function targets({ at, effect }: VoxletEffectTrack) {
    const endpoint = effect.kind === 'beam' || effect.kind === 'field' ? effect.to : undefined;
    return endpoint ? [at.actor, endpoint.actor] : [at.actor];
  }
  const allowed = new Set(before.tracks.flatMap(targets));
  return after.tracks.every(track => targets(track).every(target => allowed.has(target)));
}

function replace(entry: VoxletSessionEntry, change: VoxletSessionReplacement, actors: Set<string>) {
  if (entry.op === 'host' && change?.op === 'host' && onlyFields(change, 'op', 'actorId', 'edit') &&
      entry.actorId === change.actorId && change.edit?.cmd === entry.edit.cmd) {
    entry.edit = change.edit;
  } else if (entry.op === 'act' && change?.op === 'act' && onlyFields(change, 'op', 'packets') &&
      Array.isArray(change.packets) && change.packets.length === entry.packets.length &&
      entry.packets.every((p, i) => validPacket(change.packets[i]) &&
        p.actor_id === change.packets[i].actor_id)) {
    entry.packets = change.packets;
  } else if (entry.op === 'effect' && change?.op === 'effect' && onlyFields(change, 'op', 'command')) {
    checkEffect(change.command, actors);
    if (!sameEffectScope(entry.command, change.command)) throw Error('Replacement must preserve effect scope');
    entry.command = change.command;
  } else {
    throw Error('Replacement must preserve operation and actor scope');
  }
}

/** Reperform one changed input and its dependent suffix in a clean engine.
 * No decisions are re-run. Discard this engine on failure or cancellation. */
export async function editVoxletSession(
  engine: WasmVoxletEngineInstance, sourceId: string, recording: VoxletSessionRecording,
  seq: number, replacement: VoxletSessionReplacement, signal?: AbortSignal,
): Promise<VoxletSessionRecording> {
  signal?.throwIfAborted();
  const copy = validateVoxletSession(recording);
  if (!Number.isSafeInteger(seq) || !copy.entries[seq]) throw RangeError('Unknown session entry ' + seq);
  const { times } = timeline(copy);
  const actors = new Set(copy.initial.actors.map(a => a.id));
  atEntry(seq, times[seq], () => replace(copy.entries[seq], structuredClone(replacement), actors));
  const session = prepareReplay(engine, sourceId, copy, times);
  // Leave time for input and cancellation during long replays. Wall time
  // determines only when to yield. The simulation still uses recorded steps.
  let slice = performance.now();
  for (const entry of copy.entries) {
    signal?.throwIfAborted();
    dispatch(session, entry, times[entry.seq], entry.seq >= seq ? 'recompute' : 'advance');
    if (performance.now() - slice >= 8) {
      await new Promise<void>(resolve => setTimeout(resolve, 0));
      slice = performance.now();
    }
  }
  signal?.throwIfAborted();
  session.checkCurrent();
  return copy;
}
