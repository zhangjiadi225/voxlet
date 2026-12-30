import type { VoxletCamera } from '@voxlet/web';

// All three views and the articulated figures share the drawing's registration.
// Positive Y recedes into the stage. The bank passes through row 764 at Y=0.
type Point = VoxletCamera['target'];
export function onBank(u: number, v: number, depth = 0): Point {
  return [(u - 887) / 10, depth, ((764 - v) / 10 - depth * Math.sin(.115)) / Math.cos(.115)];
}

export const qingqiuCamera: VoxletCamera = {
  target: onBank(887, 443.5), yaw_rad: 0, pitch_rad: .115, ortho_height_voxels: 102,
};
export const cubCamera: VoxletCamera = {
  target: onBank(328, 616, -2), yaw_rad: .07, pitch_rad: .119, ortho_height_voxels: 42,
};
export const adultCamera: VoxletCamera = {
  target: onBank(1069, 409), yaw_rad: -.108, pitch_rad: .132, ortho_height_voxels: 91,
};

export const foxTargets: Record<string, [Point, number][]> = {
  cub: [[onBank(361, 574, -6), 10], [onBank(352, 698), 8], [onBank(231, 662), 9], [onBank(473, 625), 5]],
  guardian: [[onBank(695, 436, -10), 14], [onBank(852, 486), 15], [onBank(1110, 430), 13],
    [onBank(880, 217, 13), 15], [onBank(1273, 239, 11), 21], [onBank(1442, 487), 23],
    [onBank(636, 706, -8), 9], [onBank(849, 680, 4), 9], [onBank(1285, 685, -5), 10],
    [onBank(559, 250, 8), 13], [onBank(733, 128, 10), 13], [onBank(1260, 106, 6), 13],
    [onBank(1568, 356, 8), 13], [onBank(1570, 620, 2), 11], [onBank(1572, 500, 11), 13]],
};

// Expose the crown first. Hold the low brush behind the ear until both
// neighbouring plumes have uncurled. The ignition cues use the same order.
export const plumeStart = [.18,.113,.43,.09,.039,.157,.234,.298,.39];
