/** Optional joint geometry and pose queries. All IDs identify the current revision. */
import type { VoxletJointSpring } from './index.js';
import type { VoxletAuthorResult, VoxletMarker } from './authoring.js';
import type { VoxletLinearContact, VoxletShapeCamera, VoxletWarp, VoxletWarpDrawing } from './shapeMath.js';

type XY = [number, number];
type XYZ = [number, number, number];
type Pair = [string, string];
type Triangle = [string, string, string];
type Quad = [string, string, string, string];
type Controls = Record<string, number>;
type Mesh = VoxletWarp & { drawing?: VoxletWarpDrawing };

export type VoxletJointMeasure =
  | { kind: 'distance'; points: Pair }
  | { kind: 'target'; point: string; target: XY | XYZ }
  | { kind: 'offset'; points: Pair; axis: XY | XYZ }
  | { kind: 'path'; points: string[] }
  | { kind: 'angle' | 'area'; points: Triangle }
  | { kind: 'signed_area'; points: Triangle; normal?: XYZ }
  | { kind: 'signed_volume' | 'proportion' | 'clearance'; points: Quad }
  | { kind: 'travel'; point: string; from_ms: number }
  | { kind: 'clip_drift' | 'baseline_drift'; point: string }
  | {
      kind: 'seam';
      canvas: string;
      seam: string;
      field: 'pre_join_gap' | 'max_adjustment' | 'max_gap';
    };

export interface VoxletJointConstraint {
  id: string;
  measure: VoxletJointMeasure;
  range: XY;
  /** Native units per unit residual, after optional relative comparison. */
  scale: number;
  weight?: number;
  times_ms?: number[];
  relative?:
    | { kind: 'change' | 'ratio'; from_ms: number }
    | { kind: 'clip_change' | 'clip_ratio' }
    | { kind: 'baseline_change' | 'baseline_ratio'; from_ms?: number };
}

export interface VoxletJointSheet<M extends Mesh = Mesh> {
  canvas: string;
  size: XY;
  pieces: Array<{
    id: string;
    mesh: M;
    /** Rebase a projected screen mesh onto the original live layer at proposal time. */
    layer?: { pose: string; from_ms: number };
    follow?: Array<{
      vertices: number[];
      points: [string] | Pair | Triangle;
      from_ms: number;
      max_gain?: number;
      max_residual_px?: number;
    }>;
    controls?: Array<{
      vertices: number[];
      factors: string[];
    } & (
      | { translate: XY; rotate_deg?: 0; pivot?: XY }
      | { translate?: XY; rotate_deg: number; pivot: XY }
    )>;
  }>;
  seams?: Array<{
    id: string;
    strength?: number;
    points: Array<{ piece: string; vertex: number; weight?: number }>;
  }>;
}

export type VoxletJointAdjustment =
  | { kind: 'offset'; axis: XYZ; angle: string }
  | {
      kind: 'release'; axis: XYZ; initial: string; max_deg: number;
      frequency_hz: number; damping_ratio: number; velocity_deg_s?: number; start_ms?: number;
    };

export interface VoxletCoordination<M extends Mesh = Mesh> {
  axes: Array<{ name: string; range: XY; start: number; cost?: number }>;
  /** Read-only scalar or normalized action progress in the unforced pose. */
  signals?: Record<string,
    | { pose: string; param: string; clock?: never }
    | { pose: string; clock: 'progress'; param?: never }
  >;
  /** Terms can use masters, frozen signals or earlier channels. Repetition gives powers. */
  channels?: Array<{
    name: string;
    bias?: number;
    terms?: Array<{
      factors: string[];
      gain?: number;
      /** Every pair is [center, radius] in that input's native units. */
      window?: Record<string, XY>;
      envelope?: Array<{ ms: number; value: number }>;
    }>;
    curve?: XY[];
    interpolation?: 'linear' | 'smootherstep';
  }>;
  limits?: Record<string, { coefficients: Controls; range: XY; tolerance?: number }>;
  times_ms?: number[];
  poses?: Record<string, {
    rep: string;
    action: string;
    markers: Record<string, VoxletMarker>;
    /** Shared by all views of this representation and action. Declare once. */
    joints?: Record<string, VoxletJointAdjustment>;
    camera?: VoxletShapeCamera;
    canvas?: string;
    require_in_frame?: boolean;
  }>;
  sheets?: Array<VoxletJointSheet<M>>;
  /** Positive weights for at least two direct markers in one pose or sheet. */
  centroids?: Record<string, Controls>;
  constraints: VoxletJointConstraint[];
  /** Complete reference vector. It is independent of start and the search. */
  baseline?: Controls;
  probes?: Record<string, Controls>;
  search?: {
    axes?: boolean;
    strata?: number;
    knots?: number;
    seek?: { constraint: string; time_ms: number; target: number; budget: number };
    fit?: number;
    restarts?: number;
  };
  /** Return independent warp inputs for this one time, only on full success. */
  proposal_ms?: number;
}

