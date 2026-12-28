// Stage only runtime bundles and QA frames. The full editable scroll library
// stays outside public/ and is never included in an SDK or project archive.
import { execFileSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync,
  rmSync, statSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const studio = fileURLToPath(new URL('..', import.meta.url));
const root = resolve(studio, '../..');
const cli = resolve(process.env.VOXLET_BIN || join(root, 'target/debug/voxlet'));
const dest = join(studio, 'public/playground');
const scroll = join(root, 'showcase/scenes/qingming-living-scroll');
const read = file => JSON.parse(readFileSync(file, 'utf8'));
const sourceFile = join(studio, 'src/registries/playgroundSources.json');
const sources = read(sourceFile);
const run = (...args) => execFileSync(cli, args, { encoding: 'utf8', maxBuffer: 8 * 1024 * 1024 });
const catalog = [];
mkdirSync(dest, { recursive: true });
mkdirSync(join(root, 'target'), { recursive: true });
const work = mkdtempSync(join(root, 'target/studio-playground-'));

// Splitting the scroll takes much longer than starting Vite. Reuse the
// generated scroll only while its inputs, tool and every output still match.
const index = join(dest, 'index.json');
function prepareScroll() {
  const inputs = [cli, fileURLToPath(import.meta.url), sourceFile,
    ...readdirSync(scroll).filter(f => f.endsWith('.mjs')).map(f => join(scroll, f)),
    ...readdirSync(join(scroll, 'art')).map(f => join(scroll, 'art', f))];
  const lastBuild = statSync(index, { throwIfNoEntry: false })?.mtimeMs;
  if (lastBuild && inputs.every(f => statSync(f).mtimeMs <= lastBuild)) {
    const byId = new Map(read(index).map(entry => [entry.id, entry]));
    const cached = sources.scenes.map(([id]) => byId.get(id));
    const size = file => statSync(join(dest, file), { throwIfNoEntry: false })?.size;
    if (cached.every(entry => entry && size(entry.id + '.vxc') === entry.bytes
      && size(entry.id + '.png') && size(entry.id + '.night.png'))) {
      catalog.push(...cached);
      return;
    }
  }
  const output = join(work, 'scroll');
  for (const script of ['make', 'particles', 'assemble']) {
    execFileSync(process.execPath, [join(scroll, script + '.mjs'), output], {
      stdio: 'inherit', env: { ...process.env, VOXLET_BIN: cli },
    });
  }
  for (const [id, en, zh, spec, ms] of sources.scenes) {
    stage(join(output, id + '.vxc'), { id, en, zh, spec, group: 'scenes', localOnly: true }, ms);
  }
}

function render(file, id, [width, height], ...options) {
  const preview = join(work, 'qa', id);
  run('render-qa', file, '--out', preview, '--width', String(width), '--height', String(height),
    '--upscale', '1', '--gif-frames', '0', ...options);
  copyFileSync(join(preview, 'scroll-day.png'), join(dest, id + '.png'));
  return preview;
}

function stage(file, entry, ms = 0) {
  const { id, group } = entry;
  run('check', file);
  const info = JSON.parse(run('inspect', file, '--summary', '--json'));
  const frame = info.camera_presets.includes('scroll') ? [1220, 502] : undefined;
  const actor = info.actors[0];
  const clip = actor.clips.find(c => c.id === 'idle') ?? actor.clips.find(c => c.id !== '__rest');
  const startClip = group === 'studies' ? clip?.id : undefined;
  const preview = render(file, id, frame ?? [640, 384],
    '--seek-ms', String(ms), ...(frame ? ['--preset', 'scroll'] : []), ...(startClip ? ['--clip', startClip] : []));
  copyFileSync(file, join(dest, id + '.vxc'));
  copyFileSync(join(preview, 'scroll-night.png'), join(dest, id + '.night.png'));
  catalog.push({ ...entry, actor: actor.id, preset: info.camera_presets[0], startClip,
    bytes: info.file_bytes, frame });
}

try {
  prepareScroll();
  // The editable ShanHai drawings and the baked creatures are separate works.
  const drawings = join(root, 'examples/authoring/shanhai');
  for (const name of readdirSync(drawings)) {
    const input = join(drawings, name, 'entity.json');
    if (!existsSync(input)) continue;
    const out = join(work, 'source-' + name);
    run('entity', 'build', input, '--out', out);
    const front = read(join(out, 'entity-build.json')).representations.front;
    const file = join(out, front.vxc_path);
    run('check', file);
    render(file, 'source-' + name, [420, 256], '--clip', 'idle', '--transparent');
  }
  for (const [owner, name, title] of sources.studies) {
    const dir = join(root, owner, 'authoring', name);
    const input = join(dir, 'entity.json');
    const out = join(work, name);
    run('entity', 'build', input, '--out', out);
    const entity = read(join(out, 'entity-build.json'));
    for (const [key, rep] of Object.entries(entity.representations)) {
      const pixels = rep.kind === 'pixels';
      const kind = pixels ? '2D' : '3D';
      stage(join(out, rep.vxc_path), {
        id: 'study-' + name + '-' + key, en: entity.display_name + ' · ' + kind, zh: title + ' · ' + kind,
        spec: rep.resolution, pixels, group: 'studies', localOnly: owner === 'showcase', license: entity.license,
      }, 500);
    }
  }
  writeFileSync(index, JSON.stringify(catalog, null, 2) + '\n');
  console.log('Prepared ' + catalog.length + ' Playground bundles.');
} finally {
  rmSync(work, { recursive: true });
}
