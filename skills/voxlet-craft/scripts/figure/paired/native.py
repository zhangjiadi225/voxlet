from __future__ import annotations

import base64
import io
import math

import numpy as np
from PIL import Image
from scipy.spatial.transform import Rotation

from .kinematics import rotation

_BASIS = np.array(
    [
        [1.0, 0.0, 0.0],
        [0.0, 0.0, -1.0],
        [0.0, -1.0, 0.0],
    ],
    dtype=np.float64,
)
_POINT_RADIUS = 0.83
_MAT_METALLIC = 0.0
_MAT_ROUGHNESS = 0.98
_MAT_EMISSIVE = 0.2
_EPS = 1e-6
_HALF_TURN_DOT = 0.0021


def _clean(value: float, digits: int | None = None) -> float:
    out = float(value)
    if digits is not None:
        out = round(out, digits)
    return 0.0 if abs(out) < 1e-12 else out


def _vec3(values, digits: int | None = None) -> list[float]:
    return [_clean(values[0], digits), _clean(values[1], digits), _clean(values[2], digits)]


def _src_to_native_delta(vec) -> list[float]:
    return [_clean(vec[0]), _clean(-vec[2]), _clean(-vec[1])]


def _material(rgb) -> dict:
    return {
        "rgb": [int(rgb[0]), int(rgb[1]), int(rgb[2])],
        "metallic": _MAT_METALLIC,
        "roughness": _MAT_ROUGHNESS,
        "emissive": _MAT_EMISSIVE,
    }


def _encode_png_b64(rgba: np.ndarray) -> str:
    arr = np.ascontiguousarray(rgba, dtype=np.uint8)
    buf = io.BytesIO()
    Image.fromarray(arr).save(buf, format="PNG")
    return base64.b64encode(buf.getvalue()).decode("ascii")


def _build_parts(g: dict) -> dict:
    parts = {}
    for name, info in g["parts"].items():
        part: dict = {
            "role": str(info["role"]),
            "parent": info["parent"],
        }
        if name.endswith("_l"):
            part["side"] = "left"
        elif name.endswith("_r"):
            part["side"] = "right"
        parts[name] = part
    return parts


def _build_front(g: dict, layers: dict) -> dict:
    w, h = int(g["size"][0]), int(g["size"][1])
    pad = max(1, round(0.2 * h))
    canvas_w = w + 2 * pad
    canvas_h = h + 2 * pad
    tiles = {}
    live_layers = []
    for name, info in g["parts"].items():
        tiles[name] = {
            "png": _encode_png_b64(layers[name]),
            "origin": [pad, pad],
        }
        px, py = float(info["pivot"][0]), float(info["pivot"][1])
        live_layers.append(
            {
                "part": name,
                "pivot": [
                    _clean(min(max(px + pad, 0.0), float(canvas_w))),
                    _clean(min(max(py + pad, 0.0), float(canvas_h))),
                ],
                "frames": [name],
                "sampling": "nearest",
            }
        )
    return {
        "kind": "pixels",
        "canvas": [canvas_w, canvas_h],
        "world_height": float(canvas_h),
        "live": {
            "tiles": tiles,
            "layers": live_layers,
        },
    }


def _surface_bottom(g: dict, cloud: dict) -> float:
    bottom = float(g["bounds"][3])
    for name in g["parts"]:
        xyz = cloud.get(name, {}).get("xyz")
        if xyz is not None and len(xyz) > 0:
            max_y = float(np.max(xyz[:, 1]))
            bottom = max(bottom, max_y)
    return bottom


