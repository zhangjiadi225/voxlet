"""Single-eye blink and joy-eye local occlusion overlay component."""

from __future__ import annotations

import math
from typing import Any, Dict, List, Optional, Sequence, Tuple

import numpy as np
from scipy.ndimage import (
    binary_dilation,
    binary_fill_holes,
    distance_transform_edt,
    gaussian_filter,
)

from .lid_geometry import (
    eval_spline,
    eye_frame,
    interp_profile,
    over,
    project_local,
    smoothstep,
    stroke_sdf_roi,
    wing_polyline,
)
from .lid_texture import parse_texture_guides, sample_outer_texture
from .params import box as parse_box
from .params import channel as parse_channel
from .params import color as parse_color
from .params import integer as parse_int
from .params import keys as check_keys
from .params import number as parse_num
from .params import part as parse_part
from .params import point as parse_point
from .partition import rasterize_paths_in_box

_REQUIRED = ("label", "channel", "box", "eye_parts", "skin_parts", "open_upper", "open_lower", "closed")
_OPTIONAL = (
    "joy_channel",
    "joy_closed",
    "crease",
    "crease_closed",
    "crease_opacity",
    "outer_boundary",
    "lash_outer",
    "protect_parts",
    "protect_paths",
    "erase_paths",
    "lash_width",
    "wings",
    "skin_color",
    "lash_color",
    "lash_edge_color",
    "lash_highlight_color",
    "lash_warm_color",
    "lower_color",
    "crease_color",
    "lid_shadow_color",
    "eye_shadow_color",
    "blink_samples",
    "joy_samples",
)

_MAX_BLINK_SAMPLES = 61
_MAX_JOY_SAMPLES = 31
_MAX_TOTAL_FRAMES = 1000
_MAX_EVAL_PIXELS = 200_000_000
_DEFAULT_EVAL_PIXELS = 160_000_000

_UNIT_BLINK_31 = (
    0.0,
    0.02,
    0.04,
    0.06,
    0.08,
    0.1,
    0.14,
    0.18,
    0.22,
    0.26,
    0.3,
    0.34,
    0.38,
    0.42,
    0.46,
    0.5,
    0.54,
    0.58,
    0.62,
    0.66,
    0.7,
    0.74,
    0.78,
    0.82,
    0.86,
    0.9,
    0.92,
    0.94,
    0.96,
    0.98,
    1.0,
)


def _parse_curve(raw: Any, name: str) -> List[Tuple[float, float]]:
    if not isinstance(raw, list) or len(raw) < 3:
        raise ValueError(f"{name} must be a list of at least 3 [x, y] points")
    return [parse_point(p, f"{name}[{i}]") for i, p in enumerate(raw)]


def _parse_parts(raw: Any, name: str, c: Any, allow_empty: bool = False) -> List[int]:
    if not isinstance(raw, list) or (not allow_empty and not raw):
        raise ValueError(f"{name} must be a list of part names")
    return [c.ids[parse_part(p, c)] for p in raw]


def _parse_unit_channel_max(c: Any, ch_name: str, field_name: str) -> float:
    bounds = c.channels[ch_name]
    if not isinstance(bounds, (list, tuple)) or len(bounds) != 2:
        raise ValueError(f"{field_name} '{ch_name}' must have a 2-element [lo, hi] range")
    lo, hi = bounds
    if isinstance(lo, bool) or isinstance(hi, bool):
        raise ValueError(f"{field_name} '{ch_name}' range bounds must be finite numbers, not bool")
    lo_f, hi_f = float(lo), float(hi)
    if not (math.isfinite(lo_f) and math.isfinite(hi_f)):
        raise ValueError(f"{field_name} '{ch_name}' range bounds must be finite")
    if lo_f != 0.0 or hi_f <= 0.0:
        raise ValueError(f"{field_name} '{ch_name}' must have range [0, positive], got [{lo_f}, {hi_f}]")
    return hi_f


def _dedupe_knots(vals: Sequence[float], hi: float) -> List[float]:
    out: List[float] = [0.0]
    for v in vals:
        if v > out[-1] and v < hi:
            out.append(v)
    if hi > out[-1]:
        out.append(hi)
    return out


def _blink_knots(hi: float, count: int) -> List[float]:
    if count <= 2:
        return [0.0, hi]
    if count == 31:
        vals = [hi * u for u in _UNIT_BLINK_31]
    else:
        u = np.linspace(0.0, 1.0, count, dtype=np.float64)
        vals = [float(hi * v) for v in u]
    return _dedupe_knots(vals, hi)


def _joy_knots(hi: float, count: int) -> List[float]:
    if count <= 2:
        return [0.0, hi]
    vals = [float(hi * (1.0 - (1.0 - i / (count - 1)) ** (1.0 / 2.5))) for i in range(count)]
    return _dedupe_knots(vals, hi)


