import { projectWorld, type VoxletObservedFrame, type VoxletStageHandle } from '@voxlet/web';
import type { Director } from './director.ts';
import { height, overscan } from './pace.ts';
import { sleepDescent } from './timing.ts';
import { present } from './webkit.ts';
import { clamp, grounded, type Point } from './travel.ts';

const actor = 'baked_mesh';
// The source is 1005 drawing units tall. bake-mesh reserves one voxel of
// padding on either side, with the bind origin offset by the tail.
const unit = 382 / 1005;
export const view = [840, 840] as const;

export function configure(stage: VoxletStageHandle) {
  stage.setRenderLoopPaused(true);
  stage.sendPackets([
    {
      cmd: 'setRenderStyle',
      transparent_bg: true,
      sprite_lighting: 0,
      parallax_strength: 0,
      dof_strength: 0,
    },
    { cmd: 'setSurfelStyle', outline: false, lod_bias: 1, use_compute_skin: true },
    { cmd: 'setSecondaryMotion', enabled: false, breathing_amp: 0, sway_amp: 0 },
    {
      cmd: 'setCamera',
      target: [0, -254.5 * unit, 506 * unit],
      yaw_rad: 0,
      pitch_rad: 0.054,
      ortho_height_voxels: height * overscan * unit,
    },
    { cmd: 'seekActorTimeMs', actor_id: actor, clip_id: 'idle', time_ms: 0 },
  ]);
}

export function motion(d: Director, tap: boolean) {
  if (d.carrying || d.dropping) return d.visibleClip;
  if (d.clip === 'idle' && tap) return 'pat';
  if (d.clip === 'sleep' && d.time >= sleepDescent) return 'dream';
  if (d.clip === 'hover') return 'fly';
  if (d.left && grounded(d.clip)) return d.clip + '_left';
  return d.clip;
}

// The native engine blends the previous local joint transforms with the
// destination clip. Seeks are reserved for still frames and a matched reversal.
export class Courier {
  private current = '';
  private sequence = -1;
  private look = '';
  private weight = 0;

  draw(
    player: VoxletStageHandle,
    d: Director,
    dt: number,
    tap: boolean,
    focus: Point | null,
    still: boolean
  ) {
    const clip = motion(d, tap);
    if (still) {
      player.sendPacket({
        cmd: 'seekActorTimeMs',
        actor_id: actor,
        clip_id: clip,
        time_ms: Math.round(d.time),
      });
      this.current = '';
    } else if (this.current !== clip || d.sequence !== this.sequence) {
      // The reversed wake track shares poses with the descent. Start at
      // the matching point when the visitor is called midway through it.
      if (clip === 'wake' && d.wakeOffset) {
        player.sendPacket({ cmd: 'seekActorTimeMs', actor_id: actor, clip_id: clip, time_ms: d.wakeOffset });
      } else {
        player.sendPackets([
          {
            cmd: 'setTransitionConfig',
            p1x: 0.34,
            p1y: 0,
            p2x: 0.45,
            p2y: 1,
            duration_ms: clip === 'carry' ? 180 : clip === 'wake' || this.current === 'dream' ? 420 : 270,
            subframe_smooth: true,
            clip_morph: true,
            arc_strength: 0,
          },
          { cmd: 'playActorClip', actor_id: actor, clip_id: clip },
        ]);
      }
      this.current = clip;
      this.sequence = d.sequence;
      // First tick of a new itinerary is at zero, even after an interruption.
      dt = 0;
    }
    const gaze = !still && focus && clip === 'idle' ? focus : null;
    if (gaze || this.weight) {
      const key = !gaze
        ? ''
        : Math.abs(gaze.x) > Math.abs(gaze.y)
          ? gaze.x > 0
            ? 'right'
            : 'left'
          : gaze.y > 0
            ? 'down'
            : 'up';
      if (!this.weight) this.look = key;
      const target = gaze && key === this.look ? clamp(Math.hypot(gaze.x, gaze.y)) : 0;
      this.weight = still ? 0 : this.weight + clamp(target - this.weight, -dt / 140, dt / 195);
      player.sendPacket({
        cmd: 'setActorPoseLayer',
        actor_id: actor,
        layer: this.weight
          ? { root_bone_id: 'head', clip_id: 'look_' + this.look, weight: this.weight }
          : null,
      });
    }
    const frame = present(() => player.stepObserved(dt));
    return frame && landmarks(frame);
  }
}

function landmarks(frame: VoxletObservedFrame) {
  const bones = frame.actors.find((item) => item.id === actor)?.bones;
  if (!bones?.length) throw Error('Starbridge skeleton not found');
  // Match local CSS coordinates even when the wing canvas extends beyond
  // the hit area. Use the submitted pose, including ongoing transitions.
  function at(id: string) {
    const bone = bones?.find((b) => b.id === id);
    const uv = bone && projectWorld(frame, bone.position);
    if (!uv) throw Error('Starbridge landmark unavailable: ' + id);
    return { x: 500 + (uv[0] - 0.5) * 1000 * overscan, y: 500 + (uv[1] - 0.5) * 1000 * overscan };
  }
  const lamp = at('lamp');
  lamp.y += 105;
  return {
    face: at('lids'),
    hip: at('hips'),
    shoulder: at('chest'),
    hand: at('hand.R'),
    lamp,
    left: at('boot.L'),
    right: at('boot.R'),
  };
}
export type Landmarks = ReturnType<typeof landmarks>;
