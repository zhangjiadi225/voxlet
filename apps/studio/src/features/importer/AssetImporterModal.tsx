import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  assetUrl,
  BORDER,
  COLORS,
  IconCheck,
  IconClose,
  IconCopy,
  IconCube,
  IconImage,
  IconSliders,
  IconUpload,
  MONO,
  SANS,
  SegmentedControl,
  Slider,
  Switch,
  useI18n,
} from '../../shared';
import {
  estimateMeshBudget,
  pixelizeImagePreview,
  type ImagePixelizePreviewResult,
  type MeshRepresentationMode,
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
  convertMeshToSurfelVxc?: (
    bytes: Uint8Array,
    id: string,
    resolution: number,
    outlineEnabled: boolean,
    retargetPresets?: boolean
  ) => Uint8Array | null;
  autoLoadSample?: 'image' | 'glb' | null;
  onAutoLoadConsumed?: () => void;
}

type ImporterMode = 'empty' | 'image' | 'mesh';

const CHECKERBOARD_BG: React.CSSProperties = {
  backgroundImage:
    'linear-gradient(45deg, #1a1c21 25%, transparent 25%), linear-gradient(-45deg, #1a1c21 25%, transparent 25%), linear-gradient(45deg, transparent 75%, #1a1c21 75%), linear-gradient(-45deg, transparent 75%, #1a1c21 75%)',
  backgroundSize: '14px 14px',
  backgroundPosition: '0 0, 0 7px, 7px -7px, -7px 0px',
  backgroundColor: '#111216',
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
  convertMeshToSurfelVxc,
  autoLoadSample = null,
  onAutoLoadConsumed,
}) => {
  const { lang, tr } = useI18n();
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
  const [meshRepresentation, setMeshRepresentation] = useState<MeshRepresentationMode>('surfel');
  const [surfelOutline, setSurfelOutline] = useState<boolean>(false);
  const [autoRetargetHumanoid, setAutoRetargetHumanoid] = useState<boolean>(true);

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

  const meshBudget = useMemo(
    () => estimateMeshBudget(meshResolution, meshRepresentation),
    [meshResolution, meshRepresentation]
  );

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
          setErrorMsg(`Failed to read image file: ${file.name}`);
        };
        img.src = url;
        return;
      }

      setErrorMsg('Supported formats: .png / .webp / .jpg / .glb / .vrm / .vxc');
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
          throw new Error(`Sample file not ready (${sample.url})`);
        }
        const blob = await resp.blob();
        const file = new File([blob], sample.name, { type: sample.mime });
        await handleFile(file);
      } catch (err) {
        setErrorMsg(`Failed to load sample: ${(err as Error).message}`);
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

  const buildMeshCliCmd = (): string => {
    const parts = [
      'voxlet bake-mesh',
      `"${fileName}"`,
      `--out-pack ${assetId}.vxpack`,
      `--out-scene ${assetId}.vxc`,
      `--id ${assetId}`,
      `--resolution ${meshResolution}`,
    ];
    if (meshRepresentation === 'surfel') {
      parts.push('--representation surfel', '--anim-mode auto');
      if (surfelOutline) parts.push('--surfel-outline');
      if (autoRetargetHumanoid) parts.push('--retarget-presets');
    }
    return parts.join(' ');
  };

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
    const specBadge =
      meshRepresentation === 'surfel'
        ? `${meshBudget.estimatedVoxels.toLocaleString()} surfels · ${meshResolution}³${surfelOutline ? ' · 1px' : ''}`
        : `${meshBudget.estimatedVoxels.toLocaleString()} vox · ${meshResolution}³`;

    try {
      const vxcBytes =
        meshRepresentation === 'surfel'
          ? (convertMeshToSurfelVxc?.(
              fileBytes,
              assetId,
              meshResolution,
              surfelOutline,
              autoRetargetHumanoid
            ) ?? null)
          : convertMeshToVxc(fileBytes, assetId, meshResolution);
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

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label={tr('Pixel Lab & Asset Importer', '像素工坊与素材导入')}
      className="vx-modal-backdrop"
      onClick={onClose}
    >
      <div
        className="vx-modal-sheet"
        onClick={(e) => e.stopPropagation()}
        style={{
          width: mode === 'image' ? 860 : 580,
          maxWidth: '96vw',
          maxHeight: '92vh',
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
            flexShrink: 0,
            gap: 10,
          }}
        >
          <div style={{ display: 'flex', alignItems: 'center', gap: 9, minWidth: 0 }}>
            <IconSliders size={15} color={COLORS.accent} />
            <span style={{ fontSize: 13.5, fontWeight: 600, color: COLORS.textPrimary, whiteSpace: 'nowrap' }}>
              {tr('Pixel Lab & Asset Importer', '像素工坊与素材导入')}
            </span>
            {fileName && (
              <span
                className="vx-num"
                style={{
                  fontSize: 10.5,
                  color: '#82c4ff',
                  background: COLORS.bgCard,
                  border: BORDER,
                  borderRadius: 6,
                  padding: '2px 8px',
                  overflow: 'hidden',
                  textOverflow: 'ellipsis',
                  whiteSpace: 'nowrap',
                  maxWidth: 240,
                }}
              >
                {fileName}
              </span>
            )}
          </div>

          <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexShrink: 0 }}>
            {mode !== 'empty' && (
              <>
                <button
                  type="button"
                  className="vx-btn"
                  disabled={loadingSample !== null}
                  onClick={() => void loadBuiltInSample('image')}
                  title={tr('Load built-in sample sprite (Nine-Tailed Fox PNG)', '加载内置示例精灵图（九尾小灵狐 PNG）')}
                  style={{ padding: '4px 8px', fontSize: 11 }}
                >
                  <IconImage size={12} color={COLORS.accent} />
                  <span>{loadingSample === 'image' ? tr('Loading...', '加载中...') : tr('Sample PNG', '示例图片')}</span>
                </button>
                <button
                  type="button"
                  className="vx-btn"
                  disabled={loadingSample !== null}
                  onClick={() => void loadBuiltInSample('glb')}
                  title={tr('Load built-in sample 3D model (VoxBot GLB)', '加载内置示例 3D 模型（VoxBot GLB）')}
                  style={{ padding: '4px 8px', fontSize: 11 }}
                >
                  <IconCube size={12} color={COLORS.ice} />
                  <span>{loadingSample === 'glb' ? tr('Loading...', '加载中...') : tr('Sample GLB', '示例 3D 模型')}</span>
                </button>
                <button
                  type="button"
                  className="vx-btn"
                  onClick={resetToDropzone}
                  style={{ padding: '4px 8px', fontSize: 11 }}
                >
                  {tr('Change File', '更换文件')}
                </button>
              </>
            )}
            <button
              type="button"
              aria-label="Close importer"
              className="vx-btn-ghost"
              onClick={onClose}
              style={{
                width: 28,
                height: 28,
                borderRadius: 8,
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                padding: 0,
                cursor: 'pointer',
              }}
            >
              <IconClose size={14} />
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
        <div style={{ flex: 1, minHeight: 0, overflowY: 'auto', padding: 16 }}>
          {mode === 'empty' && (
            <div style={{ display: 'grid', gap: 14 }}>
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
                  border: `1.5px dashed ${dragging ? COLORS.accent : 'rgba(255,255,255,0.14)'}`,
                  borderRadius: 12,
                  padding: '38px 24px',
                  background: dragging ? COLORS.accentSoft : COLORS.bgTrough,
                  textAlign: 'center',
                  cursor: 'pointer',
                  display: 'grid',
                  gap: 10,
                  justifyItems: 'center',
                  transition: 'all 140ms cubic-bezier(0.22, 1, 0.36, 1)',
                }}
              >
                <div
                  style={{
                    width: 40,
                    height: 40,
                    borderRadius: 10,
                    background: COLORS.bgCard,
                    border: BORDER,
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'center',
                    color: COLORS.accent,
                  }}
                >
                  <IconUpload size={18} />
                </div>
                <div style={{ fontSize: 13.5, fontWeight: 600, color: COLORS.textPrimary }}>
                  {tr('Drop or click to select an asset file', '拖拽或点击选择本地素材文件')}
                </div>
                <div style={{ fontSize: 11.5, color: COLORS.textSecondary, lineHeight: 1.7 }}>
                  {tr('Images:', '图片：')}{' '}
                  <span className="vx-num" style={{ color: '#82c4ff' }}>.png · .webp · .jpg</span>{' '}
                  {tr('(PixelOE live pixel density workbench)', '（PixelOE 实时动态像素密度调节）')}
                  <br />
                  {tr('3D Models:', '3D 模型：')}{' '}
                  <span className="vx-num" style={{ color: '#82c4ff' }}>.glb · .vrm</span>{' '}
                  {tr('(Sparse 8×8×8 PBR surface voxel baking)', '（稀疏 8×8×8 PBR 表层微体素烘焙）')}
                  <br />
                  {tr('Bundles:', '成品包：')}{' '}
                  <span className="vx-num" style={{ color: '#82c4ff' }}>.vxc</span>{' '}
                  {tr('(Load directly onto the WebGPU stage)', '（直接加载至 WebGPU 舞台运行）')}
                </div>
              </div>

              <div className="vx-card" style={{ gap: 10 }}>
                <span style={{ fontSize: 11.5, fontWeight: 600, color: COLORS.textSecondary }}>
                  {tr('Try Built-in Samples (No Local Files Needed)', '免上传体验内置示例')}
                </span>
                <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
                  <button
                    type="button"
                    className="vx-btn"
                    disabled={loadingSample !== null}
                    onClick={() => void loadBuiltInSample('image')}
                    style={{
                      padding: '10px 12px',
                      justifyContent: 'flex-start',
                      gap: 10,
                      borderRadius: 9,
                    }}
                  >
                    <div
                      style={{
                        width: 28,
                        height: 28,
                        borderRadius: 7,
                        background: COLORS.accentSoft,
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'center',
                        color: '#5AC8FA',
                        flexShrink: 0,
                      }}
                    >
                      <IconImage size={14} />
                    </div>
                    <div style={{ textAlign: 'left', minWidth: 0 }}>
                      <div style={{ fontSize: 12, fontWeight: 600, color: COLORS.textPrimary }}>
                        {loadingSample === 'image'
                          ? tr('Loading sample...', '正在加载示例...')
                          : tr('Sample PNG · Nine-Tailed Fox', '示例图片 · 九尾小灵狐')}
                      </div>
                      <div style={{ fontSize: 10, color: COLORS.textTertiary, marginTop: 1 }}>
                        {tr('PNG · Live pixel density & palette controls', 'PNG · 动态像素密度与调色板量化')}
                      </div>
                    </div>
                  </button>

                  <button
                    type="button"
                    className="vx-btn"
                    disabled={loadingSample !== null}
                    onClick={() => void loadBuiltInSample('glb')}
                    style={{
                      padding: '10px 12px',
                      justifyContent: 'flex-start',
                      gap: 10,
                      borderRadius: 9,
                    }}
                  >
                    <div
                      style={{
                        width: 28,
                        height: 28,
                        borderRadius: 7,
                        background: 'rgba(100, 210, 255, 0.14)',
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'center',
                        color: COLORS.ice,
                        flexShrink: 0,
                      }}
                    >
                      <IconCube size={14} />
                    </div>
                    <div style={{ textAlign: 'left', minWidth: 0 }}>
                      <div style={{ fontSize: 12, fontWeight: 600, color: COLORS.textPrimary }}>
                        {loadingSample === 'glb'
                          ? tr('Loading sample...', '正在加载示例...')
                          : tr('Sample GLB · VoxBot 3D', '示例 3D 模型 · VoxBot')}
                      </div>
                      <div style={{ fontSize: 10, color: COLORS.textTertiary, marginTop: 1 }}>
                        {tr('GLB · In-browser 3D voxel baking', 'GLB · 浏览器内实时 3D 体素烘焙')}
                      </div>
                    </div>
                  </button>
                </div>
              </div>
            </div>
          )}

          {mode === 'image' && (
            <div style={{ display: 'grid', gridTemplateColumns: '1fr 278px', gap: 14 }}>
              {/* Side-by-side Previews */}
              <div style={{ display: 'flex', flexDirection: 'column', gap: 10, minWidth: 0 }}>
                <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
                  <div
                    style={{
                      border: BORDER,
                      borderRadius: 10,
                      overflow: 'hidden',
                      display: 'flex',
                      flexDirection: 'column',
                      background: COLORS.bgCard,
                    }}
                  >
                    <div
                      style={{
                        padding: '6px 10px',
                        fontSize: 10.5,
                        color: COLORS.textSecondary,
                        borderBottom: BORDER,
                        display: 'flex',
                        justifyContent: 'space-between',
                      }}
                    >
                      <span>{tr('Original', '原图')}</span>
                      <span className="vx-num" style={{ color: COLORS.textTertiary }}>
                        {preview ? `${preview.srcWidth}×${preview.srcHeight}` : ''}
                      </span>
                    </div>
                    <div
                      style={{
                        ...CHECKERBOARD_BG,
                        height: 268,
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'center',
                        padding: 12,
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
                      border: `1px solid ${COLORS.accentBorder}`,
                      borderRadius: 10,
                      overflow: 'hidden',
                      display: 'flex',
                      flexDirection: 'column',
                      background: COLORS.bgCard,
                    }}
                  >
                    <div
                      style={{
                        padding: '6px 10px',
                        fontSize: 10.5,
                        color: '#82c4ff',
                        background: COLORS.accentSoft,
                        borderBottom: BORDER,
                        display: 'flex',
                        justifyContent: 'space-between',
                      }}
                    >
                      <span>{tr('Pixelized Preview', '像素化预览')}</span>
                      <span className="vx-num">
                        {preview ? `${preview.width}×${preview.height} px` : ''}
                      </span>
                    </div>
                    <div
                      style={{
                        ...CHECKERBOARD_BG,
                        height: 268,
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'center',
                        padding: 12,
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

                {/* Live Readout */}
                <div style={{ display: 'grid', gridTemplateColumns: 'repeat(3, 1fr)', gap: 8 }}>
                  {[
                    [tr('Output Size', '输出尺寸'), preview ? `${preview.width}×${preview.height} px` : '—'],
                    [tr('Opaque Pixels', '有效像素数'), preview ? preview.opaquePixels.toLocaleString() : '—'],
                    [tr('Est. .vxc Size', '预估 .vxc 体积'), preview ? `~${preview.estimatedVxcKb.toFixed(1)} KB` : '—'],
                  ].map(([label, val]) => (
                    <div
                      key={label}
                      style={{
                        background: COLORS.bgCard,
                        border: BORDER,
                        borderRadius: 8,
                        padding: '8px 10px',
                      }}
                    >
                      <div style={{ fontSize: 10, color: COLORS.textTertiary }}>{label}</div>
                      <div className="vx-num" style={{ fontSize: 12.5, fontWeight: 600, color: COLORS.textPrimary, marginTop: 2 }}>
                        {val}
                      </div>
                    </div>
                  ))}
                </div>

                {/* CLI Preview */}
                <div
                  style={{
                    background: COLORS.bgTrough,
                    border: BORDER,
                    borderRadius: 9,
                    padding: '9px 11px',
                    display: 'grid',
                    gap: 5,
                  }}
                >
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                    <span style={{ fontSize: 10.5, fontWeight: 500, color: COLORS.textSecondary }}>
                      {tr('Equivalent CLI Command', '等效 CLI 命令')}
                    </span>
                    <button
                      type="button"
                      className="vx-btn"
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
                        padding: '2px 7px',
                        fontSize: 10,
                        color: copiedCli ? COLORS.green : undefined,
                      }}
                    >
                      {copiedCli ? <IconCheck size={11} /> : <IconCopy size={11} />}
                      <span>{copiedCli ? tr('Copied', '已复制') : tr('Copy', '复制')}</span>
                    </button>
                  </div>
                  <code
                    style={{
                      fontFamily: MONO,
                      fontSize: 10,
                      color: COLORS.textTertiary,
                      whiteSpace: 'pre-wrap',
                      wordBreak: 'break-all',
                      lineHeight: 1.45,
                    }}
                  >
                    {buildImageCliCmd(clampedTargetHeight)}
                  </code>
                  <div style={{ fontSize: 10, color: COLORS.textTertiary }}>
                    {tr('For complex photographic backgrounds, append ', '复杂实拍背景可附加 ')}{' '}
                    <span className="vx-num" style={{ color: COLORS.amber }}>--matting-cmd &quot;rembg i&quot;</span>
                  </div>
                </div>
              </div>

              {/* Right Controls Card */}
              <div className="vx-card" style={{ gap: 12 }}>
                <div style={{ display: 'flex', flexDirection: 'column', gap: 5 }}>
                  <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 11.5 }}>
                    <span style={{ color: COLORS.textSecondary }}>{tr('Pixel Density (Height)', '像素密度（目标高度）')}</span>
                    <span className="vx-num" style={{ color: '#82c4ff', fontWeight: 600 }}>
                      {clampedTargetHeight} px
                    </span>
                  </div>
                  <Slider
                    min={16}
                    max={maxTargetHeight}
                    step={1}
                    value={clampedTargetHeight}
                    onChange={setTargetHeight}
                    ariaLabel={tr('Pixel Density', '像素密度')}
                  />
                  <div style={{ display: 'flex', gap: 4, flexWrap: 'wrap', marginTop: 3 }}>
                    {[24, 48, 96, 140].map((preset) => {
                      const val = Math.min(maxTargetHeight, preset);
                      return (
                        <button
                          key={preset}
                          type="button"
                          className="vx-pill vx-num"
                          disabled={preset > maxTargetHeight}
                          data-active={clampedTargetHeight === preset ? 'true' : 'false'}
                          onClick={() => setTargetHeight(val)}
                          style={{ padding: '3px 7px', fontSize: 10 }}
                        >
                          {preset}px
                        </button>
                      );
                    })}
                    <button
                      type="button"
                      className="vx-pill"
                      data-active={clampedTargetHeight === maxTargetHeight ? 'true' : 'false'}
                      onClick={() => setTargetHeight(maxTargetHeight)}
                      style={{ padding: '3px 7px', fontSize: 10 }}
                    >
                      {tr('Max', '最高')}
                    </button>
                  </div>
                </div>

                <div style={{ display: 'flex', flexDirection: 'column', gap: 5 }}>
                  <span style={{ fontSize: 11.5, color: COLORS.textSecondary }}>{tr('Downscale Filter', '降采样算法')}</span>
                  <SegmentedControl<PixelDownscaleMode>
                    fullWidth
                    size="xs"
                    ariaLabel={tr('Downscale filter', '降采样算法')}
                    value={downscaleMode}
                    onChange={setDownscaleMode}
                    options={[
                      { value: 'contrast', label: 'PixelOE' },
                      { value: 'nearest', label: tr('Nearest', '最近邻') },
                      { value: 'lanczos', label: 'Lanczos' },
                    ]}
                  />
                </div>

                <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                  <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 11.5 }}>
                    <span style={{ color: COLORS.textSecondary }}>{tr('Outline Enhance', '描边轮廓增强')}</span>
                    <span className="vx-num" style={{ color: COLORS.textPrimary }}>
                      {Math.round(outlineExpand * 100)}%
                    </span>
                  </div>
                  <Slider
                    min={0}
                    max={1}
                    step={0.05}
                    disabled={downscaleMode !== 'contrast'}
                    value={outlineExpand}
                    onChange={setOutlineExpand}
                    ariaLabel={tr('Outline Enhance', '描边轮廓增强')}
                  />
                </div>

                <div style={{ display: 'flex', flexDirection: 'column', gap: 5 }}>
                  <span style={{ fontSize: 11.5, color: COLORS.textSecondary }}>{tr('Palette Quantization', '调色板量化')}</span>
                  <div style={{ display: 'flex', gap: 4, flexWrap: 'wrap' }}>
                    {PALETTE_OPTIONS.map((opt) => (
                      <button
                        key={opt === null ? 'true' : String(opt)}
                        type="button"
                        className="vx-pill"
                        data-active={paletteColors === opt ? 'true' : 'false'}
                        onClick={() => setPaletteColors(opt)}
                        style={{ padding: '3px 8px', fontSize: 10.5 }}
                      >
                        {opt === null ? tr('True Color', '真彩色') : lang === 'zh' ? `${opt} 色` : `${opt} Colors`}
                      </button>
                    ))}
                  </div>
                </div>

                <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                  <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 11.5 }}>
                    <span style={{ color: COLORS.textSecondary }}>{tr('Bayer Dither', '有序抖动')}</span>
                    <span className="vx-num" style={{ color: COLORS.textPrimary }}>
                      {paletteColors === null ? tr('Off', '关') : `${Math.round(ditherStrength * 100)}%`}
                    </span>
                  </div>
                  <Slider
                    min={0}
                    max={1}
                    step={0.05}
                    disabled={paletteColors === null}
                    value={ditherStrength}
                    onChange={setDitherStrength}
                    ariaLabel={tr('Bayer Dither', '有序抖动')}
                  />
                </div>

                <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                  <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 11.5 }}>
                    <span style={{ color: COLORS.textSecondary }}>{tr('BG Removal Tolerance', '背景抠除容差')}</span>
                    <span className="vx-num" style={{ color: COLORS.textPrimary }}>
                      {bgTolerance === 0 ? tr('Off', '关') : bgTolerance}
                    </span>
                  </div>
                  <Slider
                    min={0}
                    max={80}
                    step={1}
                    value={bgTolerance}
                    onChange={setBgTolerance}
                    ariaLabel={tr('Background Removal Tolerance', '背景抠除容差')}
                  />
                </div>
              </div>
            </div>
          )}

          {mode === 'mesh' && (
            <div style={{ display: 'grid', gap: 12 }}>
              <div className="vx-card" style={{ gap: 10 }}>
                <div style={{ display: 'flex', flexDirection: 'column', gap: 5 }}>
                  <span style={{ fontSize: 11.5, color: COLORS.textSecondary }}>
                    {tr('3D Representation', '3D 粒子表现模式')}
                  </span>
                  <SegmentedControl<MeshRepresentationMode>
                    fullWidth
                    size="xs"
                    ariaLabel={tr('3D Representation', '3D 粒子表现模式')}
                    value={meshRepresentation}
                    onChange={setMeshRepresentation}
                    options={[
                      {
                        value: 'surfel',
                        label: tr('Hollow Surfel Shell (Unified)', '空壳表层粒子 (Surfel 统一)'),
                      },
                      {
                        value: 'sparse-voxel',
                        label: tr('Sparse Voxel (8³ DDA)', '稀疏体素 (8³ DDA 兼容)'),
                      },
                    ]}
                  />
                </div>

                {meshRepresentation === 'surfel' && (
                  <>
                    <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 10 }}>
                      <div>
                        <div style={{ fontSize: 11.5, color: COLORS.textPrimary }}>
                          {tr('1px Silhouette Outline', '1px 外轮廓描边')}
                        </div>
                        <div style={{ fontSize: 10, color: COLORS.textTertiary }}>
                          {tr('Off = pure studio PBR; On = cel-inked outer silhouette', '默认关闭（纯棚拍 PBR）；开启后为外轮廓添加 1px 墨线')}
                        </div>
                      </div>
                      <Switch
                        checked={surfelOutline}
                        onChange={setSurfelOutline}
                        ariaLabel={tr('1px Silhouette Outline', '1px 外轮廓描边')}
                      />
                    </div>
                    <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 10 }}>
                      <div>
                        <div style={{ fontSize: 11.5, color: COLORS.textPrimary }}>
                          {tr('Auto-Animate Humanoid Rig', '人形骨骼自动补齐动画')}
                        </div>
                        <div style={{ fontSize: 10, color: COLORS.textTertiary }}>
                          {tr('Keep built-in clips; auto-retarget 6 presets if a rigged VRM/GLB has none', '保留原生动画；无内置动画的人形 VRM/GLB 自动补齐 6 套动作')}
                        </div>
                      </div>
                      <Switch
                        checked={autoRetargetHumanoid}
                        onChange={setAutoRetargetHumanoid}
                        ariaLabel={tr('Auto-Animate Humanoid Rig', '人形骨骼自动补齐动画')}
                      />
                    </div>
                  </>
                )}

                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                  <span style={{ fontSize: 12, fontWeight: 500, color: COLORS.textSecondary }}>
                    {meshRepresentation === 'surfel'
                      ? tr('Surface Particle Shell Density', '表层粒子壳采样密度')
                      : tr('Sparse Surface Voxel Resolution (8×8×8)', '稀疏表层体素分辨率 (8×8×8)')}
                  </span>
                  <span className="vx-num" style={{ fontSize: 13, color: '#82c4ff', fontWeight: 600 }}>
                    {meshResolution}³
                  </span>
                </div>
                <Slider
                  min={24}
                  max={384}
                  step={4}
                  value={meshResolution}
                  onChange={setMeshResolution}
                  ariaLabel={tr('3D Voxel Resolution', '3D 体素分辨率')}
                />
                <div style={{ display: 'flex', gap: 5, flexWrap: 'wrap' }}>
                  {MESH_PRESETS.map((res) => (
                    <button
                      key={res}
                      type="button"
                      className="vx-pill vx-num"
                      data-active={meshResolution === res ? 'true' : 'false'}
                      onClick={() => setMeshResolution(res)}
                    >
                      {res}³
                    </button>
                  ))}
                </div>
              </div>

              <div style={{ display: 'grid', gridTemplateColumns: 'repeat(2, 1fr)', gap: 8 }}>
                {(meshRepresentation === 'surfel'
                  ? [
                      [tr('Est. Surface Particles', '预估表层粒子数'), meshBudget.estimatedVoxels.toLocaleString()],
                      [tr('Est. Resident VRAM', '预估常驻显存'), `~${meshBudget.estimatedVramKb} KB`],
                      [tr('Est. .vxc Size', '预估 .vxc 体积'), `~${meshBudget.estimatedVxcKb} KB`],
                      [tr('Performance Tier', '性能档位'), meshBudget.tierLabel],
                    ]
                  : [
                      [tr('Grid Size', '体素网格尺寸'), `${meshResolution} × ${meshResolution} × ${meshResolution}`],
                      [tr('Est. Surface Voxels', '预估表层体素数'), meshBudget.estimatedVoxels.toLocaleString()],
                      [tr('Est. .vxc Size', '预估 .vxc 体积'), `~${meshBudget.estimatedVxcKb} KB`],
                      [tr('Performance Tier', '性能档位'), meshBudget.tierLabel],
                    ]
                ).map(([label, val], idx) => (
                  <div
                    key={label}
                    style={{
                      background: COLORS.bgCard,
                      border: BORDER,
                      borderRadius: 9,
                      padding: '10px 12px',
                    }}
                  >
                    <div style={{ fontSize: 10, color: COLORS.textTertiary }}>{label}</div>
                    <div
                      className="vx-num"
                      style={{
                        fontSize: 13,
                        marginTop: 3,
                        color: idx === 3 ? meshBudget.tierColor : COLORS.textPrimary,
                        fontWeight: 600,
                      }}
                    >
                      {val}
                    </div>
                  </div>
                ))}
              </div>

              <div
                style={{
                  background: COLORS.bgTrough,
                  border: BORDER,
                  borderRadius: 9,
                  padding: '9px 11px',
                  display: 'grid',
                  gap: 5,
                }}
              >
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                  <span style={{ fontSize: 10.5, fontWeight: 500, color: COLORS.textSecondary }}>
                    {tr('Equivalent CLI Command', '等效 CLI 命令')}
                  </span>
                  <button
                    type="button"
                    className="vx-btn"
                    onClick={async () => {
                      try {
                        await navigator.clipboard.writeText(buildMeshCliCmd());
                        setCopiedCli(true);
                        window.setTimeout(() => setCopiedCli(false), 1600);
                      } catch {
                        setCopiedCli(false);
                      }
                    }}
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
                <code
                  style={{
                    fontFamily: MONO,
                    fontSize: 10,
                    color: COLORS.textTertiary,
                    whiteSpace: 'pre-wrap',
                    wordBreak: 'break-all',
                    lineHeight: 1.45,
                  }}
                >
                  {buildMeshCliCmd()}
                </code>
              </div>
            </div>
          )}

          {errorMsg && (
            <div
              style={{
                marginTop: 12,
                padding: '9px 12px',
                borderRadius: 8,
                border: '1px solid rgba(255, 69, 58, 0.35)',
                background: 'rgba(255, 69, 58, 0.12)',
                color: '#ff6961',
                fontSize: 11.5,
              }}
            >
              {errorMsg}
            </div>
          )}

          {cliFallback && (
            <div
              style={{
                marginTop: 12,
                padding: '11px 13px',
                borderRadius: 10,
                border: '1px solid rgba(255, 159, 10, 0.35)',
                background: 'rgba(255, 159, 10, 0.08)',
                display: 'grid',
                gap: 8,
              }}
            >
              <div style={{ fontSize: 11.5, color: COLORS.amber }}>
                Built-in WASM converter is unavailable in this build. Use the local CLI command below or add a preview placeholder:
              </div>
              <pre
                style={{
                  margin: 0,
                  padding: '8px 10px',
                  background: COLORS.bgTrough,
                  border: BORDER,
                  borderRadius: 7,
                  fontFamily: MONO,
                  fontSize: 10.5,
                  color: COLORS.textPrimary,
                  whiteSpace: 'pre-wrap',
                  wordBreak: 'break-all',
                }}
              >
                {cliFallback}
              </pre>
              <div style={{ display: 'flex', gap: 6, justifyContent: 'flex-end' }}>
                <button
                  type="button"
                  className="vx-btn"
                  onClick={() => void handleCopyCli()}
                  style={{ color: copiedCli ? COLORS.green : undefined }}
                >
                  {copiedCli ? <IconCheck size={12} /> : <IconCopy size={12} />}
                  <span>{copiedCli ? 'Copied' : 'Copy CLI'}</span>
                </button>
                {mode === 'image' && preview && (
                  <button
                    type="button"
                    className="vx-btn vx-btn-primary"
                    onClick={() => {
                      const specBadge = `${preview.width}×${preview.height} RGBA8 · ${downscaleMode}`;
                      onConvertImage(assetId, null, preview.dataUrl, specBadge, cliFallback);
                      onClose();
                    }}
                  >
                    Add Preview Only
                  </button>
                )}
                {mode === 'mesh' && (
                  <button
                    type="button"
                    className="vx-btn vx-btn-primary"
                    onClick={() => {
                      const specBadge =
                        meshRepresentation === 'surfel'
                          ? `${meshBudget.estimatedVoxels.toLocaleString()} surfels · ${meshResolution}³${surfelOutline ? ' · 1px' : ''}`
                          : `${meshBudget.estimatedVoxels.toLocaleString()} vox · ${meshResolution}³`;
                      onConvertMesh(assetId, null, specBadge, cliFallback);
                      onClose();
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
              padding: '11px 16px',
              borderTop: BORDER,
              flexShrink: 0,
            }}
          >
            <div style={{ fontSize: 11, color: COLORS.textTertiary }}>
              {tr('Asset ID:', '素材 ID：')}{' '}
              <span className="vx-num" style={{ color: COLORS.textSecondary }}>{assetId}</span>
            </div>
            <div style={{ display: 'flex', gap: 8 }}>
              <button type="button" className="vx-btn" onClick={onClose}>
                {tr('Cancel', '取消')}
              </button>
              {mode === 'image' ? (
                <button
                  type="button"
                  className="vx-btn vx-btn-primary"
                  disabled={converting || !preview}
                  onClick={handleConvertImageClick}
                  style={{ padding: '6px 14px', fontWeight: 600 }}
                >
                  {converting
                    ? tr('Converting...', '转换中...')
                    : tr('Convert & Load on Stage', '转换并加载到舞台')}
                </button>
              ) : (
                <button
                  type="button"
                  className="vx-btn vx-btn-primary"
                  disabled={converting}
                  onClick={handleConvertMeshClick}
                  style={{ padding: '6px 14px', fontWeight: 600 }}
                >
                  {converting
                    ? tr('Baking...', '烘焙中...')
                    : tr('Bake 3D & Load on Stage', '烘焙 3D 并加载到舞台')}
                </button>
              )}
            </div>
          </div>
        )}
      </div>
    </div>
  );
};
