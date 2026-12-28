import type { VoxletInspectionMeta, WasmVoxletModule } from '@voxlet/web';
import { BOT_FINISHES, BOT_LOOKS, EFFECTS, type StudioExample } from '../../registries/showcaseRegistry.ts';
import { inspectSource, validateProject } from './performance.ts';
import type { Source, StudioProject } from './sources.ts';
import { EMPTY_STORYBOARD, type SceneState } from '../../playback/index.ts';
import { makeEffect } from './templates.ts';
import { hasPixelLayers, type Drawing } from '../../shared/drawing.ts';

/** The gallery builds an independent, editable work from its official sources.
 * Camera, actors, clips and bindings are read from the same bytes used to play it.
 */
export function exampleProject(
  mod: WasmVoxletModule, spec: StudioExample, title: string, primary: Source, target?: Source,
): StudioProject {
  if (primary.id !== spec.subject || target?.id !== spec.target || primary.localOnly || target?.localOnly)
    throw Error('Unexpected example source');
  const meta = inspectSource(mod, primary.bytes);
  const scene = initialScene(primary, meta, spec.clip ?? 'idle');
  scene.equipment = { ...BOT_LOOKS.find(item => item.id === spec.look)?.equipment };
  scene.palette = BOT_FINISHES.find(item => item.id === spec.finish)?.remap;
  const { id, duration, color } = EFFECTS.find(item => item.id === spec.effect)!;
  const board = makeEffect({
    effect: id, duration, color: spec.tint ?? color, target: target?.id,
    destination: target && inspectSource(mod, target.bytes),
  }, meta, { ...EMPTY_STORYBOARD, fps: 20 });
  const project = { scene, board, title, primary, targets: target ? [target] : [] };
  validateProject(mod, project);
  return project;
}

function initialScene(primary: Source, meta: VoxletInspectionMeta, clip: string): SceneState {
  if (!meta.camera) throw Error('Camera unavailable');
  return {
    actor: meta.actorId, clip, time: 0, camera: meta.camera,
    equipment: {}, params: {}, layers: {},
    fitFrame: !!primary.hasParallax, night: 0, upscale: primary.upscale, secondary: false,
    transition: { p1x: 0.22, p1y: 1, p2x: 0.36, p2y: 1, duration_ms: 480, subframe_smooth: false,
      clip_morph: true, arc_strength: 0.42 },
    style: { transparent_bg: false, sprite_lighting: 0.5, dof_strength: 0, parallax_strength: primary.hasParallax ? 0.35 : 0 },
    surface: { outline: null, lod_bias: 1, use_compute_skin: false },
  };
}

export function drawingProject(
  mod: WasmVoxletModule, drawing: Drawing, bytes: Uint8Array, title: string,
): StudioProject {
  const notices = [...new Set(Object.values(drawing.documents).map(d => d.source.license || 'NOASSERTION'))];
  const primary: Source = {
    id: drawing.cast.id, label: title, category: '2d-sprite', notice: notices.join(' · '), upscale: 1,
    drawing, bytes,
  };
  return sourceProject(mod, drawing.cast, primary);
}

export function studyProject(
  mod: WasmVoxletModule, cast: Drawing['cast'], title: string, license: string | undefined,
  { bytes, drawing }: Pick<Source, 'bytes' | 'drawing'>,
): StudioProject {
  return sourceProject(mod, cast, {
    id: cast.id, label: title, category: hasPixelLayers(drawing) ? '2d-sprite' : '3d-voxel',
    notice: license ?? 'NOASSERTION', upscale: 1, bytes, drawing,
  }, 'landscape16x9');
}

function sourceProject(
  mod: WasmVoxletModule, cast: Drawing['cast'], primary: Source, aspect?: StudioProject['board']['aspect'],
): StudioProject {
  const meta = inspectSource(mod, primary.bytes);
  const action = cast.actors[meta.actorId].action ?? '__rest';
  const scene = initialScene(primary, meta, action);
  if (cast.actors[meta.actorId].sync_group) scene.time = cast.actors[meta.actorId].phase_ms ?? 0;
  scene.style.sprite_lighting = 0;
  scene.style.transparent_bg = true;
  scene.fitFrame = aspect === undefined;
  const duration = meta.clips.find(c => c.id === action)?.durationMs ?? 2400;
  const board = {
    ...EMPTY_STORYBOARD, fps: 20, duration_ms: Math.min(duration, 60000), transparent_bg: true,
    aspect: aspect ?? EMPTY_STORYBOARD.aspect,
  };
  const project = { scene, board, title: primary.label, primary, targets: [] };
  validateProject(mod, project);
  return project;
}
