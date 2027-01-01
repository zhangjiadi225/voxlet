from __future__ import annotations

import struct
import unittest

import numpy as np

if __package__:
    from .recipe.codec import Writer
else:
    from recipe.codec import Writer


def _make_writer(step: int = 3) -> Writer:
    rgba = np.zeros((16, 16, 4), dtype=np.uint8)
    owner = np.ones((16, 16), dtype=np.uint16)
    parts = ["", "body", "head"]
    channels = {"x": [-1.0, 1.0], "y": [0.0, 1.0], "z": [-0.5, 0.5]}
    return Writer(rgba, owner, parts, channels, [4, 4, 8, 8], step)


class CodecWriterTest(unittest.TestCase):
    def test_outer_and_local_grid_alignment_rect_and_boundary_clamp(self) -> None:
        w = _make_writer(step=3)
        seen: list[tuple[str, np.ndarray, np.ndarray]] = []

        def record(tag: str):
            def fn(X: np.ndarray, Y: np.ndarray, v: float):
                if v == 0.0:
                    seen.append((tag, X.copy(), Y.copy()))
                return np.full_like(X, v), np.zeros_like(Y)

            return fn

        # Outer 16x16, step=3 -> outer grid 6x6; box [2, 3, 9, 8] -> ix=0..3, iy=1..3
        w.field(False, [2, 3, 9, 8], [("y", [0.0, 1.0])], record("outer"))
        # Local [4, 4, 8, 8], step=3 -> inner grid 4x4; box [4, 5, 11, 10] -> ix=0..2, iy=0..2
        w.field(True, [4, 5, 11, 10], [("y", [0.0, 1.0])], record("local_mid"))
        # Local boundary box [7, 7, 12, 12] -> ix=1..3, iy=1..3, last coord clamped to 11
        w.field(True, [7, 7, 12, 12], [("y", [0.0, 1.0])], record("local_edge"))

        self.assertEqual(len(w.fields), 3)
        self.assertEqual(w.fields[0]["rect"], [0, 1, 4, 3])
        self.assertEqual(w.fields[1]["rect"], [0, 0, 3, 3])
        self.assertEqual(w.fields[2]["rect"], [1, 1, 3, 3])

        expected_coords = {
            "outer": ([0.0, 3.0, 6.0, 9.0], [3.0, 6.0, 9.0]),
            "local_mid": ([4.0, 7.0, 10.0], [4.0, 7.0, 10.0]),
            "local_edge": ([7.0, 10.0, 11.0], [7.0, 10.0, 11.0]),
        }
        for tag, X, Y in seen:
            xs, ys = expected_coords[tag]
            self.assertEqual(X.dtype, np.float32)
            self.assertEqual(Y.dtype, np.float32)
            self.assertEqual(X.shape, (len(ys), len(xs)))
            self.assertEqual(Y.shape, (len(ys), len(xs)))
            # Verify (y, x) array layout: X varies along columns, Y varies along rows
            np.testing.assert_array_equal(X[0, :], np.array(xs, dtype=np.float32))
            np.testing.assert_array_equal(Y[:, 0], np.array(ys, dtype=np.float32))
            np.testing.assert_array_equal(X[-1, :], X[0, :])
            np.testing.assert_array_equal(Y[:, -1], Y[:, 0])

        with self.assertRaises(ValueError):
            w.field(True, [0, 4, 8, 8], [("y", [0.0, 1.0])], record("bad"))

    def test_multi_axis_order_xy_layout_real_bytes_and_offsets(self) -> None:
        w = _make_writer(step=4)
        base_end = w.width * w.height * 6
        order: list[tuple[float, float]] = []

        def fn(X: np.ndarray, Y: np.ndarray, vx: float, vy: float):
            order.append((vx, vy))
            # Encode grid coordinates into (dx, dy) to verify x,y cell order in bytes
            dx = vx * (1.5 + X * 0.25)
            dy = -vy * (0.25 + Y * 0.125)
            return dx, dy

        axes = [("x", [-1.0, 0.0, 1.0]), ("y", [0.0, 1.0])]
        # Outer box [0, 0, 8, 8], step=4 -> rect [0, 0, 3, 3] (xs=[0,4,8], ys=[0,4,8])
        w.field(False, [0, 0, 8, 8], axes, fn)

        expected_order = [
            (-1.0, 0.0),
            (-1.0, 1.0),
            (0.0, 0.0),
            (0.0, 1.0),
            (1.0, 0.0),
            (1.0, 1.0),
        ]
        self.assertEqual(order, expected_order)

        entry = w.fields[0]
        self.assertEqual(entry["rect"], [0, 0, 3, 3])
        self.assertEqual(entry["offset"], base_end)

        nx, ny = 3, 3
        n_pts = nx * ny
        expected_bytes = len(expected_order) * n_pts * 4
        payload = bytes(w.payload)
        self.assertEqual(len(payload), expected_bytes)

        rel_offset = int(entry["offset"]) - base_end
        vals = struct.unpack_from(f"<{len(expected_order) * n_pts * 2}h", payload, rel_offset)

        # Sample 5: (vx=1.0, vy=1.0)
        # Cell (row=0, col=2) -> X=8, Y=0 -> dx=3.5 (896), dy=-0.25 (-64)
        # Cell (row=2, col=0) -> X=0, Y=8 -> dx=1.5 (384), dy=-1.25 (-320)
        s5_base = 5 * n_pts * 2
        idx_r0_c2 = s5_base + (0 * nx + 2) * 2
        idx_r2_c0 = s5_base + (2 * nx + 0) * 2
        self.assertEqual((vals[idx_r0_c2], vals[idx_r0_c2 + 1]), (896, -64))
        self.assertEqual((vals[idx_r2_c0], vals[idx_r2_c0 + 1]), (384, -320))

        # Sample 2: (0.0, 0.0) -> all zeros
        s2_base = 2 * n_pts * 2
        self.assertTrue(all(v == 0 for v in vals[s2_base : s2_base + n_pts * 2]))

        # Second field offset advances by exact motion byte count
        w.field(
            True,
            [4, 4, 8, 8],
            [("z", [-0.5, 0.0, 0.5])],
            lambda X, Y, vz: (np.full_like(X, vz), np.zeros_like(Y)),
        )
        self.assertEqual(w.fields[1]["offset"], base_end + expected_bytes)
        self.assertEqual(len(w.payload), expected_bytes + 3 * 2 * 2 * 4)

    def test_overlay_real_bytes_intra_dedup_and_no_cross_aliasing(self) -> None:
        w = _make_writer(step=2)
        base_end = w.width * w.height * 6
        tile_bytes = 8 * 8 * 4

        patch_a = np.zeros((2, 2, 4), dtype=np.uint8)
        patch_a[0, 0] = [64, 32, 16, 128]
        patch_a[0, 1] = [10, 20, 30, 40]
        patch_a[1, 0] = [5, 15, 25, 35]
        patch_a[1, 1] = [100, 100, 100, 100]

        # Both -1.0 and 1.0 emit identical patch_a -> deduplicated within single overlay
        def fn_same(v: float):
            return None if v == 0.0 else patch_a

        w.overlay("ov1", [4, 4, 6, 6], [("x", [-1.0, 0.0, 1.0])], fn_same)
        self.assertEqual(len(w.overlays), 1)
        ov1 = w.overlays[0]
        self.assertEqual(ov1["rect"], [4, 4, 2, 2])
        self.assertEqual(ov1["tile_count"], 2)  # tile 0 (zero) + tile 1 (patch_a)
        self.assertEqual(ov1["offset"], base_end)
        self.assertEqual(ov1["tiles"], base_end + 3 * 4)

        size_after_first = 3 * 4 + 2 * tile_bytes
        self.assertEqual(len(w.payload), size_after_first)

        payload = bytes(w.payload)
        table = struct.unpack_from("<3I", payload, ov1["offset"] - base_end)
        self.assertEqual(table, (1, 0, 1))

        tiles_rel = ov1["tiles"] - base_end
        tile0 = payload[tiles_rel : tiles_rel + tile_bytes]
        tile1 = payload[tiles_rel + tile_bytes : tiles_rel + 2 * tile_bytes]
        self.assertEqual(tile0, b"\x00" * tile_bytes)

        # Verify 2x2 patch is placed in top-left of 8x8 tile with zero padding elsewhere
        tile1_arr = np.frombuffer(tile1, dtype=np.uint8).reshape((8, 8, 4))
        np.testing.assert_array_equal(tile1_arr[:2, :2, :], patch_a)
        self.assertFalse(np.any(tile1_arr[2:, :, :]))
        self.assertFalse(np.any(tile1_arr[:2, 2:, :]))

        # Second overlay with identical patch must NOT alias ov1's tiles (decode.rs budgets per overlay)
        w.overlay("ov2", [6, 6, 8, 8], [("x", [-1.0, 0.0, 1.0])], fn_same)
        self.assertEqual(len(w.overlays), 2)
        ov2 = w.overlays[1]
        self.assertEqual(ov2["offset"], base_end + size_after_first)
        self.assertEqual(ov2["tiles"], ov2["offset"] + 3 * 4)
        self.assertEqual(ov2["tile_count"], 2)
        self.assertEqual(len(w.payload), size_after_first * 2)

    def test_reject_invalid_inputs(self) -> None:
        w = _make_writer(step=2)

        def zero_fn(X: np.ndarray, Y: np.ndarray, *_: float) -> tuple[np.ndarray, np.ndarray]:
            return np.zeros_like(X), np.zeros_like(Y)

        # Non-premultiplied overlay (R > A, G > A, B > A)
        for bad_px in ([200, 0, 0, 100], [0, 101, 0, 100], [0, 0, 1, 0]):
            bad_rgba = np.array([[bad_px]], dtype=np.uint8)
            with self.assertRaises(ValueError):
                w.overlay(
                    "bad_pm",
                    [4, 4, 5, 5],
                    [("y", [0.0, 1.0])],
                    lambda v, arr=bad_rgba: None if v == 0.0 else arr,
                )

        # NaN / Inf / i16 overflow displacement
        for bad_val in (np.nan, np.inf, 128.0):
            with self.assertRaises(ValueError):
                w.field(
                    False,
                    [0, 0, 4, 4],
                    [("y", [0.0, 1.0])],
                    lambda X, Y, v, bv=bad_val: (np.full_like(X, bv if v else 0.0), np.zeros_like(Y)),
                )

        # Illegal axes: unknown channel, duplicate channel, non-ascending, missing 0, incomplete domain, empty, >3 axes
        for bad_axes in [
            [("missing", [0.0, 1.0])],
            [("x", [-1.0, 0.0, 1.0]), ("x", [-1.0, 0.0, 1.0])],
            [("x", [-1.0, 1.0, 0.0])],
            [("x", [-1.0, 1.0])],
            [("x", [0.0, 1.0])],
            [],
        ]:
            with self.assertRaises(ValueError):
                w.field(False, [0, 0, 4, 4], bad_axes, zero_fn)

        # Non-neutral field & overlay at all-zero axes
        with self.assertRaises(ValueError):
            w.field(
                False, [0, 0, 4, 4], [("y", [0.0, 1.0])], lambda X, Y, v: (np.ones_like(X), np.zeros_like(Y))
            )
        ok_rgba = np.array([[[10, 10, 10, 20]]], dtype=np.uint8)
        with self.assertRaises(ValueError):
            w.overlay("bad_zero", [4, 4, 5, 5], [("y", [0.0, 1.0])], lambda v: ok_rgba)


if __name__ == "__main__":
    unittest.main()
