import { describe, expect, it } from 'vitest';
import {
  REST_TRANSFORM_3D,
  VoxletActorController,
  VoxletRegistry,
  applyEasing,
  clearCompiledStackCache,
  clearRegisteredEasings,
  compileVoxelSource,
  composePartTransform,
  evaluateClip,
  mergeMotionIntoRig,
  parseMotionBundle,
  parseSpriteStackStrip,
  parseVoxletBundle,
  registerEasing,
  serializeMotionBundle,
  serializeVoxletBundle,
  solveTwoBoneIK,
  validateActorRig,
  validateMotionClipContinuity,
  validateVoxelModel,
  type ActorRigSpec,
  type MotionClip,
  type VoxelModelSpec,
  type VoxelSource,
} from '../index.js';

describe('@voxlet/core open asset compiler & sprite strips', () => {
  it('compiles arbitrary non-16 indexed-slices with >6 palette colors and emissiveKeys', () => {
    clearCompiledStackCache();
    const palette: Record<string, string> = {
      a: '#111111',
      b: '#222222',
      c: '#333333',
      d: '#444444',
      e: '#ff0000',
      f: '#00ff00',
      g: '#0000ff',
      h: '#ffff00',
    };

    const width = 24;
    const depth = 12;
    const height = 20;
    const slices: string[][] = Array.from({ length: height }, (_, z) =>
      Array.from({ length: depth }, (__, y) => {
        if (y === 0 && z === 0) return 'abcdefgh'.padEnd(width, '.');
        return z === height - 1 ? 'e'.repeat(width) : 'g'.repeat(width);
      })
    );

    const source: VoxelSource = {
      kind: 'indexed-slices',
      dimensions: { width, depth, height },
      slices,
      palette,
      emissiveKeys: ['e'],
    };

    const baked = compileVoxelSource(source, { cacheKey: 'test:non16:indexed' });
    expect(baked.width).toBe(24);
    expect(baked.depth).toBe(12);
    expect(baked.height).toBe(20);
    expect(baked.slicesRgba).toHaveLength(20);
    expect(baked.slicesRgba[0].byteLength).toBe(24 * 12 * 4);
    expect(baked.flatRgba?.byteLength).toBe(24 * 20 * 4);

    // Slice 0 (bottom) has depth shading applied to non-emissive 'g'/'a', while slice 19 'e' stays unattenuated 255
    const topSlice = baked.slicesRgba[19];
    expect(topSlice[0]).toBe(255);
    expect(topSlice[1]).toBe(0);
    expect(topSlice[2]).toBe(0);
    expect(topSlice[3]).toBe(255);

    // Bottom slice voxel 0 is 'a' (#111111 = 17) shaded by 0.83 -> ~14
    const botSlice = baked.slicesRgba[0];
    expect(botSlice[0]).toBe(Math.round(17 * 0.83));
  });

  it('passes through true-color rgba-slices raw and parses vertical/horizontal sprite strips', () => {
    const sw = 4;
    const sh = 4;
    const count = 3;

    // Vertical strip: 4x12 (3 stacked 4x4 slices, top slice is sliceIndex 0 in image)
    const vStrip = new Uint8Array(sw * sh * count * 4);
    for (let s = 0; s < count; s++) {
      const start = s * sw * sh * 4;
      // Distinct marker color per image row-slice: R = (s + 1) * 50
      vStrip[start] = (s + 1) * 50;
      vStrip[start + 1] = 100;
      vStrip[start + 2] = 200;
      vStrip[start + 3] = 255;
    }

    const parsedBottomUp = parseSpriteStackStrip(vStrip, sw, sh * count, {
      sliceWidth: sw,
      sliceHeight: sh,
      direction: 'vertical',
      bottomToTop: true,
    });
    expect(parsedBottomUp.dimensions).toEqual({ width: 4, depth: 4, height: 3 });

    const bakedBottomUp = compileVoxelSource(parsedBottomUp);
    // bottomToTop: z=0 comes from image slot 2 (R=150), z=2 comes from image slot 0 (R=50)
    expect(bakedBottomUp.slicesRgba[0][0]).toBe(150);
    expect(bakedBottomUp.slicesRgba[2][0]).toBe(50);

    const parsedTopDown = parseSpriteStackStrip(vStrip, sw, sh * count, {
      sliceWidth: sw,
      sliceHeight: sh,
      direction: 'vertical',
      bottomToTop: false,
    });
    const bakedTopDown = compileVoxelSource(parsedTopDown);
    expect(bakedTopDown.slicesRgba[0][0]).toBe(50);
    expect(bakedTopDown.slicesRgba[2][0]).toBe(150);

    // Horizontal strip: 12x4
    const hStripW = sw * count;
    const hStrip = new Uint8Array(hStripW * sh * 4);
    for (let s = 0; s < count; s++) {
      const x0 = s * sw;
      const idx = (0 * hStripW + x0) * 4;
      hStrip[idx] = (s + 1) * 40;
      hStrip[idx + 1] = 10;
      hStrip[idx + 2] = 20;
      hStrip[idx + 3] = 255;
    }
    const parsedHoriz = parseSpriteStackStrip(hStrip, hStripW, sh, {
      sliceWidth: sw,
      sliceHeight: sh,
      direction: 'horizontal',
      bottomToTop: false,
    });
    const bakedHoriz = compileVoxelSource(parsedHoriz);
    expect(bakedHoriz.slicesRgba[0][0]).toBe(40);
    expect(bakedHoriz.slicesRgba[1][0]).toBe(80);
    expect(bakedHoriz.slicesRgba[2][0]).toBe(120);
  });
});

