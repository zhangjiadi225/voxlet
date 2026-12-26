import type {
  AnchorResidual,
  AnchorValidationIssue,
  CalibrationAnchor,
  CalibrationFitTransform,
  CalibrationPoint2D,
  CalibrationViewRole,
} from './types';

export interface ViewportCanvasBox {
  /** Container width/height in CSS px. */
  containerW: number;
  containerH: number;
  /** Rendered canvas dimensions in CSS px. */
  canvasW: number;
  canvasH: number;
  /** Letterbox offset of the canvas inside the container (CSS px). */
  offsetX: number;
  offsetY: number;
  devicePixelRatio: number;
}

export function computeLetterboxBox(
  containerW: number,
  containerH: number,
  canvasPixelW: number,
  canvasPixelH: number,
  devicePixelRatio = 1
): ViewportCanvasBox {
  const dpr = Math.max(1, devicePixelRatio);
  const srcW = Math.max(1, canvasPixelW);
  const srcH = Math.max(1, canvasPixelH);
  const cW = Math.max(1, containerW);
  const cH = Math.max(1, containerH);
  const scale = Math.min(cW / srcW, cH / srcH);
  const canvasW = srcW * scale;
  const canvasH = srcH * scale;
  return {
    containerW: cW,
    containerH: cH,
    canvasW,
    canvasH,
    offsetX: (cW - canvasW) * 0.5,
    offsetY: (cH - canvasH) * 0.5,
    devicePixelRatio: dpr,
  };
}

/** Map top-left canvas pixel coordinates to container overlay CSS coordinates. */
export function canvasToOverlayPoint(
  pt: CalibrationPoint2D,
  canvasPixelW: number,
  canvasPixelH: number,
  box: ViewportCanvasBox
): CalibrationPoint2D {
  const u = pt.x / Math.max(1, canvasPixelW);
  const v = pt.y / Math.max(1, canvasPixelH);
  return {
    x: box.offsetX + u * box.canvasW,
    y: box.offsetY + v * box.canvasH,
  };
}

/** Map container overlay CSS coordinates back to top-left canvas pixel coordinates. */
export function overlayToCanvasPoint(
  pt: CalibrationPoint2D,
  canvasPixelW: number,
  canvasPixelH: number,
  box: ViewportCanvasBox
): CalibrationPoint2D {
  const u = (pt.x - box.offsetX) / Math.max(1, box.canvasW);
  const v = (pt.y - box.offsetY) / Math.max(1, box.canvasH);
  return {
    x: u * canvasPixelW,
    y: v * canvasPixelH,
  };
}

export function applySimilarityTransform(
  fit: CalibrationFitTransform,
  pt: CalibrationPoint2D
): CalibrationPoint2D {
  const c = Math.cos(fit.rotationRad) * fit.scale;
  const s = Math.sin(fit.rotationRad) * fit.scale;
  return {
    x: c * pt.x - s * pt.y + fit.tx,
    y: s * pt.x + c * pt.y + fit.ty,
  };
}

export interface SimilarityFitResult {
  fit: CalibrationFitTransform | null;
  issues: AnchorValidationIssue[];
}

/**
 * Fit translation, rotation, and uniform positive scale (no mirroring)
 * from 2+ visible, non-coincident fit anchors. Holdout views are refused.
 */
