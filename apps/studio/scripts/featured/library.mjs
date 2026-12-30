// The format crate provides the byte ranges. Studio never parses an engine
// directory or guesses correspondence from a character name or surface ID.
import { createHash } from 'node:crypto';
import { copyFileSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { assembleVoxletBundle } from '@voxlet/web/runtime';
import { sharedScenes } from '../../src/registries/featured/bestiary.ts';

const sha = bytes => createHash('sha256').update(bytes).digest('hex');
const file = id => 'featured-' + id + '.vxc';
const recipe = (dir, id) => join(dir, file(id) + '.json');
const part = (dir, name) => join(dir, 'parts', name);

export async function readScene(dir, id) {
  const manifest = JSON.parse(readFileSync(recipe(dir, id), 'utf8'));
  const bytes = await assembleVoxletBundle(manifest, async name => {
    const data = readFileSync(part(dir, name));
    if (!name.endsWith(sha(data) + '.bin')) throw Error('Invalid part ' + name);
    return data;
  });
  return { bytes, manifest };
}

export async function writeLibrary(dir, scenes) {
  mkdirSync(join(dir, 'parts'), { recursive: true });
  const unique = new Map();
  const layouts = new Map();
  for (const { id, bytes, storage } of scenes) {
    const pieces = [];
    function add(role, start, end) {
      if (start === end) return;
      const data = bytes.subarray(start, end);
      // Keep small headers and tiny clips local to avoid extra HTTP requests.
      const local = role === 'scene' || data.length < 256;
      const key = [role, local ? id : '', sha(data)].join(':');
      let piece = unique.get(key);
      if (!piece) {
        piece = { role, data, owners: new Set() };
        unique.set(key, piece);
      }
      if (!piece.data.equals(data)) throw Error('Conflicting part contents');
      piece.owners.add(id);
      pieces.push(piece);
    }
    let at = 0;
    for (const [role, start, length] of storage) {
      if (start < at || start + length > bytes.length || length <= 0) throw Error('Invalid CLI storage range');
      add('scene', at, start);
      add(role, start, start + length);
      at = start + length;
    }
    add('scene', at, bytes.length);
    layouts.set(id, pieces);
  }

  // One response per role and exact set of owners. Changing a clip cannot
  // change the hash of an unchanged body. Never fetch another cast's geometry.
  const groups = new Map();
  for (const piece of unique.values()) {
    const key = [piece.role, ...piece.owners].join(':');
    if (!groups.has(key)) groups.set(key, { buffers: [], size: 0 });
    const group = groups.get(key);
    piece.group = group;
    piece.start = group.size;
    group.buffers.push(piece.data);
    group.size += piece.data.length;
  }
  for (const [key, group] of groups) {
    const data = Buffer.concat(group.buffers);
    group.name = key.split(':')[0] + '-' + sha(data) + '.bin';
    writeFileSync(part(dir, group.name), data);
  }

  for (const { id, bytes } of scenes) {
    const pieces = layouts.get(id);
    const sources = [...new Set(pieces.map(p => p.group))];
    const files = sources.map(g => [g.name, g.size]);
    const runs = [];
    for (const { group, start, data } of pieces) {
      const index = sources.indexOf(group);
      const last = runs.at(-1);
      if (last && last[0] === index && last[1] + last[2] === start) last[2] += data.length;
      else runs.push([index, start, data.length]);
    }
    writeFileSync(recipe(dir, id), JSON.stringify({ size: bytes.length, sha256: sha(bytes), files, runs }) + '\n');
    if (!bytes.equals((await readScene(dir, id)).bytes)) throw Error('Library round trip failed for ' + id);
  }
}

// Install only after validation and GPU renders. Remove previously generated
// files only when no installed exhibit references them anymore.
export function installLibrary(dir, dest, ids) {
  const used = () => {
    const names = new Set();
    for (const id of sharedScenes) {
      let source;
      try { source = readFileSync(recipe(dest, id), 'utf8'); }
      catch (err) { if (err.code === 'ENOENT') continue; throw err; }
      for (const [name] of JSON.parse(source).files) names.add(name);
    }
    return names;
  };
  const previous = used();
  mkdirSync(join(dest, 'parts'), { recursive: true });
  for (const id of ids) {
    for (const [name] of JSON.parse(readFileSync(recipe(dir, id), 'utf8')).files) {
      copyFileSync(part(dir, name), part(dest, name));
    }
    copyFileSync(recipe(dir, id), recipe(dest, id));
    rmSync(join(dest, file(id)), { force: true });
  }
  const current = used();
  for (const name of previous) {
    if (!current.has(name) && /^[a-z]+-[a-f0-9]{64}\.bin$/.test(name)) rmSync(part(dest, name), { force: true });
  }
}
