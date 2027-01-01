from __future__ import annotations

import copy
import math
from typing import Any

import numpy as np

from .geometry import solve
from .kinematics import rest
from .render import solid

MAX_CANDIDATES = 7
COARSE_SCALES: tuple[tuple[float, float], ...] = (
    (1.00, 1.00),
    (0.84, 1.00),
    (1.16, 1.00),
    (1.00, 0.80),
    (1.00, 1.20),
)
HEAD_PROFILE_PARTS: tuple[str, ...] = ("head", "eye_l", "eye_r", "mouth")


def _f(value: float) -> float:
    out = float(value)
    if not math.isfinite(out):
        raise ValueError(f"Non-finite scalar encountered: {value!r}")
    return out


def _clamp(value: float, lo: float, hi: float) -> float:
    return max(lo, min(hi, value))


def _validate_cloud(cloud: dict[str, dict[str, np.ndarray]]) -> tuple[bool, int]:
    if not isinstance(cloud, dict) or not cloud:
        return False, 0
    total_points = 0
    head_points = 0
    for name, entry in cloud.items():
        if not isinstance(entry, dict):
            return False, 0
        for key in ("xyz", "normal", "rgb", "uv"):
            if key not in entry:
                return False, 0
        xyz = np.asarray(entry["xyz"])
        normal = np.asarray(entry["normal"])
        rgb = np.asarray(entry["rgb"])
        uv = np.asarray(entry["uv"])
        if xyz.ndim != 2 or xyz.shape[1] != 3:
            return False, 0
        n = int(xyz.shape[0])
        if normal.shape != (n, 3) or rgb.shape != (n, 3) or uv.shape != (n, 2):
            return False, 0
        if n > 0 and not (np.all(np.isfinite(xyz)) and np.all(np.isfinite(normal))):
            return False, 0
        total_points += n
        if name == "head":
            head_points = n
    if total_points <= 0 or head_points <= 0:
        return False, total_points
    return True, total_points


