/** JSON input shared by the optional web and native compilers. A host owns
 * durable revisions. A successful transport response can still contain a
 * rejected candidate or an unknown measurement. */
import type { VoxletGeometryTask, VoxletShapeEditTask, VoxletShapeSummary, VoxletShapeTask } from './shapeMath.js';
export type * from './shapeMath.js';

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
      /** Tile names. Unkeyed actions use the first drawing. */
      frames: string[];
      /** One held drawing per action beat. Optional __rest has one visible
       * key for the static pose only. Without that key rest uses frame zero.
       * Transform keys use the action's tracks and representation_tracks. */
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
  shape_math?: Array<VoxletShapeTask['kind']>;
  shape_trial?: Array<VoxletShapeEditTask['kind']>;
  source_versions: number[];
  key_ops: string[];
  appearance_ops?: string[];
  identity?: ('grid' | 'groups')[];
  identity_migration?: ('edits' | 'reimport')[];
  identity_draft?: boolean;
  /** Static nearest-neighbor verified form drafts (via identity_draft), for
   * explicit groups. Always inspect next_table; older engines stay conservative. */
  identity_form_nearest?: boolean;
  /** Opt-in linear/coverage verified form drafts (via identity_draft) for explicit
   * groups using shape_trial form `target.kind = 'coverage'` when all contributors
   * share one owner; legacy plain drawing is unchanged. Always inspect next_table. */
  identity_form_coverage?: boolean;
  /** Persistent named explicit-group bindings (`save_identity`, `identity_bindings`, `restore_identity`). */
  identity_persistence?: boolean;
  /** Explicit metadata partitioning of one confirmed saved target (`identity_partition`). */
  identity_partition?: boolean;
  /** Cross-action identity matching and linking (`identity_match`, `identity_link`). */
  identity_action_match?: boolean;
  /** Saved-identity catalog (`identity_catalog`) and guarded named edits (`identity_trial`:
   * `'paint'`, `'deform'`, `'flow'`, `'adapt'`, `'coordinate'`, `'relay'`). Check this list
   * before sending a given edit kind; older engines only advertise the kinds they support. */
  identity_trial?: Array<VoxletIdentityNamedEdit['kind']>;
  /** Opt-in unconfirmed static REST (`__rest`, beat 0) identity suggestions (`identity_import`). */
  identity_import?: boolean;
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
  /** Preserve the compiler's model provenance unchanged when passing a source between hosts. */
  model_provenance?: Fields | null;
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
  identity?: VoxletIdentityEvidence;
  identity_migration?: VoxletIdentityMigrationReport;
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
  | { op: 'shape_math'; task: VoxletShapeTask; revision?: string }
  | { op: 'describe'; selector?: Selector }
  | { op: 'source'; rep: string; part: string; frame?: number; patch?: string; point_id?: string }
  | { op: 'surface_sources'; rep: string; revision: string; parts: string[] }
  | { op: 'checks' }
  | { op: 'action'; action: string; pattern?: VoxletActionPattern }
  | { op: 'neighborhood'; rep: string; target: Target; seed: string; radius: number }
  | { op: 'pixel'; rep: string; action: string; beat: number; canvas: XY }
  | { op: 'pixel_colors'; rep: string; action: string; part: string }
  | ({ op: 'pick'; rep: string; detail?: Detail } & Ray)
  | { op: 'probe_region'; rep: string; action: string; time_ms: number; size: XY; region: VoxletProbeRegion;
      revision?: string; view_deg?: XY; detail?: Detail; part?: string; patch?: string; details?: boolean }
  | VoxletIdentityQuery
  | VoxletIdentityMigrationQuery
  | { op: 'section'; rep: string; origin: XYZ; normal: XYZ; detail?: Detail }
  | { op: 'coverage'; rep: string; target: Target; detail?: Detail }
  | { op: 'fit'; rep: string; ring: Target; shaft: Target; detail?: Detail }
  | { op: 'motion'; rep: string; goal: MotionGoal }
  | { op: 'trace'; rep: string; marker: VoxletMarker; action: string; times_ms: number[] };

type Tool = { kind: 'pull'; distance: number } | { kind: 'slide'; delta: XYZ }
  | { kind: 'smooth'; strength: number } | { kind: 'refine'; spacing: number; prefix: string };
type Beat = { action: string; beat: number };

