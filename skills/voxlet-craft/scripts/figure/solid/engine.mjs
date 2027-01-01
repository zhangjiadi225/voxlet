import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { join, relative, resolve } from 'node:path';
import { branches } from './branches.mjs';
import { islands } from './islands.mjs';
import { extent } from './view.mjs';
import { binding, readGlb, selection, skinRoles } from './glb.mjs';

export const read = file => JSON.parse(readFileSync(file, 'utf8'));
export const save = (file, value) => writeFileSync(file, JSON.stringify(value, null, 2) + '\n', { flag: 'wx' });

// No direct project writes. Re-inspect even on resume and make the CLI
// confirm the source identity, selection and active revision independently.
export function engine(cli, file, dir, resolution, resume) {
  const project = join(dir, 'project');
  const exec = args => execFileSync(resolve(cli), args, { maxBuffer: 96 * 1024 * 1024,
    stdio: ['ignore', 'pipe', 'pipe'] });
  const run = (...args) => JSON.parse(exec(args));
  const args = ['bake-mesh', file, '--id', 'figure', '--resolution', String(resolution),
    '--max-surfels', '9000', '--json'];
  const { static_inventory } = run(...args, '--inspect-editable');
  if (!static_inventory) throw Error('Missing static import inventory');
  const glb = readGlb(file);
  const selected = selection(static_inventory, glb.gltf);
  const selectionPath = join(dir, 'parts.json'), importPath = join(dir, 'import.json');
  if (resume) assert.deepEqual(read(selectionPath), selected, 'Selected source nodes changed');
  else {
    save(join(dir, 'inventory.json'), static_inventory);
    save(selectionPath, selected);
  }
  const request = [...args, '--static-parts', selectionPath];
  const { editable } = run(...request, '--inspect-editable');
  if (!editable?.editable) throw Error('Static import refused: ' + JSON.stringify(editable?.reasons));
  const result = resume ? read(importPath) : run(...request, '--editable-out', project);
  assert.equal(result.editable.source_content_id, selected.source_content_id);
  assert.equal(result.editable.revision, editable.revision, 'Mismatched static import');
  assert.equal(result.resolution, resolution);
  if (!resume) save(importPath, result);
  const packs = new Map();
  function bind(build, revision) {
    const solid = build.representations.solid;
    assert.equal(solid.vxc_path, build.primary_vxc_path, 'Mismatched primary scene');
    assert.equal(solid.asset.revision, revision, 'Stale pack');
    packs.set(solid.vxc_path, solid.asset.pack_path);
  }
  bind(read(join(project, 'entity-build.json')), editable.revision);
  const labels = new Map(selected.parts.map(({ part, nodes: [index] }) => {
    const node = glb.gltf.nodes[index];
    return [part, { index, name: node.name, ...binding(glb.gltf, index),
      skin: skinRoles(glb, index) }];
  }));

  function geometry(revision = editable.revision, draft) {
    const query = input => {
      const r = run('entity', 'query', project, '--request', JSON.stringify(input),
        ...(draft ? ['--draft', draft] : []));
      assert.equal(r.revision, revision, 'Stale geometry');
      return r.evidence;
    };
    const snapshot = query({ op: 'surface_sources', rep: 'solid', parts: [...labels.keys()], revision });
    assert.ok(snapshot.tags.includes('static-parts') && snapshot.action_count === 0);
    const sources = snapshot.nodes;
    const parts = {}, patches = [], points = [], byId = new Map();
    assert.equal(snapshot.node_count, labels.size);
    assert.equal(Object.keys(sources).length, labels.size);
    const roots = [...labels.keys()].filter(id => sources[id].spec.parent == null);
    assert.equal(roots.length, 1, 'Expected one static root');
    const root = roots[0];
    for (const [part, { index, name, label, attachment, parent, skin }] of labels) {
      // One shared local coordinate system. Reject an independent pivot,
      // extra transform or hierarchy instead of mixing coordinate spaces.
      if (part !== root) {
        assert.equal(sources[part].spec.parent, root);
        assert.deepEqual(sources[part].source.offset, [0, 0, 0]);
      }
      const group = parts[part] = { index, name, label, attachment, parent, points: {} };
      for (const [patch, data] of Object.entries(sources[part].source.patches)) {
        assert.equal(data.shape.kind, 'points');
        assert.ok(!data.strokes?.length, 'Unexpected strokes in the static import');
        assert.deepEqual(data.rotation_deg, [0, 0, 0]);
        assert.deepEqual(data.center, [0, 0, 0]);
        const patchPoints = [];
        for (const [id, point] of Object.entries(data.shape.points)) {
          assert.ok(!byId.has(id), 'Ambiguous sample identity');
          Object.assign(point, { id, part, patch }, skin?.(id));
          group.points[id] = point;
          byId.set(id, point);
          points.push(point);
          patchPoints.push(point);
        }
        patches.push({ part, patch, points: patchPoints });
      }
    }
    assert.equal(points.length, editable.samples, 'Point count changed');
    // Derive roles once in the unmodified rest pose. Evaluation owns the
    // original point sets, never a fresh classification of a reshaped draft.
    const data = { parts, patches, points, byId };
    if (draft) return data;
    const limbs = branches(points, glb.gltf, extent(points));
    if (limbs.labels.size) {
      const evidence = { arms: limbs.arms, feet: limbs.feet, inferred: 0, sided: 0, grips: 0, conflicts: 0 };
      for (const part of Object.values(parts)) {
        const vote = skinRoles(glb, part.index, limbs);
        for (const p of Object.values(part.points)) {
          const proposal = part.parent == null ? vote?.(p.id) :
            { skin: limbs.labels.get(part.parent), armRoot: limbs.roots.get(part.parent), grip: limbs.grips.get(part.parent) };
          if (!proposal?.skin) continue;
          const explicit = p.skin ?? part.attachment;
          if (explicit && explicit !== proposal.skin) {
            evidence.conflicts++;
            continue;
          }
          if (!p.skin) {
            p.skin = proposal.skin;
            evidence.inferred++;
          }
          if (proposal.armRoot != null) {
            p.armRoot = proposal.armRoot;
            evidence.sided++;
          }
          if (p.grip == null && proposal.grip != null) {
            p.grip = proposal.grip;
            evidence.grips++;
          }
        }
      }
      data.limbs = evidence;
    }
    data.islands = islands(glb,parts);
    return data;
  }

  function render(path, tag) {
    exec(['render-qa', join(project, path), '--out', join(dir, tag), '--width', '420',
      '--height', '300', '--upscale', '1', '--diag-views', '--seek-ms', '0']);
    return tag + '/diag-6views.png';
  }

  function check(path, tag, draw) {
    const scene = join(project, path);
    const pack = join(project, packs.get(path));
    const report = run('check', scene, '--json');
    const asset = run('check', pack, '--json');
    assert.ok(report.ok && asset.ok, 'Scene or pack check failed');
    save(join(dir, tag + '.check.json'), { scene: report, pack: asset });
    return { scene: relative(dir, scene), pack: relative(dir, pack), checked: true,
      gpu: draw ? render(path, tag) : undefined };
  }

  function trial(request) {
    const tag = request.operation_id;
    const path = join(dir, tag + '.request.json');
    save(path, request);
    const result = run('entity', 'edit', project, '--request', path);
    save(join(dir, tag + '.trial.json'), result);
    assert.equal(result.active_revision, editable.revision);
    assert.ok(result.entry.eligible && result.entry.state === 'draft', 'Candidate not eligible');
    const record = read(join(project, 'records', result.entry.candidate + '.json'));
    bind(record.build, result.entry.candidate_revision);
    return { result, path: record.build.primary_vxc_path,
      data: geometry(result.entry.candidate_revision, tag) };
  }

  return { editable: result.editable, geometry, check, trial, render, static_copy: result.static_copy };
}
