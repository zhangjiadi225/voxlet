// Inspect isolated, aligned actors against their own full-particle reference.
// Requires a flat background, a local GPU, and ffmpeg for lossless RGBA reads.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import { dirname, join, resolve } from 'node:path';

const [cli, config, parent] = process.argv.slice(2);
if (!parent) throw new Error('Usage: node scripts/authoring/coverage.mjs CLI CASE.json OUT');
const read = file => JSON.parse(fs.readFileSync(file));
const { source, rep, particles, grid } = read(config);
const { layouts, span, center_z, action, time_ms } = grid;
const budget = 650_000;
fs.mkdirSync(parent, { recursive: true });
const root = fs.mkdtempSync(join(parent, 'coverage-'));
console.log(root);
const project = join(root, 'project');
execFileSync(cli, ['entity', 'build', resolve(dirname(config), source), '--out', project]);
const { revision } = read(join(project, 'entity-build.json')).representations[rep].asset;
const asset = { directory: 'project', rep, revision };
const actor = index => 'model' + String(index).padStart(2, '0');
const pitch = 0.32;

function entity(verb, directory, input) {
  return JSON.parse(execFileSync(cli, ['entity', verb, directory, '--request', JSON.stringify(input)],
    { maxBuffer: 16 * 1024 * 1024 }));
}

function compose(cols, rows, yaw) {
  const id = ['grid', cols, rows, yaw].join('-');
  const actors = {};
  for (let i = 0; i < cols * rows; i++) {
    const x = (i % cols + (1 - cols) / 2) * span;
    const z = (Math.floor(i / cols) + 0.5) * span / Math.cos(pitch);
    actors[actor(i)] = { asset: 'shared', action, position: [x, 0, z], yaw_deg: yaw };
  }
  const cameras = ['near', 'far'].map(name => ({
    name, id: name, target: [0, 0, rows * span / (2 * Math.cos(pitch)) + center_z],
    yaw_rad: 0, pitch_rad: pitch, ortho_height_voxels: rows * span * (name === 'near' ? 1 : 2),
  }));
  entity('edit', root, { mode: 'compose', output: id, cast: { id, assets: { shared: asset }, actors, cameras } });
  const directory = join(root, id);
  execFileSync(cli, ['check', join(directory, 'scene.vxc')]);
  return directory;
}

function rgba(dir, image) {
  return execFileSync('ffmpeg', ['-v', 'error', '-i', join(dir, image.path), '-f', 'rawvideo', '-pix_fmt', 'rgba', '-'],
    { maxBuffer: 128 * 1024 * 1024 });
}

function delta(a, b, i, j = i) {
  return Math.max(Math.abs(a[i] - b[j]), Math.abs(a[i + 1] - b[j + 1]),
    Math.abs(a[i + 2] - b[j + 2]), Math.abs(a[i + 3] - b[j + 3]));
}

