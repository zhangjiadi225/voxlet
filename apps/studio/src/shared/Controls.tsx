import React from 'react';

export interface SwitchProps {
  checked: boolean;
  onChange: (next: boolean) => void;
  disabled?: boolean;
  ariaLabel?: string;
}

export const Switch: React.FC<SwitchProps> = ({
  checked,
  onChange,
  disabled = false,
  ariaLabel,
}) => (
  <button
    type="button"
    role="switch"
    aria-checked={checked}
    aria-label={ariaLabel}
    disabled={disabled}
    data-checked={checked ? 'true' : 'false'}
    className="vx-switch"
    onClick={() => {
      if (!disabled) onChange(!checked);
    }}
  >
    <span className="vx-switch-knob" />
  </button>
);

export interface SegmentedOption<T extends string | number> {
  value: T;
  label: string;
  count?: number;
  icon?: React.ReactNode;
  title?: string;
}

export interface SegmentedControlProps<T extends string | number> {
  options: readonly SegmentedOption<T>[];
  value: T | null;
  onChange: (next: T) => void;
  fullWidth?: boolean;
  size?: 'xs' | 'sm' | 'md';
  accentActive?: boolean;
  disabled?: boolean;
  ariaLabel?: string;
}

export function SegmentedControl<T extends string | number>({
  options,
  value,
  onChange,
  fullWidth = false,
  size = 'sm',
  accentActive = false,
  disabled = false,
  ariaLabel,
}: SegmentedControlProps<T>) {
  const pad =
    size === 'xs' ? '3px 6px' : size === 'md' ? '5px 11px' : '4px 8px';
  const fontSize = size === 'xs' ? 10.5 : size === 'md' ? 11.5 : 11;

  return (
    <div
      role="tablist"
      aria-label={ariaLabel}
      className="vx-seg"
      style={{
        width: fullWidth ? '100%' : undefined,
        opacity: disabled ? 0.45 : 1,
      }}
    >
      {options.map((opt) => {
        const active = value === opt.value;
        return (
          <button
            key={String(opt.value)}
            type="button"
            role="tab"
            aria-selected={active}
            title={opt.title}
            disabled={disabled}
            data-active={active && !accentActive ? 'true' : 'false'}
            data-accent={active && accentActive ? 'true' : 'false'}
            className="vx-seg-item"
            onClick={() => onChange(opt.value)}
            style={{
              flex: fullWidth ? 1 : undefined,
              padding: pad,
              fontSize,
            }}
          >
            {opt.icon}
            <span>{opt.label}</span>
            {opt.count !== undefined && (
              <span
                className="vx-num"
                style={{
                  fontSize: 9.5,
                  opacity: active ? 0.78 : 0.48,
                }}
              >
                {opt.count}
              </span>
            )}
          </button>
        );
      })}
    </div>
  );
}

export interface SliderProps {
  min: number;
  max: number;
  step?: number;
  value: number;
  onChange: (next: number) => void;
  disabled?: boolean;
  ariaLabel?: string;
}

export const Slider: React.FC<SliderProps> = ({
  min,
  max,
  step = 0.01,
  value,
  onChange,
  disabled = false,
  ariaLabel,
}) => {
  const pct = max > min ? Math.max(0, Math.min(100, ((value - min) / (max - min)) * 100)) : 0;
  return (
    <input
      type="range"
      aria-label={ariaLabel}
      className="vx-range"
      min={min}
      max={max}
      step={step}
      value={value}
      disabled={disabled}
      onChange={(e) => onChange(Number(e.target.value))}
      style={{ '--range-pct': `${pct.toFixed(2)}%` } as React.CSSProperties}
    />
  );
};
