import {
  supportsVoxletExport,
  type VoxletInspectionRequest,
  type VoxletPoseResult,
  type VoxletRuntimeCapabilities,
  type VoxletTake,
  type VoxletTakeResult,
  type VoxletViewPoseRequest,
} from '@voxlet/protocol';

/** Methods resolve against this mounted renderer, never a global "last active" view. */
export interface VoxletViewHandle {
  getRuntimeCapabilities(): Promise<VoxletRuntimeCapabilities>;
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

export function createViewHandle(selection: Selection, uri: string, key: string): VoxletViewHandle {
  const send = async (request: VoxletInspectionRequest) => {
    const view = selection.current;
    if (!view) return { reason: 'noScene' } as const;
    if (!view.inspectJson) return { reason: 'unsupported' } as const;
    try {
      const raw = await view.inspectJson(uri, key, JSON.stringify(request));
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
