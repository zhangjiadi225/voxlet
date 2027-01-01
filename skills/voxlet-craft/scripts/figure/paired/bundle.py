"""Paired 2D-layered and 3D-particle figure reconstruction bundle pipeline."""

from __future__ import annotations

import argparse
import hashlib
import io
import json
import re
import sys
from collections.abc import Sequence
from pathlib import Path
from typing import Any

import numpy as np
from PIL import Image

REQUIRED_PARTS: tuple[str, ...] = (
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

MIN_IMAGE_DIM = 8
MAX_IMAGE_DIM = 4096


def _sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _sanitize_entity_id(raw: str) -> str:
    cleaned = re.sub(r"[^a-zA-Z0-9_-]+", "_", raw).strip("_-").lower()
    return cleaned or "figure"


def _to_jsonable(obj: Any) -> Any:
    if isinstance(obj, np.ndarray):
        return _to_jsonable(obj.tolist())
    if isinstance(obj, np.bool_):
        return bool(obj)
    if isinstance(obj, np.integer):
        return int(obj)
    if isinstance(obj, np.floating):
        val = float(obj)
        if not np.isfinite(val):
            raise ValueError(f"Non-finite float cannot be serialized to JSON: {val}")
        return val
    if isinstance(obj, float):
        if not np.isfinite(obj):
            raise ValueError(f"Non-finite float cannot be serialized to JSON: {obj}")
        return obj
    if isinstance(obj, Path):
        return str(obj)
    if isinstance(obj, dict):
        return {str(k): _to_jsonable(v) for k, v in obj.items()}
    if isinstance(obj, (list, tuple)):
        return [_to_jsonable(v) for v in obj]
    return obj


def _write_json(path: Path, data: Any, *, compact: bool = False) -> None:
    if compact:
        payload = json.dumps(
            _to_jsonable(data),
            separators=(",", ":"),
            ensure_ascii=False,
            allow_nan=False,
        )
    else:
        payload = json.dumps(
            _to_jsonable(data),
            indent=2,
            ensure_ascii=False,
            allow_nan=False,
        )
    path.write_text(payload + "\n", encoding="utf-8")


def _check_fresh_out_dir(out_dir: Path) -> None:
    if not out_dir.exists():
        return
    if not out_dir.is_dir():
        raise FileExistsError(f"Output path exists and is not a directory: {out_dir}")
    if any(out_dir.iterdir()):
        raise FileExistsError(f"Output directory already exists and is not empty: {out_dir}")


def load_image(path: str | Path) -> tuple[np.ndarray, bytes, bool]:
    """Load and validate an RGBA sprite image."""
    img_path = Path(path)
    if not img_path.is_file():
        raise FileNotFoundError(f"Input image not found: {img_path}")
    raw_bytes = img_path.read_bytes()
    if not raw_bytes:
        raise ValueError(f"Input image file is empty: {img_path}")

    with Image.open(io.BytesIO(raw_bytes)) as opened:
        width, height = int(opened.size[0]), int(opened.size[1])
        if (
            width < MIN_IMAGE_DIM
            or height < MIN_IMAGE_DIM
            or width > MAX_IMAGE_DIM
            or height > MAX_IMAGE_DIM
        ):
            raise ValueError(
                f"Image dimensions {width}x{height} out of bounds "
                f"[{MIN_IMAGE_DIM}, {MAX_IMAGE_DIM}]"
            )
        is_raw_rgba_png = opened.format == "PNG" and opened.mode == "RGBA"
        rgba = opened.convert("RGBA")
        image = np.asarray(rgba, dtype=np.uint8).copy()

    if image.ndim != 3 or image.shape[2] != 4:
        raise ValueError(f"Expected HxWx4 RGBA image, got shape {image.shape}")
    if not np.any(image[:, :, 3] > 0):
        raise ValueError(f"Input image contains no opaque pixels: {img_path}")
    return image, raw_bytes, is_raw_rgba_png


def load_guide(path: str | Path) -> tuple[dict[str, Any], bytes]:
    """Load and validate a data-only JSON guide file."""
    guide_path = Path(path)
    if not guide_path.is_file():
        raise FileNotFoundError(f"Guide file not found: {guide_path}")
    raw_bytes = guide_path.read_bytes()
    parsed = json.loads(raw_bytes.decode("utf-8"))
    if not isinstance(parsed, dict):
        raise TypeError(f"Guide JSON must be an object, got {type(parsed).__name__}")
    return parsed, raw_bytes


def _pack_particles(
    cloud: dict[str, dict[str, np.ndarray]],
) -> dict[str, np.ndarray]:
    packed: dict[str, np.ndarray] = {}
    for part, entry in cloud.items():
        if not isinstance(entry, dict):
            raise TypeError(f"Cloud entry for '{part}' must be a dict")
        for field in ("xyz", "normal", "rgb", "uv"):
            if field not in entry:
                raise ValueError(f"Cloud entry for '{part}' missing '{field}'")

        xyz = np.asarray(entry["xyz"], dtype=np.float32).reshape(-1, 3)
        normal = np.asarray(entry["normal"], dtype=np.float32).reshape(-1, 3)
        rgb = np.asarray(entry["rgb"], dtype=np.uint8).reshape(-1, 3)
        uv = np.asarray(entry["uv"], dtype=np.int32).reshape(-1, 2)

        count = xyz.shape[0]
        if not (normal.shape[0] == rgb.shape[0] == uv.shape[0] == count):
            raise ValueError(f"Mismatched particle array lengths for part '{part}'")
        if not np.all(np.isfinite(xyz)) or not np.all(np.isfinite(normal)):
            raise ValueError(f"Non-finite xyz/normal values in part '{part}'")

        packed[f"{part}_xyz"] = xyz
        packed[f"{part}_rgb"] = rgb
        packed[f"{part}_normal"] = normal
        packed[f"{part}_uv"] = uv
    return packed


def save(
    directory: str | Path,
    image: np.ndarray,
    g: dict[str, Any],
    masks: dict[str, np.ndarray],
    layers: dict[str, np.ndarray],
    cloud: dict[str, dict[str, np.ndarray]],
    clips: dict[str, Any],
    *,
    guide: dict[str, Any] | None = None,
    fit_info: dict[str, Any] | None = None,
    entity: dict[str, Any] | None = None,
    score: dict[str, Any] | None = None,
    raw_png_bytes: bytes | None = None,
    raw_guide_bytes: bytes | None = None,
) -> list[str]:
    """Write a complete project bundle into a fresh output directory."""
    out_dir = Path(directory)
    _check_fresh_out_dir(out_dir)

    packed_masks = {str(k): np.asarray(v, dtype=np.bool_) for k, v in masks.items()}
    packed_layers = {str(k): np.asarray(v, dtype=np.uint8) for k, v in layers.items()}
    packed_particles = _pack_particles(cloud)

    out_dir.mkdir(parents=True, exist_ok=True)
    written: list[str] = []

    front_file = out_dir / "front.png"
    if raw_png_bytes is not None:
        front_file.write_bytes(raw_png_bytes)
    else:
        Image.fromarray(np.asarray(image, dtype=np.uint8)).save(front_file, format="PNG")
    written.append("front.png")

    if guide is not None:
        guide_file = out_dir / "guide.json"
        if raw_guide_bytes is not None:
            guide_file.write_bytes(raw_guide_bytes)
        else:
            _write_json(guide_file, guide)
        written.append("guide.json")

    _write_json(out_dir / "model.json", g)
    written.append("model.json")

    _write_json(out_dir / "clips.json", clips)
    written.append("clips.json")

    np.savez_compressed(out_dir / "masks.npz", **packed_masks)
    written.append("masks.npz")

    np.savez_compressed(out_dir / "layers.npz", **packed_layers)
    written.append("layers.npz")

    np.savez_compressed(out_dir / "particles.npz", **packed_particles)
    written.append("particles.npz")

    if fit_info is not None:
        _write_json(out_dir / "fit.json", fit_info)
        written.append("fit.json")

    if entity is not None:
        _write_json(out_dir / "entity.json", entity, compact=True)
        written.append("entity.json")

    if score is not None:
        _write_json(out_dir / "score.json", score)
        written.append("score.json")

    return written


def load(
    directory: str | Path,
) -> tuple[
    np.ndarray,
    dict[str, Any],
    dict[str, np.ndarray],
    dict[str, np.ndarray],
    dict[str, dict[str, np.ndarray]],
    dict[str, Any],
]:
    """Load (image, g, masks, layers, cloud, clips) from a bundle directory."""
    bundle_dir = Path(directory)
    if not bundle_dir.is_dir():
        raise FileNotFoundError(f"Bundle directory not found: {bundle_dir}")

    required_files = (
        "front.png",
        "model.json",
        "clips.json",
        "masks.npz",
        "layers.npz",
        "particles.npz",
    )
    for name in required_files:
        if not (bundle_dir / name).is_file():
            raise FileNotFoundError(f"Missing bundle file '{name}' in {bundle_dir}")

    with Image.open(bundle_dir / "front.png") as opened:
        image = np.asarray(opened.convert("RGBA"), dtype=np.uint8).copy()

    g = json.loads((bundle_dir / "model.json").read_text(encoding="utf-8"))
    clips = json.loads((bundle_dir / "clips.json").read_text(encoding="utf-8"))

    part_order: list[str] = []
    if isinstance(g, dict) and isinstance(g.get("parts"), dict):
        part_order = [str(k) for k in g["parts"]]

    masks: dict[str, np.ndarray] = {}
    with np.load(bundle_dir / "masks.npz", allow_pickle=False) as mask_npz:
        keys = list(dict.fromkeys([*part_order, *mask_npz.files]))
        for key in keys:
            if key in mask_npz.files:
                masks[key] = np.asarray(mask_npz[key], dtype=np.bool_)

    layers: dict[str, np.ndarray] = {}
    with np.load(bundle_dir / "layers.npz", allow_pickle=False) as layer_npz:
        keys = list(dict.fromkeys([*part_order, *layer_npz.files]))
        for key in keys:
            if key in layer_npz.files:
                layers[key] = np.asarray(layer_npz[key], dtype=np.uint8)

    cloud: dict[str, dict[str, np.ndarray]] = {}
    with np.load(bundle_dir / "particles.npz", allow_pickle=False) as part_npz:
        npz_files = set(part_npz.files)
        discovered = [k[:-4] for k in part_npz.files if k.endswith("_xyz")]
        cloud_parts = list(dict.fromkeys([*part_order, *discovered]))
        for part in cloud_parts:
            xyz_key = f"{part}_xyz"
            if xyz_key not in npz_files:
                continue
            cloud[part] = {
                "xyz": np.asarray(part_npz[xyz_key], dtype=np.float32).reshape(-1, 3),
                "normal": np.asarray(part_npz[f"{part}_normal"], dtype=np.float32).reshape(-1, 3),
                "rgb": np.asarray(part_npz[f"{part}_rgb"], dtype=np.uint8).reshape(-1, 3),
                "uv": np.asarray(part_npz[f"{part}_uv"], dtype=np.int32).reshape(-1, 2),
            }

    return image, g, masks, layers, cloud, clips


def _count_points(cloud: dict[str, dict[str, np.ndarray]]) -> tuple[int, int, int]:
    total = 0
    observed = 0
    for entry in cloud.values():
        uv = np.asarray(entry["uv"], dtype=np.int32).reshape(-1, 2)
        n = int(uv.shape[0])
        obs = int(np.count_nonzero((uv[:, 0] >= 0) & (uv[:, 1] >= 0)))
        total += n
        observed += obs
    return total, observed, total - observed


def build(
    front_path: str | Path,
    out_dir: str | Path,
    *,
    guide_path: str | Path | None = None,
    entity_id: str | None = None,
    license_text: str = "",
    credit_text: str = "",
    no_fit: bool = False,
    geometry_only: bool = False,
) -> dict[str, Any]:
    """Run the full paired reconstruction pipeline and write a bundle."""
    src_path = Path(front_path)
    out_path = Path(out_dir)
    _check_fresh_out_dir(out_path)

    image, raw_bytes, is_raw_rgba_png = load_image(src_path)
    source_sha256 = _sha256_bytes(raw_bytes)

    guide: dict[str, Any] | None = None
    guide_bytes: bytes | None = None
    guide_sha256: str | None = None
    if guide_path is not None:
        guide, guide_bytes = load_guide(guide_path)
        guide_sha256 = _sha256_bytes(guide_bytes)

    if entity_id is not None:
        resolved_entity_id = entity_id.strip()
        if not resolved_entity_id:
            raise ValueError("--entity-id must not be empty")
    else:
        resolved_entity_id = _sanitize_entity_id(src_path.stem)

    from . import backing as backing_mod
    from . import measure as measure_mod
    from . import motion as motion_mod
    from . import quality as quality_mod
    from . import segment as segment_mod

    g = measure_mod.measure(image, guide=guide)
    masks = segment_mod.segment(image, g)
    layers = backing_mod.underpaint(image, g, masks)

    if no_fit:
        from . import geometry as geometry_mod

        cloud = geometry_mod.solve(image, g, masks, layers)
        fit_method = "geometry.solve"
        history: Any = []
    else:
        from . import fit as fit_mod

        g, cloud, history = fit_mod.optimize(image, g, masks, layers)
        fit_method = "fit.optimize"

    g = dict(g)
    g["surface_depths"] = {
        name: float(pos[2])
        for name, (_part, pos) in quality_mod._anchor_rest_positions(g, cloud).items()
    }

    clips = motion_mod.clips(g)

    provenance: dict[str, Any] = {
        "source_sha256": source_sha256,
        "source_filename": src_path.name,
        "source_size": [int(image.shape[1]), int(image.shape[0])],
        "method": fit_method,
    }
    if guide_sha256 is not None:
        provenance["guide_sha256"] = guide_sha256

    g["provenance"] = provenance
    credit = credit_text.strip()
    if credit:
        g["credit"] = credit

    fit_info: dict[str, Any] = {
        "method": fit_method,
        "fitted": not no_fit,
        "source_sha256": source_sha256,
        "inferred": list(g.get("inferred", [])),
        "history": history,
    }
    if guide_sha256 is not None:
        fit_info["guide_sha256"] = guide_sha256

    entity: dict[str, Any] | None = None
    score: dict[str, Any] | None = None
    if not geometry_only:
        from . import native as native_mod

        entity = native_mod.build_entity(g, layers, cloud, clips, resolved_entity_id, license_text)
        score = quality_mod.assess(image, g, masks, layers, cloud, clips)

    written = save(
        out_path,
        image,
        g,
        masks,
        layers,
        cloud,
        clips,
        guide=guide,
        fit_info=fit_info,
        entity=entity,
        score=score,
        raw_png_bytes=raw_bytes if is_raw_rgba_png else None,
        raw_guide_bytes=guide_bytes,
    )

    total_pts, obs_pts, inf_pts = _count_points(cloud)
    summary: dict[str, Any] = {
        "out": str(out_path),
        "entity_id": resolved_entity_id,
        "size": [int(image.shape[1]), int(image.shape[0])],
        "bounds": g.get("bounds"),
        "source_sha256": source_sha256,
        "method": fit_method,
        "geometry_only": geometry_only,
        "parts": list(cloud.keys()),
        "points": total_pts,
        "observed_points": obs_pts,
        "inferred_points": inf_pts,
        "clips": list(clips.keys()),
        "files": written,
    }
    if score is not None:
        summary["score"] = score
    return summary


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="python -m paired",
        description=(
            "Reconstruct editable 2D layered and 3D particle shell figure "
            "bundles from a single frontal transparent PNG sprite."
        ),
    )
    parser.add_argument(
        "front",
        help="Path to the source frontal transparent RGBA PNG sprite.",
    )
    parser.add_argument(
        "--out",
        required=True,
        help="Fresh output directory for the generated project bundle.",
    )
    parser.add_argument(
        "--guide",
        default=None,
        help="Optional data-only JSON guide file.",
    )
    parser.add_argument(
        "--entity-id",
        default=None,
        help="Optional entity identifier for native export.",
    )
    parser.add_argument(
        "--license",
        dest="license_text",
        default="",
        help="Optional license text recorded in the exported entity.",
    )
    parser.add_argument(
        "--credit",
        dest="credit_text",
        default="",
        help="Optional credit text recorded in model.json for preview consumers.",
    )
    parser.add_argument(
        "--no-fit",
        action="store_true",
        help="Skip optimization and solve geometry directly via geometry.solve.",
    )
    parser.add_argument(
        "--geometry-only",
        action="store_true",
        help="Skip native entity export and quality assessment.",
    )
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    try:
        summary = build(
            args.front,
            args.out,
            guide_path=args.guide,
            entity_id=args.entity_id,
            license_text=args.license_text,
            credit_text=args.credit_text,
            no_fit=args.no_fit,
            geometry_only=args.geometry_only,
        )
    except (FileNotFoundError, FileExistsError, TypeError, ValueError, ImportError, OSError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1

    print(
        json.dumps(
            _to_jsonable(summary),
            separators=(",", ":"),
            ensure_ascii=False,
            allow_nan=False,
        )
    )
    return 0