def _reconstruct_skin(
    rgba: np.ndarray,
    owner: np.ndarray,
    box: Tuple[int, int, int, int],
    skin_ids: Sequence[int],
    protect_ids: Sequence[int],
    erase_local: np.ndarray,
    explicit_skin: Optional[np.ndarray],
    label: str,
    protect_local: Optional[np.ndarray] = None,
) -> Tuple[np.ndarray, np.ndarray]:
    """Color-agnostic harmonic skin reconstruction from surrounding skin_parts pixels."""
    H, W = rgba.shape[:2]
    x0, y0, x1, y1 = box
    bh, bw = y1 - y0, x1 - x0
    pad = max(24, int(round(0.15 * max(bh, bw))))
    px0, py0 = max(0, x0 - pad), max(0, y0 - pad)
    px1, py1 = min(W, x1 + pad), min(H, y1 + pad)
    ph, pw = py1 - py0, px1 - px0
    ox, oy = x0 - px0, y0 - py0

    patch = rgba[py0:py1, px0:px1].astype(np.float32)
    own_pad = owner[py0:py1, px0:px1]
    erase_pad = np.zeros((ph, pw), dtype=bool)
    erase_pad[oy : oy + bh, ox : ox + bw] = erase_local

    is_skin = np.isin(own_pad, skin_ids) & (patch[..., 3] > 235.0)
    is_prot = np.isin(own_pad, protect_ids) if protect_ids else np.zeros((ph, pw), dtype=bool)
    if protect_local is not None:
        is_prot[oy : oy + bh, ox : ox + bw] |= protect_local
    valid = is_skin & (~binary_dilation(erase_pad, iterations=2)) & (~binary_dilation(is_prot, iterations=2))

    n_valid = int(np.count_nonzero(valid))
    if n_valid >= 30:
        pix = patch[valid, :3]
        med = np.median(pix, axis=0).astype(np.float32)
        luma = 0.299 * patch[..., 0] + 0.587 * patch[..., 1] + 0.114 * patch[..., 2]
        med_luma = float(0.299 * med[0] + 0.587 * med[1] + 0.114 * med[2])
        dist = np.linalg.norm(patch[..., :3] - med[None, None, :], axis=-1)
        clean = valid & (luma >= med_luma - 32.0) & (dist <= 58.0)
        if int(np.count_nonzero(clean)) >= 25:
            valid = clean
            n_valid = int(np.count_nonzero(valid))
    elif n_valid >= 16:
        med = np.median(patch[valid, :3], axis=0).astype(np.float32)
    else:
        med = None

    if n_valid < 16:
        global_skin = np.isin(owner, skin_ids) & (rgba[..., 3] > 200)
        if int(np.count_nonzero(global_skin)) >= 16:
            med = np.median(rgba[global_skin, :3].astype(np.float32), axis=0).astype(np.float32)
        elif explicit_skin is not None:
            med = explicit_skin.astype(np.float32)
        else:
            raise ValueError(
                f"blink '{label}': insufficient opaque skin pixels in skin_parts around box {box}; "
                "check skin_parts or provide explicit 'skin_color'"
            )
        out = np.broadcast_to(med[None, None, :], (bh, bw, 3)).copy()
        return out, med

    assert med is not None
    nn = distance_transform_edt(~valid, return_distances=False, return_indices=True)
    fill = patch[nn[0], nn[1], :3].astype(np.float32)
    w_mask = valid.astype(np.float32)
    src = patch[..., :3] * w_mask[..., None]

    for sigma, w_lo, w_hi in ((40.0, 0.005, 0.08), (20.0, 0.02, 0.16), (10.0, 0.05, 0.28), (5.0, 0.10, 0.40)):
        wb = gaussian_filter(w_mask, sigma=sigma, mode="nearest")
        ok = wb > w_lo
        if not np.any(ok):
            continue
        safe = np.where(ok, wb, 1.0)
        conv = np.empty((ph, pw, 3), dtype=np.float32)
        for ch in range(3):
            conv[..., ch] = np.where(
                ok, gaussian_filter(src[..., ch], sigma=sigma, mode="nearest") / safe, fill[..., ch]
            )
        blend = smoothstep(w_lo, w_hi, wb)
        fill = fill * (1.0 - blend[..., None]) + conv * blend[..., None]

    work = np.where(valid[..., None], patch[..., :3], fill).astype(np.float32)
    for sigma, iters in ((3.0, 8), (1.6, 10), (1.0, 5)):
        for _ in range(iters):
            for ch in range(3):
                work[..., ch] = np.where(
                    valid, patch[..., ch], gaussian_filter(work[..., ch], sigma=sigma, mode="nearest")
                )

    return np.clip(work[oy : oy + bh, ox : ox + bw], 0.0, 255.0).astype(np.float32), med


