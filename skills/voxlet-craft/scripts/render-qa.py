#!/usr/bin/env python3
"""
Deterministic Voxlet 2.5D Sprite-Stacking QA Renderer.

Generates:
  - turnaround.png       : 5-angle + exploded spread inspection strip
  - <clip-id>-sheet.png  : 8-frame contact sheet across normalized clip time t in [0..0.875]
  - <clip-id>.gif        : Looping animated GIF rendered deterministically (no real-time capture)

Supports rgba-slices, indexed-slices, anatomical pivots, frameId swaps (blink/flipbook),
progressive twistYaw, 3D pitch/roll, 2-bone IK limbs, and --skeleton overlay.
"""

from __future__ import annotations

import argparse
import base64
import json
import math
import re
from pathlib import Path
from typing import Any

from PIL import Image, ImageDraw

TWO_PI = math.pi * 2.0


def wrap_angle(rad: float) -> float:
    a = (rad + math.pi) % TWO_PI
    if a <= 0:
        a += TWO_PI
    return a - math.pi


def lerp(a: float, b: float, t: float) -> float:
    return a + (b - a) * t


def lerp_angle_shortest(a: float, b: float, t: float) -> float:
    diff = wrap_angle(b - a)
    return wrap_angle(a + diff * t)


def apply_easing(spec: Any, t: float) -> float:
    u = max(0.0, min(1.0, t))
    if not spec:
        return u
    if isinstance(spec, dict):
        if spec.get("type") == "step":
            steps = max(1, int(spec.get("steps", 1)))
            return min(1.0, math.floor(u * steps) / steps)
        return u
    if spec == "easeInOutSine":
        return -(math.cos(math.pi * u) - 1.0) / 2.0
    if spec == "easeOutCubic":
        return 1.0 - (1.0 - u) ** 3
    if spec == "easeInOutCubic":
        return 4.0 * u * u * u if u < 0.5 else 1.0 - ((-2.0 * u + 2.0) ** 3) / 2.0
    if spec == "easeOutBack":
        c1 = 1.70158
        c3 = c1 + 1.0
        return 1.0 + c3 * ((u - 1.0) ** 3) + c1 * ((u - 1.0) ** 2)
    return u


def parse_hex_rgba(hex_str: str) -> tuple[int, int, int, int]:
    h = hex_str.lstrip("#")
    if len(h) == 3:
        h = "".join(c * 2 for c in h)
    if len(h) == 6:
        return int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16), 255
    if len(h) == 8:
        return int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16), int(h[6:8], 16)
    return 255, 255, 255, 255


def solve_two_bone_ik(
    root: tuple[float, float, float],
    target: tuple[float, float, float],
    upper_len: float,
    lower_len: float,
    bend_hint: tuple[float, float, float],
) -> tuple[float, float, float]:
    rx = target[0] - root[0]
    ry = target[1] - root[1]
    rz = target[2] - root[2]
    length = math.sqrt(rx * rx + ry * ry + rz * rz) or 1e-6
    ux, uy, uz = rx / length, ry / length, rz / length

    min_reach = abs(upper_len - lower_len) + 1e-3
    max_reach = upper_len + lower_len - 1e-3
    d = min(max(length, min_reach), max(min_reach, max_reach))

    cos_a = max(
        -1.0,
        min(1.0, (upper_len * upper_len + d * d - lower_len * lower_len) / (2.0 * upper_len * d)),
    )
    sin_a = math.sqrt(max(0.0, 1.0 - cos_a * cos_a))

    along = bend_hint[0] * ux + bend_hint[1] * uy + bend_hint[2] * uz
    px = bend_hint[0] - along * ux
    py = bend_hint[1] - along * uy
    pz = bend_hint[2] - along * uz
    plen = math.sqrt(px * px + py * py + pz * pz)
    if plen < 1e-6:
        if abs(uz) < 0.9:
            px, py, pz = -uy, ux, 0.0
        else:
            px, py, pz = 1.0, 0.0, 0.0
        flen = math.sqrt(px * px + py * py + pz * pz) or 1.0
        px, py, pz = px / flen, py / flen, pz / flen
    else:
        px, py, pz = px / plen, py / plen, pz / plen

    return (
        root[0] + ux * upper_len * cos_a + px * upper_len * sin_a,
        root[1] + uy * upper_len * cos_a + py * upper_len * sin_a,
        root[2] + uz * upper_len * cos_a + pz * upper_len * sin_a,
    )


