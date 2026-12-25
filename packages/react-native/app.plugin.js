/* global __dirname */
// Offline-first Expo prebuild plugin for @voxlet/react-native:
// 1. Resolves prebuilt native binaries directly from optional npm packages:
//    - `@voxlet/native-ios`     -> syncs `prebuilt/VoxletKit.xcframework` into `.cache/ios/`
//    - `@voxlet/native-android` -> used directly by `android/build.gradle` (no download needed)
// 2. Reuses local monorepo `.cache/<platform>` staged by `cargo xtask package-{ios,android}`.
// 3. Falls back to SHA-256 verified GitHub Release archives only if neither npm binaries
//    nor local `.cache` artifacts exist.

const { withDangerousMod } = require('expo/config-plugins');
const { execFileSync } = require('node:child_process');
const { createHash } = require('node:crypto');
const {
  cpSync,
  createReadStream,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  renameSync,
  rmSync,
  writeFileSync,
} = require('node:fs');
const { homedir } = require('node:os');
const { dirname, join } = require('node:path');

const { tag, repository, sha256 } = require('./upstream.json');

function resolveNpmPackageDir(pkgName) {
  try {
    return dirname(require.resolve(`${pkgName}/package.json`, { paths: [__dirname, process.cwd()] }));
  } catch {
    return null;
  }
}

function hydrateFromNpmPackages(platform) {
  const cacheRoot = join(__dirname, '.cache', platform);
  if (platform === 'ios') {
    const pkgDir = resolveNpmPackageDir('@voxlet/native-ios');
    if (!pkgDir) return false;
    const srcXcf = join(pkgDir, 'prebuilt', 'VoxletKit.xcframework');
    if (!existsSync(srcXcf)) return false;

    const pkgVersion = JSON.parse(readFileSync(join(pkgDir, 'package.json'), 'utf8')).version;
    const dstXcf = join(cacheRoot, 'VoxletKit.xcframework');
    const stampFile = join(cacheRoot, '.source');
    const expectedStamp = `${pkgVersion}:${srcXcf}`;

    if (existsSync(dstXcf) && existsSync(stampFile) && readFileSync(stampFile, 'utf8').trim() === expectedStamp) {
      return true;
    }

    mkdirSync(cacheRoot, { recursive: true });
    rmSync(dstXcf, { recursive: true, force: true });
    cpSync(srcXcf, dstXcf, { recursive: true });
    writeFileSync(stampFile, expectedStamp, 'utf8');
    return true;
  }

  if (platform === 'android') {
    const pkgDir = resolveNpmPackageDir('@voxlet/native-android');
    if (!pkgDir) return false;
    const aar = join(pkgDir, 'prebuilt', 'voxlet.aar');
    const jniLibs = join(pkgDir, 'prebuilt', 'jniLibs');
    // android/build.gradle reads directly from @voxlet/native-android/prebuilt.
    return existsSync(aar) || existsSync(jniLibs);
  }

  return false;
}

async function verifySha256(file, expectedHex) {
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(file)) {
    hash.update(chunk);
  }
  return hash.digest('hex') === expectedHex;
}

async function resolveVerifiedArchive(archiveName) {
  const digest = sha256[archiveName];
  if (!digest || digest === 'LOCAL_XTASK_OR_RELEASE_SHA256') {
    return null;
  }
  const cacheDir = join(process.env.XDG_CACHE_HOME || join(homedir(), '.cache'), 'voxlet', tag);
  mkdirSync(cacheDir, { recursive: true });
  const targetFile = join(cacheDir, archiveName);
  if (existsSync(targetFile) && (await verifySha256(targetFile, digest))) {
    return targetFile;
  }

  const stage = mkdtempSync(join(cacheDir, 'dl-'));
  try {
    const tmp = join(stage, archiveName);
    execFileSync(
      'curl',
      [
        '--fail',
        '--location',
        '--silent',
        '--show-error',
        '--retry',
        '3',
        '--proto',
        '=https',
        '--output',
        tmp,
        `${repository}/releases/download/${tag}/${archiveName}`,
      ],
      { stdio: 'inherit' }
    );
    if (!(await verifySha256(tmp, digest))) {
      throw new Error(`Voxlet SDK SHA-256 mismatch for ${archiveName}`);
    }
    renameSync(tmp, targetFile);
    return targetFile;
  } finally {
    rmSync(stage, { recursive: true, force: true });
  }
}

async function preparePlatform(platform) {
  if (hydrateFromNpmPackages(platform)) {
    return;
  }
  const cacheRoot = join(__dirname, '.cache', platform);
  if (existsSync(cacheRoot)) {
    return;
  }
  const archiveName = `voxlet-embed-${platform}.zip`;
  const zipFile = await resolveVerifiedArchive(archiveName);
  if (!zipFile) {
    return;
  }
  mkdirSync(cacheRoot, { recursive: true });
  execFileSync('unzip', ['-q', '-o', zipFile, '-d', cacheRoot], { stdio: 'inherit' });
}

module.exports = (config) => {
  for (const platform of ['ios', 'android']) {
    config = withDangerousMod(config, [
      platform,
      async (mod) => {
        await preparePlatform(platform);
        return mod;
      },
    ]);
  }
  return config;
};
