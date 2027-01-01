// Node 22+ regression test for transport.js using a standalone DOM stub.

import test from "node:test";
import assert from "node:assert/strict";

class FakeClassList {
  constructor() {
    this._set = new Set();
  }

  add(...names) {
    for (const name of names) {
      if (name) this._set.add(String(name));
    }
  }

  remove(...names) {
    for (const name of names) {
      this._set.delete(String(name));
    }
  }

  contains(name) {
    return this._set.has(String(name));
  }

  toggle(name, force) {
    const key = String(name);
    if (force === undefined) {
      if (this._set.has(key)) {
        this._set.delete(key);
        return false;
      }
      this._set.add(key);
      return true;
    }
    if (force) {
      this._set.add(key);
      return true;
    }
    this._set.delete(key);
    return false;
  }
}

function matchesSimpleSelector(el, selector) {
  const trimmed = String(selector).trim();
  const tagMatch = /^([a-zA-Z0-9_-]+)/.exec(trimmed);
  if (tagMatch && el.tagName !== tagMatch[1].toUpperCase()) {
    return false;
  }
  const attrRe = /\[([^\]=]+)(?:=(?:"([^"]*)"|'([^']*)'|([^\]]*)))?\]/g;
  let match;
  while ((match = attrRe.exec(trimmed)) !== null) {
    const attrName = match[1].trim();
    const expected = match[2] ?? match[3] ?? match[4];
    let actual = null;
    if (attrName === "value") {
      actual = el.value;
    } else if (attrName.startsWith("data-")) {
      const camel = attrName
        .slice(5)
        .replace(/-([a-z])/g, (_, ch) => ch.toUpperCase());
      if (Object.prototype.hasOwnProperty.call(el.dataset, camel)) {
        actual = String(el.dataset[camel]);
      } else {
        actual = el.getAttribute(attrName);
      }
    } else {
      actual = el.getAttribute(attrName);
    }
    if (actual === null) return false;
    if (expected !== undefined && actual !== expected) return false;
  }
  return true;
}

class FakeElement {
  constructor(tagName, id = "") {
    this.tagName = String(tagName).toUpperCase();
    this.id = id;
    this.children = [];
    this.parentNode = null;
    this.attributes = new Map();
    this.dataset = {};
    this.classList = new FakeClassList();
    this.disabled = false;
    this.hidden = false;
    this._selected = false;
    this._selectedIndex = -1;
    this._value = "";
    this._textContent = "";
    this._listeners = new Map();
  }

  get options() {
    return this.children.filter((child) => child.tagName === "OPTION");
  }

  get selected() {
    return this._selected;
  }

  set selected(flag) {
    const next = Boolean(flag);
    this._selected = next;
    if (this.tagName === "OPTION" && this.parentNode?.tagName === "SELECT") {
      const opts = this.parentNode.options;
      const idx = opts.indexOf(this);
      if (next && idx >= 0) {
        this.parentNode.selectedIndex = idx;
      } else if (!next && idx >= 0 && this.parentNode._selectedIndex === idx) {
        this.parentNode._selectedIndex = -1;
      }
    }
  }

  get selectedIndex() {
    if (this.tagName !== "SELECT") return -1;
    return this._selectedIndex;
  }

  set selectedIndex(idx) {
    if (this.tagName !== "SELECT") return;
    const opts = this.options;
    const next = Number.isInteger(idx) && idx >= 0 && idx < opts.length ? idx : -1;
    this._selectedIndex = next;
    for (let i = 0; i < opts.length; i += 1) {
      opts[i]._selected = i === next;
    }
  }

  get value() {
    if (this.tagName === "SELECT") {
      const opts = this.options;
      if (this._selectedIndex >= 0 && this._selectedIndex < opts.length) {
        return opts[this._selectedIndex].value;
      }
      return "";
    }
    return this._value;
  }

