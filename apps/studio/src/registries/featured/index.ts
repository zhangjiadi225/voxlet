import type { StudioAsset } from '../assetRegistry';
import { assetUrl } from '../../shared/assetUrl';
import { preparedAssets } from '../playground';
import { STYLE_ASSETS, activeStudies } from '../styleStudies';

import { sharedScenes, spiritScene, spirits } from './bestiary';

export type Title = readonly [string, string];
export interface Exhibit {
  id: string;
  title: Title;
  image: string;
  asset: StudioAsset;
  aspect: number;
  spirit?: string;
}

function study(id: string): Exhibit {
  const asset = STYLE_ASSETS.find(item => item.study.id === id)!;
  const [en, zh] = asset.study.caption;
  return { id, asset, title: [en.split(' · ')[0], zh.split(' · ')[0]], image: asset.dayImage, aspect: 16 / 9 };
}

// Stable show links, separate from the editable exercises in the workbench.
function featured(id: string, title: Title, actorId = 'subject'): Exhibit {
  const path = assetUrl('playground/featured-' + id);
  const image = path + '.png';
  const asset: StudioAsset = { id: 'featured-' + id, label: title[0], labelZh: title[1],
    category: '3d-voxel', specBadge: '3D', actorId, frame: [16, 9], upscale: 1,
    dayImage: image, nightImage: image, bundleUrl: path + (sharedScenes.includes(id) ? '.vxc.json' : '.vxc'),
    clips: [], notice: 'MIT', startClip: id === 'particle' ? 'flight' : 'idle' };
  return { id, asset, title, image, aspect: 16 / 9 };
}

export const BESTIARY: Exhibit[] = [
  { ...featured('qingqiu-lake', ['Starfall Lake','万灵泽'], 'baize_cub'), id:'qingqiu', spirit:'lake' },
  ...spirits.map(s=>({
    ...featured(spiritScene(s.id),s.id==='jiuwei'?['Qingqiu · Nine Tails','青丘九尾']:s.name, 'cub'),
    id:'qingqiu',spirit:s.id,
  })),
];

export const FEATURED = [
  featured('particle', study('particle').title),
  featured('anime', ['Star courier', '星桥信使'], 'baked_mesh'),
  featured('isometric', ['Vertical city', '垂直都市'], 'courier'),
  featured('hibit-3d', study('hibit-3d').title),
  BESTIARY.find(work => work.spirit === 'jiuwei')!,
];
const stageWorks = [...FEATURED, featured('regalia', ['Fox outfits', '灵狐换装'])];
export const STAGE_ASSETS = [...stageWorks, ...BESTIARY.filter(work => !stageWorks.includes(work))].map(work => work.asset);
export const COLLECTION = [
  ...FEATURED,
  ...activeStudies.filter(a => !stageWorks.some(item => item.id === a.study.id)).map(a => study(a.study.id)),
];

// The separately prepared, non-commercial scene stays outside the MIT gallery.
export async function loadScroll(signal: AbortSignal): Promise<Exhibit | undefined> {
  const response = await fetch(assetUrl('playground/index.json'), { signal });
  if (!response.ok) return;
  const asset = preparedAssets(await response.json(), assetUrl).find(item => item.id === 'bianhe-particles');
  if (asset?.frame) return { id: 'qingming', title: ['Qingming', '清明上河图'], image: asset.dayImage, asset,
    aspect: asset.frame[0] / asset.frame[1] };
}
