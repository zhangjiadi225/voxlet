// Particle inspector panel: selection, color, shape, motion, and edited layer stack.

const DEFAULT_RADIUS = 90;
const MIN_RADIUS = 12;
const MAX_RADIUS = 400;
const MAX_DISP_RATIO = 0.35;
const LIVE_DEBOUNCE_MS = 280;

// Generic illustration/anatomy part-name hints (domain-agnostic).
const PART_LABELS = {
  head: "头部",
  face: "脸部",
  hair: "头发",
  bangs: "刘海",
  ahoge: "呆毛",
  eye: "眼睛",
  eyes: "双眼",
  pupil: "瞳孔",
  iris: "虹膜",
  brow: "眉毛",
  brows: "眉毛",
  eyebrow: "眉毛",
  lash: "睫毛",
  nose: "鼻子",
  mouth: "嘴巴",
  lip: "嘴唇",
  cheek: "脸颊",
  blush: "腮红",
  ear: "耳朵",
  ears: "耳朵",
  neck: "颈部",
  body: "身体",
  torso: "躯干",
  chest: "胸部",
  arm: "手臂",
  hand: "手部",
  leg: "腿部",
  foot: "脚部",
  tail: "尾巴",
  fin: "鳍",
  wing: "翅膀",
  cloth: "服饰",
  clothes: "服饰",
  dress: "连衣裙",
  shirt: "上衣",
  skirt: "裙子",
  sleeve: "袖子",
  collar: "衣领",
  scarf: "围巾",
  ribbon: "丝带",
  bow: "蝴蝶结",
  clip: "发夹",
  hairpin: "发卡",
  hat: "帽子",
  shoe: "鞋子",
  accessory: "配饰",
  prop: "道具",
  shadow: "阴影",
  outline: "轮廓",
  bg: "背景",
  background: "背景",
};

const SIDE_PREFIXES = {
  l: "左",
  left: "左",
  r: "右",
  right: "右",
  back: "后",
  front: "前",
  top: "上",
  bottom: "下",
  upper: "上",
  lower: "下",
};

function formatPartLabel(rawKey) {
  const tokens = String(rawKey)
    .toLowerCase()
    .split(/[_\-\s]+/)
    .filter(Boolean);
  if (tokens.length === 0) return rawKey;

  let side = "";
  const rest = [];
  for (const token of tokens) {
    if (!side && SIDE_PREFIXES[token]) {
      side = SIDE_PREFIXES[token];
    } else {
      rest.push(token);
    }
  }

  const joined = rest.join("_");
  let base = PART_LABELS[joined];
  if (!base && rest.length > 0) {
    const mapped = rest.map((t) => PART_LABELS[t]).filter(Boolean);
    if (mapped.length > 0) base = mapped.join("");
  }

  if (base) {
    return `${side}${base} (${rawKey})`;
  }
  return rawKey;
}

function keyId(key) {
  if (!key || !key.element) return "";
  const kind = key.element.kind || "pixel";
  // Use patch and point_id for future surface keys to avoid undefined collisions.
  if (kind === "surface") {
    return `${key.asset || ""}:surface:${key.element.patch ?? ""},${key.element.point_id ?? ""}`;
  }
  return `${key.asset || ""}:${kind}:${key.element.x},${key.element.y}`;
}

function clamp(value, min, max) {
  return Math.min(max, Math.max(min, value));
}

function rgbToHex(rgb) {
  const [r = 255, g = 255, b = 255] = rgb || [];
  const toHex = (n) => clamp(Math.round(n), 0, 255).toString(16).padStart(2, "0");
  return `#${toHex(r)}${toHex(g)}${toHex(b)}`;
}

