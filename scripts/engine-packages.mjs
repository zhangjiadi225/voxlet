// The variants share the SDK sources, but each archive owns one engine per target.
// Staging under target/ keeps generated manifests out of the workspace and never
// changes the dependencies or binaries of an installed SDK.
import { execFileSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const variants = {
  '@voxlet/web': [
    {
      name: '@voxlet/web-full',
      readme: 'README.web-full.md',
      description: 'Compile and play Voxlet scenes in React with WebGPU and a single WebAssembly module',
      wasm: 'target/wasm-compiler',
    },
    {
      name: '@voxlet/compiler',
      readme: 'README.compiler.md',
      description: 'Create and edit Voxlet assets and compile scenes in the browser with WebAssembly',
      wasm: 'target/wasm-compiler-only',
      compilerOnly: true,
    },
  ],
  '@voxlet/react-native': [
    {
      name: '@voxlet/react-native-player',
      readme: 'README.player.md',
      player: true,
      description: 'Play compiled Voxlet scenes on iOS and Android with React Native and Expo modules',
    },
  ],
};

function enginePackages(base) {
  return [base, ...(variants[base.name] ?? []).map(variant => {
    const pkg = { ...base, name: variant.name, variant };
    if (variant.compilerOnly) {
      pkg.requiredEntries = base.requiredEntries.filter(file => file.startsWith('wasm/'));
      pkg.readyCheck = pkg.requiredEntries;
    }
    if (variant.player) {
      pkg.requiredEntries = base.requiredEntries.filter(file => !/^dist\/(index|compiler)\./.test(file));
      pkg.readyCheck = ['dist/player.js'];
    }
    return pkg;
  })];
}

/** Ordered publishable package registry (leaf dependencies first). */
export const SDK_PACKAGES = [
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
      'release.cjs',
      'prepare-native.cjs',
    ],
    readyCheck: ['dist/index.js'],
  },
].flatMap(enginePackages);

export const CLI_PACKAGE = {
  name: '@voxlet/cli',
  dir: 'packages/cli',
  requiredEntries: ['release.cjs', 'scripts/resolve-binary.mjs', 'scripts/setup.mjs', 'scripts/agents.mjs'],
  requiredExecutables: ['bin/voxlet.mjs'],
  readyCheck: ['bin/voxlet.mjs'],
};

function manifest(dir) {
  return JSON.parse(readFileSync(join(dir, 'package.json'), 'utf8'));
}

// The published CLI, native frameworks and SDKs must resolve the same release.
export function releaseVersion(root) {
  const { version } = manifest(root);
  const cargo = JSON.parse(execFileSync('cargo', ['metadata', '--format-version', '1', '--no-deps', '--locked'],
    { cwd: root, encoding: 'utf8' }));
  const dirs = new Set([...SDK_PACKAGES, CLI_PACKAGE].map(pkg => pkg.dir));
  for (const pkg of [...cargo.packages, ...Array.from(dirs, dir => manifest(join(root, dir)))]) {
    if (pkg.version !== version) {
      throw new Error(pkg.name + ' has version ' + pkg.version + ', expected Voxlet ' + version);
    }
  }
  return version;
}

