import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import test from 'node:test';
import { CLI_PACKAGE, SDK_PACKAGES, inspectEngine, releaseVersion, stagePackage } from '../engine-packages.mjs';
import { checkInstallSize, prepareReleaseAssets, skillFile, skillLinks } from '../release-assets.mjs';
import release from '../../packages/distribution/release.cjs';
import { clients, planAgent } from '../../packages/cli/scripts/agents.mjs';

function fixture(t) {
  const dir = mkdtempSync(join(tmpdir(), 'voxlet-distribution-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
}

function put(path, contents = 'fixture') {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, contents);
}

test('Rust, the CLI and all SDKs use the workspace release', () => {
  const root = process.cwd();
  assert.equal(releaseVersion(root), JSON.parse(readFileSync(join(root, 'package.json'), 'utf8')).version);
});

test('each package ships its own installation and usage guide', t => {
  const root = fixture(t);
  for (const pkg of [...SDK_PACKAGES, CLI_PACKAGE]) {
    const source = join(root, pkg.dir);
    cpSync(join(pkg.dir, 'package.json'), join(source, 'package.json'));
    const guide = pkg.variant?.readme ?? 'README.md';
    cpSync(join(pkg.dir, guide), join(source, guide));
    const staged = stagePackage(root, pkg);
    const readme = readFileSync(join(staged, 'README.md'), 'utf8');
    assert.equal(readme.split('\n', 1)[0], '# ' + pkg.name);
    assert.ok(readme.includes('npm install') && readme.includes('https://github.com/zhangjiadi225/voxlet/'));
  }
});

test('only seven npm packages, with separate player and combined archives', t => {
  assert.deepEqual([...SDK_PACKAGES, CLI_PACKAGE].map(p => p.name), [
    '@voxlet/protocol', '@voxlet/web', '@voxlet/web-full', '@voxlet/compiler',
    '@voxlet/react-native', '@voxlet/react-native-player', '@voxlet/cli',
  ]);
  const root = fixture(t);
  for (const file of ['packages/react-native/package.json', 'packages/protocol/package.json',
    'packages/distribution/release.cjs', 'LICENSE']) {
    cpSync(file, join(root, file));
  }
  for (const mod of ['index', 'native', 'player', 'runtime', 'compiler']) {
    put(join(root, 'packages/react-native/dist', mod + '.js'));
  }
  for (const suffix of ['', '-player']) {
    const android = join(root, 'target/native-android' + suffix);
    put(join(android, 'java/com/voxlet/VoxletView.kt'));
    put(join(android, 'consumer-rules.pro'));
    put(join(android, 'voxlet.aar'));
    for (const abi of ['arm64-v8a', 'x86_64']) {
      put(join(android, 'jniLibs', abi, 'libvoxlet_ffi.so'), abi + suffix);
    }
  }
  const out = join(root, 'out');
  mkdirSync(out);
  const pins = prepareReleaseAssets(root, out, { engineOnly: true, requireAll: false });
  assert.deepEqual(Object.keys(pins), ['@voxlet/react-native', '@voxlet/react-native-player']);
  for (const pkg of SDK_PACKAGES.filter(p => p.dir === 'packages/react-native')) {
    const suffix = pkg.variant?.player ? '-player' : '';
    const files = pins[pkg.name];
    assert.equal(Object.keys(files).length, 2);
    const dir = stagePackage(root, pkg, files);
    const read = path => readFileSync(join(dir, path), 'utf8');
    const meta = JSON.parse(read('package.json'));
    assert.deepEqual(meta.voxletAssets, files);
    assert.equal(meta.optionalDependencies, undefined);
    assert.equal(existsSync(join(dir, 'dist/compiler.js')), !suffix);
    assert.equal(existsSync(join(dir, meta.main)), true);
    assert.deepEqual(inspectEngine(pkg, [], read), []);
    assert.ok(inspectEngine(pkg, [{ path: 'assets/demo.vxc' }], read).length);
    const arm = 'voxlet-android' + suffix + '-arm64-v8a.tar.xz';
    const dest = join(root, 'cache', 'v' + meta.version, arm + '-' + files[arm].sha256);
    mkdirSync(dest, { recursive: true });
    release.unpackArchive(join(out, arm), dest);
    assert.equal(release.acquire(meta, arm, { store: join(root, 'cache') }), dest);
    assert.equal(existsSync(join(dest, 'jniLibs/x86_64')), false);
    assert.equal(existsSync(join(dest, 'voxlet.aar')), false);
    put(join(dest, 'consumer-rules.pro'), 'changed');
    assert.throws(() => release.acquire(meta, arm, { store: join(root, 'cache') }), /Modified/);
    assert.throws(() => release.acquire(meta, 'voxlet-other.tar.xz'), /No pinned/);
  }
  assert.throws(() => prepareReleaseAssets(root, out, { engineOnly: true, requireAll: true }), /native-ios/);
});

test('budget includes the bridge and both Android architectures', () => {
  const assets = {
    'voxlet-android-arm64-v8a.tar.xz': { bytes: 3000000 },
    'voxlet-android-x86_64.tar.xz': { bytes: 3916898 },
  };
  checkInstallSize('@voxlet/react-native', 16350, assets);
  assert.throws(() => checkInstallSize('@voxlet/react-native', 16351, assets), /exceeds/);
});

test('web installs and their WebAssembly modules have independent size limits', () => {
  for (const [name, packed, size] of [
    ['@voxlet/web', 810000, 2650000],
    ['@voxlet/web-full', 2080000, 7400000],
    ['@voxlet/compiler', 1578279, 5650000],
  ]) {
    const file = { path: 'wasm/voxlet_ffi_bg.wasm', size };
    checkInstallSize(name, packed, {}, [file]);
    assert.throws(() => checkInstallSize(name, packed + 1, {}, [file]), /exceeds/);
    file.size++;
    assert.throws(() => checkInstallSize(name, packed - 1, {}, [file]), /wasm exceeds/);
  }
});

test('standalone skills include local measurement code without model weights or environments', () => {
  for (const [dir, files] of [
    ['skills/voxlet-craft/scripts/figure/vision/', ['worker.py', 'weights.py', 'requirements.txt', 'index.mjs']],
    ['skills/voxlet-craft/scripts/figure/paired/', ['worker.py', 'requirements.txt', 'index.mjs']],
  ]) {
    for (const file of files) assert.ok(skillFile(dir + file));
    for (const file of ['face.onnx', 'hrnet.safetensors', '.venv/bin/python', 'cache/tmp.py', 'x.pyc', 'log.txt'])
      assert.ok(!skillFile(dir + file));
  }
  assert.ok(!skillFile('skills/voxlet-craft/scripts/figure/other/worker.py'));
  assert.ok(!skillFile('skills/voxlet-usage/scripts/worker.py'));
  assert.ok(!skillFile('skills/voxlet-usage/scripts/figure/paired/worker.py'));
});

test('standalone skills retain local references and link to the matching repository version', () => {
  const md = '[doc](../../docs/GUIDE.md#demo) [skill](../voxlet-usage/SKILL.md)';
  assert.equal(skillLinks(md, 'skills/voxlet-craft/SKILL.md', '2.0.0'),
    '[doc](https://github.com/zhangjiadi225/voxlet/blob/v2.0.0/docs/GUIDE.md#demo) [skill](../voxlet-usage/SKILL.md)');
});

test('agent setup is repeatable, preserves other registrations and removes only managed links', t => {
  const home = fixture(t);
  const store = join(home, '.voxlet');
  const source = join(store, 'v2.0.0', 'voxlet-skills.tar.gz-' + 'a'.repeat(64), 'skills');
  const entry = join(home, 'global cli', 'voxlet.mjs');
  put(join(source, 'voxlet-craft/SKILL.md'));
  for (const client of Object.values(clients(home, {}))) {
    const toml = client.bin === 'codex';
    const original = toml ? '[mcp_servers.other]\ncommand = "other"\n' :
      JSON.stringify({ mcpServers: { other: { command: 'other' } }, keep: true });
    put(client.file, original);
    const read = () => readFileSync(client.file, 'utf8');
    const install = () => planAgent(client, { entry, store, source })();
    install();
    const first = read();
    assert.ok(first.includes(JSON.stringify(entry)));
    assert.ok(first.includes('other'));
    install();
    assert.equal(read(), first);
    const skill = join(client.skills, 'voxlet-craft/SKILL.md');
    assert.equal(readFileSync(skill, 'utf8'), 'fixture');
    put(join(client.skills, 'voxlet-personal/SKILL.md'), 'personal');
    planAgent(client, { entry, store })();
    assert.equal(existsSync(skill), false);
    assert.ok(existsSync(join(client.skills, 'voxlet-personal/SKILL.md')));
    if (toml) assert.equal(read(), original);
    else assert.deepEqual(JSON.parse(read()), JSON.parse(original));
  }
});

test('existing custom servers and manual skills survive setup conflicts', t => {
  const home = fixture(t);
  const client = clients(home, {}).codex;
  const source = join(home, 'source');
  put(join(source, 'voxlet-usage/SKILL.md'));
  const plan = () => planAgent(client, { source, entry: 'new', store: join(home, '.voxlet') });
  put(client.file, '[mcp_servers.voxlet]\ncommand = "custom"\n');
  assert.throws(plan, /not managed/);
  put(client.file, '[mcp_servers]\nvoxlet = { command = "custom" }\n');
  assert.throws(plan, /not managed/);
  assert.equal(existsSync(client.skills), false);
  put(client.file, '');
  const manual = join(client.skills, 'voxlet-usage/SKILL.md');
  put(manual, 'user');
  assert.throws(plan, /not managed/);
  assert.equal(readFileSync(manual, 'utf8'), 'user');
});

test('npx setup registers the persistent global launcher and checks downloaded skill bytes',
  { skip: process.platform === 'win32' }, t => {
    // Give the installer an isolated home, package manager and downloader.
    const home = fixture(t);
    const bin = join(home, 'bin');
    const source = join(home, 'payload');
    const asset = join(home, 'voxlet-skills.tar.gz');
    put(join(source, 'skills/voxlet-usage/SKILL.md'));
    execFileSync('tar', ['-czf', asset, '-C', source, '.']);
    const pin = { sha256: release.sha256(asset), tree: release.treeHash(source), bytes: 0 };
    for (const file of ['package.json', 'bin', 'scripts']) {
      cpSync(join('packages/cli', file), join(home, 'packages/cli', file), { recursive: true });
    }
    cpSync('packages/distribution/release.cjs', join(home, 'packages/distribution/release.cjs'));
    const stage = stagePackage(home, CLI_PACKAGE, { 'voxlet-skills.tar.gz': pin });
    function shim(name, body) {
      put(join(bin, name), '#!/bin/sh\nset -eu\n' + body + '\n');
      chmodSync(join(bin, name), 0o755);
    }
    shim('curl', 'while [ "$1" != "-o" ]; do shift; done\ncp "$HOME/voxlet-skills.tar.gz" "$2"');
    shim('npm', 'case "$1" in\nroot) echo "$HOME/global";;\ninstall) mkdir -p "$HOME/global/@voxlet"; cp -R "$STAGE" "$HOME/global/@voxlet/cli";;\n*) exit 1;;\nesac');
    shim('voxlet', '[ "$1" = mcp ] && [ "$2" = --help ]');
    const setup = () => execFileSync(process.execPath, [join(stage, 'scripts/setup.mjs'), 'setup',
      '--agent', 'codex'], { stdio: 'pipe', env: {
      HOME: home, PATH: bin + ':/usr/bin:/bin', STAGE: stage, VOXLET_BIN_PATH: join(bin, 'voxlet'),
    } });
    const original = readFileSync(asset);
    put(asset, 'corrupt download');
    assert.throws(setup, /SHA-256 mismatch/);
    assert.equal(existsSync(join(home, 'global')), false);
    put(asset, original);
    setup();
    const config = readFileSync(join(home, '.codex/config.toml'), 'utf8');
    assert.ok(config.includes(join(home, 'global/@voxlet/cli/bin/voxlet.mjs')));
    assert.ok(!config.includes(stage));
    assert.ok(existsSync(join(home, '.agents/skills/voxlet-usage/SKILL.md')));
    assert.equal(existsSync(join(home, '.cursor')), false);
    rmSync(asset);
    setup(); // Cached, no network and no duplicate registration.
    assert.equal(readFileSync(join(home, '.codex/config.toml'), 'utf8'), config);
  });
