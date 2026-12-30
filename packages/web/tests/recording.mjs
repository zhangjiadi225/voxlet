import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  beginVoxletTurn, createVoxletSessionPlayer, editVoxletSession, recordVoxletSession, replayVoxletSession,
  validateVoxletSession, voxletSessionDuration, voxletSessionFrames, voxletSessionSourceId, voxletSessionStoryboard,
  voxletSessionTimeline,
} from '../dist/runtime.js';

const move = id => ({ cmd: 'setActorTransform', actor_id: id, position: [12, 0, 0], yaw: 0, duration_ms: 480 });
const turn = id => ({ cmd: 'playActorSequence', actor_id: id, clips: ['turn', 'idle'], priority: 1 });
const glow = () => ({
  op: 'play', id: 'light', startMs: 0,
  tracks: [{ at: { actor: 'left' }, color: 0xefffff, durationMs: 200, effect: { kind: 'glow', radius: 10 } }],
});
const pose = (clip_id = 'turn') => ({
  cmd: 'setActorPoseLayers', layers: [{ root_bone_id: 'head', clip_id, weight: 0.6 }],
});
const spring = () => ({
  cmd: 'setActorJointSprings', joints: [{
    bone_id: 'fringe', axis: [0, 0, 2], rest_deg: 0, initial_deg: 10, max_deg: 20, frequency_hz: 3, damping_ratio: 0.4,
  }],
});
const drawing = (frame = 1) => ({ cmd: 'setLayerFrame', part: 'eye', frame });

function engine(generation, {
  time = 0, ids = ['left', 'right'], status = 'changed', missingFrame = false, confirm = r => r, emit = false,
} = {}) {
  let revision = 0;
  const poses = new Map();
  const cursor = () => generation + '-' + revision;
  const writes = [];
  return {
    writes,
    inspectJson(json) {
      const req = JSON.parse(json);
      if (req.op === 'observeActors') return JSON.stringify({
        ok: true, timeMs: time, paused: true, cursor: cursor(), actors: (req.actorIds ?? ids).map(id => ({
          id, position: [0, 0, 0], yaw: 0, scale: 1, clockMs: time, state: 'idle',
          requestedClip: 'idle', controllable: true, spawned: false,
        })),
      });
      if (req.cursor !== cursor()) return JSON.stringify({ ok: false, reason: 'staleState' });
      if (req.op === 'checkSessionEdit' || req.op === 'applySessionEdit') {
        const { edit, actorId } = req;
        if (!ids.includes(actorId) || edit.part === 'missing' || edit.frame > 1) {
          return JSON.stringify({ ok: false, reason: 'unknown drawing' });
        }
        if (req.op === 'checkSessionEdit') return JSON.stringify({ ok: true, cursor: cursor() });
        if (edit.layers) {
          for (const layer of edit.layers) {
            const old = poses.get(actorId)?.find(l => l.root_bone_id === layer.root_bone_id && l.clip_id === layer.clip_id);
            layer.start_ms ??= old?.start_ms ?? time;
            layer.weight = Math.fround(layer.weight);
          }
          poses.set(actorId, edit.layers.reverse());
        }
        for (const joint of edit.joints ?? []) {
          joint.start_ms ??= time;
          joint.velocity_deg_s ??= 0;
        }
        writes.push({ actorId, edit });
        revision++;
        return JSON.stringify(confirm({ ok: true, cursor: cursor(), actorId, timeMs: time, edit }));
      }
      if (req.packets.some(p => p.priority > 255 ||
          (p.duration_ms !== undefined && !Number.isInteger(p.duration_ms)))) {
        return JSON.stringify({ ok: false, reason: 'invalidResponse' });
      }
      const failedIndex = req.packets.findIndex(p => !ids.includes(p.actor_id));
      if (failedIndex !== -1) return JSON.stringify({ ok: false, failedIndex, receipts: [], reason: 'unknown actor' });
      if (req.op === 'checkActions') return JSON.stringify({ ok: true, cursor: cursor() });
      assert.equal(req.op, 'act');
      writes.push(req.packets);
      revision++;
      if (status === 'unconfirmed') return '{}';
      const receipts = req.packets.map(({ actor_id }, index) => ({
        index, targets: [{ actor_id, status: index === 0 ? status : 'changed' }],
      }));
      if (status === 'partial') return JSON.stringify({
        ok: false, failedIndex: 1, reason: 'interrupted',
        receipts: [{ index: 0, targets: [{ actor_id: req.packets[0].actor_id, status: 'changed' }] }],
      });
      const accepted = receipts.length - Number(status === 'skipped');
      return JSON.stringify({
        ok: true, cursor: cursor(), receipts, complete: accepted === receipts.length, accepted,
        applied: accepted - Number(status === 'unchanged'),
      });
    },
    sendEffectCommand(json) { writes.push(JSON.parse(json)); },
    stepObserved(dtMs) {
      time += dtMs;
      if (dtMs > 0) revision++;
      writes.push(dtMs);
      const events = emit && dtMs ? [{ at_ms: time }] : [];
      return JSON.stringify({ frame: missingFrame && dtMs ? null : { timeMs: time }, events });
    },
  };
}

