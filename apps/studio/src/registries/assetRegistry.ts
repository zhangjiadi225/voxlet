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
  frames: number;
  previewGif: string;
}

export interface StudioAsset {
  id: string;
  label: string;
  labelZh?: string;
  group?: 'scenes' | 'studies';
  /** Load the original cast on first selection, then retain its editable scene on this card. */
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
  benchFps?: number;
  defaultPreset?: string;
  defaultDragMode?: 'pan' | 'orbit';
  cameraPresets?: StudioCameraPreset[];
  isMacroScene?: boolean;
  videoCompare?: StudioVideoCompareConfig;
}

export const VIDEO_PARTICLE_PLACEHOLDER_SVG =
  'data:image/svg+xml;utf8,' +
  encodeURIComponent(
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128">
      <defs>
        <linearGradient id="vbg" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0%" stop-color="#111528"/>
          <stop offset="50%" stop-color="#221336"/>
          <stop offset="100%" stop-color="#2c1020"/>
        </linearGradient>
      </defs>
      <rect width="128" height="128" rx="8" fill="url(#vbg)"/>
      <rect x="18" y="28" width="92" height="58" rx="7" fill="rgba(10,14,24,0.65)" stroke="#5ac8fa" stroke-width="2"/>
      <polygon points="56,46 78,57 56,68" fill="#5ac8fa"/>
      <circle cx="90" cy="40" r="3" fill="#ff6b9d"/>
      <circle cx="98" cy="48" r="2" fill="#7dd3fc"/>
      <circle cx="84" cy="49" r="1.8" fill="#c084fc"/>
      <text x="64" y="106" text-anchor="middle" fill="#7dd3fc" font-family="ui-monospace,Menlo,monospace" font-size="10.5" font-weight="700" letter-spacing="1.2">60FPS VIDEO</text>
    </svg>`
  );

export const VOXEL_3D_PLACEHOLDER_SVG =
  'data:image/svg+xml;utf8,' +
  encodeURIComponent(
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128">
      <defs>
        <linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0%" stop-color="#0c1729"/>
          <stop offset="100%" stop-color="#132540"/>
        </linearGradient>
      </defs>
      <rect width="128" height="128" rx="8" fill="url(#bg)"/>
      <g stroke="#38bdf8" stroke-width="2" stroke-linejoin="round">
        <polygon points="64,22 100,42 64,62 28,42" fill="#1d4d78"/>
        <polygon points="28,42 64,62 64,102 28,82" fill="#0f2c4a"/>
        <polygon points="100,42 64,62 64,102 100,82" fill="#153c63"/>
      </g>
      <text x="64" y="118" text-anchor="middle" fill="#7dd3fc" font-family="ui-monospace,Menlo,monospace" font-size="11" font-weight="700" letter-spacing="1.5">3D VOXEL</text>
    </svg>`
  );

