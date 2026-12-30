import { assetUrl } from '../shared/assetUrl.ts';
import type { VoxletAuthorPolicy, VoxletEntitySource } from '@voxlet/web';
import type { Drawing } from '../shared/drawing';
import entity from '../../../../examples/authoring/airmail/entity.json' with { type: 'json' };
import checks from '../../../../examples/authoring/airmail/checks.json' with { type: 'json' };
import duet from '../../../../examples/authoring/airmail/duet.json' with { type: 'json' };

export async function loadStudy(id: string) {
  const entities = import.meta.glob<VoxletEntitySource>('../../../../examples/styles/**/entity.json', { import: 'default' });
  const casts = import.meta.glob<Drawing['cast']>('../../../../examples/styles/*/cast.json', { eager: true, import: 'default' });
  const path = `../../../../examples/styles/${id}/`;
  const cast = casts[path + 'cast.json'];
  const directories = new Set(Object.values(cast.assets).map(asset => asset.directory));
  const entries = await Promise.all([...directories].map(async directory => {
    const folder = directory === 'base' ? path : path + directory + '/';
    return [directory, await entities[folder + 'entity.json']()] as const;
  }));
  return { sources: Object.fromEntries(entries), cast };
}

export const loadMotionExample = async () => ({ ...await loadStudy('hibit-3d'), part: 'easel', segment: 2 });

export const AIRMAIL = {
  en: 'Airmail · Cloud couriers', zh: '云端邮差 · 双人组',
  image: assetUrl('playground/airmail.png'),
  artwork: { source: entity as unknown as VoxletEntitySource, policy: checks as VoxletAuthorPolicy },
  cast: duet as unknown as Drawing['cast'],
  part: 'scarf',
  partsZh: new Map(Object.entries({
    tail: '尾巴', boost: '尾焰', jacket: '外套', scarf: '围巾', hood: '头盔',
    goggles: '护目镜', badge: '徽章', parcel: '包裹', paws: '爪子',
  })),
};

/** Separate MIT authoring versions. The gallery's baked scenes and these
 * editable entities have different artwork, actions and review policies. */
export async function loadShanhaiDrawing(id: string) {
  const sources = import.meta.glob<VoxletEntitySource>('../../../../examples/authoring/shanhai/*/entity.json',
    { import: 'default' });
  const checks = import.meta.glob<VoxletAuthorPolicy>('../../../../examples/authoring/shanhai/*/checks.json',
    { import: 'default' });
  const path = `../../../../examples/authoring/shanhai/${id}/`;
  const [source, policy] = await Promise.all([sources[path + 'entity.json'](), checks[path + 'checks.json']()]);
  return { source, policy };
}
