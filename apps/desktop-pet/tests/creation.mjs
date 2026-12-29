import assert from 'node:assert/strict';
import { test } from 'node:test';
import { readFile } from 'node:fs/promises';
import { handle } from '../src/connection/agents.ts';
import { Desktop } from '../src/world/runtime.ts';
import { newBook, bookSchema, commandSchema } from '../src/world/schema.ts';
import { plan } from '../src/world/change.ts';
import { profileFor } from '../src/creation/courier.ts';
import { arrival, observe } from '../src/world/space.ts';
import { assetFor, exportProject, reposition } from '../src/creation/project.ts';
import { requestFor, performancePackets, affectedRooms } from '../src/creation/scene.ts';
import { residentOptions } from '../src/life/resident.ts';
import { fresh } from '../src/life/memory.ts';

const guide = await readFile(new URL('../skills/voxlet-desktop/SKILL.md', import.meta.url), 'utf8');
const first = JSON.parse(guide.split('```json')[1].split('```')[0]);
const original = plan(newBook(), commandSchema.parse(first)).next;
const vase = {
  id: 'ceramic',
  rep: 'solid',
  program: 'custom generator text',
  source: {
    schema_version: 5,
    entity_id: 'ceramic',
    parts: { clay: { role: 'glaze' } },
    representations: {
      solid: {
        kind: 'surface',
        spacing: 0.5,
        nodes: {
          clay: {
            patches: {
              rim: {
                material: { rgb: [18, 132, 117] },
                shape: {
                  kind: 'revolve',
                  profile: [
                    [2, 0],
                    [4, 4],
                    [1, 7],
                  ],
                },
              },
            },
          },
        },
      },
    },
  },
};
const props = Array.from({ length: 12 }, (_, index) => ({
  id: 'urn-' + index,
  name: '浮空星仪 ' + index,
  asset: vase.id,
  position: [index * 11 - 66, 15, 7],
  use: { label: '观星 ' + index, position: [index * 11 - 66, 0, 0], residentAction: 'drift' },
}));
const home = { id: 'home', name: '云轨站', door: [95, 3, 0], spawn: [0, -4, 0], objects: props };
const opening = { op: 'compose', assets: [vase], place: home };
const kit = plan(original, commandSchema.parse(opening)).next;
function db() {
  let data = null;
  return {
    async load() {
      return data;
    },
    async save(base, next) {
      assert.equal(base, data ? JSON.parse(data).revision : 0);
      data = next;
    },
  };
}
const editor = { name: 'maker', edit: true, play: true, memory: false };
const call = (desktop, request, grant = editor) => handle(desktop, grant, request, { life: true }, () => true);
const act = (d, command, operationId, baseRevision = d.snapshot().book.revision, grant = editor) =>
  call(d, { method: 'act', command, baseRevision, operationId }, grant);

test('skill input, two media, custom contact and free placement use the same scene', () => {
  const { world, library } = kit;
  const room = world.creation.places[0];
  const { cast, sources } = requestFor(world.creation, library, room);
  assert.deepEqual(Object.keys(sources), ['glow', 'ceramic']);
  assert.equal(Object.keys(cast.actors).length, 13);
  assert.deepEqual(cast.actors['urn-11'].position, [55, 15, 7]);
  assert.equal('name' in cast.actors['urn-11'], false);
  assert.equal('program' in sources.ceramic, false);
  assert.equal(observe(world).style, first.style);
  const used = plan(kit, { op: 'use', id: 'urn-8' });
  assert.deepEqual(used.walk.path3d, [
    [0, -4, 0],
    [22, 0, 0],
  ]);
  const packets = performancePackets(used.next.world, library, undefined, undefined, false);
  assert.deepEqual(packets.find((p) => p.cmd === 'setActorTransform').position, [22, 0, 0]);
  assert.equal(packets.at(-1).clip_id, 'drift');
  assert.equal(observe(used.next.world).using, 'urn-8');
  assert.equal(plan(used.next, { op: 'use', id: 'stand' }).next.world.using, null);
});

