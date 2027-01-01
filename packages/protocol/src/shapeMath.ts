/** Optional authoring queries. Coordinates describe measured source data. */
import type { VoxletPointSelection, VoxletSurfaceMaterial } from './authoring.js';

import type { VoxletCoordination, VoxletSheetCoordination } from './coordination.js';
export type * from './coordination.js';

type XY = [number, number];
type XYZ = [number, number, number];
type Rigid = { rotation_xyzw: [number, number, number, number]; translation: XYZ };

export interface VoxletShapeCamera {
  target: XYZ;
  yaw_deg: number;
  pitch_deg: number;
  ortho_height: number;
  size: XY;
  parallax?: 0;
  pixel_snap?: boolean;
}

export interface VoxletShapeObservations {
  views: Array<{
    id: string;
    role: 'fit';
    camera: VoxletShapeCamera;
    landmarks?: Array<{ id: string; role: 'fit'; px?: XY | null; sigma_px?: number }>;
  }>;
  sections?: Array<{
    id: string;
    z: number;
    rows: Array<{
      view: string;
      v_px: number;
      coverage: 'full' | 'crop';
      foreground_px: XY[];
      unknown_px?: XY[];
    }>;
    ellipse?: 'axis_aligned' | 'rotated';
  }>;
}

export interface VoxletLoft {
  first_axis: XYZ;
  around: number;
  steps: number;
  closed?: boolean;
  inward?: boolean;
  stations: Array<{
    id: string;
    center: XYZ;
    profile:
      | { kind: 'superellipse'; radii: [number, number, number, number]; exponent: number }
      | { kind: 'ellipse'; semi_axes: XY; major_yaw_deg: number }
      | { kind: 'contour'; vertices: XY[]; resample?: boolean };
    offset?: XY;
    twist_deg?: number;
  }>;
}

export interface VoxletWarp {
  positions: XY[];
  triangles: Array<[number, number, number]>;
  handles: Array<{ vertex: number; target: XY }>;
  stiffness?: number[];
  weighting?: 'uniform' | 'cotangent' | 'positive_cotangent';
  registered_canvas?: XY;
  alignment?: 'auto' | 'rigid' | 'similarity' | 'affine';
  anchors?: Array<{ id: string; source: XY }>;
  arap_steps?: number;
  require_linear_orientation?: boolean;
  linear_contact?: 'report' | 'reject';
}

export interface VoxletShapeProjection {
  source_camera: VoxletShapeCamera;
  target_camera: VoxletShapeCamera;
  mesh: VoxletWarp;
  bindings: Array<{
    id: string;
    vertex: number;
    kind: 'material' | 'contour';
    point?: XYZ;
    target_point?: XYZ;
    joint?: string;
    source_visible?: boolean | null;
    target_visible?: boolean | null;
    offset_px?: XY;
    tangent_basis?: { source: [XYZ, XYZ]; target?: [XYZ, XYZ]; allow_reversal?: boolean };
  }>;
  joints?: Array<{ id: string; source: Rigid; target: Rigid }>;
  preserve_residual?: boolean;
  max_residual_px?: number;
  max_tangent_gain?: number;
  max_transported_residual_px?: number;
}

type PatchId = { rep: string; part: string; patch: string };

export type VoxletShapeTarget = PatchId & {
  region:
    | { kind: 'all' }
    | { kind: 'points'; ids: string[] }
    | { kind: 'selection'; selection: VoxletPointSelection }
    | { kind: 'neighborhood'; seed: string; radius: number };
};

export interface VoxletEllipsoid {
  center: XYZ;
  radii: XYZ;
  rotation_xyzw?: [number, number, number, number];
}

export interface VoxletShapeSections {
  origin: XYZ;
  axis: XYZ;
  front: XYZ;
  stations: number[];
  half_width: number;
  yaw_deg: number[];
  disc_support?: boolean;
  reference?: VoxletEllipsoid;
}

