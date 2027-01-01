// Unit tests for apps/particle-editor/inspector.js (Node 22+ `node --test`).

import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";

// Load inspector.js as an ES module regardless of ancestor package.json module type.
const inspectorSource = fs.readFileSync(new URL("../inspector.js", import.meta.url), "utf8");
const inspectorDataUrl = `data:text/javascript;base64,${Buffer.from(inspectorSource, "utf8").toString("base64")}`;
const { setupInspector } = await import(inspectorDataUrl);

function createClassList() {
  const classes = new Set();
  return {
    add(...names) {
      for (const name of names) classes.add(name);
    },
    remove(...names) {
      for (const name of names) classes.delete(name);
    },
    contains(name) {
      return classes.has(name);
    },
    toggle(name, force) {
      const next = force === undefined ? !classes.has(name) : Boolean(force);
      if (next) classes.add(name);
      else classes.delete(name);
      return next;
    },
  };
}

function createStubElement(tagName = "div", id = "") {
  const children = [];
  const listeners = new Map();
  return {
    id,
    tagName: tagName.toUpperCase(),
    value: "",
    checked: false,
    disabled: false,
    textContent: "",
    title: "",
    className: "",
    min: "",
    max: "",
    step: "",
    dataset: {},
    classList: createClassList(),
    children,
    get options() {
      return children;
    },
    get innerHTML() {
      return "";
    },
    set innerHTML(_html) {
      children.length = 0;
    },
    appendChild(child) {
      children.push(child);
      return child;
    },
    addEventListener(type, fn) {
      if (!listeners.has(type)) listeners.set(type, []);
      listeners.get(type).push(fn);
    },
    dispatch(type, event = {}) {
      for (const fn of listeners.get(type) || []) {
        fn(event);
      }
    },
    blur() {},
  };
}

function sameParticleKey(a, b) {
  if (!a || !b || a.asset !== b.asset) return false;
  const ea = a.element;
  const eb = b.element;
  if (!ea || !eb || ea.kind !== eb.kind) return false;
  if (ea.kind === "pixel") return ea.x === eb.x && ea.y === eb.y;
  return JSON.stringify(ea) === JSON.stringify(eb);
}

function makeBaseMeta() {
  return {
    ok: true,
    asset: "asset_demo",
    base: 0,
    time: 0,
    can_undo: false,
    can_redo: false,
    size: [128, 128],
    parts: {
      head: { asset: "asset_demo", element: { kind: "pixel", x: 32, y: 24 } },
      arm_l: { asset: "asset_demo", element: { kind: "pixel", x: 18, y: 64 } },
      ribbon: { asset: "asset_demo", element: { kind: "pixel", x: 48, y: 40 } },
    },
    channels: {
      yaw: [-1, 1],
      pitch: [-1, 1],
      blink_l: [0, 1],
    },
    layers: [],
    controls: { yaw: 0, pitch: 0, blink_l: 0 },
    selection: null,
  };
}

async function flushMicrotasks(turns = 6) {
  for (let i = 0; i < turns; i += 1) await Promise.resolve();
}

