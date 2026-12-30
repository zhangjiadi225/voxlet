import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { test } from 'node:test';
import { VoxletEffects } from '@voxlet/web/runtime';
import { actions } from '../src/art/visitor/actions.ts';
import { strideAt, height } from '../src/art/visitor/pace.ts';
import { length } from '../src/art/visitor/timing.ts';
import { accents } from '../src/art/visitor/accents.ts';
import { withDepthLoad } from '../src/art/visitor/webkit.ts';

const STRIDE = 16;

const landmarks = {
  face: { x: 500, y: 360 },
  hip: { x: 500, y: 640 },
  shoulder: { x: 500, y: 480 },
  hand: { x: 420, y: 520 },
  lamp: { x: 700, y: 560 },
  left: { x: 460, y: 880 },
  right: { x: 540, y: 880 },
};

function assertValidBatch(fx) {
  const data = fx.packed();
  assert.equal(data.length, fx.count * STRIDE);
  for (let i = 0; i < data.length; i += STRIDE) {
    for (let k = 0; k < STRIDE; k++) assert.ok(Number.isFinite(data[i + k]), `non-finite at ${i + k}`);
    assert.ok(data[i + 6] >= 0 && data[i + 6] <= 1, 'depth out of range');
    assert.ok(data[i + 7] >= 0 && data[i + 7] <= 1, 'inner out of range');
    for (let k = 8; k < 12; k++) assert.ok(data[i + k] >= 0 && data[i + k] <= 1, `rgba out of range at ${i + k}`);
  }
}

test('visitor accents emit ordered GPU effect primitives without Canvas2D across all gestures', () => {
  const fx = new VoxletEffects(1000, 1000);
  const run = (d, t = 0.5, touch = Infinity) => {
    accents(fx, { clip: 'idle', time: 0, phase: 0, carrying: false, ...d }, landmarks, t, touch);
    assertValidBatch(fx);
    return fx.count;
  };

  // Idle: contact shadow + lamp radial glow.
  assert.equal(run({ clip: 'idle' }), 2);
  // Batch clears cleanly between frames.
  assert.equal(run({ clip: 'idle' }), 2);
  // Blow phase past extinction hides lamp glow, leaving only shadow.
  assert.equal(run({ clip: 'blow', phase: 0.9 }), 1);

  // Air (hover / fly / carrying): shadow + lamp + 6 floating stars (3 primitives each).
  const airCount = run({ clip: 'hover' }, 0.3);
  assert.ok(airCount >= 2 + 1);
  assert.ok(run({ clip: 'fly' }, 0.3) >= 2 + 1);
  assert.ok(run({ clip: 'idle', carrying: true }, 0.3) >= 2 + 1);

  // Sleep dream stars appear only past 3600 ms.
  assert.equal(run({ clip: 'sleep', time: 1000 }), 2);
  assert.ok(run({ clip: 'sleep', time: 5000 }, 0.5) > 2);

  // Perch / swing add the 64-segment ledge highlight beam.
  assert.equal(run({ clip: 'perch' }), 2 + 64);
  assert.equal(run({ clip: 'swing' }), 2 + 64);

  // Read notebook handles both positive and negative flipping-page widths safely.
  const readPos = run({ clip: 'read', phase: 0.5, time: 0 }); // cos(0) = 1
  const readNeg = run({ clip: 'read', phase: 0.5, time: Math.PI / 0.004 }); // cos(pi) = -1
  const readZero = run({ clip: 'read', phase: 0.5, time: Math.PI / 2 / 0.004 }); // cos(pi/2) = 0
  assert.equal(readPos, readNeg);
  assert.equal(readPos, readZero + 1);

  // Reach adds one star beside the hand; touch arc star appears only for 0 <= touch < 1.1.
  assert.equal(run({ clip: 'reach' }, 0.2), 2 + 3);
  assert.equal(fx.packed()[3 * STRIDE + 12], 7, 'solid four-point star between the two soft halos');
  assert.equal(run({ clip: 'idle' }, 0.2, 0.5), 2 + 3);
  assert.equal(run({ clip: 'idle' }, 0.2, 1.1), 2);
  assert.equal(run({ clip: 'idle' }, 0.2, -0.1), 2);

  // Celebrate / spin / jump emit 17 bursting stars mid-phase.
  for (const clip of ['celebrate', 'spin', 'jump']) {
    assert.equal(run({ clip, phase: 0.1 }), 2);
    assert.ok(run({ clip, phase: 0.6 }) > 2 + 17);
  }
});

test('WebKit loads only the visitor accumulation depth and restores the encoder on failure', () => {
  const beginRenderPass = function (pass) {
    assert.equal(this, encoder);
    return pass;
  };
  const encoder = { beginRenderPass };
  const depth = { depthReadOnly: true, view: {} };
  const pass = { label: 'voxlet-surfel-ewa-accum-pass', depthStencilAttachment: depth };
  assert.throws(
    () =>
      withDepthLoad(encoder, () => {
        const other = { ...pass, label: 'other' };
        assert.equal(encoder.beginRenderPass(other), other);
        const changed = encoder.beginRenderPass(pass).depthStencilAttachment;
        assert.equal(changed.view, depth.view);
        assert.equal(changed.depthReadOnly, false);
        assert.equal(changed.depthLoadOp, 'load');
        assert.equal(changed.depthStoreOp, 'store');
        assert.equal(depth.depthReadOnly, true);
        throw Error('surface lost');
      }),
    /surface lost/
  );
  assert.equal(encoder.beginRenderPass, beginRenderPass);
});

