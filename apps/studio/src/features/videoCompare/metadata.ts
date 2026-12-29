import type { StudioVideoCompareConfig } from '../../registries/assetRegistry';

type RecordedMetadata = Pick<StudioVideoCompareConfig,
  'fps' | 'resolution' | 'particlesPerFrame' | 'renderTimingSummary'> & { quality?: string };

// The manifest describes a specific pair of files. Local replacements have no recorded measurements.
export function recordedMetadata(config: StudioVideoCompareConfig | undefined, source: string, output: string): RecordedMetadata {
  if (!config || !output || (output !== config.particleUrl && output !== config.reconstructedUrl)) return {};
  if (source !== (config.sourceUrl ?? '') && source !== config.embedSourceUrl) return {};

  const fps = config.fps && Number.isFinite(config.fps) && config.fps > 0 ? config.fps : undefined;
  const video = { fps, resolution: config.resolution };
  if (output !== config.particleUrl) return video;
  const { psnrDb, ssim, particlesPerFrame, renderTimingSummary } = config;
  const quality = [
    psnrDb != null && Number.isFinite(psnrDb) && `PSNR ${psnrDb.toFixed(1)} dB`,
    ssim != null && Number.isFinite(ssim) && `SSIM ${ssim.toFixed(4)}`,
  ].filter(Boolean).join(' · ');
  return { ...video, quality, particlesPerFrame, renderTimingSummary };
}
