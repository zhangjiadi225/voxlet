import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { inventory, recolor } from '../../skills/voxlet-craft/scripts/revise/palette.mjs';
import { differences } from '../../skills/voxlet-craft/scripts/revise/project.mjs';
import { inspectSpace } from '../../skills/voxlet-craft/scripts/revise/space.mjs';
import { compareFrames, keyFrames, motionEvidence } from '../../skills/voxlet-craft/scripts/revise/motion.mjs';
import { checkChanges, motionSummary, oldActions } from '../../skills/voxlet-craft/scripts/revise/report.mjs';

function drawing() {
  return {
    parts: { cloth: {}, border: { locked: ['color'] } },
    actions: { wave: { beats_ms: [0, 125, 600] } },
    representations: {
      front: {
        kind: 'pixels',
        palette: { aa: '#4568', ab: '#abcdef', '!!': '#112233' },
        layers: [
          { part: 'cloth', frames: [['aaab..'], ['abaa!!']], keys: { wave: [{ frame: 1, hidden: true }] } },
          { part: 'border', frames: [['aa..']] },
        ],
      },
    },
  };
}

test('recolor only changes a private palette entry when no other layer uses the key', () => {
  const source = drawing();
  const { result } = recolor(source, 'front', { cloth: { ab: '#667788' } });
  assert.deepEqual(differences(source, result), ['/representations/front/palette/ab']);
  assert.equal(source.representations.front.palette.ab, '#abcdef');
});

test('a protected layer keeps its shared glyph, even for hidden drawings and multibyte keys', () => {
  const source = drawing();
  const art = source.representations.front;
  assert.deepEqual(inventory(art).colors.aa, ['#4568', 'cloth', 'border']);
  const { result, changes } = recolor(source, 'front', { cloth: { aa: '#7898' } });
  const key = changes[0].target;
  assert.equal(key.length, 2);
  assert.ok(!Object.hasOwn(art.palette, key));
  const { layers, palette } = result.representations.front;
  assert.deepEqual(layers[0].frames, [[key + 'ab..'], ['ab' + key + '!!']]);
  assert.deepEqual(layers[0].keys, art.layers[0].keys);
  assert.deepEqual(layers[1], art.layers[1]);
  assert.deepEqual(palette, { ...art.palette, [key]: '#7898' });
  assert.deepEqual(source, drawing());
});

test('the same edit on all owners preserves their shared key and every drawing', () => {
  const source = drawing();
  source.parts.border.locked = [];
  const { result, changes } = recolor(source, 'front', { cloth: { aa: '#7898' }, border: { aa: '#77889988' } });
  assert.deepEqual(changes[0].parts, ['cloth', 'border']);
  assert.deepEqual(differences(source, result), ['/representations/front/palette/aa']);
  assert.equal(result.representations.front.palette.aa, '#7898');
});

test('blocked edits leave the source intact', () => {
  const source = drawing();
  for (const colors of [{}, { border: { aa: '#7898' } }, { cloth: { aa: '#789' } },
    { cloth: { ab: '#00f', missing: '#fff' } }, { cloth: { ab: '#abcdefff' } }]) {
    assert.throws(() => recolor(source, 'front', colors));
    assert.deepEqual(source, drawing());
  }
  source.representations.front.live = {};
  assert.throws(() => recolor(source, 'front', { cloth: { ab: '#00f' } }), /baked/);
});

test('handoff distinguishes JSON paths with punctuation and treats sequences as units', () => {
  const before = { 'side/arm': { '~': 0 }, keys: [1, 2], removed: true };
  const after = { 'side/arm': { '~': 1 }, keys: [3, 4], extra: true };
  assert.deepEqual(differences(before, after), ['/side~1arm/~0', '/keys', '/removed', '/extra']);
});

function scene(dir = 'stage', id = 'revision') {
  const actors = { left: { asset: 'rig', action: 'hit' }, right: { asset: 'rig', action: 'idle' } };
  return { dir, id, actors: Object.keys(actors), cast: { actors, cameras: [{ id: 'front' }, { id: 'side' }] } };
}

function playback(inspect) {
  return (...args) => {
    const { op, inspection } = JSON.parse(args.at(-1));
    assert.equal(op, 'scene');
    assert.deepEqual(inspection.selection, { by: 'id', actor: 'left' });
    const samples = inspection.times_ms.map(time_ms => {
      const markers = inspection.markers.map(marker => ({ marker, world: [time_ms, 2, marker.anchor ? 3 : 0] }));
      const pose = { actor: 'left', asset: 'rig', requested_clip: 'hit', clip: 'hit', clock_ms: 10 + time_ms, markers };
      const probes = inspect(inspection, time_ms, pose);
      return { time_ms, camera: inspection.views[0], actors: [{ actor: 'right' }, pose], probes };
    });
    return { scene_id: 'revision', selected: 'left', samples };
  };
}

