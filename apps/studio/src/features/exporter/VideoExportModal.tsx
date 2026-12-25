import React, { useEffect, useMemo, useRef, useState } from 'react';
import type { VoxletStoryboardSequence } from '@voxlet/web';
import { BORDER, MONO } from '../../shared';
import {
  captureCanvasPng,
  exportDeterministicVideoWebCodecs,
  isWebCodecsSupported,
  pickSupportedWebMMime,
  probeWebCodecsCodec,
  recordCanvasToWebM,
  resolveExportDimensions,
  type ExportAspectRatio,
} from './webVideoRecorder';

type ExportFormat = 'mp4' | 'webm' | 'png';
type BaseResolution = 540 | 720 | 1080;

export interface VideoExportModalProps {
  open: boolean;
  onClose: () => void;
  getSourceCanvas: () => HTMLCanvasElement | null;
  storyboard: VoxletStoryboardSequence;
  bundleName: string;
  transparentBg: boolean;
  onTransparentBgChange: (next: boolean) => void;
  onStartReplay: () => void;
  onStopReplay: () => void;
  renderFrameAt?: (timeMs: number) => Promise<void>;
  onBeginDeterministicExport?: () => void;
  onEndDeterministicExport?: () => void;
  onExportDone?: (summary: string) => void;
}

const ASPECT_OPTIONS: readonly ExportAspectRatio[] = ['16:9', '9:16', '1:1'];
const RESOLUTION_OPTIONS: readonly BaseResolution[] = [540, 720, 1080];
const FPS_OPTIONS: readonly number[] = [24, 30, 60];

function aspectFromStoryboard(aspect: VoxletStoryboardSequence['aspect']): ExportAspectRatio {
  if (aspect === 'portrait9x16') return '9:16';
  if (aspect === 'square1x1') return '1:1';
  return '16:9';
}

function sanitizeStem(name: string): string {
  const cleaned = name
    .toLowerCase()
    .replace(/[^a-z0-9_-]+/g, '_')
    .replace(/^_+|_+$/g, '');
  return cleaned || 'voxlet_export';
}

function triggerDownload(blob: Blob, filename: string): void {
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  window.setTimeout(() => URL.revokeObjectURL(url), 1500);
}

