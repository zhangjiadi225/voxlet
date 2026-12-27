import {
  decodeVoxletControl,
  encodeVoxletCommand,
  VOXLET_AGENT_COMMANDS,
  type VoxletAgentPacket,
  type VoxletController,
  type VoxletControlSnapshot,
  type VoxletActionResult,
  type WasmVoxletEngineInstance,
} from '@voxlet/protocol';

type Inspection = Pick<WasmVoxletEngineInstance, 'inspectJson'>;

/** The same protocol used on mounted native renderers. Requires an engine with a loaded scene. */
export function createVoxletController(engine: Inspection): VoxletController {
  return {
    observeActors(options = {}) {
      if (!engine.inspectJson) return { ok: false, reason: 'unsupported' };
      try {
        const request = encodeVoxletCommand({ ...options, op: 'observeActors' });
        return decodeVoxletControl('observeActors', engine.inspectJson(request), options.actorIds, options.near);
      } catch {
        return { ok: false, reason: 'invalidResponse' };
      }
    },
    checkActions(cursor, packets) {
      if (!engine.inspectJson) return { ok: false, reason: 'unsupported' };
      try {
        const ids = packets.map(packet => packet.actor_id);
        const request = encodeVoxletCommand({ op: 'checkActions', cursor, packets });
        const checked = decodeVoxletControl('checkActions', engine.inspectJson(request), ids);
        return checked.ok && checked.cursor !== cursor ? { ok: false, reason: 'staleState' } : checked;
      } catch {
        return { ok: false, reason: 'invalidResponse' };
      }
    },
    act(cursor, packets) {
      if (!engine.inspectJson) return { ok: false, reason: 'unsupported' };
      try {
        const ids = packets.map(packet => packet.actor_id);
        const request = encodeVoxletCommand({ op: 'act', cursor, packets });
        return decodeVoxletControl('act', engine.inspectJson(request), ids, cursor);
      } catch {
        return { ok: false, reason: 'invalidResponse' };
      }
    },
  };
}

export interface VoxletAgentSeat {
  readonly actorId: string;
  /** A new copy of the common start state, never a peer's pending commands. */
  observe(): VoxletControlSnapshot;
  /** One response per turn. An empty list explicitly passes. */
  submit(packets: VoxletAgentPacket[]): void;
}

/** Collect simultaneous decisions against one immutable starting state.
 * The host supplies a stable roster and clock. It can cancel a pending turn,
 * e.g. to let a person take over, without issuing any packets. */
export function beginVoxletTurn(
  controller: VoxletController, actorIds: readonly string[], visibleIds: readonly string[] = actorIds,
) {
  if (!Array.isArray(actorIds) || !Array.isArray(visibleIds)) throw new Error('Expected actor ID arrays');
  const roster = [...actorIds];
  const observed = [...new Set([...roster, ...visibleIds])];
  if (!roster.length || new Set(roster).size !== roster.length ||
      observed.some(id => typeof id !== 'string' || !id.trim() || id === '*')) {
    throw new Error('Expected unique, concrete actor IDs');
  }
  const state = controller.observeActors({ actorIds: observed, catalog: true });
  if (!state.ok) throw new Error(state.reason);
  const pending = new Map<string, VoxletAgentPacket[]>();
  let closed = false;
  const open = () => {
    if (closed) throw new Error('Closed turn');
  };
  const seats: VoxletAgentSeat[] = roster.map((id) => Object.freeze({
    actorId: id,
    observe() {
      open();
      return structuredClone(state);
    },
    submit(packets: VoxletAgentPacket[]) {
      open();
      if (pending.has(id)) throw new Error('Duplicate submission');
      if (!Array.isArray(packets)) throw new Error('Expected a packet array');
      const copy = structuredClone(packets);
      for (const packet of copy) {
        if (packet?.actor_id !== id || !VOXLET_AGENT_COMMANDS.includes(packet.cmd)) {
          throw new Error('Out-of-scope actor or command');
        }
      }
      // Reject an invalid decision while this seat can still correct it. The
      // engine validates the combined batch again at commit, including its cursor.
      const checked = controller.checkActions(state.cursor, copy);
      if (!checked.ok) throw new Error(checked.reason);
      pending.set(id, copy);
    },
  }));
  return {
    seats: Object.freeze(seats),
    cancel() {
      closed = true;
      pending.clear();
    },
    commit(): VoxletActionResult {
      open();
      if (pending.size !== roster.length) throw new Error('Missing agent submission');
      closed = true;
      const packets = roster.flatMap((id) => pending.get(id)!);
      pending.clear();
      return controller.act(state.cursor, packets);
    },
  };
}
