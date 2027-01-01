from __future__ import annotations

import math
import unittest

import numpy as np

if __package__:
    from .quality.fields import Fields
    from .quality.sweep import sweep_controls
else:
    from quality.fields import Fields
    from quality.sweep import sweep_controls

W, H, STEP = 9, 5, 4
BASE = 6 * W * H


def _pack(samples: list[np.ndarray]) -> bytes:
    return b"".join(np.rint(arr * 256.0).astype("<i2").tobytes(order="C") for arr in samples)


def _const(shape: tuple[int, int, int], dx: float, dy: float) -> np.ndarray:
    return np.broadcast_to(np.array([dx, dy], dtype=np.float32), shape)


def _make_rig() -> tuple[dict, memoryview]:
    # Outer 9x5, step=4 -> (size-1) ceil gives 3x2 grid (rows=2, cols=3).
    # Local 5x5, step=4 -> (size-1) ceil gives 2x2 grid (rows=2, cols=2).
    sh_out, sh_loc = (2, 3, 2), (2, 2, 2)
    f0_samples = [
        _const(sh_out, 0.0, 0.0),
        _const(sh_out, 1.0, 0.0),
        _const(sh_out, 0.0, 3.0),
        _const(sh_out, 2.0, 0.0),
        _const(sh_out, 4.0, 0.0),
        _const(sh_out, 0.0, 6.0),
    ]
    z_loc = np.zeros(sh_loc, dtype=np.float32)
    f1_one = np.array([[[1.0, 0.0], [3.0, 0.0]], [[1.0, 0.0], [3.0, 0.0]]], dtype=np.float32)
    f2_one = np.array([[[0.5, 0.0], [0.5, 0.0]], [[0.5, 0.5], [0.5, 0.5]]], dtype=np.float32)
    b0, b1, b2 = _pack(f0_samples), _pack([z_loc, f1_one]), _pack([z_loc, f2_one])
    payload = memoryview(bytes(BASE) + b0 + b1 + b2)
    spec = {
        "asset": "0" * 64,
        "size": [W, H],
        "local": [0, 0, 5, 5],
        "step": STEP,
        "parts": ["", "p"],
        "channels": {"a": [0.0, 1.0], "b": [0.0, 1.0], "c": [0.0, 1.0], "d": [0.0, 1.0]},
        "fields": [
            {
                "local": False,
                "rect": [0, 0, 3, 2],
                "axes": [{"channel": "a", "knots": [0.0, 1.0]}, {"channel": "b", "knots": [0.0, 0.25, 1.0]}],
                "offset": BASE,
            },
            {
                "local": True,
                "rect": [0, 0, 2, 2],
                "axes": [{"channel": "c", "knots": [0.0, 1.0]}],
                "offset": BASE + len(b0),
            },
            {
                "local": True,
                "rect": [0, 0, 2, 2],
                "axes": [{"channel": "d", "knots": [0.0, 1.0]}],
                "offset": BASE + len(b0) + len(b1),
            },
        ],
        "overlays": [],
        "springs": [],
        "presets": {},
        "visemes": {},
    }
    return spec, payload


