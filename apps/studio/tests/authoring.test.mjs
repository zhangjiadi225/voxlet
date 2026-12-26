// VOXLET_SKIP_VIDEO_DOWNLOAD=1 pnpm run playground --build-only
// node --test apps/studio/tests/authoring.test.mjs
import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { createServer } from 'vite';
import { serializeAuthoringJson } from '@voxlet/web';

const studio = new URL('../', import.meta.url);
const glue = new URL('wasm/voxlet_ffi.js', studio);
const binary = new URL('wasm/voxlet_ffi_bg.wasm', studio);
const skip = (!existsSync(glue) || !existsSync(binary)) &&
  'Install wasm32-unknown-unknown and matching wasm-bindgen-cli, then run VOXLET_SKIP_VIDEO_DOWNLOAD=1 pnpm run playground --build-only';

test('signed coordinates survive file serialization with and without native raw JSON', t => {
  const input = { axis: [-0, 1, 0], label: 'hinge "-0.0"' };
  const roundTrip = () => JSON.parse(serializeAuthoringJson(input, 2));
  assert.deepEqual(roundTrip(), input);
  const descriptor = Object.getOwnPropertyDescriptor(JSON, 'rawJSON');
  if (descriptor) {
    t.after(() => Object.defineProperty(JSON, 'rawJSON', descriptor));
    Object.defineProperty(JSON, 'rawJSON', { value: undefined });
    assert.deepEqual(roundTrip(), input);
  }
});

