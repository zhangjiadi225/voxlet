/* global __dirname */
// NSH-inspired Expo prebuild plugin for @voxlet/react-native:
// 1. Reuses SHA-256 verified prebuilt archives cached under `$XDG_CACHE_HOME/voxlet/<tag>`
//    (or `~/.cache/voxlet/<tag>`) when `upstream.json` specifies release digests.
// 2. During local monorepo engine development, falls back cleanly to pre-staged `.cache/<platform>`
//    produced by `cargo xtask package-ios` / `cargo xtask package-android`.

const { withDangerousMod } = require('expo/config-plugins');
const { execFileSync } = require('node:child_process');
const { createHash } = require('node:crypto');
const { createReadStream, existsSync, mkdirSync, mkdtempSync, renameSync, rmSync } = require('node:fs');
const { homedir } = require('node:os');
const { join } = require('node:path');

const { tag, repository, sha256 } = require('./upstream.json');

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
  const cacheDir = join(
    process.env.XDG_CACHE_HOME || join(homedir(), '.cache'),
    'voxlet',
    tag
  );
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