def compile_source_slices(src: dict[str, Any]) -> tuple[int, int, int, list[Image.Image]]:
    kind = src.get("kind")
    if kind == "rgba-slices":
        dim = src["dimensions"]
        w, d, h = int(dim["width"]), int(dim["depth"]), int(dim["height"])
        raw = src.get("rgba")
        if isinstance(raw, list):
            buf = bytes(raw)
        elif "rgbaBase64" in src:
            buf = base64.b64decode(src["rgbaBase64"])
        elif isinstance(raw, str):
            buf = base64.b64decode(raw)
        else:
            raise ValueError("rgba-slices source missing rgba or rgbaBase64")
        stride = w * d * 4
        slices: list[Image.Image] = []
        for z in range(h):
            slice_bytes = buf[z * stride : (z + 1) * stride]
            slices.append(Image.frombytes("RGBA", (w, d), slice_bytes))
        return w, d, h, slices

    if kind == "indexed-slices":
        dim = src["dimensions"]
        w, d, h = int(dim["width"]), int(dim["depth"]), int(dim["height"])
        pal = {k: parse_hex_rgba(v) for k, v in src.get("palette", {}).items()}
        raw_slices = src.get("slices", [])
        slices = []
        for z in range(h):
            img = Image.new("RGBA", (w, d), (0, 0, 0, 0))
            px = img.load()
            rows = raw_slices[z] if z < len(raw_slices) else []
            for y in range(d):
                row = rows[y] if y < len(rows) else ""
                for x in range(min(w, len(row))):
                    ch = row[x]
                    if ch != "." and ch in pal:
                        px[x, y] = pal[ch]
            slices.append(img)
        return w, d, h, slices

    raise ValueError(f"Unsupported VoxelSource kind for QA renderer: {kind}")


def build_model_cache(rig: dict[str, Any]) -> dict[str, dict[str, tuple[int, int, int, list[Image.Image]]]]:
    cache: dict[str, dict[str, tuple[int, int, int, list[Image.Image]]]] = {}
    for p in rig.get("parts", []):
        m = p["model"]
        mid = m["id"]
        if mid in cache:
            continue
        frame_map: dict[str, tuple[int, int, int, list[Image.Image]]] = {}
        if m.get("frames"):
            for fid, src in m["frames"].items():
                frame_map[fid] = compile_source_slices(src)
        elif m.get("source"):
            frame_map[m.get("defaultFrameId", "f0")] = compile_source_slices(m["source"])
        cache[mid] = frame_map
    return cache


def find_bracketing_pair(kfs: list[dict[str, Any]], t: float, dur_ms: float, unit: str | None):
    def norm_t(kf: dict[str, Any]) -> float:
        raw = float(kf["t"])
        if unit == "ms":
            return max(0.0, min(1.0, raw / max(16.0, dur_ms)))
        return raw

    if t <= norm_t(kfs[0]):
        return kfs[0], kfs[0], norm_t(kfs[0]), norm_t(kfs[0])
    last_t = norm_t(kfs[-1])
    if t >= last_t:
        return kfs[-1], kfs[-1], last_t, last_t

    for i in range(len(kfs) - 1):
        a_t = norm_t(kfs[i])
        b_t = norm_t(kfs[i + 1])
        if a_t <= t <= b_t:
            return kfs[i], kfs[i + 1], a_t, b_t
    return kfs[-1], kfs[-1], last_t, last_t


def eval_track(kfs: list[dict[str, Any]], norm_t: float, dur_ms: float, unit: str | None) -> tuple[dict[str, float], str | None, float]:
    neutral = {
        "x": 0.0,
        "y": 0.0,
        "z": 0.0,
        "yaw": 0.0,
        "tilt": 0.0,
        "pitch": 0.0,
        "roll": 0.0,
        "twistYaw": 0.0,
        "tx": 0.0,
        "ty": 0.0,
        "tz": 0.0,
        "scaleX": 1.0,
        "scaleY": 1.0,
        "stretchZ": 1.0,
        "opacity": 1.0,
    }
    if not kfs:
        return neutral, None, 0.0
    if len(kfs) == 1:
        k = kfs[0]
        tr = {key: float(k.get(key, val)) for key, val in neutral.items()}
        return tr, k.get("frameId"), float(k.get("explode", 0.0))

    prev_kf, next_kf, t0, t1 = find_bracketing_pair(kfs, norm_t, dur_ms, unit)
    span = t1 - t0
    local_t = (norm_t - t0) / span if span > 1e-6 else 0.0
    eased = apply_easing(next_kf.get("ease") or prev_kf.get("ease"), local_t)

    tr = {}
    for key, default_val in neutral.items():
        v0 = float(prev_kf.get(key, default_val))
        v1 = float(next_kf.get(key, default_val))
        tr[key] = lerp_angle_shortest(v0, v1, eased) if key == "yaw" else lerp(v0, v1, eased)

    active_kf = next_kf if local_t >= 1.0 - 1e-6 else prev_kf
    frame_id = active_kf.get("frameId") or prev_kf.get("frameId") or next_kf.get("frameId")
    explode = max(0.0, lerp(float(prev_kf.get("explode", 0.0)), float(next_kf.get("explode", 0.0)), eased))
    return tr, frame_id, explode