function createHarness(t, meta = makeBaseMeta(), options = {}) {
  const prevDocument = globalThis.document;
  const prevWindow = globalThis.window;
  const elements = new Map();
  const windowListeners = new Map();
  globalThis.document = {
    activeElement: null,
    getElementById(id) {
      if (!elements.has(id)) {
        elements.set(id, createStubElement("div", id));
      }
      return elements.get(id);
    },
    querySelectorAll() {
      return [];
    },
    createElement(tag) {
      return createStubElement(tag);
    },
  };
  globalThis.window = {
    addEventListener(type, fn) {
      if (!windowListeners.has(type)) windowListeners.set(type, []);
      windowListeners.get(type).push(fn);
    },
    removeEventListener(type, fn) {
      const list = windowListeners.get(type);
      if (!list) return;
      const idx = list.indexOf(fn);
      if (idx >= 0) list.splice(idx, 1);
    },
    dispatch(type, event = {}) {
      for (const fn of [...(windowListeners.get(type) || [])]) {
        fn(event);
      }
    },
  };
  t.after(() => {
    if (prevDocument === undefined) {
      delete globalThis.document;
    } else {
      globalThis.document = prevDocument;
    }
    if (prevWindow === undefined) {
      delete globalThis.window;
    } else {
      globalThis.window = prevWindow;
    }
  });

  const listeners = [];
  const sent = [];
  const pending = [];

  function emitUpdate(reply, op = null, source = null) {
    ctx.state = reply;
    for (const fn of [...listeners]) {
      fn(reply, op, source);
    }
  }

  const ctx = {
    meta,
    state: meta,
    bitmap: null,
    note() {},
    onUpdate(fn) {
      listeners.push(fn);
      return () => {
        const idx = listeners.indexOf(fn);
        if (idx >= 0) listeners.splice(idx, 1);
      };
    },
    async send(req, wantFrame = true, source = null) {
      sent.push(req);
      if (options.deferSend) {
        return new Promise((resolve, reject) => {
          pending.push({
            req,
            wantFrame,
            source,
            resolve(reply, { emit = true, op = req?.op ?? null, replySource = source } = {}) {
              if (emit) emitUpdate(reply, op, replySource);
              resolve(reply);
            },
            reject,
          });
        });
      }
      return ctx.state;
    },
    getLayer() {
      const selKey = ctx.state?.selection?.key;
      if (!selKey) return null;
      const layers = Array.isArray(ctx.state?.layers) ? ctx.state.layers : [];
      const existing = layers.find((layer) => sameParticleKey(layer?.key, selKey));
      if (existing) return structuredClone(existing);
      return {
        key: structuredClone(selKey),
        radius: 90,
        color: null,
        shape: null,
        motion: null,
      };
    },
    async applyLayer(layer, source = null) {
      return ctx.send({ op: "apply", layers: [layer] }, true, source);
    },
  };

  setupInspector(ctx);
  assert.ok(listeners.length > 0, "setupInspector must register an onUpdate listener");

  return { elements, ctx, emitUpdate, sent, pending, window: globalThis.window };
}

test("populates object-format meta.channels and meta.parts and selects parts", (t) => {
  const meta = makeBaseMeta();
  const { elements, emitUpdate, sent } = createHarness(t, meta);

  emitUpdate(meta);

  const channelEl = elements.get("channel");
  assert.deepEqual(
    channelEl.options.map((opt) => opt.value),
    ["", "yaw", "pitch", "blink_l"],
  );
  assert.equal(channelEl.options[0].textContent, "时间 (time)");

  const partEl = elements.get("part");
  assert.deepEqual(
    partEl.options.map((opt) => opt.value),
    ["", "head", "arm_l", "ribbon"],
  );
  assert.equal(partEl.options[1].textContent, "头部 (head)");
  assert.equal(partEl.options[2].textContent, "左手臂 (arm_l)");
  assert.equal(partEl.options[3].textContent, "丝带 (ribbon)");

  partEl.value = "arm_l";
  partEl.dispatch("change");
  assert.deepEqual(sent, [{ op: "select", key: meta.parts.arm_l }]);
});

test("syncs selection state with projection.sample_xy for visible and occluded hits", (t) => {
  const meta = makeBaseMeta();
  const { elements, emitUpdate } = createHarness(t, meta);

  emitUpdate(meta);
  assert.equal(elements.get("visibility").textContent, "—");
  assert.equal(elements.get("remove").disabled, true);

  emitUpdate({
    ...meta,
    selection: {
      key: structuredClone(meta.parts.head),
      rgba: [64, 140, 230, 255],
      projection: {
        xy: [33.4, 25.6],
        sample_xy: [33, 26],
        part: "head",
        visible: true,
        occluded_by: null,
        residual: 0.12,
      },
    },
  });

  assert.equal(elements.get("key").value, "32,24");
  assert.equal(elements.get("part").value, "head");
  assert.equal(elements.get("identity").textContent, "头部 (head) · (32, 24)");
  assert.equal(elements.get("visibility").textContent, "可见 (33, 26)");
  assert.equal(elements.get("color").value, "#408ce6");
  assert.equal(elements.get("colorOn").checked, false);
  assert.equal(elements.get("remove").disabled, true);

  emitUpdate({
    ...meta,
    selection: {
      key: structuredClone(meta.parts.arm_l),
      rgba: [200, 120, 90, 255],
      projection: {
        xy: [18.2, 64.4],
        sample_xy: null,
        part: "arm_l",
        visible: false,
        occluded_by: "ribbon",
        residual: 2.1,
      },
    },
  });

  assert.equal(elements.get("key").value, "18,64");
  assert.equal(elements.get("part").value, "arm_l");
  assert.equal(elements.get("identity").textContent, "左手臂 (arm_l) · (18, 64)");
  const occludedVisibility = elements.get("visibility").textContent;
  assert.match(occludedVisibility, /被遮挡/);
  assert.match(occludedVisibility, /ribbon/);
  assert.match(occludedVisibility, /\(18, 64\)/);
  assert.doesNotMatch(occludedVisibility, /可见/);
});

