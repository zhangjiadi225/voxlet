// Synchronize one export from the dev-only director. No browser, renderer or
// previous source archive is needed once the exported files are on disk.
import { deepStrictEqual } from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import {
  existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, utimesSync, writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { packPreview, readPreview } from '../../../scripts/authoring/preview-card.mjs';
import { layerManifest } from '../../../scripts/authoring/layer-source.mjs';

const poses = process.argv[3] === '--poses';
if (process.argv.length !== (poses ? 4 : 3)) throw Error('Usage: pnpm sync:assets <export-directory> [--poses]');
const input = resolve(process.argv[2]);
const site = fileURLToPath(new URL('../', import.meta.url));
const cli = resolve(process.env.VOXLET_BIN || join(site, '../../target/debug/voxlet'));
const json = name => JSON.parse(readFileSync(join(input, name + '.json'), 'utf8'));
const outputs = new Map();
const catalog = [];
const ids = new Set();

function unchanged(path, bytes) {
  const dest = join(site, path);
  return existsSync(dest) && bytes.equals(readFileSync(dest));
}

function sceneFile(folder, name) {
  const file = name + '.vxc';
  const source = join(input, file);
  // The CLI also accepts editable JSON. This import only accepts native scenes.
  if (readFileSync(source).toString('ascii', 0, 4) !== 'VXC1') throw Error('Invalid scene ' + file);
  const compact = join(temp, file);
  // Compare the shipped representation, even when the browser exports
  // the same scene using the default lossless layout.
  execFileSync(cli, ['build', source, '--compact', '--out', compact]);
  execFileSync(cli, ['check', compact]);
  outputs.set(folder + '/' + file, readFileSync(compact));
}

const temp = mkdtempSync(join(tmpdir(), 'voxlet-website-'));
const files = [];
const archiveTime = new Date('2000-01-01T00:00:00Z');
function add(path, data) {
  const dest = join(temp, path);
  mkdirSync(dirname(dest), { recursive: true });
  writeFileSync(dest, data);
  // Keep an unchanged snapshot byte-stable across export dates.
  utimesSync(dest, archiveTime, archiveTime);
  files.push(path);
}
function save(path, data, indent) {
  if (data === undefined) throw Error('Missing data for ' + path);
  add(path, JSON.stringify(data, null, indent) + '\n');
}
function entities(scene, folder, sources, actors) {
  const byAsset = new Map();
  for (const [key, { asset }] of Object.entries(actors)) {
    if (!byAsset.has(asset)) byAsset.set(asset, key);
  }
  for (const [id, source] of Object.entries(sources)) {
    if (!/^[a-zA-Z0-9_-]+$/.test(id) || ids.has(id)) throw Error('Invalid or duplicate entity ' + id);
    ids.add(id);
    const path = `objects/${folder}/${id}.json`;
    save(path, layerManifest(source, byAsset.get(id)));
    catalog.push({
      scene, id, path, entity: source.entity_id, title: source.display_name ?? id,
      parts: Object.keys(source.parts).length, actions: Object.keys(source.actions ?? {}),
    });
  }
}

function film() {
  const welcome = json('welcome');
  const landscape = json('landscape');
  const street = json('after-rain');
  const performance = json('performance');
  if (!performance.frames?.length) throw Error('Missing performance frames');
  deepStrictEqual(performance.direction, street.direction, 'Mismatched film settings');
  deepStrictEqual(performance.islands, landscape.layout, 'Mismatched island layout');
  for (const [path, data] of [
    ['story/direction', street.direction], ['stage/placement', welcome.placement], ['landscape/layout', landscape.layout],
  ]) {
    deepStrictEqual(data, JSON.parse(readFileSync(join(site, 'src', path + '.json'), 'utf8')), 'Stale export for ' + path);
  }

  for (const [name, folder, { scene }] of [
    ['welcome', 'stage', welcome], ['landscape', 'islands', landscape], ['after-rain', 'actors', street],
  ]) {
    sceneFile('public/art', name);
    entities(name, folder, scene.sources, scene.cast.actors);
    save('scenes/' + name + '.cast.json', scene.cast);
  }
  sceneFile('assets', 'greeting');
  entities('greeting', 'actors', { greeting: json('greeting') }, { courier: { asset: 'greeting' } });

  // Import each exposure at native size, including its transparent margins.
  const runner = 'public/art/after-rain.vxc';
  const sheetPath = 'assets/plates/stride.vxc.br';
  const stride = join(input, 'stride.png');
  if (existsSync(stride) || !existsSync(join(site, sheetPath)) || !unchanged(runner, outputs.get(runner))) {
    const raw = join(temp, 'exposures.vxc');
    const compact = join(temp, 'stride.vxc');
    const report = JSON.parse(execFileSync(cli, [
      'dissect-sprite', stride, '--hand-drawn', '--grid', '13x13', '--id', 'stride', '--out-vxc', raw, '--json',
    ]));
    deepStrictEqual(report.frame_size, [384, 384], 'Export the original 4992×4992 stride.png');
    execFileSync(cli, ['build', raw, '--compact', '--out', compact]);
    execFileSync(cli, ['check', compact]);
    const bytes = readFileSync(compact);
    const current = join(site, sheetPath);
    if (!existsSync(current) || !readPreview(current).equals(bytes)) outputs.set(sheetPath, packPreview(bytes));
  }
  save('settings/direction.json', street.direction, 2);
  save('settings/layout.json', landscape.layout);
  save('settings/placement.json', welcome.placement);
  save('settings/instances.json', welcome.instances);
  save('tracks/performance.json', performance);
  save('tracks/footsteps.json', performance.effects);
  save('catalog.json', catalog, 2);
  add('PROMPTS.md', readFileSync(join(site, 'assets/PROMPTS.md')));
  add('LICENSE', readFileSync(join(site, '../../LICENSE')));
  execFileSync('zip', ['-qX', 'sources.zip', ...files.sort()], {
    cwd: temp, env: { ...process.env, TZ: 'UTC' },
  });
  outputs.set('assets/catalog.json', readFileSync(join(temp, 'catalog.json')));
  outputs.set('assets/first-light-sources.zip', readFileSync(join(temp, 'sources.zip')));
  console.log(catalog.length, 'entities,', performance.frames.length, 'frames');
}

try {
  if (poses) {
    for (const pose of ['courier-stand', 'courier-stride']) sceneFile('public/art', pose);
  } else {
    film();
  }
  for (const [path, data] of outputs) {
    if (unchanged(path, data)) continue;
    writeFileSync(join(site, path), data);
    console.log('Updated', path);
  }
} finally {
  rmSync(temp, { recursive: true, force: true });
}
