import { requireOptionalNativeModule } from 'expo';
import { readCapabilities } from './runtime.js';
import {
  VOXLET_AGENT_TOOLS,
  type VoxletAgentToolDefinition,
  checkAuthoringCommand,
  uploadAuthoringSource,
  type VoxletSessionCommand,
  type VoxletSessionInput,
  type VoxletSessionOpened,
  type VoxletAuthorRequest,
  type VoxletAuthorResult,
  type VoxletBundleSummary,
  type VoxletCompileResult,
  type VoxletHostPacket,
  type VoxletPixelGridRecipe,
  type VoxletRuntimeCapabilities,
  type VoxletValidateResult,
} from '@voxlet/protocol';

interface NativeVoxletCompilerModule {
  isNativeLibraryLoaded?: boolean;
  runtimeCapabilitiesJson?: string;
  compileExec?(requestJson: string): Promise<string>;
}

let cachedModule: NativeVoxletCompilerModule | null | undefined;

function getNativeModule(): NativeVoxletCompilerModule | null {
  if (cachedModule !== undefined) return cachedModule;
  try {
    cachedModule = requireOptionalNativeModule<NativeVoxletCompilerModule>('VoxletReactNative');
  } catch {
    cachedModule = null;
  }
  return cachedModule;
}

/** Query the installed binary before loading an asset. Missing capabilities are unavailable. */
export function getRuntimeCapabilities(): VoxletRuntimeCapabilities {
  const mod = getNativeModule();
  return readCapabilities(mod?.isNativeLibraryLoaded === false ? undefined : mod?.runtimeCapabilitiesJson);
}

/**
 * Returns true when both the Expo module AND the Rust native binary are loaded on this device
 * (false in Expo Go or unsupported 32-bit Android ABIs so hosts can cleanly fall back to static posters).
 */
export function isVoxletNativeAvailable(): boolean {
  const mod = getNativeModule();
  if (!mod) return false;
  return mod.isNativeLibraryLoaded !== false;
}

/** Strip `file://` prefix (and optional `?query`) so pure-Rust std::fs receives a plain sandbox filesystem path. */
function normalizeFsPath(uriOrPath: string): string {
  if (uriOrPath.startsWith('file://')) {
    const withoutScheme = uriOrPath.slice('file://'.length);
    const qIdx = withoutScheme.indexOf('?');
    const pathOnly = qIdx >= 0 ? withoutScheme.slice(0, qIdx) : withoutScheme;
    try {
      return decodeURIComponent(pathOnly);
    } catch {
      return pathOnly;
    }
  }
  return uriOrPath;
}

async function execCompiler<T extends { ok: true }>(payload: Record<string, unknown>): Promise<T> {
  const mod = getNativeModule();
  if (!mod || typeof mod.compileExec !== 'function') {
    throw new Error(
      'VoxletReactNative native compiler module is unavailable (requires Expo Dev Client / Prebuild with @voxlet/react-native)'
    );
  }
  const raw = await mod.compileExec(JSON.stringify(payload));
  let parsed: { ok?: boolean; error?: string };
  try {
    parsed = JSON.parse(raw) as { ok?: boolean; error?: string };
  } catch (err) {
    throw new Error(`Voxlet native compiler returned invalid JSON: ${(err as Error).message}`);
  }
  if (!parsed.ok) {
    throw new Error(parsed.error || 'Voxlet native compiler failed');
  }
  return parsed as T;
}

export interface VoxletNativeAuthoringOutput {
  ok: true;
  op: 'author';
  out_dir: string | null;
  files: string[];
  result: VoxletAuthorResult;
}

/** Exports go into a fresh host-selected directory. Queries and draft repairs
 * are stateless and return their observations directly. */
export function authorEntity(
  request: VoxletAuthorRequest,
  outputDir?: string
): Promise<VoxletNativeAuthoringOutput> {
  return execCompiler<VoxletNativeAuthoringOutput>({
    op: 'author',
    request,
    out_dir: outputDir ? normalizeFsPath(outputDir) : undefined,
  });
}

/** Never forward the native session handle or an export directory from a model.
 * The application owns the callback, file persistence and review. */
