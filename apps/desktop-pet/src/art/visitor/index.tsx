import { mountCourier, type Look } from '../../creation/courier.ts';
import { useEffect, useLayoutEffect, useState, useRef, type RefObject } from 'react';
import { createVoxletLayer, VoxletEffects, VoxletStage, type VoxletStageHandle } from '@voxlet/web';
import { invoke, isTauri } from '@tauri-apps/api/core';
import type { Desktop, Snapshot } from '../../world/runtime.ts';
import type { Life } from '../../life/index.ts';
import type { Mood } from '../../world/schema.ts';
import bundle from './starbridge.vxc?url';
import { Director } from './director.ts';
import { accents } from './accents.ts';
import { Courier, configure, view, type Landmarks } from './courier.ts';
import { overscan } from './pace.ts';
import { screenMotion } from './screen.ts';
import { clamp } from './travel.ts';
import { mountLayer, type LayerState } from '../layer.ts';

type Props = {
  look?: Look;
  onReady: (ready: boolean) => void;
  desktop: Desktop;
  mood?: Mood;
  awake: boolean;
  tap: boolean;
  life: Life;
  paused: boolean;
  request?: Snapshot['performance'];
  gaze: RefObject<{ x: number; y: number; clientX: number } | null>;
  position: (x: number, y: number, clip: string, size: number, pose?: Landmarks) => void;
};

