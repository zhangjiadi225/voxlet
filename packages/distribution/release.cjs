// Copied into the two native bridges and the CLI at pack time. The signed npm
// package pins both the downloaded archive and the files reused from the cache.
const { execFileSync } = require('node:child_process');
const { createHash } = require('node:crypto');
const { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync,
  renameSync, rmSync } = require('node:fs');
const { homedir } = require('node:os');
const { join } = require('node:path');

function sha256(file) {
  return createHash('sha256').update(readFileSync(file)).digest('hex');
}

function treeHash(dir) {
  const hash = createHash('sha256');
  for (const entry of readdirSync(dir, { withFileTypes: true }).sort((a, b) =>
    Buffer.compare(Buffer.from(a.name), Buffer.from(b.name)))) {
    const path = join(dir, entry.name);
    if (!entry.isDirectory() && !entry.isFile()) throw new Error('Unexpected link in ' + path);
    hash.update(entry.name + (entry.isDirectory() ? '/' : '\0'));
    hash.update(entry.isDirectory() ? treeHash(path) : sha256(path));
  }
  return hash.digest('hex');
}

function unpackArchive(file, payload) {
  execFileSync('tar', ['-xf', file, '-C', payload]);
}

function acquire(pkg, name, { store, unpack = unpackArchive } = {}) {
  const pin = pkg.voxletAssets?.[name];
  if (!pin || ![pin.sha256, pin.tree].every(s => /^[a-f0-9]{64}$/.test(s)) ||
      !/^voxlet-[a-z0-9_.-]+$/.test(name)) {
    throw new Error('No pinned Voxlet release asset for ' + name);
  }
  const tag = 'v' + pkg.version;
  const cache = join(store || join(process.env.XDG_CACHE_HOME || join(homedir(), '.cache'), 'voxlet'), tag);
  const dest = join(cache, name + '-' + pin.sha256);
  function valid() {
    try { return treeHash(dest) === pin.tree; } catch { return false; }
  }
  if (valid()) return dest;
  if (store && existsSync(dest)) {
    throw new Error('Modified user files at ' + dest + '. Move them aside before reinstalling.');
  }

  mkdirSync(cache, { recursive: true });
  const stage = mkdtempSync(join(cache, 'download-'));
  try {
    const url = 'https://github.com/zhangjiadi225/voxlet/releases/download/' + tag + '/' + name;
    const file = join(stage, name);
    execFileSync('curl', ['-q', '-fsSL', '--retry', '3', '--proto', '=https',
      '--proto-redir', '=https', '-o', file, url], { stdio: ['ignore', 'ignore', 'inherit'] });
    if (sha256(file) !== pin.sha256) throw new Error('SHA-256 mismatch for ' + name);
    const payload = join(stage, 'payload');
    mkdirSync(payload);
    unpack(file, payload);
    if (treeHash(payload) !== pin.tree) throw new Error('Unexpected files in ' + name);
    // Concurrent Gradle/Expo invocations may have finished the same download.
    if (valid()) return dest;
    try {
      if (!store && existsSync(dest)) renameSync(dest, join(stage, 'stale'));
      renameSync(payload, dest);
    } catch (error) {
      if (!valid()) throw error;
    }
    return dest;
  } finally {
    rmSync(stage, { recursive: true, force: true });
  }
}

module.exports = { acquire, sha256, treeHash, unpackArchive };