test('Studio authoring worker with the local WebAssembly compiler', { skip }, async t => {
  const vite = await createServer({
    root: fileURLToPath(studio),
    configFile: false,
    server: { middlewareMode: true, ws: false, watch: null },
    optimizeDeps: { noDiscovery: true },
    resolve: { alias: { '/voxlet-wasm/voxlet_ffi.js': fileURLToPath(glue) } },
  });
  globalThis.self = {};
  t.after(() => {
    delete globalThis.self;
    return vite.close();
  });
  // Replace browser file transport only. The worker initializes the actual glue and WASM.
  t.mock.method(globalThis, 'fetch', async url => {
    if (String(url) === binary.href) {
      return new Response(readFileSync(binary), { headers: { 'Content-Type': 'application/wasm' } });
    }
    assert.match(url, /^\/authoring\//);
    const source = new URL('../../examples' + url, studio);
    return new Response(readFileSync(existsSync(source) ? source : new URL('public' + url, studio)));
  });
  const { SOURCE_PATHS } = await vite.ssrLoadModule('/src/registries/index.ts');
  const { loadCatalog } = await vite.ssrLoadModule('/src/features/authoring/library.ts');
  const { projectFile } = await vite.ssrLoadModule('/src/features/authoring/session.ts');
  await vite.ssrLoadModule('/src/features/authoring/compiler.worker.ts');

  // useCompiler serializes requests, and Worker messages cross a structured clone boundary.
  const send = message => new Promise((resolve, reject) => {
    self.postMessage = ({ error, reply }) => error ? reject(new Error(error)) : resolve(structuredClone(reply));
    self.onmessage({ data: structuredClone(message) });
  });
  const open = async project => (await send({ kind: 'open', project })).workspace;
  const step = command => send({ kind: 'step', command });
  const run = request => send({ kind: 'run', request });
  const save = (workspace, rep) => JSON.parse(serializeAuthoringJson(projectFile(workspace, rep)));

  for (const path of SOURCE_PATHS) {
    await t.test(`export and reopen ${path}`, async () => {
      const project = await loadCatalog(path);
      const workspace = await open(project);
      const { base } = workspace;
      assert.deepEqual(Object.keys(base.products).sort(), Object.keys(project.source.representations).sort());
      for (const { asset, vxc_path } of Object.values(base.products)) {
        assert.equal(asset.revision, base.revision);
        for (const file of [vxc_path, asset.pack_path, asset.locations_path]) {
          assert.ok(base.files.get(file)?.byteLength, file);
        }
      }
      const restored = await open(save(workspace, Object.keys(base.products)[0]));
      assert.equal(restored.base.revision, base.revision);
      assert.deepEqual(restored.base.result.checks, base.result.checks);
    });
  }

  await t.test('media reload failures preserve the timeline and the open entity session', async () => {
    const { base } = await open(await loadCatalog('flex'));
    const time_base = { num: 1, den: 1000 };
    const manifest = new File([JSON.stringify({
      schema_version: 1, id: 'project', revision: 1, time_base, canvas: [4, 3],
      source: { src_path: 'memory', width: 4, height: 3, time_base, frame_count: 2,
        duration_us: 90000, color_space: 'bt709', audio_tracks: 0 },
      frames: [{ frame_id: 0, pts: 7, duration: 40 }, { frame_id: 1, pts: 47, duration: 50 }],
      audio: [], layers: [], edits: [], annotations: [], shots: [],
    })], 'project.json');
    const plan = reply => JSON.parse(new TextDecoder().decode(reply.files.get('plan.json')));
    assert.equal(plan(await send({ kind: 'media', manifest })).pts, '7');
    await assert.rejects(send({ kind: 'media', manifest: new File(['{}'], 'bad.json') }));
    const after = await send({ kind: 'media', packet: { cmd: 'seekMediaFrame', frame_id: 1 } });
    assert.equal(plan(after).pts, '47');
    assert.equal((await step({ op: 'export', revision: base.revision })).result.revision, base.revision);
  });

  await t.test('compose a pinned duet and a second catalog entity', async () => {
    const { base } = await open(await loadCatalog('voxbot'));
    const { sceneTemplate } = await vite.ssrLoadModule('/src/features/authoring/scene.ts');
    const { cast, inspection } = sceneTemplate(base, 'front', 64);
    function verify({ result, files }) {
      assert.ok(files.get('scene.vxc')?.byteLength);
      assert.equal(result.inspection.samples.length, inspection.times_ms.length);
      for (const sample of result.inspection.samples) {
        assert.equal(sample.probes.visible.method, 'projected_source_centers');
      }
    }
    const scene = { op: 'scene', revision: base.revision, directory: 'current', export: true };
    verify(await step({ ...scene, cast, inspection }));
    const solid = await step({ ...scene, ...sceneTemplate(base, 'solid', 64) });
    for (const sample of solid.result.inspection.samples) assert.equal(sample.probes.gap.status, 'pass');
    const other = await loadCatalog('shanhai/jiuwei');
    cast.assets.other = { directory: 'other', rep: 'front' };
    cast.actors.right.asset = 'other';
    verify(await run({ op: 'scene', sources: { current: base.source, other: other.source }, cast, inspection }));
  });

  await t.test('discard, replay and accept a draft without replacing a valid session on bad input', async () => {
    const workspace = await open(await loadCatalog('flex'));
    const base_revision = workspace.base.revision;
    const adjust = degrees => step({ op: 'trial', base_revision, changes: [{ rep: 'shell', ops: [
      { op: 'angle', part: 'tube', action: 'turn', beat: 1, degrees },
    ] }] });
    await assert.rejects(adjust(145));
    const { draft } = await adjust(45);
    const candidate_revision = draft.version.revision;
    const project = save({ ...workspace, draft }, 'shell');
    assert.notEqual(candidate_revision, base_revision);
    await step({ op: 'discard', candidate_revision });
    await assert.rejects(step({ op: 'export', revision: candidate_revision }));
    const replay = await open(project);
    assert.equal(replay.base.revision, base_revision);
    assert.equal(replay.draft.version.revision, candidate_revision);
    const changedPolicy = structuredClone(project);
    changedPolicy.build.policy_id = 'other-policy';
    await assert.rejects(open(changedPolicy), /checks or artifacts/);
    const changedDraft = structuredClone(project);
    changedDraft.pending.build.artifacts = {};
    await assert.rejects(open(changedDraft), /checks or artifacts/);
    await assert.rejects(open({ ...project, pending: { ...project.pending, revision: '0000000000000000' } }),
      /replay mismatch/);
    // All rejected imports must have left the previously opened draft active.
    const { result } = await step({ op: 'accept', base_revision, candidate_revision });
    assert.equal(result.revision, candidate_revision);
    const accepted = await open(save({ base: draft.version }, 'shell'));
    assert.equal(accepted.base.source.actions.turn.angles_deg.tube[1], 45);
  });

  await t.test('passing automated checks cannot override a visual review requirement', async () => {
    const { base } = await open(await loadCatalog('shanhai/jiuwei'));
    const { draft } = await step({ op: 'trial', base_revision: base.revision, changes: [{ rep: 'front', ops: [
      { op: 'shift_layer', part: 'body', action: 'idle', beat: 2, delta_px: [1, 0] },
    ] }] });
    assert.equal(draft.report.trial.eligible, true);
    assert.equal(draft.version.result.requires_visual_review, true);
    await assert.rejects(step({ op: 'accept', base_revision: base.revision,
      candidate_revision: draft.version.revision }), /visual review/);
  });

  const image = (a, b) => (a.repeat(4) + b.repeat(4)).repeat(8);
  const rgba_hex = image('ca2055ff', '04abccff');
  const size = [8, 8];
  await t.test('confirm connected color regions before editing the pixel layer', async () => {
    const options = { group: 'rgba', grid: [1, 1] };
    const request = { op: 'regions', rgba_hex, size, options };
    const { result } = await run(request);
    const regions = result.frames.map(frame => frame.regions.map(r => r.id));
    assert.equal(regions[0].length, 2);
    options.confirm = {
      entity_id: 'drawing', source_id: result.source_id, rep: 'front',
      parts: [{ part: 'body', role: 'body', regions }],
      clip: { action: 'idle', edges_ms: [0, 125], looped: true },
    };
    const source = (await run(request)).result.candidate;
    const { base } = await open({ source, policy: {} });
    assert.deepEqual(base.products.front.clip_ids, ['__rest', 'idle']);
  });

  for (const input of [
    { kind: 'image', image: rgba_hex, seed: [0, 0], tolerance: 0 },
    { kind: 'mask', image: rgba_hex, mask: image('ffffffff', '000000ff'), channel: 'luma' },
    { kind: 'layers', layers: [image('00000000', '04abccff'), image('ca2055ff', '00000000')] },
  ]) {
    await t.test(`open split particles from ${input.kind}`, async () => {
      const { result } = await run({ op: 'split', entity_id: 'drawing', size, input });
      const { base } = await open({ source: result.candidate, policy: {} });
      assert.equal(Object.keys(base.source.parts).length, 2);
      assert.ok(base.files.get(base.products.dots.vxc_path)?.byteLength);
    });
  }

  await t.test('craft an animated sprite from a pixel grid', async () => {
    const recipe = JSON.stringify({ palette: { a: '#64d2ff' }, frames: [['.a.', 'aaa'], ['aaa', '.a.']] });
    const { files } = await send({ kind: 'pixel', recipe });
    assert.ok(files.get('scene.vxc')?.byteLength);
  });

  await t.test('pick a source pixel on the rendered rest pose and try a paint edit', async () => {
    const { base } = await open(await loadCatalog('shanhai/jiuwei'));
    const { pixelFrames } = await vite.ssrLoadModule('/src/features/authoring/controls/PixelTools.tsx');
    const { locations_path } = base.products.front.asset;
    const rest = pixelFrames(base.files.get(locations_path)).find(frame => frame.action === '__rest');
    const [y, x] = rest.parts.body.runs[0];
    const pose = { action: '__rest', beat: 0, canvas: [x, y] };
    const { result } = await step({ op: 'query', revision: base.revision, request: { op: 'pixel', rep: 'front', ...pose } });
    const owner = result.evidence.contributors.find(item => item.part === 'body');
    assert.ok(owner.source_pixel);
    const palette = base.source.representations.front.palette;
    const glyph = Object.keys(palette).find(key => palette[key].toLowerCase() !== palette[Object.keys(palette)[0]].toLowerCase());
    const { draft } = await step({ op: 'trial', base_revision: base.revision, changes: [{
      rep: 'front', ops: [{ op: 'paint_pixel', part: 'body', ...pose, glyph }],
    }] });
    assert.notEqual(draft.version.revision, base.revision);
  });

  await t.test('match an exported action pattern and apply the generated goals to a draft', async () => {
    const { base } = await open(await loadCatalog('inspector'));
    const action = async (name, pattern) => (await step({
      op: 'query', revision: base.revision, request: { op: 'action', action: name, pattern },
    })).result.evidence;
    const original = await action('wave.r');
    const plan = await action('wave.copy', original.pattern);
    assert.equal(plan.status, 'can_generate');
    assert.ok(plan.goal_scope.length);
    const { draft } = await step({
      op: 'trial', base_revision: base.revision, changes: plan.changes, add_goals: plan.add_goals,
    });
    assert.ok(draft.version.source.actions['wave.copy']);
  });

  await t.test('probe named particles and paint the checked selection', async () => {
    const { base } = await open(await loadCatalog('vessel'));
    const target = { part: 'cup', patch: 'walls' };
    const { result } = await step({ op: 'query', revision: base.revision, request: {
      op: 'probe_region', rep: 'solid', ...target, action: '__rest', revision: base.revision, time_ms: 0,
      size: [256, 256], detail: 'full', region: { kind: 'rect', rect: [0, 0, 256, 256] },
    } });
    const group = result.evidence.groups.find(g => g.revision === base.revision && g.patch === 'walls');
    assert.ok(group.runs.length && group.selection.count);
    const stroke = { id: 'paint', region: { kind: 'selection', selection: group.selection },
      effect: { kind: 'paint', material: { rgb: [10, 20, 30] } } };
    const { draft } = await step({ op: 'trial', base_revision: base.revision, changes: [{
      rep: 'solid', ops: [{ op: 'draw', ...target, stroke }],
    }] });
    assert.notEqual(draft.version.revision, base.revision);
    assert.ok(draft.version.source.representations.solid.nodes.cup.patches.walls.strokes.length);
  });

  await t.test('import a native point-cloud manifest, checks and separately selected source blocks', async () => {
    const { importFiles } = await vite.ssrLoadModule('/src/features/authoring/library.ts');
    const { base } = await open(await loadCatalog('vessel'));
    const { files, revision, policy } = base;
    const manifest = new File([files.get(`sources/${revision}.json`)], `${revision}.json`);
    const checks = new File([JSON.stringify(policy)], 'checks.json');
    const blocks = Array.from(files)
      .filter(([path]) => path.startsWith('sources/blocks/'))
      .map(([path, bytes]) => new File([bytes], path.split('/').at(-1)));
    assert.ok(blocks.length > 1);
    const previous = await open(await loadCatalog('flex'));
    const { draft } = await step({ op: 'trial', base_revision: previous.base.revision, changes: [
      { rep: 'shell', ops: [{ op: 'angle', part: 'tube', action: 'turn', beat: 1, degrees: 45 }] },
    ] });
    const selection = await importFiles([manifest, checks]);
    assert.equal(selection.manifest, await manifest.text());
    assert.equal(selection.required.size, blocks.length);
    assert.deepEqual(selection.policy, policy);
    await assert.rejects(importFiles([new File(['null'], 'checks.json')], selection), /Invalid checks/);
    const partial = await importFiles([...blocks.slice(1), new File(['{}'], '0000000000000000.json')], selection);
    assert.equal(partial.blocks.size, blocks.length - 1);
    await assert.rejects(open(partial), /Missing source block/);
    const damaged = new File([blocks[0], '\n'], blocks[0].name);
    const invalid = await importFiles([damaged], partial);
    await assert.rejects(open(invalid), /changed source block/);
    const complete = await importFiles([blocks[0]], invalid);
    await assert.rejects(open({ ...complete, revision: '0000000000000000' }), /revision/);
    await step({ op: 'query', revision: previous.base.revision, request: { op: 'checks' } });
    await step({ op: 'discard', candidate_revision: draft.version.revision });

    const restored = await open(complete);
    assert.equal(restored.base.revision, revision);
    assert.deepEqual(restored.base.result.checks, base.result.checks);
    assert.deepEqual(restored.base.source, base.source);
    const saved = save(restored, 'solid');
    assert.equal(saved.build.policy_id, base.result.checks.policy_id);
    assert.equal((await open(saved)).base.revision, revision);
    const separate = await importFiles([checks], await importFiles([manifest]));
    assert.deepEqual(separate.policy, policy);
  });

  await t.test('promote one v2 column, replay its draft and edit the v3 track by time', async () => {
    const { importFiles } = await vite.ssrLoadModule('/src/features/authoring/library.ts');
    const { jointTrack, motionTimes } = await vite.ssrLoadModule('/src/features/authoring/controls/keyframes.ts');
    const json = value => new File([JSON.stringify(value)], 'entity.json');
    const { source } = await loadCatalog('inspector');
    const original = await open(await importFiles([json(source)]));
    const { capabilities } = original.base.result;
    assert.ok(capabilities.source_versions.includes(3));
    assert.ok(['angle', 'trs'].every(kind => capabilities.track_kinds.includes(kind)));
    assert.ok(['insert_key', 'update_key', 'remove_key'].every(op => capabilities.key_ops.includes(op)));
    const part = 'forearm.r', action = 'wave.r', rep = 'solid', ms = 250;
    const edit = (base, op) => step({ op: 'trial', base_revision: base.revision, changes: [
      { rep, ops: [{ action, part, ...op }] },
    ] });
    const { draft } = await edit(original.base, { op: 'insert_key', key: { ms, deg: 24 } });
    assert.equal(original.base.source.schema_version, 2);
    assert.equal(draft.version.source.schema_version, 3);
    assert.deepEqual(draft.version.source.actions[action].beats_ms, source.actions[action].beats_ms);
    const track = draft.report.trial.tracks.find(t => t.rep === rep);
    assert.ok(track.samples.some(s => s.time_ms === ms && s.beat == null && s.sampled_beat === 2));
    const project = save({ ...original, draft }, rep);
    const restored = await open(await importFiles([json(project)]));
    const candidate = restored.draft.version;
    assert.equal(candidate.revision, draft.version.revision);
    const revision = candidate.revision;
    const times_ms = motionTimes(candidate.source, rep, action, 'hand.r');
    assert.ok(times_ms.includes(ms), 'a child trace includes the parent key');
    const { result } = await step({ op: 'query', revision, request: {
      op: 'trace', rep, action, marker: { part: 'hand.r' }, times_ms,
    } });
    assert.ok(result.evidence.samples.some(s => s.time_ms === ms && s.source_keys.includes(part)));
    await step({ op: 'accept', base_revision: original.base.revision, candidate_revision: revision });
    assert.equal((await open(await importFiles([json(candidate.source)]))).base.revision, revision);
    const accepted = await open(await importFiles([json(save({ base: candidate }, rep))]));
    assert.equal(accepted.base.revision, revision);
    await assert.rejects(edit(candidate, { op: 'insert_key', key: { ms, deg: 25 } }), /already exists/);
    await assert.rejects(edit(candidate, { op: 'remove_key', ms: 0 }), /endpoint/);
    const local = (await edit(candidate, { op: 'update_key', key: { ms, deg: 26 }, local: true })).draft.version;
    const clip = local.source.actions[action];
    assert.equal(jointTrack(clip, rep, part).keys.find(k => k.ms === ms).deg, 26);
    assert.equal(jointTrack(clip, 'front', part).keys.find(k => k.ms === ms).deg, 24);
    await open(save({ base: local }, rep));
    const removed = (await edit(local, { op: 'remove_key', local: true, ms })).draft.version.source;
    assert.ok(!motionTimes(removed, rep, action, part).includes(ms));
    assert.ok(motionTimes(removed, 'front', action, part).includes(ms));
  });

  await t.test('edit a local 3D transform and reopen a chunked v3 source', async () => {
    const { importFiles } = await vite.ssrLoadModule('/src/features/authoring/library.ts');
    const { result } = await run({ op: 'split', entity_id: 'sheet', size: [36, 36],
      input: { kind: 'layers', layers: ['ffcc00ff'.repeat(36 * 36)] } });
    const source = result.candidate;
    source.actions = { move: { beats_ms: [0, 300] } };
    const rep = 'dots', part = 'layer0', action = 'move';
    const { base } = await open({ source, policy: {} });
    const edit = (base, op) => step({ op: 'trial', base_revision: base.revision, changes: [
      { rep, ops: [{ part, action, local: true, ...op }] },
    ] });
    const key = { ms: 100, translation: [1, 2, 3], rotation_quat: [0, 0, 0, 1], scale: [2, 1, 1] };
    const v3 = (await edit(base, { op: 'insert_key', key })).draft.version;
    const { files, revision } = v3;
    const manifest = new File([files.get(`sources/${revision}.json`)], `${revision}.json`);
    assert.equal(JSON.parse(await manifest.text()).schema_version, 3);
    const blocks = Array.from(files).filter(([path]) => path.startsWith('sources/blocks/'))
      .map(([path, bytes]) => new File([bytes], path.split('/').at(-1)));
    const loaded = await open(await importFiles(blocks, await importFiles([manifest])));
    assert.equal(loaded.base.revision, revision);
    const keys = v => v.source.actions[action].representation_tracks[rep][part].keys;
    assert.deepEqual(keys(loaded.base)[1], key);
    const updated = (await edit(loaded.base, { op: 'update_key', key: { ...key, scale: [1, 1, 1] } })).draft.version;
    assert.deepEqual(keys(updated)[1].scale, [1, 1, 1]);
    await open(save({ base: updated }, rep));
    const removed = (await edit(updated, { op: 'remove_key', ms: key.ms })).draft.version;
    assert.deepEqual(keys(removed).map(k => k.ms), [0, 300]);
  });

  await t.test('preserve signed zeros when reopening a promoted hinge and composing a second entity', async () => {
    const { importFiles } = await vite.ssrLoadModule('/src/features/authoring/library.ts');
    const { source } = await loadCatalog('flex');
    const { base } = await open({ source, policy: {} });
    const { draft } = await step({ op: 'trial', base_revision: base.revision, changes: [{ rep: 'shell', ops: [
      { op: 'insert_key', part: 'tube', action: 'turn', local: true,
        key: { ms: 150, translation: [1, 0, 0], rotation_quat: [0, 0, 0, 1], scale: [1, 1, 1] } },
    ] }] });
    const project = projectFile({ base: draft.version }, 'shell');
    const restored = await open(await importFiles([new File([serializeAuthoringJson(project, 2)], 'flex.project.json')]));
    assert.equal(restored.base.revision, draft.version.revision);
    assert.equal((await open(structuredClone(project))).base.revision, draft.version.revision);

    // The multi-entity path serializes both complete documents in one authorEntity call.
    const { source: other } = await loadCatalog('inspector');
    const { files } = await run({
      op: 'scene',
      sources: { current: restored.base.source, other },
      cast: {
        id: 'hinge-duet',
        assets: {
          model: { directory: 'current', rep: 'shell', revision: draft.version.revision },
          robot: { directory: 'other', rep: 'solid' },
        },
        actors: {
          left: { asset: 'model', position: [-40, 0, 0], action: 'turn' },
          right: { asset: 'robot', position: [40, 0, 0] },
        },
      },
      inspection: { times_ms: [150, 900] },
    });
    const { stage } = JSON.parse(new TextDecoder().decode(files.get('cast.json')));
    assert.equal(stage.sources.model.revision, draft.version.revision);
    assert.equal(stage.sources.robot.entity_id, other.entity_id);
    assert.ok(files.get('scene.vxc')?.byteLength);
  });
});