type IdentityParticle = NonNullable<VoxletMarker['particle']>;

export interface VoxletIdentityGroup {
  id: string;
  /** Source drawing coordinates, before pose or compositing. */
  cells: XY[];
  particles: IdentityParticle[];
}

/** Owned by the host. Keep the table for each accepted source revision. */
export interface VoxletIdentityTable extends Beat {
  entity_id: string;
  revision: string;
  part: string;
  pixels: string;
  surface: string;
  links: { kind: 'grid'; patch: string } | { kind: 'groups'; groups: VoxletIdentityGroup[] };
}

/** Named explicit-group bindings for one accepted source history entry.
 * Persist explicit `groups` tables only; `pending` holds unusable slot reasons.
 * The host must save the accepted `identity_id` and bindings record alongside
 * the matching source history entry, and call `restore_identity` only in a
 * freshly opened session for that source. */
export interface VoxletIdentityBindings {
  entity_id: string;
  revision: string;
  tables: Record<string, VoxletIdentityTable>;
  pending: Record<string, string[]>;
  previous_id?: string;
  transition_id?: string;
}

/** Exact saved binding slot name and confirmed group ID. */
export interface VoxletIdentityTarget {
  name: string;
  group: string;
}

/** 2D integer canvas-pixel deform (`+x` right, `+y` down, static `__rest` beat 0 only).
 * `delta` is required. `shear_x` (default 0) adds linear x shift from 0 at selected top
 * to `shear_x` at bottom (nearest integer row shift, ties away from zero). Only nonzero
 * `shear_x` is rejected on zero-height selections. Moves only into transparent space
 * outside the selection without clipping or modifying other pixels, and rejects drawing aliases. */
export interface VoxletIdentityDrawingDeform {
  delta: XY;
  shear_x?: number;
}

/** 3D continuous patch-local XYZ deform (static `__rest` beat 0 only, one named patch).
 * `delta` is required. `shear_x` (default 0) adds linear x shift from 0 at selected top
 * (`max z`) to `shear_x` at bottom (`min z`), transforming normals and equal-area disc
 * radii as needed. Only nonzero `shear_x` is rejected on zero-height selections. Rejects
 * surface aliases. */
export interface VoxletIdentitySurfaceDeform {
  delta: XYZ;
  shear_x?: number;
}

/** Explicit per-domain static `__rest` beat 0 deform. Supply at least one of `drawing` or
 * `surface`. Each supplied side must move at least one position (all-or-nothing under
 * locks, aliases, pending/stale pins, or no-ops). */
export type VoxletIdentityDeformEdit = { kind: 'deform' } & (
  | { drawing: VoxletIdentityDrawingDeform; surface?: VoxletIdentitySurfaceDeform }
  | { drawing?: VoxletIdentityDrawingDeform; surface: VoxletIdentitySurfaceDeform }
);

/** 2D tile-local integer canvas-pixel flow (`+x` right, `+y` down, static `__rest` beat 0
 * only, nearest live layer). Translates selected cells by integer `delta` (canvas pixels)
 * and warps surrounding unbound ink within 4-connected graph distance `< radius` canvas
 * pixels by smooth cubic falloff inside the existing opaque silhouette without crossing
 * transparent gaps or growing the canvas. Other confirmed cells across all slots on the
 * same source stay pinned. Rejects folds, collisions, aliases, locks, and no-ops. */
export interface VoxletIdentityDrawingFlow {
  delta: XY;
  radius: number;
}

/** 3D continuous patch-local XYZ flow (static `__rest` beat 0 only, one named patch).
 * Translates selected named points by `delta` (patch units) and warps visible supported
 * neighbors within `radius` patch units by cubic falloff while pinning other confirmed
 * groups across slots and protecting disconnected sheets. Positive `spacing` (patch units)
 * triggers one boundary refinement pass on stretched pre-existing edges longer than
 * `spacing` when effective materials match and both endpoints are unprotected (no promised
 * upper bound on final edge length). Refined children stay unbound unless both parents
 * share a confirmed group. Rejects folds, degeneracy, overstretch, collisions, aliases,
 * locks, and no-ops. */
export interface VoxletIdentitySurfaceFlow {
  delta: XYZ;
  radius: number;
  spacing: number;
}

