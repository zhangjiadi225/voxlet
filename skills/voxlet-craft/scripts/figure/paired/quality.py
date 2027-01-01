"""Quantitative quality assessment for paired 2D layered + 3D particle figures."""

from __future__ import annotations

import math
from typing import Any

import numpy as np
from scipy import ndimage

from . import kinematics, render

REQUIRED_PARTS = (
    "hair_l",
    "hair_r",
    "foot_l",
    "foot_r",
    "body",
    "head",
    "eye_l",
    "eye_r",
    "mouth",
    "accent",
    "arm_l",
    "arm_r",
)
VOLUMETRIC_PARTS = (
    "hair_l",
    "hair_r",
    "foot_l",
    "foot_r",
    "body",
    "head",
    "arm_l",
    "arm_r",
)
FRONT_ONLY_FEATURES = ("eye_l", "eye_r", "mouth")
REQUIRED_ACTIONS = ("idle", "work", "think", "happy", "sad")

ANCHOR_PART_MAP = (
    ("crown", "head"),
    ("chin", "head"),
    ("eye_l", "eye_l"),
    ("eye_r", "eye_r"),
    ("mouth", "mouth"),
    ("shoulder_l", "body"),
    ("shoulder_r", "body"),
    ("wrist_l", "arm_l"),
    ("wrist_r", "arm_r"),
    ("waist", "body"),
    ("hem", "body"),
    ("foot_l", "foot_l"),
    ("foot_r", "foot_r"),
)


def _r(val: float, digits: int = 4) -> float | None:
    f = float(val)
    if not math.isfinite(f):
        return None
    return round(f, digits)


def _issue(
    issues: list[dict[str, Any]],
    code: str,
    severity: str,
    metric: str,
    value: Any,
    threshold: Any,
    unit: str,
    message: str,
    scope: str = "global",
) -> None:
    issues.append(
        {
            "code": code,
            "severity": severity,
            "scope": scope,
            "metric": metric,
            "value": value,
            "threshold": threshold,
            "unit": unit,
            "message": message,
        }
    )


def _alpha_iou(img_a: np.ndarray, img_b: np.ndarray) -> float:
    if img_a.shape[:2] != img_b.shape[:2]:
        return 0.0
    a = img_a[..., 3] > 0
    b = img_b[..., 3] > 0
    inter = int(np.count_nonzero(a & b))
    union = int(np.count_nonzero(a | b))
    return float(inter / union) if union > 0 else 0.0


def _rgb_mae(img_a: np.ndarray, img_b: np.ndarray) -> float:
    if img_a.shape[:2] != img_b.shape[:2]:
        return 255.0
    mask = (img_a[..., 3] > 0) & (img_b[..., 3] > 0)
    if not np.any(mask):
        return 255.0
    diff = np.abs(img_a[mask, :3].astype(np.float64) - img_b[mask, :3].astype(np.float64))
    return float(np.mean(diff))


def _silhouette_metrics(rgba: np.ndarray) -> dict[str, Any]:
    alpha = rgba[..., 3] > 0
    occupied = int(np.count_nonzero(alpha))
    if occupied == 0:
        return {
            "occupied_px": 0,
            "bbox": None,
            "width_px": 0,
            "height_px": 0,
            "hole_px": 0,
            "hole_ratio": 1.0,
        }
    ys, xs = np.nonzero(alpha)
    x0, x1 = int(xs.min()), int(xs.max())
    y0, y1 = int(ys.min()), int(ys.max())
    filled = ndimage.binary_fill_holes(alpha)
    filled_px = int(np.count_nonzero(filled))
    hole_px = int(np.count_nonzero(filled & ~alpha))
    return {
        "occupied_px": occupied,
        "bbox": [x0, y0, x1, y1],
        "width_px": int(x1 - x0 + 1),
        "height_px": int(y1 - y0 + 1),
        "hole_px": hole_px,
        "hole_ratio": _r(hole_px / max(1, filled_px)),
    }


def _assess_neutral(
    image: np.ndarray,
    g: dict[str, Any],
    layers: dict[str, np.ndarray],
    cloud: dict[str, dict[str, np.ndarray]],
    rest_pose: dict[str, list[float]],
    issues: list[dict[str, Any]],
) -> dict[str, Any]:
    flat_rest = render.flat(layers, g, rest_pose)
    solid_rest = render.solid(cloud, g, rest_pose, yaw=0, pitch=0, scale=1)

    flat_exact = bool(
        flat_rest.shape == image.shape
        and flat_rest.dtype == np.uint8
        and np.array_equal(flat_rest, image)
    )
    flat_iou = _alpha_iou(flat_rest, image)
    flat_rgb_mae = _rgb_mae(flat_rest, image)
    front_iou = _alpha_iou(solid_rest, image)
    front_rgb_mae = _rgb_mae(solid_rest, image)

    src_alpha = image[..., 3] > 0
    src_px = int(np.count_nonzero(src_alpha))
    if solid_rest.shape[:2] == image.shape[:2]:
        sol_alpha = solid_rest[..., 3] > 0
        coverage = float(np.count_nonzero(src_alpha & sol_alpha) / max(1, src_px))
        extra_px = int(np.count_nonzero(sol_alpha & ~src_alpha))
    else:
        coverage = 0.0
        extra_px = -1
        _issue(
            issues,
            "solid_rest_shape_mismatch",
            "error",
            "solid_rest_shape",
            list(solid_rest.shape),
            list(image.shape),
            "px",
            f"Neutral solid render shape {solid_rest.shape} does not match source {image.shape}.",
            scope="neutral",
        )

    if not flat_exact:
        _issue(
            issues,
            "flat_not_exact",
            "error",
            "flat_exact",
            False,
            True,
            "bool",
            f"Neutral 2D flat render is not byte-identical to source (iou={flat_iou:.4f}, rgb_mae={flat_rgb_mae:.2f}).",
            scope="neutral",
        )
    if front_iou < 0.95:
        _issue(
            issues,
            "front_iou_low",
            "error",
            "front_iou",
            _r(front_iou),
            0.95,
            "ratio",
            f"Neutral 3D front alpha IoU {front_iou:.4f} is below 0.95.",
            scope="neutral",
        )
    if front_rgb_mae > 8.0:
        _issue(
            issues,
            "front_rgb_mae_high",
            "error",
            "front_rgb_mae",
            _r(front_rgb_mae),
            8.0,
            "sRGB_0_255",
            f"Neutral 3D front RGB MAE {front_rgb_mae:.2f} exceeds 8.0.",
            scope="neutral",
        )

    return {
        "flat_exact": flat_exact,
        "flat_iou": _r(flat_iou),
        "flat_rgb_mae": _r(flat_rgb_mae),
        "front_iou": _r(front_iou),
        "front_rgb_mae": _r(front_rgb_mae),
        "solid_source_coverage": _r(coverage),
        "solid_extra_alpha_px": extra_px,
    }