describe('@voxlet/core multi-part rigging, easings, hold mode & events', () => {
  const makeBoxModel = (id: string, withFrames = false): VoxelModelSpec => ({
    id,
    defaultFrameId: withFrames ? 'f0' : undefined,
    source: withFrames
      ? undefined
      : {
          kind: 'indexed-slices',
          dimensions: { width: 4, depth: 4, height: 4 },
          slices: [['bbbb', 'bbbb', 'bbbb', 'bbbb']],
          palette: { b: '#ff8800' },
        },
    frames: withFrames
      ? {
          f0: {
            kind: 'indexed-slices',
            dimensions: { width: 4, depth: 4, height: 4 },
            slices: [['bbbb', 'bbbb', 'bbbb', 'bbbb']],
            palette: { b: '#00ff88' },
          },
          f1: {
            kind: 'indexed-slices',
            dimensions: { width: 4, depth: 4, height: 4 },
            slices: [['aaaa', 'aaaa', 'aaaa', 'aaaa']],
            palette: { a: '#ff0088' },
          },
        }
      : undefined,
  });

  it('evaluates hierarchical parent-child parts, frameId swaps, and explode keyframes', () => {
    const rig: ActorRigSpec = {
      id: 'mech',
      parts: [
        { id: 'torso', model: makeBoxModel('torso'), offset: { x: 0, y: 0, z: 0 } },
        { id: 'arm', parentId: 'torso', model: makeBoxModel('arm', true), offset: { x: 4, y: 0, z: 6 } },
        { id: 'hand', parentId: 'arm', model: makeBoxModel('hand'), offset: { x: 2, y: 0, z: 0 } },
      ],
    };

    const clip: MotionClip = {
      id: 'swing',
      name: 'Swing',
      mode: 'once',
      durationMs: 1000,
      timeUnit: 'ms',
      blendInMs: 0,
      blendOutMs: 0,
      keyframes: [
        { t: 0, dx: 0, dy: 0, yaw: 0, explode: 0 },
        { t: 1000, dx: 0, dy: 0, yaw: 0, explode: 0.5 },
      ],
      partTracks: {
        torso: [
          { t: 0, yaw: 0 },
          { t: 1000, yaw: Math.PI / 2 },
        ],
        arm: [
          { t: 0, frameId: 'f0', explode: 0 },
          { t: 500, frameId: 'f1', explode: 0.8 },
        ],
      },
      events: [{ t: 500, name: 'impact', payload: { power: 10 } }],
    };

    const ctrl = new VoxletActorController(rig, 'idle', { swing: clip }, 0);
    ctrl.dispatch('swing', 0);

    const frameStart = ctrl.sample({ nowMs: 0 });
    expect(frameStart.parts).toHaveLength(3);
    const armStart = frameStart.parts!.find((p) => p.partId === 'arm')!;
    expect(armStart.frameId).toBe('f0');
    expect(armStart.worldTransform.x).toBeCloseTo(4, 3);
    expect(armStart.worldTransform.z).toBeCloseTo(6, 3);

    // At t = 1000ms (end of clip with torso rotated 90deg yaw), arm offset (4, 0) rotates to (0, 4)
    // and hand offset (2, 0) rotates to (0, 2) => hand world (0, 6)
    const frameHalf = ctrl.sample({ nowMs: 600 });
    expect(frameHalf.triggeredEvents?.map((e) => e.name)).toEqual(['impact']);
    const armHalf = frameHalf.parts!.find((p) => p.partId === 'arm')!;
    expect(armHalf.frameId).toBe('f1');
    expect(armHalf.explode).toBeCloseTo(0.8, 2);

    const evalEnd = evaluateClip(clip, 1000, { rig });
    expect(evalEnd.explode).toBeCloseTo(0.5, 3);
    const armEnd = evalEnd.parts!.find((p) => p.partId === 'arm')!;
    const handEnd = evalEnd.parts!.find((p) => p.partId === 'hand')!;
    expect(armEnd.worldTransform.x).toBeCloseTo(0, 3);
    expect(armEnd.worldTransform.y).toBeCloseTo(4, 3);
    expect(handEnd.worldTransform.x).toBeCloseTo(0, 3);
    expect(handEnd.worldTransform.y).toBeCloseTo(6, 3);
  });

  it('supports mode=hold, cubic-bezier, step, and custom registered easings', () => {
    clearRegisteredEasings();
    registerEasing('quadIn', (t) => t * t);
    expect(applyEasing('quadIn', 0.5)).toBeCloseTo(0.25, 5);
    expect(applyEasing({ type: 'step', steps: 4 }, 0.3)).toBeCloseTo(0.25, 5);
    expect(applyEasing({ type: 'cubic-bezier', x1: 0.42, y1: 0, x2: 0.58, y2: 1 }, 0.5)).toBeCloseTo(
      0.5,
      2
    );

    const reg = new VoxletRegistry();
    reg.registerEasing('cubed', (t) => t * t * t);
    expect(reg.getEasing('cubed')?.(0.5)).toBeCloseTo(0.125, 5);

    const holdClip: MotionClip = {
      id: 'freeze-pose',
      name: 'Freeze',
      mode: 'hold',
      durationMs: 500,
      blendInMs: 0,
      blendOutMs: 0,
      keyframes: [
        { t: 0, dx: 0, dy: 0, yaw: 0 },
        { t: 1, dx: 5, dy: -3, yaw: 1.2 },
      ],
    };
    const rig: ActorRigSpec = {
      id: 'simple',
      rootModel: {
        id: 'm',
        source: {
          kind: 'indexed-slices',
          dimensions: { width: 2, depth: 2, height: 2 },
          slices: [['bb', 'bb'], ['bb', 'bb']],
          palette: { b: '#ffffff' },
        },
      },
      clips: { 'freeze-pose': holdClip },
    };

    const ctrl = new VoxletActorController(rig, 'idle', undefined, 0);
    ctrl.dispatch('freeze-pose', 0);
    // Past durationMs, 'hold' stays active on final pose instead of returning to idle
    const held = ctrl.sample({ nowMs: 2500 });
    expect(held.clipId).toBe('freeze-pose');
    expect(held.isCommandActive).toBe(true);
    expect(held.pose.dx).toBeCloseTo(5, 3);
    expect(held.pose.dy).toBeCloseTo(-3, 3);
    expect(held.pose.yaw).toBeCloseTo(1.2, 3);
  });
});

