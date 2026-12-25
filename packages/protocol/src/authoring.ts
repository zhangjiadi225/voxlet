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
    anchors?: Record<string, XYZ>;
    patches?: Record<string, VoxletSurfacePatch>;
  }>;
}

export interface VoxletPixelLayers {
  kind: 'pixels';
  canvas: XY;
  world_height?: number | null;
  palette: Record<string, string>;
  layers: Array<{
    part: string;
    offset: XY;
    pivot?: XY;
    anchors?: Record<string, XY>;
    frames: string[][];
    keys?: Record<string, Array<{ frame?: number; shift?: XY; hidden?: boolean }>>;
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
type Mutation = { rep: string; ops: Array<Fields & { part: string; op: string }> };
type Guarded = { source: VoxletEntitySource; policy: VoxletAuthorPolicy };

export type VoxletAuthorRequest =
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
