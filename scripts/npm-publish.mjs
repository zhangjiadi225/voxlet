#!/usr/bin/env node
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, rmSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { enginePackages, inspectEngine, stagePackage } from './engine-packages.mjs';

const __dirname = dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = resolve(__dirname, '..');

const args = process.argv.slice(2);
const dryRun = args.includes('--dry-run');
const engineOnly = args.includes('--engine-only');
const PACK_OUT_DIR = join(REPO_ROOT, 'target', engineOnly ? 'engine-pack' : 'npm-pack');
const requireAll = args.includes('--require-all');
const provenance = args.includes('--provenance');
const tagIdx = args.indexOf('--tag');
const distTag = tagIdx >= 0 ? args[tagIdx + 1] : null;
const onlyIdx = args.indexOf('--only');
const onlySet = onlyIdx >= 0 && args[onlyIdx + 1] ? new Set(args[onlyIdx + 1].split(',').map((s) => s.trim())) : null;

const UNIX_CLI = {
  requiredExecutables: ['bin/voxlet'],
  readyCheck: ['bin/voxlet'],
  optionalPlatform: true,
};

/** Ordered publishable package registry (leaf dependencies first). */
const SDK_PACKAGES = [
  {
    name: '@voxlet/protocol',
    dir: 'packages/protocol',
    requiredEntries: ['dist/index.js', 'dist/index.d.ts'],
    readyCheck: ['dist/index.js'],
  },
  {
    name: '@voxlet/web',
    dir: 'packages/web',
    requiredEntries: [
      'dist/index.js',
      'dist/index.d.ts',
      'wasm/voxlet_ffi.js',
      'wasm/voxlet_ffi.d.ts',
      'wasm/voxlet_ffi_bg.wasm',
    ],
    readyCheck: ['dist/index.js', 'wasm/voxlet_ffi.js', 'wasm/voxlet_ffi_bg.wasm'],
  },
  {
    name: '@voxlet/native-ios',
    dir: 'packages/native/ios',
    requiredEntries: ['index.cjs', 'prebuilt/VoxletKit.xcframework/Info.plist'],
    requiredExecutables: [
      'prebuilt/VoxletKit.xcframework/ios-arm64/VoxletKit.framework/VoxletKit',
      'prebuilt/VoxletKit.xcframework/ios-arm64-simulator/VoxletKit.framework/VoxletKit',
    ],
    readyCheck: ['prebuilt/VoxletKit.xcframework/Info.plist'],
    optionalPlatform: true,
  },
  {
    name: '@voxlet/native-android',
    dir: 'packages/native/android',
    requiredEntries: [
      'index.cjs',
      'prebuilt/jniLibs/arm64-v8a/libvoxlet_ffi.so',
      'prebuilt/jniLibs/x86_64/libvoxlet_ffi.so',
      'prebuilt/java/com/voxlet/VoxletView.kt',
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
      'dist/index.js',
      'dist/index.d.ts',
      'dist/player.js',
      'dist/player.d.ts',
      'dist/native.js',
      'dist/native.d.ts',
      'dist/runtime.js',
      'dist/runtime.d.ts',
      'dist/compiler.js',
      'dist/compiler.d.ts',
      'ios/VoxletReactNativeModule.swift',
      'android/src/main/java/expo/modules/voxlet/VoxletReactNativeModule.kt',
      'VoxletReactNative.podspec',
      'android/build.gradle',
      'app.plugin.js',
    ],
    readyCheck: ['dist/index.js'],
  },
].flatMap(enginePackages);

const CLI_PACKAGES = [
  {
    name: '@voxlet/cli-darwin-arm64',
    dir: 'packages/cli-platforms/darwin-arm64',
    ...UNIX_CLI,
  },
  {
    name: '@voxlet/cli-darwin-x64',
    dir: 'packages/cli-platforms/darwin-x64',
    ...UNIX_CLI,
  },
  {
    name: '@voxlet/cli-linux-arm64',
    dir: 'packages/cli-platforms/linux-arm64',
    ...UNIX_CLI,
  },
  {
    name: '@voxlet/cli-linux-x64',
    dir: 'packages/cli-platforms/linux-x64',
    ...UNIX_CLI,
  },
  {
    name: '@voxlet/cli-win32-x64',
    dir: 'packages/cli-platforms/win32-x64',
    requiredEntries: ['bin/voxlet.exe'],
    readyCheck: ['bin/voxlet.exe'],
    optionalPlatform: true,
  },
  {
    name: '@voxlet/cli',
    dir: 'packages/cli',
    requiredEntries: ['scripts/resolve-binary.mjs'],
    requiredExecutables: ['bin/voxlet.mjs'],
    readyCheck: ['bin/voxlet.mjs'],
  },
];

