import assert from 'node:assert/strict';
import { test } from 'node:test';
import { exportDeterministicVideoWebCodecs } from '../src/features/exporter/webVideoRecorder.ts';

async function encode(t, format, durationMs) {
  // Keep the real muxer. Only the browser canvas and codec are stand-ins.
  const frames = [];
  globalThis.document = { createElement: () => ({ getContext: () => ({ fillRect() {}, drawImage() {} }) }) };
  globalThis.VideoFrame = class {
    constructor(_, options) { Object.assign(this, options); }
    close() {}
  };
  globalThis.EncodedVideoChunk = class {
    constructor(frame) { Object.assign(this, frame, { type: 'key', byteLength: 1 }); }
    copyTo(data) { data[0] = 0; }
  };
  globalThis.VideoEncoder = class {
    static async isConfigSupported(config) { return { supported: true, config }; }
    constructor({ output }) { this.output = output; }
    configure() {}
    encode(frame) {
      this.output(new EncodedVideoChunk(frame), { decoderConfig: { description: new Uint8Array([1, 66, 0, 31]) } });
    }
    async flush() {}
    close() {}
  };
  t.after(() => {
    for (const name of ['document', 'VideoFrame', 'EncodedVideoChunk', 'VideoEncoder']) delete globalThis[name];
  });
  const file = await exportDeterministicVideoWebCodecs({
    sourceCanvas: { width: 32, height: 32 }, width: 32, height: 32, format, transparent: false,
    durationMs, fps: 20, renderFrameAt: async time => { frames.push(time); },
  });
  assert.deepEqual(frames, Array.from({ length: Math.ceil(durationMs / 50) }, (_, i) => i * 50));
  return Buffer.from(await file.arrayBuffer());
}

test('MP4 preserves a partial final frame in its sample table, including after quantization', async t => {
  const bytes = await encode(t, 'mp4', 760);
  const timescale = bytes.readUInt32BE(bytes.indexOf('mdhd') + 16);
  const run = bytes.indexOf('trun');
  assert.ok(run > 0);
  // Equal sizes and flags in this fixture leave only sample duration in each row.
  assert.equal(bytes.readUIntBE(run + 5, 3), 0x101);
  assert.equal(bytes.readUInt32BE(run + 8), 16);
  const durations = Array.from({ length: 16 }, (_, i) => bytes.readUInt32BE(run + 16 + i * 4) * 1000 / timescale);
  assert.deepEqual(durations, [...Array(15).fill(50), 10]);
});

for (const duration of [760, 2600]) {
  test(`WebM duration includes the entire last sample for ${duration} ms`, async t => {
    const bytes = await encode(t, 'webm', duration);
    const start = bytes.indexOf(Buffer.from([0x44, 0x89, 0x88]));
    assert.ok(start > 0);
    assert.equal(bytes.readDoubleBE(start + 3), duration);
  });
}