def _assess_partition(
    image: np.ndarray,
    g: dict[str, Any],
    masks: dict[str, np.ndarray],
    cloud: dict[str, dict[str, np.ndarray]],
    issues: list[dict[str, Any]],
) -> dict[str, Any]:
    h, w = image.shape[:2]
    src_alpha = image[..., 3] > 0
    src_px = int(np.count_nonzero(src_alpha))

    g_parts = list(g.get("parts", {}).keys())
    if tuple(g_parts) != REQUIRED_PARTS:
        _issue(
            issues,
            "parts_order_mismatch",
            "error",
            "parts_order",
            g_parts,
            list(REQUIRED_PARTS),
            "names",
            "g['parts'] keys or back-to-front ordering do not match required contract.",
            scope="partition",
        )

    all_parts = list(dict.fromkeys([*REQUIRED_PARTS, *g_parts, *masks.keys(), *cloud.keys()]))

    mask_count = np.zeros((h, w), dtype=np.int32)
    missing_masks: list[str] = []
    for part in REQUIRED_PARTS:
        if part not in masks:
            missing_masks.append(part)
    for part, m_raw in masks.items():
        m = np.asarray(m_raw, dtype=bool)
        if m.shape != (h, w):
            _issue(
                issues,
                "mask_shape_mismatch",
                "error",
                "mask_shape",
                list(m.shape),
                [h, w],
                "px",
                f"Mask for part '{part}' has shape {m.shape}, expected {(h, w)}.",
                scope=f"part:{part}",
            )
            continue
        mask_count += m.astype(np.int32)

    mask_overlap_px = int(np.count_nonzero(mask_count > 1))
    mask_missing_src_px = int(np.count_nonzero(src_alpha & (mask_count == 0)))
    mask_extra_px = int(np.count_nonzero((~src_alpha) & (mask_count > 0)))
    mask_exact = (
        len(missing_masks) == 0
        and mask_overlap_px == 0
        and mask_missing_src_px == 0
        and mask_extra_px == 0
    )
    if not mask_exact:
        _issue(
            issues,
            "mask_partition_invalid",
            "error",
            "mask_exact_partition",
            {
                "missing_parts": missing_masks,
                "overlap_px": mask_overlap_px,
                "missing_source_px": mask_missing_src_px,
                "extra_px": mask_extra_px,
            },
            "exact_partition",
            "px",
            "Part masks do not form an exact exclusive partition of source opaque pixels.",
            scope="partition",
        )

    uv_count = np.zeros((h, w), dtype=np.int32)
    observed_total = 0
    inferred_total = 0
    total_points = 0
    uv_oob = 0
    uv_wrong_part = 0
    uv_invalid_sentinel = 0
    uv_rgb_mismatch = 0
    uv_rgb_max_err = 0
    uv_xy_max_err = 0.0
    missing_cloud_parts: list[str] = []

    for part in all_parts:
        if part not in cloud:
            if part in REQUIRED_PARTS:
                missing_cloud_parts.append(part)
            continue
        entry = cloud[part]
        xyz = np.asarray(entry["xyz"])
        rgb = np.asarray(entry["rgb"])
        uv = np.asarray(entry["uv"])
        n = int(xyz.shape[0])
        total_points += n
        if n == 0:
            continue

        is_inferred = (uv[:, 0] == -1) & (uv[:, 1] == -1)
        is_observed = (uv[:, 0] >= 0) & (uv[:, 1] >= 0)
        invalid_mask = ~(is_inferred | is_observed)
        uv_invalid_sentinel += int(np.count_nonzero(invalid_mask))
        inferred_total += int(np.count_nonzero(is_inferred))
        observed_total += int(np.count_nonzero(is_observed))

        if np.any(is_observed):
            obs_uv = uv[is_observed]
            in_bounds = (obs_uv[:, 0] < w) & (obs_uv[:, 1] < h)
            uv_oob += int(np.count_nonzero(~in_bounds))
            if np.any(in_bounds):
                v_uv = obs_uv[in_bounds]
                xs = v_uv[:, 0]
                ys = v_uv[:, 1]
                np.add.at(uv_count, (ys, xs), 1)

                if part in masks and np.asarray(masks[part]).shape == (h, w):
                    part_mask = np.asarray(masks[part], dtype=bool)
                    uv_wrong_part += int(np.count_nonzero(~part_mask[ys, xs]))

                obs_rgb = rgb[is_observed][in_bounds]
                src_rgb = image[ys, xs, :3]
                diff = np.abs(obs_rgb.astype(np.int16) - src_rgb.astype(np.int16))
                uv_rgb_mismatch += int(np.count_nonzero(np.any(diff > 0, axis=1)))
                uv_rgb_max_err = max(uv_rgb_max_err, int(diff.max()))

                obs_xy = xyz[is_observed][in_bounds, :2]
                xy_err = float(np.max(np.abs(obs_xy - v_uv.astype(np.float32))))
                uv_xy_max_err = max(uv_xy_max_err, xy_err)

    uv_dup = int(np.count_nonzero(uv_count > 1))
    uv_missing_src = int(np.count_nonzero(src_alpha & (uv_count == 0)))
    uv_extra_src = int(np.count_nonzero((~src_alpha) & (uv_count > 0)))
    uv_exact = (
        len(missing_cloud_parts) == 0
        and uv_dup == 0
        and uv_missing_src == 0
        and uv_extra_src == 0
        and uv_wrong_part == 0
        and uv_oob == 0
        and uv_invalid_sentinel == 0
    )

    if not uv_exact:
        _issue(
            issues,
            "uv_partition_invalid",
            "error",
            "uv_exact_partition",
            {
                "missing_parts": missing_cloud_parts,
                "duplicate_px": uv_dup,
                "missing_source_px": uv_missing_src,
                "extra_px": uv_extra_src,
                "wrong_part_px": uv_wrong_part,
                "oob_px": uv_oob,
                "invalid_sentinel_px": uv_invalid_sentinel,
            },
            "exact_partition",
            "px",
            "Observed cloud UV samples do not form an exact 1-to-1 ownership partition of source pixels.",
            scope="partition",
        )
    if uv_rgb_mismatch > 0:
        _issue(
            issues,
            "uv_rgb_mismatch",
            "error",
            "uv_rgb_mismatch_count",
            uv_rgb_mismatch,
            0,
            "count",
            f"{uv_rgb_mismatch} observed UV samples do not preserve exact source RGB (max_err={uv_rgb_max_err}).",
            scope="partition",
        )
    if uv_xy_max_err > 0.5:
        _issue(
            issues,
            "uv_xy_offset",
            "warning",
            "uv_xy_max_err_px",
            _r(uv_xy_max_err),
            0.5,
            "px",
            f"Observed UV sample xyz[:2] deviates from integer UV by up to {uv_xy_max_err:.3f} px.",
            scope="partition",
        )

    return {
        "source_opaque_px": src_px,
        "mask_exact_partition": mask_exact,
        "mask_overlap_px": mask_overlap_px,
        "mask_missing_source_px": mask_missing_src_px,
        "mask_extra_outside_source_px": mask_extra_px,
        "uv_exact_partition": uv_exact,
        "total_points": total_points,
        "observed_uv_count": observed_total,
        "inferred_count": inferred_total,
        "uv_duplicate_count": uv_dup,
        "uv_missing_source_px": uv_missing_src,
        "uv_extra_outside_source_px": uv_extra_src,
        "uv_wrong_part_count": uv_wrong_part,
        "uv_oob_count": uv_oob,
        "uv_invalid_sentinel_count": uv_invalid_sentinel,
        "uv_rgb_mismatch_count": uv_rgb_mismatch,
        "uv_rgb_max_err": uv_rgb_max_err,
        "uv_xy_max_err_px": _r(uv_xy_max_err),
    }


