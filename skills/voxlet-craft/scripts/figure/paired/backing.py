from __future__ import annotations

from collections.abc import Mapping
from typing import Any

import numpy as np
from scipy import ndimage


def _disk(radius: int) -> np.ndarray:
    r = max(1, int(radius))
    yy, xx = np.ogrid[-r : r + 1, -r : r + 1]
    return (yy * yy + xx * xx) <= (r * r)


def _part_role(name: str, parts_meta: Mapping[str, Any]) -> str:
    meta = parts_meta.get(name)
    if isinstance(meta, Mapping) and isinstance(meta.get("role"), str):
        return meta["role"]
    if name.endswith(("_l", "_r")):
        return name[:-2]
    return name


def _fill_region(
    image_rgb: np.ndarray,
    donor_mask: np.ndarray,
    fill_mask: np.ndarray,
    sigma: float = 1.0,
    iterations: int = 6,
) -> np.ndarray:
    if not np.any(fill_mask) or not np.any(donor_mask):
        return np.empty((0, 3), dtype=np.uint8)

    _, (iy, ix) = ndimage.distance_transform_edt(
        ~donor_mask, return_distances=True, return_indices=True
    )
    if iterations <= 0 or sigma <= 0.0:
        return image_rgb[iy[fill_mask], ix[fill_mask]].copy()

    ys, xs = np.nonzero(fill_mask)
    pad = max(6, int(np.ceil(sigma * 3.0)) + 4)
    h, w = fill_mask.shape
    y0 = max(0, int(ys.min()) - pad)
    y1 = min(h, int(ys.max()) + pad + 1)
    x0 = max(0, int(xs.min()) - pad)
    x1 = min(w, int(xs.max()) + pad + 1)

    sub_donor = donor_mask[y0:y1, x0:x1]
    sub_fill = fill_mask[y0:y1, x0:x1]
    weight = (sub_donor | sub_fill).astype(np.float32)

    orig = image_rgb[y0:y1, x0:x1].astype(np.float32)
    buf = np.zeros_like(orig)
    buf[sub_donor] = orig[sub_donor]
    sub_iy = iy[y0:y1, x0:x1]
    sub_ix = ix[y0:y1, x0:x1]
    buf[sub_fill] = image_rgb[sub_iy[sub_fill], sub_ix[sub_fill]].astype(np.float32)

    den = ndimage.gaussian_filter(weight, sigma=sigma, mode="nearest")
    inv_den = 1.0 / np.maximum(den, 1e-6)
    for _ in range(iterations):
        buf[sub_donor] = orig[sub_donor]
        blurred = ndimage.gaussian_filter(
            buf * weight[:, :, None], sigma=(sigma, sigma, 0.0), mode="nearest"
        )
        smoothed = blurred * inv_den[:, :, None]
        buf[sub_fill] = smoothed[sub_fill]

    return np.clip(np.rint(buf[sub_fill]), 0.0, 255.0).astype(np.uint8)


def _clean_donor(
    owned: np.ndarray,
    opaque: np.ndarray,
    avoid_mask: np.ndarray | None,
    erode_radius: int = 1,
) -> np.ndarray:
    owned_opaque = owned & opaque
    if avoid_mask is not None and np.any(avoid_mask):
        if erode_radius <= 1:
            border = ndimage.binary_dilation(avoid_mask, iterations=1)
        else:
            border = ndimage.binary_dilation(avoid_mask, structure=_disk(erode_radius))
        clean = owned_opaque & ~border
        if np.any(clean):
            return clean
    if np.any(owned_opaque):
        return owned_opaque
    return owned