def _measure_observations_and_priors(
    image: np.ndarray,
    g: dict[str, Any],
    masks: dict[str, np.ndarray],
) -> tuple[dict[str, Any], dict[str, Any]]:
    h, w = int(image.shape[0]), int(image.shape[1])
    bounds = [int(v) for v in g["bounds"]]
    x0, y0, x1, y1 = bounds
    sprite_w = max(float(x1 - x0 + 1), 1.0)
    sprite_h = max(float(y1 - y0 + 1), 1.0)

    lm = g["landmarks"]
    crown_y = float(lm["crown"][1])
    chin_y = float(lm["chin"][1])
    eye_y = 0.5 * (float(lm["eye_l"][1]) + float(lm["eye_r"][1]))
    mouth_y = float(lm["mouth"][1])
    hem_y = float(lm["hem"][1])
    sh_l = lm["shoulder_l"]
    sh_r = lm["shoulder_r"]
    shoulder_w = max(
        math.hypot(float(sh_r[0]) - float(sh_l[0]), float(sh_r[1]) - float(sh_l[1])),
        1.0,
    )

    head_h = max(chin_y - crown_y, 1.0)
    torso_len = max(hem_y - chin_y, 1.0)

    head_mask = masks.get("head")
    row_widths: list[float] = []
    if head_mask is not None and head_mask.shape == (h, w):
        y_start = max(0, math.floor(crown_y))
        y_end = min(h - 1, math.ceil(chin_y))
        for row in range(y_start, y_end + 1):
            xs = np.flatnonzero(head_mask[row])
            if xs.size >= 2:
                row_widths.append(float(xs[-1] - xs[0] + 1))
        if not row_widths:
            _ys, xs = np.nonzero(head_mask)
            if xs.size > 0:
                row_widths.append(float(xs.max() - xs.min() + 1))
    if row_widths:
        head_w = max(float(np.percentile(row_widths, 90)), 1.0)
    else:
        head_w = max(0.75 * sprite_w, 1.0)

    head_aspect = head_w / head_h
    head_to_body = head_h / sprite_h
    eye_rel_y = _clamp((eye_y - crown_y) / head_h, 0.1, 0.9)
    mouth_rel_y = _clamp((mouth_y - crown_y) / head_h, eye_rel_y + 0.03, 0.98)

    params = g["params"]
    init_head_depth = _f(params["head_depth"])
    init_chin_taper = _f(params["chin_taper"])

    # Stylized cartoon proportion prior learned from measured width ratio and part lengths.
    chibi_factor = _clamp((head_to_body - 0.18) / 0.35, 0.0, 1.0)
    base_depth = 0.55 * head_h + 0.45 * head_w
    target_head_depth = base_depth * (0.90 + 0.08 * chibi_factor)
    target_depth_to_width = target_head_depth / head_w
    target_chin_span_ratio = 0.36 + 0.10 * chibi_factor
    target_chin_recess_ratio = 0.06 + 0.06 * (1.0 - chibi_factor)
    min_front_curvature_ratio = 0.16 + 0.04 * chibi_factor

    observations = {
        "image_size_px": [w, h],
        "bounds_px": bounds,
        "head_width_px": _f(head_w),
        "head_height_px": _f(head_h),
        "head_aspect_ratio": _f(head_aspect),
        "sprite_width_px": _f(sprite_w),
        "sprite_height_px": _f(sprite_h),
        "head_to_body_ratio": _f(head_to_body),
        "shoulder_width_px": _f(shoulder_w),
        "torso_length_px": _f(torso_len),
        "eye_rel_y": _f(eye_rel_y),
        "mouth_rel_y": _f(mouth_rel_y),
        "initial_params": {
            "head_depth_px": init_head_depth,
            "chin_taper_ratio": init_chin_taper,
        },
    }
    priors = {
        "source": "stylized_cartoon_proportion_prior_from_image_ratios",
        "chibi_factor_ratio": _f(chibi_factor),
        "target_head_depth_px": _f(target_head_depth),
        "target_depth_to_width_ratio": _f(target_depth_to_width),
        "target_chin_span_ratio": _f(target_chin_span_ratio),
        "target_chin_recess_ratio": _f(target_chin_recess_ratio),
        "min_front_curvature_ratio": _f(min_front_curvature_ratio),
    }
    return observations, priors


def _sample_band(
    ys: np.ndarray,
    values: np.ndarray,
    y_center: float,
    half_width: float,
) -> float:
    sel = np.abs(ys - y_center) <= half_width
    if np.any(sel):
        return float(np.median(values[sel]))
    idx = int(np.argmin(np.abs(ys - y_center)))
    return float(values[idx])


