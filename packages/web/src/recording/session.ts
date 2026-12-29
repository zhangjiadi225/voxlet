import {
  encodeVoxletCommand, type VoxletAgentPacket, type VoxletController, type VoxletEffectCommand, type VoxletEngineEvent,
  type VoxletObservedFrame, type VoxletSessionEdit, type VoxletSessionEditResult, type WasmVoxletEngineInstance,
} from '@voxlet/protocol';
import { createVoxletController } from '../control.js';
import { sendEffectCommand } from '../effects.js';
import { stepObserved } from '../frame.js';
import { applyEdit, checkEdit } from './edits.js';
import { checkEffect, validPacket } from './inputs.js';
import {
  atEntry, checkStep, sameValue, type VoxletSessionEntry, type VoxletSessionRecording,
} from './format.js';

function start(engine: WasmVoxletEngineInstance, sourceId: string) {
  if (typeof sourceId !== 'string' || !sourceId.trim()) throw Error('Missing session source ID');
  const controller = createVoxletController(engine);
  const state = controller.observeActors();
  if (!state.ok) throw Error(state.reason);
  if (state.timeMs !== 0) throw Error('Prepare a fresh scene at time zero');
  let expected = state.cursor;
  let revision = engine.sessionRevision?.();
  function readHeader() {
    const header = controller.observeActors({ actorIds: [] });
    if (!header.ok) throw Error(header.reason);
    return header;
  }
  // An external write or a scene replacement between steps must not redirect
  // the next cue. Refresh the cursor only after one of our own writes.
  function checkHistory() {
    if (revision !== engine.sessionRevision?.()) throw Error('Session changed outside recording or playback');
  }
  function checkCurrent() {
    checkHistory();
    if (readHeader().cursor !== expected) throw Error('Session changed outside recording or playback');
  }
  return {
    initial: { paused: state.paused, actors: state.actors },
    get cursor() { return expected; },
    controller,
    checkCurrent,
    act(packets: VoxletAgentPacket[]) {
      checkHistory();
      const reply = controller.act(expected, packets);
      if (reply.ok) expected = reply.cursor;
      return reply;
    },
    checkEdit(actorId: string, edit: VoxletSessionEdit) {
      if (!state.actors.some(a => a.id === actorId)) return { ok: false as const, reason: 'Unknown actor' };
      return checkEdit(engine, expected, actorId, edit);
    },
    edit(actorId: string, edit: VoxletSessionEdit): VoxletSessionEditResult {
      checkHistory();
      const result = applyEdit(engine, expected, actorId, edit);
      if (result.ok) {
        const header = readHeader();
        if (header.cursor !== result.cursor || header.timeMs !== result.timeMs) {
          return { ok: false, reason: 'Unconfirmed session edit' };
        }
        expected = result.cursor;
      }
      return result;
    },
    checkEffectBindings(command: VoxletEffectCommand) {
      if (!engine.sendEffectCommand) throw Error('Effect tracks unavailable');
      engine.checkEffectCommand?.(encodeVoxletCommand(command));
    },
    effect(command: VoxletEffectCommand) {
      checkCurrent();
      sendEffectCommand(engine, command);
      revision = engine.sessionRevision?.();
    },
    preview(dtMs: number): VoxletObservedFrame | null | undefined {
      if (!engine.previewObserved) return;
      checkCurrent();
      const result = JSON.parse(engine.previewObserved(dtMs));
      checkCurrent();
      if (result === null) return; // This scene needs an independent replay.
      if (result.frame !== null && !Number.isFinite(result.frame?.timeMs)) throw Error('Unconfirmed preview');
      return result.frame; // A null frame is a skipped presentation, not a step.
    },
    step(dtMs: number, present = true) {
      checkCurrent();
      // Preserve every original interval, including zero-time steps. A failed
      // advance may have spent its interval, so never retry it on this stage.
      const result = !present && engine.advanceSession
        ? { frame: null, events: JSON.parse(engine.advanceSession(dtMs)) as VoxletEngineEvent[] }
        : stepObserved(engine, dtMs);
      if (!Array.isArray(result?.events) || (result.frame !== null && !Number.isFinite(result.frame?.timeMs))) {
        throw Error('Unconfirmed observed step');
      }
      if (dtMs > 0) expected = readHeader().cursor;
      revision = engine.sessionRevision?.();
      return result;
    },
  };
}