test("restores saved layers and renders interactive layer list", (t) => {
  const meta = makeBaseMeta();
  const { elements, emitUpdate, sent } = createHarness(t, meta);

  emitUpdate(meta);

  const headLayer = {
    key: structuredClone(meta.parts.head),
    radius: 72.5,
    color: {
      rgb: [242, 92, 120],
      scope: "part",
      mix: 0.65,
      tint: true,
    },
    shape: {
      offset: [6, -4],
      scale: [1.1, 0.9],
      angle: 12,
    },
    motion: {
      amplitude: [10, 8],
      hz: 0.75,
      phase: 45,
      kind: "orbit",
      channel: "yaw",
    },
  };

  const ribbonLayer = {
    key: structuredClone(meta.parts.ribbon),
    radius: 48,
    color: null,
    shape: null,
    motion: {
      amplitude: [4, 2],
      hz: 1.25,
      phase: 0,
      kind: "sine",
      channel: "custom_sway",
    },
  };

  const loadedReply = {
    ...meta,
    base: 1,
    can_undo: true,
    layers: [headLayer, ribbonLayer],
    selection: {
      key: structuredClone(meta.parts.head),
      rgba: [64, 140, 230, 255],
      projection: {
        xy: [38.0, 20.0],
        sample_xy: [38, 20],
        part: "head",
        visible: true,
        occluded_by: null,
        residual: 0.05,
      },
    },
  };

  emitUpdate(loadedReply);

  assert.equal(elements.get("remove").disabled, false);

  assert.equal(elements.get("colorOn").checked, true);
  assert.equal(elements.get("color").value, "#f25c78");
  assert.equal(elements.get("scope").value, "part");
  assert.equal(Number(elements.get("mix").value), 0.65);
  assert.equal(elements.get("mixValue").textContent, "65%");
  assert.equal(elements.get("tint").checked, true);

  assert.equal(elements.get("shapeOn").checked, true);
  assert.equal(Number(elements.get("radius").value), 72.5);
  assert.equal(elements.get("radiusValue").textContent, "72.5 px");
  assert.equal(Number(elements.get("dx").value), 6);
  assert.equal(Number(elements.get("dy").value), -4);
  assert.equal(Number(elements.get("sx").value), 1.1);
  assert.equal(elements.get("sxValue").textContent, "1.10×");
  assert.equal(Number(elements.get("sy").value), 0.9);
  assert.equal(Number(elements.get("angle").value), 12);
  assert.equal(elements.get("angleValue").textContent, "12°");

  assert.equal(elements.get("motionOn").checked, true);
  assert.equal(Number(elements.get("ax").value), 10);
  assert.equal(Number(elements.get("ay").value), 8);
  assert.equal(Number(elements.get("hz").value), 0.75);
  assert.equal(elements.get("hzValue").textContent, "0.75 Hz");
  assert.equal(Number(elements.get("phase").value), 45);
  assert.equal(elements.get("wave").value, "orbit");
  assert.equal(elements.get("channel").value, "yaw");

  const layerButtons = elements.get("layers").children;
  assert.equal(layerButtons.length, 2);
  assert.equal(layerButtons[0].classList.contains("active"), true);
  assert.equal(layerButtons[0].textContent, "头部 (head) [色/形/动]");
  assert.equal(layerButtons[1].classList.contains("active"), false);
  assert.equal(layerButtons[1].textContent, "丝带 (ribbon) [动]");

  layerButtons[1].dispatch("click");
  assert.deepEqual(sent, [{ op: "select", key: ribbonLayer.key }]);

  // Switching selection to the motion-only layer restores its controls and custom channel.
  emitUpdate({
    ...loadedReply,
    selection: {
      key: structuredClone(meta.parts.ribbon),
      rgba: [220, 220, 220, 255],
      projection: {
        xy: [48.0, 40.0],
        sample_xy: [48, 40],
        part: "ribbon",
        visible: true,
        occluded_by: null,
        residual: 0.0,
      },
    },
  });

  assert.equal(elements.get("colorOn").checked, false);
  assert.equal(elements.get("shapeOn").checked, false);
  assert.equal(elements.get("motionOn").checked, true);
  assert.equal(Number(elements.get("radius").value), 48);
  assert.equal(Number(elements.get("ax").value), 4);
  assert.equal(Number(elements.get("ay").value), 2);
  assert.equal(Number(elements.get("hz").value), 1.25);
  assert.equal(elements.get("wave").value, "sine");
  assert.equal(elements.get("channel").value, "custom_sway");
  assert.ok(
    elements.get("channel").options.some((opt) => opt.value === "custom_sway"),
    "saved custom motion channel must be preserved in channel options",
  );
});