def _measure_side_profile(
    cloud: dict[str, dict[str, np.ndarray]],
    g: dict[str, Any],
) -> dict[str, float]:
    chunks = [
        np.asarray(cloud[part]["xyz"], dtype=np.float64)
        for part in HEAD_PROFILE_PARTS
        if part in cloud and len(cloud[part]["xyz"]) > 0
    ]
    if not chunks:
        chunks = [
            np.asarray(entry["xyz"], dtype=np.float64)
            for entry in cloud.values()
            if len(entry["xyz"]) > 0
        ]
    xyz = np.concatenate(chunks, axis=0)

    lm = g["landmarks"]
    crown_y = float(lm["crown"][1])
    chin_y = float(lm["chin"][1])
    eye_y = 0.5 * (float(lm["eye_l"][1]) + float(lm["eye_r"][1]))
    mouth_y = float(lm["mouth"][1])
    head_h = max(chin_y - crown_y, 1.0)

    y_min = math.floor(crown_y)
    y_max = math.ceil(chin_y)
    rows = np.rint(xyz[:, 1]).astype(np.int32)
    in_head = (rows >= y_min) & (rows <= y_max)
    if np.count_nonzero(in_head) < 5:
        rows_used = rows
        d_used = xyz[:, 2]
    else:
        rows_used = rows[in_head]
        d_used = xyz[in_head, 2]

    unique_rows, inv = np.unique(rows_used, return_inverse=True)
    n_rows = int(unique_rows.size)
    d_front = np.full(n_rows, -np.inf, dtype=np.float64)
    d_back = np.full(n_rows, np.inf, dtype=np.float64)
    np.maximum.at(d_front, inv, d_used)
    np.minimum.at(d_back, inv, d_used)

    ys_f = unique_rows.astype(np.float64)
    span = np.maximum(d_front - d_back, 0.0)
    max_span = max(float(np.max(span)), 1e-6)

    band = max(1.5, 0.035 * head_h)
    y_crown_sample = crown_y + 0.06 * head_h
    y_cheek = 0.5 * (eye_y + mouth_y)
    y_chin_sample = chin_y - 0.04 * head_h

    front_crown = _sample_band(ys_f, d_front, y_crown_sample, band)
    front_eye = _sample_band(ys_f, d_front, eye_y, band)
    front_cheek = _sample_band(ys_f, d_front, y_cheek, band)
    front_chin = _sample_band(ys_f, d_front, y_chin_sample, band)

    span_eye = _sample_band(ys_f, span, eye_y, band)
    span_cheek = _sample_band(ys_f, span, y_cheek, band)
    span_chin = _sample_band(ys_f, span, y_chin_sample, band)

    face_sel = (ys_f >= eye_y - 0.10 * head_h) & (ys_f <= mouth_y + 0.05 * head_h)
    front_apex = (
        float(np.max(d_front[face_sel])) if np.any(face_sel) else max(front_eye, front_cheek)
    )

    chin_span_ratio = span_chin / max_span
    front_curvature_ratio = (front_apex - 0.5 * (front_crown + front_chin)) / max_span
    chin_recess_ratio = (front_cheek - front_chin) / max_span
    under_chin_protrusion_px = max(0.0, front_chin - front_cheek)
    chin_over_cheek_span_px = max(0.0, span_chin - span_cheek)

    # Interpolate onto contiguous 1-px grid over interior forehead->jaw for curvature smoothness.
    grid_lo = math.ceil(crown_y + 0.12 * head_h)
    grid_hi = math.floor(chin_y - 0.08 * head_h)
    if grid_hi - grid_lo >= 4 and ys_f.size >= 3:
        y_grid = np.arange(grid_lo, grid_hi + 1, dtype=np.float64)
        front_grid = np.interp(y_grid, ys_f, d_front)
        back_grid = np.interp(y_grid, ys_f, d_back)
        front_roughness_px = float(np.mean(np.abs(np.diff(front_grid, n=2))))
        back_roughness_px = float(np.mean(np.abs(np.diff(back_grid, n=2))))
    else:
        front_roughness_px = 0.0
        back_roughness_px = 0.0

    return {
        "side_head_max_span_px": _f(max_span),
        "side_eye_span_px": _f(span_eye),
        "side_cheek_span_px": _f(span_cheek),
        "side_chin_span_px": _f(span_chin),
        "side_chin_span_ratio": _f(chin_span_ratio),
        "side_front_curvature_ratio": _f(front_curvature_ratio),
        "side_chin_recess_ratio": _f(chin_recess_ratio),
        "side_under_chin_protrusion_px": _f(under_chin_protrusion_px),
        "side_chin_over_cheek_span_px": _f(chin_over_cheek_span_px),
        "side_front_roughness_px": _f(front_roughness_px),
        "side_back_roughness_px": _f(back_roughness_px),
    }


