import assert from 'node:assert/strict';
import { test } from 'node:test';
import { editRequests } from '../src/features/recolor/requests.ts';
import {
  beatAt, sampledBeats, swatches, colorChanges, colorHits, rejection,
} from '../src/features/recolor/colors.ts';

const info = {
  rep: 'front', action: 'run', part: 'scarf', locked: ['shape'], units: 'canvas_px',
  palette: [
    { glyph: 'aa', rgba: [245, 32, 14, 144] },
    { glyph: 'ab', rgba: [245, 32, 14, 144] },
    { glyph: 'ac', rgba: [245, 32, 14, 255] },
    { glyph: 'ad', rgba: [19, 77, 112, 144] },
  ],
  beats: [
    { beat: 0, time_ms: 0, sampled_beat: 0, source_frame: 0, hits: { aa: 7, ab: 5, ac: 4 } },
    { beat: 1, time_ms: 90, sampled_beat: 1, source_frame: 1, hits: { ac: 5 } },
    { beat: 2, time_ms: 230, sampled_beat: 2, source_frame: 0, hits: { ab: 2 } },
    { beat: 3, time_ms: 400, sampled_beat: 0, source_frame: 0, hits: { aa: 7, ab: 5, ac: 4 } },
  ],
};
const from = '#f5200e90';

test('counts follow visible source contributions with identical RGBA, independent of repeated drawings', () => {
  assert.deepEqual(swatches(info), [from, '#f5200eff']);
  assert.deepEqual(swatches(info, 1), ['#f5200eff', from]);
  assert.deepEqual(colorHits(info, from).map(b => b.pixels), [12, 0, 2]);
  assert.deepEqual(colorHits(info, '#f5200eff').map(b => b.pixels), [4, 5, 0]);
});

test('the seam shares beat zero, while a non-looping clip holds the last pose', () => {
  assert.deepEqual(sampledBeats(info).map(b => b.beat), [0, 1, 2]);
  assert.deepEqual([0, 89, 90, 229, 230, 399, 400, 1201].map(t => beatAt(info, t)), [0, 0, 1, 1, 2, 2, 0, 0]);
  const once = { ...info, beats: info.beats.slice(0, 3) };
  assert.equal(beatAt(once, 411), 2);
  assert.equal(beatAt({ ...info, beats: [info.beats[0]] }, 0), 0);
});

test('a multibeat edit reuses existing paint or allocates one fixed-width key, preserving source alpha', () => {
  const [{ rep, ops }] = colorChanges(info, from, '#FFFFFF', [2, 0, 2]);
  assert.equal(rep, 'front');
  assert.deepEqual(ops.map(o => [o.from, o.beat, o.glyph, o.color]), [
    ['aa', 0, '00', '#ffffff90'], ['ab', 0, '00', undefined], ['ab', 2, '00', undefined],
  ]);
  assert.ok(ops.every(o => o.action === 'run' && o.part === 'scarf' && o.op === 'recolor_visible'));
  const [reuse] = colorChanges(info, from, '#134d70', [2]);
  assert.deepEqual(reuse.ops, [{ op: 'recolor_visible', part: 'scarf', action: 'run', beat: 2, from: 'ab', glyph: 'ad' }]);
});

test('a locked, empty, hidden, stale, ambiguous or invalid selection cannot be partially applied', () => {
  for (const beats of [[], [1], [0, 1], [3], [0, 999]]) {
    assert.throws(() => colorChanges(info, from, '#ff0000', beats), /visible match/);
  }
  assert.throws(() => colorChanges(info, from, '#f5200e', [0]), /different/);
  assert.throws(() => colorChanges(info, '#010203ff', '#ffffff', [0]), /visible match/);
  assert.throws(() => colorChanges(info, from, '#00000000', [0]), /Invalid/);
  assert.throws(() => colorChanges({ ...info, locked: ['color'] }, from, '#ffffff', [0]), /locked/);
});

test('a full one-byte palette keeps the original row width and can still reuse its keys', () => {
  const palette = Array.from({ length: 94 }, (_, i) => ({
    glyph: String.fromCharCode(i + 33), rgba: [i, 0, 0, 255],
  })).filter(s => s.glyph !== '.');
  const all = { ...info, palette, beats: [{ ...info.beats[0], hits: { '!': 1 } }] };
  assert.throws(() => colorChanges(all, '#000000ff', '#ffffff', [0]), /Palette full/);
  assert.equal(colorChanges(all, '#000000ff', '#010000', [0])[0].ops[0].glyph, '"');
});

test('a rejected trial retains the specific policy evidence or missing coverage', () => {
  const after = { checks: { color: { status: 'pass' },
    seam: { status: 'fail', code: 'motion', evidence: { failures: ['final pose differs from rest'] } } } };
  assert.deepEqual(rejection({ after, tracks: [] }), { key: 'seam', message: 'final pose differs from rest' });
  assert.deepEqual(rejection({ tracks: [{ action: 'run', uncovered: ['hood'] }] }), { key: 'run', message: 'hood' });
});

test('a slow trial can finish after rapid changes without painting stale results or queuing obsolete colors', () => {
  const posted = [], shown = [];
  const worker = { postMessage: message => posted.push(message) };
  const send = editRequests(worker);
  const request = to => send({ op: 'preview', to }, ({ id }) => shown.push(id));
  const reply = id => worker.onmessage({ data: { id, kind: 'preview' } });
  const cancel = request('blue');
  cancel();
  request('green')();
  request('red')();
  request('orange');
  assert.equal(posted.length, 1);
  reply(1);
  assert.deepEqual(posted.map(m => m.step.to), ['blue', 'orange']);
  reply(1);
  assert.deepEqual(shown, []);
  reply(2);
  assert.deepEqual(shown, [2]);
});