test('a recording preserves reversible lighting, rejects malformed post controls before replay', () => {
  const live = engine('live');
  const session = recordVoxletSession(live, 'lit');
  const grade = { brightness: 1.5, feather: [.1, .2, .1, .2], crop: [0, 0, 1, .75], shadows: [[4, 0x99ccff, .4]] };
  const field = { tracks: [[.2, .3, 1, 1, 2, -1, 1]], anchors: [[0, .2]], diffusion: [[1.5, .7]] };
  const rgb = [.7, .9, 3];
  const layer = { kind: 'gather', controls: [.1, .2, 0, 0], count: 5, samples: 12, colors: Array(6).fill(rgb) };
  const flare = { center: [0, .1], color: rgb, glow: [[.05, .2], [.01, 1]], rays: [[0, .4, 2, 1]] };
  const sample = { time: .5, emitters: [layer], flares: [flare] };
  session.sendEffectCommand({ op: 'grade', grade });
  session.sendEffectCommand({ op: 'lightField', field });
  session.sendEffectCommand({ op: 'lightSample', sample });
  session.stepObserved(16);
  session.sendEffectCommand({ op: 'lightSample', sample: { ...sample, time: 0 } });
  session.sendEffectCommand({ op: 'lightField', field: null });
  session.sendEffectCommand({ op: 'grade', grade: null });
  session.stepObserved(0);
  const recording = validateVoxletSession(JSON.parse(JSON.stringify(session.finish())));
  const fresh = engine('new');
  assert.equal([...replayVoxletSession(fresh, 'lit', recording)].length, 2);
  assert.deepEqual(fresh.writes, live.writes);
  for (const command of [
    { op: 'grade' }, { op: 'grade', grade: { sepia: 2 } }, { op: 'grade', grade: { feather: [0, 1] } },
    { op: 'grade', grade: { crop: [0, 0, 1, 1.2] } },
    { op: 'grade', grade: { shadows: [[2, -1, .2]] } }, { op: 'lightField', field: { tracks: [[0, 0]] } },
    { op: 'lightField', field: { diffusion: [[-1, .4]] } }, { op: 'lightSample', sample: null },
    ...[{ samples: 1 }, { kind: 'unknown' }, { controls: [] }, { colors: [rgb] }, { extra: true }]
      .map(bad => ({ op: 'lightSample', sample: { ...sample, emitters: [{ ...layer, ...bad }] } })),
    { op: 'lightSample', sample: { ...sample, flares: [{ ...flare, rays: [[0, 0, 3, 1]] }] } },
    { op: 'lightSample', sample: { ...sample, atmosphere: { power: 1 } } },
  ]) {
    const invalid = structuredClone(recording);
    invalid.entries[0].command = command;
    assert.throws(() => validateVoxletSession(invalid), /Invalid recorded effect/);
  }
});

test('record confirmed turns, host effects and every delta. Replay uses fresh cursors and no decisions', () => {
  const live = engine('live', { missingFrame: true });
  const session = recordVoxletSession(live, 'relay');
  const actors = session.controller.observeActors().actors;
  actors[0].position[0] = 99;
  const round = beginVoxletTurn(session.controller, ['left', 'right']);
  round.seats[1].submit([move('right')]);
  round.seats[0].submit([move('left'), turn('left')]);
  assert.deepEqual(live.writes, []);
  const receipt = round.commit();
  assert.equal(receipt.complete, true);
  receipt.receipts[0].targets[0].status = 'skipped';
  const light = glow();
  session.sendEffectCommand(light);
  light.tracks[0].color = 1;
  assert.equal(session.stepObserved(20).frame, null);
  assert.equal(session.stepObserved(0).frame.timeMs, 20);
  const end = session.controller.observeActors();
  assert.equal(session.controller.act(end.cursor, []).complete, true);
  session.stepObserved(0.5);
  const json = JSON.stringify(session.finish());
  assert.doesNotMatch(json, /cursor|seatToken/);
  assert.throws(() => session.finish(), /closed/);
  assert.throws(() => session.stepObserved(1), /closed/);
  const recording = JSON.parse(json);
  assert.equal(recording.version, 1);
  const fresh = engine('new');
  const frames = replayVoxletSession(fresh, 'relay', recording);
  assert.deepEqual(fresh.writes, []);
  recording.entries[0].packets[0].position[0] = 97;
  const output = [...frames];
  assert.deepEqual(output.map(row => row.frame.timeMs), [20, 20, 20.5]);
  assert.deepEqual(output[0].batches[0].packets, [move('left'), turn('left'), move('right')]);
  assert.deepEqual(output[1].batches, []);
  assert.deepEqual(output[2].batches[0].packets, []);
  assert.deepEqual([...frames], []);
  assert.deepEqual(fresh.writes, live.writes);
});