export function Visitor(props: Props) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const stage = useRef<VoxletStageHandle>(null);
  const courier = useRef<Courier | null>(null);
  const surface = useRef<ReturnType<typeof mountLayer> | null>(null);
  const input = useRef(props);
  const [viewState, setViewState] = useState<LayerState>({ phase: 'loading', reason: '' });
  const { position, desktop, life, onReady } = props;
  const [variant, changeVariant] = useState<Uint8Array>();
  const colorKey = JSON.stringify(props.look);
  useEffect(() => {
    if (!props.look) {
      changeVariant(undefined);
      return;
    }
    let active = true;
    void mountCourier(new Uint8Array(), props.look)
      .then((bytes) => {
        if (active) changeVariant(bytes);
      })
      .catch((e) => {
        if (active) desktop.fail(e);
      });
    return () => {
      active = false;
    };
  }, [colorKey, desktop]);
  // The source owns readiness. A palette change loads new bytes into the
  // same stage, while a failed stage can be unmounted and later recreated.
  useLayoutEffect(() => {
    surface.current?.suspend();
    const layer = stage.current?.getCanvasElement()?.parentElement;
    if (layer) layer.style.opacity = '0';
    return () => { courier.current = null; };
  }, [variant]);

  useEffect(() => {
    input.current = props;
    surface.current?.refresh();
  }, [props]);

  useEffect(() => {
    const el = canvas.current;
    if (!el) return;
    const reduce = matchMedia('(prefers-reduced-motion: reduce)');
    const d = new Director(life);
    const batch = new VoxletEffects(1000, 1000);
    let clock = 0;
    let tapped = -Infinity;
    let touch = false;
    let querying = false;
    let target: number | undefined;
    setViewState({ phase: 'loading', reason: '' });
    onReady(false);
    const mounted = mountLayer(el, createVoxletLayer, (state) => {
      if (state.phase === 'failed') {
        courier.current = null;
        const layer = stage.current?.getCanvasElement()?.parentElement;
        if (layer) layer.style.opacity = '0';
        console.warn('Starbridge playback unavailable', state.reason);
        detach();
      }
      setViewState(state);
      onReady(state.phase === 'ready');
    });
    surface.current = mounted;
    const screen = screenMotion(d, el, mounted.refresh);
    const track = (e: PointerEvent) => {
      if (d.chasing) target = screen.cursor(e.clientX);
    };
    const motionChanged = () => {
      screen.recenterDrawing();
      mounted.refresh();
    };
    const resize = new ResizeObserver(mounted.refresh);
    resize.observe(el);
    document.addEventListener('visibilitychange', mounted.refresh);
    reduce.addEventListener('change', motionChanged);
    if (!isTauri()) window.addEventListener('pointermove', track);
    desktop.visitor = () => ({
      ready: mounted.phase === 'ready',
      unavailable: mounted.phase === 'failed' || undefined,
      clip: d.visibleClip,
      model: mounted.phase === 'ready' ? 'starbridge-3d' : undefined,
      peeking: d.peeking,
    });
    let detached = false;
    function detach() {
      if (detached) return;
      detached = true;
      resize.disconnect();
      document.removeEventListener('visibilitychange', mounted.refresh);
      reduce.removeEventListener('change', motionChanged);
      window.removeEventListener('pointermove', track);
      life.cancel();
      screen.dispose();
      position(0, 0, 'idle', 0);
    }

    if (!('gpu' in navigator)) mounted.fail('当前窗口没有 WebGPU，无法显示 3D 伙伴。');
    mounted.start((accentsLayer, _now, elapsed) => {
      const player = stage.current;
      const layer = player?.getCanvasElement()?.parentElement;
      const actor = courier.current;
      if (!player || !layer || !actor || document.hidden || !el.clientWidth) return;
      const size = Math.max(1, Math.round(el.clientWidth * (devicePixelRatio || 1)));
      if (size !== el.width) el.width = el.height = size;
      const { awake, mood = 'idle', gaze, tap, paused, request } = input.current;
      const frozen = paused || screen.held;
      const dt = frozen || reduce.matches ? 0 : clamp(elapsed, 0, 80);
      clock += dt / 1000;
      const space = screen.space;
      const pointer = awake ? gaze.current : null;
      const focus = pointer
        ? { x: clamp((pointer.x - 0.5) * 6.9, -1, 1), y: clamp((pointer.y - 0.26) * 5.2, -1, 1) }
        : null;
      if (tap && !touch) tapped = clock;
      touch = tap;
      if (!d.chasing) target = undefined;
      if (isTauri() && d.chasing && !frozen && !querying) {
        querying = true;
        void invoke<number | null>('visitor_cursor')
          .then((x) => {
            if (x !== null && d.chasing) target = screen.cursor(x * innerWidth);
          })
          .catch(() => {
            target = undefined;
          })
          .finally(() => {
            querying = false;
          });
      }
      if (reduce.matches && !d.carrying) d.still(request, tap);
      else if (!frozen && !d.carrying)
        d.tick(dt, {
          mood,
          notes: desktop.snapshot().book.notes,
          behavior: desktop.snapshot().book.world.creation?.behavior,
          tap,
          over: awake,
          request,
          target,
          pointer: pointer ? screen.cursor(pointer.clientX) : undefined,
          space,
          now: Date.now(),
        });
      const drawing = actor.draw(player, d, dt, tap, focus, reduce.matches);
      if (!drawing) return false;
      accents(batch, d, drawing, clock, clock - tapped);
      if (!accentsLayer.draw(batch)) return false;
      layer.style.opacity = '1';
      const f = screen.present(frozen || reduce.matches);
      position(f.localX, f.localY, d.visibleClip, space.size, drawing);
      return true;
    }, () => {
      if (reduce.matches || input.current.paused) return null;
      const active = d.carrying || input.current.awake || clock - tapped < 1.4 || d.clip !== 'idle';
      const resting = d.clip === 'sleep' && d.time > 4500;
      return 1000 / (resting ? 12 : active ? 60 : 30) - 1;
    });
    return () => {
      surface.current = null;
      mounted.dispose();
      desktop.visitor = undefined;
      onReady(false);
      detach();
    };
  }, [position, desktop, life, onReady]);

  return (
    <div className="visitor" aria-hidden={viewState.phase === 'ready' || undefined}>
      <canvas
        ref={canvas}
        width={500}
        height={500}
        aria-hidden="true"
        style={{ visibility: viewState.phase === 'ready' ? 'visible' : 'hidden' }}
      />
      {viewState.phase !== 'failed' && (
        <VoxletStage
          ref={stage}
          className="visitor-stage"
          bundleUrl={variant ? undefined : bundle}
          bundleBytes={variant}
          transparent
          rawSurfelColor
          interactive={false}
          renderSize={view}
          pixelUpscale={1}
          style={{
            position: 'absolute',
            top: '50%',
            left: '50%',
            transform: 'translate(-50%, -50%)',
            width: overscan * 100 + '%',
            height: overscan * 100 + '%',
            imageRendering: 'auto',
          }}
          onSourceLoaded={() => {
            const player = stage.current;
            const mounted = surface.current;
            if (!player || !mounted) return;
            try {
              configure(player);
              if (mounted.phase === 'failed') return;
              courier.current = new Courier();
              mounted.refresh();
            } catch (error) {
              mounted.fail(error);
            }
          }}
          onError={(reason) => surface.current?.fail(reason)}
        />
      )}
      {viewState.phase === 'failed' && (
        <div
          className="art-loading"
          data-hit=""
          role="alert"
          style={{ position: 'absolute', inset: 0, margin: 'auto', pointerEvents: 'auto' }}
        >
          <strong>无法启动 GPU 渲染</strong>
          {viewState.reason && <span>{viewState.reason}</span>}
        </div>
      )}
    </div>
  );
}
