import assert from 'node:assert/strict';
import { test } from 'node:test';
import { newBook, commandSchema } from '../src/world/schema.ts';
import { Desktop } from '../src/world/runtime.ts';
import { plan, recall } from '../src/world/change.ts';
import { arrival, center, contact, contents, doorway, observe, route, stride } from '../src/world/space.ts';
import { residentRecipe } from '../src/art/resident.ts';
import { handle } from '../src/connection/agents.ts';

function store() {
  let saved = null;
  return {
    async load() {
      return saved;
    },
    async save(rev, data) {
      if ((saved ? JSON.parse(saved).revision : 0) !== rev) throw Error('STALE_REVISION');
      saved = data;
    },
  };
}

async function live(db = store()) {
  const desktop = await Desktop.open(db);
  await desktop.submit({ op: 'resident', name: '小满', species: 'fox', seed: 47 });
  await desktop.submit({ op: 'house', weather: 'rain', seed: 93 });
  return desktop;
}
const grant = { name: 'visitor', play: true, memory: false, edit: true };
function remote(d, command, id, revision, permissions = grant) {
  return handle(
    d,
    permissions,
    { method: 'act', operationId: id, baseRevision: revision, command },
    { life: true },
    () => true
  );
}

test('local controls keep the same resident, create a usable chair and return to the saved home', async () => {
  const db = store();
  const d = await Desktop.open(db);
  await d.submit({ op: 'resident', name: '小满', species: 'fox', coat: '#f9f2df', scarf: '#d74a45' });
  const original = d.snapshot().book.world.resident;
  assert.equal(original.name, '小满');
  assert.equal(original.coat, '#f9f2df');
  assert.equal(original.scarf, '#d74a45');
  await d.submit({ op: 'remember', text: '我一直喜欢雨天' });
  await d.submit({ op: 'house', style: 'cedar', weather: 'rain', window: 'wide' });
  await d.submit({ op: 'furnish', kind: 'chair', slot: 1, use: true });
  const home = d.snapshot().book.world;
  assert.equal(home.home.weather, 'rain');
  assert.equal(home.items[0].kind, 'chair');
  assert.equal(home.items[0].id, home.using);
  assert.equal(observe(home).position.y, 95);
  await d.submit({ op: 'resident', scarf: '#518dc5' });
  assert.deepEqual(d.snapshot().book.world.resident, { ...original, scarf: '#518dc5' });
  await d.submit({ op: 'atmosphere', mood: 'quiet' });
  assert.equal(d.snapshot().atmosphere.mood, 'quiet');
  const leave = { op: 'explore', biome: 'sea' };
  await d.submit(leave, true);
  assert.equal(d.snapshot().book.world.here, 'home');
  const path = d.snapshot().draft.change.walk;
  assert.deepEqual(path.points.at(-1), doorway);
  assert.equal(stride(path, path.duration).moving, false);
  assert.deepEqual(arrival().points.at(-1), center);
  await d.accept();
  const dest = d.snapshot().book.world.here;
  await d.submit({ op: 'furnish', kind: 'pier' });
  assert.equal(contents(d.snapshot().book.world)[0].kind, 'pier');
  await d.submit({ op: 'travel', to: 'home' });
  const reopened = await Desktop.open(db);
  assert.equal(reopened.snapshot().book.id, d.snapshot().book.id);
  assert.deepEqual(reopened.snapshot().atmosphere, {});
  assert.deepEqual(contents(reopened.snapshot().book.world), home.items);
  await reopened.submit({ op: 'travel', to: dest });
  assert.equal(contents(reopened.snapshot().book.world)[0].kind, 'pier');
  assert.equal(reopened.snapshot().book.world.places.length, 1);
  assert.equal(recall(reopened.snapshot().book.notes, '雨天')[0].type, 'preference');
});

test('a local edit is pinned, undo never restores deleted preferences and moving a seat releases it', async () => {
  const d = await live();
  await d.submit({ op: 'remember', text: '我喜欢古董书' });
  const id = d.snapshot().book.notes.at(-1).id;
  await d.submit({ op: 'furnish', kind: 'chair', slot: 1, use: true });
  const seat = d.snapshot().book.world.using;
  await d.submit({ op: 'forget', id });
  await d.submit({ op: 'edit', id: seat, slot: 3 });
  assert.equal(d.snapshot().book.world.using, null);
  await d.submit({ op: 'undo' });
  assert.equal(d.snapshot().book.world.using, seat);
  assert.equal(
    d.snapshot().book.notes.some((n) => n.id === id),
    false
  );
  await d.submit({ op: 'remove', id: seat });
  await assert.rejects(d.submit({ op: 'use', id: seat }), /找不到/);
});

