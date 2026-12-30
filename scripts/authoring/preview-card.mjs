// Only offline preview cards use this wrapper. The engine and all directly
// playable scenes continue to use ordinary VXC bytes.
import { readFileSync, writeFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { brotliCompressSync, brotliDecompressSync, constants } from 'node:zlib';

export function packPreview(bytes) {
  if (bytes.toString('ascii', 0, 4) !== 'VXC1') throw Error('Expected a Voxlet scene');
  return brotliCompressSync(bytes, { params: { [constants.BROTLI_PARAM_QUALITY]: 10 } });
}

export function readPreview(path) {
  return brotliDecompressSync(readFileSync(path));
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [input, output] = process.argv.slice(2);
  if (!input?.endsWith('.vxc') || !output?.endsWith('.vxc.br')) {
    throw Error('Usage: node scripts/authoring/preview-card.mjs input.vxc output.vxc.br');
  }
  writeFileSync(output, packPreview(readFileSync(input)));
}
