import { useState } from 'react';
import type { VoxletParticleMotion, VoxletPlaybackTelemetry } from '@voxlet/web';
import { MOTION_IDS, PARTICLE_MOTIONS } from '../../registries';
import { BORDER, COLORS, IconPlay, IconReset, Slider, useI18n } from '../../shared';

export function ActorParticles({ actor, sample, onPlay, onHold }: {
  actor: string;
  sample: VoxletPlaybackTelemetry['actorParticles'];
  onPlay: (motion: VoxletParticleMotion, ms: number) => void;
  onHold: (motion: VoxletParticleMotion, progress: number) => void;
}) {
  const { tr } = useI18n();
  const [selected, select] = useState<VoxletParticleMotion>('eclipse');
  // Clipless rigs have no playback telemetry. Keep their slider draggable.
  const [manual, setManual] = useState<number | null>(null);
  const progress = sample === undefined ? manual : sample?.progress;
  const motion = sample?.motion ?? selected;
  const hold = (value: number) => {
    select(motion);
    if (sample === undefined) setManual(value > 0 && value < 1 ? value : null);
    onHold(motion, value);
  };
  const reset = tr('Restore actor', '还原角色');
  return (
    <div style={{ display: 'grid', gap: 7, borderTop: BORDER, paddingTop: 10 }}>
      <div style={{ display: 'flex', justifyContent: 'space-between', gap: 8, fontSize: 11, color: COLORS.textSecondary }}>
        <span style={{ overflow: 'hidden', whiteSpace: 'nowrap', textOverflow: 'ellipsis' }} title={actor}>
          {tr('Actor', '角色')} · {actor}
        </span>
        <span className="vx-num" style={{ flexShrink: 0 }}>
          {progress == null ? tr('Hold frame', '手动定帧') : Math.round(progress * 100) + '%'}
        </span>
      </div>
      <div style={{ display: 'grid', gridTemplateColumns: 'minmax(0,1fr) auto auto', gap: 6 }}>
        <select className="vx-input" value={motion} aria-label={tr('Actor particles', '角色粒子动画')}
          onChange={e => {
            const next = e.currentTarget.value as VoxletParticleMotion;
            select(next);
            if (sample && !sample.held) onPlay(next, PARTICLE_MOTIONS[next].ms);
            else if (progress != null) onHold(next, progress);
          }}>
          {MOTION_IDS.map(id => {
            const { label, labelZh, ms } = PARTICLE_MOTIONS[id];
            return <option key={id} value={id}>{tr(label, labelZh)} · {ms / 1000}s</option>;
          })}
        </select>
        <button type="button" className="vx-btn" onClick={() => {
          select(motion);
          setManual(null);
          onPlay(motion, PARTICLE_MOTIONS[motion].ms);
        }}>
          <IconPlay size={12} color={COLORS.ice} />{tr('Play', '播放')}
        </button>
        <button type="button" className="vx-btn" aria-label={reset} title={reset} onClick={() => hold(0)}>
          <IconReset size={13} />
        </button>
      </div>
      <Slider min={0} max={1} step={0.001} value={progress ?? 0} onChange={hold}
        ariaLabel={tr('Actor particle frame', '角色粒子定帧')} />
    </div>
  );
}