test('contact pose follows a scaled, moved and rotated seat without changing the source', () => {
  const chair = { ...props[0], position: [4, 5, 0], use: { label: '坐', position: [4, 4, 2], yaw_deg: 45 } };
  const next = reposition(chair, [13, 9, 3], 90, 2);
  assert.deepEqual(next.use, { label: '坐', position: [15, 9, 7], yaw_deg: 135 });
  assert.deepEqual(chair.use.position, [4, 4, 2]);
});

test('daily outings require a return door and use only mapped activities in authored rooms', () => {
  const memory = fresh(0);
  assert.equal(residentOptions(kit, true, memory).has('read'), false);
  const gate = { id: 'door', name: '门', asset: 'ceramic', position: home.door };
  const outside = plan(kit, {
    op: 'compose',
    resident: { ...kit.world.creation.resident, clips: { read: 'drift' } },
    place: { id: 'orbit', name: '引力海', objects: [{ ...gate, destination: 'home' }] },
  }).next;
  assert.equal(residentOptions(outside, false, memory).has('walk'), false);
  const inside = plan(outside, {
    op: 'compose',
    place: { id: 'home', objects: [{ ...gate, destination: 'orbit' }] },
  }).next;
  const original = structuredClone(inside);
  const choices = residentOptions(inside, false, memory);
  assert.equal(choices.get('read').steps[1].world.using, 'urn-11');
  const tour = choices.get('walk').steps;
  assert.deepEqual(tour[0].walk.path3d.at(-1), home.door);
  assert.equal(tour[2].world.here, 'orbit');
  assert.equal(tour.at(-1).world, inside.world);
  assert.deepEqual(inside, original);
});

test('related doors, shared version pins, travel, export, undo and collection', () => {
  const portal = { id: 'gate', name: '折叠门', asset: 'ceramic', position: home.door };
  const next = plan(kit, {
    op: 'compose',
    place: {
      id: 'orbit',
      name: '引力海',
      objects: [{ ...portal, destination: 'home' }],
      door: [-4, 8, 0],
      spawn: [4, 8, 0],
    },
    related: [{ id: 'home', objects: [{ ...portal, destination: 'orbit' }] }],
  });
  assert.deepEqual(next.walk.path3d.at(-1), home.door);
  const outside = bookSchema.parse(next.next);
  assert.deepEqual(arrival(outside.world).path3d, [
    [-4, 8, 0],
    [4, 8, 0],
  ]);
  assert.equal(plan(outside, { op: 'use', id: 'gate' }).next.world.here, 'home');
  const multiple = structuredClone(outside);
  const orbit = multiple.world.creation.places.find((p) => p.id === 'orbit');
  delete orbit.door;
  orbit.objects.push({ ...portal, id: 'gate-b', position: [42, 8, 0], destination: 'home' });
  assert.deepEqual(plan(multiple, { op: 'use', id: 'gate-b' }).walk.path3d.at(-1), [42, 8, 0]);
  assert.deepEqual(arrival(multiple.world, 'home').path3d[0], portal.position);
  const amended = structuredClone(vase);
  amended.source.representations.solid.nodes.clay.patches.rim.material.rgb = [240, 99, 9];
  const shared = plan(outside, { op: 'compose', assets: [amended] }).next;
  assert.equal(shared.library.length, 3);
  assert.deepEqual(
    affectedRooms(outside, shared).map((p) => p.id),
    ['home']
  );
  const file = commandSchema.parse(JSON.parse(JSON.stringify(exportProject(shared))));
  const imported = plan(newBook(), file).next;
  assert.equal(imported.world.here, 'orbit');
  assert.deepEqual(imported.world.creation.places, shared.world.creation.places);
  assert.equal(imported.library.length, 2);
  const undo = plan(shared, { op: 'undo' }).next;
  assert.deepEqual(undo.world, outside.world);
  assert.deepEqual(undo.library, outside.library);
  const firstVersion = assetFor(undo.library, undo.world.creation, 'ceramic');
  assert.deepEqual(firstVersion.source, vase.source);
  assert.equal(bookSchema.safeParse({ ...undo, library: [firstVersion] }).success, false);
});

