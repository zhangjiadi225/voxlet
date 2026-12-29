import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { test } from 'node:test';
import { handle } from '../src/connection/agents.ts';
import { courier, roomHeight } from '../src/creation/courier.ts';
import { blendView, resolution, shot } from '../src/creation/framing.ts';
import { journey, sampleJourney } from '../src/creation/movement.ts';
import { exportProject, reposition } from '../src/creation/project.ts';
import { performancePackets, requestFor, transform, travelClip } from '../src/creation/scene.ts';
import { choose } from '../src/life/choose.ts';
import { fresh } from '../src/life/memory.ts';
import { residentOptions } from '../src/life/resident.ts';
import { plan } from '../src/world/change.ts';
import { Desktop } from '../src/world/runtime.ts';
import { bookSchema, commandSchema, newBook } from '../src/world/schema.ts';
import { arrival, route } from '../src/world/space.ts';

const guide = readFileSync(new URL('../skills/voxlet-desktop/SKILL.md', import.meta.url), 'utf8');
const paper = JSON.parse(guide.split('```json')[1].split('```')[0]);
const homeShot = {
  id: 'all',
  name: '全景',
  target: [0, 1, 17],
  yaw_rad: 0,
  pitch_rad: 0.2,
  ortho_height_voxels: 64,
};
const detail = { ...homeShot, id: 'nook', name: '灯下', target: [-14, 2, 10], ortho_height_voxels: 32 };
const lamp = {
  id: 'lamp',
  asset: 'glow',
  name: '信灯',
  position: [-24, 4, 0],
  use: {
    label: '提灯读信',
    position: [-24, 0, 0],
    approach: [-12, 0, 0],
    yaw_deg: -20,
    activity: 'read',
    sequence: ['reach', 'read'],
    objectSequence: ['drift', '__rest'],
    camera: 'nook',
    holdMs: 500,
  },
};
const behavior = {
  excursions: false,
  rules: [{ action: 'think', period: 'morning', minEnergy: 60, bias: 35, cooldownMs: 60000 }],
};
const locomotion = {
  walk: { stride: 12, cycleMs: 840, startMs: 480, syncFootsteps: true },
  runAt: 38,
  flight: { enabled: true },
  transitionMs: 230,
};
const place = {
  id: 'home',
  name: '驿站',
  cameras: [homeShot, detail],
  objects: [lamp],
  framing: { smallHeight: 42, quality: 'auto' },
};
const draft = { op: 'compose', assets: paper.assets, place, behavior, locomotion };
const build = (cmd = draft) => plan(newBook(), commandSchema.parse(cmd)).next;
const book = build();
const art = book.world.creation;
const origin = [0, 0, 0];

test('direction follows the external edit grant, preview, accepted revision, export, restart and undo', async () => {
  let raw = null;
  const store = {
    load: async () => raw,
    save: async (_, value) => {
      raw = value;
    },
  };
  const client = { name: 'test', edit: true, play: true, memory: false };
  const desktop = await Desktop.open(store);
  const request = (call, grant = client) => handle(desktop, grant, call, { life: true }, () => true);
  const op = { method: 'act', baseRevision: 0, operationId: 'direct', command: draft };
  const caps = await request({ method: 'capabilities' });
  assert.ok(caps.creation.direction.includes('use.sequence'));
  assert.ok(JSON.stringify(caps.commandSpec).includes('syncFootsteps'));
  await assert.rejects(request(op, { ...client, edit: false }), /FORBIDDEN/);
  assert.equal((await request(op)).status, 'pending');
  assert.equal((await request({ method: 'observe' })).behavior, undefined);
  await assert.rejects(desktop.accept(), /PREVIEW_REQUIRED/);
  desktop.rendered(desktop.snapshot().draft, () => 'frame');
  await desktop.accept();
  assert.equal((await request(op)).status, 'applied');
  const source = await request({ method: 'source', asset: '@starbridge', revision: 1 });
  assert.deepEqual(source.locomotion, locomotion);
  const live = await request({ method: 'observe' });
  assert.deepEqual(live.behavior, behavior);
  assert.deepEqual(live.place.framing, place.framing);
  const saved = (await Desktop.open(store)).snapshot().book;
  assert.deepEqual(build(exportProject(saved)).world, saved.world);
  const reset = plan(saved, {
    op: 'compose',
    locomotion: null,
    behavior: null,
    place: { id: 'home', framing: null },
  }).next;
  assert.equal(reset.world.creation.locomotion, undefined);
  assert.equal(reset.world.creation.behavior, undefined);
  assert.equal(reset.world.creation.places[0].framing, undefined);
  assert.deepEqual(plan(reset, { op: 'undo' }).next.world, saved.world);
  assert.deepEqual(plan(saved, { op: 'compose', style: 'new' }).next.world.creation.behavior, behavior);
});

