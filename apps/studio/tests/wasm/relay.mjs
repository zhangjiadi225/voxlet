import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { compileRelay, decide, mountRelay, PERIOD } from '../../../../packages/web/examples/agent-runtime/relay.mjs';
import { verifySessionSource } from '../../src/features/projects/sessionPerformance.ts';
import * as wasm from '../../wasm/voxlet_ffi.js';

wasm.initSync({ module: readFileSync(new URL('../../wasm/voxlet_ffi_bg.wasm', import.meta.url)) });

// One colored square per cell exercises the example's actual planner, compiler
// and two-seat code without a browser image decoder or an interactive view.
function sheet() {
  const bytes = Buffer.alloc(4 * 16 * 16 * 4);
  for (let frame = 0; frame < 4; frame++) {
    for (let y = 2; y < 14; y++) for (let x = 3; x < 13; x++) {
      bytes.writeUInt32BE(0x205aaaff + frame * 0x10000000, 4 * (64 * y + frame * 16 + x));
    }
  }
  return { size: [64, 16], rgba_hex: bytes.toString('hex') };
}

test('the two-seat relay reopens in Studio and replays without asking either policy again', async () => {
  const asset = compileRelay(wasm, sheet());
  const effects = [];
  const module = { WasmVoxletEngine: {
    async createOnCanvas() {
      const engine = wasm.WasmVoxletEngine.createHeadless();
      // Keep real binding checks. Only the renderer can draw effect tracks.
      engine.sendEffectCommand = raw => {
        engine.checkEffectCommand(raw);
        effects.push(JSON.parse(raw));
      };
      return engine;
    },
  } };
  const live = await mountRelay(null, { module, ...asset }, { record: true });
  let replay;
  try {
    const frames = [live.advance(0)];
    for (const sender of [0, 1]) {
      const turn = live.begin(sender);
      for (const i of [1, 0]) decide(turn.tools[i], sender, i, live.rest);
      assert.equal(turn.commit().complete, true);
      for (let time = 0; time < PERIOD; time += 20) {
        if (time === 800) frames.push(live.releaseSpring());
        frames.push(live.advance(20));
      }
    }
    const history = JSON.parse(JSON.stringify(live.finishRecording()));
    assert.equal(history.version, 2);
    assert.equal(effects.length, 2);
    const marks = frames.flatMap(f => f.events).filter(e => e.event === 'clipMarker');
    assert.deepEqual(marks.map(e => [e.actor_id, e.at_ms]), [
      ['hero_sprite', 400], ['hero_sprite', 640], ['relay-right', 2000], ['relay-right', 2240],
    ]);
    await verifySessionSource(wasm, live.bundle, history);
    replay = await live.restart(null, { replay: history });
    const steps = [];
    for (const step of replay.frames) {
      steps.push(step);
      if (steps.length === 2) assert.equal(replay.redraw().frame.timeMs, 20);
    }
    assert.equal(steps.length, frames.length);
    for (const [i, step] of steps.entries()) {
      assert.deepEqual(step.frame.actors, frames[i].frame.actors);
      assert.deepEqual(step.events, frames[i].events);
    }
    assert.deepEqual(effects.slice(2), effects.slice(0, 2));
  } finally {
    replay?.dispose();
    live.dispose();
  }
});
