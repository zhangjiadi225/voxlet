import { useState, type RefObject } from 'react';
import type { VoxletInspectionMeta, VoxletStageHandle } from '@voxlet/web';
import { COSTUME_LOOKS } from '../../registries';
import { readEquipment, replaceEquipment, sameEquipment, sameTarget, type Equipment } from '../../playback';

export function useWardrobe(
  stage: RefObject<VoxletStageHandle | null>,
  meta: VoxletInspectionMeta | null,
  refresh: () => unknown,
  onError: (message: string) => void,
) {
  const [undo, setUndo] = useState<{ target: VoxletInspectionMeta; before: Equipment; after: Equipment }>();
  const choices = meta && readEquipment(meta);
  const canUndo = !!(undo && choices && sameTarget(meta, undo.target) && sameEquipment(choices, undo.after));
  const looks = COSTUME_LOOKS.filter(look => Object.entries(look.equipment).every(([id, part]) =>
    meta?.sockets?.some(s => s.id === id && (part === null || s.options.some(o => o.id === part)))
  ));

  const equip = (patch: Equipment, mode: 'edit' | 'reset' | 'undo' = 'edit') => {
    if (!meta || !stage.current) return;
    try {
      const current = stage.current.getInspectionMeta();
      if (!current || !sameTarget(current, meta)) throw Error('Actor or scene changed');
      const before = readEquipment(current);
      if (mode === 'undo' && (!canUndo || !undo || !sameEquipment(before, undo.after))) return;
      const next = mode === 'edit' ? { ...before, ...patch } : patch;
      if (sameEquipment(before, next)) return;
      const updated = replaceEquipment(stage.current, meta, next);
      setUndo(mode === 'undo' ? undefined : { target: updated, before, after: next });
      stage.current.stepDeterministic(0);
      refresh();
    } catch (error) {
      refresh();
      onError(String(error));
    }
  };
  return {
    looks, equip, canUndo, canReset: !!choices && Object.keys(choices).length > 0,
    undo: () => { if (undo) equip(undo.before, 'undo'); },
    reset: () => equip({}, 'reset'),
  };
}
