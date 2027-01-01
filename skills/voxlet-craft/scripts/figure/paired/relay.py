"""Read-only cross-action identity_match verification for persisted paired projects."""

from __future__ import annotations

import argparse
import json
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Any

from .bundle import REQUIRED_PARTS
from .bundle import load as load_bundle

ACTIONS = ("idle", "work", "think", "happy", "sad")
PIXELS_REP, SURFACE_REP = "front", "solid"


def _resolve_voxlet(voxlet: str | Path) -> str:
    p = Path(voxlet)
    found = str(p.resolve()) if p.is_file() else shutil.which(str(voxlet))
    if not found:
        raise FileNotFoundError(f"voxlet executable not found: {voxlet}")
    return found


def _query(
    voxlet: str, project: Path, req_dir: Path, name: str, payload: dict[str, Any]
) -> dict[str, Any]:
    req_path = req_dir / f"{name}.json"
    req_path.write_text(json.dumps(payload, separators=(",", ":")), encoding="utf-8")
    proc = subprocess.run(
        [voxlet, "entity", "query", str(project), "--request", str(req_path)],
        shell=False,
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        raise RuntimeError(
            f"voxlet entity query {name} failed (exit {proc.returncode}): {(proc.stderr or proc.stdout).strip() or '(no output)'}"
        )
    data = json.loads(proc.stdout)
    if not isinstance(data, dict):
        raise TypeError(f"voxlet entity query {name} returned non-object JSON")
    return data


def _pick_beats(clips: dict[str, Any]) -> list[dict[str, Any]]:
    chosen: list[dict[str, Any]] = []
    for action in ACTIONS:
        beats_ms = (
            clips.get(action, {}).get("beats_ms") if isinstance(clips.get(action), dict) else None
        )
        if not isinstance(beats_ms, list) or len(beats_ms) < 3:
            raise ValueError(f"clip {action!r} needs >= 3 beats for a non-loop midpoint")
        beat = (len(beats_ms) - 1) // 2
        chosen.append({"action": action, "beat": beat, "time_ms": int(beats_ms[beat])})
    return chosen


def verify_relay(
    bundle_dir: str | Path, voxlet: str | Path, project_dir: str | Path, out_path: str | Path
) -> dict[str, Any]:
    bundle, project, out = (
        Path(bundle_dir).resolve(),
        Path(project_dir).resolve(),
        Path(out_path).resolve(),
    )
    if not project.is_dir() or not (project / "entity-build.json").is_file():
        raise FileNotFoundError(f"project directory missing entity-build.json: {project}")
    voxlet_exe = _resolve_voxlet(voxlet)
    _image, g, _masks, _layers, _cloud, clips = load_bundle(bundle)
    if tuple(g.get("parts", {}).keys()) != REQUIRED_PARTS:
        raise ValueError("bundle parts do not match REQUIRED_PARTS")
    beats = _pick_beats(clips)

    out.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="relay-req-", dir=str(out.parent)) as tmp:
        req_dir = Path(tmp)
        catalog = _query(voxlet_exe, project, req_dir, "catalog_before", {"op": "identity_catalog"})
        entity_id, revision = catalog.get("entity_id"), catalog.get("revision")
        identity_id, generation = catalog.get("identity_id"), catalog.get("generation")
        if not all(isinstance(v, str) and v for v in (entity_id, revision, identity_id)):
            raise RuntimeError(
                f"identity_catalog missing entity/revision/identity_id pins: {catalog}"
            )
        if not isinstance(generation, int) or generation < 1 or catalog.get("pending"):
            raise RuntimeError(f"identity_catalog not cleanly accepted: generation={generation!r}")

        by_part = {
            str(e["part"]): e
            for e in (catalog.get("targets") or [])
            if isinstance(e, dict) and e.get("action") == "__rest" and e.get("beat") == 0
        }
        for part in REQUIRED_PARTS:
            e = by_part.get(part)
            t = e.get("target") if isinstance(e, dict) else None
            if not (
                isinstance(t, dict)
                and t.get("name")
                and t.get("group")
                and e.get("pixels") == PIXELS_REP
                and e.get("surface") == SURFACE_REP
                and int(e.get("cell_count", 0)) > 0
                and int(e.get("particle_count", 0)) > 0
            ):
                raise RuntimeError(f"missing or invalid __rest target for part {part!r}: {e}")

        per_part: dict[str, dict[str, Any]] = {}
        per_action = {
            b["action"]: {
                "beat": b["beat"],
                "time_ms": b["time_ms"],
                "tested": 0,
                "shared_frame": 0,
                "unavailable": 0,
            }
            for b in beats
        }
        unavailable: list[dict[str, Any]] = []
        for part in REQUIRED_PARTS:
            target = by_part[part]["target"]
            dests = [
                {
                    "name": f"{part}_{b['action']}_{b['beat']}",
                    "action": b["action"],
                    "beat": b["beat"],
                }
                for b in beats
            ]
            resp = _query(
                voxlet_exe,
                project,
                req_dir,
                f"match_{part}",
                {
                    "op": "identity_match",
                    "revision": revision,
                    "matching": {
                        "identity_id": identity_id,
                        "target": target,
                        "destinations": dests,
                    },
                },
            )
            if (
                resp.get("entity_id"),
                resp.get("revision"),
                resp.get("identity_id"),
                resp.get("generation"),
            ) != (entity_id, revision, identity_id, generation):
                raise RuntimeError(f"identity_match header/pin mismatch for {part}")
            matches = resp.get("matches")
            if not isinstance(matches, list) or len(matches) != len(dests):
                raise RuntimeError(f"identity_match returned unexpected matches for {part}")
            part_shared = part_unavail = 0
            for dest, item in zip(dests, matches):
                act = dest["action"]
                per_action[act]["tested"] += 1
                if (
                    item.get("name") != dest["name"]
                    or item.get("action") != act
                    or item.get("beat") != dest["beat"]
                    or item.get("group") != target["group"]
                ):
                    raise RuntimeError(f"identity_match outcome mismatch for {part}/{act}: {item}")
                reason = item.get("reason")
                if (
                    reason is None
                    and item.get("method") == "shared_frame"
                    and item.get("offset") == [0, 0]
                ):
                    part_shared += 1
                    per_action[act]["shared_frame"] += 1
                else:
                    actual = (
                        str(reason)
                        if reason is not None
                        else f"method={item.get('method')},offset={item.get('offset')}"
                    )
                    part_unavail += 1
                    per_action[act]["unavailable"] += 1
                    unavailable.append(
                        {"part": part, "action": act, "beat": dest["beat"], "reason": actual}
                    )
            if part_unavail == 0 and (
                resp.get("ready") is not True or len(resp.get("members") or []) < len(dests)
            ):
                raise RuntimeError(f"identity_match not ready/complete for {part}")
            per_part[part] = {
                "target": target,
                "pixels": by_part[part]["pixels"],
                "surface": by_part[part]["surface"],
                "tested": len(dests),
                "shared_frame": part_shared,
                "unavailable": part_unavail,
                "ready": bool(resp.get("ready")),
                "match_id": resp.get("match_id"),
            }

        after = _query(voxlet_exe, project, req_dir, "catalog_after", {"op": "identity_catalog"})
        if (
            after.get("entity_id"),
            after.get("revision"),
            after.get("identity_id"),
            after.get("generation"),
            after.get("pending"),
            after.get("targets"),
        ) != (entity_id, revision, identity_id, generation, {}, catalog.get("targets")):
            raise RuntimeError("identity_catalog pin changed after read-only relay verification")

    total_tested = len(REQUIRED_PARTS) * len(beats)
    total_shared = sum(p["shared_frame"] for p in per_part.values())
    report = {
        "ok": len(unavailable) == 0 and total_shared == total_tested,
        "entity_id": entity_id,
        "revision": revision,
        "identity_id": identity_id,
        "generation": generation,
        "pixels": PIXELS_REP,
        "surface": SURFACE_REP,
        "bundle": str(bundle),
        "project": str(project),
        "tested_beats": beats,
        "total_tested": total_tested,
        "total_shared_frame": total_shared,
        "total_unavailable": len(unavailable),
        "catalog_pinned": True,
        "per_part": per_part,
        "per_action": per_action,
        "unavailable": unavailable,
    }
    out.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    if not report["ok"]:
        raise RuntimeError(
            f"relay verification found {len(unavailable)} non-shared_frame destinations"
        )
    return report


def main(argv: list[str] | None = None) -> int:
    p = argparse.ArgumentParser(
        prog="python -m paired.relay",
        description="Verify cross-action shared_frame identity matches.",
    )
    p.add_argument("bundle", help="Paired bundle directory.")
    p.add_argument("--voxlet", required=True, help="Voxlet CLI executable.")
    p.add_argument(
        "--project", required=True, help="Persisted project directory with 12 __rest slots."
    )
    p.add_argument("--out", required=True, help="Output JSON report path.")
    args = p.parse_args(argv)
    sys.stdout.write(
        json.dumps(verify_relay(args.bundle, args.voxlet, args.project, args.out), indent=2) + "\n"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
