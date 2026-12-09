import type {
  ActorRigSpec,
  CharacterSpec,
  EvaluatedFrame,
  EvaluatedPartFrame,
  MotionClip,
  Pose,
  Transform3D,
} from '../types.js';
import { REST_POSE } from '../types.js';
import {
  angleDiff,
  applyEasing,
  blendPose,
  blendTransform3D,
  clonePose,
  cloneTransform3D,
  lerp,
  wrapAngle,
} from './math.js';
import { evaluateClip } from './evaluator.js';

export interface ControllerSampleOptions {
  nowMs?: number;
  reduceMotion?: boolean;
  customYawOffset?: number;
  autoTurntable?: boolean;
  speedScale?: number;
  ampScale?: number;
  overrideClip?: MotionClip | null;
  /** Clip-local elapsed time in ms (ignores stateEnterMs & speedScale when scrubbing). */
  overrideElapsedMs?: number;
}

export function createRestClip(id = 'rest'): MotionClip {
  return {
    id,
    name: id,
    mode: 'hold',
    durationMs: 1000,
    blendInMs: 120,
    blendOutMs: 120,
    keyframes: [{ t: 0, ...REST_POSE }],
    reduceMotionPose: { ...REST_POSE },
  };
}

interface PartBlendSnapshot {
  tr: Transform3D;
  limbJoints?: EvaluatedPartFrame['limbJoints'];
}

function lerpVec3(
  a: [number, number, number],
  b: [number, number, number],
  t: number
): [number, number, number] {
  return [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t)];
}

function cloneLimbJoints(
  joints?: EvaluatedPartFrame['limbJoints']
): EvaluatedPartFrame['limbJoints'] | undefined {
  if (!joints) return undefined;
  return {
    root: [...joints.root],
    mid: joints.mid ? [...joints.mid] : undefined,
    end: [...joints.end],
    samplesPerSegment: joints.samplesPerSegment,
    flatSlices: joints.flatSlices,
  };
}

function isCharacterSpec(target: CharacterSpec | ActorRigSpec): target is CharacterSpec {
  return 'views' in target;
}

export class VoxletActorController {
  private stateId = 'rest';
  private stateEnterMs = 0;
  private commandQueue: string[] = [];
  private activeCommandId: string | null = null;
  private commandStartMs = 0;

  private lastLivePose: Pose = clonePose(REST_POSE);
  private blendFromPose: Pose | null = null;
  private lastLiveParts: Map<string, PartBlendSnapshot> | null = null;
  private blendFromParts: Map<string, PartBlendSnapshot> | null = null;
  private blendUnwrappedTargetYaw: number | null = null;
  private blendStartMs = 0;
  private blendDurationMs = 0;
  private lastSampleMs = 0;
  private lastClipId: string | null = null;
  private lastNormT: number | undefined = undefined;

  private character: CharacterSpec | null = null;
  private rig: ActorRigSpec | null = null;
  private globalClips: Record<string, MotionClip>;

  constructor(
    actor: CharacterSpec | ActorRigSpec | null = null,
    initialState = 'rest',
    globalClips: Record<string, MotionClip> = {},
    nowMs = 0
  ) {
    if (actor) {
      if (isCharacterSpec(actor)) {
        this.character = actor;
      } else {
        this.rig = actor;
      }
    }
    this.globalClips = globalClips;
    this.stateId = initialState;
    this.stateEnterMs = nowMs;
    this.lastSampleMs = nowMs;
  }

  public setCharacter(character: CharacterSpec | null): void {
    this.character = character;
    this.rig = null;
  }

  public setRig(rig: ActorRigSpec | null): void {
    this.rig = rig;
    this.character = null;
  }

  public setGlobalClips(clips: Record<string, MotionClip>): void {
    this.globalClips = clips;
  }

  public getState(): string {
    return this.stateId;
  }

  private getStateOverrides(): Record<string, string> | undefined {
    return this.rig?.stateMap ?? this.character?.stateOverrides;
  }

  private getCustomClips(): Record<string, MotionClip> | undefined {
    return this.rig?.clips ?? this.character?.customClips;
  }

