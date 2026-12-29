#!/usr/bin/env node
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { isDeepStrictEqual } from 'node:util';
import { gunzipSync } from 'node:zlib';
import zopfli from '@gfx/zopfli';
import { minify_sync } from 'terser';
import { SDK_PACKAGES, CLI_PACKAGE, inspectEngine, releaseVersion, stagePackage } from './engine-packages.mjs';
import { checkInstallSize, prepareReleaseAssets } from './release-assets.mjs';
import { publishReleaseAssets } from './upload-assets.mjs';

const __dirname = dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = resolve(__dirname, '..');

const args = process.argv.slice(2);
const dryRun = args.includes('--dry-run');
const engineOnly = args.includes('--engine-only');
const PACK_OUT_DIR = join(REPO_ROOT, 'target', engineOnly ? 'engine-pack' : 'npm-pack');
const assetsDir = join(PACK_OUT_DIR, 'release');
const version = releaseVersion(REPO_ROOT);
if (!dryRun && process.env.GITHUB_REF_TYPE === 'tag' && process.env.GITHUB_REF_NAME !== 'v' + version) {
  throw new Error('The release tag must match v' + version);
}
const requireAll = !dryRun || args.includes('--require-all');
if (engineOnly && !dryRun) throw new Error('Use --engine-only for local packing only');
const provenance = args.includes('--provenance');
const tagIdx = args.indexOf('--tag');
const distTag = tagIdx >= 0 ? args[tagIdx + 1] : null;
const onlyIdx = args.indexOf('--only');
const onlySet = onlyIdx >= 0 && args[onlyIdx + 1] ? new Set(args[onlyIdx + 1].split(',').map((s) => s.trim())) : null;

function formatBytes(bytes) {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KiB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MiB`;
}

function isReady(pkgDir, checks) {
  return checks.every((rel) => existsSync(join(pkgDir, rel)));
}

// Compact only the staging copies. Preserve module boundaries, public names,
// bundler annotations and the original declarations used by editors.
function compactModules(stage) {
  const wasm = join(stage, 'wasm/voxlet_ffi_bg.wasm');
  if (existsSync(wasm)) {
    const exportsOf = file => WebAssembly.Module.exports(new WebAssembly.Module(readFileSync(file)))
      .map(({ name, kind }) => kind + ':' + name).sort();
    const before = exportsOf(wasm);
    const optimizer = fileURLToPath(import.meta.resolve('binaryen/bin/wasm-opt'));
    // Preserve function locality. Binaryen's -Oz shrinks the raw modules but
    // increases the compressed download of all three SDKs.
    execFileSync(process.execPath, [
      optimizer, wasm, '--enable-bulk-memory',
      '--enable-mutable-globals', '--enable-sign-ext', '--enable-multivalue',
      '--enable-nontrapping-float-to-int', '--enable-reference-types', '--strip-producers',
      '--coalesce-locals', '--vacuum', '--merge-blocks', '--duplicate-function-elimination',
      '--reorder-locals', '-o', wasm,
    ], { stdio: 'inherit' });
    if (!isDeepStrictEqual(before, exportsOf(wasm))) throw new Error('Changed WebAssembly exports in ' + wasm);
    console.log('  ' + wasm + '  ' + statSync(wasm).size + ' bytes');
  }
  for (const dir of ['dist', 'wasm']) {
    const folder = join(stage, dir);
    if (!existsSync(folder)) continue;
    for (const file of readdirSync(folder, { recursive: true })) {
      if (!file.endsWith('.js')) continue;
      const path = join(folder, file);
      const source = readFileSync(path, 'utf8');
      const { code } = minify_sync(source, {
        module: true, compress: false, keep_classnames: true, keep_fnames: true,
        format: { preserve_annotations: true },
      });
      if (code.length < source.length) writeFileSync(path, code);
    }
  }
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
  for (const path of ['LICENSE', 'README.md', ...(pkg.requiredEntries ?? []), ...executables]) {
    if (!modes.has(path)) problems.push(`missing ${path}`);
    else if (executables.includes(path) && (modes.get(path) & 0o111) !== 0o111) {
      problems.push(`missing execute permission on ${path}`);
    }
  }
  const readEntry = path => execFileSync('tar', ['-xOf', tgzPath, 'package/' + path], { encoding: 'utf8' });
  const meta = JSON.parse(readEntry('package.json'));
  if (modes.has('README.md') && readEntry('README.md').split('\n', 1)[0] !== '# ' + pkg.name) {
    problems.push('README belongs to a different package');
  }
  if (meta.private || meta.version !== version) problems.push('wrong package version or private package');
  if (!isDeepStrictEqual(meta.voxletAssets ?? {}, pins[pkg.name] ?? {})) {
    problems.push('release asset pins do not match the verified downloads');
  }
  if (pkg.name === '@voxlet/cli' && (meta.dependencies || meta.optionalDependencies)) {
    problems.push('unexpected CLI dependencies');
  }
  checkInstallSize(pkg.name, statSync(tgzPath).size, meta.voxletAssets, archive.files);
  if (SDK_PACKAGES.includes(pkg) && !problems.length) {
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

rmSync(PACK_OUT_DIR, { recursive: true, force: true });
mkdirSync(assetsDir, { recursive: true });
const pins = prepareReleaseAssets(REPO_ROOT, assetsDir, { engineOnly, requireAll, version });

const results = [];
const verified = [];
let hasFailure = false;

for (const pkg of engineOnly ? SDK_PACKAGES : [...SDK_PACKAGES, CLI_PACKAGE]) {
  if (onlySet && !onlySet.has(pkg.name)) continue;

  const pkgDir = stagePackage(REPO_ROOT, pkg, pins[pkg.name] ?? {});
  if (pkg.dir === 'packages/web' && existsSync(join(pkgDir, 'wasm/voxlet_ffi.wasm'))) {
    hasFailure = true;
    results.push({ name: pkg.name, status: 'MISSING', detail: 'raw WASM present, regenerate bindings with wasm-bindgen' });
    continue;
  }
  const ready = isReady(pkgDir, pkg.readyCheck);
  if (!ready) {
    hasFailure = true;
    results.push({ name: pkg.name, status: 'MISSING', detail: `missing ${pkg.readyCheck.join(', ')}` });
    continue;
  }

  if (SDK_PACKAGES.includes(pkg)) compactModules(pkgDir);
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

  // Recompress the identical tar stream, including npm metadata and file modes.
  const original = readFileSync(tgzPath);
  const tar = gunzipSync(original);
  const compact = await zopfli.gzipAsync(tar, { numiterations: 3 });
  if (!tar.equals(gunzipSync(compact))) throw new Error('Changed archive contents for ' + pkg.name);
  if (compact.length < original.length) writeFileSync(tgzPath, compact);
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
if (onlySet && results.length !== onlySet.size) throw new Error('Unknown package in --only');
if (!onlySet && results.length !== (engineOnly ? 6 : 7)) throw new Error('Unexpected package count');
if (hasFailure) process.exit(1);

// Verify every selected package before the first upload. Publishing a directory
// would pack it again and discard the guarantee about the checked bytes.
if (!dryRun) {
  publishReleaseAssets(assetsDir, version);
  for (const { pkgDir, tgzPath } of verified) {
    const pubArgs = ['publish', tgzPath, '--access', 'public', '--no-git-checks'];
    if (distTag) pubArgs.push('--tag', distTag);
    if (provenance) pubArgs.push('--provenance');
    execFileSync('pnpm', pubArgs, { cwd: pkgDir, stdio: 'inherit' });
  }
}