def _assess_geometry(
    image: np.ndarray,
    g: dict[str, Any],
    masks: dict[str, np.ndarray],
    cloud: dict[str, dict[str, np.ndarray]],
    rest_pose: dict[str, list[float]],
    issues: list[dict[str, Any]],
) -> dict[str, Any]:
    bounds = g.get("bounds", [0, 0, image.shape[1] - 1, image.shape[0] - 1])
    front_w = max(1, int(bounds[2] - bounds[0] + 1))
    front_h = max(1, int(bounds[3] - bounds[1] + 1))
    params = g.get("params", {})
    head_depth_param = float(params.get("head_depth", 0.0))

    non_finite_count = 0
    non_unit_normals = 0
    max_norm_err = 0.0
    front_obs_count = 0
    front_backfacing = 0
    rear_observed_leak = 0
    front_feature_backfacing = 0
    inferred_rear_count = 0
    inferred_side_count = 0
    parts_report: dict[str, Any] = {}

    for part, entry in cloud.items():
        xyz = np.asarray(entry["xyz"], dtype=np.float64)
        normal = np.asarray(entry["normal"], dtype=np.float64)
        uv = np.asarray(entry["uv"])
        n = int(xyz.shape[0])
        if n == 0:
            parts_report[part] = {"count": 0, "observed": 0, "inferred": 0, "depth_span_px": 0.0}
            continue

        finite_xyz = np.all(np.isfinite(xyz), axis=1)
        finite_nrm = np.all(np.isfinite(normal), axis=1)
        bad_fin = int(np.count_nonzero(~(finite_xyz & finite_nrm)))
        non_finite_count += bad_fin

        valid = finite_xyz & finite_nrm
        xyz_v = xyz[valid]
        nrm_v = normal[valid]
        uv_v = uv[valid]

        if xyz_v.shape[0] == 0:
            parts_report[part] = {"count": n, "finite": 0, "depth_span_px": 0.0}
            continue

        lengths = np.linalg.norm(nrm_v, axis=1)
        errs = np.abs(lengths - 1.0)
        non_unit_normals += int(np.count_nonzero(errs > 1e-2))
        max_norm_err = max(max_norm_err, float(errs.max()))

        is_obs = (uv_v[:, 0] >= 0) & (uv_v[:, 1] >= 0)
        is_inf = (uv_v[:, 0] == -1) & (uv_v[:, 1] == -1)

        front_obs_count += int(np.count_nonzero(is_obs))
        front_backfacing += int(np.count_nonzero(is_obs & (nrm_v[:, 2] <= 0.0)))
        rear_observed_leak += int(np.count_nonzero(is_obs & (nrm_v[:, 2] < -0.25)))
        if part in FRONT_ONLY_FEATURES:
            front_feature_backfacing += int(np.count_nonzero(nrm_v[:, 2] <= 0.0))

        inferred_rear_count += int(np.count_nonzero(is_inf & (nrm_v[:, 2] < -0.25)))
        inferred_side_count += int(np.count_nonzero(is_inf & (np.abs(nrm_v[:, 0]) > 0.4)))

        dx = float(xyz_v[:, 0].max() - xyz_v[:, 0].min())
        dy = float(xyz_v[:, 1].max() - xyz_v[:, 1].min())
        dd = float(xyz_v[:, 2].max() - xyz_v[:, 2].min())

        role = str(g.get("parts", {}).get(part, {}).get("role", part.rsplit("_", 1)[0]))
        expected_depth = float(params.get(f"{role}_depth", 0.0))
        mask_px = int(np.count_nonzero(masks[part])) if part in masks else 0

        if part in VOLUMETRIC_PARTS and mask_px > 0:
            min_depth_req = max(2.0, 0.25 * expected_depth) if expected_depth > 0 else 2.0
            if dd < min_depth_req:
                _issue(
                    issues,
                    "part_depth_too_thin",
                    "error",
                    "depth_span_px",
                    _r(dd),
                    _r(min_depth_req),
                    "px",
                    f"Volumetric part '{part}' depth span {dd:.2f} px is below {min_depth_req:.2f} px.",
                    scope=f"part:{part}",
                )
            if int(np.count_nonzero(is_inf)) == 0:
                _issue(
                    issues,
                    "part_missing_inferred_shell",
                    "error",
                    "inferred_count",
                    0,
                    1,
                    "count",
                    f"Volumetric part '{part}' has no inferred side/back samples.",
                    scope=f"part:{part}",
                )

        parts_report[part] = {
            "count": n,
            "observed": int(np.count_nonzero(is_obs)),
            "inferred": int(np.count_nonzero(is_inf)),
            "span_xyz_px": [_r(dx), _r(dy), _r(dd)],
            "depth_span_px": _r(dd),
            "expected_depth_px": _r(expected_depth) if expected_depth > 0 else None,
            "bbox_volume_px3": _r(dx * dy * dd),
        }

    if non_finite_count > 0:
        _issue(
            issues,
            "non_finite_geometry",
            "error",
            "non_finite_count",
            non_finite_count,
            0,
            "count",
            f"Found {non_finite_count} non-finite xyz or normal entries in cloud.",
            scope="geometry",
        )
    if non_unit_normals > 0:
        _issue(
            issues,
            "non_unit_normals",
            "error",
            "non_unit_normal_count",
            non_unit_normals,
            0,
            "count",
            f"Found {non_unit_normals} normals with |norm - 1| > 0.01 (max_err={max_norm_err:.4f}).",
            scope="geometry",
        )
    front_facing_ratio = float((front_obs_count - front_backfacing) / max(1, front_obs_count))
    if front_facing_ratio < 0.95:
        _issue(
            issues,
            "observed_normals_not_front_facing",
            "error",
            "front_facing_ratio",
            _r(front_facing_ratio),
            0.95,
            "ratio",
            f"Only {front_facing_ratio:.3f} of observed front samples have normal.z > 0.",
            scope="geometry",
        )
    if rear_observed_leak > 0:
        _issue(
            issues,
            "back_unseen_marked_observed",
            "error",
            "rear_observed_leak",
            rear_observed_leak,
            0,
            "count",
            f"{rear_observed_leak} rear-surface samples carry observed UVs instead of [-1, -1].",
            scope="geometry",
        )
    if front_feature_backfacing > 0:
        _issue(
            issues,
            "front_feature_backfacing",
            "error",
            "front_feature_backfacing_count",
            front_feature_backfacing,
            0,
            "count",
            f"{front_feature_backfacing} samples on eyes/mouth face backward (normal.z <= 0).",
            scope="geometry",
        )
    if inferred_rear_count == 0 or inferred_side_count == 0:
        _issue(
            issues,
            "missing_side_or_rear_normals",
            "error",
            "inferred_directional_counts",
            {"rear": inferred_rear_count, "side": inferred_side_count},
            "> 0",
            "count",
            "Inferred cloud lacks rear-facing or side-facing oriented shell samples.",
            scope="geometry",
        )

    # Multi-view silhouette checks (yaw = -90, +90, 180)
    views_report: dict[str, Any] = {}
    back_img: np.ndarray | None = None
    side_min_w = (
        max(0.45 * head_depth_param, 0.25 * front_w) if head_depth_param > 0 else 0.25 * front_w
    )

    for label, yaw in (("left_90", -90), ("right_90", 90), ("back_180", 180)):
        img_v = render.solid(cloud, g, rest_pose, yaw=yaw, pitch=0, scale=1)
        if yaw == 180:
            back_img = img_v
        sm = _silhouette_metrics(img_v)
        sm["yaw_deg"] = yaw
        sm["width_ratio_to_front"] = _r(sm["width_px"] / front_w)
        sm["height_ratio_to_front"] = _r(sm["height_px"] / front_h)
        if yaw in (-90, 90) and head_depth_param > 0:
            sm["width_ratio_to_head_depth"] = _r(sm["width_px"] / head_depth_param)
        views_report[label] = sm

        if yaw in (-90, 90):
            if sm["width_px"] < side_min_w:
                _issue(
                    issues,
                    "side_silhouette_too_narrow",
                    "error",
                    f"{label}_width_px",
                    sm["width_px"],
                    _r(side_min_w),
                    "px",
                    f"Side view yaw={yaw} silhouette width {sm['width_px']} px is below {side_min_w:.1f} px.",
                    scope=f"view:{label}",
                )
        else:
            back_min_w = 0.80 * front_w
            if sm["width_px"] < back_min_w:
                _issue(
                    issues,
                    "back_silhouette_too_narrow",
                    "error",
                    "back_180_width_px",
                    sm["width_px"],
                    _r(back_min_w),
                    "px",
                    f"Back view yaw=180 silhouette width {sm['width_px']} px is below {back_min_w:.1f} px.",
                    scope="view:back_180",
                )

        if sm["height_px"] < 0.85 * front_h:
            _issue(
                issues,
                "view_silhouette_short",
                "error",
                f"{label}_height_px",
                sm["height_px"],
                _r(0.85 * front_h),
                "px",
                f"View yaw={yaw} height {sm['height_px']} px is below 85% of front height ({front_h} px).",
                scope=f"view:{label}",
            )
        if sm["hole_ratio"] is not None and sm["hole_ratio"] > 0.03:
            _issue(
                issues,
                "view_silhouette_holes",
                "error",
                f"{label}_hole_ratio",
                sm["hole_ratio"],
                0.03,
                "ratio",
                f"View yaw={yaw} has {sm['hole_px']} enclosed hole pixels (ratio={sm['hole_ratio']:.4f} > 0.03).",
                scope=f"view:{label}",
            )

    # Back face leak check: compare back view against horizontally mirrored front over face core
    back_check = _assess_back_content(image, g, back_img, issues)

    # Chin geometry check
    chin_report = _assess_chin(g, cloud, issues)

    return {
        "non_finite_count": non_finite_count,
        "non_unit_normal_count": non_unit_normals,
        "normal_max_norm_err": _r(max_norm_err, 6),
        "front_facing_ratio": _r(front_facing_ratio),
        "rear_observed_leak": rear_observed_leak,
        "front_feature_backfacing_count": front_feature_backfacing,
        "inferred_rear_count": inferred_rear_count,
        "inferred_side_count": inferred_side_count,
        "views": views_report,
        "back_unseen": back_check,
        "chin": chin_report,
        "parts": parts_report,
    }


