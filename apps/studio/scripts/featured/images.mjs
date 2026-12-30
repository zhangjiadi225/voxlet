// Only the optional authoring pass can read the local plates.
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const options = { maxBuffer: 48 * 1024 * 1024 };
export function ffmpeg(args, input) {
  return execFileSync('ffmpeg', ['-v', 'error', ...args, 'pipe:1'], { ...options, input });
}
export function plate(id) {
  const root = process.env.VOXLET_ARTWORK_DIR;
  if (!root) throw Error('Rebuilding artwork requires VOXLET_ARTWORK_DIR. Omit --from-art to use the supplied scenes.');
  const bytes = readFileSync(join(root, 'apps/studio/art/featured', id + '.png'));
  const data = ffmpeg(['-i', 'pipe:0', '-frames:v', '1', '-pix_fmt', 'rgba', '-f', 'rawvideo'], bytes);
  return { data, width: bytes.readUInt32BE(16), height: bytes.readUInt32BE(20) };
}
