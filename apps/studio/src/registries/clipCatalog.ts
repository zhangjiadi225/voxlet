import type { VoxletInspectionMeta } from '@voxlet/web';
import type { StudioAsset } from './assetRegistry';

export interface StudioCameraPreset {
  id: string;
  label: string;
}

export const CLIP_FRIENDLY_LABELS: Record<string, string> = {
  idle: 'Idle',
  coding: 'Coding',
  eat_rice: 'Eating',
  pout: 'Pout',
  violin: 'Violin',
  sambadance: 'Samba Dance',
  walk: 'Walk',
  wave: 'Wave',
  jump: 'Jump',
  dance: 'Dance',
  survey: 'Survey',
  run: 'Run',
  turntable: 'Turntable',
  stand: 'Static Pose',
  thinking: 'Thinking',
  working: 'Working',
  talking: 'Talking',
  celebrate: 'Celebrate',
  error: 'Alert',
  sleep: 'Sleep',
  hero_idle: 'Hero Idle',
  inspect_tilt: 'Inspect Tilt',
};

export const SHOWROOM_3D_PRESETS: StudioCameraPreset[] = [
  { id: 'surface_overview', label: '3/4 Hero' },
  { id: 'low_hero', label: 'Low Hero' },
  { id: 'side_profile', label: 'Side' },
  { id: 'top_down', label: 'Top Down' },
];

export function resolveCameraPresets(
  asset: StudioAsset,
  meta?: VoxletInspectionMeta | null
): StudioCameraPreset[] {
  // An inspected scene can explicitly have no presets. Only fall back before inspection
  // or when using an older runtime that doesn't expose the list.
  if (meta?.cameraPresets) return meta.cameraPresets;
  if (asset.cameraPresets?.length) return asset.cameraPresets;
  return asset.defaultPreset ? [{ id: asset.defaultPreset, label: asset.defaultPreset }] : [];
}

export function hasMorphBundle(asset: StudioAsset): boolean {
  return Boolean(asset.bundleBytes?.byteLength || asset.bundleUrl);
}

export function formatClipLabel(clipId: string): string {
  return CLIP_FRIENDLY_LABELS[clipId] ? `${clipId} · ${CLIP_FRIENDLY_LABELS[clipId]}` : clipId;
}