  set value(val) {
    const str = val == null ? "" : String(val);
    if (this.tagName === "SELECT") {
      const opts = this.options;
      const idx = opts.findIndex((opt) => opt.value === str);
      this.selectedIndex = idx;
      return;
    }
    this._value = str;
  }

  get textContent() {
    if (this.children.length > 0) {
      return this.children.map((child) => child.textContent).join("");
    }
    return this._textContent;
  }

  set textContent(val) {
    const str = val == null ? "" : String(val);
    if (this.children.length > 0) {
      for (const child of this.children) {
        child.parentNode = null;
      }
      this.children = [];
      this._selectedIndex = -1;
    }
    this._textContent = str;
  }

  get innerHTML() {
    return this.textContent;
  }

  set innerHTML(val) {
    this.textContent = val;
  }

  appendChild(child) {
    if (!child) return child;
    if (child.parentNode) {
      child.parentNode.removeChild(child);
    }
    child.parentNode = this;
    this.children.push(child);
    if (this.tagName === "SELECT" && child.tagName === "OPTION") {
      const opts = this.options;
      if (child._selected) {
        this.selectedIndex = opts.indexOf(child);
      } else if (this._selectedIndex === -1 && opts.length === 1) {
        this.selectedIndex = 0;
      }
    }
    return child;
  }

  append(...nodes) {
    for (const node of nodes) {
      if (node && typeof node === "object") {
        this.appendChild(node);
      }
    }
  }

  removeChild(child) {
    const idx = this.children.indexOf(child);
    if (idx === -1) return child;
    this.children.splice(idx, 1);
    child.parentNode = null;
    if (this.tagName === "SELECT") {
      const opts = this.options;
      if (opts.length === 0) {
        this._selectedIndex = -1;
      } else if (this._selectedIndex >= opts.length) {
        this.selectedIndex = opts.length - 1;
      }
    }
    return child;
  }

  replaceChildren(...nodes) {
    for (const child of this.children) {
      child.parentNode = null;
    }
    this.children = [];
    this._selectedIndex = -1;
    this.append(...nodes);
  }

  remove() {
    if (this.parentNode) {
      this.parentNode.removeChild(this);
    }
  }

  setAttribute(name, val) {
    const key = String(name);
    const str = String(val);
    this.attributes.set(key, str);
    if (key === "disabled") this.disabled = true;
    if (key === "hidden") this.hidden = true;
    if (key === "value") this.value = str;
  }

  getAttribute(name) {
    const key = String(name);
    return this.attributes.has(key) ? this.attributes.get(key) : null;
  }

  hasAttribute(name) {
    return this.attributes.has(String(name));
  }

  removeAttribute(name) {
    const key = String(name);
    this.attributes.delete(key);
    if (key === "disabled") this.disabled = false;
    if (key === "hidden") this.hidden = false;
  }

  querySelectorAll(selector) {
    const results = [];
    const visit = (node) => {
      for (const child of node.children) {
        if (matchesSimpleSelector(child, selector)) {
          results.push(child);
        }
        visit(child);
      }
    };
    visit(this);
    return results;
  }

  querySelector(selector) {
    return this.querySelectorAll(selector)[0] ?? null;
  }

  addEventListener(type, fn) {
    if (typeof fn !== "function") return;
    let list = this._listeners.get(type);
    if (!list) {
      list = new Set();
      this._listeners.set(type, list);
    }
    list.add(fn);
  }

  removeEventListener(type, fn) {
    const list = this._listeners.get(type);
    if (list) list.delete(fn);
  }

  dispatchEvent(event) {
    const evt =
      typeof event === "string"
        ? { type: event }
        : { ...event };
    evt.target = this;
    evt.currentTarget = this;
    evt.preventDefault ??= () => {};
    evt.stopPropagation ??= () => {};
    const list = this._listeners.get(evt.type);
    if (list) {
      for (const fn of Array.from(list)) {
        fn(evt);
      }
    }
    return true;
  }

  click() {
    if (this.disabled) return;
    this.dispatchEvent({ type: "click" });
  }
}

