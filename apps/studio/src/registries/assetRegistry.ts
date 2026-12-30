import { BESTIARY_FRAME_COUNT, bestiaryClips } from './bestiaryMotion';
import { assetUrl } from '../shared';
import type { Drawing } from '../shared/drawing';
import { SHOWROOM_3D_PRESETS, type StudioCameraPreset } from './clipCatalog';
import { STYLE_ASSETS, type StyleStudy } from './styleStudies';

export type StudioAssetCategory = '2d-sprite' | '3d-voxel' | 'video-particle';

export interface StudioVideoCompareConfig {
  /** Direct MP4/WebM URL for synced local original video comparison */
  sourceUrl?: string;
  /** External embeddable player link (YouTube, Bilibili, Vimeo, or iframe URL) */
  embedSourceUrl?: string;
  /** Optional start offset in seconds for embedded players */
  sourceStartSec?: number;
  /** Voxlet native-resolution linear layered reconstruction video URL */
  reconstructedUrl?: string;
  /** Voxlet GPU Gaussian particle field output video URL */
  particleUrl?: string;
  fps?: number;
  resolution?: string;
  psnrDb?: number;
  ssim?: number;
  particlesPerFrame?: number;
  renderTimingSummary?: string;
  preferEmbedPlayer?: boolean;
}

export interface StudioClip {
  id: string;
  label: string;
  frames?: number;
  previewGif: string;
}

export interface StudioAsset {
  id: string;
  label: string;
  labelZh?: string;
  group?: 'scenes' | 'studies';
  /** Reloadable study. Scene and timeline edits live separately from its compiled bytes. */
  study?: StyleStudy;
  /** Fit the stage to the authored composition without changing render resolution. */
  frame?: [number, number];
  startClip?: string;
  /** Opening a copy uses the work title in the library, retaining the source name in the archive. */
  sourceLabel?: string;
  category: StudioAssetCategory;
  /** Enable parallax framing for this sprite. The scene owns the current strength. */
  hasParallax?: boolean;
  specBadge: string;
  bundleUrl?: string;
  bundleBytes?: Uint8Array;
  /** Present only for a scene compiled from the supplied editable sources. */
  drawing?: Drawing;
  /** The registered source is an independent work, never inferred from a filename. */
  shanhaiDrawing?: string;
  /** Session-only link to the untouched work before a recolor. */
  previousColorId?: string;
  /** Showcase content can be reopened locally but must not be bundled for sharing. */
  localOnly?: boolean;
  /** Preserve continuous edges in the captured library thumbnail. */
  hasLiveLayers?: boolean;
  upscale: number;
  actorId: string;
  dayImage: string;
  /** Show just the centered frame of a square atlas in the material library. */
  coverScale?: number;
  nightImage: string;
  clips: StudioClip[];
  notice: string;
  voxels?: number;
  occupancyPct?: number;
  resolution?: string;
  vxcKb?: number;
  defaultPreset?: string;
  defaultDragMode?: 'pan' | 'orbit';
  cameraPresets?: StudioCameraPreset[];
  isMacroScene?: boolean;
  videoCompare?: StudioVideoCompareConfig;
}

export const VIDEO_PARTICLE_PLACEHOLDER = assetUrl('media/placeholder-video-particle.png');
export const VOXEL_3D_PLACEHOLDER = assetUrl('media/placeholder-voxel-3d.png');
export const VXC_BUNDLE_PLACEHOLDER = assetUrl('media/placeholder-vxc-bundle.png');

interface ShanhaiSpec {
  dexNo: string;
  id: string;
  enName: string;
  element: string;
  source: string;
}

