"""Tests for optional blink outer_boundary.texture_guides and lid_texture sampling."""

from __future__ import annotations

import unittest
from typing import Any

import numpy as np

if __package__:
    from . import test_components as _tc
    from .recipe.lid_geometry import eye_frame
    from .recipe.lid_texture import sample_outer_texture
else:
    import test_components as _tc
    from recipe.lid_geometry import eye_frame
    from recipe.lid_texture import sample_outer_texture

_OUTER_BASE: dict[str, Any] = {
    "polyline": [[56, 44], [56, 76]],
    "outer_color": [10, 20, 30],
    "edge_color": [40, 50, 60],
}
_GUIDES_L = [[[56, 44], [46, 44]], [[56, 76], [46, 76]]]


class OuterTextureTest(unittest.TestCase):
    def setUp(self) -> None:
        self._h = _tc.RecipeComponentsTest()
        self._h.setUp()

    def tearDown(self) -> None:
        self._h.tearDown()

    def _blink_cfg(
        self, outer: dict[str, Any], mirror: bool = False
    ) -> tuple[dict[str, list[float]], dict[str, Any]]:
        _, channels, base_cfg, _ = _tc.COMPONENT_CASES["blink"]
        cfg = {**base_cfg, "outer_boundary": outer}
        if mirror:
            for key in ("open_upper", "open_lower", "closed"):
                cfg[key] = list(reversed(cfg[key]))
        return channels, cfg

    def test_compile_default_unchanged_textured_changes_and_mirror(self) -> None:
        ch, base_cfg = self._blink_cfg(dict(_OUTER_BASE))
        spec0, pay0 = self._h._compile(ch, [base_cfg], name="tex_base.json")
        _, pay1 = self._h._compile(ch, [dict(base_cfg)], name="tex_base_repeat.json")
        self.assertEqual(pay0, pay1)
        self._h._assert_overlay_active(spec0["overlays"][0], pay0)

        tex_outer = {**_OUTER_BASE, "texture_guides": _GUIDES_L}
        spec_t, pay_t = self._h._compile(ch, [{**base_cfg, "outer_boundary": tex_outer}], name="tex_on.json")
        self._h._assert_overlay_active(spec_t["overlays"][0], pay_t)
        self.assertNotEqual(pay0, pay_t)

        mir_outer = {**_OUTER_BASE, "polyline": [[88, 44], [88, 76]]}
        mir_guides = [[[88, 44], [98, 44]], [[88, 76], [98, 76]]]
        _, mir_base = self._blink_cfg(mir_outer, mirror=True)
        _, pay_m0 = self._h._compile(ch, [mir_base], name="tex_mir_base.json")
        spec_mt, pay_mt = self._h._compile(
            ch,
            [{**mir_base, "outer_boundary": {**mir_outer, "texture_guides": mir_guides}}],
            name="tex_mir_on.json",
        )
        self._h._assert_overlay_active(spec_mt["overlays"][0], pay_mt)
        self.assertNotEqual(pay_m0, pay_mt)

    def test_compile_rejects_invalid_texture_guides(self) -> None:
        ch, base_cfg = self._blink_cfg(dict(_OUTER_BASE))
        bad_guides: tuple[tuple[str, Any], ...] = (
            ("oob_neg", [[[-1, 44], [46, 44]], [[56, 76], [46, 76]]]),
            ("oob_max", [[[_tc.WIDTH + 1, 44], [46, 44]], [[56, 76], [46, 76]]]),
            ("reversed_near_far", [[[46, 44], [56, 44]], [[56, 76], [46, 76]]]),
            ("wrong_top_bottom", [[[56, 76], [46, 76]], [[56, 44], [46, 44]]]),
            ("degenerate_width", [[[56, 44], [55.5, 44]], [[56, 76], [46, 76]]]),
            ("degenerate_n", [[[56, 54], [46, 54]], [[56, 54], [46, 54]]]),
            ("bool_coord", [[[True, 44], [46, 44]], [[56, 76], [46, 76]]]),
            ("wrong_count", [[[56, 44], [46, 44]]]),
        )
        for label, guides in bad_guides:
            with self.subTest(case=label):
                bad_outer = {**_OUTER_BASE, "texture_guides": guides}
                with self.assertRaises(ValueError):
                    self._h._compile(
                        ch, [{**base_cfg, "outer_boundary": bad_outer}], name=f"bad_{label}.json"
                    )

    def test_sample_outer_texture_interp_alpha_and_mirror(self) -> None:
        h, w = 12, 20
        rgba = np.zeros((h, w, 4), dtype=np.uint8)
        rgba[2, 10] = (200, 0, 0, 255)
        rgba[2, 9] = (100, 100, 0, 255)
        rgba[2, 8] = (0, 200, 0, 255)
        rgba[6, 10] = (0, 0, 200, 255)
        rgba[6, 9] = (0, 100, 100, 255)
        rgba[6, 8] = (0, 200, 0, 255)

        origin, u_axis, n_axis = eye_frame((10.0, 2.0), (16.0, 2.0))
        guides = [[[10, 2], [8, 2]], [[10, 6], [8, 6]]]
        N = np.array([[0.0, 0.0], [2.0, 4.0]], dtype=np.float32)
        ds = np.array([[0.0, -1.0], [-1.0, -2.0]], dtype=np.float32)
        fb = np.array([10.0, 20.0, 30.0], dtype=np.float32)

        out = sample_outer_texture(rgba, guides, origin, u_axis, n_axis, N, ds, fb)
        self.assertEqual((out.dtype, out.shape), (np.float32, (2, 2, 3)))
        expected = np.array([[[200, 0, 0], [100, 100, 0]], [[50, 100, 50], [0, 200, 0]]], dtype=np.float32)
        np.testing.assert_allclose(out, expected, atol=1e-4)

        mir_rgba = rgba[:, ::-1].copy()
        mir_origin, mir_u, mir_n = eye_frame((w - 1 - 10.0, 2.0), (w - 1 - 16.0, 2.0))
        mir_guides = [[[w - 1 - x, y] for x, y in line] for line in guides]
        mir_out = sample_outer_texture(mir_rgba, mir_guides, mir_origin, mir_u, mir_n, N, ds, fb)
        np.testing.assert_allclose(mir_out, out, atol=1e-4)

        rgba[2, 8] = (255, 0, 255, 0)
        rgba[6, 8] = (255, 0, 255, 0)
        rgba[2, 9] = (200, 100, 0, 255)
        rgba[6, 9] = (200, 100, 0, 255)
        ds_alpha = np.array([[-2.0, -1.5]], dtype=np.float32)
        n_alpha = np.array([[2.0, 2.0]], dtype=np.float32)
        out_a = sample_outer_texture(rgba, guides, origin, u_axis, n_axis, n_alpha, ds_alpha, fb)
        np.testing.assert_allclose(out_a[0, 0], fb, atol=1e-4)
        np.testing.assert_allclose(out_a[0, 1], [105.0, 60.0, 15.0], atol=1e-4)


if __name__ == "__main__":
    unittest.main()
