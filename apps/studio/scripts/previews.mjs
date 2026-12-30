import { fileURLToPath } from 'node:url';
import { readPreview } from '../../../scripts/authoring/preview-card.mjs';
import { rgbaPng } from '../../../scripts/authoring/rgba-png.mjs';
import { cardPreviews } from '../../vite/card-previews.mjs';

// Only the interface uses decoded cards. The main viewport always plays a scene.
const names = ['stars', 'placeholder-video-particle', 'placeholder-voxel-3d', 'placeholder-vxc-bundle'];
const files = new Map(names.map(name => [
  'media/' + name + '.png', fileURLToPath(new URL('../art/interface/' + name + '.vxc.br', import.meta.url)),
]));

function renderPreview(Engine, file) {
  const engine = Engine.createHeadless();
  try {
    engine.loadVxc(readPreview(file));
    const { cardWidth: width, cardHeight: height, cardCodec, totalFrames } =
      JSON.parse(engine.getInspectionMetaJson());
    if (cardCodec !== 'rgba8' || totalFrames !== 1) throw Error('Expected one full-colour interface card in ' + file);
    return rgbaPng(width, height, engine.getFrameRgba(0));
  } finally {
    engine.free();
  }
}

export function studioPreviews(wasmDir) {
  return cardPreviews(wasmDir, files, renderPreview);
}