const SHANHAI_DEX_SPECS: ShanhaiSpec[] = [
  { dexNo: '#01', id: 'jiuwei', enName: 'Jiuwei Spirit Fox', element: 'Flame', source: 'Classic of Mountains & Seas · Qingqiu' },
  { dexNo: '#02', id: 'bifang', enName: 'Bifang Flame Crane', element: 'Flame', source: 'Classic of Mountains & Seas · Zhang-e' },
  { dexNo: '#03', id: 'danfeng', enName: 'Danfeng Phoenix', element: 'Flame', source: 'Classic of Mountains & Seas · Danxue' },
  { dexNo: '#04', id: 'feiyi', enName: 'Feiyi Twin Serpent', element: 'Flame', source: 'Classic of Mountains & Seas · Taihua' },
  { dexNo: '#05', id: 'huodou', enName: 'Huodou Ember Hound', element: 'Flame', source: 'Classic of Mountains & Seas · Yanhuo' },
  { dexNo: '#06', id: 'yinglong', enName: 'Yinglong Cloud Dragon', element: 'Storm', source: 'Classic of Mountains & Seas · Winged Dragon' },
  { dexNo: '#08', id: 'dijiang', enName: 'Dijiang Melody Puff', element: 'Storm', source: 'Classic of Mountains & Seas · Tianshan' },
  { dexNo: '#12', id: 'kun', enName: 'Beihai Spirit Kun', element: 'Aqua', source: 'Zhuangzi · Northern Ocean Spirit' },
  { dexNo: '#20', id: 'feifei', enName: 'Feifei Forest Cat', element: 'Flora', source: 'Classic of Mountains & Seas · Huoshan' },
  { dexNo: '#29', id: 'baize', enName: 'Baize Jade Beast', element: 'Gold', source: 'Mythic Sage Beast · Omniscient Guardian' },
];

function createShanhaiAsset(spec: ShanhaiSpec): StudioAsset {
  const dayImg = assetUrl(`playground/shanhai-${spec.id}.png`);
  const nightImg = assetUrl(`playground/shanhai-${spec.id}.night.png`);
  return {
    id: `shanhai-${spec.id}`, shanhaiDrawing: spec.id,
    label: `${spec.dexNo} ${spec.enName}`,
    category: '2d-sprite',
    hasParallax: true,
    specBadge: `${BESTIARY_FRAME_COUNT}f · ${spec.element} 2D`,
    bundleUrl: assetUrl(`shanhai-${spec.id}.vxc`),
    upscale: 1,
    actorId: 'hero_sprite',
    dayImage: dayImg,
    nightImage: nightImg,
    clips: bestiaryClips(dayImg, nightImg),
    notice: `MIT Official · ShanHai VoxDex ${spec.dexNo} · ${spec.source} · 2D Sprites`,
    defaultPreset: 'sprite_overview',
  };
}

export const BUILTIN_ASSETS: StudioAsset[] = [
  {
    id: 'deepseek-whale-stage',
    localOnly: true,
    label: 'DeepSeek Whale',
    category: '2d-sprite',
    specBadge: 'Animated sprite',
    bundleUrl: assetUrl('deepseek-whale-stage.vxc'),
    upscale: 2,
    actorId: 'hero_sprite',
    dayImage: assetUrl('playground/deepseek-whale.png'),
    nightImage: assetUrl('playground/deepseek-whale.night.png'),
    clips: [
      { id: 'idle', label: 'idle · Idle', previewGif: assetUrl('media/deepseek-whale-idle.png') },
      { id: 'coding', label: 'coding · Coding', previewGif: assetUrl('media/deepseek-whale-coding.png') },
      { id: 'eat_rice', label: 'eat_rice · Eating', previewGif: assetUrl('media/deepseek-whale-eat-rice.png') },
      { id: 'pout', label: 'pout · Pout', previewGif: assetUrl('media/deepseek-whale-pout.png') },
    ],
    notice: 'CC BY-NC-SA 4.0 · DeepSeek Whale (Non-Commercial)',
    defaultPreset: 'sprite_overview',
  },
  ...STYLE_ASSETS,
  ...SHANHAI_DEX_SPECS.map(createShanhaiAsset),
];

interface FactoryReportJob {
  id: string;
  kind: string;
  label?: string;
  license?: string;
  check_ok?: boolean;
  vxc_bytes?: number;
  frames?: number;
  active_voxels?: number;
  surfel_count?: number;
  surfel_vram_bytes?: number;
  clip_count?: number;
  representation?: string;
  occupancy_pct?: number;
  resolution?: string;
}