test('preflight, cancellation and rejected stale submissions never enter the recording', () => {
  const live = engine('live');
  const session = recordVoxletSession(live, 'relay');
  const round = beginVoxletTurn(session.controller, ['left']);
  round.seats[0].submit([move('left')]);
  round.cancel();
  const { cursor } = session.controller.observeActors();
  const act = packets => session.controller.act(cursor, packets);
  assert.equal(act([move('other')]).ok, false);
  assert.equal(act([{ ...move('left'), seatToken: 'private' }]).ok, false);
  assert.equal(act([move('*')]).ok, false);
  assert.equal(act([{ ...turn('left'), priority: 256 }]).ok, false);
  assert.equal(act([{ ...move('left'), duration_ms: 0.5 }]).ok, false);
  const packet = move('left');
  assert.equal(act([packet]).complete, true);
  packet.position[0] = 777;
  assert.equal(act([turn('left')]).reason, 'staleState');
  const recording = session.finish();
  assert.equal(recording.count, 1);
  assert.deepEqual(recording.entries[0].packets, [move('left')]);
  assert.deepEqual(live.writes, [[move('left')]]);
});

test('partial, skipped and ambiguous decisions cannot be published or retried', () => {
  for (const status of ['partial', 'skipped', 'unconfirmed']) {
    const live = engine('live', { status });
    const session = recordVoxletSession(live, 'relay');
    const { cursor } = session.controller.observeActors();
    const act = () => session.controller.act(cursor, [move('left'), turn('right')]);
    assert.notEqual(act().complete, true);
    assert.throws(act, /interrupted/);
    assert.throws(() => session.finish(), /interrupted/);
    assert.equal(live.writes.length, 1);
  }
  for (const op of ['stepObserved', 'sendEffectCommand']) {
    const live = engine('live');
    live[op] = () => { throw Error('device lost'); };
    const session = recordVoxletSession(live, 'relay');
    assert.throws(() => session[op](op === 'stepObserved' ? 20 : glow()), /device lost/);
    assert.throws(() => session.finish(), /interrupted/);
  }
});

test('an external advance cannot be mistaken for a fresh session cursor', () => {
  const live = engine('live');
  const session = recordVoxletSession(live, 'relay');
  session.stepObserved(20);
  session.sendEffectCommand(glow());
  session.stepObserved(20);
  const recording = session.finish();
  const fresh = engine('new');
  const frames = replayVoxletSession(fresh, 'relay', recording);
  assert.equal(frames.next().value.dtMs, 20);
  fresh.stepObserved(5);
  assert.throws(() => frames.next(), /outside/);
  assert.deepEqual(fresh.writes, [20, 5]);
  const other = engine('other');
  const interrupted = recordVoxletSession(other, 'relay');
  other.stepObserved(5);
  assert.throws(() => interrupted.finish(), /outside/);
});

test('external effects invalidate recording, a pending write and a cached seek without changing the actor cursor', () => {
  // The actor clock cannot detect changes to renderer-owned tracks.
  const tracked = () => {
    const instance = engine('stable');
    let revision = 0;
    instance.sessionRevision = () => revision;
    const send = instance.sendEffectCommand;
    instance.sendEffectCommand = json => {
      send(json);
      revision++;
    };
    return instance;
  };
  const disturb = instance => instance.sendEffectCommand(JSON.stringify({ op: 'clear' }));
  const live = tracked();
  const session = recordVoxletSession(live, 'relay');
  session.stepObserved(20);
  session.sendEffectCommand(glow());
  session.stepObserved(20);
  const original = session.finish();

  const external = tracked();
  const pending = recordVoxletSession(external, 'relay');
  disturb(external);
  assert.throws(() => pending.finish(), /outside/);

  const replay = tracked();
  const steps = replayVoxletSession(replay, 'relay', original);
  assert.equal(steps.next().value.dtMs, 20);
  disturb(replay);
  assert.throws(() => steps.next(), /outside/);
  assert.deepEqual(replay.writes, [20, { op: 'clear' }]);

  const stage = tracked();
  const player = createVoxletSessionPlayer(() => stage, 'relay', original);
  assert.equal(player.seek(40).frame.timeMs, 40);
  disturb(stage);
  assert.throws(() => player.seek(40), /outside/);
});