test('bad movement, cameras, actor references and conflicting sequences fail closed, even on reload', () => {
  for (const patch of [
    { locomotion: { walk: { stride: 0 } } },
    { locomotion: { flight: { clip: 'missing' } } },
    { locomotion: { walk: { leftClip: 'missing' } } },
    { behavior: { rules: [{ action: 'think', maxEnergy: 10, minEnergy: 20 }] } },
    { behavior: { rules: [{ action: 'execute' }] } },
    { place: { ...place, cameras: [homeShot] } },
    ...[
      { camera: 'missing' },
      { sequence: [] },
      { sequence: ['read', 'bad'] },
      { objectSequence: ['reach'] },
      { residentAction: 'read' },
      { objectAction: 'drift' },
    ].map((row) => ({ place: { ...place, objects: [{ ...lamp, use: { ...lamp.use, ...row } }] } })),
  ])
    assert.throws(() => build({ ...draft, ...patch }));
  const stale = structuredClone(book);
  stale.world.creation.places[0].objects[0].use.sequence.push('gone');
  assert.equal(bookSchema.safeParse(stale).success, false);
  const moved = reposition(lamp, [0, 0, 0], 90, 2);
  assert.ok(Math.abs(moved.use.approach[0] - 8) < 1e-6);
  assert.equal(moved.use.approach[1], 24);
  assert.deepEqual(lamp.use.approach, [-12, 0, 0]);
});

test('a manual click and an autonomous round trip use identical waypoints, with both sequences gated on arrival', () => {
  const { walk, next } = plan(book, { op: 'use', id: 'lamp' });
  const steps = residentOptions(book, false, fresh(0)).get('read').steps;
  assert.deepEqual(steps[0].walk, walk);
  assert.deepEqual(steps.at(-1).walk, route(next.world, book.world));
  assert.deepEqual(
    walk.journey.legs.map((l) => l.to),
    [lamp.use.approach, lamp.use.position]
  );
  assert.ok(steps[1].ms >= 7830);
  const moving = performancePackets(next.world, book.library, undefined, { walk }, false);
  assert.equal(moving.filter((p) => p.cmd === 'setActorTransform').length, 1);
  assert.equal(
    moving.some((p) => p.cmd === 'playActorSequence'),
    false
  );
  assert.equal(moving.at(-1).clip_id, 'walk_left');
  assert.equal(moving.find((p) => p.cmd === 'setTransitionConfig').duration_ms, 230);
  const settled = performancePackets(next.world, book.library, undefined, undefined, false);
  assert.deepEqual(settled.slice(-2), [
    { cmd: 'playActorSequence', actor_id: 'lamp', clips: lamp.use.objectSequence },
    { cmd: 'playActorSequence', actor_id: 'resident', clips: lamp.use.sequence },
  ]);
  assert.equal(requestFor(art, book.library, place).cast.actors.lamp.use, undefined);
  assert.deepEqual(book.world.using, null);
  const manual = build({
    ...draft,
    place: { ...place, objects: [{ ...lamp, use: { ...lamp.use, activity: false } }] },
  });
  assert.equal(residentOptions(manual, false, fresh(0)).get('read').steps[0].walk, undefined);
  assert.ok(plan(manual, { op: 'use', id: 'lamp' }).walk.journey);
});

test('rules respect local time, energy, cooldowns, preferences and independent travel permission', () => {
  const now = new Date(2026, 1, 20, 9).getTime();
  const m = fresh(now);
  const pick = (time = now, notes = []) =>
    choose(m, time, notes, ['think', 'read'], undefined, undefined, () => 0, behavior)?.action;
  assert.equal(pick(), 'think');
  assert.equal(pick(now + 6 * 3600000), 'read');
  assert.equal(pick(now, [{ type: 'preference', text: '不要思考' }]), 'read');
  m.energy = 45;
  assert.equal(pick(), 'read');
  m.energy = 80;
  m.recent = [{ action: 'think', at: now - 1000, source: 'self' }];
  assert.equal(pick(), 'read');
  assert.equal(
    choose(m, now, [], ['think'], 'think', undefined, () => 0, behavior),
    undefined
  );
  assert.equal(
    choose(m, now, [], ['read'], 'read', undefined, () => 0, { rules: [{ action: 'read', enabled: false }] }),
    undefined
  );
  const gate = { id: 'door', asset: 'glow', name: '门', destination: 'bay', position: [28, 0, 0] };
  const connected = build({
    ...draft,
    place: { ...place, objects: [gate] },
    related: [{ id: 'bay', name: '湾', objects: [{ ...gate, destination: 'home' }] }],
  });
  assert.equal(residentOptions(connected, false, m).has('walk'), false);
  const manual = plan(connected, { op: 'use', id: 'door' });
  assert.ok(manual.walk.journey);
  assert.deepEqual(arrival(manual.next.world, 'home').journey.legs[0].from, gate.position);
  assert.ok(residentOptions(plan(connected, { op: 'compose', behavior: null }).next, false, m).get('walk'));
});

