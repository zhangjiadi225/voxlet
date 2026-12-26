import { useCallback, useEffect, useRef, useState } from 'react';
import type { RefObject } from 'react';
import type {
  VoxletFrameParticles,
  VoxletInspectionMeta,
  VoxletPlaybackTelemetry,
  VoxletPoseResult,
  VoxletRuntimeCapabilities,
  VoxletSpeechBubble,
  VoxletStageHandle,
  VoxletViewPoseRequest,
} from '@voxlet/web';

interface InspectionOptions {
  stage: RefObject<VoxletStageHandle | null>;
  live: boolean;
  paused: boolean;
  timelineVisible: boolean;
  onClip: (clipId: string) => void;
  onBubble: (bubble: VoxletSpeechBubble | null) => void;
}

interface Sample {
  telemetry: VoxletPlaybackTelemetry;
  pose: VoxletPoseResult | null;
  comparison: VoxletPoseResult | null;
  frameParticles: VoxletFrameParticles | null;
}

/** Read the clock and the requested detail in the same turn, before the next engine step. */
export function useActorInspection(options: InspectionOptions) {
  const [meta, setMeta] = useState<VoxletInspectionMeta | null>(null);
  const [sample, setSample] = useState<Sample | null>(null);
  const [cacheEpoch, setCacheEpoch] = useState(0);
  const [surfaceView, setSurfaceView] = useState(false);
  const [compare, setCompare] = useState(false);
  const cameraVersion = useRef({ key: '', version: 0 });
  const [runtimeCaps, setRuntimeCaps] = useState<VoxletRuntimeCapabilities | null>(null);
  // null closes the detail panel. The empty ID requests all bound surfaces.
  const [poseScope, setPoseScope] = useState<string | null>(null);
  const cardCache = useRef(new Map<number, VoxletFrameParticles>());
  const current = useRef({ ...options, meta, surfaceView, poseScope, compare, runtimeCaps });
  current.current = { ...options, meta, surfaceView, poseScope, compare, runtimeCaps };

  const clear = useCallback(() => {
    current.current.meta = null;
    current.current.onBubble(null);
    cardCache.current.clear();
    setSample(null);
    setRuntimeCaps(null);
    setMeta(null);
    setSurfaceView(false);
    setCacheEpoch((epoch) => epoch + 1);
  }, []);

  const refresh = useCallback((actorId?: string) => {
    const stage = current.current.stage.current;
    if (actorId !== undefined) stage?.setInspectActor(actorId);
    const next = stage?.getInspectionMeta() ?? null;
    clear();
    if (!next || (actorId !== undefined && next.actorId !== actorId)) return;
    setMeta(next);
    setRuntimeCaps(stage?.getRuntimeCapabilities() ?? null);
    setSurfaceView(!(next.hasCard ?? (next.cardWidth > 0 && next.cardHeight > 0)));
    const layersOnly = next.actors?.some(a => a.id === next.actorId && a.layerCanvas && !a.surfaces?.length);
    setPoseScope((scope) => layersOnly || scope === null ? null : '');
    return next;
  }, [clear]);

  const sync = useCallback(() => {
    const { stage, live, meta, surfaceView, timelineVisible, poseScope, onClip, onBubble } = current.current;
    if (!live || !meta) return;
    const engine = stage.current;
    const t = engine?.getPlaybackTelemetry();
    if (!engine || !t || t.actorId !== meta.actorId || t.loadGeneration !== meta.loadGeneration) {
      setSample(null);
      return;
    }
    onBubble(engine.getSpeechBubbles()[0] ?? null);
    const clipId = t.clockClipId ?? (t.resolvedClipId === undefined ? t.clipId : t.resolvedClipId);
    if (clipId && meta.clips.some((clip) => clip.id === clipId)) onClip(clipId);

    let pose: VoxletPoseResult | null = null;
    let comparison: VoxletPoseResult | null = null;
    let frameParticles: VoxletFrameParticles | null = null;
    if (timelineVisible && surfaceView && poseScope !== null) {
      const matched = (result: VoxletPoseResult): VoxletPoseResult =>
        (result.ok && result.sampleId !== t.sampleId) ||
          (result.loadGeneration !== undefined && result.loadGeneration !== t.loadGeneration)
          ? { ok: false, reason: 'staleSample' } : result;
      const camera = current.current.runtimeCaps?.viewPoseReadback
        ? engine.getInspectionMeta()?.camera : undefined;
      if (camera) {
        const key = JSON.stringify(camera);
        if (cameraVersion.current.key !== key) {
          cameraVersion.current = { key, version: cameraVersion.current.version + 1 };
        }
        const view: VoxletViewPoseRequest = {
          ...camera, view_id: 'studio', camera_version: cameraVersion.current.version,
        };
        pose = matched(engine.getActorPoseForView(t.actorId, poseScope, view));
        if (current.current.compare) {
          comparison = matched(engine.getActorPoseForView(t.actorId, poseScope, {
            ...view, view_id: 'studio-side', yaw_rad: view.yaw_rad + Math.PI / 4,
          }));
        }
      } else {
        pose = matched(engine.getActorPose(t.actorId, poseScope));
      }
    } else if (timelineVisible && !surfaceView && t.frameCount > 0) {
      frameParticles = cardCache.current.get(t.globalFrameIdx) ?? engine.getFrameParticles(t.globalFrameIdx);
      if (frameParticles) cardCache.current.set(t.globalFrameIdx, frameParticles);
    }
    setSample({ telemetry: t, pose, comparison, frameParticles });
  }, []);

  const { live, paused, timelineVisible, stage } = options;
  useEffect(() => {
    if (!live) clear();
  }, [live, clear]);

  useEffect(() => {
    if (!live || !meta) return;
    stage.current?.resetPoseComparison();
  }, [live, meta, stage, surfaceView, poseScope, timelineVisible]);

  useEffect(() => {
    if (!live || !meta) return;
    sync();
    if (paused && (!surfaceView || poseScope === null || !timelineVisible || !runtimeCaps?.viewPoseReadback || !meta.camera)) return;
    const id = window.setInterval(() => {
      if (!paused || JSON.stringify(stage.current?.getInspectionMeta()?.camera) !== cameraVersion.current.key) sync();
    }, paused ? 150 : 50);
    return () => window.clearInterval(id);
  }, [live, meta, paused, surfaceView, poseScope, timelineVisible, sync, compare, stage, runtimeCaps]);

  const setParameter = useCallback((name: string, value?: number) => {
    const engine = current.current.stage.current;
    const actor_id = current.current.meta?.actorId;
    if (!engine || !actor_id || !name.trim() || (value !== undefined && !Number.isFinite(value))) return;
    engine.sendPacket(value === undefined
      ? { cmd: 'clearAgentParam', actor_id, name }
      : { cmd: 'setAgentParam', actor_id, name, value });
    engine.stepDeterministic(0);
    sync();
  }, [sync]);

  const pose = sample?.pose ?? null;
  return {
    meta, cacheEpoch, surfaceView, setSurfaceView, poseScope, setPoseScope,
    runtimeCaps, setParameter, compare, setCompare,
    comparison: compare ? sample?.comparison ?? null : null,
    telemetry: sample?.telemetry ?? null,
    frameParticles: surfaceView ? null : sample?.frameParticles ?? null,
    pose: pose?.surfaceId !== undefined && pose.surfaceId !== poseScope ? null : pose,
    clear, refresh, sync,
  };
}
