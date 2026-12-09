import React, { useEffect, useImperativeHandle, useRef } from 'react';
import {
  VoxletActorController,
  defaultRegistry,
  type ActorRigSpec,
  type CharacterSpec,
  type EvaluatedFrame,
  type FlexiblePalette,
  type MotionClip,
  type PaletteSlots,
  type RenderMode,
  type RenderStyleOptions,
  type ThemeMode,
  type ViewCamera,
} from '@voxlet/core';
import type { RenderPlugin } from './extensions.js';
import { renderVoxletToCanvas } from './renderer.js';
import { sharedScheduler } from './scheduler.js';

export interface VoxletCanvasHandle {
  setState: (stateId: string) => void;
  dispatch: (commandId: string) => void;
  runSequence: (commandIds: string[]) => void;
  getController: () => VoxletActorController;
  resetTurntable: () => void;
}

export interface VoxletCanvasProps {
  size?: number;
  rig?: ActorRigSpec;
  character?: CharacterSpec;
  palette?: PaletteSlots | FlexiblePalette;
  paletteId?: string;
  theme?: ThemeMode;
  stateId?: string;
  renderMode?: RenderMode;
  camera?: ViewCamera;
  renderStyle?: RenderStyleOptions;
  plugins?: RenderPlugin[];
  artTickHz?: number;
  reduceMotion?: boolean;
  interactiveTurntable?: boolean;
  autoTurntable?: boolean;
  paused?: boolean;
  scrubTimeMs?: number | null;
  explode?: number;
  speedScale?: number;
  ampScale?: number;
  showGuides?: boolean;
  overrideClip?: MotionClip | null;
  layerMute?: Partial<Record<'L0' | 'L1' | 'L2' | 'L3' | 'L4' | 'L5', boolean>>;
  onFrameSample?: (frame: EvaluatedFrame, fps: number) => void;
  onClick?: () => void;
  className?: string;
  style?: React.CSSProperties;
}