def _estimate_skin(
    image_rgb: np.ndarray,
    opaque: np.ndarray,
    head_mask: np.ndarray,
    features_mask: np.ndarray,
    landmarks: Mapping[str, Any],
    eye_sep: float,
    yy: np.ndarray,
    xx: np.ndarray,
) -> tuple[np.ndarray | None, float]:
    head_opaque = head_mask & opaque
    if not np.any(head_opaque):
        return None, 32.0

    erode_r = max(1, round(0.06 * eye_sep))
    if np.any(features_mask):
        feat_dil = ndimage.binary_dilation(features_mask, structure=_disk(erode_r))
        base = head_opaque & ~feat_dil
        if not np.any(base):
            base = head_opaque
    else:
        base = head_opaque

    eye_l = landmarks.get("eye_l")
    eye_r = landmarks.get("eye_r")
    chin = landmarks.get("chin")
    cand = base
    if eye_l is not None and eye_r is not None and chin is not None:
        ex0 = float(min(eye_l[0], eye_r[0]))
        ex1 = float(max(eye_l[0], eye_r[0]))
        ey = 0.5 * (float(eye_l[1]) + float(eye_r[1]))
        cy = float(chin[1])
        lower_box = (
            (xx >= ex0 - 0.35 * eye_sep)
            & (xx <= ex1 + 0.35 * eye_sep)
            & (yy >= ey + 0.05 * eye_sep)
            & (yy <= cy - 1.0)
        )
        c1 = base & lower_box
        if int(np.sum(c1)) >= 8:
            cand = c1
        else:
            wider_box = (
                (xx >= ex0 - 0.5 * eye_sep)
                & (xx <= ex1 + 0.5 * eye_sep)
                & (yy >= ey - 0.2 * eye_sep)
                & (yy <= cy)
            )
            c2 = base & wider_box
            if int(np.sum(c2)) >= 4:
                cand = c2

    rgb = image_rgb[cand].astype(np.float32)
    if rgb.shape[0] == 0:
        return None, 32.0

    lum = 0.299 * rgb[:, 0] + 0.587 * rgb[:, 1] + 0.114 * rgb[:, 2]
    if rgb.shape[0] >= 8:
        bright = rgb[lum >= np.percentile(lum, 25.0)]
        if bright.shape[0] >= 4:
            rgb = bright

    skin_rgb = np.median(rgb, axis=0).astype(np.float32)
    mad = float(np.median(np.linalg.norm(rgb - skin_rgb, axis=1)))
    skin_tol = max(32.0, min(68.0, 3.5 * mad + 18.0))
    return skin_rgb, skin_tol


def _torso_enclosed_mask(body_mask: np.ndarray) -> np.ndarray:
    h, w = body_mask.shape
    enclosed = np.zeros((h, w), dtype=bool)
    row_has = np.any(body_mask, axis=1)
    if not np.any(row_has):
        return enclosed
    cols = np.arange(w)
    for y in np.nonzero(row_has)[0]:
        xs = cols[body_mask[y]]
        enclosed[y, int(xs[0]) : int(xs[-1]) + 1] = True
    return enclosed


def _upward_foot_support(foot_mask: np.ndarray, ext_up: int, ext_side: int) -> np.ndarray:
    _h, _w = foot_mask.shape
    horiz = np.ones((1, 2 * max(1, ext_side) + 1), dtype=bool)
    widened = ndimage.binary_dilation(foot_mask, structure=horiz)
    out = ndimage.binary_dilation(foot_mask, structure=_disk(2))
    col_has = np.any(widened, axis=0)
    for x in np.nonzero(col_has)[0]:
        ys = np.nonzero(widened[:, x])[0]
        top_y = int(ys[0])
        y0 = max(0, top_y - ext_up)
        out[y0 : top_y + 1, x] = True
    return out


