import type { StudioAssetCategory } from './assetRegistry';

/** Desktop preview heights in CSS pixels before applying the selected density. */
export const LAYER_PREVIEW_HEIGHTS = [96, 160, 240] as const;

export type InspectorTabId = 'motion' | 'create' | 'stage' | 'curves' | 'calibration';

export interface InspectorTabSpec {
  id: InspectorTabId;
  label: string;
  labelZh: string;
}

export const INSPECTOR_TABS: readonly InspectorTabSpec[] = [
  { id: 'motion', label: 'Motion', labelZh: '动作' },
  { id: 'create', label: 'Create', labelZh: '创作' },
  { id: 'stage', label: 'Scene', labelZh: '场景' },
  { id: 'curves', label: 'Curve', labelZh: '曲线' },
  { id: 'calibration', label: 'Calibrate', labelZh: '校准' },
] as const;

export function defaultInspectorTabForCategory(_category: StudioAssetCategory): InspectorTabId {
  return 'motion';
}
