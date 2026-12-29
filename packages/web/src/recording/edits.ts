import type {
  VoxletActionCheck, VoxletSessionEdit, VoxletSessionEditResult, WasmVoxletEngineInstance,
} from '@voxlet/protocol';

import { concreteId, onlyFields, point, scalar, uint } from './inputs.js';

// Restrict both the request and the persisted confirmation. Binding to the
// actor's actual rig, keyed subtrees and available drawings belongs to Rust.
export function validEdit(edit: VoxletSessionEdit, resolved = false): boolean {
  const start = (ms?: number) => ms === undefined ? !resolved : uint(ms);
  switch (edit?.cmd) {
    case 'setLayerFrame':
      return onlyFields(edit, 'cmd', 'part', 'frame') && concreteId(edit.part) &&
        (edit.frame === null || uint(edit.frame, 65535));
    case 'setActorPoseLayers':
      return onlyFields(edit, 'cmd', 'layers') && Array.isArray(edit.layers) &&
        edit.layers.every(layer => onlyFields(layer, 'root_bone_id', 'clip_id', 'weight', 'start_ms') &&
          concreteId(layer.root_bone_id) && concreteId(layer.clip_id) &&
          scalar(layer.weight) && layer.weight >= 0 && layer.weight <= 1 && start(layer.start_ms)) &&
        new Set(edit.layers.map(layer => layer.root_bone_id)).size === edit.layers.length;
    case 'setActorJointSprings':
      return onlyFields(edit, 'cmd', 'joints') && Array.isArray(edit.joints) &&
        edit.joints.every(j => onlyFields(j, 'bone_id', 'axis', 'rest_deg', 'initial_deg', 'max_deg',
          'frequency_hz', 'damping_ratio', 'velocity_deg_s', 'start_ms') &&
          concreteId(j.bone_id) && point(j.axis) && j.axis.some(v => Math.fround(v) !== 0) &&
          [j.rest_deg, j.initial_deg, j.max_deg, j.frequency_hz, j.damping_ratio].every(scalar) &&
          Math.abs(j.rest_deg) <= 180 && j.max_deg > 0 && j.max_deg <= 180 &&
          Math.abs(Math.fround(Math.fround(j.initial_deg) - Math.fround(j.rest_deg))) <= Math.fround(j.max_deg) &&
          j.frequency_hz > 0 && j.frequency_hz < 100 && j.damping_ratio > 0 &&
          (j.velocity_deg_s === undefined ? !resolved : scalar(j.velocity_deg_s)) && start(j.start_ms)) &&
        new Set(edit.joints.map(j => j.bone_id)).size === edit.joints.length;
    default:
      return false;
  }
}

// The engine orders disjoint roots by name, resolves omitted origins and
// decodes floats as f32. All other values must describe exactly our request.
export function confirmsEdit(request: VoxletSessionEdit, applied: VoxletSessionEdit, timeMs: number) {
  if (!uint(timeMs) || !validEdit(applied, true)) return false;
  const equal = (a: number, b: number) => Math.fround(a) === Math.fround(b);
  switch (request.cmd) {
    case 'setLayerFrame':
      return applied.cmd === request.cmd && request.part === applied.part && request.frame === applied.frame;
    case 'setActorPoseLayers': {
      if (applied.cmd !== request.cmd || request.layers.length !== applied.layers.length) return false;
      const layers = new Map(applied.layers.map(l => [l.root_bone_id, l]));
      return request.layers.every(layer => {
        const actual = layers.get(layer.root_bone_id);
        return actual && actual.clip_id === layer.clip_id && equal(actual.weight, layer.weight) &&
          (layer.start_ms === undefined || layer.start_ms === actual.start_ms);
      });
    }
    case 'setActorJointSprings': {
      if (applied.cmd !== request.cmd || request.joints.length !== applied.joints.length) return false;
      const joints = new Map(applied.joints.map(j => [j.bone_id, j]));
      return request.joints.every(joint => {
        const actual = joints.get(joint.bone_id);
        return actual && actual.start_ms === (joint.start_ms ?? timeMs) &&
          actual.axis.every((n, i) => equal(n, joint.axis[i])) &&
          equal(actual.velocity_deg_s ?? 0, joint.velocity_deg_s ?? 0) &&
          (['rest_deg', 'initial_deg', 'max_deg', 'frequency_hz', 'damping_ratio'] as const)
            .every(key => equal(actual[key], joint[key]));
      });
    }
  }
}

export function checkEdit(
  engine: WasmVoxletEngineInstance, cursor: string, actorId: string, edit: VoxletSessionEdit,
): VoxletActionCheck {
  if (!concreteId(actorId) || !validEdit(edit)) return { ok: false, reason: 'Invalid session edit' };
  if (!engine.inspectJson) return { ok: false, reason: 'unsupported' };
  try {
    const check = JSON.parse(engine.inspectJson(JSON.stringify({ op: 'checkSessionEdit', cursor, actorId, edit })));
    if (check?.ok === true && check.cursor === cursor) return { ok: true, cursor };
    if (check?.ok === false && typeof check.reason === 'string') return { ok: false, reason: check.reason };
  } catch {
    // This operation is read-only. A failed check leaves the recording open.
  }
  return { ok: false, reason: 'invalidResponse' };
}

export function applyEdit(
  engine: WasmVoxletEngineInstance, cursor: string, actorId: string, edit: VoxletSessionEdit,
): VoxletSessionEditResult {
  const invalid = { ok: false, reason: 'Unconfirmed session edit' } as const;
  if (!engine.inspectJson) return invalid;
  const json = engine.inspectJson(JSON.stringify({ op: 'applySessionEdit', cursor, actorId, edit }));
  const result = JSON.parse(json) as VoxletSessionEditResult;
  if (result?.ok === false && typeof result.reason === 'string') return result;
  if (result?.ok !== true || !result.cursor || typeof result.cursor !== 'string' || result.cursor === cursor ||
      result.actorId !== actorId || !confirmsEdit(edit, result.edit, result.timeMs)) return invalid;
  return result;
}
