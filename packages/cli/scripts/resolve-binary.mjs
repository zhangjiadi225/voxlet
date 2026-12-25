import { existsSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const require = createRequire(import.meta.url);
const __dirname = dirname(fileURLToPath(import.meta.url));

/** Registry mapping Node `<platform>-<arch>` keys to prebuilt `@voxlet/cli-*` npm packages. */
export const CLI_PLATFORM_PACKAGES = {
  'darwin-arm64': { pkg: '@voxlet/cli-darwin-arm64', bin: 'bin/voxlet' },
  'darwin-x64': { pkg: '@voxlet/cli-darwin-x64', bin: 'bin/voxlet' },
  'linux-arm64': { pkg: '@voxlet/cli-linux-arm64', bin: 'bin/voxlet' },
  'linux-x64': { pkg: '@voxlet/cli-linux-x64', bin: 'bin/voxlet' },
  'win32-x64': { pkg: '@voxlet/cli-win32-x64', bin: 'bin/voxlet.exe' },
};

export function resolveVoxletBinary() {
  const override = process.env.VOXLET_BIN_PATH;
  if (override && existsSync(override)) {
    return override;
  }

  const key = `${process.platform}-${process.arch}`;
  const entry = CLI_PLATFORM_PACKAGES[key];
  if (entry) {
    try {
      const resolved = require.resolve(`${entry.pkg}/${entry.bin}`);
      if (existsSync(resolved)) {
        return resolved;
      }
    } catch {
      // Optional dependency not installed; fall through to monorepo binary check.
    }
  }

  // Monorepo local development fallback (`target/release/voxlet`).
  const binName = process.platform === 'win32' ? 'voxlet.exe' : 'voxlet';
  const monorepoBin = join(__dirname, '..', '..', '..', 'target', 'release', binName);
  if (existsSync(monorepoBin)) {
    return monorepoBin;
  }

  const supported = Object.keys(CLI_PLATFORM_PACKAGES).join(', ');
  if (!entry) {
    throw new Error(
      `Unsupported platform "${key}" for @voxlet/cli. Supported prebuilt platforms: ${supported}. ` +
        `Set VOXLET_BIN_PATH or build from source via "cargo build --release -p voxlet-cli".`
    );
  }
  throw new Error(
    `Could not locate prebuilt binary package "${entry.pkg}" for platform "${key}". ` +
      `Ensure optional dependencies are enabled (do not pass --no-optional), ` +
      `or set VOXLET_BIN_PATH / run "cargo xtask package-cli".`
  );
}
