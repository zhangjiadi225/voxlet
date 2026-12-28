import { test } from 'node:test';
import assert from 'node:assert/strict';
import { FrameCadence } from '../dist/frameCadence.js';

test('frame intervals include stalls and exclude incomplete and reset windows', () => {
  const clock = new FrameCadence();
  for (let t = 0; t < 500; t += 20) assert.equal(clock.sample(t), undefined);
  assert.equal(clock.sample(500), 50);
  assert.equal(clock.meanMs, 20);
  assert.equal(clock.sample(1000), 2);
  clock.reset();
  assert.equal(clock.meanMs, null);
  assert.equal(clock.sample(5000), undefined);
  assert.equal(clock.sample(5020), undefined);
});
