"""Regression tests for `--recipe` compilation, partitioning, and CLI safety."""

from __future__ import annotations

import hashlib
import json
import struct
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from typing import Any

import numpy as np

RIG_DIR = Path(__file__).resolve().parent

if __package__:
    from .recipe import compile_recipe
    from .test_rig import (
        EXPORT_SCRIPT,
        VOXLET_BIN,
        make_two_layer_fixture,
        parse_vxrig,
        write_rgba_png,
    )
else:
    from recipe import compile_recipe
    from test_rig import (
        EXPORT_SCRIPT,
        VOXLET_BIN,
        make_two_layer_fixture,
        parse_vxrig,
        write_rgba_png,
    )


def _make_geom_source(*, alt: bool = False) -> np.ndarray:
    img = np.zeros((16, 16, 4), dtype=np.uint8)
    img[2:10, 2:9] = (200, 50, 50, 255) if alt else (220, 40, 40, 255)
    img[4:12, 5:11] = (40, 200, 60, 255)
    img[6:8, 11:13] = (40, 80, 220, 255)
    img[6, 14] = (240, 200, 40, 255)
    return img


def _base_parts() -> list[dict[str, Any]]:
    return [
        {"id": "rear", "z": 1, "paths": ["M 2 2 L 8 2 L 8 10 L 2 10 Z"]},
        {
            "id": "front",
            "z": 2,
            "paths": ["M 5 4 L 10 4 L 10 12 L 5 12 Z"],
            "holes": ["M 6 5 L 7 5 L 7 7 L 6 7 Z"],
            "grow_px": 0,
        },
        {"id": "speck", "z": 1, "paths": ["M 11 6 L 12 6 L 12 8 L 11 8 Z"], "seed": False},
    ]


def _recipe(**overrides: Any) -> dict[str, Any]:
    return {"version": 1, "size": [16, 16], **overrides}


