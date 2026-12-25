import { assetUrl } from '../shared';
import { SHOWROOM_3D_PRESETS, type StudioCameraPreset } from './clipCatalog';

export type StudioAssetCategory = '2d-sprite' | '2.5d-layer' | '3d-voxel';

export interface StudioClip {
  id: string;
  label: string;
  frames: number;
  previewGif: string;
}

export interface StudioAsset {
  id: string;
  label: string;
  category: StudioAssetCategory;
  specBadge: string;
  bundleUrl?: string;
  bundleBytes?: Uint8Array;
  upscale: number;
  actorId: string;
  dayImage: string;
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
}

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
  zhName: string;
  element: string;
  source: string;
  vxcKb: number;
}

const SHANHAI_DEX_SPECS: ShanhaiSpec[] = [
  { dexNo: '#01', id: 'jiuwei', zhName: '青丘小九尾', element: '灵火', source: '《南山经》青丘之山', vxcKb: 459.3 },
  { dexNo: '#02', id: 'bifang', zhName: '毕方幼鸟', element: '灵火', source: '《西山经》章莪之山', vxcKb: 254.2 },
  { dexNo: '#03', id: 'danfeng', zhName: '丹穴小凤', element: '灵火', source: '《南山经》丹穴之山', vxcKb: 381.5 },
  { dexNo: '#04', id: 'feiyi', zhName: '肥遗小火蛇', element: '灵火', source: '《西山经》太华之山', vxcKb: 428.4 },
  { dexNo: '#05', id: 'huodou', zhName: '祸斗小火犬', element: '灵火', source: '《大荒南经》厌火国', vxcKb: 374.5 },
  { dexNo: '#06', id: 'yinglong', zhName: '云翼小应龙', element: '云雷', source: '《大荒东经》有翼之龙', vxcKb: 531.8 },
  { dexNo: '#08', id: 'dijiang', zhName: '帝江小团子', element: '云雷', source: '《西山经》天山', vxcKb: 354.7 },
  { dexNo: '#12', id: 'kun', zhName: '北海小灵鲲', element: '沧溟', source: '《庄子·逍遥游》北海冥灵', vxcKb: 415.5 },
  { dexNo: '#20', id: 'feifei', zhName: '朏朏小狸猫', element: '草木', source: '《中山经》霍山', vxcKb: 487.3 },
  { dexNo: '#29', id: 'baize', zhName: '白泽小玉兽', element: '金石', source: '古代瑞兽 · 通晓万物', vxcKb: 336.7 },
];

function createShanhaiAsset(spec: ShanhaiSpec): StudioAsset {
  const dayImg = assetUrl(`shanhai-media/${spec.id}-day.png`);
  const nightImg = assetUrl(`shanhai-media/${spec.id}-night.png`);
  return {
    id: `shanhai-${spec.id}`,
    label: `${spec.dexNo} ${spec.zhName}`,
    category: '2.5d-layer',
    specBadge: `20f · 7 clips · ${spec.element} 2.5D`,
    bundleUrl: assetUrl(`shanhai-${spec.id}.vxc`),
    upscale: 1,
    actorId: 'hero_sprite',
    dayImage: dayImg,
    nightImage: nightImg,
    clips: [
      { id: 'idle', label: 'idle · 待机呼吸', frames: 4, previewGif: dayImg },
      { id: 'thinking', label: 'thinking · 推演思考', frames: 4, previewGif: dayImg },
      { id: 'working', label: 'working · 敲键盘干活', frames: 4, previewGif: dayImg },
      { id: 'talking', label: 'talking · 灵动说话', frames: 4, previewGif: dayImg },
      { id: 'celebrate', label: 'celebrate · 大吉欢呼', frames: 4, previewGif: dayImg },
      { id: 'error', label: 'error · 故障受惊', frames: 4, previewGif: dayImg },
      { id: 'sleep', label: 'sleep · 蜷尾打盹', frames: 4, previewGif: nightImg },
    ],
    notice: `MIT Official · ShanHai VoxDex ${spec.dexNo} · ${spec.source} · ${spec.vxcKb.toFixed(1)} KB .vxc`,
    vxcKb: spec.vxcKb,
    defaultPreset: 'sprite_overview',
  };
}

