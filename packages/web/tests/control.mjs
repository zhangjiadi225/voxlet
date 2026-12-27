// Run after the protocol and web TypeScript builds.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { beginVoxletTurn, createVoxletController } from '../dist/control.js';
import { createVoxletTurnTools } from '../dist/turnTools.js';

function actor(id) {
  return {
    id, position: [0, 0, 0], yaw: 0, scale: 1, clockMs: 10, state: 'idle',
    requestedClip: 'idle', controllable: id !== 'patrol', spawned: false,
    clips: ['idle', 'wave'], bones: ['hand'], sockets: [],
    parameters: id === 'left' ? [{
      id: 'speed', allow_host: true, source: 'default', value: 0, min: 0, max: 1, kind: 'scalar',
    }] : [],
  };
}

function controller() {
  let revision = 0;
  const calls = [];
  const inspect = request => {
    calls.push(request);
    const { op, cursor, packets, actorIds } = request;
    if (op === 'observeActors') return {
      ok: true, timeMs: 10, paused: true, cursor: String(revision), actors: actorIds.map(actor),
    };
    if (cursor !== String(revision)) return { ok: false, reason: 'staleState' };
    if (packets.some(p => p.clip_id === 'missing')) return {
      ok: false, reason: 'unknown clip', failedIndex: 0, receipts: [],
    };
    if (op === 'checkActions') return { ok: true, cursor };
    assert.equal(op, 'act');
    return {
      ok: true, cursor: String(++revision), complete: true, accepted: packets.length, applied: packets.length,
      receipts: packets.map(({ actor_id }, index) => ({ index, targets: [{ actor_id, status: 'changed' }] })),
    };
  };
  return { host: createVoxletController({ inspectJson: raw => JSON.stringify(inspect(JSON.parse(raw))) }), calls };
}

const wave = actor_id => ({ cmd: 'playActorClip', actor_id, clip_id: 'wave' });
const observeTurn = tools => JSON.parse(tools.callTool('voxlet_observe_turn').content[0].text);

test('one observation, private decisions and fixed roster order, even in reverse arrival order', () => {
  const { host, calls } = controller();
  const roster = ['left', 'right'];
  const turn = beginVoxletTurn(host, roster, ['patrol', 'left']);
  const [a, b] = turn.seats;
  roster.reverse();
  const start = a.observe();
  assert.deepEqual(start.actors.map(item => item.id), ['left', 'right', 'patrol']);
  start.actors[0].position[0] = 999;
  assert.equal(b.observe().actors[0].position[0], 0);
  const packets = [wave('right')];
  b.submit(packets);
  packets[0].actor_id = 'patrol';
  assert.throws(() => turn.commit(), /Missing/);
  assert.throws(() => b.submit([]), /Duplicate/);
  assert.deepEqual(a.observe().actors[1], actor('right'));
  a.submit([wave('left')]);
  assert.equal(calls.filter(r => r.op === 'observeActors').length, 1);
  assert.equal(calls.filter(r => r.op === 'act').length, 0);
  assert.equal(turn.commit().complete, true);
  assert.deepEqual(calls.at(-1).packets, [wave('left'), wave('right')]);
  assert.throws(() => a.submit([]), /Closed/);
  assert.throws(() => turn.commit(), /Closed/);
});

test('invalid decisions can be corrected while the other seat stays private', () => {
  const { host } = controller();
  for (const ids of [[], ['*'], [' '], ['left', 'left'], 'ab', [null]]) {
    assert.throws(() => beginVoxletTurn(host, ids));
  }
  const turn = beginVoxletTurn(host, ['left', 'right']);
  const [a, b] = turn.seats;
  b.submit([]);
  for (const packet of [wave('*'), wave('right'), { cmd: 'setPaused', actor_id: 'left', paused: true },
    { cmd: 'despawnActor', actor_id: 'left' }]) {
    assert.throws(() => a.submit([packet]), /scope/);
  }
  assert.throws(() => a.submit([{ ...wave('left'), clip_id: 'missing' }]), /unknown clip/);
  a.submit([wave('left')]);
  assert.equal(turn.commit().applied, 1);
});

