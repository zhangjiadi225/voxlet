import assert from 'node:assert/strict';
import test from 'node:test';
import { recordedMetadata } from '../src/features/videoCompare/metadata.ts';

const example = {
  sourceUrl: 'source.mp4', particleUrl: 'output.mp4', reconstructedUrl: 'linear.mp4',
  fps: 24, resolution: '800×600', psnrDb: 99, particlesPerFrame: 800,
};

test('only the recorded pair can show the particle measurements', () => {
  const recorded = recordedMetadata(example, 'source.mp4', 'output.mp4');
  assert.equal(recorded.quality, 'PSNR 99.0 dB');
  assert.equal(recorded.particlesPerFrame, 800);
  assert.deepEqual(recordedMetadata(example, 'source.mp4', 'linear.mp4'), { fps: 24, resolution: '800×600' });
  assert.deepEqual(recordedMetadata(example, 'blob:new', 'output.mp4'), {});
  assert.deepEqual(recordedMetadata(example, 'source.mp4', 'blob:new'), {});
  assert.deepEqual(recordedMetadata(example, 'new-embed', 'output.mp4'), {});
});

test('absent fields remain unknown and quality measurements are independent', () => {
  assert.deepEqual(recordedMetadata(undefined, '', ''), {});
  const recorded = recordedMetadata({ particleUrl: 'clip', fps: 0, ssim: 0.825 }, '', 'clip');
  assert.equal(recorded.fps, undefined);
  assert.equal(recorded.resolution, undefined);
  assert.equal(recorded.quality, 'SSIM 0.8250');
});
