// Interactive canvas stage, DPR-exact viewport transforms, pixel picking,
// delta-based deform dragging, and focus loupe for the particle editor.

const MIN_ZOOM = 0.1;
const MAX_ZOOM = 16;
const ZOOM_STEP = 1.25;
const LOUPE_GRID = 11; // Odd pixel grid so there is an exact center pixel box.
const CLICK_SLOP_PX = 4;

function clamp(value, min, max) {
  return Math.max(min, Math.min(max, value));
}

function getBitmapSize(bitmap, meta) {
  if (bitmap) {
    const w = bitmap.naturalWidth || bitmap.width || 0;
    const h = bitmap.naturalHeight || bitmap.height || 0;
    if (w > 0 && h > 0) return [w, h];
  }
  if (meta && Array.isArray(meta.size) && meta.size.length === 2) {
    const w = Number(meta.size[0]) || 0;
    const h = Number(meta.size[1]) || 0;
    if (w > 0 && h > 0) return [w, h];
  }
  return null;
}

function isEditableTarget(target) {
  if (!target || !(target instanceof Element)) return false;
  const tag = target.tagName;
  return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || target.isContentEditable;
}

function parseCoordPair(pair) {
  if (!Array.isArray(pair) || pair.length !== 2) return null;
  const x = Number(pair[0]);
  const y = Number(pair[1]);
  if (!Number.isFinite(x) || !Number.isFinite(y)) return null;
  return [x, y];
}

function validRenderId(value) {
  return typeof value === "number" && Number.isSafeInteger(value) && value > 0
    ? value
    : null;
}

function getVisibleProjection(state) {
  const proj = state?.selection?.projection;
  if (!proj || !proj.visible || proj.occluded_by) return null;
  const xy = parseCoordPair(proj.xy);
  if (!xy) return null;
  const sampleXy = parseCoordPair(proj.sample_xy);
  return {
    x: xy[0],
    y: xy[1],
    sampleX: sampleXy ? sampleXy[0] : null,
    sampleY: sampleXy ? sampleXy[1] : null,
    part: proj.part || "",
  };
}

function sameParticleKey(a, b) {
  if (!a || !b) return false;
  if (a.asset !== b.asset) return false;
  const ea = a.element;
  const eb = b.element;
  if (!ea || !eb || ea.kind !== eb.kind) return false;
  if (ea.kind === "pixel") {
    return ea.x === eb.x && ea.y === eb.y;
  }
  return JSON.stringify(ea) === JSON.stringify(eb);
}

function getActiveLayer(ctx) {
  const key = ctx.state?.selection?.key;
  const layers = ctx.state?.layers;
  if (!key || !Array.isArray(layers)) return null;
  return layers.find((item) => sameParticleKey(item?.key, key)) || null;
}