def compose_transform(parent: dict[str, float], local: dict[str, float], offset: dict[str, float]) -> dict[str, float]:
    ox = (float(offset.get("x", 0.0)) + local["x"]) * parent["scaleX"]
    oy = (float(offset.get("y", 0.0)) + local["y"]) * parent["scaleY"]
    oz = (float(offset.get("z", 0.0)) + local["z"]) * parent["stretchZ"]

    cos_r, sin_r = math.cos(parent["roll"]), math.sin(parent["roll"])
    x1 = ox * cos_r + oz * sin_r
    z1 = -ox * sin_r + oz * cos_r

    cos_p, sin_p = math.cos(parent["pitch"]), math.sin(parent["pitch"])
    y2 = oy * cos_p + z1 * sin_p
    z2 = -oy * sin_p + z1 * cos_p

    cos_y, sin_y = math.cos(parent["yaw"]), math.sin(parent["yaw"])
    rx = x1 * cos_y - y2 * sin_y
    ry = x1 * sin_y + y2 * cos_y
    rz = z2

    return {
        "x": parent["x"] + rx,
        "y": parent["y"] + ry,
        "z": parent["z"] + rz,
        "yaw": wrap_angle(parent["yaw"] + local["yaw"]),
        "tilt": parent["tilt"] + local["tilt"],
        "pitch": parent["pitch"] + local["pitch"],
        "roll": parent["roll"] + local["roll"],
        "twistYaw": local["twistYaw"],
        "tx": local["tx"],
        "ty": local["ty"],
        "tz": local["tz"],
        "scaleX": parent["scaleX"] * local["scaleX"],
        "scaleY": parent["scaleY"] * local["scaleY"],
        "stretchZ": parent["stretchZ"] * local["stretchZ"],
        "opacity": max(0.0, min(1.0, parent["opacity"] * local["opacity"])),
    }


def evaluate_clip_frame(rig: dict[str, Any], clip: dict[str, Any], norm_t: float, camera_yaw: float = 0.0, explode_override: float = 0.0) -> dict[str, Any]:
    kfs = clip.get("keyframes", [])
    dur_ms = float(clip.get("durationMs", 1000))
    unit = clip.get("timeUnit")

    root_defaults = {"dx": 0.0, "dy": 0.0, "tilt": 0.0, "scaleX": 1.0, "scaleY": 1.0, "stretchZ": 1.0, "yaw": 0.34, "explode": 0.0, "opacity": 1.0}
    if not kfs:
        pose = dict(root_defaults)
        root_y, root_z = 0.0, 0.0
    elif len(kfs) == 1:
        k = kfs[0]
        pose = {key: float(k.get(key, val)) for key, val in root_defaults.items()}
        if "dy" not in k and "z" in k:
            pose["dy"] = -float(k["z"])
        root_y = float(k.get("y", 0.0))
        root_z = float(k.get("z", -pose["dy"]))
    else:
        p_kf, n_kf, t0, t1 = find_bracketing_pair(kfs, norm_t, dur_ms, unit)
        span = t1 - t0
        local_t = (norm_t - t0) / span if span > 1e-6 else 0.0
        eased = apply_easing(n_kf.get("ease") or p_kf.get("ease"), local_t)
        pose = {}
        for key, val in root_defaults.items():
            v0 = float(p_kf.get(key, -float(p_kf["z"]) if key == "dy" and "dy" not in p_kf and "z" in p_kf else val))
            v1 = float(n_kf.get(key, -float(n_kf["z"]) if key == "dy" and "dy" not in n_kf and "z" in n_kf else val))
            pose[key] = lerp_angle_shortest(v0, v1, eased) if key == "yaw" else lerp(v0, v1, eased)
        spin_turns = float(clip.get("spinYawTurns", 0.0) or 0.0)
        if spin_turns != 0.0:
            pose["yaw"] = wrap_angle(pose["yaw"] + spin_turns * TWO_PI * norm_t)
        root_y = lerp(float(p_kf.get("y", 0.0)), float(n_kf.get("y", 0.0)), eased)
        root_z = lerp(float(p_kf.get("z", -float(p_kf.get("dy", 0.0)))), float(n_kf.get("z", -float(n_kf.get("dy", 0.0)))), eased)

    root_tr = {
        "x": pose["dx"],
        "y": root_y,
        "z": root_z,
        "yaw": pose["yaw"],
        "tilt": pose["tilt"],
        "pitch": 0.0,
        "roll": 0.0,
        "twistYaw": 0.0,
        "tx": 0.0,
        "ty": 0.0,
        "tz": 0.0,
        "scaleX": 1.0,
        "scaleY": 1.0,
        "stretchZ": pose["stretchZ"],
        "opacity": pose["opacity"],
    }

    parts_list = rig.get("parts", [])
    part_map = {p["id"]: p for p in parts_list}
    resolved: dict[str, dict[str, Any]] = {}
    tracks = clip.get("partTracks") or {}

    def resolve(part: dict[str, Any]) -> dict[str, Any]:
        pid = part["id"]
        if pid in resolved:
            return resolved[pid]
        parent_tr = root_tr
        par_id = part.get("parentId")
        if par_id and par_id in part_map:
            parent_tr = resolve(part_map[par_id])["worldTransform"]
        local_tr, frame_id, local_explode = eval_track(tracks.get(pid, []), norm_t, dur_ms, unit)
        wt = compose_transform(parent_tr, local_tr, part.get("offset", {}))

        limb_joints = None
        if part.get("limb"):
            lb = part["limb"]
            rt = lb["restTarget"]
            root_pt = (wt["x"], wt["y"], wt["z"])
            lx = float(rt["x"]) + local_tr["tx"]
            ly = float(rt["y"]) + local_tr["ty"]
            lz = (float(rt["z"]) + local_tr["tz"]) * wt["stretchZ"]
            cy, sy = math.cos(wt["yaw"]), math.sin(wt["yaw"])
            end_pt = (root_pt[0] + lx * cy - ly * sy, root_pt[1] + lx * sy + ly * cy, root_pt[2] + lz)
            mid_pt = None
            lower_len = float(lb.get("lowerLength") or 0.0)
            if lower_len > 0.0:
                bh = lb.get("bendHint") or {"x": 0.0, "y": 1.0, "z": 0.0}
                w_hint = (float(bh["x"]) * cy - float(bh["y"]) * sy, float(bh["x"]) * sy + float(bh["y"]) * cy, float(bh["z"]))
                mid_pt = solve_two_bone_ik(
                    root_pt,
                    end_pt,
                    float(lb["upperLength"]) * wt["stretchZ"],
                    lower_len * wt["stretchZ"],
                    w_hint,
                )
            limb_joints = {
                "root": root_pt,
                "mid": mid_pt,
                "end": end_pt,
                "samplesPerSegment": lb.get("samplesPerSegment"),
            }

        out = {
            "part": part,
            "frameId": frame_id or part["model"].get("defaultFrameId", "f0"),
            "worldTransform": wt,
            "explode": max(float(pose["explode"]), float(explode_override), local_explode),
            "limbJoints": limb_joints,
        }
        resolved[pid] = out
        return out

    evaluated_parts = [resolve(p) for p in parts_list]
    return {"pose": pose, "parts": evaluated_parts, "cameraYaw": camera_yaw}