export const VoxletCanvas = React.forwardRef<VoxletCanvasHandle, VoxletCanvasProps>(
  function VoxletCanvas(props, ref) {
    const {
      size = 64,
      rig: rigProp,
      character: charProp,
      palette: paletteProp,
      paletteId,
      theme = 'dark',
      stateId = 'rest',
      renderMode = 'stack',
      camera,
      renderStyle,
      plugins,
      artTickHz,
      reduceMotion = false,
      interactiveTurntable = false,
      autoTurntable = false,
      paused = false,
      scrubTimeMs = null,
      explode = 0,
      speedScale = 1,
      ampScale = 1,
      showGuides = false,
      overrideClip = null,
      layerMute,
      onFrameSample,
      onClick,
      className,
      style,
    } = props;

    const resolvedPalette =
      paletteProp ??
      (paletteId ? defaultRegistry.getPalette(paletteId)?.[theme] : undefined);

    const hostRef = useRef<HTMLDivElement | null>(null);
    const canvasRef = useRef<HTMLCanvasElement | null>(null);
    const visibleRef = useRef(true);
    const controllerRef = useRef<VoxletActorController | null>(null);

    if (!controllerRef.current) {
      controllerRef.current = new VoxletActorController(
        rigProp ?? charProp ?? null,
        stateId,
        defaultRegistry.getGlobalClipsMap(),
        typeof performance !== 'undefined' ? performance.now() : 0
      );
    }

    const yawOffsetRef = useRef(0);
    const yawVelRef = useRef(0);
    const draggingRef = useRef(false);
    const lastDragXRef = useRef(0);
    const lastDragTimeRef = useRef(0);
    const frozenNowRef = useRef<number | null>(null);
    const latestPropsRef = useRef(props);
    latestPropsRef.current = props;

    useEffect(() => {
      if (paused) {
        frozenNowRef.current = performance.now();
      } else {
        frozenNowRef.current = null;
      }
    }, [paused]);

    useEffect(() => {
      if (rigProp) {
        controllerRef.current?.setRig(rigProp);
      } else if (charProp) {
        controllerRef.current?.setCharacter(charProp);
      } else {
        controllerRef.current?.setRig(null);
      }
    }, [rigProp, charProp]);

    useEffect(() => {
      const now = typeof performance !== 'undefined' ? performance.now() : 0;
      controllerRef.current?.setState(stateId, now);
    }, [stateId]);

    useImperativeHandle(
      ref,
      () => ({
        setState: (nextState: string) => {
          controllerRef.current?.setState(nextState, performance.now());
        },
        dispatch: (commandId: string) => {
          controllerRef.current?.dispatch(commandId, performance.now());
        },
        runSequence: (commandIds: string[]) => {
          controllerRef.current?.runSequence(commandIds, performance.now());
        },
        getController: () => controllerRef.current!,
        resetTurntable: () => {
          yawOffsetRef.current = 0;
          yawVelRef.current = 0;
        },
      }),
      []
    );

    useEffect(() => {
      const host = hostRef.current;
      if (!host || typeof IntersectionObserver === 'undefined') return;
      const obs = new IntersectionObserver(
        (entries) => {
          visibleRef.current = entries[0]?.isIntersecting ?? true;
        },
        { threshold: 0.05 }
      );
      obs.observe(host);
      return () => obs.disconnect();
    }, []);

    useEffect(() => {
      let lastTickMs = performance.now();

      const drawOnce = (nowMs: number, fps = 60) => {
        const canvas = canvasRef.current;
        const ctrl = controllerRef.current;
        if (!canvas || !ctrl || !visibleRef.current) return;

        const curProps = latestPropsRef.current;
        const dt = Math.min(0.05, Math.max(0.001, (nowMs - lastTickMs) / 1000));
        lastTickMs = nowMs;

        if (!draggingRef.current && Math.abs(yawVelRef.current) > 0.002) {
          yawOffsetRef.current += yawVelRef.current * dt;
          yawVelRef.current *= Math.pow(0.05, dt);
        }

        const effectiveNow =
          curProps.scrubTimeMs !== null && curProps.scrubTimeMs !== undefined
            ? curProps.scrubTimeMs
            : curProps.paused
              ? (frozenNowRef.current ?? nowMs)
              : nowMs;

        const frame = ctrl.sample({
          nowMs: effectiveNow,
          reduceMotion: curProps.reduceMotion,
          customYawOffset: yawOffsetRef.current,
          autoTurntable: curProps.autoTurntable,
          speedScale: curProps.speedScale,
          ampScale: curProps.ampScale,
          overrideClip: curProps.overrideClip,
          overrideElapsedMs: curProps.scrubTimeMs ?? undefined,
        });

        const curTheme = curProps.theme ?? 'dark';
        const curPalette =
          curProps.palette ??
          (curProps.paletteId
            ? defaultRegistry.getPalette(curProps.paletteId)?.[curTheme]
            : resolvedPalette);
        const hz = curProps.renderStyle?.artTickHz ?? curProps.artTickHz ?? 8;

        renderVoxletToCanvas(canvas, {
          size: curProps.size ?? 64,
          rig: curProps.rig,
          character: curProps.rig ? undefined : curProps.character,
          palette: curPalette,
          theme: curTheme,
          renderMode: curProps.renderMode ?? 'stack',
          camera: curProps.camera,
          renderStyle: curProps.renderStyle,
          plugins: curProps.plugins,
          frame,
          explode: curProps.explode ?? 0,
          layerMute: curProps.layerMute,
          showGuides: curProps.showGuides,
          reduceMotion: curProps.reduceMotion,
          artTick: Math.floor((effectiveNow / 1000) * hz),
        });

        curProps.onFrameSample?.(frame, fps);
      };

      const unsub = sharedScheduler.subscribe((nowMs, fps) => {
        drawOnce(nowMs, fps);
      });
      drawOnce(performance.now(), 60);
      return unsub;
    }, [rigProp, charProp, resolvedPalette]);

    const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
      if (!interactiveTurntable) return;
      draggingRef.current = true;
      lastDragXRef.current = e.clientX;
      lastDragTimeRef.current = performance.now();
      yawVelRef.current = 0;
      e.currentTarget.setPointerCapture(e.pointerId);
    };

    const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
      if (!draggingRef.current || !interactiveTurntable) return;
      const dx = e.clientX - lastDragXRef.current;
      const now = performance.now();
      const dt = Math.max(0.008, (now - lastDragTimeRef.current) / 1000);
      yawOffsetRef.current += dx * 0.024;
      yawVelRef.current = ((dx * 0.024) / dt) * 0.25;
      lastDragXRef.current = e.clientX;
      lastDragTimeRef.current = now;
    };

    const handlePointerUp = () => {
      draggingRef.current = false;
    };

    return (
      <div
        ref={hostRef}
        className={className}
        onClick={onClick}
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onPointerCancel={handlePointerUp}
        style={{
          position: 'relative',
          display: 'inline-grid',
          placeItems: 'center',
          width: `${size}px`,
          height: `${size}px`,
          flexShrink: 0,
          overflow: 'visible',
          userSelect: 'none',
          cursor: interactiveTurntable ? 'grab' : onClick ? 'pointer' : 'default',
          ...style,
        }}
      >
        <canvas
          ref={canvasRef}
          style={{
            position: 'absolute',
            display: 'block',
            pointerEvents: 'none',
            imageRendering: 'pixelated',
          }}
        />
      </div>
    );
  }
);