def _build_solid(g: dict, cloud: dict) -> dict:
    w = float(g["size"][0])
    half_w = w * 0.5
    bottom = _surface_bottom(g, cloud)
    parts_meta = g["parts"]
    nodes = {}

    for name, info in parts_meta.items():
        piv = info["pivot"]
        px, py, pd = float(piv[0]), float(piv[1]), float(piv[2])
        parent = info["parent"]
        if parent is None:
            offset = [_clean(px - half_w), _clean(-pd), _clean(bottom - py)]
        else:
            pp = parts_meta[parent]["pivot"]
            offset = [
                _clean(px - float(pp[0])),
                _clean(-(pd - float(pp[2]))),
                _clean(-(py - float(pp[1]))),
            ]

        entry = cloud[name]
        xyz = np.asarray(entry["xyz"], dtype=np.float64)
        normals = np.asarray(entry["normal"], dtype=np.float64)
        rgbs = np.asarray(entry["rgb"], dtype=np.uint8)
        uvs = np.asarray(entry["uv"], dtype=np.int64)

        ink_points = {}
        support_points = {}
        ink_default_rgb = None
        support_default_rgb = None
        inferred_idx = 0

        for i in range(len(xyz)):
            rx = float(xyz[i, 0]) - px
            ry = float(xyz[i, 1]) - py
            rd = float(xyz[i, 2]) - pd
            nx = float(normals[i, 0])
            ny = float(normals[i, 1])
            nd = float(normals[i, 2])
            nn = np.array([nx, -nd, -ny], dtype=np.float64)
            nlen = float(np.linalg.norm(nn))
            if nlen > 1e-8:
                nn /= nlen
            else:
                nn = np.array([0.0, -1.0, 0.0], dtype=np.float64)

            rgb = rgbs[i]
            mat = _material(rgb)
            point = {
                "pos": [_clean(rx, 4), _clean(-rd, 4), _clean(-ry, 4)],
                "normal": _vec3(nn, 5),
                "radius": _POINT_RADIUS,
                "material": mat,
            }
            u, v = int(uvs[i, 0]), int(uvs[i, 1])
            if u >= 0 and v >= 0:
                if ink_default_rgb is None:
                    ink_default_rgb = rgb
                ink_points[f"p{u}_{v}"] = point
            else:
                if support_default_rgb is None:
                    support_default_rgb = rgb
                support_points[f"i{inferred_idx}"] = point
                inferred_idx += 1

        patches = {}
        if ink_points:
            patches["ink"] = {
                "material": _material(ink_default_rgb),
                "shape": {"kind": "points", "points": ink_points},
            }
        if support_points:
            patches["support"] = {
                "material": _material(support_default_rgb),
                "shape": {"kind": "points", "points": support_points},
            }

        nodes[name] = {
            "offset": offset,
            "patches": patches,
        }

    return {
        "kind": "surface",
        "spacing": 1.0,
        "double_sided": True,
        "nodes": nodes,
    }


def _trs_key_live(ms: int, row) -> dict:
    r_mat = np.asarray(rotation(row, flat=True), dtype=np.float64)
    roll_rad = math.atan2(float(r_mat[1, 0]), float(r_mat[0, 0]))
    half = 0.5 * roll_rad
    sx = max(float(row[6]), 1e-4)
    sy = max(float(row[7]), 1e-4)
    return {
        "ms": int(ms),
        "translation": [_clean(row[0]), _clean(row[1]), 0.0],
        "rotation_quat": [0.0, 0.0, _clean(math.sin(half)), _clean(math.cos(half))],
        "scale": [_clean(sx), _clean(sy), 1.0],
    }


def _trs_key_solid(ms: int, row) -> dict:
    r_src = np.asarray(rotation(row, flat=False), dtype=np.float64)
    r_nat = _BASIS @ r_src @ _BASIS
    q = Rotation.from_matrix(r_nat).as_quat()
    q = q / float(np.linalg.norm(q))
    sx = max(float(row[6]), 1e-4)
    sy = max(float(row[7]), 1e-4)
    sd = max(float(row[8]), 1e-4)
    return {
        "ms": int(ms),
        "translation": _src_to_native_delta(row[0:3]),
        "rotation_quat": [_clean(q[0]), _clean(q[1]), _clean(q[2]), _clean(q[3])],
        "scale": [_clean(sx), _clean(sd), _clean(sy)],
    }


def _slerp(q0: np.ndarray, q1: np.ndarray, u: float) -> np.ndarray:
    dot = float(np.dot(q0, q1))
    if dot < 0.0:
        q1 = -q1
        dot = -dot
    if dot > 0.999999:
        out = (1.0 - u) * q0 + u * q1
    else:
        theta = math.acos(min(max(dot, -1.0), 1.0))
        sin_t = math.sin(theta)
        out = (math.sin((1.0 - u) * theta) * q0 + math.sin(u * theta) * q1) / sin_t
    return out / float(np.linalg.norm(out))