test('initial cast comparison ignores object key order but preserves fields, actor order and coordinates', () => {
  const session = recordVoxletSession(engine('live'), 'relay');
  session.stepObserved(20);
  const data = session.finish();
  const reverseKeys = obj => Object.fromEntries(Object.entries(obj).reverse());
  data.initial = reverseKeys(data.initial);
  data.initial.actors = data.initial.actors.map(reverseKeys);
  const frames = replayVoxletSession(engine('fresh'), 'relay', data);
  assert.equal(frames.next().value.dtMs, 20);
  for (const mutate of [
    actors => actors.reverse(),
    actors => actors[0].position[1] = 1,
    actors => actors[0].extra = true,
  ]) {
    const changed = structuredClone(data);
    mutate(changed.initial.actors);
    const fresh = engine('new');
    assert.throws(() => replayVoxletSession(fresh, 'relay', changed), /cast/);
    assert.deepEqual(fresh.writes, []);
  }
});

test('check source, order, packet authority and every batch before dispatch', () => {
  const session = recordVoxletSession(engine('live'), 'relay');
  session.stepObserved(0);
  session.controller.act(session.controller.observeActors().cursor, [move('left')]);
  session.sendEffectCommand(glow());
  const data = session.finish();
  assert.throws(() => recordVoxletSession(engine('busy', { time: 1 }), 'relay'), /zero/);
  assert.throws(() => replayVoxletSession(engine('new'), 'other', data), /source/);
  assert.throws(() => replayVoxletSession(engine('new', { ids: ['other'] }), 'relay', data), /cast/);
  for (const mutate of [
    r => r.entries.reverse(),
    r => r.entries.pop(),
    r => r.entries[1].seq--,
    r => r.entries[1].packets[0].actor_id = 'other',
    r => r.entries[1].packets[0].cmd = 'despawnActor',
    r => r.entries[1].packets[0].duration_ms = 0.1,
    r => r.entries[1].packets[0].position[1] = NaN,
    r => r.entries[1].packets[0].cursor = 'copied',
    r => r.entries[1].packets[0] = { ...turn('left'), priority: 256 },
    r => r.entries[1].packets[0] = { ...turn('left'), clips: ['turn', null] },
    r => r.entries[1].statuses[0] = 'skipped',
    r => r.entries[0].dtMs = -1,
    r => r.entries[2].command.op = 'sendPacket',
    r => r.entries[2].command.tracks[0].at.actor = 'unknown',
    r => r.entries[2].command.tracks[0].at = { world: [1, 2, 3], actor: 'left' },
    r => r.entries[2].command.tracks[0].effect.radius = Infinity,
    r => r.entries[2].command.tracks[0].effect.kind = 'playActorClip',
    r => r.entries[2].command.tracks[0].seatToken = 'copied',
    r => r.entries[2].command.tracks[0].color = 0x1000000,
    r => r.initial.actors[0].movement = { position: [1, 2, 3], yaw: 0, scale: 1, remainingMs: -1 },
    r => r.initial.actors[0].sequence = { index: 2, length: 2, priority: 0 },
  ]) {
    const changed = structuredClone(data);
    mutate(changed);
    const fresh = engine('new');
    assert.throws(() => voxletSessionTimeline(changed));
    assert.throws(() => replayVoxletSession(fresh, 'relay', changed));
    assert.deepEqual(fresh.writes, []);
  }
  const changed = engine('new', { status: 'unchanged' });
  const frames = replayVoxletSession(changed, 'relay', data);
  assert.equal(frames.next().done, false);
  assert.throws(() => frames.next(), /receipt diverged/);
  assert.equal(frames.next().done, true);
  assert.deepEqual(changed.writes, [0, [move('left')]]);
});

test('only trusted edits can replace layers, drawings and joint springs. Store actual origins without seats', () => {
  const live = engine('live');
  const session = recordVoxletSession(live, 'relay');
  const { cursor } = session.controller.observeActors();
  const seat = beginVoxletTurn(session.controller, ['left']).seats[0];
  for (const edit of [pose(), spring(), drawing()]) {
    const packet = { actor_id: 'left', ...edit };
    assert.throws(() => seat.submit([packet]), /Out-of-scope/);
    assert.equal(session.controller.act(cursor, [packet]).ok, false);
  }
  for (const actor of ['*', 'other', '']) assert.equal(session.edit(actor, drawing()).ok, false);
  for (const edit of [
    { ...drawing(), actor_id: 'right' }, { ...drawing(), part: '*' }, { ...drawing(), part: 'missing' },
    { ...drawing(), cmd: 'setLayerOverride' }, drawing(0.25), drawing(4), { cmd: 'despawnActor' },
    { ...pose(), layers: [{ ...pose().layers[0], start_ms: null }] },
    { ...pose(), layers: [{ ...pose().layers[0], actorId: 'right' }] },
    { ...spring(), joints: [{ ...spring().joints[0], axis: [0, 0, 0] }] },
    { ...spring(), joints: [{ ...spring().joints[0], initial_deg: Infinity }] },
  ]) assert.equal(session.edit('left', edit).ok, false);
  assert.deepEqual(live.writes, []);

  session.stepObserved(100);
  const input = pose();
  input.layers.push({ ...input.layers[0], root_bone_id: 'arm', start_ms: 20 });
  const reply = session.edit('left', input);
  assert.equal(reply.ok, true);
  reply.edit.layers[0].weight = 0;
  input.layers[0].clip_id = 'tampered';
  session.edit('right', drawing());
  session.edit('left', spring());
  session.stepObserved(20);
  session.edit('right', drawing(null));
  session.edit('left', { cmd: 'setActorJointSprings', joints: [] });
  session.stepObserved(0);
  const json = JSON.stringify(session.finish());
  assert.doesNotMatch(json, /cursor|seatToken/);
  const data = validateVoxletSession(JSON.parse(json));
  assert.equal(data.version, 2);
  assert.equal(data.entries[1].edit.layers[0].clip_id, 'turn');
  assert.deepEqual(data.entries[1].applied.layers.map(l => l.start_ms), [20, 100]);
  assert.deepEqual(data.entries[3].applied.joints[0], { ...spring().joints[0], velocity_deg_s: 0, start_ms: 100 });
  const copy = engine('copy');
  assert.deepEqual([...replayVoxletSession(copy, 'relay', data)].map(r => r.dtMs), [100, 20, 0]);
  assert.deepEqual(copy.writes, live.writes);
});