export const VXC_BUNDLE_PLACEHOLDER_SVG =
  'data:image/svg+xml;utf8,' +
  encodeURIComponent(
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128">
      <rect width="128" height="128" rx="8" fill="#0d1624"/>
      <rect x="20" y="20" width="88" height="88" rx="6" fill="#132238" stroke="#38bdf8" stroke-width="2" stroke-dasharray="6 4"/>
      <text x="64" y="68" text-anchor="middle" fill="#7dd3fc" font-family="ui-monospace,Menlo,monospace" font-size="18" font-weight="700">.VXC</text>
      <text x="64" y="88" text-anchor="middle" fill="#94a3b8" font-family="ui-monospace,Menlo,monospace" font-size="10">BUNDLE</text>
    </svg>`
  );

interface ShanhaiSpec {
  dexNo: string;
  id: string;
  enName: string;
  element: string;
  source: string;
  vxcKb: number;
}

const SHANHAI_DEX_SPECS: ShanhaiSpec[] = [
  { dexNo: '#01', id: 'jiuwei', enName: 'Jiuwei Spirit Fox', element: 'Flame', source: 'Classic of Mountains & Seas · Qingqiu', vxcKb: 459.3 },
  { dexNo: '#02', id: 'bifang', enName: 'Bifang Flame Crane', element: 'Flame', source: 'Classic of Mountains & Seas · Zhang-e', vxcKb: 254.2 },
  { dexNo: '#03', id: 'danfeng', enName: 'Danfeng Phoenix', element: 'Flame', source: 'Classic of Mountains & Seas · Danxue', vxcKb: 381.5 },
  { dexNo: '#04', id: 'feiyi', enName: 'Feiyi Twin Serpent', element: 'Flame', source: 'Classic of Mountains & Seas · Taihua', vxcKb: 428.4 },
  { dexNo: '#05', id: 'huodou', enName: 'Huodou Ember Hound', element: 'Flame', source: 'Classic of Mountains & Seas · Yanhuo', vxcKb: 374.5 },
  { dexNo: '#06', id: 'yinglong', enName: 'Yinglong Cloud Dragon', element: 'Storm', source: 'Classic of Mountains & Seas · Winged Dragon', vxcKb: 531.8 },
  { dexNo: '#08', id: 'dijiang', enName: 'Dijiang Melody Puff', element: 'Storm', source: 'Classic of Mountains & Seas · Tianshan', vxcKb: 354.7 },
  { dexNo: '#12', id: 'kun', enName: 'Beihai Spirit Kun', element: 'Aqua', source: 'Zhuangzi · Northern Ocean Spirit', vxcKb: 415.5 },
  { dexNo: '#20', id: 'feifei', enName: 'Feifei Forest Cat', element: 'Flora', source: 'Classic of Mountains & Seas · Huoshan', vxcKb: 487.3 },
  { dexNo: '#29', id: 'baize', enName: 'Baize Jade Beast', element: 'Gold', source: 'Mythic Sage Beast · Omniscient Guardian', vxcKb: 336.7 },
];

function createShanhaiAsset(spec: ShanhaiSpec): StudioAsset {
  const dayImg = assetUrl(`shanhai-media/${spec.id}-day.png`);
  const nightImg = assetUrl(`shanhai-media/${spec.id}-night.png`);
  return {
    id: `shanhai-${spec.id}`, shanhaiDrawing: spec.id,
    label: `${spec.dexNo} ${spec.enName}`,
    category: '2d-sprite',
    hasParallax: true,
    specBadge: `20f · ${spec.element} 2D`,
    bundleUrl: assetUrl(`shanhai-${spec.id}.vxc`),
    upscale: 1,
    actorId: 'hero_sprite',
    dayImage: dayImg,
    nightImage: nightImg,
    clips: [
      { id: 'idle', label: 'idle · Idle', frames: 4, previewGif: dayImg },
      { id: 'thinking', label: 'thinking · Thinking', frames: 4, previewGif: dayImg },
      { id: 'working', label: 'working · Working', frames: 4, previewGif: dayImg },
      { id: 'talking', label: 'talking · Talking', frames: 4, previewGif: dayImg },
      { id: 'celebrate', label: 'celebrate · Celebrate', frames: 4, previewGif: dayImg },
      { id: 'error', label: 'error · Alert', frames: 4, previewGif: dayImg },
      { id: 'sleep', label: 'sleep · Sleep', frames: 4, previewGif: nightImg },
    ],
    notice: `MIT Official · ShanHai VoxDex ${spec.dexNo} · ${spec.source} · 2D Sprites`,
    vxcKb: spec.vxcKb,
    defaultPreset: 'sprite_overview',
  };
}

const VOXBOT_3D_ASSET: StudioAsset = {
  id: 'voxbot-3d-stage',
  label: 'VoxBot 3D · Wardrobe',
  category: '3d-voxel',
  specBadge: '3D · 3 sockets · 6 accessories',
  bundleUrl: assetUrl('voxbot-3d-stage.vxc'),
  upscale: 1,
  actorId: 'voxbot_hero',
  defaultPreset: 'hero_three_quarter',
  cameraPresets: [
    { id: 'hero_three_quarter', label: '3/4 Hero' },
    { id: 'front_portrait', label: 'Front' },
    { id: 'side_profile', label: 'Side' },
    { id: 'rear_battery', label: 'Back' },
  ],
  dayImage: assetUrl('media/voxbot-3d-day.png'),
  nightImage: assetUrl('media/voxbot-3d-night.png'),
  // Skeletal animation timing comes from the inspected rig, not an image strip.
  clips: [],
  notice: 'MIT Official · VoxBot 3D · Modular accessories',
};

const VOXBOT_TURNTABLE_ASSET: StudioAsset = {
  id: 'voxbot-turntable-stage',
  label: 'VoxBot 4-Dir · Turntable',
  category: '2d-sprite',
  specBadge: '4-Dir (_dir4) · Auto-Turn',
  bundleUrl: assetUrl('voxbot-turntable-stage.vxc'),
  upscale: 2,
  actorId: 'hero_sprite',
  defaultPreset: 'sprite_overview',
  defaultDragMode: 'orbit',
  dayImage: assetUrl('media/voxbot-turntable-day.png'),
  nightImage: assetUrl('media/voxbot-turntable-night.png'),
  clips: [
    {
      id: 'idle',
      label: 'idle · Orbit to Switch Angles',
      frames: 4,
      previewGif: assetUrl('media/voxbot-turntable-day.png'),
    },
  ],
  notice: 'MIT Official · VoxBot 4-Direction Turntable (_dir4 camera-relative sprite)',
};

const VIDEO_PARTICLE_COMPARE_ASSET: StudioAsset = {
  id: 'video-particle-compare',
  label: 'HD Video · Particle Compare',
  category: 'video-particle',
  specBadge: '60fps · Source ↔ Particle',
  upscale: 1,
  actorId: 'video_stage',
  dayImage: VIDEO_PARTICLE_PLACEHOLDER_SVG,
  nightImage: VIDEO_PARTICLE_PLACEHOLDER_SVG,
  clips: [],
  notice:
    'Native-Resolution Video Pipeline · Embed YouTube / Bilibili / MP4 source links to compare against Voxlet 60fps GPU particle reconstruction',
  resolution: '1920×1080',
  videoCompare: {
    fps: 60,
    resolution: '1920×1080',
    preferEmbedPlayer: true,
  },
};

// Storyboards and the cross-form demo resolve these sources without listing them as standalone works.
export const DEMO_ASSETS = [VOXBOT_3D_ASSET];

export const BUILTIN_ASSETS: StudioAsset[] = [
  {
    id: 'deepseek-whale-stage',
    localOnly: true,
    label: 'DeepSeek Whale',
    category: '2d-sprite',
    specBadge: '480f (120×4) · Indexed-Delta',
    bundleUrl: assetUrl('deepseek-whale-stage.vxc'),
    upscale: 2,
    actorId: 'hero_sprite',
    dayImage: assetUrl('media/deepseek-whale-showcase.png'),
    nightImage: assetUrl('media/deepseek-whale-night.png'),
    clips: [
      { id: 'idle', label: 'idle · Idle', frames: 120, previewGif: assetUrl('media/deepseek-whale-idle.gif') },
      { id: 'coding', label: 'coding · Coding', frames: 120, previewGif: assetUrl('media/deepseek-whale-coding.gif') },
      { id: 'eat_rice', label: 'eat_rice · Eating', frames: 120, previewGif: assetUrl('media/deepseek-whale-eat-rice.gif') },
      { id: 'pout', label: 'pout · Pout', frames: 120, previewGif: assetUrl('media/deepseek-whale-pout.gif') },
    ],
    notice: 'CC BY-NC-SA 4.0 · DeepSeek Whale · 480 Real Continuous Frames · Indexed-Delta 256c (Non-Commercial)',
    defaultPreset: 'sprite_overview',
  },
  ...STYLE_ASSETS,
  ...SHANHAI_DEX_SPECS.map(createShanhaiAsset),
  VOXBOT_TURNTABLE_ASSET,
  VIDEO_PARTICLE_COMPARE_ASSET,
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
  fps_p50?: number;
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
        const vxcKb = (j.vxc_bytes ?? 0) / 1024;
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
            ? isSurfel
              ? `${(j.surfel_count ?? 0).toLocaleString()} surfels${clipTag}`
              : `${(j.active_voxels ?? 0).toLocaleString()} vox · ${res}`
            : `${j.frames ?? 0}f · Indexed-Delta`,
          bundleUrl: assetUrl(`factory/bundles/${j.id}.vxc`),
          upscale: isMesh ? 1 : 2,
          actorId: isMesh ? 'baked_mesh' : 'hero_sprite',
          defaultPreset: isMesh ? 'surface_overview' : 'sprite_overview',
          defaultDragMode: isMesh ? 'orbit' : 'pan',
          dayImage: assetUrl(`factory/qa/${j.id}.png`),
          nightImage: assetUrl(`factory/qa/${j.id}.png`),
          clips: [],
          notice: `${j.license ?? 'Non-Commercial'} · ${j.label ?? j.id} · ${vxcKb.toFixed(1)} KB .vxc`,
          voxels: isSurfel ? j.surfel_count : j.active_voxels,
          occupancyPct: j.occupancy_pct,
          resolution: res,
          vxcKb,
          benchFps: j.fps_p50,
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
    dayImage: VXC_BUNDLE_PLACEHOLDER_SVG,
    nightImage: VXC_BUNDLE_PLACEHOLDER_SVG,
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
  const thumb = opts.previewUrl || (isMesh ? VOXEL_3D_PLACEHOLDER_SVG : VXC_BUNDLE_PLACEHOLDER_SVG);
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
    return data.items.map((item) => {
      const thumb = resolveShowcasePath(item.thumbnail) ?? VIDEO_PARTICLE_PLACEHOLDER_SVG;
      const fps = item.fps ?? 60;
      const res = item.resolution ?? '1920×1080';
      return {
        id: `video-showcase-${item.id}`,
        label: item.label,
        category: 'video-particle',
        specBadge: item.specBadge ?? `${fps}fps · ${res}`,
        upscale: 1,
        actorId: 'video_stage',
        dayImage: thumb,
        nightImage: thumb,
        clips: [],
        notice:
          item.notice ??
          `Local 60fps Video Showcase · ${res} @ ${fps} FPS · Non-Commercial Local Preview`,
        resolution: res,
        benchFps: fps,
        videoCompare: {
          sourceUrl: resolveShowcasePath(item.sourceUrl),
          embedSourceUrl: item.embedSourceUrl,
          sourceStartSec: item.sourceStartSec,
          reconstructedUrl: resolveShowcasePath(item.reconstructedUrl),
          particleUrl: resolveShowcasePath(item.particleUrl),
          fps,
          resolution: res,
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
