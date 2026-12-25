import React, { useEffect, useImperativeHandle, useRef } from 'react';
import {
  decodeVoxletEvents,
  encodeVoxletPacket,
  type VoxletEngineEvent,
  type VoxletFrameParticles,
  type VoxletHostPacket,
  type VoxletInspectionMeta,
  type VoxletPlaybackTelemetry,
  type WasmVoxletEngineInstance,
  type WasmVoxletModule,
} from '@voxlet/protocol';
import { loadBundledVoxletWasm } from './wasmLoader.js';

export interface VoxletStageHandle {
  sendPacket: (packet: VoxletHostPacket) => void;
  loadVxcBytes: (bytes: Uint8Array) => void;
  getInspectionMeta: () => VoxletInspectionMeta | null;
  getPlaybackTelemetry: () => VoxletPlaybackTelemetry | null;
  getFrameRgba: (frameIndex: number) => Uint8Array | null;
  getFrameParticles: (frameIndex: number) => VoxletFrameParticles | null;
}

export interface VoxletStageProps {
  /** Optional custom WASM glue loader. Omit to use the bundled `@voxlet/web/wasm` module automatically. */
  wasmModuleLoader?: () => Promise<WasmVoxletModule>;
  /** Optional custom URL/source for `voxlet_ffi_bg.wasm`. Omit to auto-resolve the bundled binary. */
  wasmBinaryUrl?: string;
  bundleUrl?: string;
  bundleBytes?: Uint8Array | null;
  pixelUpscale?: number;
  paused?: boolean;
  interactive?: boolean;
  defaultDragMode?: 'pan' | 'orbit';
  onEvents?: (events: VoxletEngineEvent[]) => void;
  onFpsSample?: (fps: number) => void;
  onError?: (message: string) => void;
  className?: string;
  style?: React.CSSProperties;
}

