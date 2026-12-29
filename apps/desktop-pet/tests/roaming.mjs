import assert from 'node:assert/strict';
import { test } from 'node:test';
import { Director } from '../src/art/visitor/director.ts';
import { strideAt } from '../src/art/visitor/pace.ts';
import { actions } from '../src/art/visitor/actions.ts';
import { advance, bounds, route } from '../src/art/visitor/travel.ts';
import { frame } from '../src/art/visitor/screen.ts';
import { Life } from '../src/life/index.ts';
import { choose } from '../src/life/choose.ts';
import { fresh } from '../src/life/memory.ts';
import { newBook } from '../src/world/schema.ts';
import { Desktop } from '../src/world/runtime.ts';
import { handle } from '../src/connection/agents.ts';

const day = new Date(2026, 11, 29, 12).getTime();
const space = { width: 1512, height: 930, size: 248 };
const near = (a, b) => assert.ok(Math.abs(a - b) < 1e-6, `${a} vs ${b}`);
const request = (action) => ({ actor: 'visitor', action, fromMenu: true });
function store() {
  let row = null;
  return {
    async load() {
      return row;
    },
    async save(_, revision, value) {
      row = [revision + 1, value];
    },
  };
}
async function run(db = store()) {
  const life = new Life('lamplighter', db, true, day);
  await life.open(day);
  const d = new Director(life);
  let now = day;
  const input = { mood: 'idle', notes: [], over: false, tap: false, space };
  const tick = (ms = 20, edit = {}) => {
    Object.assign(input, edit);
    for (let i = 0; i < ms; i += 20) d.tick(20, { ...input, now: (now += 20) });
  };
  const until = (condition) => {
    for (let j = 0; j < 1000 && !condition(); j++) tick();
    assert.ok(condition());
  };
  return { life, d, tick, until };
}

test('travel follows the same acceleration and stance clock as the authored rig in both directions', () => {
  for (const size of [124, 248, 496])
    for (const clip of ['walk', 'run', 'glance'])
      for (const sign of [-1, 1]) {
        const area = { ...space, width: 3600, size };
        const start = { x: 0, y: 0 };
        const [stop] = route(clip, start, area, () => (sign === 1 ? 0.75 : 0.25));
        const walk = clip === 'walk';
        const span = walk ? 520 : 900;
        const factor = (size * sign) / 1240;
        near(advance(start, stop, 480, area).x, 0);
        near(advance(start, stop, stop.ms, area).x, stop.x);
        for (let ms = 0; ms < stop.ms; ms += 9) {
          const { phase } = strideAt(ms, walk);
          const { x } = advance(start, stop, ms, area);
          near(x, phase * span * factor);
        }
      }
});

test('the right edge can hide the body while the actual window stays inside the work area', () => {
  for (const size of [124, 248, 496]) {
    const s = { ...space, size };
    let from = { x: 0, y: 0 };
    const path = route('peek', from, s, () => 0.5);
    assert.deepEqual(
      path.map((p) => p.clip),
      ['fly', 'run', 'peek', 'run']
    );
    const { x, y, edge } = bounds(s);
    for (const stop of path) {
      for (let t = 0; t < stop.ms; t += 27) {
        const p = advance(from, stop, t, s);
        const win = frame(p, s, 480, 480);
        assert.ok(Math.abs(win.x) <= s.width / 2 - 240 && Math.abs(win.y) <= s.height / 2 - 240);
        near(win.x + win.localX, p.x);
        near(win.y + win.localY, p.y);
        assert.ok(p.x >= -x && p.x <= edge + 0.01 && Math.abs(p.y) <= y);
        if (p.x > x + 0.01) assert.ok(['peek', 'run'].includes(stop.clip));
      }
      from = stop;
    }
    near(path[2].x, edge);
    assert.ok(edge > s.width / 2);
    assert.ok(Math.abs(from.x) <= x);
  }
});

test('tapping mid-peek brings her back with no position jump or unearned history', async () => {
  const { d, tick, until, life } = await run();
  tick(20, { request: request('peek') });
  until(() => d.peeking);
  const { x, y } = d;
  tick(20, { tap: true });
  near(d.x, x);
  near(d.y, y);
  assert.equal(d.clip, 'rise');
  tick(840, { tap: false });
  assert.ok(d.x <= bounds(space).x);
  assert.equal(life.state.recent.length, 0);
  tick(20, { request: request('return') });
  until(() => d.clip === 'idle');
  near(d.x, 0);
  near(d.y, 0);
});

