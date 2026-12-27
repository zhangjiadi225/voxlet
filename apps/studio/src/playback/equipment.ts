import type { VoxletHostPacket, VoxletInspectionMeta, VoxletStageHandle } from '@voxlet/web';
import { ProjectProblem } from '../shared/problem.ts';

// A key deliberately set to null is distinct from an omitted (inherited) slot.
export type Equipment = Record<string, string | null>;
type Stage = Pick<VoxletStageHandle, 'getInspectionMeta' | 'sendPackets'>;

export function readEquipment(meta: VoxletInspectionMeta): Equipment {
  return Object.fromEntries((meta.sockets ?? []).filter(s => s.explicit === true)
    .map(s => [s.id, s.activePartId]));
}

export function readOverrides(meta: VoxletInspectionMeta): Record<string, number> {
  return Object.fromEntries((meta.resolvedParams ?? []).filter(p => p.source === 'host_override')
    .map(p => [p.id, p.value]));
}

export function sameTarget(actual: VoxletInspectionMeta | null, expected: VoxletInspectionMeta) {
  return !!actual && actual.actorId === expected.actorId && actual.bundleId === expected.bundleId &&
    actual.loadGeneration === expected.loadGeneration;
}

export function sameEquipment(a: Equipment, b: Equipment) {
  return Object.keys(a).length === Object.keys(b).length &&
    Object.keys(a).every(key => Object.hasOwn(b, key) && a[key] === b[key]);
}

export function equipmentPackets(meta: VoxletInspectionMeta, desired: Equipment): VoxletHostPacket[] {
  const actor_id = meta.actorId;
  if (!actor_id || actor_id === '*') throw Error('Select one actor');
  const slots = meta.sockets ?? [];
  for (const [id, part] of Object.entries(desired)) {
    const socket = slots.find(s => s.id === id);
    if (!socket) throw new ProjectProblem(
      `${actor_id} has no socket “${id}”. Choose a compatible character.`,
      `角色 ${actor_id} 没有挂点「${id}」，请选择支持此挂点的角色。`);
    if (part !== null && !socket.options.some(o => o.id === part)) throw new ProjectProblem(
      `Socket “${id}” does not support “${part}”.`, `挂点「${id}」无法装配「${part}」。`);
  }
  if (slots.some(s => typeof s.explicit !== 'boolean')) throw new ProjectProblem(
    'Update the Studio runtime to confirm equipment choices.', '当前运行时无法区分卸下和默认配件，请更新工作台。');
  const changes: VoxletHostPacket[] = [];
  for (const slot of slots) {
    const socket_id = slot.id;
    if (!Object.hasOwn(desired, socket_id)) {
      if (slot.explicit === true) changes.push({ cmd: 'clearSocketPart', actor_id, socket_id });
    } else if (slot.explicit === false || desired[socket_id] !== slot.activePartId) {
      changes.push({ cmd: 'setSocketPart', actor_id, socket_id, part_id: desired[socket_id] });
    }
  }
  return changes;
}

export function replaceEquipment(stage: Stage, target: VoxletInspectionMeta, desired: Equipment) {
  const before = stage.getInspectionMeta();
  if (!before || !sameTarget(before, target)) throw Error('Actor or scene changed');
  const packets = equipmentPackets(before, desired);
  if (!packets.length) return before;
  stage.sendPackets(packets);
  const after = stage.getInspectionMeta();
  if (!after || !sameTarget(after, before)) throw Error('Actor or scene changed');
  if (!sameEquipment(readEquipment(after), desired)) {
    stage.sendPackets(equipmentPackets(after, readEquipment(before)));
    throw Error('Equipment was not applied');
  }
  return after;
}
