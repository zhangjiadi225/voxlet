import assert from 'node:assert/strict';
import { test } from 'node:test';
import { Life, invited } from '../src/life/index.ts';
import { choose, preferences } from '../src/life/choose.ts';
import { fresh } from '../src/life/memory.ts';
import { residentOptions } from '../src/life/resident.ts';
import { Director } from '../src/art/visitor/director.ts';
import { newBook } from '../src/world/schema.ts';
import { plan } from '../src/world/change.ts';
import { Desktop } from '../src/world/runtime.ts';
import { handle } from '../src/connection/agents.ts';

const hour = 3600000;
const day = new Date(2026, 11, 29, 10).getTime();
const night = new Date(2026, 11, 29, 23).getTime();
const wishes = (text) => [{ id: 'note-1', at: day, type: 'preference', revision: 1, text }];
const stable = () => 0.5;
function store() {
  const profiles = new Map();
  return {
    async load(id) {
      return profiles.get(id) ?? null;
    },
    async save(id, base, data) {
      if ((profiles.get(id)?.[0] ?? 0) !== base) throw Error('STALE_LIFE');
      profiles.set(id, [base + 1, data]);
    },
  };
}
async function open(db = store(), now = day, id = 'lamplighter') {
  const life = new Life(id, db, true, now);
  await life.open(now);
  return life;
}
function clock(life, now = day) {
  const director = new Director(life);
  const input = {
    notes: [],
    mood: 'idle',
    tap: false,
    over: false,
    space: { width: 420, height: 480, size: 248 },
  };
  return {
    director,
    tick(ms, changes = {}) {
      Object.assign(input, changes);
      for (let i = 0; i < ms; i += 50) director.tick(50, { ...input, now: (now += 50) });
    },
  };
}

test('the director accounts once per finished intention, never for an interrupted book or individual steps', async () => {
  const life = await open();
  const { tick } = clock(life);
  const menu = (action) => ({ request: { actor: 'visitor', action, fromMenu: true } });
  tick(850, menu('read'));
  tick(3000, menu('walk'));
  assert.equal(life.state.knowledge, 0);
  assert.deepEqual(
    life.state.recent.map((e) => e.action),
    ['walk']
  );
  assert.ok(life.state.energy < 78);
  tick(6800, menu('read'));
  assert.equal(life.state.knowledge, 1);
  tick(6800, { request: { actor: 'visitor', action: 'read' } });
  assert.equal(life.state.knowledge, 1);
  assert.deepEqual(
    life.state.recent.map((e) => e.action),
    ['read', 'walk']
  );
});

test('self-directed reading, reflection, fatigue and overnight sleep take priority at different times', () => {
  const m = fresh(day);
  const options = ['read', 'think', 'yawn', 'sleep', 'walk'];
  m.curiosity = 97;
  const decision = choose(m, day, [], options, undefined, undefined, stable);
  assert.equal(decision.action, 'read');
  assert.equal(choose(m, day, [], options, decision.then).action, 'think');
  m.energy = 7;
  assert.equal(choose(m, day, wishes('我喜欢散步'), options, decision.then).action, 'yawn');
  assert.equal(choose(m, night, [], options).action, 'sleep');
});

test('only current accepted preferences steer activity and time restrictions are local', () => {
  const m = fresh(day);
  const notes = wishes('我喜欢晚上看书，不喜欢转圈');
  assert.equal(preferences(notes, day).has('read'), false);
  assert.equal(preferences(notes, day + 9 * hour).get('read'), true);
  assert.equal(choose(m, day, notes, ['spin']), undefined);
  assert.equal(choose(m, day, [], ['spin']).action, 'spin');
  assert.equal(choose(m, day, [{ ...notes[0], type: 'event' }], ['spin']).action, 'spin');
  assert.equal(
    choose(m, day, wishes('我喜欢玩尾巴'), ['tail', 'walk'], undefined, undefined, stable).action,
    'tail'
  );
});

test('real interactions survive restarts, do not reward rapid clicks, and influence the next day', async () => {
  const db = store(),
    life = await open(db);
  for (const ms of [0, 60000, 120000]) {
    life.begin(invited('tail', 'menu'), day + ms);
    life.finish(day + ms + 3000);
  }
  life.pet(day + 124000);
  life.pet(day + 124050);
  await life.settled();
  const tomorrow = day + 24 * hour;
  const next = await open(db, tomorrow);
  assert.equal(next.state.recent.length, 4);
  assert.equal(next.state.bond, 12);
  assert.equal(next.state.energy, 100);
  assert.equal(next.state.knowledge, 0);
  const decide = (data, time) => choose(data, time, [], ['tail', 'walk'], undefined, undefined, stable).action;
  assert.equal(decide(next.state, tomorrow), 'tail');
  assert.equal(decide(next.state, tomorrow + 4 * hour), 'walk');
  assert.equal(decide(next.state, tomorrow + 90 * 24 * hour), 'walk');
  assert.equal((await open(db, tomorrow, 'resident.one')).state.recent.length, 0);
  await next.reset(tomorrow);
  assert.deepEqual((await open(db, tomorrow)).state, fresh(tomorrow));
});

