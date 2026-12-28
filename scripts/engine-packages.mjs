// The variants share the SDK sources, but each archive owns one engine per target.
// Staging under target/ keeps generated manifests out of the workspace and never
// changes the dependencies or binaries of an installed SDK.
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const variants = {
  '@voxlet/web': [
    {
      name: '@voxlet/web-full',
      description: 'Voxlet playback and on-device generation in a single WebAssembly module',
      wasm: 'target/wasm-compiler',
    },
    {
      name: '@voxlet/compiler',
      description: 'Standalone Voxlet WebAssembly compiler and authoring bindings without a renderer',
      wasm: 'target/wasm-compiler-only',
      compilerOnly: true,
    },
  ],
  '@voxlet/native-ios': [
    { name: '@voxlet/native-ios-player', prebuilt: 'target/native-ios-player' },
  ],
  '@voxlet/native-android': [
    { name: '@voxlet/native-android-player', prebuilt: 'target/native-android-player' },
  ],
  '@voxlet/react-native': [
    { name: '@voxlet/react-native-player', player: true },
  ],
};

export function enginePackages(base) {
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

function manifest(dir) {
  return JSON.parse(readFileSync(join(dir, 'package.json'), 'utf8'));
}

export function stagePackage(root, pkg) {
  const source = join(root, pkg.dir);
  const variant = pkg.variant;
  if (!variant) return source;
  const stage = join(root, 'target/npm-variants', pkg.name);
  rmSync(stage, { recursive: true, force: true });
  mkdirSync(stage, { recursive: true });
  function copy(file, from = join(source, file)) {
    if (existsSync(from)) cpSync(from, join(stage, file), { recursive: true });
  }
  const meta = manifest(source);
  meta.name = pkg.name;
  meta.description = variant.description ?? 'Playback-only ' + meta.description;
  delete meta.devDependencies;
  delete meta.scripts;
  copy('LICENSE');

  if (variant.prebuilt) {
    copy('index.cjs');
    copy('prebuilt', join(root, variant.prebuilt));
  } else if (variant.compilerOnly) {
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
    // These staged manifests are outside pnpm's workspace. Resolve workspace:*
    // explicitly, including npm aliases so the native loaders see familiar paths.
    meta.dependencies['@voxlet/protocol'] = manifest(join(root, 'packages/protocol')).version;
    if (variant.player) {
      for (const file of meta.files) {
        if (file !== 'LICENSE' && !file.startsWith('dist/')) copy(file);
      }
      for (const module of ['player', 'native', 'runtime']) {
        copy('dist/' + module + '.js');
        copy('dist/' + module + '.d.ts');
      }
      meta.main = meta.exports['.'].import = './dist/player.js';
      meta.types = meta.exports['.'].types = './dist/player.d.ts';
      for (const platform of ['ios', 'android']) {
        const name = '@voxlet/native-' + platform;
        const { version } = manifest(join(root, 'packages/native', platform));
        meta.optionalDependencies[name] = 'npm:' + name + '-player@' + version;
      }
    } else {
      copy('dist');
      copy('wasm', join(root, variant.wasm));
    }
  }
  writeFileSync(join(stage, 'package.json'), JSON.stringify(meta, null, 2) + '\n');
  return stage;
}

// Check the tarball, including the resolved npm dependency aliases. A clean
// source tree alone says nothing about stale files in a previous build's dist/.
export function inspectEngine(pkg, files, readEntry) {
  const problems = [];
  const meta = JSON.parse(readEntry('package.json'));
  const dependencies = { ...meta.dependencies, ...meta.optionalDependencies };
  const expected = {};
  if ((pkg.dir === 'packages/web' && !pkg.variant?.compilerOnly) || pkg.dir === 'packages/react-native') {
    expected['@voxlet/protocol'] = '@voxlet/protocol';
  }
  if (pkg.dir === 'packages/react-native') {
    for (const platform of ['ios', 'android']) {
      const name = '@voxlet/native-' + platform;
      expected[name] = pkg.variant?.player ? name + '-player' : name;
    }
  }
  for (const name of new Set([...Object.keys(expected), ...Object.keys(dependencies)])) {
    const version = dependencies[name];
    const actual = version?.startsWith('npm:') ? version.slice(4, version.lastIndexOf('@')) : name;
    if (!version || actual !== expected[name]) problems.push('unexpected or missing dependency ' + name);
  }
  for (const name of Object.keys(meta.peerDependencies ?? {})) {
    if (!['react', 'react-native', 'expo'].includes(name)) problems.push('unexpected peer ' + name);
  }

  for (const { path } of files) {
    if (/(^|[/._-])(apps|studio|showcase|examples?|assets?|skills?|mcp|cli|bin|fixtures?|tests?)([/._-]|$)/i.test(path) ||
        /\.(vxc|vxpack|vox|glb|vrm|obj|png|gif|jpe?g|webp|mp4|map|aar|exe|zip|tgz)$/i.test(path)) {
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