test('ambiguous host confirmations stop recording. Reject wrong actor, time, part, command and value', () => {
  for (const confirm of [
    () => ({}), r => ({ ...r, actorId: 'right' }), r => ({ ...r, timeMs: 90 }),
    r => ({ ...r, cursor: 'stale' }), r => ({ ...r, edit: { ...r.edit, part: 'other' } }),
    r => ({ ...r, edit: drawing(0) }), r => ({ ...r, edit: spring() }),
    r => ({ ...r, edit: { ...r.edit, token: 'private' } }),
  ]) {
    const live = engine('live', { confirm });
    const session = recordVoxletSession(live, 'relay');
    assert.equal(session.edit('left', drawing()).ok, false);
    assert.throws(() => session.edit('left', drawing()), /interrupted/);
    assert.throws(() => session.finish(), /interrupted/);
    assert.equal(live.writes.length, 1);
  }
  const session = recordVoxletSession(engine('live'), 'relay');
  session.stepObserved(50);
  session.edit('left', drawing());
  const data = session.finish();
  for (const change of [
    r => r.version = 1,
    r => r.entries[1].edit.frame = 0,
    r => r.entries[1].actorId = '*',
    r => r.entries[1].applied.actor_id = 'right',
    r => r.entries[1].edit.part = r.entries[1].applied.part = 'missing',
  ]) {
    const fresh = engine('copy');
    const bad = structuredClone(data);
    change(bad);
    assert.throws(() => replayVoxletSession(fresh, 'relay', bad), /entry 1 at 50 ms/);
    assert.deepEqual(fresh.writes, []);
  }
  data.entries[1].timeMs++;
  assert.throws(() => [...replayVoxletSession(engine('copy'), 'relay', data)], /entry 1 at 50 ms.*diverged/);
});

test('a host can interrupt a long edit between entries without corrupting the original', async t => {
  const session = recordVoxletSession(engine('live'), 'relay');
  session.edit('left', drawing());
  session.stepObserved(20);
  session.stepObserved(80);
  const original = session.finish();
  const task = new AbortController();
  const working = engine('copy');
  let tick = 0;
  t.mock.method(performance, 'now', () => tick += 10);
  const result = editVoxletSession(working, 'relay', original, 0, {
    op: 'host', actorId: 'left', edit: drawing(0),
  }, task.signal);
  queueMicrotask(() => task.abort());
  await assert.rejects(result, { name: 'AbortError' });
  assert.equal(working.writes.length, 1);
  assert.equal(original.entries[0].edit.frame, 1);
  assert.equal([...replayVoxletSession(engine('retry'), 'relay', original)].length, 2);
});

