import React, { useRef, useState } from 'react';
import { COLORS, IconPlay, IconReset, MONO, SANS, useI18n } from '../../shared';

export interface CubicBezierCurve {
  p1x: number;
  p1y: number;
  p2x: number;
  p2y: number;
}

export const CURVE_PRESETS: Array<{ label: string; labelZh: string; curve: CubicBezierCurve }> = [
  { label: 'Apple Out', labelZh: '苹果缓出', curve: { p1x: 0.22, p1y: 1.0, p2x: 0.36, p2y: 1.0 } },
  { label: 'Linear', labelZh: '线性', curve: { p1x: 0.0, p1y: 0.0, p2x: 1.0, p2y: 1.0 } },
  { label: 'Ease In-Out', labelZh: '缓入缓出', curve: { p1x: 0.42, p1y: 0.0, p2x: 0.58, p2y: 1.0 } },
  { label: 'Snappy', labelZh: '轻快', curve: { p1x: 0.16, p1y: 1.0, p2x: 0.3, p2y: 1.0 } },
  { label: 'Spring', labelZh: '回弹', curve: { p1x: 0.34, p1y: 1.42, p2x: 0.64, p2y: 1.0 } },
];

export function evalCubicBezierJs(c: CubicBezierCurve, x: number): number {
  const cx = Math.max(0, Math.min(1, x));
  if (cx <= 0) return 0;
  if (cx >= 1) return 1;
  const bez = (u: number, a: number, b: number) => {
    const inv = 1 - u;
    return 3 * inv * inv * u * a + 3 * inv * u * u * b + u * u * u;
  };
  let lo = 0;
  let hi = 1;
  let u = cx;
  for (let i = 0; i < 14; i += 1) {
    const v = bez(u, c.p1x, c.p2x);
    if (Math.abs(v - cx) < 1e-4) break;
    if (v < cx) lo = u;
    else hi = u;
    u = 0.5 * (lo + hi);
  }
  return bez(u, c.p1y, c.p2y);
}

interface CurveEditorProps {
  value: CubicBezierCurve;
  onChange: (next: CubicBezierCurve) => void;
  playheadT: number; // 0..1 when animating, < 0 when idle
  onReplayMorph: () => void;
  compact?: boolean;
}

const PAD_L = 32;
const PAD_R = 14;
const PAD_T = 14;
const PAD_B = 22;
const VIEW_W = 420;
const VIEW_H = 160;
const PLOT_W = VIEW_W - PAD_L - PAD_R;
const PLOT_H = VIEW_H - PAD_T - PAD_B;
const Y_MIN = -0.25;
const Y_MAX = 1.45;

function toSvgX(nx: number) {
  return PAD_L + nx * PLOT_W;
}
function toSvgY(ny: number) {
  return PAD_T + ((Y_MAX - ny) / (Y_MAX - Y_MIN)) * PLOT_H;
}
function fromSvgX(sx: number) {
  return Math.max(0, Math.min(1, (sx - PAD_L) / PLOT_W));
}
function fromSvgY(sy: number) {
  return Math.max(Y_MIN, Math.min(Y_MAX, Y_MAX - ((sy - PAD_T) / PLOT_H) * (Y_MAX - Y_MIN)));
}