/** Explicit per-domain static `__rest` beat 0 local flow. Supply at least one of `drawing`
 * or `surface` and check `capabilities.identity_trial` for `'flow'`. Each supplied side
 * must move at least one selected address with no guessed 2D/3D correspondence, and rejects
 * stale or unconfirmed pins, aliases, locks, or no-ops. */
export type VoxletIdentityFlowEdit = { kind: 'flow' } & (
  | { drawing: VoxletIdentityDrawingFlow; surface?: VoxletIdentitySurfaceFlow }
  | { drawing?: VoxletIdentityDrawingFlow; surface: VoxletIdentitySurfaceFlow }
);

/** 3D continuous patch-local adaptive topology edit (static `__rest` beat 0 only, one
 * named point patch). `radius` and `spacing` must be finite and `> 0` (patch units).
 * Optional `delta` (finite XYZ, default `[0, 0, 0]`) runs cubic flow transport first.
 * Then up to `passes` (integer `1..=6`, default `6`, stopping on an empty pass)
 * deterministic topology passes run on the current patch within the rest support graph
 * scoped by `radius`, pinning all other confirmed addresses on the patch: merging redundant
 * non-articulation points closer than `0.55 * spacing` with matching ownership and material,
 * splitting supported same-material edges longer than `1.5 * spacing` with `>= 0.75 * spacing`
 * clearance, and when `repair_gaps` is true (default `false`) inserting gap-center points
 * from opposed parents and two enclosing shared neighbor witnesses without bridging
 * disconnected sheets or erased/pinned/mixed materials. No null or unknown keys; no promise
 * of globally uniform spacing; no-op surface fails. */
export interface VoxletIdentitySurfaceAdapt {
  radius: number;
  spacing: number;
  passes?: number;
  repair_gaps?: boolean;
  delta?: XYZ;
}

/** Static `__rest` beat 0 adaptive surface edit via `identity_trial` (check
 * `capabilities.identity_trial` for `'adapt'`). Requires `surface` (named point patch only);
 * optional `drawing` follows `VoxletIdentityDrawingFlow` and is never inferred from `surface`.
 * Preserves revision, `identity_id`, alias, lock, and draft/accept/history guarantees. */
export interface VoxletIdentityAdaptEdit {
  kind: 'adapt';
  surface: VoxletIdentitySurfaceAdapt;
  drawing?: VoxletIdentityDrawingFlow;
}

/** 3D continuous patch-local coordinated flow (static `__rest` beat 0 only, one named patch).
 * Shares `VoxletIdentitySurfaceFlow` transport and boundary refinement semantics across the
 * union of the primary `target` and `members` without merging identities. Every visible original
 * surface link touching a moved point must remain supported after deformation with relative
 * length change `|new / old - 1| <= max_strain` (default `0.5`, finite range `0..=1`, with tiny
 * f32 tolerance); any violation rejects atomically before staging. No null or unknown keys. */
export interface VoxletIdentityCoordinateSurface extends VoxletIdentitySurfaceFlow {
  /** Maximum allowed relative link length change in `0..=1` (default `0.5`). */
  max_strain?: number;
}

/** Multi-group static `__rest` beat 0 coordinated flow via `identity_trial` (check
 * `capabilities.identity_trial` for `'coordinate'`). Choose `coordinate` over `flow` when
 * moving multiple disjoint confirmed groups on the same part together with one shared
 * translation and shared follower solve while keeping their identities separate.
 * Outer `target` is the primary confirmed target; `members` must be nonempty and distinct
 * from each other and `target`, sharing the same part, pixel/surface representations, and
 * static `__rest` beat 0, with disjoint addresses, no aliases in requested domains, and one
 * named point patch for `surface`. Supply at least one of `drawing` or `surface`; preserves
 * unselected pins (including other tables), existing flow refine, drawing lineage, locks,
 * revision, and draft/accept/history guarantees. No null or unknown keys. */
export type VoxletIdentityCoordinateEdit = {
  kind: 'coordinate';
  /** Nonempty additional confirmed targets beyond the outer primary `target`. */
  members: VoxletIdentityTarget[];
} & (
  | { drawing: VoxletIdentityDrawingFlow; surface?: VoxletIdentityCoordinateSurface }
  | { drawing?: VoxletIdentityDrawingFlow; surface: VoxletIdentityCoordinateSurface }
);