test('edit a copy without re-deciding or mutating the original, recomputing subsequent origins', async () => {
  const session = recordVoxletSession(engine('live'), 'relay');
  session.stepObserved(20);
  session.edit('left', pose());
  session.stepObserved(80);
  session.edit('left', pose());
  session.controller.act(session.controller.observeActors().cursor, [move('left')]);
  session.sendEffectCommand(glow());
  session.stepObserved(0);
  const original = session.finish();
  const before = JSON.stringify(original);
  const edit = (seq, replacement) => editVoxletSession(engine('working'), 'relay', original, seq, replacement);
  const replacement = { op: 'host', actorId: 'left', edit: pose('wave') };
  const copy = await edit(1, replacement);
  replacement.edit.layers[0].weight = 0;
  assert.equal(copy.entries[1].edit.layers[0].weight, 0.6);
  assert.equal(copy.entries[3].applied.layers[0].start_ms, 100);
  assert.equal(original.entries[3].applied.layers[0].start_ms, 20);
  assert.equal([...replayVoxletSession(engine('open'), 'relay', copy)].length, 3);
  const command = { ...glow(), startMs: 101 };
  assert.deepEqual((await edit(5, { op: 'effect', command })).entries[5].command, command);
  const target = glow();
  target.tracks[0].at.actor = 'right';
  const world = glow();
  world.tracks[0].at = { world: [0, 0, 1] };
  const beam = glow();
  beam.tracks[0].effect = { kind: 'beam', to: { actor: 'right' }, width: 2 };
  const field = glow();
  field.tracks[0].effect = { kind: 'field', count: 12, size: 2, to: { actor: 'right' } };
  const fieldToWorld = structuredClone(field);
  fieldToWorld.tracks[0].effect.to = { world: [0, 0, 1] };
  const preset = glow();
  preset.tracks[0].effect = { kind: 'preset', motion: 'wind', to: 0.5 };
  assert.deepEqual((await edit(5, { op: 'effect', command: preset })).entries[5].command, preset);
  for (const other of [{ op: 'clear' }, { op: 'clock', timeMs: null }, { op: 'cancel', id: 'light' },
    { ...command, id: 'other' }, target, world, beam, field, fieldToWorld]) {
    await assert.rejects(edit(5, { op: 'effect', command: other }), /scope/);
  }
  const packet = { ...move('left'), duration_ms: 240 };
  assert.deepEqual((await edit(4, { op: 'act', packets: [packet] })).entries[4].packets, [packet]);
  await assert.rejects(edit(1, { ...replacement, actorId: 'right' }), /scope/);
  await assert.rejects(edit(4, { op: 'act', packets: [move('right')] }), /scope/);
  await assert.rejects(edit(4, { op: 'act', packets: [{ ...packet, cmd: 'despawnActor' }] }), /scope/);
  await assert.rejects(edit(2, replacement), /scope/);
  await assert.rejects(editVoxletSession(engine('lost', { status: 'partial' }), 'relay', original, 1, replacement),
    /entry 4 at 100 ms/);
  assert.equal(JSON.stringify(original), before);
  assert.equal([...replayVoxletSession(engine('undo'), 'relay', original)].length, 3);
});

test('scrub through same-time edits, discarded partial steps and exact boundaries without duplicated events', () => {
  const session = recordVoxletSession(engine('live'), 'relay');
  session.stepObserved(20);
  session.edit('left', drawing());
  session.stepObserved(0);
  session.edit('right', drawing(0));
  session.sendEffectCommand(glow());
  session.stepObserved(80);
  session.stepObserved(20);
  const data = session.finish();
  const copies = [];
  const reset = () => {
    const next = engine('copy-' + copies.length, { emit: true });
    copies.push(next);
    return next;
  };
  assert.throws(() => createVoxletSessionPlayer(reset, 'other', data), /source/);
  assert.equal(copies.length, 0);
  const player = createVoxletSessionPlayer(reset, 'relay', data);
  assert.deepEqual(voxletSessionTimeline(data), { times: [0, 20, 20, 20, 20, 20, 100, 120], durationMs: 120 });
  data.entries[0].dtMs = 999;
  assert.equal(player.durationMs, 120);
  for (const n of [-1, 121, Infinity, NaN]) assert.throws(() => player.seek(n), /duration/);
  assert.deepEqual(player.seek(20).events, [{ at_ms: 20 }]);
  assert.deepEqual(copies.at(-1).writes, [20, { actorId: 'left', edit: drawing() }, 0,
    { actorId: 'right', edit: drawing(0) }, glow(), 0]);
  assert.deepEqual(player.seek(20).events, []);
  assert.equal(copies.at(-1).writes.length, 6);
  assert.deepEqual(player.seek(33), { timeMs: 33, frame: { timeMs: 33 }, events: [] });
  assert.equal(copies.at(-1).writes.at(-1), 13);
  assert.equal(player.seek(50).frame.timeMs, 50);
  assert.equal(copies.at(-1).writes.at(-1), 30);
  assert.deepEqual(player.seek(100).events, [{ at_ms: 100 }]);
  assert.equal(copies.at(-1).writes.at(-1), 80);
  const clean = copies.at(-1);
  assert.deepEqual(player.seek(120).events, [{ at_ms: 120 }]);
  assert.equal(copies.at(-1), clean);
  assert.deepEqual(player.seek(20).events, [{ at_ms: 20 }]);
  assert.deepEqual(player.seek(120).events, [{ at_ms: 100 }, { at_ms: 120 }]);
  assert.equal(player.seek(0).frame.timeMs, 0);
});

