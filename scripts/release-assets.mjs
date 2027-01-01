// Non-npm payloads. Build from explicit paths, never archive a whole build tree.
import { execFileSync } from 'node:child_process';
import { chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { join, posix } from 'node:path';
import { brotliCompressSync, brotliDecompressSync, constants } from 'node:zlib';
import release from '../packages/distribution/release.cjs';

// Byte ceilings for compressed installs and uncompressed engine files.
// Keep the v1.1.0 ceilings where the v1.3.0 artifacts still fit.
// Compare each complete install, including its launcher and on-demand download.
const native = {
  '': { ios: 6515143, android: 6916898, bridge: 16350,
    slices: [7150000, 7200000, 8050000, 10400000] },
  '-player': { ios: 2926370, android: 3409901, bridge: 11751,
    slices: [3700000, 3700000, 4300000, 5200000] },
};
const cli = {
  'darwin-arm64': 10408601, 'darwin-x64': 11239650, 'linux-arm64': 11135931,
  'linux-x64': 11884399, 'win32-x64': 12149891,
};
const web = { protocol: 31000, web: 810000, 'web-full': 2080000, compiler: 1578279 };
const wasm = { web: 2650000, 'web-full': 7400000, compiler: 5650000 };

function checkSize(label, size, limit) {
  if (!Number.isFinite(size) || !limit) throw new Error('Missing size or budget for ' + label);
  if (size > limit) throw new Error(`${label} exceeds the size budget by ${size - limit} bytes (${size} > ${limit})`);
}

export function checkInstallSize(name, packed, assets, files = []) {
  const bytes = prefix => Object.entries(assets).reduce((n, [file, pin]) =>
    n + (file.startsWith(prefix) ? pin.bytes : 0), 0);
  if (name === '@voxlet/cli') {
    for (const [platform, limit] of Object.entries(cli)) {
      checkSize(platform, packed + bytes('voxlet-' + platform + '.') + bytes('voxlet-skills.'), limit + 2423);
    }
  } else if (name.startsWith('@voxlet/react-native')) {
    const base = native[name.slice('@voxlet/react-native'.length)];
    for (const platform of ['ios', 'android']) {
      const size = bytes('voxlet-' + platform);
      checkSize(platform, size, base[platform]);
      checkSize(name + '/' + platform, packed + size, base.bridge + base[platform]);
    }
    checkSize(name + '/both', packed + bytes('voxlet-'), base.bridge + base.ios + base.android);
  } else {
    const key = name.slice('@voxlet/'.length);
    checkSize(name, packed, web[key]);
    if (wasm[key]) {
      const module = files.find(file => file.path === 'wasm/voxlet_ffi_bg.wasm');
      checkSize(name + '/wasm', module?.size, wasm[key]);
    }
  }
}

function archive(dir, output) {
  const args = process.platform === 'linux'
    ? ['--sort=name', '--mtime=@0', '--owner=0', '--group=0', '--numeric-owner'] : [];
  execFileSync('tar', [...args, output.endsWith('.xz') ? '-cJf' : '-czf', output, '-C', dir, '.'],
    { env: { ...process.env, COPYFILE_DISABLE: '1' } });
}

// A standalone skill keeps local links to other skills. Refer to the tagged
// repository for documentation and previews outside the skills directory.
export function skillLinks(markdown, file, version) {
  return markdown.replace(/\]\(((?:\.\.\/)+[^)]+)\)/g, (original, href) => {
    const path = posix.join(posix.dirname(file), href);
    if (path.startsWith('skills/')) return original;
    const view = path.endsWith('/') ? 'tree' : 'blob';
    return `](https://github.com/zhangjiadi225/voxlet/${view}/v${version}/${path})`;
  });
}

export function skillFile(file) {
  return /^skills\/voxlet-[\w-]+\/(?:.+\.(md|json)|scripts\/(?:[\w-]+\/)*[\w-]+\.mjs)$/.test(file)
    || /^skills\/voxlet-craft\/scripts\/figure\/(?:vision|paired)\/(?:[\w-]+\.py|requirements\.txt)$/.test(file);
}

