import { fileURLToPath } from 'node:url';
import { readPreview } from '../../../scripts/authoring/preview-card.mjs';
import { rgbaAnimation, rgbaPng } from '../../../scripts/authoring/rgba-png.mjs';
import { cardPreviews } from '../../vite/card-previews.mjs';

// The interface belongs to Studio. Community previews stay in showcase/
// and are only exposed to the browser as non-commercial previews.
const files = new Map();
function include(directory, names) {
  for (const name of names) {
    files.set('media/' + name + '.png', fileURLToPath(new URL(directory + name + '.vxc.br', import.meta.url)));
  }
}
include('../art/interface/', ['stars', 'placeholder-video-particle', 'placeholder-voxel-3d', 'placeholder-vxc-bundle']);
include('../../../showcase/previews/', [
  'deepseek-whale-coding', 'deepseek-whale-eat-rice', 'deepseek-whale-idle', 'deepseek-whale-pout',
  'qingming-living-scroll',
]);

// Extract the unlit samples before the renderer applies any camera or lighting.
// Keep the native key order and hold times, including the last hold of the loop.
function renderPreview(Engine, file) {
  const engine = Engine.createHeadless();
  try {
    engine.loadVxc(readPreview(file));
    const { cardWidth: width, cardHeight: height, cardCodec, totalFrames, clips } =
      JSON.parse(engine.getInspectionMetaJson());
    if (cardCodec !== 'rgba8') throw Error('Expected a full-colour card in ' + file);
    if (totalFrames === 1) return rgbaPng(width, height, engine.getFrameRgba(0));
    const [clip] = clips;
    if (clips.length !== 1 || clip.loopMode !== 'Loop' || clip.keyframeTimesMs[0] !== 0) {
      throw Error('Expected one looping preview in ' + file);
    }
    const times = clip.keyframeTimesMs;
    const delays = times.map((time, i) => (times[i + 1] ?? clip.durationMs) - time);
    return rgbaAnimation(width, height, delays, i => engine.getFrameRgba(clip.keyframeIndices[i]));
  } finally {
    engine.free();
  }
}

export function studioPreviews(wasmDir) {
  return cardPreviews(wasmDir, files, renderPreview);
}
