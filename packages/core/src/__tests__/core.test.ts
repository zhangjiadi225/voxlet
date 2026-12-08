import { describe, expect, it } from 'vitest';
import {
  BUILTIN_PACKS,
  BUILTIN_PALETTES,
  UNIVERSAL_CLIPS,
  VoxletActorController,
  aggregateStates,
  bakeAtlasRgba,
  carveVoxelStack,
  defaultRegistry,
  formatVoxletUri,
  isVoxletUri,
  parseVoxletUri,
  resolvePaletteSlots,
  resolveSpriteMetrics,
  validateCharacterGeometry,
  validateMotionClipContinuity,
  validateTransitionSmoothness,
} from '../index.js';

describe('@voxlet/core protocol & LOD', () => {
  it('parses and formats voxlet: and pixel: URIs', () => {
    const uri = formatVoxletUri({ packId: 'pixel-buddy', charId: 'catbot', paletteId: 'ink' });
    expect(uri).toBe('voxlet:pixel-buddy/catbot?palette=ink');
    expect(isVoxletUri(uri)).toBe(true);
    expect(isVoxletUri('pixel:cyber-core/terminal?palette=emerald')).toBe(true);
    expect(isVoxletUri('https://example.com/a.png')).toBe(false);

    expect(parseVoxletUri(uri)).toEqual({
      scheme: 'voxlet',
      packId: 'pixel-buddy',
      charId: 'catbot',
      paletteId: 'ink',
    });
    expect(parseVoxletUri('pixel:cyber-core/terminal')).toEqual({
      scheme: 'pixel',
      packId: 'cyber-core',
      charId: 'terminal',
      paletteId: undefined,
    });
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

  it('aggregates multiple session states by priority', () => {
    expect(aggregateStates(['idle', 'streaming', 'working:code'])).toBe('working:code');
    expect(aggregateStates(['streaming', 'awaiting-approval', 'failed'])).toBe('awaiting-approval');
    expect(aggregateStates([])).toBe('idle');
  });
});

describe('@voxlet/core carving, palettes & built-in geometry validation', () => {
  it('carves 16 slices and bakes deterministic RGBA atlas bytes', () => {
    const catbot = defaultRegistry.getCharacter('pixel-buddy', 'catbot');
    const carved = carveVoxelStack(catbot.views);
    expect(carved.slices).toHaveLength(16);
    expect(carved.voxelCount).toBeGreaterThan(200);

    const lightPalette = resolvePaletteSlots('ink', 'light');
    expect(lightPalette.b).toBe(BUILTIN_PALETTES.ink.light.b);
    const atlas = bakeAtlasRgba(catbot.views, lightPalette, 'test:catbot:ink:light');
    expect(atlas.atlasRgba.byteLength).toBe(16 * 16 * 16 * 4);
    expect(atlas.flatRgba.byteLength).toBe(16 * 16 * 4);
  });

  it('passes strict geometry & IoU checks for all built-in characters', () => {
    for (const pack of Object.values(BUILTIN_PACKS)) {
      for (const char of Object.values(pack.characters)) {
        const report = validateCharacterGeometry(char.views);
        expect(report.errors, `${pack.id}/${char.id}: ${report.errors.join('; ')}`).toEqual([]);
        expect(report.valid).toBe(true);
        expect(report.strayVoxelCount).toBe(0);
        expect(report.meanIoU).toBeGreaterThanOrEqual(0.85);
      }
    }
  });
});

describe('@voxlet/core motion clips, seams & transition smoothness', () => {
  it('verifies loop seam closure and one-shot return across ALL universal & character clips', () => {
    for (const clip of Object.values(UNIVERSAL_CLIPS)) {
      const report = validateMotionClipContinuity(clip);
      expect(report.errors, `Universal clip ${clip.id}: ${report.errors.join('; ')}`).toEqual([]);
      expect(report.valid).toBe(true);
    }

    for (const pack of Object.values(BUILTIN_PACKS)) {
      for (const char of Object.values(pack.characters)) {
        for (const clip of Object.values(char.customClips ?? {})) {
          const report = validateMotionClipContinuity(clip);
          expect(report.errors, `${char.id}/${clip.id}: ${report.errors.join('; ')}`).toEqual([]);
          expect(report.valid).toBe(true);
        }
      }
    }
  });

  it('guarantees zero-snap transitions across ALL built-in characters & signature commands at 60fps', () => {
    for (const pack of Object.values(BUILTIN_PACKS)) {
      for (const ch of Object.values(pack.characters)) {
        const seq = [
          { type: 'state' as const, id: 'idle', holdMs: 350 },
          { type: 'state' as const, id: 'thinking', holdMs: 500 },
          ...(ch.signatureCommands ?? []).map((cmd) => ({
            type: 'command' as const,
            id: cmd,
            holdMs: 1200,
          })),
          { type: 'state' as const, id: 'working:code', holdMs: 550 },
          { type: 'state' as const, id: 'failed', holdMs: 550 },
          { type: 'command' as const, id: 'wave', holdMs: 950 },
          { type: 'state' as const, id: 'idle', holdMs: 400 },
        ];
        const report = validateTransitionSmoothness(ch, seq);
        expect(report.errors, `${ch.id}: ${report.errors.join('; ')}`).toEqual([]);
        expect(report.valid).toBe(true);
      }
    }
  });

  it('freezes dynamic motion under reduceMotion and resumes cleanly via command queue', () => {
    const owl = defaultRegistry.getCharacter('pixel-buddy', 'owl');
    const ctrl = new VoxletActorController(owl, 'thinking', UNIVERSAL_CLIPS, 0);

    const fStatic1 = ctrl.sample({ nowMs: 100, reduceMotion: true });
    const fStatic2 = ctrl.sample({ nowMs: 900, reduceMotion: true });
    expect(fStatic1.pose).toEqual(fStatic2.pose);
    expect(fStatic1.needsContinuousFrame).toBe(false);

    ctrl.runSequence(['jump', 'owl:head_360'], 1000);
    const duringFirst = ctrl.sample({ nowMs: 1200 });
    expect(duringFirst.clipId).toBe('jump');
    expect(duringFirst.isCommandActive).toBe(true);

    const duringSecond = ctrl.sample({ nowMs: 1850 });
    expect(duringSecond.clipId).toBe('owl:head_360');

    const afterDone = ctrl.sample({ nowMs: 3600 });
    expect(afterDone.clipId).toBe('thinking');
    expect(afterDone.isCommandActive).toBe(false);
  });
});
