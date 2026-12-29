import type { Book, World } from '../world/schema.ts';
import { creationSchema } from './schema.ts';
import type { Actor, Compose, Creation, Location, Position, SavedAsset } from './schema.ts';
import { courier, courierAsset, courierActions } from './courier.ts';
import { originalArtwork } from './legacy.ts';

type Archive = {
  library?: SavedAsset[];
  world: { creation?: Creation };
  history: { before: { creation?: Creation } }[];
};
const version = (a: { id: string; revision: number }) => a.id + '@' + a.revision;
const unique = (rows: { id: string }[]) => new Set(rows.map((o) => o.id)).size === rows.length;
const projects = (book: Archive) =>
  [book.world, ...book.history.map((h) => h.before)].flatMap((w) => (w.creation ? [w.creation] : []));

export function assetFor(library: SavedAsset[] | undefined, art: Creation, id: string) {
  const pin = art.assets.find((a) => a.id === id);
  const asset = pin && library?.find((row) => row.id === id && row.revision === pin.revision);
  if (!asset) throw Error('缺少作品源稿 ' + id);
  return asset;
}
export const roomOf = (w: World) => w.creation?.places.find((p) => p.id === w.here);
export const inUse = (w: World) => roomOf(w)?.objects.find((o) => o.id === w.using);
export const poseOf = (w: World) =>
  inUse(w)?.use?.position ?? roomOf(w)?.spawn ?? ([0, 0, 0] as [number, number, number]);

// Contact positions are stored in world space. Keep the same local anchor
// when the user edits an instance without reauthoring its interaction.
export function reposition(actor: Actor, position: Position, yaw_deg: number, scale: number): Actor {
  const next = { ...actor, position, yaw_deg, scale };
  if (!actor.use) return next;
  const use = { ...actor.use };
  const delta = yaw_deg - (actor.yaw_deg ?? 0);
  if (use.yaw_deg !== undefined) use.yaw_deg += delta;
  for (const point of ['position', 'approach'] as const) {
    const at = use[point];
    if (!at) continue;
    const angle = (delta * Math.PI) / 180;
    const factor = scale / (actor.scale ?? 1);
    const [x, y, z] = at.map((v, i) => (v - actor.position[i]) * factor);
    use[point] = [
      position[0] + x * Math.cos(angle) - y * Math.sin(angle),
      position[1] + x * Math.sin(angle) + y * Math.cos(angle),
      position[2] + z,
    ];
  }
  return { ...next, use };
}

function check(art: Creation, library: SavedAsset[] | undefined) {
  if (!unique(art.assets) || !unique(art.places)) throw Error('作品或地点标识重复。');
  const assets = new Map(art.assets.map((a) => [a.id, assetFor(library, art, a.id)]));
  function clip(id: string, action?: string) {
    if (id === courierAsset) {
      if (action && !courierActions.includes(action)) throw Error('小龙女没有这个动作 ' + action);
      return;
    }
    const a = assets.get(id);
    if (!a || !Object.hasOwn(a.source.representations, a.rep)) throw Error('缺少作品或表现形式 ' + id);
    if (action && action !== '__rest' && !Object.hasOwn(a.source.actions ?? {}, action))
      throw Error(id + ' 找不到动作 ' + action);
  }
  if (art.resident.asset !== courierAsset && art.resident.look) throw Error('只有星桥信使可以单独染色。');
  if (art.resident.asset === courierAsset && art.resident.equipment) throw Error('星桥信使不支持这个装备。');
  clip(art.resident.asset, art.resident.action);
  for (const action of Object.values(art.resident.clips ?? {})) clip(art.resident.asset, action);
  const move = art.locomotion;
  for (const mode of ['walk', 'run'] as const) {
    const gait = move?.[mode];
    if (gait || (mode === 'run' && move?.runAt !== undefined))
      clip(art.resident.asset, gait?.clip ?? art.resident.clips?.[mode] ?? mode);
    clip(art.resident.asset, gait?.leftClip);
  }
  if (
    move?.flight?.clip ||
    move?.flight?.enabled ||
    (move?.flyAt !== undefined && move.flight?.enabled !== false)
  )
    clip(art.resident.asset, move.flight?.clip ?? art.resident.clips?.fly ?? 'fly');
  if (move?.jumpAt) clip(art.resident.asset, art.resident.clips?.jump ?? 'jump');
  for (const r of art.behavior?.rules ?? [])
    if ((r.minEnergy ?? 0) > (r.maxEnergy ?? 100)) throw Error('活动规则的精力范围反了。');
  for (const p of art.places) {
    if (!unique(p.objects)) throw Error('同一个地方的物件不能重名。');
    for (const o of p.objects) {
      if (o.id === 'resident' || o.id === 'stand') throw Error('物件标识已保留 ' + o.id);
      if (o.destination && (o.use || o.destination === p.id || !art.places.some((r) => r.id === o.destination)))
        throw Error('请把门指向另一个已有地点，门和家具互动需分开。');
      clip(o.asset, o.action);
      clip(o.asset, o.use?.objectAction);
      clip(art.resident.asset, o.use?.residentAction);
      const u = o.use;
      if (!u) continue;
      if ((u.sequence && u.residentAction) || (u.objectSequence && u.objectAction))
        throw Error(o.name + ' 的同一角色只能设置单个动作或动作序列。');
      for (const id of u.sequence ?? []) clip(art.resident.asset, id);
      for (const id of u.objectSequence ?? []) clip(o.asset, id);
      if (u.camera && p.cameras?.filter((c) => c.id === u.camera).length !== 1)
        throw Error(o.name + ' 的互动镜头需要对应本地点的唯一镜头。');
    }
  }
}

