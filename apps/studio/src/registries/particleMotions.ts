import type { VoxletParticleMotion } from '@voxlet/web';

export const PARTICLE_MOTIONS = {
  eclipse:  { label: 'Eclipse',  labelZh: '日蚀',     ms: 9000 },
  transit:  { label: 'Transit',  labelZh: '流光迁移', ms: 8000 },
  ripple:   { label: 'Ripple',   labelZh: '涟漪',     ms: 1800 },
  wind:     { label: 'Wind',     labelZh: '风化',     ms: 3600 },
  sand:     { label: 'Sand',     labelZh: '流沙',     ms: 3400 },
  levitate: { label: 'Levitate', labelZh: '失重',     ms: 4200 },
  scan:     { label: 'Scan',     labelZh: '扫描重构', ms: 2600 },
  breathe:  { label: 'Breathe',  labelZh: '呼吸',     ms: 3000 },
} satisfies Record<VoxletParticleMotion, { label: string; labelZh: string; ms: number }>;

export const MOTION_IDS = Object.keys(PARTICLE_MOTIONS) as VoxletParticleMotion[];
