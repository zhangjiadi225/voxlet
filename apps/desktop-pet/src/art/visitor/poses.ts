import type { VoxletPixelGridRecipe } from '@voxlet/web';
import poses from './poses.pixel.json' with { type: 'json' };

const recipe: VoxletPixelGridRecipe = poses;
const colors = Object.fromEntries(
  Object.entries(recipe.palette).map(([key, hex]) => {
    const rgb = parseInt(hex.slice(1), 16);
    return [key, [rgb >> 16, (rgb >> 8) & 255, rgb & 255, 255]];
  })
);

type Pose = 'arrival' | 'seated';

// This path has to work even when the WebAssembly player cannot initialize.
export function posePixels(id: Pose) {
  const clip = poses.clips.find((clip) => clip.id === id)!;
  const rows = recipe.frames[clip.start_frame];
  const width = rows[0].length;
  const height = rows.length;
  const pixels = new Uint8ClampedArray(width * height * 4);
  rows.forEach((row, y) => {
    for (let x = 0; x < row.length; x++) {
      if (row[x] !== '.') pixels.set(colors[row[x]], (y * width + x) * 4);
    }
  });
  return { width, height, pixels };
}

export function poseCanvas(id: Pose) {
  const { width, height, pixels } = posePixels(id);
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  canvas.getContext('2d')!.putImageData(new ImageData(pixels, width, height), 0, 0);
  return canvas;
}