type SheetConstraint = Omit<VoxletJointConstraint, 'measure' | 'relative'> & {
  measure:
    | Extract<VoxletJointMeasure, { kind: 'distance' | 'path' | 'angle' | 'area' | 'travel' | 'seam' }>
    | { kind: 'target'; point: string; target: XY }
    | { kind: 'offset'; points: Pair; axis: XY }
    | { kind: 'signed_area'; points: Triangle; normal?: never }
    | { kind: 'clearance' | 'proportion'; points: Quad }
    | { kind: 'baseline_drift'; point: string };
  relative?: Exclude<VoxletJointConstraint['relative'], { kind: 'clip_change' | 'clip_ratio' }>;
};

export type VoxletSheetCoordination = Omit<
  VoxletCoordination, 'poses' | 'signals' | 'sheets' | 'constraints'
> & {
  constraints: SheetConstraint[];
  poses?: never;
  signals?: never;
  sheets: Array<Omit<VoxletJointSheet, 'pieces'> & {
    pieces: Array<Omit<VoxletJointSheet<VoxletWarp & { drawing?: never }>['pieces'][number], 'follow' | 'layer'>
      & { follow?: never; layer?: never }>;
  }>;
};

type SeamReport = {
  id: string;
  pre_join_gap_px: number;
  max_adjustment_px: number;
  max_gap_px: number;
};

type PieceStage = {
  component_alignments: Array<'rigid' | 'similarity' | 'affine'>;
  worst_linear_triangle: {
    triangle: number;
    area_ratio: number;
    t: number;
    final_area_ratio: number;
    final_stretch: XY;
  };
  linear_contact: VoxletLinearContact | null;
};

type LayerMap = {
  time_ms: number;
  sampled_ms: number;
  sampled_beat: number;
  frame: number;
  pivot_px: XY;
  projected_pivot_px: XY;
  x_axis_px: XY;
  y_axis_px: XY;
  gain: number;
  inverse_gain: number;
  inverse_limit: number;
};

type PieceReport = PieceStage & {
  independent?: PieceStage;
  follow?: Array<{
    mode: 'translation' | 'similarity' | 'affine';
    points: string[];
    from_ms: number;
    vertices: number;
    source_px: XY[];
    target_px: XY[];
    gain: number;
    min_gain: number;
    max_residual_px: number;
    max_transported_residual_px: number;
  }>;
};

export interface VoxletJointPoseObservation {
  points: Record<string, XYZ | null>;
  branch: string[];
  missing: Record<string, string>;
  outside_canvas: string[];
  visibility: 'geometric_markers_without_pixel_occlusion';
  clock_source: 'isolated_clip_seek';
  time_ms: number;
  sampled_ms: number;
  scene_ms: number;
  joint_springs: Required<VoxletJointSpring>[];
  joint_sources: Record<string, {
    kind: 'offset' | 'release';
    control: string;
    source_limits_deg: XY | null;
    motion_locked: boolean;
  }>;
  direction: number;
  base_camera_yaw_rad: number;
  camera_yaw_rad: number;
  resolved_clip: string;
  variant_basis: string | null;
  progress: number;
  parameters: Record<string, {
    value: number;
    source: 'default' | 'action_track' | 'interaction' | 'host_override';
  }>;
  active_position_morphs: Record<string, Controls>;
  view_azimuth_deg: Record<string, number | null>;
  view_uncovered: Record<string, string>;
}

type Status = 'excluded' | 'unknown' | 'violated' | 'satisfied';

export interface VoxletJointObservation {
  status: Status;
  excluded: string | null;
  frames: Array<{
    time_ms: number;
    controls: Controls | null;
    signals: Controls;
    /** Final group coordinates. Screen and sheet Z is zero. */
    centroids: Record<string, XYZ | null>;
    geometry_warnings: string[];
    issues: string[];
    groups: Record<string,
      VoxletJointPoseObservation | { anchors: Record<string, XY>; seams: SeamReport[]; pieces: Record<string, PieceReport> }
    >;
  }>;
  readings: Array<{
    id: string;
    time_ms: number;
    observed: number | null;
    reference: number | null;
    value: number | null;
    residual: number | null;
    unknown: string | null;
  }>;
}

type JointRound = {
  /** Local coordinate index to axis_order index, including for diagnostics. */
  variables: number[];
  seed: number;
  winner: number;
  report: {
    observations: number;
    missing: number;
    branch_changes: number;
    iterations: number;
    accepted_steps: number;
    stop: string;
    initial_worst: number;
    final_worst: number;
    at_lower: number[];
    at_upper: number[];
    last_linearization: {
      values: number[];
      usable: number[];
      one_sided: number[];
      insensitive: number[];
      unprobed: number[];
      inconclusive: number[];
      inconsistent_slopes: number[];
      rank_upper_bound: number;
      compared_pairs: number;
      strongest_pair: XY | null;
      abs_cosine: number | null;
    } | null;
  };
};

