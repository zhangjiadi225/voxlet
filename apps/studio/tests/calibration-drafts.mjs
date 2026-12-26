// node --test apps/studio/tests/calibration-drafts.mjs (Node 22.18+)
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { helperCandidate, helperKey, helperRotation } from '../src/features/viewport/calibration/drafts.ts';

test('the preview and draft add the same local rotation to one existing key', () => {
  const view = { locked: true, role: 'fit', fit: {}, reference: {}, yawDeg: 0 };
  const base = [Math.SQRT1_2, 0, 0, Math.SQRT1_2];
  const source = {
    schema_version: 4,
    parts: { helper: {} },
    drivers: { turn: {
      scope: 'view_relative', rep: 'solid', input: { kind: 'view_azimuth_deg' },
      target: { kind: 'bone_trs', part: 'helper' },
      samples: [0, 30].map(input => ({
        input, value: { kind: 'trs', rotation_quat: [...base], translation: [1, 2, 3], scale: [2, 1, 1] },
      })),
    } },
  };
  const original = structuredClone(source);
  const project = { source, clip: 'turn_live' };
  const key = helperKey(source, 'turn', view.yawDeg);
  assert.deepEqual(helperRotation(key.rotation_quat, 0), base);
  const preview = helperRotation(key.rotation_quat, 30);
  const c = Math.SQRT1_2 * Math.cos(Math.PI / 12);
  const s = Math.SQRT1_2 * Math.sin(Math.PI / 12);
  assert.deepEqual(preview, [c, -s, s, c]);
  const draft = helperCandidate(project, view, 'turn', 30);
  const expected = structuredClone(original);
  expected.drivers.turn.samples[0].value.rotation_quat = preview;
  assert.deepEqual(draft, expected);
  assert.deepEqual(source, original);
  assert.throws(() => helperCandidate(project, { ...view, yawDeg: 15 }, 'turn', 5), /No editable helper/);
  source.parts.helper.locked = ['motion'];
  assert.equal(helperKey(source, 'turn', 0), undefined);
});