test('the planner honors confirmed preferences and suppresses roaming during fatigue or local night', () => {
  const m = fresh(day);
  const wishes = [{ type: 'preference', text: '喜欢躲猫猫，不喜欢飞来飞去' }];
  assert.equal(choose(m, day, wishes, ['fly', 'peek']).action, 'peek');
  assert.equal(choose(m, day, wishes, ['fly']), undefined);
  assert.equal(choose({ ...m, energy: 23 }, day, wishes, ['fly', 'run', 'peek', 'sleep']).action, 'sleep');
  assert.equal(choose(m, day + 11 * 3600000, wishes, ['peek', 'sleep']).action, 'sleep');
});

test('pickup interrupts a flight at the current point and releasing never completes it', async () => {
  const { d, life, tick } = await run();
  tick(2280, { request: request('fly') });
  const { x, y } = d;
  d.lift();
  assert.equal(d.visibleClip, 'carry');
  tick(3200);
  near(d.x, x);
  near(d.y, y);
  assert.equal(life.active, undefined);
  d.x = 164;
  d.y = -22;
  d.drop(space);
  assert.equal(d.visibleClip, 'drop');
  tick(880);
  assert.equal(d.visibleClip, 'idle');
  near(d.x, 164);
  near(d.y, -22);
  assert.deepEqual(life.state.recent, []);
});

test('all visitor requests are interruptible and only completed actions count', async () => {
  const { d, life, tick } = await run();
  for (const action of Object.keys(actions)) {
    const { x, y } = d;
    tick(20, { request: request(action) });
    near(d.x, x);
    near(d.y, y);
    // The reverse of a 560ms descent finishes in under 300ms.
    tick(action === 'wake' ? 120 : 560);
    assert.ok(Number.isFinite(d.x) && Number.isFinite(d.y));
  }
  assert.equal(life.state.recent.length, 0);
  tick(3520, { request: request('glance') });
  assert.equal(life.state.recent[0].action, 'glance');
  assert.equal(
    choose(fresh(day), day, [{ type: 'preference', text: '我喜欢回头看' }], ['glance', 'run']).action,
    'glance'
  );
});

test('waking part way through sitting starts at the matching reverse phase', async () => {
  const { d, tick, life } = await run();
  tick(1480, { request: request('sleep') });
  tick(20, { tap: true });
  assert.equal(d.clip, 'wake');
  assert.ok(d.wakeOffset > 1500 && d.wakeOffset < 1700);
  assert.equal(d.time, d.wakeOffset);
  tick(910, { tap: false });
  assert.equal(d.clip, 'idle');
  assert.equal(d.wakeOffset, 0);
  assert.ok(!life.state.recent.some((item) => item.action === 'sleep'));
});

test('a restart restores a completed habit but never stale coordinates or a half-finished excursion', async () => {
  const db = store(),
    { life, d, tick, until } = await run(db);
  tick(20, { request: request('run') });
  until(() => d.clip === 'idle');
  tick(20, { request: request('peek') });
  until(() => d.peeking);
  await life.settled();
  const after = await run(db);
  assert.equal(after.d.clip, 'idle');
  assert.equal(after.d.y, 0);
  assert.deepEqual(
    after.life.state.recent.map((e) => e.action),
    ['run']
  );
  assert.equal(after.life.state.routines[0].action, 'run');
});

test('only paired play clients can request an excursion, without pushing a world revision or teaching a habit', async () => {
  const { life, d, tick, until } = await run();
  const desktop = new Desktop({}, newBook());
  const call = (body, play = true) =>
    handle(desktop, { name: 'guest', play, edit: false, memory: false }, body, { life: true }, () => true);
  const act = {
    method: 'act',
    operationId: 'trip-agent',
    baseRevision: 0,
    command: { op: 'perform', actor: 'visitor', action: 'peek' },
  };
  await assert.rejects(call(act, false), /FORBIDDEN/);
  assert.ok((await call({ method: 'observe' })).visitor.actions.includes('peek'));
  assert.equal((await call(act)).status, 'temporary');
  tick(20, { request: desktop.snapshot().performance });
  until(() => d.peeking);
  until(() => d.clip === 'idle');
  assert.equal(desktop.snapshot().book.revision, 0);
  assert.deepEqual(life.state.recent, []);
  assert.deepEqual(life.state.routines, []);
});