export function prepareReleaseAssets(root, out, { engineOnly, requireAll, version }) {
  const pins = {};
  const temp = mkdtempSync(join(out, 'stage-'));
  function stage(owner, name, source, paths, executables = []) {
    const payload = join(temp, name);
    mkdirSync(payload);
    for (const file of paths) {
      const dst = join(payload, file);
      cpSync(join(source, file), dst, { recursive: true });
      if (file.startsWith('skills/') && file.endsWith('.md')) {
        writeFileSync(dst, skillLinks(readFileSync(dst, 'utf8'), file, version));
      }
    }
    for (const [file, limit] of executables) {
      const dst = join(payload, file);
      const size = statSync(dst).size;
      if (!size) throw new Error('Empty binary ' + dst);
      if (limit) checkSize(name + '/' + file, size, limit);
      if (!name.endsWith('.br')) chmodSync(dst, 0o755);
    }
    const output = join(out, name);
    if (name.endsWith('.br')) {
      // The CLI is a single binary. Node decompresses it without an installer.
      writeFileSync(output, brotliCompressSync(readFileSync(join(payload, paths[0])), {
        params: { [constants.BROTLI_PARAM_QUALITY]: 10 },
      }));
    } else {
      cpSync(join(root, 'LICENSE'), join(payload, 'LICENSE'));
      archive(payload, output);
    }
    const tree = release.treeHash(payload);
    const extracted = mkdtempSync(join(temp, 'verify-'));
    if (name.endsWith('.br')) {
      writeFileSync(join(extracted, paths[0]), brotliDecompressSync(readFileSync(output)));
    } else {
      release.unpackArchive(output, extracted);
      for (const [file] of executables) {
        if (!(statSync(join(extracted, file)).mode & 0o111)) throw new Error('Missing execute bit for ' + file);
      }
    }
    if (release.treeHash(extracted) !== tree) throw new Error('Incomplete archive ' + name);
    const bytes = statSync(output).size;
    (pins[owner] ??= {})[name] = { sha256: release.sha256(output), tree, bytes };
    console.log(`  ${name}  ${bytes} bytes`);
  }
  function input(name) {
    const dir = join(root, 'target', name);
    if (existsSync(dir)) return dir;
    if (requireAll) throw new Error('Missing release input ' + dir);
    console.log('  Skipped unavailable target ' + name);
  }
  try {
    for (const [suffix, { slices }] of Object.entries(native)) {
      const owner = '@voxlet/react-native' + suffix;
      const ios = input('native-ios' + suffix);
      if (ios) {
        const framework = 'VoxletKit.xcframework';
        const binaries = ['ios-arm64', 'ios-arm64-simulator'].map((slice, i) =>
          [`${framework}/${slice}/VoxletKit.framework/VoxletKit`, slices[i]]);
        statSync(join(ios, framework, 'Info.plist'));
        stage(owner, 'voxlet-ios' + suffix + '.tar.xz', ios, [framework], binaries);
      }
      const android = input('native-android' + suffix);
      if (android) {
        for (const [i, abi] of ['arm64-v8a', 'x86_64'].entries()) {
          const library = 'jniLibs/' + abi + '/libvoxlet_ffi.so';
          stage(owner, `voxlet-android${suffix}-${abi}.tar.xz`, android,
            [library, 'java/com/voxlet/VoxletView.kt', 'consumer-rules.pro'], [[library, slices[i + 2]]]);
        }
      }
    }
    if (!engineOnly) {
      for (const platform of Object.keys(cli)) {
        const dir = input('cli-' + platform);
        const binary = platform.startsWith('win32') ? 'voxlet.exe' : 'voxlet';
        if (dir) stage('@voxlet/cli', 'voxlet-' + platform + '.br', dir, [binary], [[binary]]);
      }
      const skills = execFileSync('git', ['ls-files', '-z', 'skills/'], { cwd: root, encoding: 'utf8' })
        .split('\0').filter(skillFile);
      if (!skills.includes('skills/voxlet-usage/SKILL.md') || !skills.includes('skills/voxlet-craft/SKILL.md')) {
        throw new Error('Missing core Voxlet skills');
      }
      stage('@voxlet/cli', 'voxlet-skills.tar.gz', root, skills);
    }
  } finally {
    rmSync(temp, { recursive: true, force: true });
  }
  const sums = Object.values(pins).flatMap(group =>
    Object.entries(group).map(([name, pin]) => pin.sha256 + '  ' + name)).sort();
  writeFileSync(join(out, 'SHA256SUMS'), sums.join('\n') + '\n');
  return pins;
}