export function stagePackage(root, pkg, assets) {
  const source = join(root, pkg.dir);
  const variant = pkg.variant;
  const native = pkg.dir === 'packages/react-native';
  const cli = pkg.dir === 'packages/cli';
  const stage = join(root, 'target/npm-variants', pkg.name);
  rmSync(stage, { recursive: true, force: true });
  mkdirSync(stage, { recursive: true });
  function copy(file, from = join(source, file)) {
    if (existsSync(from)) cpSync(from, join(stage, file), { recursive: true });
  }
  const meta = manifest(source);
  meta.name = pkg.name;
  if (variant) meta.description = variant.description;
  if (native || cli) {
    delete meta.private;
    meta.voxletAssets = assets;
    copy('release.cjs', join(root, 'packages/distribution/release.cjs'));
  }
  delete meta.devDependencies;
  delete meta.scripts;
  copy('LICENSE');
  copy('README.md', join(source, variant?.readme ?? 'README.md'));

  if (pkg.dir === 'packages/protocol') {
    copy('dist');
  } else if (cli) {
    for (const file of [...pkg.requiredEntries, ...pkg.requiredExecutables]) {
      if (file !== 'release.cjs') copy(file);
    }
  } else if (variant?.compilerOnly) {
    copy('wasm', join(root, variant.wasm));
    meta.files = meta.files.filter(file => !file.startsWith('dist/'));
    meta.main = meta.exports['./wasm'].import;
    meta.types = meta.exports['./wasm'].types;
    meta.exports = {
      '.': meta.exports['./wasm'],
      './wasm/voxlet_ffi_bg.wasm': meta.exports['./wasm/voxlet_ffi_bg.wasm'],
    };
    delete meta.dependencies;
    delete meta.peerDependencies;
  } else {
    // Staging outside the workspace requires resolving the protocol version explicitly.
    meta.dependencies['@voxlet/protocol'] = manifest(join(root, 'packages/protocol')).version;
    if (native) {
      for (const file of meta.files) {
        if (!file.startsWith('dist/') && file !== 'release.cjs' && file !== 'LICENSE') copy(file);
      }
      const modules = ['player', 'native', 'runtime'];
      if (variant?.player) {
        meta.main = meta.exports['.'].import = './dist/player.js';
        meta.types = meta.exports['.'].types = './dist/player.d.ts';
      } else {
        modules.push('index', 'compiler');
      }
      for (const module of modules) {
        copy('dist/' + module + '.js');
        copy('dist/' + module + '.d.ts');
      }
    } else {
      copy('dist');
      copy('wasm', variant ? join(root, variant.wasm) : join(source, 'wasm'));
    }
  }
  writeFileSync(join(stage, 'package.json'), JSON.stringify(meta, null, 2) + '\n');
  return stage;
}

// Check the tarball, including resolved dependencies. A clean
// source tree alone says nothing about stale files in a previous build's dist/.
export function inspectEngine(pkg, files, readEntry) {
  const problems = [];
  const meta = JSON.parse(readEntry('package.json'));
  const dependencies = { ...meta.dependencies, ...meta.optionalDependencies };
  const bridge = (pkg.dir === 'packages/web' && !pkg.variant?.compilerOnly) ||
    pkg.dir === 'packages/react-native';
  const expected = bridge ? ['@voxlet/protocol'] : [];
  for (const name of new Set([...expected, ...Object.keys(dependencies)])) {
    if (!expected.includes(name) || dependencies[name] !== meta.version) {
      problems.push('unexpected or missing dependency ' + name);
    }
  }
  for (const name of Object.keys(meta.peerDependencies ?? {})) {
    if (!['react', 'react-native', 'expo'].includes(name)) problems.push('unexpected peer ' + name);
  }

  for (const { path } of files) {
    if (/(^|[/._-])(apps|studio|showcase|examples?|assets?|skills?|mcp|cli|bin|fixtures?|tests?)([/._-]|$)/i.test(path) ||
        /\.(vxc|vxpack|vox|glb|vrm|obj|png|gif|jpe?g|webp|mp4|map|aar|exe|zip|tgz|gz|xz|br)$/i.test(path)) {
      problems.push('non-engine file ' + path);
    }
    if (/\.(so|wasm)$/.test(path) && !pkg.requiredEntries.includes(path)) {
      problems.push('unexpected engine binary ' + path);
    }
  }
  if (pkg.variant?.player && files.some(file => file.path.startsWith('dist/compiler.'))) {
    problems.push('compiler bridge in the player');
  }
  if (pkg.dir === 'packages/web') {
    const wasm = files.filter(file => file.path.endsWith('.wasm'));
    if (wasm.length !== 1) problems.push('expected one WebAssembly module');
    const bindings = readEntry('wasm/voxlet_ffi.d.ts');
    const player = !pkg.variant?.compilerOnly;
    const compiler = Boolean(pkg.variant?.wasm);
    if (bindings.includes('class WasmVoxletEngine') !== player ||
        bindings.includes('function authorEntity(') !== compiler ||
        bindings.includes('function craftPixelToVxc(') !== compiler) {
      problems.push('unexpected playback or compiler exports');
    }
  }
  return problems;
}