def _sample_lash_palette(
    patch_rgba: np.ndarray,
    lash_mask: np.ndarray,
    skin_med: np.ndarray,
    cfg: dict[str, Any],
    label: str,
) -> dict[str, Optional[np.ndarray]]:
    """Sample lash core/edge from source.png by contrast against skin_med, or use explicit cfg overrides."""

    def _opt_col(key: str, default: Optional[np.ndarray]) -> Optional[np.ndarray]:
        if key in cfg:
            return np.array(parse_color(cfg[key], key), dtype=np.float32)
        return default

    lash_core = _opt_col("lash_color", None)
    lash_edge = _opt_col("lash_edge_color", None)

    if lash_core is None or lash_edge is None:
        valid_lash = lash_mask & (patch_rgba[..., 3] > 200.0)
        if int(np.count_nonzero(valid_lash)) >= 10:
            pix = patch_rgba[valid_lash, :3]
            contrast = np.linalg.norm(pix - skin_med[None, :], axis=-1)
            distinct = pix[contrast >= 25.0]
            pool = distinct if len(distinct) >= 10 else pix
            pool_c = np.linalg.norm(pool - skin_med[None, :], axis=-1)
            p70 = float(np.percentile(pool_c, 70))
            p30 = float(np.percentile(pool_c, 30))
            p65 = float(np.percentile(pool_c, 65))
            core_pool = pool[pool_c >= p70]
            sampled_core = np.median(core_pool, axis=0).astype(np.float32)
            mid_pool = pool[(pool_c >= p30) & (pool_c <= p65)]
            sampled_edge = (
                np.median(mid_pool, axis=0).astype(np.float32)
                if len(mid_pool) >= 5
                else (0.75 * sampled_core + 0.25 * skin_med).astype(np.float32)
            )
            if lash_core is None:
                lash_core = sampled_core
            if lash_edge is None:
                lash_edge = sampled_edge
        elif lash_core is not None:
            lash_edge = (0.75 * lash_core + 0.25 * skin_med).astype(np.float32)
        else:
            raise ValueError(
                f"blink '{label}': could not sample lash color from eye_parts/lash_outer; "
                "check eye_parts or provide explicit 'lash_color' and 'lash_edge_color'"
            )

    assert lash_core is not None and lash_edge is not None
    return {
        "core": lash_core,
        "edge": lash_edge,
        "hi": _opt_col("lash_highlight_color", None),
        "warm": _opt_col("lash_warm_color", (0.55 * lash_edge + 0.45 * skin_med).astype(np.float32)),
        "lower": _opt_col("lower_color", (0.70 * lash_edge + 0.30 * skin_med).astype(np.float32)),
        "crease": _opt_col("crease_color", (0.45 * lash_edge + 0.55 * skin_med).astype(np.float32)),
        "lid_sh": _opt_col("lid_shadow_color", (0.22 * lash_edge + 0.78 * skin_med).astype(np.float32)),
        "eye_sh": _opt_col("eye_shadow_color", lash_edge),
    }


def _parse_outer_boundary(raw: Any) -> dict[str, Any]:
    if not isinstance(raw, dict):
        raise ValueError("outer_boundary must be an object")
    check_keys(
        raw,
        ("polyline", "outer_color", "edge_color"),
        ("edge_width", "feather", "end_fade", "max_outer", "texture_guides"),
    )
    poly_raw = raw["polyline"]
    if not isinstance(poly_raw, list) or len(poly_raw) < 2:
        raise ValueError("outer_boundary.polyline must be a list of at least 2 [x, y] points")
    poly = [parse_point(p, f"outer_boundary.polyline[{i}]") for i, p in enumerate(poly_raw)]
    return {
        "polyline": poly,
        "outer_color": np.array(
            parse_color(raw["outer_color"], "outer_boundary.outer_color"), dtype=np.float32
        ),
        "edge_color": np.array(parse_color(raw["edge_color"], "outer_boundary.edge_color"), dtype=np.float32),
        "edge_width": parse_num(raw.get("edge_width", 1.45), "outer_boundary.edge_width", 0.1, 10.0),
        "feather": parse_num(raw.get("feather", 0.9), "outer_boundary.feather", 0.1, 5.0),
        "end_fade": parse_num(raw.get("end_fade", 6.0), "outer_boundary.end_fade", 0.0, 40.0),
        "max_outer": parse_num(raw.get("max_outer", 40.0), "outer_boundary.max_outer", 1.0, 100.0),
        "texture_guides": (
            parse_texture_guides(raw["texture_guides"]) if "texture_guides" in raw else None
        ),
    }


def _parse_wings(raw: Any, base_hw: float) -> List[dict[str, float]]:
    if not isinstance(raw, list):
        raise ValueError("wings must be a list of wing specs")
    out: List[dict[str, float]] = []
    for i, item in enumerate(raw):
        if not isinstance(item, dict):
            raise ValueError(f"wings[{i}] must be an object")
        check_keys(item, ("length", "lift"), ("u", "width", "joy_lift"))
        out.append(
            {
                "u": parse_num(item.get("u", 0.03), f"wings[{i}].u", 0.0, 0.5),
                "length": parse_num(item["length"], f"wings[{i}].length", 1.0, 60.0),
                "lift": parse_num(item["lift"], f"wings[{i}].lift", -40.0, 40.0),
                "width": parse_num(
                    item.get("width", max(2.0, 0.5 * base_hw)), f"wings[{i}].width", 0.3, 15.0
                ),
                "joy_lift": parse_num(item.get("joy_lift", -2.5), f"wings[{i}].joy_lift", -20.0, 20.0),
            }
        )
    return out