export const VoxletStage = React.forwardRef<VoxletStageHandle, VoxletStageProps>(
  function VoxletStage(props, ref) {
    const {
      wasmModuleLoader,
      wasmBinaryUrl,
      bundleUrl,
      bundleBytes,
      pixelUpscale = 2,
      paused = false,
      interactive = true,
      defaultDragMode = 'pan',
      onEvents,
      onFpsSample,
      onError,
      className,
      style,
    } = props;

    const canvasRef = useRef<HTMLCanvasElement | null>(null);
    const engineRef = useRef<WasmVoxletEngineInstance | null>(null);
    const pausedRef = useRef(paused);
    pausedRef.current = paused;

    const sendPacket = (packet: VoxletHostPacket) => {
      try {
        engineRef.current?.sendPacket(encodeVoxletPacket(packet));
      } catch (err) {
        onError?.((err as Error).message);
      }
    };

    useImperativeHandle(ref, () => ({
      sendPacket,
      loadVxcBytes: (bytes: Uint8Array) => {
        try {
          engineRef.current?.loadVxc(bytes);
        } catch (err) {
          onError?.((err as Error).message);
        }
      },
      getInspectionMeta: () => {
        const raw = engineRef.current?.getInspectionMetaJson?.();
        if (!raw || raw === '{}') return null;
        try {
          return JSON.parse(raw) as VoxletInspectionMeta;
        } catch {
          return null;
        }
      },
      getPlaybackTelemetry: () => {
        const raw = engineRef.current?.getPlaybackTelemetryJson?.();
        if (!raw || raw === '{}') return null;
        try {
          return JSON.parse(raw) as VoxletPlaybackTelemetry;
        } catch {
          return null;
        }
      },
      getFrameRgba: (frameIndex: number) => {
        try {
          return engineRef.current?.getFrameRgba?.(frameIndex) ?? null;
        } catch {
          return null;
        }
      },
      getFrameParticles: (frameIndex: number) => {
        const raw = engineRef.current?.getFrameParticlesJson?.(frameIndex);
        if (!raw || raw === 'null') return null;
        try {
          return JSON.parse(raw) as VoxletFrameParticles;
        } catch {
          return null;
        }
      },
    }));

    useEffect(() => {
      sendPacket({ cmd: 'setPaused', paused });
    }, [paused]);

    useEffect(() => {
      let cancelled = false;
      let rafId = 0;

      (async () => {
        const canvas = canvasRef.current;
        if (!canvas) return;
        try {
          const loader = wasmModuleLoader ?? loadBundledVoxletWasm;
          const mod = await loader();
          if (mod.default) {
            await (wasmBinaryUrl !== undefined ? mod.default(wasmBinaryUrl) : mod.default());
          }
          if (cancelled) return;

          const dpr = Math.min(window.devicePixelRatio || 1, 2);
          canvas.width = Math.max(64, Math.floor(canvas.clientWidth * dpr));
          canvas.height = Math.max(64, Math.floor(canvas.clientHeight * dpr));

          const engine = await mod.WasmVoxletEngine.createOnCanvas(canvas, pixelUpscale);
          if (cancelled) {
            engine.free?.();
            return;
          }
          engineRef.current = engine;

          if (bundleBytes) {
            engine.loadVxc(bundleBytes);
          } else if (bundleUrl) {
            const resp = await fetch(bundleUrl);
            if (!resp.ok) throw new Error(`HTTP ${resp.status} loading ${bundleUrl}`);
            const buf = new Uint8Array(await resp.arrayBuffer());
            if (!cancelled) engine.loadVxc(buf);
          }

          let lastMs = performance.now();
          let fpsAccum = 0;
          let fpsFrames = 0;

          const tick = (nowMs: number) => {
            if (cancelled) return;
            const dtMs = Math.min(50, Math.max(1, nowMs - lastMs));
            lastMs = nowMs;
            fpsFrames += 1;
            fpsAccum += dtMs;
            if (fpsAccum >= 500) {
              onFpsSample?.(Math.round((fpsFrames * 1000) / fpsAccum));
              fpsFrames = 0;
              fpsAccum = 0;
            }

            try {
              const evJson = engine.stepAndRender(dtMs);
              if (evJson && onEvents) {
                const parsed = decodeVoxletEvents(evJson);
                if (parsed.length > 0) onEvents(parsed);
              }
            } catch (err) {
              onError?.((err as Error).message);
              return;
            }
            rafId = requestAnimationFrame(tick);
          };
          rafId = requestAnimationFrame(tick);
        } catch (err) {
          if (!cancelled) onError?.((err as Error).message);
        }
      })();

      return () => {
        cancelled = true;
        if (rafId) cancelAnimationFrame(rafId);
        engineRef.current?.free?.();
        engineRef.current = null;
      };
    }, [pixelUpscale]);

    useEffect(() => {
      if (bundleBytes && engineRef.current) {
        try {
          engineRef.current.loadVxc(bundleBytes);
        } catch (err) {
          onError?.((err as Error).message);
        }
      }
    }, [bundleBytes]);

    const initialBundleUrlRef = useRef(bundleUrl);
    useEffect(() => {
      if (!bundleUrl || bundleBytes || !engineRef.current) return;
      if (bundleUrl === initialBundleUrlRef.current) return;
      initialBundleUrlRef.current = bundleUrl;
      let cancelled = false;
      (async () => {
        try {
          const resp = await fetch(bundleUrl);
          if (!resp.ok) throw new Error(`HTTP ${resp.status} loading ${bundleUrl}`);
          const buf = new Uint8Array(await resp.arrayBuffer());
          if (!cancelled) engineRef.current?.loadVxc(buf);
        } catch (err) {
          if (!cancelled) onError?.((err as Error).message);
        }
      })();
      return () => {
        cancelled = true;
      };
    }, [bundleUrl, bundleBytes]);

    useEffect(() => {
      const canvas = canvasRef.current;
      if (!canvas || typeof ResizeObserver === 'undefined') return;
      const obs = new ResizeObserver(() => {
        const dpr = Math.min(window.devicePixelRatio || 1, 2);
        const w = Math.max(64, Math.floor(canvas.clientWidth * dpr));
        const h = Math.max(64, Math.floor(canvas.clientHeight * dpr));
        canvas.width = w;
        canvas.height = h;
        engineRef.current?.resize(w, h);
      });
      obs.observe(canvas);
      return () => obs.disconnect();
    }, []);

    const draggingRef = useRef<{ active: boolean; x: number; y: number; orbit: boolean }>({
      active: false,
      x: 0,
      y: 0,
      orbit: false,
    });

    return (
      <canvas
        ref={canvasRef}
        className={className}
        style={{
          width: '100%',
          height: '100%',
          display: 'block',
          imageRendering: 'pixelated',
          cursor: interactive ? 'grab' : 'default',
          touchAction: 'none',
          ...style,
        }}
        onContextMenu={(e) => e.preventDefault()}
        onPointerDown={(e) => {
          if (!interactive) return;
          const altToggle = e.shiftKey || e.button === 2;
          const orbit = defaultDragMode === 'orbit' ? !altToggle : altToggle;
          draggingRef.current = {
            active: true,
            x: e.clientX,
            y: e.clientY,
            orbit,
          };
          e.currentTarget.setPointerCapture(e.pointerId);
        }}
        onPointerMove={(e) => {
          if (!interactive || !draggingRef.current.active) return;
          const dx = e.clientX - draggingRef.current.x;
          const dy = e.clientY - draggingRef.current.y;
          draggingRef.current.x = e.clientX;
          draggingRef.current.y = e.clientY;
          if (draggingRef.current.orbit) {
            sendPacket({ cmd: 'orbitCamera', dyaw: dx * 0.006, dpitch: dy * 0.005 });
          } else {
            sendPacket({ cmd: 'panCamera', dx: -dx * 0.18, dy: dy * 0.18 });
          }
        }}
        onPointerUp={() => {
          draggingRef.current.active = false;
        }}
        onWheel={(e) => {
          if (!interactive) return;
          e.preventDefault();
          const factor = e.deltaY > 0 ? 1.08 : 0.92;
          sendPacket({ cmd: 'zoomCamera', factor });
        }}
      />
    );
  }
);
