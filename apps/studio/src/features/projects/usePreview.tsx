import React, { useCallback, useEffect, useRef, useState } from 'react';
import type { VoxletStoryboardSequence as Board } from '@voxlet/web';
import { IconStop, useI18n } from '../../shared';
import { sampleTimes } from '../../playback';
import { frameSize } from './sequence';
import type { FrameSize, Performance } from './performance';

export function usePreview(onError: (reason: unknown) => void) {
  const { tr } = useI18n();
  const [playing, setPlaying] = useState(false);
  const [playhead, setPlayhead] = useState(0);
  const surface = useRef<HTMLDivElement>(null);
  const current = useRef<AbortController | null>(null);

  const stop = useCallback(() => {
    current.current?.abort();
    current.current = null;
    setPlaying(false);
    setPlayhead(0);
  }, []);
  useEffect(() => () => current.current?.abort(), []);

  const play = async (
    board: Board, create: (size: FrameSize, signal: AbortSignal) => Promise<Performance>,
    still?: { ms: number; canvas: React.RefObject<HTMLCanvasElement | null> },
  ) => {
    stop();
    const task = new AbortController();
    current.current = task;
    const { signal } = task;
    setPlaying(true);
    try {
      const samples = sampleTimes(board.duration_ms, board.fps);
      const performance = await create(frameSize(board.aspect), signal);
      if (signal.aborted) { performance.close(); return; }
      let frame = 0;
      signal.addEventListener('abort', () => {
        cancelAnimationFrame(frame);
        performance.close();
      }, { once: true });
      let start: number | undefined;
      let index = 0;
      const draw = (now: number) => {
        try {
          if (!surface.current) return stop();
          if (start === undefined) {
            start = now;
            performance.canvas.style.cssText = 'width:100%;height:100%;object-fit:contain;position:absolute;inset:0';
            surface.current.appendChild(performance.canvas);
          }
          const elapsed = now - start;
          if (elapsed >= board.duration_ms && index === samples.length) return stop();
          // Catch up without skipping simulation steps. The exporter visits the same samples.
          while (index < samples.length && samples[index].time <= elapsed) {
            const time = samples[index++].time;
            performance.render(time);
            // Capture the same logical sample in both versions before the
            // next step or renderer disposal. No extra render or GPU session.
            if (still && time === still.ms && still.canvas.current) {
              const poster = still.canvas.current;
              const ctx = poster.getContext('2d');
              if (ctx) {
                ctx.clearRect(0, 0, poster.width, poster.height);
                ctx.drawImage(performance.canvas, 0, 0, poster.width, poster.height);
                poster.dataset.captured = 'true';
              }
            }
          }
          setPlayhead(samples[index - 1].time);
          frame = requestAnimationFrame(draw);
        } catch (error) {
          if (!signal.aborted) { stop(); onError(error); }
        }
      };
      frame = requestAnimationFrame(draw);
    } catch (error) {
      if (!signal.aborted) { stop(); onError(error); }
    }
  };

  const overlay = playing ? <div style={{ position: 'absolute', inset: 0, zIndex: 16, background: 'var(--vx-preview-bg, #101216)' }}>
    <div ref={surface} style={{ position: 'absolute', inset: 0 }} />
    <button type="button" className="vx-btn" onClick={stop}
      style={{ position: 'absolute', left: 12, top: 12, fontVariantNumeric: 'tabular-nums' }}>
      <IconStop size={12} />{tr('Stop preview', '停止预览')} · {(playhead / 1000).toFixed(2)} s
    </button>
  </div> : null;
  return { play, stop, playing, playhead, overlay };
}
