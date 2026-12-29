import {
  paletteFits,
  biomeNames,
  itemNames,
  itemUses,
  speciesNames,
  type Book,
  type Character,
  type Command,
  type House,
  type Item,
  type LocalCommand,
  type World,
} from './schema.ts';
import { collect, compose, interact, visit } from '../creation/project.ts';
import { contents, here, pickSlot, route, type Walk } from './space.ts';

export function hash(value: string) {
  let h = 2166136261;
  for (const c of value) h = Math.imul(h ^ c.charCodeAt(0), 16777619);
  return h >>> 0;
}
export function random(seed: number) {
  return () => {
    seed = (Math.imul(1664525, seed) + 1013904223) >>> 0;
    return seed / 4294967296;
  };
}
export const accents = {
  cedar: '#cc6544',
  moss: '#548058',
  ocean: '#398c9c',
  rose: '#c86b81',
  midnight: '#6867ac',
};
export function character(seed: number, species: Character['species'] = 'fox'): Character {
  const coat = {
    fox: '#eda05f',
    cat: '#b9ac9e',
    rabbit: '#f7eedf',
    bear: '#bf865c',
    dog: '#e8b372',
    panda: '#fff8e4',
  }[species];
  return {
    seed,
    species,
    name: ['小满', '栗子', '白露', '豆芽', '阿木'][seed % 5],
    coat,
    scarf: Object.values(accents)[(seed >>> 5) % 5],
    ears: seed % 3,
    tail: 1 + (seed % 4),
    pattern: species === 'cat' ? 'stripe' : 'plain',
    personality: 'gentle',
  };
}
export function house(seed: number, style: House['style'] = 'cedar'): House {
  return {
    seed,
    style,
    name: { cedar: '杉木小屋', moss: '林中居', ocean: '海风小筑', rose: '花间小屋', midnight: '星月阁' }[style],
    wall: style === 'cedar' ? 'timber' : style === 'rose' ? 'brick' : 'plaster',
    window: style === 'midnight' ? 'arch' : seed % 2 ? 'pair' : 'wide',
    weather: 'clear',
    accent: accents[style],
  };
}
export function requiresReview(c: Command) {
  return !['atmosphere', 'perform', 'use', 'travel'].includes(c.op);
}

function locate(world: World, id: string) {
  const item = contents(world).find((i) => i.id === id);
  if (!item) throw Error('在这里找不到这件物品。');
  return item;
}