type Motion = {
  measured: number;
  missing: number;
  changed: number;
  max_displacement: number | null;
  landmark: string | null;
  time_ms: number | null;
};
type Witness = { trial: number; value: number; residual: number | null } | null;

export interface VoxletCoordinationReport {
  revision: string | null;
  scope: 'sampled_controls_and_independent_clip_seeks';
  continuous_guarantee: false;
  axis_order: string[];
  /** Master indices retained by the local search after exact linear limits. */
  free_axes: number[];
  bindings: Array<{
    id: string;
    pose: boolean;
    channels: string[];
    joint_controls: Array<{ control: string; max_deg: number; fixed_initial: boolean }>;
    signals: Record<string, string>;
    progress_signals: string[];
    units: 'world' | 'canvas_px' | 'screen_px';
    seam_count: number;
    require_in_frame: boolean;
    dimension: 2 | 3;
    canvas: string | null;
    markers: string[];
    centroids: string[];
  }>;
  estimated_work: number;
  clip_only: VoxletJointObservation | null;
  baseline: VoxletJointObservation | null;
  bands: null | {
    budget: number; work_used: number; planning_limited: boolean; attempts: number;
    rejected: number; duplicates: number; trials: number[];
  };
  start: VoxletJointObservation;
  knots: null | {
    budget: number;
    planned: number;
    work_used: number;
    planning_limited: boolean;
    truncated: boolean;
    unsupported: string[];
    unbracketed: number;
    samples: Array<{
      control: string;
      source: 'driver' | 'curve';
      target: number;
      kind: 'narrow' | 'discrete' | 'key' | 'midpoint';
      time_ms: number;
      axis: string;
      requested: number;
      solved: number | null;
      side: 'below' | 'at_or_above';
      actual: number | null;
      trial: number | null;
      status: Status | null;
      on_side: boolean;
    }>;
  };
  contrasts: {
    midpoint: number;
    endpoints: Array<{
      endpoint: 'low' | 'high';
      individual: Array<{ axis: string; trial: number; same_branch: boolean | null; groups: Motion[] }>;
      combined_trial: number;
      branch_change: boolean;
      non_additive_motion: Motion[] | null;
    }>;
  } | null;
  contracted_strata: number;
  seek: null | { stop: 'no_measurable_seed' } | {
    trial: number; absolute_error: number; round: JointRound; observation: VoxletJointObservation;
  };
  fit: {
    /** Archived attempts including start and any seek, before spending fit budget. */
    prior_attempts: number;
    budget: number; unused: number; rounds: JointRound[]; crossing_trials: number[]; retreat_trials: number;
    axis_restore_trials: number; no_complete_seed: boolean;
    intervals: {
      observations: number; models: number; incompatible: number; trials: number[]; work_limited: boolean;
    };
  } | null;
  selected: {
    trial: number;
    controls: Controls;
    satisfies_measured: boolean;
    same_as_start: boolean;
    /** Null when the complete observation is already available under start. */
    observation: VoxletJointObservation | null;
  } | null;
  proposal: null | { blocked: string; trial?: number; time_ms?: number } | {
    trial: number;
    time_ms: number;
    sheets: Array<{
      canvas: string;
      warps: Record<string, Mesh>;
      pieces: Record<string, PieceReport>;
      drawings: Record<string, VoxletWarpDrawing & {
        sampled_beat: number; linked_beats: number[]; changed: boolean;
      }>;
      unchanged: string[];
      layer_maps?: Record<string, {
        pose: string; from_ms: number; source: LayerMap; target: LayerMap;
        max_reprojection_px: number; local: PieceStage;
      }>;
      seams: SeamReport[];
    }>;
  };
  coverage: {
    attempts: number;
    unique_control_vectors: number;
    unique_complete_vectors: number;
    geometry_warning_trials: number;
    windows: Array<{
      channel: string;
      term: number;
      center_probe: number | null;
      nonzero_vectors: number;
      complete_nonzero_vectors: number;
      first_nonzero: number | null;
      nonzero_ms: number[];
    }>;
    counts: Record<Status, number>;
    probes: Record<string, number>;
    best_complete_trial: number | null;
    witnesses: Array<{
      id: number;
      origin: string;
      /** Ordered as axis_order. A trial ID is not an index into this sparse list. */
      values: number[];
      status: Status;
      worst: number | null;
      motion_cost: number | null;
      violations: number;
      unknown: number;
      geometry_warnings: number;
      issue?: string;
    }>;
    ranges: Array<{
      id: string;
      time_ms: number;
      samples: { min: Witness; max: Witness; worst: Witness; unknown: number; violated: number };
    }>;
  };
}

/** Successful shape_math/coordination query after checking its operation and scope. */
export type VoxletCoordinationResult = VoxletAuthorResult & { evidence: VoxletCoordinationReport };