class RecipeRegressionTest(unittest.TestCase):
    def _run(self, cmd: list[str]) -> subprocess.CompletedProcess[str]:
        return subprocess.run(cmd, capture_output=True, text=True, check=False)

    def _run_rig(self, *args: str) -> subprocess.CompletedProcess[str]:
        return self._run([sys.executable, str(RIG_DIR), *args])

    def _build_recipe(self, asset_dir: Path, recipe: Path, out: Path) -> subprocess.CompletedProcess[str]:
        return self._run_rig(
            str(asset_dir), "--recipe", str(recipe), "--out", str(out), "--voxlet", VOXLET_BIN
        )

    def _check_vxrig(self, vxrig: Path) -> None:
        res = self._run([VOXLET_BIN, "check", str(vxrig)])
        self.assertEqual(res.returncode, 0, res.stderr or res.stdout)

    def _assert_fails_with(
        self,
        res: subprocess.CompletedProcess[str],
        expected: str | tuple[str, ...],
        label: str,
    ) -> None:
        self.assertNotEqual(res.returncode, 0, f"{label} should fail")
        combined = f"{res.stderr}\n{res.stdout}".lower()
        tokens = (expected,) if isinstance(expected, str) else expected
        for token in tokens:
            self.assertIn(token.lower(), combined, f"{label}: expected {token!r} in:\n{combined}")

    def _write_json(self, path: Path, payload: str | dict[str, Any]) -> Path:
        raw = payload if isinstance(payload, str) else json.dumps(payload)
        path.write_text(raw, encoding="utf-8")
        return path

    def _setup_geom_asset(self, tmp: Path) -> tuple[Path, Path, str]:
        asset_dir = tmp / "asset"
        asset_dir.mkdir()
        src = _make_geom_source()
        png_bytes = write_rgba_png(asset_dir / "source.png", 16, 16, src.tobytes())
        sha = hashlib.sha256(png_bytes).hexdigest()
        recipe_path = self._write_json(
            tmp / "recipe.json",
            _recipe(sha256=sha, parts=_base_parts()),
        )
        return asset_dir, recipe_path, sha

    def test_parts_partition_svg_boundaries_seed_and_cli_check(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            asset_dir, recipe_path, _ = self._setup_geom_asset(tmp)
            _, w, h, parts, rgba_b, owners_b, _, _ = compile_recipe(
                recipe_path, asset_dir, lambda *a, **k: None, []
            )
            self.assertEqual((w, h), (16, 16))
            self.assertEqual(parts, ["", "rear", "speck", "front"])

            rgba = np.frombuffer(rgba_b, dtype=np.uint8).reshape(h, w, 4)
            owners = np.frombuffer(owners_b, dtype="<u2").reshape(h, w)
            opaque = rgba[..., 3] > 0
            self.assertTrue(np.all(owners[~opaque] == 0))
            self.assertTrue(np.all(owners[opaque] > 0))

            rear_id, speck_id, front_id = parts.index("rear"), parts.index("speck"), parts.index("front")
            # Pixel-center boundaries, hole exclusion, and seed=False fallback exclusion.
            checks = (
                ((2, 2), rear_id),
                ((9, 4), rear_id),
                ((4, 5), front_id),
                ((11, 10), front_id),
                ((5, 6), rear_id),
                ((6, 7), rear_id),
                ((7, 6), front_id),
                ((5, 8), front_id),
                ((6, 11), speck_id),
                ((7, 12), speck_id),
                ((6, 14), front_id),
            )
            for (y, x), expected_id in checks:
                self.assertEqual(owners[y, x], expected_id, f"pixel ({y}, {x})")

            out = tmp / "actor.vxrig"
            res = self._build_recipe(asset_dir, recipe_path, out)
            self.assertEqual(res.returncode, 0, res.stderr or res.stdout)
            self.assertTrue(out.is_file())
            self._check_vxrig(out)

    def test_manifest_path_neutral_output_and_lossless_roundtrip(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            fixture = make_two_layer_fixture(tmp / "layered")
            w, h = fixture["width"], fixture["height"]
            recipe_path = self._write_json(
                tmp / "recipe.json",
                {
                    "version": 1,
                    "size": [w, h],
                    "sha256": fixture["sha256"],
                    "channels": {"ch_yaw": [-1.0, 1.0], "ch_blush": [0.0, 1.0]},
                    "components": [
                        {
                            "type": "pose",
                            "box": [0, 0, w, h],
                            "pivot": [6.0, 5.0],
                            "head_y": 2.0,
                            "neck_y": 5.0,
                            "foot_y": 9.0,
                            "yaw": "ch_yaw",
                            "margin": [0.0, 0.0, 0.0, 0.0],
                        },
                        {
                            "type": "blush",
                            "channel": "ch_blush",
                            "box": [0, 0, 8, 8],
                            "center": [2.5, 2.5],
                            "radius": [3.0, 3.0],
                            "color": [255, 120, 120],
                            "parts": ["body"],
                        },
                    ],
                },
            )

            out1 = tmp / "first.vxrig"
            res1 = self._build_recipe(fixture["root"], recipe_path, out1)
            self.assertEqual(res1.returncode, 0, res1.stderr or res1.stdout)
            self._check_vxrig(out1)

            orig_bytes = out1.read_bytes()
            _, spec, payload = parse_vxrig(orig_bytes)
            self.assertEqual(spec["parts"], fixture["parts"])
            self.assertEqual((len(spec["fields"]), len(spec["overlays"])), (1, 1))

            # Neutral output: field at 0.0 knot is zero; overlay at 0.0 knot uses only tile 0.
            fld = spec["fields"][0]
            zero_idx = fld["axes"][0]["knots"].index(0.0)
            slice_bytes = fld["rect"][2] * fld["rect"][3] * 4
            zero_start = fld["offset"] + zero_idx * slice_bytes
            self.assertEqual(payload[zero_start : zero_start + slice_bytes], b"\x00" * slice_bytes)

            ov = spec["overlays"][0]
            ov_zero_idx = ov["axes"][0]["knots"].index(0.0)
            n_tiles = ((ov["rect"][2] + 7) // 8) * ((ov["rect"][3] + 7) // 8)
            ov_start = ov["offset"] + ov_zero_idx * n_tiles * 4
            self.assertEqual(struct.unpack_from(f"<{n_tiles}I", payload, ov_start), (0,) * n_tiles)

            # Lossless roundtrip: export_motion.py -> rebuild with --motion -> byte-identical.
            exp_dir = tmp / "exported"
            exp = self._run(
                [sys.executable, str(EXPORT_SCRIPT), str(out1), str(exp_dir), "--voxlet", VOXLET_BIN]
            )
            self.assertEqual(exp.returncode, 0, exp.stderr or exp.stdout)

            out2 = tmp / "rebuilt.vxrig"
            res2 = self._run_rig(
                str(fixture["root"]),
                "--motion",
                str(exp_dir / "motion.json"),
                "--out",
                str(out2),
                "--voxlet",
                VOXLET_BIN,
            )
            self.assertEqual(res2.returncode, 0, res2.stderr or res2.stdout)
            self._check_vxrig(out2)
            self.assertEqual(out2.read_bytes(), orig_bytes)

    def test_input_protection_and_path_aliasing(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            asset_dir, recipe_path, _ = self._setup_geom_asset(tmp)
            old_out = tmp / "existing.vxrig"
            old_out.write_bytes(b"KEEP_EXISTING")

            for label, raw, expected in (
                ("bad_root", _recipe(bad_root=1), ("recipe root", "unknown")),
                ("invalid_json", '{"version": 1,', "invalid recipe json"),
            ):
                with self.subTest(protect=label):
                    bad = self._write_json(tmp / f"{label}.json", raw)
                    self._assert_fails_with(self._build_recipe(asset_dir, bad, old_out), expected, label)
                    self.assertEqual(old_out.read_bytes(), b"KEEP_EXISTING")

            src_bytes = (asset_dir / "source.png").read_bytes()
            alias = tmp / "src_link.png"
            alias.symlink_to(asset_dir / "source.png")
            for label, target, fragment in (
                ("source.png", asset_dir / "source.png", "refusing to overwrite input path"),
                ("symlink", alias, "refusing to overwrite non-regular file"),
                ("recipe.json", recipe_path, "refusing to overwrite input path"),
            ):
                with self.subTest(target=label):
                    self._assert_fails_with(
                        self._build_recipe(asset_dir, recipe_path, target), fragment, f"overwrite {label}"
                    )
            self.assertEqual((asset_dir / "source.png").read_bytes(), src_bytes)

    def test_reject_invalid_recipes_and_motion_mix(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            asset_dir, recipe_path, _ = self._setup_geom_asset(tmp)
            out = tmp / "out.vxrig"
            parts = _base_parts()

            cases: list[tuple[str, str | dict[str, Any], str | tuple[str, ...]]] = [
                ("dup_key", '{"version": 1, "version": 1, "size": [16, 16]}', "duplicate json key"),
                ("unknown_root", _recipe(extra=True), ("recipe root", "unknown")),
                (
                    "unknown_part_key",
                    _recipe(
                        parts=[{"id": "a", "z": 0, "paths": ["M 2 2 L 8 2 L 8 10 L 2 10 Z"], "extra": 1}]
                    ),
                    "unknown",
                ),
                (
                    "unknown_component_type",
                    _recipe(parts=parts, components=[{"type": "bogus"}]),
                    "unknown type",
                ),
                (
                    "unknown_channel",
                    _recipe(parts=parts, presets={"p": {"missing_ch": 0.5}}),
                    "unknown channel",
                ),
                (
                    "unused_channel",
                    _recipe(parts=parts, channels={"idle_ch": [-1.0, 1.0]}),
                    "unused channels",
                ),
                (
                    "same_z_overlap",
                    _recipe(
                        parts=[
                            {"id": "a", "z": 1, "paths": ["M 2 2 L 8 2 L 8 10 L 2 10 Z"]},
                            {"id": "b", "z": 1, "paths": ["M 5 4 L 10 4 L 10 12 L 5 12 Z"]},
                        ]
                    ),
                    "same-z overlap",
                ),
                ("sha256_mismatch", _recipe(sha256="0" * 64, parts=parts), "does not match recipe sha256"),
                ("local_overflow", _recipe(local=[0, 0, 99, 99]), "local[2]"),
            ]
            for name, payload, expected in cases:
                with self.subTest(case=name):
                    p = self._write_json(tmp / f"{name}.json", payload)
                    self._assert_fails_with(self._build_recipe(asset_dir, p, out), expected, name)

            # Same-size different source image must fail real sha256 binding.
            alt_dir = tmp / "alt_asset"
            alt_dir.mkdir()
            write_rgba_png(alt_dir / "source.png", 16, 16, _make_geom_source(alt=True).tobytes())
            self._assert_fails_with(
                self._build_recipe(alt_dir, recipe_path, out),
                "does not match recipe sha256",
                "same_size_diff_source_sha",
            )

            res_mix = self._run_rig(
                str(asset_dir),
                "--recipe",
                str(recipe_path),
                "--motion",
                str(recipe_path),
                "--out",
                str(out),
                "--voxlet",
                VOXLET_BIN,
            )
            self._assert_fails_with(res_mix, "not allowed with argument", "--recipe + --motion")


if __name__ == "__main__":
    unittest.main()
