import React, { useRef, useState } from 'react';

export interface CubicBezierCurve {
  p1x: number;
  p1y: number;
  p2x: number;
  p2y: number;
}

export const CURVE_PRESETS: Array<{ label: string; curve: CubicBezierCurve }> = [
  { label: 'Linear', curve: { p1x: 0.0, p1y: 0.0, p2x: 1.0, p2y: 1.0 } },
  { label: 'Ease Out', curve: { p1x: 0.22, p1y: 1.0, p2x: 0.36, p2y: 1.0 } },
  { label: 'Ease In-Out', curve: { p1x: 0.42, p1y: 0.0, p2x: 0.58, p2y: 1.0 } },
  { label: 'Spring', curve: { p1x: 0.34, p1y: 1.42, p2x: 0.64, p2y: 1.0 } },
  { label: 'Expo Snap', curve: { p1x: 0.16, p1y: 1.0, p2x: 0.3, p2y: 1.0 } },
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

const PAD_L = 34;
const PAD_R = 14;
const PAD_T = 14;
const PAD_B = 22;
const VIEW_W = 420;
const VIEW_H = 148;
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
              gap: 8,
              width: '100%',
              boxSizing: 'border-box',
            }
          : {
              display: 'grid',
              gridTemplateColumns: '436px 1fr',
              gap: 16,
              alignItems: 'center',
              width: '100%',
              height: '100%',
              padding: '10px 16px',
              boxSizing: 'border-box',
            }
      }
    >
      <svg
        ref={svgRef}
        viewBox={`0 0 ${VIEW_W} ${VIEW_H}`}
        style={{
          width: compact ? '100%' : 420,
          height: compact ? 104 : 148,
          background: '#0b0e14',
          border: '1px solid #232d3f',
          borderRadius: 4,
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
        {/* Subtle Engineering Grid */}
        {[0, 0.25, 0.5, 0.75, 1].map((gx) => (
          <line
            key={`gx-${gx}`}
            x1={toSvgX(gx)}
            y1={PAD_T}
            x2={toSvgX(gx)}
            y2={PAD_T + PLOT_H}
            stroke={gx === 0 || gx === 1 ? '#2c3950' : '#182030'}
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
            stroke={gy === 0 || gy === 1 ? '#334460' : '#182030'}
            strokeWidth={1}
          />
        ))}

        {/* Axis Labels */}
        <text x={PAD_L - 6} y={toSvgY(1) + 3} fill="#64748b" fontSize={9} textAnchor="end" fontFamily="ui-monospace, monospace">
          1.0
        </text>
        <text x={PAD_L - 6} y={toSvgY(0.5) + 3} fill="#475569" fontSize={9} textAnchor="end" fontFamily="ui-monospace, monospace">
          0.5
        </text>
        <text x={PAD_L - 6} y={toSvgY(0) + 3} fill="#64748b" fontSize={9} textAnchor="end" fontFamily="ui-monospace, monospace">
          0.0
        </text>
        <text x={PAD_L + PLOT_W * 0.5} y={VIEW_H - 5} fill="#64748b" fontSize={9} textAnchor="middle" fontFamily="ui-monospace, monospace">
          TIME (t: 0.0 → 1.0)
        </text>

        {/* Linear reference diagonal */}
        <line x1={p0x} y1={p0y} x2={p3x} y2={p3y} stroke="#1f293d" strokeWidth={1.2} strokeDasharray="3 3" />

        {/* Tangent control lines */}
        <line x1={p0x} y1={p0y} x2={c1x} y2={c1y} stroke="#38bdf8" strokeOpacity={0.55} strokeWidth={1.2} />
        <line x1={p3x} y1={p3y} x2={c2x} y2={c2y} stroke="#818cf8" strokeOpacity={0.55} strokeWidth={1.2} />

        {/* Cubic Bezier Curve */}
        <path d={pathD} fill="none" stroke="#e2e8f0" strokeWidth={2.2} />

        {/* Playhead */}
        {playheadT >= 0 && (
          <g>
            <line x1={playX} y1={PAD_T} x2={playX} y2={PAD_T + PLOT_H} stroke="#38bdf8" strokeOpacity={0.28} strokeWidth={1} />
            <circle cx={playX} cy={playY} r={4.5} fill="#f59e0b" stroke="#0b0e14" strokeWidth={1.5} />
          </g>
        )}

        {/* Fixed endpoints */}
        <circle cx={p0x} cy={p0y} r={3} fill="#64748b" />
        <circle cx={p3x} cy={p3y} r={3} fill="#64748b" />

        {/* Draggable P1 Handle */}
        <circle
          cx={c1x}
          cy={c1y}
          r={dragging === 'p1' ? 8 : 6}
          fill="#0b0e14"
          stroke="#38bdf8"
          strokeWidth={2.2}
          style={{ cursor: 'grab' }}
          onPointerDown={(e) => {
            e.stopPropagation();
            svgRef.current?.setPointerCapture(e.pointerId);
            setDragging('p1');
          }}
        />
        <text x={c1x + 9} y={c1y - 6} fill="#38bdf8" fontSize={9} fontFamily="ui-monospace, monospace">
          P1
        </text>

        {/* Draggable P2 Handle */}
        <circle
          cx={c2x}
          cy={c2y}
          r={dragging === 'p2' ? 8 : 6}
          fill="#0b0e14"
          stroke="#818cf8"
          strokeWidth={2.2}
          style={{ cursor: 'grab' }}
          onPointerDown={(e) => {
            e.stopPropagation();
            svgRef.current?.setPointerCapture(e.pointerId);
            setDragging('p2');
          }}
        />
        <text x={c2x + 9} y={c2y - 6} fill="#818cf8" fontSize={9} fontFamily="ui-monospace, monospace">
          P2
        </text>
      </svg>

      {/* Right side: Readout, Presets & Quick Test */}
      <div style={{ display: 'flex', flexDirection: 'column', gap: compact ? 7 : 10, fontFamily: 'ui-monospace, SFMono-Regular, monospace' }}>
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8 }}>
          <div style={{ minWidth: 0 }}>
            {!compact && (
              <div style={{ fontSize: 10, color: '#64748b', letterSpacing: '0.08em', textTransform: 'uppercase' }}>
                Animation Easing Curve (Drag P1 / P2)
              </div>
            )}
            <div style={{ fontSize: compact ? 10.5 : 13, color: '#e2e8f0', marginTop: compact ? 0 : 3 }}>
              (<span style={{ color: '#38bdf8' }}>{value.p1x.toFixed(2)}, {value.p1y.toFixed(2)}</span>
              {', '}
              <span style={{ color: '#818cf8' }}>{value.p2x.toFixed(2)}, {value.p2y.toFixed(2)}</span>)
            </div>
          </div>
          <div style={{ display: 'flex', gap: 4, flexShrink: 0 }}>
            <button
              onClick={onReplayMorph}
              style={{
                background: '#1c2638',
                color: '#38bdf8',
                border: '1px solid #2e4363',
                borderRadius: 3,
                padding: compact ? '3px 7px' : '6px 12px',
                fontSize: compact ? 10 : 11,
                fontFamily: 'inherit',
                cursor: 'pointer',
              }}
            >
              {compact ? 'Replay' : 'Replay Morph'}
            </button>
            <button
              onClick={() => onChange({ p1x: 0.22, p1y: 1.0, p2x: 0.36, p2y: 1.0 })}
              style={{
                background: '#141a26',
                color: '#94a3b8',
                border: '1px solid #232d3f',
                borderRadius: 3,
                padding: compact ? '3px 6px' : '6px 10px',
                fontSize: compact ? 10 : 11,
                fontFamily: 'inherit',
                cursor: 'pointer',
              }}
            >
              Reset
            </button>
          </div>
        </div>

        <div style={{ display: 'flex', flexWrap: 'wrap', gap: compact ? 4 : 6 }}>
          {CURVE_PRESETS.map((preset) => {
            const active =
              Math.abs(preset.curve.p1x - value.p1x) < 0.01 &&
              Math.abs(preset.curve.p1y - value.p1y) < 0.01 &&
              Math.abs(preset.curve.p2x - value.p2x) < 0.01 &&
              Math.abs(preset.curve.p2y - value.p2y) < 0.01;
            return (
              <button
                key={preset.label}
                onClick={() => onChange(preset.curve)}
                style={{
                  background: active ? '#1e3a5f' : '#131924',
                  color: active ? '#e0f2fe' : '#94a3b8',
                  border: `1px solid ${active ? '#38bdf8' : '#232d3f'}`,
                  borderRadius: 3,
                  padding: compact ? '3px 6px' : '4px 10px',
                  fontSize: compact ? 10 : 11,
                  fontFamily: 'inherit',
                  cursor: 'pointer',
                }}
              >
                {preset.label}
              </button>
            );
          })}
        </div>

        {!compact && (
          <div style={{ fontSize: 10, color: '#64748b', lineHeight: 1.5 }}>
            Drives <span style={{ color: '#cbd5e1' }}>Cross-Clip Pixel Morph</span>,{' '}
            <span style={{ color: '#cbd5e1' }}>Sub-frame Pixel Flow</span>,{' '}
            <span style={{ color: '#cbd5e1' }}>Pixel Shatter</span>, and{' '}
            <span style={{ color: '#cbd5e1' }}>Singularity Implode</span> in real time on GPU.
            Pull P1/P2 above 1.0 for spring overshoot.
          </div>
        )}
      </div>
    </div>
  );
};
