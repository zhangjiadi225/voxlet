import assert from 'node:assert/strict';
import { test } from 'node:test';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { sources } from './benchmark.mjs';
import { enlargement } from '../../../skills/voxlet-craft/scripts/figure/flat/index.mjs';
import { score } from '../../../skills/voxlet-craft/scripts/figure/flat/plan.mjs';
import { meshStrain } from '../../../skills/voxlet-craft/scripts/figure/flat/strain.mjs';
import {
  ornamentPlan,
  probeOrnaments,
  restraint,
} from '../../../skills/voxlet-craft/scripts/figure/flat/ornaments.mjs';

test('a single tilted ellipse is not assumed circular and a bowed centerline counts separately', () => {
  const marks = [],
    shape = { center: [120, 200], size: [30, 10], angle: Math.PI / 3, long: true };
  const inspect = probeOrnaments([shape], { center: 110, H: 360 }, marks);
  const out = marks.map(({ point: [x, y] }) => [31 - y * 1.5, 3 + x * 1.5]);
  assert.ok(inspect(out).ornament_rms < 1e-10);
  assert.ok(inspect(out).ornament_bow < 1e-10);
  assert.ok(inspect(out.map(([x, y]) => [x, y * 2])).ornament_rms > 0.66);
  out[4][0] += 12;
  assert.ok(inspect(out).ornament_bow > 0.01);
  const cfg = { long: 90, round: 30, hold: 0.5 };
  assert.equal(restraint([shape], cfg, 120, 200, 4, 200, 0.75).scale, 0.75);
  assert.equal(restraint([shape], cfg, 120, 200, 4, 180, 0.75).scale, 1);
  assert.equal(restraint([shape], cfg, 40, 210, 4, 180, 0.75).lock, 0);
});

test('the membrane uses both stretches, ignores empty area and allows rigid rotation', () => {
  const positions = [
      [0, 0],
      [1, 0],
      [0, 1],
    ],
    mesh = { positions, triangles: [[0, 1, 2]] };
  const sample = (pts, stretch, ink = 1) =>
    meshStrain(
      mesh,
      { deformation: [{ stretch }], positions: pts },
      { bounds: [0, 0, 1, 1], cells: [[[ink]]] },
      { jaw: 0.1, base: 1, foot: 0.1 },
    );
  assert.deepEqual(
    sample(
      [
        [4, 4],
        [4, 6],
        [2, 4],
      ],
      [2, 2],
    ),
    { shear: 0, distortion: 0 },
  );
  assert.ok(
    sample(
      [
        [0, 0],
        [1, 0],
        [0, 3],
      ],
      [1, 3],
    ).distortion > 1,
  );
  assert.ok(
    sample(
      [
        [0, 0],
        [1, 0],
        [1, 1],
      ],
      [0.618, 1.618],
    ).shear > 0.7,
  );
  assert.equal(sample(positions, [1, 1], 0), null);
});

test('enlargement fits inside a verified shortenable trunk and never borrows an unverified shoe', () => {
  const m = {
    evidence: { foreground: 'alpha' },
    eye_gap: 38,
    detail: { grid: { cells: [[], []] } },
    layers: [{}],
  };
  const g = { jaw: 110, H: 300, h: 100, base: 310, foot: 26, requested: 140, achieved: 118, clipped: true };
  const more = enlargement(m, g);
  assert.equal(more.achieved, 134);
  assert.equal(more.clipped, true);
  assert.equal(enlargement(m, { ...g, foot: 10 }), null);
  assert.equal(enlargement({ ...m, eye_gap: 12 }, g), null);
  assert.equal(enlargement({ ...m, layers: [{}, {}] }, g), null);
  assert.equal(enlargement({ ...m, evidence: { foreground: 'flat_border' } }, g), null);
  assert.equal(ornamentPlan(m, { ...g, achieved: 80 }), null);
});

test('a changed, absent or differently located deck below the stance cannot win a trial', () => {
  const m = {
    sole: 200,
    crown: 0,
    chin: [40, 100],
    eye_gap: 30,
    eyes: [
      [25, 82],
      [55, 82],
    ],
    reasons: [],
    evidence: { feet: { source: 'raised_platform', platform: { digest: 'q' }, widths: [10, 10] } },
  };
  const compare = (observation) =>
    score(m, { top: 0.5, H: 200, achieved: 100, h: 100, center: 40.5 }, { loss: 0 }, observation);
  assert.equal(compare(m).loss, 0);
  for (const change of [{ platform: { digest: 'x' } }, { platform: {} }, { source: 'outer' }]) {
    const changed = structuredClone(m);
    Object.assign(changed.evidence.feet, change);
    assert.equal(compare(changed).loss, null);
    assert.deepEqual(compare(changed).reasons, ['changed_platform']);
  }
  assert.equal(compare({ ...m, sole: 201 }).loss, null);
});

test('batch enumeration ignores labels and refuses ambiguous working directories', (t) => {
  const folder = mkdtempSync(join(tmpdir(), 'voxlet-inputs-'));
  t.after(() => rmSync(folder, { recursive: true, force: true }));
  for (const name of ['b.GLB', 'labels.json', 'a.png']) writeFileSync(join(folder, name), '');
  assert.deepEqual(
    sources(folder).map((s) => s.id),
    ['a', 'b'],
  );
  writeFileSync(join(folder, 'A.glb'), '');
  assert.throws(() => sources(folder), /distinct/);
});