export async function loadFactoryAssets(): Promise<StudioAsset[]> {
  try {
    const resp = await fetch(assetUrl('factory/factory-report.json'));
    if (!resp.ok || (resp.headers.get('content-type') ?? '').includes('text/html')) {
      return [];
    }
    const report = (await resp.json()) as { jobs?: FactoryReportJob[] };
    if (!Array.isArray(report.jobs)) return [];
    const excludedFactoryIds = new Set([
      'deepseek_whale',
      'deepseek_whale_3d',
      'deepseek_chibi_3d',
      'fox_3d',
      'robot_expressive_3d',
      'nailong_3d',
      'car_concept_3d',
    ]);
    return report.jobs
      .filter((j) => j.check_ok && !excludedFactoryIds.has(j.id))
      .map((j) => {
        const isMesh = j.kind === 'mesh';
        const isSurfel = (j.surfel_count ?? 0) > 0 || j.representation === 'surfel';
        const vxcKb = j.vxc_bytes == null ? undefined : j.vxc_bytes / 1024;
        const count = isSurfel ? j.surfel_count : j.active_voxels;
        const geometry = isSurfel ? 'surfels' : 'voxels';
        const res = j.resolution ?? '';
        const cleanLabel = j.label
          ? j.label.replace(/\s*\((320³|256³|224³|128f|480f)\)/g, '').trim()
          : j.id;
        const clipTag = j.clip_count && j.clip_count > 2 ? ` · ${j.clip_count} clips` : '';
        return {
          id: `factory-${j.id}`,
          localOnly: true,
          label: cleanLabel,
          category: isMesh ? '3d-voxel' : '2d-sprite',
          specBadge: isMesh
            ? [count == null ? geometry : `${count.toLocaleString()} ${geometry}`, !isSurfel && res]
                .filter(Boolean).join(' · ') + clipTag
            : j.frames ? `${j.frames}f` : 'Sprite',
          bundleUrl: assetUrl(`factory/bundles/${j.id}.vxc`),
          upscale: isMesh ? 1 : 2,
          actorId: isMesh ? 'baked_mesh' : 'hero_sprite',
          defaultPreset: isMesh ? 'surface_overview' : 'sprite_overview',
          defaultDragMode: isMesh ? 'orbit' : 'pan',
          dayImage: assetUrl(`factory/qa/${j.id}.png`),
          nightImage: assetUrl(`factory/qa/${j.id}.png`),
          clips: [],
          notice: [j.license ?? 'Non-Commercial', j.label ?? j.id, vxcKb != null && `${vxcKb.toFixed(1)} KiB .vxc`]
            .filter(Boolean).join(' · '),
          voxels: count,
          occupancyPct: j.occupancy_pct,
          resolution: res,
          vxcKb,
          cameraPresets: isMesh ? SHOWROOM_3D_PRESETS : undefined,
        };
      });
  } catch {
    return [];
  }
}

export function createImportedVxcAsset(
  fileName: string,
  bytes: Uint8Array,
  _fallbackAsset?: StudioAsset
): StudioAsset {
  return {
    id: `import-${Date.now()}`,
    label: fileName.replace(/\.vxc$/i, ''),
    category: '2d-sprite',
    specBadge: `${(bytes.byteLength / 1024).toFixed(0)} KB · .vxc`,
    bundleBytes: bytes,
    upscale: 1,
    actorId: '*',
    dayImage: VXC_BUNDLE_PLACEHOLDER,
    nightImage: VXC_BUNDLE_PLACEHOLDER,
    clips: [],
    notice: `Imported local bundle: ${fileName}`,
  };
}