test('space combines selected source chains and independent key times with the correct placed instance', () => {
  const nodes = {
    arm: { axis: [0, 1, 0], anchors: {}, patches: {} },
    hand: { anchors: { grip: [1, 0, 0] }, patches: { pad: {} } },
  };
  const hit = { beats_ms: [0, 100], angles_deg: { arm: [0, 40] },
    representation_tracks: { solid: { hand: { kind: 'trs', keys: [{ ms: 75, translation: [1, 0, 0] }] } } } };
  const source = { parts: { arm: { limits_deg: [0, 90] }, hand: { parent: 'arm' } },
    representations: { solid: { kind: 'surface', nodes } }, actions: { hit } };
  const project = { source, summary: { rep: 'solid' } };
  const request = { parts: ['hand'], actions: ['hit'] };
  const local = inspectSpace(null, project, null, request);
  assert.equal(local.rig.arm.rotation_dof, 1);
  assert.equal(local.keys.hit.tracks.arm.keys[1].deg, 40);
  assert.equal(local.keys.hit.tracks.hand.keys[0].ms, 75);
  assert.equal(local.world, undefined);
  assert.throws(() => inspectSpace(null, project, scene(), request), /actor/);
  const run = playback(({ probes }) => Object.fromEntries(Object.entries(probes).map(([name, p]) =>
    [name, p.subject.patch ? { status: 'unknown', reason: 'hidden' } : { span: [1, p.axis.indexOf(1) + 2] }])));
  const placed = { ...request, actor: 'left', times_ms: [50, 0, 50], patches: [{ part: 'hand', patch: 'pad' }] };
  const { world } = inspectSpace(run, project, scene(), placed);
  assert.deepEqual(world.samples.map(s => s.clock_ms), [10, 60]);
  const hand = world.samples[1].parts.hand;
  assert.deepEqual(hand.pivot, [50, 2, 0]);
  assert.deepEqual(hand.anchors.grip, [50, 2, 3]);
  assert.deepEqual(hand.bounds.size, [1, 2, 3]);
  assert.equal(hand.patches.pad.status, 'unknown');
  assert.throws(() => inspectSpace(run, project, scene('stage', 'stale'), placed), /Mismatched/);
});

test('distance windows share one timeline across cameras and preserve unknown or wrong-clip evidence', () => {
  const pair = { first: { part: 'tool', anchor: 'tip' }, second: { actor: 'right', part: 'target' } };
  const request = { actor: 'left', times_ms: [100, 0], distances: {
    grip: { ...pair, max: 0.5 }, impact: { ...pair, max: 0.5, times_ms: [50] },
    release: { ...pair, min: 3, times_ms: [100, 150] },
  } };
  const run = playback((q, t, pose) => {
    assert.deepEqual(q.times_ms, [0, 50, 100, 150]);
    assert.deepEqual(q.views, ['front']);
    assert.equal(q.probes.impact.first.actor, 'left');
    assert.equal(q.probes.impact.second.actor, 'right');
    if (t === 150) pose.clip = 'idle';
    const sample = { units: 'world', distance: t <= 50 ? 0.5 : 2 };
    return { grip: t ? { status: 'unknown' } : sample, impact: sample, release: sample };
  });
  const motion = motionEvidence(run, scene(), request, {});
  assert.equal(keyFrames(motion).length, 4);
  assert.deepEqual(motion.distances.map(d => d.samples.map(s => s.status)),
    [['pass', 'unknown'], ['pass'], ['fail', 'unknown']]);
  assert.deepEqual(motionSummary(motion).unexpected, [150]);
  assert.throws(() => motionEvidence(run, scene(), { ...request, compare: { missing: [0] } }, {}), /original/);
});

test('old action previews compare the same actor and view, leaving the original directory untouched', t => {
  const root = mkdtempSync(join(tmpdir(), 'revise-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const out = join(root, 'out'), base = scene(join(root, 'base'), 'old'), current = scene(join(root, 'new'));
  for (const path of [out, base.dir, current.dir]) mkdirSync(path);
  const files = ['cast.json', 'locations.json', 'scene.vxc'];
  for (const name of files) writeFileSync(join(base.dir, name), name);
  base.cast.cameras[1].yaw_rad = 1;
  const run = (...args) => {
    const dir = args[2], query = JSON.parse(args.at(-1));
    assert.equal(query.actor, 'left');
    assert.equal(query.action, 'idle');
    assert.equal(query.camera, 'front');
    const original = dir !== current.dir;
    if (original) assert.equal(readFileSync(join(dir, 'scene.vxc'), 'utf8'), 'scene.vxc');
    const path = query.time_ms + '.png';
    writeFileSync(join(dir, path), original || !query.time_ms ? 'same' : 'changed');
    return { time_ms: query.time_ms, revision: original ? 'old' : 'revision', image: { path } };
  };
  const motion = { actor: 'left', cameras: ['front', 'side'], compare: [{ action: 'idle', times_ms: [0, 10] }], oldFrames: [] };
  compareFrames(run, out, base, current, motion, { idle: 'same' }, () => {});
  assert.deepEqual(motion.oldFrames.map(f => f.status), ['same', 'unmatched', 'changed', 'unmatched']);
  assert.deepEqual(readdirSync(base.dir).sort(), files);
  assert.equal(readFileSync(join(out, motion.oldFrames[2].base), 'utf8'), 'same');
});

test('separate old problems, new failures and changed rules from action definition changes', () => {
  const project = (checks, tolerance) => ({ summary: { checks }, policy: { rules: { limit: { tolerance } } } });
  const before = project({ known: 'fail', new: 'pass', gap: 'unknown', missing: 'pass', limit: 'fail' }, 1);
  const after = project({ known: 'fail', new: 'fail', gap: 'unknown', limit: 'pass' }, 2);
  assert.deepEqual(checkChanges(before, after).map(c => c.change),
    ['existing', 'new failure', 'existing', 'removed', 'rule changed']);
  assert.deepEqual(oldActions({ actions: { idle: {}, walk: {}, run: {} } },
    { actions: { idle: {}, walk: { looped: true }, new: {} } }), { idle: 'same', walk: 'changed', run: 'removed' });
});
