import { accessSync, chmodSync, constants, existsSync, readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { brotliDecompressSync } from 'node:zlib';

const require = createRequire(import.meta.url);
export const pkg = require('../package.json');

export function releasePayload(name, options) {
  if (pkg.private) throw new Error('Agent setup requires a packed @voxlet/cli release.');
  return require('../release.cjs').acquire(pkg, name, options);
}

export function resolveVoxletBinary() {
  const override = process.env.VOXLET_BIN_PATH;
  if (override && existsSync(override)) return override;

  const key = process.platform + '-' + process.arch;
  const bin = process.platform === 'win32' ? 'voxlet.exe' : 'voxlet';
  if (pkg.private) {
    const target = join(dirname(fileURLToPath(import.meta.url)), '../../../target');
    const built = join(target, 'cli-' + key, bin);
    if (existsSync(built)) return built;
    const local = join(target, 'release', bin);
    if (existsSync(local)) return local;
    throw new Error('Run cargo xtask package-cli to build the local Voxlet CLI.');
  }

  const asset = 'voxlet-' + key + '.br';
  if (!pkg.voxletAssets?.[asset]) {
    throw new Error(`Unsupported Voxlet platform ${key}. Set VOXLET_BIN_PATH to your local build.`);
  }
  const dir = releasePayload(asset, {
    unpack(file, payload) {
      const binary = join(payload, bin);
      writeFileSync(binary, brotliDecompressSync(readFileSync(file)));
      chmodSync(binary, 0o755);
    },
  });
  const binary = join(dir, bin);
  accessSync(binary, constants.X_OK);
  return binary;
}
