// Shared by the example host and Studio's offline card preparation. Decode
// through the engine's reader so neither consumer needs a private wire parser.
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { homedir } from 'node:os';
import { delimiter, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const dex = fileURLToPath(new URL('.', import.meta.url));
const root = resolve(dex, '../../..');
const target = resolve(process.env.CARGO_TARGET_DIR || join(root, 'target'));
const reader = join(target, 'debug', process.platform === 'win32' ? 'shanhai-cards.exe' : 'shanhai-cards');
const artwork = process.env.VOXLET_ARTWORK_DIR;

export function buildReader() {
  if (artwork) return;
  const cargoBin = join(process.env.CARGO_HOME || join(homedir(), '.cargo'), 'bin');
  const env = { ...process.env, PATH: [process.env.PATH, cargoBin].join(delimiter) };
  execFileSync('cargo', ['build', '--locked', '--manifest-path', join(dex, 'extract/Cargo.toml'),
    '--target-dir', target], { env, stdio: 'inherit' });
}

// Keys are the original recipe paths. No generated files remain in the checkout.
export function readCards(id) {
  const source = join(dex, 'creatures', id);
  const pack = JSON.parse(readFileSync(join(source, 'pack.json')));
  const images = new Map();
  const dir = artwork ? resolve(artwork, relative(root, source)) : mkdtempSync(join(target, 'shanhai-'));
  try {
    if (!artwork) execFileSync(reader, [join(source, 'pack.vxpack'), dir]);
    for (const [i, card] of pack.cards.entries()) {
      const names = card.frames.length ? card.frames : [card.file];
      for (const [j, name] of names.entries()) {
        images.set(name, readFileSync(join(dir, artwork ? name : i + '-' + j + '.png')));
      }
    }
    return { source, pack, images };
  } finally {
    if (!artwork) rmSync(dir, { recursive: true, force: true });
  }
}
