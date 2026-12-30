import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { test } from 'node:test';
import { actions } from '../src/art/visitor/actions.ts';
import { strideAt, height } from '../src/art/visitor/pace.ts';
import { length } from '../src/art/visitor/timing.ts';
import { posePixels } from '../src/art/visitor/poses.ts';
import { withDepthLoad } from '../src/art/visitor/webkit.ts';

test('courier poses survive startup without a player and keep a transparent background', () => {
  for (const id of ['arrival', 'seated']) {
    const { width, height, pixels } = posePixels(id);
    const alpha = (x, y) => pixels[(y * width + x) * 4 + 3];
    assert.equal(width, height);
    assert.ok(width > 0 && width <= 256);
    for (let i = 0; i < width; i++) {
      assert.equal(alpha(i, 0) + alpha(i, height - 1) + alpha(0, i) + alpha(width - 1, i), 0);
    }
    assert.equal(alpha(width / 2, height / 2), 255);
    // The animated eyes and lamp are defined in the 1254-unit seated portrait.
    if (id === 'seated') {
      for (const [x, y] of [[741, 422], [870, 475], [1090, 777]]) {
        assert.equal(alpha(Math.round((x * width) / 1254), Math.round((y * height) / 1254)), 255);
      }
    }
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