export interface VoxletDeformationStep {
  field:
    | { kind: 'rotate'; pivot: XYZ; axis: XYZ; degrees: number }
    | { kind: 'translate'; delta: XYZ }
    | { kind: 'stretch'; pivot: XYZ; axis: XYZ; factor: number }
    | { kind: 'drape'; pole: XYZ; normal: XYZ; radius: number }
    | { kind: 'bend'; pivot: XYZ; axis: XYZ; toward: XYZ; length: number; degrees: number; preserve_volume?: boolean }
    | { kind: 'axial'; pivot: XYZ; axis: XYZ; length: number; degrees: number; end_scale?: number }
    | { kind: 'wave'; origin: XYZ; axis: XYZ; direction: XYZ; amplitude: number; wavelength: number; cycles: number; phase_deg?: number }
    | { kind: 'orbit'; shell: VoxletEllipsoid; axis: XYZ; degrees: number }
    | { kind: 'refit'; from: VoxletEllipsoid; to: VoxletEllipsoid }
    | { kind: 'landmarks'; controls: Array<{ from: XYZ; to: XYZ }>; radius: number };
  mask?:
    | { kind: 'full' }
    | { kind: 'ramp'; from: XYZ; to: XYZ }
    | { kind: 'ellipsoid'; center: XYZ; radii: XYZ };
}

export interface VoxletShapeEndpoint {
  patch: string;
  point_id: string;
}

export interface VoxletDeformation {
  target: VoxletShapeTarget;
  companions?: Array<{
    patch: string;
    region: VoxletShapeTarget['region'];
    anchors?: string[];
  }>;
  /** Defaults to 1/16 of the volume from interpolating equivalent scales. */
  min_blend_volume_ratio?: number;
  edge_guard?: {
    /** Omit pairs to infer rest neighbours within each affected patch. */
    pairs?: Array<[VoxletShapeEndpoint, VoxletShapeEndpoint]>;
    min_ratio?: number;
    max_ratio?: number;
  };
  steps: VoxletDeformationStep[];
  anchors?: string[];
  sections?: VoxletShapeSections;
  /** Without a name this returns measurements only. */
  name?: string;
  binding?: {
    param: string;
    end: number;
    /** A maximum when tolerance is specified. */
    segments: number;
    tolerance?: { position: number; normal_deg?: number; radius?: number };
  };
}

export interface VoxletShapeSymmetry {
  reference: VoxletShapeTarget;
  target: VoxletShapeTarget;
  plane_origin: XYZ;
  plane_normal: XYZ;
  max_distance: number;
  min_normal_dot?: number;
  max_radius_ratio?: number;
  min_coverage?: number;
  min_area_coverage?: number;
  min_spatial_coverage?: number;
  max_controls?: number;
  midline_band?: number;
}

type Samples = { part: string; patch?: string; point_ids?: string[] };
export interface VoxletPosedGap {
  rep: string;
  action: string;
  first: Samples;
  second: Samples;
  detail?: 'full' | 'coarse';
  times_ms?: number[];
  expected_gap?: number;
  gap_tolerance?: number;
}

export interface VoxletShapeTransport extends PatchId {
  action: string;
  source_ms: number;
  target_ms: number;
  correction_limits?: {
    /** Defaults to fourfold excess amplification after removing global scale. */
    max_relative_gain?: number;
    max_local_delta?: number;
    /** Permit a bounded least-squares correction when a full correction is unsafe. */
    max_residual_world?: number;
  };
  points: Array<{
    point_id: string;
    vertex?: number;
    source_visible?: boolean;
    target_visible?: boolean;
    goal_world?: XYZ;
    /** Two other IDs in the same request defining ordered material directions. */
    tangent_points?: [string, string];
  }>;
}

/** A source-bound transport query returns this object in evidence. */
export interface VoxletShapeTransportEvidence extends PatchId {
  actor: string;
  revision: string;
  space: 'world_pre_view';
  control_space: 'part_local_pre_skin';
  replay_order_ms: number[];
  source_pose: VoxletShapePose;
  target_pose: VoxletShapePose;
  reports: VoxletTransportPoint[];
}

export interface VoxletShapePose {
  time_ms: number;
  requested_clip: string;
  resolved_clip: string | null;
  variant_basis: string | null;
  progress: number;
  clock_ms: number;
  draw_status: 'present' | 'missing_asset' | 'hidden' | 'missing_draw';
  has_weight_ramp: boolean | null;
  active_morphs: Record<string, number> | null;
}

type PosedSample = { world: XYZ; deformed_local: XYZ; active_morph_delta: XYZ };
type MaterialFrame = { tangent_points: [string, string] } & (
  | {
      status: 'measured';
      basis: NonNullable<VoxletShapeProjection['bindings'][number]['tangent_basis']>;
      area_ratio: number;
      stretch: XY;
    }
  | {
      status: 'unobserved' | 'degenerate_rest' | 'degenerate_source' | 'degenerate_target'
        | 'source_precision_limited' | 'target_precision_limited';
    }
);