// History shares immutable source versions. An undo must not resolve a name
// against a newer drawing. Only collect versions unreachable from all 21 states.
export function validReferences(book: Archive): boolean {
  try {
    if (new Set(book.library?.map(version)).size !== (book.library?.length ?? 0)) return false;
    for (const art of projects(book)) check(art, book.library);
    return true;
  } catch {
    return false;
  }
}
export function collect(book: Book) {
  if (!book.library) return;
  const keep = new Set(projects(book).flatMap((a) => a.assets.map(version)));
  book.library = book.library.filter((a) => keep.has(version(a)));
  if (!book.library.length) delete book.library;
}

function editRoom(rooms: Location[], patch: NonNullable<Compose['place']>) {
  const { id, objects = [], remove = [], environment, framing, ...fields } = patch;
  const prior = rooms.find((p) => p.id === id);
  if (!prior && (!fields.name || (!rooms.length && id !== 'home')))
    throw Error('请命名新地点，第一处住所的标识为 home。');
  const room: Location = prior ?? { id, name: fields.name!, objects: [] };
  if (!unique(objects) || remove.some((k) => objects.some((o) => o.id === k)))
    throw Error('同一物件只能修改一次。');
  const rows = new Map(room.objects.map((o) => [o.id, o]));
  for (const key of remove) if (!rows.delete(key)) throw Error('无法移除未知物件 ' + key);
  for (const o of objects) rows.set(o.id, o);
  Object.assign(room, fields);
  if (environment !== undefined) room.environment = environment ?? undefined;
  if (framing !== undefined) room.framing = framing ?? undefined;
  room.objects = [...rows.values()];
  if (!prior) rooms.push(room);
  return room;
}

function used(art: Creation) {
  return new Set([art.resident.asset, ...art.places.flatMap((p) => p.objects.map((o) => o.asset))]);
}

