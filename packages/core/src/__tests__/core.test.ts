import { describe, expect, it } from 'vitest';
import {
  REST_POSE,
  VoxletActorController,
  VoxletRegistry,
  bakeAtlasRgba,
  carveVoxelStack,
  formatVoxletUri,
  isVoxletUri,
  parseVoxletUri,
  resolveSpriteMetrics,
  validateCharacterGeometry,
  validateMotionClipContinuity,
  validateTransitionSmoothness,
  type CharacterSpec,
  type MotionClip,
  type PaletteSlots,
} from '../index.js';

function createCubeCharacter(): CharacterSpec {
  const blockRows = Array.from({ length: 16 }, (_, r) =>
    r >= 3 && r <= 14 ? '....bbbbbbbb....' : '................'
  );
  const topRows = Array.from({ length: 16 }, (_, y) =>
    y >= 4 && y <= 11 ? '....bbbbbbbb....' : '................'
  );

  return {
    id: 'test-cube',
    name: 'Test Cube',
    packId: 'test-pack',
    supportsExpression: false,
    defaultPalette: 'neutral',
    views: {
      front: blockRows,
      back: blockRows,
      side: blockRows,
      top: topRows,
    },
    customClips: {
      bounce: {
        id: 'bounce',
        name: 'Bounce',
        mode: 'loop',
        durationMs: 1000,
        blendInMs: 120,
        blendOutMs: 120,
        keyframes: [
          { t: 0, ...REST_POSE },
          { t: 0.5, dx: 0, dy: -2, tilt: 0.05, scaleX: 0.96, scaleY: 1.05, stretchZ: 1.04, yaw: REST_POSE.yaw },
          { t: 1, ...REST_POSE },
        ],
      },
      pulse: {
        id: 'pulse',
        name: 'Pulse',
        mode: 'once',
        durationMs: 600,
        blendInMs: 100,
        blendOutMs: 120,
        keyframes: [
          { t: 0, ...REST_POSE },
          { t: 0.5, dx: 0, dy: -1, tilt: 0, scaleX: 1.08, scaleY: 0.94, stretchZ: 0.95, yaw: REST_POSE.yaw },
          { t: 1, ...REST_POSE },
        ],
      },
      spin: {
        id: 'spin',
        name: 'Spin',
        mode: 'once',
        durationMs: 700,
        blendInMs: 100,
        blendOutMs: 120,
        spinYawTurns: 1,
        keyframes: [
          { t: 0, ...REST_POSE },
          { t: 1, ...REST_POSE },
        ],
      },
    },
  };
}

describe('@voxlet/core protocol, registry & LOD', () => {
  it('parses and formats voxlet: and pixel: URIs', () => {
    const uri = formatVoxletUri({ packId: 'studio', charId: 'hero', paletteId: 'amber' });
    expect(uri).toBe('voxlet:studio/hero?palette=amber');
    expect(isVoxletUri(uri)).toBe(true);
    expect(isVoxletUri('pixel:custom/rig?palette=neon')).toBe(true);
    expect(isVoxletUri('https://example.com/a.png')).toBe(false);

    expect(parseVoxletUri(uri)).toEqual({
      scheme: 'voxlet',
      packId: 'studio',
      charId: 'hero',
      paletteId: 'amber',
    });
    expect(parseVoxletUri('pixel:custom/rig')).toEqual({
      scheme: 'pixel',
      packId: 'custom',
      charId: 'rig',
      paletteId: undefined,
    });
  });

  it('starts with a pure empty registry with zero preset characters or clips', () => {
    const reg = new VoxletRegistry();
    expect(reg.listPacks()).toEqual([]);
    expect(reg.listPalettes()).toEqual([]);
    expect(reg.listClips()).toEqual([]);
    expect(reg.listRigs()).toEqual([]);
    expect(reg.getCharacter('any', 'none')).toBeUndefined();
  });

  it('computes zero-CLS bleed metrics and 3-tier LOD', () => {
    const m20 = resolveSpriteMetrics(20);
    expect(m20.lod).toBe('micro');

    const m24 = resolveSpriteMetrics(24);
    expect(m24.lod).toBe('standard');
    expect(m24.bleed).toBe(10);
    expect(m24.canvasSize).toBe(44);

    const m96 = resolveSpriteMetrics(96);
    expect(m96.lod).toBe('stage');
    expect(m96.canvasSize).toBe(96 + Math.round(96 * 0.42) * 2);
  });
});