function createDomHarness() {
  const saved = {
    document: Object.getOwnPropertyDescriptor(globalThis, "document"),
    window: Object.getOwnPropertyDescriptor(globalThis, "window"),
    performance: Object.getOwnPropertyDescriptor(globalThis, "performance"),
    requestAnimationFrame: Object.getOwnPropertyDescriptor(globalThis, "requestAnimationFrame"),
    cancelAnimationFrame: Object.getOwnPropertyDescriptor(globalThis, "cancelAnimationFrame"),
  };

  const play = new FakeElement("button", "play");
  const clock = new FakeElement("span", "clock");
  clock.textContent = "0.00s";
  const blink = new FakeElement("button", "blink");
  const mood = new FakeElement("select", "mood");
  const neutralOpt = new FakeElement("option");
  neutralOpt.value = "";
  neutralOpt.textContent = "中性";
  mood.appendChild(neutralOpt);

  const wind = new FakeElement("input", "wind");
  wind.setAttribute("type", "range");
  wind.setAttribute("min", "-1");
  wind.setAttribute("max", "1");
  wind.setAttribute("step", "0.01");
  wind.value = "0";

  const elements = { play, clock, blink, mood, wind };

  const docListeners = new Map();
  const winListeners = new Map();
  const rafQueue = new Map();
  let nextRafId = 1;
  let fakeNow = 1000;

  const requestAnimationFrame = (cb) => {
    const id = nextRafId;
    nextRafId += 1;
    rafQueue.set(id, cb);
    return id;
  };

  const cancelAnimationFrame = (id) => {
    rafQueue.delete(id);
  };

  const fakeDocument = {
    hidden: false,
    activeElement: null,
    getElementById(id) {
      return Object.prototype.hasOwnProperty.call(elements, id) ? elements[id] : null;
    },
    createElement(tag) {
      return new FakeElement(tag);
    },
    addEventListener(type, fn) {
      if (typeof fn !== "function") return;
      let list = docListeners.get(type);
      if (!list) {
        list = new Set();
        docListeners.set(type, list);
      }
      list.add(fn);
    },
    removeEventListener(type, fn) {
      const list = docListeners.get(type);
      if (list) list.delete(fn);
    },
  };

  const fakeWindow = {
    matchMedia(query) {
      return {
        matches: false,
        media: String(query),
        addEventListener() {},
        removeEventListener() {},
      };
    },
    addEventListener(type, fn) {
      if (typeof fn !== "function") return;
      let list = winListeners.get(type);
      if (!list) {
        list = new Set();
        winListeners.set(type, list);
      }
      list.add(fn);
    },
    removeEventListener(type, fn) {
      const list = winListeners.get(type);
      if (list) list.delete(fn);
    },
    requestAnimationFrame,
    cancelAnimationFrame,
  };

  const fakePerformance = {
    now() {
      return fakeNow;
    },
  };

  const defineGlobal = (key, value) => {
    Object.defineProperty(globalThis, key, {
      value,
      configurable: true,
      writable: true,
    });
  };

  defineGlobal("document", fakeDocument);
  defineGlobal("window", fakeWindow);
  defineGlobal("performance", fakePerformance);
  defineGlobal("requestAnimationFrame", requestAnimationFrame);
  defineGlobal("cancelAnimationFrame", cancelAnimationFrame);

  async function flushMicrotasks() {
    await new Promise((resolve) => setImmediate(resolve));
    await new Promise((resolve) => setImmediate(resolve));
  }

  async function stepRaf(dtMs = 33) {
    fakeNow += dtMs;
    const callbacks = Array.from(rafQueue.entries());
    rafQueue.clear();
    for (const [, cb] of callbacks) {
      cb(fakeNow);
    }
    await flushMicrotasks();
  }

  function restore() {
    rafQueue.clear();
    for (const [key, desc] of Object.entries(saved)) {
      if (desc) {
        Object.defineProperty(globalThis, key, desc);
      } else {
        delete globalThis[key];
      }
    }
  }

  return {
    elements,
    pendingRafCount: () => rafQueue.size,
    stepRaf,
    flushMicrotasks,
    restore,
  };
}

