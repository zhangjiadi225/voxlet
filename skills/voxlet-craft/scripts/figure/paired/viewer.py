from __future__ import annotations

import argparse
import base64
import html
import io
import json
import re
from collections.abc import Sequence
from pathlib import Path
from typing import Any

import numpy as np
from PIL import Image

from .bundle import load as load_bundle
from .kinematics import matrices as pose_matrices
from .kinematics import rest as rest_pose
from .kinematics import sample as sample_pose

_ACTION_ORDER = ("idle", "work", "think", "happy", "sad")
_ACTION_LABELS = {
    "idle": "待机",
    "work": "工作",
    "think": "思考",
    "happy": "开心",
    "sad": "难过",
}


def _b64(raw: bytes) -> str:
    return base64.b64encode(raw).decode("ascii")


def _png_data_uri(rgba: np.ndarray) -> str:
    arr = np.ascontiguousarray(rgba, dtype=np.uint8)
    if arr.ndim != 3 or arr.shape[2] != 4:
        raise ValueError(f"Expected HxWx4 RGBA array, got shape {arr.shape}")
    buf = io.BytesIO()
    Image.fromarray(arr).save(buf, format="PNG", optimize=True)
    return "data:image/png;base64," + _b64(buf.getvalue())


def _json_for_script(payload: Any) -> str:
    text = json.dumps(
        payload,
        ensure_ascii=False,
        separators=(",", ":"),
        allow_nan=False,
    )
    return (
        text.replace("<", "\\u003c")
        .replace(">", "\\u003e")
        .replace("&", "\\u0026")
        .replace("\u2028", "\\u2028")
        .replace("\u2029", "\\u2029")
    )


def _ordered_actions(clips: dict[str, Any]) -> list[str]:
    ordered = [name for name in _ACTION_ORDER if name in clips]
    extras = sorted(name for name in clips if name not in _ACTION_ORDER)
    return ordered + extras


def _sample_times(beats_ms: Sequence[int], step_ms: int = 33, max_frames: int = 180) -> list[int]:
    beats = sorted({max(0, round(t)) for t in beats_ms})
    if not beats:
        return [0]
    duration = beats[-1]
    if duration <= 0:
        return [0]
    eff_step = max(step_ms, int(np.ceil(duration / max(1, max_frames - len(beats)))))
    times = set(beats)
    t = 0
    while t < duration:
        times.add(t)
        t += eff_step
    times.add(duration)
    return sorted(times)


def _pack_pose_pair(
    g: dict[str, Any], pose: dict[str, Any], part_order: Sequence[str]
) -> tuple[np.ndarray, np.ndarray]:
    mats3d = pose_matrices(g, pose, flat=False)
    mats2d = pose_matrices(g, pose, flat=True)
    n = len(part_order)
    out3d = np.empty((n, 16), dtype="<f4")
    out2d = np.empty((n, 6), dtype="<f4")
    ident = np.eye(4, dtype=np.float64)
    for i, name in enumerate(part_order):
        m3 = np.asarray(mats3d.get(name, ident), dtype=np.float64)
        out3d[i] = np.ascontiguousarray(m3.T, dtype="<f4").ravel()
        m2 = np.asarray(mats2d.get(name, ident), dtype=np.float64)
        out2d[i] = (
            float(m2[0, 0]),
            float(m2[1, 0]),
            float(m2[0, 1]),
            float(m2[1, 1]),
            float(m2[0, 3]),
            float(m2[1, 3]),
        )
    return out3d, out2d


def _pack_cloud(
    cloud: dict[str, dict[str, np.ndarray]],
    part_order: Sequence[str],
    bounds: Sequence[float],
    size: Sequence[int],
) -> tuple[dict[str, Any], float, float, float, float]:
    xyz_list: list[np.ndarray] = []
    nrm_list: list[np.ndarray] = []
    rgb_list: list[np.ndarray] = []
    part_list: list[np.ndarray] = []

    for part_idx, name in enumerate(part_order):
        entry = cloud.get(name)
        if not entry:
            continue
        xyz = np.asarray(entry["xyz"], dtype=np.float32)
        if xyz.size == 0:
            continue
        count = xyz.shape[0]
        nrm = np.asarray(entry["normal"], dtype=np.float32)
        rgb = np.asarray(entry["rgb"], dtype=np.uint8)
        nrm_len = np.linalg.norm(nrm, axis=1, keepdims=True)
        nrm_unit = np.where(
            nrm_len > 1e-6,
            nrm / np.maximum(nrm_len, 1e-6),
            np.array([0.0, 0.0, 1.0], dtype=np.float32),
        )
        nrm_i8 = np.clip(np.rint(nrm_unit * 127.0), -127, 127).astype("<i1")

        xyz_list.append(np.ascontiguousarray(xyz, dtype="<f4"))
        nrm_list.append(np.ascontiguousarray(nrm_i8, dtype="<i1"))
        rgb_list.append(np.ascontiguousarray(rgb, dtype="<u1"))
        part_list.append(np.full(count, part_idx, dtype="<u1"))

    if xyz_list:
        all_xyz = np.concatenate(xyz_list, axis=0)
        all_nrm = np.concatenate(nrm_list, axis=0)
        all_rgb = np.concatenate(rgb_list, axis=0)
        all_part = np.concatenate(part_list, axis=0)
        d_min = float(np.min(all_xyz[:, 2]))
        d_max = float(np.max(all_xyz[:, 2]))
        cd = 0.5 * (d_min + d_max)
        cx = 0.5 * (float(bounds[0]) + float(bounds[2]))
        cy = 0.5 * (float(bounds[1]) + float(bounds[3]))
        dx = all_xyz[:, 0] - cx
        dy = all_xyz[:, 1] - cy
        dz = all_xyz[:, 2] - cd
        radius_xz = float(np.sqrt(np.max(dx * dx + dz * dz)))
        radius = float(np.sqrt(np.max(dx * dx + dy * dy + dz * dz)))
    else:
        all_xyz = np.zeros((0, 3), dtype="<f4")
        all_nrm = np.zeros((0, 3), dtype="<i1")
        all_rgb = np.zeros((0, 3), dtype="<u1")
        all_part = np.zeros((0,), dtype="<u1")
        cd = 0.0
        radius_xz = 0.5 * float(max(size[0], 1))
        radius = 0.5 * float(max(size[0], size[1], 1))

    half_depth = max(radius * 2.2 + 80.0, float(max(size[0], size[1])) * 1.8)
    packed = {
        "count": int(all_xyz.shape[0]),
        "xyz": _b64(all_xyz.tobytes()),
        "nrm": _b64(all_nrm.tobytes()),
        "rgb": _b64(all_rgb.tobytes()),
        "part": _b64(all_part.tobytes()),
    }
    return packed, cd, half_depth, radius_xz, radius


