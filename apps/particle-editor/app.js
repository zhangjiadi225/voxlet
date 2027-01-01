import { post, image } from "./api.js";
import { setupStage } from "./stage.js";
import { setupInspector } from "./inspector.js";
import { setupAssistant } from "./assistant.js";
import { setupTransport } from "./transport.js";

// Operations that require optimistic concurrency control via the `base` revision.
const GUARDED_OPS = new Set([
  "apply",
  "remove",
  "clear",
  "undo",
  "redo",
  "load",
]);

// History and file-switch operations supersede any queued unsent requests.
const SWITCH_OPS = new Set(["undo", "redo", "load"]);

// Selection-switch operations change the active target particle.
const SELECTION_OPS = new Set(["select", "pick", "pick_frame"]);

const PROJECT_EXT = ".vxedit";
const MAX_PROJECT_FILENAME_LEN = 80;
const SAFE_PROJECT_BASENAME_RE = /^[A-Za-z0-9_-]+$/;
const BACKGROUND_PART_RE = /(^|[_\-\s])(bg|background|backdrop)($|[_\-\s])/i;

function cloneValue(value) {
  if (typeof structuredClone === "function") {
    return structuredClone(value);
  }
  return JSON.parse(JSON.stringify(value));
}

function sameParticleKey(a, b) {
  if (!a || !b) {
    return false;
  }
  if (a.asset !== b.asset) {
    return false;
  }
  const ea = a.element;
  const eb = b.element;
  if (!ea || !eb || ea.kind !== eb.kind) {
    return false;
  }
  if (ea.kind === "pixel") {
    return ea.x === eb.x && ea.y === eb.y;
  }
  return JSON.stringify(ea) === JSON.stringify(eb);
}

function isEditableTarget(target) {
  if (!target || typeof target !== "object") {
    return false;
  }
  if (target.isContentEditable) {
    return true;
  }
  const tag = typeof target.tagName === "string" ? target.tagName.toUpperCase() : "";
  if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") {
    return true;
  }
  if (typeof target.closest === "function") {
    return Boolean(target.closest("input, textarea, select, [contenteditable='true']"));
  }
  return false;
}

function normalizeProjectFilename(rawName) {
  const trimmed = String(rawName ?? "").trim();
  const base = trimmed.endsWith(PROJECT_EXT)
    ? trimmed.slice(0, -PROJECT_EXT.length)
    : trimmed;
  if (!base) {
    throw new Error("请输入项目名称");
  }
  if (!SAFE_PROJECT_BASENAME_RE.test(base)) {
    throw new Error("项目名称仅支持英文字母、数字、下划线和连字符");
  }
  const filename = `${base}${PROJECT_EXT}`;
  if (filename.length > MAX_PROJECT_FILENAME_LEN) {
    throw new Error(`项目文件名长度不能超过 ${MAX_PROJECT_FILENAME_LEN} 个字符`);
  }
  return { base, filename };
}

function stripProjectExtension(filename) {
  const value = String(filename ?? "");
  return value.endsWith(PROJECT_EXT)
    ? value.slice(0, -PROJECT_EXT.length)
    : value;
}

function isBackgroundPartName(name) {
  const text = String(name ?? "").trim();
  return BACKGROUND_PART_RE.test(text) || text.includes("背景");
}

function chooseDefaultPart(meta) {
  const parts = meta?.parts;
  if (!parts || typeof parts !== "object") {
    return null;
  }
  const entries = Object.entries(parts).filter(([, key]) => Boolean(key));
  if (entries.length === 0) {
    return null;
  }

  // Prefer explicit URL query parameter `?part=<name>` when present and valid.
  const params = new URLSearchParams(window.location.search);
  const requestedPart = params.get("part")?.trim();
  if (requestedPart && Object.prototype.hasOwnProperty.call(parts, requestedPart) && parts[requestedPart]) {
    return { name: requestedPart, key: parts[requestedPart] };
  }

  // Otherwise prefer non-background parts and pick the representative point closest to canvas center.
  const nonBackground = entries.filter(([name]) => !isBackgroundPartName(name));
  const candidates = nonBackground.length > 0 ? nonBackground : entries;

  const size = Array.isArray(meta?.size) ? meta.size : null;
  const cx = size && Number.isFinite(size[0]) ? size[0] * 0.5 : null;
  const cy = size && Number.isFinite(size[1]) ? size[1] * 0.5 : null;

  if (cx === null || cy === null) {
    const [name, key] = candidates[0];
    return { name, key };
  }

  let best = null;
  let bestDistSq = Number.POSITIVE_INFINITY;
  for (const [name, key] of candidates) {
    const el = key?.element;
    if (el && Number.isFinite(el.x) && Number.isFinite(el.y)) {
      const dx = el.x - cx;
      const dy = el.y - cy;
      const distSq = dx * dx + dy * dy;
      if (distSq < bestDistSq) {
        bestDistSq = distSq;
        best = { name, key };
      }
    }
  }

  if (best) {
    return best;
  }
  const [name, key] = candidates[0];
  return { name, key };
}

