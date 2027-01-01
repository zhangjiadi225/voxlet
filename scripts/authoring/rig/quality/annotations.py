from __future__ import annotations

import re
from typing import Any

import numpy as np
from scipy import ndimage

from .edges import _validate_inputs as _validate_edge_inputs
from .edges import edge_reviews

VISIBLE_ALPHA = 16
MIN_MEANINGFUL_PIXELS = 4
MIN_SIGNIFICANT_FRAGMENT_PIXELS = 4
MIN_DETACHED_FRAGMENTS_FOR_REVIEW = 3
MAX_LANDMARKS = 4096
MAX_LANDMARK_FINDINGS = 20
_CONN8 = np.ones((3, 3), dtype=np.int8)
_SHA256_RE = re.compile(r"^[0-9a-fA-F]{64}$")
_LANDMARK_KEYS = frozenset({"version", "asset", "points"})
_POINT_KEYS = frozenset({"xy", "part"})


def _is_strict_int(value: Any) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def _is_int_pair(value: Any) -> bool:
    return isinstance(value, (list, tuple)) and len(value) == 2 and all(_is_strict_int(v) for v in value)


def _require(cond: bool, message: str) -> None:
    if not cond:
        raise ValueError(message)


def _add_finding(
    findings: list[dict[str, Any]],
    severity: str,
    code: str,
    message: str,
    hint: str,
    *,
    part: str | None = None,
    xy: list[int] | None = None,
    **extra: Any,
) -> None:
    item: dict[str, Any] = {"severity": severity, "code": code, "message": message, "hint": hint}
    if part:
        item["part"] = part
    if xy is not None:
        item["xy"] = xy
    item.update(extra)
    findings.append(item)


def _first_xy(mask: np.ndarray, x0: int = 0, y0: int = 0) -> list[int]:
    y, x = divmod(int(mask.argmax()), mask.shape[1])
    return [int(x0 + x), int(y0 + y)]


def _part_stat(
    part: str,
    pixels: int = 0,
    visible_pixels: int = 0,
    max_alpha: int = 0,
    components: int = 0,
    bbox: list[int] | None = None,
) -> dict[str, Any]:
    return {
        "part": part,
        "pixels": pixels,
        "visible_pixels": visible_pixels,
        "max_alpha": max_alpha,
        "components": components,
        "bbox": bbox,
    }


def _validate_landmarks(
    landmarks: Any,
    expected_asset: str,
    part_set: set[str],
    width: int,
    height: int,
) -> list[tuple[int, int, str]]:
    _require(isinstance(landmarks, dict), "landmarks must be a JSON object")
    keys = set(landmarks.keys())
    _require(
        keys == _LANDMARK_KEYS,
        f"landmarks keys mismatch (missing={sorted(_LANDMARK_KEYS - keys)}, unknown={sorted(keys - _LANDMARK_KEYS)})",
    )
    _require(
        _is_strict_int(landmarks["version"]) and landmarks["version"] == 1,
        "landmarks.version must be integer 1",
    )
    asset = landmarks["asset"]
    _require(
        isinstance(asset, str) and _SHA256_RE.fullmatch(asset) is not None,
        "landmarks.asset must be a 64-character ASCII hexadecimal SHA-256 digest",
    )
    _require(
        asset.lower() == expected_asset.lower(),
        f"landmarks.asset {asset!r} does not match rig asset {expected_asset!r}",
    )
    points = landmarks["points"]
    _require(isinstance(points, list) and bool(points), "landmarks.points must be a non-empty list")
    _require(len(points) <= MAX_LANDMARKS, f"landmarks.points exceeds limit of {MAX_LANDMARKS}")
    validated: list[tuple[int, int, str]] = []
    seen: dict[tuple[int, int], str] = {}
    for idx, entry in enumerate(points):
        _require(
            isinstance(entry, dict) and set(entry.keys()) == _POINT_KEYS,
            f"landmarks.points[{idx}] must contain exactly 'xy' and 'part'",
        )
        xy = entry["xy"]
        _require(_is_int_pair(xy), f"landmarks.points[{idx}].xy must be a 2-element integer pair")
        x, y = int(xy[0]), int(xy[1])
        _require(
            0 <= x < width and 0 <= y < height,
            f"landmarks.points[{idx}].xy ({x}, {y}) is out of bounds {width}x{height}",
        )
        part = entry["part"]
        _require(
            isinstance(part, str) and bool(part) and part in part_set,
            f"landmarks.points[{idx}].part {part!r} is not a declared foreground part",
        )
        if (x, y) in seen:
            prev = seen[(x, y)]
            raise ValueError(
                f"conflicting duplicate landmark at ({x}, {y}): {prev!r} vs {part!r}"
                if prev != part
                else f"duplicate landmark at ({x}, {y}) for part {part!r}"
            )
        seen[(x, y)] = part
        validated.append((x, y, part))
    return validated


