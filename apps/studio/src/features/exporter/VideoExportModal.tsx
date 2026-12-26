import React, { useEffect, useMemo, useRef, useState } from 'react';
import type { VoxletStoryboardSequence } from '@voxlet/web';
import { lastStoryboardSampleMs } from '../timeline';
import {
  BORDER,
  COLORS,
  IconCheck,
  IconClose,
  IconCopy,
  IconDownload,
  MONO,
  SANS,
  SegmentedControl,
  Switch,
  useI18n,
} from '../../shared';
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
  renderSourceCanvas: () => HTMLCanvasElement | null;
  storyboard: VoxletStoryboardSequence;
  bundleName: string;
  transparentBg: boolean;
  onTransparentBgChange: (next: boolean) => void;
  onStartReplay: (options: { onFailure: (message: string) => void; durationMs: number; fps: number }) => Promise<void>;
  onStopReplay: () => void;
  renderFrameAt?: (timeMs: number, signal?: AbortSignal) => Promise<void>;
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
  renderSourceCanvas,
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
  const { tr } = useI18n();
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

  const lastSample = lastStoryboardSampleMs(durationMs, fps);
  const excluded = storyboard.events.filter(item => item.time_ms > lastSample).length;

  const handleRecord = async () => {
    let canvas: HTMLCanvasElement | null;
    try {
      canvas = renderSourceCanvas();
    } catch (error) {
      setErrorMsg((error as Error).message);
      return;
    }
    if (!canvas) {
      setErrorMsg('Switch to live WebGPU mode and wait for the selected asset to load before exporting.');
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
        setErrorMsg((err as Error).message || 'PNG export failed');
      } finally {
        setRecording(false);
      }
      return;
    }

    const controller = new AbortController();
    abortRef.current = controller;

    let completedOrCancelled = false;
    let webCodecsError: unknown = null;
    let replayError: string | null = null;

    if (renderFrameAt && isWebCodecsSupported()) {
      setActivePipelineLabel(`Encoding ${format.toUpperCase()} frame-by-frame (WebCodecs)...`);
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
          renderFrameAt: async (timeMs) => {
            try {
              await renderFrameAt(timeMs, controller.signal);
            } catch (err) {
              replayError = (err as Error).message;
              throw err;
            }
          },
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
        } else if (replayError) {
          // A different encoder cannot recover missing scene data.
          completedOrCancelled = true;
          setErrorMsg(replayError);
        } else {
          webCodecsError = err;
        }
      } finally {
        onEndDeterministicExport?.();
      }
    }

    if (!completedOrCancelled) {
      setActivePipelineLabel('Recording WebGPU canvas (MediaRecorder fallback)...');
      setProgress(0);
      const hasEvents = storyboard.events.length > 0;
      if (hasEvents) controller.signal.addEventListener('abort', onStopReplay, { once: true });
      try {
        if (hasEvents) {
          await onStartReplay({
            durationMs, fps,
            onFailure(message) {
              replayError = message;
              controller.abort();
            },
          });
        }
        controller.signal.throwIfAborted();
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
            ? 'MediaRecorder WebM fallback'
            : 'MediaRecorder fallback';
        const msg = `Saved ${filename} (${(blob.size / (1024 * 1024)).toFixed(2)} MB · ${note})`;
        setStatusMsg(msg);
        onExportDone?.(msg);
      } catch (err) {
        if (replayError) {
          setErrorMsg(replayError);
        } else if ((err as Error).name === 'AbortError') {
          setStatusMsg('Recording cancelled.');
        } else {
          const prefix =
            webCodecsError instanceof Error ? `WebCodecs: ${webCodecsError.message}; ` : '';
          setErrorMsg(`${prefix}${(err as Error).message || 'Video export failed'}`);
        }
      } finally {
        if (hasEvents) {
          controller.signal.removeEventListener('abort', onStopReplay);
          onStopReplay();
        }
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
      setErrorMsg('Clipboard unavailable; copy the CLI command manually.');
    }
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label={tr('Export Media', '导出媒体')}
      className="vx-modal-backdrop"
      onClick={() => {
        if (!recording) onClose();
      }}
    >
      <div
        className="vx-modal-sheet"
        onClick={(e) => e.stopPropagation()}
        style={{
          width: 540,
          maxWidth: '96vw',
          fontFamily: SANS,
        }}
      >
        {/* Header */}
        <div
          style={{
            height: 48,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            padding: '0 16px',
            borderBottom: BORDER,
          }}
        >
          <div style={{ display: 'flex', alignItems: 'center', gap: 9 }}>
            <IconDownload size={15} color={COLORS.accent} />
            <span style={{ fontSize: 13.5, fontWeight: 600, color: COLORS.textPrimary }}>
              {tr('Export Media', '导出动画与媒体')}
            </span>
            <span
              className="vx-num"
              style={{
                fontSize: 10.5,
                padding: '2px 8px',
                borderRadius: 6,
                background: COLORS.bgCard,
                border: BORDER,
                color: '#82c4ff',
              }}
            >
              {dims.width}×{dims.height}
            </span>
          </div>
          <button
            type="button"
            aria-label={tr('Close export modal', '关闭导出窗口')}
            className="vx-btn-ghost"
            onClick={onClose}
            disabled={recording}
            style={{
              width: 28,
              height: 28,
              borderRadius: 8,
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              padding: 0,
              cursor: recording ? 'not-allowed' : 'pointer',
            }}
          >
            <IconClose size={14} />
          </button>
        </div>

        {/* Body */}
        <div style={{ padding: 16, display: 'grid', gap: 12 }}>
          <div className="vx-card" style={{ gap: 12 }}>
            <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 12 }}>
              <div style={{ display: 'grid', gap: 5 }}>
                <span style={{ fontSize: 11, color: COLORS.textSecondary }}>{tr('Aspect Ratio', '画幅比例')}</span>
                <SegmentedControl<ExportAspectRatio>
                  fullWidth
                  size="sm"
                  disabled={recording}
                  value={aspect}
                  onChange={setAspect}
                  options={ASPECT_OPTIONS.map((a) => ({ value: a, label: a }))}
                />
              </div>

              <div style={{ display: 'grid', gap: 5 }}>
                <span style={{ fontSize: 11, color: COLORS.textSecondary }}>{tr('Resolution', '分辨率')}</span>
                <SegmentedControl<BaseResolution>
                  fullWidth
                  size="sm"
                  disabled={recording}
                  value={resolution}
                  onChange={setResolution}
                  options={RESOLUTION_OPTIONS.map((r) => ({ value: r, label: `${r}p` }))}
                />
              </div>
            </div>

            <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 12 }}>
              <div style={{ display: 'grid', gap: 5 }}>
                <span style={{ fontSize: 11, color: COLORS.textSecondary }}>{tr('Frame Rate', '帧率')}</span>
                <SegmentedControl<number>
                  fullWidth
                  size="sm"
                  disabled={recording}
                  value={fps}
                  onChange={setFps}
                  options={FPS_OPTIONS.map((f) => ({ value: f, label: `${f} fps` }))}
                />
              </div>

              <div style={{ display: 'grid', gap: 5 }}>
                <span style={{ fontSize: 11, color: COLORS.textSecondary }}>{tr('Format', '导出格式')}</span>
                <SegmentedControl<ExportFormat>
                  fullWidth
                  size="sm"
                  disabled={recording}
                  value={format}
                  onChange={setFormat}
                  options={[
                    { value: 'mp4', label: 'MP4' },
                    { value: 'webm', label: 'WebM' },
                    { value: 'png', label: 'PNG' },
                  ]}
                />
              </div>
            </div>

            <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 12, alignItems: 'end' }}>
              <div style={{ display: 'grid', gap: 5 }}>
                <span style={{ fontSize: 11, color: COLORS.textSecondary }}>{tr('Duration (ms)', '时长 (ms)')}</span>
                <input
                  type="number"
                  className="vx-input vx-num"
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
                    opacity: format === 'png' ? 0.45 : 1,
                  }}
                />
              </div>

              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  background: COLORS.bgTrough,
                  border: BORDER,
                  borderRadius: 8,
                  padding: '6px 10px',
                  height: 31,
                }}
              >
                <span style={{ fontSize: 11.5, color: COLORS.textSecondary }}>{tr('Transparent BG', '透明背景')}</span>
                <Switch
                  disabled={recording}
                  checked={transparentBg}
                  onChange={onTransparentBgChange}
                  ariaLabel={tr('Export with transparent background', '以透明背景导出')}
                />
              </div>
            </div>
          </div>

          {/* Pipeline Info Strip */}
          <div
            style={{
              display: 'flex',
              justifyContent: 'space-between',
              alignItems: 'center',
              gap: 8,
              fontSize: 11,
              color: COLORS.textSecondary,
              background: COLORS.bgTrough,
              border: BORDER,
              borderRadius: 8,
              padding: '7px 11px',
            }}
          >
            <span>
              {tr('Pipeline:', '导出管线：')}{' '}
              {format === 'png' ? (
                <span style={{ color: COLORS.textPrimary }}>{tr('PNG RGBA8 lossless frame', 'PNG RGBA8 无损静帧')}</span>
              ) : probingCodec ? (
                <span style={{ color: COLORS.textTertiary }}>{tr('Probing WebCodecs...', '检测 WebCodecs 中...')}</span>
              ) : deterministicAvailable ? (
                <span className="vx-num" style={{ color: COLORS.green }}>
                  {tr('WebCodecs deterministic', 'WebCodecs 逐帧零掉帧')} ({probedCodec})
                </span>
              ) : (
                <span className="vx-num" style={{ color: COLORS.amber }}>
                  {tr('MediaRecorder fallback', 'MediaRecorder 录制回退')} ({mimeHint || tr('unsupported', '不支持')})
                </span>
              )}
            </span>
            <span className="vx-num" style={{ whiteSpace: 'nowrap', color: COLORS.textTertiary }}>
              {tr('Storyboard', '分镜')} <span style={{ color: '#82c4ff' }}>{storyboard.events.length}</span>{' '}
              {tr('events', '条事件')}
            </span>
          </div>

          {/* Progress Bar */}
          {recording && format !== 'png' && (
            <div style={{ display: 'grid', gap: 5 }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 11, color: '#82c4ff' }}>
                <span>{activePipelineLabel || 'Exporting video...'}</span>
                <span className="vx-num">{Math.round(progress * 100)}%</span>
              </div>
              <div
                style={{
                  height: 5,
                  borderRadius: 999,
                  background: COLORS.bgTrough,
                  overflow: 'hidden',
                }}
              >
                <div
                  style={{
                    width: `${Math.round(progress * 100)}%`,
                    height: '100%',
                    background: COLORS.accent,
                    transition: 'width 60ms linear',
                  }}
                />
              </div>
            </div>
          )}

          {format !== 'png' && excluded > 0 && (
            <small role="status">{tr(
              `${excluded} events fall after the last frame (${lastSample} ms). Increase the duration to include them.`,
              `有 ${excluded} 个事件晚于最后一帧（${lastSample} 毫秒），延长时长可将它们纳入导出。`
            )}</small>
          )}
          {errorMsg && (
            <div
              style={{
                padding: '8px 11px',
                borderRadius: 8,
                background: 'rgba(255, 69, 58, 0.12)',
                border: '1px solid rgba(255, 69, 58, 0.35)',
                color: '#ff6961',
                fontSize: 11.5,
              }}
            >
              {errorMsg}
            </div>
          )}

          {statusMsg && !errorMsg && (
            <div
              style={{
                padding: '8px 11px',
                borderRadius: 8,
                background: 'rgba(48, 209, 88, 0.12)',
                border: '1px solid rgba(48, 209, 88, 0.3)',
                color: COLORS.green,
                fontSize: 11.5,
              }}
            >
              {statusMsg}
            </div>
          )}

          {/* Offline Lossless CLI Command */}
          <div
            style={{
              background: COLORS.bgTrough,
              border: BORDER,
              borderRadius: 9,
              padding: '9px 11px',
              display: 'grid',
              gap: 6,
            }}
          >
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
              <span style={{ color: COLORS.textSecondary, fontSize: 10.5 }}>
                {tr(
                  'Offline Lossless CLI Command (ffmpeg · MP4 / ProRes 4444 / Alpha WebM)',
                  '离线无损 CLI 渲染命令（ffmpeg · MP4 / ProRes 4444 / 透明 WebM）'
                )}
              </span>
              <button
                type="button"
                className="vx-btn"
                onClick={handleCopyCli}
                style={{
                  padding: '2px 7px',
                  fontSize: 10,
                  color: copiedCli ? COLORS.green : undefined,
                }}
              >
                {copiedCli ? <IconCheck size={11} /> : <IconCopy size={11} />}
                <span>{copiedCli ? tr('Copied', '已复制') : tr('Copy', '复制')}</span>
              </button>
            </div>
            <pre
              style={{
                margin: 0,
                fontFamily: MONO,
                color: '#82c4ff',
                fontSize: 10,
                lineHeight: 1.45,
                whiteSpace: 'pre-wrap',
                wordBreak: 'break-all',
              }}
            >
              {cliCmd}
            </pre>
          </div>
        </div>

        {/* Footer Actions */}
        <div
          style={{
            display: 'flex',
            gap: 8,
            justifyContent: 'flex-end',
            padding: '11px 16px',
            borderTop: BORDER,
          }}
        >
          {recording ? (
            <button
              type="button"
              className="vx-btn vx-btn-danger"
              onClick={() => abortRef.current?.abort()}
              style={{ padding: '6px 14px' }}
            >
              {tr('Cancel Export', '取消导出')}
            </button>
          ) : (
            <>
              <button type="button" className="vx-btn" onClick={onClose}>
                {tr('Close', '关闭')}
              </button>
              <button
                type="button"
                className="vx-btn vx-btn-primary"
                onClick={handleRecord}
                style={{ padding: '6px 16px', fontWeight: 600 }}
              >
                {format === 'png'
                  ? tr('Capture & Download PNG', '截取并下载 PNG')
                  : deterministicAvailable
                    ? tr(`Render & Download ${format.toUpperCase()}`, `渲染并下载 ${format.toUpperCase()}`)
                    : tr('Record & Download WebM', '录制并下载 WebM')}
              </button>
            </>
          )}
        </div>
      </div>
    </div>
  );
};