export const CurveEditor: React.FC<CurveEditorProps> = ({
  value,
  onChange,
  playheadT,
  onReplayMorph,
  compact = false,
}) => {
  const { lang, tr } = useI18n();
  const svgRef = useRef<SVGSVGElement | null>(null);
  const [dragging, setDragging] = useState<'p1' | 'p2' | null>(null);

  const clientToPlot = (clientX: number, clientY: number) => {
    const svg = svgRef.current;
    if (!svg) return { x: 0.5, y: 0.5 };
    const rect = svg.getBoundingClientRect();
    const sx = ((clientX - rect.left) / rect.width) * VIEW_W;
    const sy = ((clientY - rect.top) / rect.height) * VIEW_H;
    return {
      x: Number(fromSvgX(sx).toFixed(2)),
      y: Number(fromSvgY(sy).toFixed(2)),
    };
  };

  const handlePointerMove = (e: React.PointerEvent<SVGSVGElement>) => {
    if (!dragging) return;
    const pt = clientToPlot(e.clientX, e.clientY);
    if (dragging === 'p1') {
      onChange({ ...value, p1x: pt.x, p1y: pt.y });
    } else {
      onChange({ ...value, p2x: pt.x, p2y: pt.y });
    }
  };

  const p0x = toSvgX(0);
  const p0y = toSvgY(0);
  const p3x = toSvgX(1);
  const p3y = toSvgY(1);
  const c1x = toSvgX(value.p1x);
  const c1y = toSvgY(value.p1y);
  const c2x = toSvgX(value.p2x);
  const c2y = toSvgY(value.p2y);

  const pathD = `M ${p0x} ${p0y} C ${c1x} ${c1y}, ${c2x} ${c2y}, ${p3x} ${p3y}`;
  const playX = playheadT >= 0 ? toSvgX(playheadT) : 0;
  const playY = playheadT >= 0 ? toSvgY(evalCubicBezierJs(value, playheadT)) : 0;

  return (
    <div
      style={
        compact
          ? {
              display: 'flex',
              flexDirection: 'column',
              gap: 10,
              width: '100%',
              fontFamily: SANS,
            }
          : {
              display: 'grid',
              gridTemplateColumns: '436px 1fr',
              gap: 16,
              alignItems: 'center',
              width: '100%',
              height: '100%',
              padding: '10px 16px',
              fontFamily: SANS,
            }
      }
    >
      <svg
        ref={svgRef}
        viewBox={`0 0 ${VIEW_W} ${VIEW_H}`}
        style={{
          width: compact ? '100%' : 420,
          height: compact ? 124 : 156,
          background: COLORS.bgTrough,
          border: '1px solid rgba(255, 255, 255, 0.08)',
          borderRadius: 8,
          touchAction: 'none',
          userSelect: 'none',
          cursor: dragging ? 'grabbing' : 'default',
          display: 'block',
        }}
        onPointerMove={handlePointerMove}
        onPointerUp={(e) => {
          if (dragging) {
            e.currentTarget.releasePointerCapture(e.pointerId);
            setDragging(null);
          }
        }}
        onPointerLeave={() => {
          if (dragging) setDragging(null);
        }}
      >
        {/* Subtle neutral grid */}
        {[0, 0.25, 0.5, 0.75, 1].map((gx) => (
          <line
            key={`gx-${gx}`}
            x1={toSvgX(gx)}
            y1={PAD_T}
            x2={toSvgX(gx)}
            y2={PAD_T + PLOT_H}
            stroke={gx === 0 || gx === 1 ? 'rgba(255,255,255,0.14)' : 'rgba(255,255,255,0.05)'}
            strokeWidth={1}
            strokeDasharray={gx === 0 || gx === 1 ? undefined : '2 3'}
          />
        ))}
        {[0, 0.5, 1].map((gy) => (
          <line
            key={`gy-${gy}`}
            x1={PAD_L}
            y1={toSvgY(gy)}
            x2={PAD_L + PLOT_W}
            y2={toSvgY(gy)}
            stroke={gy === 0 || gy === 1 ? 'rgba(255,255,255,0.14)' : 'rgba(255,255,255,0.05)'}
            strokeWidth={1}
          />
        ))}

        {/* Axis labels */}
        <text x={PAD_L - 6} y={toSvgY(1) + 3} fill="rgba(245,245,247,0.45)" fontSize={9.5} textAnchor="end" fontFamily={MONO}>
          1.0
        </text>
        <text x={PAD_L - 6} y={toSvgY(0.5) + 3} fill="rgba(245,245,247,0.3)" fontSize={9.5} textAnchor="end" fontFamily={MONO}>
          0.5
        </text>
        <text x={PAD_L - 6} y={toSvgY(0) + 3} fill="rgba(245,245,247,0.45)" fontSize={9.5} textAnchor="end" fontFamily={MONO}>
          0.0
        </text>
        <text x={PAD_L + PLOT_W * 0.5} y={VIEW_H - 5} fill="rgba(245,245,247,0.38)" fontSize={9} textAnchor="middle" fontFamily={MONO}>
          {tr('TIME 0.0 → 1.0', '时间 0.0 → 1.0')}
        </text>

        {/* Reference linear diagonal */}
        <line x1={p0x} y1={p0y} x2={p3x} y2={p3y} stroke="rgba(255,255,255,0.09)" strokeWidth={1.2} strokeDasharray="3 3" />

        {/* Tangent control lines */}
        <line x1={p0x} y1={p0y} x2={c1x} y2={c1y} stroke={COLORS.ice} strokeOpacity={0.55} strokeWidth={1.3} />
        <line x1={p3x} y1={p3y} x2={c2x} y2={c2y} stroke={COLORS.purple} strokeOpacity={0.6} strokeWidth={1.3} />

        {/* Cubic Bezier Curve in Apple Blue */}
        <path d={pathD} fill="none" stroke={COLORS.accent} strokeWidth={2.6} strokeLinecap="round" />

        {/* Live Playhead */}
        {playheadT >= 0 && (
          <g>
            <line x1={playX} y1={PAD_T} x2={playX} y2={PAD_T + PLOT_H} stroke={COLORS.amber} strokeOpacity={0.35} strokeWidth={1} />
            <circle cx={playX} cy={playY} r={4.8} fill={COLORS.amber} stroke={COLORS.bgTrough} strokeWidth={1.6} />
          </g>
        )}

        {/* Fixed endpoints */}
        <circle cx={p0x} cy={p0y} r={3.2} fill="rgba(245,245,247,0.5)" />
        <circle cx={p3x} cy={p3y} r={3.2} fill="rgba(245,245,247,0.5)" />

        {/* Draggable P1 Handle */}
        <circle
          cx={c1x}
          cy={c1y}
          r={dragging === 'p1' ? 8 : 6.2}
          fill={COLORS.bgTrough}
          stroke={COLORS.ice}
          strokeWidth={2.2}
          style={{ cursor: 'grab' }}
          onPointerDown={(e) => {
            e.stopPropagation();
            svgRef.current?.setPointerCapture(e.pointerId);
            setDragging('p1');
          }}
        />
        <text x={c1x + 9} y={c1y - 6} fill={COLORS.ice} fontSize={9.5} fontFamily={MONO}>
          P1
        </text>

        {/* Draggable P2 Handle */}
        <circle
          cx={c2x}
          cy={c2y}
          r={dragging === 'p2' ? 8 : 6.2}
          fill={COLORS.bgTrough}
          stroke={COLORS.purple}
          strokeWidth={2.2}
          style={{ cursor: 'grab' }}
          onPointerDown={(e) => {
            e.stopPropagation();
            svgRef.current?.setPointerCapture(e.pointerId);
            setDragging('p2');
          }}
        />
        <text x={c2x + 9} y={c2y - 6} fill={COLORS.purple} fontSize={9.5} fontFamily={MONO}>
          P2
        </text>
      </svg>

      {/* Readout, Presets & Actions */}
      <div style={{ display: 'flex', flexDirection: 'column', gap: 9 }}>
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8 }}>
          <div className="vx-num" style={{ fontSize: 11, color: COLORS.textSecondary }}>
            (
            <span style={{ color: COLORS.ice }}>
              {value.p1x.toFixed(2)}, {value.p1y.toFixed(2)}
            </span>
            {', '}
            <span style={{ color: COLORS.purple }}>
              {value.p2x.toFixed(2)}, {value.p2y.toFixed(2)}
            </span>
            )
          </div>

          <div style={{ display: 'flex', gap: 5, flexShrink: 0 }}>
            <button
              type="button"
              className="vx-btn"
              onClick={onReplayMorph}
              style={{ padding: '4px 8px', fontSize: 11 }}
            >
              <IconPlay size={11} color={COLORS.accent} />
              <span>{tr('Replay', '重播')}</span>
            </button>
            <button
              type="button"
              className="vx-btn"
              onClick={() => onChange({ p1x: 0.22, p1y: 1.0, p2x: 0.36, p2y: 1.0 })}
              title={tr('Reset to default Apple Out curve', '重置为默认苹果缓出曲线')}
              style={{ padding: '4px 7px', fontSize: 11 }}
            >
              <IconReset size={11} color={COLORS.textSecondary} />
            </button>
          </div>
        </div>

        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 5 }}>
          {CURVE_PRESETS.map((preset) => {
            const active =
              Math.abs(preset.curve.p1x - value.p1x) < 0.01 &&
              Math.abs(preset.curve.p1y - value.p1y) < 0.01 &&
              Math.abs(preset.curve.p2x - value.p2x) < 0.01 &&
              Math.abs(preset.curve.p2y - value.p2y) < 0.01;
            return (
              <button
                key={preset.label}
                type="button"
                className="vx-pill"
                data-active={active ? 'true' : 'false'}
                onClick={() => onChange(preset.curve)}
                style={{ padding: '4px 8px', fontSize: 10.5 }}
              >
                {lang === 'zh' ? preset.labelZh : preset.label}
              </button>
            );
          })}
        </div>

        <div style={{ fontSize: 10.5, color: COLORS.textTertiary, lineHeight: 1.5 }}>
          {tr(
            'Drag P1 / P2 handles to shape cross-clip transitions and particle VFX easing. Pull above 1.0 for spring overshoot.',
            '拖动 P1 / P2 控制柄调整跨动作过渡与粒子特效缓动曲线，拉高超过 1.0 可获得回弹过冲效果。'
          )}
        </div>
      </div>
    </div>
  );
};