export function setupStage(ctx) {
  const stageEl = document.getElementById("stage");
  const canvas = document.getElementById("canvas");
  const loupeCanvas = document.getElementById("loupe");
  const pickBtn = document.getElementById("pickTool");
  const moveBtn = document.getElementById("moveTool");
  const panBtn = document.getElementById("panTool");
  const zoomOutBtn = document.getElementById("zoomOut");
  const zoomInBtn = document.getElementById("zoomIn");
  const zoomLabel = document.getElementById("zoomLabel");
  const fitBtn = document.getElementById("fit");
  const transportEl = document.getElementById("transport");
  const toolbarEl = stageEl?.querySelector(".toolbar") || null;
  const zoomEl = stageEl?.querySelector(".zoom") || null;
  const statusEl = document.getElementById("status");

  if (!stageEl || !canvas) return;

  const g = canvas.getContext("2d");
  const loupeCtx = loupeCanvas ? loupeCanvas.getContext("2d") : null;

  // Viewport state in stage CSS pixels.
  let stageW = 0;
  let stageH = 0;
  let dpr = window.devicePixelRatio || 1;
  let scale = 1;
  let offsetX = 0;
  let offsetY = 0;
  let hasFitted = false;
  let userTransformed = false;

  // Interaction state.
  let tool = "pick"; // "pick" | "move" | "pan"
  let spacePanning = false;
  let hoverNative = null; // [x, y] in native pixel coordinates
  let activeDrag = null;
  let pinchState = null;
  const pointers = new Map();
  let rafId = 0;
  // Metadata for the bitmap actually painted on the canvas.
  let drawnFrame = null;

  function effectiveTool(e) {
    if (spacePanning || (e && e.button === 1)) return "pan";
    return tool;
  }

  function snapCss(value) {
    return Math.round(value * dpr) / dpr;
  }

  function syncCanvasSize() {
    const rect = stageEl.getBoundingClientRect();
    const nextDpr = window.devicePixelRatio || 1;
    const nextW = Math.max(1, rect.width);
    const nextH = Math.max(1, rect.height);
    const pixelW = Math.max(1, Math.round(nextW * nextDpr));
    const pixelH = Math.max(1, Math.round(nextH * nextDpr));

    const sizeChanged =
      Math.abs(nextW - stageW) > 0.5 ||
      Math.abs(nextH - stageH) > 0.5 ||
      nextDpr !== dpr;

    stageW = nextW;
    stageH = nextH;
    dpr = nextDpr;

    if (canvas.width !== pixelW || canvas.height !== pixelH) {
      canvas.width = pixelW;
      canvas.height = pixelH;
      // Resizing clears the canvas backing store until the next draw completes.
      drawnFrame = null;
    }

    if (sizeChanged && hasFitted && !userTransformed) {
      fitToStage(false);
    } else if (sizeChanged) {
      offsetX = snapCss(offsetX);
      offsetY = snapCss(offsetY);
    }
  }

  function updateZoomLabel() {
    if (zoomLabel) {
      zoomLabel.textContent = `${Math.round(scale * 100)}%`;
    }
  }

  function updateToolUI() {
    const map = [
      [pickBtn, "pick"],
      [moveBtn, "move"],
      [panBtn, "pan"],
    ];
    for (const [btn, name] of map) {
      if (!btn) continue;
      const active = tool === name;
      btn.classList.toggle("active", active);
      btn.setAttribute("aria-pressed", active ? "true" : "false");
    }
    stageEl.dataset.tool = spacePanning ? "pan" : tool;
    if (spacePanning || tool === "pan") {
      canvas.style.cursor = activeDrag?.mode === "pan" ? "grabbing" : "grab";
    } else if (tool === "move") {
      canvas.style.cursor = activeDrag?.mode === "move" ? "grabbing" : "move";
    } else {
      canvas.style.cursor = "crosshair";
    }
  }

  function setTool(next) {
    if (next !== "pick" && next !== "move" && next !== "pan") return;
    tool = next;
    updateToolUI();
    scheduleDraw();
  }

  function computeOverlayPadding() {
    const isNarrow = stageW < 640;
    const padX = isNarrow ? 12 : 28;
    const minPadY = isNarrow ? 14 : 24;
    const clearance = isNarrow ? 10 : 14;
    const stageRect = stageEl.getBoundingClientRect();

    let padTop = minPadY;
    for (const el of [toolbarEl, statusEl]) {
      if (!el) continue;
      const rect = el.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) continue;
      const occupied = rect.bottom - stageRect.top;
      if (occupied > 0 && occupied < stageRect.height * 0.5) {
        padTop = Math.max(padTop, occupied + clearance);
      }
    }

    let padBottom = minPadY;
    for (const el of [transportEl, zoomEl]) {
      if (!el) continue;
      const rect = el.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) continue;
      const occupied = stageRect.bottom - rect.top;
      if (occupied > 0 && occupied < stageRect.height * 0.65) {
        padBottom = Math.max(padBottom, occupied + clearance);
      }
    }

    return { padX, padTop, padBottom };
  }

  function fitToStage(markAuto = true) {
    const size = getBitmapSize(ctx.bitmap, ctx.meta);
    if (!size || stageW <= 0 || stageH <= 0) return;

    const [imgW, imgH] = size;
    const { padX, padTop, padBottom } = computeOverlayPadding();

    const availW = Math.max(64, stageW - padX * 2);
    const availH = Math.max(64, stageH - padTop - padBottom);

    scale = clamp(Math.min(availW / imgW, availH / imgH), MIN_ZOOM, MAX_ZOOM);
    offsetX = snapCss((stageW - imgW * scale) / 2);
    offsetY = snapCss(padTop + (availH - imgH * scale) / 2);
    hasFitted = true;
    if (markAuto) userTransformed = false;

    updateZoomLabel();
    scheduleDraw();
  }

  function zoomAt(factor, anchorX, anchorY) {
    const nextScale = clamp(scale * factor, MIN_ZOOM, MAX_ZOOM);
    if (Math.abs(nextScale - scale) < 1e-6) return;
    const nativeX = (anchorX - offsetX) / scale;
    const nativeY = (anchorY - offsetY) / scale;
    scale = nextScale;
    offsetX = snapCss(anchorX - nativeX * scale);
    offsetY = snapCss(anchorY - nativeY * scale);
    userTransformed = true;
    updateZoomLabel();
    scheduleDraw();
  }

  function getImageDrawRect(size) {
    if (!size) return null;
    const [imgW, imgH] = size;
    return {
      imgW,
      imgH,
      dx: Math.round(offsetX * dpr),
      dy: Math.round(offsetY * dpr),
      dw: Math.max(1, Math.round(imgW * scale * dpr)),
      dh: Math.max(1, Math.round(imgH * scale * dpr)),
    };
  }

  function clientToStage(clientX, clientY) {
    const rect = canvas.getBoundingClientRect();
    return [clientX - rect.left, clientY - rect.top];
  }

  function clientToCanvasPixel(clientX, clientY) {
    const rect = canvas.getBoundingClientRect();
    const scaleX = rect.width > 0 ? canvas.width / rect.width : dpr;
    const scaleY = rect.height > 0 ? canvas.height / rect.height : dpr;
    return [(clientX - rect.left) * scaleX, (clientY - rect.top) * scaleY];
  }

  function clientToNative(clientX, clientY) {
    const size = getBitmapSize(ctx.bitmap, ctx.meta);
    const drawRect = getImageDrawRect(size);
    if (drawRect) {
      const [px, py] = clientToCanvasPixel(clientX, clientY);
      return [
        ((px - drawRect.dx) / drawRect.dw) * drawRect.imgW,
        ((py - drawRect.dy) / drawRect.dh) * drawRect.imgH,
      ];
    }
    const [sx, sy] = clientToStage(clientX, clientY);
    return stageToNative(sx, sy);
  }

  function stageToNative(sx, sy) {
    return [(sx - offsetX) / scale, (sy - offsetY) / scale];
  }

  function nativeToStage(nx, ny) {
    const size = getBitmapSize(ctx.bitmap, ctx.meta);
    const drawRect = getImageDrawRect(size);
    if (drawRect && dpr > 0) {
      return [
        (drawRect.dx + (nx / drawRect.imgW) * drawRect.dw) / dpr,
        (drawRect.dy + (ny / drawRect.imgH) * drawRect.dh) / dpr,
      ];
    }
    return [offsetX + nx * scale, offsetY + ny * scale];
  }

  function isMoveDragValid(drag) {
    if (!drag || drag.mode !== "move") return false;
    const currentKey = ctx.state?.selection?.key;
    const currentBase = ctx.state?.base ?? null;
    return sameParticleKey(drag.key, currentKey) && drag.base === currentBase;
  }

  function cancelActiveDrag(reason = "") {
    if (!activeDrag) return;
    const pointerId = activeDrag.pointerId;
    activeDrag = null;
    stageEl.classList.remove("dragging");
    if (pointerId != null && canvas.hasPointerCapture(pointerId)) {
      canvas.releasePointerCapture(pointerId);
    }
    updateToolUI();
    if (reason) {
      ctx.note(reason, true);
    }
    scheduleDraw();
  }

  function drawLoupe() {
    if (!loupeCanvas || !loupeCtx) return;
    const rect = loupeCanvas.getBoundingClientRect();
    const cssW = Math.max(1, Math.round(rect.width) || 80);
    const cssH = Math.max(1, Math.round(rect.height) || 80);
    const lDpr = window.devicePixelRatio || 1;
    const pxW = Math.max(1, Math.round(cssW * lDpr));
    const pxH = Math.max(1, Math.round(cssH * lDpr));

    if (loupeCanvas.width !== pxW || loupeCanvas.height !== pxH) {
      loupeCanvas.width = pxW;
      loupeCanvas.height = pxH;
    }

    loupeCtx.setTransform(1, 0, 0, 1, 0, 0);
    loupeCtx.clearRect(0, 0, pxW, pxH);
    loupeCtx.fillStyle = "#e9f3fc";
    loupeCtx.fillRect(0, 0, pxW, pxH);

    const bmp = ctx.bitmap;
    const size = getBitmapSize(bmp, ctx.meta);
    const proj = getVisibleProjection(ctx.state);

    let focus = null;
    if (hoverNative) {
      focus = hoverNative;
    } else if (proj) {
      // Prefer identity-verified integer sample_xy for loupe center; fall back to continuous xy.
      focus =
        proj.sampleX !== null && proj.sampleY !== null
          ? [proj.sampleX, proj.sampleY]
          : [proj.x, proj.y];
    }

    const half = Math.floor(LOUPE_GRID / 2);
    const cellW = pxW / LOUPE_GRID;
    const cellH = pxH / LOUPE_GRID;

    // Subtle checkerboard backdrop for transparent/out-of-bounds pixels.
    loupeCtx.fillStyle = "#ddeaf7";
    for (let gy = 0; gy < LOUPE_GRID; gy++) {
      for (let gx = 0; gx < LOUPE_GRID; gx++) {
        if ((gx + gy) % 2 === 1) {
          loupeCtx.fillRect(
            Math.floor(gx * cellW),
            Math.floor(gy * cellH),
            Math.ceil(cellW),
            Math.ceil(cellH)
          );
        }
      }
    }

    if (bmp && size && focus) {
      const [imgW, imgH] = size;
      const cx = Math.floor(focus[0]);
      const cy = Math.floor(focus[1]);
      const srcX = cx - half;
      const srcY = cy - half;

      // Clamp source crop to bitmap bounds and map to corresponding destination cells.
      const clipX0 = Math.max(0, srcX);
      const clipY0 = Math.max(0, srcY);
      const clipX1 = Math.min(imgW, srcX + LOUPE_GRID);
      const clipY1 = Math.min(imgH, srcY + LOUPE_GRID);

      if (clipX1 > clipX0 && clipY1 > clipY0) {
        loupeCtx.imageSmoothingEnabled = false;
        loupeCtx.drawImage(
          bmp,
          clipX0,
          clipY0,
          clipX1 - clipX0,
          clipY1 - clipY0,
          (clipX0 - srcX) * cellW,
          (clipY0 - srcY) * cellH,
          (clipX1 - clipX0) * cellW,
          (clipY1 - clipY0) * cellH
        );
      }
    }

    // Subtle pixel grid lines.
    loupeCtx.strokeStyle = "rgba(21, 42, 69, 0.12)";
    loupeCtx.lineWidth = Math.max(1, Math.round(lDpr * 0.5));
    loupeCtx.beginPath();
    for (let i = 1; i < LOUPE_GRID; i++) {
      const x = Math.round(i * cellW) + 0.5;
      const y = Math.round(i * cellH) + 0.5;
      loupeCtx.moveTo(x, 0);
      loupeCtx.lineTo(x, pxH);
      loupeCtx.moveTo(0, y);
      loupeCtx.lineTo(pxW, y);
    }
    loupeCtx.stroke();

    // High-contrast center pixel focus box (skip when occluded or unfocused).
    if (focus) {
      const boxX = Math.round(half * cellW);
      const boxY = Math.round(half * cellH);
      const boxW = Math.round((half + 1) * cellW) - boxX;
      const boxH = Math.round((half + 1) * cellH) - boxY;

      loupeCtx.strokeStyle = "#ffffff";
      loupeCtx.lineWidth = Math.max(2, Math.round(2 * lDpr));
      loupeCtx.strokeRect(boxX + 0.5, boxY + 0.5, boxW - 1, boxH - 1);

      loupeCtx.strokeStyle = "#2b64a6";
      loupeCtx.lineWidth = Math.max(1, Math.round(1.25 * lDpr));
      loupeCtx.strokeRect(boxX + 0.5, boxY + 0.5, boxW - 1, boxH - 1);
    }
  }

  function draw() {
    rafId = 0;
    syncCanvasSize();

    const pixelW = canvas.width;
    const pixelH = canvas.height;
    g.setTransform(1, 0, 0, 1, 0, 0);
    g.clearRect(0, 0, pixelW, pixelH);

    const bmp = ctx.bitmap;
    const bmpRenderId = validRenderId(ctx.bitmapRenderId);
    const size = getBitmapSize(bmp, ctx.meta);

    drawnFrame = null;
    if (bmp && size) {
      const drawRect = getImageDrawRect(size);
      const { dx, dy, dw, dh } = drawRect;

      // Crisp nearest-neighbor when zoomed in, smooth downsampling when zoomed out.
      const crisp = scale * dpr >= 2;
      g.imageSmoothingEnabled = !crisp;
      if (!crisp) {
        g.imageSmoothingQuality = "high";
      }
      g.drawImage(bmp, dx, dy, dw, dh);
      drawnFrame = {
        renderId: bmpRenderId,
        drawRect,
      };
    }

    // Draw vector overlays in CSS pixel coordinates scaled by DPR.
    g.setTransform(dpr, 0, 0, dpr, 0, 0);

    const proj = getVisibleProjection(ctx.state);
    const activeLayer = getActiveLayer(ctx);

    // Only draw tracking point when the selected particle is visible and not occluded.
    if (proj) {
      const [sx, sy] = nativeToStage(proj.x + 0.5, proj.y + 0.5);

      // Show influence radius when a layer exists or when using the deform tool.
      const radiusNative =
        activeDrag?.mode === "move"
          ? activeDrag.radius
          : activeLayer?.radius ?? (tool === "move" ? 90 : 0);
      if (radiusNative > 0) {
        const radiusStage = radiusNative * scale;
        g.save();
        g.beginPath();
        g.arc(sx, sy, radiusStage, 0, Math.PI * 2);
        g.strokeStyle = "rgba(43, 100, 166, 0.45)";
        g.lineWidth = 1.25;
        g.setLineDash([5, 4]);
        g.stroke();
        g.restore();
      }

      // Live deform drag preview vector and target ring.
      if (activeDrag && activeDrag.mode === "move") {
        const [tx, ty] = nativeToStage(
          proj.x + 0.5 + activeDrag.deltaNative[0],
          proj.y + 0.5 + activeDrag.deltaNative[1]
        );

        g.save();
        g.beginPath();
        g.moveTo(sx, sy);
        g.lineTo(tx, ty);
        g.strokeStyle = "#ffffff";
        g.lineWidth = 3;
        g.stroke();

        g.beginPath();
        g.moveTo(sx, sy);
        g.lineTo(tx, ty);
        g.strokeStyle = "#2b64a6";
        g.lineWidth = 1.5;
        g.stroke();

        // Target preview ring.
        g.beginPath();
        g.arc(tx, ty, 6, 0, Math.PI * 2);
        g.fillStyle = "rgba(43, 100, 166, 0.22)";
        g.fill();
        g.strokeStyle = "#ffffff";
        g.lineWidth = 2.5;
        g.stroke();
        g.strokeStyle = "#2b64a6";
        g.lineWidth = 1.5;
        g.stroke();

        // Compact numeric delta pill.
        const label = `dx ${Math.round(activeDrag.targetOffset[0])}, dy ${Math.round(
          activeDrag.targetOffset[1]
        )}`;
        g.font = "600 11px -apple-system, BlinkMacSystemFont, system-ui, sans-serif";
        const textW = g.measureText(label).width;
        const pillX = clamp(tx + 12, 8, Math.max(8, stageW - textW - 22));
        const pillY = clamp(ty - 24, 8, Math.max(8, stageH - 26));
        g.fillStyle = "rgba(21, 42, 69, 0.86)";
        g.beginPath();
        g.roundRect(pillX, pillY, textW + 12, 20, 4);
        g.fill();
        g.fillStyle = "#ffffff";
        g.fillText(label, pillX + 6, pillY + 14);
        g.restore();
      }

      // Crisp tracking point marker at projected position.
      g.save();
      g.beginPath();
      g.arc(sx, sy, 6, 0, Math.PI * 2);
      g.strokeStyle = "#ffffff";
      g.lineWidth = 3;
      g.stroke();
      g.strokeStyle = "#2b64a6";
      g.lineWidth = 1.5;
      g.stroke();

      g.beginPath();
      g.arc(sx, sy, 2, 0, Math.PI * 2);
      g.fillStyle = "#2b64a6";
      g.fill();
      g.restore();
    }

    drawLoupe();
  }

  function scheduleDraw() {
    if (!rafId) {
      rafId = requestAnimationFrame(draw);
    }
  }

  function startPinch() {
    const pts = Array.from(pointers.values());
    if (pts.length < 2) return;
    activeDrag = null;
    stageEl.classList.remove("dragging");

    const [p1, p2] = pts;
    const dist = Math.hypot(p2.x - p1.x, p2.y - p1.y);
    const midX = (p1.x + p2.x) / 2;
    const midY = (p1.y + p2.y) / 2;
    pinchState = {
      startDist: Math.max(1, dist),
      startScale: scale,
      anchorNative: stageToNative(midX, midY),
    };
  }

  function updatePinch() {
    if (!pinchState) return;
    const pts = Array.from(pointers.values());
    if (pts.length < 2) return;
    const [p1, p2] = pts;
    const dist = Math.hypot(p2.x - p1.x, p2.y - p1.y);
    const midX = (p1.x + p2.x) / 2;
    const midY = (p1.y + p2.y) / 2;

    scale = clamp(pinchState.startScale * (dist / pinchState.startDist), MIN_ZOOM, MAX_ZOOM);
    offsetX = snapCss(midX - pinchState.anchorNative[0] * scale);
    offsetY = snapCss(midY - pinchState.anchorNative[1] * scale);
    userTransformed = true;
    updateZoomLabel();
    scheduleDraw();
  }

  function onPointerDown(e) {
    if (e.button !== 0 && e.button !== 1) return;
    const [sx, sy] = clientToStage(e.clientX, e.clientY);
    pointers.set(e.pointerId, { x: sx, y: sy });

    if (pointers.size >= 2) {
      startPinch();
      return;
    }

    const mode = effectiveTool(e);
    const [nx, ny] = clientToNative(e.clientX, e.clientY);
    hoverNative = [nx, ny];

    if (mode === "pan") {
      activeDrag = {
        mode: "pan",
        pointerId: e.pointerId,
        startStage: [sx, sy],
        startOffset: [offsetX, offsetY],
      };
      stageEl.classList.add("dragging");
      canvas.setPointerCapture(e.pointerId);
      updateToolUI();
      return;
    }

    if (mode === "move") {
      const layer = ctx.getLayer();
      if (!layer) {
        ctx.note("请先点选一个粒子后再拖形", true);
        return;
      }
      const radius = clamp(Number(layer.radius) || 90, 12, 400);
      const baseOffset = layer.shape?.offset
        ? [Number(layer.shape.offset[0]) || 0, Number(layer.shape.offset[1]) || 0]
        : [0, 0];
      const baseScale = layer.shape?.scale
        ? [Number(layer.shape.scale[0]) || 1, Number(layer.shape.scale[1]) || 1]
        : [1, 1];
      const baseAngle = Number(layer.shape?.angle) || 0;
      const ampX = Math.abs(Number(layer.motion?.amplitude?.[0]) || 0);
      const ampY = Math.abs(Number(layer.motion?.amplitude?.[1]) || 0);
      const maxX = Math.max(0, radius * 0.35 - ampX);
      const maxY = Math.max(0, radius * 0.35 - ampY);

      activeDrag = {
        mode: "move",
        pointerId: e.pointerId,
        key: layer.key,
        base: ctx.state?.base ?? null,
        startNative: [nx, ny],
        layer,
        radius,
        baseOffset,
        baseScale,
        baseAngle,
        maxOffset: [maxX, maxY],
        deltaNative: [0, 0],
        targetOffset: [baseOffset[0], baseOffset[1]],
        moved: false,
      };
      stageEl.classList.add("dragging");
      canvas.setPointerCapture(e.pointerId);
      updateToolUI();
      scheduleDraw();
      return;
    }

    // Pick tool: capture the painted frame id and native pixel at pointerdown,
    // then wait for pointerup to confirm a click without drag.
    let pickXy = null;
    let pickOutOfBounds = false;
    const pickRenderId = drawnFrame ? drawnFrame.renderId : null;
    if (drawnFrame) {
      const [pxCanvas, pyCanvas] = clientToCanvasPixel(e.clientX, e.clientY);
      const { dx, dy, dw, dh, imgW, imgH } = drawnFrame.drawRect;
      const pickNx = ((pxCanvas - dx) / dw) * imgW;
      const pickNy = ((pyCanvas - dy) / dh) * imgH;
      const px = Math.floor(pickNx);
      const py = Math.floor(pickNy);
      if (px >= 0 && py >= 0 && px < imgW && py < imgH) {
        pickXy = [px, py];
      } else {
        pickOutOfBounds = true;
      }
    }
    activeDrag = {
      mode: "pick",
      pointerId: e.pointerId,
      startStage: [sx, sy],
      renderId: pickRenderId,
      xy: pickXy,
      outOfBounds: pickOutOfBounds,
      moved: false,
    };
    canvas.setPointerCapture(e.pointerId);
  }

  function onPointerMove(e) {
    const [sx, sy] = clientToStage(e.clientX, e.clientY);
    if (pointers.has(e.pointerId)) {
      pointers.set(e.pointerId, { x: sx, y: sy });
    }

    if (pinchState && pointers.size >= 2) {
      updatePinch();
      return;
    }

    const [nx, ny] = clientToNative(e.clientX, e.clientY);
    hoverNative = [nx, ny];

    if (!activeDrag || activeDrag.pointerId !== e.pointerId) {
      scheduleDraw();
      return;
    }

    if (activeDrag.mode === "pan") {
      offsetX = snapCss(activeDrag.startOffset[0] + (sx - activeDrag.startStage[0]));
      offsetY = snapCss(activeDrag.startOffset[1] + (sy - activeDrag.startStage[1]));
      userTransformed = true;
      scheduleDraw();
      return;
    }

    if (activeDrag.mode === "move") {
      if (!isMoveDragValid(activeDrag)) {
        cancelActiveDrag("选中粒子或编辑版本已变化，已取消本次拖形");
        return;
      }
      const rawDx = nx - activeDrag.startNative[0];
      const rawDy = ny - activeDrag.startNative[1];
      const [maxX, maxY] = activeDrag.maxOffset;
      const nextX = clamp(activeDrag.baseOffset[0] + rawDx, -maxX, maxX);
      const nextY = clamp(activeDrag.baseOffset[1] + rawDy, -maxY, maxY);

      // Snap to integer pixels when range allows, staying strictly within limits.
      const snappedX =
        maxX >= 1 ? clamp(Math.round(nextX), -Math.floor(maxX), Math.floor(maxX)) : nextX;
      const snappedY =
        maxY >= 1 ? clamp(Math.round(nextY), -Math.floor(maxY), Math.floor(maxY)) : nextY;

      activeDrag.targetOffset = [snappedX, snappedY];
      activeDrag.deltaNative = [
        snappedX - activeDrag.baseOffset[0],
        snappedY - activeDrag.baseOffset[1],
      ];
      activeDrag.moved =
        Math.abs(activeDrag.deltaNative[0]) > 1e-3 ||
        Math.abs(activeDrag.deltaNative[1]) > 1e-3;
      scheduleDraw();
      return;
    }

    if (activeDrag.mode === "pick") {
      const dist = Math.hypot(sx - activeDrag.startStage[0], sy - activeDrag.startStage[1]);
      if (dist > CLICK_SLOP_PX) {
        activeDrag.moved = true;
      }
      scheduleDraw();
    }
  }

  function finishPointer(e, cancelled) {
    pointers.delete(e.pointerId);
    if (pointers.size < 2) {
      pinchState = null;
    }

    if (!activeDrag || activeDrag.pointerId !== e.pointerId) return;
    const drag = activeDrag;
    activeDrag = null;
    stageEl.classList.remove("dragging");

    if (canvas.hasPointerCapture(e.pointerId)) {
      canvas.releasePointerCapture(e.pointerId);
    }
    updateToolUI();

    if (cancelled) {
      scheduleDraw();
      return;
    }

    if (drag.mode === "pick" && !drag.moved) {
      if (drag.outOfBounds) {
        scheduleDraw();
        return;
      }
      if (!drag.renderId || !drag.xy) {
        ctx.note("当前画面缺少有效帧标识，无法点选粒子，请等待刷新后重试", true);
        scheduleDraw();
        return;
      }
      ctx
        .send({ op: "pick_frame", xy: drag.xy, render_id: drag.renderId }, false)
        .catch(() => {});
    } else if (drag.mode === "move" && drag.moved) {
      if (!isMoveDragValid(drag)) {
        ctx.note("选中粒子或编辑版本已变化，已取消本次拖形", true);
        scheduleDraw();
        return;
      }
      // Commit deform offset once on pointerup to keep undo history clean.
      const nextLayer = {
        ...drag.layer,
        key: drag.key,
        radius: drag.radius,
        shape: {
          offset: [drag.targetOffset[0], drag.targetOffset[1]],
          scale: drag.baseScale,
          angle: drag.baseAngle,
        },
      };
      Promise.resolve(ctx.applyLayer(nextLayer)).catch(() => {});
    }

    scheduleDraw();
  }

  function onPointerLeave() {
    hoverNative = null;
    scheduleDraw();
  }

  function onWheel(e) {
    e.preventDefault();
    const [sx, sy] = clientToStage(e.clientX, e.clientY);
    const factor = e.deltaY < 0 ? ZOOM_STEP : 1 / ZOOM_STEP;
    zoomAt(factor, sx, sy);
  }

  function onKeyDown(e) {
    if (isEditableTarget(e.target)) return;
    if (e.code === "Space" && !spacePanning) {
      e.preventDefault();
      spacePanning = true;
      updateToolUI();
    } else if (e.key === "1") {
      setTool("pick");
    } else if (e.key === "2") {
      setTool("move");
    } else if (e.key === "3") {
      setTool("pan");
    } else if (e.key === "+" || e.key === "=") {
      zoomAt(ZOOM_STEP, stageW / 2, stageH / 2);
    } else if (e.key === "-") {
      zoomAt(1 / ZOOM_STEP, stageW / 2, stageH / 2);
    } else if (e.key === "0") {
      fitToStage(true);
    }
  }

  function onKeyUp(e) {
    if (e.code === "Space" && spacePanning) {
      spacePanning = false;
      updateToolUI();
    }
  }

  // Bind toolbar and zoom buttons.
  pickBtn?.addEventListener("click", () => setTool("pick"));
  moveBtn?.addEventListener("click", () => setTool("move"));
  panBtn?.addEventListener("click", () => setTool("pan"));
  zoomInBtn?.addEventListener("click", () => zoomAt(ZOOM_STEP, stageW / 2, stageH / 2));
  zoomOutBtn?.addEventListener("click", () => zoomAt(1 / ZOOM_STEP, stageW / 2, stageH / 2));
  fitBtn?.addEventListener("click", () => fitToStage(true));

  // Bind canvas pointer and wheel events.
  canvas.addEventListener("pointerdown", onPointerDown);
  canvas.addEventListener("pointermove", onPointerMove);
  canvas.addEventListener("pointerup", (e) => finishPointer(e, false));
  canvas.addEventListener("pointercancel", (e) => finishPointer(e, true));
  canvas.addEventListener("pointerleave", onPointerLeave);
  canvas.addEventListener("wheel", onWheel, { passive: false });

  window.addEventListener("keydown", onKeyDown);
  window.addEventListener("keyup", onKeyUp);
  window.addEventListener("resize", () => {
    syncCanvasSize();
    scheduleDraw();
  });

  if (typeof ResizeObserver === "function") {
    const observer = new ResizeObserver(() => {
      syncCanvasSize();
      if (hasFitted && !userTransformed) {
        fitToStage(false);
      } else {
        scheduleDraw();
      }
    });
    observer.observe(stageEl);
    if (transportEl) observer.observe(transportEl);
    if (toolbarEl) observer.observe(toolbarEl);
    if (zoomEl) observer.observe(zoomEl);
  }

  ctx.onUpdate(() => {
    if (activeDrag?.mode === "move" && !isMoveDragValid(activeDrag)) {
      cancelActiveDrag("选中粒子或编辑版本已变化，已取消本次拖形");
    }
    syncCanvasSize();
    if (!hasFitted && getBitmapSize(ctx.bitmap, ctx.meta)) {
      fitToStage(true);
      return;
    }
    scheduleDraw();
  });

  updateToolUI();
  syncCanvasSize();
  updateZoomLabel();
  scheduleDraw();
}
