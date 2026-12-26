import type React from 'react';
import type { VoxletAgentState } from '@voxlet/web';
import { IconBulb, IconHeart, IconMoon, IconSparkles, IconZap } from '../shared/Icons';
import type { StudioAssetCategory } from './assetRegistry';

export type InspectorTabId = 'motion' | 'stage' | 'curves' | 'authoring';

export interface InspectorTabSpec {
  id: InspectorTabId;
  label: string;
  labelZh: string;
}

export const INSPECTOR_TABS: readonly InspectorTabSpec[] = [
  { id: 'motion', label: 'Motion', labelZh: '动作' },
  { id: 'stage', label: 'Scene', labelZh: '场景' },
  { id: 'curves', label: 'Curve', labelZh: '曲线' },
  { id: 'authoring', label: 'Create', labelZh: '创作' },
] as const;

export function defaultInspectorTabForCategory(_category: StudioAssetCategory): InspectorTabId {
  return 'motion';
}

export const AGENT_STATE_OPTIONS: readonly { id: VoxletAgentState; label: string; labelZh: string }[] = [
  { id: 'idle', label: 'Idle', labelZh: '待机' },
  { id: 'thinking', label: 'Think', labelZh: '思考' },
  { id: 'coding', label: 'Code', labelZh: '编程' },
  { id: 'talking', label: 'Talk', labelZh: '说话' },
  { id: 'celebrate', label: 'Celebrate', labelZh: '庆祝' },
  { id: 'error', label: 'Error', labelZh: '异常' },
  { id: 'sleeping', label: 'Sleep', labelZh: '休眠' },
];

export const EMOTION_BURST_OPTIONS: readonly {
  id: string;
  label: string;
  labelZh: string;
  Icon: React.FC<{ size?: number; color?: string }>;
}[] = [
  { id: 'sparkle', label: 'Sparkle', labelZh: '闪耀', Icon: IconSparkles },
  { id: 'love', label: 'Love', labelZh: '爱心', Icon: IconHeart },
  { id: 'idea', label: 'Idea', labelZh: '灵感', Icon: IconBulb },
  { id: 'error', label: 'Alert', labelZh: '警报', Icon: IconZap },
  { id: 'sleepy', label: 'Sleepy', labelZh: '困倦', Icon: IconMoon },
];
