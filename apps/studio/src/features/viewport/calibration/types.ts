export type CalibrationViewRole = 'fit' | 'holdout';
export type CalibrationAnchorRole = 'fit' | 'validation';

export interface CalibrationPoint2D {
  x: number;
  y: number;
}

export interface CalibrationCropRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface ReferenceImageRef {
  contentId: string;
  name: string;
  licenseScope: string;
  naturalWidth: number;
  naturalHeight: number;
  crop: CalibrationCropRect;
  blob?: Blob;
  /** Session-only object/data URL. Never persisted into runtime bundles. */
  previewUrl?: string | null;
  missing?: boolean;
}

export interface CalibrationAnchor {
  id: string;
  label: string;
  role: CalibrationAnchorRole;
  /** Source point in natural image coordinates (top-left origin). */
  imagePx: CalibrationPoint2D;
  /** Target point in canvas pixel coordinates (top-left origin). */
  canvasPx: CalibrationPoint2D;
  visible: boolean;
}

export interface CalibrationCameraLock {
  projection: 'orthographic';
  parallax: 0;
  pixelSnap: boolean;
  yawDeg: number;
  pitchDeg: number;
  orthoHeight: number;
  target: [number, number, number];
  size: [number, number];
  lighting: string;
  detail: 'full' | 'coarse';
  particleBudget: number;
}

export interface CalibrationFitTransform {
  tx: number;
  ty: number;
  rotationRad: number;
  scale: number;
}

export interface AnchorValidationIssue {
  code:
    | 'holdout_fit_forbidden'
    | 'insufficient_fit_anchors'
    | 'coincident_anchors'
    | 'occluded_anchor'
    | 'mirrored_transform'
    | 'degenerate_transform';
  anchorIds: string[];
  message: string;
  messageZh: string;
}

export interface AnchorResidual {
  anchorId: string;
  errorPx: number;
  frameHeightRatio: number;
}

export interface CalibrationViewEntry {
  viewId: string;
  label: string;
  yawDeg: number;
  timeMs: number;
  role: CalibrationViewRole;
  reference: ReferenceImageRef | null;
  anchors: CalibrationAnchor[];
  fit: CalibrationFitTransform | null;
  /** Nominal art framing. Never used as a measured fit or saved as evidence. */
  framing?: CalibrationFitTransform;
  measured?: string[];
  locked: boolean;
  opacity: number;
  visible: boolean;
  camera: CalibrationCameraLock;
}