test('night rest holds until wake, disabling daily life and reduced motion suppress unearned activity', async () => {
  const life = await open(store(), night);
  const { tick, director } = clock(life, night);
  tick(25000);
  assert.equal(director.clip, 'sleep');
  tick(50, { over: true });
  assert.equal(director.clip, 'wake');
  life.setEnabled(false, night + 25050);
  const frozen = structuredClone(life.state);
  tick(30000, { over: false });
  assert.equal(director.clip, 'idle');
  assert.deepEqual(life.state, frozen);
  director.still({ actor: 'visitor', action: 'read' }, false);
  assert.equal(director.clip, 'read');
  assert.equal(life.state.knowledge, 0);
});

test('a private history never enters observation, world revision, journal, receipts or pending publication', async () => {
  const life = await open();
  const book = newBook();
  const desktop = new Desktop({}, book);
  desktop.daily = () => life.publicState();
  const p = { name: 'Codex', edit: true, play: true, memory: false };
  await desktop.submit({ op: 'remember', text: '我喜欢看书' }, true);
  life.begin(invited('read', 'menu'), day);
  life.finish(day + 7000);
  const observed = await handle(desktop, p, { method: 'observe' }, { life: true }, () => true);
  assert.equal(observed.life.knowledge, 1);
  assert.equal(observed.pending, true);
  assert.equal(observed.revision, 0);
  assert.doesNotMatch(JSON.stringify(observed), /recent|routines|lastTouch|我喜欢看书/);
  assert.deepEqual(book.receipts, []);
  assert.deepEqual(book.notes, []);
});

test('malformed checkpoints and a stale second window cannot replace the last good record', async () => {
  let wrote = false;
  const invalid = await open({
    async load() {
      return [3, '{'];
    },
    async save() {
      wrote = true;
    },
  });
  invalid.pet(day);
  await invalid.settled();
  assert.ok(invalid.error);
  assert.equal(wrote, false);
  const db = store(),
    a = await open(db),
    b = await open(db);
  a.pet(day);
  await a.settled();
  b.begin(invited('read', 'menu'), day);
  b.finish(day + 10);
  await b.settled();
  assert.ok(b.error);
  const recovered = await open(db, day + 30);
  assert.equal(recovered.state.knowledge, 0);
  assert.equal(recovered.state.recent[0].action, 'pet');
});

test('known places and furniture produce reversible routes without publishing, even with the home closed', () => {
  let book = newBook();
  for (const cmd of [
    { op: 'resident' },
    { op: 'house' },
    { op: 'furnish', kind: 'books' },
    { op: 'explore', biome: 'lake' },
    { op: 'travel', to: 'home' },
  ])
    book = plan(book, cmd).next;
  const accepted = structuredClone(book);
  const options = residentOptions(book, false, fresh(day));
  const read = options.get('read').steps;
  assert.equal(read[1].world.using, book.world.items[0].id);
  assert.equal(read.at(-1).world.using, null);
  const trip = options.get('walk').steps;
  assert.equal(trip[2].world.here, book.world.places[0].id);
  assert.equal(trip.at(-1).world.here, 'home');
  assert.equal(residentOptions(book, true, fresh(day)).has('walk'), false);
  assert.deepEqual(book, accepted);
});

test('a delayed write coalesces later events, retries after an error and leaves a readable checkpoint', async () => {
  const db = store();
  let attempts = 0;
  const flaky = {
    load: db.load,
    save: async (...args) => {
      if (++attempts === 1) throw Error('busy');
      await db.save(...args);
    },
  };
  const life = await open(flaky);
  life.pet(day);
  await life.settled();
  assert.equal(life.publicState().storage, 'unavailable');
  for (let i = 1; i <= 40; i++) {
    life.begin(invited('read', 'menu'), day + i * 12000);
    life.finish(day + i * 12000 + 1000);
  }
  await life.settled();
  assert.equal(attempts, 2);
  const restored = await open(db, day + hour);
  assert.equal(restored.state.knowledge, 40);
  assert.equal(restored.state.recent.length, 32);
  assert.equal(restored.state.bond, 12);
});

test('a tired visitor takes a nap, wakes with more energy, and does not learn from a temporary sleep command', async () => {
  const life = await open();
  life.state.energy = 12;
  const { tick, director } = clock(life);
  tick(13000);
  assert.equal(director.clip, 'sleep');
  tick(31000);
  assert.ok(life.state.energy > 38);
  assert.deepEqual(
    life.state.recent.slice(0, 3).map((e) => e.action),
    ['wake', 'sleep', 'yawn']
  );
  const before = structuredClone(life.state.recent);
  tick(14500, { request: { actor: 'visitor', action: 'sleep' } });
  assert.deepEqual(life.state.recent, before);
});
