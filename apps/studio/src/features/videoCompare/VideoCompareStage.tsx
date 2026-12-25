import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { StudioAsset } from '../../registries';
import {
  BORDER,
  COLORS,
  IconFilm,
  IconGlobe,
  IconPause,
  IconPlay,
  IconReset,
  IconSparkles,
  IconUpload,
  SANS,
  SegmentedControl,
  useI18n,
} from '../../shared';
import { parseVideoSourceUrl } from './embedParser';

export type CompareLayoutMode = 'side-by-side' | 'wipe' | 'solo';
export type RightTrackVariant = 'particle' | 'reconstructed';

export interface VideoCompareStageProps {
  asset: StudioAsset;
}

const SPEED_OPTIONS = [0.25, 0.5, 1] as const;

export const VideoCompareStage: React.FC<VideoCompareStageProps> = ({ asset }) => {
  const { tr } = useI18n();
  const cfg = asset.videoCompare;

  const [layoutMode, setLayoutMode] = useState<CompareLayoutMode>(
    cfg?.preferEmbedPlayer ? 'side-by-side' : 'wipe'
  );
  const [rightVariant, setRightVariant] = useState<RightTrackVariant>('particle');
  const [useEmbedSource, setUseEmbedSource] = useState<boolean>(
    Boolean(cfg?.preferEmbedPlayer && cfg?.embedSourceUrl)
  );
  const [sourceLinkInput, setSourceLinkInput] = useState<string>(
    cfg?.embedSourceUrl ?? cfg?.sourceUrl ?? ''
  );
  const [activeEmbedUrl, setActiveEmbedUrl] = useState<string>(cfg?.embedSourceUrl ?? '');
  const [localSourceUrl, setLocalSourceUrl] = useState<string>(cfg?.sourceUrl ?? '');
  const [localParticleUrl, setLocalParticleUrl] = useState<string>(cfg?.particleUrl ?? '');
  const [localReconstructedUrl, setLocalReconstructedUrl] = useState<string>(
    cfg?.reconstructedUrl ?? ''
  );
  const [wipePos, setWipePos] = useState<number>(0.5);
  const [playing, setPlaying] = useState<boolean>(true);
  const [muted, setMuted] = useState<boolean>(true);
  const [speed, setSpeed] = useState<number>(1);
  const [currentTime, setCurrentTime] = useState<number>(0);
  const [duration, setDuration] = useState<number>(0);

  const blobUrlsRef = useRef<string[]>([]);
  const leftVideoRef = useRef<HTMLVideoElement | null>(null);
  const rightVideoRef = useRef<HTMLVideoElement | null>(null);
  const wipeContainerRef = useRef<HTMLDivElement | null>(null);
  const draggingWipeRef = useRef<boolean>(false);

  // Sync when switching between video assets in Library
  useEffect(() => {
    const nextCfg = asset.videoCompare;
    const hasEmbed = Boolean(nextCfg?.embedSourceUrl);
    const preferEmbed = Boolean(nextCfg?.preferEmbedPlayer && hasEmbed);
    setLayoutMode(preferEmbed ? 'side-by-side' : 'wipe');
    setRightVariant('particle');
    setUseEmbedSource(preferEmbed);
    setSourceLinkInput(nextCfg?.embedSourceUrl ?? nextCfg?.sourceUrl ?? '');
    setActiveEmbedUrl(nextCfg?.embedSourceUrl ?? '');
    setLocalSourceUrl(nextCfg?.sourceUrl ?? '');
    setLocalParticleUrl(nextCfg?.particleUrl ?? '');
    setLocalReconstructedUrl(nextCfg?.reconstructedUrl ?? '');
    setWipePos(0.5);
    setPlaying(true);
    setCurrentTime(0);
    setDuration(0);
  }, [asset.id, asset.videoCompare]);

  useEffect(() => {
    return () => {
      for (const u of blobUrlsRef.current) URL.revokeObjectURL(u);
      blobUrlsRef.current = [];
    };
  }, []);

  const parsedEmbed = useMemo(
    () => parseVideoSourceUrl(activeEmbedUrl, cfg?.sourceStartSec),
    [activeEmbedUrl, cfg?.sourceStartSec]
  );

  const rightVideoUrl =
    rightVariant === 'particle'
      ? localParticleUrl || localReconstructedUrl
      : localReconstructedUrl || localParticleUrl;

  const leftDirectUrl = localSourceUrl || localReconstructedUrl;
  const effectiveLeftIsIframe =
    layoutMode === 'side-by-side' && useEmbedSource && parsedEmbed.kind === 'iframe';

  const applyToVideos = useCallback((fn: (v: HTMLVideoElement) => void) => {
    if (leftVideoRef.current) fn(leftVideoRef.current);
    if (rightVideoRef.current) fn(rightVideoRef.current);
  }, []);

  useEffect(() => {
    applyToVideos((v) => {
      v.playbackRate = speed;
      v.muted = muted;
    });
  }, [speed, muted, applyToVideos, layoutMode, rightVariant, useEmbedSource]);

  useEffect(() => {
    if (!playing) {
      applyToVideos((v) => v.pause());
      return;
    }
    applyToVideos((v) => {
      v.playbackRate = speed;
      void v.play().catch(() => {});
    });
  }, [playing, speed, applyToVideos, layoutMode, rightVariant, useEmbedSource, rightVideoUrl, leftDirectUrl]);

  // Keep left/right direct videos frame-synchronized
  useEffect(() => {
    if (effectiveLeftIsIframe || layoutMode === 'solo') return;
    const id = window.setInterval(() => {
      const a = leftVideoRef.current;
      const b = rightVideoRef.current;
      if (!a || !b) return;
      if (b.readyState >= 2 && a.readyState >= 2 && Math.abs(a.currentTime - b.currentTime) > 0.04) {
        a.currentTime = b.currentTime;
      }
    }, 120);
    return () => window.clearInterval(id);
  }, [effectiveLeftIsIframe, layoutMode]);

  const handleTogglePlay = () => setPlaying((p) => !p);

  const handleRestart = () => {
    applyToVideos((v) => {
      v.currentTime = 0;
    });
    setCurrentTime(0);
    setPlaying(true);
  };

  const handleScrub = (nextSec: number) => {
    applyToVideos((v) => {
      v.currentTime = nextSec;
    });
    setCurrentTime(nextSec);
  };

  const handleApplySourceLink = (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = sourceLinkInput.trim();
    if (!trimmed) return;
    const parsed = parseVideoSourceUrl(trimmed, cfg?.sourceStartSec);
    if (parsed.kind === 'iframe') {
      setActiveEmbedUrl(trimmed);
      setUseEmbedSource(true);
      setLayoutMode('side-by-side');
    } else if (parsed.kind === 'video') {
      setLocalSourceUrl(parsed.url);
      setUseEmbedSource(false);
    }
  };

  const handlePickLocalFile = (slot: 'source' | 'particle', file: File | undefined) => {
    if (!file) return;
    const url = URL.createObjectURL(file);
    blobUrlsRef.current.push(url);
    if (slot === 'source') {
      setLocalSourceUrl(url);
      setSourceLinkInput(file.name);
      setUseEmbedSource(false);
    } else {
      setLocalParticleUrl(url);
      setRightVariant('particle');
    }
    setPlaying(true);
  };

  const updateWipeFromClientX = (clientX: number) => {
    const rect = wipeContainerRef.current?.getBoundingClientRect();
    if (!rect || rect.width <= 0) return;
    const ratio = (clientX - rect.left) / rect.width;
    setWipePos(Math.max(0.02, Math.min(0.98, ratio)));
  };

  const fps = cfg?.fps ?? 60;
  const totalFrames = duration > 0 ? Math.max(1, Math.round(duration * fps)) : 0;
  const currentFrame = Math.min(totalFrames, Math.round(currentTime * fps));

  const rightLabel =
    rightVariant === 'particle'
      ? tr('Voxlet Dense GPU Particle Reconstruction', 'Voxlet 100% 超密 GPU 粒子重构')
      : tr('Voxlet Linear Reference', 'Voxlet 线性还原参考');

  return (
    <main
      style={{
        display: 'flex',
        flexDirection: 'column',
        overflow: 'hidden',
        minWidth: 0,
        minHeight: 0,
        borderRight: BORDER,
        background: 'radial-gradient(circle at 50% 40%, #151822 0%, #0b0d12 100%)',
        fontFamily: SANS,
      }}
    >
      {/* Top Link & Compare Mode Toolbar */}
      <div
        style={{
          display: 'flex',
          flexWrap: 'wrap',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: 8,
          padding: '8px 12px',
          background: COLORS.bgPanel,
          borderBottom: BORDER,
          flexShrink: 0,
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
          <SegmentedControl<CompareLayoutMode>
            size="xs"
            ariaLabel={tr('Video comparison mode', '视频对比模式')}
            value={layoutMode}
            onChange={setLayoutMode}
            options={[
              { value: 'side-by-side', label: tr('Side-by-Side', '双屏对比') },
              { value: 'wipe', label: tr('Split Wipe', '拉杆对比') },
              { value: 'solo', label: tr('Solo', '单屏') },
            ]}
          />

          {localReconstructedUrl && localParticleUrl && (
            <SegmentedControl<RightTrackVariant>
              size="xs"
              ariaLabel={tr('Voxlet output mode', 'Voxlet 渲染模式')}
              value={rightVariant}
              onChange={setRightVariant}
              options={[
                { value: 'particle', label: tr('Dense Particles', '纯粒子重构') },
                { value: 'reconstructed', label: tr('Linear Ref', '线性对照') },
              ]}
            />
          )}
        </div>

        {/* Embedded Original Player Link Bar */}
        <form
          onSubmit={handleApplySourceLink}
          style={{
            display: 'flex',
            alignItems: 'center',
            gap: 5,
            flex: '1 1 260px',
            maxWidth: 500,
            minWidth: 200,
          }}
        >
          <div style={{ position: 'relative', flex: 1, display: 'flex', alignItems: 'center' }}>
            <IconGlobe
              size={12}
              color={COLORS.textTertiary}
              style={{ position: 'absolute', left: 8, pointerEvents: 'none' }}
            />
            <input
              type="text"
              className="vx-input"
              value={sourceLinkInput}
              onChange={(e) => setSourceLinkInput(e.target.value)}
              placeholder={tr(
                'Paste YouTube / Bilibili / Vimeo / MP4 player link...',
                '粘贴原视频播放器链接（YouTube / B站 / Vimeo / MP4）...'
              )}
              aria-label={tr('Original video player URL', '原视频播放器链接')}
              style={{
                width: '100%',
                borderRadius: 7,
                padding: '4px 8px 4px 25px',
                fontSize: 11,
              }}
            />
          </div>
          <button
            type="submit"
            className="vx-btn vx-btn-primary"
            style={{ padding: '4px 9px', fontSize: 11, flexShrink: 0 }}
          >
            {tr('Embed', '嵌入')}
          </button>
          {activeEmbedUrl && localSourceUrl && (
            <button
              type="button"
              className="vx-btn"
              onClick={() => {
                setUseEmbedSource((v) => !v);
                if (!useEmbedSource) setLayoutMode('side-by-side');
              }}
              title={tr(
                'Switch original pane between embedded web player and synced local 60fps clip',
                '在嵌入网页播放器与本地 60fps 同步原片之间切换'
              )}
              style={{ padding: '4px 8px', fontSize: 10.5, flexShrink: 0 }}
            >
              {useEmbedSource ? tr('Use Local 60fps', '切本地60帧') : tr('Use Link Player', '切嵌入链接')}
            </button>
          )}
        </form>
      </div>

      {/* Main Comparison Canvas */}
      <div
        style={{
          position: 'relative',
          flex: 1,
          minHeight: 0,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          padding: '44px 16px 68px',
          overflow: 'hidden',
        }}
      >
        {/* Top-left QA Telemetry Badges */}
        <div
          style={{
            position: 'absolute',
            top: 10,
            left: 14,
            zIndex: 10,
            display: 'flex',
            flexWrap: 'wrap',
            gap: 6,
            pointerEvents: 'none',
          }}
        >
          <span
            className="vx-glass-dock vx-num"
            style={{
              padding: '3px 9px',
              borderRadius: 999,
              fontSize: 10.5,
              color: '#5AC8FA',
              fontWeight: 600,
            }}
          >
            {cfg?.resolution ?? '1920×1080'} · {fps} FPS
          </span>
          {typeof cfg?.psnrDb === 'number' && (
            <span
              className="vx-glass-dock vx-num"
              style={{
                padding: '3px 9px',
                borderRadius: 999,
                fontSize: 10.5,
                color: COLORS.green,
                fontWeight: 600,
              }}
            >
              PSNR {cfg.psnrDb >= 99 ? '∞ (0 err)' : `${cfg.psnrDb.toFixed(1)} dB`} · SSIM{' '}
              {(cfg.ssim ?? 1.0).toFixed(4)}
            </span>
          )}
          {typeof cfg?.particlesPerFrame === 'number' && cfg.particlesPerFrame > 0 && (
            <span
              className="vx-glass-dock vx-num"
              style={{
                padding: '3px 9px',
                borderRadius: 999,
                fontSize: 10.5,
                color: '#c084fc',
                fontWeight: 600,
              }}
            >
              {(cfg.particlesPerFrame / 1_000_000).toFixed(2)}M {tr('particles/frame', '粒子/帧')}
            </span>
          )}
          {cfg?.renderTimingSummary && (
            <span
              className="vx-glass-dock vx-num"
              style={{
                padding: '3px 9px',
                borderRadius: 999,
                fontSize: 10.5,
                color: COLORS.textSecondary,
              }}
            >
              {cfg.renderTimingSummary}
            </span>
          )}
        </div>

        {/* Top-right Local Upload Shortcuts */}
        <div
          style={{
            position: 'absolute',
            top: 10,
            right: 14,
            zIndex: 10,
            display: 'flex',
            alignItems: 'center',
            gap: 6,
          }}
        >
          <label
            className="vx-btn"
            style={{ padding: '3px 8px', fontSize: 10.5, cursor: 'pointer' }}
            title={tr('Load local original video (.mp4/.webm)', '加载本地原视频（.mp4/.webm）')}
          >
            <IconUpload size={11} />
            <span>{tr('Source MP4', '载入原片')}</span>
            <input
              type="file"
              accept="video/*"
              style={{ display: 'none' }}
              onChange={(e) => handlePickLocalFile('source', e.target.files?.[0])}
            />
          </label>
          <label
            className="vx-btn"
            style={{ padding: '3px 8px', fontSize: 10.5, cursor: 'pointer' }}
            title={tr('Load local Voxlet particle video (.mp4/.webm)', '加载本地 Voxlet 粒子成片')}
          >
            <IconSparkles size={11} color="#5AC8FA" />
            <span>{tr('Particle MP4', '载入粒子片')}</span>
            <input
              type="file"
              accept="video/*"
              style={{ display: 'none' }}
              onChange={(e) => handlePickLocalFile('particle', e.target.files?.[0])}
            />
          </label>
        </div>

        {/* MODE 1: SIDE-BY-SIDE (Supports Embedded Link Player + Synced Voxlet 60fps Video) */}
        {layoutMode === 'side-by-side' && (
          <div
            style={{
              width: '100%',
              height: '100%',
              maxWidth: 1400,
              display: 'grid',
              gridTemplateColumns: '1fr 1fr',
              gap: 12,
              alignItems: 'center',
            }}
          >
            {/* Left: Original Source (Embed iframe OR Synced Direct Video) */}
            <div
              style={{
                position: 'relative',
                width: '100%',
                aspectRatio: '16 / 9',
                maxHeight: '100%',
                borderRadius: 10,
                overflow: 'hidden',
                background: '#090a0e',
                border: BORDER,
              }}
            >
              <span
                className="vx-glass-dock"
                style={{
                  position: 'absolute',
                  top: 8,
                  left: 8,
                  zIndex: 4,
                  padding: '2px 8px',
                  borderRadius: 6,
                  fontSize: 10.5,
                  color: COLORS.textPrimary,
                  pointerEvents: 'none',
                }}
              >
                {effectiveLeftIsIframe
                  ? `${tr('Original Player', '原视频嵌入播放器')} · ${parsedEmbed.provider}`
                  : tr('Original 60fps Source', '原视频（60fps 对照）')}
              </span>

              {effectiveLeftIsIframe ? (
                <iframe
                  key={parsedEmbed.url}
                  src={parsedEmbed.url}
                  title={tr('Embedded original video player', '嵌入的原视频播放器')}
                  allow="accelerometer; autoplay; clipboard-write; encrypted-media; gyroscope; picture-in-picture; web-share"
                  allowFullScreen
                  referrerPolicy="strict-origin-when-cross-origin"
                  style={{ width: '100%', height: '100%', border: 'none', display: 'block' }}
                />
              ) : leftDirectUrl ? (
                <video
                  ref={leftVideoRef}
                  src={leftDirectUrl}
                  loop
                  playsInline
                  muted={muted}
                  style={{ width: '100%', height: '100%', objectFit: 'contain', display: 'block' }}
                />
              ) : (
                <div
                  style={{
                    width: '100%',
                    height: '100%',
                    display: 'flex',
                    flexDirection: 'column',
                    alignItems: 'center',
                    justifyContent: 'center',
                    gap: 8,
                    color: COLORS.textTertiary,
                    fontSize: 12,
                    padding: 16,
                    textAlign: 'center',
                  }}
                >
                  <IconFilm size={24} />
                  <span>
                    {tr(
                      'Paste a YouTube / Bilibili / MP4 link above, or load a local Source MP4.',
                      '在上方粘贴 YouTube / B站 / MP4 播放器链接，或点击右上角载入本地原片。'
                    )}
                  </span>
                </div>
              )}
            </div>

            {/* Right: Voxlet 60fps Particle / Clean Reconstruction */}
            <div
              style={{
                position: 'relative',
                width: '100%',
                aspectRatio: '16 / 9',
                maxHeight: '100%',
                borderRadius: 10,
                overflow: 'hidden',
                background: '#090a0e',
                border: `1px solid ${COLORS.accentBorder}`,
              }}
            >
              <span
                className="vx-glass-dock"
                style={{
                  position: 'absolute',
                  top: 8,
                  left: 8,
                  zIndex: 4,
                  padding: '2px 8px',
                  borderRadius: 6,
                  fontSize: 10.5,
                  color: '#5AC8FA',
                  fontWeight: 600,
                  pointerEvents: 'none',
                }}
              >
                {rightLabel}
              </span>
              {rightVideoUrl ? (
                <video
                  ref={rightVideoRef}
                  src={rightVideoUrl}
                  loop
                  playsInline
                  muted={muted}
                  onLoadedMetadata={(e) => setDuration(e.currentTarget.duration || 0)}
                  onTimeUpdate={(e) => setCurrentTime(e.currentTarget.currentTime || 0)}
                  style={{ width: '100%', height: '100%', objectFit: 'contain', display: 'block' }}
                />
              ) : (
                <div
                  style={{
                    width: '100%',
                    height: '100%',
                    display: 'flex',
                    flexDirection: 'column',
                    alignItems: 'center',
                    justifyContent: 'center',
                    gap: 8,
                    color: COLORS.textTertiary,
                    fontSize: 12,
                    padding: 16,
                    textAlign: 'center',
                  }}
                >
                  <IconSparkles size={24} color="#5AC8FA" />
                  <span>
                    {tr(
                      'Run `voxlet video render` or load a local Particle MP4 to compare.',
                      '运行 `voxlet video render` 或点击右上角载入本地粒子成片即可对比。'
                    )}
                  </span>
                </div>
              )}
            </div>
          </div>
        )}

        {/* MODE 2: INTERACTIVE SPLIT WIPE COMPARE */}
        {layoutMode === 'wipe' && (
          <div
            ref={wipeContainerRef}
            onPointerDown={(e) => {
              draggingWipeRef.current = true;
              e.currentTarget.setPointerCapture(e.pointerId);
              updateWipeFromClientX(e.clientX);
            }}
            onPointerMove={(e) => {
              if (!draggingWipeRef.current) return;
              updateWipeFromClientX(e.clientX);
            }}
            onPointerUp={(e) => {
              draggingWipeRef.current = false;
              if (e.currentTarget.hasPointerCapture(e.pointerId)) {
                e.currentTarget.releasePointerCapture(e.pointerId);
              }
            }}
            style={{
              position: 'relative',
              width: '100%',
              maxWidth: 1120,
              aspectRatio: '16 / 9',
              maxHeight: '100%',
              borderRadius: 10,
              overflow: 'hidden',
              background: '#090a0e',
              border: BORDER,
              cursor: 'ew-resize',
              userSelect: 'none',
            }}
          >
            {/* Base layer: Right (Voxlet Particle / Reconstruction) */}
            {rightVideoUrl && (
              <video
                ref={rightVideoRef}
                src={rightVideoUrl}
                loop
                playsInline
                muted={muted}
                onLoadedMetadata={(e) => setDuration(e.currentTarget.duration || 0)}
                onTimeUpdate={(e) => setCurrentTime(e.currentTarget.currentTime || 0)}
                style={{
                  position: 'absolute',
                  inset: 0,
                  width: '100%',
                  height: '100%',
                  objectFit: 'contain',
                }}
              />
            )}

            {/* Clipped top layer: Left (Original 60fps Source) */}
            {leftDirectUrl && (
              <div
                style={{
                  position: 'absolute',
                  inset: 0,
                  clipPath: `inset(0 ${(1 - wipePos) * 100}% 0 0)`,
                }}
              >
                <video
                  ref={leftVideoRef}
                  src={leftDirectUrl}
                  loop
                  playsInline
                  muted
                  style={{ width: '100%', height: '100%', objectFit: 'contain' }}
                />
              </div>
            )}

            {/* Vertical Divider Handle */}
            <div
              aria-hidden="true"
              style={{
                position: 'absolute',
                top: 0,
                bottom: 0,
                left: `${wipePos * 100}%`,
                width: 2,
                transform: 'translateX(-1px)',
                background: 'rgba(255, 255, 255, 0.9)',
                boxShadow: '0 0 12px rgba(10, 132, 255, 0.85)',
                pointerEvents: 'none',
              }}
            >
              <div
                style={{
                  position: 'absolute',
                  top: '50%',
                  left: '50%',
                  transform: 'translate(-50%, -50%)',
                  width: 28,
                  height: 28,
                  borderRadius: '50%',
                  background: 'rgba(14, 16, 22, 0.92)',
                  border: '1.5px solid rgba(255, 255, 255, 0.88)',
                  color: '#fff',
                  fontSize: 11,
                  fontWeight: 700,
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'center',
                }}
              >
                ↔
              </div>
            </div>

            <span
              className="vx-glass-dock"
              style={{
                position: 'absolute',
                top: 10,
                left: 10,
                padding: '2px 8px',
                borderRadius: 6,
                fontSize: 10.5,
                color: COLORS.textPrimary,
                pointerEvents: 'none',
              }}
            >
              {tr('Original 60fps', '原视频 60fps')}
            </span>
            <span
              className="vx-glass-dock"
              style={{
                position: 'absolute',
                top: 10,
                right: 10,
                padding: '2px 8px',
                borderRadius: 6,
                fontSize: 10.5,
                color: '#5AC8FA',
                fontWeight: 600,
                pointerEvents: 'none',
              }}
            >
              {rightLabel}
            </span>
          </div>
        )}

        {/* MODE 3: SOLO FULL-STAGE */}
        {layoutMode === 'solo' && (
          <div
            style={{
              position: 'relative',
              width: '100%',
              maxWidth: 1120,
              aspectRatio: '16 / 9',
              maxHeight: '100%',
              borderRadius: 10,
              overflow: 'hidden',
              background: '#090a0e',
              border: `1px solid ${COLORS.accentBorder}`,
            }}
          >
            {rightVideoUrl ? (
              <video
                ref={rightVideoRef}
                src={rightVideoUrl}
                loop
                playsInline
                muted={muted}
                onLoadedMetadata={(e) => setDuration(e.currentTarget.duration || 0)}
                onTimeUpdate={(e) => setCurrentTime(e.currentTarget.currentTime || 0)}
                style={{ width: '100%', height: '100%', objectFit: 'contain', display: 'block' }}
              />
            ) : null}
            <span
              className="vx-glass-dock"
              style={{
                position: 'absolute',
                top: 10,
                left: 10,
                padding: '2px 8px',
                borderRadius: 6,
                fontSize: 10.5,
                color: '#5AC8FA',
                fontWeight: 600,
                pointerEvents: 'none',
              }}
            >
              {rightLabel}
            </span>
          </div>
        )}

        {/* Centered Floating Playback Glass Dock */}
        <div
          role="toolbar"
          aria-label={tr('Video comparison playback controls', '视频对比播放控制')}
          className="vx-glass-dock"
          style={{
            position: 'absolute',
            bottom: 16,
            left: '50%',
            transform: 'translateX(-50%)',
            zIndex: 15,
            display: 'flex',
            alignItems: 'center',
            gap: 8,
            padding: '5px 10px',
            maxWidth: 'calc(100% - 28px)',
          }}
        >
          <button
            type="button"
            className="vx-dock-btn"
            onClick={handleTogglePlay}
            title={playing ? tr('Pause', '暂停') : tr('Play', '播放')}
          >
            {playing ? <IconPause size={13} /> : <IconPlay size={13} />}
            <span>{playing ? tr('Pause', '暂停') : tr('Play', '播放')}</span>
          </button>

          <button
            type="button"
            className="vx-dock-btn"
            onClick={handleRestart}
            title={tr('Restart from frame 0', '从第 0 帧重播')}
          >
            <IconReset size={12} />
          </button>

          <input
            type="range"
            min={0}
            max={Math.max(duration, 0.01)}
            step={1 / fps}
            value={Math.min(currentTime, Math.max(duration, 0.01))}
            onChange={(e) => handleScrub(Number(e.target.value))}
            aria-label={tr('Timeline scrub', '时间轴进度')}
            style={{ width: 170, accentColor: COLORS.accent, cursor: 'pointer' }}
          />

          <span className="vx-num" style={{ fontSize: 10.5, color: COLORS.textSecondary, minWidth: 88 }}>
            F {String(currentFrame).padStart(3, '0')}/{String(totalFrames).padStart(3, '0')}
          </span>

          <div className="vx-seg" style={{ padding: 2, borderRadius: 6 }}>
            {SPEED_OPTIONS.map((sp) => (
              <button
                key={sp}
                type="button"
                className="vx-seg-item vx-num"
                data-active={speed === sp ? 'true' : 'false'}
                onClick={() => setSpeed(sp)}
                style={{ padding: '2px 5px', fontSize: 10 }}
              >
                {sp}×
              </button>
            ))}
          </div>

          <button
            type="button"
            className="vx-dock-btn"
            data-active={!muted ? 'true' : 'false'}
            onClick={() => setMuted((m) => !m)}
            title={muted ? tr('Unmute audio', '开启声音') : tr('Mute audio', '静音')}
          >
            <span>{muted ? tr('Muted', '静音') : tr('Audio', '原声')}</span>
          </button>
        </div>

        {/* Bottom-left notice */}
        <div
          title={asset.notice}
          style={{
            position: 'absolute',
            bottom: 2,
            left: 12,
            maxWidth: 'calc(100% - 24px)',
            fontSize: 9.5,
            color: 'rgba(245, 245, 247, 0.45)',
            whiteSpace: 'nowrap',
            overflow: 'hidden',
            textOverflow: 'ellipsis',
            pointerEvents: 'none',
          }}
        >
          {asset.notice}
        </div>
      </div>
    </main>
  );
};