// The global resident travels with the user. A location holds arbitrary
// placed instances. Replacing an asset intentionally updates all its instances.
export function compose(next: Book, command: Compose) {
  const w = next.world;
  const initial = w.creation ? undefined : originalArtwork(w);
  const resident = command.resident ?? w.creation?.resident ?? initial?.resident;
  const current = resident ?? courier;
  if (command.look !== undefined && current.asset !== courierAsset) throw Error('请选择当前角色的可编辑源稿。');
  const art: Creation = w.creation ?? { resident: current, style: '', places: initial!.places, assets: [] };
  // A rig swap must not inherit the previous rig's stride or clip names.
  if (command.locomotion !== undefined || art.resident.asset !== current.asset)
    art.locomotion = command.locomotion ?? undefined;
  if (command.behavior !== undefined) art.behavior = command.behavior ?? undefined;
  art.resident =
    command.look === undefined
      ? current
      : { ...current, look: command.look === null ? undefined : { ...current.look, ...command.look } };
  if (command.style !== undefined) art.style = command.style;
  const priorHere = w.here;
  const changes = [...(command.place ? [command.place] : []), ...(command.related ?? [])];
  if (!unique(changes)) throw Error('每个地点只能提交一份修改。');
  if (initial && command.resident) {
    for (const room of initial.places)
      for (const obj of room.objects) if (obj.use) delete obj.use.residentAction;
  }
  for (const row of changes.filter((p) => p.id === 'home')) editRoom(art.places, row);
  for (const row of changes.filter((p) => p.id !== 'home')) editRoom(art.places, row);
  const place = art.places.find((p) => p.id === command.place?.id);
  if (
    !changes.length &&
    !command.resident &&
    !command.assets?.length &&
    command.style === undefined &&
    command.locomotion === undefined &&
    command.behavior === undefined &&
    command.look === undefined
  )
    throw Error('没有提交任何改动。');
  const assets = command.assets ?? [];
  if (!unique(assets)) throw Error('同一源稿只能提交一次。');
  const ids = used(art);
  const pins = new Map(art.assets.map((a) => [a.id, a]));
  const documents = new Map(initial?.assets.map((a) => [a.id, a]));
  for (const a of assets) {
    if (!ids.has(a.id)) throw Error('请放置作品后再提交 ' + a.id);
    documents.set(a.id, a);
  }
  const library = [...(next.library ?? [])];
  for (const asset of documents.values()) {
    if (!ids.has(asset.id)) continue;
    const revision = next.revision;
    pins.set(asset.id, { id: asset.id, revision });
    library.push({ ...asset, revision });
  }
  art.assets = [...pins.values()].filter((a) => ids.has(a.id));
  check(art, library);
  next.library = library;
  const here = place?.id ?? priorHere;
  const using =
    priorHere === here &&
    !command.resident &&
    art.places.find((p) => p.id === here)?.objects.some((o) => o.id === w.using && o.use)
      ? w.using
      : null;
  // Preview and persistence must agree on field order for scene reuse.
  next.world = { creation: creationSchema.parse(art), here, using, items: [], places: [] };
  return place
    ? (priorHere === here ? '布置' : '走进') + place.name
    : command.resident
      ? '你好，' + current.name
      : '更新了世界的设计';
}

export function visit(w: World, to: string) {
  const p = w.creation!.places.find((p) => p.id === to);
  if (!p || w.here === to) throw Error('选一个别的目的地吧。');
  w.here = p.id;
  w.using = null;
  return '来到' + p.name;
}
export function interact(w: World, id: string) {
  if (id === 'stand') {
    w.using = null;
    return '起来走走';
  }
  const object = roomOf(w)?.objects.find((o) => o.id === id);
  if (object?.destination) return visit(w, object.destination);
  if (!object?.use) throw Error('这里找不到可互动的物件 ' + id);
  w.using = id;
  return object.name + ' · ' + object.use.label;
}

export function description(w: World) {
  const art = w.creation!,
    room = roomOf(w);
  return {
    phase: room ? 'living' : 'house',
    mode: 'compose',
    locomotion: art.locomotion,
    behavior: art.behavior,
    style: art.style,
    resident: art.resident,
    here: w.here,
    using: w.using,
    position: poseOf(w),
    assets: art.assets,
    places: art.places.map(({ id, name }) => ({ id, name })),
    place: room && {
      id: room.id,
      name: room.name,
      spawn: room.spawn,
      door: room.door,
      cameras: room.cameras,
      framing: room.framing,
      objects: room.objects,
    },
  };
}
// A portable design carries no journal, grant, session or undo history.
export function exportProject(book: Book): Compose {
  const art = book.world.creation!;
  const assets = art.assets.map((pin) => {
    const { revision, ...doc } = assetFor(book.library, art, pin.id);
    return doc;
  });
  return {
    op: 'compose',
    locomotion: art.locomotion,
    behavior: art.behavior,
    style: art.style,
    resident: art.resident,
    place: roomOf(book.world),
    related: art.places.filter((p) => p.id !== book.world.here),
    assets,
  };
}
