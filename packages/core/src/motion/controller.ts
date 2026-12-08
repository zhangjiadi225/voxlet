import type { CharacterSpec, EvaluatedFrame, MotionClip, Pose } from '../types.js';
import { REST_POSE } from '../types.js';
import { angleDiff, applyEasing, blendPose, clonePose, lerp, wrapAngle } from './math.js';
import { evaluateClip } from './evaluator.js';
import { UNIVERSAL_CLIPS } from './universalClips.js';

export interface ControllerSampleOptions {
  nowMs?: number;
  reduceMotion?: boolean;
  customYawOffset?: number;
  autoTurntable?: boolean;
  speedScale?: number;
  ampScale?: number;
  overrideClip?: MotionClip | null;
}

export class VoxletActorController {
  private stateId = 'idle';
  private stateEnterMs = 0;
  private commandQueue: string[] = [];
  private activeCommandId: string | null = null;
  private commandStartMs = 0;

  private lastLivePose: Pose = clonePose(REST_POSE);
  private blendFromPose: Pose | null = null;
  private blendUnwrappedTargetYaw: number | null = null;
  private blendStartMs = 0;
  private blendDurationMs = 0;
  private lastSampleMs = 0;

  private character: CharacterSpec;
  private globalClips: Record<string, MotionClip>;

  constructor(
    character: CharacterSpec,
    initialState = 'idle',
    globalClips: Record<string, MotionClip> = UNIVERSAL_CLIPS,
    nowMs = 0
  ) {
    this.character = character;
    this.globalClips = globalClips;
    this.stateId = initialState;
    this.stateEnterMs = nowMs;
    this.lastSampleMs = nowMs;
  }

  public setCharacter(character: CharacterSpec): void {
    this.character = character;
  }

  public getState(): string {
    return this.stateId;
  }

  public getActiveClipId(): string {
    if (this.activeCommandId) return this.activeCommandId;
    return this.character.stateOverrides?.[this.stateId] ?? this.stateId;
  }

  public resolveClip(clipOrStateId: string): MotionClip {
    const mappedId = this.character.stateOverrides?.[clipOrStateId] ?? clipOrStateId;
    return (
      this.character.customClips?.[clipOrStateId] ??
      this.character.customClips?.[mappedId] ??
      this.globalClips[mappedId] ??
      this.globalClips[clipOrStateId] ??
      UNIVERSAL_CLIPS.idle
    );
  }

  private captureBlendOrigin(nowMs: number, blendInMs: number): void {
    this.blendFromPose = clonePose(this.lastLivePose);
    this.blendUnwrappedTargetYaw = null;
    this.blendStartMs = nowMs;
    this.blendDurationMs = Math.max(120, blendInMs);
  }

  public setState(nextState: string, nowMs = this.lastSampleMs): void {
    if (this.stateId === nextState && !this.activeCommandId) return;
    const prevState = this.stateId;
    this.stateId = nextState;
    this.stateEnterMs = nowMs;

    if (nextState === 'completed-unread' && prevState !== 'completed-unread') {
      // Optionally fire quick celebratory sequence when transitioning into completed-unread?
      // The state's own clip provides immediate shockwave + confetti + bounce cleanly blended.
    }

    if (!this.activeCommandId) {
      const targetClip = this.resolveClip(nextState);
      this.captureBlendOrigin(nowMs, targetClip.blendInMs);
    }
  }

  public dispatch(commandId: string, nowMs = this.lastSampleMs): void {
    const cmdClip = this.resolveClip(commandId);
    this.activeCommandId = commandId;
    this.commandQueue = [];
    this.commandStartMs = nowMs;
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
    this.captureBlendOrigin(nowMs, targetClip.blendOutMs);
  }

  public sample(opts: ControllerSampleOptions = {}): EvaluatedFrame {
    const nowMs = opts.nowMs ?? this.lastSampleMs;
    const speedScale = opts.speedScale ?? 1;
    this.lastSampleMs = nowMs;

    if (opts.overrideClip) {
      const elapsed = Math.max(0, nowMs - this.stateEnterMs);
      const frame = evaluateClip(opts.overrideClip, elapsed, {
        reduceMotion: opts.reduceMotion,
        customYawOffset: opts.customYawOffset,
        autoTurntable: opts.autoTurntable,
        speedScale,
        ampScale: opts.ampScale,
        isCommandActive: opts.overrideClip.mode === 'once',
      });
      this.lastLivePose = clonePose(frame.pose);
      return frame;
    }

    // Advance active one-shot command queue cleanly
    if (this.activeCommandId) {
      const cmdClip = this.resolveClip(this.activeCommandId);
      const elapsed = (nowMs - this.commandStartMs) * speedScale;
      if (cmdClip.mode === 'once' && elapsed >= cmdClip.durationMs) {
        this.captureBlendOrigin(nowMs, cmdClip.blendOutMs);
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
    const elapsedMs = Math.max(0, nowMs - clipStartMs);

    const frame = evaluateClip(activeClip, elapsedMs, {
      reduceMotion: opts.reduceMotion,
      customYawOffset: opts.customYawOffset,
      autoTurntable: opts.autoTurntable,
      speedScale,
      ampScale: opts.ampScale,
      isCommandActive,
    });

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
        frame.isBlending = true;
        frame.needsContinuousFrame = true;
      } else {
        this.blendFromPose = null;
        this.blendUnwrappedTargetYaw = null;
      }
    }

    this.lastLivePose = clonePose(frame.pose);
    return frame;
  }
}
