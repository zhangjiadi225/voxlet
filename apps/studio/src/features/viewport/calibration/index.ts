export {
  type AnchorResidual,
  type AnchorValidationIssue,
  type CalibrationAnchor,
  type CalibrationAnchorRole,
  type CalibrationCameraLock,
  type CalibrationCropRect,
  type CalibrationFitTransform,
  type CalibrationViewEntry,
  type CalibrationViewRole,
  type ReferenceImageRef,
} from './types';
export {
  applySimilarityTransform,
  canvasToOverlayPoint,
  computeLetterboxBox,
  evaluateValidationAnchors,
  fnv1a64Hex,
  overlayToCanvasPoint,
  solveSimilarityFit,
  type SimilarityFitResult,
  type ViewportCanvasBox,
} from './math';
export { CalibrationOverlay, type CalibrationOverlayProps } from './CalibrationOverlay';
export { CalibrationPanel, type CalibrationPanelProps } from './CalibrationPanel';
export { useCalibration } from './useCalibration';
export { captureTake, renderTake, takeAt } from './playback';
export type { Take } from './project';