function makeCancelledError(message = "Request cancelled") {
  const err = new Error(message);
  err.cancelled = true;
  return err;
}

function createMockContext() {
  const listeners = new Set();
  const sent = [];
  const notes = [];
  let sendInterceptor = null;

  let serverState = {
    ok: true,
    asset: "test-asset",
    base: 0,
    time: 0,
    can_undo: false,
    can_redo: false,
    layers: [],
    controls: { yaw: 0.25, blink_l: 0, blink_r: 0 },
    selection: null,
    wind: 0,
    blink: 0,
    mood: "",
  };

  const ctx = {
    state: null,
    meta: null,
    sent,
    notes,

    note(message, isError = false) {
      notes.push({ message: String(message ?? ""), isError: Boolean(isError) });
    },

    onUpdate(fn) {
      listeners.add(fn);
      return () => {
        listeners.delete(fn);
      };
    },

    setSendInterceptor(fn) {
      sendInterceptor = typeof fn === "function" ? fn : null;
    },

    emit(reply, op, source = null) {
      const snapshot = structuredClone(reply);
      serverState = structuredClone(reply);
      if (op === "describe") {
        ctx.meta = snapshot;
      }
      ctx.state = snapshot;
      for (const fn of listeners) {
        fn(snapshot, op, source);
      }
    },

    async send(request, wantFrame = true, source = null) {
      const reqCopy = structuredClone(request);
      if (sendInterceptor) {
        const handled = await sendInterceptor(reqCopy, {
          wantFrame: Boolean(wantFrame),
          source,
        });
        if (handled === true) {
          return ctx.state;
        }
      }
      sent.push({ request: reqCopy, wantFrame: Boolean(wantFrame), source });

      if (reqCopy.op === "adjust") {
        if (typeof reqCopy.wind === "number") {
          serverState.wind = reqCopy.wind;
        }
        if (typeof reqCopy.blink === "number") {
          serverState.blink = reqCopy.blink;
        }
      } else if (reqCopy.op === "pose") {
        const weights = reqCopy.intent?.weights;
        if (!weights || typeof weights !== "object") {
          serverState.mood = "";
        } else {
          const active = Object.entries(weights).filter(([, v]) => Number(v) !== 0);
          if (active.length === 0) {
            serverState.mood = "";
          } else if (active.length === 1 && Number(active[0][1]) === 1) {
            serverState.mood = active[0][0];
          } else {
            serverState.mood = null;
          }
        }
      } else if (reqCopy.op === "step") {
        const dt = typeof reqCopy.dt === "number" && Number.isFinite(reqCopy.dt) ? reqCopy.dt : 0;
        serverState.time = Number((serverState.time + dt).toFixed(6));
      }

      const reply = structuredClone(serverState);
      ctx.state = reply;
      for (const fn of listeners) {
        fn(reply, reqCopy.op, source);
      }
      return reply;
    },
  };

  return ctx;
}

