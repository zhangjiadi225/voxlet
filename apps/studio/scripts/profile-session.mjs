// Optional headless benchmark. Prepare inputs once, then measure each replay in
// a fresh process. Includes decoding the recording, excludes WASM startup and I/O.
// Use --compare to replay the same bytes with and without intermediate pictures.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { cpus } from 'node:os';
import { fileURLToPath } from 'node:url';
import {
  authorEntity, createVoxletSessionPlayer, recordVoxletSession, voxletFrameTimes, voxletSessionSourceId,
} from '@voxlet/web/runtime';
import { hinge } from '../tests/wasm/fixtures/hinge.mjs';
import * as mod from '../wasm/voxlet_ffi.js';

mod.initSync({ module: readFileSync(new URL('../wasm/voxlet_ffi_bg.wasm', import.meta.url)) });
const duration = 12_000;
const samples = voxletFrameTimes(duration, 30);
const percentile = (values, p) => values.toSorted((a, b) => a - b)[Math.ceil(p * values.length) - 1];

async function prepare(count) {
  const ids = Array.from({ length: count }, (_, i) => 'actor' + i);
  const x = i => (i - (count - 1) / 2) * 4;
  const actors = Object.fromEntries(ids.map((id, i) => [id, { asset: 'base', action: 'swing', position: [x(i), 0, 0] }]));
  const cast = { id: 'replay', assets: { base: { directory: 'base', rep: 'front' } }, actors };
  const source = authorEntity(mod, { op: 'scene', sources: { base: hinge(true) }, cast }).files.get('scene.vxc');
  const packets = [{ cmd: 'setPaused', paused: true }, ...ids.map(actor_id => ({
    cmd: 'setClipMarkers', actor_id, clip_id: 'swing', markers: [{ name: 'beat', time_ms: 100 }],
  }))];
  const sourceId = await voxletSessionSourceId(source, packets);
  const engine = mod.WasmVoxletEngine.createHeadless();
  try {
    const session = recordVoxletSession(load(engine, source, packets), sourceId);
    const result = session.controller.act(session.controller.observeActors().cursor, ids.flatMap((actor_id, i) => [
      { cmd: 'setActorTransform', actor_id, position: [x(i) + 3, 0, 0], yaw: 0, duration_ms: 480 },
      { cmd: 'playActorSequence', actor_id, clips: Array(42).fill('swing'), priority: 1 },
    ]));
    assert.equal(result.complete, true, JSON.stringify(result));
    // Simulate at 40 Hz. Two out of three output frames fall between input steps.
    for (let time = 25; time <= duration; time += 25) {
      session.stepObserved(25);
      if (time !== 4000 && time !== 4200) continue;
      for (const id of ids) {
        const edit = spec => {
          const ack = session.edit(id, spec);
          assert.equal(ack.ok, true, JSON.stringify(ack));
        };
        if (time === 4000) {
          edit({ cmd: 'setActorPoseLayers', layers: [{ root_bone_id: 'bar', clip_id: 'swing', weight: 0.75 }] });
          edit({ cmd: 'setActorJointSprings', joints: [{
            bone_id: 'bar', axis: [0, 0, 2], rest_deg: 0, initial_deg: 20,
            max_deg: 30, frequency_hz: 2, damping_ratio: 0.35,
          }] });
        }
        edit({ cmd: 'setLayerFrame', part: 'tip', frame: time === 4000 ? 1 : null });
      }
      session.stepObserved(0);
    }
    return JSON.stringify({
      source: Buffer.from(source).toString('base64'), packets, recording: JSON.stringify(session.finish()), count,
    });
  } finally {
    engine.free();
  }
}

function load(engine, source, packets) {
  engine.loadVxc(source);
  for (const packet of packets) engine.sendPacket(JSON.stringify(packet));
  return engine;
}

async function measure({ source, packets, recording, count }, pictures) {
  const bytes = Buffer.from(source, 'base64');
  const sourceId = await voxletSessionSourceId(bytes, packets);
  const start = performance.now();
  const engine = mod.WasmVoxletEngine.createHeadless();
  try {
    if (pictures === 'all') engine.advanceSession = undefined;
    else assert.equal(typeof engine.advanceSession, 'function', 'Build the matching Studio WASM first');
    const player = createVoxletSessionPlayer(() => load(engine, bytes, packets), sourceId, JSON.parse(recording));
    const opened = performance.now();
    const hot = [];
    let first, markers = 0;
    for (const { time } of samples) {
      const before = performance.now();
      const { frame, events } = player.seek(time);
      const end = performance.now();
      if (time) hot.push(end - before);
      else first = end;
      assert.equal(frame?.timeMs, time);
      assert.equal(frame.headless, true);
      assert.equal(frame.actors.length, count);
      assert.ok(frame.actors.every(actor => actor.bones.length === 2));
      markers += events.filter(e => e.event === 'clipMarker' && e.name === 'beat').length;
    }
    const output = performance.now();
    assert.equal(player.seek(duration).frame.timeMs, duration);
    const complete = performance.now();
    assert.equal(markers, 40 * count);
    const before = performance.now();
    const rewind = player.seek(4000);
    const rewindMs = performance.now() - before;
    assert.equal(rewind.frame.timeMs, 4000);
    return { pictures, metrics: {
      count, frames: samples.length, markers, sourceBytes: bytes.byteLength, recordBytes: Buffer.byteLength(recording),
      loadMs: opened - start, firstMs: first - start, hotP50Ms: percentile(hot, 0.5), hotP95Ms: percentile(hot, 0.95),
      output360Ms: output - start, totalMs: complete - start, rewindMs, peakMiB: process.resourceUsage().maxRSS / 1024,
    } };
  } finally {
    engine.free();
  }
}

if (process.argv[2] === '--measure') {
  console.log(JSON.stringify(await measure(JSON.parse(readFileSync(0, 'utf8')), process.argv[3])));
} else {
  const inputs = { 1: await prepare(1), 4: await prepare(4) };
  const results = [];
  const modes = process.argv.includes('--compare') ? ['sampled', 'all'] : ['sampled'];
  for (let i = 0; i < 5; i++) {
    for (const count of i % 2 ? [4, 1] : [1, 4]) {
      for (const mode of i % 2 ? modes.toReversed() : modes) {
        const args = [fileURLToPath(import.meta.url), '--measure', mode];
        const raw = execFileSync(process.execPath, args, { input: inputs[count] });
        results.push(JSON.parse(raw.toString()));
      }
    }
  }
  const medians = [1, 4].flatMap(count => modes.map(pictures => {
    const rows = results.filter(r => r.pictures === pictures && r.metrics.count === count).map(r => r.metrics);
    const metrics = Object.fromEntries(Object.keys(rows[0]).map(key => [key, percentile(rows.map(r => r[key]), 0.5)]));
    return { pictures, ...metrics };
  }));
  const host = { cpu: cpus()[0]?.model, node: process.version, os: process.platform, arch: process.arch };
  console.log(JSON.stringify({ host, medians, results }, null, 2));
}
