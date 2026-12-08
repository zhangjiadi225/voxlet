import type { LodTier } from './types.js';

export interface SpriteMetrics {
  size: number;
  bleed: number;
  canvasSize: number;
  scaleUnit: number;
  unit: number;
  baseCx: number;
  baseCy: number;
  midY: number;
  groundY: number;
  slicePitchBase: number;
  badgeRadius: number;
  badgeCenterX: number;
  badgeCenterY: number;
  lod: LodTier;
}

export function resolveLod(size: number): LodTier {
  if (size <= 22) return 'micro';
  if (size <= 44) return 'standard';
  return 'stage';
}

export function resolveSpriteMetrics(size: number): SpriteMetrics {
  const safeSize = Math.max(16, size);
  const bleed = Math.round(safeSize * 0.42);
  const canvasSize = safeSize + bleed * 2;
  const scaleUnit = safeSize / 24;
  const unit = (safeSize * 0.84) / 16;
  const badgeRadius = safeSize <= 32 ? Math.max(5.5, safeSize * 0.22) : Math.max(8, safeSize * 0.145);

  return {
    size: safeSize,
    bleed,
    canvasSize,
    scaleUnit,
    unit,
    baseCx: bleed + safeSize * 0.5,
    baseCy: bleed + safeSize * 0.62,
    midY: bleed + safeSize * 0.5,
    groundY: bleed + safeSize * 0.87,
    slicePitchBase: safeSize / 29,
    badgeRadius,
    badgeCenterX: bleed + safeSize * 0.9,
    badgeCenterY: bleed + safeSize * 0.1,
    lod: resolveLod(safeSize),
  };
}