def underpaint(
    image: np.ndarray,
    g: Mapping[str, Any],
    masks: Mapping[str, np.ndarray],
) -> dict[str, np.ndarray]:
    img = np.asarray(image, dtype=np.uint8)
    if img.ndim != 3 or img.shape[2] != 4:
        raise ValueError("image must have shape (H, W, 4)")
    h, w = img.shape[:2]
    image_rgb = img[:, :, :3]
    opaque = img[:, :, 3] == 255

    parts_meta = g.get("parts", {})
    part_order = list(parts_meta.keys())
    for k in masks:
        if k not in parts_meta:
            part_order.append(k)

    part_masks: dict[str, np.ndarray] = {}
    for name in part_order:
        if name in masks:
            part_masks[name] = np.asarray(masks[name], dtype=bool)
        else:
            part_masks[name] = np.zeros((h, w), dtype=bool)

    opaque_above: dict[str, np.ndarray] = {}
    acc_above = np.zeros((h, w), dtype=bool)
    for name in reversed(part_order):
        opaque_above[name] = acc_above & opaque
        acc_above = acc_above | part_masks[name]

    bounds = g.get("bounds")
    if bounds is not None and len(bounds) == 4:
        bx0, by0, bx1, by1 = [float(v) for v in bounds]
    else:
        ys_all, xs_all = np.nonzero(img[:, :, 3] > 0)
        if ys_all.size > 0:
            bx0, bx1 = float(xs_all.min()), float(xs_all.max())
            by0, by1 = float(ys_all.min()), float(ys_all.max())
        else:
            bx0, by0, bx1, by1 = 0.0, 0.0, float(w - 1), float(h - 1)
    char_w = max(8.0, bx1 - bx0 + 1.0)
    char_h = max(8.0, by1 - by0 + 1.0)

    landmarks = g.get("landmarks", {})
    yy, xx = np.ogrid[0:h, 0:w]

    head_mask = part_masks.get("head", np.zeros((h, w), dtype=bool))
    if np.any(head_mask):
        h_xs = np.nonzero(np.any(head_mask, axis=0))[0]
        head_w = max(8.0, float(h_xs[-1] - h_xs[0] + 1))
    else:
        head_w = max(8.0, 0.45 * char_w)

    eye_l = landmarks.get("eye_l")
    eye_r = landmarks.get("eye_r")
    if eye_l is not None and eye_r is not None:
        eye_sep = max(
            4.0,
            float(
                np.hypot(
                    float(eye_r[0]) - float(eye_l[0]),
                    float(eye_r[1]) - float(eye_l[1]),
                )
            ),
        )
    else:
        eye_sep = max(4.0, 0.35 * head_w)

    sh_l = landmarks.get("shoulder_l")
    sh_r = landmarks.get("shoulder_r")
    if sh_l is not None and sh_r is not None:
        shoulder_w = max(8.0, abs(float(sh_r[0]) - float(sh_l[0])))
        shoulder_y = 0.5 * (float(sh_l[1]) + float(sh_r[1]))
        shoulder_cx = 0.5 * (float(sh_l[0]) + float(sh_r[0]))
    else:
        shoulder_w = max(8.0, 0.35 * char_w)
        shoulder_y = by0 + 0.62 * char_h
        shoulder_cx = 0.5 * (bx0 + bx1)

    chin = landmarks.get("chin")
    chin_x = float(chin[0]) if chin is not None else shoulder_cx
    chin_y = float(chin[1]) if chin is not None else shoulder_y - 0.3 * shoulder_w

    features_mask = np.zeros((h, w), dtype=bool)
    arms_mask = np.zeros((h, w), dtype=bool)
    accent_mask = np.zeros((h, w), dtype=bool)
    head_cluster = np.zeros((h, w), dtype=bool)
    feet_mask = np.zeros((h, w), dtype=bool)
    for name in part_order:
        role = _part_role(name, parts_meta)
        pm = part_masks[name]
        if role in ("eye", "mouth"):
            features_mask |= pm
            head_cluster |= pm
        elif role == "accent":
            accent_mask |= pm
            head_cluster |= pm
        elif role == "head":
            head_cluster |= pm
        elif role == "arm":
            arms_mask |= pm
        elif role == "foot":
            feet_mask |= pm

    skin_rgb, skin_tol = _estimate_skin(
        image_rgb,
        opaque,
        head_mask,
        features_mask | accent_mask,
        landmarks,
        eye_sep,
        yy,
        xx,
    )

    foot_l_lm = landmarks.get("foot_l")
    foot_r_lm = landmarks.get("foot_r")
    if foot_l_lm is not None and foot_r_lm is not None:
        foot_mid_x = 0.5 * (float(foot_l_lm[0]) + float(foot_r_lm[0]))
    else:
        foot_mid_x = chin_x

    layers: dict[str, np.ndarray] = {}
    for name in part_order:
        owned = part_masks[name]
        layer = np.zeros((h, w, 4), dtype=np.uint8)
        layer[owned] = img[owned]

        above = opaque_above[name] & ~owned
        if not np.any(owned) or not np.any(above):
            layers[name] = layer
            continue

        role = _part_role(name, parts_meta)

        if role == "head":
            # 1) Smooth skin under eyes and mouth without pupil/lash smearing
            feat_fill = features_mask & above
            if np.any(feat_fill):
                erode_r = max(1, round(0.06 * eye_sep))
                base_donor = _clean_donor(owned, opaque, features_mask | accent_mask, erode_r)
                if skin_rgb is not None:
                    dist_skin = np.linalg.norm(
                        image_rgb.astype(np.float32) - skin_rgb[None, None, :], axis=2
                    )
                    skin_donor = base_donor & (dist_skin <= skin_tol)
                    if not np.any(skin_donor):
                        skin_donor = base_donor
                else:
                    skin_donor = base_donor
                sigma_skin = max(1.2, min(2.5, 0.06 * eye_sep))
                iters_skin = max(10, min(20, round(0.55 * eye_sep)))
                filled = _fill_region(
                    image_rgb, skin_donor, feat_fill, sigma=sigma_skin, iterations=iters_skin
                )
                layer[feat_fill, :3] = filled
                layer[feat_fill, 3] = 255

            # 2) Head continuation behind accent (temple bow)
            r_accent = max(5, round(0.16 * head_w))
            accent_fill = (
                ndimage.binary_dilation(owned, structure=_disk(r_accent))
                & accent_mask
                & above
                & ~feat_fill
            )
            if np.any(accent_fill):
                acc_donor = _clean_donor(owned, opaque, accent_mask | features_mask, 1)
                filled = _fill_region(image_rgb, acc_donor, accent_fill, sigma=1.0, iterations=6)
                layer[accent_fill, :3] = filled
                layer[accent_fill, 3] = 255

            # 3) Local head continuation behind any overlapping arms
            r_head_arm = max(3, round(0.08 * head_w))
            arm_fill = (
                ndimage.binary_dilation(owned, structure=_disk(r_head_arm))
                & arms_mask
                & above
                & ~feat_fill
                & ~accent_fill
            )
            if np.any(arm_fill):
                arm_donor = _clean_donor(owned, opaque, arms_mask | features_mask, 1)
                filled = _fill_region(image_rgb, arm_donor, arm_fill, sigma=1.0, iterations=5)
                layer[arm_fill, :3] = filled
                layer[arm_fill, 3] = 255

        elif role == "body":
            # 1) Neck and collar support under head
            r_collar = max(4, round(0.24 * shoulder_w))
            neck_half_w = max(3.0, 0.25 * shoulder_w)
            neck_top_y = chin_y - max(5.0, 0.28 * shoulder_w)
            neck_bot_y = shoulder_y + 2.0
            neck_col = (
                (np.abs(xx - chin_x) <= neck_half_w) & (yy >= neck_top_y) & (yy <= neck_bot_y)
            )
            collar_band = (
                ndimage.binary_dilation(owned, structure=_disk(r_collar))
                & (yy >= neck_top_y)
                & (np.abs(xx - shoulder_cx) <= 0.65 * shoulder_w)
            )
            neck_fill = (neck_col | collar_band) & head_cluster & above
            if np.any(neck_fill):
                neck_donor = _clean_donor(owned, opaque, head_cluster | arms_mask, 1)
                filled = _fill_region(image_rgb, neck_donor, neck_fill, sigma=1.0, iterations=6)
                layer[neck_fill, :3] = filled
                layer[neck_fill, 3] = 255

            # 2) Torso fabric under moving arms (no skin leak, no duplicated hands)
            r_arm_body = max(3, round(0.18 * shoulder_w))
            r_shoulder = max(5, round(0.32 * shoulder_w))
            body_rows = np.nonzero(np.any(owned, axis=1))[0]
            body_y0 = int(body_rows[0])
            body_y1 = int(body_rows[-1])
            enclosed = _torso_enclosed_mask(owned)
            near_torso = (
                ndimage.binary_dilation(owned, structure=_disk(r_arm_body))
                & (yy >= max(0, round(min(body_y0, shoulder_y) - 0.5 * r_arm_body)))
                & (yy <= body_y1)
            )
            shoulder_band = (
                ndimage.binary_dilation(owned, structure=_disk(r_shoulder))
                & (yy >= shoulder_y - 0.18 * shoulder_w)
                & (yy <= shoulder_y + 0.45 * shoulder_w)
                & (np.abs(xx - shoulder_cx) <= 0.62 * shoulder_w)
            )
            arm_fill = (enclosed | near_torso | shoulder_band) & arms_mask & above & ~neck_fill
            if np.any(arm_fill):
                fabric_donor = _clean_donor(owned, opaque, arms_mask | head_cluster, 1)
                if skin_rgb is not None and np.any(fabric_donor):
                    body_med = np.median(image_rgb[fabric_donor].astype(np.float32), axis=0)
                    if float(np.linalg.norm(skin_rgb - body_med)) > 20.0:
                        dist_skin = np.linalg.norm(
                            image_rgb.astype(np.float32) - skin_rgb[None, None, :],
                            axis=2,
                        )
                        neck_zone = (yy <= shoulder_y + 0.12 * shoulder_w) & (
                            np.abs(xx - chin_x) <= 0.30 * shoulder_w
                        )
                        filtered = (
                            fabric_donor & (dist_skin > max(28.0, 0.85 * skin_tol)) & ~neck_zone
                        )
                        if int(np.sum(filtered)) >= max(8, int(0.10 * int(np.sum(fabric_donor)))):
                            fabric_donor = filtered
                filled = _fill_region(image_rgb, fabric_donor, arm_fill, sigma=1.0, iterations=6)
                layer[arm_fill, :3] = filled
                layer[arm_fill, 3] = 255

        elif role == "hair":
            r_hair = max(5, round(0.16 * head_w))
            side_pad = max(2.0, 0.08 * head_w)
            if name.endswith("_l"):
                side_mask = xx <= (chin_x + side_pad)
            elif name.endswith("_r"):
                side_mask = xx >= (chin_x - side_pad)
            else:
                side_mask = np.ones((h, w), dtype=bool)
            hair_occluders = above & ~feet_mask
            hair_fill = (
                ndimage.binary_dilation(owned, structure=_disk(r_hair)) & hair_occluders & side_mask
            )
            if np.any(hair_fill):
                hair_donor = _clean_donor(owned, opaque, hair_occluders, 1)
                filled = _fill_region(image_rgb, hair_donor, hair_fill, sigma=1.0, iterations=5)
                layer[hair_fill, :3] = filled
                layer[hair_fill, 3] = 255

        elif role == "foot":
            f_ys, f_xs = np.nonzero(owned)
            foot_h = max(4, int(f_ys.max()) - int(f_ys.min()) + 1)
            foot_w = max(4, int(f_xs.max()) - int(f_xs.min()) + 1)
            ext_up = max(6, min(round(0.16 * char_h), round(0.9 * foot_h)))
            ext_side = max(2, min(5, round(0.18 * foot_w)))
            up_support = _upward_foot_support(owned, ext_up=ext_up, ext_side=ext_side)
            if name.endswith("_l"):
                side_mask = xx <= foot_mid_x
            elif name.endswith("_r"):
                side_mask = xx >= foot_mid_x
            else:
                side_mask = np.ones((h, w), dtype=bool)
            foot_fill = up_support & side_mask & above
            if np.any(foot_fill):
                foot_donor = _clean_donor(owned, opaque, above, 1)
                filled = _fill_region(image_rgb, foot_donor, foot_fill, sigma=0.8, iterations=4)
                layer[foot_fill, :3] = filled
                layer[foot_fill, 3] = 255

        else:
            r_small = max(3, round(0.06 * head_w))
            small_fill = ndimage.binary_dilation(owned, structure=_disk(r_small)) & above
            if np.any(small_fill):
                small_donor = _clean_donor(owned, opaque, above, 1)
                filled = _fill_region(image_rgb, small_donor, small_fill, sigma=0.8, iterations=4)
                layer[small_fill, :3] = filled
                layer[small_fill, 3] = 255

        layers[name] = layer

    return layers


