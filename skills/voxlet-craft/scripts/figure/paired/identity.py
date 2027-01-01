"""Native Voxlet identity table construction and guarded CLI persistence."""

from __future__ import annotations

import json
import os
import re
import subprocess
from collections.abc import Mapping
from pathlib import Path
from typing import Any

import numpy as np

PIXELS_REP = "front"
SURFACE_REP = "solid"
REST_ACTION = "__rest"
REST_BEAT = 0
INK_PATCH = "ink"

_HEX16_RE = re.compile(r"^[0-9a-f]{16}$")
_SAFE_NAME_RE = re.compile(r"[^A-Za-z0-9_.-]+")


def _require_nonempty_str(value: Any, label: str) -> str:
    if not isinstance(value, str) or not value.strip():
        raise ValueError(f"{label} must be a non-empty string")
    return value


def _safe_filename_token(name: str) -> str:
    token = _SAFE_NAME_RE.sub("_", name).strip("._")
    return token or "item"


def identity_tables(
    g: Mapping[str, Any],
    masks: Mapping[str, np.ndarray],
    cloud: Mapping[str, Mapping[str, Any]],
    entity_id: str,
    revision: str,
) -> dict[str, dict[str, Any]]:
    """Build one explicit-group native identity Table per part at __rest beat 0."""
    entity_id = _require_nonempty_str(entity_id, "entity_id")
    revision = _require_nonempty_str(revision, "revision")

    size = g.get("size")
    if not isinstance(size, (list, tuple)) or len(size) != 2:
        raise ValueError("g['size'] must be a [width, height] pair")
    width, height = size
    if (
        isinstance(width, bool)
        or isinstance(height, bool)
        or not isinstance(width, (int, np.integer))
        or not isinstance(height, (int, np.integer))
        or width <= 0
        or height <= 0
        or width > 65535
        or height > 65535
    ):
        raise ValueError(f"g['size'] must be positive u16 dimensions, got {size!r}")
    width, height = int(width), int(height)

    parts_spec = g.get("parts")
    if not isinstance(parts_spec, Mapping) or not parts_spec:
        raise ValueError("g['parts'] must be a non-empty mapping")
    part_names = [_require_nonempty_str(p, "part name") for p in parts_spec]

    if set(masks.keys()) != set(part_names):
        raise ValueError("masks keys must exactly match g['parts']")
    if set(cloud.keys()) != set(part_names):
        raise ValueError("cloud keys must exactly match g['parts']")

    owned = np.zeros((height, width), dtype=np.bool_)
    tables: dict[str, dict[str, Any]] = {}

    for part in part_names:
        mask = np.asarray(masks[part])
        if mask.dtype != np.bool_ or mask.shape != (height, width):
            raise ValueError(f"part {part!r}: mask must be bool array of shape ({height}, {width})")
        if np.any(owned & mask):
            raise ValueError(f"part {part!r}: mask overlaps another part's source pixels")

        part_cloud = cloud[part]
        if not isinstance(part_cloud, Mapping) or "uv" not in part_cloud:
            raise ValueError(f"part {part!r}: cloud entry missing 'uv'")
        uv = np.asarray(part_cloud["uv"])
        if uv.ndim != 2 or uv.shape[1] != 2 or not np.issubdtype(uv.dtype, np.integer):
            raise ValueError(f"part {part!r}: cloud['uv'] must be an integer Nx2 array")
        if "xyz" in part_cloud and len(part_cloud["xyz"]) != uv.shape[0]:
            raise ValueError(f"part {part!r}: cloud['uv'] length disagrees with 'xyz'")

        inferred = (uv[:, 0] == -1) & (uv[:, 1] == -1)
        observed = uv[~inferred]
        if observed.size == 0:
            raise ValueError(f"part {part!r}: cloud has no observed source pixels")
        if np.any(observed < 0):
            raise ValueError(f"part {part!r}: invalid negative uv coordinates")
        if np.any(observed[:, 0] >= width) or np.any(observed[:, 1] >= height):
            raise ValueError(f"part {part!r}: observed uv outside image bounds ({width}x{height})")

        obs_flat = observed[:, 1].astype(np.int64) * width + observed[:, 0].astype(np.int64)
        obs_sorted = np.sort(obs_flat)
        if obs_sorted.size > 1 and np.any(obs_sorted[1:] == obs_sorted[:-1]):
            raise ValueError(f"part {part!r}: duplicate observed uv coordinates in cloud")

        ys, xs = np.nonzero(mask)
        if xs.size == 0:
            raise ValueError(f"part {part!r}: mask has no opaque source pixels")
        mask_flat = ys.astype(np.int64) * width + xs.astype(np.int64)
        if obs_sorted.size != mask_flat.size or not np.array_equal(obs_sorted, np.sort(mask_flat)):
            raise ValueError(f"part {part!r}: cloud observed uv does not match mask one-to-one")

        owned |= mask
        x_list = xs.tolist()
        y_list = ys.tolist()
        cells = [[x, y] for x, y in zip(x_list, y_list)]
        particles = [
            {"kind": "point", "patch": INK_PATCH, "point_id": f"p{x}_{y}"}
            for x, y in zip(x_list, y_list)
        ]

        tables[part] = {
            "entity_id": entity_id,
            "revision": revision,
            "part": part,
            "pixels": PIXELS_REP,
            "surface": SURFACE_REP,
            "action": REST_ACTION,
            "beat": REST_BEAT,
            "links": {
                "kind": "groups",
                "groups": [
                    {
                        "id": part,
                        "cells": cells,
                        "particles": particles,
                    }
                ],
            },
        }

    return tables


