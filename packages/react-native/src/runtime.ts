import {
  supportsVoxletExport,
  decodeVoxletControl,
  decodeVoxletLiveLayerPick,
  encodeVoxletCommand,
  validVoxletPickPoint,
  type VoxletEffectCommand,
  type VoxletEffectRequest,
  type VoxletEffectResult,
  type VoxletAgentPacket,
  type VoxletActionCheck,
  type VoxletActionResult,
  type VoxletControlRequest,
  type VoxletObservation,
  type VoxletObservationOptions,
  type VoxletInspectionRequest,
  type VoxletLiveLayerPick,
  type VoxletLiveLayerPickRequest,
  type VoxletPoseResult,
  type VoxletRuntimeCapabilities,
  type VoxletTake,
  type VoxletTakeResult,
  type VoxletViewPoseRequest,
} from '@voxlet/protocol';

/** Methods resolve against this mounted renderer, never a global "last active" view. */
export interface VoxletViewHandle {
  getRuntimeCapabilities(): Promise<VoxletRuntimeCapabilities>;
  /** Submitted live drawing at the time of native inspection. Top left is (-1, +1). */
  pickLiveLayerAt(ndcX: number, ndcY: number): Promise<VoxletLiveLayerPick>;
  sendEffectCommand(command: VoxletEffectCommand): Promise<VoxletEffectResult>;
  observeActors(options?: VoxletObservationOptions): Promise<VoxletObservation>;
  checkActions(cursor: string, packets: VoxletAgentPacket[]): Promise<VoxletActionCheck>;
  act(cursor: string, packets: VoxletAgentPacket[]): Promise<VoxletActionResult>;
  getActorPose(actorId: string, surfaceId?: string): Promise<VoxletPoseResult>;
  /** Omit view to inspect this frame's actual camera. */
  getActorPoseForView(actorId: string, surfaceId?: string, view?: VoxletViewPoseRequest): Promise<VoxletPoseResult>;
  captureTake(actorId: string, surfaceId?: string): Promise<VoxletTakeResult>;
  replayTake(actorId: string, take: VoxletTake, surfaceId?: string): Promise<VoxletTakeResult>;
}

export interface NativeInspectionView {
  inspectJson?(bundleUri: string, reloadKey: string, request: string): Promise<string>;
}

export function readCapabilities(raw?: string): VoxletRuntimeCapabilities {
  let caps: VoxletRuntimeCapabilities | undefined;
  try {
    const value = raw && JSON.parse(raw);
    if (value && value.ok !== false && typeof value.poseReadback === 'boolean') caps = value;
  } catch {
    // Older or incompatible binaries must explicitly opt in before export.
  }
  return {
    runtimeActors: caps?.runtimeActors === true,
    actorControl: caps?.actorControl === true,
    actorPoseLayers: caps?.actorPoseLayers === true,
    actorJointSprings: caps?.actorJointSprings === true,
    sessionEdits: caps?.sessionEdits === true,
    layerMasks: caps?.layerMasks === true,
    layerBend: caps?.layerBend === true,
    liveLayerPicking: caps?.liveLayerPicking === true,
    animationEvents: caps?.animationEvents === true,
    effectTimeline: caps?.effectTimeline === true,
    rigDrivers: caps?.rigDrivers === true,
    sparseMorph: caps?.sparseMorph === true,
    discreteAppearance: caps?.discreteAppearance === true,
    poseReadback: caps?.poseReadback === true,
    viewPoseReadback: caps?.viewPoseReadback === true,
    captureTake: caps?.captureTake === true,
    replayTake: caps?.replayTake === true,
    rigDriverExport: supportsVoxletExport(caps, 'rigDrivers'),
    sparseMorphExport: supportsVoxletExport(caps, 'sparseMorph'),
    bridgeNote: caps ? caps.bridgeNote : 'Native inspection unavailable',
  };
}

type Selection = { readonly current: NativeInspectionView | null };
type Inspection = Exclude<VoxletInspectionRequest, { op: 'capabilities' }>;

