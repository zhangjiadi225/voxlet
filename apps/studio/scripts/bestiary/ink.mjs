import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { ffmpeg } from '../featured/images.mjs';

// Keep the original transparent canvas. In particular the one-footed bird,
// puff and whale have different ground lines. Work on whole RGBA pixels.
export function originals(directory, card) {
  const files = card.frames.map(name => readFileSync(join(directory, name)));
  const width = files[0].readUInt32BE(16), height = files[0].readUInt32BE(20);
  const bytes = ffmpeg(['-f', 'image2pipe', '-c:v', 'png', '-i', 'pipe:0',
    '-pix_fmt', 'rgba', '-f', 'rawvideo'], Buffer.concat(files));
  if (height !== 128 || files.length !== 20 || bytes.length !== files.length * width * height * 4) {
    throw Error(`Check drawing registration for ${card.id}`);
  }
  const pixels = new Uint32Array(bytes.buffer, bytes.byteOffset, bytes.length / 4);
  return files.map((_, i) => ({
    width, height, pixels: pixels.slice(i * width * height, (i + 1) * width * height),
  }));
}

// Take loose ink (thought bubbles, notes, stars and sleep letters) off the
// master so each can follow a secondary path after the body has settled.
export function separate(drawing) {
  const { width, pixels } = drawing;
  const visited = new Uint8Array(pixels.length);
  const marks = [];
  for (let i = 0; i < pixels.length; i++) {
    if (visited[i] || !pixels[i]) continue;
    const group = [i];
    visited[i] = 1;
    for (const p of group) {
      for (const j of [p - width, p + width, p - 1, p + 1, p - width - 1, p - width + 1, p + width - 1, p + width + 1]) {
        if (!visited[j] && pixels[j]) {
          group.push(j);
          visited[j] = 1;
        }
      }
    }
    if (group.length < 3 || group.length > 190) continue;
    const x = group.map(p => p % width), y = group.map(p => Math.floor(p / width));
    const left = Math.min(...x), top = Math.min(...y);
    const w = Math.max(...x) - left + 1, h = Math.max(...y) - top + 1;
    const ink = new Uint32Array(w * h);
    for (const p of group) {
      ink[p % width - left + (Math.floor(p / width) - top) * w] = pixels[p];
      pixels[p] = 0;
    }
    marks.push({ left, top, width: w, height: h, pixels: ink });
  }
  return marks;
}