test('operator cancellation and intervening commands invalidate pending decisions', () => {
  const { host, calls } = controller();
  const cancelled = beginVoxletTurn(host, ['left']);
  cancelled.seats[0].submit([wave('left')]);
  cancelled.cancel();
  assert.throws(() => cancelled.commit(), /Closed/);
  assert.throws(() => cancelled.seats[0].observe(), /Closed/);
  assert.equal(calls.filter(r => r.op === 'act').length, 0);
  const first = beginVoxletTurn(host, ['left']);
  const second = beginVoxletTurn(host, ['right']);
  first.seats[0].submit([]);
  second.seats[0].submit([wave('right')]);
  assert.equal(first.commit().accepted, 0);
  assert.equal(second.commit().reason, 'staleState');
  assert.throws(() => second.commit(), /Closed/);
});

test('turn tools discover per-actor commands, bind identity and reserve execution for the host', () => {
  const { host, calls } = controller();
  const turn = beginVoxletTurn(host, ['left', 'patrol']);
  const [left, patrol] = turn.seats.map(createVoxletTurnTools);
  const { commands, actorId, cursor, seatToken } = observeTurn(left);
  const other = observeTurn(patrol);
  assert.equal(actorId, 'left');
  assert.equal(commands.includes('setAgentParam'), true);
  assert.equal(other.commands.includes('setActorTransform'), false);
  assert.equal(other.commands.includes('setAgentParam'), false);
  const input = left.listTools().tools[1].inputSchema;
  assert.deepEqual(input.required, ['cursor', 'seatToken', 'packets']);
  const schemas = input.properties.packets.items.anyOf;
  const clip = schemas.find(s => s.properties.cmd.enum[0] === 'playActorClip');
  assert.deepEqual(clip.properties.clip_id.enum, ['idle', 'wave']);
  assert.equal('actor_id' in clip.properties, false);
  assert.equal(left.callTool('voxlet_send_packet', {}).isError, true);
  for (const args of [
    { cursor, packets: [] }, { cursor: 'old', seatToken, packets: [] },
    { cursor, seatToken, packets: [wave('patrol')] }, { cursor, seatToken, packets: [{ cmd: 'setPaused' }] },
    { cursor, seatToken, packets: [{ cmd: 'playActorClip' }] }, { cursor, seatToken, packets: [], actor_id: 'patrol' },
  ]) assert.equal(left.callTool('voxlet_submit_turn', args).isError, true);
  assert.equal(left.callTool('voxlet_submit_turn', {
    cursor, seatToken, packets: [{ cmd: 'playActorClip', clip_id: 'wave' }],
  }).isError, false);
  assert.equal(patrol.callTool('voxlet_submit_turn', { cursor, seatToken: other.seatToken, packets: [] }).isError, false);
  assert.equal(calls.some(c => c.op === 'act'), false);
  assert.equal(turn.commit().applied, 1);
  assert.deepEqual(calls.at(-1).packets, [wave('left')]);
  assert.equal(left.callTool('voxlet_observe_turn').isError, true);
});

test('cancelled requests and misrouted retries cannot reserve a new seat at the same cursor', () => {
  const { host, calls } = controller();
  const cancelled = beginVoxletTurn(host, ['left', 'right']);
  const old = createVoxletTurnTools(cancelled.seats[0]);
  const { cursor, seatToken } = observeTurn(old);
  const delayed = { cursor, seatToken, packets: [{ cmd: 'playActorClip', clip_id: 'wave' }] };
  cancelled.cancel();

  const turn = beginVoxletTurn(host, ['left', 'right']);
  const [left, right] = turn.seats.map(createVoxletTurnTools);
  const a = observeTurn(left);
  const b = observeTurn(right);
  assert.equal(a.cursor, cursor);
  assert.equal(b.cursor, cursor);
  assert.equal(typeof a.seatToken, 'string');
  assert.notEqual(a.seatToken, seatToken);
  assert.notEqual(a.seatToken, b.seatToken);
  const sameSeat = createVoxletTurnTools(turn.seats[0]);
  assert.equal(observeTurn(sameSeat).seatToken, a.seatToken);
  const current = { ...delayed, seatToken: a.seatToken };
  for (const [tools, request] of [[left, delayed], [right, current]]) {
    const result = tools.callTool('voxlet_submit_turn', request);
    assert.equal(result.isError, true);
    assert.equal(JSON.parse(result.content[0].text).reason, 'staleState');
  }
  assert.equal(calls.some(req => req.op === 'checkActions'), false);
  assert.equal(sameSeat.callTool('voxlet_submit_turn', current).isError, false);
  assert.equal(left.callTool('voxlet_submit_turn', current).isError, true);
  assert.equal(right.callTool('voxlet_submit_turn', { cursor, seatToken: b.seatToken, packets: [] }).isError, false);
  assert.equal(turn.commit().applied, 1);
  assert.deepEqual(calls.filter(req => req.op === 'act'), [{ op: 'act', cursor, packets: [wave('left')] }]);
});

