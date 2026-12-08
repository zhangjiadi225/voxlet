import React, { useMemo, useState } from 'react';
import {
  REST_POSE,
  validateMotionClipContinuity,
  type EasingName,
  type Keyframe,
  type MotionClip,
} from '@voxlet/core';
import { Plus, Sparkles, Trash2 } from 'lucide-react';

interface TimelinePanelProps {
  availableClips: MotionClip[];
  activeClip: MotionClip;
  scrubTimeMs: number | null;
  onSelectClip: (clipId: string) => void;
  onCreateCustomClip: () => void;
  onUpdateClip: (nextClip: MotionClip) => void;
  onScrubTime: (ms: number | null) => void;
  onPreviewClip: (clip: MotionClip) => void;
}

const TRACKS: Array<{ key: keyof Keyframe; label: string }> = [
  { key: 'dy', label: 'dy (高度)' },
  { key: 'dx', label: 'dx (横移)' },
  { key: 'tilt', label: 'tilt (倾角)' },
  { key: 'scaleY', label: 'scaleY' },
  { key: 'yaw', label: 'yaw (旋转)' },
];

export const TimelinePanel: React.FC<TimelinePanelProps> = ({
  availableClips,
  activeClip,
  scrubTimeMs,
  onSelectClip,
  onCreateCustomClip,
  onUpdateClip,
  onScrubTime,
  onPreviewClip,
}) => {
  const [selectedKfIdx, setSelectedKfIdx] = useState(0);
  const safeIdx = Math.min(selectedKfIdx, Math.max(0, activeClip.keyframes.length - 1));
  const selectedKf = activeClip.keyframes[safeIdx];

  const continuity = useMemo(
    () => validateMotionClipContinuity(activeClip),
    [activeClip]
  );

  const playheadRatio =
    scrubTimeMs !== null
      ? Math.max(0, Math.min(1, (scrubTimeMs % activeClip.durationMs) / activeClip.durationMs))
      : 0;

  const updateKeyframeField = <K extends keyof Keyframe>(key: K, val: Keyframe[K]) => {
    const nextKfs = activeClip.keyframes.map((kf, idx) =>
      idx === safeIdx ? { ...kf, [key]: val } : kf
    );
    nextKfs.sort((a, b) => a.t - b.t);
    onUpdateClip({ ...activeClip, keyframes: nextKfs });
  };

  const addKeyframe = () => {
    const newT = scrubTimeMs !== null
      ? Number(((scrubTimeMs % activeClip.durationMs) / activeClip.durationMs).toFixed(2))
      : 0.5;
    const base = selectedKf ?? { t: newT, ...REST_POSE };
    const nextKfs = [...activeClip.keyframes, { ...base, t: newT }].sort((a, b) => a.t - b.t);
    onUpdateClip({ ...activeClip, keyframes: nextKfs });
  };

  const deleteSelectedKeyframe = () => {
    if (activeClip.keyframes.length <= 2) return;
    const nextKfs = activeClip.keyframes.filter((_, idx) => idx !== safeIdx);
    onUpdateClip({ ...activeClip, keyframes: nextKfs });
    setSelectedKfIdx(Math.max(0, safeIdx - 1));
  };

  const closeLoopSeam = () => {
    if (activeClip.keyframes.length === 0) return;
    const first = activeClip.keyframes[0];
    const nextKfs = [...activeClip.keyframes];
    if (activeClip.mode === 'loop') {
      nextKfs[nextKfs.length - 1] = {
        ...first,
        t: 1,
      };
    } else {
      nextKfs[0] = { ...REST_POSE, t: 0, ease: first.ease ?? 'easeOutCubic' };
      nextKfs[nextKfs.length - 1] = { ...REST_POSE, t: 1, ease: 'easeOutCubic' };
    }
    onUpdateClip({
      ...activeClip,
      spinYawTurns:
        activeClip.spinYawTurns !== undefined ? Math.round(activeClip.spinYawTurns) : undefined,
      keyframes: nextKfs,
    });
  };

  return (
    <section className="timeline-dock">
      <div className="timeline-head">
        <div className="topbar-left">
          <span style={{ fontSize: 11, fontWeight: 600, color: '#9b9ba6' }}>
            ACTION &amp; TIMELINE
          </span>
          <select
            className="studio-select"
            value={activeClip.id}
            onChange={(e) => {
              setSelectedKfIdx(0);
              onSelectClip(e.target.value);
            }}
          >
            {availableClips.map((c) => (
              <option key={c.id} value={c.id}>
                {c.name} ({c.mode})
              </option>
            ))}
          </select>
          <button type="button" className="chip-btn active" onClick={onCreateCustomClip}>
            <Plus size={11} />
            <span>新建精灵专属动作</span>
          </button>
          <button type="button" className="chip-btn accent-green" onClick={() => onPreviewClip(activeClip)}>
            <span>试播当前动作</span>
          </button>
          <button
            type="button"
            className={`chip-btn ${scrubTimeMs !== null ? 'active' : ''}`}
            onClick={() => onScrubTime(scrubTimeMs === null ? 0 : null)}
          >
            <span>{scrubTimeMs === null ? '进入时间轴搓帧' : '退出搓帧'}</span>
          </button>
        </div>

        <div className="topbar-right">
          <span className={`status-badge ${continuity.valid ? 'pass' : 'warn'}`}>
            {continuity.valid ? '首尾帧对齐 PASS' : '接缝存在跳变'}
          </span>
          <button type="button" className="chip-btn accent-orange active" onClick={closeLoopSeam}>
            <Sparkles size={11} />
            <span>一键首尾闭合</span>
          </button>
        </div>
      </div>

      <div className="timeline-body">
        <div className="dope-sheet">
          <div
            className="dope-ruler"
            onPointerDown={(e) => {
              const rect = e.currentTarget.getBoundingClientRect();
              const ratio = Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
              onScrubTime(Math.round(ratio * activeClip.durationMs));
            }}
          >
            <div className="dope-playhead" style={{ left: `${playheadRatio * 100}%` }} />
            <div
              className="mono"
              style={{
                position: 'absolute',
                right: 6,
                top: 3,
                fontSize: 10,
                color: '#9b9ba6',
                pointerEvents: 'none',
              }}
            >
              0ms — {activeClip.durationMs}ms (blendIn {activeClip.blendInMs}ms / out {activeClip.blendOutMs}ms)
            </div>
          </div>

          {TRACKS.map((tr) => (
            <div className="dope-track" key={tr.key}>
              <div className="dope-track-label mono">{tr.label}</div>
              <div className="dope-track-lane">
                {activeClip.keyframes.map((kf, idx) => (
                  <button
                    key={`${tr.key}-${idx}`}
                    type="button"
                    className={`kf-diamond ${idx === safeIdx ? 'selected' : ''}`}
                    style={{ left: `${kf.t * 100}%` }}
                    title={`KF #${idx} (t=${kf.t})`}
                    onClick={() => {
                      setSelectedKfIdx(idx);
                      onScrubTime(Math.round(kf.t * activeClip.durationMs));
                    }}
                  />
                ))}
              </div>
            </div>
          ))}
        </div>

        <div className="kf-inspector">
          <div className="section-title">
            <span className="mono">
              KF #{safeIdx} (t={selectedKf?.t ?? 0})
            </span>
            <div style={{ display: 'flex', gap: 4 }}>
              <button type="button" className="chip-btn" onClick={addKeyframe}>
                <Plus size={10} />
                <span>加帧</span>
              </button>
              <button type="button" className="chip-btn" onClick={deleteSelectedKeyframe}>
                <Trash2 size={10} />
              </button>
            </div>
          </div>

          {selectedKf && (
            <div className="kf-grid mono">
              <label className="kf-field">
                <span>dy</span>
                <input
                  type="number"
                  step="0.2"
                  value={selectedKf.dy ?? 0}
                  onChange={(e) => updateKeyframeField('dy', Number(e.target.value))}
                />
              </label>
              <label className="kf-field">
                <span>tilt</span>
                <input
                  type="number"
                  step="0.02"
                  value={selectedKf.tilt ?? 0}
                  onChange={(e) => updateKeyframeField('tilt', Number(e.target.value))}
                />
              </label>
              <label className="kf-field">
                <span>scaleY</span>
                <input
                  type="number"
                  step="0.02"
                  value={selectedKf.scaleY ?? 1}
                  onChange={(e) => updateKeyframeField('scaleY', Number(e.target.value))}
                />
              </label>
              <label className="kf-field">
                <span>yaw</span>
                <input
                  type="number"
                  step="0.05"
                  value={selectedKf.yaw ?? 0.34}
                  onChange={(e) => updateKeyframeField('yaw', Number(e.target.value))}
                />
              </label>
              <label className="kf-field">
                <span>duration</span>
                <input
                  type="number"
                  step="50"
                  min={200}
                  value={activeClip.durationMs}
                  onChange={(e) =>
                    onUpdateClip({ ...activeClip, durationMs: Math.max(200, Number(e.target.value)) })
                  }
                />
              </label>
              <label className="kf-field">
                <span>mode</span>
                <select
                  className="studio-select"
                  value={activeClip.mode}
                  onChange={(e) =>
                    onUpdateClip({
                      ...activeClip,
                      mode: e.target.value as MotionClip['mode'],
                    })
                  }
                >
                  <option value="loop">loop</option>
                  <option value="once">once</option>
                  <option value="pingpong">pingpong</option>
                </select>
              </label>
            </div>
          )}

          <div className="mono" style={{ fontSize: 10, color: '#9b9ba6' }}>
            缓动:
            <select
              className="studio-select"
              style={{ marginLeft: 6, padding: '2px 5px' }}
              value={typeof selectedKf?.ease === 'string' ? selectedKf.ease : 'easeInOutSine'}
              onChange={(e) => updateKeyframeField('ease', e.target.value as EasingName)}
            >
              <option value="linear">linear</option>
              <option value="easeInOutSine">easeInOutSine</option>
              <option value="easeOutCubic">easeOutCubic</option>
              <option value="easeInOutCubic">easeInOutCubic</option>
              <option value="easeOutBack">easeOutBack</option>
            </select>
            {' · '}
            接缝 Δdy={continuity.seamDelta.dy.toFixed(2)}
          </div>
        </div>
      </div>
    </section>
  );
};
