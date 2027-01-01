"""Focused regression guards for the generic recipe compiler (no character assets)."""

from __future__ import annotations

import json
import tempfile
import unittest
from pathlib import Path
from typing import Any

import numpy as np

if __package__:
    from .recipe import codec, compile_recipe, params, partition
    from .test_rig import write_rgba_png
else:
    from recipe import codec, compile_recipe, params, partition
    from test_rig import write_rgba_png


def _writer(channels: dict[str, list[float]]) -> codec.Writer:
    rgba = np.zeros((16, 16, 4), dtype=np.uint8)
    rgba[2:14, 2:14] = (200, 120, 80, 255)
    owner = np.zeros((16, 16), dtype=np.uint16)
    owner[2:14, 2:14] = 1
    return codec.Writer(rgba, owner, ["", "body"], channels, [0, 0, 16, 16], 4)


def _write_asset(root: Path) -> Path:
    img = np.zeros((8, 8, 4), dtype=np.uint8)
    img[1:5, 1:5] = (220, 20, 20, 255)
    img[2:6, 3:7] = (20, 220, 40, 255)
    write_rgba_png(root / "source.png", 8, 8, img.tobytes())
    return root


class GuardTests(unittest.TestCase):
    def test_dead_axis_interaction_quantization_and_overlay(self) -> None:
        w = _writer({"a": [-1.0, 1.0], "b": [0.0, 1.0]})
        box = [0, 0, 16, 16]
        axes = [("a", [-1.0, 0.0, 1.0]), ("b", [0.0, 1.0])]

        with self.assertRaisesRegex(ValueError, r"dead axis.*: b$"):
            w.field(False, box, axes, lambda X, Y, a, b: (np.full_like(X, a), np.zeros_like(Y)))
        self.assertEqual((len(w.fields), len(w.payload)), (0, 0))

        # Pure interaction axis: zero whenever either axis is 0, non-zero only when combined.
        w.field(False, box, axes, lambda X, Y, a, b: (np.full_like(X, a * b * 2.0), np.zeros_like(Y)))
        self.assertEqual(len(w.fields), 1)
        prev_len = len(w.payload)

        # Micro-displacement wiped out by i16*256 quantization must be rejected and rolled back.
        with self.assertRaisesRegex(ValueError, r"dead axis.*: a$"):
            w.field(
                False,
                box,
                [("a", [-1.0, 0.0, 1.0])],
                lambda X, Y, a: (np.full_like(X, a * 1e-4), np.zeros_like(Y)),
            )
        self.assertEqual((len(w.fields), len(w.payload)), (1, prev_len))

        px = np.zeros((8, 8, 4), dtype=np.uint8)
        px[0, 0] = (100, 50, 25, 200)
        with self.assertRaisesRegex(ValueError, r"dead axis.*: b$"):
            w.overlay("ov", [0, 0, 8, 8], axes, lambda a, b: px if a > 0 else None)
        with self.assertRaisesRegex(ValueError, r"dead axis.*: b$"):
            w.overlay("ov0", [0, 0, 8, 8], [("b", [0.0, 1.0])], lambda b: None)
        self.assertEqual((len(w.overlays), len(w.payload)), (0, prev_len))

        # Pure interaction overlay: non-transparent only when both axes are non-zero.
        w.overlay("ov_inter", [0, 0, 8, 8], axes, lambda a, b: px if (a != 0.0 and b != 0.0) else None)
        self.assertEqual(len(w.overlays), 1)

    def test_f32_narrow_channels_unrepresentable_bounds_and_no_dup_knots(self) -> None:
        w = _writer({"narrow": [-1e-30, 1e-30], "one": [0.0, 1e-30], "dup": [0.0, 1.0 + 1e-9]})
        for ch_name in ("narrow", "one"):
            _, knots = params.axis(w, ch_name, 3)
            f32_knots = [float(np.float32(k)) for k in knots]
            self.assertEqual(len(f32_knots), len(set(f32_knots)))
            self.assertTrue(all(a < b for a, b in zip(f32_knots, f32_knots[1:])))
        w.field(
            False,
            [0, 0, 16, 16],
            [params.axis(w, "narrow", 3)],
            lambda X, Y, v: (np.full_like(X, np.sign(v)), np.zeros_like(Y)),
        )

        with self.assertRaisesRegex(ValueError, r"underflows float32"):
            params.f32_number(1e-50, "tiny")
        with self.assertRaisesRegex(ValueError, r"overflows float32"):
            params.f32_number(1e39, "huge")
        with self.assertRaisesRegex(ValueError, r"strictly increasing in float32"):
            w.field(
                False,
                [0, 0, 16, 16],
                [("dup", [0.0, 1.0, 1.0 + 1e-9])],
                lambda X, Y, v: (np.full_like(X, v), np.zeros_like(Y)),
            )

    def test_partition_and_recipe_validation_guards(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = _write_asset(Path(td) / "a")
            valid_parts = [
                {
                    "id": "发.前_1",
                    "z": 1.25,
                    "paths": ["M 1 1 L 7 1 L 7 6 L 1 6 Z"],
                    "filter": {"r_min": 150, "g_max": 50},
                },
                {"id": "面.2", "z": 1.5, "paths": ["M 3 2 L 7 2 L 7 6 L 3 6 Z"]},
            ]
            _, _, _, parts, _, owners_b = partition.partition(root, valid_parts, [8, 8], [])
            self.assertEqual(parts, ["", "发.前_1", "面.2"])
            owners = np.frombuffer(owners_b, dtype="<u2").reshape(8, 8)
            self.assertEqual((int(owners[1, 1]), int(owners[2, 3])), (1, 2))

            part_cases: list[tuple[str, list[dict[str, Any]], str]] = [
                (
                    "bad_filter_key",
                    [{"id": "p", "z": 0, "paths": ["M 1 1 L 6 1 L 6 6 Z"], "filter": {"x_min": 1}}],
                    r"unknown keys",
                ),
                (
                    "bad_filter_hi",
                    [{"id": "p", "z": 0, "paths": ["M 1 1 L 6 1 L 6 6 Z"], "filter": {"r_max": 300}}],
                    r"<= 255",
                ),
                (
                    "bad_filter_inv",
                    [
                        {
                            "id": "p",
                            "z": 0,
                            "paths": ["M 1 1 L 6 1 L 6 6 Z"],
                            "filter": {"r_min": 200, "r_max": 100},
                        }
                    ],
                    r"<=",
                ),
                (
                    "huge_svg_coord",
                    [{"id": "p", "z": 0, "paths": ["M 0 0 L 2000000 0 L 0 4 Z"]}],
                    r"non-finite or >",
                ),
                ("blank_id", [{"id": "  ", "z": 0, "paths": ["M 1 1 L 6 1 L 6 6 Z"]}], r"invalid id"),
                (
                    "dup_id",
                    [
                        {"id": "p", "z": 0, "paths": ["M 1 1 L 4 1 L 4 4 Z"]},
                        {"id": "p", "z": 1, "paths": ["M 3 2 L 6 2 L 6 6 Z"]},
                    ],
                    r"duplicate part id",
                ),
            ]
            for name, pspec, pattern in part_cases:
                with self.subTest(part_case=name), self.assertRaisesRegex(ValueError, pattern):
                    partition.partition(root, pspec, [8, 8], [])

            recipe_cases: list[tuple[str, str, str]] = [
                ("too_deep", '{"a":' * 1200 + "1" + "}" * 1200, r"nesting depth"),
                ("nan_json", '{"version": 1, "size": [8, 8], "step": NaN}', r"non-finite"),
                ("missing_size", '{"version": 1}', r"missing required keys"),
                (
                    "bad_sha",
                    json.dumps({"version": 1, "size": [8, 8], "sha256": "z" * 64}),
                    r"64-character hexadecimal",
                ),
                (
                    "reserved_ch",
                    json.dumps({"version": 1, "size": [8, 8], "channels": {"$wind": [0, 1]}}),
                    r"reserved '\$'",
                ),
            ]
            for name, raw, pattern in recipe_cases:
                p = Path(td) / f"{name}.json"
                p.write_text(raw, encoding="utf-8")
                with self.subTest(recipe_case=name), self.assertRaisesRegex(ValueError, pattern):
                    compile_recipe(p, root, lambda *a, **k: None, [])

        # Composable partial-range channels: [-1, 0] and [0, 1] combined in one field.
        w = _writer({"neg": [-1.0, 0.0], "pos": [0.0, 1.0]})
        w.field(
            False,
            [0, 0, 16, 16],
            [params.axis(w, "neg", 2), params.axis(w, "pos", 2)],
            lambda X, Y, n, p: (np.full_like(X, n + p), np.zeros_like(Y)),
        )
        self.assertEqual(len(w.fields), 1)

    def test_pure_data_authoring_changes_output(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = _write_asset(Path(td) / "a")
            base = {
                "version": 1,
                "size": [8, 8],
                "parts": [{"id": "p", "z": 1, "paths": ["M 1 1 L 7 1 L 7 6 L 1 6 Z"]}],
                "channels": {"bl": [0.0, 1.0]},
                "components": [
                    {
                        "type": "blush",
                        "channel": "bl",
                        "box": [0, 0, 8, 8],
                        "center": [2.0, 2.0],
                        "radius": [2.0, 2.0],
                        "color": [255, 80, 80],
                        "parts": ["p"],
                    }
                ],
            }
            p1, p2 = Path(td) / "r1.json", Path(td) / "r2.json"
            p1.write_text(json.dumps(base), encoding="utf-8")
            alt = json.loads(json.dumps(base))
            alt["components"][0]["color"] = [80, 120, 255]
            p2.write_text(json.dumps(alt), encoding="utf-8")

            r1 = compile_recipe(p1, root, lambda *a, **k: None, [])
            r2 = compile_recipe(p2, root, lambda *a, **k: None, [])
            self.assertEqual(r1[:6], r2[:6])
            self.assertNotEqual(r1[7], r2[7])

    def test_axis_limit_and_field_fp_errors(self) -> None:
        self.assertEqual(codec.MAX_AXIS_SAMPLES, params.MAX_AXIS_SAMPLES)
        w = _writer({"sym": [-1.0, 1.0], "pos": [0.0, 1.0], "asym": [-1.0, 2.0]})
        box = [0, 0, 16, 16]
        with self.assertRaisesRegex(ValueError, rf"<= {params.MAX_AXIS_SAMPLES}"):
            params.axis(w, "pos", params.MAX_AXIS_SAMPLES + 1)
        with self.assertRaisesRegex(ValueError, rf"including zero must be <= {params.MAX_AXIS_SAMPLES}"):
            params.axis(w, "sym", params.MAX_AXIS_SAMPLES)
        self.assertEqual(len(params.axis(w, "pos", params.MAX_AXIS_SAMPLES)[1]), params.MAX_AXIS_SAMPLES)
        self.assertEqual(len(params.axis(w, "asym", params.MAX_AXIS_SAMPLES)[1]), params.MAX_AXIS_SAMPLES)
        self.assertEqual(len(params.axis(w, "sym", 4)[1]), 5)
        with self.assertRaisesRegex(ValueError, r"exceeds limit"):
            w.field(False, box, [params.axis(w, "pos", 65), params.axis(w, "sym", 65)], lambda X, Y, a, b: (X, Y))
        w.field(False, box, [("pos", [0.0, 1.0])], lambda X, Y, v: (np.full_like(X, v), np.zeros_like(Y)))
        prev_len = len(w.payload)
        for name, fn in (
            ("over", lambda X, Y, v: (np.full_like(X, 1e38) * np.float32(v * 10.0), np.zeros_like(Y))),
            ("divide", lambda X, Y, v: (np.full_like(X, v) / np.float32(1.0 - v), np.zeros_like(Y))),
            ("invalid", lambda X, Y, v: (np.zeros_like(X) / np.float32(1.0 - v), np.zeros_like(Y))),
        ):
            with self.subTest(fp=name), self.assertRaisesRegex(ValueError, r"field\[1\]: numerical error"):
                w.field(False, box, [("pos", [0.0, 1.0])], fn)
            self.assertEqual((len(w.fields), len(w.payload)), (1, prev_len))


if __name__ == "__main__":
    unittest.main()
