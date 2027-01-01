"""Recipe compiler entrypoint for `.vxrig` particle rigs."""

from __future__ import annotations

import json
import re
from pathlib import Path
from typing import Any, Callable

import numpy as np

from . import blink, blush, brow, cloth, codec, look, mouth, partition, pose, strand
from .params import f32_number, integer, keys

_MAX_RECIPE_BYTES = 16 * 1024 * 1024
_MAX_STEP = 8192
_MAX_CHANNELS = 4096
_MAX_SPRINGS = 4096
_MAX_TERMS_PER_SPRING = 1024
_WIND_SOURCE = "$wind"
_SHA256_RE = re.compile(r"^[0-9a-fA-F]{64}$")

_ROOT_REQUIRED = ("version", "size")
_ROOT_OPTIONAL = (
    "sha256",
    "expression_profile",
    "local",
    "step",
    "parts",
    "channels",
    "presets",
    "visemes",
    "springs",
    "components",
)
_SPRING_REQUIRED = ("channel", "omega", "zeta", "terms")
_TERM_REQUIRED = ("source", "order", "gain")
_TERM_OPTIONAL = ("absolute",)

_COMPONENTS: dict[str, Callable[[Any, dict[str, Any]], None]] = {
    "pose": pose.register,
    "strand": strand.register,
    "cloth": cloth.register,
    "look": look.register,
    "brow": brow.register,
    "blink": blink.register,
    "mouth": mouth.register,
    "blush": blush.register,
}


