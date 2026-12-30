// Decode the authored plates once, during Studio asset preparation. The web
// player only downloads the compact scene, never the lossless masters.
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';

const options = { maxBuffer: 48 * 1024 * 1024 };
export function ffmpeg(args, input) {
  return execFileSync('ffmpeg', ['-v', 'error', ...args, 'pipe:1'], { ...options, input });
}
export function plate(id) {
  const bytes = readFileSync(new URL('../../art/featured/' + id + '.png', import.meta.url));
  const data = ffmpeg(['-i', 'pipe:0', '-frames:v', '1', '-pix_fmt', 'rgba', '-f', 'rawvideo'], bytes);
  return { data, width: bytes.readUInt32BE(16), height: bytes.readUInt32BE(20) };
}
