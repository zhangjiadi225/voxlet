"""Checks of source-space foot evidence, independent of face inference."""
from hashlib import sha256
from pathlib import Path
import sys
import unittest
from unittest.mock import Mock, patch

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "skills/voxlet-craft/scripts/figure/vision"))
from measure import measure
from support import platform, touching_toes


class Supports(unittest.TestCase):
    def test_two_tips_need_matching_paint_and_a_second_split_above(self):
        bounds = (40, 10, 120, 300)
        mask = np.zeros((332, 200), bool)
        rgb = np.full((*mask.shape, 3), 230, np.uint8)
        mask[264:310, 86:114] = True
        for i in range(4):
            mask[306+i, 99-i:101+i] = False
        rgb[302:310, 86:114] = 48
        find = lambda: touching_toes(mask, rgb, bounds, 114)
        self.assertIsNone(find())  # a notched hem
        rgb[292:302, 86:96] = rgb[292:302, 104:114] = 48
        pair = find()
        self.assertEqual(pair["centers"], [[92., 309], [107., 309]])
        self.assertEqual(pair["separation_y"], 292)
        self.assertIsNone(touching_toes(mask, rgb, bounds, 168))
        rgb[306:310, 101:114] = 200
        self.assertIsNone(find())

    def deck(self):
        bounds = (36, 10, 168, 300)
        mask = np.zeros((334, 240), bool)
        rgb = np.full((*mask.shape, 3), 185, np.uint8)
        yy, xx = np.ogrid[:334, :240]
        boots = dict(centers=[[80, 309], [160, 309]], widths=[23, 23])
        for u, v in boots["centers"]:
            mask[(xx-u)**2 + (yy-v+11)**2 <= 11**2] = True
            mask[280:290, u-3:u+4] = True
        mask[269:281, 52:188] = True
        mask[222:270, 82:114] = mask[222:270, 121:153] = True
        rgb[265:275, 82:114] = rgb[265:275, 121:153] = 50
        return mask, rgb, bounds, 135, boots

    def test_lower_pair_yields_to_shoes_contacting_a_platform(self):
        sole, evidence = platform(*self.deck())
        self.assertEqual(sole, 274)
        self.assertEqual(evidence["centers"], [[97.5, 274], [136.5, 274]])
        self.assertEqual(evidence["platform"]["top"], 269)

    def test_deck_digest_covers_all_bytes_below_the_real_soles(self):
        mask, rgb, *_ = self.deck()
        mask[10:225, 105:132] = True
        rgba = np.dstack((rgb, 255*mask.astype(np.uint8)))
        features = Mock()
        features.run.return_value = ([120, 90, 100, 100, .9], False, None)
        pair = np.array([[90., 85.], [150., 85.]])
        with patch("measure.read", return_value=(rgba, [{}])), \
                patch("measure.eyes", return_value=(pair, "pupils", {})), \
                patch("measure.chin", return_value=([120., 138.], {"heatmap_count": 2})):
            observed = measure(features, None)
            self.assertEqual(observed["sole"], 274)
            initial = observed["evidence"]["feet"]["platform"]["digest"]
            self.assertEqual(initial, sha256(rgba[275:].tobytes()).hexdigest())
            rgba[274, 82, 0] += 1
            self.assertEqual(measure(features, None)["evidence"]["feet"]["platform"]["digest"], initial)
            rgba[295, 80, 1] += 1
            self.assertNotEqual(measure(features, None)["evidence"]["feet"]["platform"]["digest"], initial)

    def test_unknown_shoes_or_unknown_contact_line_require_abstention(self):
        mask, rgb, *rest = self.deck()
        mask[222:269, 114:121] = True
        self.assertIsNone(platform(mask, rgb, *rest)[0])
        mask, rgb, *rest = self.deck()
        rgb.fill(80)
        self.assertIsNone(platform(mask, rgb, *rest)[0])

    def test_round_boot_tips_without_a_deck_are_left_alone(self):
        mask, rgb, *rest = self.deck()
        mask[269:281, 114:121] = False
        self.assertIsNone(platform(mask, rgb, *rest))

    def test_two_flat_bases_do_not_identify_wheels(self):
        mask, rgb, *rest = self.deck()
        for x in (80, 160):
            mask[287:310, x-11:x+12] = True
        self.assertIsNone(platform(mask, rgb, *rest))


if __name__ == "__main__":
    unittest.main()
