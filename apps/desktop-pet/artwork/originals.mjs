import { resolve } from 'node:path';

// Optional authoring tools only. Neither player downloads nor loads the source art.
export function original(...parts) {
  const root = process.env.VOXLET_ARTWORK_DIR;
  if (!root) throw new Error('Set VOXLET_ARTWORK_DIR to the artwork root containing apps/desktop-pet/');
  return resolve(root, 'apps/desktop-pet', ...parts);
}
