"""Native build, check, identity persistence, and guarded trial verification CLI.

Usage:
    python -m paired.publish BUNDLE --voxlet EXE --out FRESH_DIR
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from typing import Any

from .bundle import load as load_bundle
from .identity import identity_tables, persist

REQUIRED_REPS = ("front", "solid")
EXPECTED_SCHEMA_VERSION = 5
TRIAL_RGB_CANDIDATES = ([17, 173, 193], [233, 67, 121], [245, 196, 38])
SHAPE_MATH_PRIORITY_PARTS = ("head", "body", "accent")


def _sha256_file(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def _resolve_voxlet(voxlet: str | Path) -> str:
    raw = str(voxlet)
    path = Path(raw)
    if path.is_file():
        return str(path.resolve())
    found = shutil.which(raw)
    if found:
        return found
    raise FileNotFoundError(f"voxlet executable not found: {raw}")


def _run_voxlet(
    voxlet: str,
    step: str,
    args: list[str],
    runs: list[dict[str, Any]],
    *,
    expect_json: bool = False,
) -> Any:
    cmd = [voxlet, *args]
    t0 = time.monotonic()
    proc = subprocess.run(
        cmd,
        shell=False,
        capture_output=True,
        text=True,
        check=False,
    )
    elapsed_ms = round((time.monotonic() - t0) * 1000.0, 2)
    runs.append(
        {
            "step": step,
            "args": list(args),
            "returncode": proc.returncode,
            "elapsed_ms": elapsed_ms,
        }
    )
    if proc.returncode != 0:
        detail = proc.stderr.strip() or proc.stdout.strip() or "(no output)"
        raise RuntimeError(f"voxlet {step} failed (exit {proc.returncode}): {detail}")
    if not expect_json:
        return proc.stdout
    try:
        return json.loads(proc.stdout)
    except json.JSONDecodeError as exc:
        raise RuntimeError(
            f"voxlet {step} returned invalid JSON: {exc}\nstdout: {proc.stdout[:400]}"
        ) from exc


def _entity_query(
    voxlet: str,
    step: str,
    target_dir: Path,
    request: dict[str, Any],
    runs: list[dict[str, Any]],
) -> dict[str, Any]:
    payload = json.dumps(request, separators=(",", ":"))
    res = _run_voxlet(
        voxlet,
        step,
        ["entity", "query", str(target_dir), "--request", payload],
        runs,
        expect_json=True,
    )
    if not isinstance(res, dict):
        raise TypeError(f"voxlet {step} returned non-object JSON")
    return res


def _entity_edit(
    voxlet: str,
    step: str,
    target_dir: Path,
    request: dict[str, Any],
    runs: list[dict[str, Any]],
) -> dict[str, Any]:
    payload = json.dumps(request, separators=(",", ":"))
    res = _run_voxlet(
        voxlet,
        step,
        ["entity", "edit", str(target_dir), "--request", payload],
        runs,
        expect_json=True,
    )
    if not isinstance(res, dict):
        raise TypeError(f"voxlet {step} returned non-object JSON")
    return res


def _resolve_vxc_path(project_dir: Path, rep: dict[str, Any]) -> Path:
    raw = rep.get("vxc_path")
    if not isinstance(raw, str) or not raw:
        raise RuntimeError(f"representation missing vxc_path: {rep}")
    candidate = Path(raw)
    return candidate if candidate.is_absolute() else (project_dir / candidate)


def _resolve_versioned_dir(expected: Path, persist_result: Any) -> Path:
    candidates: list[Path] = []
    if isinstance(persist_result, (str, Path)):
        candidates.append(Path(persist_result))
    elif isinstance(persist_result, dict):
        for key in ("project", "repo", "repository", "out", "path", "dir"):
            val = persist_result.get(key)
            if isinstance(val, (str, Path)):
                candidates.append(Path(val))
    candidates.append(expected)
    for candidate in candidates:
        resolved = candidate.resolve()
        build_json = resolved / "entity-build.json"
        if build_json.is_file():
            return resolved
    raise RuntimeError(
        f"persist() did not produce a versioned project with entity-build.json at {expected}"
    )


def _select_accent_target(catalog: dict[str, Any]) -> dict[str, Any]:
    targets = catalog.get("targets")
    if not isinstance(targets, list) or not targets:
        raise RuntimeError("identity_catalog returned no confirmed targets")
    accent_entries = [
        entry
        for entry in targets
        if isinstance(entry, dict)
        and entry.get("part") == "accent"
        and int(entry.get("cell_count", 0)) > 0
        and int(entry.get("particle_count", 0)) > 0
    ]
    if not accent_entries:
        raise RuntimeError(
            "identity_catalog has no confirmed 'accent' target with nonzero cells and particles"
        )
    for entry in accent_entries:
        if entry.get("action") == "__rest" and entry.get("beat") == 0:
            return entry
    return accent_entries[0]


def _choose_trial_rgb(appearance: dict[str, Any]) -> list[int]:
    pixel_rgb = appearance.get("pixel_rgb")
    surface_rgb = appearance.get("surface_rgb")
    for candidate in TRIAL_RGB_CANDIDATES:
        if candidate != pixel_rgb and candidate != surface_rgb:
            return list(candidate)
    raise RuntimeError("failed to select distinct trial RGB")


def _verify_shape_math_profiles(
    voxlet: str,
    repo_dir: Path,
    revision: str,
    runs: list[dict[str, Any]],
) -> list[dict[str, Any]]:
    described = _entity_query(voxlet, "describe", repo_dir, {"op": "describe"}, runs)
    evidence = described.get("evidence") or {}
    reps = evidence.get("representations") or {}
    if "solid" not in reps:
        raise RuntimeError("describe response missing 'solid' representation")
    solid_rep = reps["solid"]
    if not isinstance(solid_rep, dict):
        raise TypeError("describe response 'solid' representation must be an object")
    sources = solid_rep.get("sources")
    if not isinstance(sources, dict) or not sources:
        raise RuntimeError("describe response missing 'solid' surface sources")

    selected: list[tuple[str, str]] = []
    for part in SHAPE_MATH_PRIORITY_PARTS:
        info = sources.get(part)
        if isinstance(info, dict):
            patches = info.get("patches")
            if isinstance(patches, list) and patches:
                selected.append((part, str(patches[0])))
    if not selected:
        for part, info in sources.items():
            if isinstance(info, dict):
                patches = info.get("patches")
                if isinstance(patches, list) and patches:
                    selected.append((part, str(patches[0])))
                    break
    if not selected:
        raise RuntimeError("no solid surface patches available for shape_math profile query")

    results: list[dict[str, Any]] = []
    for part, patch in selected:
        req = {
            "op": "shape_math",
            "revision": revision,
            "task": {
                "kind": "profile",
                "input": {
                    "target": {
                        "rep": "solid",
                        "part": part,
                        "patch": patch,
                        "region": {"kind": "all"},
                    },
                    "fit_ellipsoid": True,
                },
            },
        }
        resp = _entity_query(voxlet, f"shape_math.profile.{part}", repo_dir, req, runs)
        if resp.get("revision") != revision:
            raise RuntimeError(
                f"shape_math revision mismatch for {part}: {resp.get('revision')} != {revision}"
            )
        if "evidence" not in resp:
            raise RuntimeError(f"shape_math profile missing evidence for {part}")
        prof = resp["evidence"]
        if not isinstance(prof, dict):
            raise TypeError(f"shape_math profile evidence for {part} must be an object")
        points = int(prof.get("points", 0))
        bounds = prof.get("bounds")
        if points <= 0:
            raise RuntimeError(f"shape_math profile for {part}/{patch} returned 0 points")
        if (
            not isinstance(bounds, list)
            or len(bounds) != 2
            or not all(
                isinstance(vec, list)
                and len(vec) == 3
                and all(isinstance(v, (int, float)) and math.isfinite(v) for v in vec)
                for vec in bounds
            )
        ):
            raise RuntimeError(f"shape_math profile returned invalid bounds for {part}/{patch}")
        results.append(
            {
                "part": part,
                "patch": patch,
                "points": points,
                "bounds": bounds,
                "mean": prof.get("mean"),
                "ellipsoid": prof.get("ellipsoid"),
            }
        )
    return results


def publish(
    bundle_dir: Path | str,
    voxlet: Path | str,
    out_dir: Path | str,
) -> dict[str, Any]:
    bundle_path = Path(bundle_dir).resolve()
    entity_json = bundle_path / "entity.json"
    if not entity_json.is_file():
        raise FileNotFoundError(f"bundle entity.json not found: {entity_json}")

    voxlet_exe = _resolve_voxlet(voxlet)

    out_path = Path(out_dir).resolve()
    if out_path.exists() and any(out_path.iterdir()):
        raise FileExistsError(f"output directory must be fresh and empty: {out_path}")
    out_path.mkdir(parents=True, exist_ok=True)

    runs: list[dict[str, Any]] = []

    # 1. Native versioned entity build of BUNDLE/entity.json -> FRESH_DIR/project
    checks_path = out_path / "checks.json"
    checks_path.write_text("{}\n", encoding="utf-8")
    project_dir = out_path / "project"
    _run_voxlet(
        voxlet_exe,
        "entity.build",
        [
            "entity",
            "build",
            str(entity_json),
            "--out",
            str(project_dir),
            "--checks",
            str(checks_path),
        ],
        runs,
        expect_json=False,
    )

    build_json_path = project_dir / "entity-build.json"
    if not build_json_path.is_file():
        raise FileNotFoundError(f"entity-build.json not produced: {build_json_path}")
    build_report = json.loads(build_json_path.read_text(encoding="utf-8"))
    schema_version = build_report.get("schema_version")
    if schema_version != EXPECTED_SCHEMA_VERSION:
        raise RuntimeError(
            f"unexpected entity-build.json schema_version: {schema_version!r} "
            f"(expected {EXPECTED_SCHEMA_VERSION})"
        )
    repository = build_report.get("repository")
    if (
        not isinstance(repository, dict)
        or not isinstance(repository.get("history"), list)
        or len(repository["history"]) != 1
    ):
        raise RuntimeError(
            f"entity-build.json missing initial versioned repository state: {build_json_path}"
        )
    entity_id = build_report.get("entity_id")
    if not isinstance(entity_id, str) or not entity_id:
        raise RuntimeError("entity-build.json missing entity_id")

    if "representations" not in build_report:
        raise RuntimeError("entity-build.json missing representations")
    reps = build_report["representations"]
    if not isinstance(reps, dict):
        raise TypeError("entity-build.json representations must be an object")

    vxc_paths: dict[str, str] = {}
    vxc_bytes: dict[str, int] = {}
    checks: dict[str, Any] = {}
    revisions: set[str] = set()

    for rep_key in REQUIRED_REPS:
        if rep_key not in reps:
            raise RuntimeError(f"entity-build.json missing required representation '{rep_key}'")
        rep = reps[rep_key]
        if not isinstance(rep, dict):
            raise TypeError(f"entity-build.json representation '{rep_key}' must be an object")
        if "asset" not in rep:
            raise RuntimeError(f"representation '{rep_key}' missing editable asset revision")
        asset = rep["asset"]
        if not isinstance(asset, dict):
            raise TypeError(f"representation '{rep_key}' asset must be an object")
        if "revision" not in asset:
            raise RuntimeError(f"representation '{rep_key}' missing editable asset revision")
        if not isinstance(asset["revision"], str):
            raise TypeError(f"representation '{rep_key}' asset revision must be a string")
        revisions.add(asset["revision"])
        vxc_file = _resolve_vxc_path(project_dir, rep)
        if not vxc_file.is_file():
            raise FileNotFoundError(f"compiled .vxc for '{rep_key}' not found: {vxc_file}")
        file_size = vxc_file.stat().st_size
        if file_size <= 0:
            raise RuntimeError(f"compiled .vxc for '{rep_key}' is empty: {vxc_file}")
        check_res = _run_voxlet(
            voxlet_exe,
            f"check.{rep_key}",
            ["check", str(vxc_file), "--json"],
            runs,
            expect_json=True,
        )
        if not isinstance(check_res, dict) or check_res.get("ok") is not True:
            raise RuntimeError(f"voxlet check failed for '{rep_key}': {check_res}")
        if check_res.get("errors"):
            raise RuntimeError(
                f"voxlet check reported errors for '{rep_key}': {check_res['errors']}"
            )
        vxc_paths[rep_key] = str(vxc_file)
        vxc_bytes[rep_key] = file_size
        checks[rep_key] = {
            "ok": True,
            "vxc_path": str(vxc_file),
            "vxc_bytes": file_size,
            "frames": rep.get("frames"),
            "resolution": rep.get("resolution"),
            "clip_ids": rep.get("clip_ids", []),
            "stats": check_res.get("stats", {}),
            "warnings": check_res.get("warnings", []),
        }

    if len(revisions) != 1:
        raise RuntimeError(f"inconsistent representation revisions: {sorted(revisions)}")
    revision = next(iter(revisions))

    # 2. Load bundle, build cross-domain identity tables, and persist into the versioned repository
    _image, g, masks, _layers, cloud, clips = load_bundle(str(bundle_path))
    tables = identity_tables(g, masks, cloud, entity_id, revision)
    if not tables:
        raise RuntimeError("identity_tables() returned empty tables")

    identity_out = out_path / "identity"
    persist_result = persist(voxlet_exe, str(project_dir), tables, str(identity_out))
    repo_dir = _resolve_versioned_dir(project_dir, persist_result)
    repo_build_path = repo_dir / "entity-build.json"
    repo_build_raw = json.loads(repo_build_path.read_text(encoding="utf-8"))
    if "repository" not in repo_build_raw:
        raise RuntimeError(f"persisted directory is not a versioned repository: {repo_dir}")

    # 3. Verify actual native shape_math query on generated solid surfaces
    shape_math_results = _verify_shape_math_profiles(voxlet_exe, repo_dir, revision, runs)

    # 4. Verify cross-domain identity_catalog & named appearance inspection for accent
    catalog = _entity_query(
        voxlet_exe, "identity_catalog.list", repo_dir, {"op": "identity_catalog"}, runs
    )
    if catalog.get("entity_id") != entity_id or catalog.get("revision") != revision:
        raise RuntimeError(
            f"identity_catalog identity mismatch: expected {entity_id}@{revision}, "
            f"got {catalog.get('entity_id')}@{catalog.get('revision')}"
        )
    identity_id = catalog.get("identity_id")
    generation = catalog.get("generation")
    if not isinstance(identity_id, str) or not identity_id:
        raise RuntimeError("identity_catalog missing persisted identity_id")
    if not isinstance(generation, int) or generation < 1:
        raise RuntimeError(f"identity_catalog returned invalid generation: {generation}")
    if catalog.get("pending"):
        raise RuntimeError(
            f"identity_catalog has pending unconfirmed bindings: {catalog['pending']}"
        )

    accent_entry = _select_accent_target(catalog)
    accent_target = accent_entry["target"]
    appearance_resp = _entity_query(
        voxlet_exe,
        "identity_catalog.inspect.accent",
        repo_dir,
        {"op": "identity_catalog", "target": accent_target},
        runs,
    )
    if (
        appearance_resp.get("revision") != revision
        or appearance_resp.get("identity_id") != identity_id
    ):
        raise RuntimeError("appearance inspection revision/identity_id mismatch")
    if "appearance" not in appearance_resp:
        raise RuntimeError(f"appearance inspection missing appearance metadata: {appearance_resp}")
    appearance = appearance_resp["appearance"]
    if not isinstance(appearance, dict):
        raise TypeError(f"appearance inspection metadata must be an object: {appearance_resp}")
    if "source_frame" not in appearance:
        raise RuntimeError(f"appearance inspection missing appearance metadata: {appearance_resp}")
    if not isinstance(appearance["source_frame"], int):
        raise TypeError(f"appearance inspection source_frame must be an integer: {appearance_resp}")

    # 5. Guarded identity_trial paint of accent in a disposable copy, verify 2D/3D changes, discard
    project_hash_before = _sha256_file(build_json_path)
    repo_hash_before = _sha256_file(repo_build_path)
    trial_rgb = _choose_trial_rgb(appearance)
    op_id = "publish_accent_paint_trial"

    with tempfile.TemporaryDirectory(prefix="disposable-trial-", dir=str(out_path)) as tmp_root:
        trial_dir = Path(tmp_root) / "project"
        shutil.copytree(repo_dir, trial_dir)

        trial_req = {
            "operation_id": op_id,
            "base_revision": revision,
            "mode": "identity_trial",
            "base_generation": generation,
            "identity_id": identity_id,
            "target": accent_target,
            "edit": {"kind": "paint", "rgb": trial_rgb},
        }
        trial_resp = _entity_edit(
            voxlet_exe, "identity_trial.paint.accent", trial_dir, trial_req, runs
        )
        entry = trial_resp.get("entry") or {}
        if entry.get("state") != "draft":
            raise RuntimeError(f"expected draft state from identity_trial, got: {entry}")
        candidate_revision = entry.get("candidate_revision")
        if not isinstance(candidate_revision, str) or candidate_revision == revision:
            raise RuntimeError(
                f"identity_trial did not produce a distinct candidate_revision: {candidate_revision}"
            )
        if trial_resp.get("active_revision") != revision:
            raise RuntimeError("identity_trial mutated active_revision before acceptance")
        if "identity_summary" not in trial_resp:
            raise RuntimeError("identity_trial response missing identity_summary")
        summary = trial_resp["identity_summary"]
        if not isinstance(summary, dict):
            raise TypeError("identity_trial response identity_summary must be an object")
        changed_cells = int(summary.get("changed_cells", 0))
        changed_particles = int(summary.get("changed_particles", 0))
        if changed_cells <= 0 or changed_particles <= 0:
            raise RuntimeError(
                f"identity_trial expected nonempty 2D/3D changes, got "
                f"changed_cells={changed_cells}, changed_particles={changed_particles}"
            )

        discard_req = {
            "operation_id": op_id,
            "base_revision": revision,
            "mode": "discard",
        }
        discard_resp = _entity_edit(
            voxlet_exe, "identity_trial.discard.accent", trial_dir, discard_req, runs
        )
        discard_entry = discard_resp.get("entry") or {}
        if discard_entry.get("state") != "discarded":
            raise RuntimeError(f"expected discarded state, got: {discard_entry}")
        if (
            discard_resp.get("active_revision") != revision
            or discard_resp.get("active_generation") != generation
        ):
            raise RuntimeError(
                "discard altered active revision or generation in disposable project"
            )

        after_discard = _entity_query(
            voxlet_exe,
            "identity_catalog.post_discard.accent",
            trial_dir,
            {"op": "identity_catalog", "target": accent_target},
            runs,
        )
        if (
            after_discard.get("revision") != revision
            or after_discard.get("generation") != generation
            or after_discard.get("identity_id") != identity_id
            or after_discard.get("appearance") != appearance
        ):
            raise RuntimeError("post-discard appearance or pins differed from accepted artwork")

    if _sha256_file(build_json_path) != project_hash_before:
        raise RuntimeError("accepted project entity-build.json was mutated during trial")
    if _sha256_file(repo_build_path) != repo_hash_before:
        raise RuntimeError("accepted versioned entity-build.json was mutated during trial")

    accepted_check = _entity_query(
        voxlet_exe, "identity_catalog.accepted_verify", repo_dir, {"op": "identity_catalog"}, runs
    )
    if (
        accepted_check.get("revision") != revision
        or accepted_check.get("generation") != generation
        or accepted_check.get("identity_id") != identity_id
    ):
        raise RuntimeError("accepted versioned repository state changed after disposable trial")

    observed_pixels = int(sum(int(mask.sum()) for mask in masks.values()))
    total_particles = int(sum(len(part_cloud["xyz"]) for part_cloud in cloud.values()))

    report = {
        "ok": True,
        "schema_version": schema_version,
        "entity_id": entity_id,
        "revision": revision,
        "generation": generation,
        "identity_id": identity_id,
        "paths": {
            "bundle": str(bundle_path),
            "checks": str(checks_path),
            "project": str(project_dir),
            "versioned": str(repo_dir),
            "identity": str(identity_out),
            "vxc": vxc_paths,
        },
        "counts": {
            "bundle_parts": len(g.get("parts", {})),
            "bundle_clips": len(clips),
            "observed_pixels": observed_pixels,
            "total_particles": total_particles,
            "identity_tables": len(tables),
            "identity_targets": len(catalog.get("targets", [])),
            "shape_math_profiles": len(shape_math_results),
            "runs": len(runs),
            "vxc_bytes": vxc_bytes,
        },
        "checks": checks,
        "shape_math": shape_math_results,
        "appearance_inspect": {
            "target": accent_target,
            "part": accent_entry.get("part"),
            "action": accent_entry.get("action"),
            "beat": accent_entry.get("beat"),
            "cell_count": accent_entry.get("cell_count"),
            "particle_count": accent_entry.get("particle_count"),
            "appearance": appearance,
            "partition": appearance_resp.get("partition"),
        },
        "identity_trial": {
            "operation_id": op_id,
            "target": accent_target,
            "trial_rgb": trial_rgb,
            "candidate_revision": candidate_revision,
            "draft_state": entry.get("state"),
            "changed_cells": changed_cells,
            "changed_particles": changed_particles,
            "surface_scope": summary.get("surface_scope"),
            "discard_state": discard_entry.get("state"),
            "post_discard_revision": discard_resp.get("active_revision"),
            "post_discard_generation": discard_resp.get("active_generation"),
            "appearance_preserved": True,
            "accepted_artwork_unmutated": True,
        },
        "runs": runs,
    }

    report_path = out_path / "publish-report.json"
    report_path.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return report


def _build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="python -m paired.publish",
        description="Build, check, persist identity bindings, and run guarded trial verification.",
    )
    parser.add_argument(
        "bundle", help="Path to the paired bundle directory containing entity.json."
    )
    parser.add_argument("--voxlet", required=True, help="Path to the voxlet CLI executable.")
    parser.add_argument(
        "--out", required=True, help="Fresh output directory for build and diagnostics."
    )
    return parser


def main(argv: list[str] | None = None) -> int:
    args = _build_parser().parse_args(argv)
    report = publish(args.bundle, args.voxlet, args.out)
    sys.stdout.write(json.dumps(report, indent=2) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