def apply_outline(img: Image.Image, color: tuple[int, int, int, int]) -> Image.Image:
    w, h = img.size
    alpha = img.getchannel("A")
    outline = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    solid = Image.new("RGBA", (w, h), color)
    for dx, dy in ((-1, 0), (1, 0), (0, -1), (0, 1)):
        layer = Image.new("RGBA", (w, h), (0, 0, 0, 0))
        shifted_a = Image.new("L", (w, h), 0)
        shifted_a.paste(alpha, (dx, dy))
        layer.paste(solid, (0, 0), shifted_a)
        outline.alpha_composite(layer)
    outline.alpha_composite(img)
    return outline


def render_frame_image(
    rig: dict[str, Any],
    model_cache: dict[str, dict[str, tuple[int, int, int, list[Image.Image]]]],
    clip: dict[str, Any],
    norm_t: float,
    size: int = 220,
    pitch_scale: float = 0.26,
    camera_yaw: float = 0.0,
    explode_override: float = 0.0,
    show_skeleton: bool = False,
) -> Image.Image:
    eval_f = evaluate_clip_frame(rig, clip, norm_t, camera_yaw, explode_override)
    pose = eval_f["pose"]
    parts = eval_f["parts"]

    canvas_size = int(size * 1.4)
    out = Image.new("RGBA", (canvas_size, canvas_size), (0, 0, 0, 0))

    # Ground shadow
    shadow = Image.new("RGBA", (canvas_size, canvas_size), (0, 0, 0, 0))
    sdraw = ImageDraw.Draw(shadow)
    cx = canvas_size // 2
    ground_y = int(canvas_size * 0.80)
    jump_h = max(0.0, min(1.0, -pose["dy"] / 6.0))
    sh_scale = 1.0 - jump_h * 0.28
    sh_alpha = int(125 * (1.0 - jump_h * 0.45))
    rw = max(4, int(size * 0.26 * sh_scale))
    rh = max(2, int(size * 0.072 * sh_scale))
    sdraw.ellipse((cx - rw, ground_y - rh + 2, cx + rw, ground_y + rh + 2), fill=(0, 0, 0, sh_alpha))
    out.alpha_composite(shadow)

    # Rest-pose stable bounds
    part_map = {p["id"]: p for p in rig.get("parts", [])}
    rest_pos_cache: dict[str, tuple[float, float, float]] = {}

    def get_rest_pos(p: dict[str, Any]) -> tuple[float, float, float]:
        pid = p["id"]
        if pid in rest_pos_cache:
            return rest_pos_cache[pid]
        par = p.get("parentId")
        px0, py0, pz0 = get_rest_pos(part_map[par]) if par and par in part_map else (0.0, 0.0, 0.0)
        off = p.get("offset", {})
        res = (px0 + float(off.get("x", 0.0)), py0 + float(off.get("y", 0.0)), pz0 + float(off.get("z", 0.0)))
        rest_pos_cache[pid] = res
        return res

    min_wz, max_wz, max_horiz = 0.0, 16.0, 16.0
    entries = []
    for ep in parts:
        wt = ep["worldTransform"]
        if wt["opacity"] <= 0.005:
            continue
        m = ep["part"]["model"]
        frames = model_cache.get(m["id"], {})
        bmp = frames.get(ep["frameId"]) or (next(iter(frames.values())) if frames else None)
        if not bmp:
            continue
        bw, bd, bh, slices = bmp
        piv = m.get("pivot") or {"x": 0.5, "y": 0.5, "z": 0.0}
        px_n, py_n, pz_n = float(piv.get("x", 0.5)), float(piv.get("y", 0.5)), float(piv.get("z", 0.0))
        rp = get_rest_pos(ep["part"])
        bot_z = rp[2] - pz_n * bh
        top_z = bot_z + bh
        rcx = rp[0] + (0.5 - px_n) * bw
        rcy = rp[1] + (0.5 - py_n) * bd
        min_wz = min(min_wz, bot_z)
        max_wz = max(max_wz, top_z)
        max_horiz = max(max_horiz, bw + abs(rcx) * 2.0, bd + abs(rcy) * 2.0)
        if ep["part"].get("limb"):
            rt = ep["part"]["limb"]["restTarget"]
            ex, ey, ez = rp[0] + float(rt["x"]), rp[1] + float(rt["y"]), rp[2] + float(rt["z"])
            min_wz = min(min_wz, rp[2], ez)
            max_wz = max(max_wz, rp[2], ez)
            max_horiz = max(max_horiz, bw + abs(ex) * 2.0, bd + abs(ey) * 2.0)
        entries.append((ep, bmp, px_n, py_n, pz_n))

    if not entries:
        return out

    rig_span_z = max(16.0, max_wz - min_wz)
    ref_dim = max(rig_span_z, max_horiz * 0.92)
    effective_size = size * 0.92
    voxel_unit = (effective_size * 0.92) / ref_dim
    clamped_pitch = max(0.05, min(0.99, pitch_scale))
    base_slice_pitch = voxel_unit * math.sqrt(max(0.08, 1.0 - clamped_pitch * clamped_pitch))
    scale_unit = size / 24.0
    cur_cx = cx + pose["dx"] * scale_unit
    cur_ground_y = ground_y + pose["dy"] * scale_unit
    base_z0_y = cur_ground_y - base_slice_pitch * 1.0

    sub_steps = 1 if explode_override > 0.04 else max(2, min(4, math.ceil(voxel_unit * 1.1)))
    cos_c, sin_c = math.cos(camera_yaw), math.sin(camera_yaw)

    stack_buf = Image.new("RGBA", (canvas_size, canvas_size), (0, 0, 0, 0))
    slice_draws: list[dict[str, Any]] = []

    for ep, (bw, bd, bh, slices), px_n, py_n, pz_n in entries:
        wt = ep["worldTransform"]
        rel_x = wt["x"] - pose["dx"]
        rel_y = wt["y"]
        part_z = wt["z"] + pose["dy"]
        view_x = rel_x * cos_c - rel_y * sin_c
        view_y = rel_x * sin_c + rel_y * cos_c
        part_yaw = wt["yaw"] + camera_yaw
        explode_mul = 1.0 + ep["explode"] * 0.85
        rel_sx, rel_sy = wt["scaleX"] * pose["scaleX"], wt["scaleY"] * pose["scaleY"]
        sprite_w = max(1, round(bw * voxel_unit * (15.8 / 16.0)))
        sprite_d = max(1, round(bd * voxel_unit * (15.8 / 16.0)))

        if ep["limbJoints"]:
            lj = ep["limbJoints"]
            segs = [(lj["root"], lj["mid"]), (lj["mid"], lj["end"])] if lj["mid"] else [(lj["root"], lj["end"])]
            for seg_i, (a, b) in enumerate(segs):
                seg_len = math.sqrt((b[0] - a[0]) ** 2 + (b[1] - a[1]) ** 2 + (b[2] - a[2]) ** 2)
                samples = int(lj["samplesPerSegment"] or max(3, math.ceil(seg_len)))
                for si in range(samples):
                    u = (si + 0.5) / samples
                    gu = (seg_i + u) / len(segs)
                    sidx = 0 if bh <= 1 else max(0, min(bh - 1, round((1.0 - gu) * (bh - 1))))
                    wx, wy, wz = lerp(a[0], b[0], u), lerp(a[1], b[1], u), lerp(a[2], b[2], u)
                    srx, sry = wx - pose["dx"], wy
                    svx, svy = srx * cos_c - sry * sin_c, srx * sin_c + sry * cos_c
                    swz = wz + pose["dy"]
                    slice_draws.append({
                        "bmp": slices[sidx],
                        "bw": bw,
                        "bd": bd,
                        "px_n": px_n,
                        "py_n": py_n,
                        "local_z": sidx,
                        "pivot_lz": sidx,
                        "sprite_w": sprite_w,
                        "sprite_d": sprite_d,
                        "piv_sx": cur_cx + svx * voxel_unit,
                        "piv_sy": base_z0_y - swz * explode_mul * base_slice_pitch + svy * voxel_unit * pitch_scale,
                        "stretch_z": 1.0,
                        "pitch": 0.0,
                        "roll": 0.0,
                        "slice_yaw": part_yaw,
                        "screen_tilt": 0.0,
                        "rel_tilt": 0.0,
                        "rel_sx": rel_sx,
                        "rel_sy": rel_sy,
                        "explode_mul": explode_mul,
                        "sort_layer": math.floor(swz * explode_mul),
                        "sort_vy": svy,
                        "sort_wz": swz * explode_mul,
                    })
            continue

        part_pitch, part_roll = wt["pitch"], wt["roll"]
        part_twist = wt["twistYaw"]
        rel_tilt = wt["tilt"] - pose["tilt"]
        cos_py, sin_py = math.cos(part_yaw), math.sin(part_yaw)
        sin_r, cos_r = math.sin(part_roll), math.cos(part_roll)
        sin_p, cos_p = math.sin(part_pitch), math.cos(part_pitch)
        u_dx, u_dy, u_dz = sin_r, cos_r * sin_p, cos_r * cos_p
        u_vx, u_vy = u_dx * cos_py - u_dy * sin_py, u_dx * sin_py + u_dy * cos_py
        sin_rt, cos_rt = math.sin(rel_tilt), math.cos(rel_tilt)
        u_sx = u_vx * voxel_unit
        u_sup = u_dz * base_slice_pitch - u_vy * voxel_unit * pitch_scale
        screen_tilt = math.atan2(u_sx * cos_rt + u_sup * sin_rt, -u_sx * sin_rt + u_sup * cos_rt)
        pivot_lz = pz_n * bh
        piv_sx = cur_cx + view_x * voxel_unit
        piv_sy = base_z0_y - part_z * explode_mul * base_slice_pitch + view_y * voxel_unit * pitch_scale
        cx_off, cy_off = (0.5 - px_n) * bw, (0.5 - py_n) * bd

        for lz in range(bh):
            twist_frac = (lz - pivot_lz) / (bh - 1) if part_twist != 0.0 and bh > 1 else 0.0
            syaw = part_yaw + twist_frac * part_twist
            scos, ssin = math.cos(syaw), math.sin(syaw)
            dz_mid = (lz + 0.5 - pivot_lz) * wt["stretchZ"]
            dxl = dz_mid * sin_r
            dz1 = dz_mid * cos_r
            dyl = dz1 * sin_p
            dz2 = dz1 * cos_p
            swz = (part_z + dz2) * explode_mul
            svy = view_y + (cx_off + dxl) * ssin + (cy_off + dyl) * scos
            slice_draws.append({
                "bmp": slices[lz],
                "bw": bw,
                "bd": bd,
                "px_n": px_n,
                "py_n": py_n,
                "local_z": lz,
                "pivot_lz": pivot_lz,
                "sprite_w": sprite_w,
                "sprite_d": sprite_d,
                "piv_sx": piv_sx,
                "piv_sy": piv_sy,
                "stretch_z": wt["stretchZ"],
                "pitch": part_pitch,
                "roll": part_roll,
                "slice_yaw": syaw,
                "screen_tilt": screen_tilt,
                "rel_tilt": rel_tilt,
                "rel_sx": rel_sx,
                "rel_sy": rel_sy,
                "explode_mul": explode_mul,
                "sort_layer": math.floor(swz),
                "sort_vy": svy,
                "sort_wz": swz,
            })

    slice_draws.sort(key=lambda it: (it["sort_layer"], round(it["sort_vy"], 3), it["sort_wz"]))

    rotated_cache: dict[tuple[int, float, int, int, float, float], tuple[Image.Image, float, float]] = {}

    for it in slice_draws:
        bmp_img: Image.Image = it["bmp"]
        if bmp_img.getbbox() is None:
            continue
        cache_k = (id(bmp_img), round(it["slice_yaw"], 3), it["sprite_w"], it["sprite_d"], round(it["screen_tilt"], 3), round(it["rel_sx"], 3))
        if cache_k not in rotated_cache:
            # Build padded canvas so pivot lands at center before yaw -> pitch squash -> screen tilt
            pw, pd = it["sprite_w"], it["sprite_d"]
            scaled = bmp_img.resize((pw, pd), resample=Image.Resampling.NEAREST)
            pad = max(pw, pd) * 2
            pad_im = Image.new("RGBA", (pad, pad), (0, 0, 0, 0))
            ox = round(pad * 0.5 - pw * it["px_n"])
            oy = round(pad * 0.5 - pd * it["py_n"])
            pad_im.paste(scaled, (ox, oy))
            rot_yaw = pad_im.rotate(-math.degrees(it["slice_yaw"]), resample=Image.Resampling.NEAREST, expand=False)
            sq_w = max(1, round(pad * it["rel_sx"]))
            sq_h = max(1, round(pad * it["rel_sy"] * pitch_scale))
            squashed = rot_yaw.resize((sq_w, sq_h), resample=Image.Resampling.NEAREST)
            if abs(it["screen_tilt"]) > 1e-3:
                squashed = squashed.rotate(-math.degrees(it["screen_tilt"]), resample=Image.Resampling.NEAREST, expand=True)
            bbox = squashed.getbbox()
            if bbox is None:
                rotated_cache[cache_k] = (Image.new("RGBA", (1, 1), (0, 0, 0, 0)), 0.0, 0.0)
            else:
                cropped = squashed.crop(bbox)
                off_x = bbox[0] - squashed.width * 0.5
                off_y = bbox[1] - squashed.height * 0.5
                rotated_cache[cache_k] = (cropped, off_x, off_y)

        sprite_crop, off_x, off_y = rotated_cache[cache_k]
        if sprite_crop.width <= 1 and sprite_crop.getbbox() is None:
            continue

        sin_r, cos_r = math.sin(it["roll"]), math.cos(it["roll"])
        sin_p, cos_p = math.sin(it["pitch"]), math.cos(it["pitch"])
        scos, ssin = math.cos(it["slice_yaw"]), math.sin(it["slice_yaw"])
        sin_rt, cos_rt = math.sin(it["rel_tilt"]), math.cos(it["rel_tilt"])
        for sub in range(sub_steps):
            dz = (it["local_z"] + sub / sub_steps - it["pivot_lz"]) * it["stretch_z"]
            dxl = dz * sin_r
            dz1 = dz * cos_r
            dyl = dz1 * sin_p
            dz2 = dz1 * cos_p
            svx = dxl * scos - dyl * ssin
            svy = dxl * ssin + dyl * scos
            h_px = dz2 * it["explode_mul"] * base_slice_pitch
            sx = it["piv_sx"] + svx * voxel_unit + h_px * sin_rt
            sy = it["piv_sy"] - h_px * cos_rt + svy * voxel_unit * pitch_scale
            stack_buf.alpha_composite(sprite_crop, (round(sx + off_x), round(sy + off_y)))

    outlined = apply_outline(stack_buf, (11, 16, 32, 255))
    out.alpha_composite(outlined)

    if show_skeleton:
        sk_draw = ImageDraw.Draw(out)

        def proj(wx: float, wy: float, wz: float) -> tuple[float, float]:
            rx, ry = wx - pose["dx"], wy
            vx, vy = rx * cos_c - ry * sin_c, rx * sin_c + ry * cos_c
            wz_off = wz + pose["dy"]
            return (
                cur_cx + vx * voxel_unit,
                base_z0_y - wz_off * (1.0 + explode_override * 0.85) * base_slice_pitch + vy * voxel_unit * pitch_scale,
            )

        for ep, _bmp, _px, _py, _pz in entries:
            if ep["limbJoints"]:
                lj = ep["limbJoints"]
                pts = [proj(*lj["root"])]
                if lj["mid"]:
                    pts.append(proj(*lj["mid"]))
                pts.append(proj(*lj["end"]))
                sk_draw.line(pts, fill=(56, 189, 248, 255), width=2)
                for px, py in pts:
                    sk_draw.ellipse((px - 3, py - 3, px + 3, py + 3), fill=(251, 191, 36, 255))
            else:
                wt = ep["worldTransform"]
                jx, jy = proj(wt["x"], wt["y"], wt["z"])
                sk_draw.ellipse((jx - 2, jy - 2, jx + 2, jy + 2), fill=(56, 189, 248, 255))

    return out


