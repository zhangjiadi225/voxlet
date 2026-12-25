#!/usr/bin/env node
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, rmSync, statSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = resolve(__dirname, '..');
const PACK_OUT_DIR = join(REPO_ROOT, 'target', 'npm-pack');

const args = process.argv.slice(2);
const dryRun = args.includes('--dry-run');
const provenance = args.includes('--provenance');
const tagIdx = args.indexOf('--tag');
const distTag = tagIdx >= 0 ? args[tagIdx + 1] : null;
const onlyIdx = args.indexOf('--only');
const onlySet = onlyIdx >= 0 && args[onlyIdx + 1] ? new Set(args[onlyIdx + 1].split(',').map((s) => s.trim())) : null;

const REQUIRED_LICENSES = ['LICENSE'];

/** Ordered publishable package registry (leaf dependencies first). */
const PACKAGES = [
  {
    name: '@voxlet/protocol',
    dir: 'packages/protocol',
    requiredEntries: ['package/dist/index.js', 'package/dist/index.d.ts'],
    readyCheck: ['dist/index.js'],
  },
  {
    name: '@voxlet/web',
    dir: 'packages/web',
    requiredEntries: [
      'package/dist/index.js',
      'package/dist/index.d.ts',
      'package/wasm/voxlet_ffi.js',
      'package/wasm/voxlet_ffi_bg.wasm',
    ],
    readyCheck: ['dist/index.js', 'wasm/voxlet_ffi.js', 'wasm/voxlet_ffi_bg.wasm'],
  },
  {
    name: '@voxlet/native-ios',
    dir: 'packages/native/ios',
    requiredEntries: ['package/index.cjs', 'package/prebuilt/VoxletKit.xcframework/Info.plist'],
    readyCheck: ['prebuilt/VoxletKit.xcframework/Info.plist'],
    optionalPlatform: true,
  },
  {
    name: '@voxlet/native-android',
    dir: 'packages/native/android',
    requiredEntries: [
      'package/index.cjs',
      'package/prebuilt/jniLibs/arm64-v8a/libvoxlet_ffi.so',
      'package/prebuilt/jniLibs/x86_64/libvoxlet_ffi.so',
      'package/prebuilt/java/com/voxlet/VoxletView.kt',
    ],
    readyCheck: [
      'prebuilt/jniLibs/arm64-v8a/libvoxlet_ffi.so',
      'prebuilt/jniLibs/x86_64/libvoxlet_ffi.so',
    ],
    optionalPlatform: true,
  },
  {
    name: '@voxlet/react-native',
    dir: 'packages/react-native',
    requiredEntries: [
      'package/dist/index.js',
      'package/VoxletReactNative.podspec',
      'package/android/build.gradle',
      'package/app.plugin.js',
    ],
    readyCheck: ['dist/index.js'],
  },
  {
    name: '@voxlet/cli-darwin-arm64',
    dir: 'packages/cli-platforms/darwin-arm64',
    requiredEntries: ['package/bin/voxlet'],
    readyCheck: ['bin/voxlet'],
    optionalPlatform: true,
  },
  {
    name: '@voxlet/cli-darwin-x64',
    dir: 'packages/cli-platforms/darwin-x64',
    requiredEntries: ['package/bin/voxlet'],
    readyCheck: ['bin/voxlet'],
    optionalPlatform: true,
  },
  {
    name: '@voxlet/cli-linux-arm64',
    dir: 'packages/cli-platforms/linux-arm64',
    requiredEntries: ['package/bin/voxlet'],
    readyCheck: ['bin/voxlet'],
    optionalPlatform: true,
  },
  {
    name: '@voxlet/cli-linux-x64',
    dir: 'packages/cli-platforms/linux-x64',
    requiredEntries: ['package/bin/voxlet'],
    readyCheck: ['bin/voxlet'],
    optionalPlatform: true,
  },
  {
    name: '@voxlet/cli-win32-x64',
    dir: 'packages/cli-platforms/win32-x64',
    requiredEntries: ['package/bin/voxlet.exe'],
    readyCheck: ['bin/voxlet.exe'],
    optionalPlatform: true,
  },
  {
    name: '@voxlet/cli',
    dir: 'packages/cli',
    requiredEntries: ['package/bin/voxlet.mjs', 'package/scripts/resolve-binary.mjs'],
    readyCheck: ['bin/voxlet.mjs'],
  },
];