export function createConvertedAsset(opts: {
  label: string;
  category: StudioAssetCategory;
  specBadge: string;
  bundleBytes?: Uint8Array;
  previewUrl?: string;
  notice: string;
  upscale?: number;
  resolution?: string;
}): StudioAsset {
  const isMesh = opts.category === '3d-voxel';
  const thumb = opts.previewUrl || (isMesh ? VOXEL_3D_PLACEHOLDER : VXC_BUNDLE_PLACEHOLDER);
  return {
    id: `converted-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
    label: opts.label,
    category: opts.category,
    specBadge: opts.specBadge,
    bundleBytes: opts.bundleBytes,
    upscale: opts.upscale ?? (isMesh ? 1 : 2),
    actorId: isMesh ? 'baked_mesh' : 'hero_sprite',
    dayImage: thumb,
    nightImage: thumb,
    clips: [],
    notice: opts.notice,
    resolution: opts.resolution,
    vxcKb: opts.bundleBytes ? opts.bundleBytes.byteLength / 1024 : undefined,
    defaultPreset: isMesh ? 'surface_overview' : 'sprite_overview',
    cameraPresets: isMesh ? SHOWROOM_3D_PRESETS : undefined,
  };
}

interface VideoShowcaseEntry {
  id: string;
  label: string;
  specBadge?: string;
  thumbnail?: string;
  notice?: string;
  sourceUrl?: string;
  embedSourceUrl?: string;
  sourceStartSec?: number;
  reconstructedUrl?: string;
  particleUrl?: string;
  fps?: number;
  resolution?: string;
  psnrDb?: number;
  ssim?: number;
  particlesPerFrame?: number;
  renderTimingSummary?: string;
  preferEmbedPlayer?: boolean;
}

function resolveShowcasePath(relOrUrl: string | undefined): string | undefined {
  if (!relOrUrl) return undefined;
  if (/^(https?:|blob:|data:|\/)/i.test(relOrUrl)) return relOrUrl;
  return assetUrl(`video-showcase/${relOrUrl}`);
}

export async function loadVideoShowcaseAssets(): Promise<StudioAsset[]> {
  try {
    const resp = await fetch(assetUrl('video-showcase/manifest.json'));
    if (!resp.ok || (resp.headers.get('content-type') ?? '').includes('text/html')) {
      return [];
    }
    const data = (await resp.json()) as { items?: VideoShowcaseEntry[] };
    if (!Array.isArray(data.items)) return [];
    return data.items.filter(item => (item.sourceUrl || item.embedSourceUrl) &&
      (item.reconstructedUrl || item.particleUrl)).map((item) => {
      const thumb = resolveShowcasePath(item.thumbnail) ?? VIDEO_PARTICLE_PLACEHOLDER;
      return {
        id: `video-showcase-${item.id}`,
        label: item.label,
        category: 'video-particle',
        specBadge: item.specBadge ?? 'Pre-rendered video',
        upscale: 1,
        actorId: 'video_stage',
        dayImage: thumb,
        nightImage: thumb,
        clips: [],
        notice: item.notice ?? 'Non-Commercial Local Preview',
        resolution: item.resolution,
        videoCompare: {
          sourceUrl: resolveShowcasePath(item.sourceUrl),
          embedSourceUrl: item.embedSourceUrl,
          sourceStartSec: item.sourceStartSec,
          reconstructedUrl: resolveShowcasePath(item.reconstructedUrl),
          particleUrl: resolveShowcasePath(item.particleUrl),
          fps: item.fps,
          resolution: item.resolution,
          psnrDb: item.psnrDb,
          ssim: item.ssim,
          particlesPerFrame: item.particlesPerFrame,
          renderTimingSummary: item.renderTimingSummary,
          preferEmbedPlayer: item.preferEmbedPlayer,
        },
      };
    });
  } catch {
    return [];
  }
}

export function compactAssetSpec(asset: StudioAsset): string {
  if (asset.category === '3d-voxel' && typeof asset.voxels === 'number' && asset.voxels > 0) {
    const unit = asset.specBadge.includes('surfel') ? 'pts' : 'vox';
    return `${Math.round(asset.voxels / 1000)}k ${unit}`;
  }
  return asset.specBadge.split('·')[0].trim();
}

export function categoryShort(cat: StudioAssetCategory): string {
  if (cat === 'video-particle') return 'Video';
  return cat === '3d-voxel' ? '3D' : '2D';
}