def _pack_animations(
    g: dict[str, Any], clips: dict[str, Any], part_order: Sequence[str]
) -> dict[str, Any]:
    rest3d, rest2d = _pack_pose_pair(g, rest_pose(g), part_order)
    actions_data: list[dict[str, Any]] = []
    for name in _ordered_actions(clips):
        clip = clips[name]
        beats = [round(t) for t in clip.get("beats_ms", [0])]
        times = _sample_times(beats)
        fcount = len(times)
        pcount = len(part_order)
        m3 = np.empty((fcount, pcount, 16), dtype="<f4")
        m2 = np.empty((fcount, pcount, 6), dtype="<f4")
        for fi, ms in enumerate(times):
            pose = sample_pose(clip, ms)
            m3[fi], m2[fi] = _pack_pose_pair(g, pose, part_order)
        actions_data.append(
            {
                "id": str(name),
                "label": _ACTION_LABELS.get(name, str(name)),
                "duration": int(beats[-1]) if beats else 0,
                "beats": beats,
                "times": times,
                "m3": _b64(m3.tobytes()),
                "m2": _b64(m2.tobytes()),
            }
        )
    return {
        "rest3": _b64(rest3d.tobytes()),
        "rest2": _b64(rest2d.tobytes()),
        "actions": actions_data,
    }


def build_html(
    image: np.ndarray,
    g: dict[str, Any],
    masks: dict[str, np.ndarray],
    layers: dict[str, np.ndarray],
    cloud: dict[str, dict[str, np.ndarray]],
    clips: dict[str, Any],
    title: str = "",
) -> str:
    del masks
    h, w = int(image.shape[0]), int(image.shape[1])
    size = g.get("size", [w, h])
    w, h = int(size[0]), int(size[1])
    bounds = g.get("bounds", [0, 0, max(0, w - 1), max(0, h - 1)])
    x0, y0, x1, y1 = [float(v) for v in bounds]
    cx = 0.5 * (x0 + x1)
    cy = 0.5 * (y0 + y1)
    span_x = max(1.0, x1 - x0 + 1.0)
    span_y = max(1.0, y1 - y0 + 1.0)

    part_order = list(g.get("parts", {}).keys())
    if not part_order:
        part_order = list(layers.keys()) or list(cloud.keys())

    blank = np.zeros((h, w, 4), dtype=np.uint8)
    layer_uris = [_png_data_uri(layers.get(name, blank)) for name in part_order]
    cloud_packed, cd, half_depth, radius_xz, radius_3d = _pack_cloud(
        cloud, part_order, bounds, (w, h)
    )
    anim_packed = _pack_animations(g, clips, part_order)

    page_title = title.strip() if title and title.strip() else "双形态角色预览"
    safe_title = html.escape(page_title, quote=True)
    raw_credit = g.get("credit")
    credit_text = raw_credit.strip() if isinstance(raw_credit, str) else ""

    span3d_x = max(span_x, 2.0 * radius_xz + 2.0)
    span3d_y = max(span_y, 2.0 * radius_3d + 2.0)

    payload = {
        "title": page_title,
        "credit": credit_text,
        "size": [w, h],
        "center": [cx, cy, cd],
        "span": [span_x, span_y],
        "span3d": [span3d_x, span3d_y],
        "halfDepth": half_depth,
        "parts": part_order,
        "layers": layer_uris,
        "cloud": cloud_packed,
        "anim": anim_packed,
    }
    data_json = _json_for_script(payload)
    max_parts = max(16, len(part_order))

    replacements = {
        "__TITLE__": safe_title,
        "__DATA_JSON__": data_json,
        "__MAX_PARTS__": str(max_parts),
    }
    return re.sub(
        r"__(?:TITLE|DATA_JSON|MAX_PARTS)__",
        lambda m: replacements[m.group(0)],
        _HTML_TEMPLATE,
    )


