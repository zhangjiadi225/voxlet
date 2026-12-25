import type { StudioAssetCategory } from './assetRegistry';

export type InspectorTabId = 'motion' | 'scene' | 'curve';

export interface InspectorTabSpec {
  id: InspectorTabId;
  label: string;
}

export const INSPECTOR_TABS: readonly InspectorTabSpec[] = [
  { id: 'motion', label: 'Motion · 动效' },
  { id: 'scene', label: 'Scene · 场景' },
  { id: 'curve', label: 'Curve · 曲线' },
] as const;

export function defaultInspectorTabForCategory(_category: StudioAssetCategory): InspectorTabId {
  return 'motion';
}
