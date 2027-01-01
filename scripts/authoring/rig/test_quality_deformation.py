from __future__ import annotations

import unittest

import numpy as np

if __package__:
    from .quality.deformation import analyze_deformation
else:
    from quality.deformation import analyze_deformation


def _spec(w: int = 3, h: int = 3, step: int = 1) -> dict:
    return {
        "asset": "test",
        "size": [w, h],
        "parts": ["", "body"],
        "local": [0, 0, w, h],
        "step": step,
        "channels": {"c": [-1.0, 1.0]},
        "fields": [],
        "overlays": [],
        "springs": [],
        "presets": {},
        "visemes": {},
    }


def _canvas(w: int = 3, h: int = 3, alpha: int = 255) -> tuple[np.ndarray, np.ndarray]:
    rgba = np.zeros((h, w, 4), dtype=np.uint8)
    rgba[..., 3] = alpha
    owners = np.ones((h, w), dtype=np.uint16)
    return rgba, owners


def _linear(rows: int, cols: int, kx: float = 0.0, tx: float = 0.0, ty: float = 0.0) -> np.ndarray:
    arr = np.zeros((rows, cols, 2), dtype=np.float32)
    arr[:, :, 0] = np.arange(cols, dtype=np.float32)[None, :] * kx + tx
    arr[:, :, 1] = ty
    return arr


class _FakeFields:
    def __init__(self, fn, contrib_fn=None) -> None:
        self._fn = fn
        self._contrib_fn = contrib_fn

    def evaluate(self, controls: dict, local: bool) -> np.ndarray:
        return np.asarray(self._fn(controls, local), dtype=np.float32)

    def contributors(
        self,
        controls: dict,
        local: bool,
        gx: int,
        gy: int,
        u: float = 0.0,
        v: float = 0.0,
    ) -> list[dict]:
        if self._contrib_fn is not None:
            return self._contrib_fn(controls, local, gx, gy, u, v)
        return [{"field": 0, "channels": dict(controls), "gradient": 1.0}]


