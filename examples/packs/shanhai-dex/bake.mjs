// Rebuild the portable packs from a local, repository-relative art tree.
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { readCards } from './cards.mjs';

if (!process.env.VOXLET_ARTWORK_DIR) throw Error('Set VOXLET_ARTWORK_DIR to the root of your local artwork tree.');
const dex = fileURLToPath(new URL('.', import.meta.url));
const target = resolve(process.env.CARGO_TARGET_DIR || join(dex, '../../../target'));
const cli = resolve(process.env.VOXLET_BIN || join(target, 'debug/voxlet'));
const run = (...args) => execFileSync(cli, args, { stdio: 'inherit' });

mkdirSync(target, { recursive: true });
const work = mkdtempSync(join(target, 'shanhai-bake-'));
try {
  for (const entry of readdirSync(join(dex, 'creatures'), { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    const { source, pack, images } = readCards(entry.name);
    const dir = join(work, entry.name);
    mkdirSync(join(dir, 'cards'), { recursive: true });
    mkdirSync(join(dir, 'rigs'));
    for (const [name, bytes] of images) writeFileSync(join(dir, name), bytes);
    for (const name of ['pack.json', ...pack.rigs]) copyFileSync(join(source, name), join(dir, name));
    const output = join(dir, 'pack.vxpack');
    run('pack-build', join(dir, 'pack.json'), '--out', output);
    run('check', output);
    copyFileSync(output, join(source, 'pack.vxpack'));
  }
} finally {
  rmSync(work, { recursive: true, force: true });
}