def _assess_back_content(
    image: np.ndarray,
    g: dict[str, Any],
    back_img: np.ndarray | None,
    issues: list[dict[str, Any]],
) -> dict[str, Any]:
    if back_img is None or back_img.shape[:2] != image.shape[:2]:
        return {"face_mirror_mae": None, "face_front_rgb_std": None}

    h, w = image.shape[:2]
    bounds = g.get("bounds", [0, 0, w - 1, h - 1])
    cx = 0.5 * (float(bounds[0]) + float(bounds[2]))
    lm = g.get("landmarks", {})
    if "eye_l" not in lm or "eye_r" not in lm or "chin" not in lm:
        return {"face_mirror_mae": None, "face_front_rgb_std": None}

    eye_l = lm["eye_l"]
    eye_r = lm["eye_r"]
    chin = lm["chin"]
    eye_span = max(4.0, abs(float(eye_r[0]) - float(eye_l[0])))
    y_top = max(0, round(min(eye_l[1], eye_r[1]) - 0.35 * eye_span))
    y_bot = min(h - 1, round(chin[1]))
    x_left = max(0, round(min(eye_l[0], eye_r[0]) - 0.25 * eye_span))
    x_right = min(w - 1, round(max(eye_l[0], eye_r[0]) + 0.25 * eye_span))

    if y_bot <= y_top or x_right <= x_left:
        return {"face_mirror_mae": None, "face_front_rgb_std": None}

    ys = np.arange(y_top, y_bot + 1, dtype=np.int32)
    xs = np.arange(x_left, x_right + 1, dtype=np.int32)
    yy, xx = np.meshgrid(ys, xs, indexing="ij")
    mx = np.rint(2.0 * cx - xx).astype(np.int32)
    in_b = (mx >= 0) & (mx < w)
    if not np.any(in_b):
        return {"face_mirror_mae": None, "face_front_rgb_std": None}

    yy_v = yy[in_b]
    xx_v = xx[in_b]
    mx_v = mx[in_b]
    both_opaque = (image[yy_v, xx_v, 3] > 0) & (back_img[yy_v, mx_v, 3] > 0)
    if not np.any(both_opaque):
        return {"face_mirror_mae": None, "face_front_rgb_std": None}

    front_rgb = image[yy_v[both_opaque], xx_v[both_opaque], :3].astype(np.float64)
    back_rgb = back_img[yy_v[both_opaque], mx_v[both_opaque], :3].astype(np.float64)
    mae = float(np.mean(np.abs(front_rgb - back_rgb)))
    front_std = float(np.std(front_rgb))

    if front_std > 12.0 and mae < 6.0:
        _issue(
            issues,
            "back_mirrors_front_face",
            "error",
            "face_mirror_mae",
            _r(mae),
            6.0,
            "sRGB_0_255",
            f"Back view face region closely mirrors front face (mae={mae:.2f}, front_std={front_std:.1f}).",
            scope="view:back_180",
        )

    return {
        "face_mirror_mae": _r(mae),
        "face_front_rgb_std": _r(front_std),
        "face_compared_px": int(np.count_nonzero(both_opaque)),
    }


