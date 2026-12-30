// Stage only runtime bundles and QA frames. The full editable scroll library
// stays outside public/ and is never included in an SDK or project archive.
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync,
  rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { renderPreview, styleIds } from '../../../examples/preview.mjs';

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

const index = join(dest, 'index.json');

function preparePreviews() {
  const whale = join(studio, 'public/deepseek-whale-stage.vxc');
  const preview = render(whale, 'deepseek-whale', [640, 400], '--clip', 'idle', '--seek-ms', '1200');
  copyFileSync(join(preview, 'scroll-night.png'), join(dest, 'deepseek-whale.night.png'));

  renderPreview('airmail', join(dest, 'airmail.png'));
  for (const id of styleIds) renderPreview(id, join(dest, 'styles', id + '.png'));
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
  preparePreviews();
  for (const [id, en, zh, spec, ms] of sources.scenes) {
    stage(join(scroll, id + '.vxc'), { id, en, zh, spec, group: 'scenes', localOnly: true }, ms);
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
      const scene = join(work, name + '-' + key + '.vxc');
      run('build', join(out, rep.vxc_path), '--compact', '--out', scene);
      stage(scene, {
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
