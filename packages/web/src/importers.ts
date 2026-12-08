import {
  parseSpriteStackStrip,
  type SpriteStackStripOptions,
  type VoxelSource,
} from '@voxlet/core';

export type SpriteStripImageSource = HTMLImageElement | HTMLCanvasElement | ImageBitmap;

export function loadSpriteStackFromImage(
  image: SpriteStripImageSource,
  opts: SpriteStackStripOptions
): Extract<VoxelSource, { kind: 'rgba-slices' }> {
  const width =
    image instanceof HTMLImageElement ? image.naturalWidth || image.width : image.width;
  const height =
    image instanceof HTMLImageElement ? image.naturalHeight || image.height : image.height;

  if (width <= 0 || height <= 0) {
    throw new Error(`Invalid sprite strip image dimensions: ${width}x${height}`);
  }

  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext('2d');
  if (!ctx) {
    throw new Error('Failed to acquire 2D context for sprite strip import.');
  }
  ctx.imageSmoothingEnabled = false;
  ctx.drawImage(image, 0, 0, width, height);
  const imgData = ctx.getImageData(0, 0, width, height);
  return parseSpriteStackStrip(new Uint8Array(imgData.data.buffer), width, height, opts);
}