export interface VoxletTransportPoint {
  point_id: string;
  address_status: 'resolved' | 'unknown_point' | 'erased_point' | 'missing_compiled_point';
  source_visible: boolean | null;
  target_visible: boolean | null;
  rest_local: XYZ | null;
  decoded_local: XYZ | null;
  quantization_delta: XYZ | null;
  joint_weights: Record<string, number> | null;
  source: PosedSample | null;
  target: PosedSample | null;
  binding: VoxletShapeProjection['bindings'][number] | null;
  material_frame?: MaterialFrame;
  correction: {
    status: 'solved' | 'at_goal' | 'bounded' | 'singular' | 'ill_conditioned' | 'out_of_range'
      | 'local_limit_exceeded' | 'gain_exceeded' | 'precision_limited' | 'residual_exceeded';
    goal_world: XYZ;
    world_delta: XYZ;
    condition_number: number | null;
    requested_gain: number | null;
    requested_relative_gain: number | null;
    local_limit: number | null;
    local_delta: XYZ | null;
    predicted_world: XYZ | null;
    residual_world: number | null;
    control: { from: XYZ; to: XYZ } | null;
  } | null;
}

export interface VoxletShapeProfile {
  target: VoxletShapeTarget;
  anchors?: string[];
  fit_sphere?: boolean;
  sphere_refine?: { normal_weight?: number; huber?: number };
  fit_ellipsoid?: boolean;
  sections?: VoxletShapeSections;
}

export interface VoxletCouplingAxis {
  param: string;
  /** Increasing source parameter values, within the authored limits. */
  range: [number, number];
}

/** Read-only inspection of two independent scalar morph drivers. */
export interface VoxletShapeCoupling {
  target: VoxletShapeTarget;
  axes: [VoxletCouplingAxis, VoxletCouplingAxis];
  edge_guard: NonNullable<VoxletDeformation['edge_guard']>;
}

interface CouplingWitness {
  ratio: number;
  affected_by_other_drivers: boolean;
  pair: [VoxletShapeEndpoint, VoxletShapeEndpoint];
  /** Values in request axis order, not normalized mesh coordinates. */
  parameters: [number, number];
}

type CouplingExtrema = { minimum: CouplingWitness | null; maximum: CouplingWitness | null };

export interface VoxletShapeCouplingEvidence {
  scope: 'source_two_scalars_pre_skin';
  status:
    | 'sampled_violation'
    | 'model_risk'
    | 'unresolved'
    | 'other_drivers_present'
    | 'no_joint_links'
    | 'no_joint_variation'
    | 'no_violation_sampled';
  axes: VoxletShapeCoupling['axes'];
  knots: [number[], number[]];
  cells_per_link: number;
  included_targets: [number, number];
  excluded_drivers: number;
  other_morph_drivers: number;
  other_morph_links: number;
  first_other_morph_link: CouplingWitness['pair'] | null;
  links: number;
  joint_links: number;
  varying_joint_links: number;
  unresolved_links: number;
  /** Extrema of the local chord approximation. */
  model: CouplingExtrema;
  /** Finite samples using ordered single-precision source deltas. */
  sampled: CouplingExtrema;
  /** Try one parameter first. Joint options still exclude unresolved and external inputs. */
  tuning: {
    extremum: 'minimum' | 'maximum';
    status: 'sampled' | 'budget_exhausted';
    options: Array<{
      axis: 0 | 1;
      parameters: [number, number];
      delta: number;
      ratio: number;
      violating_resolved_links: number;
      first_violation: CouplingWitness['pair'] | null;
    }>;
    joint: {
      status: 'sampled' | 'budget_exhausted';
      anchors_checked: number;
      option: {
        parameters: [number, number];
        delta: [number, number];
        ratio: number;
        violating_resolved_links: 0;
      } | null;
    } | null;
  } | null;
}

/** A rest design in [right, down] or [right, down, front] coordinates. */
export interface VoxletStaticForm {
  /** 3D only. Preserve distances around this design point and taper to the surrounding change. */
  attachment?: { center: XYZ; inner: number; outer: number };
  stations: Array<{
    id: string;
    at: number;
    to?: number;
    length_scale?: number;
    /** Translate the interval ending here, reserving its length before redistribution. */
    rigid_from_previous?: boolean;
    /** Right and front scales, followed by offsets in design units. */
    scale?: XY;
    shift?: XY;
  }>;
  landmarks?: Array<{ id: string; point: XY | XYZ }>;
}