const VOXBOT_3D_DAY = assetUrl('media/voxbot-3d-day.png');
const VOXBOT_3D_NIGHT = assetUrl('media/voxbot-3d-night.png');

const VOXBOT_3D_ASSET: StudioAsset = {
  id: 'voxbot-3d-stage',
  label: 'VoxBot 3D · 复古CRT机甲',
  category: '3d-voxel',
  specBadge: '7-bone · 7 clips · 3D Voxel',
  bundleUrl: assetUrl('voxbot-3d-stage.vxc'),
  upscale: 1,
  actorId: 'voxbot_hero',
  defaultPreset: 'hero_three_quarter',
  defaultDragMode: 'orbit',
  dayImage: VOXBOT_3D_DAY,
  nightImage: VOXBOT_3D_NIGHT,
  clips: [
    { id: 'idle', label: 'idle · 待机呼吸', frames: 8, previewGif: VOXBOT_3D_DAY },
    { id: 'thinking', label: 'thinking · 推演思考', frames: 8, previewGif: VOXBOT_3D_DAY },
    { id: 'working', label: 'working · 敲键盘干活', frames: 8, previewGif: VOXBOT_3D_DAY },
    { id: 'talking', label: 'talking · 灵动说话', frames: 8, previewGif: VOXBOT_3D_DAY },
    { id: 'celebrate', label: 'celebrate · 大吉欢呼', frames: 8, previewGif: VOXBOT_3D_DAY },
    { id: 'error', label: 'error · 故障受惊', frames: 8, previewGif: VOXBOT_3D_DAY },
    { id: 'sleep', label: 'sleep · 蜷尾打盹', frames: 8, previewGif: VOXBOT_3D_NIGHT },
  ],
  cameraPresets: [
    { id: 'hero_three_quarter', label: '3/4 Hero' },
    { id: 'front_portrait', label: 'Front CRT' },
    { id: 'side_profile', label: 'Side' },
    { id: 'rear_battery', label: 'Rear Pack' },
  ],
  notice: 'MIT Official · VoxBot Retro CRT Hover-Bot · 7-Bone Animated 3D Voxel Companion',
};

const VOXBOT_STACK_ASSET: StudioAsset = {
  id: 'voxbot-stack-stage',
  label: 'VoxBot Stack · 2.5D体素堆叠',
  category: '2.5d-layer',
  specBadge: '35-slice · 2.5D Sprite Stack',
  bundleUrl: assetUrl('voxbot-stack-stage.vxc'),
  upscale: 1,
  actorId: 'voxbot_stack',
  defaultPreset: 'stack_overview',
  defaultDragMode: 'orbit',
  dayImage: assetUrl('media/voxbot-stack-day.png'),
  nightImage: assetUrl('media/voxbot-stack-night.png'),
  clips: [
    {
      id: 'idle_turntable',
      label: 'idle_turntable · 360° 切片旋转',
      frames: 1,
      previewGif: assetUrl('media/voxbot-stack-day.png'),
    },
  ],
  notice: 'MIT Official · VoxBot 35-Slice 2.5D Sprite Stacking (dissect-layers --stack-slices)',
};

const VOXBOT_TURNTABLE_ASSET: StudioAsset = {
  id: 'voxbot-turntable-stage',
  label: 'VoxBot 4-Dir · 四向环绕精灵',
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
      label: 'idle · 拖动环绕自动切向',
      frames: 4,
      previewGif: assetUrl('media/voxbot-turntable-day.png'),
    },
  ],
  notice: 'MIT Official · VoxBot 4-Direction Turntable (_dir4 camera-relative sprite)',
};