def analyze_annotations(
    spec: dict[str, Any],
    rgba: np.ndarray,
    owners: np.ndarray,
    landmarks: dict[str, Any] | None = None,
) -> dict[str, Any]:
    _require(isinstance(spec, dict), "spec must be a dict")
    expected_asset = spec.get("asset")
    _require(
        isinstance(expected_asset, str) and bool(expected_asset), "spec.asset must be a non-empty string"
    )
    rgba_arr, owners_arr, parts = _validate_edge_inputs(rgba, owners, spec.get("parts"))
    height, width = int(owners_arr.shape[0]), int(owners_arr.shape[1])
    _require(width > 0 and height > 0, "rgba and owners must be non-empty")
    size = spec.get("size")
    _require(
        _is_int_pair(size) and (int(size[0]), int(size[1])) == (width, height),
        f"spec.size {size!r} does not match image dimensions {[width, height]}",
    )
    _require(
        bool(parts) and parts[0] == "", "spec.parts must start with an empty string for unowned background"
    )
    foreground_parts = parts[1:]
    _require(all(foreground_parts), "spec.parts foreground ids must be non-empty strings")
    foreground_part_set = set(foreground_parts)
    _require(len(foreground_part_set) == len(foreground_parts), "spec.parts contains duplicate part ids")

    part_count = len(foreground_parts)
    alpha = rgba_arr[:, :, 3]
    visible = alpha >= VISIBLE_ALPHA
    unowned = owners_arr == 0
    nonzero_alpha = alpha > 0
    findings: list[dict[str, Any]] = []

    unowned_visible = unowned & visible
    unowned_visible_count = int(np.count_nonzero(unowned_visible))
    if unowned_visible_count:
        _add_finding(
            findings,
            "error",
            "alpha.unowned_visible",
            f"{unowned_visible_count} visible pixels (alpha >= {VISIBLE_ALPHA}) have no part owner.",
            "Assign visible foreground pixels to their corresponding part in the owner mask.",
            xy=_first_xy(unowned_visible),
            pixels=unowned_visible_count,
        )

    unowned_low_alpha = unowned & nonzero_alpha
    unowned_low_alpha[visible] = False
    unowned_low_alpha_count = int(np.count_nonzero(unowned_low_alpha))
    if unowned_low_alpha_count:
        unowned_low_alpha_max = int(alpha[unowned_low_alpha].max())
        _add_finding(
            findings,
            "error",
            "alpha.unowned_low_alpha",
            f"{unowned_low_alpha_count} non-transparent pixels (0 < alpha < {VISIBLE_ALPHA}, max_alpha={unowned_low_alpha_max}) have no part owner.",
            "Assign all alpha > 0 pixels to a part so ownership matches alpha > 0.",
            xy=_first_xy(unowned_low_alpha),
            pixels=unowned_low_alpha_count,
            max_alpha=unowned_low_alpha_max,
            visible_alpha_threshold=VISIBLE_ALPHA,
        )

    owned_transparent = ~unowned
    owned_transparent[nonzero_alpha] = False
    owned_transparent_count = int(np.count_nonzero(owned_transparent))
    if owned_transparent_count:
        first_x, first_y = _first_xy(owned_transparent)
        _add_finding(
            findings,
            "error",
            "alpha.owned_transparent",
            f"{owned_transparent_count} fully transparent pixels (alpha == 0) are still assigned to a part.",
            "Clear part ownership on alpha == 0 pixels so ownership matches alpha > 0.",
            part=parts[int(owners_arr[first_y, first_x])],
            xy=[first_x, first_y],
            pixels=owned_transparent_count,
        )

    part_slices = ndimage.find_objects(owners_arr, max_label=part_count) if part_count else []
    part_stats: list[dict[str, Any]] = []
    empty_parts = 0
    low_alpha_parts = 0
    fragmented_parts = 0
    for part_idx in range(1, part_count + 1):
        part_id = parts[part_idx]
        part_slice = part_slices[part_idx - 1]
        if part_slice is None:
            empty_parts += 1
            part_stats.append(_part_stat(part_id))
            _add_finding(
                findings,
                "error",
                "part.empty",
                f"Declared part {part_id!r} owns 0 pixels.",
                f"Paint pixels for part {part_id!r} in the owner mask or remove the unused part.",
                part=part_id,
            )
            continue

        y_slice, x_slice = part_slice
        part_mask = owners_arr[y_slice, x_slice] == part_idx
        sub_alpha = alpha[y_slice, x_slice]
        part_alpha = sub_alpha[part_mask]
        pixel_count = int(part_alpha.size)
        max_alpha = int(part_alpha.max())
        visible_count = int(np.count_nonzero(part_alpha >= VISIBLE_ALPHA))
        bbox = [
            int(x_slice.start),
            int(y_slice.start),
            int(x_slice.stop - x_slice.start),
            int(y_slice.stop - y_slice.start),
        ]

        if max_alpha == 0:
            empty_parts += 1
            part_stats.append(_part_stat(part_id, pixel_count, bbox=bbox))
            _add_finding(
                findings,
                "error",
                "part.transparent_only",
                f"Part {part_id!r} owns {pixel_count} pixels, all with alpha == 0 (max_alpha=0).",
                f"Remove transparent-only ownership for part {part_id!r} or assign it to alpha > 0 artwork.",
                part=part_id,
                xy=_first_xy(part_mask, x_slice.start, y_slice.start),
                pixels=pixel_count,
                max_alpha=0,
            )
        elif visible_count == 0:
            low_alpha_parts += 1
            part_stats.append(_part_stat(part_id, pixel_count, max_alpha=max_alpha, bbox=bbox))
            _add_finding(
                findings,
                "review",
                "part.low_alpha_only",
                f"Part {part_id!r} owns {pixel_count} pixels with max_alpha={max_alpha}, all below visible alpha threshold {VISIBLE_ALPHA}.",
                f"Review whether part {part_id!r} intentionally collects low-alpha anti-aliased pixels (1..{VISIBLE_ALPHA - 1}) or should be merged/removed.",
                part=part_id,
                xy=_first_xy(part_mask & (sub_alpha > 0), x_slice.start, y_slice.start),
                pixels=pixel_count,
                nonzero_alpha_pixels=int(np.count_nonzero(part_alpha)),
                max_alpha=max_alpha,
                visible_alpha_threshold=VISIBLE_ALPHA,
            )
        else:
            part_visible_mask = part_mask & visible[y_slice, x_slice]
            labeled, component_count = ndimage.label(part_visible_mask, structure=_CONN8)
            part_stats.append(
                _part_stat(part_id, pixel_count, visible_count, max_alpha, int(component_count), bbox)
            )
            if visible_count < MIN_MEANINGFUL_PIXELS:
                _add_finding(
                    findings,
                    "review",
                    "part.tiny_region",
                    f"Part {part_id!r} has only {visible_count} visible pixels.",
                    f"Verify whether part {part_id!r} is intentional or stray mask residue.",
                    part=part_id,
                    xy=_first_xy(part_visible_mask, x_slice.start, y_slice.start),
                    visible_pixels=visible_count,
                )
            if component_count > 1:
                component_counts = np.bincount(labeled.ravel())[1:]
                main_component_idx = int(np.argmax(component_counts))
                main_pixels = int(component_counts[main_component_idx])
                component_counts[main_component_idx] = 0
                largest_fragment_idx = int(np.argmax(component_counts))
                detached_count = int(component_count - 1)
                largest_fragment_pixels = int(component_counts[largest_fragment_idx])
                detached_pixels = visible_count - main_pixels
                if (
                    detached_pixels >= MIN_SIGNIFICANT_FRAGMENT_PIXELS
                    or detached_count >= MIN_DETACHED_FRAGMENTS_FOR_REVIEW
                ):
                    fragmented_parts += 1
                    _add_finding(
                        findings,
                        "review",
                        "part.detached_fragments",
                        f"Part {part_id!r} splits into {component_count} detached visible regions ({detached_count} detached, {detached_pixels}px total, largest {largest_fragment_pixels}px).",
                        f"Inspect the detached fragment of {part_id!r} and merge or reassign stray islands.",
                        part=part_id,
                        xy=_first_xy(labeled == (largest_fragment_idx + 1), x_slice.start, y_slice.start),
                        components=int(component_count),
                        detached_fragments=detached_count,
                        main_pixels=main_pixels,
                        largest_fragment_pixels=largest_fragment_pixels,
                        detached_pixels=detached_pixels,
                    )

    findings.extend(edge_reviews(rgba_arr, owners_arr, parts))
    checked = 0
    matched = 0
    mismatches = 0
    if landmarks is not None:
        points = _validate_landmarks(landmarks, expected_asset, foreground_part_set, width, height)
        checked = len(points)
        for x, y, expected_part in points:
            actual_part = parts[int(owners_arr[y, x])]
            if actual_part == expected_part:
                matched += 1
                continue
            mismatches += 1
            if mismatches <= MAX_LANDMARK_FINDINGS:
                actual_label = actual_part or "<unowned>"
                _add_finding(
                    findings,
                    "error",
                    "landmark.owner_mismatch",
                    f"Landmark at ({x}, {y}) expected part {expected_part!r}, got {actual_label!r}.",
                    f"Reassign ({x}, {y}) and its region from {actual_label!r} to {expected_part!r}.",
                    part=expected_part,
                    xy=[x, y],
                    expected_part=expected_part,
                    actual_part=actual_part,
                )
        if mismatches > MAX_LANDMARK_FINDINGS:
            _add_finding(
                findings,
                "error",
                "landmark.owner_mismatch_summary",
                f"{mismatches} of {checked} landmarks mismatched expected parts (showing first {MAX_LANDMARK_FINDINGS}).",
                "Fix the part owner mask and re-run landmark verification.",
                total_mismatches=mismatches,
                shown=MAX_LANDMARK_FINDINGS,
                checked=checked,
            )

    return {
        "parts": part_count,
        "landmarks": {"checked": checked, "matched": matched},
        "summary": {
            "visible_pixels": int(np.count_nonzero(visible)),
            "unowned_visible_pixels": unowned_visible_count,
            "unowned_low_alpha_pixels": unowned_low_alpha_count,
            "owned_transparent_pixels": owned_transparent_count,
            "empty_parts": empty_parts,
            "low_alpha_parts": low_alpha_parts,
            "fragmented_parts": fragmented_parts,
            "errors": sum(1 for f in findings if f.get("severity") == "error"),
            "reviews": sum(1 for f in findings if f.get("severity") == "review"),
        },
        "part_stats": part_stats,
        "findings": findings,
    }