test("transport backfills wind/mood/presets, uses adjust for blink and wind, and pose only for mood", async (t) => {
  const dom = createDomHarness();
  t.after(() => dom.restore());

  const { setupTransport } = await import("../transport.js");
  const ctx = createMockContext();
  setupTransport(ctx);

  const presets = ["joy", "focus"];

  // Initial describe provides available presets and channels.
  ctx.emit(
    {
      ok: true,
      asset: "test-asset",
      base: 0,
      time: 0,
      can_undo: false,
      can_redo: false,
      layers: [],
      controls: { yaw: 0, blink_l: 0, blink_r: 0 },
      selection: null,
      wind: 0,
      blink: 0,
      mood: "joy",
      size: [64, 64],
      parts: {},
      channels: { yaw: [-1, 1], blink_l: [0, 1], blink_r: [0, 1] },
      presets,
    },
    "describe",
  );

  // Loading a project with non-zero wind and mixed mood (null) must backfill UI without sending requests.
  ctx.emit(
    {
      ok: true,
      asset: "test-asset",
      base: 1,
      time: 1.25,
      can_undo: false,
      can_redo: false,
      layers: [],
      controls: { yaw: 0.25, blink_l: 0, blink_r: 0 },
      selection: null,
      wind: 0.28,
      blink: 0,
      mood: null,
    },
    "load",
  );

  assert.equal(ctx.sent.length, 0, "loading state must not emit pose or adjust requests");
  assert.ok(
    Math.abs(Number(dom.elements.wind.value) - 0.28) < 1e-6,
    `expected wind input to backfill 0.28, got ${dom.elements.wind.value}`,
  );
  assert.equal(dom.elements.clock.textContent, "1.25s");

  const moodOptionValues = dom.elements.mood.options.map((opt) => opt.value);
  for (const preset of presets) {
    assert.ok(
      moodOptionValues.includes(preset),
      `expected mood select to include preset "${preset}", got [${moodOptionValues.join(", ")}]`,
    );
  }
  assert.ok(
    !presets.includes(dom.elements.mood.value),
    `expected mixed mood (null) not to select a preset, got "${dom.elements.mood.value}"`,
  );

  // Clicking blink and advancing fake rAF frames must send adjust with blink down to 0, never pose.
  dom.elements.blink.click();
  for (let frame = 0; frame < 16; frame += 1) {
    if (dom.pendingRafCount() === 0) break;
    await dom.stepRaf(33);
    const blinkAdjusts = ctx.sent
      .map((entry) => entry.request)
      .filter((req) => req.op === "adjust" && typeof req.blink === "number");
    const sawPositive = blinkAdjusts.some((req) => req.blink > 0);
    const endedAtZero =
      blinkAdjusts.length > 0 && blinkAdjusts[blinkAdjusts.length - 1].blink === 0;
    if (sawPositive && endedAtZero && !dom.elements.blink.disabled) {
      break;
    }
  }

  const blinkPhaseReqs = ctx.sent.map((entry) => entry.request);
  assert.equal(
    blinkPhaseReqs.some((req) => req.op === "pose"),
    false,
    "blink sequence must never send pose",
  );

  const blinkAdjusts = blinkPhaseReqs.filter(
    (req) => req.op === "adjust" && typeof req.blink === "number",
  );
  assert.ok(
    blinkAdjusts.length >= 2,
    `expected multiple adjust requests with blink, got ${blinkAdjusts.length}`,
  );
  assert.ok(
    blinkAdjusts.some((req) => req.blink > 0 && req.blink <= 1),
    "expected at least one positive blink value during blink sequence",
  );
  assert.equal(
    blinkAdjusts[blinkAdjusts.length - 1].blink,
    0,
    "expected blink sequence to release blink back to 0",
  );
  for (const req of blinkAdjusts) {
    if (req.wind !== undefined) {
      assert.ok(
        Math.abs(req.wind - 0.28) < 1e-6,
        `blink adjust must preserve wind 0.28, got ${req.wind}`,
      );
    }
  }
  assert.ok(
    blinkPhaseReqs.some((req) => req.op === "step"),
    "expected blink sequence to advance simulation via step",
  );
  assert.equal(dom.elements.blink.disabled, false, "blink button should re-enable after completion");

  // Changing wind must send adjust with the updated wind value, not pose.
  const windStart = ctx.sent.length;
  dom.elements.wind.value = "-0.45";
  dom.elements.wind.dispatchEvent({ type: "input" });
  await dom.flushMicrotasks();
  await dom.stepRaf(33);
  await dom.stepRaf(33);

  const windPhaseReqs = ctx.sent.slice(windStart).map((entry) => entry.request);
  assert.equal(
    windPhaseReqs.some((req) => req.op === "pose"),
    false,
    "wind change must not send pose",
  );
  const windAdjust = windPhaseReqs.find(
    (req) => req.op === "adjust" && typeof req.wind === "number",
  );
  assert.ok(windAdjust, "expected wind change to send adjust with wind");
  assert.ok(
    Math.abs(windAdjust.wind - -0.45) < 1e-6,
    `expected adjust wind to be -0.45, got ${windAdjust.wind}`,
  );

  // Changing mood explicitly must send pose with the chosen preset weight.
  const moodStart = ctx.sent.length;
  dom.elements.mood.value = "joy";
  dom.elements.mood.dispatchEvent({ type: "change" });
  await dom.flushMicrotasks();
  await dom.stepRaf(33);
  await dom.stepRaf(33);

  const moodPhaseReqs = ctx.sent.slice(moodStart).map((entry) => entry.request);
  const poseReq = moodPhaseReqs.find((req) => req.op === "pose");
  assert.ok(poseReq, "expected explicit mood change to send pose");
  assert.equal(
    poseReq.intent?.weights?.joy,
    1,
    `expected pose intent.weights.joy to be 1, got ${JSON.stringify(poseReq.intent)}`,
  );
});