function createApp() {
  const titleEl = document.getElementById("title");
  const undoBtn = document.getElementById("undo");
  const redoBtn = document.getElementById("redo");
  const projectInput = document.getElementById("project");
  const projectsSelect = document.getElementById("projects");
  const loadBtn = document.getElementById("load");
  const saveBtn = document.getElementById("save");
  const statusEl = document.getElementById("status");

  const listeners = new Set();
  let requestQueue = Promise.resolve();
  let switchEpoch = 0;
  let completedSwitchEpoch = 0;
  let completedSelectionEpoch = 0;
  let actionBusy = false;
  let boundProjectFilename = null;

  const ctx = {
    state: null,
    meta: null,
    bitmap: null,
    bitmapRenderId: null,
    flushInspector: null,

    note(message, isError = false) {
      if (!statusEl) {
        return;
      }
      const text = message ? String(message) : "";
      statusEl.textContent = text;
      statusEl.dataset.error = isError ? "true" : "false";
      statusEl.classList.toggle("error", Boolean(isError));
      statusEl.classList.toggle("muted", !isError && !text);
    },

    onUpdate(fn) {
      if (typeof fn === "function") {
        listeners.add(fn);
      }
      return () => {
        listeners.delete(fn);
      };
    },

    send(request, wantFrame = true, source = null) {
      const op = request && typeof request === "object" ? request.op : null;
      const isSwitchOp = typeof op === "string" && SWITCH_OPS.has(op);
      const isSelectionOp = typeof op === "string" && SELECTION_OPS.has(op);
      const isEditOp = typeof op === "string" && GUARDED_OPS.has(op) && !isSwitchOp;
      if (isSwitchOp) {
        switchEpoch += 1;
      }
      const enqueuedEpoch = switchEpoch;
      const enqueuedCompletedSwitchEpoch = completedSwitchEpoch;
      const enqueuedCompletedSelectionEpoch = completedSelectionEpoch;
      const enqueuedSelectionKey =
        isEditOp && ctx.state?.selection?.key ? cloneValue(ctx.state.selection.key) : null;

      const run = requestQueue.then(async () => {
        if (!request || typeof request !== "object" || !request.op) {
          throw new Error("无效的编辑器请求");
        }

        if (enqueuedEpoch !== switchEpoch) {
          const err = new Error("请求已被历史或文件切换取消");
          err.cancelled = true;
          throw err;
        }

        // Cancel any request enqueued before the latest completed history/file switch
        // finished publishing its response to listeners (including while its frame decoded).
        if (enqueuedCompletedSwitchEpoch !== completedSwitchEpoch) {
          const err = new Error("历史或文件已切换，已取消旧目标请求");
          err.cancelled = true;
          throw err;
        }

        if (isEditOp) {
          if (
            enqueuedCompletedSelectionEpoch !== completedSelectionEpoch ||
            (enqueuedSelectionKey && !sameParticleKey(enqueuedSelectionKey, ctx.state?.selection?.key))
          ) {
            const err = new Error("选区已切换，已取消旧目标编辑");
            err.cancelled = true;
            throw err;
          }
        }

        const payload = { ...request };
        delete payload.frame;

        // Resolve optimistic base at execution time only when caller omitted it;
        // explicit bases (such as AI proposals) are never relaxed.
        if (GUARDED_OPS.has(payload.op) && payload.base == null) {
          payload.base = ctx.state?.base ?? 0;
        }
        payload.want_frame = payload.op === "save" ? false : Boolean(wantFrame);

        const reply = await post("/api", payload);

        // Commit server state immediately after a successful API response so
        // frame download failures never leave local `base` or UI out of sync.
        if (payload.op === "describe") {
          ctx.meta = reply;
        }
        ctx.state = reply;

        let frameError = null;
        if (reply.frame_url) {
          try {
            const nextBitmap = await image(reply.frame_url);
            if (nextBitmap) {
              const prevBitmap = ctx.bitmap;
              const nextRenderId =
                typeof reply.render_id === "number" &&
                Number.isSafeInteger(reply.render_id) &&
                reply.render_id > 0
                  ? reply.render_id
                  : null;
              // Atomically update bitmap and its render_id only after frame decode succeeds.
              ctx.bitmap = nextBitmap;
              ctx.bitmapRenderId = nextRenderId;
              if (prevBitmap && prevBitmap !== nextBitmap && typeof prevBitmap.close === "function") {
                try {
                  prevBitmap.close();
                } catch {
                  // Ignore close errors on already-released bitmaps.
                }
              }
            }
          } catch (err) {
            frameError = err;
          }
        }

        for (const fn of listeners) {
          try {
            fn(reply, payload.op, source);
          } catch (err) {
            console.error("Update listener failed:", err);
          }
        }

        // Advance completed epochs only after frame decode and listener publication
        // so requests queued from stale UI while a switch is in flight are rejected.
        if (isSwitchOp) {
          completedSwitchEpoch += 1;
        }
        if (isSelectionOp) {
          completedSelectionEpoch += 1;
        }

        if (frameError) {
          const detail = frameError instanceof Error ? frameError.message : String(frameError);
          throw new Error(
            detail
              ? `状态已更新，但画面帧下载失败，请重新取帧：${detail}`
              : "状态已更新，但画面帧下载失败，请重新取帧"
          );
        }

        return reply;
      });

      // Keep the serialization chain alive even if this request rejects.
      requestQueue = run.catch(() => {});

      return run.catch((err) => {
        if (!err || !err.cancelled) {
          const message = err instanceof Error ? err.message : String(err);
          ctx.note(message || "请求失败", true);
        }
        throw err;
      });
    },

    getLayer() {
      const selectedKey = ctx.state?.selection?.key;
      if (!selectedKey) {
        return null;
      }
      const layers = Array.isArray(ctx.state?.layers) ? ctx.state.layers : [];
      const existing = layers.find((layer) => sameParticleKey(layer?.key, selectedKey));
      if (existing) {
        return cloneValue(existing);
      }
      return {
        key: cloneValue(selectedKey),
        radius: 90,
        color: null,
        shape: null,
        motion: null,
      };
    },

    async applyLayer(layer, source = null) {
      if (!layer || !layer.key) {
        const err = new Error("缺少有效的粒子图层数据");
        ctx.note(err.message, true);
        throw err;
      }
      return ctx.send({ op: "apply", layers: [layer] }, true, source);
    },
  };

  function syncProjectsList(preferredFilename = null) {
    if (!projectsSelect) {
      return;
    }
    const projects = Array.isArray(ctx.meta?.projects) ? ctx.meta.projects : [];
    const previous = preferredFilename || projectsSelect.value;

    projectsSelect.textContent = "";
    if (projects.length === 0) {
      const emptyOpt = document.createElement("option");
      emptyOpt.value = "";
      emptyOpt.textContent = "暂无已保存项目";
      projectsSelect.appendChild(emptyOpt);
      projectsSelect.value = "";
    } else {
      for (const name of projects) {
        const opt = document.createElement("option");
        opt.value = name;
        opt.textContent = name;
        projectsSelect.appendChild(opt);
      }
      if (previous && projects.includes(previous)) {
        projectsSelect.value = previous;
      } else {
        projectsSelect.value = projects[0];
      }
    }
    syncHeaderControls();
  }

  function syncHeaderControls() {
    if (titleEl && typeof ctx.meta?.title === "string" && ctx.meta.title.trim()) {
      titleEl.textContent = ctx.meta.title;
      document.title = `${ctx.meta.title} - Voxlet`;
    }
    if (undoBtn) {
      undoBtn.disabled = actionBusy || !ctx.state?.can_undo;
    }
    if (redoBtn) {
      redoBtn.disabled = actionBusy || !ctx.state?.can_redo;
    }
    if (saveBtn) {
      saveBtn.disabled = actionBusy || !ctx.state;
    }
    if (loadBtn) {
      const hasProject = Boolean(projectsSelect?.value || projectInput?.value?.trim());
      loadBtn.disabled = actionBusy || !ctx.state || !hasProject;
    }
  }

  async function runHeaderAction(task) {
    if (actionBusy) {
      return;
    }
    actionBusy = true;
    syncHeaderControls();
    try {
      await task();
    } finally {
      actionBusy = false;
      syncHeaderControls();
    }
  }

  async function handleUndo() {
    if (!ctx.state?.can_undo) {
      return;
    }
    await runHeaderAction(async () => {
      await ctx.send({ op: "undo" }, true);
      ctx.note("已撤销");
    });
  }

  async function handleRedo() {
    if (!ctx.state?.can_redo) {
      return;
    }
    await runHeaderAction(async () => {
      await ctx.send({ op: "redo" }, true);
      ctx.note("已重做");
    });
  }

  async function handleSave() {
    if (actionBusy) {
      return;
    }
    let normalized;
    try {
      normalized = normalizeProjectFilename(projectInput?.value || "draft");
    } catch (err) {
      ctx.note(err instanceof Error ? err.message : String(err), true);
      return;
    }

    const existingProjects = Array.isArray(ctx.meta?.projects) ? ctx.meta.projects : [];
    const willOverwriteOther =
      existingProjects.includes(normalized.filename) &&
      normalized.filename !== boundProjectFilename;
    if (willOverwriteOther) {
      const confirmed = window.confirm(
        `工程“${normalized.filename}”已存在，是否覆盖原文件？`
      );
      if (!confirmed) {
        ctx.note(`已取消覆盖 ${normalized.filename}`);
        return;
      }
    }

    await runHeaderAction(async () => {
      // Flush any pending inspector edits before saving; abort save on failure.
      if (typeof ctx.flushInspector === "function") {
        try {
          await ctx.flushInspector();
        } catch (err) {
          const detail = err instanceof Error ? err.message : String(err);
          ctx.note(
            detail
              ? `保存前提交未保存编辑失败，已阻止保存：${detail}`
              : "保存前提交未保存编辑失败，已阻止保存",
            true
          );
          return;
        }
      }
      await ctx.send({ op: "save", name: normalized.filename }, false);
      // Bind filename only after save succeeds on the server.
      boundProjectFilename = normalized.filename;
      if (projectInput) {
        projectInput.value = normalized.base;
      }
      // Refresh project list and read back canonical state after saving.
      await ctx.send({ op: "describe" }, false);
      syncProjectsList(normalized.filename);
      ctx.note(`已保存 ${normalized.filename}`);
    });
  }

  async function handleLoad() {
    const selected = projectsSelect?.value?.trim();
    let filename = selected;
    let base = selected ? stripProjectExtension(selected) : "";

    if (!filename) {
      try {
        const normalized = normalizeProjectFilename(projectInput?.value || "");
        filename = normalized.filename;
        base = normalized.base;
      } catch (err) {
        ctx.note(err instanceof Error ? err.message : String(err), true);
        return;
      }
    }

    await runHeaderAction(async () => {
      await ctx.send({ op: "load", name: filename }, true);
      // Bind filename and update save input only after load succeeds.
      boundProjectFilename = filename;
      if (projectInput && base) {
        projectInput.value = base;
      }
      ctx.note(`已加载 ${filename}`);
    });
  }

  // Keep header controls synchronized with every state update.
  ctx.onUpdate((reply) => {
    if (reply === ctx.meta) {
      syncProjectsList();
    } else {
      syncHeaderControls();
    }
  });

  if (undoBtn) {
    undoBtn.addEventListener("click", () => {
      handleUndo().catch(() => {});
    });
  }
  if (redoBtn) {
    redoBtn.addEventListener("click", () => {
      handleRedo().catch(() => {});
    });
  }
  if (saveBtn) {
    saveBtn.addEventListener("click", () => {
      handleSave().catch(() => {});
    });
  }
  if (loadBtn) {
    loadBtn.addEventListener("click", () => {
      handleLoad().catch(() => {});
    });
  }
  if (projectsSelect) {
    projectsSelect.addEventListener("change", () => {
      // Dropdown only selects the candidate project to load; never mutate the save name input here.
      syncHeaderControls();
    });
  }
  if (projectInput) {
    projectInput.addEventListener("input", () => {
      syncHeaderControls();
    });
  }

  // Global keyboard shortcuts, strictly ignoring editable form controls.
  window.addEventListener("keydown", (event) => {
    if (isEditableTarget(event.target)) {
      return;
    }
    if (!(event.metaKey || event.ctrlKey) || event.altKey) {
      return;
    }
    const key = event.key.toLowerCase();
    if (key === "z") {
      event.preventDefault();
      if (event.shiftKey) {
        handleRedo().catch(() => {});
      } else {
        handleUndo().catch(() => {});
      }
    } else if (key === "y") {
      event.preventDefault();
      handleRedo().catch(() => {});
    } else if (key === "s") {
      event.preventDefault();
      handleSave().catch(() => {});
    }
  });

  // Wire up feature modules before initial bootstrap so all receive the first update.
  setupStage(ctx);
  setupInspector(ctx);
  setupAssistant(ctx);
  setupTransport(ctx);

  async function bootstrap() {
    ctx.note("正在加载场景...");
    try {
      const meta = await ctx.send({ op: "describe" }, true);
      // Preserve an existing server-side selection across page reloads; only
      // pick a default part when the initial session has no active selection.
      if (meta?.selection?.key) {
        ctx.note("已恢复当前选中锚点");
        return;
      }
      const initialPart = chooseDefaultPart(meta);
      if (initialPart) {
        try {
          await ctx.send({ op: "select", key: initialPart.key }, true);
          ctx.note(`已选中默认锚点：${initialPart.name}`);
        } catch {
          // Keep the loaded frame usable even if default selection fails.
        }
      } else {
        ctx.note("已就绪，请在画布点选粒子或输入坐标");
      }
    } catch {
      // Error already surfaced via ctx.note in ctx.send.
    }
  }

  bootstrap();
}

if (document.readyState === "loading") {
  document.addEventListener("DOMContentLoaded", createApp, { once: true });
} else {
  createApp();
}