  public getActiveClipId(): string {
    if (this.activeCommandId) return this.activeCommandId;
    return this.getStateOverrides()?.[this.stateId] ?? this.stateId;
  }

  public resolveClip(clipOrStateId: string): MotionClip {
    const mappedId = this.getStateOverrides()?.[clipOrStateId] ?? clipOrStateId;
    const custom = this.getCustomClips();
    return (
      custom?.[clipOrStateId] ??
      custom?.[mappedId] ??
      this.globalClips[mappedId] ??
      this.globalClips[clipOrStateId] ??
      createRestClip(clipOrStateId)
    );
  }

  private captureBlendOrigin(nowMs: number, blendInMs: number): void {
    this.blendFromPose = clonePose(this.lastLivePose);
    this.blendFromParts = this.lastLiveParts
      ? new Map(
          Array.from(this.lastLiveParts.entries()).map(([id, snap]) => [
            id,
            {
              tr: cloneTransform3D(snap.tr),
              limbJoints: cloneLimbJoints(snap.limbJoints),
            },
          ])
        )
      : null;
    this.blendUnwrappedTargetYaw = null;
    this.blendStartMs = nowMs;
    this.blendDurationMs = Math.max(120, blendInMs);
  }

  private recordLastLiveParts(frame: EvaluatedFrame): void {
    if (frame.parts && frame.parts.length > 0) {
      const nextMap = new Map<string, PartBlendSnapshot>();
      for (const p of frame.parts) {
        nextMap.set(p.partId, {
          tr: cloneTransform3D(p.worldTransform),
          limbJoints: cloneLimbJoints(p.limbJoints),
        });
      }
      this.lastLiveParts = nextMap;
    } else {
      this.lastLiveParts = null;
    }
  }

  public setState(nextState: string, nowMs = this.lastSampleMs): void {
    if (this.stateId === nextState && !this.activeCommandId) return;
    this.stateId = nextState;
    this.stateEnterMs = nowMs;

    if (!this.activeCommandId) {
      const targetClip = this.resolveClip(nextState);
      this.captureBlendOrigin(nowMs, targetClip.blendInMs);
      this.lastNormT = undefined;
    }
  }

  public dispatch(commandId: string, nowMs = this.lastSampleMs): void {
    const cmdClip = this.resolveClip(commandId);
    this.activeCommandId = commandId;
    this.commandQueue = [];
    this.commandStartMs = nowMs;
    this.lastNormT = undefined;
    this.captureBlendOrigin(nowMs, cmdClip.blendInMs);
  }

  public runSequence(commandIds: string[], nowMs = this.lastSampleMs): void {
    if (commandIds.length === 0) return;
    const [first, ...rest] = commandIds;
    this.dispatch(first, nowMs);
    this.commandQueue = [...rest];
  }

  public clearCommands(nowMs = this.lastSampleMs): void {
    if (!this.activeCommandId && this.commandQueue.length === 0) return;
    const targetClip = this.resolveClip(this.stateId);
    this.activeCommandId = null;
    this.commandQueue = [];
    this.lastNormT = undefined;
    this.captureBlendOrigin(nowMs, targetClip.blendOutMs);
  }