test('gait lead-in, variable cycle count, speed, left clips, landing and turning use one clock', () => {
  const to = [-36, 0, 0];
  const trip = journey(art, [origin, origin, to], 0, 30);
  assert.equal(journey(art, [origin, origin]), undefined);
  assert.equal(trip.legs.length, 1);
  assert.deepEqual(sampleJourney(trip, 480).position, origin);
  assert.equal(sampleJourney(trip, 1000).clip, 'walk_left');
  let x = 0;
  for (let t = 0; t <= trip.duration; t += 10) {
    const step = sampleJourney(trip, t);
    assert.ok(step.time >= 0 && step.time <= 2900);
    assert.ok(step.position[0] <= x && x - step.position[0] < 0.16);
    x = step.position[0];
  }
  const end = sampleJourney(trip, trip.duration);
  assert.deepEqual(end.position, to);
  assert.ok(Math.abs(end.yaw - Math.PI / 6) < 1e-6);
  const fast = journey({ ...art, locomotion: { ...locomotion, speed: 2 } }, [origin, to]);
  assert.equal(fast.duration, trip.duration / 2);
  assert.deepEqual(sampleJourney(fast, 620).position, sampleJourney(trip, 1240).position);
  assert.equal(journey(art, [origin, [45, 0, 0]]).legs[0].mode, 'run');
  const far = journey(art, [origin, [80, 0, 0]]);
  assert.equal(sampleJourney(far, far.duration / 2).mode, 'fly');
  assert.ok(sampleJourney(far, far.duration / 2).position[2] > 0);
  assert.deepEqual(sampleJourney(far, far.duration).position, [80, 0, 0]);
  assert.ok(far.duration <= 5000);
  assert.equal(
    journey({ ...art, locomotion: { flyAt: 10, flight: { enabled: false } } }, [origin, [18, 0, 0]]).legs[0]
      .mode,
    'walk'
  );
});

test('a high seat is approached on the floor and the return reverses the jump', () => {
  const seat = [34, 0, 8];
  const up = journey(art, [origin, seat]),
    down = journey(art, [seat, origin]);
  assert.deepEqual(
    up.legs.map((l) => l.mode),
    ['walk', 'jump']
  );
  assert.deepEqual(
    down.legs.map((l) => l.mode),
    ['jump', 'walk']
  );
  assert.equal(sampleJourney(up, up.legs[0].duration + 240).position[2], 0);
  assert.equal(sampleJourney(down, 220).position[2], 8);
  assert.equal(sampleJourney(down, 1100).position[2], 0);
  assert.deepEqual(sampleJourney(up, up.duration).position, seat);
  assert.deepEqual(sampleJourney(down, down.duration).position, origin);
  const sleeping = {
    ...book.world,
    using: 'lamp',
    creation: {
      ...art,
      places: [{ ...place, objects: [{ ...lamp, use: { ...lamp.use, sequence: ['sit', 'yawn', 'sleep'] } }] }],
    },
  };
  assert.deepEqual(performancePackets(sleeping, book.library, undefined, undefined, false).at(-1).clips, [
    'sit',
    'yawn',
    'sleep',
    'dream',
  ]);
});

test('custom tracks keep the author clock and legacy artwork needs no invented motion', () => {
  const custom = build({ ...paper, place: { id: 'home', name: '家' } });
  const work = custom.world.creation;
  assert.equal(travelClip(work, custom.library, 'walk'), 'drift');
  const walk = { clip: 'drift', stride: 8, cycleMs: 2400, startMs: 200 };
  const travel = journey({ ...work, locomotion: { walk } }, [origin, [16, 0, 0]]);
  assert.ok(Math.abs(sampleJourney(travel, 2800).time - 400) < 1e-6);
  assert.equal(sampleJourney(travel, 2800).clip, 'drift');
  const free = journey({ ...work, locomotion: { walk: { ...walk, syncFootsteps: false } } }, [
    origin,
    [16, 0, 0],
  ]);
  assert.equal(sampleJourney(free, 2800).time, undefined);
  const swapped = plan(build({ op: 'compose', locomotion }), paper).next;
  assert.equal(swapped.world.creation.locomotion, undefined);
});