def _evaluate_candidate(
    index: int,
    stage: str,
    d_scale: float,
    c_scale: float,
    image: np.ndarray,
    base_g: dict[str, Any],
    masks: dict[str, np.ndarray],
    layers: dict[str, np.ndarray],
    observations: dict[str, Any],
    priors: dict[str, Any],
) -> tuple[dict[str, Any], dict[str, dict[str, np.ndarray]] | None, dict[str, Any]]:
    init_d = float(observations["initial_params"]["head_depth_px"])
    init_c = float(observations["initial_params"]["chin_taper_ratio"])

    g_cand = copy.deepcopy(base_g)
    head_depth = _clamp(init_d * d_scale, max(8.0, 0.5 * init_d), max(16.0, 1.6 * init_d))
    chin_taper = _clamp(init_c * c_scale, 0.15, 0.95)
    g_cand["params"]["head_depth"] = _f(head_depth)
    g_cand["params"]["chin_taper"] = _f(chin_taper)

    actual_d_scale = head_depth / init_d if init_d > 1e-6 else d_scale
    actual_c_scale = chin_taper / init_c if init_c > 1e-6 else c_scale

    cloud = solve(image, g_cand, masks, layers)
    valid_finite, point_count = _validate_cloud(cloud)
    if not valid_finite:
        trial = {
            "index": int(index),
            "stage": stage,
            "scales": {"head_depth": _f(actual_d_scale), "chin_taper": _f(actual_c_scale)},
            "params": {"head_depth_px": _f(head_depth), "chin_taper_ratio": _f(chin_taper)},
            "valid_finite": False,
            "point_count": int(point_count),
            "observations": {},
            "differences": {},
            "score_components": {},
            "total_score": 1e6,
        }
        return g_cand, None, trial

    pose = rest(g_cand)
    front_rgba = np.asarray(solid(cloud, g_cand, pose, yaw=0, pitch=0, scale=1), dtype=np.uint8)
    side_rgba = np.asarray(solid(cloud, g_cand, pose, yaw=90, pitch=0, scale=1), dtype=np.uint8)

    raw_alpha = image[:, :, 3] > 0
    ren_alpha = front_rgba[:, :, 3] > 0
    inter = raw_alpha & ren_alpha
    union = raw_alpha | ren_alpha

    inter_count = int(np.count_nonzero(inter))
    union_count = max(int(np.count_nonzero(union)), 1)
    raw_count = max(int(np.count_nonzero(raw_alpha)), 1)

    front_iou = inter_count / union_count
    front_overlap_error = 1.0 - front_iou
    front_coverage = inter_count / raw_count
    front_overshoot = int(np.count_nonzero(ren_alpha & ~raw_alpha)) / raw_count

    if inter_count > 0:
        diff_rgb = np.abs(
            front_rgba[inter, :3].astype(np.float64) - image[inter, :3].astype(np.float64)
        )
        front_rgb_mae_u8 = float(np.mean(diff_rgb))
    else:
        front_rgb_mae_u8 = 255.0

    # Side render vertical coverage across head height.
    lm = g_cand["landmarks"]
    y_top = max(0, math.floor(float(lm["crown"][1])))
    y_bot = min(int(side_rgba.shape[0]) - 1, math.ceil(float(lm["chin"][1])))
    if y_bot >= y_top:
        side_head_rows = np.any(side_rgba[y_top : y_bot + 1, :, 3] > 0, axis=1)
        side_render_cov = float(np.mean(side_head_rows))
    else:
        side_render_cov = 0.0

    side_metrics = _measure_side_profile(cloud, g_cand)

    target_depth = float(priors["target_head_depth_px"])
    target_chin_ratio = float(priors["target_chin_span_ratio"])
    target_recess = float(priors["target_chin_recess_ratio"])
    min_curv = float(priors["min_front_curvature_ratio"])

    max_span = side_metrics["side_head_max_span_px"]
    depth_diff_px = max_span - target_depth
    depth_rel_err = abs(depth_diff_px) / max(target_depth, 1.0)
    chin_ratio_diff = side_metrics["side_chin_span_ratio"] - target_chin_ratio
    chin_recess_diff = side_metrics["side_chin_recess_ratio"] - target_recess

    smoothness_norm = (
        side_metrics["side_front_roughness_px"] + 0.5 * side_metrics["side_back_roughness_px"]
    ) / max(max_span, 1.0)
    under_chin_term = (
        2.0 * (side_metrics["side_under_chin_protrusion_px"] / max(max_span, 1.0))
        + 1.5 * (side_metrics["side_chin_over_cheek_span_px"] / max(max_span, 1.0))
        + 0.5 * abs(chin_recess_diff)
    )
    flatness_term = max(0.0, min_curv - side_metrics["side_front_curvature_ratio"])
    side_gap_term = max(0.0, 1.0 - side_render_cov)
    reg_term = (actual_d_scale - 1.0) ** 2 + 0.5 * (actual_c_scale - 1.0) ** 2

    raw_components: dict[str, tuple[float, float, str, str]] = {
        "front_overlap": (front_overlap_error, 4.0, "ratio", "observation"),
        "front_rgb": (front_rgb_mae_u8 / 255.0, 3.0, "srgb_u8_mae_norm", "observation"),
        "side_render_gap": (side_gap_term, 2.0, "ratio", "observation"),
        "side_profile_smoothness": (smoothness_norm, 2.5, "ratio", "observation"),
        "side_depth_prior": (depth_rel_err, 2.5, "ratio", "prior"),
        "side_chin_taper_prior": (abs(chin_ratio_diff), 2.0, "ratio", "prior"),
        "side_under_chin_penalty": (under_chin_term, 2.0, "ratio", "prior"),
        "side_flatness_penalty": (flatness_term, 2.0, "ratio", "prior"),
        "depth_regularization": (reg_term, 0.35, "ratio_sq", "prior"),
    }

    score_components: dict[str, dict[str, Any]] = {}
    total_score = 0.0
    for key, (val, weight, unit, kind) in raw_components.items():
        v = _f(val)
        w_val = _f(weight)
        weighted = _f(v * w_val)
        total_score += weighted
        score_components[key] = {
            "value": v,
            "weight": w_val,
            "weighted": weighted,
            "unit": unit,
            "kind": kind,
        }

    trial_obs = {
        "front_iou_ratio": _f(front_iou),
        "front_overlap_error_ratio": _f(front_overlap_error),
        "front_coverage_ratio": _f(front_coverage),
        "front_overshoot_ratio": _f(front_overshoot),
        "front_rgb_mae_u8": _f(front_rgb_mae_u8),
        "side_render_height_coverage_ratio": _f(side_render_cov),
        **side_metrics,
    }
    differences = {
        "head_depth_vs_prior_px": _f(depth_diff_px),
        "head_depth_vs_init_px": _f(head_depth - init_d),
        "chin_taper_vs_init_ratio": _f(chin_taper - init_c),
        "chin_span_ratio_vs_prior": _f(chin_ratio_diff),
        "chin_recess_ratio_vs_prior": _f(chin_recess_diff),
        "front_iou_loss_ratio": _f(front_overlap_error),
        "front_rgb_mae_u8": _f(front_rgb_mae_u8),
    }

    trial = {
        "index": int(index),
        "stage": stage,
        "scales": {"head_depth": _f(actual_d_scale), "chin_taper": _f(actual_c_scale)},
        "params": {"head_depth_px": _f(head_depth), "chin_taper_ratio": _f(chin_taper)},
        "valid_finite": True,
        "point_count": int(point_count),
        "observations": trial_obs,
        "differences": differences,
        "score_components": score_components,
        "total_score": _f(total_score),
    }
    return g_cand, cloud, trial