def _assess_chin(
    g: dict[str, Any],
    cloud: dict[str, dict[str, np.ndarray]],
    issues: list[dict[str, Any]],
) -> dict[str, Any]:
    lm = g.get("landmarks", {})
    if "chin" not in lm or "crown" not in lm or "head" not in cloud:
        return {"supported": False}

    chin = np.asarray(lm["chin"], dtype=np.float64)
    crown = np.asarray(lm["crown"], dtype=np.float64)
    head_h = max(1.0, abs(float(chin[1] - crown[1])))
    head_xyz = np.asarray(cloud["head"]["xyz"], dtype=np.float64)
    if head_xyz.shape[0] == 0:
        _issue(
            issues,
            "chin_head_empty",
            "error",
            "chin_point_count",
            0,
            1,
            "count",
            "Head cloud is empty; cannot validate chin geometry.",
            scope="part:head",
        )
        return {"supported": False, "chin_point_count": 0}

    radius = max(3.0, 0.08 * head_h)
    dist2 = (head_xyz[:, 0] - chin[0]) ** 2 + (head_xyz[:, 1] - chin[1]) ** 2
    near = head_xyz[dist2 <= radius * radius]
    chin_count = int(near.shape[0])

    mid_y0 = float(crown[1]) + 0.35 * head_h
    mid_y1 = float(crown[1]) + 0.65 * head_h
    mid = head_xyz[(head_xyz[:, 1] >= mid_y0) & (head_xyz[:, 1] <= mid_y1)]
    mid_span = float(mid[:, 2].max() - mid[:, 2].min()) if mid.shape[0] > 0 else 0.0

    if chin_count == 0:
        _issue(
            issues,
            "chin_unsupported",
            "error",
            "chin_point_count",
            0,
            1,
            "count",
            f"No head particles found within {radius:.1f} px of chin landmark.",
            scope="part:head",
        )
        return {
            "supported": False,
            "chin_point_count": 0,
            "head_mid_depth_span_px": _r(mid_span),
        }

    chin_front_d = float(near[:, 2].max())
    chin_back_d = float(near[:, 2].min())
    chin_span = chin_front_d - chin_back_d
    taper_ratio = float(chin_span / max(1e-6, mid_span)) if mid_span > 0 else 0.0

    if chin_span < 1.0:
        _issue(
            issues,
            "chin_depth_flat",
            "error",
            "chin_depth_span_px",
            _r(chin_span),
            1.0,
            "px",
            f"Chin region depth span {chin_span:.2f} px is flat (< 1.0 px).",
            scope="part:head",
        )
    if mid_span > 0 and taper_ratio > 1.15:
        _issue(
            issues,
            "chin_untrimmed_thickness",
            "warning",
            "chin_taper_measured",
            _r(taper_ratio),
            1.15,
            "ratio",
            f"Chin depth ({chin_span:.1f} px) exceeds mid-head depth ({mid_span:.1f} px).",
            scope="part:head",
        )

    return {
        "supported": True,
        "chin_point_count": chin_count,
        "chin_front_d_px": _r(chin_front_d),
        "chin_back_d_px": _r(chin_back_d),
        "chin_depth_span_px": _r(chin_span),
        "head_mid_depth_span_px": _r(mid_span),
        "chin_taper_measured": _r(taper_ratio),
        "chin_taper_param": _r(float(g.get("params", {}).get("chin_taper", 0.0))),
    }