export function solveSimilarityFit(
  role: CalibrationViewRole,
  anchors: readonly CalibrationAnchor[],
  minPairDistancePx = 2.0
): SimilarityFitResult {
  const issues: AnchorValidationIssue[] = [];
  if (role === 'holdout') {
    issues.push({
      code: 'holdout_fit_forbidden',
      anchorIds: [],
      message: 'Holdout validation views cannot be used for fitting.',
      messageZh: '留出验收视角禁止参与配准拟合。',
    });
    return { fit: null, issues };
  }

  const fitCandidates = anchors.filter((a) => a.role === 'fit');
  const occluded = fitCandidates.filter((a) => !a.visible);
  if (occluded.length > 0) {
    issues.push({
      code: 'occluded_anchor',
      anchorIds: occluded.map((a) => a.id),
      message: 'Occluded anchors cannot drive alignment.',
      messageZh: '被遮挡的锚点不能参与配准。',
    });
  }
  const usable = fitCandidates.filter((a) => a.visible);
  if (usable.length < 2) {
    issues.push({
      code: 'insufficient_fit_anchors',
      anchorIds: usable.map((a) => a.id),
      message: 'Provide at least 2 visible non-coincident fit anchors.',
      messageZh: '至少需要 2 个可见且不重合的配准锚点。',
    });
    return { fit: null, issues };
  }

  // Reject coincident pairs in either source or target coordinates.
  for (let i = 0; i < usable.length; i += 1) {
    for (let j = i + 1; j < usable.length; j += 1) {
      const ds = Math.hypot(
        usable[i].imagePx.x - usable[j].imagePx.x,
        usable[i].imagePx.y - usable[j].imagePx.y
      );
      const dt = Math.hypot(
        usable[i].canvasPx.x - usable[j].canvasPx.x,
        usable[i].canvasPx.y - usable[j].canvasPx.y
      );
      if (ds < minPairDistancePx || dt < minPairDistancePx) {
        issues.push({
          code: 'coincident_anchors',
          anchorIds: [usable[i].id, usable[j].id],
          message: `Anchors ${usable[i].id} and ${usable[j].id} are too close.`,
          messageZh: `锚点 ${usable[i].id} 与 ${usable[j].id} 过于接近或重合。`,
        });
        return { fit: null, issues };
      }
    }
  }

  // Horizontal calibration preserves the order of a two-point eye/ear pair.
  if (usable.length === 2 && (usable[1].imagePx.x - usable[0].imagePx.x) *
      (usable[1].canvasPx.x - usable[0].canvasPx.x) < 0) {
    return { fit: null, issues: [...issues, {
      code: 'mirrored_transform', anchorIds: usable.map(a => a.id),
      message: 'Left and right anchors are reversed.', messageZh: '左右锚点顺序颠倒。',
    }] };
  }
  // Check orientation consistency (mirror detection) when 3+ anchors exist.
  if (usable.length >= 3) {
    const a = usable[0];
    const b = usable[1];
    const c = usable[2];
    const crossSrc =
      (b.imagePx.x - a.imagePx.x) * (c.imagePx.y - a.imagePx.y) -
      (b.imagePx.y - a.imagePx.y) * (c.imagePx.x - a.imagePx.x);
    const crossDst =
      (b.canvasPx.x - a.canvasPx.x) * (c.canvasPx.y - a.canvasPx.y) -
      (b.canvasPx.y - a.canvasPx.y) * (c.canvasPx.x - a.canvasPx.x);
    if (crossSrc * crossDst < -1e-2) {
      issues.push({
        code: 'mirrored_transform',
        anchorIds: [a.id, b.id, c.id],
        message: 'Anchor winding is mirrored (left/right swapped).',
        messageZh: '锚点左右顺序疑似镜像颠倒。',
      });
      return { fit: null, issues };
    }
  }

  // Procrustes similarity fit in 2D (least squares).
  let meanSx = 0;
  let meanSy = 0;
  let meanDx = 0;
  let meanDy = 0;
  for (const a of usable) {
    meanSx += a.imagePx.x;
    meanSy += a.imagePx.y;
    meanDx += a.canvasPx.x;
    meanDy += a.canvasPx.y;
  }
  const n = usable.length;
  meanSx /= n;
  meanSy /= n;
  meanDx /= n;
  meanDy /= n;

  let denom = 0;
  let dot = 0;
  let cross = 0;
  for (const a of usable) {
    const sx = a.imagePx.x - meanSx;
    const sy = a.imagePx.y - meanSy;
    const dx = a.canvasPx.x - meanDx;
    const dy = a.canvasPx.y - meanDy;
    denom += sx * sx + sy * sy;
    dot += sx * dx + sy * dy;
    cross += sx * dy - sy * dx;
  }
  if (denom < 1e-6) {
    issues.push({
      code: 'degenerate_transform',
      anchorIds: usable.map((a) => a.id),
      message: 'Source anchor spread is degenerate.',
      messageZh: '原图锚点分布退化。',
    });
    return { fit: null, issues };
  }

  const re = dot / denom;
  const im = cross / denom;
  const scale = Math.hypot(re, im);
  if (!Number.isFinite(scale) || scale <= 1e-4) {
    issues.push({
      code: 'degenerate_transform',
      anchorIds: usable.map((a) => a.id),
      message: 'Fitted scale is invalid.',
      messageZh: '拟合缩放比例无效。',
    });
    return { fit: null, issues };
  }
  const rotationRad = Math.atan2(im, re);
  const cosR = re;
  const sinR = im;
  const tx = meanDx - (cosR * meanSx - sinR * meanSy);
  const ty = meanDy - (sinR * meanSx + cosR * meanSy);

  return {
    fit: { tx, ty, rotationRad, scale },
    issues,
  };
}

/** Measure residual errors on held-out validation anchors (never fit anchors alone). */
export function evaluateValidationAnchors(
  anchors: readonly CalibrationAnchor[],
  fit: CalibrationFitTransform,
  actorFrameHeightPx: number
): AnchorResidual[] {
  const denom = Math.max(1, actorFrameHeightPx);
  return anchors
    .filter((a) => a.role === 'validation' && a.visible)
    .map((a) => {
      const mapped = applySimilarityTransform(fit, a.imagePx);
      const errorPx = Math.hypot(mapped.x - a.canvasPx.x, mapped.y - a.canvasPx.y);
      return {
        anchorId: a.id,
        errorPx,
        frameHeightRatio: errorPx / denom,
      };
    });
}

/** FNV-1a 64-bit hex digest matching crates/voxlet-format fnv1a_64. */
export function fnv1a64Hex(bytes: Uint8Array): string {
  let hash = 0xcbf29ce484222325n;
  const prime = 0x100000001b3n;
  const mask = 0xffffffffffffffffn;
  for (let i = 0; i < bytes.length; i += 1) {
    hash ^= BigInt(bytes[i]);
    hash = (hash * prime) & mask;
  }
  return hash.toString(16).padStart(16, '0');
}