/** Cross-action named color relay via `identity_trial` (check `capabilities.identity_trial`
 * for `'relay'`). Choose `relay` over `paint` when recoloring the exact same physical 3D
 * surface region across multiple distinct effective drawing beats in one atomic trial.
 * Outer `target` is the primary confirmed target; `members` must be nonempty and distinct
 * from each other and `target`, on the same part and pixel/surface representations with
 * distinct effective drawing beats (rejects duplicated effective beats). Requires the exact
 * same nonempty set of physical particle addresses across all participating targets and
 * rejects aliasing any nonparticipant. Applies `rgb` once per drawing and exactly once to
 * the shared surface, preserving alpha, source bindings, revision, locks, and
 * pending/accept/history protections; rejects no-ops, null, or unknown keys. */
export interface VoxletIdentityRelayEdit {
  kind: 'relay';
  /** Nonempty additional confirmed targets beyond the outer primary `target`. */
  members: VoxletIdentityTarget[];
  rgb: XYZ;
}

/** Guarded named edit variants for `identity_trial`. Check `capabilities.identity_trial`
 * before use:
 * - `paint`: recolor one confirmed target's drawing beat and shared surface.
 * - `deform`: rigid translation / linear horizontal shear on one static `__rest` beat 0 target.
 * - `flow`: smooth local warp (+ optional surface refine) on one static `__rest` beat 0 target.
 * - `adapt`: adaptive 3D surface topology refinement (+ optional transport/drawing) on one static `__rest` beat 0 target.
 * - `coordinate`: shared local warp with surface link-strain protection across multiple disjoint static `__rest` beat 0 targets without merging identities.
 * - `relay`: atomic recolor across multiple distinct effective drawing beats sharing one exact physical surface particle set. */
export type VoxletIdentityNamedEdit =
  | { kind: 'paint'; rgb: XYZ }
  | VoxletIdentityDeformEdit
  | VoxletIdentityFlowEdit
  | VoxletIdentityAdaptEdit
  | VoxletIdentityCoordinateEdit
  | VoxletIdentityRelayEdit;

export interface VoxletIdentityCatalogEntry extends Beat {
  target: VoxletIdentityTarget;
  part: string;
  pixels: string;
  surface: string;
  cell_count: number;
  particle_count: number;
}

/** Source appearance for one inspected target. RGB is null when mixed within that side. */
export interface VoxletIdentityAppearance {
  source_frame: number;
  pixel_rgb: XYZ | null;
  surface_rgb: XYZ | null;
}

/** Partitioning bounds and cross-slot alias facts for one focused `identity_catalog` target.
 * `cell_bounds` is tile-local `[x, y, width, height]` (`+x` right, `+y` down).
 * Confirmed targets in `drawing_aliases` or `surface_aliases` share members in that domain.
 * `deform`, `flow`, `adapt`, and `coordinate` reject any requested domain with aliases;
 * `relay` requires identical surface particles across participants and rejects aliases to nonparticipants. */
export interface VoxletIdentityPartition {
  cell_bounds: Rect;
  drawing_aliases: VoxletIdentityTarget[];
  surface_aliases: VoxletIdentityTarget[];
}

/** One requested destination slot and action beat for `identity_match` / `identity_link`.
 * Never supplies destination cells; the compiler resolves cells from the accepted state. */
export interface VoxletIdentityActionDestination extends Beat {
  name: string;
}

/** Cross-action match specification pinned to an accepted `identity_id` and seed `target`. */
export interface VoxletIdentityActionMatch {
  identity_id: string;
  target: VoxletIdentityTarget;
  destinations: VoxletIdentityActionDestination[];
}

export type VoxletIdentityActionMatchMethod = 'shared_frame' | 'shared_tile' | 'unique_patch';

export type VoxletIdentityActionMatchReason =
  | 'ambiguous'
  | 'no_match'
  | 'hidden'
  | 'conflict'
  | 'insufficient_context';

export interface VoxletIdentityActionMatched extends Beat {
  name: string;
  group: string;
  method: VoxletIdentityActionMatchMethod;
  offset: XY;
  reason?: never;
}

export interface VoxletIdentityActionUnmatched extends Beat {
  name: string;
  group: string;
  reason: VoxletIdentityActionMatchReason;
  method?: never;
  offset?: never;
}

export type VoxletIdentityActionMatchEntry =
  | VoxletIdentityActionMatched
  | VoxletIdentityActionUnmatched;