const binary = new URL('../wasm/voxlet_ffi_bg.wasm', import.meta.url);
// Optional in a source-only checkout. Test the actual packed tracks whenever
// the desktop module used for local playback is present.
test(
  'Starbridge motion, contacts and interruptions on the bundled engine',
  { skip: !existsSync(binary) },
  async (t) => {
    const { default: init, WasmVoxletEngine } = await import('../wasm/voxlet_ffi.js');
    const { configure, Courier } = await import('../src/art/visitor/courier.ts');
    await init({ module_or_path: readFileSync(binary) });
    const engine = WasmVoxletEngine.createHeadless();
    t.after(() => engine.free());
    engine.loadVxc(readFileSync(new URL('../src/art/visitor/starbridge.vxc', import.meta.url)));
    const clips = JSON.parse(engine.getInspectionMetaJson()).actors[0].clips;
    const stage = {
      setRenderLoopPaused() {},
      sendPacket(packet) {
        engine.sendPacket(JSON.stringify(packet));
      },
      sendPackets(batch) {
        batch.forEach(stage.sendPacket);
      },
      stepObserved(dt) {
        engine.stepObserved(dt);
        return null;
      },
    };
    configure(stage);
    const courier = new Courier();
    const pose = () => JSON.parse(engine.getActorPoseJson('baked_mesh', '')).bones;
    const state = () => JSON.parse(engine.getPlaybackTelemetryJson());
    await t.test('every public action resolves, all 75 joints survive an interruption', () => {
      let sequence = 0;
      for (const clip of Object.keys(actions)) {
        if (clip === 'return') continue; // Route uses fly.
        const d = { clip, time: 0, sequence: ++sequence };
        courier.draw(stage, d, 16, false, null, false);
        assert.equal(state().clipId, clip === 'hover' ? 'fly' : clip);
        for (let i = 0; i < 9; i++) courier.draw(stage, d, 40, false, null, false);
        const bones = pose();
        assert.equal(bones.length, 75);
        for (const bone of bones) assert.ok(bone.world.every(Number.isFinite), bone.id);
      }
      for (const id of ['dream', 'idle', 'carry'])
        assert.equal(clips.find((c) => c.id === id)?.loopMode, 'Loop');
    });
    await t.test('uninterrupted walk, run and glance keep the loaded boot planted at full speed', () => {
      for (const id of ['walk', 'run', 'glance']) {
        const walk = id === 'walk';
        for (const direction of [-1, 1]) {
          const name = direction === 1 ? id : id + '_left';
          assert.equal(clips.find((c) => c.id === name)?.durationMs, length[id]);
          const contacts = new Map();
          for (let ms = 900; ms < 2100; ms += 25) {
            const { phase } = strideAt(ms, walk);
            const step = Math.floor(phase * 2);
            const stance = phase - step / 2;
            if (stance < 0.035 || stance > (walk ? 0.46 : 0.15)) continue;
            stage.sendPacket({ cmd: 'seekActorTimeMs', actor_id: 'baked_mesh', clip_id: name, time_ms: ms });
            stage.stepObserved(0);
            const boot = step % 2 ? 'boot.L' : 'boot.R';
            const [x, , z] = pose().find((b) => b.id === boot).world;
            const world = (x * 1005) / 382 + direction * phase * (walk ? 520 : 900);
            const first = contacts.get(step) ?? world;
            contacts.set(step, first);
            // Even at 200% zoom, sampling and toe roll should cost under two pixels.
            assert.ok(
              (Math.abs(world - first) * 496) / height < 2,
              name + ' at ' + ms + 'ms: ' + (world - first)
            );
            assert.ok(Math.abs((z * 1005) / 382 - 78) < 5);
          }
          assert.ok(contacts.size >= 2);
        }
      }
    });
    await t.test('picking her up mid-flight keeps the last frame and starts a timed transition', () => {
      const d = { clip: 'fly', time: 0, sequence: 100 };
      courier.draw(stage, d, 0, false, null, false);
      for (let i = 0; i < 55; i++) courier.draw(stage, d, 40, false, null, false);
      const before = pose();
      const drag = { carrying: true, visibleClip: 'carry', sequence: 101 };
      courier.draw(stage, drag, 16, false, null, false);
      const start = pose();
      for (const [i, bone] of start.entries()) {
        const delta = Math.hypot(...bone.world.map((value, j) => value - before[i].world[j]));
        assert.ok(delta < 0.1, bone.id + ' jumped ' + delta);
      }
      assert.equal(state().transition?.fromClipId, 'fly');
      for (let i = 0; i < 4; i++) courier.draw(stage, drag, 20, false, null, false);
      assert.ok(state().transition.weight > 0 && state().transition.weight < 1);
      for (let i = 0; i < 7; i++) courier.draw(stage, drag, 20, false, null, false);
      assert.equal(state().clipId, 'carry');
      assert.ok(!state().transition);
    });
  }
);
