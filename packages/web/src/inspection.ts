import {
  supportsVoxletExport,
  type VoxletLayerInfo,
  type VoxletLayerOverride,
  type VoxletPoseResult,
  type VoxletRuntimeCapabilities,
  type VoxletTake,
  type VoxletTakeResult,
  type VoxletViewPoseRequest,
  type WasmVoxletEngineInstance,
  type WasmVoxletModule,
} from '@voxlet/protocol';

type Engine = WasmVoxletEngineInstance | null;

export function getLiveLayers(engine: Engine, actorId: string): VoxletLayerInfo[] {
  if (!engine?.getLiveLayersJson) return [];
  try {
    const layers = JSON.parse(engine.getLiveLayersJson(actorId));
    return Array.isArray(layers) ? layers : [];
  } catch {
    return [];
  }
}

export function setLayerOverride(
  engine: Engine, actorId: string, part: string, edit: VoxletLayerOverride | null,
): void {
  if (!engine?.setLayerOverrideJson) throw Error('Live layer editing unavailable');
  // JSON.stringify would convert an invalid numeric pin (e.g. frame: NaN)
  // to null and silently resume the animated channel instead.
  if (edit && Object.values(edit).some(v => typeof v === 'number' && !Number.isFinite(v))) {
    throw Error('Layer adjustments must be finite');
  }
  engine.setLayerOverrideJson(actorId, part, JSON.stringify(edit));
}

/** The module can be older than this package or omit the authoring compiler. */
export function runtimeCapabilities(engine: Engine, module: WasmVoxletModule | null): VoxletRuntimeCapabilities {
  const inspect = typeof engine?.inspectJson === 'function';
  const world = typeof engine?.getActorPoseJson === 'function';
  const view = inspect || typeof engine?.getActorPoseForViewJson === 'function';
  try {
    if (engine?.getRuntimeCapabilitiesJson) {
      const caps = JSON.parse(engine.getRuntimeCapabilitiesJson()) as VoxletRuntimeCapabilities;
      const author = typeof module?.authorEntity === 'function';
      const available = {
        runtimeActors: caps.runtimeActors === true,
        actorControl: inspect && caps.actorControl === true,
        animationEvents: caps.animationEvents === true,
        observedFrames: typeof engine.stepObserved === 'function',
        effectTimeline: typeof engine.sendEffectCommand === 'function',
        rigDrivers: caps.rigDrivers === true,
        sparseMorph: caps.sparseMorph === true,
        discreteAppearance: caps.discreteAppearance === true,
        poseReadback: world && caps.poseReadback === true,
        viewPoseReadback: view && caps.viewPoseReadback === true,
        captureTake: inspect && caps.captureTake === true,
        replayTake: inspect && caps.replayTake === true,
        rigDriverExport: author && caps.rigDriverExport === true,
        sparseMorphExport: author && caps.sparseMorphExport === true,
        bridgeNote: caps.bridgeNote,
      };
      return {
        ...available,
        rigDriverExport: supportsVoxletExport(available, 'rigDrivers'),
        sparseMorphExport: supportsVoxletExport(available, 'sparseMorph'),
      };
    }
  } catch {
    // Keep the legacy read-only methods when negotiation is unavailable.
  }
  return {
    rigDrivers: false,
    sparseMorph: false,
    discreteAppearance: false,
    poseReadback: world,
    viewPoseReadback: view,
    bridgeNote: 'WASM runtime capabilities unavailable',
  };
}

export function inspectTake(
  engine: Engine, actorId: string, surfaceId: string, take?: VoxletTake
): VoxletTakeResult {
  if (!engine) return { ok: false, reason: 'noScene' };
  if (!engine.inspectJson) return { ok: false, reason: 'unsupported' };
  try {
    const request = take === undefined
      ? { op: 'captureTake', actorId, surfaceId }
      : { op: 'replayTake', actorId, surfaceId, take };
    const result = JSON.parse(engine.inspectJson(JSON.stringify(request))) as VoxletTakeResult;
    if (result.ok === false && typeof result.reason === 'string') return result;
    if (result.ok !== true || result.pose?.ok !== true || !result.take?.camera ||
        !Number.isFinite(result.take.timeMs) || !Number.isFinite(result.pose.sampledTimeMs)) {
      return { ok: false, reason: 'invalidResponse' };
    }
    const { pose, take: actual } = result;
    if (pose.actorId !== actorId || pose.surfaceId !== surfaceId ||
        pose.scope !== 'view' || pose.viewId !== 'main' ||
        actual.actorId !== actorId || pose.requestedClipId !== actual.clip ||
        pose.resolvedClipId !== actual.variant || pose.requestedTimeMs !== actual.timeMs ||
        (take && (take.clip !== actual.clip || take.timeMs !== actual.timeMs ||
          (take.variant !== null && take.variant !== actual.variant)))) {
      return { ok: false, reason: 'staleSample' };
    }
    return result;
  } catch {
    return { ok: false, reason: 'invalidResponse' };
  }
}

export function inspectView(
  engine: Engine, actorId: string, surfaceId: string, view?: VoxletViewPoseRequest
): VoxletPoseResult {
  if (!engine) return { ok: false, reason: 'noScene' };
  try {
    let raw: string;
    if (engine.inspectJson) {
      raw = engine.inspectJson(JSON.stringify({ op: 'actorPoseForView', actorId, surfaceId, view }));
    } else if (view && engine.getActorPoseForViewJson) {
      raw = engine.getActorPoseForViewJson(actorId, surfaceId, JSON.stringify(view));
    } else {
      return { ok: false, reason: 'unsupported' };
    }
    const pose = JSON.parse(raw) as VoxletPoseResult;
    if (typeof pose.ok !== 'boolean') return { ok: false, reason: 'invalidResponse' };
    if (pose.ok && (pose.actorId !== actorId || pose.surfaceId !== surfaceId ||
        pose.scope !== 'view' || pose.viewId !== (view?.view_id ?? 'main') ||
        (view && pose.cameraVersion !== view.camera_version))) {
      return { ok: false, reason: 'staleSample' };
    }
    return pose;
  } catch {
    return { ok: false, reason: 'invalidResponse' };
  }
}