export async function withAuthoringSession<T>(
  input: VoxletSessionInput,
  use: (
    opened: VoxletSessionOpened,
    execute: (step: VoxletSessionCommand, outputDir?: string) => Promise<VoxletNativeAuthoringOutput>
  ) => T | Promise<T>
): Promise<T> {
  const { session } = await execCompiler<{ ok: true; session: string }>({ op: 'start_authoring' });
  const send = (request: object, outputDir?: string) => execCompiler<VoxletNativeAuthoringOutput>({
    op: 'author_step',
    session,
    request,
    out_dir: outputDir ? normalizeFsPath(outputDir) : undefined,
  });
  try {
    const opened = await uploadAuthoringSource(input, async step => (await send(step)).result);
    return await use(opened, async (step, outputDir) => {
      checkAuthoringCommand(opened, step);
      return send(step, outputDir);
    });
  } finally {
    await execCompiler({ op: 'close_authoring', session });
  }
}

export interface VoxletCraftPixelOptions {
  /** Optional output path for a crisp CPU-rendered transparent PNG poster (ideal for 40×40 list avatars & Reduce Motion). */
  posterPngPath?: string;
  /** Target max edge in pixels for the nearest-neighbor upscaled poster PNG (default 160). */
  posterSize?: number;
}

export interface VoxletConvertImageOptions {
  id?: string;
  posterPngPath?: string;
  posterSize?: number;
  targetHeight?: number;
  mode?: 'contrast' | 'lanczos' | 'nearest' | 'center';
  paletteColors?: number;
  outlineExpand?: number;
  ditherStrength?: number;
  bgTolerance?: number;
  /** Optional spritesheet grid `'COLSxROWS'` (e.g. `'4x2'`) for multi-frame animated avatars. */
  grid?: string;
  autoSlice?: boolean;
  /** Optional clip ranges (e.g. `'idle:0-3,celebrate:4-7'`). */
  clips?: string;
  fps?: number;
}

export interface VoxletConvertMeshOptions {
  id?: string;
  resolution?: number;
  representation?: 'sparse_voxel' | 'surfel';
  surfelOutline?: boolean;
  retargetPresets?: boolean;
  attachModularSockets?: boolean;
}

/**
 * Compiles a zero-image L0 pixel-grid recipe offline on device into a `.vxc` v5 bundle
 * (and optional transparent `poster.png` thumbnail) in milliseconds with zero network/GPU setup.
 */
export async function craftPixelToVxc(
  recipe: VoxletPixelGridRecipe,
  outVxcPath: string,
  options: VoxletCraftPixelOptions = {}
): Promise<VoxletCompileResult> {
  return execCompiler<VoxletCompileResult>({
    op: 'craft_pixel',
    recipe,
    out_vxc_path: normalizeFsPath(outVxcPath),
    poster_png_path: options.posterPngPath ? normalizeFsPath(options.posterPngPath) : undefined,
    poster_size: options.posterSize,
  });
}

/**
 * Converts a local PNG/JPEG/WebP image or multi-frame spritesheet offline on device into a `.vxc` v5
 * bundle (and optional transparent `poster.png` thumbnail).
 */
export async function convertImageToVxc(
  inputPath: string,
  outVxcPath: string,
  options: VoxletConvertImageOptions = {}
): Promise<VoxletCompileResult> {
  return execCompiler<VoxletCompileResult>({
    op: 'convert_image',
    input_path: normalizeFsPath(inputPath),
    out_vxc_path: normalizeFsPath(outVxcPath),
    poster_png_path: options.posterPngPath ? normalizeFsPath(options.posterPngPath) : undefined,
    poster_size: options.posterSize,
    id: options.id,
    target_height: options.targetHeight,
    mode: options.mode,
    palette_colors: options.paletteColors,
    outline_expand: options.outlineExpand,
    dither_strength: options.ditherStrength,
    bg_tolerance: options.bgTolerance,
    grid: options.grid,
    auto_slice: options.autoSlice,
    clips: options.clips,
    fps: options.fps,
  });
}

/**
 * Converts a local `.glb`, `.vrm`, or `.obj` 3D mesh offline on device into a `.vxc` v5 bundle.
 */