def composite(layers: Mapping[str, np.ndarray]) -> np.ndarray:
    if not layers:
        raise ValueError("layers must not be empty")

    first = np.asarray(next(iter(layers.values())), dtype=np.uint8)
    if first.ndim != 3 or first.shape[2] != 4:
        raise ValueError("each layer must have shape (H, W, 4)")
    out = np.zeros(first.shape, dtype=np.uint8)

    for raw in layers.values():
        src = np.asarray(raw, dtype=np.uint8)
        src_a = src[:, :, 3]
        opaque = src_a == 255
        if np.any(opaque):
            out[opaque] = src[opaque]

        semi = (src_a > 0) & (src_a < 255)
        if np.any(semi):
            empty_dst = semi & (out[:, :, 3] == 0)
            if np.any(empty_dst):
                out[empty_dst] = src[empty_dst]

            blend = semi & (out[:, :, 3] > 0)
            if np.any(blend):
                sa = src[blend, 3].astype(np.float64) / 255.0
                da = out[blend, 3].astype(np.float64) / 255.0
                inv_sa = 1.0 - sa
                oa = sa + da * inv_sa
                sr = src[blend, :3].astype(np.float64)
                dr = out[blend, :3].astype(np.float64)
                rgb = (sr * sa[:, None] + dr * (da * inv_sa)[:, None]) / np.maximum(
                    oa[:, None], 1e-12
                )
                out[blend, :3] = np.clip(np.rint(rgb), 0.0, 255.0).astype(np.uint8)
                out[blend, 3] = np.clip(np.rint(oa * 255.0), 0.0, 255.0).astype(np.uint8)

    return out
