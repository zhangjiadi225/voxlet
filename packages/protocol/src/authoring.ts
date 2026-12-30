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

export interface VoxletSurfacePoint {
  pos: XYZ;
  normal: XYZ;
  radius: number;
  material?: VoxletSurfaceMaterial | null;
}

/** Inclusive ranges in a named patch's sorted source point IDs. */
export interface VoxletPointSelection {
  revision: string;
  rep: string;
  part: string;
  patch: string;
  count: number;
  ranges: Array<[first: string, last: string]>;
}

// A draw edit resolves its selection before saving the stroke in the source.
type Stroke<ExtraRegion = never> = {
  id: string;
  region: { kind: 'band'; section: number; u: XY; v: XY }
    | { kind: 'point'; id: string } | { kind: 'points'; ids: string[] } | ExtraRegion;
  effect: { kind: 'paint'; material: VoxletSurfaceMaterial } | { kind: 'erase' | 'restore' };
};

export interface VoxletSurfacePatch {
  center?: XYZ;
  rotation_deg?: XYZ;
  material: VoxletSurfaceMaterial;
  spacing?: number;
  strokes?: Stroke[];
  shape:
    | { kind: 'plane'; size: XY }
    | { kind: 'box'; size: XYZ }
    | { kind: 'cylinder'; radius: number; height: number }
    | { kind: 'revolve'; profile: XY[] }
    | {
        kind: 'points';
        points: Record<string, VoxletSurfacePoint>;
      };
}

export type VoxletMorphPointAddress =
  | { kind: 'named'; patch: string; point_id: string }
  | { kind: 'generated'; patch: string; section: number; uv: XY };

export interface VoxletMorphTarget {
  base_geometry_revision: string;
  part: string;
  deltas: Array<{
    address: VoxletMorphPointAddress;
    pos_delta: XYZ;
    normal_delta?: XYZ | null;
    radius_delta?: number;
  }>;
  critical_points?: VoxletMorphPointAddress[];
}