def _parabolic_1d_min(
    x_lo: float,
    x_mid: float,
    x_hi: float,
    s_lo: float,
    s_mid: float,
    s_hi: float,
    bound_lo: float,
    bound_hi: float,
) -> float:
    denom = s_lo - 2.0 * s_mid + s_hi
    step = x_hi - x_mid
    if denom > 1e-9:
        offset = 0.5 * (s_lo - s_hi) / denom
        offset = _clamp(offset, -1.25, 1.25)
        return _clamp(x_mid + step * offset, bound_lo, bound_hi)
    best_idx = int(np.argmin([s_lo, s_mid, s_hi]))
    if best_idx == 0:
        return _clamp(x_lo - 0.35 * step, bound_lo, bound_hi)
    if best_idx == 2:
        return _clamp(x_hi + 0.35 * step, bound_lo, bound_hi)
    return x_mid


def _propose_fine_scales(
    coarse_trials: list[dict[str, Any]],
) -> list[tuple[float, float]]:
    # Coarse order: 0=(1,1), 1=(d_lo,1), 2=(d_hi,1), 3=(1,c_lo), 4=(1,c_hi)
    s0 = coarse_trials[0]["total_score"]
    s_dlo = coarse_trials[1]["total_score"]
    s_dhi = coarse_trials[2]["total_score"]
    s_clo = coarse_trials[3]["total_score"]
    s_chi = coarse_trials[4]["total_score"]

    d_opt = _parabolic_1d_min(0.84, 1.00, 1.16, s_dlo, s0, s_dhi, 0.76, 1.24)
    c_opt = _parabolic_1d_min(0.80, 1.00, 1.20, s_clo, s0, s_chi, 0.70, 1.30)

    best_coarse = min(coarse_trials, key=lambda t: (t["total_score"], t["index"]))
    d_best = float(best_coarse["scales"]["head_depth"])
    c_best = float(best_coarse["scales"]["chin_taper"])

    d_dir = 0.84 if s_dlo <= s_dhi else 1.16
    c_dir = 0.80 if s_clo <= s_chi else 1.20

    proposals: list[tuple[float, float]] = [
        (round(d_opt, 4), round(c_opt, 4)),
        (round(0.5 * (d_best + d_opt), 4), round(0.5 * (c_best + c_opt), 4)),
        (round(0.5 * (1.0 + d_dir), 4), round(0.5 * (1.0 + c_dir), 4)),
        (round(d_dir, 4), round(c_dir, 4)),
    ]

    seen = [
        (float(t["scales"]["head_depth"]), float(t["scales"]["chin_taper"])) for t in coarse_trials
    ]
    unique: list[tuple[float, float]] = []
    for d_s, c_s in proposals:
        if any(abs(d_s - sd) < 1e-3 and abs(c_s - sc) < 1e-3 for sd, sc in seen):
            continue
        seen.append((d_s, c_s))
        unique.append((d_s, c_s))
        if len(unique) >= MAX_CANDIDATES - len(coarse_trials):
            break
    return unique


