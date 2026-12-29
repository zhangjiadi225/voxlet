import { useCallback, useEffect, useRef, useState } from 'react';
import { voxletCanvasPoint } from '@voxlet/web/runtime';
import { loadStudioWasm } from '../../../shared/studioWasm';
import { createSessionPerformance, type SessionPerformance } from '../sessionPerformance';
import type { FrameSize } from '../performance';
import { createSessionCapture } from './capture';
import type { SessionDocument } from './document';

type Capture = Awaited<ReturnType<typeof createSessionCapture>>;

export function useSessionStage(doc: SessionDocument | undefined, capture: Uint8Array | undefined, size: FrameSize) {
  const surface = useRef<HTMLDivElement>(null);
  const player = useRef<SessionPerformance | null>(null);
  const recorder = useRef<Capture | null>(null);
  const clock = useRef(0);
  const [position, show] = useState(0);
  const [ready, setReady] = useState(false);
  const [playing, play] = useState(false);
  const [error, setError] = useState('');
  const [retryId, retry] = useState(0);
  const close = useCallback(() => {
    player.current?.close();
    player.current = null;
    recorder.current?.close();
    recorder.current = null;
    setReady(false);
    play(false);
  }, []);
  const fail = useCallback((reason: unknown) => {
    close();
    setError(String(reason));
  }, [close]);
  // Switching sources sets the new playhead without seeking the old renderer.
  const setPosition = useCallback((time: number) => {
    clock.current = time;
    show(time);
  }, []);
  const seek = useCallback((time: number) => {
    if (!Number.isFinite(time)) return;
    try {
      const stage = player.current;
      const next = Math.max(0, Math.min(time, stage?.durationMs ?? time));
      stage?.render(next);
      setPosition(next);
    } catch (reason) { fail(reason); }
  }, [fail, setPosition]);

  const bytes = doc?.bytes;
  const data = doc?.cut;
  useEffect(() => {
    setError('');
    if (!capture && (!bytes || !data)) return;
    const task = new AbortController();
    const { signal } = task;
    async function open() {
      const mod = await loadStudioWasm();
      signal.throwIfAborted();
      const stage = capture
        ? await createSessionCapture(mod, capture, size, signal)
        : await createSessionPerformance(mod, bytes!, data!, size, signal);
      if (signal.aborted || !surface.current) { stage.close(); return; }
      surface.current.replaceChildren(stage.canvas);
      if ('tap' in stage) {
        recorder.current = stage;
        setPosition(0);
        play(true);
      } else {
        player.current = stage;
        const next = Math.min(clock.current, stage.durationMs);
        stage.render(next);
        setPosition(next);
      }
      setReady(true);
    }
    void open().catch(reason => { if (!signal.aborted) fail(reason); });
    return () => { task.abort(); close(); };
  }, [bytes, data, capture, size.width, size.height, close, fail, retryId, setPosition]);

  useEffect(() => {
    if (!playing || !ready) return;
    let handle = 0;
    const origin = performance.now() - clock.current;
    const tick = (now: number) => {
      const record = recorder.current;
      const stage = player.current;
      if (!record && !stage) return;
      try {
        // Use absolute clock boundaries. Pausing excludes editor idle time.
        const duration = stage?.durationMs ?? 60_000;
        const next = Math.min(duration, Math.max(clock.current, Math.floor(now - origin)));
        if (next > clock.current) {
          if (record) record.step(next - clock.current);
          else stage!.render(next);
          setPosition(next);
        }
        if (next >= duration) play(false);
        else handle = requestAnimationFrame(tick);
      } catch (reason) { fail(reason); }
    };
    handle = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(handle);
  }, [playing, ready, fail, setPosition]);

  function tap(x: number, y: number) {
    const record = recorder.current;
    if (!record) return;
    const point = voxletCanvasPoint(x, y, record.canvas.getBoundingClientRect());
    if (!point || Math.abs(point.ndcX) > 1 || Math.abs(point.ndcY) > 1) return;
    try { return record.tap(point.ndcX, point.ndcY); }
    catch (reason) { fail(reason); }
  }

  function finish() {
    try {
      const result = recorder.current?.finish();
      close();
      return result;
    } catch (reason) { fail(reason); }
  }

  return { surface, ready, position, playing, play, seek, setPosition, tap, finish, error, retry: () => retry(n => n + 1) };
}