test('read-only samples retry from the recorded boundary and never advance the simulation or repeat events', () => {
  const session = recordVoxletSession(engine('live'), 'relay');
  session.stepObserved(20);
  session.edit('left', drawing());
  session.stepObserved(20);
  session.stepObserved(20);
  const data = session.finish();
  const copy = engine('copy', { emit: true });
  const previews = [];
  copy.previewObserved = delta => {
    previews.push(delta);
    const time = JSON.parse(copy.inspectJson('{"op":"observeActors"}')).timeMs;
    const frame = previews.length === 2 ? null : { timeMs: time + delta };
    return JSON.stringify({ frame });
  };
  let loads = 0;
  const player = createVoxletSessionPlayer(() => { loads++; return copy; }, 'relay', data);
  assert.deepEqual(player.seek(20), { frame: { timeMs: 20 }, timeMs: 20, events: [{ at_ms: 20 }] });
  assert.equal(player.seek(33).frame, null);
  const sample = player.seek(33);
  assert.deepEqual(sample, { frame: { timeMs: 33 }, timeMs: 33, events: [] });
  sample.frame.timeMs = 99;
  assert.equal(player.seek(33).frame.timeMs, 33);
  assert.deepEqual(player.seek(55), { frame: { timeMs: 55 }, timeMs: 55, events: [{ at_ms: 40 }] });
  assert.deepEqual(player.seek(60).events, [{ at_ms: 60 }]);
  assert.deepEqual(previews, [0, 13, 13, 15]);
  assert.deepEqual(copy.writes, [20, { actorId: 'left', edit: drawing() }, 20, 20]);
  assert.equal(loads, 1);
});

test('seek consumes intermediate events and zero steps without requesting intermediate pictures', async () => {
  const recorded = recordVoxletSession(engine('live'), 'relay');
  recorded.stepObserved(10);
  recorded.edit('left', drawing());
  recorded.stepObserved(0);
  recorded.stepObserved(20);
  recorded.stepObserved(30);
  const data = recorded.finish();

  function instrument() {
    const instance = engine('replay', { emit: true });
    const calls = [];
    const step = instance.stepObserved;
    instance.advanceSession = dt => {
      calls.push(['advance', dt]);
      return JSON.stringify(JSON.parse(step(dt)).events);
    };
    instance.stepObserved = dt => {
      calls.push(['present', dt]);
      return step(dt);
    };
    return { instance, calls };
  }

  const { instance, calls } = instrument();
  const player = createVoxletSessionPlayer(() => instance, 'relay', data);
  assert.deepEqual(player.seek(60), {
    timeMs: 60, frame: { timeMs: 60 }, events: [{ at_ms: 10 }, { at_ms: 30 }, { at_ms: 60 }],
  });
  assert.deepEqual(calls, [['advance', 10], ['advance', 0], ['advance', 20], ['present', 30]]);
  assert.deepEqual(player.seek(60).events, []);
  assert.equal(calls.length, 4);

  // A generator promises a picture for every step. A recut only needs confirmations.
  const replay = instrument();
  const frames = [...replayVoxletSession(replay.instance, 'relay', data)];
  assert.deepEqual(frames.map(f => f.frame.timeMs), [10, 10, 30, 60]);
  assert.ok(replay.calls.every(([mode]) => mode === 'present'));
  const copy = instrument();
  await editVoxletSession(copy.instance, 'relay', data, 1, { op: 'host', actorId: 'left', edit: drawing(0) });
  assert.deepEqual(copy.calls, [['advance', 10], ['advance', 0], ['advance', 20], ['advance', 30]]);
});

test('a malformed intermediate reply discards the partial replay and preserves the previous event boundary', () => {
  const record = recordVoxletSession(engine('live'), 'relay');
  for (let i = 0; i < 3; i++) record.stepObserved(20);
  const stages = [];
  const player = createVoxletSessionPlayer(() => {
    const stage = engine('copy-' + stages.length, { emit: true });
    if (!stages.length) stage.advanceSession = dt => { stage.stepObserved(dt); return '{}'; };
    stages.push(stage);
    return stage;
  }, 'relay', record.finish());
  assert.deepEqual(player.seek(20).events, [{ at_ms: 20 }]);
  assert.throws(() => player.seek(60), /entry 1 at 20 ms.*Unconfirmed/);
  assert.deepEqual(stages[0].writes, [20, 20]);
  assert.deepEqual(player.seek(60).events, [{ at_ms: 40 }, { at_ms: 60 }]);
  assert.equal(stages.length, 2);
});

test('unsupported previews use a disposable scene and a failed preview preserves the last event boundary', () => {
  const session = recordVoxletSession(engine('live'), 'relay');
  for (let i = 0; i < 3; i++) session.stepObserved(20);
  const copies = [];
  const player = createVoxletSessionPlayer(() => {
    const copy = engine('copy-' + copies.length, { emit: true });
    copy.previewObserved = () => copies.length === 1 ? '{}' : 'null';
    copies.push(copy);
    return copy;
  }, 'relay', session.finish());
  assert.deepEqual(player.seek(20).events, [{ at_ms: 20 }]);
  assert.throws(() => player.seek(53), /entry 2 at 53 ms.*preview/);
  assert.deepEqual(player.seek(53), { frame: { timeMs: 53 }, timeMs: 53, events: [{ at_ms: 40 }] });
  assert.deepEqual(player.seek(60).events, [{ at_ms: 60 }]);
  assert.deepEqual(copies.map(e => e.writes), [[20, 20], [20, 20, 13], [20, 20, 20]]);
});