export function createViewHandle(
  selection: Selection, uri: string, key: string, installed?: Pick<VoxletRuntimeCapabilities, 'liveLayerPicking'>
): VoxletViewHandle {
  const send = async (request: VoxletInspectionRequest | VoxletControlRequest | VoxletEffectRequest | VoxletLiveLayerPickRequest) => {
    const view = selection.current;
    if (!view) return { reason: 'noScene' } as const;
    if (!view.inspectJson) return { reason: 'unsupported' } as const;
    try {
      const encoded = request.op === 'act' || request.op === 'checkActions' || request.op === 'effect' || request.op === 'observeActors'
        ? encodeVoxletCommand(request) : JSON.stringify(request);
      const raw = await view.inspectJson(uri, key, encoded);
      if (selection.current !== view) return { reason: 'staleSample' } as const;
      return { raw };
    } catch {
      return { reason: selection.current === view ? 'invalidResponse' : 'staleSample' } as const;
    }
  };

  const inspect = async (request: Inspection) => {
    if (request.op === 'replayTake' && request.take.actorId !== undefined &&
        request.take.actorId !== request.actorId) {
      return { ok: false, reason: 'staleSample' };
    }
    const { raw, reason } = await send(request);
    if (reason) return { ok: false, reason } as const;
    try {
      const result = JSON.parse(raw);
      if (result?.ok === false && typeof result.reason === 'string') return result;
      const isTake = request.op === 'captureTake' || request.op === 'replayTake';
      const pose = isTake ? result?.pose : result;
      if (result?.ok !== true || pose?.ok !== true ||
          !Number.isSafeInteger(pose.loadGeneration) || !Number.isSafeInteger(pose.sampleId) ||
          !Number.isFinite(pose.sampledTimeMs) ||
          (isTake && (!result.take?.camera || !Number.isFinite(result.take.timeMs) ||
            typeof result.take.clip !== 'string' || !result.take.overrides))) {
        return { ok: false, reason: 'invalidResponse' };
      }
      const view = request.op === 'actorPoseForView' ? request.view : undefined;
      if (pose.actorId !== request.actorId || pose.surfaceId !== request.surfaceId ||
          (request.op === 'actorPoseForView' && pose.scope !== 'view') ||
          (view && (pose.viewId !== view.view_id || pose.cameraVersion !== view.camera_version)) ||
          (isTake && result.take.actorId !== undefined && result.take.actorId !== request.actorId)) {
        return { ok: false, reason: 'staleSample' };
      }
      return result;
    } catch {
      return { ok: false, reason: 'invalidResponse' };
    }
  };

  return {
    async pickLiveLayerAt(ndcX, ndcY) {
      if (installed && !installed.liveLayerPicking) return { ok: false, reason: 'unavailable' };
      const view = selection.current;
      if (!view) return { ok: false, reason: 'noScene' };
      if (!validVoxletPickPoint(ndcX, ndcY)) return { ok: false, reason: 'invalidPoint' };
      const { raw, reason } = await send({ op: 'pickLiveLayerAt', ndcX, ndcY });
      if (selection.current !== view) return { ok: false, reason: 'staleSample' };
      if (reason) return { ok: false, reason: reason === 'unsupported' ? 'unavailable' : reason };
      return decodeVoxletLiveLayerPick(raw);
    },
    async sendEffectCommand(command) {
      const { raw, reason } = await send({ op: 'effect', command });
      if (reason) return { ok: false, reason };
      try {
        const reply = JSON.parse(raw);
        if (reply?.ok === true || (reply?.ok === false && typeof reply.reason === 'string')) return reply;
      } catch { /* malformed native result */ }
      return { ok: false, reason: 'invalidResponse' };
    },
    async observeActors(options = {}) {
      const ids = options.actorIds?.slice();
      const near = options.near && { ...options.near };
      const { raw, reason } = await send({ ...options, op: 'observeActors' });
      if (reason) return { ok: false, reason };
      return decodeVoxletControl('observeActors', raw, ids, near);
    },
    async checkActions(cursor, packets) {
      const ids = packets.map(packet => packet.actor_id);
      const { raw, reason } = await send({ op: 'checkActions', cursor, packets });
      if (reason) return { ok: false, reason };
      const checked = decodeVoxletControl('checkActions', raw, ids);
      return checked.ok && checked.cursor !== cursor ? { ok: false, reason: 'staleState' } : checked;
    },
    async act(cursor, packets) {
      const ids = packets.map(packet => packet.actor_id);
      const { raw, reason } = await send({ op: 'act', cursor, packets });
      if (reason) return { ok: false, reason };
      return decodeVoxletControl('act', raw, ids, cursor);
    },
    async getRuntimeCapabilities() {
      return readCapabilities((await send({ op: 'capabilities' })).raw);
    },
    getActorPose: (actorId, surfaceId = '') => inspect({ op: 'actorPose', actorId, surfaceId }),
    getActorPoseForView: (actorId, surfaceId = '', view) =>
      inspect({ op: 'actorPoseForView', actorId, surfaceId, view }),
    captureTake: (actorId, surfaceId = '') => inspect({ op: 'captureTake', actorId, surfaceId }),
    replayTake: (actorId, take, surfaceId = '') => inspect({ op: 'replayTake', actorId, surfaceId, take }),
  };
}