def _anchor_rest_positions(
    g: dict[str, Any],
    cloud: dict[str, dict[str, np.ndarray]],
) -> dict[str, tuple[str, np.ndarray]]:
    landmarks = g.get("landmarks", {})
    parts_meta = g.get("parts", {})
    anchors: dict[str, tuple[str, np.ndarray]] = {}

    for lm_name, default_part in ANCHOR_PART_MAP:
        if lm_name not in landmarks:
            continue
        part = default_part
        if part not in parts_meta:
            fallback = "head" if lm_name in ("eye_l", "eye_r", "mouth") else "body"
            if fallback not in parts_meta:
                continue
            part = fallback

        lx, ly = float(landmarks[lm_name][0]), float(landmarks[lm_name][1])
        d_val = float(parts_meta[part]["pivot"][2])

        entry = cloud.get(part)
        if entry is not None:
            xyz = np.asarray(entry["xyz"], dtype=np.float64)
            uv = np.asarray(entry["uv"])
            if xyz.shape[0] > 0:
                obs = (uv[:, 0] >= 0) & (uv[:, 1] >= 0)
                pool = xyz[obs] if np.any(obs) else xyz
                d2 = (pool[:, 0] - lx) ** 2 + (pool[:, 1] - ly) ** 2
                near = pool[d2 <= 9.0]
                if near.shape[0] > 0:
                    d_val = float(np.median(near[:, 2]))
                else:
                    d_val = float(pool[int(np.argmin(d2)), 2])

        anchors[lm_name] = (part, np.array([lx, ly, d_val], dtype=np.float64))
    return anchors


def _transform_point(mat: np.ndarray, pt3: np.ndarray) -> np.ndarray:
    p4 = np.array([pt3[0], pt3[1], pt3[2], 1.0], dtype=np.float64)
    return (mat @ p4)[:3]


