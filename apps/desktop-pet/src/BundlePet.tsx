import React, { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import {
  VoxletStage,
  type VoxletAgentState,
  type VoxletEngineEvent,
  type VoxletHostPacket,
  type VoxletStageHandle,
  type VoxletStageProps,
} from '@voxlet/web';
import { bundleHitSample, bundleRoster, trackBundleRegions } from './bundleRegions.ts';
import { beginBundleDrag, moveBundleDrag, pointerToNdc, takeBundleDrag, type BundleDrag } from './bundlePick.ts';

interface BridgeEventPayload {
  actorId?: string;
  state?: VoxletAgentState;
  text?: string;
  emoji?: string;
  durationMs?: number;
  packet?: VoxletHostPacket;
  packets?: VoxletHostPacket[];
}

const STATE_BUTTONS: ReadonlyArray<{ label: string; state: VoxletAgentState }> = [
  { label: 'Idle', state: 'idle' },
  { label: 'Think', state: 'thinking' },
  { label: 'Code', state: 'coding' },
  { label: 'Talk', state: 'talking' },
  { label: 'Celebrate', state: 'celebrate' },
];

const DEFAULT_BRIDGE_EVENTS_URL = 'http://127.0.0.1:4729/events';

function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

function getQueryParam(name: string): string | undefined {
  if (typeof window === 'undefined') return undefined;
  const val = new URLSearchParams(window.location.search).get(name)?.trim();
  return val ? val : undefined;
}

export function BundlePet({ initial, exit }: { initial: Uint8Array | null; exit: () => void }) {
  const stageRef = useRef<VoxletStageHandle | null>(null);
  const rootRef = useRef<HTMLDivElement | null>(null);
  const dragRef = useRef<BundleDrag | null>(null);
  const releasingRef = useRef<BundleDrag | null>(null);
  const dropSeqRef = useRef(0);
  const toolbarRef = useRef<HTMLDivElement | null>(null);
  const trackerRef = useRef<ReturnType<typeof trackBundleRegions> | null>(null);
  const coarseRef = useRef<string[]>([]);
  const [source, setSource] = useState({ generation: 0, layered: false });

  const [bundleUrl] = useState<string | undefined>(() => getQueryParam('bundle'));
  const [bundleBytes, setBundleBytes] = useState<Uint8Array | null>(initial);
  const [activeState, setActiveState] = useState<VoxletAgentState>('idle');
  const [hovered, setHovered] = useState(false);
  const [toolbarHovered, setToolbarHovered] = useState(false);
  const [bridgeOnline, setBridgeOnline] = useState(false);
  const [statusError, setStatusError] = useState<string | null>(null);

  const bridgeUrl = useMemo(() => {
    const custom = getQueryParam('bridge');
    if (!custom) return DEFAULT_BRIDGE_EVENTS_URL;
    return custom.endsWith('/events') ? custom : `${custom.replace(/\/+$/, '')}/events`;
  }, []);

  const refreshSource = useCallback(() => {
    const { coarse, generation, layered } = bundleRoster(stageRef.current?.getInspectionMeta() ?? null);
    coarseRef.current = coarse;
    setSource(previous => previous.generation === generation && previous.layered === layered
      ? previous : { generation, layered });
  }, []);

  const stopDrag = useCallback((pointerId?: number, release = false) => {
    // A reset can arrive after pointer-up but before native acknowledgement.
    // Normal lostpointercapture after pointer-up is not a reset.
    if (pointerId === undefined) releasingRef.current = null;
    const generation = release ? stageRef.current?.getInspectionMeta()?.loadGeneration : undefined;
    const drag = takeBundleDrag(dragRef, pointerId, release ? 'release' : 'cancel', generation);
    if (!drag) return;
    if (rootRef.current?.hasPointerCapture(drag.pointerId)) {
      rootRef.current.releasePointerCapture(drag.pointerId);
    }
    const released = !isTauriRuntime() || trackerRef.current?.drag(false, drag.loadGeneration);
    return { drag, released };
  }, []);

  useEffect(() => {
    const cancel = () => stopDrag();
    window.addEventListener('blur', cancel);
    window.addEventListener('resize', cancel);
    document.addEventListener('visibilitychange', cancel);
    return () => {
      window.removeEventListener('blur', cancel);
      window.removeEventListener('resize', cancel);
      document.removeEventListener('visibilitychange', cancel);
      cancel();
    };
  }, [stopDrag]);

  const sendCompanionPacket = useCallback((packet: VoxletHostPacket) => {
    if (packet.cmd === 'despawnActor') {
      if (packet.actor_id === dragRef.current?.actorId) stopDrag();
      if (packet.actor_id === releasingRef.current?.actorId) releasingRef.current = null;
    }
    stageRef.current?.sendPacket(packet);
    if (packet.cmd === 'spawnActor' || packet.cmd === 'despawnActor') refreshSource();
  }, [stopDrag, refreshSource]);

  const applyCompanionStyle = useCallback(() => {
    sendCompanionPacket({
      cmd: 'setRenderStyle',
      transparent_bg: true,
      parallax_strength: 0,
      dof_strength: 0,
      sprite_lighting: 0.25,
    });
  }, [sendCompanionPacket]);

  useLayoutEffect(() => {
    if (!isTauriRuntime()) return;
    const tracker = trackBundleRegions({
      begin: () => invoke<number>('begin_pet_hit_session'),
      end: epoch => invoke<void>('end_pet_hit_session', { epoch }),
      cursor: () => invoke('pet_hit_cursor'),
      submit: sample => invoke('set_pet_hit_sample', { sample }),
      drag: (active, token) => invoke('set_pet_drag_active', { active, token }),
    }, source.generation, source.layered, (last, cursor) => bundleHitSample(
      last, stageRef.current, source.layered, cursor, innerWidth, innerHeight,
      stageRef.current?.getCanvasElement()?.getBoundingClientRect(), toolbarRef.current?.getBoundingClientRect(),
      coarseRef.current, window.devicePixelRatio,
    ), stopDrag);
    trackerRef.current = tracker;
    let retry: number | undefined;
    const update = () => void tracker.refresh().catch(() => {
      // Ordinary bundles don't poll. A failed last resize still needs a retry.
      if (!source.layered && retry === undefined && trackerRef.current === tracker) {
        retry = window.setTimeout(() => { retry = undefined; update(); }, 100);
      }
    });
    const reset = (event: Event) => {
      if (tracker.resync((event as CustomEvent<[number, number]>).detail)) update();
    };
    window.addEventListener('voxlet-hit-reset', reset);
    update();
    const timer = source.layered ? window.setInterval(update, 25) : undefined;
    const toolbar = toolbarRef.current;
    const observer = new ResizeObserver(update);
    if (toolbar) observer.observe(toolbar);
    window.addEventListener('resize', update);
    return () => {
      tracker.stop();
      trackerRef.current = null;
      observer.disconnect();
      window.removeEventListener('voxlet-hit-reset', reset);
      window.removeEventListener('resize', update);
      window.clearInterval(timer);
      window.clearTimeout(retry);
    };
  }, [source, stopDrag]);

  // Apply companion style immediately (VoxletStage queues packets until WASM/WebGPU is ready).
  useEffect(() => {
    applyCompanionStyle();
  }, [applyCompanionStyle]);

  // Connect to local zero-dependency agent-hook-bridge.mjs SSE stream.
  useEffect(() => {
    if (typeof EventSource === 'undefined') return;
    let source: EventSource | null = null;
    try {
      source = new EventSource(bridgeUrl);
      source.onopen = () => setBridgeOnline(true);
      source.onerror = () => setBridgeOnline(false);
      source.onmessage = (event) => {
        try {
          const payload = JSON.parse(event.data) as BridgeEventPayload;
          const actorId = payload.actorId?.trim() || '*';
          if (payload.state) {
            setActiveState(payload.state);
            sendCompanionPacket({ cmd: 'setAgentState', actor_id: actorId, state: payload.state });
          }
          if (payload.text) {
            const durationMs = Math.max(800, payload.durationMs ?? 4500);
            sendCompanionPacket({
              cmd: 'setSpeechBubble',
              actor_id: actorId,
              text: payload.text,
              emoji: payload.emoji ?? null,
              duration_ms: durationMs,
            });
          }
          if (payload.packet) {
            sendCompanionPacket(payload.packet);
          }
          if (Array.isArray(payload.packets)) {
            for (const pkt of payload.packets) {
              sendCompanionPacket(pkt);
            }
          }
        } catch {
          // Ignore malformed bridge events
        }
      };
    } catch {
      setBridgeOnline(false);
    }
    return () => {
      source?.close();
    };
  }, [bridgeUrl, sendCompanionPacket]);

  const toNdc = useCallback((clientX: number, clientY: number) =>
    pointerToNdc(clientX, clientY, stageRef.current?.getCanvasElement()?.getBoundingClientRect()), []);

  const handleEvents = useCallback(
    (events: VoxletEngineEvent[]) => {
      if (events.some((ev) => ev.event === 'ready')) {
        applyCompanionStyle();
        setStatusError(null);
      }
    },
    [applyCompanionStyle]
  );

  const handlePointerMove = useCallback(
    (e: React.PointerEvent<HTMLDivElement>) => {
      const point = toNdc(e.clientX, e.clientY);
      if (!point) return;
      sendCompanionPacket({ cmd: 'setLookAt', actor_id: '*', x: point.ndcX, y: point.ndcY });
      const packet = moveBundleDrag(dragRef.current, e.pointerId, point, performance.now());
      if (packet) sendCompanionPacket(packet);
    },
    [sendCompanionPacket, toNdc]
  );

  const handlePointerDown = useCallback(
    (e: React.PointerEvent<HTMLDivElement>) => {
      if ((e.target as HTMLElement).closest('[data-pet-toolbar="true"]')) return;
      if (!e.isPrimary || e.button !== 0 || dragRef.current) return;
      if (e.altKey && isTauriRuntime()) {
        void invoke('start_window_drag').catch(() => {});
        return;
      }

      const drag = beginBundleDrag(
        stageRef.current, toNdc(e.clientX, e.clientY), e.pointerId, performance.now()
      );
      if (!drag) return;
      e.currentTarget.setPointerCapture(e.pointerId);
      releasingRef.current = null;
      dragRef.current = drag;
      if (isTauriRuntime()) {
        const tracker = trackerRef.current;
        if (!tracker) { stopDrag(); return; }
        void tracker.drag(true, drag.loadGeneration).then(accepted => {
          if (!accepted && dragRef.current === drag) stopDrag();
        });
      }
      sendCompanionPacket({
        cmd: 'pointerInteract',
        actor_id: drag.actorId,
        dx: 0,
        dy: 0,
        impulse: false,
      });
    },
    [sendCompanionPacket, stopDrag, toNdc]
  );

  const handlePointerUp = useCallback(async (e: React.PointerEvent<HTMLDivElement>) => {
    const result = stopDrag(e.pointerId, true);
    if (result?.drag.outcome !== 'release') return;
    const { drag } = result;
    releasingRef.current = drag;
    const accepted = await result.released;
    if (releasingRef.current !== drag) return;
    releasingRef.current = null;
    if (!accepted || drag.loadGeneration !== stageRef.current?.getInspectionMeta()?.loadGeneration) return;
    sendCompanionPacket({
      cmd: 'pointerInteract',
      actor_id: drag.actorId,
      dx: drag.velX * 4,
      dy: drag.velY * 4,
      impulse: true,
    });
  }, [sendCompanionPacket, stopDrag]);

  const handleSelectState = useCallback(
    (state: VoxletAgentState) => {
      setActiveState(state);
      sendCompanionPacket({ cmd: 'setAgentState', actor_id: '*', state });
    },
    [sendCompanionPacket]
  );

  const handleDragWindow = useCallback((e: React.MouseEvent) => {
    e.stopPropagation();
    stopDrag();
    if (isTauriRuntime()) {
      void invoke('start_window_drag').catch(() => {});
    }
  }, [stopDrag]);

  const handleQuit = useCallback(() => {
    if (isTauriRuntime()) {
      void invoke('quit_app').catch(() => window.close());
    } else {
      window.close();
    }
  }, []);

  const handleDrop = useCallback(
    async (e: React.DragEvent<HTMLDivElement>) => {
      e.preventDefault();
      const file = e.dataTransfer.files?.[0];
      if (!file) return;
      const seq = ++dropSeqRef.current;
      if (!file.name.toLowerCase().endsWith('.vxc')) {
        setStatusError('Drop a .vxc bundle file');
        return;
      }
      try {
        const buf = new Uint8Array(await file.arrayBuffer());
        if (seq !== dropSeqRef.current) return;
        stopDrag();
        setBundleBytes(buf);
        setStatusError(null);
      } catch {
        if (seq !== dropSeqRef.current) return;
        setStatusError('Failed to read .vxc bundle file');
      }
    },
    [stopDrag]
  );

  const stageProps: VoxletStageProps = {
    bundleUrl,
    bundleBytes,
    transparent: true,
    pixelUpscale: 2,
    morphOnSwitch: true,
    morphDurationMs: 600,
    interactive: false,
    onEvents: handleEvents,
    onSourceLoaded: () => {
      stopDrag();
      refreshSource();
    },
    onError: (msg) => {
      stopDrag();
      // A failed replacement has no loaded stage. Restore the drop target,
      // while a command error on a valid layered stage keeps its exact regions.
      refreshSource();
      setStatusError(msg);
    },
    style: { background: 'transparent' },
  };

  return (
    <div
      ref={rootRef}
      onPointerEnter={() => setHovered(true)}
      onPointerLeave={() => {
        setHovered(false);
        setToolbarHovered(false);
      }}
      onPointerMove={handlePointerMove}
      onPointerDown={handlePointerDown}
      onPointerUp={handlePointerUp}
      onPointerCancel={e => stopDrag(e.pointerId)}
      onLostPointerCapture={e => stopDrag(e.pointerId)}
      onDragOver={(e) => e.preventDefault()}
      onDrop={handleDrop}
      style={{
        position: 'relative',
        width: '100vw',
        height: '100vh',
        overflow: 'hidden',
        background: 'transparent',
        fontFamily: 'ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace',
      }}
    >
      <VoxletStage ref={stageRef} {...stageProps} />

      {/* Subtle empty/error hint */}
      {!bundleUrl && !bundleBytes && (
        <div
          style={{
            position: 'absolute',
            inset: 'auto 16px 46px 16px',
            textAlign: 'center',
            fontSize: 11,
            color: 'rgba(244, 241, 234, 0.82)',
            background: 'rgba(15, 19, 29, 0.58)',
            padding: '5px 8px',
            borderRadius: 6,
            pointerEvents: 'none',
          }}
        >
          Drop a <code>.vxc</code> file or pass <code>?bundle=/path/to/pet.vxc</code>
        </div>
      )}

      {statusError && (
        <div
          style={{
            position: 'absolute',
            bottom: 44,
            left: '50%',
            transform: 'translateX(-50%)',
            padding: '3px 8px',
            fontSize: 10,
            color: '#ffd6d6',
            background: 'rgba(120, 22, 22, 0.82)',
            borderRadius: 4,
            maxWidth: '90%',
            whiteSpace: 'nowrap',
            overflow: 'hidden',
            textOverflow: 'ellipsis',
            pointerEvents: 'none',
          }}
        >
          {statusError}
        </div>
      )}

      {/* Tiny translucent hover toolbar */}
      <div
        ref={toolbarRef}
        data-pet-toolbar="true"
        onPointerEnter={() => setToolbarHovered(true)}
        onPointerLeave={() => setToolbarHovered(false)}
        style={{
          position: 'absolute',
          left: '50%',
          bottom: 8,
          transform: 'translateX(-50%)',
          display: 'flex',
          alignItems: 'center',
          gap: 3,
          padding: '3px 5px',
          borderRadius: 6,
          background: 'rgba(15, 19, 29, 0.72)',
          backdropFilter: 'blur(6px)',
          WebkitBackdropFilter: 'blur(6px)',
          border: '1px solid rgba(255, 255, 255, 0.14)',
          opacity: hovered || toolbarHovered ? 1 : 0,
          transition: 'opacity 140ms ease',
          pointerEvents: hovered || toolbarHovered ? 'auto' : 'none',
          zIndex: 30,
        }}
      >
        <button
          type="button"
          title="Drag window (or Alt+Drag)"
          onMouseDown={handleDragWindow}
          style={{
            border: 'none',
            background: 'transparent',
            color: bridgeOnline ? '#6ee7b7' : 'rgba(244,241,234,0.6)',
            cursor: 'grab',
            fontSize: 11,
            padding: '2px 4px',
            lineHeight: 1,
          }}
        >
          ⋮⋮
        </button>

        <button
          type="button"
          style={{ cursor: 'pointer', color: 'white', border: 0, background: 'transparent' }}
          onClick={exit}
        >
          返回
        </button>
        {STATE_BUTTONS.map(({ label, state }) => {
          const isActive = activeState === state;
          return (
            <button
              key={state}
              type="button"
              onClick={() => handleSelectState(state)}
              style={{
                border: 'none',
                borderRadius: 4,
                padding: '3px 6px',
                fontSize: 10,
                fontWeight: isActive ? 700 : 500,
                lineHeight: 1.1,
                cursor: 'pointer',
                background: isActive ? 'rgba(99, 179, 237, 0.88)' : 'rgba(255,255,255,0.08)',
                color: isActive ? '#0d111a' : '#f4f1ea',
                whiteSpace: 'nowrap',
              }}
            >
              {label}
            </button>
          );
        })}

        <button
          type="button"
          onClick={handleQuit}
          title="Quit Desktop Pet"
          style={{
            border: 'none',
            borderRadius: 4,
            padding: '3px 6px',
            fontSize: 10,
            fontWeight: 600,
            lineHeight: 1.1,
            cursor: 'pointer',
            background: 'rgba(239, 68, 68, 0.25)',
            color: '#fecaca',
            whiteSpace: 'nowrap',
          }}
        >
          Quit
        </button>
      </div>
    </div>
  );
}
