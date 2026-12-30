import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { VoxletEffects } from '@voxlet/web/runtime';
import { parseColor, ParticleBrush, rect, glow, withClip, withCutout } from '../src/art/pixels.ts';
import { drawScene, portrait } from '../src/art/drawScene.ts';
import { residentRecipe } from '../src/art/resident.ts';
import { character, house } from '../src/world/change.ts';
import { height, width } from '../src/world/space.ts';

const STRIDE = 16;
const MAX_INSTANCES = 65536;

function assertValidBatch(fx) {
  const data = fx.packed();
  assert.equal(data.length, fx.count * STRIDE);
  assert.ok(fx.count < MAX_INSTANCES, `instance count ${fx.count} exceeded limit`);
  for (let i = 0; i < data.length; i += STRIDE) {
    for (let k = 0; k < STRIDE; k++) assert.ok(Number.isFinite(data[i + k]), `non-finite at ${i + k}`);
    assert.ok(data[i + 6] >= 0 && data[i + 6] <= 1, `depth out of range at ${i}`);
    assert.ok(data[i + 7] >= 0 && data[i + 7] <= 1, `inner out of range at ${i}`);
    for (let k = 8; k < 12; k++) {
      assert.ok(data[i + k] >= 0 && data[i + k] <= 1, `rgba out of range at ${i + k}: ${data[i + k]}`);
    }
  }
}

test('parseColor decodes hex and rgb strings with exact channel precision', () => {
  assert.deepEqual(parseColor('#ff8000'), { color: 0xff8000, alpha: 1 });
  assert.deepEqual(parseColor('#ff800080'), { color: 0xff8000, alpha: 0x80 / 255 });
  assert.deepEqual(parseColor('#f80'), { color: 0xff8800, alpha: 1 });
  assert.deepEqual(parseColor('#f808'), { color: 0xff8800, alpha: 0x88 / 255 });
  assert.deepEqual(parseColor('rgb(42, 55, 89)'), { color: (42 << 16) | (55 << 8) | 89, alpha: 1 });
  assert.deepEqual(parseColor('rgba(256, -3, 127.5, .25)'), { color: 0xff0080, alpha: .25 });
  for (const malformed of ['#0gz', '#fffz', '#ffxxff', '#abcdea0q', 'rgb(., 2, 3)', 'rgba(0, 1, 2, .1.)']) {
    assert.throws(() => parseColor(malformed), /Unsupported color/);
  }
  assert.throws(() => parseColor('not-a-color'));
});

test('ParticleBrush packs center-based rects, clips arches, splits cutouts and culls glows', () => {
  const fx = new VoxletEffects(200, 100);
  const brush = new ParticleBrush(fx);

  // Exact center coordinate packing and negative dimension normalization.
  rect(brush, 40, 20, -20, 10, '#336699');
  assert.equal(fx.count, 1);
  const first = [...fx.packed()];
  // Rect spans x=[20, 40], y=[20, 30] -> center (30, 25), half-size (10, 5)
  assert.ok(Math.abs(first[0] - 30 / 200) < 1e-6);
  assert.ok(Math.abs(first[1] - 25 / 100) < 1e-6);
  assert.ok(Math.abs(first[2] - 10 / 200) < 1e-6);
  assert.ok(Math.abs(first[5] - 5 / 100) < 1e-6);
  assert.equal(first[12], 1);

  // Cutout splits overlapping rectangle into 4 mutually disjoint regions.
  fx.clear();
  withCutout(brush, 50, 25, 40, 30, () => {
    rect(brush, 20, 10, 100, 60, '#ffffff');
  });
  assert.equal(fx.count, 4);
  assertValidBatch(fx);

  // Arch clipping trims top corners and produces multiple row strips.
  fx.clear();
  withClip(brush, 40, 10, 80, 60, () => {
    rect(brush, 40, 10, 80, 60, '#aabbcc');
  }, 20);
  assert.ok(fx.count > 1);
  assertValidBatch(fx);

  // Radial glow sets falloff=1 and culls fully offscreen circles.
  fx.clear();
  glow(brush, -50, 50, 20, '#ffdd8880');
  assert.equal(fx.count, 0);
  glow(brush, 100, 50, 25, '#ffdd8880');
  assert.equal(fx.count, 1);
  assert.equal(fx.packed()[12], 0);
  assert.equal(fx.packed()[13], 1);
  assertValidBatch(fx);
});

