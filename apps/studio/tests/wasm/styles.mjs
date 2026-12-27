import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import * as mod from '../../wasm/voxlet_ffi.js';
import { STYLE_STUDIES } from '../../src/registries/styleStudies.ts';
import { prepareStudy, checkDrawing } from '../../src/features/recolor/drawing.ts';
import { studyProject } from '../../src/features/projects/examples.ts';
import { packProject, unpackProject } from '../../src/features/projects/archive.ts';
import { validateProject } from '../../src/features/projects/performance.ts';

const read = path => readFileSync(new URL(path, import.meta.url));
mod.initSync({ module: read('../../wasm/voxlet_ffi_bg.wasm') });

for (const study of STYLE_STUDIES) {
  test(`style study ${study.id} keeps its camera, loop and artwork through a project round trip`, async () => {
    const folder = '../../../../examples/styles/' + study.id + '/';
    const source = JSON.parse(read(folder + 'entity.json'));
    const cast = JSON.parse(read(folder + 'cast.json'));
    const pixels = source.representations[cast.assets.base.rep].kind === 'pixels';
    const prepared = await prepareStudy(mod, source, cast);
    const project = studyProject(mod, cast, study.title[0], source.license, prepared);
    const copy = await unpackProject(await packProject(project, 'share'));
    validateProject(mod, copy);
    const action = source.actions[copy.scene.clip];
    assert.equal(action.looped, true);
    assert.equal(copy.board.duration_ms, action.beats_ms.at(-1));
    assert.equal(copy.board.aspect, 'landscape16x9');
    assert.equal(copy.scene.fitFrame, false);
    assert.ok(Math.abs(copy.scene.camera.ortho_height_voxels - cast.cameras[0].ortho_height_voxels) < 1e-4);
    assert.equal(copy.primary.notice, 'MIT');
    assert.equal(copy.primary.category, pixels ? '2d-sprite' : '3d-voxel');
    assert.equal(!!copy.primary.drawing, pixels);
    assert.deepEqual(copy.primary.bytes, prepared.bytes);
    if (pixels) {
      const saved = copy.primary.drawing;
      assert.deepEqual(saved.documents.base.source, source);
      await checkDrawing(mod, saved, prepared.bytes);
    }
  });
}