def _resolve_sample_counts(
    cfg: dict[str, Any],
    has_joy: bool,
    box_pixels: int,
    label: str,
) -> Tuple[int, int]:
    explicit_b = "blink_samples" in cfg
    explicit_j = "joy_samples" in cfg
    b_count = parse_int(cfg.get("blink_samples", 31), "blink_samples", 3, _MAX_BLINK_SAMPLES)
    j_count = parse_int(cfg.get("joy_samples", 22), "joy_samples", 2, _MAX_JOY_SAMPLES) if has_joy else 1

    total_frames = b_count * j_count
    eval_pixels = total_frames * box_pixels
    if explicit_b or explicit_j:
        if total_frames > _MAX_TOTAL_FRAMES:
            raise ValueError(
                f"blink '{label}': blink_samples * joy_samples = {total_frames} exceeds limit {_MAX_TOTAL_FRAMES}"
            )
        if eval_pixels > _MAX_EVAL_PIXELS:
            raise ValueError(
                f"blink '{label}': overlay evaluation {eval_pixels} px exceeds budget {_MAX_EVAL_PIXELS}; "
                "reduce blink_samples/joy_samples or box size"
            )
        return b_count, j_count

    if eval_pixels > _DEFAULT_EVAL_PIXELS:
        scale = math.sqrt(_DEFAULT_EVAL_PIXELS / max(eval_pixels, 1))
        b_count = max(5, int(math.floor(b_count * scale)))
        if has_joy:
            j_count = max(3, int(math.floor(j_count * scale)))
        while b_count * j_count * box_pixels > _MAX_EVAL_PIXELS and (
            b_count > 3 or (has_joy and j_count > 2)
        ):
            if has_joy and j_count > 2 and j_count * 2 >= b_count:
                j_count -= 1
            elif b_count > 3:
                b_count -= 1
            else:
                break
        if b_count * j_count * box_pixels > _MAX_EVAL_PIXELS:
            raise ValueError(
                f"blink '{label}': box area {box_pixels} px is too large for overlay budget {_MAX_EVAL_PIXELS}"
            )
    return b_count, j_count


