import type { VoxletEntitySource } from '@voxlet/web';
import type { Project } from './project';
import type { CalibrationViewEntry } from './types';

type Driven = Extract<VoxletEntitySource, { schema_version: 4 }>;

function copyForEdit(project: Project, view: CalibrationViewEntry): Driven {
  if (!view.locked || view.role !== 'fit' || !view.fit || view.reference?.missing || !view.reference) {
    throw Error('Lock a calibrated view with its reference first');
  }
  if (project.source.schema_version !== 4 || project.clip !== 'turn_live') {
    throw Error('Use the live driver clip');
  }
  return structuredClone(project.source);
}

export function helperKey(source: Driven, driverId: string, yawDeg: number) {
  const driver = source.drivers?.[driverId];
  const sample = driver?.samples.find(s => s.input === yawDeg);
  if (driver?.target.kind !== 'bone_trs' || driver.scope !== 'view_relative' ||
      driver.input.kind !== 'view_azimuth_deg' || (driver.rep != null && driver.rep !== 'solid') ||
      sample?.value.kind !== 'trs' || source.parts[driver.target.part].locked?.includes('motion')) return;
  return sample.value;
}

type Rotation = [number, number, number, number];

// Apply the slider's local Z offset to the original key, never to the last slider event.
export function helperRotation([x, y, z, w]: Rotation, deg: number): Rotation {
  const half = deg * Math.PI / 360;
  const s = Math.sin(half), c = Math.cos(half);
  return [x*c + y*s, y*c - x*s, z*c + w*s, w*c - z*s];
}

export function helperCandidate(project: Project, view: CalibrationViewEntry, driverId: string, deg: number) {
  const source = copyForEdit(project, view);
  const key = helperKey(source, driverId, view.yawDeg);
  if (!key) throw Error('No editable helper at this angle');
  key.rotation_quat = helperRotation(key.rotation_quat, deg);
  return source;
}

export interface MorphSelection {
  name: string;
  part: string;
  patch: string;
  points: string[];
  delta: [number, number, number];
  parameter: string;
}

export function morphCandidate(project: Project, view: CalibrationViewEntry, edit: MorphSelection) {
  const source = copyForEdit(project, view);
  const surface = source.representations.solid;
  const { name, part, patch, points, delta, parameter } = edit;
  if (surface.kind !== 'surface' || source.parts[part]?.locked?.includes('shape')) {
    throw Error('Select an unlocked surface');
  }
  const geometry = surface.nodes[part]?.patches?.[patch]?.shape;
  if (geometry?.kind !== 'points' || !points.length ||
      points.some(id => !Object.hasOwn(geometry.points, id)) || new Set(points).size !== points.length) {
    throw Error('Select named source points');
  }
  surface.morph_targets ??= {};
  source.drivers ??= {};
  if (!/^[a-zA-Z0-9_.-]+$/.test(name) || name in surface.morph_targets || name in source.drivers ||
      !delta.every(Number.isFinite) || !delta.some(Boolean)) throw Error('Use a new name and a nonzero offset');
  surface.morph_targets[name] = {
    base_geometry_revision: project.revision,
    part,
    deltas: points.map(point_id => ({
      address: { kind: 'named', patch, point_id }, pos_delta: delta,
    })),
  };
  const target = { kind: 'morph_weight' as const, part, target: name };
  if (parameter) {
    const param = source.params?.[parameter];
    if (!param || param.max <= param.min) throw Error('No such continuous parameter');
    source.drivers[name] = {
      rep: 'solid', scope: 'actor_shared', input: { kind: 'param', param: parameter }, target,
      samples: [
        { input: param.min, value: { kind: 'scalar', value: 0 } },
        { input: param.max, value: { kind: 'scalar', value: 1 } },
      ],
    };
  } else {
    const driver = Object.values(source.drivers).find(d => d.scope === 'view_relative');
    if (driver?.input.kind !== 'view_azimuth_deg') throw Error('Missing view reference');
    source.drivers[name] = {
      rep: 'solid', scope: 'view_relative', input: driver.input, target,
      samples: project.views.filter(v => v.role === 'fit').map(v => ({
        input: v.yawDeg, value: { kind: 'scalar', value: v.viewId === view.viewId ? 1 : 0 },
      })),
    };
  }
  return source;
}
