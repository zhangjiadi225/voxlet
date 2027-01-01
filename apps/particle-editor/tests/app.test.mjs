// Node 22+ unit tests for apps/particle-editor/app.js queueing, save flush, and source passthrough.

import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";

const APP_SOURCE = fs.readFileSync(new URL("../app.js", import.meta.url), "utf8");
let nextHookId = 0;

function deferred() {
  let resolve;
  let reject;
  const promise = new Promise((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const settle = (p) =>
  p.then(
    (value) => ({ status: "fulfilled", value }),
    (reason) => ({ status: "rejected", reason }),
  );

const flush = async (turns = 4) => {
  for (let i = 0; i < turns; i += 1) await new Promise((r) => setImmediate(r));
};

const toDataUrl = (code) =>
  `data:text/javascript;base64,${Buffer.from(code, "utf8").toString("base64")}`;

function stubElement(value = "") {
  const listeners = Object.create(null);
  return {
    value,
    disabled: false,
    dataset: {},
    textContent: "",
    classList: { add() {}, remove() {}, toggle() {} },
    appendChild() {},
    addEventListener(type, fn) {
      (listeners[type] ??= []).push(fn);
    },
    click() {
      if (!this.disabled) for (const fn of listeners.click ?? []) fn({ target: this });
    },
  };
}

function baseReply(overrides = {}) {
  return {
    ok: true,
    asset: "a",
    base: 1,
    time: 0,
    can_undo: false,
    can_redo: false,
    layers: [],
    controls: {},
    selection: { key: { asset: "a", element: { kind: "pixel", x: 1, y: 1 } } },
    wind: 0,
    blink: 0,
    mood: "",
    projects: ["next.vxedit"],
    ...overrides,
  };
}

async function createHarness(t, { onPost, onImage } = {}) {
  const prevDoc = Object.getOwnPropertyDescriptor(globalThis, "document");
  const prevWin = Object.getOwnPropertyDescriptor(globalThis, "window");

  const elements = {
    title: stubElement(),
    undo: stubElement(),
    redo: stubElement(),
    project: stubElement("draft"),
    projects: stubElement(),
    load: stubElement(),
    save: stubElement(),
    status: stubElement(),
  };

  Object.defineProperty(globalThis, "document", {
    configurable: true,
    writable: true,
    value: {
      readyState: "complete",
      title: "",
      getElementById: (id) => elements[id] ?? null,
      createElement: () => stubElement(),
      addEventListener() {},
    },
  });
  Object.defineProperty(globalThis, "window", {
    configurable: true,
    writable: true,
    value: {
      location: { search: "" },
      confirm: () => true,
      addEventListener() {},
    },
  });

  const hookKey = `__voxletAppTest_${++nextHookId}__`;
  const posted = [];
  const updates = [];
  const ready = deferred();
  let ctx = null;
  let bootstrapped = false;

  globalThis[hookKey] = {
    async post(path, payload) {
      assert.equal(path, "/api");
      const copy = structuredClone(payload);
      posted.push(copy);
      if (!bootstrapped && copy.op === "describe") {
        bootstrapped = true;
        return baseReply();
      }
      return onPost ? onPost(copy) : baseReply();
    },
    async image(url) {
      return onImage ? onImage(url) : { width: 64, height: 64, url, close() {} };
    },
    setupStage(c) {
      ctx = c;
    },
    setupInspector(c) {
      ctx = c;
      c.onUpdate((reply, op, source) => {
        updates.push({ reply, op, source });
        if (op === "describe") ready.resolve();
      });
    },
    setupAssistant() {},
    setupTransport() {},
  };

  t.after(() => {
    delete globalThis[hookKey];
    if (prevDoc) Object.defineProperty(globalThis, "document", prevDoc);
    else delete globalThis.document;
    if (prevWin) Object.defineProperty(globalThis, "window", prevWin);
    else delete globalThis.window;
  });

  const k = JSON.stringify(hookKey);
  const stubs = {
    api: toDataUrl(
      `export const post = (...a) => globalThis[${k}].post(...a);` +
        `export const image = (...a) => globalThis[${k}].image(...a);`,
    ),
    stage: toDataUrl(`export const setupStage = (c) => globalThis[${k}].setupStage(c);`),
    inspector: toDataUrl(`export const setupInspector = (c) => globalThis[${k}].setupInspector(c);`),
    assistant: toDataUrl(`export const setupAssistant = (c) => globalThis[${k}].setupAssistant(c);`),
    transport: toDataUrl(`export const setupTransport = (c) => globalThis[${k}].setupTransport(c);`),
  };

  const rewritten = APP_SOURCE.replace(
    /(from\s+)(["'])\.\/(api|stage|inspector|assistant|transport)\.js\2/g,
    (_, pre, q, name) => `${pre}${q}${stubs[name]}${q}`,
  );
  await import(toDataUrl(rewritten));
  await ready.promise;
  await flush();

  posted.length = 0;
  updates.length = 0;
  return { ctx, elements, posted, updates };
}

test("cancels stale ops during in-flight load and frame decode, then runs fresh step", async (t) => {
  const loadPostStarted = deferred();
  const loadPost = deferred();
  const loadImgStarted = deferred();
  const loadImg = deferred();

  const { ctx, posted, updates } = await createHarness(t, {
    async onPost(req) {
      if (req.op === "load") {
        loadPostStarted.resolve();
        return loadPost.promise;
      }
      if (req.op === "step") {
        return baseReply({ asset: "b", base: 2, time: req.dt, frame_url: "/f/3", render_id: 3 });
      }
      return baseReply({ asset: "b", base: 2 });
    },
    async onImage(url) {
      if (url === "/f/2") {
        loadImgStarted.resolve();
        return loadImg.promise;
      }
      return { width: 64, height: 64, url, close() {} };
    },
  });

  const loadP = settle(ctx.send({ op: "load", name: "next.vxedit" }, true));
  await loadPostStarted.promise;

  // Window 1: queued behind in-flight load HTTP request.
  const staleStepP = settle(ctx.send({ op: "step", dt: 0.03 }, true));
  const staleAdjustP = settle(ctx.send({ op: "adjust", wind: 0.4 }, false));

  loadPost.resolve(baseReply({ asset: "b", base: 2, selection: null, frame_url: "/f/2", render_id: 2 }));
  await loadImgStarted.promise;
  assert.equal(updates.some((u) => u.op === "load"), false);

  // Window 2: queued after load reply arrived but before frame decode and listener publish.
  const stalePoseP = settle(ctx.send({ op: "pose", intent: { weights: { joy: 1 } } }, false));

  const bitmap = { width: 64, height: 64, url: "/f/2", close() {} };
  loadImg.resolve(bitmap);

  const [loadRes, ...staleRes] = await Promise.all([loadP, staleStepP, staleAdjustP, stalePoseP]);
  assert.equal(loadRes.status, "fulfilled");
  assert.equal(ctx.bitmap, bitmap);
  assert.equal(ctx.bitmapRenderId, 2);
  for (const res of staleRes) {
    assert.equal(res.status, "rejected");
    assert.equal(res.reason?.cancelled, true);
  }
  assert.deepEqual(posted.map((r) => r.op), ["load"]);

  const fresh = await ctx.send({ op: "step", dt: 0.05 }, true);
  assert.equal(fresh.time, 0.05);
  assert.deepEqual(posted.map((r) => r.op), ["load", "step"]);
  assert.equal(ctx.bitmapRenderId, 3);
});

test("save awaits flushInspector and aborts when flushInspector rejects", async (t) => {
  const events = [];
  const flushStarted = deferred();
  const flushGate = deferred();
  const saveDone = deferred();

  const { ctx, elements, posted } = await createHarness(t, {
    async onPost(req) {
      events.push(`post:${req.op}`);
      if (req.op === "describe") saveDone.resolve();
      return baseReply({ projects: ["draft.vxedit"] });
    },
  });

  ctx.flushInspector = async () => {
    events.push("flush:start");
    flushStarted.resolve();
    await flushGate.promise;
    events.push("flush:done");
  };

  elements.save.click();
  await flushStarted.promise;
  await flush();
  assert.equal(posted.some((r) => r.op === "save"), false);

  flushGate.resolve();
  await saveDone.promise;
  await flush();
  assert.deepEqual(events.slice(0, 3), ["flush:start", "flush:done", "post:save"]);
  assert.equal(posted[0].name, "draft.vxedit");
  assert.equal(elements.save.disabled, false);

  posted.length = 0;
  let failedCalls = 0;
  ctx.flushInspector = async () => {
    failedCalls += 1;
    throw new Error("flush failed");
  };

  elements.save.click();
  await flush();
  assert.equal(failedCalls, 1);
  assert.equal(posted.some((r) => r.op === "save"), false);
  assert.equal(elements.save.disabled, false);
});

test("passes frontend-only source through send and applyLayer without sending it to server", async (t) => {
  const { ctx, posted, updates } = await createHarness(t, {
    async onPost(req) {
      return baseReply({ base: req.op === "apply" ? 2 : 1 });
    },
  });

  await ctx.send({ op: "step", dt: 0.02 }, false, "transport");
  assert.equal("source" in posted[0], false);
  assert.equal(updates.at(-1)?.op, "step");
  assert.equal(updates.at(-1)?.source, "transport");

  await ctx.applyLayer({ key: { asset: "a", element: { kind: "pixel", x: 1, y: 1 } } }, "inspector");
  assert.equal(posted[1].op, "apply");
  assert.equal("source" in posted[1], false);
  assert.equal(updates.at(-1)?.op, "apply");
  assert.equal(updates.at(-1)?.source, "inspector");
});