class QualityFieldsTest(unittest.TestCase):
    def test_grid_shape_last_axis_fastest_nonuniform_and_additive_local(self) -> None:
        spec, payload = _make_rig()
        fields = Fields(spec, payload)

        # (a=0.5, b=0.5) on nonuniform b=[0, 0.25, 1] blends samples 1,2,4,5
        # with weights 1/3, 1/6, 1/3, 1/6 -> dx=5/3, dy=1.5.
        outer = fields.evaluate({"a": 0.5, "b": 0.5}, False)
        self.assertEqual(outer.shape, (2, 3, 2))
        self.assertEqual(outer.dtype, np.float32)
        np.testing.assert_allclose(outer[..., 0], 5.0 / 3.0, atol=1e-4)
        np.testing.assert_allclose(outer[..., 1], 1.5, atol=1e-4)

        local = fields.evaluate({"c": 1.0, "d": 1.0}, True)
        self.assertEqual(local.shape, (2, 2, 2))
        self.assertEqual(local.dtype, np.float32)
        expected = np.array([[[1.5, 0.0], [3.5, 0.0]], [[1.5, 0.5], [3.5, 0.5]]], dtype=np.float32)
        np.testing.assert_allclose(local, expected, atol=1e-4)

    def test_boundary_gradient_contributors(self) -> None:
        spec, payload = _make_rig()
        fields = Fields(spec, payload)
        # 2x2 local nodes have only one 1x1 cell at origin (0, 0); field 1 > field 2.
        ranked = fields.contributors({"c": 1.0, "d": 1.0}, True, 0, 0)
        self.assertEqual([item["field"] for item in ranked], [1, 2])
        self.assertEqual(ranked[0]["channels"], {"c": 1.0})
        self.assertEqual(ranked[1]["channels"], {"d": 1.0})
        self.assertAlmostEqual(ranked[0]["gradient"], 0.5, places=5)
        self.assertAlmostEqual(ranked[1]["gradient"], 0.125, places=5)
        for bad_gx, bad_gy in ((1, 1), (1, 0), (0, 1)):
            with self.assertRaises(ValueError):
                fields.contributors({"c": 1.0, "d": 1.0}, True, bad_gx, bad_gy)

    def test_contributors_bilinear_uv_and_bounds(self) -> None:
        base = 6 * 5 * 5
        br_only = _pack([_const((1, 1, 2), 0.0, 0.0), _const((1, 1, 2), 4.0, 0.0)])
        spec = {
            "asset": "0" * 64,
            "size": [5, 5],
            "local": [0, 0, 5, 5],
            "step": 4,
            "parts": ["", "p"],
            "channels": {"a": [0.0, 1.0]},
            "fields": [
                {
                    "local": False,
                    "rect": [1, 1, 1, 1],
                    "axes": [{"channel": "a", "knots": [0.0, 1.0]}],
                    "offset": base,
                },
            ],
            "overlays": [],
            "springs": [],
            "presets": {},
            "visemes": {},
        }
        fields = Fields(spec, memoryview(bytes(base) + br_only))

        # Only bottom-right corner (1, 1) is non-zero; (0, 0) has zero gradient, (1, 1) has sqrt(2).
        self.assertEqual(fields.contributors({"a": 1.0}, False, 0, 0), [])
        self.assertEqual(fields.contributors({"a": 1.0}, False, 0, 0, 0.0, 0.0), [])

        at_br = fields.contributors({"a": 1.0}, False, 0, 0, 1.0, 1.0)
        self.assertEqual([item["field"] for item in at_br], [0])
        self.assertAlmostEqual(at_br[0]["gradient"], math.sqrt(2.0), places=5)

        at_mid = fields.contributors({"a": 1.0}, False, 0, 0, 0.5, 0.5)
        self.assertEqual([item["field"] for item in at_mid], [0])
        self.assertAlmostEqual(at_mid[0]["gradient"], math.sqrt(0.5), places=5)

        for bad_u, bad_v in (
            (-0.1, 0.0),
            (1.1, 0.0),
            (0.0, -0.1),
            (0.0, 1.1),
            (float("nan"), 0.0),
            (0.0, float("inf")),
            (True, 0.0),
        ):
            with self.assertRaises(ValueError):
                fields.contributors({"a": 1.0}, False, 0, 0, bad_u, bad_v)

    def test_non_divisible_step_end_grid_and_one_pixel_dim(self) -> None:
        # 10x6 with step=4 -> ceil((10-1)/4)+1=4 cols, ceil((6-1)/4)+1=3 rows.
        base, axes = 6 * 10 * 6, [{"channel": "a", "knots": [0.0, 1.0]}]
        end_cell = _pack([_const((1, 1, 2), 0.0, 0.0), _const((1, 1, 2), 1.5, -0.5)])
        loc_grid = _pack([_const((2, 3, 2), 0.0, 0.0), _const((2, 3, 2), 0.25, 0.75)])
        spec = {
            "asset": "0" * 64,
            "size": [10, 6],
            "local": [0, 0, 6, 2],
            "step": 4,
            "parts": ["", "p"],
            "channels": {"a": [0.0, 1.0]},
            "fields": [
                {"local": False, "rect": [3, 2, 1, 1], "axes": axes, "offset": base},
                {"local": True, "rect": [0, 0, 3, 2], "axes": axes, "offset": base + len(end_cell)},
            ],
            "overlays": [],
            "springs": [],
            "presets": {},
            "visemes": {},
        }
        fields = Fields(spec, memoryview(bytes(base) + end_cell + loc_grid))
        outer = fields.evaluate({"a": 1.0}, False)
        self.assertEqual(outer.shape, (3, 4, 2))
        np.testing.assert_allclose(outer[2, 3], [1.5, -0.5], atol=1e-4)
        local = fields.evaluate({"a": 1.0}, True)
        self.assertEqual(local.shape, (2, 3, 2))
        np.testing.assert_allclose(local[1, 2], [0.25, 0.75], atol=1e-4)

        # 1-pixel width/local dims: 1x6 -> (3, 1), 1x1 -> (1, 1); valid fields, no 2x2 cell.
        base1 = 6 * 1 * 6
        b_out = _pack([_const((3, 1, 2), 0.0, 0.0), _const((3, 1, 2), 2.0, -1.0)])
        b_loc = _pack([_const((1, 1, 2), 0.0, 0.0), _const((1, 1, 2), 0.5, 0.25)])
        spec1 = {
            **spec,
            "size": [1, 6],
            "local": [0, 0, 1, 1],
            "fields": [
                {"local": False, "rect": [0, 0, 1, 3], "axes": axes, "offset": base1},
                {"local": True, "rect": [0, 0, 1, 1], "axes": axes, "offset": base1 + len(b_out)},
            ],
        }
        f1 = Fields(spec1, memoryview(bytes(base1) + b_out + b_loc))
        self.assertEqual(f1.evaluate({"a": 1.0}, False).shape, (3, 1, 2))
        np.testing.assert_allclose(f1.evaluate({"a": 1.0}, True), [[[0.5, 0.25]]], atol=1e-4)
        for is_local in (False, True):
            with self.assertRaises(ValueError):
                f1.contributors({"a": 1.0}, is_local, 0, 0)

    def test_truncated_payload_and_invalid_controls(self) -> None:
        spec, payload = _make_rig()
        with self.assertRaises(ValueError):
            Fields(spec, payload[:-2]).evaluate({"d": 1.0}, True)

        fields = Fields(spec, payload)
        for bad in ({"a": float("nan")}, {"a": float("inf")}):
            with self.assertRaises(ValueError):
                fields.evaluate(bad, False)

    def test_sweep_per_field_dedup_and_limit(self) -> None:
        spec, _ = _make_rig()
        spec["fields"].append(
            {
                "local": True,
                "rect": [0, 0, 2, 2],
                "axes": [{"channel": "c", "knots": [0.0, 1.0]}],
                "offset": BASE,
            }
        )
        combos = sweep_controls(spec)
        # Per-field unique states: 6 (a,b) + 1 (c=1) + 1 (d=1) = 8, not Cartesian 24.
        canon = {tuple(sorted((k, float(v)) for k, v in item.items() if v != 0.0)) for item in combos}
        self.assertEqual(len(combos), 8)
        self.assertEqual(len(canon), 8)
        self.assertTrue(
            all(
                not (any(k in ("a", "b") for k, _ in c) and any(k in ("c", "d") for k, _ in c)) for c in canon
            )
        )

        knots17 = [i / 16.0 for i in range(17)]
        over_axes = [{"channel": ch, "knots": knots17} for ch in ("a", "b", "c")]
        over_spec = {
            **spec,
            "fields": [{"local": False, "rect": [0, 0, 3, 2], "axes": over_axes, "offset": BASE}],
        }
        with self.assertRaises(ValueError):
            sweep_controls(over_spec)


if __name__ == "__main__":
    unittest.main()