test('all reachable bays reserve a clear shared aisle and reject overlap or overflow', async () => {
  const d = await live();
  await assert.rejects(d.submit({ op: 'furnish', kind: 'pier' }), /海岸/);
  for (let slot = 0; slot < 8; slot++) {
    const before = d.snapshot().book.world;
    await d.submit({ op: 'furnish', kind: 'bed', slot, use: true });
    const after = d.snapshot().book.world;
    const path = route(before, after);
    assert.deepEqual(path.points.at(-1), contact(after.items[slot]));
    assert.ok(path.points.some((p) => p.y === center.y));
    assert.ok(path.points.every((p) => p.x < doorway.x - 18));
    await assert.rejects(d.submit({ op: 'furnish', kind: 'lamp', slot }), /已放/);
  }
  await assert.rejects(d.submit({ op: 'furnish', kind: 'lamp' }), /摆满/);
  assert.equal(observe(d.snapshot().book.world).freeSlots.length, 0);
});

test('accepted publications survive failed storage, competing windows and corrupt reads', async () => {
  const db = store();
  const a = await live(db),
    b = await Desktop.open(db);
  await a.submit({ op: 'furnish', kind: 'plant' });
  await assert.rejects(b.submit({ op: 'furnish', kind: 'lamp' }), /STALE_REVISION/);
  assert.deepEqual(b.snapshot().book, a.snapshot().book);
  const before = a.snapshot().book;
  db.save = async () => {
    throw Error('disk full');
  };
  await assert.rejects(a.submit({ op: 'explore', biome: 'lake' }), /disk full/);
  assert.equal(a.snapshot().book, before);
  assert.equal(a.snapshot().busy, false);
  await assert.rejects(Desktop.open({ ...db, load: async () => '{"version":999}' }));
});

test('agents use scoped proposals and can reconcile lost receipts after restart', async () => {
  const db = store(),
    d = await live(db);
  const command = { op: 'explore', biome: 'garden' };
  await assert.rejects(remote(d, command, 'a', 2, { ...grant, edit: false }), /FORBIDDEN/);
  await assert.rejects(remote(d, { op: 'remember', text: 'secret' }, 'a', 2), /FORBIDDEN/);
  await assert.rejects(
    handle(d, grant, { method: 'recall', query: '' }, { life: true }, () => true),
    /FORBIDDEN/
  );
  assert.equal((await remote(d, command, 'a', 2)).status, 'pending');
  const review = await handle(d, grant, { method: 'observe' }, { life: true }, () => true);
  assert.equal(review.here, 'home');
  assert.equal('notes' in review, false);
  assert.equal((await remote(d, command, 'a', 2)).status, 'pending');
  await assert.rejects(remote(d, { op: 'house' }, 'a', 2), /ID_REUSED/);
  await assert.rejects(remote(d, { op: 'atmosphere', mood: 'happy' }, 'b', 2), /BUSY/);
  d.cancel();
  assert.equal(d.status('a').status, 'declined');
  await remote(d, command, 'c', 2);
  await d.accept();
  const reopened = await Desktop.open(db);
  assert.equal((await remote(reopened, command, 'c', 2)).status, 'applied');
  assert.equal(reopened.snapshot().book.world.places.length, 1);
  await assert.rejects(remote(reopened, command, 'd', 2), /STALE_REVISION/);
  assert.equal((await remote(reopened, { op: 'atmosphere', mood: 'happy', packet: {} }, 'e', 3)).ok, false);
});