test('drawScene renders portrait, all interiors, all biomes, furniture and resident poses without Canvas2D', () => {
  const fx = new VoxletEffects(width, height);
  const baseResident = character(42, 'fox');
  const baseRecipe = residentRecipe(baseResident);

  // Portrait with and without known resident.
  for (const known of [false, true]) {
    fx.clear();
    portrait(new ParticleBrush(fx), 400, known);
    assert.ok(fx.count > 100);
    assertValidBatch(fx);
  }

  // Every interior style, wall treatment, window shape, weather, door state and wallpaper.
  const styles = ['cedar', 'moss', 'ocean', 'rose', 'midnight'];
  const walls = ['timber', 'brick', 'plaster'];
  const windows = ['wide', 'arch', 'pair'];
  const weathers = ['clear', 'rain', 'snow', 'sunset', 'night'];
  const wallpaper = [[0, 0, 8, 8, '#445566'], [8, 8, 12, 4, '#eeddcc']];
  for (const style of styles) {
    for (const wall of walls) {
      for (const win of windows) {
        const home = { ...house(7, style), wall, window: win, wallpaper };
        const world = { resident: baseResident, home, here: 'home', places: [], items: [], using: null };
        for (const weather of weathers) {
          drawScene(fx, {
            world,
            recipe: baseRecipe,
            active: 'idle',
            weather,
            compact: false,
            portraitOnly: false,
            drawActor: true,
            ms: 1200,
            now: 1200,
          });
          assert.ok(fx.count > 50);
          assertValidBatch(fx);
        }
      }
    }
  }

  // Every furnishing kind including motif clamping and active states.
  const kinds = ['chair', 'books', 'lamp', 'plant', 'table', 'bed', 'bench', 'pier', 'art'];
  const motif = [[0, 0, 40, 40, '#228866'], [28, 28, 12, 12, '#ffaa22']];
  const home = house(19, 'cedar');
  const items = kinds.slice(0, 8).map((kind, slot) => ({
    id: 'item-' + slot,
    name: kind,
    kind,
    color: '#c06a4c',
    slot,
    place: 'home',
    seed: 100 + slot,
    variant: slot % 3 === 0 ? 'round' : slot % 3 === 1 ? 'carved' : 'simple',
    active: true,
    ...(slot === 7 ? { motif } : {}),
  }));
  const artItem = {
    id: 'art-1',
    name: 'art',
    kind: 'art',
    color: '#d98866',
    slot: 7,
    place: 'home',
    seed: 200,
    variant: 'simple',
    active: false,
  };
  drawScene(fx, {
    world: { resident: baseResident, home, here: 'home', places: [], items, using: items[0].id },
    recipe: baseRecipe,
    active: 'read',
    weather: 'clear',
    compact: false,
    portraitOnly: false,
    drawActor: false,
    ms: 500,
    now: 500,
  });
  const withoutActor = fx.count;
  drawScene(fx, {
    world: { resident: baseResident, home, here: 'home', places: [], items: [...items.slice(0, 7), artItem], using: null },
    recipe: baseRecipe,
    active: 'idle',
    weather: 'clear',
    compact: false,
    portraitOnly: false,
    drawActor: true,
    ms: 500,
    now: 500,
  });
  assert.ok(fx.count > withoutActor);
  assertValidBatch(fx);

  // Every outdoor biome and weather, confirming animated precipitation/water changes output.
  const biomes = ['sea', 'forest', 'snow', 'garden', 'lake', 'mountain'];
  for (const biome of biomes) {
    const place = { id: 'p', name: biome, biome, parent: 'home', seed: 55, accent: '#548058' };
    const world = { resident: baseResident, home, here: 'p', places: [place], items: [], using: null };
    for (const weather of weathers) {
      drawScene(fx, {
        world,
        recipe: baseRecipe,
        active: 'idle',
        weather,
        compact: false,
        portraitOnly: false,
        drawActor: true,
        ms: 0,
        now: 0,
      });
      const frame0 = new Float32Array(fx.packed());
      assertValidBatch(fx);

      drawScene(fx, {
        world,
        recipe: baseRecipe,
        active: 'idle',
        weather,
        compact: false,
        portraitOnly: false,
        drawActor: true,
        ms: 1500,
        now: 1500,
      });
      assertValidBatch(fx);
      const frame1 = fx.packed();
      const changed =
        frame0.length !== frame1.length || frame0.some((v, idx) => Math.abs(v - frame1[idx]) > 1e-6);
      assert.ok(changed, `expected animation delta for ${biome}/${weather}`);
    }
  }

  // Every species, compact mode and horizontal flip symmetry.
  for (const species of ['fox', 'cat', 'rabbit', 'dog', 'bear', 'panda']) {
    const p = character(31, species);
    const r = residentRecipe(p);
    const world = { resident: p, home, here: 'home', places: [], items: [], using: null };
    const anchor = drawScene(fx, {
      world,
      recipe: r,
      active: 'walk',
      weather: 'clear',
      compact: true,
      portraitOnly: false,
      drawActor: true,
      ms: 250,
      now: 250,
    });
    assert.deepEqual(anchor, { x: 128, y: 136, scale: 3, left: false });
    assertValidBatch(fx);

    const anchorWalk = drawScene(fx, {
      world,
      recipe: r,
      active: 'walk',
      weather: 'clear',
      compact: true,
      portraitOnly: false,
      drawActor: true,
      ms: 250,
      now: 100,
      motion: {
        start: 0,
        world,
        walk: { points: [{ x: 160, y: 124 }, { x: 80, y: 124 }], travel: false, duration: 1000 },
      },
    });
    assert.equal(anchorWalk.left, true);
    assertValidBatch(fx);
  }
});

test('desktop-pet art runtime is GPU-only with zero Canvas2D or CPU pose fallback references', () => {
  const gpuFiles = [
    '../src/art/Scene.tsx',
    '../src/art/drawScene.ts',
    '../src/art/interior.ts',
    '../src/art/landscape.ts',
    '../src/art/resident.ts',
    '../src/art/pixels.ts',
    '../src/art/visitor/index.tsx',
    '../src/art/visitor/accents.ts',
  ];
  for (const rel of gpuFiles) {
    const src = readFileSync(new URL(rel, import.meta.url), 'utf8');
    assert.doesNotMatch(src, /getContext\(\s*['"]2d['"]\s*\)/, `${rel} must not use Canvas2D`);
    assert.doesNotMatch(src, /poses\.pixel\.json|poseCanvas|posePixels/, `${rel} must not reference CPU pose fallback`);
  }
  for (const host of ['../src/art/Scene.tsx', '../src/art/visitor/index.tsx']) {
    const src = readFileSync(new URL(host, import.meta.url), 'utf8');
    assert.match(src, /\bcreateVoxletLayer\b/, `${host} must use createVoxletLayer`);
  }
});