test('small room framing, named shots, angle wrap and native pixel rendering', () => {
  assert.deepEqual(resolution(312, 195, 2, 'auto'), [1024, 640]);
  assert.deepEqual(resolution(600, 375, 2, 'auto'), [1440, 900]);
  assert.equal(resolution(312, 195, 2, 'native'), undefined);
  assert.deepEqual(resolution(720, 450, 2, 'high'), [1920, 1200]);
  assert.equal(shot(art, place, 312, origin).ortho_height_voxels, 42);
  assert.deepEqual(shot(art, place, 620, origin).target, homeShot.target);
  assert.equal(shot(art, place, 312, origin, 'sleep').ortho_height_voxels, 40);
  assert.equal(shot(art, place, 312, origin, 'fly').ortho_height_voxels, 64);
  const tilted = { ...homeShot, yaw_rad: Math.PI / 2 };
  const room = { ...place, cameras: [tilted] };
  assert.deepEqual(shot(art, room, 312, [10, 40, 8], 'fly').target, tilted.target);
  const bounded = shot(art, room, 312, [10, 40, 8]);
  assert.ok(Math.abs(bounded.target[1] - tilted.target[1] - (64 - 42) * 0.8) < 1e-6);
  assert.equal(shot(art, { ...room, framing: { follow: true } }, 312, [10, 40, 8]).target[1], 40);
  assert.deepEqual(shot(art, place, 312, origin, 'sleep', 'nook'), detail);
  assert.deepEqual(shot(art, { ...place, framing: { follow: false } }, 312, origin), homeShot);
  const view = blendView({ ...homeShot, yaw_rad: 3.1 }, { ...detail, yaw_rad: -3.1 }, 0.5);
  assert.ok(Math.abs(view.yaw_rad - Math.PI) < 1e-5);
});

const binary = new URL('../wasm/voxlet_ffi_bg.wasm', import.meta.url);
test(
  'real courier boots stay planted through diagonal left and right room steps, including a skipped or repeated cycle',
  { skip: !existsSync(binary) },
  async (t) => {
    const { default: init, WasmVoxletEngine } = await import('../wasm/voxlet_ffi.js');
    await init({ module_or_path: readFileSync(binary) });
    const engine = WasmVoxletEngine.createHeadless();
    t.after(() => engine.free());
    engine.loadVxc(readFileSync(new URL('../src/art/visitor/starbridge.vxc', import.meta.url)));
    const stride = (520 * roomHeight) / 1005;
    for (const dir of [-1, 1])
      for (const cycles of [1, 1.46, 3]) {
        const trip = journey({ resident: courier }, [
          origin,
          [dir * 0.8 * stride * cycles, 0.6 * stride * cycles, 0],
        ]);
        const stances = new Map();
        for (let ms = 900; ms < trip.duration - 780; ms += 20) {
          const step = sampleJourney(trip, ms);
          const phase = (ms - 680) / 420;
          if (phase % 1 < 0.15 || phase % 1 > 0.83) continue;
          const id = Math.floor(phase);
          const p = transform({ resident: courier }, step.position, step.yaw);
          engine.sendPacket(JSON.stringify({ ...p, actor_id: 'baked_mesh' }));
          engine.sendPacket(
            JSON.stringify({
              cmd: 'seekActorTimeMs',
              actor_id: 'baked_mesh',
              clip_id: step.clip,
              time_ms: Math.round(step.time - 20),
            })
          );
          engine.stepObserved(20);
          const pose = JSON.parse(engine.getActorPoseJson('baked_mesh', '')).bones;
          const boot = pose.find((b) => b.id === (id % 2 ? 'boot.L' : 'boot.R')).world;
          const first = stances.get(id) ?? boot;
          stances.set(id, first);
          const drift = Math.abs((boot[0] - first[0]) * dir * 0.8 + (boot[1] - first[1]) * 0.6);
          // Even on a non-integral furniture route, keep the loaded boot's
          // longitudinal drift within one logical pixel at 312 × 195.
          const tolerance = Number.isInteger(cycles) ? 0.14 : 44 / 195;
          assert.ok(drift < tolerance, step.clip + ' stance ' + id + ' drift ' + drift);
        }
        assert.ok(stances.size >= cycles);
      }
  }
);