def register(c: Any, cfg: dict[str, Any]) -> None:
    """Register a single-eye blink (+ optional joy-eye) overlay."""
    check_keys(cfg, _REQUIRED, _OPTIONAL)
    label = cfg["label"]
    if not isinstance(label, str) or not label:
        raise ValueError("label must be a non-empty string")

    blink_ch = parse_channel(cfg["channel"], c)
    b_hi = _parse_unit_channel_max(c, blink_ch, "channel")
    joy_ch = parse_channel(cfg["joy_channel"], c) if "joy_channel" in cfg else None
    if joy_ch is not None:
        if joy_ch == blink_ch:
            raise ValueError(f"blink '{label}': joy_channel '{joy_ch}' must differ from channel '{blink_ch}'")
        j_hi = _parse_unit_channel_max(c, joy_ch, "joy_channel")
    else:
        for opt in ("joy_closed", "joy_samples"):
            if opt in cfg:
                raise ValueError(f"blink '{label}': {opt} requires joy_channel")
        j_hi = 1.0

    box = parse_box(cfg["box"], c, local=True)
    x0, y0, x1, y1 = box
    bh, bw = y1 - y0, x1 - x0

    eye_ids = _parse_parts(cfg["eye_parts"], "eye_parts", c)
    skin_ids = _parse_parts(cfg["skin_parts"], "skin_parts", c)
    protect_ids = _parse_parts(cfg.get("protect_parts", []), "protect_parts", c, allow_empty=True)

    open_up_pts = _parse_curve(cfg["open_upper"], "open_upper")
    open_lo_pts = _parse_curve(cfg["open_lower"], "open_lower")
    closed_pts = _parse_curve(cfg["closed"], "closed")
    joy_pts = _parse_curve(cfg["joy_closed"], "joy_closed") if "joy_closed" in cfg else closed_pts
    crease_pts = _parse_curve(cfg["crease"], "crease") if "crease" in cfg else None
    if crease_pts is None:
        for opt in ("crease_closed", "crease_opacity"):
            if opt in cfg:
                raise ValueError(f"blink '{label}': {opt} requires crease")
    crease_closed_pts = (
        _parse_curve(cfg["crease_closed"], "crease_closed") if "crease_closed" in cfg else None
    )
    crease_opacity = parse_num(cfg.get("crease_opacity", 0.46), "crease_opacity", 0.0, 1.0)
    outer_bnd = _parse_outer_boundary(cfg["outer_boundary"]) if "outer_boundary" in cfg else None
    lash_out_pts = _parse_curve(cfg["lash_outer"], "lash_outer") if "lash_outer" in cfg else None

    lash_width = parse_num(cfg.get("lash_width", 4.9), "lash_width", 1.0, 16.0)
    wings = _parse_wings(cfg["wings"], lash_width) if "wings" in cfg else []
    protect_path_mask = (
        rasterize_paths_in_box(cfg["protect_paths"], c.height, c.width, box, f"blink '{label}'.protect_paths")
        if "protect_paths" in cfg
        else None
    )
    erase_path_mask = (
        rasterize_paths_in_box(cfg["erase_paths"], c.height, c.width, box, f"blink '{label}'.erase_paths")
        if "erase_paths" in cfg
        else None
    )
    explicit_skin = (
        np.array(parse_color(cfg["skin_color"], "skin_color"), dtype=np.float32)
        if "skin_color" in cfg
        else None
    )
    b_count, j_count = _resolve_sample_counts(cfg, joy_ch is not None, bh * bw, label)

    origin, u_axis, n_axis = eye_frame(open_up_pts[0], open_up_pts[-1])
    Y, X = np.mgrid[y0:y1, x0:x1].astype(np.float32)
    S, N = project_local(X, Y, origin, u_axis, n_axis)

    n_pts = 72
    u_pts = np.linspace(0.0, 1.0, n_pts, dtype=np.float32)
    up_open_x, up_open_y = eval_spline(open_up_pts, n_pts)
    lo_open_x, lo_open_y = eval_spline(open_lo_pts, n_pts)
    cl_neu_x, cl_neu_y = eval_spline(closed_pts, n_pts)
    cl_joy_x, cl_joy_y = eval_spline(joy_pts, n_pts)

    up_open_s, up_open_n = project_local(up_open_x, up_open_y, origin, u_axis, n_axis)
    lo_open_s, lo_open_n = project_local(lo_open_x, lo_open_y, origin, u_axis, n_axis)
    n_open_up = interp_profile(S, up_open_s, up_open_n)
    n_open_lo = interp_profile(S, lo_open_s, lo_open_n)

    s_min = float(min(up_open_s[0], up_open_s[-1]))
    s_max = float(max(up_open_s[0], up_open_s[-1]))

    owner_local = c.owner[y0:y1, x0:x1]
    patch_local = c.rgba[y0:y1, x0:x1].astype(np.float32)
    is_eye = np.isin(owner_local, eye_ids)
    if not np.any(is_eye):
        raise ValueError(f"blink '{label}': eye_parts={cfg['eye_parts']} has no pixels inside box {box}")
    is_protect = np.isin(owner_local, protect_ids) if protect_ids else np.zeros((bh, bw), dtype=bool)

    # Geometric eye/lash/crease erase footprint combined with actual eye_parts mask
    in_s = (S >= s_min - 6.0) & (S <= s_max + 6.0)
    orig_open = in_s & (N >= n_open_up - 2.0) & (N <= n_open_lo + 4.0)
    if lash_out_pts is not None:
        lo_x, lo_y = eval_spline(lash_out_pts, 48)
        lo_s, lo_n = project_local(lo_x, lo_y, origin, u_axis, n_axis)
        n_lash_out = interp_profile(S, lo_s, lo_n)
        in_lash_s = (S >= float(np.min(lo_s)) - 8.0) & (S <= float(np.max(lo_s)) + 8.0)
        orig_lash = in_lash_s & (N >= n_lash_out - 8.0) & (N <= n_open_up + 8.0)
    else:
        orig_lash = is_eye & (N <= n_open_up + 8.0)

    if crease_pts is not None:
        cr_x, cr_y = eval_spline(crease_pts, 32)
        cr_cl_x, cr_cl_y = (
            eval_spline(crease_closed_pts, 32) if crease_closed_pts is not None else (None, None)
        )
        orig_crease = np.zeros((bh, bw), dtype=bool)
        r0, r1, c0, c1, cr_sd, _ = stroke_sdf_roi(
            X, Y, cr_x, cr_y, np.full(32, 5.5, dtype=np.float32), pad=1.0, need_t=False
        )
        if r0 < r1 and c0 < c1:
            orig_crease[r0:r1, c0:c1] = cr_sd <= 0.0
    else:
        cr_x = cr_y = cr_cl_x = cr_cl_y = None
        orig_crease = np.zeros((bh, bw), dtype=bool)
    if erase_path_mask is not None:
        orig_crease = orig_crease | erase_path_mask

    full_eye = binary_fill_holes(is_eye | orig_open | orig_lash)
    full_eye_dil = binary_dilation(full_eye | orig_crease, iterations=3)
    dist_out = distance_transform_edt(~full_eye_dil).astype(np.float32)
    skin_env = smoothstep(7.0, 0.0, dist_out)

    # Protect front hair & brows without cutting into the eyeball core
    eye_core = binary_fill_holes(is_eye & orig_open)
    protect_w = np.clip(gaussian_filter(is_protect.astype(np.float32), sigma=0.55), 0.0, 1.0)
    inv_protect_w = (1.0 - protect_w * (~eye_core).astype(np.float32)).astype(np.float32)
    inv_protect_path_w = (
        (1.0 - np.clip(gaussian_filter(protect_path_mask.astype(np.float32), sigma=0.55), 0.0, 1.0)).astype(
            np.float32
        )
        if protect_path_mask is not None
        else None
    )

    skin_rgb, skin_med = _reconstruct_skin(
        c.rgba, c.owner, box, skin_ids, protect_ids, full_eye_dil, explicit_skin, label, protect_path_mask
    )

    # Optional data-driven outer boundary reconstruction (e.g. hairline behind erased outer lash)
    if outer_bnd is not None:
        bp_arr = np.asarray(outer_bnd["polyline"], dtype=np.float32)
        bp_s, bp_n = project_local(bp_arr[:, 0], bp_arr[:, 1], origin, u_axis, n_axis)
        s_bnd = interp_profile(N, bp_n, bp_s)
        ds = S - s_bnd
        n_lo, n_hi = float(np.min(bp_n)), float(np.max(bp_n))
        ef = outer_bnd["end_fade"]
        if ef > 0.0:
            wn = smoothstep(n_lo, n_lo + ef, N) * smoothstep(n_hi, n_hi - ef, N)
        else:
            wn = ((N >= n_lo) & (N <= n_hi)).astype(np.float32)
        mo = outer_bnd["max_outer"]
        wo = smoothstep(-mo - 2.0, -mo + 2.0, ds)
        patch_w = (wn * wo).astype(np.float32)
        t_skin = smoothstep(-1.0, 1.0, ds)
        ew, ft = outer_bnd["edge_width"], outer_bnd["feather"]
        edge_a = smoothstep(ew + ft, ew - ft, np.abs(ds))
        outer_rgb = (
            sample_outer_texture(
                c.rgba, outer_bnd["texture_guides"], origin, u_axis, n_axis, N, ds, outer_bnd["outer_color"]
            )
            if outer_bnd["texture_guides"] is not None
            else outer_bnd["outer_color"][None, None, :]
        )
        base_rgb = outer_rgb * (1.0 - t_skin[..., None]) + skin_rgb * t_skin[..., None]
        patch_rgb = (
            base_rgb * (1.0 - edge_a[..., None]) + outer_bnd["edge_color"][None, None, :] * edge_a[..., None]
        )
        skin_rgb = (skin_rgb * (1.0 - patch_w[..., None]) + patch_rgb * patch_w[..., None]).astype(np.float32)
        face_w = np.clip(1.0 - patch_w * (1.0 - t_skin * (1.0 - edge_a)), 0.0, 1.0).astype(np.float32)
    else:
        face_w = np.ones((bh, bw), dtype=np.float32)

    lash_sample_mask = (is_eye | orig_lash) & (~is_protect)
    if protect_path_mask is not None:
        lash_sample_mask = lash_sample_mask & (~protect_path_mask)
    pal = _sample_lash_palette(patch_local, lash_sample_mask, skin_med, cfg, label)

    lash_prof = (
        np.maximum(np.sin(np.pi * np.power(u_pts, 0.72)), 0.0) ** 0.72
        * (1.0 + 0.28 * np.exp(-(((u_pts - 0.26) / 0.24) ** 2)))
    ).astype(np.float32)
    lash_prof = np.maximum(lash_prof, 0.14 * np.exp(-(((u_pts) / 0.08) ** 2)))
    lash_prof[0], lash_prof[-1] = 0.22, 0.12
    lo_hw = (1.15 * (np.maximum(np.sin(np.pi * u_pts), 0.0) ** 0.72)).astype(np.float32)
    cr_hw = (
        0.92 * (np.maximum(np.sin(np.pi * np.linspace(0.0, 1.0, 32, dtype=np.float32)), 0.0) ** 0.75)
    ).astype(np.float32)
    joy_exp = (2.5 + 0.7 * np.exp(-(((u_pts - 0.36) / 0.34) ** 2))).astype(np.float32)

    # Precomputed per-pixel invariants reused across all (blink, joy) samples
    open_n_mask = (
        smoothstep(n_open_up - 1.0, n_open_up + 2.0, N) * smoothstep(n_open_lo + 1.0, n_open_lo - 2.0, N)
    ).astype(np.float32)
    lower_erase_base = (
        smoothstep(-2.5, 2.0, N - n_open_lo) * smoothstep(16.0, 12.0, N - n_open_lo) * in_s.astype(np.float32)
    ).astype(np.float32)
    wing_indices = [int(np.clip(round(w["u"] * (n_pts - 1)), 0, n_pts - 1)) for w in wings]
    _, cl_neu_n = project_local(cl_neu_x, cl_neu_y, origin, u_axis, n_axis)
    joy_cache: Dict[float, Tuple[np.ndarray, np.ndarray]] = {}

    axes: List[Tuple[str, List[float]]] = [(blink_ch, _blink_knots(b_hi, b_count))]
    if joy_ch is not None:
        axes.append((joy_ch, _joy_knots(j_hi, j_count)))

    def _closed_curve(j: float) -> Tuple[np.ndarray, np.ndarray]:
        cached = joy_cache.get(j)
        if cached is not None:
            return cached
        if j <= 0.0:
            res = (cl_neu_x, cl_neu_y)
        elif j >= 1.0:
            res = (cl_joy_x, cl_joy_y)
        else:
            w_joy = (1.0 - np.power(1.0 - j, joy_exp)).astype(np.float32)
            res = (
                ((1.0 - w_joy) * cl_neu_x + w_joy * cl_joy_x).astype(np.float32),
                ((1.0 - w_joy) * cl_neu_y + w_joy * cl_joy_y).astype(np.float32),
            )
        joy_cache[j] = res
        return res

    def render_frame(*vals: float) -> Optional[np.ndarray]:
        b = float(np.clip(vals[0] / b_hi, 0.0, 1.0))
        j = float(np.clip(vals[1] / j_hi, 0.0, 1.0)) if joy_ch is not None else 0.0
        if b <= 1e-5:
            return None

        cl_x, cl_y = _closed_curve(j)
        t_up, t_lo = b, b * (0.62 + 0.38 * b)
        cur_up_x = (1.0 - t_up) * up_open_x + t_up * cl_x
        cur_up_y = (1.0 - t_up) * up_open_y + t_up * cl_y
        cur_lo_x = (1.0 - t_lo) * lo_open_x + t_lo * cl_x
        cur_lo_y = (1.0 - t_lo) * lo_open_y + t_lo * cl_y

        up_s, up_n = project_local(cur_up_x, cur_up_y, origin, u_axis, n_axis)
        lo_s, lo_n = project_local(cur_lo_x, cur_lo_y, origin, u_axis, n_axis)
        crossed = lo_n < up_n
        if np.any(crossed):
            mid_n = 0.5 * (up_n + lo_n)
            delta = np.where(crossed, mid_n - up_n, 0.0)
            cur_up_x = cur_up_x + delta * n_axis[0]
            cur_up_y = cur_up_y + delta * n_axis[1]
            cur_lo_x = cur_lo_x - delta * n_axis[0]
            cur_lo_y = cur_lo_y - delta * n_axis[1]
            up_n = np.where(crossed, mid_n, up_n)
            lo_n = np.where(crossed, mid_n, lo_n)

        n_up = interp_profile(S, up_s, up_n)
        n_lo = interp_profile(S, lo_s, lo_n)

        # 1. Local skin occlusion (upper lid, lower lid, corners, original lash/lower erase)
        upper_cov = smoothstep(1.5, -1.5, N - n_up)
        lower_cov = smoothstep(-1.5, 1.5, N - n_lo)
        cs_min, cs_max = float(min(up_s[0], up_s[-1])), float(max(up_s[0], up_s[-1]))
        corner_cov = np.maximum(
            smoothstep(cs_min + 3.0, cs_min - 2.0, S),
            smoothstep(cs_max - 3.0, cs_max + 2.0, S),
        ) * float(smoothstep(0.0, 0.10, b))
        lower_erase = lower_erase_base * float(smoothstep(0.0, 0.22, b))
        lid_cov = np.maximum(np.maximum(upper_cov, lower_cov), np.maximum(corner_cov, lower_erase))
        if b >= 0.95:
            lid_cov = np.maximum(lid_cov, (b - 0.95) / 0.05)

        skin_a = skin_env * lid_cov
        if b >= 0.999:
            skin_a = np.where(full_eye_dil, 1.0, skin_a)

        dist_above = n_up - N
        lid_shade = np.exp(-np.maximum(dist_above, 0.0) / 13.0) * (dist_above > -2.0) * (0.12 * b) * face_w
        out_rgb = (
            skin_rgb * (1.0 - lid_shade[..., None]) + pal["lid_sh"][None, None, :] * lid_shade[..., None]
        )
        out_a = skin_a.copy()

        # 2. Cast shadow onto open eyeball below descending upper lash
        if b < 0.90:
            open_fade = float(1.0 - smoothstep(0.62, 0.90, b))
            below = N - n_up
            cast = (
                smoothstep(-0.5, 1.5, below)
                * (1.0 - smoothstep(2.0, 7.5, below))
                * smoothstep(cs_min + 1.0, cs_min + 9.0, S)
                * smoothstep(cs_max - 1.0, cs_max - 9.0, S)
                * open_n_mask
                * (1.0 - lower_cov)
                * open_fade
                * 0.22
            )
            if np.any(cast > 1e-4):
                out_rgb, out_a = over(out_rgb, out_a, pal["eye_sh"][None, None, :], cast)

        # 3. Moving eyelid crease (ROI-culled)
        if cr_x is not None and cr_y is not None and crease_opacity > 1e-4:
            if cr_cl_x is not None and cr_cl_y is not None:
                _, cl_cur_n = project_local(cl_x, cl_y, origin, u_axis, n_axis)
                joy_lift = 0.65 * b * float(np.mean(cl_cur_n[12:-12] - cl_neu_n[12:-12]))
                cur_cr_x = ((1.0 - b) * cr_x + b * cr_cl_x + joy_lift * n_axis[0]).astype(np.float32)
                cur_cr_y = ((1.0 - b) * cr_y + b * cr_cl_y + joy_lift * n_axis[1]).astype(np.float32)
            else:
                drop = float(np.mean(up_n[12:-12] - up_open_n[12:-12]))
                shift = 0.58 * drop - 3.0 * j * b
                cur_cr_x = (cr_x + shift * n_axis[0]).astype(np.float32)
                cur_cr_y = (cr_y + shift * n_axis[1]).astype(np.float32)
            r0, r1, c0, c1, cr_sd, _ = stroke_sdf_roi(X, Y, cur_cr_x, cur_cr_y, cr_hw, pad=2.0, need_t=False)
            if r0 < r1 and c0 < c1:
                cr_a = smoothstep(0.85, -0.55, cr_sd) * (crease_opacity * (1.0 - 0.25 * j * b))
                out_rgb[r0:r1, c0:c1], out_a[r0:r1, c0:c1] = over(
                    out_rgb[r0:r1, c0:c1], out_a[r0:r1, c0:c1], pal["crease"][None, None, :], cr_a
                )

        # 4. Lower eyelid rim (fades as blink -> 1, ROI-culled)
        if b < 0.88:
            lo_vis = float(1.0 - smoothstep(0.55, 0.88, b))
            r0, r1, c0, c1, lo_sd, _ = stroke_sdf_roi(X, Y, cur_lo_x, cur_lo_y, lo_hw, pad=2.0, need_t=False)
            if r0 < r1 and c0 < c1:
                lo_a = smoothstep(0.9, -0.55, lo_sd) * lo_vis * 0.82
                out_rgb[r0:r1, c0:c1], out_a[r0:r1, c0:c1] = over(
                    out_rgb[r0:r1, c0:c1], out_a[r0:r1, c0:c1], pal["lower"][None, None, :], lo_a
                )

        # 5. Painterly main upper eyelash stroke (ROI-culled)
        base_hw = lash_width - 0.65 * b + 0.35 * j * b
        lash_hw = (base_hw * lash_prof).astype(np.float32)
        lash_cx = (cur_up_x - 0.42 * lash_hw * n_axis[0]).astype(np.float32)
        lash_cy = (cur_up_y - 0.42 * lash_hw * n_axis[1]).astype(np.float32)
        need_hi = pal["hi"] is not None
        r0, r1, c0, c1, lash_sd, lash_t = stroke_sdf_roi(
            X, Y, lash_cx, lash_cy, lash_hw, pad=2.5, need_t=need_hi
        )
        if r0 < r1 and c0 < c1:
            sub_rgb = out_rgb[r0:r1, c0:c1]
            sub_a = out_a[r0:r1, c0:c1]
            warm_a = smoothstep(1.35, -0.25, lash_sd) * 0.40
            sub_rgb, sub_a = over(sub_rgb, sub_a, pal["warm"][None, None, :], warm_a)

            lash_a = smoothstep(0.85, -0.55, lash_sd)
            core_mix = smoothstep(0.25, -1.65, lash_sd)
            lash_rgb = (
                pal["edge"][None, None, :] * (1.0 - core_mix[..., None])
                + pal["core"][None, None, :] * core_mix[..., None]
            )
            if need_hi:
                hi_w = (
                    np.exp(-(((lash_sd + 0.35 * base_hw) / max(0.35 * base_hw, 1.0)) ** 2))
                    * np.sin(np.pi * lash_t)
                    * 0.55
                )
                lash_rgb = lash_rgb * (1.0 - hi_w[..., None]) + pal["hi"][None, None, :] * hi_w[..., None]
            out_rgb[r0:r1, c0:c1], out_a[r0:r1, c0:c1] = over(sub_rgb, sub_a, lash_rgb, lash_a)

        # 6. Outer-corner lash wings (ROI-culled)
        for w, idx in zip(wings, wing_indices):
            w_len = w["length"] * (1.0 - 0.22 * b + 0.13 * j * b)
            w_lift = w["lift"] * (1.0 - 0.08 * b) + w["joy_lift"] * j * b
            wx, wy, whw = wing_polyline(
                float(lash_cx[idx]), float(lash_cy[idx]), u_axis, n_axis, w_len, w_lift, w["width"]
            )
            r0, r1, c0, c1, w_sd, _ = stroke_sdf_roi(X, Y, wx, wy, whw, pad=2.0, need_t=False)
            if r0 < r1 and c0 < c1:
                w_a = smoothstep(0.85, -0.55, w_sd) * 0.96
                w_core = smoothstep(0.3, -1.15, w_sd)
                w_rgb = (
                    pal["edge"][None, None, :] * (1.0 - w_core[..., None])
                    + pal["core"][None, None, :] * w_core[..., None]
                )
                out_rgb[r0:r1, c0:c1], out_a[r0:r1, c0:c1] = over(
                    out_rgb[r0:r1, c0:c1], out_a[r0:r1, c0:c1], w_rgb, w_a
                )

        # 7. Protect front bangs/hair/brows; lock eyeball core at blink=1; apply highest-priority protect_paths
        out_a = out_a * inv_protect_w
        if b >= 0.999:
            out_a = np.where(eye_core, 1.0, out_a)
        if inv_protect_path_w is not None:
            out_a = out_a * inv_protect_path_w

        a_u8 = np.clip(np.rint(out_a * 255.0), 0.0, 255.0).astype(np.uint8)
        if not np.any(a_u8):
            return None
        a_f = a_u8.astype(np.float32) / 255.0
        rgb_u8 = np.minimum(
            np.clip(np.rint(out_rgb * a_f[..., None]), 0.0, 255.0).astype(np.uint8), a_u8[..., None]
        )

        res = np.empty((bh, bw, 4), dtype=np.uint8)
        res[..., :3] = rgb_u8
        res[..., 3] = a_u8
        return res

    c.overlay(label, box, axes, render_frame)