function makeState(overrides = {}) {
  return {
    ok: true,
    asset: "test-asset",
    base: 1,
    time: 1.0,
    can_undo: false,
    can_redo: false,
    layers: [],
    controls: { yaw: 0.25, blink_l: 0, blink_r: 0 },
    selection: null,
    wind: 0,
    blink: 0,
    mood: "",
    ...overrides,
  };
}

async function setupLoadedTransport(t, loadOverrides = {}) {
  const dom = createDomHarness();
  t.after(() => dom.restore());

  const { setupTransport } = await import("../transport.js");
  const ctx = createMockContext();
  setupTransport(ctx);

  ctx.emit(
    makeState({
      ...(loadOverrides.asset ? { asset: loadOverrides.asset } : {}),
      base: 0,
      time: 0,
      size: [64, 64],
      parts: {},
      channels: { yaw: [-1, 1], blink_l: [0, 1], blink_r: [0, 1] },
      presets: ["joy", "focus"],
    }),
    "describe",
  );
  ctx.emit(makeState(loadOverrides), "load");
  return { dom, ctx };
}

function interceptCancel(ctx, predicate, { emitState, emitOp, message } = {}) {
  const cancelled = [];
  ctx.setSendInterceptor((req) => {
    if (!predicate(req)) return;
    cancelled.push(req);
    ctx.setSendInterceptor(null);
    if (emitState) ctx.emit(emitState, emitOp);
    throw makeCancelledError(message);
  });
  return cancelled;
}