export const VideoExportModal: React.FC<VideoExportModalProps> = ({
  open,
  onClose,
  getSourceCanvas,
  storyboard,
  bundleName,
  transparentBg,
  onTransparentBgChange,
  onStartReplay,
  onStopReplay,
  renderFrameAt,
  onBeginDeterministicExport,
  onEndDeterministicExport,
  onExportDone,
}) => {
  const [aspect, setAspect] = useState<ExportAspectRatio>(() =>
    aspectFromStoryboard(storyboard.aspect)
  );
  const [resolution, setResolution] = useState<BaseResolution>(720);
  const [fps, setFps] = useState<number>(30);
  const [durationMs, setDurationMs] = useState<number>(storyboard.duration_ms || 4000);
  const [format, setFormat] = useState<ExportFormat>('mp4');
  const [recording, setRecording] = useState(false);
  const [progress, setProgress] = useState(0);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [copiedCli, setCopiedCli] = useState(false);
  const [probedCodec, setProbedCodec] = useState<string | null>(null);
  const [probingCodec, setProbingCodec] = useState(false);
  const [activePipelineLabel, setActivePipelineLabel] = useState<string>('');

  const abortRef = useRef<AbortController | null>(null);

  useEffect(() => {
    if (!open) return;
    setAspect(aspectFromStoryboard(storyboard.aspect));
    setFps(FPS_OPTIONS.includes(storyboard.fps) ? storyboard.fps : 30);
    setDurationMs(Math.max(500, storyboard.duration_ms || 4000));
    setErrorMsg(null);
    setStatusMsg(null);
    setProgress(0);
  }, [open, storyboard.aspect, storyboard.fps, storyboard.duration_ms]);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.stopPropagation();
        if (recording) {
          abortRef.current?.abort();
        } else {
          onClose();
        }
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open, recording, onClose]);

  const dims = useMemo(
    () => resolveExportDimensions(aspect, resolution),
    [aspect, resolution]
  );

  const mimeHint = useMemo(() => (open ? pickSupportedWebMMime() : ''), [open]);

  useEffect(() => {
    if (!open || format === 'png') {
      setProbedCodec(null);
      setProbingCodec(false);
      return;
    }
    if (!isWebCodecsSupported()) {
      setProbedCodec(null);
      setProbingCodec(false);
      return;
    }
    let cancelled = false;
    setProbingCodec(true);
    void probeWebCodecsCodec(format, dims.width, dims.height, fps).then((res) => {
      if (cancelled) return;
      setProbedCodec(res?.codec ?? null);
      setProbingCodec(false);
    });
    return () => {
      cancelled = true;
    };
  }, [open, format, dims.width, dims.height, fps]);

  const deterministicAvailable = Boolean(renderFrameAt && probedCodec);

  const cliCmd = useMemo(() => {
    const stem = sanitizeStem(bundleName);
    const outFlag =
      format === 'png'
        ? `--format png-seq --out ${stem}_frames`
        : `--out ${stem}.${transparentBg || format === 'webm' ? 'webm' : 'mp4'}`;
    const transparentFlag = transparentBg ? ' --transparent' : '';
    const storyboardFlag =
      storyboard.events.length > 0 ? ` --storyboard ${stem}.storyboard.json` : '';
    return `voxlet render-video ${stem}.vxc ${outFlag} --width ${dims.width} --height ${dims.height} --fps ${fps} --duration-ms ${durationMs}${transparentFlag}${storyboardFlag}`;
  }, [
    bundleName,
    dims.width,
    dims.height,
    fps,
    durationMs,
    transparentBg,
    format,
    storyboard.events.length,
  ]);

  if (!open) return null;

  const handleRecord = async () => {
    const canvas = getSourceCanvas();
    if (!canvas) {
      setErrorMsg('Live WebGPU canvas is unavailable. Switch to WebGPU mode first.');
      return;
    }
    setErrorMsg(null);
    setStatusMsg(null);
    setProgress(0);
    setRecording(true);

    const stem = sanitizeStem(bundleName);

    if (format === 'png') {
      try {
        const blob = await captureCanvasPng(canvas, dims.width, dims.height, transparentBg);
        const filename = `${stem}_${dims.width}x${dims.height}.png`;
        triggerDownload(blob, filename);
        const msg = `Saved ${filename} (${(blob.size / 1024).toFixed(1)} KB)`;
        setStatusMsg(msg);
        onExportDone?.(msg);
      } catch (err) {
        setErrorMsg((err as Error).message || 'PNG export failed.');
      } finally {
        setRecording(false);
      }
      return;
    }

    const controller = new AbortController();
    abortRef.current = controller;

    let completedOrCancelled = false;
    let webCodecsError: unknown = null;

    if (renderFrameAt && isWebCodecsSupported()) {
      setActivePipelineLabel(`Encoding deterministic ${format.toUpperCase()} frames (WebCodecs)...`);
      onBeginDeterministicExport?.();
      try {
        const blob = await exportDeterministicVideoWebCodecs({
          sourceCanvas: canvas,
          width: dims.width,
          height: dims.height,
          fps,
          durationMs,
          format,
          transparent: transparentBg,
          renderFrameAt,
          signal: controller.signal,
          onProgress: setProgress,
        });
        completedOrCancelled = true;
        const filename = `${stem}_${dims.width}x${dims.height}_${fps}fps.${format}`;
        triggerDownload(blob, filename);
        const msg = `Saved ${filename} (${(blob.size / (1024 * 1024)).toFixed(2)} MB · WebCodecs)`;
        setStatusMsg(msg);
        onExportDone?.(msg);
      } catch (err) {
        if ((err as Error).name === 'AbortError') {
          completedOrCancelled = true;
          setStatusMsg('Export cancelled.');
        } else {
          webCodecsError = err;
        }
      } finally {
        onEndDeterministicExport?.();
      }
    }

    if (!completedOrCancelled) {
      setActivePipelineLabel('Recording live WebGPU canvas (MediaRecorder fallback)...');
      setProgress(0);
      const hasEvents = storyboard.events.length > 0;
      if (hasEvents) onStartReplay();
      try {
        const blob = await recordCanvasToWebM({
          sourceCanvas: canvas,
          width: dims.width,
          height: dims.height,
          fps,
          durationMs,
          transparent: transparentBg,
          signal: controller.signal,
          onProgress: setProgress,
        });
        const filename = `${stem}_${dims.width}x${dims.height}_${fps}fps.webm`;
        triggerDownload(blob, filename);
        const note =
          format === 'mp4'
            ? 'MediaRecorder WebM fallback (MP4 WebCodecs unavailable)'
            : 'MediaRecorder fallback';
        const msg = `Saved ${filename} (${(blob.size / (1024 * 1024)).toFixed(2)} MB · ${note})`;
        setStatusMsg(msg);
        onExportDone?.(msg);
      } catch (err) {
        if ((err as Error).name === 'AbortError') {
          setStatusMsg('Recording cancelled.');
        } else {
          const prefix =
            webCodecsError instanceof Error ? `WebCodecs: ${webCodecsError.message}; ` : '';
          setErrorMsg(`${prefix}${(err as Error).message || 'Video export failed.'}`);
        }
      } finally {
        if (hasEvents) onStopReplay();
      }
    }

    abortRef.current = null;
    setActivePipelineLabel('');
    setRecording(false);
  };

  const handleCopyCli = async () => {
    try {
      await navigator.clipboard.writeText(cliCmd);
      setCopiedCli(true);
      window.setTimeout(() => setCopiedCli(false), 1600);
    } catch {
      setErrorMsg('Clipboard unavailable; please select and copy the CLI command manually.');
    }
  };

  const pillBtn = (active: boolean): React.CSSProperties => ({
    background: active ? '#172740' : '#141a26',
    color: active ? '#7dd3fc' : '#94a3b8',
    border: `1px solid ${active ? '#38bdf8' : '#232d3f'}`,
    borderRadius: 3,
    padding: '5px 8px',
    fontSize: 11,
    fontFamily: MONO,
    cursor: recording ? 'not-allowed' : 'pointer',
    opacity: recording ? 0.6 : 1,
  });

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Export Video"
      onClick={() => {
        if (!recording) onClose();
      }}
      style={{
        position: 'fixed',
        inset: 0,
        zIndex: 80,
        background: 'rgba(5, 8, 14, 0.74)',
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        padding: 16,
      }}
    >
      <div
        onClick={(e) => e.stopPropagation()}
        style={{
          width: 520,
          maxWidth: '100%',
          background: '#111620',
          border: '1px solid #2a374e',
          borderRadius: 6,
          boxShadow: '0 24px 64px rgba(0, 0, 0, 0.65)',
          overflow: 'hidden',
          color: '#e2e8f0',
          fontFamily: MONO,
        }}
      >
        {/* Header */}
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            padding: '10px 14px',
            background: '#0b0e14',
            borderBottom: BORDER,
          }}
        >
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <span style={{ fontSize: 12, fontWeight: 700, color: '#e2e8f0', letterSpacing: '0.06em' }}>
              EXPORT VIDEO · 导出成片
            </span>
            <span
              style={{
                fontSize: 10,
                padding: '1px 6px',
                borderRadius: 3,
                background: '#141a26',
                border: BORDER,
                color: '#7dd3fc',
              }}
            >
              {dims.width}×{dims.height}
            </span>
          </div>
          <button
            onClick={onClose}
            disabled={recording}
            style={{
              background: 'transparent',
              color: '#94a3b8',
              border: 'none',
              fontSize: 14,
              cursor: recording ? 'not-allowed' : 'pointer',
              padding: '2px 6px',
            }}
          >
            ✕
          </button>
        </div>

        {/* Body */}
        <div style={{ padding: 14, display: 'grid', gap: 12, fontSize: 11 }}>
          <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 12 }}>
            <div>
              <div style={{ color: '#94a3b8', fontSize: 10, marginBottom: 5 }}>ASPECT RATIO</div>
              <div style={{ display: 'grid', gridTemplateColumns: 'repeat(3, 1fr)', gap: 4 }}>
                {ASPECT_OPTIONS.map((a) => (
                  <button
                    key={a}
                    disabled={recording}
                    onClick={() => setAspect(a)}
                    style={pillBtn(aspect === a)}
                  >
                    {a}
                  </button>
                ))}
              </div>
            </div>

            <div>
              <div style={{ color: '#94a3b8', fontSize: 10, marginBottom: 5 }}>RESOLUTION</div>
              <div style={{ display: 'grid', gridTemplateColumns: 'repeat(3, 1fr)', gap: 4 }}>
                {RESOLUTION_OPTIONS.map((r) => (
                  <button
                    key={r}
                    disabled={recording}
                    onClick={() => setResolution(r)}
                    style={pillBtn(resolution === r)}
                  >
                    {r}p
                  </button>
                ))}
              </div>
            </div>
          </div>

          <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 12 }}>
            <div>
              <div style={{ color: '#94a3b8', fontSize: 10, marginBottom: 5 }}>FRAME RATE</div>
              <div style={{ display: 'grid', gridTemplateColumns: 'repeat(3, 1fr)', gap: 4 }}>
                {FPS_OPTIONS.map((f) => (
                  <button
                    key={f}
                    disabled={recording}
                    onClick={() => setFps(f)}
                    style={pillBtn(fps === f)}
                  >
                    {f} fps
                  </button>
                ))}
              </div>
            </div>

            <div>
              <div style={{ color: '#94a3b8', fontSize: 10, marginBottom: 5 }}>FORMAT</div>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr 0.72fr', gap: 4 }}>
                <button
                  disabled={recording}
                  onClick={() => setFormat('mp4')}
                  style={{ ...pillBtn(format === 'mp4'), fontSize: 10, padding: '5px 4px' }}
                >
                  MP4 (WebCodecs)
                </button>
                <button
                  disabled={recording}
                  onClick={() => setFormat('webm')}
                  style={{ ...pillBtn(format === 'webm'), fontSize: 10, padding: '5px 4px' }}
                >
                  WebM (VP9)
                </button>
                <button
                  disabled={recording}
                  onClick={() => setFormat('png')}
                  style={{ ...pillBtn(format === 'png'), fontSize: 10, padding: '5px 4px' }}
                >
                  PNG
                </button>
              </div>
            </div>
          </div>

          <div
            style={{
              display: 'grid',
              gridTemplateColumns: '1fr 1fr',
              gap: 12,
              alignItems: 'center',
            }}
          >
            <div>
              <div style={{ color: '#94a3b8', fontSize: 10, marginBottom: 5 }}>
                DURATION (MS)
              </div>
              <input
                type="number"
                min={500}
                max={60000}
                step={250}
                disabled={recording || format === 'png'}
                value={durationMs}
                onChange={(e) =>
                  setDurationMs(Math.max(500, Math.min(60000, Number(e.target.value) || 4000)))
                }
                style={{
                  width: '100%',
                  boxSizing: 'border-box',
                  background: '#0b0e14',
                  color: '#e2e8f0',
                  border: BORDER,
                  borderRadius: 3,
                  padding: '5px 8px',
                  fontSize: 11,
                  fontFamily: MONO,
                  opacity: format === 'png' ? 0.45 : 1,
                }}
              />
            </div>

            <label
              style={{
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                background: '#141a26',
                border: BORDER,
                borderRadius: 3,
                padding: '7px 10px',
                cursor: recording ? 'not-allowed' : 'pointer',
                marginTop: 15,
              }}
            >
              <span style={{ color: '#e2e8f0' }}>Transparent BG</span>
              <input
                type="checkbox"
                disabled={recording}
                checked={transparentBg}
                onChange={(e) => onTransparentBgChange(e.target.checked)}
              />
            </label>
          </div>

          {/* Info Strip */}
          <div
            style={{
              display: 'flex',
              justifyContent: 'space-between',
              alignItems: 'center',
              gap: 8,
              fontSize: 10,
              color: '#94a3b8',
              background: '#0b0e14',
              border: BORDER,
              borderRadius: 3,
              padding: '6px 9px',
            }}
          >
            <span>
              Pipeline:{' '}
              {format === 'png' ? (
                <span style={{ color: '#e2e8f0' }}>PNG RGBA8 Snapshot</span>
              ) : probingCodec ? (
                <span style={{ color: '#94a3b8' }}>Probing WebCodecs...</span>
              ) : deterministicAvailable ? (
                <span style={{ color: '#4ade80' }}>
                  Deterministic WebCodecs ({probedCodec})
                </span>
              ) : (
                <span style={{ color: '#fbbf24' }}>
                  MediaRecorder Fallback ({mimeHint || 'unsupported'})
                </span>
              )}
            </span>
            <span style={{ whiteSpace: 'nowrap' }}>
              Storyboard:{' '}
              <span style={{ color: '#7dd3fc' }}>
                {storyboard.events.length} events
              </span>
            </span>
          </div>

          {/* Progress Bar */}
          {recording && format !== 'png' && (
            <div style={{ display: 'grid', gap: 4 }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 10, color: '#7dd3fc' }}>
                <span>{activePipelineLabel || 'Exporting video...'}</span>
                <span>{Math.round(progress * 100)}%</span>
              </div>
              <div
                style={{
                  height: 6,
                  borderRadius: 3,
                  background: '#0b0e14',
                  border: BORDER,
                  overflow: 'hidden',
                }}
              >
                <div
                  style={{
                    width: `${Math.round(progress * 100)}%`,
                    height: '100%',
                    background: '#38bdf8',
                    transition: 'width 60ms linear',
                  }}
                />
              </div>
            </div>
          )}

          {errorMsg && (
            <div
              style={{
                padding: '6px 9px',
                borderRadius: 3,
                background: '#2a161a',
                border: '1px solid #7f1d1d',
                color: '#fca5a5',
                fontSize: 10.5,
              }}
            >
              {errorMsg}
            </div>
          )}

          {statusMsg && !errorMsg && (
            <div
              style={{
                padding: '6px 9px',
                borderRadius: 3,
                background: '#122620',
                border: '1px solid #14532d',
                color: '#86efac',
                fontSize: 10.5,
              }}
            >
              {statusMsg}
            </div>
          )}

          {/* Primary Actions */}
          <div style={{ display: 'flex', gap: 8, justifyContent: 'flex-end' }}>
            {recording ? (
              <button
                onClick={() => abortRef.current?.abort()}
                style={{
                  background: '#2a161a',
                  color: '#fca5a5',
                  border: '1px solid #7f1d1d',
                  borderRadius: 3,
                  padding: '7px 14px',
                  fontSize: 11,
                  fontFamily: MONO,
                  cursor: 'pointer',
                }}
              >
                Cancel Recording
              </button>
            ) : (
              <>
                <button
                  onClick={onClose}
                  style={{
                    background: '#141a26',
                    color: '#94a3b8',
                    border: BORDER,
                    borderRadius: 3,
                    padding: '7px 12px',
                    fontSize: 11,
                    fontFamily: MONO,
                    cursor: 'pointer',
                  }}
                >
                  Close
                </button>
                <button
                  onClick={handleRecord}
                  style={{
                    background: '#0284c7',
                    color: '#f0f9ff',
                    border: '1px solid #38bdf8',
                    borderRadius: 3,
                    padding: '7px 16px',
                    fontSize: 11,
                    fontWeight: 700,
                    fontFamily: MONO,
                    cursor: 'pointer',
                  }}
                >
                  {format === 'png'
                    ? 'Capture & Download'
                    : deterministicAvailable
                      ? `Render ${format.toUpperCase()} & Download`
                      : 'Record WebM & Download'}
                </button>
              </>
            )}
          </div>

          {/* Offline Lossless CLI Command */}
          <div style={{ borderTop: BORDER, paddingTop: 10 }}>
            <div
              style={{
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                marginBottom: 5,
              }}
            >
              <span style={{ color: '#94a3b8', fontSize: 10 }}>
                OFFLINE LOSSLESS CLI (MP4 / ProRes 4444 / Alpha WebM via ffmpeg)
              </span>
              <button
                onClick={handleCopyCli}
                style={{
                  background: '#141a26',
                  color: copiedCli ? '#86efac' : '#7dd3fc',
                  border: BORDER,
                  borderRadius: 3,
                  padding: '2px 7px',
                  fontSize: 9.5,
                  fontFamily: MONO,
                  cursor: 'pointer',
                }}
              >
                {copiedCli ? 'Copied' : 'Copy'}
              </button>
            </div>
            <pre
              style={{
                margin: 0,
                padding: '7px 9px',
                background: '#0b0e14',
                border: BORDER,
                borderRadius: 3,
                color: '#7dd3fc',
                fontSize: 9.5,
                lineHeight: 1.45,
                whiteSpace: 'pre-wrap',
                wordBreak: 'break-all',
              }}
            >
              {cliCmd}
            </pre>
          </div>
        </div>
      </div>
    </div>
  );
};
