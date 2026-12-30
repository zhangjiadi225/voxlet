import type { VoxletCamera } from '@voxlet/web';
import type { SceneSettings } from '../../playback/scene.ts';
import { lakeBase, lakeSampling } from './lake.ts';
import { spirits } from './bestiary.ts';
import { qingqiuCamera } from './qingqiu.ts';

export const visitorCamera: VoxletCamera = {
  target: [0, -97, 213], yaw_rad: 0, pitch_rad: .055, ortho_height_voxels: 526,
};

const full = lakeSampling;

export interface FeaturedPresentation {
  /** Paint only behind the editor's canvas. Never part of the saved scene. */
  background: string;
  stars?: boolean;
  lake?: boolean;
  raw: boolean;
  sampling?: typeof full;
  night?: number;
  /** Omit to keep the opening shot authored in the bundle. */
  camera?: VoxletCamera;
}

const qingqiu = {
  background: 'radial-gradient(ellipse 73% 61% at 50% 57%, #042a39, #011b2c 52%, #001323 80%, #010e1d)',
  raw: true, sampling: full, camera: qingqiuCamera,
};
const presentations = new Map<string, FeaturedPresentation>([
  ['featured-qingqiu', qingqiu],
  ['featured-qingqiu-lake', qingqiu],
  ['featured-regalia', { ...qingqiu, camera: undefined }],
  ['featured-isometric', {
    background: 'radial-gradient(ellipse 59% 64% at 50% 47%, #123356, #071325 74%, #050b17)',
    raw: true, sampling: full, night: .72,
  }],
  ['featured-anime', {
    background: 'radial-gradient(ellipse 65% 32% at 50% 62%, #543965, transparent), ' +
      'radial-gradient(ellipse 68% 69% at 50% 48%, #273e74, #10152e 56%, #060a18)',
    raw: true, stars: true, camera: visitorCamera,
  }],
  ['featured-particle', {
    background: 'radial-gradient(ellipse at 50% 42%, #0d1323 0%, #040913 46%, #010308 77%, #010104)',
    raw: false, stars: true,
  }],
  ['featured-hibit-3d', {
    background: 'radial-gradient(ellipse 69% 68% at 50% 42%, #17243f 0%, #080e1e 62%, #050916 100%)',
    raw: false,
  }],
]);
// Render the native lake scene behind editable sprites on a GPU backdrop.
// Keep only the solid base colour in CSS; the editable sprites keep their
// own camera, pixel scale, lighting and transparent exports.
const cub = { background: lakeBase, raw: false, lake: true };
for (const spirit of spirits) {
  presentations.set('shanhai-' + spirit.id, cub);
  if (spirit.id !== 'jiuwei') presentations.set('featured-qingqiu-' + spirit.id, qingqiu);
}

// Project copies get new library IDs. Only use unique, decoded bundle IDs as
// fallbacks: study-particle and study-hibit-3d are shared with older exercises.
const originals = new Map([
  ['wanling', 'featured-qingqiu-lake'],
  ['qingqiu', 'featured-qingqiu'],
  ['vertical-city', 'featured-isometric'],
  ['starbridge-stage', 'featured-anime'],
  ['regalia', 'featured-regalia'],
  ...spirits.map(({ id }) => ['shanhai_' + id + '-stage', 'shanhai-' + id] as const),
]);

export function featuredPresentation(id: string, bundleId?: string) {
  const original = bundleId && originals.get(bundleId);
  return presentations.get(id) ?? (original ? presentations.get(original) : undefined);
}

export function rawArtwork(id: string, bundleId?: string) {
  return featuredPresentation(id, bundleId)?.raw ?? false;
}

// Keep the canvas clear for the editor's backdrop without changing how a
// project is saved or whether its next PNG includes an alpha channel.
export function previewRenderStyle(style: SceneSettings['style'], presentation?: FeaturedPresentation) {
  return presentation && !style.transparent_bg ? { ...style, transparent_bg: true } : style;
}
