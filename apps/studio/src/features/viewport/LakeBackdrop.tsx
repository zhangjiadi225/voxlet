import React from 'react';
import { loadStudioWasm } from '../../shared/studioWasm';
import { createLakeBackdrop, type LakeBackdropRenderer } from '../exporter/lake';

export interface LakeBackdropProps {
  nightBlend: number;
  hidden?: boolean;
  onError?: (message: string) => void;
}

function measureCanvas(canvas: HTMLCanvasElement): [number, number] | null {
  const rect = canvas.getBoundingClientRect();
  if (!(rect.width > 0 && rect.height > 0)) return null;
  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  return [
    Math.max(16, Math.round(rect.width * dpr)),
    Math.max(16, Math.round(rect.height * dpr)),
  ];
}

export const LakeBackdrop: React.FC<LakeBackdropProps> = ({
  nightBlend,
  hidden = false,
  onError,
}) => {
  const canvasRef = React.useRef<HTMLCanvasElement | null>(null);
  const rendererRef = React.useRef<LakeBackdropRenderer | null>(null);
  const nightRef = React.useRef(nightBlend);
  nightRef.current = nightBlend;
  const hiddenRef = React.useRef(hidden);
  hiddenRef.current = hidden;
  const onErrorRef = React.useRef(onError);
  onErrorRef.current = onError;
  const recoveredRef = React.useRef(false);
  const paintRef = React.useRef<() => void>(() => {});
  const [attempt, setAttempt] = React.useState(0);

  React.useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const initial = measureCanvas(canvas);
    if (initial) {
      canvas.width = initial[0];
      canvas.height = initial[1];
    }

    const controller = new AbortController();
    const { signal } = controller;
    let disposed = false;
    let rafId = 0;
    let missed = false;

    const paint = () => {
      if (disposed || hiddenRef.current) return;
      const renderer = rendererRef.current;
      if (!renderer) return;
      const size = measureCanvas(canvas);
      if (!size) return;
      try {
        const drawn = renderer.draw(size[0], size[1], nightRef.current);
        if (drawn) {
          recoveredRef.current = false;
          missed = false;
        } else if (!document.hidden) {
          if (missed) throw Error('Unable to present lake backdrop');
          missed = true;
          schedulePaint();
        }
      } catch (err) {
        rendererRef.current = null;
        renderer.close();
        if (disposed) return;
        if (!recoveredRef.current) {
          recoveredRef.current = true;
          setAttempt((n) => n + 1);
        } else {
          onErrorRef.current?.(err instanceof Error ? err.message : String(err));
        }
      }
    };

    const schedulePaint = () => {
      if (disposed || rafId) return;
      rafId = requestAnimationFrame(() => {
        rafId = 0;
        paint();
      });
    };

    const handleVisibility = () => {
      if (!document.hidden) {
        missed = false;
        schedulePaint();
      }
    };

    const handleResize = () => {
      missed = false;
      schedulePaint();
    };

    paintRef.current = () => {
      missed = false;
      paint();
    };

    const observer = typeof ResizeObserver === 'function' ? new ResizeObserver(handleResize) : null;
    observer?.observe(canvas);
    window.addEventListener('resize', handleResize);
    document.addEventListener('visibilitychange', handleVisibility);

    void (async () => {
      const wasm = await loadStudioWasm();
      signal.throwIfAborted();
      const next = await createLakeBackdrop(canvas, wasm, signal);
      if (disposed || signal.aborted) {
        next.close();
        return;
      }
      rendererRef.current = next;
      paint();
    })().catch((err) => {
      if (disposed || signal.aborted || (err as Error)?.name === 'AbortError') return;
      onErrorRef.current?.(err instanceof Error ? err.message : String(err));
    });

    return () => {
      disposed = true;
      paintRef.current = () => {};
      controller.abort();
      if (rafId) cancelAnimationFrame(rafId);
      observer?.disconnect();
      window.removeEventListener('resize', handleResize);
      document.removeEventListener('visibilitychange', handleVisibility);
      rendererRef.current?.close();
      rendererRef.current = null;
    };
  }, [attempt]);

  React.useEffect(() => {
    if (!hidden) paintRef.current();
  }, [nightBlend, hidden]);

  return (
    <canvas
      key={attempt}
      ref={canvasRef}
      aria-hidden="true"
      style={{
        position: 'absolute',
        inset: 0,
        width: '100%',
        height: '100%',
        display: 'block',
        pointerEvents: 'none',
        visibility: hidden ? 'hidden' : undefined,
      }}
    />
  );
};