describe('@voxlet/core validation profiles (freeform vs avatar-strict)', () => {
  it('allows non-returning clips and large rigs in freeform while catching structural errors', () => {
    const openClip: MotionClip = {
      id: 'walk-away',
      name: 'Walk Away',
      mode: 'loop',
      durationMs: 1000,
      blendInMs: 0,
      blendOutMs: 0,
      keyframes: [
        { t: 0, dx: 0 },
        { t: 1, dx: 10 },
      ],
    };

    expect(validateMotionClipContinuity(openClip, 'avatar-strict').valid).toBe(false);
    expect(validateMotionClipContinuity(openClip, 'freeform').valid).toBe(true);

    const cyclicRig: ActorRigSpec = {
      id: 'broken-rig',
      parts: [
        {
          id: 'a',
          parentId: 'b',
          offset: { x: 0, y: 0, z: 0 },
          model: {
            id: 'ma',
            source: {
              kind: 'indexed-slices',
              dimensions: { width: 2, depth: 2, height: 1 },
              slices: [['bb', 'bb']],
              palette: { b: '#fff' },
            },
          },
        },
        {
          id: 'b',
          parentId: 'a',
          offset: { x: 0, y: 0, z: 0 },
          model: {
            id: 'mb',
            source: {
              kind: 'indexed-slices',
              dimensions: { width: 2, depth: 2, height: 1 },
              slices: [['bb', 'bb']],
              palette: { b: '#fff' },
            },
          },
        },
      ],
    };
    const rigReport = validateActorRig(cyclicRig, 'freeform');
    expect(rigReport.valid).toBe(false);
    expect(rigReport.errors.some((e) => e.includes('cycle'))).toBe(true);

    const badRgbaModel: VoxelModelSpec = {
      id: 'bad-rgba',
      source: {
        kind: 'rgba-slices',
        dimensions: { width: 4, depth: 4, height: 4 },
        rgba: new Uint8Array(10),
      },
    };
    expect(validateVoxelModel(badRgbaModel, 'freeform').valid).toBe(false);
  });
});