export async function convertMeshToVxc(
  inputPath: string,
  outVxcPath: string,
  options: VoxletConvertMeshOptions = {}
): Promise<VoxletCompileResult> {
  return execCompiler<VoxletCompileResult>({
    op: 'convert_mesh',
    input_path: normalizeFsPath(inputPath),
    out_vxc_path: normalizeFsPath(outVxcPath),
    id: options.id,
    resolution: options.resolution,
    representation: options.representation,
    surfel_outline: options.surfelOutline,
    retarget_presets: options.retargetPresets,
    attach_modular_sockets: options.attachModularSockets,
  });
}

/** Reads exact `actor_id`, `clip_id`, `socket_id`, and `camera_presets` from a local `.vxc` bundle. */
export async function inspectVxcBundle(vxcPath: string): Promise<VoxletBundleSummary> {
  const res = await execCompiler<{ ok: true; summary: VoxletBundleSummary }>({
    op: 'inspect_bundle',
    vxc_path: normalizeFsPath(vxcPath),
  });
  return res.summary;
}

/** Validates a local `.vxc` bundle structurally and spatially offline on device. */
export async function validateVxcBundle(
  vxcPath: string,
  strictSpatial = false
): Promise<VoxletValidateResult> {
  return execCompiler<VoxletValidateResult>({
    op: 'validate_bundle',
    vxc_path: normalizeFsPath(vxcPath),
    strict_spatial: strictSpatial,
  });
}

function sanitizeFileStem(raw: string | undefined, fallback: string): string {
  const cleaned = (raw ?? '')
    .replace(/[^a-zA-Z0-9_-]+/g, '_')
    .replace(/^_+|_+$/g, '')
    .slice(0, 64);
  return cleaned.length > 0 ? cleaned : fallback;
}

function joinSandboxPath(dir: string, filename: string): string {
  const base = normalizeFsPath(dir).replace(/\/+$/, '');
  if (!base) {
    throw new Error('VoxletNativeToolExecutor requires a non-empty outputDir');
  }
  return `${base}/${filename}`;
}

export interface VoxletNativeToolExecutorOptions {
  /** App-private writable sandbox directory where generated `.vxc` and `poster.png` files are saved. */
  outputDir: string;
  /** Default max pixel edge for generated transparent `poster.png` thumbnails (default `160`). */
  defaultPosterSize?: number;
  /** Optional callback to dispatch live `voxlet_send_packet` commands to a mounted `<VoxletView />`. */
  onPacket?: (packet: VoxletHostPacket) => void | Promise<void>;
}

export interface VoxletNativeToolExecutor {
  tools: readonly VoxletAgentToolDefinition[];
  execute: (
    toolName: VoxletAgentToolDefinition['name'] | string,
    args: Record<string, unknown>
  ) => Promise<Record<string, unknown>>;
}

/**
 * Plug-and-play LLM tool dispatcher for restricted mobile agents (no shell, no CLI, no stdio MCP).
 * Sanitizes LLM-supplied asset IDs so outputs can never escape `outputDir`.
 */
