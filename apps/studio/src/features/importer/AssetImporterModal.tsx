import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { assetUrl, BORDER, MONO } from '../../shared';
import {
  estimateMeshBudget,
  pixelizeImagePreview,
  type ImagePixelizePreviewResult,
  type PixelDownscaleMode,
} from './pixelPreview';

export interface AssetImporterModalProps {
  open: boolean;
  onClose: () => void;
  onImportVxc: (file: File) => void | Promise<void>;
  onConvertImage: (
    name: string,
    vxcBytes: Uint8Array | null,
    previewDataUrl: string,
    specBadge: string,
    cliCmd: string
  ) => void;
  onConvertMesh: (
    name: string,
    vxcBytes: Uint8Array | null,
    specBadge: string,
    cliCmd: string
  ) => void;
  convertImageToVxc: (bytes: Uint8Array, configJson: string) => Uint8Array | null;
  convertMeshToVxc: (bytes: Uint8Array, id: string, resolution: number) => Uint8Array | null;
  autoLoadSample?: 'image' | 'glb' | null;
  onAutoLoadConsumed?: () => void;
}

type ImporterMode = 'empty' | 'image' | 'mesh';

const CHECKERBOARD_BG: React.CSSProperties = {
  backgroundImage:
    'linear-gradient(45deg, #161d29 25%, transparent 25%), linear-gradient(-45deg, #161d29 25%, transparent 25%), linear-gradient(45deg, transparent 75%, #161d29 75%), linear-gradient(-45deg, transparent 75%, #161d29 75%)',
  backgroundSize: '14px 14px',
  backgroundPosition: '0 0, 0 7px, 7px -7px, -7px 0px',
  backgroundColor: '#0e131c',
};

const PALETTE_OPTIONS: readonly (8 | 16 | 32 | 64 | null)[] = [null, 8, 16, 32, 64];
const MESH_PRESETS: readonly number[] = [32, 64, 128, 256, 384];

function sanitizeAssetId(fileName: string): string {
  const stem = fileName.replace(/\.[^.]+$/, '').toLowerCase();
  const cleaned = stem.replace(/[^a-z0-9_]+/g, '_').replace(/^_+|_+$/g, '');
  return cleaned || 'imported_asset';
}

