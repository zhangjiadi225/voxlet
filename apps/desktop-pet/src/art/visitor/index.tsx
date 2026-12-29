import { mountCourier, type Look } from '../../creation/courier.ts';
import { useEffect, useState, useRef, type RefObject } from 'react';
import { VoxletStage, type VoxletStageHandle } from '@voxlet/web';
import { invoke, isTauri } from '@tauri-apps/api/core';
import type { Desktop, Snapshot } from '../../world/runtime.ts';
import type { Life } from '../../life/index.ts';
import type { Mood } from '../../world/schema.ts';
import master from './lamplighter.png';
import firstFrame from './starbridge.png';
import bundle from './starbridge.vxc?url';
import { draw } from './draw.ts';
import { Director } from './director.ts';
import { accents } from './accents.ts';
import { Courier, configure, view, type Landmarks } from './courier.ts';
import { overscan } from './pace.ts';
import { screenMotion } from './screen.ts';
import { clamp } from './travel.ts';

type Props = {
  look?: Look;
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
  const loading = useRef<HTMLImageElement>(null);
  const stage = useRef<VoxletStageHandle>(null);
  const status = useRef<'loading' | 'ready' | 'failed'>('loading');
  const input = useRef(props);
  const refresh = useRef<() => void>(() => {});
  const { position, desktop, life } = props;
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
  useEffect(() => {
    input.current = props;
    refresh.current();
  }, [props]);

  function failed(reason: unknown) {
    if (status.current === 'failed') return;
    status.current = 'failed';
    life.cancel();
    console.warn('Starbridge playback unavailable', reason);
    refresh.current();
  }

  useEffect(() => {
    const el = canvas.current!;
    const c = el.getContext('2d');
    if (!c) return;
    const reduce = matchMedia('(prefers-reduced-motion: reduce)');
    const art = new Image();
    const d = new Director(life);
    const courier = new Courier();
    let clock = 0,
      last = performance.now(),
      animation = 0;
    let tapped = -Infinity,
      touch = false,
      querying = false;
    let target: number | undefined;
    const screen = screenMotion(d, el, () => refresh.current());
    const track = (e: PointerEvent) => {
      if (d.chasing) target = screen.cursor(e.clientX);
    };
    if (!isTauri()) window.addEventListener('pointermove', track);
    desktop.visitor = () => ({
      ready: status.current === 'ready',
      unavailable: status.current === 'failed' || undefined,
      clip: d.visibleClip,
      model: status.current === 'ready' ? 'starbridge-3d' : undefined,
      peeking: d.peeking,
    });
    function paint(now: number) {
      const { awake, mood = 'idle', gaze, tap, paused, request } = input.current;
      const frozen = paused || screen.held;
      const dt = frozen || reduce.matches ? 0 : clamp(now - last, 0, 80);
      last = now;
      clock += dt / 1000;
      const space = screen.space;
      const pointer = awake ? gaze.current : null;
      const focus = pointer
        ? { x: clamp((pointer.x - 0.5) * 6.9, -1, 1), y: clamp((pointer.y - 0.26) * 5.2, -1, 1) }
        : null;
      if (tap && !touch) tapped = clock;
      touch = tap;
      const player = stage.current;
      const layer = player?.getCanvasElement()?.parentElement;
      if (status.current === 'failed') {
        if (layer) layer.style.opacity = '0';
        if (!art.src) art.src = master;
        if (art.naturalWidth) {
          if (loading.current) loading.current.hidden = true;
          draw(c!, art, clock, {
            mood,
            gazeX: focus?.x ?? 0,
            gazeY: focus?.y ?? 0,
            attention: Number(awake),
            tap: clock - tapped,
            reduced: reduce.matches,
          });
        }
        position(0, 0, 'idle', space.size);
        return;
      }
      if (status.current !== 'ready' || !layer || !player) return;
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
      let drawing: Landmarks | null;
      try {
        drawing = courier.draw(player, d, dt, tap, focus, reduce.matches);
        if (!drawing) return;
      } catch (e) {
        failed(e);
        return;
      }
      if (loading.current && !loading.current.hidden) loading.current.hidden = true;
      layer.style.opacity = '1';
      accents(c!, d, drawing, clock, clock - tapped);
      const f = screen.present(frozen || reduce.matches);
      position(f.localX, f.localY, d.visibleClip, space.size, drawing);
    }
    function tick(now: number) {
      const active = d.carrying || input.current.awake || clock - tapped < 1.4 || d.clip !== 'idle';
      const resting = d.clip === 'sleep' && d.time > 4500;
      if (now - last >= 1000 / (resting ? 12 : active ? 60 : 30) - 1) paint(now);
      animation = requestAnimationFrame(tick);
    }
    function reset() {
      cancelAnimationFrame(animation);
      if (document.hidden || !el.clientWidth) return;
      const size = Math.round(el.clientWidth * devicePixelRatio);
      if (size !== el.width) el.width = el.height = size;
      last = performance.now();
      paint(last);
      if (!reduce.matches && !input.current.paused) animation = requestAnimationFrame(tick);
    }
    refresh.current = reset;
    const resize = new ResizeObserver(reset);
    resize.observe(el);
    art.onload = reset;
    document.addEventListener('visibilitychange', reset);
    const motionChanged = () => {
      screen.recenterDrawing();
      reset();
    };
    reduce.addEventListener('change', motionChanged);
    reset();
    return () => {
      refresh.current = () => {};
      art.onload = null;
      desktop.visitor = undefined;
      life.cancel();
      screen.dispose();
      resize.disconnect();
      window.removeEventListener('pointermove', track);
      document.removeEventListener('visibilitychange', reset);
      reduce.removeEventListener('change', motionChanged);
      cancelAnimationFrame(animation);
      position(0, 0, 'idle', 0);
    };
  }, [position, desktop, life]);

  return (
    <div className="visitor" aria-hidden="true">
      <img
        ref={loading}
        src={firstFrame}
        alt=""
        draggable={false}
        style={{
          position: 'absolute',
          width: overscan * 100 + '%',
          left: '50%',
          top: '50%',
          transform: 'translate(-50%, -50%)',
        }}
      />
      <canvas ref={canvas} width={500} height={500} />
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
          if (!player) return;
          configure(player);
          if (status.current === 'failed') return;
          status.current = 'ready';
          refresh.current();
        }}
        onError={failed}
      />
    </div>
  );
}
