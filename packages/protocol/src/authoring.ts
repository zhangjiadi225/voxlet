/** JSON input shared by the optional web and native compilers. A host owns
 * durable revisions. A successful transport response can still contain a
 * rejected candidate or an unknown measurement. */
type XY = [number, number];
type XYZ = [number, number, number];
type Fields = Record<string, unknown>;

export interface VoxletSurfaceMaterial {
  rgb: XYZ;
  roughness?: number;
  metallic?: number;
  emissive?: number;
}

export interface VoxletSurfacePatch {
  center?: XYZ;
  rotation_deg?: XYZ;
  material: VoxletSurfaceMaterial;
  spacing?: number;
  strokes?: Fields[];
  shape:
    | { kind: 'plane'; size: XY }
    | { kind: 'box'; size: XYZ }
    | { kind: 'cylinder'; radius: number; height: number }
    | { kind: 'revolve'; profile: XY[] }
    | {
        kind: 'points';
        points: Record<string, {
          pos: XYZ;
          normal: XYZ;
          radius: number;
          material?: VoxletSurfaceMaterial | null;
        }>;
      };
}

export interface VoxletParticleSurface {
  kind: 'surface';
  spacing: number;
  double_sided?: boolean;
  nodes: Record<string, {
    offset?: XYZ;
    axis?: XYZ | null;
    /** Segment in part coordinates from full parent to full part influence. */
    binding?: { kind: 'rigid' } | { kind: 'blend'; start: XYZ; end: XYZ };
    anchors?: Record<string, XYZ>;
    patches?: Record<string, VoxletSurfacePatch>;
  }>;
}

export interface VoxletPixelPose {
  frame?: number;
  shift?: XY;
  hidden?: boolean;
}

export interface VoxletPixelLayers {
  kind: 'pixels';
  observed?: {
    source_id: string;
    grid: XY;
    group: 'alpha' | 'rgba';
    regions: Record<string, number[][]>;
  };
  canvas: XY;
  world_height?: number | null;
  palette: Record<string, string>;
  layers: Array<{
    part: string;
    offset: XY;
    pivot?: XY;
    anchors?: Record<string, XY>;
    frames: string[][];
    poses?: Record<string, VoxletPixelPose>;
    keys?: Record<string, VoxletPixelPose[]>;
    reverse_angle?: boolean;
  }>;
}

export interface VoxletEntitySource {
  schema_version: 2;
  entity_id: string;
  display_name?: string;
  tags?: string[];
  license?: string;
  parts: Record<string, {
    role: string;
    parent?: string | null;
    side?: string | null;
    tags?: string[];
    locked?: Array<'color' | 'shape' | 'motion'>;
    limits_deg?: XY | null;
  }>;
  actions?: Record<string, {
    beats_ms: number[];
    angles_deg?: Record<string, number[]>;
    looped?: boolean;
  }>;
  representations: Record<string, VoxletPixelLayers | VoxletParticleSurface>;
}

export interface VoxletAuthorPolicy {
  rules: Record<string, Fields & { rep: string; kind: string }>;
  visual_review?: boolean;
}

type EntityQuery = Fields & {
  op: 'describe' | 'source' | 'neighborhood' | 'checks' | 'action' | 'pixel' | 'pick' | 'section' | 'coverage' | 'fit' | 'motion' | 'trace';
};
export type VoxletSurfaceSplit = {
  op: 'split';
  part: string;
  patch: string;
  new_part?: string;
  /** Parent-local coordinates. Defaults to the selection centroid. */
  pivot?: XYZ;
} & (
  | { seed: string; radius?: number; tolerance?: number; ids?: never }
  | { ids: string[]; seed?: never; radius?: never; tolerance?: never }
);
type Mutation = { rep: string; ops: Array<VoxletSurfaceSplit | (Fields & { part: string; op: string })> };
type Guarded = { source: VoxletEntitySource; policy: VoxletAuthorPolicy };

export interface VoxletRegionOptions {
  /** Number of columns and rows, read in row-major order. */
  grid?: XY;
  group?: 'alpha' | 'rgba';
  confirm?: {
    source_id: string;
    entity_id: string;
    rep: string;
    license?: string;
    clip?: { action: string; edges_ms: number[]; looped?: boolean };
    parts: Array<{
      part: string;
      role: string;
      side?: string;
      parent?: string;
      regions: number[][];
      pivots?: XY[];
    }>;
  };
}

export interface VoxletRegionCandidate {
  id: number;
  bounds: [number, number, number, number];
  pixels: number;
  first_rgba: [number, number, number, number];
  runs: Array<[number, number, number]>;
  previous:
    | { kind: 'unknown' }
    | { kind: 'ambiguous'; prior_count: number; current_count: number }
    | { kind: 'unique_translation'; region: number; delta_px: XY };
}

/** All planes are row-major RRGGBBAA hex with the request's size. */
export type VoxletSplitInput =
  | {
      kind: 'image';
      image: string;
      seed: XY;
      pivot?: XY;
      /** RGB distance for connected point selection on the imported surface. */
      tolerance?: number;
    }
  | { kind: 'mask'; image: string; mask: string; channel?: 'luma' | 'alpha'; pivot?: XY }
  | {
      kind: 'layers';
      /** Aligned planes, back to front. */
      layers: string[];
      /** Optional longest edge after nearest-neighbor downsampling. */
      max_edge?: number;
    };

export type VoxletAuthorRequest =
  | { op: 'split'; entity_id: string; license?: string; size: XY; input: VoxletSplitInput }
  | { op: 'regions'; size: XY; rgba_hex: string; options?: VoxletRegionOptions }
  | { op: 'build'; source: VoxletEntitySource; rep?: string }
  | { op: 'query'; source: VoxletEntitySource; request: EntityQuery; policy?: VoxletAuthorPolicy }
  | (Guarded & { op: 'trial'; changes: Mutation[] })
  | (Guarded & { op: 'repair'; budget: number })
  | {
      op: 'scene';
      sources: Record<string, VoxletEntitySource>;
      cast: {
        id: string;
        assets: Record<string, { directory: string; rep: string; revision?: string | null }>;
        actors: Record<string, Fields & { asset: string }>;
        cameras?: Fields[];
      };
      perform?: { selection: Fields; action: string };
      inspection?: Fields;
    };

export interface VoxletAuthorResult extends Fields {
  /** Named source point counts by part and patch, including erased points. */
  source_point_counts?: Record<string, Record<string, number>>;
  partial_alpha?: number;
  source_id?: string;
  canvas?: XY;
  frames?: Array<{ regions: VoxletRegionCandidate[] }>;
  primary_vxc_path?: string;
  representations?: Record<string, Fields & { vxc_path: string; clip_ids: string[] }>;
  revision?: string;
  evidence?: Fields;
  trial?: Fields & { eligible: boolean; stop: string };
  candidate?: VoxletEntitySource;
  requires_visual_review?: boolean;
  scene_id?: string;
  inspection?: Fields;
}

export interface WasmAuthoringOutput {
  readonly resultJson: string;
  paths(): string[];
  takeFile(path: string): Uint8Array | undefined;
  free(): void;
}