export const AssetImporterModal: React.FC<AssetImporterModalProps> = ({
  open,
  onClose,
  onImportVxc,
  onConvertImage,
  onConvertMesh,
  convertImageToVxc,
  convertMeshToVxc,
  autoLoadSample = null,
  onAutoLoadConsumed,
}) => {
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const objectUrlRef = useRef<string | null>(null);

  const [mode, setMode] = useState<ImporterMode>('empty');
  const [dragging, setDragging] = useState(false);
  const [fileName, setFileName] = useState('');
  const [assetId, setAssetId] = useState('imported_asset');
  const [fileBytes, setFileBytes] = useState<Uint8Array | null>(null);

  // Image mode state
  const [sourceImg, setSourceImg] = useState<HTMLImageElement | null>(null);
  const [sourceUrl, setSourceUrl] = useState<string>('');
  const [targetHeight, setTargetHeight] = useState<number>(96);
  const [downscaleMode, setDownscaleMode] = useState<PixelDownscaleMode>('contrast');
  const [outlineExpand, setOutlineExpand] = useState<number>(0.65);
  const [paletteColors, setPaletteColors] = useState<8 | 16 | 32 | 64 | null>(null);
  const [ditherStrength, setDitherStrength] = useState<number>(0.25);
  const [bgTolerance, setBgTolerance] = useState<number>(38);
  const [preview, setPreview] = useState<ImagePixelizePreviewResult | null>(null);

  // Mesh mode state
  const [meshResolution, setMeshResolution] = useState<number>(128);

  // Conversion fallback & sample loading state
  const [cliFallback, setCliFallback] = useState<string | null>(null);
  const [copiedCli, setCopiedCli] = useState(false);
  const [converting, setConverting] = useState(false);
  const [loadingSample, setLoadingSample] = useState<'image' | 'glb' | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  const revokeSourceUrl = useCallback(() => {
    if (objectUrlRef.current) {
      URL.revokeObjectURL(objectUrlRef.current);
      objectUrlRef.current = null;
    }
  }, []);

  useEffect(() => {
    return () => {
      revokeSourceUrl();
    };
  }, [revokeSourceUrl]);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open, onClose]);

  const maxTargetHeight = useMemo(() => {
    if (!sourceImg) return 512;
    const h = sourceImg.naturalHeight || sourceImg.height || 96;
    return Math.max(16, Math.min(512, h));
  }, [sourceImg]);

  useEffect(() => {
    if (mode !== 'image' || !sourceImg) {
      setPreview(null);
      return;
    }
    const clampedH = Math.max(16, Math.min(maxTargetHeight, targetHeight));
    const result = pixelizeImagePreview(sourceImg, {
      targetHeight: clampedH,
      mode: downscaleMode,
      outlineExpand,
      paletteColors,
      ditherStrength: paletteColors !== null ? ditherStrength : 0,
      bgTolerance,
    });
    setPreview(result);
  }, [
    mode,
    sourceImg,
    targetHeight,
    maxTargetHeight,
    downscaleMode,
    outlineExpand,
    paletteColors,
    ditherStrength,
    bgTolerance,
  ]);

  const meshBudget = useMemo(() => estimateMeshBudget(meshResolution), [meshResolution]);

  const handleFile = useCallback(
    async (file: File) => {
      setErrorMsg(null);
      setCliFallback(null);
      setCopiedCli(false);

      const lower = file.name.toLowerCase();
      if (lower.endsWith('.vxc')) {
        await onImportVxc(file);
        onClose();
        return;
      }

      const bytes = new Uint8Array(await file.arrayBuffer());
      const nextId = sanitizeAssetId(file.name);
      setFileName(file.name);
      setAssetId(nextId);
      setFileBytes(bytes);

      if (lower.endsWith('.glb') || lower.endsWith('.vrm')) {
        revokeSourceUrl();
        setSourceImg(null);
        setSourceUrl('');
        setMode('mesh');
        return;
      }

      if (
        lower.endsWith('.png') ||
        lower.endsWith('.webp') ||
        lower.endsWith('.jpg') ||
        lower.endsWith('.jpeg')
      ) {
        revokeSourceUrl();
        const url = URL.createObjectURL(file);
        objectUrlRef.current = url;
        const img = new Image();
        img.onload = () => {
          const natH = img.naturalHeight || img.height || 96;
          setSourceUrl(url);
          setSourceImg(img);
          setTargetHeight(Math.max(16, Math.min(96, natH)));
          setMode('image');
        };
        img.onerror = () => {
          revokeSourceUrl();
          setErrorMsg(`无法读取图片文件: ${file.name}`);
        };
        img.src = url;
        return;
      }

      setErrorMsg('支持格式：.png / .webp / .jpg / .glb / .vrm / .vxc');
    },
    [onClose, onImportVxc, revokeSourceUrl]
  );

  const loadBuiltInSample = useCallback(
    async (kind: 'image' | 'glb') => {
      setErrorMsg(null);
      setLoadingSample(kind);
      const sample =
        kind === 'image'
          ? {
              url: assetUrl('samples/shanhai-jiuwei-sample.png'),
              name: 'shanhai-jiuwei-sample.png',
              mime: 'image/png',
            }
          : {
              url: assetUrl('samples/voxbot-sample.glb'),
              name: 'voxbot-sample.glb',
              mime: 'model/gltf-binary',
            };
      try {
        const resp = await fetch(sample.url);
        if (!resp.ok || (resp.headers.get('content-type') ?? '').includes('text/html')) {
          throw new Error(`示例文件尚未就绪 (${sample.url})`);
        }
        const blob = await resp.blob();
        const file = new File([blob], sample.name, { type: sample.mime });
        await handleFile(file);
      } catch (err) {
        setErrorMsg(`加载示例失败: ${(err as Error).message}`);
      } finally {
        setLoadingSample(null);
      }
    },
    [handleFile]
  );

  useEffect(() => {
    if (!open || !autoLoadSample) return;
    onAutoLoadConsumed?.();
    void loadBuiltInSample(autoLoadSample);
  }, [open, autoLoadSample, loadBuiltInSample, onAutoLoadConsumed]);

  if (!open) return null;

  const resetToDropzone = () => {
    revokeSourceUrl();
    setMode('empty');
    setFileName('');
    setAssetId('imported_asset');
    setFileBytes(null);
    setSourceImg(null);
    setSourceUrl('');
    setPreview(null);
    setCliFallback(null);
    setCopiedCli(false);
    setErrorMsg(null);
  };

  const buildImageCliCmd = (clampedH: number): string => {
    const parts = [
      'voxlet dissect-sprite',
      `"${fileName}"`,
      `--out-pack ./packs/${assetId}`,
      `--out-scene ./scenes/${assetId}`,
      `--id ${assetId}`,
      `--target-height ${clampedH}`,
      `--pixelize-mode ${downscaleMode}`,
      `--outline-expand ${outlineExpand.toFixed(2)}`,
    ];
    if (paletteColors !== null) {
      parts.push(`--palette-colors ${paletteColors}`);
      if (ditherStrength > 0) parts.push(`--dither ${ditherStrength.toFixed(2)}`);
    }
    if (bgTolerance > 0) parts.push(`--bg-tolerance ${bgTolerance}`);
    return parts.join(' ');
  };

  const buildMeshCliCmd = (): string =>
    `voxlet bake-mesh "${fileName}" --out-pack ${assetId}.vxpack --out-scene ${assetId}.vxc --id ${assetId} --resolution ${meshResolution}`;

  const handleCopyCli = async () => {
    if (!cliFallback) return;
    try {
      await navigator.clipboard.writeText(cliFallback);
      setCopiedCli(true);
      window.setTimeout(() => setCopiedCli(false), 1800);
    } catch {
      setCopiedCli(false);
    }
  };

  const handleConvertImageClick = () => {
    if (!fileBytes || !preview) return;
    setConverting(true);
    setErrorMsg(null);
    const clampedH = Math.max(16, Math.min(maxTargetHeight, targetHeight));
    const cliCmd = buildImageCliCmd(clampedH);
    const specBadge = `${preview.width}×${preview.height} RGBA8 · ${downscaleMode}`;
    const configJson = JSON.stringify({
      id: assetId,
      world_height_voxels: 24.0,
      pixelize: {
        target_height: clampedH,
        mode: downscaleMode,
        outline_expand: outlineExpand,
        palette_colors: paletteColors,
        dither_strength: paletteColors !== null ? ditherStrength : 0,
        bg_tolerance: bgTolerance,
      },
    });

    try {
      const vxcBytes = convertImageToVxc(fileBytes, configJson);
      if (vxcBytes && vxcBytes.byteLength > 0) {
        onConvertImage(assetId, vxcBytes, preview.dataUrl, specBadge, cliCmd);
        onClose();
      } else {
        setCliFallback(cliCmd);
      }
    } catch (err) {
      setErrorMsg((err as Error).message);
      setCliFallback(cliCmd);
    } finally {
      setConverting(false);
    }
  };

  const handleConvertMeshClick = () => {
    if (!fileBytes) return;
    setConverting(true);
    setErrorMsg(null);
    const cliCmd = buildMeshCliCmd();
    const specBadge = `${meshBudget.estimatedVoxels.toLocaleString()} vox · ${meshResolution}³`;

    try {
      const vxcBytes = convertMeshToVxc(fileBytes, assetId, meshResolution);
      if (vxcBytes && vxcBytes.byteLength > 0) {
        onConvertMesh(assetId, vxcBytes, specBadge, cliCmd);
        onClose();
      } else {
        setCliFallback(cliCmd);
      }
    } catch (err) {
      setErrorMsg((err as Error).message);
      setCliFallback(cliCmd);
    } finally {
      setConverting(false);
    }
  };

  const clampedTargetHeight = Math.max(16, Math.min(maxTargetHeight, targetHeight));

  const pillStyle = (active: boolean): React.CSSProperties => ({
    background: active ? '#1e3a5f' : '#141a26',
    color: active ? '#e0f2fe' : '#94a3b8',
    border: `1px solid ${active ? '#38bdf8' : '#232d3f'}`,
    borderRadius: 3,
    padding: '3px 7px',
    fontSize: 10,
    fontFamily: MONO,
    cursor: 'pointer',
    whiteSpace: 'nowrap',
  });

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Asset Importer & Pixel Density Workbench"
      onClick={onClose}
      style={{
        position: 'fixed',
        inset: 0,
        zIndex: 60,
        background: 'rgba(5, 8, 13, 0.78)',
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        padding: 16,
      }}
    >
      <div
        onClick={(e) => e.stopPropagation()}
        style={{
          width: mode === 'image' ? 840 : 580,
          maxWidth: '96vw',
          maxHeight: '92vh',
          background: '#111620',
          border: '1px solid #2a364d',
          borderRadius: 8,
          display: 'flex',
          flexDirection: 'column',
          overflow: 'hidden',
          color: '#e2e8f0',
          boxShadow: '0 24px 64px rgba(0, 0, 0, 0.65)',
        }}
      >
        {/* Header */}
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            padding: '10px 14px',
            background: '#0e131d',
            borderBottom: BORDER,
            flexShrink: 0,
          }}
        >
          <div style={{ display: 'flex', alignItems: 'center', gap: 10, minWidth: 0 }}>
            <span
              style={{
                fontFamily: MONO,
                fontSize: 11.5,
                fontWeight: 700,
                letterSpacing: '0.08em',
                color: '#f1f5f9',
              }}
            >
              IMPORT &amp; PIXELIZE
            </span>
            {fileName && (
              <span
                style={{
                  fontFamily: MONO,
                  fontSize: 10,
                  color: '#7dd3fc',
                  background: '#141a26',
                  border: BORDER,
                  borderRadius: 3,
                  padding: '2px 6px',
                  overflow: 'hidden',
                  textOverflow: 'ellipsis',
                  whiteSpace: 'nowrap',
                  maxWidth: 260,
                }}
              >
                {fileName}
              </span>
            )}
          </div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
            {mode !== 'empty' && (
              <>
                <button
                  type="button"
                  disabled={loadingSample !== null}
                  onClick={() => void loadBuiltInSample('image')}
                  title="加载示例图 (青丘九尾 PNG)"
                  style={{
                    background: '#132133',
                    color: '#7dd3fc',
                    border: '1px solid #2e4b6e',
                    borderRadius: 3,
                    padding: '3px 7px',
                    fontSize: 9.5,
                    fontFamily: MONO,
                    cursor: loadingSample ? 'wait' : 'pointer',
                  }}
                >
                  {loadingSample === 'image' ? 'Loading...' : '🦊 示例 PNG'}
                </button>
                <button
                  type="button"
                  disabled={loadingSample !== null}
                  onClick={() => void loadBuiltInSample('glb')}
                  title="加载示例 3D (VoxBot GLB)"
                  style={{
                    background: '#132133',
                    color: '#7dd3fc',
                    border: '1px solid #2e4b6e',
                    borderRadius: 3,
                    padding: '3px 7px',
                    fontSize: 9.5,
                    fontFamily: MONO,
                    cursor: loadingSample ? 'wait' : 'pointer',
                  }}
                >
                  {loadingSample === 'glb' ? 'Loading...' : '🤖 示例 GLB'}
                </button>
                <button
                  onClick={resetToDropzone}
                  style={{
                    background: '#141a26',
                    color: '#94a3b8',
                    border: BORDER,
                    borderRadius: 3,
                    padding: '3px 8px',
                    fontSize: 10,
                    fontFamily: MONO,
                    cursor: 'pointer',
                  }}
                >
                  Choose File
                </button>
              </>
            )}
            <button
              aria-label="Close importer"
              onClick={onClose}
              style={{
                background: 'transparent',
                color: '#94a3b8',
                border: 'none',
                fontSize: 16,
                lineHeight: 1,
                cursor: 'pointer',
                padding: '2px 6px',
              }}
            >
              ×
            </button>
          </div>
        </div>

        {/* Hidden file input */}
        <input
          ref={fileInputRef}
          type="file"
          accept=".png,.webp,.jpg,.jpeg,.glb,.vrm,.vxc"
          style={{ display: 'none' }}
          onChange={(e) => {
            const f = e.target.files?.[0];
            if (f) void handleFile(f);
            e.target.value = '';
          }}
        />

        {/* Body */}
        <div style={{ flex: 1, minHeight: 0, overflowY: 'auto', padding: 14 }}>
          {mode === 'empty' && (
            <div style={{ display: 'grid', gap: 12 }}>
              <div
                onDragOver={(e) => {
                  e.preventDefault();
                  setDragging(true);
                }}
                onDragLeave={() => setDragging(false)}
                onDrop={(e) => {
                  e.preventDefault();
                  setDragging(false);
                  const f = e.dataTransfer.files?.[0];
                  if (f) void handleFile(f);
                }}
                onClick={() => fileInputRef.current?.click()}
                style={{
                  border: `1.5px dashed ${dragging ? '#38bdf8' : '#2a364d'}`,
                  borderRadius: 6,
                  padding: '38px 20px',
                  background: dragging ? '#132133' : '#0b0e14',
                  textAlign: 'center',
                  cursor: 'pointer',
                  display: 'grid',
                  gap: 10,
                  justifyItems: 'center',
                }}
              >
                <div style={{ fontSize: 13, fontWeight: 600, color: '#e2e8f0' }}>
                  拖入或点击选择素材文件
                </div>
                <div style={{ fontFamily: MONO, fontSize: 10.5, color: '#94a3b8', lineHeight: 1.6 }}>
                  Images: <span style={{ color: '#7dd3fc' }}>.png · .webp · .jpg</span> (PixelOE 像素化工作台)
                  <br />
                  3D Models: <span style={{ color: '#7dd3fc' }}>.glb · .vrm</span> (Sparse PBR 体素烘焙)
                  <br />
                  Bundles: <span style={{ color: '#7dd3fc' }}>.vxc</span> (直接加载到舞台)
                </div>
              </div>

              <div
                style={{
                  background: '#0e131d',
                  border: BORDER,
                  borderRadius: 6,
                  padding: '10px 12px',
                  display: 'grid',
                  gap: 8,
                }}
              >
                <div style={{ fontFamily: MONO, fontSize: 9.5, color: '#64748b', letterSpacing: '0.06em' }}>
                  ZERO-FILE QUICK TRY · 零文件一键试玩
                </div>
                <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
                  <button
                    type="button"
                    disabled={loadingSample !== null}
                    onClick={() => void loadBuiltInSample('image')}
                    style={{
                      background: '#132133',
                      color: '#e0f2fe',
                      border: '1px solid #2e4b6e',
                      borderRadius: 4,
                      padding: '8px 10px',
                      fontSize: 10.5,
                      fontFamily: MONO,
                      fontWeight: 600,
                      cursor: loadingSample ? 'wait' : 'pointer',
                      textAlign: 'left',
                    }}
                  >
                    {loadingSample === 'image'
                      ? '⏳ 正在加载示例图...'
                      : '🦊 试玩示例图 (青丘九尾 PNG)'}
                  </button>
                  <button
                    type="button"
                    disabled={loadingSample !== null}
                    onClick={() => void loadBuiltInSample('glb')}
                    style={{
                      background: '#132133',
                      color: '#e0f2fe',
                      border: '1px solid #2e4b6e',
                      borderRadius: 4,
                      padding: '8px 10px',
                      fontSize: 10.5,
                      fontFamily: MONO,
                      fontWeight: 600,
                      cursor: loadingSample ? 'wait' : 'pointer',
                      textAlign: 'left',
                    }}
                  >
                    {loadingSample === 'glb'
                      ? '⏳ 正在加载示例 3D...'
                      : '🤖 试玩示例 3D (VoxBot GLB)'}
                  </button>
                </div>
              </div>
            </div>
          )}

          {mode === 'image' && (
            <div style={{ display: 'grid', gridTemplateColumns: '1fr 276px', gap: 14 }}>
              {/* Previews */}
              <div style={{ display: 'flex', flexDirection: 'column', gap: 10, minWidth: 0 }}>
                <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
                  <div
                    style={{
                      border: BORDER,
                      borderRadius: 5,
                      overflow: 'hidden',
                      display: 'flex',
                      flexDirection: 'column',
                    }}
                  >
                    <div
                      style={{
                        padding: '4px 8px',
                        fontSize: 9.5,
                        fontFamily: MONO,
                        color: '#94a3b8',
                        background: '#0e131d',
                        borderBottom: BORDER,
                      }}
                    >
                      ORIGINAL {preview ? `· ${preview.srcWidth}×${preview.srcHeight}` : ''}
                    </div>
                    <div
                      style={{
                        ...CHECKERBOARD_BG,
                        height: 280,
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'center',
                        padding: 10,
                      }}
                    >
                      {sourceUrl && (
                        <img
                          src={sourceUrl}
                          alt="Original"
                          style={{ maxWidth: '100%', maxHeight: '100%', objectFit: 'contain' }}
                        />
                      )}
                    </div>
                  </div>

                  <div
                    style={{
                      border: '1px solid #2e4b6e',
                      borderRadius: 5,
                      overflow: 'hidden',
                      display: 'flex',
                      flexDirection: 'column',
                    }}
                  >
                    <div
                      style={{
                        padding: '4px 8px',
                        fontSize: 9.5,
                        fontFamily: MONO,
                        color: '#7dd3fc',
                        background: '#132133',
                        borderBottom: BORDER,
                      }}
                    >
                      PIXELIZED {preview ? `· ${preview.width}×${preview.height} px` : ''}
                    </div>
                    <div
                      style={{
                        ...CHECKERBOARD_BG,
                        height: 280,
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'center',
                        padding: 10,
                      }}
                    >
                      {preview?.dataUrl && (
                        <img
                          src={preview.dataUrl}
                          alt="Pixelized preview"
                          style={{
                            width: '100%',
                            height: '100%',
                            objectFit: 'contain',
                            imageRendering: 'pixelated',
                          }}
                        />
                      )}
                    </div>
                  </div>
                </div>

                {/* Live readout */}
                <div
                  style={{
                    display: 'grid',
                    gridTemplateColumns: 'repeat(3, 1fr)',
                    gap: 8,
                    fontFamily: MONO,
                  }}
                >
                  {[
                    ['Output Size', preview ? `${preview.width}×${preview.height} px` : '-'],
                    ['Opaque Pixels', preview ? preview.opaquePixels.toLocaleString() : '-'],
                    ['Est. .vxc Size', preview ? `~${preview.estimatedVxcKb.toFixed(1)} KB` : '-'],
                  ].map(([label, val]) => (
                    <div
                      key={label}
                      style={{
                        background: '#0b0e14',
                        border: BORDER,
                        borderRadius: 4,
                        padding: '7px 10px',
                      }}
                    >
                      <div style={{ fontSize: 9, color: '#64748b', textTransform: 'uppercase' }}>
                        {label}
                      </div>
                      <div style={{ fontSize: 12, color: '#e2e8f0', marginTop: 2 }}>{val}</div>
                    </div>
                  ))}
                </div>

                {/* Live CLI preview & Matting Sidecar tip */}
                <div
                  style={{
                    background: '#0b0e14',
                    border: BORDER,
                    borderRadius: 4,
                    padding: '7px 10px',
                    fontFamily: MONO,
                    display: 'grid',
                    gap: 4,
                  }}
                >
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                    <span style={{ fontSize: 9, color: '#64748b', textTransform: 'uppercase' }}>
                      CLI Preview
                    </span>
                    <button
                      onClick={async () => {
                        try {
                          await navigator.clipboard.writeText(buildImageCliCmd(clampedTargetHeight));
                          setCopiedCli(true);
                          window.setTimeout(() => setCopiedCli(false), 1600);
                        } catch {
                          setCopiedCli(false);
                        }
                      }}
                      style={{
                        background: '#141a26',
                        color: copiedCli ? '#4ade80' : '#7dd3fc',
                        border: BORDER,
                        borderRadius: 3,
                        padding: '1px 6px',
                        fontSize: 9,
                        fontFamily: MONO,
                        cursor: 'pointer',
                      }}
                    >
                      {copiedCli ? 'Copied ✓' : 'Copy'}
                    </button>
                  </div>
                  <code
                    style={{
                      fontSize: 9.5,
                      color: '#94a3b8',
                      whiteSpace: 'pre-wrap',
                      wordBreak: 'break-all',
                      lineHeight: 1.4,
                    }}
                  >
                    {buildImageCliCmd(clampedTargetHeight)}
                  </code>
                  <div style={{ fontSize: 9, color: '#7dd3fc', lineHeight: 1.4 }}>
                    Matting Sidecar: busy photo background? Append{' '}
                    <span style={{ color: '#fde68a' }}>--matting-cmd &quot;rembg i&quot;</span>
                  </div>
                </div>
              </div>

              {/* Controls */}
              <div
                style={{
                  background: '#0e131d',
                  border: BORDER,
                  borderRadius: 5,
                  padding: 12,
                  display: 'flex',
                  flexDirection: 'column',
                  gap: 11,
                  fontFamily: MONO,
                  fontSize: 10.5,
                }}
              >
                <div>
                  <div style={{ display: 'flex', justifyContent: 'space-between', color: '#94a3b8', marginBottom: 3 }}>
                    <span>Pixel Density</span>
                    <span style={{ color: '#7dd3fc' }}>{clampedTargetHeight} px</span>
                  </div>
                  <input
                    type="range"
                    min={16}
                    max={maxTargetHeight}
                    step={1}
                    value={clampedTargetHeight}
                    onChange={(e) => setTargetHeight(Number(e.target.value))}
                    style={{ width: '100%' }}
                  />
                  <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 9, color: '#64748b', marginTop: 1 }}>
                    <span>16 Retro</span>
                    <span>{maxTargetHeight} Max</span>
                  </div>
                  <div style={{ display: 'flex', gap: 4, flexWrap: 'wrap', marginTop: 6 }}>
                    {[24, 48, 96, 140].map((preset) => {
                      const val = Math.min(maxTargetHeight, preset);
                      return (
                        <button
                          key={preset}
                          disabled={preset > maxTargetHeight}
                          onClick={() => setTargetHeight(val)}
                          style={{
                            ...pillStyle(clampedTargetHeight === preset),
                            opacity: preset > maxTargetHeight ? 0.35 : 1,
                            cursor: preset > maxTargetHeight ? 'not-allowed' : 'pointer',
                          }}
                        >
                          {preset}px
                        </button>
                      );
                    })}
                    <button
                      onClick={() => setTargetHeight(maxTargetHeight)}
                      style={pillStyle(clampedTargetHeight === maxTargetHeight)}
                    >
                      Max
                    </button>
                  </div>
                </div>

                <div>
                  <div style={{ color: '#94a3b8', marginBottom: 4 }}>Downscale Mode</div>
                  <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr 1fr', gap: 4 }}>
                    {([
                      ['contrast', 'PixelOE'],
                      ['nearest', 'Nearest'],
                      ['lanczos', 'Lanczos'],
                    ] as const).map(([m, label]) => (
                      <button
                        key={m}
                        onClick={() => setDownscaleMode(m)}
                        style={pillStyle(downscaleMode === m)}
                      >
                        {label}
                      </button>
                    ))}
                  </div>
                </div>

                <div>
                  <div style={{ display: 'flex', justifyContent: 'space-between', color: '#94a3b8', marginBottom: 2 }}>
                    <span>Outline Expand</span>
                    <span style={{ color: '#e2e8f0' }}>{Math.round(outlineExpand * 100)}%</span>
                  </div>
                  <input
                    type="range"
                    min={0}
                    max={1}
                    step={0.05}
                    disabled={downscaleMode !== 'contrast'}
                    value={outlineExpand}
                    onChange={(e) => setOutlineExpand(Number(e.target.value))}
                    style={{ width: '100%', opacity: downscaleMode === 'contrast' ? 1 : 0.4 }}
                  />
                </div>

                <div>
                  <div style={{ color: '#94a3b8', marginBottom: 4 }}>Palette Colors</div>
                  <div style={{ display: 'flex', gap: 4, flexWrap: 'wrap' }}>
                    {PALETTE_OPTIONS.map((opt) => (
                      <button
                        key={opt === null ? 'true' : String(opt)}
                        onClick={() => setPaletteColors(opt)}
                        style={pillStyle(paletteColors === opt)}
                      >
                        {opt === null ? 'True Color' : opt}
                      </button>
                    ))}
                  </div>
                </div>

                <div>
                  <div style={{ display: 'flex', justifyContent: 'space-between', color: '#94a3b8', marginBottom: 2 }}>
                    <span>Bayer Dither</span>
                    <span style={{ color: '#e2e8f0' }}>
                      {paletteColors === null ? 'Off' : `${Math.round(ditherStrength * 100)}%`}
                    </span>
                  </div>
                  <input
                    type="range"
                    min={0}
                    max={1}
                    step={0.05}
                    disabled={paletteColors === null}
                    value={ditherStrength}
                    onChange={(e) => setDitherStrength(Number(e.target.value))}
                    style={{ width: '100%', opacity: paletteColors === null ? 0.35 : 1 }}
                  />
                </div>

                <div>
                  <div style={{ display: 'flex', justifyContent: 'space-between', color: '#94a3b8', marginBottom: 2 }}>
                    <span>BG Tolerance</span>
                    <span style={{ color: '#e2e8f0' }}>
                      {bgTolerance === 0 ? 'Off' : bgTolerance}
                    </span>
                  </div>
                  <input
                    type="range"
                    min={0}
                    max={80}
                    step={1}
                    value={bgTolerance}
                    onChange={(e) => setBgTolerance(Number(e.target.value))}
                    style={{ width: '100%' }}
                  />
                </div>
              </div>
            </div>
          )}

          {mode === 'mesh' && (
            <div style={{ display: 'grid', gap: 12, fontFamily: MONO, fontSize: 11 }}>
              <div
                style={{
                  background: '#0e131d',
                  border: BORDER,
                  borderRadius: 5,
                  padding: 12,
                  display: 'grid',
                  gap: 8,
                }}
              >
                <div style={{ display: 'flex', justifyContent: 'space-between', color: '#94a3b8' }}>
                  <span>Voxel Density (Sparse 8×8×8 Surface)</span>
                  <span style={{ color: '#7dd3fc', fontWeight: 600 }}>{meshResolution}³</span>
                </div>
                <input
                  type="range"
                  min={24}
                  max={384}
                  step={4}
                  value={meshResolution}
                  onChange={(e) => setMeshResolution(Number(e.target.value))}
                  style={{ width: '100%' }}
                />
                <div style={{ display: 'flex', gap: 5, flexWrap: 'wrap' }}>
                  {MESH_PRESETS.map((res) => (
                    <button
                      key={res}
                      onClick={() => setMeshResolution(res)}
                      style={pillStyle(meshResolution === res)}
                    >
                      {res}³
                    </button>
                  ))}
                </div>
              </div>

              <div
                style={{
                  display: 'grid',
                  gridTemplateColumns: 'repeat(2, 1fr)',
                  gap: 8,
                }}
              >
                {[
                  ['Grid Resolution', `${meshResolution} × ${meshResolution} × ${meshResolution}`],
                  ['Est. Surface Voxels', meshBudget.estimatedVoxels.toLocaleString()],
                  ['Est. .vxc Size', `~${meshBudget.estimatedVxcKb} KB`],
                  ['Performance Tier', meshBudget.tierLabel],
                ].map(([label, val], idx) => (
                  <div
                    key={label}
                    style={{
                      background: '#0b0e14',
                      border: BORDER,
                      borderRadius: 4,
                      padding: '9px 11px',
                    }}
                  >
                    <div style={{ fontSize: 9, color: '#64748b', textTransform: 'uppercase' }}>
                      {label}
                    </div>
                    <div
                      style={{
                        fontSize: 12.5,
                        marginTop: 3,
                        color: idx === 3 ? meshBudget.tierColor : '#e2e8f0',
                        fontWeight: idx === 3 ? 600 : 500,
                      }}
                    >
                      {val}
                    </div>
                  </div>
                ))}
              </div>
            </div>
          )}

          {errorMsg && (
            <div
              style={{
                marginTop: 10,
                padding: '8px 10px',
                borderRadius: 4,
                border: '1px solid #7f1d1d',
                background: '#2a1215',
                color: '#fca5a5',
                fontFamily: MONO,
                fontSize: 10.5,
              }}
            >
              {errorMsg}
            </div>
          )}

          {cliFallback && (
            <div
              style={{
                marginTop: 10,
                padding: '10px 12px',
                borderRadius: 5,
                border: '1px solid #92400e',
                background: '#1c150c',
                display: 'grid',
                gap: 7,
              }}
            >
              <div style={{ fontSize: 10.5, color: '#fde68a', fontFamily: MONO }}>
                当前 WASM 构建尚未包含内置转换器，可使用以下命令在本地转换，或先添加预览占位：
              </div>
              <pre
                style={{
                  margin: 0,
                  padding: '7px 9px',
                  background: '#0b0e14',
                  border: BORDER,
                  borderRadius: 4,
                  fontFamily: MONO,
                  fontSize: 10,
                  color: '#cbd5e1',
                  whiteSpace: 'pre-wrap',
                  wordBreak: 'break-all',
                }}
              >
                {cliFallback}
              </pre>
              {mode === 'image' && (
                <div style={{ fontSize: 9.5, color: '#94a3b8', fontFamily: MONO }}>
                  Matting Sidecar tip: for busy photo backgrounds, append{' '}
                  <span style={{ color: '#fde68a' }}>--matting-cmd &quot;rembg i&quot;</span>
                </div>
              )}
              <div style={{ display: 'flex', gap: 6, justifyContent: 'flex-end' }}>
                <button
                  onClick={() => void handleCopyCli()}
                  style={{
                    background: '#141a26',
                    color: copiedCli ? '#4ade80' : '#e2e8f0',
                    border: BORDER,
                    borderRadius: 3,
                    padding: '4px 10px',
                    fontSize: 10,
                    fontFamily: MONO,
                    cursor: 'pointer',
                  }}
                >
                  {copiedCli ? 'Copied ✓' : 'Copy CLI'}
                </button>
                {mode === 'image' && preview && (
                  <button
                    onClick={() => {
                      const specBadge = `${preview.width}×${preview.height} RGBA8 · ${downscaleMode}`;
                      onConvertImage(assetId, null, preview.dataUrl, specBadge, cliFallback);
                      onClose();
                    }}
                    style={{
                      background: '#172740',
                      color: '#7dd3fc',
                      border: '1px solid #38bdf8',
                      borderRadius: 3,
                      padding: '4px 10px',
                      fontSize: 10,
                      fontFamily: MONO,
                      cursor: 'pointer',
                    }}
                  >
                    Add Preview Only
                  </button>
                )}
                {mode === 'mesh' && (
                  <button
                    onClick={() => {
                      const specBadge = `${meshBudget.estimatedVoxels.toLocaleString()} vox · ${meshResolution}³`;
                      onConvertMesh(assetId, null, specBadge, cliFallback);
                      onClose();
                    }}
                    style={{
                      background: '#172740',
                      color: '#7dd3fc',
                      border: '1px solid #38bdf8',
                      borderRadius: 3,
                      padding: '4px 10px',
                      fontSize: 10,
                      fontFamily: MONO,
                      cursor: 'pointer',
                    }}
                  >
                    Add Placeholder
                  </button>
                )}
              </div>
            </div>
          )}
        </div>

        {/* Footer */}
        {mode !== 'empty' && (
          <div
            style={{
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'space-between',
              padding: '10px 14px',
              background: '#0e131d',
              borderTop: BORDER,
              flexShrink: 0,
            }}
          >
            <div style={{ fontFamily: MONO, fontSize: 10, color: '#64748b' }}>
              ID: <span style={{ color: '#cbd5e1' }}>{assetId}</span>
            </div>
            <div style={{ display: 'flex', gap: 8 }}>
              <button
                onClick={onClose}
                style={{
                  background: '#141a26',
                  color: '#cbd5e1',
                  border: BORDER,
                  borderRadius: 4,
                  padding: '6px 12px',
                  fontSize: 11,
                  fontFamily: MONO,
                  cursor: 'pointer',
                }}
              >
                Cancel
              </button>
              {mode === 'image' ? (
                <button
                  disabled={converting || !preview}
                  onClick={handleConvertImageClick}
                  style={{
                    background: '#0284c7',
                    color: '#f8fafc',
                    border: '1px solid #38bdf8',
                    borderRadius: 4,
                    padding: '6px 14px',
                    fontSize: 11,
                    fontWeight: 600,
                    fontFamily: MONO,
                    cursor: converting || !preview ? 'not-allowed' : 'pointer',
                    opacity: converting || !preview ? 0.55 : 1,
                  }}
                >
                  {converting ? 'Converting...' : 'Convert & Load to Stage'}
                </button>
              ) : (
                <button
                  disabled={converting}
                  onClick={handleConvertMeshClick}
                  style={{
                    background: '#0284c7',
                    color: '#f8fafc',
                    border: '1px solid #38bdf8',
                    borderRadius: 4,
                    padding: '6px 14px',
                    fontSize: 11,
                    fontWeight: 600,
                    fontFamily: MONO,
                    cursor: converting ? 'not-allowed' : 'pointer',
                    opacity: converting ? 0.55 : 1,
                  }}
                >
                  {converting ? 'Baking...' : 'Bake 3D & Load to Stage'}
                </button>
              )}
            </div>
          </div>
        )}
      </div>
    </div>
  );
};