/** Start after loading the bundle and applying the reproducible host setup.
 * Bind sourceId to both. Give this session exclusive control of the engine
 * until finish(). Preflight, observation and cancelled seats never write entries. */
export function recordVoxletSession(engine: WasmVoxletEngineInstance, sourceId: string) {
  const session = start(engine, sourceId);
  const actors = new Set(session.initial.actors.map(a => a.id));
  const entries: VoxletSessionEntry[] = [];
  let open = true;
  function requireOpen() {
    if (!open) throw Error('Recording was closed or interrupted');
  }
  // A thrown bridge call may have mutated the runtime. A partial batch may
  // also have effects even if its last action failed. Never retry or seal it.
  const controller: VoxletController = {
    ...session.controller,
    act(cursor, packets) {
      requireOpen();
      if (cursor !== session.cursor) return { ok: false, reason: 'staleState' };
      const copy = structuredClone(packets);
      if (!Array.isArray(copy) || !copy.every(p => validPacket(p) && actors.has(p.actor_id))) {
        return { ok: false, reason: 'Invalid recording packet fields' };
      }
      // Decode and validate on the read-only path first. A malformed direct
      // call can then be corrected without discarding earlier recorded turns.
      const checked = session.controller.checkActions(cursor, copy);
      if (!checked.ok) return checked;
      open = false;
      const result = session.act(copy);
      if (result.ok && result.complete) {
        const statuses = result.receipts.map(row => row.targets[0].status);
        entries.push({ seq: entries.length, op: 'act', packets: copy, statuses });
        open = true;
      }
      return result;
    },
  };
  return {
    controller,
    /** Host only. Pass the chosen actor and part, never the pointer or seat. */
    edit(actorId: string, edit: VoxletSessionEdit): VoxletSessionEditResult {
      requireOpen();
      const copy = structuredClone(edit);
      const check = session.checkEdit(actorId, copy);
      if (!check.ok) return check;
      open = false;
      const result = session.edit(actorId, copy);
      if (result.ok) {
        entries.push({
          seq: entries.length, op: 'host', actorId, edit: copy,
          timeMs: result.timeMs, applied: structuredClone(result.edit),
        });
        open = true;
      }
      return result;
    },
    sendEffectCommand(command: VoxletEffectCommand) {
      requireOpen();
      const copy = structuredClone(command);
      checkEffect(copy, actors);
      session.checkEffectBindings(copy);
      open = false;
      session.effect(copy);
      entries.push({ seq: entries.length, op: 'effect', command: copy });
      open = true;
    },
    stepObserved(dtMs: number) {
      requireOpen();
      checkStep(dtMs);
      open = false;
      const result = session.step(dtMs);
      // Even a null frame consumed this interval. Preserve zero-time redraws too.
      entries.push({ seq: entries.length, op: 'step', dtMs });
      open = true;
      return result;
    },
    finish(): VoxletSessionRecording {
      requireOpen();
      open = false;
      session.checkCurrent();
      const version = entries.some(e => e.op === 'host') ? 2 : 1;
      return { version, sourceId, initial: session.initial, count: entries.length, entries };
    },
  };
}

/** Check every binding before writing. Host edits and agent actions cannot
 * change membership or rig catalogs. Runtime priority is decided at dispatch. */
export function prepareReplay(
  engine: WasmVoxletEngineInstance, sourceId: string, recording: VoxletSessionRecording, times: number[],
) {
  const session = start(engine, sourceId);
  if (recording.sourceId !== sourceId || !sameValue(session.initial, recording.initial)) {
    throw Error('Incompatible session source or initial cast');
  }
  for (const entry of recording.entries) {
    atEntry(entry.seq, times[entry.seq], () => {
      if (entry.op === 'act' || entry.op === 'host') {
        const checked = entry.op === 'act'
          ? session.controller.checkActions(session.cursor, entry.packets)
          : session.checkEdit(entry.actorId, entry.edit);
        if (!checked.ok) throw Error(checked.reason);
      } else if (entry.op === 'effect') {
        session.checkEffectBindings(entry.command);
      } else if (entry.op === 'step' && !engine.stepObserved) {
        throw Error('Observed steps unavailable');
      }
    });
  }
  return session;
}
