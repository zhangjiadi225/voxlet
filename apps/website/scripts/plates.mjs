import { basename } from 'node:path';
import { fileURLToPath } from 'node:url';
import { readPreview } from '../../../scripts/authoring/preview-card.mjs';
import { rgbaPng } from '../../../scripts/authoring/rgba-png.mjs';
import { cardPreviews } from '../../vite/card-previews.mjs';

// The native cards stay outside public/. Browsers only need a canvas
// surface, including on the first frame before WebGPU has been probed.
const plates = new Map(['harbor', 'islands', 'horizon', 'stride'].map(name => [
  'art/' + name + '.png', fileURLToPath(new URL('../assets/plates/' + name + '.vxc.br', import.meta.url)),
]));

export function readPlate(Engine, file) {
  const engine = Engine.createHeadless();
  try {
    engine.loadVxc(readPreview(file));
    const { cardWidth: w, cardHeight: h, totalFrames, cardCodec } = JSON.parse(engine.getInspectionMetaJson());
    const stride = basename(file) === 'stride.vxc.br';
    const columns = stride ? 13 : 1;
    if (cardCodec !== 'rgba8' || totalFrames !== columns ** 2 ||
        (stride ? w !== 384 || h !== 384 : w !== 1672 || h !== 941)) {
      throw Error('Unexpected website card layout: ' + file);
    }
    if (!stride) return { width: w, height: h, rgba: engine.getFrameRgba(0) };

    // Preserve every cell, including the unused cells at the end of the last row.
    const width = w * columns, height = h * columns;
    const rgba = new Uint8Array(width * height * 4);
    for (let i = 0; i < totalFrames; i++) {
      const cell = engine.getFrameRgba(i);
      if (cell.length !== w * h * 4) throw Error('Missing courier exposure ' + i);
      const origin = (Math.floor(i / columns) * h * width + (i % columns) * w) * 4;
      for (let row = 0; row < h; row++) {
        rgba.set(cell.subarray(row * w * 4, (row + 1) * w * 4), origin + row * width * 4);
      }
    }
    return { width, height, rgba };
  } finally {
    engine.free();
  }
}

function mark() {
  const steps = [0, 1, 2].map(i => `M${5 + 9*i} ${22 - 9*i}h9v9h-9z`);
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 36 36">
    <rect width="36" height="36" rx="7" fill="#081936"/>
    <path d="${steps.join('')}" fill="#fff6e4"/>
  </svg>`;
}

export function canvasPlates(dir) {
  return cardPreviews(dir, plates, (Engine, file) => {
    const { width, height, rgba } = readPlate(Engine, file);
    return rgbaPng(width, height, rgba);
  }, new Map([['mark.svg', mark()]]));
}
