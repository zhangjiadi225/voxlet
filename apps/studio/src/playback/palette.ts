import type { VoxletActorPalette, VoxletInspectionMeta as Meta, VoxletStageHandle } from '@voxlet/web';
import { sameTarget } from './equipment.ts';
import { ProjectProblem } from '../shared/problem.ts';

export type Palette = VoxletActorPalette['overrides'];

export function samePalette(a: Palette, b: Palette) {
  return a.length === b.length && a.every(([from, to]) => b.some(pair => pair[0] === from && pair[1] === to));
}

export function checkPalette(slots: VoxletActorPalette['slots'], pairs: Palette) {
  if (pairs.length > 4 || new Set(pairs.map(([id]) => id)).size !== pairs.length)
    throw new ProjectProblem('Choose up to four different source materials.', '最多替换四种不同的原材质。');
  for (const [from, to] of pairs) {
    if (!slots.some(s => s.index === from && s.used) || !slots.some(s => s.index === to))
      throw new ProjectProblem(`Unavailable material · ${from} → ${to}`, `材质不可用 · ${from} → ${to}`);
  }
}

// The packet replaces the whole list. Preserve untouched authored mappings and
// omit an override once the appearance matches the authored list again.
export function changePair(palette: VoxletActorPalette, from: number, to: number): Palette {
  const { overrides, defaults } = palette;
  const current = overrides.length ? overrides : defaults;
  const next = current.filter(([id]) => id !== from);
  if (from !== to || defaults.some(([id]) => id === from)) next.push([from, to]);
  return samePalette(next, defaults) ? [] : next;
}

export function replacePalette(
  stage: Pick<VoxletStageHandle, 'getInspectionMeta' | 'sendPacket'>, target: Meta, pairs: Palette,
) {
  const before = stage.getInspectionMeta();
  if (!before?.materialPalette || !sameTarget(before, target)) throw Error('Actor or scene changed');
  checkPalette(before.materialPalette.slots, pairs);
  stage.sendPacket({ cmd: 'setActorPalette', actor_id: before.actorId, remap: pairs });
  const after = stage.getInspectionMeta();
  if (!after?.materialPalette || !sameTarget(after, before)) throw Error('Actor or scene changed');
  if (!samePalette(after.materialPalette.overrides, pairs))
    throw new ProjectProblem('Materials were not applied.', '未能应用材质。');
  return before.materialPalette.overrides;
}