def export_viewer(bundle_dir: str | Path, out_path: str | Path) -> Path:
    bdir = Path(bundle_dir)
    out = Path(out_path)
    image, g, masks, layers, cloud, clips = load_bundle(bdir)
    doc = build_html(image, g, masks, layers, cloud, clips, title=bdir.name)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(doc, encoding="utf-8")
    return out


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="python -m paired.viewer",
        description="从资产包生成离线可交互 2D/3D 预览页。",
    )
    parser.add_argument("bundle", help="资产包目录路径")
    parser.add_argument("--out", required=True, help="输出 HTML 文件路径")
    args = parser.parse_args(argv)
    export_viewer(args.bundle, args.out)
    return 0


_HTML_TEMPLATE = """<!DOCTYPE html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover">
<title>__TITLE__</title>
<style>
:root{
  --ivory:#F6F3EB;
  --paper:#FCFBF7;
  --stage:#F2EFE6;
  --ink:#162544;
  --ink-soft:#4B5B78;
  --ink-faint:#7A87A0;
  --line:rgba(22,37,68,0.12);
  --line-strong:rgba(22,37,68,0.24);
  --accent:#1B3460;
  --accent-text:#FAF8F2;
  --radius:14px;
}
*{box-sizing:border-box}
html,body{margin:0;height:100%;background:var(--ivory);color:var(--ink);
  font-family:-apple-system,BlinkMacSystemFont,"PingFang SC","Hiragino Sans GB","Microsoft YaHei","Noto Sans CJK SC",sans-serif;
  -webkit-font-smoothing:antialiased}
body{display:flex;flex-direction:column;min-height:100vh}
.app{display:flex;flex-direction:column;flex:1;max-width:1360px;width:100%;margin:0 auto;padding:18px 20px 20px;gap:14px}
header{display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:12px;
  padding-bottom:12px;border-bottom:1px solid var(--line)}
.brand{display:flex;align-items:baseline;gap:12px;min-width:0}
.brand h1{margin:0;font-size:18px;font-weight:600;letter-spacing:0.04em;color:var(--ink);
  white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.brand .sub{font-size:12px;color:var(--ink-faint);letter-spacing:0.06em}
.actions{display:flex;flex-wrap:wrap;gap:6px}
.pill,.btn{appearance:none;border:1px solid var(--line);background:var(--paper);color:var(--ink);
  font:inherit;font-size:13px;line-height:1;padding:8px 13px;border-radius:999px;cursor:pointer;
  transition:background .15s,border-color .15s,color .15s;user-select:none}
.pill:hover,.btn:hover{border-color:var(--line-strong);background:#FFFFFF}
.pill.active,.btn.active{background:var(--accent);border-color:var(--accent);color:var(--accent-text)}
.btn.sm{padding:6px 11px;font-size:12px}
.stages{display:grid;grid-template-columns:minmax(0,1fr) minmax(0,1fr);gap:14px;flex:1;min-height:360px}
.card{position:relative;display:flex;flex-direction:column;min-width:0;background:var(--paper);
  border:1px solid var(--line);border-radius:var(--radius);overflow:hidden;min-height:340px}
.card-head{display:flex;align-items:center;justify-content:space-between;gap:8px;padding:10px 14px;
  border-bottom:1px solid var(--line);font-size:12px;letter-spacing:0.04em;color:var(--ink-soft)}
.card-head strong{font-weight:600;color:var(--ink)}
.mono{font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;font-variant-numeric:tabular-nums}
.viewport{position:relative;flex:1;min-height:0;background:radial-gradient(circle at 50% 48%,#F9F7F1 0%,var(--stage) 100%);
  overflow:hidden;touch-action:none}
.viewport canvas{position:absolute;inset:0;display:block;width:100%;height:100%}
.viewport.orbit{cursor:grab}
.viewport.orbit:active{cursor:grabbing}
.hint{position:absolute;left:12px;bottom:10px;font-size:11px;color:var(--ink-faint);pointer-events:none}
.fallback{position:absolute;inset:0;display:flex;align-items:center;justify-content:center;
  padding:24px;text-align:center;color:var(--ink-soft);font-size:13px}
.dock{display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:12px 18px;
  background:var(--paper);border:1px solid var(--line);border-radius:var(--radius);padding:10px 14px}
.credit{margin:0;font-size:11px;line-height:1.4;color:var(--ink-faint);text-align:right;overflow-wrap:anywhere}
.transport{display:flex;align-items:center;gap:8px;flex:1 1 360px;min-width:240px}
.scrub-wrap{position:relative;flex:1;display:flex;align-items:center;height:28px}
.scrub{width:100%;margin:0;accent-color:var(--accent);cursor:pointer}
.ticks{position:absolute;left:7px;right:7px;bottom:0;height:6px;pointer-events:none}
.ticks i{position:absolute;bottom:0;width:1.5px;height:5px;background:rgba(22,37,68,0.28);transform:translateX(-50%)}
.frame-label{font-size:12px;color:var(--ink-soft);white-space:nowrap;min-width:128px;text-align:right}
.camera-bar{display:flex;flex-wrap:wrap;align-items:center;gap:6px}
.sep{width:1px;height:18px;background:var(--line);margin:0 2px}
@media (max-width:860px){
  .app{padding:12px}
  .stages{grid-template-columns:minmax(0,1fr);min-height:0}
  .card{min-height:280px;aspect-ratio:1/1}
  .frame-label{min-width:auto}
  .credit{text-align:left}
}
</style>
</head>
<body>
<div class="app">
  <header>
    <div class="brand">
      <h1 id="docTitle">__TITLE__</h1>
      <span class="sub">2D 分层 · 3D 粒子联动</span>
    </div>
    <nav class="actions" id="actionBar" aria-label="动作切换"></nav>
  </header>

  <main class="stages">
    <section class="card">
      <div class="card-head">
        <strong>2D 分层</strong>
        <span class="mono" id="label2d">静置</span>
      </div>
      <div class="viewport" id="vp2d">
        <canvas id="cv2d"></canvas>
      </div>
    </section>

    <section class="card">
      <div class="card-head">
        <strong>3D 粒子</strong>
        <span class="mono" id="angleReadout">偏航 0° · 俯仰 0°</span>
      </div>
      <div class="viewport orbit" id="vp3d">
        <canvas id="cv3d"></canvas>
        <div class="hint">拖拽旋转 · 滚轮缩放 · 双击复位</div>
      </div>
    </section>
  </main>

  <footer class="dock">
    <div class="transport">
      <button class="btn sm" id="playBtn" type="button">暂停</button>
      <button class="btn sm" id="prevBeatBtn" type="button" title="上一拍">上拍</button>
      <button class="btn sm" id="nextBeatBtn" type="button" title="下一拍">下拍</button>
      <div class="scrub-wrap">
        <input class="scrub" id="scrubber" type="range" min="0" max="1000" value="0" step="1" aria-label="时间轴">
        <div class="ticks" id="beatTicks"></div>
      </div>
      <span class="frame-label mono" id="frameLabel">第 1/1 拍 · 0 ms</span>
    </div>
    <div class="camera-bar" aria-label="视角预设">
      <button class="btn sm" data-view="front" type="button">正面</button>
      <button class="btn sm" data-view="left" type="button">左侧</button>
      <button class="btn sm" data-view="right" type="button">右侧</button>
      <button class="btn sm" data-view="back" type="button">背面</button>
      <span class="sep" aria-hidden="true"></span>
      <button class="btn sm" id="turntableBtn" type="button">静置转台</button>
    </div>
  </footer>
  <p class="credit" id="creditLine" hidden></p>
</div>

<script>
"use strict";
const DATA = __DATA_JSON__;

function b64ToBytes(b64) {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

function decodeF32(b64) {
  const u8 = b64ToBytes(b64);
  return new Float32Array(u8.buffer, u8.byteOffset, u8.byteLength >> 2);
}

function decodeI8(b64) {
  const u8 = b64ToBytes(b64);
  return new Int8Array(u8.buffer, u8.byteOffset, u8.byteLength);
}

const PART_COUNT = DATA.parts.length;
const CENTER = DATA.center;
const SPAN = DATA.span;
const SPAN3D = DATA.span3d || DATA.span;
const HALF_DEPTH = DATA.halfDepth;

const REST3 = decodeF32(DATA.anim.rest3);
const REST2 = decodeF32(DATA.anim.rest2);
const ACTIONS = DATA.anim.actions.map((a) => ({
  id: a.id,
  label: a.label,
  duration: a.duration,
  beats: a.beats,
  times: a.times,
  m3: decodeF32(a.m3),
  m2: decodeF32(a.m2),
}));

const state = {
  actionIdx: 0,
  playing: ACTIONS.length > 0,
  tMs: 0,
  turntable: false,
  yaw: 0,
  pitch: 0,
  zoom: 1,
  dragging: false,
  lastX: 0,
  lastY: 0,
  pinchDist: 0,
};

const curM3 = new Float32Array(PART_COUNT * 16);
const curM2 = new Float32Array(PART_COUNT * 6);
curM3.set(REST3);
curM2.set(REST2);

const docTitle = document.getElementById("docTitle");
const creditLine = document.getElementById("creditLine");
const actionBar = document.getElementById("actionBar");
const playBtn = document.getElementById("playBtn");
const prevBeatBtn = document.getElementById("prevBeatBtn");
const nextBeatBtn = document.getElementById("nextBeatBtn");
const scrubber = document.getElementById("scrubber");
const beatTicks = document.getElementById("beatTicks");
const frameLabel = document.getElementById("frameLabel");
const label2d = document.getElementById("label2d");
const angleReadout = document.getElementById("angleReadout");
const turntableBtn = document.getElementById("turntableBtn");
const vp2d = document.getElementById("vp2d");
const cv2d = document.getElementById("cv2d");
const vp3d = document.getElementById("vp3d");
const cv3d = document.getElementById("cv3d");

docTitle.textContent = DATA.title;
if (DATA.credit) {
  creditLine.textContent = DATA.credit;
  creditLine.hidden = false;
}

const layerImgs = DATA.layers.map((src) => {
  const img = new Image();
  img.src = src;
  return img;
});

function activeAction() {
  return ACTIONS.length ? ACTIONS[state.actionIdx] : null;
}

function buildActionBar() {
  actionBar.textContent = "";
  ACTIONS.forEach((act, idx) => {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "pill" + (idx === state.actionIdx && !state.turntable ? " active" : "");
    btn.textContent = act.label;
    btn.addEventListener("click", () => {
      state.turntable = false;
      state.actionIdx = idx;
      state.tMs = 0;
      state.playing = true;
      syncUI();
    });
    actionBar.appendChild(btn);
  });
}

function rebuildTicks() {
  beatTicks.textContent = "";
  const act = activeAction();
  if (!act || act.duration <= 0) return;
  act.beats.forEach((b) => {
    const tick = document.createElement("i");
    tick.style.left = ((b / act.duration) * 100).toFixed(3) + "%";
    beatTicks.appendChild(tick);
  });
}

function syncUI() {
  const pills = actionBar.querySelectorAll(".pill");
  pills.forEach((el, idx) => {
    el.classList.toggle("active", !state.turntable && idx === state.actionIdx);
  });
  turntableBtn.classList.toggle("active", state.turntable);
  playBtn.textContent = state.playing ? "暂停" : "播放";
  const act = activeAction();
  const dur = act ? Math.max(0, act.duration) : 0;
  scrubber.max = String(Math.max(1, dur));
  scrubber.disabled = state.turntable || dur <= 0;
  prevBeatBtn.disabled = state.turntable || !act || act.beats.length <= 1;
  nextBeatBtn.disabled = state.turntable || !act || act.beats.length <= 1;
  rebuildTicks();
  updateLabels();
}

function currentBeatIndex(act, ms) {
  if (!act || !act.beats.length) return 0;
  let best = 0;
  for (let i = 0; i < act.beats.length; i++) {
    if (act.beats[i] <= ms + 1) best = i;
  }
  return best;
}

function updateLabels() {
  const normYaw = ((((state.yaw + 180) % 360) + 360) % 360) - 180;
  let yawDeg = Math.round(normYaw) || 0;
  if (yawDeg === -180) yawDeg = 180;
  const pitchDeg = Math.round(state.pitch) || 0;
  const pitchText =
    pitchDeg > 0
      ? "俯视 " + pitchDeg + "°"
      : pitchDeg < 0
      ? "仰视 " + (-pitchDeg) + "°"
      : "俯仰 0°";
  angleReadout.textContent = "偏航 " + yawDeg + "° · " + pitchText;

  if (state.turntable || !ACTIONS.length) {
    frameLabel.textContent = "静置姿态";
    label2d.textContent = "静置姿态";
    scrubber.value = "0";
    return;
  }
  const act = activeAction();
  const bIdx = currentBeatIndex(act, state.tMs);
  const totalBeats = Math.max(1, act.beats.length);
  const msText = Math.round(state.tMs) + " / " + act.duration + " ms";
  frameLabel.textContent = "第 " + (bIdx + 1) + "/" + totalBeats + " 拍 · " + msText;
  label2d.textContent = act.label + " · 第 " + (bIdx + 1) + " 拍";
  scrubber.value = String(Math.round(state.tMs));
}

function samplePoseMatrices() {
  if (state.turntable || !ACTIONS.length) {
    curM3.set(REST3);
    curM2.set(REST2);
    return;
  }
  const act = activeAction();
  const times = act.times;
  const n = times.length;
  if (n <= 1 || act.duration <= 0) {
    curM3.set(act.m3.subarray(0, PART_COUNT * 16));
    curM2.set(act.m2.subarray(0, PART_COUNT * 6));
    return;
  }
  const t = Math.max(0, Math.min(act.duration, state.tMs));
  let lo = 0;
  let hi = n - 1;
  while (lo + 1 < hi) {
    const mid = (lo + hi) >> 1;
    if (times[mid] <= t) lo = mid;
    else hi = mid;
  }
  const t0 = times[lo];
  const t1 = times[hi];
  const alpha = t1 > t0 ? (t - t0) / (t1 - t0) : 0;
  const stride3 = PART_COUNT * 16;
  const stride2 = PART_COUNT * 6;
  const o3a = lo * stride3;
  const o3b = hi * stride3;
  const o2a = lo * stride2;
  const o2b = hi * stride2;
  if (alpha <= 1e-5) {
    curM3.set(act.m3.subarray(o3a, o3a + stride3));
    curM2.set(act.m2.subarray(o2a, o2a + stride2));
    return;
  }
  const inv = 1 - alpha;
  for (let i = 0; i < stride3; i++) {
    curM3[i] = act.m3[o3a + i] * inv + act.m3[o3b + i] * alpha;
  }
  for (let i = 0; i < stride2; i++) {
    curM2[i] = act.m2[o2a + i] * inv + act.m2[o2b + i] * alpha;
  }
}

function fitScale(vpW, vpH) {
  const pad = 0.78;
  const base = Math.min((vpW * pad) / Math.max(1, SPAN[0]), (vpH * pad) / Math.max(1, SPAN[1]));
  const raw = Math.max(0.1, base * state.zoom);
  return raw >= 1.5 ? Math.max(1, Math.floor(raw)) : raw;
}

function fitScale3D(vpW, vpH) {
  const pad = 0.80;
  const base = Math.min((vpW * pad) / Math.max(1, SPAN3D[0]), (vpH * pad) / Math.max(1, SPAN3D[1]));
  return Math.max(0.1, base * state.zoom);
}

// 2D Canvas Renderer
const ctx2d = cv2d.getContext("2d");

function resizeCanvas(vp, cv) {
  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  const w = Math.max(1, Math.round(vp.clientWidth * dpr));
  const h = Math.max(1, Math.round(vp.clientHeight * dpr));
  if (cv.width !== w || cv.height !== h) {
    cv.width = w;
    cv.height = h;
  }
  return { w, h, dpr };
}

function render2D() {
  const { w, h } = resizeCanvas(vp2d, cv2d);
  ctx2d.setTransform(1, 0, 0, 1, 0, 0);
  ctx2d.clearRect(0, 0, w, h);
  ctx2d.imageSmoothingEnabled = false;
  const pxScale = fitScale(w, h);
  const ox = Math.round(w * 0.5 - (CENTER[0] + 0.5) * pxScale);
  const oy = Math.round(h * 0.5 - (CENTER[1] + 0.5) * pxScale);

  ctx2d.translate(ox, oy);
  ctx2d.scale(pxScale, pxScale);

  for (let i = 0; i < PART_COUNT; i++) {
    const img = layerImgs[i];
    if (!img || !img.complete || !img.naturalWidth) continue;
    const o = i * 6;
    ctx2d.save();
    ctx2d.translate(0.5, 0.5);
    ctx2d.transform(curM2[o], curM2[o + 1], curM2[o + 2], curM2[o + 3], curM2[o + 4], curM2[o + 5]);
    ctx2d.translate(-0.5, -0.5);
    ctx2d.drawImage(img, 0, 0);
    ctx2d.restore();
  }
}

// 3D WebGL2 Oriented Particle Cloud Renderer
let gl = null;
let glProg = null;
let glVao = null;
let glLocs = null;
const POINT_COUNT = DATA.cloud.count;

function initWebGL2() {
  gl = cv3d.getContext("webgl2", {
    antialias: true,
    alpha: true,
    depth: true,
    premultipliedAlpha: false,
  });
  if (!gl) {
    const msg = document.createElement("div");
    msg.className = "fallback";
    msg.textContent = "当前浏览器未启用 WebGL2，无法显示 3D 粒子视图。";
    vp3d.appendChild(msg);
    return;
  }

  const vsSrc = `#version 300 es
precision highp float;
layout(location=0) in vec3 aPos;
layout(location=1) in vec3 aNormal;
layout(location=2) in vec3 aColor;
layout(location=3) in float aPart;

uniform mat4 uPartMats[__MAX_PARTS__];
uniform vec3 uCenter;
uniform vec2 uViewport;
uniform float uPxScale;
uniform float uHalfDepth;
uniform float uYaw;
uniform float uPitch;

out vec3 vColor;
out vec3 vNormal;

mat3 cofactor3(mat3 m) {
  return mat3(
    cross(m[1], m[2]),
    cross(m[2], m[0]),
    cross(m[0], m[1])
  );
}

void main() {
  int idx = clamp(int(aPart + 0.5), 0, __MAX_PARTS__ - 1);
  mat4 M = uPartMats[idx];
  vec3 pWorld = (M * vec4(aPos, 1.0)).xyz - uCenter;
  mat3 M3 = mat3(M);
  float detSign = dot(M3[0], cross(M3[1], M3[2])) < 0.0 ? -1.0 : 1.0;
  vec3 rawN = (cofactor3(M3) * aNormal) * detSign;
  vec3 nWorld = length(rawN) > 1e-5 ? normalize(rawN) : vec3(0.0, 0.0, 1.0);

  float cy = cos(uYaw), sy = sin(uYaw);
  float cp = cos(uPitch), sp = sin(uPitch);

  vec3 p1 = vec3(pWorld.x * cy + pWorld.z * sy, pWorld.y, -pWorld.x * sy + pWorld.z * cy);
  vec3 p2 = vec3(p1.x, p1.y * cp + p1.z * sp, -p1.y * sp + p1.z * cp);

  vec3 n1 = vec3(nWorld.x * cy + nWorld.z * sy, nWorld.y, -nWorld.x * sy + nWorld.z * cy);
  vec3 n2 = normalize(vec3(n1.x, n1.y * cp + n1.z * sp, -n1.y * sp + n1.z * cp));

  float ndcX = p2.x * (2.0 * uPxScale / uViewport.x);
  float ndcY = -p2.y * (2.0 * uPxScale / uViewport.y);
  float ndcZ = -p2.z / uHalfDepth;

  gl_Position = vec4(ndcX, ndcY, ndcZ, 1.0);
  gl_PointSize = clamp(uPxScale * 1.72, 1.5, 64.0);
  vColor = aColor;
  vNormal = n2;
}`;

  const fsSrc = `#version 300 es
precision highp float;
in vec3 vColor;
in vec3 vNormal;
out vec4 fragColor;

void main() {
  vec2 pc = gl_PointCoord * 2.0 - 1.0;
  float r2 = dot(pc, pc);
  if (r2 > 1.0) discard;

  vec3 n = normalize(vNormal);
  vec3 keyL = normalize(vec3(-0.34, -0.44, 0.83));
  vec3 fillL = normalize(vec3(0.55, 0.24, 0.80));
  float dKey = clamp(dot(n, keyL) * 0.5 + 0.5, 0.0, 1.0);
  float dFill = clamp(dot(n, fillL) * 0.5 + 0.5, 0.0, 1.0);
  float shade = 0.85 + 0.14 * dKey + 0.04 * dFill;
  float rim = pow(1.0 - clamp(n.z, 0.0, 1.0), 2.4) * 0.05;
  vec3 col = clamp(vColor * shade + vec3(rim * 0.94, rim * 0.96, rim), 0.0, 1.0);
  fragColor = vec4(col, 1.0);
}`;

  function compile(type, src) {
    const sh = gl.createShader(type);
    gl.shaderSource(sh, src);
    gl.compileShader(sh);
    if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) {
      throw new Error(gl.getShaderInfoLog(sh) || "shader compile error");
    }
    return sh;
  }

  try {
    glProg = gl.createProgram();
    gl.attachShader(glProg, compile(gl.VERTEX_SHADER, vsSrc));
    gl.attachShader(glProg, compile(gl.FRAGMENT_SHADER, fsSrc));
    gl.linkProgram(glProg);
    if (!gl.getProgramParameter(glProg, gl.LINK_STATUS)) {
      throw new Error(gl.getProgramInfoLog(glProg) || "program link error");
    }
  } catch (err) {
    gl = null;
    glProg = null;
    const msg = document.createElement("div");
    msg.className = "fallback";
    msg.textContent = "3D 着色器初始化失败，仅显示 2D 视图。";
    vp3d.appendChild(msg);
    return;
  }

  glLocs = {
    uPartMats: gl.getUniformLocation(glProg, "uPartMats[0]") || gl.getUniformLocation(glProg, "uPartMats"),
    uCenter: gl.getUniformLocation(glProg, "uCenter"),
    uViewport: gl.getUniformLocation(glProg, "uViewport"),
    uPxScale: gl.getUniformLocation(glProg, "uPxScale"),
    uHalfDepth: gl.getUniformLocation(glProg, "uHalfDepth"),
    uYaw: gl.getUniformLocation(glProg, "uYaw"),
    uPitch: gl.getUniformLocation(glProg, "uPitch"),
  };

  glVao = gl.createVertexArray();
  gl.bindVertexArray(glVao);

  const posBuf = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, posBuf);
  gl.bufferData(gl.ARRAY_BUFFER, decodeF32(DATA.cloud.xyz), gl.STATIC_DRAW);
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 0, 0);

  const nrmBuf = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, nrmBuf);
  gl.bufferData(gl.ARRAY_BUFFER, decodeI8(DATA.cloud.nrm), gl.STATIC_DRAW);
  gl.enableVertexAttribArray(1);
  gl.vertexAttribPointer(1, 3, gl.BYTE, true, 0, 0);

  const rgbBuf = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, rgbBuf);
  gl.bufferData(gl.ARRAY_BUFFER, b64ToBytes(DATA.cloud.rgb), gl.STATIC_DRAW);
  gl.enableVertexAttribArray(2);
  gl.vertexAttribPointer(2, 3, gl.UNSIGNED_BYTE, true, 0, 0);

  const partBuf = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, partBuf);
  gl.bufferData(gl.ARRAY_BUFFER, b64ToBytes(DATA.cloud.part), gl.STATIC_DRAW);
  gl.enableVertexAttribArray(3);
  gl.vertexAttribPointer(3, 1, gl.UNSIGNED_BYTE, false, 0, 0);

  gl.bindVertexArray(null);
  gl.enable(gl.DEPTH_TEST);
  gl.depthFunc(gl.LESS);
  gl.clearDepth(1.0);
  gl.clearColor(0, 0, 0, 0);
}

function render3D() {
  if (!gl || !glProg) return;
  const { w, h } = resizeCanvas(vp3d, cv3d);
  gl.viewport(0, 0, w, h);
  gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
  if (!POINT_COUNT) return;

  const pxScale = fitScale3D(w, h);
  gl.useProgram(glProg);
  if (PART_COUNT > 0) {
    gl.uniformMatrix4fv(glLocs.uPartMats, false, curM3);
  }
  gl.uniform3f(glLocs.uCenter, CENTER[0], CENTER[1], CENTER[2]);
  gl.uniform2f(glLocs.uViewport, w, h);
  gl.uniform1f(glLocs.uPxScale, pxScale);
  gl.uniform1f(glLocs.uHalfDepth, HALF_DEPTH);
  gl.uniform1f(glLocs.uYaw, (state.yaw * Math.PI) / 180);
  gl.uniform1f(glLocs.uPitch, (state.pitch * Math.PI) / 180);

  gl.bindVertexArray(glVao);
  gl.drawArrays(gl.POINTS, 0, POINT_COUNT);
  gl.bindVertexArray(null);
}

// Controls
playBtn.addEventListener("click", () => {
  if (state.turntable) {
    state.playing = !state.playing;
  } else if (ACTIONS.length) {
    state.playing = !state.playing;
  }
  syncUI();
});

scrubber.addEventListener("input", () => {
  state.playing = false;
  state.tMs = Number(scrubber.value) || 0;
  syncUI();
});

function stepBeat(delta) {
  const act = activeAction();
  if (!act || act.beats.length <= 1) return;
  state.playing = false;
  const beats = act.beats;
  const cur = currentBeatIndex(act, state.tMs);
  const next = (cur + delta + beats.length) % beats.length;
  state.tMs = beats[next];
  syncUI();
}

prevBeatBtn.addEventListener("click", () => stepBeat(-1));
nextBeatBtn.addEventListener("click", () => stepBeat(1));

turntableBtn.addEventListener("click", () => {
  state.turntable = !state.turntable;
  if (state.turntable) {
    state.playing = true;
    state.pitch = 6;
  }
  syncUI();
});

document.querySelectorAll("[data-view]").forEach((btn) => {
  btn.addEventListener("click", () => {
    const v = btn.getAttribute("data-view");
    if (state.turntable) state.playing = false;
    state.pitch = 0;
    if (v === "front") state.yaw = 0;
    else if (v === "left") state.yaw = 90;
    else if (v === "right") state.yaw = -90;
    else if (v === "back") state.yaw = 180;
    syncUI();
  });
});

// Pointer & Touch Orbit on 3D Viewport
vp3d.addEventListener("mousedown", (e) => {
  if (e.button !== 0) return;
  e.preventDefault();
  state.dragging = true;
  state.lastX = e.clientX;
  state.lastY = e.clientY;
});

window.addEventListener("mousemove", (e) => {
  if (!state.dragging) return;
  const dx = e.clientX - state.lastX;
  const dy = e.clientY - state.lastY;
  state.lastX = e.clientX;
  state.lastY = e.clientY;
  state.yaw += dx * 0.55;
  state.pitch = Math.max(-80, Math.min(80, state.pitch + dy * 0.45));
  updateLabels();
});

window.addEventListener("mouseup", () => {
  state.dragging = false;
});

window.addEventListener("blur", () => {
  state.dragging = false;
});

vp3d.addEventListener(
  "wheel",
  (e) => {
    e.preventDefault();
    const factor = e.deltaY > 0 ? 0.92 : 1.08;
    state.zoom = Math.max(0.5, Math.min(4.0, state.zoom * factor));
  },
  { passive: false }
);

vp3d.addEventListener("dblclick", () => {
  state.yaw = 0;
  state.pitch = 0;
  state.zoom = 1;
  updateLabels();
});

vp3d.addEventListener(
  "touchstart",
  (e) => {
    if (e.touches.length === 1) {
      state.dragging = true;
      state.lastX = e.touches[0].clientX;
      state.lastY = e.touches[0].clientY;
    } else if (e.touches.length === 2) {
      state.dragging = false;
      const dx = e.touches[0].clientX - e.touches[1].clientX;
      const dy = e.touches[0].clientY - e.touches[1].clientY;
      state.pinchDist = Math.hypot(dx, dy);
    }
  },
  { passive: true }
);

vp3d.addEventListener(
  "touchmove",
  (e) => {
    e.preventDefault();
    if (e.touches.length === 1 && state.dragging) {
      const dx = e.touches[0].clientX - state.lastX;
      const dy = e.touches[0].clientY - state.lastY;
      state.lastX = e.touches[0].clientX;
      state.lastY = e.touches[0].clientY;
      state.yaw += dx * 0.6;
      state.pitch = Math.max(-80, Math.min(80, state.pitch + dy * 0.5));
      updateLabels();
    } else if (e.touches.length === 2 && state.pinchDist > 0) {
      const dx = e.touches[0].clientX - e.touches[1].clientX;
      const dy = e.touches[0].clientY - e.touches[1].clientY;
      const dist = Math.hypot(dx, dy);
      state.zoom = Math.max(0.5, Math.min(4.0, state.zoom * (dist / state.pinchDist)));
      state.pinchDist = dist;
    }
  },
  { passive: false }
);

vp3d.addEventListener("touchend", () => {
  state.dragging = false;
  state.pinchDist = 0;
});

vp3d.addEventListener("touchcancel", () => {
  state.dragging = false;
  state.pinchDist = 0;
});

buildActionBar();
initWebGL2();
syncUI();

let lastTs = performance.now();
function tick(now) {
  const dt = Math.min(100, Math.max(0, now - lastTs));
  lastTs = now;

  if (state.turntable) {
    if (state.playing && !state.dragging) {
      state.yaw = (state.yaw + dt * 0.036) % 360;
      updateLabels();
    }
  } else if (state.playing && ACTIONS.length) {
    const act = activeAction();
    if (act && act.duration > 0) {
      state.tMs = (state.tMs + dt) % act.duration;
      updateLabels();
    }
  }

  samplePoseMatrices();
  render2D();
  render3D();
  requestAnimationFrame(tick);
}

requestAnimationFrame(tick);
</script>
</body>
</html>
"""


if __name__ == "__main__":
    raise SystemExit(main())