function formatBytes(bytes) {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

function isReady(pkgDir, checks) {
  return checks.every((rel) => existsSync(join(pkgDir, rel)));
}

function inspectTarball(tgzPath, pkg) {
  const output = execFileSync('tar', ['-tzf', tgzPath], { encoding: 'utf8' });
  const entries = new Set(output.split(/\r?\n/).filter(Boolean));
  const missing = [];
  for (const lic of REQUIRED_LICENSES) {
    if (!entries.has(`package/${lic}`)) missing.push(`package/${lic}`);
  }
  for (const req of pkg.requiredEntries) {
    if (!entries.has(req)) missing.push(req);
  }
  return { count: entries.size, missing };
}

// 1. Always sync root LICENSE into every package.
execFileSync('cargo', ['xtask', 'sync-licenses'], {
  cwd: REPO_ROOT,
  stdio: 'inherit',
  env: { ...process.env, PATH: `${process.env.HOME || ''}/.cargo/bin:${process.env.PATH || ''}` },
});

if (dryRun) {
  rmSync(PACK_OUT_DIR, { recursive: true, force: true });
  mkdirSync(PACK_OUT_DIR, { recursive: true });
}

const results = [];
let hasFailure = false;

for (const pkg of PACKAGES) {
  if (onlySet && !onlySet.has(pkg.name)) continue;

  const pkgDir = join(REPO_ROOT, pkg.dir);
  const ready = isReady(pkgDir, pkg.readyCheck);
  if (!ready) {
    if (pkg.optionalPlatform) {
      results.push({ name: pkg.name, status: 'SKIPPED', detail: `missing ${pkg.readyCheck.join(', ')}` });
      continue;
    }
    hasFailure = true;
    results.push({ name: pkg.name, status: 'MISSING', detail: `missing ${pkg.readyCheck.join(', ')}` });
    continue;
  }

  if (dryRun) {
    const out = execFileSync('pnpm', ['pack', '--pack-destination', PACK_OUT_DIR], {
      cwd: pkgDir,
      encoding: 'utf8',
    });
    const tgzPath = out
      .split(/\r?\n/)
      .map((s) => s.trim())
      .filter((s) => s.endsWith('.tgz'))
      .pop();

    if (!tgzPath || !existsSync(tgzPath)) {
      hasFailure = true;
      results.push({ name: pkg.name, status: 'FAIL', detail: 'pnpm pack produced no .tgz' });
      continue;
    }

    const size = formatBytes(statSync(tgzPath).size);
    const { count, missing } = inspectTarball(tgzPath, pkg);
    if (missing.length > 0) {
      hasFailure = true;
      results.push({ name: pkg.name, status: 'MISSING_IN_TGZ', detail: `${size} · missing: ${missing.join(', ')}` });
    } else {
      results.push({ name: pkg.name, status: 'OK', detail: `${size} · ${count} files` });
    }
  } else {
    const pubArgs = ['publish', '--access', 'public', '--no-git-checks'];
    if (distTag) pubArgs.push('--tag', distTag);
    if (provenance) pubArgs.push('--provenance');
    execFileSync('pnpm', pubArgs, { cwd: pkgDir, stdio: 'inherit' });
    results.push({ name: pkg.name, status: 'PUBLISHED', detail: distTag ? `tag=${distTag}` : 'latest' });
  }
}

console.log(`\n=== Voxlet npm ${dryRun ? 'pack verification' : 'publish'} summary ===`);
for (const row of results) {
  console.log(`  [${row.status.padEnd(14)}] ${row.name.padEnd(26)} ${row.detail}`);
}

if (hasFailure) {
  process.exit(1);
}
