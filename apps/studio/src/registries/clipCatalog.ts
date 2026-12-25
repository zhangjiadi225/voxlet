export interface StudioCameraPreset {
  id: string;
  label: string;
}

export const CLIP_FRIENDLY_LABELS: Record<string, string> = {
  idle: '待机呼吸',
  thinking: '推演思考',
  working: '敲键盘干活',
  talking: '灵动说话',
  celebrate: '大吉欢呼',
  error: '故障受惊',
  sleep: '蜷尾打盹',
  idle_turntable: '360° 切片旋转',
  coding: '敲代码',
  eat_rice: '炫白米饭',
  pout: '傲娇转身',
  violin: '小提琴演奏',
  hero_idle: '悬浮展示',
  turntable: '360° 展台旋转',
  inspect_tilt: '俯仰环绕检视',
};

export const SHOWROOM_3D_PRESETS: StudioCameraPreset[] = [
  { id: 'surface_overview', label: 'Hero 3/4' },
  { id: 'low_hero', label: '低机位' },
  { id: 'side_profile', label: '正侧视' },
  { id: 'top_down', label: '俯视蓝图' },
];

export function formatClipLabel(clipId: string): string {
  return CLIP_FRIENDLY_LABELS[clipId] ? `${clipId} · ${CLIP_FRIENDLY_LABELS[clipId]}` : clipId;
}
