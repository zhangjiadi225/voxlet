import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import {
  VoxletStage,
  type VoxletAgentState,
  type VoxletEngineEvent,
  type VoxletHostPacket,
  type VoxletStageHandle,
  type VoxletStageProps,
} from '@voxlet/web';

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
  const dragRef = useRef<{
    active: boolean;
    actorId: string;
    lastX: number;
    lastY: number;
    lastMs: number;
    velX: number;
    velY: number;
  }>({ active: false, actorId: '*', lastX: 0, lastY: 0, lastMs: 0, velX: 0, velY: 0 });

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

  const sendCompanionPacket = useCallback((packet: VoxletHostPacket) => {
    stageRef.current?.sendPacket(packet);
  }, []);

  const applyCompanionStyle = useCallback(() => {
    sendCompanionPacket({
      cmd: 'setRenderStyle',
      transparent_bg: true,
      parallax_strength: 0,
      dof_strength: 0,
      sprite_lighting: 0.25,
    });
  }, [sendCompanionPacket]);

  const setNativeDragActive = useCallback((active: boolean) => {
    if (!isTauriRuntime()) return;
    void invoke('set_pet_drag_active', { active }).catch(() => {
      // Ignore outside Tauri permission scope
    });
  }, []);

  // Sync the interactive hit-test region around the avatar for native OS cursor polling.
  useEffect(() => {
    if (!isTauriRuntime()) return;
    void invoke('set_pet_hit_regions', {
      regions: [[0.18, 0.14, 0.82, 0.88], [0.05, 0.84, 0.95, 1]],
    }).catch(() => {
      // Ignore outside Tauri permission scope
    });
    return () => {
      void invoke('set_pet_drag_active', { active: false }).catch(() => {});
    };
  }, []);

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

  const toNdc = useCallback((clientX: number, clientY: number) => {
    const rect = rootRef.current?.getBoundingClientRect();
    if (!rect || rect.width <= 0 || rect.height <= 0) {
      return { ndcX: 0, ndcY: 0, aspect: 1 };
    }
    const ndcX = ((clientX - rect.left) / rect.width) * 2 - 1;
    const ndcY = 1 - ((clientY - rect.top) / rect.height) * 2;
    return { ndcX, ndcY, aspect: rect.width / rect.height };
  }, []);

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
      const { ndcX, ndcY } = toNdc(e.clientX, e.clientY);
      sendCompanionPacket({
        cmd: 'setLookAt',
        actor_id: '*',
        x: ndcX,
        y: ndcY,
      });

      if (dragRef.current.active) {
        const now = performance.now();
        const dt = Math.max(0.008, (now - dragRef.current.lastMs) / 1000);
        const prevX = dragRef.current.lastX;
        const prevY = dragRef.current.lastY;
        const velX = (ndcX - prevX) / dt;
        const velY = (ndcY - prevY) / dt;
        dragRef.current.lastX = ndcX;
        dragRef.current.lastY = ndcY;
        dragRef.current.lastMs = now;
        dragRef.current.velX = velX;
        dragRef.current.velY = velY;
        sendCompanionPacket({
          cmd: 'pointerInteract',
          actor_id: dragRef.current.actorId,
          dx: (ndcX - prevX) * 12,
          dy: (ndcY - prevY) * 12,
          impulse: false,
        });
      }
    },
    [sendCompanionPacket, toNdc]
  );

  const handlePointerDown = useCallback(
    (e: React.PointerEvent<HTMLDivElement>) => {
      if ((e.target as HTMLElement).closest('[data-pet-toolbar="true"]')) return;
      if (e.altKey && isTauriRuntime()) {
        void invoke('start_window_drag').catch(() => {});
        return;
      }
      if (e.button !== 0) return;

      const { ndcX, ndcY, aspect } = toNdc(e.clientX, e.clientY);
      const picked = stageRef.current?.pickActorAt(ndcX, ndcY, aspect) ?? '*';
      dragRef.current = {
        active: true,
        actorId: picked,
        lastX: ndcX,
        lastY: ndcY,
        lastMs: performance.now(),
        velX: 0,
        velY: 0,
      };
      e.currentTarget.setPointerCapture(e.pointerId);
      setNativeDragActive(true);
      sendCompanionPacket({
        cmd: 'pointerInteract',
        actor_id: picked,
        dx: 0,
        dy: 0,
        impulse: false,
      });
    },
    [sendCompanionPacket, setNativeDragActive, toNdc]
  );

  const handlePointerUp = useCallback(() => {
    if (!dragRef.current.active) return;
    const { actorId, velX, velY } = dragRef.current;
    dragRef.current.active = false;
    setNativeDragActive(false);
    sendCompanionPacket({
      cmd: 'pointerInteract',
      actor_id: actorId,
      dx: velX * 4,
      dy: velY * 4,
      impulse: true,
    });
  }, [sendCompanionPacket, setNativeDragActive]);

  const handlePointerCancel = useCallback(() => {
    if (!dragRef.current.active) return;
    dragRef.current.active = false;
    setNativeDragActive(false);
  }, [setNativeDragActive]);

  const handleSelectState = useCallback(
    (state: VoxletAgentState) => {
      setActiveState(state);
      sendCompanionPacket({ cmd: 'setAgentState', actor_id: '*', state });
    },
    [sendCompanionPacket]
  );

  const handleDragWindow = useCallback((e: React.MouseEvent) => {
    e.stopPropagation();
    if (isTauriRuntime()) {
      void invoke('start_window_drag').catch(() => {});
    }
  }, []);

  const handleQuit = useCallback(() => {
    if (isTauriRuntime()) {
      void invoke('quit_app').catch(() => window.close());
    } else {
      window.close();
    }
  }, []);

  const handleDrop = useCallback(async (e: React.DragEvent<HTMLDivElement>) => {
    e.preventDefault();
    const file = e.dataTransfer.files?.[0];
    if (!file) return;
    if (!file.name.toLowerCase().endsWith('.vxc')) {
      setStatusError('Drop a .vxc bundle file');
      return;
    }
    const buf = new Uint8Array(await file.arrayBuffer());
    setBundleBytes(buf);
    setStatusError(null);
  }, []);

  const stageProps: VoxletStageProps = {
    bundleUrl,
    bundleBytes,
    transparent: true,
    pixelUpscale: 2,
    morphOnSwitch: true,
    morphDurationMs: 600,
    interactive: false,
    onEvents: handleEvents,
    onError: (msg) => setStatusError(msg),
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
      onPointerCancel={handlePointerCancel}
      onLostPointerCapture={handlePointerCancel}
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