test('a rejected or superseded preview cannot publish, leak or substitute a saved version', async () => {
  const store = db();
  const d = await Desktop.open(store);
  const other = { ...editor, name: 'different' };
  const reader = { ...editor, edit: false };
  await assert.rejects(act(d, first, 'forbidden', 0, reader), /FORBIDDEN/);
  assert.equal((await act(d, first, 'initial')).status, 'pending');
  const stale = d.snapshot().draft;
  d.rendered(stale, 'bad source');
  await assert.rejects(d.accept(), /PREVIEW_REQUIRED/);
  assert.equal(d.status('initial').preview.reason, 'bad source');
  await assert.rejects(call(d, { method: 'withdraw', operationId: 'initial' }, other), /FORBIDDEN/);
  await call(d, { method: 'withdraw', operationId: 'initial' });
  await act(d, first, 'revised');
  d.rendered(stale, () => 'stale frame');
  await assert.rejects(d.accept(), /PREVIEW_REQUIRED/);
  assert.equal(await store.load(), null);
  d.rendered(d.snapshot().draft, () => 'review image');
  await assert.rejects(call(d, { method: 'frame', operationId: 'revised' }, other), /FORBIDDEN/);
  assert.equal((await call(d, { method: 'frame', operationId: 'revised' })).data, 'review image');
  await d.accept();
  await assert.rejects(call(d, { method: 'frame', operationId: 'revised' }), /FORBIDDEN/);
  assert.equal((await act(d, first, 'revised', 0)).status, 'applied');
  assert.equal((await store.load()).includes('maker'), false);
  const reopened = await Desktop.open(store);
  assert.equal(reopened.status('revised').revision, 1);
  const source = { method: 'source', revision: 1, asset: 'glow' };
  await assert.rejects(call(reopened, source, reader), /FORBIDDEN/);
  await assert.rejects(call(reopened, { ...source, revision: 0 }), /STALE_REVISION/);
  assert.deepEqual((await call(reopened, source)).asset, first.assets[0]);
});

test('retained history points at immutable sources, even after a short edit', () => {
  const changed = { ...props[0], position: [0, 11, 19] };
  const after = plan(kit, { op: 'compose', place: { id: 'home', objects: [changed], remove: ['urn-3'] } }).next;
  const rows = after.world.creation.places[0].objects;
  assert.equal(rows.length, 11);
  assert.deepEqual(rows[0], changed);
  assert.deepEqual(rows.at(-1), props.at(-1));
  assert.equal(kit.world.creation.places[0].objects.length, 12);
  assert.equal(after.library.length, 2);
  assert.throws(
    () => plan(kit, { op: 'compose', place: { id: 'home', objects: [changed, changed] } }),
    /修改一次/
  );
  assert.throws(
    () => plan(kit, { op: 'compose', place: { id: 'home', objects: [{ ...changed, asset: 'absent' }] } }),
    /缺少/
  );
  assert.throws(
    () =>
      plan(kit, {
        op: 'compose',
        place: { id: 'home', objects: [{ ...changed, use: { label: '唱', residentAction: 'sing' } }] },
      }),
    /找不到动作/
  );
  assert.throws(
    () =>
      plan(kit, {
        op: 'compose',
        place: { id: 'home', objects: [{ ...changed, use: undefined, destination: 'void' }] },
      }),
    /门/
  );
  assert.equal(commandSchema.safeParse({ ...opening, eval: 'alert(1)' }).success, false);
  assert.throws(() => plan(kit, { op: 'furnish', kind: 'chair' }), /创作/);
});