export type Plan = { next: Book; title: string; walk?: Walk };
export function plan(
  book: Book,
  command: Exclude<LocalCommand, { op: 'atmosphere' | 'perform' }>,
  now = Date.now()
): Plan {
  const before = book.world;
  const world = structuredClone(before);
  const rev = book.revision + 1;
  const key = (kind: string) => kind + '-' + rev;
  const seed = hash(book.id + '/' + rev);
  const next: Book = { ...book, world, revision: rev };
  const record = (text: string, type: 'preference' | 'event') => {
    next.notes = [...next.notes, { id: key('note'), at: now, revision: rev, text, type }];
  };
  let title = '';
  const c = command;
  if (world.creation && !['compose', 'travel', 'use', 'undo', 'remember', 'forget', 'revise'].includes(c.op))
    throw Error('这幅作品支持自由创作。请用创作提案修改源稿。');
  if (
    !world.creation &&
    ['house', 'furnish', 'edit', 'use', 'remove', 'travel', 'explore'].includes(c.op) &&
    !world.resident
  )
    throw Error('先认识一位伙伴吧。');
  if (
    !world.creation &&
    ['furnish', 'edit', 'use', 'remove', 'travel', 'explore'].includes(c.op) &&
    !world.home
  )
    throw Error('先为伙伴布置一个家吧。');
  switch (c.op) {
    case 'compose':
      title = compose(next, c);
      break;
    case 'resident': {
      const { op, ...patch } = c;
      const resident = { ...(world.resident ?? character(c.seed ?? seed, c.species)), ...patch };
      if (!paletteFits(resident)) throw Error('自定义角色最多使用 224 种绘制颜色。');
      world.resident = resident;
      title = before.resident
        ? '换好啦，还是你的' + resident.name
        : '你好，我是' + resident.name + (resident.sprite ? '' : '，一只' + speciesNames[resident.species]);
      break;
    }
    case 'house': {
      const { op, ...patch } = c;
      const base = world.home ?? house(c.seed ?? seed, c.style);
      world.home = { ...base, ...patch };
      world.here = 'home';
      world.using = null;
      title = '我们的家 · ' + world.home.name;
      break;
    }
    case 'furnish': {
      const place = here(world);
      if (c.kind === 'pier' && place?.biome !== 'sea' && place?.biome !== 'lake')
        throw Error('木码头要建在海岸或湖畔。');
      const itemSeed = c.seed ?? seed;
      const item: Item = {
        id: key('item'),
        kind: c.kind,
        name: c.name ?? itemNames[c.kind],
        seed: itemSeed,
        slot: pickSlot(world, c.slot),
        place: world.here,
        active: !!c.use && ['plant', 'lamp'].includes(c.kind),
        color: c.color ?? place?.accent ?? world.home!.accent,
        ...(c.motif ? { motif: c.motif } : {}),
        variant: c.variant ?? (['simple', 'round', 'carved'] as const)[itemSeed % 3],
      };
      world.items.push(item);
      if (c.use) world.using = item.id;
      title = '添了' + item.name + (c.use ? '，' + itemUses[item.kind] : '');
      break;
    }
    case 'edit': {
      const item = locate(world, c.id);
      const { op, id, ...patch } = c;
      if (c.slot !== undefined && c.slot !== item.slot) {
        pickSlot(world, c.slot, id);
        if (world.using === id) world.using = null;
      }
      Object.assign(item, patch);
      title = '调整了' + item.name;
      break;
    }
    case 'remove': {
      title = '收起了' + locate(world, c.id).name;
      world.items = world.items.filter((i) => i.id !== c.id);
      if (world.using === c.id) world.using = null;
      break;
    }
    case 'use': {
      if (world.creation) {
        title = interact(world, c.id);
        break;
      }
      if (c.id === 'stand') {
        world.using = null;
        title = '起来走走';
        break;
      }
      const item = locate(world, c.id);
      if (item.kind === 'lamp') item.active = !item.active;
      if (item.kind === 'plant') item.active = true;
      world.using = item.id;
      title =
        item.name + ' · ' + (item.kind === 'lamp' ? (item.active ? '点亮了' : '熄灯了') : itemUses[item.kind]);
      break;
    }
    case 'travel': {
      if (world.creation) {
        title = visit(world, c.to);
        break;
      }
      const dest = c.to === 'home' ? world.home : world.places.find((p) => p.id === c.to);
      if (!dest || c.to === world.here) throw Error('选一个别的目的地吧。');
      world.here = c.to;
      world.using = null;
      title = '回到' + dest.name;
      break;
    }
    case 'explore': {
      const regionSeed = c.seed ?? seed;
      const base = ['薄雾', '月见', '拾光', '萤火', '栖云', '望风'][regionSeed % 6] + biomeNames[c.biome];
      const id = key('place');
      const place = {
        id,
        seed: regionSeed,
        biome: c.biome,
        parent: world.here,
        accent: c.accent ?? world.home!.accent,
        name:
          c.name ?? (world.places.some((p) => p.name === base) ? base + ' ' + (world.places.length + 1) : base),
      };
      world.places.push(place);
      world.here = id;
      world.using = null;
      title = '第一次来到' + place.name;
      break;
    }
    case 'undo': {
      const last = next.history.at(-1);
      if (!last) throw Error('还没有可以撤销的改动。');
      next.world = last.before;
      next.history = next.history.slice(0, -1);
      next.notes = next.notes.filter((n) => n.revision !== last.revision || n.type !== 'event');
      collect(next);
      return { next, title: '已恢复上一步' };
    }
    case 'remember': {
      if (book.notes.some((n) => n.type === 'preference' && n.text === c.text))
        throw Error('这件事我已经记住了。');
      record(c.text, 'preference');
      return { next, title: '已记住这条偏好' };
    }
    case 'forget':
    case 'revise': {
      const note = book.notes.find((n) => n.id === c.id);
      if (!note || (c.op === 'revise' && note.type !== 'preference')) throw Error('找不到这条偏好。');
      next.notes = next.notes.filter((n) => n !== note);
      if (c.op === 'revise') record(c.text, 'preference');
      return { next, title: c.op === 'forget' ? '已从本地记忆中删除' : '已更新偏好' };
    }
  }
  next.history = [...book.history.slice(-19), { before, revision: rev }];
  collect(next);
  record(title, 'event');
  return { next, title, walk: route(before, next.world, c.op === 'use' ? c.id : undefined) };
}

export function recall(notes: Book['notes'], query: string) {
  const parts = query.toLowerCase().match(/[a-z0-9]+|[\u3400-\u9fff]/g) ?? [];
  const score = (s: string) => parts.reduce((n, part) => n + Number(s.toLowerCase().includes(part)), 0);
  return [...notes]
    .reverse()
    .map((note) => ({ note, weight: score(note.text) }))
    .filter((r) => !parts.length || r.weight)
    .sort((a, b) => b.weight - a.weight)
    .map((r) => r.note);
}
