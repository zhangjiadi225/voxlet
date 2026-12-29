import {
  VOXLET_AGENT_COMMANDS,
  VOXLET_HOST_PACKET_SCHEMA,
  type VoxletActorObservation,
  type VoxletAgentPacket,
  type VoxletJsonSchema,
} from '@voxlet/protocol';
import type { VoxletAgentSeat } from './control.js';

type Command = VoxletAgentPacket['cmd'];
type Fields = { required: string[]; optional?: string[] };
const fields: Record<Command, Fields> = {
  setActorTransform: { required: ['position', 'yaw'], optional: ['scale', 'duration_ms'] },
  resetActorTransform: { required: [] },
  playActorClip: { required: ['clip_id'] },
  playActorSequence: { required: ['clips'], optional: ['priority'] },
  seekActorTimeMs: { required: ['clip_id', 'time_ms'] },
  setAgentState: { required: ['state'] },
  setAgentParam: { required: ['name', 'value'] },
  clearAgentParam: { required: ['name'] },
};

/** The runtime checks values. Reject extra host fields before persisting a turn. */
export function hasAgentPacketFields(packet: VoxletAgentPacket): boolean {
  if (!VOXLET_AGENT_COMMANDS.includes(packet?.cmd) || typeof packet.actor_id !== 'string' ||
      !packet.actor_id.trim() || packet.actor_id === '*') return false;
  const { required, optional = [] } = fields[packet.cmd];
  return required.every(key => Object.hasOwn(packet, key)) &&
    Object.keys(packet).every(key => key === 'actor_id' || key === 'cmd' ||
      required.includes(key) || optional.includes(key));
}

function describeActions(actor: VoxletActorObservation) {
  const clips = actor.clips ?? [];
  const params = (actor.parameters ?? []).map(param => param.id);
  const properties: Record<string, VoxletJsonSchema> = {
    ...VOXLET_HOST_PACKET_SCHEMA.properties,
    clip_id: { type: 'string', enum: clips },
    clips: { type: 'array', minItems: 1, items: { type: 'string', enum: clips } },
    name: { type: 'string', enum: params },
  };
  const available = VOXLET_AGENT_COMMANDS.filter(cmd => {
    if (cmd === 'setActorTransform' || cmd === 'resetActorTransform') return actor.controllable;
    if (cmd === 'setAgentParam' || cmd === 'clearAgentParam') return params.length > 0;
    return cmd === 'setAgentState' || clips.length > 0;
  });
  return available.map(cmd => {
    const { required, optional = [] } = fields[cmd];
    return {
      type: 'object',
      additionalProperties: false,
      required: ['cmd', ...required],
      properties: {
        cmd: { type: 'string', enum: [cmd] },
        ...Object.fromEntries([...required, ...optional].map(key => [key, properties[key]])),
      },
    };
  });
}

function reply(data: unknown, isError = false) {
  return { isError, content: [{ type: 'text' as const, text: JSON.stringify(data) }] };
}

function object(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

// A cancelled turn can be reopened at the same engine cursor. Bind replies to
// the seat itself, including when a transport recreates an adapter per request.
// This prevents stale or misrouted submissions. It does not authenticate callers.
const seatTokens = new WeakMap<VoxletAgentSeat, string>();

/** Bind one trusted, already scoped seat to tools/list and tools/call. The host
 * owns transport and authentication. Never pass a renderer or peer seat to a model. */
export function createVoxletTurnTools(seat: VoxletAgentSeat) {
  const initial = seat.observe();
  const actor = initial.actors.find(item => item.id === seat.actorId);
  if (!actor) throw new Error('Seat has no matching actor');
  const seatToken = seatTokens.get(seat) ?? globalThis.crypto.randomUUID();
  seatTokens.set(seat, seatToken);
  const schemas = describeActions(actor);
  const submissionFields = {
    cursor: { type: 'string' },
    seatToken: { type: 'string' },
    packets: { type: 'array', items: { anyOf: schemas } },
  };
  const tools = [
    {
      name: 'voxlet_observe_turn',
      description: 'Read the shared turn snapshot, your actor ID, allowed actions, cursor and seatToken.',
      inputSchema: { type: 'object', properties: {}, additionalProperties: false },
    },
    {
      name: 'voxlet_submit_turn',
      description: 'Echo your cursor and seatToken. Submit once without actor_id. Pass with an empty packets array. Only the host commits.',
      inputSchema: {
        type: 'object', required: Object.keys(submissionFields), additionalProperties: false,
        properties: submissionFields,
      },
    },
  ];
  return {
    listTools: () => ({ tools: structuredClone(tools) }),
    callTool(name: string, args: unknown = {}) {
      try {
        if (!object(args)) throw new Error('Expected an argument object');
        if (name === 'voxlet_observe_turn') {
          if (Object.keys(args).length) throw new Error('Observation takes no arguments');
          return reply({
            ...seat.observe(),
            actorId: seat.actorId,
            seatToken,
            commands: schemas.map(schema => schema.properties.cmd.enum[0]),
          });
        }
        if (name !== 'voxlet_submit_turn') throw new Error('Unknown turn tool');
        if (args.cursor !== initial.cursor || args.seatToken !== seatToken) throw new Error('staleState');
        if (!Array.isArray(args.packets) || Object.keys(args).some(key => !Object.hasOwn(submissionFields, key))) {
          throw new Error('Expected cursor, seatToken and packets');
        }
        const packets = args.packets.map((packet: unknown) => {
          if (!object(packet)) throw new Error('Expected a packet object');
          const schema = schemas.find(item => item.properties.cmd.enum[0] === packet.cmd);
          if (!schema || schema.required.some(key => !Object.hasOwn(packet, key)) ||
              Object.keys(packet).some(key => !Object.hasOwn(schema.properties, key))) {
            throw new Error('Unexpected command or fields for this actor');
          }
          // The engine validates values, clip IDs, parameter ranges and the
          // current cursor before this submission can occupy the seat.
          return { ...packet, actor_id: seat.actorId } as VoxletAgentPacket;
        });
        seat.submit(packets);
        return reply({ submitted: true, actorId: seat.actorId, cursor: initial.cursor });
      } catch (err) {
        return reply({ reason: err instanceof Error ? err.message : String(err) }, true);
      }
    },
  };
}