/** Report returned by `identity_match` (portable session op or native entity query).
 * `members` excludes the seed `target` and includes confirmed compatible exact aliases plus
 * new targets for `relay` only when `ready` is `true` (otherwise `[]`). Native queries add
 * `generation`. */
export interface VoxletIdentityActionMatchReport {
  entity_id: string;
  revision: string;
  identity_id: string;
  target: VoxletIdentityTarget;
  ready: boolean;
  match_id: string;
  matches: VoxletIdentityActionMatchEntry[];
  members: VoxletIdentityTarget[];
  /** Present on native entity queries; omitted on portable session responses. */
  generation?: number;
}

/** Per-domain counters for `identity_trial` `flow` edits. */
export interface VoxletIdentityFlowSummary {
  drawing?: {
    /** Subset of `changed_cells` whose sampled original source address is unbound. */
    followers: number;
    /** Duplicate uses of original source addresses beyond the first. */
    resampled_cells: number;
    /** Output cells from the selected core, including copies. */
    target_cells_after: number;
  };
  surface?: {
    /** Original unbound 3D neighbor records moved by flow (excluding births). */
    followers: number;
    /** New child point count from the single boundary refinement pass. */
    added_points: number;
    /** Qualifying stretched edges skipped due to effective material mismatch. */
    skipped_material_edges: number;
  };
}

/** Per-domain counters for `identity_trial` `adapt` edits. */
export interface VoxletIdentityAdaptSummary {
  surface: {
    /** Topology passes executed (bounded by requested `passes`, `1..=6`). */
    passes: number;
    /** Original points displaced by optional `delta` transport. */
    moved_points: number;
    /** Unbound original neighbors displaced by `delta` transport. */
    followers: number;
    /** New points inserted by edge splitting. */
    split_points: number;
    /** Redundant non-articulation points removed by edge collapse. */
    merged_points: number;
    /** New points inserted by optional `repair_gaps` center repair. */
    repaired_gaps: number;
    /** Named point count on the patch before `adapt`. */
    points_before: number;
    /** Named point count on the patch after `adapt`. */
    points_after: number;
    /** True only when an empty topology pass was observed. */
    stable: boolean;
  };
  /** Present only when `drawing` was supplied; matches `flow.drawing`. */
  drawing?: VoxletIdentityFlowSummary['drawing'];
}

/** Per-domain counters and link-strain stats for `identity_trial` `coordinate` edits. */
export interface VoxletIdentityCoordinateSummary {
  /** Additional confirmed targets beyond the outer primary `target` (additional only). */
  members: VoxletIdentityTarget[];
  /** Present only when `drawing` was supplied; matches `flow.drawing`. */
  drawing?: VoxletIdentityFlowSummary['drawing'];
  /** Present only when `surface` was supplied; matches `flow.surface` plus link-strain checks. */
  surface?: NonNullable<VoxletIdentityFlowSummary['surface']> & {
    /** Visible original surface links touching a moved point that were checked. */
    checked_links: number;
    /** Maximum observed relative length change `|new / old - 1|` across checked links. */
    max_observed_strain: number;
  };
}

/** Summary counters for `identity_trial` `relay` edits. */
export interface VoxletIdentityRelaySummary {
  /** Additional confirmed targets beyond the outer primary `target` (additional only). */
  members: VoxletIdentityTarget[];
  /** Number of distinct effective drawings whose pixels actually changed. */
  drawings_changed: number;
}

/** Compact summary for a guarded named-identity trial (`identity_trial`). Shared 3D surface
 * edits apply across poses (`surface_scope: 'shared'`). 2D pixel `paint` is scoped to one
 * action and beat (and may also change the matching loop endpoint). `deform`, `flow`,
 * `adapt`, and `coordinate` are static `__rest` beat 0 only; `deform`, `flow`, and `adapt`
 * leave `also_affected` empty. For `deform`, `changed_cells` counts source pixels moving on
 * canvas, and `changed_particles` counts changed particle records including normal or
 * equal-area radius updates at a stationary pivot. For `flow`, `changed_cells` counts 2D
 * destination cells that sample another original address (even if RGBA is unchanged), and
 * `changed_particles` counts moved original 3D records including unbound followers and
 * excluding births. For `adapt`, `changed_particles` counts moved points plus removals not
 * already moved (excluding births), while birth-only surface edits still report
 * `surface_scope: 'shared'`. For `coordinate` and `relay`, `changed_cells` and
 * `changed_particles` count actual changes across all requested regions, and `also_affected`
 * contains the explicitly added `members` (no extra). */