type FormDrawingTarget = {
  rep: string; part: string; expected_tile: string; tile: string;
  origin: XY; unit?: number;
};

export type VoxletFormTarget =
  | ({ kind: 'drawing' } & FormDrawingTarget)
  /** Opt-in weighted source lineage for an existing linear live layer with a matching surface node. */
  | ({ kind: 'coverage' } & FormDrawingTarget)
  | {
      kind: 'surface'; source: VoxletShapeTarget; origin: XYZ; right: XYZ; down: XYZ;
      unit?: number; anchors?: string[];
    };

/** Horizontally calibrated orthographic views. Positive depth faces the viewer. */
export interface VoxletSectionFit {
  id: string;
  station: number;
  x_range: XY;
  depth_range: XY;
  exponent_range: XY;
  endpoint_tolerance: number;
  fit?: Array<{ yaw_deg: number; range: XY }>;
  holdout?: Array<{ yaw_deg: number; range: XY }>;
}

export type VoxletGeometryTask =
  | { kind: 'guide' }
  | { kind: 'form'; input: VoxletStaticForm & { target?: never } }
  | { kind: 'section_fit'; input: VoxletSectionFit }
  | { kind: 'coordination'; input: VoxletSheetCoordination }
  | { kind: 'warp'; input: VoxletWarp }
  | { kind: 'project'; input: VoxletShapeProjection }
  | { kind: 'multiview'; input: VoxletShapeObservations }
  | { kind: 'loft'; input: VoxletLoft };

export type VoxletWarpDrawing = {
  rep: string;
  part: string;
  action: string;
  beat: number;
  expected_tile: string;
  tile: string;
};

export type VoxletShapeEditTask =
  | { kind: 'form'; input: VoxletStaticForm & { target: VoxletFormTarget } }
  | { kind: 'warp'; input: VoxletWarp & { drawing: VoxletWarpDrawing } }
  | { kind: 'loft'; input: VoxletLoft; attach: PatchId & { material: VoxletSurfaceMaterial } }
  | { kind: 'deform'; input: VoxletDeformation & { name: string } };

export type VoxletShapeTask =
  | VoxletGeometryTask
  | VoxletShapeEditTask
  | { kind: 'layer_profile'; input: { rep: string; part: string; rows?: number[]; row_alpha_min?: number } }
  | { kind: 'profile'; input: VoxletShapeProfile }
  | { kind: 'coupling'; input: VoxletShapeCoupling }
  | { kind: 'coordination'; input: VoxletCoordination }
  | { kind: 'transport'; input: VoxletShapeTransport }
  | { kind: 'symmetry'; input: VoxletShapeSymmetry }
  | { kind: 'deform'; input: VoxletDeformation }
  | { kind: 'posed'; input: VoxletPosedGap };

export type VoxletLinearContact =
  | { status: 'clear' | 'budget_exhausted' }
  | { status: 'orientation_lost'; triangle: number; t: number }
  | { status: 'possible_contact'; vertex: number; edge: XY; interval: XY };

export type VoxletShapeError = { position: number; normal_deg: number; radius: number };
export interface VoxletShapeEdgeReport {
  inferred: boolean;
  links: number;
  boundary_links: number;
  minimum: VoxletShapeEdgeExtremum | null;
  maximum: VoxletShapeEdgeExtremum | null;
  /** null indicates that no supported links were found. */
  met: boolean | null;
}
interface VoxletShapeEdgeExtremum {
  basis: 'endpoint_chord' | 'sampled_f32';
  pair: [VoxletShapeEndpoint, VoxletShapeEndpoint];
  segment: number;
  t: number;
  ratio: number;
}

type SourceScope = { basis: 'source_only'; rep: string; part: string };
type ScalarScope = {
  param: string;
  start: number;
  end: number;
  allow_host: boolean;
  allow_action: boolean;
  keyed_actions: number;
  actions_toward_end: number;
  first_key_toward_end: { action: string; ms: number; value: number } | null;
  linked_actions: number;
  first_linked_action: string | null;
};

export type VoxletSampledErrorWitnesses = Record<keyof VoxletShapeError, {
  patch: string;
  point: string;
  segment: number;
  t: number;
  /** Parameter before rounding, and the value the f32 driver can actually receive. */
  requested_parameter: number | null;
  parameter: number | null;
  error: number;
} | null>;