test('malformed and non-finite decisions leave the seat open for correction', () => {
  const { host, calls } = controller();
  const turn = beginVoxletTurn(host, ['left']);
  const tools = createVoxletTurnTools(turn.seats[0]);
  const { cursor, seatToken } = observeTurn(tools);
  for (const packets of [
    null, {}, [null], new Array(1),
    [{ cmd: 'setActorTransform', position: [1, NaN, 0], yaw: 0 }],
    [{ cmd: 'setActorTransform', position: [0, 0, 0], yaw: 0, scale: null }],
    [{ cmd: 'setAgentParam', name: 'speed', value: Infinity }],
    [{ cmd: 'seekActorTimeMs', clip_id: 'wave', time_ms: 2 ** 53 }],
  ]) assert.equal(tools.callTool('voxlet_submit_turn', { cursor, seatToken, packets }).isError, true);
  assert.equal(calls.some(req => req.op === 'checkActions'), false);
  assert.equal(tools.callTool('voxlet_submit_turn', { cursor, seatToken, packets: [] }).isError, false);
  const result = turn.commit();
  assert.equal(result.complete, true);
  assert.notEqual(result.cursor, cursor);
});

test('incompatible or mismatched bridge responses fail closed', () => {
  assert.equal(createVoxletController({}).observeActors().reason, 'unsupported');
  const fixed = value => createVoxletController({ inspectJson: () => JSON.stringify(value) });
  const snapshot = { ok: true, cursor: 'a', paused: false, timeMs: 1, actors: [actor('left')] };
  for (const patch of [{ actors: [actor('other')] }, { actors: [] }, { actors: [{ ...actor('left'), state: 'bad' }] },
    { actors: [{ ...actor('left'), position: [] }] }, { paused: 'false' }, { cursor: undefined }]) {
    assert.equal(fixed({ ...snapshot, ...patch }).observeActors({ actorIds: ['left'] }).reason, 'invalidResponse');
  }
  const written = { ok: true, cursor: 'new', complete: true, accepted: 1, applied: 1,
    receipts: [{ index: 0, targets: [{ actor_id: 'left', status: 'changed' }] }] };
  for (const patch of [{ receipts: [] }, { accepted: 0 }, { applied: 5 }, { complete: false }, { cursor: 'a' }]) {
    assert.equal(fixed({ ...written, ...patch }).act('a', [wave('left')]).reason, 'invalidResponse');
  }
  const pass = { ok: true, cursor: 'a', complete: true, accepted: 0, applied: 0, receipts: [] };
  assert.equal(fixed(pass).act('a', []).reason, 'invalidResponse');
  assert.equal(fixed(written).act('a', [wave('right')]).reason, 'invalidResponse');
  assert.equal(fixed({ ok: true, cursor: 'new' }).checkActions('a', []).reason, 'staleState');
});

test('live proximity reads can only narrow an allowlist and must be nearest-first', () => {
  const options = { actorIds: ['left', 'peer', 'right'], near: { actorId: 'left', radius: 5, limit: 2 } };
  const row = (id, distance) => ({ ...actor(id), distance });
  let actors = [row('right', 1), row('peer', 5)];
  const api = createVoxletController({
    inspectJson(raw) {
      assert.deepEqual(JSON.parse(raw), { ...options, op: 'observeActors' });
      return JSON.stringify({ ok: true, actors, cursor: 'start', timeMs: 10, paused: true });
    },
  });
  assert.deepEqual(api.observeActors(options).actors, actors);
  for (const invalid of [
    [row('left', 0)], [row('peer', 5), row('right', 1)], [row('hidden', 1)],
    [row('right', 5.1)], [actor('peer')], [row('right', -1)],
  ]) {
    actors = invalid;
    assert.equal(api.observeActors(options).reason, 'invalidResponse');
  }
});