export interface VoxletIdentityTrialSummary extends VoxletIdentityCatalogEntry {
  edit: VoxletIdentityNamedEdit;
  identity_id: string;
  source_frame: number;
  changed_cells: number;
  changed_particles: number;
  surface_scope: 'shared' | 'unchanged';
  /** Other confirmed groups whose addresses actually changed (empty for `deform`, `flow`,
   * and `adapt`; the explicitly added `members` for `coordinate` and `relay`). */
  also_affected: VoxletIdentityTarget[];
  /** Present for `flow` edits. */
  flow?: VoxletIdentityFlowSummary;
  /** Present for `adapt` edits. */
  adapt?: VoxletIdentityAdaptSummary;
  /** Present for `coordinate` edits. */
  coordinate?: VoxletIdentityCoordinateSummary;
  /** Present for `relay` edits. */
  relay?: VoxletIdentityRelaySummary;
}

export interface VoxletIdentityQuery {
  op: 'identity';
  table: VoxletIdentityTable;
  from: { kind: 'pixel'; cell: XY } | { kind: 'surface'; particle: IdentityParticle } | { kind: 'group'; id: string };
  /** Omit for lookup. Supply a color for a guarded, unapplied proposal. */
  rgb?: XYZ;
}

export interface VoxletIdentityEvidence {
  part: string;
  group: VoxletIdentityGroup;
  source_frame: number;
  rgba: [number, number, number, number][];
  materials: VoxletSurfaceMaterial[];
  proposal?: {
    base_revision: string;
    changes: Mutation[];
    candidate_revision: string;
    eligible: boolean;
    configured: boolean;
    stop: string;
    requires_visual_review: boolean;
    next_table: VoxletIdentityTable;
  };
}

/** A checked transition can migrate bindings or just track a standalone surface. */
export interface VoxletIdentityMigrationQuery {
  op: 'identity_migration';
  scope:
    | { kind: 'bindings'; table: VoxletIdentityTable }
    | { kind: 'surface'; entity_id: string; revision: string; surface: string;
        part: string; patch: string; track?: IdentityParticle[] };
  transition:
    | { kind: 'edits'; changes: Mutation[]; candidate_revision?: string }
    | { kind: 'reimport'; candidate: VoxletEntitySource & { model_provenance: Fields } };
}

/** Child derivation recorded by `refine_edge` or `repair_gap`. Inherits a group only when
 * all contributors (parents and any witnesses) share that owner; otherwise `unbound` or
 * `different_groups`. */
export interface VoxletParticleDerivation {
  /** Zero-based ordinal across every edit in every mutation. */
  operation: number;
  child: string;
  parents: [string, string];
  /** Enclosing shared neighbor witness IDs for valid `repair_gap` derivations; omitted otherwise. */
  witnesses?: [string, string];
  weights: XY;
  inheritance:
    | { kind: 'inherited'; group: string }
    | { kind: 'different_groups' | 'unbound' | 'superseded' };
}

export interface VoxletIdentityMigrationReport {
  entity_id: string;
  base_revision: string;
  candidate_revision: string;
  /** Includes ordered edits, even when different histories produce the same source. */
  transition_id: string;
  surface: string;
  part: string;
  patches: Record<string, {
    retained: number;
    added: number;
    removed: number;
    replaced: number;
    unconfirmed: number;
    derivations: VoxletParticleDerivation[];
    /** Recorded `collapse_edge` mappings; omitted when empty for wire compatibility.
     * Confirmed removed addresses drop safely only for validated same-owner collapse to a
     * surviving original; ambiguous bindings become pending. */
    collapses?: Array<{
      /** Zero-based ordinal across every edit in every mutation. */
      operation: number;
      removed: string;
      kept: string;
    }>;
    tracked: Array<{ particle: IdentityParticle; status: 'retained' | 'removed' | 'replaced' | 'unconfirmed' }>;
  }>;
  issues: Array<{
    reason: string;
    patch: string | null;
    group: string | null;
    particle: IdentityParticle | null;
  }>;
  trial?: { configured: boolean; eligible: boolean; requires_visual_review: boolean; stop: string };
  topology?: {
    same_topology: boolean;
    old_sample_count: number;
    new_sample_count: number;
    changed_joints: boolean;
    reason: string | null;
  };
  /** Available only when every existing binding is still confirmed. */
  next_table?: VoxletIdentityTable;
}