test('legacy companion migrates to an editable full animation and undo restores the old recipe', () => {
  const book = plan(newBook(), {
    op: 'resident',
    species: 'rabbit',
    accessory: [[2, 3, 4, 5, '#123456']],
  }).next;
  const before = structuredClone(book);
  // drift belongs to the paper lamp, not this legacy rabbit.
  assert.throws(() => plan(book, opening), /找不到动作 drift/);
  const compatible = structuredClone(opening);
  for (const item of compatible.place.objects) item.use.residentAction = 'read';
  const upgraded = bookSchema.parse(plan(book, compatible).next);
  assert.deepEqual(book, before);
  const { source } = assetFor(upgraded.library, upgraded.world.creation, 'original');
  const front = source.representations.front;
  assert.ok(Object.values(front.palette).includes('#123456'));
  assert.equal(front.layers[0].keys.walk.length, source.actions.walk.beats_ms.length);
  assert.deepEqual(front.layers[0].keys.walk[0], front.layers[0].keys.walk.at(-1));
  const previous = plan(upgraded, { op: 'undo' }).next;
  assert.deepEqual(previous.world, book.world);
  assert.equal(previous.library, undefined);
});

test('perform uses the permission and clip of a real actor without writing a new revision', async () => {
  const d = new Desktop(db(), kit);
  const cue = { op: 'perform', actor: 'resident', action: 'drift' };
  await assert.rejects(act(d, cue, 'denied', 2, { ...editor, play: false }), /FORBIDDEN/);
  await assert.rejects(act(d, { ...cue, actor: 'urn-0' }, 'wrong-actor'), /UNKNOWN_ACTION/);
  assert.equal((await act(d, cue, 'cue')).status, 'temporary');
  assert.equal(d.snapshot().book, kit);
  const packets = performancePackets(
    kit.world,
    kit.library,
    'quiet',
    undefined,
    false,
    d.snapshot().performance
  );
  assert.equal(packets.at(-1).clip_id, 'drift');
  await d.submit({ op: 'atmosphere', mood: 'quiet' });
  assert.equal(d.snapshot().performance, undefined);
});

test('checking an adjacent room cannot apply a stale preview or change the selected destination', async () => {
  const d = new Desktop(db(), newBook());
  await d.submit({ ...first, place: { id: 'orbit', name: '轨道' }, related: [{ id: 'home', name: '家' }] });
  const draft = d.snapshot().draft;
  d.inspect('home');
  d.rendered(draft, () => 'orbit', 'orbit');
  d.inspect('home');
  assert.equal(d.snapshot().preview.state, 'preparing');
  d.rendered(draft, () => 'stale', 'orbit');
  await assert.rejects(d.accept(), /PREVIEW_REQUIRED/);
  d.rendered(draft, () => 'home', 'home');
  await d.accept();
  assert.equal(d.snapshot().book.world.here, 'orbit');
});

