import type { VoxletColorGrade } from '@voxlet/web';

// Values are expressed in the source image, before the stage is fitted to UI.
export function exhibitionGrade(id: string, options: {
  effect?: string; daylight?: number; pixelRatio?: number; close?: boolean; showing?: boolean;
} = {}): VoxletColorGrade | null {
  const { effect, daylight = 0, close, showing, pixelRatio: p = 1 } = options;
  const grade: VoxletColorGrade = {};
  if (id === 'isometric') {
    grade.contrast = 1.04;
    grade.saturation = 1.08;
    grade.brightness = 1.01 + daylight * .14;
    grade.sepia = daylight * .26;
    if (!showing) grade.frameFeather = [.04,.05,.04,.05];
  } else if (id === 'qingqiu') {
    grade.frameFeather = close ? [.10,.04,.10,.09] : [.03,.04,.03,.08];
  }
  if (effect === 'wind' || effect === 'scan' || effect === 'sand') {
    grade.brightness = 1.2;
    grade.shadows = [[3*p, 0xb8d6ff, .4]];
  }
  if (effect === 'eclipse' || effect === 'transit') grade.feather = [.07,.06,.07,.06];
  if (id === 'particle' && effect !== 'eclipse' && !showing) {
    grade.shadows = [...(grade.shadows ?? []), [8*p, 0x79beec, 80/255], [44*p, 0x516dca, 61/255]];
  }
  return Object.keys(grade).length ? grade : null;
}