/** Named region on one part for `identity_import`.
 * Optional `rect` is half-open `[x, y, width, height]` on the sampled `canvas` (omit for all ink). */
export interface VoxletIdentityImportRegion {
  part: string;
  group: string;
  rect?: Rect;
}

/** Unconfirmed static REST (`__rest`, beat 0) identity suggestions from `identity_import`, persisted only via `save_identity`.
 * `source_size` is the original `[w, h]`. `canvas`, `rect` and `layers[].origin` use the sampled grid.
 * `tables[].links.groups[].cells` are tile-local (`sampled xy - origin`). */
export interface VoxletIdentityImportReport {
  basis: 'sampled_ink';
  confirmed: false;
  /** Original input `[width, height]` before `max_edge` downsampling. */
  source_size: XY;
  /** Sampled grid `[width, height]`. */
  canvas: XY;
  layers: Array<{
    part: string;
    input_index: number;
    /** Tight tile top-left `[x, y]` on `canvas`. */
    origin: XY;
    /** Authored ink points included in drawing and evidence. */
    visible: number;
    /** Excluded non-ink surface points such as inferred fills. */
    excluded: number;
  }>;
  /** One explicit `groups` table per matched part (`pixels: 'front'`, `surface: 'dots'`, `__rest`, beat 0). */
  tables: Array<
    VoxletIdentityTable & { links: Extract<VoxletIdentityTable['links'], { kind: 'groups' }> }
  >;
  /** Valid regions with no authored ink, omitted from `tables`. */
  unconfirmed: Array<{
    part: string;
    group: string;
    reason: 'no_visible_ink';
  }>;
}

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
  | ({ op: 'paint_cells'; cells: XY[]; rgb: XYZ } & Beat)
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
  /** Insert a point at the compiler-observed midpoint of two existing parent points. */
  | { op: 'refine_edge'; patch: string; point_id: string; parents: [string, string] }
  /** Collapse a redundant point into a surviving kept neighbor on the same named patch. */
  | { op: 'collapse_edge'; patch: string; keep: string; remove: string }
  /** Insert a gap-center point at the compiler-observed midpoint of opposed `parents` enclosed by `witnesses` (no caller geometry). */
  | { op: 'repair_gap'; patch: string; point_id: string; parents: [string, string]; witnesses: [string, string] }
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

type IdentityImportInput =
  | Exclude<VoxletSplitInput, { kind: 'segments' }>
  | {
      kind: 'segments';
      /** Named, aligned RGBA planes, back to front (`tile_size` omitted). */
      parts: Array<
        Omit<Extract<VoxletSplitInput, { kind: 'segments' }>['parts'][number], 'tile_size'> & {
          tile_size?: never;
        }
      >;
    };

