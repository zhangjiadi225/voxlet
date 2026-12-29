// Versioned, host-owned setup shared by the example and Studio. Preserve
// packet order and property order for existing relay-v1 recordings.
export const RELAY_PREFIX = 'relay-v1-';
export const TURN = 'turn';
export const RELEASE = 400;
export const ARRIVE = 640;
export const RELAY_ACTORS = ['hero_sprite', 'relay-right'];

export function relaySetup(actors) {
  const [left, right] = RELAY_ACTORS;
  const template = actors[0];
  if (actors.length !== 1 || template.id !== left || !template.controllable ||
      !template.clips?.includes(TURN) || !template.bones?.includes('sprite_body')) {
    throw Error('Expected the original VoxBot relay sprite');
  }
  // Hold each authored drawing through the cut. Placement still eases over 480 ms.
  return [
    { cmd: 'setPaused', paused: true },
    { cmd: 'setTransitionConfig', clip_morph: false, subframe_smooth: false,
      duration_ms: 480, p1x: 0.22, p1y: 1, p2x: 0.36, p2y: 1, arc_strength: 0 },
    { cmd: 'setCamera', target: [0, 0, 13], yaw_rad: 0, pitch_rad: 0.28, ortho_height_voxels: 40 },
    { cmd: 'setRenderStyle', transparent_bg: true, sprite_lighting: 0, parallax_strength: 0, dof_strength: 0 },
    { cmd: 'setActorTransform', actor_id: left, position: [-20, 0, 0], yaw: 0 },
    { cmd: 'spawnActor', template_id: left, actor_id: right, position: [16, 0, 0], yaw: 0 },
    ...RELAY_ACTORS.map(actor_id => ({ cmd: 'setClipMarkers', actor_id, clip_id: TURN, markers: [
      { name: 'release', time_ms: RELEASE }, { name: 'arrival', time_ms: ARRIVE },
    ] })),
  ].map(packet => JSON.stringify(packet));
}
