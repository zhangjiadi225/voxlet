import { invoke, isTauri } from '@tauri-apps/api/core';
import type { World } from '../world/schema.ts';
import type { Creation, Position } from './schema.ts';
import { actions } from '../art/visitor/actions.ts';

// A reserved reference resolves to the shipped model. Never duplicate its
// geometry, private installation profile or motions into world publications.
export const courierAsset = '@starbridge';
export const courier: Creation['resident'] = {
  asset: courierAsset,
  name: '小龙女',
  action: 'idle',
  clips: { happy: 'celebrate', quiet: 'cuddle', talk: 'reach' },
};
export const hasCourier = (w: World) =>
  !w.resident && (!w.creation || w.creation.resident.asset === courierAsset);
export const profileFor = (world: World, id: string) => (hasCourier(world) ? 'lamplighter' : 'resident.' + id);
export const courierClip = (id: string) => (id === 'hover' ? 'fly' : id === 'return' ? 'idle' : id);
export const courierActions = Object.keys(actions);
export const roomHeight = 24;
export const roomScale = (scale = 1) => (scale * roomHeight) / 382;

// The mesh bind origin includes the length of the tail. Anchor her boots
// to the room's contact point, including when she faces a different way.
export function anchor(p: Position, scale: number, yaw: number): Position {
  const offset = ((254.5 * 382) / 1005) * scale;
  return [p[0] - Math.sin(yaw) * offset, p[1] + Math.cos(yaw) * offset, p[2]];
}
export type Look = Creation['resident']['look'];
export async function mountCourier(bytes: Uint8Array, look?: Look) {
  if (!isTauri()) throw Error('请在桌面应用中预览星桥信使。');
  const colors = [look?.coat, look?.braids, look?.wings].map(
    (c) =>
      c
        ?.slice(1)
        .match(/../g)
        ?.map((v) => parseInt(v, 16)) ?? null
  );
  const data = await invoke<ArrayBuffer>('mount_courier', bytes, {
    headers: { 'x-voxlet-colors': JSON.stringify(colors) },
  });
  return new Uint8Array(data);
}
