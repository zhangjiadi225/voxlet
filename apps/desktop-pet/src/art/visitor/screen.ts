import { invoke, isTauri } from '@tauri-apps/api/core';
import type { Director } from './director.ts';
import { bounds, clamp, ease, type Point, type Space } from './travel.ts';

// Split a single desktop trajectory between native window motion and a
// residual translation within it. A local preview uses the same trajectory.
export function frame(point: Point, space: Space, width: number, height: number) {
  const mx = Math.max(0, (space.width - width) / 2),
    my = Math.max(0, (space.height - height) / 2);
  const x = Math.round(clamp(point.x, -mx, mx)),
    y = Math.round(clamp(point.y, -my, my));
  return { x, y, localX: point.x - x, localY: point.y - y };
}

export function screenMotion(d: Director, canvas: HTMLCanvasElement, refresh: () => void) {
  let space: Space = { width: innerWidth, height: innerHeight, size: canvas.clientWidth };
  let origin = [0, 0],
    generation = 0;
  let offset = { x: 0, y: 0 };
  let pending = false,
    dragging = false,
    holding = false,
    ready = false,
    native = isTauri();
  function local(x: number, y: number) {
    const b = bounds(space);
    d.place(clamp(x + offset.x, -b.x, b.x), clamp(y + offset.y, -b.y, b.y));
    ready = true;
    refresh();
  }
  async function sync() {
    const ticket = ++generation;
    ready = false;
    if (d.carrying) release();
    if (native) {
      try {
        const [width, height, x, y] = await invoke<number[]>('visitor_space');
        if (ticket !== generation) return;
        space = { width, height, size: canvas.clientWidth };
        origin = [x, y];
        local(x, y);
        return;
      } catch {
        if (ticket !== generation) return;
        native = false;
      }
    }
    space = { width: innerWidth, height: innerHeight, size: canvas.clientWidth };
    origin = [0, 0];
    local(0, 0);
  }
  const drag = () => {
    dragging = true;
    generation++;
  };
  const drop = () => {
    dragging = false;
    holding = false;
    void sync();
  };
  const recall = () => {
    offset = { x: 0, y: 0 };
    drop();
  };
  // Pointer capture keeps delivering screen coordinates after the native
  // window moves. The window manager's modal drag would freeze the rig.
  let grip: Point | undefined;
  let pickup: { start: number; x: number; goal: number } | undefined;
  function capture(active: boolean) {
    if (native) void invoke('set_pet_drag_active', { active }).catch(() => {});
  }
  const press = (e: PointerEvent) => {
    if (e.button !== 0) return;
    holding = true;
    // Only the face is visible during a peek. Anchor that contact to
    // the carried head, not to the hidden feet beyond the display.
    const face = d.x > bounds(space).x;
    const x = face ? origin[0] + e.clientX - innerWidth / 2 : d.x;
    const y = face ? origin[1] + e.clientY - innerHeight / 2 + space.size * 0.28 : d.y;
    grip = { x: e.screenX - x, y: e.screenY - y };
  };
  const lift = () => {
    if (!holding || !grip || !ready) return;
    holding = false;
    d.lift();
    const b = bounds(space);
    if (d.x > b.x) pickup = { start: performance.now(), x: d.x, goal: b.x };
    capture(true);
    refresh();
  };
  const move = (e: PointerEvent) => {
    if (!d.carrying || !grip) return;
    const b = bounds(space);
    const x = clamp(e.screenX - grip.x, -b.x, b.x);
    if (pickup) pickup.goal = x;
    else d.x = x;
    d.y = clamp(e.screenY - grip.y, Math.min(0, -b.y + space.size * 0.04), b.y);
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) refresh();
  };
  const release = () => {
    grip = undefined;
    pickup = undefined;
    if (!holding && !d.carrying) return;
    holding = false;
    if (d.carrying) {
      capture(false);
      d.drop(space);
    }
    refresh();
  };
  const resize = () => {
    release();
    void sync();
  };
  window.addEventListener('voxlet-lift', lift);
  window.addEventListener('pointermove', move);
  window.addEventListener('voxlet-drag', drag);
  window.addEventListener('voxlet-drop', drop);
  window.addEventListener('voxlet-recall', recall);
  window.addEventListener('resize', resize);
  window.addEventListener('pointerdown', press, true);
  window.addEventListener('pointerup', release, true);
  window.addEventListener('pointercancel', release, true);
  window.addEventListener('blur', release);
  void sync();
  return {
    get space() {
      space.size = canvas.clientWidth;
      return space;
    },
    get held() {
      return !ready || dragging || holding;
    },
    recenterDrawing: recall,
    cursor: (x: number) => origin[0] + x - innerWidth / 2,
    present(paused: boolean) {
      if (d.carrying && pickup) {
        // Recover from the edge over the same interval as the arms open.
        const p = ease((performance.now() - pickup.start) / 180);
        d.x = pickup.x + (pickup.goal - pickup.x) * p;
        if (p === 1) pickup = undefined;
      }
      const f = frame(d, space, innerWidth, innerHeight);
      if (ready && !dragging) offset = { x: f.localX, y: f.localY };
      if (
        (!paused || d.carrying) &&
        native &&
        ready &&
        !pending &&
        !dragging &&
        !holding &&
        (f.x !== origin[0] || f.y !== origin[1])
      ) {
        pending = true;
        const ticket = generation,
          to = [f.x, f.y];
        void invoke<boolean>('move_visitor', { from: origin, to })
          .then((moved) => {
            if (ticket !== generation) return;
            if (moved) origin = to;
            else void sync();
          })
          .catch(() => {
            if (ticket === generation) {
              native = false;
              void sync();
            }
          })
          .finally(() => {
            pending = false;
          });
      }
      return f;
    },
    dispose() {
      generation++;
      if (d.carrying) capture(false);
      window.removeEventListener('voxlet-lift', lift);
      window.removeEventListener('pointermove', move);
      window.removeEventListener('voxlet-drag', drag);
      window.removeEventListener('voxlet-drop', drop);
      window.removeEventListener('voxlet-recall', recall);
      window.removeEventListener('resize', resize);
      window.removeEventListener('pointerdown', press, true);
      window.removeEventListener('pointerup', release, true);
      window.removeEventListener('pointercancel', release, true);
      window.removeEventListener('blur', release);
    },
  };
}
