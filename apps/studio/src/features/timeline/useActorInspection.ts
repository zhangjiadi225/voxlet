import { useCallback, useEffect, useRef, useState } from 'react';
import type { RefObject } from 'react';
import type {
  VoxletFrameParticles,
  VoxletInspectionMeta,
  VoxletPlaybackTelemetry,
  VoxletPoseResult,
  VoxletSpeechBubble,
  VoxletStageHandle,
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
  frameParticles: VoxletFrameParticles | null;
}

/** Read the clock and the requested detail in the same turn, before the next engine step. */
export function useActorInspection(options: InspectionOptions) {
  const [meta, setMeta] = useState<VoxletInspectionMeta | null>(null);
  const [sample, setSample] = useState<Sample | null>(null);
  const [cacheEpoch, setCacheEpoch] = useState(0);
  const [surfaceView, setSurfaceView] = useState(false);
  // null closes the detail panel. The empty ID requests all bound surfaces.
  const [poseScope, setPoseScope] = useState<string | null>(null);
  const cardCache = useRef(new Map<number, VoxletFrameParticles>());
  const current = useRef({ ...options, meta, surfaceView, poseScope });
  current.current = { ...options, meta, surfaceView, poseScope };

  const clear = useCallback(() => {
    current.current.meta = null;
    current.current.onBubble(null);
    cardCache.current.clear();
    setSample(null);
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
    setSurfaceView(!(next.hasCard ?? (next.cardWidth > 0 && next.cardHeight > 0)));
    setPoseScope((scope) => scope === null ? null : '');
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
    const clipId = t.resolvedClipId === undefined ? t.clipId : t.resolvedClipId;
    if (clipId && meta.clips.some((clip) => clip.id === clipId)) onClip(clipId);

    let pose: VoxletPoseResult | null = null;
    let frameParticles: VoxletFrameParticles | null = null;
    if (timelineVisible && surfaceView && poseScope !== null) {
      const result = engine.getActorPose(t.actorId, poseScope);
      pose = (result.ok && result.sampleId !== t.sampleId) ||
        (result.loadGeneration !== undefined && result.loadGeneration !== t.loadGeneration)
        ? { ok: false, reason: 'staleSample' }
        : result;
    } else if (timelineVisible && !surfaceView && t.frameCount > 0) {
      frameParticles = cardCache.current.get(t.globalFrameIdx) ?? engine.getFrameParticles(t.globalFrameIdx);
      if (frameParticles) cardCache.current.set(t.globalFrameIdx, frameParticles);
    }
    setSample({ telemetry: t, pose, frameParticles });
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
    if (paused) return;
    const id = window.setInterval(sync, 50);
    return () => window.clearInterval(id);
  }, [live, meta, paused, surfaceView, poseScope, timelineVisible, sync]);

  const pose = sample?.pose ?? null;
  return {
    meta, cacheEpoch, surfaceView, setSurfaceView, poseScope, setPoseScope,
    telemetry: sample?.telemetry ?? null,
    frameParticles: surfaceView ? null : sample?.frameParticles ?? null,
    pose: pose?.surfaceId !== undefined && pose.surfaceId !== poseScope ? null : pose,
    clear, refresh, sync,
  };
}
