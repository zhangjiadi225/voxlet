import React, { useEffect, useState } from 'react';
import { COLORS } from '../../../shared';
import {
  applySimilarityTransform,
  canvasToOverlayPoint,
  computeLetterboxBox,
  overlayToCanvasPoint,
} from './math';
import type { CalibrationViewEntry } from './types';

export interface CalibrationOverlayProps {
  containerRef: React.RefObject<HTMLElement | null>;
  view: CalibrationViewEntry | null;
  canvasPixelWidth: number;
  canvasPixelHeight: number;
  onMoveAnchor?: (anchorId: string, canvasPx: { x: number; y: number }) => void;
}

/**
 * Editor-only reference image & anchor overlay rendered as a DOM sibling
 * ABOVE the WebGPU canvas. Never drawn into WebGPU textures, so screenshots,
 * video exports, and QA/approval frames automatically exclude it.
 */
export const CalibrationOverlay: React.FC<CalibrationOverlayProps> = ({
  containerRef,
  view,
  canvasPixelWidth,
  canvasPixelHeight,
  onMoveAnchor,
}) => {
  const [size, setSize] = useState({ w: 1, h: 1 });
  const [draggingId, setDraggingId] = useState<string | null>(null);

  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    const update = () => {
      const rect = el.getBoundingClientRect();
      setSize({ w: Math.max(1, rect.width), h: Math.max(1, rect.height) });
    };
    update();
    if (typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(update);
    ro.observe(el);
    return () => ro.disconnect();
  }, [containerRef]);

  if (!view || !view.visible) return null;

  const box = computeLetterboxBox(
    size.w,
    size.h,
    canvasPixelWidth,
    canvasPixelHeight,
    typeof window !== 'undefined' ? window.devicePixelRatio || 1 : 1
  );

  const scaleX = box.canvasW / Math.max(1, canvasPixelWidth);
  const scaleY = box.canvasH / Math.max(1, canvasPixelHeight);

  const crop = view.reference?.crop;
  const scale = crop && Math.min(canvasPixelWidth / crop.width, canvasPixelHeight / crop.height);
  const fit = view.fit ?? view.framing ?? (crop && scale && {
    tx: canvasPixelWidth / 2 - (crop.x + crop.width / 2) * scale,
    ty: canvasPixelHeight / 2 - (crop.y + crop.height / 2) * scale,
    scale, rotationRad: 0,
  });
  const refTransform = fit
    ? `translate(${box.offsetX + fit.tx * scaleX}px, ${box.offsetY + fit.ty * scaleY}px) rotate(${fit.rotationRad}rad) scale(${fit.scale * scaleX}, ${fit.scale * scaleY})`
    : undefined;

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!draggingId || view.locked || !onMoveAnchor) return;
    const rect = e.currentTarget.getBoundingClientRect();
    const localPt = { x: e.clientX - rect.left, y: e.clientY - rect.top };
    onMoveAnchor(draggingId, overlayToCanvasPoint(localPt, canvasPixelWidth, canvasPixelHeight, box));
  };

  return (
    <div
      data-editor-overlay="calibration"
      onPointerMove={handlePointerMove}
      onPointerUp={() => setDraggingId(null)}
      onPointerLeave={() => setDraggingId(null)}
      style={{
        position: 'absolute',
        inset: 0,
        zIndex: 9,
        pointerEvents: draggingId ? 'auto' : 'none',
        overflow: 'hidden',
      }}
    >
      {view.reference?.previewUrl && crop && !view.reference.missing && (
        <img
          src={view.reference.previewUrl}
          alt={view.reference.name}
          draggable={false}
          style={{
            position: 'absolute',
            top: 0,
            left: 0,
            transformOrigin: '0 0',
            transform: refTransform,
            clipPath: `inset(${crop.y}px ${view.reference.naturalWidth - crop.x - crop.width}px ${view.reference.naturalHeight - crop.y - crop.height}px ${crop.x}px)`,
            maxWidth: 'none', maxHeight: 'none',
            width: view.reference.naturalWidth,
            height: view.reference.naturalHeight,
            opacity: Math.max(0, Math.min(1, view.opacity)),
            pointerEvents: 'none',
            userSelect: 'none',
          }}
        />
      )}

      {view.anchors.map((anchor) => {
        const dst = canvasToOverlayPoint(
          anchor.canvasPx,
          canvasPixelWidth,
          canvasPixelHeight,
          box
        );
        const mapped = view.fit
          ? canvasToOverlayPoint(
              applySimilarityTransform(view.fit, anchor.imagePx),
              canvasPixelWidth,
              canvasPixelHeight,
              box
            )
          : null;
        const color = !anchor.visible
          ? COLORS.textTertiary
          : anchor.role === 'fit'
            ? COLORS.accent
            : COLORS.amber;

        return (
          <React.Fragment key={anchor.id}>
            {mapped && (
              <div
                title={`${anchor.id} (fit)`}
                style={{
                  position: 'absolute',
                  left: mapped.x - 4,
                  top: mapped.y - 4,
                  width: 8,
                  height: 8,
                  borderRadius: '50%',
                  border: `1.5px solid ${color}`,
                  background: 'transparent',
                  pointerEvents: 'none',
                }}
              />
            )}
            <button
              type="button"
              disabled={view.locked || view.role === 'holdout'}
              title={`${anchor.label} (${anchor.role}${anchor.visible ? '' : ', occluded'})`}
              onPointerDown={(e) => {
                if (view.locked) return;
                e.stopPropagation();
                e.currentTarget.setPointerCapture(e.pointerId);
                setDraggingId(anchor.id);
              }}
              style={{
                position: 'absolute',
                left: dst.x - 6,
                top: dst.y - 6,
                width: 12,
                height: 12,
                padding: 0,
                borderRadius: '50%',
                border: '1.5px solid #fff',
                background: color,
                cursor: view.locked ? 'not-allowed' : 'grab',
                pointerEvents: view.locked || view.role === 'holdout' ? 'none' : 'auto',
                touchAction: 'none',
              }}
            />
          </React.Fragment>
        );
      })}
    </div>
  );
};
