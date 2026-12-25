import type { StudioAssetCategory } from './assetRegistry';

export type InspectorTabId = 'scene' | 'motion' | 'curve';

export interface InspectorTabSpec {
  id: InspectorTabId;
  label: string;
}

export const INSPECTOR_TABS: readonly InspectorTabSpec[] = [
  { id: 'scene', label: 'Scene · 场景' },
  { id: 'motion', label: 'Motion · 动效' },
  { id: 'curve', label: 'Curve · 曲线' },
] as const;

export function defaultInspectorTabForCategory(category: StudioAssetCategory): InspectorTabId {
  return category === '3d-voxel' ? 'scene' : 'motion';
}