test("preserves selected part and channel across repeated describe on same base and key", (t) => {
  const meta = makeBaseMeta();
  const { elements, ctx, emitUpdate } = createHarness(t, meta);

  emitUpdate(meta);

  const ribbonLayer = {
    key: structuredClone(meta.parts.ribbon),
    radius: 48,
    color: null,
    shape: null,
    motion: {
      amplitude: [4, 2],
      hz: 1.25,
      phase: 0,
      kind: "sine",
      channel: "custom_sway",
    },
  };

  const savedReply = {
    ...meta,
    base: 2,
    can_undo: true,
    layers: [ribbonLayer],
    selection: {
      key: structuredClone(meta.parts.ribbon),
      rgba: [220, 220, 220, 255],
      projection: {
        xy: [48.0, 40.0],
        sample_xy: [48, 40],
        part: "ribbon",
        visible: true,
        occluded_by: null,
        residual: 0.0,
      },
    },
  };

  emitUpdate(savedReply);
  assert.equal(elements.get("part").value, "ribbon");
  assert.equal(elements.get("channel").value, "custom_sway");

  // Simulate a post-save describe that replaces ctx.meta while keeping the same base and selection key.
  const refreshedMeta = makeBaseMeta();
  ctx.meta = refreshedMeta;
  emitUpdate({
    ...savedReply,
    parts: refreshedMeta.parts,
    channels: refreshedMeta.channels,
  });

  assert.equal(elements.get("part").value, "ribbon");
  assert.equal(elements.get("channel").value, "custom_sway");
  assert.ok(
    elements.get("channel").options.some((opt) => opt.value === "custom_sway"),
    "custom motion channel option must survive repeated describe",
  );
});

test("shows occluded state when projection.occluded_by is non-empty with visible=true and recovers to visible", (t) => {
  const meta = makeBaseMeta();
  const { elements, emitUpdate } = createHarness(t, meta);

  emitUpdate(meta);

  // Use only protocol fields (visible + occluded_by); do not fabricate an occluded boolean.
  emitUpdate({
    ...meta,
    selection: {
      key: structuredClone(meta.parts.arm_l),
      rgba: [200, 120, 90, 255],
      projection: {
        xy: [18.2, 64.4],
        sample_xy: [18, 64],
        part: "arm_l",
        visible: true,
        occluded_by: "ribbon",
        residual: 0.4,
      },
    },
  });

  const occludedText = elements.get("visibility").textContent;
  assert.match(occludedText, /被遮挡/);
  assert.match(occludedText, /ribbon/);
  assert.match(occludedText, /\(18, 64\)/);
  assert.doesNotMatch(occludedText, /可见/);

  // Clearing occluded_by while visible=true must restore the visible label.
  emitUpdate({
    ...meta,
    selection: {
      key: structuredClone(meta.parts.arm_l),
      rgba: [200, 120, 90, 255],
      projection: {
        xy: [18.2, 64.4],
        sample_xy: [18, 64],
        part: "arm_l",
        visible: true,
        occluded_by: null,
        residual: 0.1,
      },
    },
  });

  assert.equal(elements.get("visibility").textContent, "可见 (18, 64)");
});

