import type { StudioAssetCategory } from './assetRegistry';

export type InspectorTabId = 'motion' | 'stage' | 'curves';

export interface InspectorTabSpec {
  id: InspectorTabId;
  label: string;
  labelZh: string;
}

export const INSPECTOR_TABS: readonly InspectorTabSpec[] = [
  { id: 'motion', label: 'Motion', labelZh: '动作' },
  { id: 'stage', label: 'Scene', labelZh: '场景' },
  { id: 'curves', label: 'Curve', labelZh: '曲线' },
] as const;

export function defaultInspectorTabForCategory(_category: StudioAssetCategory): InspectorTabId {
  return 'motion';
}
