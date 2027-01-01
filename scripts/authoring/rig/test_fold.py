"""Unit tests for extremum fold warnings in `rig.recipe.codec`."""

from __future__ import annotations

import unittest
import warnings

import numpy as np

if __package__:
    from .recipe import pose
    from .recipe.codec import Writer
else:
    from recipe import pose
    from recipe.codec import Writer


def _make_writer(
    w: int = 24,
    h: int = 24,
    local: tuple[int, int, int, int] = (3, 3, 18, 18),
    step: int = 3,
    channels: dict[str, list[float]] | None = None,
) -> Writer:
    rgba = np.zeros((h, w, 4), dtype=np.uint8)
    owner = np.zeros((h, w), dtype=np.uint16)
    return Writer(rgba, owner, ["", "body"], channels or {"x": [-1.0, 1.0]}, list(local), step)


class FoldWarningTests(unittest.TestCase):
    def test_linear_translation_no_warning(self) -> None:
        w = _make_writer()
        with warnings.catch_warnings(record=True) as caught:
            warnings.simplefilter("always")
            w.field(
                False,
                [0, 0, 24, 24],
                [("x", [-1.0, 0.0, 1.0])],
                lambda X, Y, v: (np.full_like(X, 2.0 * v), np.zeros_like(Y)),
            )
        self.assertEqual(caught, [])

    def test_local_interior_fold_warns_once(self) -> None:
        w = _make_writer()
        with warnings.catch_warnings(record=True) as caught:
            warnings.simplefilter("always")
            w.field(
                True,
                [3, 3, 21, 21],
                [("x", [-1.0, 0.0, 1.0])],
                lambda X, Y, v: (-1.5 * (X - 12.0) * v, np.zeros_like(Y)),
            )
        self.assertEqual(len(caught), 1)
        self.assertIs(caught[0].category, UserWarning)
        msg = str(caught[0].message)
        self.assertIn("x=", msg)
        self.assertIn("transparent", msg)

    def test_combined_axes_fold_warns_once_when_single_axes_safe(self) -> None:
        w = _make_writer(channels={"a": [-1.0, 1.0], "b": [-1.0, 1.0]})

        def fn(X: np.ndarray, Y: np.ndarray, a: float, b: float) -> tuple[np.ndarray, np.ndarray]:
            return -0.6 * (X - 12.0) * (a + b), np.zeros_like(Y)

        with warnings.catch_warnings(record=True) as caught:
            warnings.simplefilter("always")
            w.field(
                True,
                [3, 3, 21, 21],
                [("a", [-1.0, 0.0, 1.0]), ("b", [-1.0, 0.0, 1.0])],
                fn,
            )
        self.assertEqual(len(caught), 1)
        self.assertIs(caught[0].category, UserWarning)
        msg = str(caught[0].message)
        self.assertIn("a=1, b=1", msg)
        self.assertIn("det=-", msg)
        self.assertIn("grid (", msg)
        self.assertIn("transparent", msg)

    def test_boundary_seam_fold_and_binary_unchanged(self) -> None:
        w = _make_writer()

        def fn(X: np.ndarray, Y: np.ndarray, v: float) -> tuple[np.ndarray, np.ndarray]:
            return np.full_like(X, 4.0 * v), np.zeros_like(Y)

        with warnings.catch_warnings(record=True) as caught:
            warnings.simplefilter("always")
            w.field(False, [6, 6, 15, 15], [("x", [-1.0, 0.0, 1.0])], fn)
        self.assertEqual(len(caught), 1)
        self.assertIs(caught[0].category, UserWarning)

        # Verify quantized payload bytes are unaffected by diagnostics.
        expected = np.stack(
            [np.rint(np.full((4, 4), 4.0 * v) * 256.0).astype("<i2") for v in (-1.0, 0.0, 1.0)]
        )
        zeros = np.zeros_like(expected)
        raw = np.stack([expected, zeros], axis=-1).tobytes()
        self.assertEqual(bytes(w.payload), raw)

    def test_pose_interior_top_guard_zeroes_top_edge(self) -> None:
        rgba = np.zeros((128, 128, 4), dtype=np.uint8)
        owner = np.zeros((128, 128), dtype=np.uint16)
        w = Writer(
            rgba, owner, ["", "body"], {"roll": [-1.0, 1.0], "breath": [-1.0, 1.0]}, [0, 0, 128, 128], 2
        )
        cfg = {
            "box": [24, 24, 104, 104],
            "pivot": [64, 60],
            "head_y": 52,
            "neck_y": 62,
            "foot_y": 96,
            "roll": "roll",
            "roll_deg": 5.0,
            "breath": "breath",
            "breath_lift": 2.5,
            "breath_expand": 1.8,
            "breath_head": 1.5,
            "chest_center": [64, 76],
            "chest_radius": [18, 14],
        }
        with warnings.catch_warnings(record=True) as caught:
            warnings.simplefilter("always")
            pose.register(w, cfg)
        self.assertEqual(caught, [])
        self.assertEqual(len(w.fields), 2)

        base_end = w.width * w.height * 6
        for field in w.fields:
            _, _, nx, ny = field["rect"]
            knots = field["axes"][0]["knots"]
            off = field["offset"] - base_end
            raw = memoryview(w.payload)[off : off + len(knots) * ny * nx * 4]
            disp = np.frombuffer(raw, dtype="<i2").reshape(len(knots), ny, nx, 2)
            for idx in (0, len(knots) - 1):
                self.assertTrue(np.all(disp[idx, 0, :, :] == 0))
                self.assertTrue(np.any(disp[idx, 1:-1, 1:-1, :] != 0))

        X = np.array([[40.0, 60.0], [40.0, 60.0]], dtype=np.float32)
        Y = np.array([[0.0, 0.0], [20.0, 20.0]], dtype=np.float32)
        g0, top0 = pose._box_guards(X, Y, (0, 0, 100, 100), (0.0, 10.0, 0.0, 0.0))
        self.assertTrue(np.all(g0[0] == 1.0))
        self.assertTrue(np.all(top0[0] == 0.0))
        gm, topm = pose._box_guards(X, Y + 24.0, (0, 24, 100, 100), (0.0, 0.0, 0.0, 0.0))
        self.assertTrue(np.all(gm[0] == 1.0))
        self.assertTrue(np.all(topm[0] == 1.0))


if __name__ == "__main__":
    unittest.main()
