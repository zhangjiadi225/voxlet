import assert from 'node:assert/strict';
import { after, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { createServer } from 'vite';

// Load the same JSON camera, rig and layout inputs as the site. The only
// pixel read is the small debris palette at the first frame of dissolution.
let reads = 0;
globalThis.document = { createElement: () => ({ getContext: () => ({
  drawImage() {},
  getImageData(x, y, w, h) {
    ++reads;
    return { data: new Uint8Array(w * h * 4).fill(127) };
  },
}) }) };
const vite = await createServer({
  root: fileURLToPath(new URL('..', import.meta.url)), configFile: false,
  server: { middlewareMode: true, hmr: false, watch: null }, optimizeDeps: { noDiscovery: true },
});
after(async () => { await vite.close(); delete globalThis.document; });
const { sample, release, dark, worldAt, end, sillClip, crouch, leap } = await vite.ssrLoadModule('/src/story/shots.ts');
const { frameSkipped } = await vite.ssrLoadModule('/src/story/assets.ts');
const { dissolve } = await vite.ssrLoadModule('/src/journey/dissolve.ts');
const { sky } = await vite.ssrLoadModule('/src/journey/world.ts');
const { tide } = await vite.ssrLoadModule('/src/journey/tide.ts');
const screen = { width: 960, height: 540, portrait: false };

function compositor() {
  return {
    layers: new Map(), quads: [], draws: 0,
    upload(id, texture) { this.layers.set(id, texture); },
    remove(id) { this.layers.delete(id); },
    quad(x, y, w, h, options) { this.quads.push({ x, y, w, h, ...options }); },
    draw() { ++this.draws; return true; },
  };
}

test('one debris palette survives reverse seeks, reloads on resize, and is released at the cut', () => {
  const draw = dissolve(4);
  const c = compositor();
  function frame(ms, viewport = screen) {
    const f = sample(viewport, ms, ms, false, [0, 0]);
    c.quads.length = 0;
    draw(c, {}, f);
    const debris = [];
    f.fragments?.({ rect: (...rect) => debris.push(rect) });
    return { debris, mask: c.quads[0] };
  }
  assert.equal(frame(release - 1).mask, undefined);
  const a = frame(release + 420);
  assert.equal(a.mask.texture, 4);
  assert.equal(a.mask.blend, 'in');
  assert.equal(a.mask.mask.invert, true);
  assert.equal(a.mask.mask.precision, 16);
  assert.ok(c.layers.get(4).rgba.some((n, i) => i % 4 === 1 && n !== 0));
  assert.ok(a.debris.some(p => p[4].color === 0x7f7f7f && p[4].depth === .995));
  assert.ok(frame(release + 660).mask.mask.time > a.mask.mask.time);
  assert.deepEqual(frame(release + 420), a);
  assert.equal(reads, 1);
  assert.equal(c.draws, 1);
  const portrait = { width: 390, height: 844, portrait: true };
  const original = c.draw;
  c.draw = () => false;
  assert.throws(() => frame(release + 420, portrait), reason => reason === frameSkipped);
  assert.equal(reads, 1);
  c.draw = original;
  assert.equal(frame(release + 420, portrait).mask.w, portrait.width);
  assert.equal(reads, 2);
  assert.equal(c.layers.size, 1);
  frame(dark);
  assert.equal(c.layers.size, 0);
  assert.deepEqual(frame(release + 420), a);
  assert.equal(reads, 3);
});

test('sill occlusion follows its projected position through crouch and reopens after the jump', () => {
  const clip = (ms, y) => sillClip({ ...screen, ms, sill: [0, y] });
  assert.equal(clip(crouch - 1, 270), 1);
  assert.equal(clip(crouch, 270), .5);
  assert.equal(clip(leap, 405), .75);
  assert.equal(clip(leap, -1), 0);
  assert.equal(clip(leap, 900), 1);
  assert.equal(clip(leap + 40, 270), 1);
  assert.equal(clip(crouch, 270), .5);
});

test('the aperture clears the outer frame, and island edges fade before the sky is placed behind', () => {
  const plates = ['night', 'dawn', 'shade', 'haze', 'stars', 'horizon'];
  const cast = { edits: {}, sources: new Map(plates.map(id => [id, { pivot: [0, 0], tiles: [{ width: 32, height: 24 }] }])) };
  const c = compositor();
  const landscape = { render: (ctx, texture, progress) => ctx.upload(texture, progress) };
  const view = { width: 390, height: 844, portrait: true };
  const draw = (ms, progress) => {
    c.quads.length = 0;
    sky(c, sample(view, ms, ms, true, [0, 0]), { progress, x: 0, ground: 600, age: -900, scale: 1 }, landscape, cast);
  };
  draw(worldAt, 0);
  assert.equal(c.layers.size, 0);
  assert.equal(c.quads.at(-5).gradient.axis, 'radial');
  assert.equal(c.quads.at(-5).blend, 'in');
  assert.ok(c.quads.slice(-4).every(q => q.blend === 'out'));
  draw(end, 1);
  assert.equal(c.layers.get(1), 1);
  assert.equal(c.quads[0].texture, 1);
  const background = c.quads.findIndex(q => q.blend === 'behind');
  const ramps = c.quads.slice(1, background);
  assert.equal(ramps.filter(q => q.blend === 'out' && q.gradient.axis === 'v').length, 2);
  assert.ok(!c.quads.some(q => q.gradient?.axis === 'radial'));
});

test('reflected scanlines sample successively higher source rows, reduced motion freezes the glints', () => {
  const frame = sample(screen, end, 0, true, [0, 0]);
  frame.view = { x: 0, y: 0, scale: .5 };
  const render = time => {
    const c = compositor();
    tide(c, 17, { ...frame, time });
    return c.quads;
  };
  const still = render(0);
  const bands = still.filter(q => q.texture === 17);
  assert.ok(bands.length > 40);
  assert.ok(bands.slice(1).every((q, i) => q.y > bands[i].y && q.uv[1] < bands[i].uv[1]));
  assert.equal(still.length - bands.length, 1 + 375);
  assert.deepEqual(render(500), still);
  frame.reduced = false;
  assert.notEqual(render(500)[1].x, still[1].x);
});
