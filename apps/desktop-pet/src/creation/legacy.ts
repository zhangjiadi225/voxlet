// Preserve existing residents, rooms, destinations and object IDs on the
// first accepted compose. The original procedural recipes remain in undo.
import { furniture, interior } from '../art/interior.ts';
import { gate, view } from '../art/landscape.ts';
import { residentRecipe } from '../art/resident.ts';
import { itemUses, type Character, type World } from '../world/schema.ts';
import { center, contact, doorway, sites, type Point } from '../world/space.ts';
import type { Asset, Compose, Location, Position } from './schema.ts';

function companion(person: Character): Asset {
  const recipe = residentRecipe(person);
  // v5 uses fixed-width ASCII glyphs, whereas craft-pixel allows Unicode.
  const codes = new Map(Object.keys(recipe.palette).map((k, i) => [k, i.toString(16).padStart(2, '0')]));
  const palette = Object.fromEntries([...codes].map(([k, glyph]) => [glyph, recipe.palette[k]]));
  const actions: Record<string, unknown> = {},
    keys: Record<string, unknown> = {};
  for (const clip of recipe.clips!) {
    const n = clip.end_frame_incl - clip.start_frame + 1;
    const beats_ms = Array.from({ length: n + 1 }, (_, i) => Math.round((i * 1000) / clip.fps!));
    actions[clip.id] = { beats_ms, looped: true };
    keys[clip.id] = beats_ms.map((_, i) => ({ frame: clip.start_frame + (i % n) }));
  }
  const frames = recipe.frames.map((rows) =>
    rows.map((row) => [...row].map((k) => codes.get(k) ?? '..').join(''))
  );
  return {
    id: 'original',
    rep: 'front',
    source: {
      schema_version: 5,
      entity_id: 'original',
      parts: { body: { role: 'body' } },
      actions,
      representations: {
        front: {
          kind: 'pixels',
          canvas: [40, 40],
          palette,
          layers: [{ part: 'body', offset: [0, 0], frames, keys }],
        },
      },
    },
  };
}

function drawing(
  id: string,
  width: number,
  height: number,
  paint: (c: CanvasRenderingContext2D) => void
): Asset {
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  const c = canvas.getContext('2d');
  if (!c) throw Error('暂时无法导入原来的画面。');
  paint(c);
  const png = canvas.toDataURL('image/png').split(',')[1];
  return {
    id,
    rep: 'front',
    source: {
      schema_version: 5,
      entity_id: id,
      parts: { art: { role: 'art' } },
      representations: {
        front: {
          kind: 'pixels',
          canvas: [width, height],
          live: {
            tiles: { drawing: { png } },
            layers: [{ part: 'art', frames: ['drawing'], pivot: [width / 2, height], sampling: 'nearest' }],
          },
        },
      },
    },
  };
}
const at = ({ x, y }: Point): Position => [x - 128, -2, 160 - y - 3];

export function originalArtwork(w: World) {
  const assets: Asset[] = [],
    places: Location[] = [];
  let resident: Compose['resident'];
  if (w.resident) {
    assets.push(companion(w.resident));
    resident = { name: w.resident.name, asset: 'original', action: 'idle' };
  }
  if (w.home) {
    const home = w.home;
    for (const region of [undefined, ...w.places]) {
      const id = region?.id ?? 'home',
        name = region?.name ?? home.name;
      const backdrop = 'view-' + id;
      assets.push(
        drawing(backdrop, 256, 160, (c) => {
          if (region) {
            view(c, region, home.weather, 0);
            gate(c, region.accent, false);
          } else interior(c, home, home.weather, 0, false);
        })
      );
      const objects: Location['objects'] = [{ id: 'backdrop', name, asset: backdrop, position: [0, 6, 0] }];
      for (const item of w.items.filter((i) => i.place === id)) {
        const p = sites[item.slot];
        assets.push(
          drawing(item.id, 96, 96, (c) => {
            c.translate(48 - p.x, 68 - p.y);
            furniture(c, item);
          })
        );
        objects.push({
          id: item.id,
          name: item.name,
          asset: item.id,
          position: [p.x - 128, 1, 160 - p.y - 28],
          use: {
            label: itemUses[item.kind],
            position: at(contact(item)),
            residentAction: (
              {
                chair: 'read',
                books: 'read',
                table: 'drink',
                plant: 'water',
                bed: 'sleep',
                bench: 'sit',
                pier: 'sit',
              } as Record<string, string>
            )[item.kind],
          },
        });
      }
      places.push({
        id,
        name,
        objects,
        spawn: at(center),
        door: at(doorway),
        cameras: [
          { id: 'front', name, target: [0, 0, 80], yaw_rad: 0, pitch_rad: 0, ortho_height_voxels: 160 },
        ],
      });
    }
  }
  return { resident, places, assets };
}