test("reconciles deferred state update after pointerdown on slider and pointerup on window", (t) => {
  const meta = makeBaseMeta();
  const { elements, emitUpdate, window: mockWindow } = createHarness(t, meta);

  const initialLayer = {
    key: structuredClone(meta.parts.head),
    radius: 60,
    color: null,
    shape: null,
    motion: null,
  };

  emitUpdate({
    ...meta,
    base: 1,
    layers: [initialLayer],
    selection: {
      key: structuredClone(meta.parts.head),
      rgba: [64, 140, 230, 255],
      projection: {
        xy: [32, 24],
        sample_xy: [32, 24],
        part: "head",
        visible: true,
        occluded_by: null,
        residual: 0.0,
      },
    },
  });

  assert.equal(Number(elements.get("radius").value), 60);
  assert.equal(elements.get("remove").disabled, false);

  // Start dragging the slider, then advance server state before releasing outside the slider.
  elements.get("radius").dispatch("pointerdown");
  emitUpdate({
    ...meta,
    base: 2,
    layers: [],
    selection: {
      key: structuredClone(meta.parts.head),
      rgba: [64, 140, 230, 255],
      projection: {
        xy: [32, 24],
        sample_xy: [32, 24],
        part: "head",
        visible: true,
        occluded_by: null,
        residual: 0.0,
      },
    },
  });

  // While pointer editing is active, form sync is deferred.
  assert.equal(Number(elements.get("radius").value), 60);
  assert.equal(elements.get("remove").disabled, false);

  // Releasing pointer outside the slider fires window pointerup and reconciles the form.
  mockWindow.dispatch("pointerup");
  assert.equal(Number(elements.get("radius").value), 90);
  assert.equal(elements.get("remove").disabled, true);
});

function makeHeadState(meta, base = 0, layers = []) {
  return {
    ...meta,
    base,
    can_undo: base > 0,
    layers,
    selection: {
      key: structuredClone(meta.parts.head),
      rgba: [64, 140, 230, 255],
      projection: { xy: [32, 24], sample_xy: [32, 24], part: "head", visible: true, occluded_by: null, residual: 0 },
    },
  };
}

test("commits latest slider value B after same-source reply for A arrives before pointerup and change", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const meta = makeBaseMeta();
  const { elements, emitUpdate, pending, window: mockWindow } = createHarness(t, meta, { deferSend: true });
  const headLayer = (radius) => ({
    key: structuredClone(meta.parts.head), radius, color: null,
    shape: { offset: [4, 0], scale: [1, 1], angle: 0 }, motion: null,
  });

  emitUpdate(makeHeadState(meta, 1, [headLayer(60)]), "describe", null);
  const radiusEl = elements.get("radius");
  assert.equal(Number(radiusEl.value), 60);

  // Drag slider to A and let the debounced apply fire.
  radiusEl.dispatch("pointerdown");
  radiusEl.value = "80";
  radiusEl.dispatch("input");
  t.mock.timers.tick(500);

  assert.equal(pending.length, 1);
  assert.equal(pending[0].req.op, "apply");
  assert.equal(pending[0].req.layers[0].radius, 80);
  assert.equal("source" in pending[0].req, false);

  // Continue dragging to B while A is in flight; same-source reply for A must not overwrite B.
  radiusEl.value = "100";
  radiusEl.dispatch("input");
  assert.equal(pending.length, 1);

  pending[0].resolve(makeHeadState(meta, 2, [headLayer(80)]));
  await flushMicrotasks();
  assert.equal(Number(radiusEl.value), 100);

  // Playback step tick carrying A's revision while B is still pending must not reset B.
  emitUpdate({ ...makeHeadState(meta, 2, [headLayer(80)]), time: 0.25 }, "step", null);
  assert.equal(Number(radiusEl.value), 100);

  // Releasing pointer and firing change must commit B without reverting to A.
  radiusEl.dispatch("pointerup");
  mockWindow.dispatch("pointerup");
  assert.equal(Number(radiusEl.value), 100);

  radiusEl.dispatch("change");
  await flushMicrotasks();
  assert.equal(pending.length, 2);
  assert.equal(pending[1].req.op, "apply");
  assert.equal(pending[1].req.layers[0].radius, 100);

  pending[1].resolve(makeHeadState(meta, 3, [headLayer(100)]));
  await flushMicrotasks();
  t.mock.timers.tick(500);
  assert.equal(pending.length, 2);
  assert.equal(Number(radiusEl.value), 100);
});

