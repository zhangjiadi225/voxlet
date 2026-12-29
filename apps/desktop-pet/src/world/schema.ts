import { z } from 'zod';
import { composeSchema, creationSchema, savedAsset, key } from '../creation/schema.ts';
import { validReferences } from '../creation/project.ts';

const label = z.string().trim().min(1).max(28);
const text = z.string().trim().min(1).max(280);
const color = z.string().regex(/^#[0-9a-fA-F]{6}$/);
const seed = z.int().min(0).max(0xffffffff);
const id = z.string().trim().min(1).max(64);
const species = z.enum(['fox', 'cat', 'rabbit', 'bear', 'dog', 'panda']);
const style = z.enum(['cedar', 'moss', 'ocean', 'rose', 'midnight']);
const biome = z.enum(['sea', 'forest', 'snow', 'garden', 'lake', 'mountain']);
const furnishing = z.enum(['chair', 'books', 'lamp', 'plant', 'table', 'bed', 'bench', 'pier', 'art']);
const weather = z.enum(['clear', 'rain', 'snow', 'sunset', 'night']);
const mood = z.enum(['idle', 'happy', 'quiet', 'sleep', 'think', 'talk', 'read']);
const slot = z.int().min(0).max(7);

// A bounded, data-only drawing surface for genuinely new objects from an agent.
// Positions are 0..31. The renderer clips every run to the object's own footprint.
const motif = z
  .array(
    z.tuple([
      z.int().min(0).max(31),
      z.int().min(0).max(31),
      z.int().min(1).max(32),
      z.int().min(1).max(32),
      color,
    ])
  )
  .min(1)
  .max(160);
const character = z.strictObject({
  name: label,
  species,
  coat: color,
  scarf: color.nullable(),
  ears: z.int().min(0).max(4),
  tail: z.int().min(0).max(4),
  pattern: z.enum(['plain', 'spots', 'stripe']),
  personality: z.enum(['shy', 'curious', 'gentle', 'playful']),
  seed,
  // Agent-drawn bodies and accessories stay separate, including after a wardrobe change.
  sprite: motif.nullable().optional(),
  accessory: motif.nullable().optional(),
});
const house = z.strictObject({
  name: label,
  style,
  wall: z.enum(['timber', 'brick', 'plaster']),
  window: z.enum(['wide', 'arch', 'pair']),
  accent: color,
  weather,
  seed,
  wallpaper: motif.nullable().optional(),
});
const place = z.strictObject({ id, name: label, biome, parent: id, seed, accent: color });
const item = z.strictObject({
  id,
  name: label,
  kind: furnishing,
  color,
  slot,
  place: id,
  seed,
  motif: motif.optional(),
  variant: z.enum(['round', 'simple', 'carved']),
  active: z.boolean(),
});
const world = z
  .strictObject({
    creation: creationSchema.optional(),
    resident: character.optional(),
    home: house.optional(),
    places: z.array(place),
    here: key,
    items: z.array(item),
    using: key.nullable(),
  })
  .refine((w) => {
    if (w.creation) {
      const rooms = w.creation.places;
      const current = rooms.find((p) => p.id === w.here);
      return (
        !w.resident &&
        !w.home &&
        !w.items.length &&
        !w.places.length &&
        (!rooms.length ? w.here === 'home' : !!current && rooms.some((p) => p.id === 'home')) &&
        (w.using === null || !!current?.objects.some((o) => o.id === w.using && o.use))
      );
    }
    if (w.resident && !paletteFits(w.resident)) return false;
    const slots = new Set(w.items.map((i) => i.place + '/' + i.slot));
    const known = new Set(['home']);
    for (const p of w.places) {
      if (!known.has(p.parent) || known.has(p.id)) return false;
      known.add(p.id);
    }
    return (
      (!w.home || !!w.resident) &&
      (!!w.home || (!w.items.length && !w.places.length)) &&
      known.has(w.here) &&
      w.items.every((i) => known.has(i.place)) &&
      slots.size === w.items.length &&
      new Set(w.items.map((i) => i.id)).size === w.items.length &&
      (w.using === null || w.items.some((i) => i.id === w.using && i.place === w.here))
    );
  }, 'Invalid world references');
const note = z.strictObject({
  id,
  text,
  type: z.enum(['preference', 'event']),
  at: z.int(),
  revision: z.int(),
});
export function paletteFits(p: z.infer<typeof character>) {
  return new Set([...(p.sprite ?? []), ...(p.accessory ?? [])].map((run) => run[4])).size <= 224;
}
export const bookSchema = z
  .strictObject({
    version: z.literal(1),
    id,
    revision: z.int().nonnegative(),
    world,
    library: z.array(savedAsset).optional(),
    history: z.array(z.strictObject({ before: world, revision: z.int() })),
    notes: z.array(note),
    receipts: z.array(z.strictObject({ id, revision: z.int(), digest: z.string() })),
  })
  .refine(validReferences, 'Invalid creative project');

export const commandSchema = z.discriminatedUnion('op', [
  composeSchema,
  z.strictObject({ op: z.literal('resident'), ...character.partial().shape }),
  z.strictObject({ op: z.literal('house'), ...house.partial().shape }),
  z.strictObject({
    op: z.literal('furnish'),
    kind: furnishing,
    ...item.pick({ name: true, color: true, variant: true, seed: true, motif: true, slot: true }).partial()
      .shape,
    use: z.boolean().optional(),
  }),
  z.strictObject({
    op: z.literal('edit'),
    id,
    ...item.pick({ name: true, color: true, variant: true, slot: true, motif: true }).partial().shape,
  }),
  z.strictObject({ op: z.literal('remove'), id }),
  z.strictObject({ op: z.literal('use'), id: key }),
  z.strictObject({ op: z.literal('travel'), to: key }),
  z.strictObject({
    op: z.literal('explore'),
    biome,
    name: label.optional(),
    seed: seed.optional(),
    accent: color.optional(),
  }),
  z.strictObject({ op: z.literal('atmosphere'), weather: weather.optional(), mood: mood.optional() }),
  z.strictObject({ op: z.literal('perform'), actor: key, action: z.string().min(1) }),
  z.strictObject({ op: z.literal('remember'), text }),
  z.strictObject({ op: z.literal('undo') }),
]);

export type Command = z.infer<typeof commandSchema>;
export type LocalCommand = Command | { op: 'forget'; id: string } | { op: 'revise'; id: string; text: string };
export type Book = z.infer<typeof bookSchema>;
export type World = z.infer<typeof world>;
export type Character = z.infer<typeof character>;
export type House = z.infer<typeof house>;
export type Item = z.infer<typeof item>;
export type Place = z.infer<typeof place>;
export type Weather = z.infer<typeof weather>;
export type Mood = z.infer<typeof mood>;
export type Note = z.infer<typeof note>;
export type Ambience = { weather?: Weather; mood?: Mood };

export const speciesNames = {
  fox: '狐狸',
  cat: '小猫',
  rabbit: '兔子',
  dog: '小狗',
  bear: '小熊',
  panda: '熊猫',
};
export const itemNames = {
  chair: '扶手椅',
  books: '书架',
  lamp: '落地灯',
  plant: '盆栽',
  table: '小茶桌',
  bed: '软床',
  bench: '长椅',
  pier: '木码头',
  art: '摆件',
};
export const itemUses = {
  chair: '坐下读书',
  books: '翻书',
  lamp: '开关灯',
  plant: '浇水',
  table: '喝茶',
  bed: '睡一会儿',
  bench: '坐下',
  pier: '看水面',
  art: '欣赏',
};
export const biomeNames = {
  sea: '海岸',
  forest: '松林',
  snow: '雪原',
  garden: '花园',
  lake: '湖畔',
  mountain: '山间',
};
export const weatherNames = { clear: '晴天', rain: '落雨', snow: '下雪', sunset: '晚霞', night: '星夜' };

export function newBook(): Book {
  return {
    version: 1,
    id: crypto.randomUUID(),
    revision: 0,
    world: { here: 'home', places: [], items: [], using: null },
    history: [],
    notes: [],
    receipts: [],
  };
}