describe('@voxlet/core orthographic carving & strict geometry validation', () => {
  it('carves 16 slices, bakes RGBA atlas bytes, and passes avatar-strict geometry', () => {
    const cube = createCubeCharacter();
    const carved = carveVoxelStack(cube.views);
    expect(carved.slices).toHaveLength(16);
    expect(carved.voxelCount).toBe(12 * 8 * 8);

    const palette: PaletteSlots = {
      o: '#18181b',
      b: '#e4e4e7',
      s: '#a1a1aa',
      h: '#ffffff',
      a: '#38bdf8',
      e: '#09090b',
    };
    const atlas = bakeAtlasRgba(cube.views, palette, 'test:cube:neutral');
    expect(atlas.atlasRgba.byteLength).toBe(16 * 16 * 16 * 4);
    expect(atlas.flatRgba.byteLength).toBe(16 * 16 * 4);

    const report = validateCharacterGeometry(cube.views);
    expect(report.errors).toEqual([]);
    expect(report.valid).toBe(true);
    expect(report.strayVoxelCount).toBe(0);
    expect(report.meanIoU).toBeGreaterThanOrEqual(0.85);
  });
});

describe('@voxlet/core motion clips, seams & transition smoothness', () => {
  it('verifies loop seam closure, once return, and smooth 60fps transitions', () => {
    const cube = createCubeCharacter();
    for (const clip of Object.values(cube.customClips ?? {})) {
      const report = validateMotionClipContinuity(clip, 'avatar-strict');
      expect(report.errors, `${clip.id}: ${report.errors.join('; ')}`).toEqual([]);
      expect(report.valid).toBe(true);
    }

    const seq = [
      { type: 'state' as const, id: 'rest', holdMs: 250 },
      { type: 'state' as const, id: 'bounce', holdMs: 550 },
      { type: 'command' as const, id: 'pulse', holdMs: 700 },
      { type: 'command' as const, id: 'spin', holdMs: 800 },
      { type: 'state' as const, id: 'rest', holdMs: 300 },
    ];
    const tr = validateTransitionSmoothness(cube, seq);
    expect(tr.errors).toEqual([]);
    expect(tr.valid).toBe(true);
  });

  it('freezes dynamic motion under reduceMotion and resumes cleanly via command queue', () => {
    const cube = createCubeCharacter();
    const globalClips: Record<string, MotionClip> = { ...cube.customClips };
    const ctrl = new VoxletActorController(cube, 'bounce', globalClips, 0);

    const fStatic1 = ctrl.sample({ nowMs: 100, reduceMotion: true });
    const fStatic2 = ctrl.sample({ nowMs: 900, reduceMotion: true });
    expect(fStatic1.pose).toEqual(fStatic2.pose);
    expect(fStatic1.needsContinuousFrame).toBe(false);

    ctrl.runSequence(['pulse', 'spin'], 1000);
    const duringFirst = ctrl.sample({ nowMs: 1200 });
    expect(duringFirst.clipId).toBe('pulse');
    expect(duringFirst.isCommandActive).toBe(true);

    const duringSecond = ctrl.sample({ nowMs: 1750 });
    expect(duringSecond.clipId).toBe('spin');

    const afterDone = ctrl.sample({ nowMs: 2600 });
    expect(afterDone.clipId).toBe('bounce');
    expect(afterDone.isCommandActive).toBe(false);
  });
});