const QINGMING_BRIDGE_ASSET: StudioAsset = {
  id: 'qingming-rainbow-bridge',
  label: '清明上河图 · 68角色宏观世界',
  category: '3d-voxel',
  isMacroScene: true,
  specBadge: '68 actors · 76 chunks · Macro 3D',
  bundleUrl: assetUrl('qingming-rainbow-bridge.vxc'),
  upscale: 1,
  actorId: 'bridge_spectator_0',
  defaultPreset: 'rainbow_bridge_climax',
  defaultDragMode: 'orbit',
  dayImage: assetUrl('media/qingming-scroll-day.png'),
  nightImage: assetUrl('media/qingming-scroll-night.png'),
  clips: [],
  cameraPresets: [
    { id: 'rainbow_bridge_climax', label: '虹桥过船' },
    { id: 'full_scroll_overview', label: '全卷鸟瞰' },
    { id: 'sunyang_wine_tavern', label: '孙羊正店' },
    { id: 'east_willow_towpath', label: '汴河纤夫' },
  ],
  notice: 'Non-Commercial Showcase · Song Bianjing 68-Actor Macro World (PlaceOnDeck Verified)',
};

export const BUILTIN_ASSETS: StudioAsset[] = [
  createShanhaiAsset(SHANHAI_DEX_SPECS[0]),
  VOXBOT_3D_ASSET,
  ...SHANHAI_DEX_SPECS.slice(1).map(createShanhaiAsset),
  VOXBOT_STACK_ASSET,
  VOXBOT_TURNTABLE_ASSET,
  {
    id: 'deepseek-whale-stage',
    label: 'deepseek_whale',
    category: '2d-sprite',
    specBadge: '128f (32×4) · 140×160 RGBA8',
    bundleUrl: assetUrl('deepseek-whale-stage.vxc'),
    upscale: 2,
    actorId: 'hero_sprite',
    dayImage: assetUrl('media/deepseek-whale-showcase.png'),
    nightImage: assetUrl('media/deepseek-whale-night.png'),
    clips: [
      { id: 'idle', label: 'idle · 待机呼吸', frames: 32, previewGif: assetUrl('media/deepseek-whale-idle.gif') },
      { id: 'coding', label: 'coding · 敲代码', frames: 32, previewGif: assetUrl('media/deepseek-whale-coding.gif') },
      { id: 'eat_rice', label: 'eat_rice · 炫白米饭', frames: 32, previewGif: assetUrl('media/deepseek-whale-eat-rice.gif') },
      { id: 'pout', label: 'pout · 傲娇转身', frames: 32, previewGif: assetUrl('media/deepseek-whale-pout.gif') },
    ],
    notice: 'CC BY-NC-SA 4.0 · 上善无形 / ZipZipPipe / dsh-pet / aboutme-pets (Non-Commercial)',
    defaultPreset: 'sprite_overview',
  },
  QINGMING_BRIDGE_ASSET,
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
    return report.jobs
      .filter((j) => j.check_ok && j.id !== 'deepseek_whale')
      .map((j) => {
        const isMesh = j.kind === 'mesh';
        const vxcKb = (j.vxc_bytes ?? 0) / 1024;
        const res = j.resolution ?? '';
        return {
          id: `factory-${j.id}`,
          label: j.id,
          category: isMesh ? '3d-voxel' : '2d-sprite',
          specBadge: isMesh
            ? `${(j.active_voxels ?? 0).toLocaleString()} vox · ${res}`
            : `${j.frames ?? 0}f · ${res} RGBA8`,
          bundleUrl: assetUrl(`factory/bundles/${j.id}.vxc`),
          upscale: isMesh ? 1 : 2,
          actorId: isMesh ? 'baked_mesh' : 'hero_sprite',
          defaultPreset: isMesh ? 'surface_overview' : 'sprite_overview',
          dayImage: assetUrl(`factory/qa/${j.id}.png`),
          nightImage: assetUrl(`factory/qa/${j.id}.png`),
          clips: [],
          notice: `${j.license ?? 'Non-Commercial'} · ${j.label ?? j.id} · ${vxcKb.toFixed(1)} KB .vxc`,
          voxels: j.active_voxels,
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

export function compactAssetSpec(asset: StudioAsset): string {
  if (asset.category === '3d-voxel' && typeof asset.voxels === 'number' && asset.voxels > 0) {
    return `${Math.round(asset.voxels / 1000)}k vox`;
  }
  return asset.specBadge.split('·')[0].trim();
}

export function categoryShort(cat: StudioAssetCategory): string {
  return cat === '3d-voxel' ? '3D' : cat === '2.5d-layer' ? '2.5D' : '2D';
}