def _reject_duplicate_keys(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    obj: dict[str, Any] = {}
    for key, value in pairs:
        if key in obj:
            raise ValueError(f"duplicate JSON key '{key}'")
        obj[key] = value
    return obj


def _reject_non_finite(token: str) -> Any:
    raise ValueError(f"non-finite JSON constant '{token}' is not allowed")


def _load_recipe_json(path: Path) -> tuple[Path, dict[str, Any]]:
    recipe_path = Path(path)
    if not recipe_path.is_file():
        raise ValueError(f"recipe path is not a regular file: {recipe_path}")
    try:
        resolved = recipe_path.resolve(strict=True)
        with resolved.open("rb") as fh:
            raw = fh.read(_MAX_RECIPE_BYTES + 1)
    except OSError as exc:
        raise ValueError(f"failed to read recipe JSON '{recipe_path}': {exc}") from exc
    if len(raw) > _MAX_RECIPE_BYTES:
        raise ValueError(f"recipe JSON exceeds maximum size of {_MAX_RECIPE_BYTES} bytes")
    try:
        text = raw.decode("utf-8")
    except UnicodeDecodeError as exc:
        raise ValueError(f"recipe JSON is not valid UTF-8: {exc}") from exc
    try:
        doc = json.loads(text, object_pairs_hook=_reject_duplicate_keys, parse_constant=_reject_non_finite)
    except RecursionError as exc:
        raise ValueError("recipe JSON exceeds maximum nesting depth") from exc
    except json.JSONDecodeError as exc:
        raise ValueError(f"invalid recipe JSON: {exc}") from exc
    if not isinstance(doc, dict):
        raise ValueError("recipe root must be a JSON object")
    try:
        keys(doc, _ROOT_REQUIRED, _ROOT_OPTIONAL)
    except ValueError as exc:
        raise ValueError(f"recipe root: {exc}") from exc
    return resolved, doc


def _parse_channels(raw: Any) -> dict[str, list[float]]:
    if not isinstance(raw, dict):
        raise ValueError("channels must be an object")
    if len(raw) > _MAX_CHANNELS:
        raise ValueError(f"channels count {len(raw)} exceeds maximum {_MAX_CHANNELS}")
    out: dict[str, list[float]] = {}
    for name, bounds in raw.items():
        if not isinstance(name, str) or not name.strip():
            raise ValueError("channel name must be a non-empty string")
        if name == _WIND_SOURCE or name.startswith("$"):
            raise ValueError(f"channel name '{name}' uses reserved '$' prefix")
        if not isinstance(bounds, list) or len(bounds) != 2:
            raise ValueError(f"channel '{name}' range must be [min, max]")
        lo = f32_number(bounds[0], f"channels.{name}[0]")
        hi = f32_number(bounds[1], f"channels.{name}[1]")
        if lo >= hi:
            raise ValueError(f"channel '{name}' range [{lo}, {hi}] must satisfy min < max")
        if not (lo <= 0.0 <= hi):
            raise ValueError(f"channel '{name}' range [{lo}, {hi}] must include 0.0")
        out[name] = [lo, hi]
    return out


def _parse_value_map(kind: str, raw: Any, channels: dict[str, list[float]]) -> dict[str, dict[str, float]]:
    if not isinstance(raw, dict):
        raise ValueError(f"{kind}s must be an object")
    out: dict[str, dict[str, float]] = {}
    for name, entries in raw.items():
        if not isinstance(name, str) or not name.strip():
            raise ValueError(f"{kind} name must be a non-empty string")
        if not isinstance(entries, dict):
            raise ValueError(f"{kind} '{name}' must be an object")
        parsed: dict[str, float] = {}
        for ch, val in entries.items():
            if ch not in channels:
                raise ValueError(f"{kind} '{name}' references unknown channel '{ch}'")
            fval = f32_number(val, f"{kind}s.{name}.{ch}")
            lo, hi = channels[ch]
            if not (lo <= fval <= hi):
                raise ValueError(f"{kind} '{name}' channel '{ch}' value {fval} outside [{lo}, {hi}]")
            parsed[ch] = fval
        out[name] = parsed
    return out


def _parse_springs(raw: Any, channels: dict[str, list[float]]) -> list[dict[str, Any]]:
    if not isinstance(raw, list):
        raise ValueError("springs must be a list")
    if len(raw) > _MAX_SPRINGS:
        raise ValueError(f"springs count {len(raw)} exceeds maximum {_MAX_SPRINGS}")
    out: list[dict[str, Any]] = []
    spring_channels: set[str] = set()
    for idx, item in enumerate(raw):
        if not isinstance(item, dict):
            raise ValueError(f"springs[{idx}] must be an object")
        keys(item, _SPRING_REQUIRED)
        ch = item["channel"]
        if not isinstance(ch, str) or ch not in channels:
            raise ValueError(f"springs[{idx}] references unknown channel '{ch}'")
        if ch in spring_channels:
            raise ValueError(f"duplicate spring for channel '{ch}'")
        spring_channels.add(ch)

        omega = f32_number(item["omega"], f"springs[{idx}].omega")
        zeta = f32_number(item["zeta"], f"springs[{idx}].zeta")
        with np.errstate(over="ignore"):
            omega_f32 = np.float32(omega)
            zeta_f32 = np.float32(zeta)
            omega_sq_finite = bool(np.isfinite(omega_f32 * omega_f32))
            damp_finite = bool(np.isfinite(np.float32(2.0) * zeta_f32 * omega_f32))
        if omega <= 0.0 or not omega_sq_finite:
            raise ValueError(f"springs[{idx}] ('{ch}') omega must be finite and > 0")
        if zeta < 0.0 or not damp_finite:
            raise ValueError(f"springs[{idx}] ('{ch}') zeta must be finite and >= 0")

        terms_raw = item["terms"]
        if not isinstance(terms_raw, list):
            raise ValueError(f"springs[{idx}].terms must be a list")
        if len(terms_raw) > _MAX_TERMS_PER_SPRING:
            raise ValueError(
                f"springs[{idx}] ('{ch}') term count {len(terms_raw)} exceeds maximum {_MAX_TERMS_PER_SPRING}"
            )
        terms: list[dict[str, Any]] = []
        for t_idx, term in enumerate(terms_raw):
            if not isinstance(term, dict):
                raise ValueError(f"springs[{idx}].terms[{t_idx}] must be an object")
            keys(term, _TERM_REQUIRED, _TERM_OPTIONAL)
            source = term["source"]
            if not isinstance(source, str) or (source != _WIND_SOURCE and source not in channels):
                raise ValueError(f"springs[{idx}].terms[{t_idx}] references unknown source '{source}'")
            order = integer(term["order"], f"springs[{idx}].terms[{t_idx}].order", 0, 2)
            gain = f32_number(term["gain"], f"springs[{idx}].terms[{t_idx}].gain")
            absolute = term.get("absolute", False)
            if not isinstance(absolute, bool):
                raise ValueError(f"springs[{idx}].terms[{t_idx}].absolute must be a boolean")
            terms.append({"source": source, "order": order, "absolute": absolute, "gain": gain})
        out.append({"channel": ch, "omega": omega, "zeta": zeta, "terms": terms})

    for idx, spring in enumerate(out):
        for t_idx, term in enumerate(spring["terms"]):
            if term["source"] in spring_channels and term["order"] == 2:
                raise ValueError(
                    f"springs[{idx}] ('{spring['channel']}') term {t_idx} cannot use "
                    f"order 2 on spring channel '{term['source']}'"
                )
    return out


def _validate_used_channels(
    channels: dict[str, list[float]],
    fields: list[dict[str, Any]],
    overlays: list[dict[str, Any]],
    springs: list[dict[str, Any]],
) -> None:
    used = {
        axis["channel"]
        for entry in (*fields, *overlays)
        for axis in entry.get("axes", ())
        if isinstance(axis, dict) and isinstance(axis.get("channel"), str)
    }
    changed = True
    while changed:
        changed = False
        for spring in springs:
            if spring["channel"] in used:
                for term in spring["terms"]:
                    src = term["source"]
                    if src != _WIND_SOURCE and src not in used:
                        used.add(src)
                        changed = True
    unused = sorted(set(channels) - used)
    if unused:
        raise ValueError(f"unused channels with no active driver: {', '.join(unused)}")


_MAX_PROFILE_ERRORS = 16


def _validate_expression_profile(
    profile: Any,
    channels: dict[str, list[float]],
    presets: dict[str, dict[str, float]],
    visemes: dict[str, dict[str, float]],
    springs: list[dict[str, Any]],
) -> None:
    if __package__ and "." in __package__:
        from ..quality.portrait import PROFILE, check_portrait
    else:
        from quality.portrait import PROFILE, check_portrait

    if not isinstance(profile, str) or profile != PROFILE:
        raise ValueError(f"unsupported expression_profile {profile!r} (expected {PROFILE!r})")

    findings = check_portrait(
        {"channels": channels, "presets": presets, "visemes": visemes, "springs": springs}
    )
    errors = [item for item in findings if item.get("severity") == "error"]
    if not errors:
        return

    total = len(errors)
    shown = errors[:_MAX_PROFILE_ERRORS]
    lines = [
        f"expression_profile '{PROFILE}' failed with {total} error{'s' if total != 1 else ''}:",
        *(f"- [{item['code']}] {item['message']} (hint: {item['hint']})" for item in shown),
    ]
    omitted = total - len(shown)
    if omitted > 0:
        lines.append(f"... and {omitted} more error{'s' if omitted != 1 else ''} omitted")
    raise ValueError("\n".join(lines))


def compile_recipe(
    path: Path,
    assets_dir: Path,
    load_layers: Callable,
    used_paths: list[Path],
) -> tuple[str, int, int, list[str], bytes, bytes, dict[str, Any], bytes]:
    resolved_recipe, doc = _load_recipe_json(path)
    used_paths.append(resolved_recipe)

    if integer(doc["version"], "version") != 1:
        raise ValueError(f"unsupported recipe version {doc['version']} (expected 1)")

    size_raw = doc["size"]
    if not isinstance(size_raw, list) or len(size_raw) != 2:
        raise ValueError("size must be [width, height]")
    req_w = integer(size_raw[0], "size[0]", lo=1)
    req_h = integer(size_raw[1], "size[1]", lo=1)

    expected_sha: str | None = None
    if "sha256" in doc:
        raw_sha = doc["sha256"]
        if not isinstance(raw_sha, str) or _SHA256_RE.fullmatch(raw_sha) is None:
            raise ValueError("sha256 must be a 64-character hexadecimal string")
        expected_sha = raw_sha.lower()

    if "local" in doc:
        local_raw = doc["local"]
        if not isinstance(local_raw, list) or len(local_raw) != 4:
            raise ValueError("local must be [x, y, w, h]")
        lx = integer(local_raw[0], "local[0]", 0, req_w - 1)
        ly = integer(local_raw[1], "local[1]", 0, req_h - 1)
        lw = integer(local_raw[2], "local[2]", 1, req_w - lx)
        lh = integer(local_raw[3], "local[3]", 1, req_h - ly)
        local = [lx, ly, lw, lh]
    else:
        local = [0, 0, req_w, req_h]

    step = integer(doc.get("step", 3), "step", lo=1, hi=_MAX_STEP)
    channels = _parse_channels(doc.get("channels", {}))
    presets = _parse_value_map("preset", doc.get("presets", {}), channels)
    visemes = _parse_value_map("viseme", doc.get("visemes", {}), channels)
    springs = _parse_springs(doc.get("springs", []), channels)
    if "expression_profile" in doc:
        _validate_expression_profile(doc["expression_profile"], channels, presets, visemes, springs)

    components_raw = doc.get("components", [])
    if not isinstance(components_raw, list):
        raise ValueError("components must be a list")
    for idx, comp in enumerate(components_raw):
        if not isinstance(comp, dict):
            raise ValueError(f"components[{idx}] must be an object")
        comp_type = comp.get("type")
        if not isinstance(comp_type, str) or comp_type not in _COMPONENTS:
            raise ValueError(f"components[{idx}] has unknown type '{comp_type}'")

    if "parts" in doc:
        parts_spec = doc["parts"]
        if not isinstance(parts_spec, list) or not parts_spec:
            raise ValueError("parts must be a non-empty list when provided")
        asset, width, height, part_names, rgba_bytes, owners_bytes = partition.partition(
            assets_dir, parts_spec, [req_w, req_h], used_paths
        )
    else:
        asset, width, height, part_names, rgba_bytes, owners_bytes = load_layers(
            assets_dir, used_paths=used_paths
        )

    if width != req_w or height != req_h:
        raise ValueError(f"image size [{width}, {height}] does not match recipe size [{req_w}, {req_h}]")
    if expected_sha is not None and asset.lower() != expected_sha:
        raise ValueError(f"asset sha256 '{asset}' does not match recipe sha256 '{expected_sha}'")

    rgba = np.frombuffer(rgba_bytes, dtype=np.uint8).reshape(height, width, 4)
    rgba.setflags(write=False)
    owner = np.frombuffer(owners_bytes, dtype="<u2").reshape(height, width)
    owner.setflags(write=False)

    writer = codec.Writer(rgba, owner, part_names, channels, local, step)
    for idx, comp in enumerate(components_raw):
        comp_type = comp["type"]
        cfg = {k: v for k, v in comp.items() if k != "type"}
        try:
            _COMPONENTS[comp_type](writer, cfg)
        except (ValueError, OSError, OverflowError) as exc:
            raise ValueError(f"components[{idx}] ({comp_type}): {exc}") from exc

    _validate_used_channels(channels, writer.fields, writer.overlays, springs)

    spec: dict[str, Any] = {
        "asset": asset,
        "size": [width, height],
        "local": local,
        "step": step,
        "parts": part_names,
        "channels": channels,
        "fields": writer.fields,
        "overlays": writer.overlays,
        "presets": presets,
        "visemes": visemes,
        "springs": springs,
    }
    return asset, width, height, part_names, rgba_bytes, owners_bytes, spec, bytes(writer.payload)