def safe_name(s: str) -> str:
    return re.sub(r"[^a-zA-Z0-9_-]+", "_", s).strip("_") or "clip"


def make_panel_bg(w: int, h: int, label: str) -> Image.Image:
    im = Image.new("RGBA", (w, h), (15, 20, 34, 255))
    draw = ImageDraw.Draw(im)
    draw.rectangle((0, 0, w - 1, h - 1), outline=(38, 49, 77, 255), width=1)
    draw.line((10, int(h * 0.80) + 2, w - 10, int(h * 0.80) + 2), fill=(36, 48, 74, 255), width=1)
    draw.text((8, 6), label, fill=(148, 163, 184, 255))
    return im


def main() -> None:
    parser = argparse.ArgumentParser(description="Deterministic Voxlet QA sprite-stack sheet & GIF renderer.")
    parser.add_argument("asset", help="Path to *.voxlet.json asset bundle")
    parser.add_argument("--motion", help="Optional *.motion.json bundle to merge before rendering")
    parser.add_argument("--clips", help="Comma-separated clip IDs to render (default: all clips in asset)")
    parser.add_argument("--out", default="qa-out", help="Output directory")
    parser.add_argument("--size", type=int, default=180, help="Logical sprite stage size in px (default: 180)")
    parser.add_argument("--pitch", type=float, default=0.26, help="Camera pitchScale (default: 0.26)")
    parser.add_argument("--yaw-deg", type=float, default=0.0, help="Extra camera yaw offset in degrees for clips (default: 0)")
    parser.add_argument("--fps", type=int, default=16, help="GIF frame rate (default: 16)")
    parser.add_argument("--skeleton", action="store_true", help="Overlay 2-bone IK skeleton & part pivots")
    args = parser.parse_args()

    asset_path = Path(args.asset).resolve()
    bundle = json.loads(asset_path.read_text(encoding="utf-8"))
    rig = bundle.get("rig") or bundle
    clips: dict[str, Any] = dict(rig.get("clips") or {})
    clips.update(bundle.get("clips") or {})

    if args.motion:
        mb = json.loads(Path(args.motion).resolve().read_text(encoding="utf-8"))
        mclip = mb.get("clip") or mb
        clips[mclip["id"]] = mclip

    if not clips:
        clips["rest"] = {
            "id": "rest",
            "name": "Rest",
            "mode": "hold",
            "durationMs": 1000,
            "keyframes": [{"t": 0, "dx": 0, "dy": 0, "yaw": 0.24}],
        }

    out_dir = Path(args.out).resolve()
    out_dir.mkdir(parents=True, exist_ok=True)
    model_cache = build_model_cache(rig)

    default_id = bundle.get("defaultClipId") or next(iter(clips))
    rest_clip = clips.get(default_id) or next(iter(clips.values()))

    # 1. 5-panel Turnaround + Spread Strip
    angles = [("Front 0d", 0.0), ("3/4 45d", math.pi * 0.25), ("Side 90d", math.pi * 0.5), ("Back 180d", math.pi), ("Spread", 0.35)]
    sample_im = render_frame_image(rig, model_cache, rest_clip, 0.0, size=args.size, pitch_scale=args.pitch)
    pw, ph = sample_im.size
    turn_sheet = Image.new("RGBA", (pw * len(angles), ph), (11, 15, 25, 255))
    for idx, (lbl, yaw_v) in enumerate(angles):
        panel = make_panel_bg(pw, ph, lbl)
        expl = 0.55 if lbl == "Spread" else 0.0
        # Override pose yaw cleanly for neutral turnaround angles
        neutral_clip = {
            "id": "qa-turn",
            "mode": "hold",
            "durationMs": 1000,
            "keyframes": [{"t": 0, "dx": 0, "dy": 0, "yaw": yaw_v, "explode": expl}],
        }
        fg = render_frame_image(rig, model_cache, neutral_clip, 0.0, size=args.size, pitch_scale=args.pitch, explode_override=expl, show_skeleton=args.skeleton)
        panel.alpha_composite(fg)
        turn_sheet.alpha_composite(panel, (idx * pw, 0))
    turn_path = out_dir / "turnaround.png"
    turn_sheet.save(turn_path)
    print(f"Wrote {turn_path}")

    cam_yaw = math.radians(args.yaw_deg)

    # 2. Per-Clip 8-frame Contact Sheet + Animated GIF
    wanted = [c.strip() for c in args.clips.split(",") if c.strip()] if args.clips else list(clips.keys())
    for cid in wanted:
        if cid not in clips:
            print(f"Warning: clip '{cid}' not found, skipping.")
            continue
        clip = clips[cid]
        sname = safe_name(cid)

        # Contact sheet (8 frames: 0.00 .. 0.875)
        n_sheet = 8
        sheet = Image.new("RGBA", (pw * n_sheet, ph), (11, 15, 25, 255))
        for fi in range(n_sheet):
            t_val = fi / float(n_sheet)
            panel = make_panel_bg(pw, ph, f"{cid} t={t_val:.2f}")
            fg = render_frame_image(rig, model_cache, clip, t_val, size=args.size, pitch_scale=args.pitch, camera_yaw=cam_yaw, show_skeleton=args.skeleton)
            panel.alpha_composite(fg)
            sheet.alpha_composite(panel, (fi * pw, 0))
        sheet_path = out_dir / f"{sname}-sheet.png"
        sheet.save(sheet_path)

        # Looping GIF
        dur_ms = max(200.0, float(clip.get("durationMs", 1200)))
        n_gif = max(8, min(60, round((dur_ms / 1000.0) * args.fps)))
        frame_dur = max(20, round(dur_ms / n_gif))
        gif_frames: list[Image.Image] = []
        for gi in range(n_gif):
            t_val = gi / float(n_gif)
            bg = Image.new("RGBA", (pw, ph), (15, 20, 34, 255))
            fg = render_frame_image(rig, model_cache, clip, t_val, size=args.size, pitch_scale=args.pitch, camera_yaw=cam_yaw, show_skeleton=args.skeleton)
            bg.alpha_composite(fg)
            gif_frames.append(bg.convert("P", palette=Image.Palette.ADAPTIVE, colors=255))

        gif_path = out_dir / f"{sname}.gif"
        gif_frames[0].save(
            gif_path,
            save_all=True,
            append_images=gif_frames[1:],
            duration=frame_dur,
            loop=0,
            disposal=2,
        )
        print(f"Wrote {sheet_path} + {gif_path} ({n_gif} frames @ {frame_dur}ms)")


if __name__ == "__main__":
    main()