def optimize(
    image: np.ndarray,
    g: dict[str, Any],
    masks: dict[str, np.ndarray],
    layers: dict[str, np.ndarray],
) -> tuple[dict[str, Any], dict[str, dict[str, np.ndarray]], dict[str, Any]]:
    observations, priors = _measure_observations_and_priors(image, g, masks)

    trials: list[dict[str, Any]] = []
    best_index = -1
    best_score = math.inf
    best_g: dict[str, Any] | None = None
    best_cloud: dict[str, dict[str, np.ndarray]] | None = None

    def _run_trial(stage: str, d_scale: float, c_scale: float) -> None:
        nonlocal best_index, best_score, best_g, best_cloud
        idx = len(trials)
        g_cand, cloud_cand, trial = _evaluate_candidate(
            idx, stage, d_scale, c_scale, image, g, masks, layers, observations, priors
        )
        trials.append(trial)
        if trial["valid_finite"] and cloud_cand is not None:
            score = float(trial["total_score"])
            if score < best_score:
                best_score = score
                best_index = idx
                best_g = g_cand
                best_cloud = cloud_cand

    for d_scale, c_scale in COARSE_SCALES:
        _run_trial("coarse", d_scale, c_scale)

    for d_scale, c_scale in _propose_fine_scales(trials):
        if len(trials) >= MAX_CANDIDATES:
            break
        _run_trial("fine", d_scale, c_scale)

    if best_index < 0 or best_g is None or best_cloud is None:
        raise ValueError("No valid finite geometry candidate produced during optimization")

    # Preserve guide explicitly and verify output params are finite.
    if "guides" in g:
        best_g["guides"] = copy.deepcopy(g["guides"])
    for key in ("head_depth", "chin_taper"):
        _f(best_g["params"][key])

    init_score = float(trials[0]["total_score"])
    selected_trial = trials[best_index]
    history: dict[str, Any] = {
        "strategy": "coarse_to_fine_profile_search",
        "max_candidates": MAX_CANDIDATES,
        "observations": observations,
        "priors": priors,
        "trials": trials,
        "selected": int(best_index),
        "selected_params": dict(selected_trial["params"]),
        "selected_improvement_vs_initial": _f(init_score - float(selected_trial["total_score"])),
    }
    return best_g, best_cloud, history