  public sample(opts: ControllerSampleOptions = {}): EvaluatedFrame {
    const nowMs = opts.nowMs ?? this.lastSampleMs;
    const speedScale = opts.speedScale ?? 1;
    this.lastSampleMs = nowMs;

    if (opts.overrideClip) {
      const hasOverrideElapsed = opts.overrideElapsedMs !== undefined;
      const elapsed = hasOverrideElapsed
        ? Math.max(0, opts.overrideElapsedMs!)
        : Math.max(0, nowMs - this.stateEnterMs);
      const prevT = this.lastClipId === opts.overrideClip.id ? this.lastNormT : undefined;
      const frame = evaluateClip(opts.overrideClip, elapsed, {
        reduceMotion: opts.reduceMotion,
        customYawOffset: opts.customYawOffset,
        autoTurntable: opts.autoTurntable,
        speedScale: hasOverrideElapsed ? 1 : speedScale,
        ampScale: opts.ampScale,
        isCommandActive: opts.overrideClip.mode === 'once' || opts.overrideClip.mode === 'hold',
        rig: this.rig ?? undefined,
        prevNormT: prevT,
      });
      this.lastClipId = opts.overrideClip.id;
      this.lastNormT = frame.clipProgress;
      this.lastLivePose = clonePose(frame.pose);
      this.recordLastLiveParts(frame);
      return frame;
    }

    // Advance active one-shot command queue cleanly ('hold' stays on final frame until cleared/replaced)
    if (this.activeCommandId) {
      const cmdClip = this.resolveClip(this.activeCommandId);
      const elapsed = (nowMs - this.commandStartMs) * speedScale;
      if (cmdClip.mode === 'once' && elapsed >= cmdClip.durationMs) {
        this.captureBlendOrigin(nowMs, cmdClip.blendOutMs);
        this.lastNormT = undefined;
        if (this.commandQueue.length > 0) {
          this.activeCommandId = this.commandQueue.shift()!;
          this.commandStartMs = nowMs;
        } else {
          this.activeCommandId = null;
        }
      }
    }

    const isCommandActive = this.activeCommandId !== null;
    const activeClip = isCommandActive
      ? this.resolveClip(this.activeCommandId!)
      : this.resolveClip(this.stateId);
    const clipStartMs = isCommandActive ? this.commandStartMs : this.stateEnterMs;
    const hasOverrideElapsed = opts.overrideElapsedMs !== undefined;
    const elapsedMs = hasOverrideElapsed
      ? Math.max(0, opts.overrideElapsedMs!)
      : Math.max(0, nowMs - clipStartMs);

    const prevT = this.lastClipId === activeClip.id ? this.lastNormT : undefined;
    const frame = evaluateClip(activeClip, elapsedMs, {
      reduceMotion: opts.reduceMotion,
      customYawOffset: opts.customYawOffset,
      autoTurntable: opts.autoTurntable,
      speedScale: hasOverrideElapsed ? 1 : speedScale,
      ampScale: opts.ampScale,
      isCommandActive,
      rig: this.rig ?? undefined,
      prevNormT: prevT,
    });
    this.lastClipId = activeClip.id;
    this.lastNormT = frame.clipProgress;

    if (this.blendFromPose && !opts.reduceMotion && this.blendDurationMs > 0) {
      const rawBlend = (nowMs - this.blendStartMs) / this.blendDurationMs;
      if (rawBlend < 1) {
        const eased = applyEasing('easeInOutSine', rawBlend);
        const targetRawYaw = frame.pose.yaw;
        if (this.blendUnwrappedTargetYaw === null) {
          this.blendUnwrappedTargetYaw =
            this.blendFromPose.yaw + angleDiff(this.blendFromPose.yaw, targetRawYaw);
        } else {
          this.blendUnwrappedTargetYaw += angleDiff(this.blendUnwrappedTargetYaw, targetRawYaw);
        }
        frame.pose = blendPose(this.blendFromPose, frame.pose, eased);
        frame.pose.yaw = wrapAngle(
          lerp(this.blendFromPose.yaw, this.blendUnwrappedTargetYaw, eased)
        );
        if (frame.parts && this.blendFromParts) {
          for (const part of frame.parts) {
            const fromSnap = this.blendFromParts.get(part.partId);
            if (fromSnap) {
              part.worldTransform = blendTransform3D(fromSnap.tr, part.worldTransform, eased);
              if (fromSnap.limbJoints && part.limbJoints) {
                part.limbJoints = {
                  ...part.limbJoints,
                  root: lerpVec3(fromSnap.limbJoints.root, part.limbJoints.root, eased),
                  end: lerpVec3(fromSnap.limbJoints.end, part.limbJoints.end, eased),
                  mid:
                    fromSnap.limbJoints.mid && part.limbJoints.mid
                      ? lerpVec3(fromSnap.limbJoints.mid, part.limbJoints.mid, eased)
                      : part.limbJoints.mid,
                };
              }
            }
          }
        }
        frame.isBlending = true;
        frame.needsContinuousFrame = true;
      } else {
        this.blendFromPose = null;
        this.blendFromParts = null;
        this.blendUnwrappedTargetYaw = null;
      }
    }

    this.lastLivePose = clonePose(frame.pose);
    this.recordLastLiveParts(frame);
    return frame;
  }
}