describe('@voxlet/core portable VoxletBundle & MotionBundle exchange', () => {
  it('round-trips indexed & rgba-slices bundles and merges standalone motions with partAlias', () => {
    const rgba = new Uint8Array([255, 10, 20, 255, 0, 255, 128, 255, 1, 2, 3, 255, 4, 5, 6, 255]);
    const rig: ActorRigSpec = {
      id: 'mecha-unit',
      name: 'Mecha Unit',
      parts: [
        {
          id: 'chassis',
          offset: { x: 0, y: 0, z: 0 },
          model: {
            id: 'chassis-m',
            frames: {
              f0: {
                kind: 'rgba-slices',
                dimensions: { width: 2, depth: 2, height: 1 },
                rgba,
              },
            },
          },
        },
        {
          id: 'turret',
          parentId: 'chassis',
          offset: { x: 0, y: 0, z: 4 },
          model: {
            id: 'turret-m',
            source: {
              kind: 'indexed-slices',
              dimensions: { width: 2, depth: 2, height: 1 },
              slices: [['aa', 'aa']],
              palette: { a: '#38bdf8' },
            },
          },
        },
      ],
    };

    const json = serializeVoxletBundle({
      schemaVersion: 1,
      kind: 'voxlet-asset',
      meta: { id: 'mecha-unit', name: 'Mecha Unit', author: 'studio', license: 'MIT' },
      rig,
    });
    const parsedBundle = parseVoxletBundle(json);
    expect(parsedBundle.kind).toBe('voxlet-asset');
    expect(parsedBundle.meta.author).toBe('studio');
    const restoredSrc = parsedBundle.rig.parts?.[0].model.frames?.f0;
    expect(restoredSrc?.kind).toBe('rgba-slices');
    if (restoredSrc?.kind === 'rgba-slices') {
      expect(Array.from(restoredSrc.rgba)).toEqual(Array.from(rgba));
    }

    const walkClip: MotionClip = {
      id: 'stride',
      name: 'Stride',
      mode: 'loop',
      durationMs: 800,
      blendInMs: 100,
      blendOutMs: 100,
      keyframes: [
        { t: 0, dx: 0 },
        { t: 1, dx: 0 },
      ],
      partTracks: {
        body: [
          { t: 0, z: 0 },
          { t: 0.5, z: 1 },
          { t: 1, z: 0 },
        ],
        head: [
          { t: 0, yaw: -0.2 },
          { t: 1, yaw: 0.2 },
        ],
      },
    };

    const motionJson = serializeMotionBundle({
      schemaVersion: 1,
      kind: 'voxlet-motion',
      meta: { id: 'stride', name: 'Stride' },
      clip: walkClip,
      expectedParts: ['body', 'head'],
    });
    const parsedMotion = parseMotionBundle(motionJson);
    expect(parsedMotion.clip.id).toBe('stride');

    const merged = mergeMotionIntoRig(parsedBundle.rig, parsedMotion.clip, {
      body: 'chassis',
      head: 'turret',
    });
    expect(merged.clips?.stride.partTracks?.chassis).toHaveLength(3);
    expect(merged.clips?.stride.partTracks?.turret).toHaveLength(2);
    expect(merged.clips?.stride.partTracks?.body).toBeUndefined();
  });

  it('supports 3D parent pitch/roll composition, avoids double root scaling, and blends part transforms on clip switches', () => {
    const parent = {
      ...REST_TRANSFORM_3D,
      x: 0,
      y: 0,
      z: 10,
      yaw: 0,
      pitch: Math.PI / 2,
      roll: 0,
    };
    const childLocal = { ...REST_TRANSFORM_3D, yaw: 0, pitch: 0.25, roll: -0.1 };
    const composed = composePartTransform(parent, childLocal, { x: 0, y: 0, z: 4 });
    // +pitch rotates +Z toward +Y: z=4 rotated by pi/2 gives y=+4, z=10
    expect(composed.y).toBeCloseTo(4, 4);
    expect(composed.z).toBeCloseTo(10, 4);
    expect(composed.pitch).toBeCloseTo(Math.PI / 2 + 0.25, 4);
    expect(composed.roll).toBeCloseTo(-0.1, 4);

    const rig: ActorRigSpec = {
      id: 'squash-test',
      parts: [
        {
          id: 'torso',
          offset: { x: 0, y: 0, z: 0 },
          model: {
            id: 'torso-m',
            source: {
              kind: 'indexed-slices',
              dimensions: { width: 4, depth: 4, height: 4 },
              slices: [['aaaa', 'aaaa', 'aaaa', 'aaaa']],
              palette: { a: '#ffffff' },
            },
          },
        },
        {
          id: 'head',
          parentId: 'torso',
          offset: { x: 0, y: 0, z: 8 },
          model: {
            id: 'head-m',
            source: {
              kind: 'indexed-slices',
              dimensions: { width: 4, depth: 4, height: 4 },
              slices: [['aaaa', 'aaaa', 'aaaa', 'aaaa']],
              palette: { a: '#ffffff' },
            },
          },
        },
      ],
      clips: {
        idle: {
          id: 'idle',
          name: 'Idle',
          mode: 'loop',
          durationMs: 1000,
          blendInMs: 200,
          blendOutMs: 200,
          keyframes: [{ t: 0, dx: 0, dy: 0, scaleX: 1.25, scaleY: 0.8, stretchZ: 1, yaw: 0 }],
          partTracks: {
            head: [{ t: 0, pitch: 0, roll: 0 }],
          },
        },
        wave: {
          id: 'wave',
          name: 'Wave',
          mode: 'loop',
          durationMs: 1000,
          blendInMs: 200,
          blendOutMs: 200,
          keyframes: [{ t: 0, dx: 0, dy: 0, scaleX: 1, scaleY: 1, stretchZ: 1, yaw: 0 }],
          partTracks: {
            head: [{ t: 0, pitch: 0.6, roll: -0.4 }],
          },
        },
      },
    };

    const evaluated = evaluateClip(rig.clips!.idle, 0, { rig });
    const headPart = evaluated.parts?.find((p) => p.partId === 'head');
    // Root 2D squash scaleX/scaleY stays on frame.pose so part offsets do not double-scale
    expect(evaluated.pose.scaleX).toBeCloseTo(1.25, 4);
    expect(headPart?.worldTransform.scaleX).toBeCloseTo(1, 4);
    expect(headPart?.worldTransform.scaleY).toBeCloseTo(1, 4);

    const ctrl = new VoxletActorController(rig, 'idle', {}, 0);
    ctrl.sample({ nowMs: 0 });
    ctrl.setState('wave', 100);
    const midBlend = ctrl.sample({ nowMs: 200 });
    const blendedHead = midBlend.parts?.find((p) => p.partId === 'head');
    expect(midBlend.isBlending).toBe(true);
    expect(blendedHead?.worldTransform.pitch).toBeCloseTo(0.3, 3);
    expect(blendedHead?.worldTransform.roll).toBeCloseTo(-0.2, 3);

    // overrideElapsedMs scrubs overrideClip at exact clip-local time regardless of stateEnterMs or speedScale
    const lateCtrl = new VoxletActorController(rig, 'idle', {}, 5000);
    const scrubbed = lateCtrl.sample({
      nowMs: 5000,
      speedScale: 2,
      overrideClip: rig.clips!.wave,
      overrideElapsedMs: 616,
    });
    expect(scrubbed.clipProgress).toBeCloseTo(0.616, 4);
    const scrubbedHead = scrubbed.parts?.find((p) => p.partId === 'head');
    expect(scrubbedHead?.worldTransform.pitch).toBeCloseTo(0.6, 4);
  });

  it('solves 2-bone IK limbs, preserves twistYaw & blink frames, and validates frameId & limb specs', () => {
    const mid = solveTwoBoneIK([0, 0, 12], [0, 3, 2], 7, 7, [0, 1, 0]);
    const upperDist = Math.hypot(mid[0] - 0, mid[1] - 0, mid[2] - 12);
    const lowerDist = Math.hypot(0 - mid[0], 3 - mid[1], 2 - mid[2]);
    expect(upperDist).toBeCloseTo(7, 4);
    expect(lowerDist).toBeCloseTo(7, 4);
    expect(mid[1]).toBeGreaterThan(1.5); // knee bends forward toward +Y bendHint

    const makeBox = (id: string, withBlink = false): VoxelModelSpec => ({
      id,
      defaultFrameId: 'f0',
      frames: {
        f0: {
          kind: 'indexed-slices',
          dimensions: { width: 4, depth: 4, height: 4 },
          slices: [['aaaa', 'aaaa', 'aaaa', 'aaaa']],
          palette: { a: '#ffffff' },
        },
        ...(withBlink
          ? {
              f1_blink: {
                kind: 'indexed-slices',
                dimensions: { width: 4, depth: 4, height: 4 },
                slices: [['bbbb', 'bbbb', 'bbbb', 'bbbb']],
                palette: { b: '#38bdf8' },
              },
            }
          : {}),
      },
    });

    const ikRig: ActorRigSpec = {
      id: 'walker-ik',
      parts: [
        { id: 'torso', offset: { x: 0, y: 0, z: 10 }, model: makeBox('torso') },
        { id: 'head', parentId: 'torso', offset: { x: 0, y: 0, z: 6 }, model: makeBox('head', true) },
        {
          id: 'leg_l',
          parentId: 'torso',
          offset: { x: -3, y: 0, z: 0 },
          limb: {
            upperLength: 7,
            lowerLength: 7,
            restTarget: { x: 0, y: 0, z: -10 },
            bendHint: { x: 0, y: 1, z: 0 },
            samplesPerSegment: 6,
            flatSlices: true,
          },
          model: makeBox('leg_l'),
        },
      ],
      clips: {
        stride: {
          id: 'stride',
          name: 'Stride',
          mode: 'loop',
          durationMs: 1000,
          blendInMs: 100,
          blendOutMs: 100,
          keyframes: [
            { t: 0, dx: 0, dy: 0, yaw: 0 },
            { t: 1, dx: 0, dy: 0, yaw: 0 },
          ],
          partTracks: {
            torso: [
              { t: 0, twistYaw: 0.2 },
              { t: 1, twistYaw: 0.2 },
            ],
            head: [
              { t: 0, frameId: 'f0' },
              { t: 0.5, frameId: 'f1_blink' },
              { t: 1, frameId: 'f0' },
            ],
            leg_l: [
              { t: 0, ty: 3, tz: 2 },
              { t: 1, ty: 3, tz: 2 },
            ],
          },
        },
      },
    };

    expect(validateActorRig(ikRig, 'freeform').valid).toBe(true);

    const f50 = evaluateClip(ikRig.clips!.stride, 500, { rig: ikRig });
    const torso = f50.parts?.find((p) => p.partId === 'torso');
    const head = f50.parts?.find((p) => p.partId === 'head');
    const legL = f50.parts?.find((p) => p.partId === 'leg_l');
    expect(torso?.worldTransform.twistYaw).toBeCloseTo(0.2, 4);
    expect(head?.frameId).toBe('f1_blink');
    expect(legL?.limbJoints?.root).toEqual([-3, 0, 10]);
    expect(legL?.limbJoints?.end).toEqual([-3, 3, 2]);
    expect(legL?.limbJoints?.mid).toBeDefined();

    // Validator rejects missing frameId or invalid limb.upperLength <= 0
    const badRig: ActorRigSpec = {
      ...ikRig,
      parts: [
        ikRig.parts![0],
        ikRig.parts![1],
        {
          ...ikRig.parts![2],
          limb: { upperLength: 0, restTarget: { x: 0, y: 0, z: -10 } },
        },
      ],
      clips: {
        stride: {
          ...ikRig.clips!.stride,
          partTracks: {
            head: [{ t: 0, frameId: 'nonexistent_frame' }],
          },
        },
      },
    };
    const badReport = validateActorRig(badRig, 'freeform');
    expect(badReport.valid).toBe(false);
    expect(badReport.errors.some((e) => e.includes('upperLength'))).toBe(true);
    expect(badReport.errors.some((e) => e.includes('nonexistent_frame'))).toBe(true);
  });
});