test('one courier keeps the same rig reference, actions and daily profile through home, seat, door, reload and undo', async () => {
  const store = db();
  const desktop = await Desktop.open(store);
  const observe = () => call(desktop, { method: 'observe' });
  const first = await observe();
  const originalProfile = profileFor(desktop.snapshot().book.world, first.worldId);
  assert.equal(first.companion.kind, 'starbridge-3d');
  assert.ok(first.companion.actions.includes('spin'));
  assert.equal((await call(desktop, { method: 'source', asset: '@starbridge', revision: 0 })).builtIn, true);
  const seat = { ...props[0], use: { label: '坐下', position: [-8, 4, 7], residentAction: 'sit' } };
  const gate = { id: 'east', name: '门', asset: vase.id, position: [10, 0, 0], destination: 'garden' };
  const build = {
    op: 'compose',
    assets: [vase],
    place: { ...home, objects: [seat, gate] },
    related: [{ id: 'garden', name: '花园', objects: [{ ...gate, id: 'west', destination: 'home' }] }],
  };
  assert.equal((await act(desktop, build, 'make-home')).status, 'pending');
  const draft = desktop.snapshot().draft;
  const pre = JSON.stringify(draft.change.next.world.creation);
  assert.equal((await observe()).revision, 0);
  await assert.rejects(desktop.accept(), /PREVIEW_REQUIRED/);
  desktop.rendered(draft, () => 'png');
  await desktop.accept();
  assert.equal(JSON.stringify(desktop.snapshot().book.world.creation), pre);
  assert.equal((await observe()).resident.asset, '@starbridge');
  assert.equal((await act(desktop, { op: 'use', id: seat.id }, 'sit')).status, 'applied');
  const { world, library } = desktop.snapshot().book;
  assert.equal(performancePackets(world, library, undefined, undefined, false).at(-1).clip_id, 'sit');
  await act(desktop, { op: 'use', id: 'east' }, 'out');
  assert.equal((await observe()).here, 'garden');
  await act(desktop, { op: 'use', id: 'west' }, 'in');
  assert.equal((await observe()).here, 'home');
  const reopened = await Desktop.open(store);
  const snapshot = reopened.snapshot().book;
  assert.equal(profileFor(snapshot.world, snapshot.id), originalProfile);
  assert.deepEqual((await call(reopened, { method: 'observe' })).companion.actions, first.companion.actions);
  assert.equal(plan(snapshot, { op: 'undo' }).next.world.here, 'garden');
  const before = snapshot.world.creation;
  const tinted = plan(snapshot, commandSchema.parse({ op: 'compose', look: { coat: '#1122cc' } })).next;
  const next = plan(tinted, commandSchema.parse({ op: 'compose', look: { wings: '#bbaaff' } })).next;
  assert.deepEqual(next.world.creation.resident.look, { coat: '#1122cc', wings: '#bbaaff' });
  assert.deepEqual(next.world.creation.places, before.places);
  assert.equal(plan(next, { op: 'compose', look: null }).next.world.creation.resident.look, undefined);
  assert.equal(plan(next, { op: 'undo' }).next.world.creation.resident.look.coat, '#1122cc');
  assert.throws(() => plan(kit, { op: 'compose', look: { coat: '#000000' } }), /源稿/);
});

test('task signals and temporary gestures respect permissions and never claim the next gesture', async () => {
  const desktop = new Desktop(db(), newBook());
  const signal = { method: 'activity', state: 'coding' };
  await assert.rejects(call(desktop, signal, { ...editor, play: false }), /FORBIDDEN/);
  assert.equal((await call(desktop, { ...signal, text: 'personal data' })).error, 'INVALID_REQUEST');
  assert.equal((await call(desktop, signal)).status, 'temporary');
  const request = async (action) => act(desktop, { op: 'perform', actor: 'resident', action }, 'cue-' + action);
  await request('read');
  const first = desktop.snapshot().performance;
  await request('spin');
  desktop.finishPerformance(first);
  assert.equal(desktop.snapshot().performance.action, 'spin');
  desktop.finishPerformance(desktop.snapshot().performance);
  assert.equal(desktop.snapshot().performance, undefined);
  assert.equal(desktop.snapshot().book.revision, 0);
  assert.equal(desktop.snapshot().book.notes.length, 0);
});

test('approved memory is shared across permitted clients only, never through observation or a pending draft', async () => {
  const store = db();
  const desktop = await Desktop.open(store);
  const writer = { name: 'writer', play: false, edit: false, memory: true };
  const reader = { ...writer, name: 'reader' };
  const query = { method: 'recall', query: '看书' };
  const command = { op: 'remember', text: '喜欢晚上看书' };
  await assert.rejects(act(desktop, command, 'denied', 0, editor), /FORBIDDEN/);
  assert.equal((await act(desktop, command, 'prefer', 0, writer)).status, 'pending');
  assert.deepEqual((await call(desktop, query, reader)).notes, []);
  await desktop.accept();
  const reopened = await Desktop.open(store);
  const [note] = (await call(reopened, query, reader)).notes;
  assert.equal(note.text, command.text);
  await assert.rejects(call(reopened, query, editor), /FORBIDDEN/);
  assert.doesNotMatch(JSON.stringify(await call(reopened, { method: 'observe' })), /看书/);
  await reopened.submit({ op: 'forget', id: note.id });
  assert.deepEqual((await call(reopened, query, reader)).notes, []);
});
