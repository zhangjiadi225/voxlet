import { readFileSync, writeFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { loadEngine } from './engine.mjs';
import { rgbaPng } from './rgba-png.mjs';

// A layer manifest keeps the artist's crop, frame names, anchors and tracks.
// The companion VXC owns all pixel data, including shared and cropped cards.
export function layerManifest(source, actor) {
  for (const rep of Object.values(source.representations)) {
    if (!rep.live) continue;
    if (!actor) throw Error('Missing drawing actor for ' + source.entity_id);
    rep.live.actor = actor;
    for (const tile of Object.values(rep.live.tiles)) {
      const header = Buffer.from(tile.png.slice(0, 32), 'base64');
      if (header.toString('ascii', 12, 16) !== 'IHDR') throw Error('Missing tile header');
      tile.size = [header.readUInt32BE(16), header.readUInt32BE(20)];
      delete tile.png;
    }
  }
  return source;
}

export function restoreSource(engine, manifest) {
  const source = structuredClone(manifest);
  for (const rep of Object.values(source.representations)) {
    if (!rep.live) continue;
    const { actor, layers, tiles } = rep.live;
    const [width, height] = rep.canvas;
    for (const layer of layers) {
      for (const [frame, name] of layer.frames.entries()) {
        const tile = tiles[name];
        if (tile.png) continue; // Repeated exposure of the same drawing.
        const [x, y] = tile.origin ?? [0, 0];
        const [w, h] = tile.size;
        const bytes = engine.getLayerFrameRgba(actor, layer.part, frame);
        if (bytes.length !== width * height * 4 || x < 0 || y < 0 || x + w > width || y + h > height) {
          throw Error('Invalid drawing ' + [actor, layer.part, name].join('/'));
        }
        let crop = bytes;
        if (w !== width || h !== height) {
          crop = new Uint8Array(w * h * 4);
          for (let row = 0; row < h; row++) {
            const start = ((y + row) * width + x) * 4;
            crop.set(bytes.subarray(start, start + w * 4), row * w * 4);
          }
        }
        tile.png = rgbaPng(w, h, crop).toString('base64');
        delete tile.size;
      }
    }
    if (Object.values(tiles).some(tile => !tile.png)) throw Error('Unbound tile in ' + actor);
    delete rep.live.actor;
  }
  return source;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [scene, manifest, output] = process.argv.slice(2);
  if (!output) throw Error('Usage: layer-source.mjs scene.vxc manifest.json output.json');
  const Engine = await loadEngine(process.env.VOXLET_WASM_DIR || 'target/wasm-compiler');
  const engine = Engine.createHeadless();
  try {
    engine.loadVxc(readFileSync(scene));
    const source = restoreSource(engine, JSON.parse(readFileSync(manifest)));
    writeFileSync(output, JSON.stringify(source) + '\n');
  } finally {
    engine.free();
  }
}
