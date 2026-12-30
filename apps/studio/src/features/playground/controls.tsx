import type { CSSProperties, ReactNode } from 'react';
import { ChevronDown, Pause, Play, RotateCcw } from 'lucide-react';
import type { Effect } from './useActorEffects';
import { MOTION_IDS, PARTICLE_MOTIONS } from '../../registries/particleMotions';
import { useI18n } from '../../shared/i18n';

export function IconButton({ label, children, action }: {
  label: string; children: ReactNode; action: () => void;
}) {
  return <button type="button" className="pg-icon" aria-label={label} title={label} onClick={action}>{children}</button>;
}

export function Transport({ paused, toggle, restart }: {
  paused: boolean; toggle: () => void; restart: () => void;
}) {
  const { tr } = useI18n();
  return <div className="pg-transport">
    <IconButton label={paused ? tr('Play', '播放') : tr('Pause', '暂停')} action={toggle}>
      {paused ? <Play fill="currentColor" /> : <Pause fill="currentColor" />}
    </IconButton>
    <IconButton label={tr('Start over', '重新播放')} action={restart}><RotateCcw /></IconButton>
  </div>;
}

export function Scrub({ label, value, change, start, end, valueText }: {
  label: string; value: number; change: (value: number) => void;
  start: string; end: string; valueText?: string;
}) {
  return <label className="pg-scrub">
    <span>{start}</span>
    <input type="range" aria-label={label} min="0" max="1" step="0.001"
      style={{ '--fill': value * 100 + '%' } as CSSProperties} value={value}
      aria-valuetext={valueText ?? Math.round(value * 100) + '%'}
      onChange={event => change(event.currentTarget.valueAsNumber)} />
    <span>{end}</span>
  </label>;
}

export function Choice({ children, label, select, value }: {
  children: ReactNode; label: string; select: (value: string) => void; value: string;
}) {
  return <label className="pg-choice">
    <span>{label}</span><ChevronDown size={14} />
    <select value={value} aria-label={label} onChange={e => select(e.currentTarget.value)}>{children}</select>
  </label>;
}

export function Motions({ current, play }: {
  current?: Effect; play: (id: Effect) => void;
}) {
  const { tr } = useI18n();
  const label = (id: Effect) => tr(PARTICLE_MOTIONS[id].label, PARTICLE_MOTIONS[id].labelZh);
  const featured = current && current !== 'eclipse' ? current : 'transit';
  return <div className="pg-actions">
    {(['eclipse', featured] as const).map(id =>
      <button key={id} aria-pressed={current === id} onClick={() => play(id)}>{label(id)}</button>)}
    <Choice label={tr('More', '更多')} value="" select={v => play(v as Effect)}>
      <option value="" disabled>{tr('Particle motion', '粒子动画')}</option>
      {MOTION_IDS.filter(id => id !== 'eclipse' && id !== featured).map(id =>
        <option value={id} key={id}>{label(id)}</option>)}
    </Choice>
  </div>;
}
