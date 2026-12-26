import type { ReactNode } from 'react';
import type {
  VoxletAuthorCapabilities, VoxletAuthorEdit, VoxletAuthorPolicy, VoxletAuthorResult, VoxletEntitySource, VoxletSessionCommand,
} from '@voxlet/web';
import type { Query } from '../session';

export type Changes = Extract<VoxletSessionCommand, { op: 'trial' }>['changes'];
export type XY = [number, number];
export type XYZ = [number, number, number];

export interface EditControlsProps {
  source: VoxletEntitySource;
  rep: string;
  revision: string;
  capabilities?: VoxletAuthorCapabilities;
  locations?: Uint8Array;
  busy: boolean;
  onTrial: (ops: VoxletAuthorEdit[]) => void;
  onQuery: (request: Query) => Promise<VoxletAuthorResult | undefined>;
  onPreview: (part: string, rotation: [number, number, number, number] | null) => void;
  onSeek: (action: string, timeMs: number) => void;
  onTransfer?: (changes: Changes, addGoals?: VoxletAuthorPolicy) => void;
}

export interface ToolProps extends EditControlsProps {
  part: string;
  action: string;
  beat: number;
  timeMs: number;
  times: number[];
}

export function validId(id: string) {
  return id.trim().length > 0 && id !== '.' && id !== '..' && !/[\\/:\0]/.test(id);
}

export function Field({ label, children }: { label: string; children: ReactNode }) {
  return <label className="vx-edit-field"><span>{label}</span>{children}</label>;
}

export function NumberField({ label, value, set, min, max, step }: {
  label: string; value: number; set: (num: number) => void; min?: number; max?: number; step?: number;
}) {
  return (
    <Field label={label}>
      <input className="vx-input vx-num" type="number" min={min} max={max} step={step ?? 'any'}
        value={Number.isFinite(value) ? value : ''} onChange={e => set(e.target.valueAsNumber)} />
    </Field>
  );
}

export function Vector<T extends XY | XYZ | [number, number, number, number]>({ labels, value, set, min, max, step }: {
  labels: string[]; value: T; set: (numbers: T) => void; min?: number; max?: number; step?: number;
}) {
  return (
    <div className="vx-edit-row">
      {value.map((v, i) => (
        <NumberField key={i} label={labels[i]} value={v} step={step} min={min} max={max}
          set={n => { const next = [...value] as T; next[i] = n; set(next); }} />
      ))}
    </div>
  );
}

export function Apply({ children, disabled, run }: {
  children: ReactNode; disabled: boolean; run: () => void;
}) {
  return <button className="vx-btn vx-btn-primary" type="button" disabled={disabled} onClick={run}>{children}</button>;
}
