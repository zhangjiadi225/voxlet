import React, { useEffect, useMemo, useState } from 'react';
import {
  validateMotionClipContinuity,
  type EasingSpec,
  type EvaluatedFrame,
  type Keyframe,
  type MotionClip,
  type PartKeyframe,
  type RigPartSpec,
} from '@voxlet/core';
import { Play, Plus, Trash2 } from 'lucide-react';
import { createNeutralPartKeyframe } from '../studioState';

interface TimelinePanelProps {
  clips: MotionClip[];
  activeClip: MotionClip;
  parts: RigPartSpec[];
  frameSample: EvaluatedFrame | null;
  scrubTimeMs: number | null;
  onSelectClip: (clipId: string) => void;
  onAddClip: () => void;
  onDeleteClip: (clipId: string) => void;
  onUpdateClip: (nextClip: MotionClip) => void;
  onScrubTime: (ms: number | null) => void;
}

type TrackTarget = '__root__' | string;

export const TimelinePanel: React.FC<TimelinePanelProps> = ({
  clips,
  activeClip,
  parts,
  frameSample,
  scrubTimeMs,
  onSelectClip,
  onAddClip,
  onDeleteClip,
  onUpdateClip,
  onScrubTime,
}) => {
  const [trackTarget, setTrackTarget] = useState<TrackTarget>('__root__');
  const [selectedKfIdx, setSelectedKfIdx] = useState<number>(0);

  useEffect(() => {
    if (trackTarget !== '__root__' && !parts.some((p) => p.id === trackTarget)) {
      setTrackTarget('__root__');
    }
  }, [parts, trackTarget]);

  const isRootTrack = trackTarget === '__root__';
  const activePart = !isRootTrack ? parts.find((p) => p.id === trackTarget) : undefined;
  const partFrameKeys = activePart ? Object.keys(activePart.model.frames ?? {}) : [];

  const trackKeyframes: Array<Keyframe | PartKeyframe> = useMemo(() => {
    if (isRootTrack) return activeClip.keyframes;
    return activeClip.partTracks?.[trackTarget] ?? [];
  }, [activeClip, isRootTrack, trackTarget]);

  const safeIdx = Math.min(Math.max(0, selectedKfIdx), Math.max(0, trackKeyframes.length - 1));
  const selectedKf = trackKeyframes[safeIdx];

  const continuity = useMemo(
    () => validateMotionClipContinuity(activeClip, 'freeform'),
    [activeClip]
  );

  const playheadNorm =
    scrubTimeMs !== null
      ? Math.max(0, Math.min(1, scrubTimeMs / Math.max(16, activeClip.durationMs)))
      : (frameSample?.clipProgress ?? 0);

  const handleRulerPointer = (e: React.MouseEvent<HTMLDivElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    const ratio = Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
    onScrubTime(Math.round(ratio * activeClip.durationMs));
  };

  const commitTrackKeyframes = (nextKfs: Array<Keyframe | PartKeyframe>) => {
    const sorted = [...nextKfs].sort((a, b) => a.t - b.t);
    if (isRootTrack) {
      onUpdateClip({ ...activeClip, keyframes: sorted as Keyframe[] });
    } else {
      onUpdateClip({
        ...activeClip,
        partTracks: {
          ...(activeClip.partTracks ?? {}),
          [trackTarget]: sorted as PartKeyframe[],
        },
      });
    }
  };

  const updateField = (patch: Partial<Keyframe & PartKeyframe>) => {
    if (!selectedKf) return;
    const next = trackKeyframes.map((kf, idx) => (idx === safeIdx ? { ...kf, ...patch } : kf));
    commitTrackKeyframes(next);
  };

  const handleAddKeyframe = () => {
    const t = Number(playheadNorm.toFixed(3));
    const newKf: Keyframe | PartKeyframe = isRootTrack
      ? {
          t,
          ease: 'easeInOutSine',
          dx: 0,
          dy: 0,
          y: 0,
          z: 0,
          tilt: 0,
          scaleX: 1,
          scaleY: 1,
          stretchZ: 1,
          yaw: 0.34,
          opacity: 1,
          explode: 0,
        }
      : createNeutralPartKeyframe(t);
    const next = [...trackKeyframes, newKf].sort((a, b) => a.t - b.t);
    commitTrackKeyframes(next);
    setSelectedKfIdx(Math.max(0, next.findIndex((k) => k === newKf)));
  };

  const handleDeleteKeyframe = () => {
    if (!selectedKf) return;
    if (isRootTrack && trackKeyframes.length <= 1) return;
    const next = trackKeyframes.filter((_, i) => i !== safeIdx);
    commitTrackKeyframes(next);
    setSelectedKfIdx(Math.max(0, safeIdx - 1));
  };

  const easeSelectValue = (() => {
    const e = selectedKf?.ease;
    if (!e) return 'easeInOutSine';
    if (typeof e === 'string') return e;
    if (e.type === 'step') return '__step__';
    if (e.type === 'cubic-bezier') return '__bezier__';
    return 'easeInOutSine';
  })();

  const handleEaseChange = (val: string) => {
    let nextEase: EasingSpec;
    if (val === '__step__') nextEase = { type: 'step', steps: 4 };
    else if (val === '__bezier__') nextEase = { type: 'cubic-bezier', x1: 0.22, y1: 1, x2: 0.36, y2: 1 };
    else nextEase = val;
    updateField({ ease: nextEase });
  };

  return (
    <section className="timeline-dock">
      <div className="timeline-head">
        <div className="topbar-left">
          <span style={{ fontSize: 11, fontWeight: 700, color: '#9b9ba6', letterSpacing: '0.04em' }}>
            TIMELINE
          </span>
          <select
            className="studio-select"
            value={activeClip.id}
            onChange={(e) => {
              onSelectClip(e.target.value);
              setSelectedKfIdx(0);
            }}
          >
            {clips.map((c) => (
              <option key={c.id} value={c.id}>
                {c.name} ({c.mode})
              </option>
            ))}
          </select>

          <button type="button" className="chip-btn" onClick={onAddClip}>
            <Plus size={11} />
            <span>新建动作</span>
          </button>

          {clips.length > 1 && (
            <button
              type="button"
              className="chip-btn"
              onClick={() => onDeleteClip(activeClip.id)}
              title="删除当前动作"
            >
              <Trash2 size={11} />
            </button>
          )}

          <select
            className="studio-select"
            value={trackTarget}
            onChange={(e) => {
              setTrackTarget(e.target.value);
              setSelectedKfIdx(0);
            }}
          >
            <option value="__root__">轨道: Root (整体)</option>
            {parts.map((p) => (
              <option key={p.id} value={p.id}>
                轨道: Part · {p.id}
              </option>
            ))}
          </select>

          {scrubTimeMs !== null && (
            <button type="button" className="chip-btn accent-green" onClick={() => onScrubTime(null)}>
              <Play size={11} />
              <span>恢复播放</span>
            </button>
          )}
        </div>

        <div className="topbar-right">
          <label className="mono" style={{ display: 'flex', alignItems: 'center', gap: 5, fontSize: 11 }}>
            <span>时长ms</span>
            <input
              type="number"
              className="studio-input"
              style={{ width: 68, padding: '2px 5px' }}
              step="50"
              min={100}
              value={activeClip.durationMs}
              onChange={(e) =>
                onUpdateClip({ ...activeClip, durationMs: Math.max(100, Number(e.target.value)) })
              }
            />
          </label>
          <select
            className="studio-select"
            value={activeClip.mode}
            onChange={(e) =>
              onUpdateClip({ ...activeClip, mode: e.target.value as MotionClip['mode'] })
            }
          >
            <option value="loop">loop</option>
            <option value="once">once</option>
            <option value="pingpong">pingpong</option>
            <option value="hold">hold</option>
          </select>
          <span className={`status-badge ${continuity.valid ? 'pass' : 'warn'}`}>
            {continuity.valid ? 'TIMELINE OK' : 'INVALID'}
          </span>
        </div>
      </div>

      <div className="timeline-body">
        {/* Left: Dope Sheet Tracks */}
        <div className="dope-sheet">
          <div className="dope-ruler" onClick={handleRulerPointer} title="点击拖放时间游标">
            <div className="dope-playhead" style={{ left: `${playheadNorm * 100}%` }} />
            <div
              className="mono"
              style={{
                position: 'absolute',
                right: 8,
                top: 3,
                fontSize: 10,
                color: '#9b9ba6',
                pointerEvents: 'none',
              }}
            >
              {Math.round(playheadNorm * activeClip.durationMs)}ms / {activeClip.durationMs}ms
            </div>
          </div>

          <div
            className="dope-track"
            onClick={() => {
              setTrackTarget('__root__');
              setSelectedKfIdx(0);
            }}
          >
            <div className="dope-track-label mono" style={{ color: isRootTrack ? '#fbbf24' : undefined }}>
              Root ({activeClip.keyframes.length})
            </div>
            <div className="dope-track-lane">
              {activeClip.keyframes.map((kf, idx) => (
                <button
                  key={`root-${idx}`}
                  type="button"
                  className={`kf-diamond ${isRootTrack && safeIdx === idx ? 'selected' : ''}`}
                  style={{ left: `${Math.max(0, Math.min(1, kf.t)) * 100}%` }}
                  onClick={(e) => {
                    e.stopPropagation();
                    setTrackTarget('__root__');
                    setSelectedKfIdx(idx);
                    onScrubTime(Math.round(kf.t * activeClip.durationMs));
                  }}
                />
              ))}
            </div>
          </div>

          {parts.map((part) => {
            const kfs = activeClip.partTracks?.[part.id] ?? [];
            const isActive = trackTarget === part.id;
            return (
              <div
                key={part.id}
                className="dope-track"
                onClick={() => {
                  setTrackTarget(part.id);
                  setSelectedKfIdx(0);
                }}
              >
                <div
                  className="dope-track-label mono"
                  style={{ color: isActive ? '#38bdf8' : undefined }}
                >
                  {part.id} ({kfs.length})
                </div>
                <div className="dope-track-lane">
                  {kfs.map((kf, idx) => (
                    <button
                      key={`${part.id}-${idx}`}
                      type="button"
                      className={`kf-diamond ${isActive && safeIdx === idx ? 'selected' : ''}`}
                      style={{ left: `${Math.max(0, Math.min(1, kf.t)) * 100}%` }}
                      onClick={(e) => {
                        e.stopPropagation();
                        setTrackTarget(part.id);
                        setSelectedKfIdx(idx);
                        onScrubTime(Math.round(kf.t * activeClip.durationMs));
                      }}
                    />
                  ))}
                </div>
              </div>
            );
          })}
        </div>

        {/* Right: Keyframe Inspector */}
        <div className="kf-inspector">
          <div className="section-title">
            <span className="mono">
              {isRootTrack ? 'Root' : trackTarget} ·{' '}
              {selectedKf ? `KF #${safeIdx} (t=${selectedKf.t.toFixed(2)})` : '无关键帧'}
            </span>
            <div style={{ display: 'flex', gap: 4 }}>
              <button type="button" className="chip-btn" onClick={handleAddKeyframe}>
                <Plus size={11} />
                <span>加帧</span>
              </button>
              {selectedKf && (!isRootTrack || trackKeyframes.length > 1) && (
                <button type="button" className="chip-btn" onClick={handleDeleteKeyframe}>
                  <Trash2 size={11} />
                </button>
              )}
            </div>
          </div>

          {selectedKf ? (
            <>
              <div className="kf-grid">
                <label className="kf-field">
                  <span>t (0..1)</span>
                  <input
                    type="number"
                    step="0.05"
                    min={0}
                    max={1}
                    value={selectedKf.t}
                    onChange={(e) =>
                      updateField({ t: Math.max(0, Math.min(1, Number(e.target.value))) })
                    }
                  />
                </label>
                <label className="kf-field">
                  <span>{isRootTrack ? 'dx' : 'x'}</span>
                  <input
                    type="number"
                    step="0.25"
                    value={isRootTrack ? ((selectedKf as Keyframe).dx ?? 0) : ((selectedKf as PartKeyframe).x ?? 0)}
                    onChange={(e) =>
                      updateField(
                        isRootTrack
                          ? { dx: Number(e.target.value) }
                          : { x: Number(e.target.value) }
                      )
                    }
                  />
                </label>
                <label className="kf-field">
                  <span>{isRootTrack ? 'dy (上负)' : 'z (上正)'}</span>
                  <input
                    type="number"
                    step="0.25"
                    value={isRootTrack ? ((selectedKf as Keyframe).dy ?? 0) : ((selectedKf as PartKeyframe).z ?? 0)}
                    onChange={(e) =>
                      updateField(
                        isRootTrack
                          ? { dy: Number(e.target.value) }
                          : { z: Number(e.target.value) }
                      )
                    }
                  />
                </label>
                <label className="kf-field">
                  <span>yaw (rad)</span>
                  <input
                    type="number"
                    step="0.1"
                    value={selectedKf.yaw ?? (isRootTrack ? 0.34 : 0)}
                    onChange={(e) => updateField({ yaw: Number(e.target.value) })}
                  />
                </label>
                <label className="kf-field">
                  <span>tilt (rad)</span>
                  <input
                    type="number"
                    step="0.05"
                    value={selectedKf.tilt ?? 0}
                    onChange={(e) => updateField({ tilt: Number(e.target.value) })}
                  />
                </label>
                {!isRootTrack && (
                  <>
                    <label className="kf-field">
                      <span>pitch (rad)</span>
                      <input
                        type="number"
                        step="0.05"
                        value={(selectedKf as PartKeyframe).pitch ?? 0}
                        onChange={(e) => updateField({ pitch: Number(e.target.value) })}
                      />
                    </label>
                    <label className="kf-field">
                      <span>roll (rad)</span>
                      <input
                        type="number"
                        step="0.05"
                        value={(selectedKf as PartKeyframe).roll ?? 0}
                        onChange={(e) => updateField({ roll: Number(e.target.value) })}
                      />
                    </label>
                    <label className="kf-field">
                      <span>twist (rad)</span>
                      <input
                        type="number"
                        step="0.05"
                        value={(selectedKf as PartKeyframe).twistYaw ?? 0}
                        onChange={(e) => updateField({ twistYaw: Number(e.target.value) })}
                      />
                    </label>
                    {activePart && activePart.model.frames && Object.keys(activePart.model.frames).length > 1 && (
                      <label className="kf-field">
                        <span>frameId</span>
                        <select
                          className="studio-select"
                          style={{ padding: '2px 4px', fontSize: 11 }}
                          value={(selectedKf as PartKeyframe).frameId ?? ''}
                          onChange={(e) =>
                            updateField({ frameId: e.target.value ? e.target.value : undefined })
                          }
                        >
                          <option value="">(default)</option>
                          {Object.keys(activePart.model.frames).map((fid) => (
                            <option key={fid} value={fid}>
                              {fid}
                            </option>
                          ))}
                        </select>
                      </label>
                    )}
                  </>
                )}
                <label className="kf-field">
                  <span>explode</span>
                  <input
                    type="number"
                    step="0.05"
                    min={0}
                    max={2}
                    value={selectedKf.explode ?? 0}
                    onChange={(e) => updateField({ explode: Math.max(0, Number(e.target.value)) })}
                  />
                </label>
                <label className="kf-field">
                  <span>scaleX</span>
                  <input
                    type="number"
                    step="0.05"
                    min={0.1}
                    value={selectedKf.scaleX ?? 1}
                    onChange={(e) => updateField({ scaleX: Number(e.target.value) })}
                  />
                </label>
                <label className="kf-field">
                  <span>scaleY</span>
                  <input
                    type="number"
                    step="0.05"
                    min={0.1}
                    value={selectedKf.scaleY ?? 1}
                    onChange={(e) => updateField({ scaleY: Number(e.target.value) })}
                  />
                </label>
                <label className="kf-field">
                  <span>opacity</span>
                  <input
                    type="number"
                    step="0.1"
                    min={0}
                    max={1}
                    value={selectedKf.opacity ?? 1}
                    onChange={(e) =>
                      updateField({ opacity: Math.max(0, Math.min(1, Number(e.target.value))) })
                    }
                  />
                </label>
              </div>

              <div style={{ display: 'flex', gap: 6, alignItems: 'center', marginTop: 2 }}>
                <select
                  className="studio-select"
                  style={{ flex: 1, padding: '3px 5px', fontSize: 11 }}
                  value={easeSelectValue}
                  onChange={(e) => handleEaseChange(e.target.value)}
                >
                  <option value="linear">linear</option>
                  <option value="easeInOutSine">easeInOutSine</option>
                  <option value="easeOutCubic">easeOutCubic</option>
                  <option value="easeInOutCubic">easeInOutCubic</option>
                  <option value="easeOutBack">easeOutBack</option>
                  <option value="__step__">step(4)</option>
                  <option value="__bezier__">cubic-bezier</option>
                </select>

                {!isRootTrack && partFrameKeys.length > 0 && (
                  <select
                    className="studio-select"
                    style={{ width: 92, padding: '3px 5px', fontSize: 11 }}
                    value={selectedKf.frameId ?? ''}
                    onChange={(e) => updateField({ frameId: e.target.value || undefined })}
                  >
                    <option value="">默认帧</option>
                    {partFrameKeys.map((fk) => (
                      <option key={fk} value={fk}>
                        帧: {fk}
                      </option>
                    ))}
                  </select>
                )}
              </div>
            </>
          ) : (
            <div className="mono" style={{ fontSize: 10, color: '#9b9ba6', paddingTop: 6 }}>
              当前轨道暂无关键帧，点击右上角「+ 加帧」开始编排部件动画。
            </div>
          )}
        </div>
      </div>
    </section>
  );
};