test('retry a lost output with zero elapsed time, then resume from a clean scene', () => {
  const session = recordVoxletSession(engine('live'), 'relay');
  session.stepObserved(20);
  session.stepObserved(20);
  const first = engine('lost', { missingFrame: true, emit: true });
  const fresh = engine('fresh', { emit: true });
  const player = createVoxletSessionPlayer(() => first.writes.length ? fresh : first, 'relay', session.finish());
  assert.equal(player.seek(20).frame, null);
  assert.deepEqual(player.seek(20), { frame: { timeMs: 20 }, timeMs: 20, events: [] });
  assert.deepEqual(first.writes, [20, 0]);
  assert.deepEqual(player.seek(40).events, [{ at_ms: 40 }]);
  assert.deepEqual(fresh.writes, [20, 20]);
});

test('sample exactly 360 output frames over 12 seconds without cumulative drift or an inclusive end', () => {
  const session = recordVoxletSession(engine('live'), 'relay');
  for (let i = 0; i < 360; i++) session.stepObserved(1000 / 30);
  const data = session.finish();
  assert.equal(voxletSessionDuration(data), 12_000);
  const frames = voxletSessionFrames(data, 30);
  assert.equal(frames.length, 360);
  assert.deepEqual(frames.slice(0, 3), [{ time: 0, duration: 33 }, { time: 33, duration: 33 }, { time: 66, duration: 34 }]);
  assert.deepEqual(frames.at(-1), { time: 11966, duration: 34 });
  assert.equal(frames.reduce((sum, f) => sum + f.duration, 0), 12_000);
  for (const rate of [0, NaN, -1, 30.5, 61]) assert.throws(() => voxletSessionFrames(data, rate), /fps/);
  const fractional = recordVoxletSession(engine('live'), 'relay');
  fractional.stepObserved(1.5);
  assert.throws(() => voxletSessionFrames(fractional.finish(), 30), /whole/);
});

test('convert supported cues in order and locate every unsupported instruction in a separate report', () => {
  const session = recordVoxletSession(engine('live'), 'relay');
  const act = packets => session.controller.act(session.controller.observeActors().cursor, packets);
  session.stepObserved(20);
  act([{ cmd: 'playActorClip', actor_id: 'right', clip_id: 'turn' }, turn('left'),
    { cmd: 'setAgentState', actor_id: 'left', state: 'idle' }]);
  session.edit('right', spring());
  session.stepObserved(80);
  session.sendEffectCommand(glow());
  act([{ cmd: 'playActorClip', actor_id: 'left', clip_id: 'late' }]);
  const data = session.finish();
  const board = voxletSessionStoryboard(data);
  assert.equal(board.durationMs, 100);
  assert.deepEqual(board.events, [
    { time_ms: 20, event: { kind: 'play_clip', actor_id: 'right', clip_id: 'turn' } },
    { time_ms: 20, event: { kind: 'agent_state', actor_id: 'left', state: 'idle' } },
  ]);
  assert.deepEqual(board.issues.map(i => [i.seq, i.timeMs]), [[1, 20], [2, 20], [4, 100], [5, 100]]);
  assert.match(board.issues[0].reason, /queued/);
  assert.match(board.issues[1].reason, /Spring/);
  assert.match(board.issues[2].reason, /effect/);
  assert.match(board.issues[3].reason, /exclusive/);
  assert.equal(data.count, 6);
});

test('a source ID binds the exact bytes and ordered setup while ignoring JSON object key ordering', async () => {
  const source = (...items) => new Uint8Array(items);
  const setup = { version: 'relay-v1', actors: [{ id: 'left', x: -1 }, { id: 'right', x: 1 }] };
  const id = await voxletSessionSourceId(source(1, 2), setup);
  assert.equal(await voxletSessionSourceId(source(1, 2), {
    actors: [{ x: -1, id: 'left' }, { x: 1, id: 'right' }], version: 'relay-v1',
  }), id);
  assert.notEqual(await voxletSessionSourceId(source(2, 1), setup), id);
  assert.notEqual(await voxletSessionSourceId(source(1, 2), { ...setup, version: 'relay-v2' }), id);
  assert.notEqual(await voxletSessionSourceId(source(1, 2), { ...setup, actors: setup.actors.reverse() }), id);
  await assert.rejects(voxletSessionSourceId(source(), setup), /Missing/);
});