function formatBytes(bytes) {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KiB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MiB`;
}

function isReady(pkgDir, checks) {
  return checks.every((rel) => existsSync(join(pkgDir, rel)));
}

function inspectTarball(tgzPath, pkg) {
  // npm reads the archived modes from the .tgz. The files on disk can differ.
  const [archive] = JSON.parse(execFileSync('npm', [
    'pack', '--dry-run', '--json', '--offline', '--ignore-scripts', tgzPath,
  ], { encoding: 'utf8' }));
  const modes = new Map(archive.files.map(({ path, mode }) => [path, mode]));
  const problems = [];
  if (archive.name !== pkg.name) problems.push(`unexpected package ${archive.name}`);
  const executables = pkg.requiredExecutables ?? [];
  for (const path of ['LICENSE', ...(pkg.requiredEntries ?? []), ...executables]) {
    if (!modes.has(path)) problems.push(`missing ${path}`);
    else if (executables.includes(path) && (modes.get(path) & 0o111) !== 0o111) {
      problems.push(`missing execute permission on ${path}`);
    }
  }
  if (SDK_PACKAGES.includes(pkg) && !problems.length) {
    const readEntry = path => execFileSync('tar', ['-xOf', tgzPath, 'package/' + path], { encoding: 'utf8' });
    problems.push(...inspectEngine(pkg, archive.files, readEntry));
  }
  const binaries = archive.files
    .filter(file => /(?:\.wasm|\.so|\/VoxletKit)$/.test(file.path))
    .map(file => file.path + ' ' + formatBytes(file.size));
  return { count: modes.size, size: formatBytes(archive.size), unpacked: formatBytes(archive.unpackedSize), binaries, problems };
}

// Sync the root LICENSE before packing.
execFileSync('cargo', ['xtask', 'sync-licenses'], {
  cwd: REPO_ROOT,
  stdio: 'inherit',
  env: { ...process.env, PATH: `${process.env.HOME || ''}/.cargo/bin:${process.env.PATH || ''}` },
});

if (dryRun) rmSync(PACK_OUT_DIR, { recursive: true, force: true });
mkdirSync(PACK_OUT_DIR, { recursive: true });

const results = [];
const verified = [];
let hasFailure = false;

for (const pkg of engineOnly ? SDK_PACKAGES : [...SDK_PACKAGES, ...CLI_PACKAGES]) {
  if (onlySet && !onlySet.has(pkg.name)) continue;

  const pkgDir = stagePackage(REPO_ROOT, pkg);
  if (pkg.dir === 'packages/web' && existsSync(join(pkgDir, 'wasm/voxlet_ffi.wasm'))) {
    hasFailure = true;
    results.push({ name: pkg.name, status: 'MISSING', detail: 'raw WASM present, regenerate bindings with wasm-bindgen' });
    continue;
  }
  const ready = isReady(pkgDir, pkg.readyCheck);
  if (!ready) {
    if (pkg.optionalPlatform && !requireAll) {
      results.push({ name: pkg.name, status: 'SKIPPED', detail: `missing ${pkg.readyCheck.join(', ')}` });
      continue;
    }
    hasFailure = true;
    results.push({ name: pkg.name, status: 'MISSING', detail: `missing ${pkg.readyCheck.join(', ')}` });
    continue;
  }

  const out = execFileSync('pnpm', ['pack', '--pack-destination', PACK_OUT_DIR], {
    cwd: pkgDir,
    encoding: 'utf8',
  });
  const filename = out
    .split(/\r?\n/)
    .map((s) => s.trim())
    .filter((s) => s.endsWith('.tgz'))
    .pop();

  const tgzPath = filename && resolve(pkgDir, filename);

  if (!tgzPath || !existsSync(tgzPath)) {
    hasFailure = true;
    results.push({ name: pkg.name, status: 'FAIL', detail: 'pnpm pack produced no .tgz' });
    continue;
  }

  const { size, unpacked, binaries, count, problems } = inspectTarball(tgzPath, pkg);
  if (problems.length) {
    hasFailure = true;
    results.push({ name: pkg.name, status: 'INVALID_TGZ', detail: problems.join(', ') });
    continue;
  }
  results.push({ name: pkg.name, status: 'OK', detail: [`${size} packed · ${unpacked} unpacked · ${count} files`, ...binaries].join('\n      ') });
  verified.push({ pkgDir, tgzPath });
}

console.log('\n=== Voxlet npm pack verification summary ===');
for (const row of results) {
  console.log(`  [${row.status.padEnd(14)}] ${row.name.padEnd(26)} ${row.detail}`);
}
if (hasFailure) process.exit(1);

// Verify every selected package before the first upload. Publishing a directory
// would pack it again and discard the guarantee about the checked bytes.
if (!dryRun) {
  for (const { pkgDir, tgzPath } of verified) {
    const pubArgs = ['publish', tgzPath, '--access', 'public', '--no-git-checks'];
    if (distTag) pubArgs.push('--tag', distTag);
    if (provenance) pubArgs.push('--provenance');
    execFileSync('pnpm', pubArgs, { cwd: pkgDir, stdio: 'inherit' });
  }
}