test('generated clips are deterministic, bounded and editable independently from house layout', () => {
  const book = plan(newBook(), { op: 'resident', seed: 42 }).next;
  for (const species of ['cat', 'fox', 'rabbit', 'dog', 'bear', 'panda']) {
    const p = { ...book.world.resident, species, ears: 4, tail: 4 };
    const art = residentRecipe(p);
    assert.deepEqual(art, residentRecipe(p));
    assert.notDeepEqual(art.palette, residentRecipe({ ...p, scarf: '#010203' }).palette);
    for (const clip of art.clips) {
      assert.ok(clip.end_frame_incl < art.frames.length);
      assert.equal(new Set(art.frames[clip.start_frame].map((row) => row.length)).size, 1);
    }
    assert.ok(art.frames.every((frame) => frame.length === 40 && frame.every((row) => row.length === 40)));
  }
  assert.equal(
    commandSchema.safeParse({ op: 'furnish', kind: 'art', motif: [[0, 0, 800, 5, '#000000']] }).success,
    false
  );
  assert.equal(commandSchema.safeParse({ op: 'eval', code: 'anything' }).success, false);
});

test('custom pixel layers survive a reload and allow an accessory-only edit', async () => {
  const db = store(),
    d = await live(db);
  const sprite = [
    [8, 8, 16, 24, '#227755'],
    [12, 12, 8, 4, '#eeee55'],
  ];
  const tile = [[2, 0, 2, 8, '#7788aa']];
  await d.submit({ op: 'resident', sprite, accessory: tile });
  await d.submit({ op: 'house', wallpaper: tile });
  await d.submit({ op: 'furnish', kind: 'art', motif: tile });
  const reopened = await Desktop.open(db);
  const before = reopened.snapshot().book.world;
  const recipe = residentRecipe(before.resident);
  assert.ok(Object.values(recipe.palette).includes('#227755'));
  await reopened.submit({ op: 'resident', accessory: null });
  const after = reopened.snapshot().book.world;
  assert.deepEqual(after.resident.sprite, sprite);
  assert.deepEqual(after.home.wallpaper, tile);
  assert.deepEqual(after.items[0].motif, tile);
  assert.notDeepEqual(residentRecipe(after.resident).frames, recipe.frames);
});

test('first contact stays unsaved until approval and preferences require a separate decision', async () => {
  const db = store(),
    d = await Desktop.open(db);
  const initial = await handle(d, grant, { method: 'observe' }, { life: true }, () => true);
  assert.equal(initial.phase, 'resident');
  assert.equal(initial.resident, undefined);
  assert.equal(initial.revision, 0);
  assert.equal(await db.load(), null);
  await remote(d, { op: 'resident', species: 'cat' }, 'cat', 0);
  assert.equal(await db.load(), null);
  await d.accept();
  const again = await Desktop.open(db);
  assert.equal(again.snapshot().book.revision, 1);
  assert.equal(
    again.snapshot().book.notes.some((n) => n.type === 'preference'),
    false
  );
  await remote(again, { op: 'remember', text: '我喜欢雨天' }, 'rain', 1, { ...grant, memory: true });
  assert.deepEqual(recall(again.snapshot().book.notes, '雨天'), []);
  await again.accept();
  await again.submit({ op: 'undo' });
  assert.deepEqual(
    again.snapshot().book.notes.map((n) => n.text),
    ['我喜欢雨天']
  );
});

test('recall leaves the world untouched and a paired client cannot start a chat', async () => {
  const d = await live();
  await d.submit({ op: 'remember', text: '我喜欢海边' });
  const before = d.snapshot().book;
  const { notes } = await handle(
    d,
    { ...grant, memory: true },
    { method: 'recall', query: '海边' },
    { life: true },
    () => true
  );
  assert.equal(notes[0].text, '我喜欢海边');
  assert.equal(
    (await remote(d, { op: 'say', text: '你好' }, 'chat', before.revision)).error,
    'INVALID_REQUEST'
  );
  assert.equal(d.snapshot().book, before);
  await d.submit({ op: 'furnish', kind: 'lamp', slot: 1 });
  const saved = observe(d.snapshot().book.world);
  assert.equal(
    saved.freeSlots.some((s) => s.slot === 1),
    false
  );
  assert.equal(
    saved.freeSlots.some((s) => s.slot === 2),
    true
  );
  await d.submit({ op: 'furnish', kind: 'books', slot: 2 });
  assert.equal(
    observe(d.snapshot().book.world).freeSlots.some((s) => s.slot === 2),
    false
  );
});

test('an isolated scarf edit leaves the coat and the rest of the design in place', async () => {
  const d = await live();
  const initial = d.snapshot().book.world.resident;
  await d.submit({ op: 'resident', scarf: '#518dc5' });
  assert.deepEqual(d.snapshot().book.world.resident, { ...initial, scarf: '#518dc5' });
});