export interface VoxletSharedEdgeReport {
  scope: 'same_scalar_part_local';
  param: string;
  range: XY;
  knots: Array<{ t: number; parameter: number }>;
  included_targets: number;
  excluded_drivers: number;
  unresolved_links: number;
  complete_for_scalar: boolean;
  /** Only resolved edges of this scalar in the declared direction are measured. */
  report: VoxletShapeEdgeReport;
}

type FormDrawingSource = {
  space: 'rest_canvas_px'; rep: string; part: string;
  expected_tile: string; tile: string; origin: XY; size: XY;
  mask: string | null; mask_only: boolean; mask_consumers: string[];
  unchanged_layer_anchors: number; preserved_actions: number;
  source_pixels: number; result_pixels: number;
};

/** One entry per shape_trial task in input order, independent of approval. */
export type VoxletShapeSummary =
  | {
      kind: 'form';
      scope: SourceScope & { action: '__rest'; tile: string };
      source: ({ kind: 'drawing'; sampling: 'nearest' | 'linear' } & FormDrawingSource);
    }
  | {
      kind: 'form';
      scope: SourceScope & { action: '__rest'; tile: string };
      source: ({ kind: 'coverage'; sampling: 'linear' } & FormDrawingSource);
    }
  | {
      kind: 'form';
      scope: SourceScope & { patch: string };
      source: {
        kind: 'surface'; space: 'part_local_rest'; rep: string; part: string; patch: string;
        selected: number; updated: number; sampled_volume_ratio: XY;
        unselected_in_patch: number; seams_checked: false;
        attachment_core: number; attachment_transition: number;
        max_displacement: number; max_position_error: number;
        anchors: Array<{ point_id: string; from: XYZ; to: XYZ; radius: number; position_error: number }>;
        binding: { kind: 'rigid' } | { kind: 'blend' | 'chain'; start: XYZ; end: XYZ };
        worst_disc_shortfall: {
          point_id: string; semi_axes: XY; circular_radius: number; aspect: number; major_shortfall: number;
        };
        unchanged_node_anchors: number; existing_morphs: string[]; actions_to_review: number;
      };
    }
  | {
      kind: 'deform';
      scope: SourceScope & { binding: ScalarScope | null };
      selected: number;
      segments: number;
      targets: string[];
      deltas: number;
      sampling: {
        knots: Array<{ t: number; parameter: number }>;
        adaptive: boolean;
        sampled_tolerance_met: boolean | null;
        parameter_limited_segments: number[];
        sampled_errors: VoxletShapeError | null;
        support_probes: number;
        max_sampled_turn_deg: number | null;
      };
      max_sampled_turn_deg: number;
      unsafe_point_segments: number;
      max_midpoint_errors: VoxletShapeError;
      max_sampled_errors: VoxletShapeError;
      sampled_error_witnesses: VoxletSampledErrorWitnesses;
      error_basis: string;
      minimum_normal_length: number;
      minimum_normal_alignment: number;
      min_relative_volume: {
        patch: string; point: string; segment: number; fraction: number; ratio: number; limit: number;
      };
      min_linear_determinant: {
        relative_volume: number; relative_fraction: number;
        patch: string; point: string; segment: number; fraction: number; determinant: number;
        minimum_normal_length: number; minimum_normal_alignment: number;
      };
      worst_tangent_aspect: {
        patch: string; point: string; t: number; semi_axes: XY;
        circular_radius: number; aspect: number; major_shortfall: number;
      };
      edge_guard?: VoxletShapeEdgeReport;
      combined_edge_guard?: VoxletSharedEdgeReport;
    }
  | {
      kind: 'loft';
      scope: SourceScope & { patch: string };
      topology_id: string;
      points: number;
      warnings_by_kind: Record<string, number>;
      first_by_kind: Record<string, { kind: string } & Record<string, unknown>>;
    }
  | {
      kind: 'warp';
      scope: SourceScope & { action: string; tile: string };
      beats: number[];
      origin: XY;
      size: XY;
      components: number;
      weighting: NonNullable<VoxletWarp['weighting']>;
      regularized_edges: number;
      linear_contact: VoxletLinearContact | null;
      last_linear_residual: number;
      worst_linear_triangle: { triangle: number; area_ratio: number; t: number } | null;
    };