function hexToRgb(hex) {
  const clean = String(hex || "").replace(/^#/, "");
  if (clean.length !== 6) return [255, 255, 255];
  const r = parseInt(clean.slice(0, 2), 16);
  const g = parseInt(clean.slice(2, 4), 16);
  const b = parseInt(clean.slice(4, 6), 16);
  if (Number.isNaN(r) || Number.isNaN(g) || Number.isNaN(b)) {
    return [255, 255, 255];
  }
  return [r, g, b];
}

function formatNumber(num, maxDecimals = 2) {
  if (!Number.isFinite(num)) return "0";
  if (Math.abs(num - Math.round(num)) < 1e-6) {
    return String(Math.round(num));
  }
  return String(Number(num.toFixed(maxDecimals)));
}

function formatRangeValue(id, value) {
  const num = Number(value);
  switch (id) {
    case "mix":
      return `${formatNumber(num * 100, 1)}%`;
    case "radius":
    case "dx":
    case "dy":
    case "ax":
    case "ay":
      return `${formatNumber(num, 2)} px`;
    case "sx":
    case "sy":
      return `${num.toFixed(2)}×`;
    case "angle":
    case "phase":
      return `${formatNumber(num, 2)}°`;
    case "hz":
      return `${num.toFixed(2)} Hz`;
    default:
      return String(value);
  }
}

function canonicalLayerSignature(layer) {
  if (!layer || !layer.key) return "";
  return JSON.stringify({
    key: keyId(layer.key),
    radius: Number(layer.radius),
    color: layer.color
      ? {
          rgb: [
            Number(layer.color.rgb?.[0] ?? 0),
            Number(layer.color.rgb?.[1] ?? 0),
            Number(layer.color.rgb?.[2] ?? 0),
          ],
          scope: layer.color.scope || "point",
          mix: Number(layer.color.mix),
          tint: Boolean(layer.color.tint),
        }
      : null,
    shape: layer.shape
      ? {
          offset: [
            Number(layer.shape.offset?.[0] ?? 0),
            Number(layer.shape.offset?.[1] ?? 0),
          ],
          scale: [
            Number(layer.shape.scale?.[0] ?? 1),
            Number(layer.shape.scale?.[1] ?? 1),
          ],
          angle: Number(layer.shape.angle ?? 0),
        }
      : null,
    motion: layer.motion
      ? {
          amplitude: [
            Number(layer.motion.amplitude?.[0] ?? 0),
            Number(layer.motion.amplitude?.[1] ?? 0),
          ],
          hz: Number(layer.motion.hz),
          phase: Number(layer.motion.phase ?? 0),
          kind: layer.motion.kind || "sine",
          channel: layer.motion.channel ?? null,
        }
      : null,
  });
}

const SLIDER_DEFAULTS = {
  mix: "1",
  radius: String(DEFAULT_RADIUS),
  dx: "0",
  dy: "0",
  sx: "1",
  sy: "1",
  angle: "0",
  ax: "0",
  ay: "0",
  hz: "0.6",
  phase: "0",
};

export function setupInspector(ctx) {
  const byId = (id) => document.getElementById(id);

  const els = {
    part: byId("part"),
    key: byId("key"),
    find: byId("find"),
    identity: byId("identity"),
    visibility: byId("visibility"),

    color: byId("color"),
    scope: byId("scope"),
    mix: byId("mix"),
    tint: byId("tint"),
    colorOn: byId("colorOn"),

    radius: byId("radius"),
    dx: byId("dx"),
    dy: byId("dy"),
    sx: byId("sx"),
    sy: byId("sy"),
    angle: byId("angle"),
    shapeOn: byId("shapeOn"),

    motionOn: byId("motionOn"),
    ax: byId("ax"),
    ay: byId("ay"),
    hz: byId("hz"),
    phase: byId("phase"),
    wave: byId("wave"),
    channel: byId("channel"),

    remove: byId("remove"),
    layers: byId("layers"),
  };

  const rangeIds = ["mix", "radius", "dx", "dy", "sx", "sy", "angle", "ax", "ay", "hz", "phase"];
  const outputs = {};
  for (const id of rangeIds) {
    outputs[id] = byId(`${id}Value`);
  }

  const swatches = Array.from(document.querySelectorAll("[data-color]"));
  const inspectorSource = Symbol("inspector");

  let lastSyncedKey = null;
  let lastSyncedBase = null;
  let lastMetaRef = null;
  let lastLayersBase = null;
  let lastLayersKey = null;
  let isPointerEditing = false;
  let pendingApply = null;
  let editGeneration = 0;
  const inFlightEdits = [];
  let lastSentSignature = "";
  let tintTouchedByUser = false;
  let syncedLayer = null;
  const dirtyFields = new Set();

  function updateOutput(id, overrideValue = undefined) {
    const input = els[id];
    const out = outputs[id];
    if (input && out) {
      out.textContent = formatRangeValue(
        id,
        overrideValue !== undefined ? overrideValue : input.value,
      );
    }
  }

  function updateAllOutputs() {
    for (const id of rangeIds) {
      updateOutput(id);
    }
  }

  function findPartNameForKey(key) {
    const parts = ctx.meta?.parts;
    if (!parts || !key) return "";
    const target = keyId(key);
    for (const [name, pKey] of Object.entries(parts)) {
      if (keyId(pKey) === target) return name;
    }
    return "";
  }

  function resolveSelectionPartName(selection) {
    const projPart = selection?.projection?.part;
    if (typeof projPart === "string" && projPart.length > 0) {
      return projPart;
    }
    return findPartNameForKey(selection?.key);
  }

  function findExistingLayer(key) {
    const layers = ctx.state?.layers;
    if (!Array.isArray(layers) || !key) return null;
    const target = keyId(key);
    return layers.find((l) => keyId(l.key) === target) || null;
  }

  // Preserve exact saved numeric values for untouched fields so editing one
  // feature never silently rounds or snaps another feature's non-integer value.
  function readNumeric(id, savedValue, fallback, min, max, roundIfDirty = false) {
    if (!dirtyFields.has(id) && typeof savedValue === "number" && Number.isFinite(savedValue)) {
      return clamp(savedValue, min, max);
    }
    const raw = Number(els[id]?.value ?? fallback);
    const val = roundIfDirty ? Math.round(raw) : raw;
    return clamp(Number.isFinite(val) ? val : fallback, min, max);
  }

  function setControlsEnabled(enabled) {
    const interactive = [
      els.color,
      els.scope,
      els.mix,
      els.tint,
      els.colorOn,
      els.radius,
      els.dx,
      els.dy,
      els.sx,
      els.sy,
      els.angle,
      els.shapeOn,
      els.motionOn,
      els.ax,
      els.ay,
      els.hz,
      els.phase,
      els.wave,
      els.channel,
    ];
    for (const el of interactive) {
      if (el) el.disabled = !enabled;
    }
    for (const sw of swatches) {
      sw.disabled = !enabled;
    }
  }

  // Enforce |offset[axis]| + |amplitude[axis]| <= radius * 0.35 per axis.
  function convergeDisplacement(prioritySource) {
    const radius = readNumeric("radius", syncedLayer?.radius, DEFAULT_RADIUS, MIN_RADIUS, MAX_RADIUS);
    const maxSum = radius * MAX_DISP_RATIO;
    const shapeActive = Boolean(els.shapeOn?.checked);
    const motionActive = Boolean(els.motionOn?.checked);

    let dx = shapeActive
      ? readNumeric("dx", syncedLayer?.shape?.offset?.[0], 0, -140, 140, true)
      : 0;
    let dy = shapeActive
      ? readNumeric("dy", syncedLayer?.shape?.offset?.[1], 0, -140, 140, true)
      : 0;
    let ax = motionActive
      ? readNumeric("ax", syncedLayer?.motion?.amplitude?.[0], 0, -140, 140, true)
      : 0;
    let ay = motionActive
      ? readNumeric("ay", syncedLayer?.motion?.amplitude?.[1], 0, -140, 140, true)
      : 0;

    let adjustedX = false;
    let adjustedY = false;

    const clampAxis = (off, amp, preferOff) => {
      const sum = Math.abs(off) + Math.abs(amp);
      if (sum <= maxSum + 1e-6) return [off, amp, false];
      const intCap = Math.floor(maxSum);
      if (preferOff === "shape") {
        const nextOff = clamp(off, -intCap, intCap);
        const rem = Math.max(0, maxSum - Math.abs(nextOff));
        const nextAmp = clamp(amp, -Math.floor(rem), Math.floor(rem));
        return [nextOff, nextAmp, true];
      }
      if (preferOff === "motion") {
        const nextAmp = clamp(amp, -intCap, intCap);
        const rem = Math.max(0, maxSum - Math.abs(nextAmp));
        const nextOff = clamp(off, -Math.floor(rem), Math.floor(rem));
        return [nextOff, nextAmp, true];
      }
      // Radius shrink: scale both proportionally so they fit within maxSum.
      const ratio = sum > 0 ? maxSum / sum : 0;
      const nextOff = Math.trunc(off * ratio);
      const nextAmp = Math.trunc(amp * ratio);
      return [nextOff, nextAmp, true];
    };

    const prefer =
      prioritySource === "dx" || prioritySource === "dy"
        ? "shape"
        : prioritySource === "ax" || prioritySource === "ay"
          ? "motion"
          : "radius";

    [dx, ax, adjustedX] = clampAxis(dx, ax, prefer);
    [dy, ay, adjustedY] = clampAxis(dy, ay, prefer);

    if (adjustedX || adjustedY) {
      if (shapeActive && els.dx && els.dy) {
        if (adjustedX) {
          dirtyFields.add("dx");
          els.dx.value = String(dx);
          updateOutput("dx", dx);
        }
        if (adjustedY) {
          dirtyFields.add("dy");
          els.dy.value = String(dy);
          updateOutput("dy", dy);
        }
      }
      if (motionActive && els.ax && els.ay) {
        if (adjustedX) {
          dirtyFields.add("ax");
          els.ax.value = String(ax);
          updateOutput("ax", ax);
        }
        if (adjustedY) {
          dirtyFields.add("ay");
          els.ay.value = String(ay);
          updateOutput("ay", ay);
        }
      }
      ctx.note(`偏移与振幅受半径限制（单轴总和 ≤ ${Math.floor(maxSum)} px），已自动收敛。`);
    }
  }

  function buildLayerFromForm() {
    const sel = ctx.state?.selection;
    if (!sel?.key) return null;

    const radius = readNumeric("radius", syncedLayer?.radius, DEFAULT_RADIUS, MIN_RADIUS, MAX_RADIUS);
    const colorOn = Boolean(els.colorOn?.checked);
    const shapeOn = Boolean(els.shapeOn?.checked);
    const motionOn = Boolean(els.motionOn?.checked);

    const color = colorOn
      ? {
          rgb: hexToRgb(els.color?.value),
          scope: els.scope?.value || "point",
          mix: readNumeric("mix", syncedLayer?.color?.mix, 1, 0, 1),
          tint: Boolean(els.tint?.checked),
        }
      : null;

    const shape = shapeOn
      ? {
          offset: [
            readNumeric("dx", syncedLayer?.shape?.offset?.[0], 0, -140, 140, true),
            readNumeric("dy", syncedLayer?.shape?.offset?.[1], 0, -140, 140, true),
          ],
          scale: [
            readNumeric("sx", syncedLayer?.shape?.scale?.[0], 1, 0.75, 1.25),
            readNumeric("sy", syncedLayer?.shape?.scale?.[1], 1, 0.75, 1.25),
          ],
          angle: readNumeric("angle", syncedLayer?.shape?.angle, 0, -30, 30, true),
        }
      : null;

    const rawChannel = els.channel?.value || "";
    const motion = motionOn
      ? {
          amplitude: [
            readNumeric("ax", syncedLayer?.motion?.amplitude?.[0], 0, -140, 140, true),
            readNumeric("ay", syncedLayer?.motion?.amplitude?.[1], 0, -140, 140, true),
          ],
          hz: readNumeric("hz", syncedLayer?.motion?.hz, 0.6, 0.05, 4),
          phase: readNumeric("phase", syncedLayer?.motion?.phase, 0, -360, 360, true),
          kind: els.wave?.value === "orbit" ? "orbit" : "sine",
          channel: rawChannel === "" ? null : rawChannel,
        }
      : null;

    return {
      key: sel.key,
      radius,
      color,
      shape,
      motion,
    };
  }

  function clearPendingApply() {
    if (pendingApply !== null) {
      clearTimeout(pendingApply.timer);
      pendingApply = null;
    }
  }

  function hasUnrepliedOwnEdits() {
    return inFlightEdits.some(
      (entry) => !entry.replied && entry.generation === editGeneration,
    );
  }

  function latestCurrentInFlightEdit() {
    for (let i = inFlightEdits.length - 1; i >= 0; i -= 1) {
      if (inFlightEdits[i].generation === editGeneration) {
        return inFlightEdits[i];
      }
    }
    return null;
  }

  function markNextOwnEditReplied() {
    for (const entry of inFlightEdits) {
      if (!entry.replied) {
        entry.replied = true;
        return entry;
      }
    }
    return null;
  }

  function sendInspectorEdit(sendFn) {
    const entry = {
      generation: editGeneration,
      replied: false,
      promise: null,
    };
    const promise = (async () => {
      try {
        return await sendFn();
      } catch (err) {
        if (
          !err?.cancelled &&
          !entry.replied &&
          entry.generation === editGeneration &&
          inFlightEdits[inFlightEdits.length - 1] === entry
        ) {
          // Reset signature so user can retry after an error.
          lastSentSignature = "";
        }
        throw err;
      } finally {
        const idx = inFlightEdits.indexOf(entry);
        if (idx !== -1) {
          inFlightEdits.splice(idx, 1);
        }
      }
    })();
    entry.promise = promise;
    inFlightEdits.push(entry);
    // Mark as handled so fire-and-forget UI edits never emit unhandledrejection,
    // while flushInspector() awaiting entry.promise still observes rejections.
    promise.catch(() => {});
    return promise;
  }

  async function commitForm(prioritySource = "radius", expected = null) {
    clearPendingApply();
    const sel = ctx.state?.selection;
    if (!sel?.key) return;

    const currentKey = keyId(sel.key);
    if (
      expected &&
      (currentKey !== expected.keyId || editGeneration !== expected.generation)
    ) {
      return;
    }

    convergeDisplacement(prioritySource);
    const layer = buildLayerFromForm();
    if (!layer) return;

    const existing = findExistingLayer(sel.key);
    const inFlight = hasUnrepliedOwnEdits();
    if (!layer.color && !layer.shape && !layer.motion) {
      // Server rejects empty layers; remove existing or queued layer if present.
      const hasLayer = inFlight ? lastSentSignature !== "" : Boolean(existing);
      if (hasLayer) {
        lastSentSignature = "";
        await sendInspectorEdit(() =>
          ctx.send({ op: "remove", key: sel.key }, true, inspectorSource),
        );
      } else {
        syncIfOutOfDate();
      }
      return;
    }

    const signature = canonicalLayerSignature(layer);
    const existingSignature = existing ? canonicalLayerSignature(existing) : "";
    // Only deduplicate against ctx.state when no own edit is awaiting a reply;
    // otherwise ctx.state may lag behind a newer queued edit (e.g. A -> B -> A).
    if (
      signature === lastSentSignature ||
      (!inFlight && signature === existingSignature)
    ) {
      lastSentSignature = signature;
      syncIfOutOfDate();
      return;
    }
    lastSentSignature = signature;

    await sendInspectorEdit(() =>
      ctx.applyLayer(layer, inspectorSource),
    );
  }

  function scheduleLiveApply(prioritySource) {
    clearPendingApply();
    const expectedKey = keyId(ctx.state?.selection?.key);
    if (!expectedKey) return;
    const expectedGeneration = editGeneration;

    const timer = setTimeout(() => {
      const bound = pendingApply;
      pendingApply = null;
      if (!bound) return;
      const curKey = keyId(ctx.state?.selection?.key);
      if (curKey !== bound.keyId || editGeneration !== bound.generation) return;
      void commitForm(bound.prioritySource, {
        keyId: bound.keyId,
        generation: bound.generation,
      }).catch(() => {});
    }, LIVE_DEBOUNCE_MS);

    pendingApply = {
      timer,
      keyId: expectedKey,
      generation: expectedGeneration,
      prioritySource,
    };
  }

  ctx.flushInspector = async () => {
    while (true) {
      if (pendingApply !== null) {
        const bound = pendingApply;
        clearPendingApply();
        await commitForm(bound.prioritySource, {
          keyId: bound.keyId,
          generation: bound.generation,
        });
        continue;
      }
      const latest = latestCurrentInFlightEdit();
      if (latest) {
        await latest.promise;
        continue;
      }
      break;
    }
  };

  function populatePartsSelect(meta) {
    if (!els.part) return;
    const parts = meta?.parts || {};
    const names = Object.keys(parts);
    const prev = els.part.value;
    els.part.innerHTML = "";

    const emptyOpt = document.createElement("option");
    emptyOpt.value = "";
    emptyOpt.textContent = "— 选择部件 —";
    els.part.appendChild(emptyOpt);

    for (const name of names) {
      const opt = document.createElement("option");
      opt.value = name;
      opt.textContent = formatPartLabel(name);
      els.part.appendChild(opt);
    }

    // Preserve the active part selection when describe refreshes options without changing key/base.
    const desired = prev || resolveSelectionPartName(ctx.state?.selection);
    if (desired && Object.prototype.hasOwnProperty.call(parts, desired)) {
      els.part.value = desired;
    }
  }

  function populateChannelsSelect(meta) {
    if (!els.channel) return;
    const rawChannels = meta?.channels;
    // Describe returns channels as an object map (e.g. {"yaw": [-1, 1]}); keep legacy array support.
    const channels = Array.isArray(rawChannels)
      ? rawChannels
      : rawChannels && typeof rawChannels === "object"
        ? Object.keys(rawChannels)
        : [];
    const prev = els.channel.value;
    els.channel.innerHTML = "";

    const timeOpt = document.createElement("option");
    timeOpt.value = "";
    timeOpt.textContent = "时间 (time)";
    els.channel.appendChild(timeOpt);

    for (const ch of channels) {
      const opt = document.createElement("option");
      opt.value = ch;
      opt.textContent = ch;
      els.channel.appendChild(opt);
    }

    // Preserve the selected channel (including custom channels) across describe refreshes.
    if (prev) {
      ensureChannelOption(prev);
      els.channel.value = prev;
    }
  }

  function ensureChannelOption(channelName) {
    if (!els.channel || !channelName) return;
    const exists = Array.from(els.channel.options).some((o) => o.value === channelName);
    if (!exists) {
      const opt = document.createElement("option");
      opt.value = channelName;
      opt.textContent = channelName;
      els.channel.appendChild(opt);
    }
  }

  function renderLayersList(state) {
    if (!els.layers) return;
    const layers = Array.isArray(state?.layers) ? state.layers : [];
    const selectedId = keyId(state?.selection?.key);

    els.layers.innerHTML = "";
    if (layers.length === 0) {
      const empty = document.createElement("div");
      empty.className = "muted";
      empty.textContent = "暂无已编辑层";
      els.layers.appendChild(empty);
      return;
    }

    for (const layer of layers) {
      const btn = document.createElement("button");
      btn.type = "button";
      const id = keyId(layer.key);
      if (id === selectedId) {
        btn.classList.add("active");
      }

      const partName =
        id === selectedId
          ? resolveSelectionPartName(state?.selection)
          : findPartNameForKey(layer.key);
      const xy = layer.key?.element ? `${layer.key.element.x},${layer.key.element.y}` : "?";
      const tags = [];
      if (layer.color) tags.push("色");
      if (layer.shape) tags.push("形");
      if (layer.motion) tags.push("动");

      const title = partName ? formatPartLabel(partName) : `(${xy})`;
      btn.textContent = `${title} [${tags.join("/")}]`;
      btn.title = `${xy} · 半径 ${formatNumber(layer.radius, 2)} px`;
      btn.addEventListener("click", () => {
        clearPendingApply();
        void ctx.send({ op: "select", key: layer.key }).catch(() => {});
      });
      els.layers.appendChild(btn);
    }
  }

  function updateVisibilityText(selection) {
    if (!els.visibility) return;
    if (!selection) {
      els.visibility.textContent = "—";
      return;
    }
    const proj = selection.projection;
    if (!proj) {
      els.visibility.textContent = "无投影";
      return;
    }
    const xy = Array.isArray(proj.xy)
      ? `(${Math.round(proj.xy[0])}, ${Math.round(proj.xy[1])})`
      : "";
    const occludedBy =
      typeof proj.occluded_by === "string" ? proj.occluded_by.trim() : "";
    if (occludedBy || proj.occluded === true) {
      const byText = occludedBy ? `(${occludedBy})` : "";
      els.visibility.textContent = `被遮挡${byText} ${xy}`.trim();
    } else if (proj.visible === false) {
      els.visibility.textContent = `不在可见像素中 ${xy}`.trim();
    } else {
      els.visibility.textContent = `可见 ${xy}`.trim();
    }
  }

  function syncFormFromState(state) {
    const sel = state?.selection || null;
    const hasSel = Boolean(sel?.key);
    setControlsEnabled(hasSel);
    dirtyFields.clear();

    if (!hasSel) {
      syncedLayer = null;
      if (els.identity) els.identity.textContent = "未选择像素或部件";
      if (els.part) els.part.value = "";
      if (els.key && document.activeElement !== els.key) els.key.value = "";
      if (els.remove) els.remove.disabled = true;
      lastSentSignature = "";
      return;
    }

    const { x, y } = sel.key.element || { x: 0, y: 0 };
    const partName = resolveSelectionPartName(sel);
    if (els.part) {
      const hasOption =
        partName &&
        ctx.meta?.parts &&
        Object.prototype.hasOwnProperty.call(ctx.meta.parts, partName);
      els.part.value = hasOption ? partName : "";
    }
    if (els.key && document.activeElement !== els.key) {
      els.key.value = `${x},${y}`;
    }
    if (els.identity) {
      const partText = partName ? `${formatPartLabel(partName)} · ` : "";
      els.identity.textContent = `${partText}(${x}, ${y})`;
    }

    const existing = findExistingLayer(sel.key);
    syncedLayer = existing ? structuredClone(existing) : null;
    if (els.remove) els.remove.disabled = !existing;

    const layer = ctx.getLayer();
    tintTouchedByUser = false;

    const radiusVal = layer?.radius ?? DEFAULT_RADIUS;
    if (els.radius) els.radius.value = String(radiusVal);

    // Color section
    const c = layer?.color || null;
    if (els.colorOn) els.colorOn.checked = Boolean(c);
    if (els.color) {
      els.color.value = c ? rgbToHex(c.rgb) : rgbToHex(sel.rgba);
    }
    if (els.scope) els.scope.value = c?.scope || "point";
    const mixVal = c?.mix ?? 1;
    if (els.mix) els.mix.value = String(mixVal);
    if (els.tint) els.tint.checked = Boolean(c ? c.tint : false);

    // Shape section
    const s = layer?.shape || null;
    if (els.shapeOn) els.shapeOn.checked = Boolean(s);
    const dxVal = s?.offset?.[0] ?? 0;
    const dyVal = s?.offset?.[1] ?? 0;
    const sxVal = s?.scale?.[0] ?? 1;
    const syVal = s?.scale?.[1] ?? 1;
    const angleVal = s?.angle ?? 0;
    if (els.dx) els.dx.value = String(dxVal);
    if (els.dy) els.dy.value = String(dyVal);
    if (els.sx) els.sx.value = String(sxVal);
    if (els.sy) els.sy.value = String(syVal);
    if (els.angle) els.angle.value = String(angleVal);

    // Motion section
    const m = layer?.motion || null;
    if (els.motionOn) els.motionOn.checked = Boolean(m);
    const axVal = m?.amplitude?.[0] ?? 0;
    const ayVal = m?.amplitude?.[1] ?? 0;
    const hzVal = m?.hz ?? 0.6;
    const phaseVal = m?.phase ?? 0;
    if (els.ax) els.ax.value = String(axVal);
    if (els.ay) els.ay.value = String(ayVal);
    if (els.hz) els.hz.value = String(hzVal);
    if (els.phase) els.phase.value = String(phaseVal);
    if (els.wave) els.wave.value = m?.kind || "sine";
    if (els.channel) {
      const ch = m?.channel || "";
      if (ch) ensureChannelOption(ch);
      els.channel.value = ch;
    }

    updateOutput("radius", radiusVal);
    updateOutput("mix", mixVal);
    updateOutput("dx", dxVal);
    updateOutput("dy", dyVal);
    updateOutput("sx", sxVal);
    updateOutput("sy", syVal);
    updateOutput("angle", angleVal);
    updateOutput("ax", axVal);
    updateOutput("ay", ayVal);
    updateOutput("hz", hzVal);
    updateOutput("phase", phaseVal);
    lastSentSignature = existing ? canonicalLayerSignature(existing) : "";
  }

  // --- Selection handlers ---
  if (els.part) {
    els.part.addEventListener("change", () => {
      const name = els.part.value;
      const key = ctx.meta?.parts?.[name];
      if (!key) return;
      clearPendingApply();
      void ctx.send({ op: "select", key }).catch(() => {});
    });
  }

  async function selectFromKeyInput() {
    if (!els.key) return;
    const raw = els.key.value.trim();
    const match = raw.match(/^(\d+)\s*[,，\s]\s*(\d+)$/);
    if (!match) {
      ctx.note("请输入有效的像素坐标，例如 659,592", true);
      return;
    }
    const x = Number(match[1]);
    const y = Number(match[2]);
    const size = ctx.meta?.size;
    if (Array.isArray(size) && size.length === 2) {
      if (x < 0 || y < 0 || x >= size[0] || y >= size[1]) {
        ctx.note(`坐标超出画布范围 (0..${size[0] - 1}, 0..${size[1] - 1})`, true);
        return;
      }
    }
    const asset = ctx.state?.asset || ctx.meta?.asset;
    if (!asset) {
      ctx.note("尚未加载素材", true);
      return;
    }
    clearPendingApply();
    try {
      await ctx.send({
        op: "select",
        key: { asset, element: { kind: "pixel", x, y } },
      });
    } catch {
      // ctx.send already reports errors.
    }
  }

  if (els.find) {
    els.find.addEventListener("click", () => {
      void selectFromKeyInput();
    });
  }

  if (els.key) {
    els.key.addEventListener("keydown", (event) => {
      if (event.key === "Enter") {
        event.preventDefault();
        void selectFromKeyInput();
      } else if (event.key === "Escape") {
        event.preventDefault();
        const el = ctx.state?.selection?.key?.element;
        els.key.value = el ? `${el.x},${el.y}` : "";
        els.key.blur();
      }
    });
  }

  // --- Remove layer handler ---
  if (els.remove) {
    els.remove.addEventListener("click", () => {
      const key = ctx.state?.selection?.key;
      if (!key) return;
      clearPendingApply();
      lastSentSignature = "";
      void sendInspectorEdit(() =>
        ctx.send({ op: "remove", key }, true, inspectorSource),
      ).catch(() => {});
    });
  }

  function syncIfOutOfDate(state = ctx.state) {
    if (!state || isPointerEditing || pendingApply !== null || hasUnrepliedOwnEdits()) {
      return;
    }
    const currentKey = keyId(state.selection?.key);
    const currentBase = state.base ?? null;
    if (currentKey !== lastSyncedKey || currentBase !== lastSyncedBase) {
      lastSyncedKey = currentKey;
      lastSyncedBase = currentBase;
      syncFormFromState(state);
    }
  }

  function endPointerEditing() {
    if (!isPointerEditing) return;
    isPointerEditing = false;
    // Reconcile form and remove button if server state advanced while dragging
    // and no unsent debounced or in-flight inspector edit is still pending.
    syncIfOutOfDate();
  }

  window.addEventListener("pointerup", endPointerEditing);
  window.addEventListener("pointercancel", endPointerEditing);
  window.addEventListener("blur", endPointerEditing);

  // --- Wire sliders with live debounced preview, commit on change/pointerup, and double-click reset ---
  function bindRange(id, sectionCheckbox) {
    const input = els[id];
    if (!input) return;

    input.addEventListener("pointerdown", () => {
      isPointerEditing = true;
    });
    input.addEventListener("pointerup", endPointerEditing);
    input.addEventListener("pointercancel", endPointerEditing);

    input.addEventListener("input", () => {
      dirtyFields.add(id);
      if (sectionCheckbox && !sectionCheckbox.checked) {
        sectionCheckbox.checked = true;
      }
      updateOutput(id);
      if (id === "radius" || id === "dx" || id === "dy" || id === "ax" || id === "ay") {
        convergeDisplacement(id);
      }
      scheduleLiveApply(id);
    });

    input.addEventListener("change", () => {
      isPointerEditing = false;
      dirtyFields.add(id);
      if (sectionCheckbox && !sectionCheckbox.checked) {
        sectionCheckbox.checked = true;
      }
      updateOutput(id);
      void commitForm(id).catch(() => {});
    });

    input.addEventListener("dblclick", () => {
      if (SLIDER_DEFAULTS[id] === undefined) return;
      dirtyFields.add(id);
      input.value = SLIDER_DEFAULTS[id];
      if (sectionCheckbox && !sectionCheckbox.checked) {
        sectionCheckbox.checked = true;
      }
      updateOutput(id);
      void commitForm(id).catch(() => {});
    });

    // Shift + ArrowLeft/ArrowRight for coarse keyboard nudging.
    input.addEventListener("keydown", (event) => {
      if (!event.shiftKey) return;
      if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
      event.preventDefault();
      dirtyFields.add(id);
      const step = Number(input.step) || 1;
      const delta = (event.key === "ArrowRight" ? 1 : -1) * step * 5;
      const min = Number(input.min);
      const max = Number(input.max);
      const next = clamp(Number(input.value) + delta, min, max);
      input.value = String(Number(next.toFixed(4)));
      if (sectionCheckbox && !sectionCheckbox.checked) {
        sectionCheckbox.checked = true;
      }
      updateOutput(id);
      void commitForm(id).catch(() => {});
    });
  }

  // Color controls
  bindRange("mix", els.colorOn);

  if (els.color) {
    els.color.addEventListener("input", () => {
      if (els.colorOn) els.colorOn.checked = true;
      scheduleLiveApply("color");
    });
    els.color.addEventListener("change", () => {
      if (els.colorOn) els.colorOn.checked = true;
      void commitForm("color").catch(() => {});
    });
  }

  if (els.scope) {
    els.scope.addEventListener("change", () => {
      if (els.colorOn) els.colorOn.checked = true;
      // Default tint to true when switching to part scope unless user manually toggled it.
      if (!tintTouchedByUser && els.tint) {
        els.tint.checked = els.scope.value === "part";
      }
      void commitForm("color").catch(() => {});
    });
  }

  if (els.tint) {
    els.tint.addEventListener("change", () => {
      tintTouchedByUser = true;
      if (els.colorOn) els.colorOn.checked = true;
      void commitForm("color").catch(() => {});
    });
  }

  if (els.colorOn) {
    els.colorOn.addEventListener("change", () => {
      void commitForm("color").catch(() => {});
    });
  }

  for (const sw of swatches) {
    sw.addEventListener("click", () => {
      const hex = sw.dataset.color;
      if (!hex || !els.color) return;
      els.color.value = hex;
      if (els.colorOn) els.colorOn.checked = true;
      void commitForm("color").catch(() => {});
    });
  }

  // Shape controls
  bindRange("radius", null);
  bindRange("dx", els.shapeOn);
  bindRange("dy", els.shapeOn);
  bindRange("sx", els.shapeOn);
  bindRange("sy", els.shapeOn);
  bindRange("angle", els.shapeOn);

  if (els.shapeOn) {
    els.shapeOn.addEventListener("change", () => {
      void commitForm("shape").catch(() => {});
    });
  }

  // Motion controls
  bindRange("ax", els.motionOn);
  bindRange("ay", els.motionOn);
  bindRange("hz", els.motionOn);
  bindRange("phase", els.motionOn);

  if (els.wave) {
    els.wave.addEventListener("change", () => {
      if (els.motionOn) els.motionOn.checked = true;
      void commitForm("motion").catch(() => {});
    });
  }

  if (els.channel) {
    els.channel.addEventListener("change", () => {
      if (els.motionOn) els.motionOn.checked = true;
      void commitForm("motion").catch(() => {});
    });
  }

  if (els.motionOn) {
    els.motionOn.addEventListener("change", () => {
      void commitForm("motion").catch(() => {});
    });
  }

  // --- Subscribe to state updates without clobbering active inputs on step ticks ---
  ctx.onUpdate((reply, op, source) => {
    if (ctx.meta && ctx.meta !== lastMetaRef) {
      lastMetaRef = ctx.meta;
      populatePartsSelect(ctx.meta);
      populateChannelsSelect(ctx.meta);
    }

    updateVisibilityText(reply?.selection || null);

    const currentKey = keyId(reply?.selection?.key);
    const currentBase = reply?.base ?? null;
    const keyChanged = currentKey !== lastSyncedKey;
    const revisionChanged = currentBase !== lastLayersBase;

    const isResetOp = op === "load" || op === "undo" || op === "redo";
    const isOwnEditReply =
      source === inspectorSource && (op === "apply" || op === "remove");
    const matchedOwnEdit = isOwnEditReply ? markNextOwnEditReplied() : null;
    const isOwnCurrentReply =
      isOwnEditReply &&
      !keyChanged &&
      matchedOwnEdit !== null &&
      matchedOwnEdit.generation === editGeneration;
    const isExternalEdit =
      !isOwnCurrentReply &&
      (op === "apply" || op === "remove" || op === "clear" || revisionChanged);

    if (
      isResetOp ||
      isExternalEdit ||
      revisionChanged ||
      currentKey !== lastLayersKey
    ) {
      lastLayersBase = currentBase;
      lastLayersKey = currentKey;
      renderLayersList(reply);
    }

    // Target switches and history/file resets always invalidate local pending
    // edits and resync immediately, even if key and base happen to match.
    if (isResetOp || keyChanged) {
      editGeneration += 1;
      isPointerEditing = false;
      clearPendingApply();
      lastSyncedKey = currentKey;
      lastSyncedBase = currentBase;
      syncFormFromState(reply);
      return;
    }

    // External revisions on the same target cancel pending edits, but defer
    // rewriting controls while the user is actively dragging a slider.
    if (isExternalEdit) {
      editGeneration += 1;
      clearPendingApply();
      if (isPointerEditing) {
        lastSyncedBase = null;
      } else {
        lastSyncedKey = currentKey;
        lastSyncedBase = currentBase;
        syncFormFromState(reply);
      }
      return;
    }

    // Own apply/remove confirmations preserve pending edits on the same target and
    // only resync once dragging ends and the last queued inspector edit confirms.
    if (isOwnCurrentReply && !isPointerEditing && pendingApply === null && !hasUnrepliedOwnEdits()) {
      lastSyncedKey = currentKey;
      lastSyncedBase = currentBase;
      syncFormFromState(reply);
    }
  });

  updateAllOutputs();
}
