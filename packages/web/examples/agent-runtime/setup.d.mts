import type { VoxletActorObservation } from '@voxlet/protocol';

export const RELAY_PREFIX: 'relay-v1-';
export const TURN: 'turn';
export const RELEASE: 400;
export const ARRIVE: 640;
export const RELAY_ACTORS: readonly ['hero_sprite', 'relay-right'];
export function relaySetup(actors: readonly VoxletActorObservation[]): string[];
