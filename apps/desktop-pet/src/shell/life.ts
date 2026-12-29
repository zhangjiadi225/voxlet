import { useCallback, useEffect, useLayoutEffect, useRef, useState, type RefObject } from 'react';
import { invoke, isTauri } from '@tauri-apps/api/core';
import type { Landmarks } from '../art/visitor/courier.ts';
import type { Point } from '../art/visitor/travel.ts';
import type { Mood } from '../world/schema.ts';

export const drag = () => {
  window.dispatchEvent(new Event('voxlet-drag'));
  if (isTauri())
    void invoke('start_window_drag')
      .catch(() => {})
      .finally(() => window.dispatchEvent(new Event('voxlet-drop')));
  else window.dispatchEvent(new Event('voxlet-drop'));
};
export const quit = () => {
  if (isTauri()) void invoke('quit_app');
  else window.close();
};
// CSS pointer-events cannot pass a click through a native always-on-top window.
// Measure only the active surfaces, including the hover controls when visible.
export function useWindow(root: RefObject<HTMLElement | null>) {
  const measureRegions = useRef<() => void>(() => {});
  useLayoutEffect(() => {
    const el = root.current;
    if (!el || !isTauri()) return;
    let sent = '';
    const measure = () => {
      const regions = Array.from(el.querySelectorAll<HTMLElement>('[data-hit]'), (node) => {
        const r = node.getBoundingClientRect();
        return [r.left / innerWidth, r.top / innerHeight, r.right / innerWidth, r.bottom / innerHeight];
      });
      const key = JSON.stringify(regions);
      if (regions.length && key !== sent) {
        sent = key;
        void invoke('set_pet_hit_regions', { regions });
      }
    };
    const resize = new ResizeObserver(measure);
    const refresh = () => {
      resize.disconnect();
      resize.observe(el);
      el.querySelectorAll('[data-hit]').forEach((node) => resize.observe(node));
      measure();
    };
    const layout = new MutationObserver(refresh);
    layout.observe(el, {
      childList: true,
      subtree: true,
      attributes: true,
      attributeFilter: ['data-hit', 'open'],
    });
    measureRegions.current = measure;
    refresh();
    return () => {
      measureRegions.current = () => {};
      layout.disconnect();
      resize.disconnect();
    };
  }, [root]);
  // Translations do not trigger ResizeObserver. Keep the native hit regions
  // attached to the visitor and the hover dock throughout each stride.
  return useCallback(
    (x: number, y: number, clip: string, size: number, pose?: Landmarks) => {
      const island = root.current?.querySelector<HTMLElement>('.island');
      if (!island) return;
      // Confirmation controls must stay inside the webview even when
      // the interrupted visitor was peeking around the edge of the desktop.
      island.style.translate = !island.matches('.reviewing,.place') && (x || y) ? x + 'px ' + y + 'px' : '';
      if (island.dataset.clip !== clip) island.dataset.clip = clip;
      if (pose) {
        const box = (part: string, marginX: number, marginY: number, ...points: Point[]) => {
          const node = island.querySelector<HTMLElement>('.touch .' + part);
          if (!node) return;
          const xs = points.map((point) => point.x),
            ys = points.map((point) => point.y);
          const percent = (v: number) => Math.round(v / 5) / 2 + '%';
          node.style.inset = [
            percent(Math.min(...ys) - marginY),
            percent(1000 - Math.max(...xs) - marginX),
            percent(1000 - Math.max(...ys) - marginY),
            percent(Math.min(...xs) - marginX),
          ].join(' ');
        };
        box('horns', 127, 141, pose.face);
        box('arms', 86, 68, pose.shoulder, pose.hip, pose.hand);
        box('lamp', 53, 83, pose.lamp);
        box('feet', 62, 65, pose.left, pose.right, pose.hip);
        island.style.setProperty('--pet-x', x + 'px');
        // While peeking the boots are offscreen. Keep the controls just below the face.
        const dockTop = clip === 'peek' ? pose.face.y / 1000 + 0.12 : 0.91;
        const above = y + size * (dockTop - 0.5) + 52 > innerHeight / 2;
        const shift = above ? -(size * 0.84 + 44) : (dockTop - 0.91) * size;
        island.style.setProperty('--dock-y', shift + 'px');
      }
      measureRegions.current();
    },
    [root]
  );
}

const moods: Record<string, Mood> = {
  idle: 'idle',
  thinking: 'think',
  coding: 'read',
  talking: 'talk',
  celebrate: 'happy',
  creating: 'talk',
  waiting: 'think',
  done: 'happy',
  error: 'quiet',
  sleeping: 'sleep',
};
// Legacy SSE carries temporary expression only. It has no path to the world writer.
export function useSignal() {
  const [signal, setSignal] = useState<Mood>();
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout>;
    const respond = (event: Event) => {
      const key = (event as CustomEvent<string>).detail;
      if (!Object.hasOwn(moods, key)) return;
      clearTimeout(timer);
      setSignal(key === 'idle' ? undefined : moods[key]);
      timer = setTimeout(() => setSignal(undefined), key === 'done' ? 2500 : 12000);
    };
    window.addEventListener('voxlet-activity', respond);
    const bridge = new URLSearchParams(location.search).get('bridge') ?? 'http://127.0.0.1:4729';
    let stream: EventSource;
    try {
      stream = new EventSource(bridge.endsWith('/events') ? bridge : bridge.replace(/\/+$/, '') + '/events');
    } catch {
      return () => {
        clearTimeout(timer);
        window.removeEventListener('voxlet-activity', respond);
      };
    }
    stream.onmessage = (e) => {
      try {
        const data = JSON.parse(e.data);
        const ttl = Math.max(800, Math.min(60000, Number(data.durationMs) || 4500));
        if (data.timestamp && Date.now() - data.timestamp > ttl) return;
        const mood = Object.hasOwn(moods, data.state) ? moods[data.state] : undefined;
        if (!mood) return;
        clearTimeout(timer);
        setSignal(mood);
        timer = setTimeout(() => setSignal(undefined), ttl);
      } catch {
        /* Ignore malformed notifications. */
      }
    };
    return () => {
      window.removeEventListener('voxlet-activity', respond);
      stream.close();
      clearTimeout(timer);
    };
  }, []);
  return signal;
}
