import { useEffect, useRef, useState, type CSSProperties } from 'react';
import { invoke, isTauri } from '@tauri-apps/api/core';
import { Minus, MoveDiagonal2, Plus } from 'lucide-react';

const key = 'voxlet.desktop.size';
const min = 50,
  max = 200;
const limit = (n: number) => Math.min(max, Math.max(min, Math.round(n)));

function initialSize() {
  try {
    const value = Number(localStorage.getItem(key));
    if (Number.isInteger(value) && value >= min && value <= max) return value;
  } catch {
    /* Window preferences are optional. */
  }
  return 100;
}

export function usePetSize(fail: (reason: unknown) => void) {
  const [value, setValue] = useState(initialSize);
  const [dragging, drag] = useState(false);
  const applied = useRef(100);
  useEffect(() => {
    if (!dragging) return;
    const cancel = () => drag(false);
    window.addEventListener('blur', cancel);
    window.addEventListener('pointerup', cancel);
    window.addEventListener('pointercancel', cancel);
    if (isTauri()) void invoke('set_pet_drag_active', { active: true }).catch(fail);
    return () => {
      window.removeEventListener('blur', cancel);
      window.removeEventListener('pointerup', cancel);
      window.removeEventListener('pointercancel', cancel);
      if (isTauri()) void invoke('set_pet_drag_active', { active: false }).catch(fail);
    };
  }, [dragging, fail]);

  // A pointer drag previews the size in the current viewport. Resize the
  // native window on release so the slider never moves under the pointer.
  useEffect(() => {
    if (dragging || applied.current === value) return;
    applied.current = value;
    if (isTauri()) void invoke('resize_companion', { percent: value }).catch(fail);
    try {
      localStorage.setItem(key, String(value));
    } catch {
      /* Still allow session-only resizing without local storage. */
    }
  }, [dragging, value, fail]);
  return {
    value,
    dragging,
    drag,
    adjust: (n: number) => setValue(limit(n)),
    style: { '--pet-size': String(value / 100) } as CSSProperties,
  };
}
type Size = ReturnType<typeof usePetSize>;

export function ResizeGrip({ size, open }: { size: Size; open: () => void }) {
  const origin = useRef<{ x: number; y: number; value: number } | null>(null);
  const moved = useRef(false);
  const finish = () => {
    origin.current = null;
    size.drag(false);
  };
  return (
    <button
      className="size-grip"
      aria-label="调整大小"
      title="拖动调整大小，点击打开大小设置"
      onPointerDown={(e) => {
        if (e.button !== 0 || e.altKey) return;
        e.currentTarget.setPointerCapture(e.pointerId);
        origin.current = { x: e.screenX, y: e.screenY, value: size.value };
        moved.current = false;
        size.drag(true);
      }}
      onPointerMove={(e) => {
        if (!origin.current || !e.currentTarget.hasPointerCapture(e.pointerId)) return;
        const { x, y, value } = origin.current;
        const dx = e.screenX - x,
          dy = e.screenY - y;
        const delta = Math.abs(dx) > Math.abs(dy) ? dx : dy;
        if (!moved.current && Math.abs(delta) < 3) return;
        moved.current = true;
        size.adjust(value + delta * 0.8);
      }}
      onPointerUp={finish}
      onPointerCancel={finish}
      onLostPointerCapture={finish}
      onClick={(e) => {
        if (!e.detail || !moved.current) open();
      }}
    >
      <MoveDiagonal2 />
      {size.dragging && <output>{size.value}%</output>}
    </button>
  );
}

export function SizePicker({ size }: { size: Size }) {
  return (
    <div className="size-picker">
      <button
        title="缩小"
        aria-label="缩小"
        disabled={size.value === min}
        onClick={() => size.adjust(size.value - 10)}
      >
        <Minus />
      </button>
      <input
        type="range"
        min={min}
        max={max}
        id="pet-size"
        aria-label="伙伴大小"
        title="调整伙伴大小"
        value={size.value}
        aria-valuetext={size.value + '%'}
        onChange={(e) => size.adjust(e.target.valueAsNumber)}
        onPointerDown={(e) => {
          e.currentTarget.setPointerCapture(e.pointerId);
          size.drag(true);
        }}
        onLostPointerCapture={() => size.drag(false)}
        onPointerCancel={() => size.drag(false)}
        onPointerUp={() => size.drag(false)}
      />
      <button
        title="放大"
        aria-label="放大"
        disabled={size.value === max}
        onClick={() => size.adjust(size.value + 10)}
      >
        <Plus />
      </button>
      <button
        className="size-reset"
        title="恢复到 100%"
        aria-label="恢复默认大小"
        onClick={() => size.adjust(100)}
      >
        {size.value}%
      </button>
    </div>
  );
}