def _finalize_trs_keys(keys: list[dict], looped: bool, live: bool) -> list[dict]:
    if not keys:
        return keys
    out: list[dict] = []
    prev_q: np.ndarray | None = None
    for idx, raw in enumerate(keys):
        if looped and idx == len(keys) - 1 and len(keys) >= 2:
            first = out[0]
            q = np.array(first["rotation_quat"], dtype=np.float64)
            if prev_q is not None and float(np.dot(prev_q, q)) < 0.0:
                q = -q
            key = {
                "ms": int(raw["ms"]),
                "translation": list(first["translation"]),
                "rotation_quat": [_clean(q[0]), _clean(q[1]), _clean(q[2]), _clean(q[3])],
                "scale": list(first["scale"]),
            }
        else:
            q = np.array(raw["rotation_quat"], dtype=np.float64)
            q /= float(np.linalg.norm(q))
            if prev_q is not None and float(np.dot(prev_q, q)) < 0.0:
                q = -q
            if live:
                q[0] = 0.0
                q[1] = 0.0
                q /= float(np.linalg.norm(q))
            key = {
                "ms": int(raw["ms"]),
                "translation": list(raw["translation"]),
                "rotation_quat": [_clean(q[0]), _clean(q[1]), _clean(q[2]), _clean(q[3])],
                "scale": list(raw["scale"]),
            }

        if prev_q is not None and abs(float(np.dot(prev_q, q))) < _HALF_TURN_DOT:
            prev_key = out[-1]
            mid_ms = (prev_key["ms"] + key["ms"]) // 2
            if prev_key["ms"] < mid_ms < key["ms"]:
                u = (mid_ms - prev_key["ms"]) / float(key["ms"] - prev_key["ms"])
                qm = _slerp(prev_q, q, u)
                if live:
                    qm[0] = 0.0
                    qm[1] = 0.0
                    qm /= float(np.linalg.norm(qm))
                tm = [
                    _clean(prev_key["translation"][k] * (1.0 - u) + key["translation"][k] * u)
                    for k in range(3)
                ]
                sm = [
                    _clean(prev_key["scale"][k] * (1.0 - u) + key["scale"][k] * u) for k in range(3)
                ]
                if live:
                    tm[2] = 0.0
                    sm[2] = 1.0
                out.append(
                    {
                        "ms": mid_ms,
                        "translation": tm,
                        "rotation_quat": [
                            _clean(qm[0]),
                            _clean(qm[1]),
                            _clean(qm[2]),
                            _clean(qm[3]),
                        ],
                        "scale": sm,
                    }
                )
        out.append(key)
        prev_q = np.array(key["rotation_quat"], dtype=np.float64)
    return out


def _is_stationary(keys: list[dict]) -> bool:
    for key in keys:
        t = key["translation"]
        q = key["rotation_quat"]
        s = key["scale"]
        if max(abs(t[0]), abs(t[1]), abs(t[2])) > _EPS:
            return False
        if max(abs(q[0]), abs(q[1]), abs(q[2])) > _EPS or abs(abs(q[3]) - 1.0) > _EPS:
            return False
        if max(abs(s[0] - 1.0), abs(s[1] - 1.0), abs(s[2] - 1.0)) > _EPS:
            return False
    return True


def _build_actions(g: dict, clips: dict) -> dict:
    part_names = list(g["parts"].keys())
    actions = {}
    for action_name, clip in clips.items():
        beats_ms = [int(ms) for ms in clip["beats_ms"]]
        poses = clip["poses"]
        front_tracks = {}
        solid_tracks = {}
        for part in part_names:
            live_keys = _finalize_trs_keys(
                [_trs_key_live(ms, pose[part]) for ms, pose in zip(beats_ms, poses)],
                looped=True,
                live=True,
            )
            solid_keys = _finalize_trs_keys(
                [_trs_key_solid(ms, pose[part]) for ms, pose in zip(beats_ms, poses)],
                looped=True,
                live=False,
            )
            if not _is_stationary(live_keys):
                front_tracks[part] = {"kind": "trs", "keys": live_keys}
            if not _is_stationary(solid_keys):
                solid_tracks[part] = {"kind": "trs", "keys": solid_keys}

        rep_tracks = {}
        if front_tracks:
            rep_tracks["front"] = front_tracks
        if solid_tracks:
            rep_tracks["solid"] = solid_tracks

        action: dict = {
            "beats_ms": beats_ms,
            "looped": True,
        }
        if rep_tracks:
            action["representation_tracks"] = rep_tracks
        actions[str(action_name)] = action
    return actions


def build_entity(
    g: dict,
    layers: dict,
    cloud: dict,
    clips: dict,
    entity_id: str,
    license_text: str,
) -> dict:
    eid = str(entity_id)
    return {
        "schema_version": 5,
        "entity_id": eid,
        "display_name": eid,
        "license": str(license_text),
        "parts": _build_parts(g),
        "actions": _build_actions(g, clips),
        "representations": {
            "front": _build_front(g, layers),
            "solid": _build_solid(g, cloud),
        },
    }