export interface VoxletParticleSurface {
  kind: 'surface';
  spacing: number;
  double_sided?: boolean;
  morph_targets?: Record<string, VoxletMorphTarget>;
  materials?: Record<string, VoxletSurfaceMaterial>;
  nodes: Record<string, {
    offset?: XYZ;
    axis?: XYZ | null;
    /** In part coordinates, blend runs from parent to part. Chain starts at
     * the grandparent and reaches the parent at the midpoint. */
    binding?: { kind: 'rigid' } | { kind: 'blend' | 'chain'; start: XYZ; end: XYZ };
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
  live?: never;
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

/** Names and parents come from parts. Coordinates are absolute pixels
 * from the top left of the original canvas with positive Y downwards. */
export interface VoxletLiveLayers {
  kind: 'pixels';
  canvas: XY;
  world_height?: number | null;
  live: {
    /** Static RGBA8 PNG in standard base64. Origin precedes transparent trimming. */
    tiles: Record<string, { png: string; origin?: XY }>;
    /** Back to front, independent of parent order. */
    layers: Array<{
      part: string;
      pivot: XY;
      anchors?: Record<string, XY>;
      sampling?: 'linear' | 'nearest';
      /** Part ID of an unmasked source. Its own transform and drawing supply alpha. */
      mask?: string;
      /** Exclude a mask source from direct painting and picking. */
      mask_only?: boolean;
      /** Tile names. The first drawing is the rest pose. */
      frames: string[];
      /** One held drawing per action beat. Independent rotation and planar
       * transform keys use the action's own tracks and representation_tracks. */
      keys?: Record<string, Array<{ frame?: number; hidden?: boolean }>>;
    }>;
  };
}

/** Times are local integer milliseconds. The drawing clock is never expanded by inserting a key. */
export type VoxletTimingCurve = 'ease_in' | 'ease_out' | 'ease_in_out' | [number, number, number, number];
export type VoxletAngleKey = { ms: number; deg: number; ease?: VoxletTimingCurve };
export type VoxletTrsKey = {
  /** Incoming segment, expressed in local translation coordinates. */
  ease?: VoxletTimingCurve;
  path?: { controls: [XYZ, XYZ]; orient?: boolean };
  ms: number;
  translation: XYZ;
  /** Unit quaternion in x, y, z, w order, relative to rest. */
  rotation_quat: [number, number, number, number];
  scale: XYZ;
};
export type VoxletAngleTrack = { kind: 'angle'; keys: VoxletAngleKey[] };
export type VoxletJointTrack = VoxletAngleTrack | { kind: 'trs'; keys: VoxletTrsKey[] };
export interface VoxletAction {
  beats_ms: number[];
  angles_deg?: Record<string, number[]>;
  looped?: boolean;
}
/** Offset is added in source-part coordinates after selecting its anchor or pivot. */
export type VoxletLinkPoint = { part: string; anchor?: string; offset?: XYZ };
export type VoxletMotionLink = { source: VoxletLinkPoint; target: string } & (
  | { kind: 'follow'; target_anchor?: string }
  | { kind: 'contact'; target_anchor?: string; radius: number; falloff?: number; param: string }
  | { kind: 'trace'; path: XYZ[]; radius: number; param: string }
);

export interface VoxletTimedAction extends VoxletAction {
  tracks?: Record<string, VoxletAngleTrack>;
  representation_tracks?: Record<string, Record<string, VoxletJointTrack>>;
  /** Surface representation to constraints baked into this clip at compile time. */
  motion_links?: Record<string, VoxletMotionLink[]>;
}

export interface VoxletParamSpec {
  kind: 'scalar' | 'bool' | 'discrete';
  unit?: string;
  default_value: number;
  min: number;
  max: number;
  allow_action?: boolean;
  allow_host?: boolean;
}

export interface VoxletDriverSpec {
  scope: 'actor_pose' | 'actor_shared' | 'view_relative';
  rep?: string | null;
  input:
    | { kind: 'param'; param: string }
    | { kind: 'view_azimuth_deg'; reference_bone: string; front_axis: XYZ; right_axis: XYZ;
        zero_offset_deg?: number; transition_deg?: number };
  target:
    | { kind: 'bone_angle'; part: string; axis: XYZ }
    | { kind: 'bone_trs' | 'part_visibility' | 'part_material'; part: string }
    | { kind: 'morph_weight'; part: string; target: string };
  combine?: { kind: 'exclusive' } | { kind: 'additive'; order: number; clamp?: XY | null };
  samples: Array<{
    input: number;
    value:
      | { kind: 'scalar'; value: number }
      | ({ kind: 'trs' } & Omit<VoxletTrsKey, 'ms' | 'ease' | 'path'>)
      | { kind: 'bool'; value: boolean }
      | { kind: 'material_index'; index: number };
  }>;
}

type ScalarTracks = Record<string, Array<{ ms: number; value: number }>>;
export interface VoxletAppearanceTrack {
  visibility?: Array<{ ms: number; visible: boolean }>;
  material?: Array<{ ms: number; material_id: string }>;
}
export interface VoxletDrivenAction extends VoxletTimedAction {
  param_tracks?: ScalarTracks;
  morph_tracks?: Record<string, ScalarTracks>;
  appearance_tracks?: Record<string, Record<string, VoxletAppearanceTrack>>;
}
export interface VoxletActionProvenance {
  template_id?: string | null;
  template_version: number;
  source_entity_id?: string | null;
  source_revision?: string | null;
  binding: Record<string, string>;
  axis_flips?: string[];
  translation_scales?: Record<string, number>;
  channel_digests?: Record<string, string>;
}
export interface VoxletAuthorCapabilities {
  source_versions: number[];
  key_ops: string[];
  appearance_ops?: string[];
  track_kinds: string[];
}
type Drawings<T = never> = {
  representations: Record<string, VoxletPixelLayers | VoxletParticleSurface | T>;
};
type DrivenSource = {
  actions?: Record<string, VoxletDrivenAction>;
  params?: Record<string, VoxletParamSpec>;
  drivers?: Record<string, VoxletDriverSpec>;
  direction_variants?: Record<string, { sectors: number; variants: Record<string, string> }>;
};
export type VoxletEntitySource = Drawings<VoxletLiveLayers> & DrivenSource & {
  schema_version: 5;
  entity_id: string;
  action_provenance?: Record<string, VoxletActionProvenance>;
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
  /** The option value is a direct child ID. Its offset is parent-local. */
  sockets?: Record<string, { parent: string; options: Record<string, string>; default?: string | null }>;
};

type Detail = 'coarse' | 'full';
type Target = { part: string; patch: string };
type Selector = { id?: string; role?: string; side?: string; tag?: string; under?: string };
type Search = { part: string; deltas_deg: number[] };
type Ray = { origin: XYZ; direction: XYZ };
type RayGoal = { kind: 'clear' } | { kind: 'hit'; target: Target; point_id?: string; rgb?: XYZ };

export type VoxletMarker = {
  part: string;
  anchor?: string | null;
  particle?: ({ kind: 'point'; patch: string; point_id: string }
    | { kind: 'sample'; patch: string; section: number; uv: XY }) | null;
};

type MotionGoal = {
  action: string; moving: VoxletMarker; reference: VoxletMarker; window_ms: XY;
  axis: XYZ; min_excursion: number; cycles: number; return_tolerance: number;
};

export type VoxletAuthorRule = { rep: string } & (
  | { kind: 'visible'; part: string; action: string; min_pixels: number }
  | { kind: 'motion'; goal: MotionGoal }
  | { kind: 'join'; moving: VoxletMarker; reference: VoxletMarker; action: string; beat: number;
      tolerance: number; align?: boolean; search?: Search[] }
  | { kind: 'separation'; a: VoxletMarker; b: VoxletMarker; action: string; beat?: number;
      minimum: number; search?: Search[] }
  | { kind: 'pixel_contact'; first: string; second: string; action: string; beat: number }
  | ({ kind: 'ray'; expect: RayGoal; detail?: Detail } & Ray)
  | ({ kind: 'posed_ray'; action: string; beat: number; expect: RayGoal; detail?: Detail } & Ray)
  | { kind: 'coverage'; target: Target; minimum: number; detail?: Detail; refine?: boolean }
  | { kind: 'fit'; ring: Target; shaft: Target; min_gap: number; target_gap?: number; detail?: Detail }
);

export interface VoxletAuthorPolicy {
  rules?: Record<string, VoxletAuthorRule>;
  visual_review?: boolean;
  views?: Record<string, {
    rep: string; action: string; time_ms: number; view_deg: XY; size: XY; full_detail?: boolean;
  }>;
}

type Rect = [x: number, y: number, width: number, height: number];
type PixelRun = [y: number, start: number, endExclusive: number];

/** Top-left viewport pixels. Binary mask rows cover exactly the given rectangle. */
export type VoxletProbeRegion =
  | { kind: 'point'; at: XY }
  | { kind: 'rect'; rect: Rect }
  | { kind: 'mask'; rect: Rect; rows: string[] };

export interface VoxletProbeGroup extends Omit<VoxletPointSelection, 'ranges'> {
  actor: string;
  bounds: Rect;
  pixels: number;
  runs: PixelRun[];
  /** Reusable only for named point patches at the probed revision. */
  selection?: VoxletPointSelection;
  ids?: string[];
  samples?: Array<{ section: number; uv: XY }>;
}

export interface VoxletPixelColors {
  rep: string;
  action: string;
  part: string;
  units: 'canvas_px';
  locked: Array<'shape' | 'color' | 'motion'>;
  palette: Array<{ glyph: string; rgba: [number, number, number, number] }>;
  /** Visible contributors on this part, before color blending with other layers. */
  beats: Array<{ beat: number; sampled_beat: number; time_ms: number; source_frame: number; hits: Record<string, number> }>;
}

type ProbeEvidence = Fields & {
  pixel_colors?: VoxletPixelColors;
  groups?: VoxletProbeGroup[];
  final_color?: 'not_measured';
  selected_pixels?: number;
  hit_pixels?: number;
  missed_pixels?: number;
  ambiguous_pixels?: number;
  missed_runs?: PixelRun[];
  ambiguous_runs?: PixelRun[];
};

type Selection = { by: 'id'; actor: string } | { by: 'leftmost'; camera: string; asset?: string };
type Subject = { actor: string; part?: string; patch?: string };
type SceneMarker = { actor: string; marker: VoxletMarker };
type Probe =
  | { kind: 'visibility'; actor: string; part: string }
  | ({ kind: 'ray'; subject?: Subject } & Ray)
  | { kind: 'probe_region'; region: VoxletProbeRegion; subject?: Subject; details?: boolean }
  | { kind: 'span'; subject: Subject; axis: XYZ }
  | { kind: 'distance'; first: SceneMarker; second: SceneMarker }
  | { kind: 'separation'; first: Subject; second: Subject; margin: number }
  | { kind: 'passage'; body: Subject; first: Subject; second: Subject; axis: XYZ; margin: number }
  | { kind: 'support'; actor: string; feet: VoxletMarker[]; platform?: Subject; floor_z?: number; tolerance: number };

export interface VoxletSite {
  actor: string;
  uses: string[];
  marker?: VoxletMarker;
  occupied_by?: string;
}

export interface VoxletSceneInspection {
  /** Require expect and return its counts, first issues and distance peaks instead of full samples. */
  summary_only?: boolean;
  /** Resolve named sites against each sampled pose in samples[].site_query. */
  site_filter?: { near?: string; purpose?: string; available_only?: boolean };
  selection?: Selection;
  times_ms?: number[];
  views?: string[];
  viewport?: XY;
  detail?: Detail;
  markers?: VoxletMarker[];
  probes?: Record<string, Probe>;
  expect?: Record<string,
    | { kind: 'visible'; min_pixels: number }
    | { kind: 'within'; tolerance: number }
    | { kind: 'clear' | 'separated' | 'supported' | 'fits' }
    | ({ kind: 'hit'; point_id?: string } & Subject)
    | { kind: 'clip'; actor: string; action: string }>;
}

export interface VoxletActionPattern {
  beats_ms: number[];
  looped?: boolean;
  tracks: Record<string, {
    selector: Selector; parent_role?: string | null; parent_track?: string | null;
    axis?: XYZ | null; angles_deg?: number[]; poses?: string[];
  }>;
  contacts?: Array<{ first: Selector; second: Selector; beat: number }>;
}

type EntityQuery =
  | { op: 'describe'; selector?: Selector }
  | { op: 'source'; rep: string; part: string; frame?: number; patch?: string; point_id?: string }
  | { op: 'checks' }
  | { op: 'action'; action: string; pattern?: VoxletActionPattern }
  | { op: 'neighborhood'; rep: string; target: Target; seed: string; radius: number }
  | { op: 'pixel'; rep: string; action: string; beat: number; canvas: XY }
  | { op: 'pixel_colors'; rep: string; action: string; part: string }
  | ({ op: 'pick'; rep: string; detail?: Detail } & Ray)
  | { op: 'probe_region'; rep: string; action: string; time_ms: number; size: XY; region: VoxletProbeRegion;
      revision?: string; view_deg?: XY; detail?: Detail; part?: string; patch?: string; details?: boolean }
  | { op: 'section'; rep: string; origin: XYZ; normal: XYZ; detail?: Detail }
  | { op: 'coverage'; rep: string; target: Target; detail?: Detail }
  | { op: 'fit'; rep: string; ring: Target; shaft: Target; detail?: Detail }
  | { op: 'motion'; rep: string; goal: MotionGoal }
  | { op: 'trace'; rep: string; marker: VoxletMarker; action: string; times_ms: number[] };

type Tool = { kind: 'pull'; distance: number } | { kind: 'slide'; delta: XYZ }
  | { kind: 'smooth'; strength: number } | { kind: 'refine'; spacing: number; prefix: string };
type Beat = { action: string; beat: number };

export type VoxletSurfaceSplit = {
  op: 'split';
  part: string;
  patch: string;
  new_part?: string;
  /** Parent-local coordinates. Defaults to the selection centroid. */
  pivot?: XYZ;
} & (
  | { seed: string; radius?: number; tolerance?: number; ids?: never; selection?: never }
  | { ids: string[]; seed?: never; radius?: never; tolerance?: never; selection?: never }
  | { selection: VoxletPointSelection; seed?: never; radius?: never; tolerance?: never; ids?: never }
);

/** Keep the resting artwork in place. Omitted fields retain their value. */
export type VoxletJointEdit = {
  op: 'set_joint';
  part: string;
  /** Null detaches the joint. */
  parent?: string | null;
  axis?: XYZ;
  /** Null clears the limits. */
  limits_deg?: XY | null;
} & (
  /** New parent's rest coordinates, or model coordinates for a root. */
  | { pivot?: XYZ; pivot_point?: never }
  | { pivot_point: Target & { point_id: string }; pivot?: never }
);

export type VoxletKeyEdit =
  | { op: 'insert_key' | 'update_key'; action: string; local?: boolean; key: VoxletAngleKey }
  | { op: 'insert_key' | 'update_key'; action: string; local: true; key: VoxletTrsKey }
  | { op: 'remove_key'; action: string; local?: boolean; ms: number };

export type VoxletAuthorEdit = { part: string } & (
  | VoxletKeyEdit
  | VoxletSurfaceSplit
  | VoxletJointEdit
  | ({ op: 'angle'; degrees: number } & Beat)
  | ({ op: 'shift_layer'; delta_px: XY } & Beat)
  | ({ op: 'edit_drawing'; expected_tile: string; tile: string; change:
      | { kind: 'recolor'; from: [number, number, number]; to: [number, number, number] }
      | { kind: 'replace'; drawing: VoxletLiveLayers['live']['tiles'][string] } } & Beat)
  | { op: 'recolor_patch'; patch: string; rgb: [number, number, number]; roughness?: number }
  | ({ op: 'paint_pixel'; canvas: XY; glyph: string; color?: string } & Beat)
  | ({ op: 'recolor_visible'; from: string; glyph: string; color?: string } & Beat)
  | { op: 'animate'; action: string; beats_ms: number[]; looped?: boolean; angles_deg?: number[];
      track?: VoxletJointTrack; local?: boolean; replace_digest?: string; param_tracks?: ScalarTracks;
      keys?: VoxletPixelPose[] }
  | { op: 'upsert_param'; name: string; spec: VoxletParamSpec }
  | { op: 'upsert_driver'; driver_id: string; spec: VoxletDriverSpec }
  | { op: 'remove_driver'; driver_id: string }
  | { op: 'upsert_morph_target'; name: string; spec: VoxletMorphTarget }
  | { op: 'remove_morph_target'; name: string }
  | { op: 'set_appearance_track'; action: string; track: VoxletAppearanceTrack }
  | { op: 'set_action_provenance'; action: string; provenance: VoxletActionProvenance }
  | { op: 'name_pose'; pose: string; key: VoxletPixelPose }
  | { op: 'bind'; binding: NonNullable<VoxletParticleSurface['nodes'][string]['binding']> }
  | { op: 'move_patch'; patch: string; delta: XYZ }
  | { op: 'draw'; patch: string; stroke: Stroke<{ kind: 'selection'; selection: VoxletPointSelection }> }
  | { op: 'add_patch'; patch: string; source: VoxletSurfacePatch }
  | { op: 'remove_patch'; patch: string }
  | { op: 'resample'; patch: string; spacing: number }
  | { op: 'add_point' | 'update_point'; patch: string; point_id: string; point: VoxletSurfacePoint }
  | { op: 'remove_point'; patch: string; point_id: string }
  | { op: 'sculpt'; patch: string; seed: string; radius: number; tool: Tool }
);
type Mutation = { rep: string; ops: VoxletAuthorEdit[] };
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

export interface VoxletSpritePlanOptions {
  /** Omit to propose regular splits along transparent gutters. */
  grid?: XY;
  group?: 'alpha' | 'rgba';
  /** Visible first-cell pixel to follow over unique translations. */
  seed?: XY;
  /** Required to propose editable region_options for multiple cells. */
  frame_ms?: number;
  include_runs?: boolean;
}

export interface VoxletSpriteCell {
  rect: [number, number, number, number];
  starts_clip?: 'first' | 'row' | 'after_blank';
  silhouette: null | {
    bounds: [number, number, number, number];
    top: XY;
    bottom: XY;
    bottom_spans: number;
    touches_bottom: boolean;
    runs?: Array<[row: number, left: number, endExclusive: number]>;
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
      kind: 'segments';
      /** Named, aligned RGBA planes, back to front. Mask and fill share the source canvas. */
      parts: Array<{
        id: string;
        role: string;
        parent?: string;
        image: string;
        mask?: string;
        channel?: 'luma' | 'alpha';
        fill?: string;
        pivot?: XY;
        tile_size?: number;
      }>;
    }
  | {
      kind: 'layers';
      /** Aligned planes, back to front. */
      layers: string[];
      /** Optional longest edge after nearest-neighbor downsampling. */
      max_edge?: number;
    };

export type VoxletSurfaceReveal =
  | { kind: 'horizontal' }
  | { kind: 'axis'; from: XYZ; to: XYZ }
  | { kind: 'radial'; center: XYZ; radius: number }
  | { kind: 'noise'; seed: number }
  | { kind: 'mask'; size: XY; values: number[] }
  | { kind: 'path'; points: XYZ[] };

/** A point on the recipient or source actor. Omit part for the actor root. */
export interface VoxletActorPoint {
  actor: string;
  part?: string | null;
  anchor?: string | null;
  offset?: XYZ;
}

/** Actor-space constraints sampled from one scene frame, in dependency order. */
export interface VoxletInteractions {
  follows?: Array<{ source: VoxletActorPoint; target: VoxletActorPoint }>;
  contacts?: Array<{
    source: VoxletActorPoint;
    target: VoxletActorPoint;
    radius: number;
    falloff?: number;
    response: { actor: string } & (
      | { action: string; drive?: 'clock' | 'proximity'; param?: string | null }
      | { action?: null; drive?: 'clock'; param: string }
    );
  }>;
}

/** Ordered keys on the scene clock. A positive duration loops, zero holds. */
export interface VoxletStaging {
  duration_ms?: number;
  backdrop?: { actor: string; projection: 'screen' | 'panorama' } | null;
  lighting?: Array<{ ms: number; night: number; intensity?: number }>;
  surfaces?: Array<{
    actor: string;
    part?: string | null;
    /** Use a resolved actor parameter in place of the progress keys. */
    param?: string | null;
    trail?: number;
    reveal?: VoxletSurfaceReveal;
    keys?: Array<{ ms: number; progress?: number; emission?: number; flow?: number; glow?: number }>;
  }>;
}

export type VoxletAuthorRequest =
  | { op: 'split'; entity_id: string; license?: string; size: XY; input: VoxletSplitInput }
  | { op: 'sprite_plan'; size: XY; rgba_hex: string; options?: VoxletSpritePlanOptions }
  | { op: 'regions'; size: XY; rgba_hex: string; options?: VoxletRegionOptions }
  | { op: 'build'; source: VoxletEntitySource; rep?: string }
  | { op: 'query'; source: VoxletEntitySource; request: EntityQuery; policy?: VoxletAuthorPolicy }
  | (Guarded & { op: 'trial'; changes: Mutation[]; add_goals?: VoxletAuthorPolicy })
  | (Guarded & { op: 'repair'; budget: number })
  | {
      op: 'scene';
      sources: Record<string, VoxletEntitySource>;
      cast: {
        id: string;
        assets: Record<string, { directory: string; rep: string; revision?: string | null; require_approved?: boolean }>;
        actors: Record<string, {
          asset: string; position?: XYZ; yaw_deg?: number; scale?: number; action?: string;
          phase_ms?: number; sync_group?: string; equipment?: Record<string, string | null>;
        }>;
        sites?: Record<string, VoxletSite>;
        cameras?: Array<{ id: string; name: string; target: XYZ; yaw_rad: number; pitch_rad: number; ortho_height_voxels: number }>;
        environment?: Fields & { staging?: VoxletStaging; interactions?: VoxletInteractions };
        acceptance?: VoxletSceneInspection;
      };
      perform?: { selection: Selection; action: string };
      inspection?: VoxletSceneInspection;
    };

export interface VoxletBuildWork {
  rebuilt_representations: string[];
  reused_representations: string[];
  rebuilt_surface_parts: Record<string, string[]>;
  reused_surface_parts: Record<string, string[]>;
  /** Static surface layout retained while updating motion tracks. */
  updated_surface_tracks?: string[];
  reused_surface_clips?: Record<string, string[]>;
}

export interface VoxletMotionSampleTime {
  time_ms: number;
  beat?: number | null;
  sampled_beat: number;
  source_keys: string[];
  extra: boolean;
}

export interface VoxletAuthorFinding extends Fields {
  status: 'pass' | 'fail' | 'unknown';
  code: string;
  subject: string;
  evidence: unknown;
  error: number | null;
}

export interface VoxletAuthorResult extends Fields {
  schema_version?: 5;
  candidate_schema_version?: 5 | null;
  capabilities?: VoxletAuthorCapabilities;
  /** Named source point counts by part and patch, including erased points. */
  source_point_counts?: Record<string, Record<string, number>>;
  partial_alpha?: number;
  source_id?: string;
  canvas?: XY;
  frames?: Array<{ regions: VoxletRegionCandidate[] }>;
  /** sprite_plan outputs. Review the proposals before confirming pixel ownership. */
  grid?: XY;
  group?: 'alpha' | 'rgba';
  grid_candidates?: [columns: number[], rows: number[]];
  cells?: VoxletSpriteCell[];
  track?: { points: XY[]; regions: number[]; lost_at?: number };
  clips?: string;
  region_options?: VoxletRegionOptions;
  primary_vxc_path?: string;
  representations?: Record<string, Fields & { vxc_path: string; clip_ids: string[] }>;
  revision?: string;
  evidence?: ProbeEvidence;
  trial?: Fields & {
    work: VoxletBuildWork;
    eligible: boolean;
    configured: boolean;
    stop: string;
    after?: Fields & { checks: Record<string, VoxletAuthorFinding> };
    tracks: Array<{
      samples?: VoxletMotionSampleTime[];
      supplemental_checks?: Record<string, VoxletAuthorFinding>;
      rep: string; action: string; parts: string[]; beats_ms: number[]; uncovered: string[]; playback_error: string | null;
    }>;
    /** Keyed by the edited joint ID. */
    joint_impacts?: Record<string, { rep: string; descendants: string[]; actions: string[] }>;
  };
  candidate?: VoxletEntitySource;
  candidate_revision?: string | null;
  work?: VoxletBuildWork;
  policy?: VoxletAuthorPolicy;
  checks?: Fields;
  next_sequence?: number;
  received_bytes?: number;
  requires_visual_review?: boolean;
  scene_id?: string;
  acceptance?: { scene_id: string; assessment: { configured: boolean; passed: boolean; samples: Fields[] } } | null;
  inspection?: Fields & { samples?: Array<Fields & { probes: Record<string, ProbeEvidence> }> };
}

export type VoxletSessionCommand =
  | { op: 'query'; revision: string; request: EntityQuery }
  | { op: 'trial'; base_revision: string; changes: Mutation[]; add_goals?: VoxletAuthorPolicy }
  | { op: 'repair'; base_revision: string; budget: number }
  | { op: 'accept'; base_revision: string; candidate_revision: string }
  | { op: 'discard'; candidate_revision: string }
  | { op: 'export'; revision: string }
  | { op: 'get_calibration' }
  | { op: 'save_calibration'; project: Record<string, unknown> }
  | { op: 'relink_calibration'; view_id: string; image: Record<string, unknown> }
  | {
      op: 'propose_calibration';
      spec: Record<string, unknown>;
      base_deviation?: Record<string, unknown>;
      candidate_deviation?: Record<string, unknown>;
    }
  | (Omit<Extract<VoxletAuthorRequest, { op: 'scene' }>, 'sources'> & {
      revision: string; directory: string; export?: boolean;
    });

export interface WasmAuthoringSession {
  execute(requestJson: string): WasmAuthoringOutput;
  free(): void;
}

export interface WasmAuthoringOutput {
  readonly resultJson: string;
  paths(): string[];
  takeFile(path: string): Uint8Array | undefined;
  free(): void;
}