export type VoxletAuthorRequest =
  | { op: 'shape_math'; task: VoxletGeometryTask }
  | { op: 'split'; entity_id: string; license?: string; size: XY; input: VoxletSplitInput }
  /** Opt-in import returning unconfirmed static REST (`__rest`, beat 0) suggestions. */
  | {
      op: 'identity_import';
      entity_id: string;
      license?: string;
      size: XY;
      input: IdentityImportInput;
      regions: VoxletIdentityImportRegion[];
    }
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
  shape_summary?: VoxletShapeSummary[];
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
  entity_id?: string;
  revision?: string;
  /** Pin this accepted digest in `identity_trial`, `identity_partition`, `identity_match`, and `identity_link`. `accept` returns the new `identity_id` when bindings migrate. */
  identity_id?: string | null;
  bindings?: VoxletIdentityBindings | null;
  /** Confirmed saved targets from `identity_catalog` (no coordinates, materials, or tables). */
  targets?: VoxletIdentityCatalogEntry[];
  /** Unusable binding slot reasons from `identity_catalog` on the active revision. Pending slots are not selectable. */
  pending?: Record<string, string[]>;
  /** Present on `identity_catalog` only when a single `target` is requested. */
  appearance?: VoxletIdentityAppearance;
  /** Present on `identity_catalog` only when a single `target` is requested. */
  partition?: VoxletIdentityPartition;
  /** Seed target echoed by `identity_match`. */
  target?: VoxletIdentityTarget;
  /** Whether all requested destinations matched cleanly in `identity_match` and can be linked. */
  ready?: boolean;
  /** Deterministic digest of an `identity_match` report to pin in `identity_link`. */
  match_id?: string;
  /** Per-destination outcomes returned by `identity_match`. */
  matches?: VoxletIdentityActionMatchEntry[];
  /** Relay-ready members (excluding seed) returned by `identity_match` when `ready` is `true`, otherwise `[]`. */
  members?: VoxletIdentityTarget[];
  /** Compact summary from `identity_trial` (`paint`, `deform`, `flow`, `adapt`, `coordinate`, or `relay`). */
  identity_summary?: VoxletIdentityTrialSummary;
  /** Unconfirmed static REST suggestions returned by `identity_import`. */
  identity_import?: VoxletIdentityImportReport;
  evidence?: ProbeEvidence;
  trial?: Fields & {
    work: VoxletBuildWork;
    eligible: boolean;
    configured: boolean;
    /** Shape and identity drafts keep the concrete edits in the session for later replay. */
    generated_ops?: number;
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
  | { op: 'shape_trial'; base_revision: string; tasks: VoxletShapeEditTask[]; add_goals?: VoxletAuthorPolicy }
  | { op: 'query'; revision: string; request: EntityQuery }
  | { op: 'trial'; base_revision: string; changes: Mutation[]; add_goals?: VoxletAuthorPolicy }
  | { op: 'repair'; base_revision: string; budget: number }
  | { op: 'accept'; base_revision: string; candidate_revision: string }
  | { op: 'discard'; candidate_revision: string }
  | { op: 'identity_draft'; base_revision: string; candidate_revision: string;
      scope: VoxletIdentityMigrationQuery['scope'] }
  /** Persist one named explicit-group table on the accepted revision. */
  | { op: 'save_identity'; base_revision: string; name: string; table: VoxletIdentityTable }
  /** Explicitly replace one confirmed target on the accepted revision with at least two
   * disjoint `groups` covering the exact old cells and separately the old particles
   * (no inference; other groups untouched). Pin the accepted `identity_id`; returns
   * updated `identity_id` and `bindings` like `save_identity`. */
  | {
      op: 'identity_partition';
      base_revision: string;
      identity_id: string;
      target: VoxletIdentityTarget;
      groups: VoxletIdentityGroup[];
    }
  /** Inspect cross-action identity matches for one confirmed seed target on the accepted
   * revision without writing bindings or passing destination cells. Check
   * `capabilities.identity_action_match` before use. */
  | { op: 'identity_match'; revision: string; matching: VoxletIdentityActionMatch }
  /** Atomically persist verified cross-action identity bindings on the accepted revision
   * using the exact `matching` request and `match_id` from a ready `identity_match` report.
   * Metadata-only like `identity_partition`; returns updated `identity_id` and `bindings`. */
  | { op: 'identity_link'; base_revision: string; matching: VoxletIdentityActionMatch; match_id: string }
  /** Read persisted explicit-group bindings for the accepted revision. */
  | { op: 'identity_bindings'; revision: string }
  /** Re-pin host-stored bindings (matching accepted `identity_id` and source history)
   * only in a freshly opened session. */
  | { op: 'restore_identity'; base_revision: string; identity_id: string; bindings: VoxletIdentityBindings }
  /** List accepted saved targets on the active revision, or inspect one confirmed target's
   * source `appearance` and `partition` bounds/aliases. Pending slots are not selectable. */
  | { op: 'identity_catalog'; revision: string; target?: VoxletIdentityTarget }
  /** Stage a guarded named edit (`paint`, cross-action `relay`, or static `__rest` beat 0
   * `deform` / `flow` / `adapt` / `coordinate`) pinned to the accepted `identity_id` from
   * `identity_catalog`. Check `capabilities.identity_trial` before use. Pin the new
   * `identity_id` returned by `accept`. */
  | { op: 'identity_trial'; base_revision: string; identity_id: string; target: VoxletIdentityTarget;
      edit: VoxletIdentityNamedEdit; add_goals?: VoxletAuthorPolicy }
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