function measure(ref, actual, omitted, cols, rows, size, cell) {
  const [w, h] = size;
  for (const image of [ref, actual, omitted]) assert.equal(image.length, w * h * 4);
  const left = (w - cols * cell) / 2;
  const top = (h - rows * cell) / 2;
  let peerMax = 0;
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      // The omitted actor is in the lower left. Include the margins in the control.
      if (x >= left && x < left + cell && y >= h - top - cell && y < h - top) continue;
      peerMax = Math.max(peerMax, delta(actual, omitted, 4 * (y * w + x)));
    }
  }

  const block = Math.max(4, cell / 16);
  let occupied = 0, empty = 0, missing = 0, intersection = 0, union = 0;
  for (let row = 0; row < rows; row++) {
    for (let col = 0; col < cols; col++) {
      const x0 = left + col * cell, y0 = top + row * cell;
      const offset = (x, y) => 4 * ((y0 + y) * w + x0 + x);
      const mask = new Uint8Array(cell * cell);
      const found = new Uint8Array(cell * cell);
      for (let y = 0; y < cell; y++) {
        for (let x = 0; x < cell; x++) {
          const i = offset(x, y);
          const a = delta(ref, ref, i, 0) > 12;
          const b = delta(actual, actual, i, 0) > 12;
          if (a && (x === 0 || y === 0 || x === cell - 1 || y === cell - 1)) {
            throw new Error('reference touches a tile edge, check the framing');
          }
          mask[y * cell + x] = Number(a);
          found[y * cell + x] = Number(b);
          if (a && b) intersection++;
          if (a || b) union++;
        }
      }
      assert(mask.includes(1), 'reference cell is empty');
      function nearby(x, y) {
        for (let j = Math.max(0, y - 1); j < Math.min(cell, y + 2); j++) {
          for (let i = Math.max(0, x - 1); i < Math.min(cell, x + 2); i++) {
            if (found[j * cell + i]) return true;
          }
        }
        return false;
      }
      for (let by = 0; by < cell; by += block) {
        for (let bx = 0; bx < cell; bx += block) {
          let count = 0, lost = 0;
          for (let y = by; y < by + block; y++) {
            for (let x = bx; x < bx + block; x++) {
              if (!mask[y * cell + x]) continue;
              count++;
              if (!nearby(x, y)) lost++;
            }
          }
          missing += lost;
          if (count < block) continue;
          occupied++;
          if (count === lost) empty++;
        }
      }
    }
  }
  assert(occupied > 0);
  return { occupied, empty, missing, peerMax, iou: intersection / union };
}

assert(layouts.length > 0 && revision);
const results = [];
for (const [cols, rows] of layouts) {
  const count = cols * rows;
  assert(count * particles <= 1_500_000, 'full reference exceeds the scene limit');
  for (const yaw of [0, 90, 180]) {
    const dir = compose(cols, rows, yaw);
    for (const [camera, unit] of [['near', 256], ['far', 256], ['far', 64]]) {
      const cell = camera === 'near' ? unit : unit / 2;
      const size = [cols * unit, rows * unit];
      const request = { op: 'scene_render', actor: actor(0), time_ms, camera, size };
      const render = (label, particle_budget, detail) => {
        const frame = entity('query', dir, { ...request, particle_budget, detail });
        fs.writeFileSync(join(dir, [camera, unit, label].join('-') + '.json'), JSON.stringify(frame));
        assert.equal(frame.fixed_particle_plan, true);
        assert.equal(frame.image.capture.budget, particle_budget);
        assert.equal(frame.actual_clip, action ?? '__rest');
        assert.equal(frame.time_ms, time_ms);
        assert.deepEqual(frame.size, size);
        const draws = frame.image.capture.allocations;
        const sum = list => list.reduce((s, d) => s + d.drawn, 0);
        assert.equal(frame.particles, sum(draws));
        assert.equal(frame.without_particles, sum(draws.filter(d => d.actor !== frame.actor)));
        assert(frame.particles <= particle_budget);
        return frame;
      };
      const full = render('full', 1_500_000, 'full');
      assert.equal(full.particles, count * particles);
      const reference = rgba(dir, full.image);
      for (const label of ['natural', 'full-request']) {
        const frame = render(label, budget, label === 'natural' ? undefined : 'full');
        if (label === 'full-request') assert.equal(frame.particles, Math.min(full.particles, budget));
        const metrics = measure(reference, rgba(dir, frame.image), rgba(dir, frame.reference), cols, rows, size, cell);
        const row = { count, cols, rows, yaw, cell, label, particles: frame.particles, ...metrics };
        results.push(row);
        console.log(JSON.stringify(row));
      }
    }
  }
}
fs.writeFileSync(join(root, 'results.json'), JSON.stringify(results, null, 2));
assert(results.every(r => r.empty === 0 && r.peerMax <= 1), 'lost a block or changed an unrelated tile');