test("cancelled queued wind adjust and mood pose recover on next frame after undo", async (t) => {
  const { dom, ctx } = await setupLoadedTransport(t, { can_undo: true });

  // Cancel one queued unsent user wind adjust behind undo (same generation).
  const cancelledWind = interceptCancel(
    ctx,
    (req) => req.op === "adjust" && typeof req.wind === "number",
    {
      emitState: makeState({ base: 2, can_undo: false, can_redo: true }),
      emitOp: "undo",
      message: "Cancelled queued wind adjust by undo",
    },
  );

  dom.elements.wind.value = "0.62";
  dom.elements.wind.dispatchEvent({ type: "input" });
  await dom.stepRaf(33);

  assert.equal(cancelledWind.length, 1);
  assert.ok(Math.abs(cancelledWind[0].wind - 0.62) < 1e-6);
  assert.equal(ctx.sent.length, 0, "cancelled wind adjust must not reach server or trigger step");
  assert.ok(dom.pendingRafCount() > 0, "transport must schedule next frame to recover wind");

  // Next frame must recover the preserved wind intent and send adjust + step.
  await dom.stepRaf(33);

  const windReqs = ctx.sent.map((entry) => entry.request);
  assert.equal(windReqs.some((req) => req.op === "pose"), false);
  const recoveredWind = windReqs.find((req) => req.op === "adjust" && typeof req.wind === "number");
  assert.ok(recoveredWind && Math.abs(recoveredWind.wind - 0.62) < 1e-6);
  assert.ok(windReqs.some((req) => req.op === "step"));
  assert.ok(Math.abs(Number(dom.elements.wind.value) - 0.62) < 1e-6);

  // Cancel one queued unsent user mood pose behind undo (same generation).
  const moodStart = ctx.sent.length;
  const cancelledMood = interceptCancel(ctx, (req) => req.op === "pose", {
    emitState: { ...ctx.state, base: 3, can_undo: false, can_redo: true },
    emitOp: "undo",
    message: "Cancelled queued mood pose by undo",
  });

  dom.elements.mood.value = "joy";
  dom.elements.mood.dispatchEvent({ type: "change" });
  await dom.stepRaf(33);

  assert.equal(cancelledMood.length, 1);
  assert.equal(cancelledMood[0].intent?.weights?.joy, 1);
  assert.equal(ctx.sent.length, moodStart, "cancelled mood pose must not reach server or step");
  assert.ok(dom.pendingRafCount() > 0, "transport must schedule next frame to recover mood");

  // Next frame must recover the preserved mood intent and send pose + step.
  await dom.stepRaf(33);

  const moodReqs = ctx.sent.slice(moodStart).map((entry) => entry.request);
  const recoveredPose = moodReqs.find((req) => req.op === "pose");
  assert.equal(recoveredPose?.intent?.weights?.joy, 1);
  assert.ok(moodReqs.some((req) => req.op === "step"));
});

test("cancelled queued wind adjust and mood pose do not leak old state after real load", async (t) => {
  const { dom, ctx } = await setupLoadedTransport(t, { asset: "project-a", wind: 0.1 });

  // Case 1: load publishes before the queued wind adjust rejects with err.cancelled = true.
  const cancelledWind = interceptCancel(
    ctx,
    (req) => req.op === "adjust" && typeof req.wind === "number",
    {
      emitState: makeState({ asset: "project-b", base: 10, time: 2.5, wind: -0.3, mood: "joy" }),
      emitOp: "load",
      message: "Cancelled queued wind adjust by load",
    },
  );

  dom.elements.wind.value = "0.85";
  dom.elements.wind.dispatchEvent({ type: "input" });
  await dom.stepRaf(33);
  await dom.stepRaf(33);
  await dom.stepRaf(33);

  assert.equal(cancelledWind.length, 1);
  assert.equal(ctx.sent.length, 0, "real load must not resend old project wind or step");
  assert.equal(dom.pendingRafCount(), 0);
  assert.ok(Math.abs(Number(dom.elements.wind.value) - -0.3) < 1e-6);
  assert.equal(dom.elements.mood.value, "joy");
  assert.equal(dom.elements.clock.textContent, "2.50s");

  // Case 2: queued mood pose rejects with err.cancelled = true right before load publishes.
  const cancelledMood = interceptCancel(ctx, (req) => req.op === "pose", {
    message: "Cancelled queued mood pose ahead of load",
  });

  dom.elements.mood.value = "focus";
  dom.elements.mood.dispatchEvent({ type: "change" });
  await dom.stepRaf(33);
  assert.equal(cancelledMood.length, 1);

  ctx.emit(makeState({ asset: "project-c", base: 20, time: 4.0, wind: 0.15, mood: "" }), "load");
  await dom.stepRaf(33);
  await dom.stepRaf(33);

  assert.equal(ctx.sent.length, 0, "real load must discard deferred mood intent");
  assert.equal(dom.pendingRafCount(), 0);
  assert.equal(dom.elements.mood.value, "");
  assert.ok(Math.abs(Number(dom.elements.wind.value) - 0.15) < 1e-6);
  assert.equal(dom.elements.clock.textContent, "4.00s");
});
