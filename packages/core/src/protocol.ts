import type { VoxletUri } from './types.js';

const URI_REGEX = /^(voxlet|pixel):([a-z0-9-]+)\/([a-z0-9-]+)(?:\?palette=([a-z0-9-]+))?$/i;

export function isVoxletUri(uri: string | null | undefined): boolean {
  if (!uri) return false;
  return uri.startsWith('voxlet:') || uri.startsWith('pixel:');
}

export function parseVoxletUri(uri: string | null | undefined): VoxletUri | null {
  if (!uri) return null;
  const trimmed = uri.trim();
  const match = URI_REGEX.exec(trimmed);
  if (!match) return null;
  return {
    scheme: match[1].toLowerCase() as 'voxlet' | 'pixel',
    packId: match[2],
    charId: match[3],
    paletteId: match[4],
  };
}

export function formatVoxletUri(opts: {
  packId: string;
  charId: string;
  paletteId?: string;
  scheme?: 'voxlet' | 'pixel';
}): string {
  const scheme = opts.scheme ?? 'voxlet';
  const base = `${scheme}:${opts.packId}/${opts.charId}`;
  return opts.paletteId ? `${base}?palette=${opts.paletteId}` : base;
}
