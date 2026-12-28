import assert from 'node:assert/strict';
import test from 'node:test';
import { readFileSync } from 'node:fs';
import { timingCurve } from '../src/features/inspector/curves.ts';
import { channels, changeTrack, arc, retime } from '../src/features/motion/tracks.ts';

const source = {
  schema_version: 5, parts: { tip: {}, fixed: { locked: ['motion'] } },
  representations: { flat: { kind: 'cards' }, surface: { kind: 'surface' } },
  actions: { show: { beats_ms: [0, 50, 100], angles_deg: { tip: [0, 20, 0], fixed: [0, 5, 0] } } },
};

test('editing a beat column keeps other columns, locks, beats and the original intact', () => {
  const list = channels(source);
  assert.deepEqual(list.map(c => c.part), ['tip']);
  const copy = changeTrack(source, list[0], t => { t.keys[1].ease = 'ease_in'; });
  assert.deepEqual(copy.actions.show.angles_deg, { fixed: [0, 5, 0] });
  assert.deepEqual(copy.actions.show.tracks.tip.keys[1], { ms: 50, deg: 20, ease: 'ease_in' });
  assert.deepEqual(source.actions.show.angles_deg.tip, [0, 20, 0]);
  assert.deepEqual(timingCurve(channels(copy)[0].track.keys[1].ease), { p1x: .42, p1y: 0, p2x: 1, p2y: 1 });
  assert.deepEqual(copy.actions.show.beats_ms, [0, 50, 100]);
});

test('a retime fits the track between holds and refuses collapsed keys atomically', () => {
  const { track } = channels(source)[0];
  assert.equal(retime(track, 3, 4), false);
  assert.deepEqual(track.keys.map(k => k.ms), [0, 50, 100]);
  assert.equal(retime(track, 10, 80), true);
  assert.deepEqual(track.keys.map(k => k.ms), [0, 10, 45, 80, 100]);
  assert.deepEqual(track.keys.map(k => k.deg), [0, 0, 20, 0, 0]);
});

test('editing a local cubic path preserves neighbouring poses and the pinned study', () => {
  const study = JSON.parse(readFileSync(new URL('../../../examples/styles/hibit-3d/entity.json', import.meta.url)));
  const ch = channels(study).find(c => c.part === 'easel');
  const original = structuredClone(ch.track);
  const copy = changeTrack(study, ch, t => {
    t.keys[1].path = arc(t.keys[0], t.keys[1]);
    assert.equal(retime(t, 200, 19500), true);
  });
  const next = copy.actions.idle.representation_tracks.solid;
  assert.deepEqual(ch.track, original);
  assert.deepEqual(next.paintbrush, study.actions.idle.representation_tracks.solid.paintbrush);
  assert.equal(next.easel.keys[2].path.controls.length, 2);
  assert.equal(next.easel.keys.at(-1).ms, 21000);
  assert.equal(next.easel.keys.at(-1).path, undefined);
});

test('malformed control points cannot reach the dialog before validation', () => {
  const pose = { ms: 0, translation: [1, 0, 0] };
  const track = { kind: 'trs', keys: [pose, { ...pose, ms: 100, path: { controls: [null] } }] };
  const actions = { show: { representation_tracks: { surface: { tip: track } } } };
  assert.deepEqual(channels({ ...source, actions }), []);
});