test("flushInspector applies pending color input before debounce timer and propagates failures", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const meta = makeBaseMeta();
  const { elements, ctx, emitUpdate, pending } = createHarness(t, meta, { deferSend: true });

  assert.equal(typeof ctx.flushInspector, "function");
  emitUpdate(makeHeadState(meta, 1), "describe", null);

  // Flushing with no pending edits is a no-op.
  await ctx.flushInspector();
  assert.equal(pending.length, 0);

  // Color input schedules a debounced apply; flushInspector must send it immediately and await completion.
  const colorEl = elements.get("color");
  colorEl.value = "#ff3366";
  colorEl.dispatch("input");
  assert.equal(pending.length, 0);

  let flushed = false;
  const flushPromise = ctx.flushInspector().then(() => { flushed = true; });
  await flushMicrotasks();
  assert.equal(pending.length, 1);
  assert.equal(pending[0].req.op, "apply");
  assert.deepEqual(pending[0].req.layers[0].color.rgb, [255, 51, 102]);
  assert.equal(flushed, false);

  pending[0].resolve(makeHeadState(meta, 2, [structuredClone(pending[0].req.layers[0])]));
  await flushPromise;
  assert.equal(flushed, true);

  // Advancing past the debounce window must not send a duplicate apply.
  t.mock.timers.tick(500);
  await flushMicrotasks();
  assert.equal(pending.length, 1);

  // A failed apply during flushInspector must reject so callers can abort save.
  colorEl.value = "#11aa44";
  colorEl.dispatch("input");
  const failedFlush = ctx.flushInspector();
  await flushMicrotasks();
  assert.equal(pending.length, 2);
  assert.deepEqual(pending[1].req.layers[0].color.rgb, [17, 170, 68]);

  pending[1].reject(new Error("apply failed"));
  await assert.rejects(failedFlush, /apply failed/);
});

test("cancels pending input and resyncs form when load switches to the same key", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const meta = makeBaseMeta();
  const { elements, ctx, emitUpdate, sent } = createHarness(t, meta, { deferSend: true });

  emitUpdate(makeHeadState(meta, 0), "describe", null);

  // Queue a debounced color edit on head without letting the timer fire.
  const colorEl = elements.get("color");
  colorEl.value = "#ff00aa";
  colorEl.dispatch("input");
  assert.equal(sent.length, 0);

  // Load another project that lands on the same selection key and base revision.
  const loadedLayer = {
    key: structuredClone(meta.parts.head), radius: 55,
    color: { rgb: [30, 180, 90], scope: "point", mix: 0.8, tint: false }, shape: null, motion: null,
  };
  emitUpdate(makeHeadState(meta, 0, [loadedLayer]), "load", null);

  assert.equal(colorEl.value, "#1eb45a");
  assert.equal(Number(elements.get("radius").value), 55);
  assert.equal(elements.get("colorOn").checked, true);

  // Neither the old debounce timer nor flushInspector may submit the stale edit.
  t.mock.timers.tick(500);
  await ctx.flushInspector();
  await flushMicrotasks();
  assert.equal(sent.length, 0);
});

test("re-applies A when user reverts from in-flight B back to current A", async (t) => {
  const meta = makeBaseMeta();
  const { elements, emitUpdate, pending } = createHarness(t, meta, { deferSend: true });
  const headLayer = (radius) => ({
    key: structuredClone(meta.parts.head), radius, color: null,
    shape: { offset: [4, 0], scale: [1, 1], angle: 0 }, motion: null,
  });

  emitUpdate(makeHeadState(meta, 1, [headLayer(60)]), "describe", null);
  const radiusEl = elements.get("radius");
  assert.equal(Number(radiusEl.value), 60);

  // Commit B while keeping its apply request in flight.
  radiusEl.value = "80";
  radiusEl.dispatch("change");
  assert.equal(pending.length, 1);
  assert.equal(pending[0].req.layers[0].radius, 80);

  // Immediately revert back to A before B replies; must not deduplicate against stale state A.
  radiusEl.value = "60";
  radiusEl.dispatch("change");
  assert.equal(pending.length, 2);
  assert.equal(pending[1].req.op, "apply");
  assert.equal(pending[1].req.layers[0].radius, 60);

  // Same-source reply for B must not overwrite the newer in-flight A.
  pending[0].resolve(makeHeadState(meta, 2, [headLayer(80)]));
  await flushMicrotasks();
  assert.equal(Number(radiusEl.value), 60);

  pending[1].resolve(makeHeadState(meta, 3, [headLayer(60)]));
  await flushMicrotasks();
  assert.equal(Number(radiusEl.value), 60);
});