export function createVoxletNativeToolExecutor(
  options: VoxletNativeToolExecutorOptions
): VoxletNativeToolExecutor {
  const defaultPosterSize = options.defaultPosterSize ?? 160;
  return {
    tools: VOXLET_AGENT_TOOLS,
    async execute(toolName, args) {
      switch (toolName) {
        case 'voxlet_author_entity': {
          const request = args.request as VoxletAuthorRequest | undefined;
          if (!request || typeof request !== 'object') {
            throw new Error('voxlet_author_entity requires a request object');
          }
          let outputDir: string | undefined;
          if (request.op === 'build' || request.op === 'scene') {
            const id = typeof args.output_id === 'string' ? args.output_id : '';
            if (!id || id !== sanitizeFileStem(id, '')) {
              throw new Error('Use a fresh output_id without a path for authoring exports');
            }
            outputDir = joinSandboxPath(options.outputDir, id);
          }
          return { ...(await authorEntity(request, outputDir)) };
        }
        case 'voxlet_craft_pixel': {
          const recipe = args.recipe as VoxletPixelGridRecipe | undefined;
          if (!recipe || typeof recipe !== 'object') {
            throw new Error('voxlet_craft_pixel requires a recipe object');
          }
          const stem = sanitizeFileStem(recipe.id, 'voxlet_avatar');
          const outVxc = joinSandboxPath(options.outputDir, `${stem}.vxc`);
          const outPoster = joinSandboxPath(options.outputDir, `${stem}_poster.png`);
          const res = await craftPixelToVxc(recipe, outVxc, {
            posterPngPath: outPoster,
            posterSize:
              typeof args.poster_size === 'number' ? args.poster_size : defaultPosterSize,
          });
          return res as unknown as Record<string, unknown>;
        }
        case 'voxlet_convert_image': {
          const inputPath = typeof args.input_path === 'string' ? args.input_path : '';
          if (!inputPath) {
            throw new Error('voxlet_convert_image requires input_path');
          }
          const stem = sanitizeFileStem(
            typeof args.id === 'string' ? args.id : undefined,
            'voxlet_image'
          );
          const outVxc = joinSandboxPath(options.outputDir, `${stem}.vxc`);
          const outPoster = joinSandboxPath(options.outputDir, `${stem}_poster.png`);
          const res = await convertImageToVxc(inputPath, outVxc, {
            id: stem,
            posterPngPath: outPoster,
            posterSize:
              typeof args.poster_size === 'number' ? args.poster_size : defaultPosterSize,
            targetHeight: typeof args.target_height === 'number' ? args.target_height : undefined,
            mode: args.mode as VoxletConvertImageOptions['mode'],
            paletteColors:
              typeof args.palette_colors === 'number' ? args.palette_colors : undefined,
            grid: typeof args.grid === 'string' ? args.grid : undefined,
            autoSlice: typeof args.auto_slice === 'boolean' ? args.auto_slice : undefined,
            clips: typeof args.clips === 'string' ? args.clips : undefined,
            fps: typeof args.fps === 'number' ? args.fps : undefined,
          });
          return res as unknown as Record<string, unknown>;
        }
        case 'voxlet_convert_mesh': {
          const inputPath = typeof args.input_path === 'string' ? args.input_path : '';
          if (!inputPath) {
            throw new Error('voxlet_convert_mesh requires input_path');
          }
          const stem = sanitizeFileStem(
            typeof args.id === 'string' ? args.id : undefined,
            'voxlet_mesh'
          );
          const outVxc = joinSandboxPath(options.outputDir, `${stem}.vxc`);
          const res = await convertMeshToVxc(inputPath, outVxc, {
            id: stem,
            resolution: typeof args.resolution === 'number' ? args.resolution : undefined,
            representation: args.representation as VoxletConvertMeshOptions['representation'],
            surfelOutline:
              typeof args.surfel_outline === 'boolean' ? args.surfel_outline : undefined,
            retargetPresets:
              typeof args.retarget_presets === 'boolean' ? args.retarget_presets : undefined,
            attachModularSockets:
              typeof args.attach_modular_sockets === 'boolean'
                ? args.attach_modular_sockets
                : undefined,
          });
          return res as unknown as Record<string, unknown>;
        }
        case 'voxlet_inspect_bundle': {
          const vxcPath = typeof args.vxc_path === 'string' ? args.vxc_path : '';
          if (!vxcPath) {
            throw new Error('voxlet_inspect_bundle requires vxc_path');
          }
          const summary = await inspectVxcBundle(vxcPath);
          return { ok: true, summary };
        }
        case 'voxlet_validate_bundle': {
          const vxcPath = typeof args.vxc_path === 'string' ? args.vxc_path : '';
          if (!vxcPath) {
            throw new Error('voxlet_validate_bundle requires vxc_path');
          }
          const res = await validateVxcBundle(vxcPath, args.strict_spatial === true);
          return res as unknown as Record<string, unknown>;
        }
        case 'voxlet_send_packet': {
          const packet = args.packet as VoxletHostPacket | undefined;
          if (!packet || typeof packet !== 'object' || typeof packet.cmd !== 'string') {
            throw new Error('voxlet_send_packet requires a packet object with a cmd field');
          }
          if (!options.onPacket) {
            return {
              ok: false,
              error: 'No live VoxletView onPacket handler is attached to this tool executor',
            };
          }
          await options.onPacket(packet);
          return { ok: true, dispatched: packet.cmd };
        }
        default:
          throw new Error(`Unknown Voxlet agent tool: ${toolName}`);
      }
    },
  };
}