class TestQualityDeformation(unittest.TestCase):
    def _run(
        self, fn, clips, w: int = 3, h: int = 3, rgba=None, owners=None, contrib_fn=None, spec=None
    ) -> dict:
        if rgba is None or owners is None:
            rgba, owners = _canvas(w, h)
        return analyze_deformation(spec or _spec(w, h), rgba, owners, _FakeFields(fn, contrib_fn), clips)

    def test_fold_low_over_limit_and_translation(self) -> None:
        cases = [
            ("fold", -1.0, 0.0, (1, 0, 0), 0.0, 0.0),
            ("low", -0.9, 0.0, (0, 0, 1), 0.1, 0.1),
            ("over", 1.5, 0.0, (0, 1, 0), 2.5, 2.5),
            ("shift", 0.0, 3.0, (0, 0, 0), 1.0, 1.0),
        ]
        for name, kx, tx, expected, min_d, max_d in cases:
            with self.subTest(name=name):
                res = self._run(
                    lambda _c, loc, kx=kx, tx=tx: _linear(3, 3, 0.0 if loc else kx, tx, -tx),
                    [(name, [{"c": 1.0}])],
                )
                self.assertEqual(res["frames"], 1)
                self.assertEqual(
                    (res["fold_frames"], res["over_limit_frames"], res["low_frames"]),
                    expected,
                )
                clip = res["clips"][0]
                self.assertEqual(clip["name"], name)
                self.assertAlmostEqual(clip["outer"]["min_det"], min_d, places=5)
                self.assertAlmostEqual(clip["outer"]["max_det"], max_d, places=5)
                if any(expected):
                    self.assertGreaterEqual(len(res["findings"]), 1)
                    f0 = res["findings"][0]
                    self.assertIn(f0["severity"], ("error", "review"))
                    self.assertTrue(f0["code"] and f0["message"] and f0["hint"])
                else:
                    self.assertEqual(res["findings"], [])

    def test_transparent_cells_excluded(self) -> None:
        rgba, owners = _canvas(3, 3, alpha=0)
        res = self._run(
            lambda _c, _loc: _linear(3, 3, kx=-1.0),
            [("empty", [{"c": 1.0}])],
            rgba=rgba,
            owners=owners,
        )
        self.assertEqual((res["fold_frames"], res["over_limit_frames"], res["low_frames"]), (0, 0, 0))
        self.assertIsNone(res["clips"][0]["outer"]["min_det"])
        self.assertIsNone(res["clips"][0]["outer"]["max_det"])
        self.assertEqual(res["findings"], [])

    def test_last_cell_and_outer_local_overlap_counted_once(self) -> None:
        rgba, owners = _canvas(3, 3, alpha=0)
        rgba[1:, 1:, 3] = 255
        res = self._run(
            lambda _c, _loc: _linear(3, 3, kx=-1.0),
            [("both", [{"c": 1.0}])],
            rgba=rgba,
            owners=owners,
        )
        clip = res["clips"][0]
        self.assertEqual(clip["outer"]["fold_frames"], 1)
        self.assertEqual(clip["local"]["fold_frames"], 1)
        self.assertEqual(clip["fold_frames"], 1)
        self.assertEqual(res["fold_frames"], 1)

    def test_clips_independent(self) -> None:
        res = self._run(
            lambda c, loc: _linear(3, 3, 0.0 if loc else c.get("c", 0.0)),
            [("a", [{"c": -1.0}]), ("b", [{"c": 1.5}])],
        )
        self.assertEqual((res["frames"], res["fold_frames"], res["over_limit_frames"]), (2, 1, 1))
        self.assertEqual(
            (res["clips"][0]["name"], res["clips"][0]["fold_frames"], res["clips"][0]["over_limit_frames"]),
            ("a", 1, 0),
        )
        self.assertEqual(
            (res["clips"][1]["name"], res["clips"][1]["fold_frames"], res["clips"][1]["over_limit_frames"]),
            ("b", 0, 1),
        )

    def test_single_row_grid(self) -> None:
        res = self._run(
            lambda _c, _loc: _linear(1, 3, kx=-1.0),
            [("row", [{"c": 1.0}])],
            w=3,
            h=1,
        )
        self.assertEqual(
            (res["frames"], res["fold_frames"], res["over_limit_frames"], res["low_frames"]),
            (1, 0, 0, 0),
        )
        self.assertIsNone(res["clips"][0]["outer"]["min_det"])
        self.assertIsNone(res["clips"][0]["outer"]["max_det"])
        self.assertEqual(res["findings"], [])

    def test_visible_corner_and_cell_xy(self) -> None:
        spec = _spec(2, 2)
        spec["parts"] = ["", "hidden", "visible"]
        for x, y in ((1, 0), (0, 1), (1, 1)):
            with self.subTest(corner=(x, y)):
                rgba, owners = _canvas(2, 2, alpha=0)
                owners[0, 0] = 1
                rgba[y, x, 3] = 180
                owners[y, x] = 2
                res = self._run(
                    lambda _c, loc: _linear(2, 2, 0.0 if loc else -1.0),
                    [("corner", [{"c": 1.0}])],
                    w=2,
                    h=2,
                    rgba=rgba,
                    owners=owners,
                    spec=spec,
                )
                self.assertEqual(len(res["findings"]), 1)
                f0 = res["findings"][0]
                self.assertEqual(f0["severity"], "error")
                self.assertEqual(f0["xy"], [x, y])
                self.assertEqual(f0["cell_xy"], [0, 0])
                self.assertEqual(f0["part"], "visible")
                self.assertEqual(f0["alpha"], 180)

    def test_active_layer_invalid_grid_or_nonfinite_raises(self) -> None:
        nan_disp = _linear(3, 3)
        nan_disp[0, 1, 0] = np.nan
        inf_disp = _linear(3, 3)
        inf_disp[1, 0, 1] = np.inf
        cases = [
            ("bad_shape", lambda _c, loc: _linear(3, 3) if loc else _linear(2, 2)),
            ("nan_grad", lambda _c, loc: _linear(3, 3) if loc else nan_disp),
            ("inf_grad", lambda _c, loc: _linear(3, 3) if loc else inf_disp),
        ]
        for name, fn in cases:
            with self.subTest(case=name):
                with np.errstate(invalid="raise", over="raise"), self.assertRaises(ValueError):
                    self._run(fn, [(name, [{"c": 1.0}])])

    def test_same_channel_different_field_indices_keep_separate_samples(self) -> None:
        def contrib_fn(
            c: dict, _loc: bool, _gx: int, _gy: int, _u: float = 0.0, _v: float = 0.0
        ) -> list[dict]:
            return [{"field": 0 if c["c"] < 0.75 else 1, "channels": dict(c), "gradient": 1.0}]

        res = self._run(
            lambda _c, loc: _linear(3, 3, 0.0 if loc else -1.0),
            [("dup", [{"c": 0.5}, {"c": 1.0}])],
            contrib_fn=contrib_fn,
        )
        self.assertEqual(res["fold_frames"], 2)
        self.assertEqual(len(res["findings"]), 2)
        self.assertEqual(sorted(f["contributors"][0]["field"] for f in res["findings"]), [0, 1])

    def test_bottom_right_corner_only_fold(self) -> None:
        disp = np.zeros((2, 2, 2), dtype=np.float32)
        disp[1, 1] = (-0.6, -0.6)
        calls: list[tuple[bool, int, int, float, float]] = []

        def contrib_fn(c: dict, loc: bool, gx: int, gy: int, u: float = 0.0, v: float = 0.0) -> list[dict]:
            calls.append((loc, gx, gy, u, v))
            return [{"field": 0, "channels": dict(c), "gradient": 1.0}]

        res = self._run(
            lambda _c, loc: np.zeros((2, 2, 2), dtype=np.float32) if loc else disp,
            [("br", [{"c": 1.0}])],
            w=2,
            h=2,
            contrib_fn=contrib_fn,
        )
        self.assertEqual((res["fold_frames"], res["over_limit_frames"], res["low_frames"]), (1, 0, 0))
        self.assertAlmostEqual(res["clips"][0]["outer"]["min_det"], -0.2, places=5)
        self.assertAlmostEqual(res["clips"][0]["outer"]["max_det"], 1.0, places=5)
        f0 = res["findings"][0]
        self.assertEqual((f0["cell_xy"], f0["sample_uv"]), ([0, 0], [1.0, 1.0]))
        self.assertEqual(calls, [(False, 0, 0, 1.0, 1.0)])

    def test_interior_particle_with_transparent_corners(self) -> None:
        spec = _spec(3, 3, step=2)
        spec["parts"] = ["", "unused", "core"]
        rgba, owners = _canvas(3, 3, alpha=0)
        rgba[1, 1, 3], owners[1, 1] = 200, 2
        res = self._run(
            lambda _c, loc: np.zeros((2, 2, 2), dtype=np.float32) if loc else _linear(2, 2, kx=-2.0),
            [("inside", [{"c": 1.0}])],
            w=3,
            h=3,
            rgba=rgba,
            owners=owners,
            spec=spec,
        )
        self.assertEqual(res["fold_frames"], 1)
        f0 = res["findings"][0]
        self.assertEqual((f0["xy"], f0["cell_xy"], f0["part"], f0["alpha"]), ([1, 1], [0, 0], "core", 200))
        self.assertEqual(len(f0["sample_uv"]), 2)

    def test_truncated_last_cell_no_false_positive(self) -> None:
        disp = np.zeros((2, 2, 2), dtype=np.float32)
        disp[1, 1] = (-2.4, -2.4)
        res = self._run(
            lambda _c, loc: np.zeros((2, 2, 2), dtype=np.float32) if loc else disp,
            [("trunc", [{"c": 1.0}])],
            w=3,
            h=3,
            spec=_spec(3, 3, step=4),
        )
        self.assertEqual((res["fold_frames"], res["over_limit_frames"], res["low_frames"]), (0, 0, 0))
        self.assertAlmostEqual(res["clips"][0]["outer"]["min_det"], 0.4, places=5)
        self.assertAlmostEqual(res["clips"][0]["outer"]["max_det"], 1.0, places=5)
        self.assertEqual(res["findings"], [])

    def test_local_origin_offset(self) -> None:
        spec = _spec(6, 6, step=2)
        spec["local"] = [2, 3, 3, 3]
        rgba, owners = _canvas(6, 6, alpha=0)
        rgba[4, 3, 3], owners[4, 3] = 220, 1
        loc_disp = np.zeros((2, 2, 2), dtype=np.float32)
        loc_disp[1, 1] = (-1.2, -1.2)
        calls: list[tuple[bool, int, int, float, float]] = []

        def contrib_fn(c: dict, loc: bool, gx: int, gy: int, u: float = 0.0, v: float = 0.0) -> list[dict]:
            calls.append((loc, gx, gy, u, v))
            return [{"field": 0, "channels": dict(c), "gradient": 1.0}]

        res = self._run(
            lambda _c, loc: loc_disp if loc else np.zeros((4, 4, 2), dtype=np.float32),
            [("loc", [{"c": 1.0}])],
            w=6,
            h=6,
            rgba=rgba,
            owners=owners,
            contrib_fn=contrib_fn,
            spec=spec,
        )
        self.assertEqual(
            (res["clips"][0]["outer"]["fold_frames"], res["clips"][0]["local"]["fold_frames"]),
            (0, 1),
        )
        f0 = res["findings"][0]
        self.assertEqual(
            (f0["layer"], f0["xy"], f0["cell_xy"], f0["sample_uv"]),
            ("local", [3, 4], [2, 3], [1.0, 1.0]),
        )
        self.assertEqual(calls, [(True, 0, 0, 1.0, 1.0)])

    def test_worst_controls_tracks_worst_frame_and_drops_zeros(self) -> None:
        frames = [
            {"c": -1.2, "aux": 0.5, "z": 0.0},
            {"c": -1.5, "jaw": 0.25, "yaw": -0.4, "z_int": 0, "z_float": 0.0, "z_neg": -0.0},
            {"c": -1.1, "other": 0.8, "z": 0.0},
        ]

        def contrib_fn(
            c: dict, _loc: bool, _gx: int, _gy: int, _u: float = 0.0, _v: float = 0.0
        ) -> list[dict]:
            return [{"field": 0, "channels": {"c": c["c"]}, "gradient": 1.0}]

        res = self._run(
            lambda c, loc: _linear(3, 3, 0.0 if loc else c["c"]),
            [("merge", frames)],
            contrib_fn=contrib_fn,
        )
        self.assertEqual(res["fold_frames"], 3)
        self.assertEqual(len(res["findings"]), 1)
        f0 = res["findings"][0]
        self.assertEqual(
            (f0["first_frame"], f0["last_frame"], f0["frame_count"], f0["worst_frame"]),
            (0, 2, 3, 1),
        )
        self.assertEqual(f0["worst_controls"], {"c": -1.5, "jaw": 0.25, "yaw": -0.4})


if __name__ == "__main__":
    unittest.main()