def _write_json(path: Path, payload: Any) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")


def _run_entity_cli(
    voxlet_bin: str,
    subcommand: str,
    project_dir: Path,
    request_path: Path,
    payload: Mapping[str, Any],
) -> dict[str, Any]:
    _write_json(request_path, payload)
    argv = [
        voxlet_bin,
        "entity",
        subcommand,
        str(project_dir),
        "--request",
        str(request_path),
    ]
    proc = subprocess.run(
        argv,
        shell=False,
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        detail = (proc.stderr or proc.stdout).strip()
        raise RuntimeError(
            f"voxlet entity {subcommand} failed (exit {proc.returncode}) for {request_path.name}: {detail}"
        )
    try:
        parsed = json.loads(proc.stdout)
    except json.JSONDecodeError as exc:
        raise RuntimeError(
            f"voxlet entity {subcommand} returned non-JSON stdout for {request_path.name}: {exc}"
        ) from exc
    if not isinstance(parsed, dict):
        raise TypeError(
            f"voxlet entity {subcommand} returned non-object JSON for {request_path.name}"
        )
    return parsed


def _validate_tables_for_persist(
    tables: Mapping[str, Mapping[str, Any]],
) -> tuple[str, str, dict[tuple[str, str], dict[str, Any]]]:
    if not isinstance(tables, Mapping) or not tables:
        raise ValueError("tables must be a non-empty mapping")

    entity_id: str | None = None
    revision: str | None = None
    expected: dict[tuple[str, str], dict[str, Any]] = {}

    for slot, table in tables.items():
        slot_name = _require_nonempty_str(slot, "slot name")
        if not isinstance(table, Mapping):
            raise TypeError(f"slot {slot_name!r}: table must be a mapping")
        t_entity = _require_nonempty_str(table.get("entity_id"), f"slot {slot_name!r} entity_id")
        t_rev = _require_nonempty_str(table.get("revision"), f"slot {slot_name!r} revision")
        t_part = _require_nonempty_str(table.get("part"), f"slot {slot_name!r} part")
        t_pixels = _require_nonempty_str(table.get("pixels"), f"slot {slot_name!r} pixels")
        t_surface = _require_nonempty_str(table.get("surface"), f"slot {slot_name!r} surface")
        t_action = _require_nonempty_str(table.get("action"), f"slot {slot_name!r} action")
        t_beat = table.get("beat")
        if isinstance(t_beat, bool) or not isinstance(t_beat, int) or t_beat < 0:
            raise ValueError(f"slot {slot_name!r}: beat must be a non-negative int")

        if entity_id is None:
            entity_id, revision = t_entity, t_rev
        elif t_entity != entity_id or t_rev != revision:
            raise ValueError(f"slot {slot_name!r}: entity_id/revision disagrees with other tables")

        links = table.get("links")
        if not isinstance(links, Mapping) or links.get("kind") != "groups":
            raise ValueError(f"slot {slot_name!r}: persisted table must use explicit groups")
        groups = links.get("groups")
        if not isinstance(groups, list) or not groups:
            raise ValueError(f"slot {slot_name!r}: table groups must be non-empty")

        for group in groups:
            if not isinstance(group, Mapping):
                raise TypeError(f"slot {slot_name!r}: group entry must be a mapping")
            group_id = _require_nonempty_str(group.get("id"), f"slot {slot_name!r} group id")
            cells = group.get("cells")
            particles = group.get("particles")
            if (
                not isinstance(cells, list)
                or not isinstance(particles, list)
                or not cells
                or len(cells) != len(particles)
            ):
                raise ValueError(
                    f"slot {slot_name!r} group {group_id!r}: cells and particles must be non-empty and equal length"
                )
            key = (slot_name, group_id)
            if key in expected:
                raise ValueError(f"duplicate target {slot_name!r}/{group_id!r}")
            expected[key] = {
                "name": slot_name,
                "group": group_id,
                "part": t_part,
                "pixels": t_pixels,
                "surface": t_surface,
                "action": t_action,
                "beat": t_beat,
                "cell_count": len(cells),
                "particle_count": len(particles),
            }

    assert entity_id is not None and revision is not None
    return entity_id, revision, expected


def _verify_target_entry(actual: Mapping[str, Any], spec: Mapping[str, Any]) -> None:
    target = actual.get("target")
    if not isinstance(target, Mapping) or (
        target.get("name"),
        target.get("group"),
    ) != (spec["name"], spec["group"]):
        raise RuntimeError(f"catalog target mismatch: expected {spec['name']}/{spec['group']}")
    for field in ("part", "pixels", "surface", "action", "beat", "cell_count", "particle_count"):
        if actual.get(field) != spec[field]:
            raise RuntimeError(
                f"catalog target {spec['name']}/{spec['group']} field {field!r} mismatch: "
                f"expected {spec[field]!r}, got {actual.get(field)!r}"
            )


def persist(
    voxlet: str | os.PathLike[str],
    project: str | os.PathLike[str],
    tables: Mapping[str, Mapping[str, Any]],
    out: str | os.PathLike[str],
) -> dict[str, Any]:
    """Save identity tables via native CLI on a fresh built project and verify identity_catalog."""
    voxlet_bin = _require_nonempty_str(os.fspath(voxlet), "voxlet")
    project_dir = Path(project)
    if not project_dir.is_dir() or not (project_dir / "entity-build.json").is_file():
        raise ValueError(f"project directory is missing entity-build.json: {project_dir}")

    entity_id, revision, expected_targets = _validate_tables_for_persist(tables)

    out_dir = Path(out)
    req_dir = out_dir / "requests"
    req_dir.mkdir(parents=True, exist_ok=True)

    history = _run_entity_cli(
        voxlet_bin, "query", project_dir, req_dir / "history.json", {"op": "history"}
    )
    base_generation = history.get("generation")
    history_entries = history.get("history")
    prior_ops = history.get("operations")
    if (
        base_generation != 1
        or not isinstance(history_entries, list)
        or len(history_entries) != 1
        or not isinstance(prior_ops, Mapping)
        or len(prior_ops) > 0
    ):
        raise RuntimeError(
            "refusing save_identity on non-fresh project "
            f"(generation={base_generation!r}, operations={len(prior_ops) if isinstance(prior_ops, Mapping) else prior_ops!r})"
        )
    if history.get("active_revision") != revision:
        raise RuntimeError(
            f"project revision {history.get('active_revision')!r} does not match tables revision {revision!r}"
        )

    catalog_before = _run_entity_cli(
        voxlet_bin,
        "query",
        project_dir,
        req_dir / "catalog_before.json",
        {"op": "identity_catalog"},
    )
    if catalog_before.get("entity_id") != entity_id or catalog_before.get("revision") != revision:
        raise RuntimeError("project entity_id/revision disagrees with tables")
    if catalog_before.get("generation") != base_generation:
        raise RuntimeError("identity_catalog generation disagrees with history")
    existing_targets = catalog_before.get("targets") or []
    pending_before = catalog_before.get("pending") or {}
    if catalog_before.get("identity_id") is not None or existing_targets or pending_before:
        occupied = sorted(
            {
                t["target"]["name"]
                for t in existing_targets
                if isinstance(t, Mapping) and isinstance(t.get("target"), Mapping)
            }
            | set(pending_before.keys() if isinstance(pending_before, Mapping) else [])
        )
        raise RuntimeError(
            f"refusing save_identity on project with existing/pending identity slots: {occupied}"
        )

    generation = base_generation
    operations_log: list[dict[str, Any]] = []
    for idx, (slot_name, table) in enumerate(tables.items(), start=1):
        safe_slot = _safe_filename_token(slot_name)
        op_id = f"save_identity_{idx:02d}_{safe_slot}"
        req = {
            "operation_id": op_id,
            "base_revision": revision,
            "mode": "save_identity",
            "base_generation": generation,
            "name": slot_name,
            "table": table,
        }
        resp = _run_entity_cli(
            voxlet_bin,
            "edit",
            project_dir,
            req_dir / f"save_{idx:02d}_{safe_slot}.json",
            req,
        )
        entry = resp.get("entry")
        state = entry.get("state") if isinstance(entry, Mapping) else None
        next_gen = resp.get("active_generation")
        if (
            resp.get("operation_id") != op_id
            or state != "accepted"
            or resp.get("active_revision") != revision
            or next_gen != generation + 1
        ):
            raise RuntimeError(
                f"unexpected save_identity result for slot {slot_name!r}: "
                f"state={state!r}, generation={next_gen!r}"
            )
        generation = next_gen
        operations_log.append(
            {
                "operation_id": op_id,
                "slot": slot_name,
                "generation": generation,
                "state": state,
            }
        )

    catalog_after = _run_entity_cli(
        voxlet_bin,
        "query",
        project_dir,
        req_dir / "catalog_after.json",
        {"op": "identity_catalog"},
    )
    identity_id = catalog_after.get("identity_id")
    if not isinstance(identity_id, str) or not _HEX16_RE.match(identity_id):
        raise RuntimeError(f"invalid identity_id binding digest after save: {identity_id!r}")
    if (
        catalog_after.get("entity_id") != entity_id
        or catalog_after.get("revision") != revision
        or catalog_after.get("generation") != generation
        or catalog_after.get("pending") != {}
    ):
        raise RuntimeError("identity_catalog header/generation/pending mismatch after save")

    actual_list = catalog_after.get("targets")
    if not isinstance(actual_list, list) or len(actual_list) != len(expected_targets):
        raise RuntimeError(
            f"identity_catalog target count mismatch: expected {len(expected_targets)}, "
            f"got {len(actual_list) if isinstance(actual_list, list) else actual_list!r}"
        )
    actual_by_key: dict[tuple[str, str], Mapping[str, Any]] = {}
    for item in actual_list:
        if not isinstance(item, Mapping) or not isinstance(item.get("target"), Mapping):
            raise TypeError("malformed target entry in identity_catalog")
        key = (item["target"].get("name"), item["target"].get("group"))
        actual_by_key[key] = item
    if set(actual_by_key.keys()) != set(expected_targets.keys()):
        raise RuntimeError("identity_catalog targets do not match expected slots/groups")

    verified_targets: list[dict[str, Any]] = []
    for idx, (key, spec) in enumerate(expected_targets.items(), start=1):
        _verify_target_entry(actual_by_key[key], spec)
        safe_slot = _safe_filename_token(spec["name"])
        safe_group = _safe_filename_token(spec["group"])
        target_resp = _run_entity_cli(
            voxlet_bin,
            "query",
            project_dir,
            req_dir / f"target_{idx:02d}_{safe_slot}_{safe_group}.json",
            {
                "op": "identity_catalog",
                "target": {"name": spec["name"], "group": spec["group"]},
            },
        )
        if (
            target_resp.get("entity_id") != entity_id
            or target_resp.get("revision") != revision
            or target_resp.get("generation") != generation
            or target_resp.get("identity_id") != identity_id
            or target_resp.get("pending") != {}
        ):
            raise RuntimeError(
                f"per-target identity_catalog digest/header mismatch for {spec['name']}/{spec['group']}"
            )
        t_entries = target_resp.get("targets")
        if not isinstance(t_entries, list) or len(t_entries) != 1:
            raise RuntimeError(
                f"per-target identity_catalog missing entry for {spec['name']}/{spec['group']}"
            )
        _verify_target_entry(t_entries[0], spec)
        if not isinstance(target_resp.get("appearance"), Mapping):
            raise TypeError(
                f"per-target identity_catalog missing appearance for {spec['name']}/{spec['group']}"
            )
        verified_targets.append(dict(spec))

    summary_path = out_dir / "identity_summary.json"
    summary: dict[str, Any] = {
        "entity_id": entity_id,
        "revision": revision,
        "project": str(project_dir),
        "base_generation": base_generation,
        "generation": generation,
        "identity_id": identity_id,
        "table_count": len(tables),
        "target_count": len(verified_targets),
        "slots": list(tables.keys()),
        "operations": operations_log,
        "targets": verified_targets,
        "summary_path": str(summary_path),
    }
    _write_json(summary_path, summary)
    return summary