def _assess_clips(
    image: np.ndarray,
    g: dict[str, Any],
    layers: dict[str, np.ndarray],
    cloud: dict[str, dict[str, np.ndarray]],
    clips: dict[str, dict[str, Any]],
    issues: list[dict[str, Any]],
) -> dict[str, Any]:
    bounds = g.get("bounds", [0, 0, image.shape[1] - 1, image.shape[0] - 1])
    fig_h = max(1.0, float(bounds[3] - bounds[1] + 1))
    lm = g.get("landmarks", {})
    head_h = (
        max(1.0, abs(float(lm["chin"][1]) - float(lm["crown"][1])))
        if ("chin" in lm and "crown" in lm)
        else 0.45 * fig_h
    )

    agree_max_thresh = max(6.0, 0.06 * fig_h)
    agree_mean_thresh = max(3.0, 0.025 * fig_h)
    sink_thresh = max(2.5, 0.02 * fig_h)
    drift_xy_thresh = max(4.0, 0.035 * fig_h)
    drift_x_happy_thresh = max(5.0, 0.04 * fig_h)
    think_contact_thresh = max(14.0, 0.28 * head_h)

    missing_actions = [act for act in REQUIRED_ACTIONS if act not in clips]
    if missing_actions:
        _issue(
            issues,
            "missing_required_clips",
            "error",
            "missing_actions",
            missing_actions,
            list(REQUIRED_ACTIONS),
            "names",
            f"Missing required action clips: {missing_actions}.",
            scope="clips",
        )

    anchors = _anchor_rest_positions(g, cloud)
    parts_expected = set(g.get("parts", {}).keys())
    clips_report: dict[str, Any] = {}

    for name, clip in clips.items():
        beats = list(clip.get("beats_ms", []))
        poses = list(clip.get("poses", []))
        if not beats or len(beats) != len(poses):
            _issue(
                issues,
                "clip_malformed",
                "error",
                "beats_poses_len",
                {"beats": len(beats), "poses": len(poses)},
                "equal_non_empty",
                "count",
                f"Clip '{name}' has empty or mismatched beats_ms/poses.",
                scope=f"clip:{name}",
            )
            clips_report[name] = {"valid": False}
            continue

        duration_ms = int(beats[-1])
        monotonic = all(beats[i] <= beats[i + 1] for i in range(len(beats) - 1))
        if int(beats[0]) != 0 or duration_ms <= 0 or not monotonic:
            _issue(
                issues,
                "clip_timing_invalid",
                "error",
                "beats_ms",
                {"start": beats[0], "end": duration_ms, "monotonic": monotonic},
                "start=0,end>0,monotonic",
                "ms",
                f"Clip '{name}' has invalid beat timing.",
                scope=f"clip:{name}",
            )

        # Loop seam on raw pose parameters
        loop_pose_max = 0.0
        missing_pose_parts = 0
        for p_idx, pose in enumerate(poses):
            if not parts_expected.issubset(pose.keys()):
                missing_pose_parts += 1
        p0, p_last = poses[0], poses[-1]
        for part in parts_expected:
            if part in p0 and part in p_last:
                v0 = np.asarray(p0[part], dtype=np.float64)
                vl = np.asarray(p_last[part], dtype=np.float64)
                if v0.shape == (9,) and vl.shape == (9,):
                    loop_pose_max = max(loop_pose_max, float(np.max(np.abs(v0 - vl))))

        if missing_pose_parts > 0:
            _issue(
                issues,
                "clip_pose_missing_parts",
                "error",
                "missing_pose_parts_beats",
                missing_pose_parts,
                0,
                "count",
                f"Clip '{name}' has {missing_pose_parts} beats missing one or more required parts.",
                scope=f"clip:{name}",
            )

        per_anchor_errs: dict[str, list[float]] = {k: [] for k in anchors}
        all_errs: list[float] = []
        peak_idx = 0
        peak_disp = 0.0
        first_3d: dict[str, np.ndarray] = {}
        last_3d: dict[str, np.ndarray] = {}

        support_drift_3d_xy = 0.0
        support_drift_3d_x = 0.0
        support_sink_3d = 0.0
        support_lift_3d = 0.0
        support_drift_flat_xy = 0.0

        # Wrist-to-chin 3D contact tracking
        rest_wc_3d: float | None = None
        min_wc_3d = float("inf")
        min_wc_hand: str | None = None
        min_wc_ms: int | None = None
        min_wc_delta: list[float] | None = None
        if "chin" in anchors and ("wrist_l" in anchors or "wrist_r" in anchors):
            chin_rest = anchors["chin"][1]
            dists = [
                float(np.linalg.norm(anchors[w][1] - chin_rest))
                for w in ("wrist_l", "wrist_r")
                if w in anchors
            ]
            if dists:
                rest_wc_3d = min(dists)

        for idx, (ms, pose) in enumerate(zip(beats, poses)):
            m3d = kinematics.matrices(g, pose, flat=False)
            mflat = kinematics.matrices(g, pose, flat=True)
            pos3d: dict[str, np.ndarray] = {}
            beat_max_disp = 0.0

            for aname, (part, rest_pt) in anchors.items():
                if part not in m3d or part not in mflat:
                    continue
                p3 = _transform_point(m3d[part], rest_pt)
                pf = _transform_point(mflat[part], rest_pt)
                pos3d[aname] = p3

                xy_err = float(np.linalg.norm(p3[:2] - pf[:2]))
                per_anchor_errs[aname].append(xy_err)
                all_errs.append(xy_err)

                disp = float(np.linalg.norm(p3 - rest_pt))
                beat_max_disp = max(beat_max_disp, disp)

                if aname in ("foot_l", "foot_r"):
                    dx = abs(float(p3[0] - rest_pt[0]))
                    dy = float(p3[1] - rest_pt[1])
                    dxy = math.hypot(dx, dy)
                    support_drift_3d_xy = max(support_drift_3d_xy, dxy)
                    support_drift_3d_x = max(support_drift_3d_x, dx)
                    support_sink_3d = max(support_sink_3d, max(0.0, dy))
                    support_lift_3d = max(support_lift_3d, max(0.0, -dy))

                    f_dxy = float(np.linalg.norm(pf[:2] - rest_pt[:2]))
                    support_drift_flat_xy = max(support_drift_flat_xy, f_dxy)

            if idx == 0:
                first_3d = pos3d
            if idx == len(beats) - 1:
                last_3d = pos3d
            if beat_max_disp > peak_disp:
                peak_disp = beat_max_disp
                peak_idx = idx

            if "chin" in pos3d:
                for wname in ("wrist_l", "wrist_r"):
                    if wname in pos3d:
                        delta = pos3d[wname] - pos3d["chin"]
                        dist = float(np.linalg.norm(delta))
                        if dist < min_wc_3d:
                            min_wc_3d = dist
                            min_wc_hand = wname
                            min_wc_ms = int(ms)
                            min_wc_delta = [_r(delta[0]), _r(delta[1]), _r(delta[2])]

        loop_anchor_max = 0.0
        for aname in first_3d:
            if aname in last_3d:
                loop_anchor_max = max(
                    loop_anchor_max, float(np.linalg.norm(first_3d[aname] - last_3d[aname]))
                )

        # Exercise kinematics.sample at peak_ms and an interpolated mid_ms
        peak_ms = int(beats[peak_idx])
        pose_peak = kinematics.sample(clip, peak_ms)
        if len(beats) >= 2:
            adj = peak_idx - 1 if peak_idx > 0 else 1
            mid_ms = int((beats[peak_idx] + beats[adj]) // 2)
        else:
            mid_ms = duration_ms // 2
        pose_mid = kinematics.sample(clip, mid_ms)
        mid_m3d = kinematics.matrices(g, pose_mid, flat=False)
        mid_mflat = kinematics.matrices(g, pose_mid, flat=True)
        mid_agree_max = 0.0
        for aname, (part, rest_pt) in anchors.items():
            if part in mid_m3d and part in mid_mflat:
                p3 = _transform_point(mid_m3d[part], rest_pt)
                pf = _transform_point(mid_mflat[part], rest_pt)
                mid_agree_max = max(mid_agree_max, float(np.linalg.norm(p3[:2] - pf[:2])))

        # Bounded visual rendering at peak frame only (1 flat + 1 solid per clip)
        flat_peak = render.flat(layers, g, pose_peak)
        solid_peak = render.solid(cloud, g, pose_peak, yaw=0, pitch=0, scale=1)
        peak_iou = _alpha_iou(flat_peak, solid_peak)
        peak_rgb_mae = _rgb_mae(flat_peak, solid_peak)
        peak_sil = _silhouette_metrics(solid_peak)

        agree_max = float(max(all_errs)) if all_errs else 0.0
        agree_mean = float(np.mean(all_errs)) if all_errs else 0.0
        per_anchor_summary = {
            aname: {
                "max_xy_err_px": _r(max(vals)),
                "mean_xy_err_px": _r(float(np.mean(vals))),
            }
            for aname, vals in per_anchor_errs.items()
            if vals
        }

        # Evaluate clip issues truthfully
        if loop_pose_max > 1e-3 or loop_anchor_max > 0.1:
            _issue(
                issues,
                "clip_loop_seam",
                "error",
                "loop_anchor_max_px",
                _r(loop_anchor_max),
                0.1,
                "px",
                f"Clip '{name}' does not loop cleanly (pose_diff={loop_pose_max:.4f}, anchor_err={loop_anchor_max:.3f} px).",
                scope=f"clip:{name}",
            )
        if peak_disp < 0.25:
            _issue(
                issues,
                "clip_static",
                "warning",
                "peak_displacement_px",
                _r(peak_disp),
                0.25,
                "px",
                f"Clip '{name}' shows negligible anchor motion ({peak_disp:.3f} px).",
                scope=f"clip:{name}",
            )
        if agree_max > agree_max_thresh:
            _issue(
                issues,
                "trajectory_agreement_max_high",
                "error",
                "anchor_agreement_max_px",
                _r(agree_max),
                _r(agree_max_thresh),
                "px",
                f"Clip '{name}' max 2D/3D projected anchor mismatch {agree_max:.2f} px exceeds {agree_max_thresh:.2f} px.",
                scope=f"clip:{name}",
            )
        if agree_mean > agree_mean_thresh:
            _issue(
                issues,
                "trajectory_agreement_mean_high",
                "warning",
                "anchor_agreement_mean_px",
                _r(agree_mean),
                _r(agree_mean_thresh),
                "px",
                f"Clip '{name}' mean 2D/3D projected anchor mismatch {agree_mean:.2f} px exceeds {agree_mean_thresh:.2f} px.",
                scope=f"clip:{name}",
            )
        if support_sink_3d > sink_thresh:
            _issue(
                issues,
                "support_sink_excessive",
                "error",
                "support_sink_max_px",
                _r(support_sink_3d),
                _r(sink_thresh),
                "px",
                f"Clip '{name}' feet sink {support_sink_3d:.2f} px below rest ground plane.",
                scope=f"clip:{name}",
            )
        if name != "happy":
            if support_drift_3d_xy > drift_xy_thresh:
                _issue(
                    issues,
                    "support_drift_excessive",
                    "warning",
                    "support_drift_max_xy_px",
                    _r(support_drift_3d_xy),
                    _r(drift_xy_thresh),
                    "px",
                    f"Clip '{name}' grounded support drift {support_drift_3d_xy:.2f} px exceeds {drift_xy_thresh:.2f} px.",
                    scope=f"clip:{name}",
                )
        else:
            if support_drift_3d_x > drift_x_happy_thresh:
                _issue(
                    issues,
                    "support_horizontal_drift_excessive",
                    "warning",
                    "support_drift_max_x_px",
                    _r(support_drift_3d_x),
                    _r(drift_x_happy_thresh),
                    "px",
                    f"Clip 'happy' horizontal foot drift {support_drift_3d_x:.2f} px exceeds {drift_x_happy_thresh:.2f} px.",
                    scope=f"clip:{name}",
                )

        if peak_iou < 0.78:
            _issue(
                issues,
                "peak_flat_solid_iou_low",
                "error",
                "peak_flat_solid_iou",
                _r(peak_iou),
                0.78,
                "ratio",
                f"Clip '{name}' peak frame (ms={peak_ms}) 2D/3D alpha IoU {peak_iou:.4f} is below 0.78.",
                scope=f"clip:{name}",
            )
        if peak_sil["hole_ratio"] is not None and peak_sil["hole_ratio"] > 0.05:
            _issue(
                issues,
                "peak_solid_holes",
                "error",
                "peak_solid_hole_ratio",
                peak_sil["hole_ratio"],
                0.05,
                "ratio",
                f"Clip '{name}' peak frame solid render has hole ratio {peak_sil['hole_ratio']:.4f} > 0.05.",
                scope=f"clip:{name}",
            )

        contact_report: dict[str, Any] | None = None
        if rest_wc_3d is not None and math.isfinite(min_wc_3d):
            contact_report = {
                "rest_wrist_chin_3d_px": _r(rest_wc_3d),
                "min_wrist_chin_3d_px": _r(min_wc_3d),
                "closest_hand": min_wc_hand,
                "closest_ms": min_wc_ms,
                "closest_delta_xyz_px": min_wc_delta,
                "approach_ratio": _r(min_wc_3d / max(1e-6, rest_wc_3d)),
            }
            if name == "think" and (
                min_wc_3d > think_contact_thresh or min_wc_3d >= 0.75 * rest_wc_3d
            ):
                _issue(
                    issues,
                    "think_contact_missed",
                    "error",
                    "min_wrist_chin_3d_px",
                    _r(min_wc_3d),
                    _r(min(think_contact_thresh, 0.75 * rest_wc_3d)),
                    "px",
                    f"Clip 'think' 3D wrist-to-chin min distance {min_wc_3d:.2f} px (rest {rest_wc_3d:.2f} px) does not reach near-contact.",
                    scope="clip:think",
                )

        clips_report[name] = {
            "beats_count": len(beats),
            "duration_ms": duration_ms,
            "loop_pose_max_diff": _r(loop_pose_max, 6),
            "loop_anchor_max_px": _r(loop_anchor_max),
            "peak_beat_ms": peak_ms,
            "peak_displacement_px": _r(peak_disp),
            "anchor_agreement_max_px": _r(agree_max),
            "anchor_agreement_mean_px": _r(agree_mean),
            "mid_sample_ms": mid_ms,
            "mid_sample_agreement_max_px": _r(mid_agree_max),
            "anchors": per_anchor_summary,
            "support_drift_max_xy_px": _r(support_drift_3d_xy),
            "support_drift_max_x_px": _r(support_drift_3d_x),
            "support_sink_max_px": _r(support_sink_3d),
            "support_lift_max_px": _r(support_lift_3d),
            "support_drift_flat_max_xy_px": _r(support_drift_flat_xy),
            "peak_render": {
                "ms": peak_ms,
                "flat_solid_iou": _r(peak_iou),
                "flat_solid_rgb_mae": _r(peak_rgb_mae),
                "solid_occupied_px": peak_sil["occupied_px"],
                "solid_hole_px": peak_sil["hole_px"],
                "solid_hole_ratio": peak_sil["hole_ratio"],
            },
            "wrist_chin_contact": contact_report,
        }

    return {
        "required_actions_present": len(missing_actions) == 0,
        "missing_actions": missing_actions,
        "criteria": {
            "anchor_agreement_max_px": _r(agree_max_thresh),
            "anchor_agreement_mean_px": _r(agree_mean_thresh),
            "support_sink_max_px": _r(sink_thresh),
            "support_drift_max_xy_px": _r(drift_xy_thresh),
            "think_wrist_chin_3d_max_px": _r(think_contact_thresh),
            "peak_flat_solid_iou_min": 0.78,
            "peak_solid_hole_ratio_max": 0.05,
        },
        "actions": clips_report,
    }


def assess(
    image: np.ndarray,
    g: dict[str, Any],
    masks: dict[str, np.ndarray],
    layers: dict[str, np.ndarray],
    cloud: dict[str, dict[str, np.ndarray]],
    clips: dict[str, dict[str, Any]],
) -> dict[str, Any]:
    """Evaluate paired 2D/3D reconstruction and animation quality quantitatively."""
    issues: list[dict[str, Any]] = []
    rest_pose = kinematics.rest(g)

    neutral = _assess_neutral(image, g, layers, cloud, rest_pose, issues)
    partition = _assess_partition(image, g, masks, cloud, issues)
    geometry = _assess_geometry(image, g, masks, cloud, rest_pose, issues)
    clips_report = _assess_clips(image, g, layers, cloud, clips, issues)

    error_count = sum(1 for item in issues if item["severity"] == "error")
    warning_count = sum(1 for item in issues if item["severity"] == "warning")

    return {
        "ok": error_count == 0,
        "error_count": error_count,
        "warning_count": warning_count,
        "front_iou": neutral["front_iou"],
        "front_rgb_mae": neutral["front_rgb_mae"],
        "flat_exact": neutral["flat_exact"],
        "neutral": neutral,
        "partition": partition,
        "geometry": geometry,
        "clips": clips_report,
        "issues": issues,
    }
