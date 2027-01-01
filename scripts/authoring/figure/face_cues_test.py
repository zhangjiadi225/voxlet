"""Face evidence tests using local pixel arrays and model stubs only."""
from pathlib import Path
import sys
import unittest
from unittest.mock import Mock, patch

import cv2 as cv
import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "skills/voxlet-craft/scripts/figure/vision"))
from contrast import contrast_pair, dot_seed
from face_cues import cheek_arc, enclosing_eyes, lower_face_break, tall_pupils
from landmarks import Features


class FaceCues(unittest.TestCase):
    def setUp(self):
        cv.setNumThreads(1)
        self.pair = np.array([[75., 95.], [125., 95.]])
        self.box = [100., 45., 136., 125., 0.]
        self.alpha = np.full((220, 200), 255, np.uint8)

    def test_tall_iris_pair_needs_local_flanks_highlights_and_a_separate_chin_check(self):
        # Both pupils touch dark hair of similar brightness. Color spread
        # separates their interiors even when a gray threshold cannot.
        data = np.full((220, 200, 3), (110, 150, 192), dtype=np.uint8)
        data[80:97] = [18, 29, 57]
        for x in (75,125):
            data[97:120,x-5:x+6] = [24,24,24]
            data[99:103,x-2:x+2] = [208,208,208]
        pair = tall_pupils(data,self.alpha,self.pair)
        np.testing.assert_allclose(pair,[[75,108],[125,108]],atol=1)
        self.assertFalse(lower_face_break(data,pair,[100,148]))
        data[125:150] = [190,50,60]
        self.assertTrue(lower_face_break(data,pair,[100,148]))
        data[99:103,73:77] = [24,24,24]
        self.assertIsNone(tall_pupils(data,self.alpha,self.pair))
        self.assertIsNone(tall_pupils(data,self.alpha*0,self.pair))
        self.assertIsNone(tall_pupils(data,self.alpha,self.pair+[-73,0]))

    def paint(self, mouth=True, flat=False):
        field = np.full((220, 200, 3), 26, np.uint8)
        color = (228, 215, 125)
        if flat:
            field[30:155, 15:185] = color
        else:
            cv.ellipse(field, (100, 95), (75, 60), 0, 0, 360, color, -1)
        for x in (75, 125):
            cv.ellipse(field, (x, 95), (5, 8), 0, 0, 360, (15, 15, 15), -1)
        if mouth:
            cv.ellipse(field, (100, 127), (15, 6), 0, 0, 360, (48, 53, 45), -1)
        return field

    def test_closed_mouth_and_curved_flanks_support_off_axis_dots(self):
        field = self.paint()
        pair = dot_seed(field, self.box)
        np.testing.assert_allclose(pair, self.pair, atol=.25)
        self.assertAlmostEqual(cheek_arc(field, pair), 155, delta=2)
        self.assertIsNone(dot_seed(field, [100., 95., 136., 125., .1]))
        # No evidence for the jaw if the paint extends out of the observation.
        self.assertIsNone(cheek_arc(field[:146], pair))

    def test_buttons_blush_and_competing_rows_cannot_recenter_a_face(self):
        for uniform in (self.paint(mouth=False), self.paint(flat=True)):
            self.assertIsNone(cheek_arc(uniform, self.pair))
        blush = self.paint()
        for x in (75, 125):
            cv.circle(blush, (x, 95), 10, (115, 121, 217), -1)
        self.assertIsNone(dot_seed(blush, self.box))
        buttons = self.paint(mouth=False)
        for x in (75, 125):
            cv.ellipse(buttons, (x, 116), (5, 8), 0, 0, 360, (15, 15, 15), -1)
        self.assertIsNone(dot_seed(buttons, self.box))

    def test_pupils_must_lie_in_distinct_light_eye_interiors(self):
        field = np.full((220, 200, 3), 142, np.uint8)
        centers = np.array([[65., 95.], [135., 95.]])
        spots = (.7, centers.copy())
        for x in (65, 135):
            cv.circle(field, (x, 95), 24, (252, 252, 252), -1)
        for x in (75, 125):
            cv.circle(field, (x, 95), 4, (14, 14, 14), -1)
        self.assertTrue(enclosing_eyes(field, self.alpha, centers, spots, self.pair))
        cheeks = np.array([[85., 115.], [115., 115.]])
        self.assertFalse(enclosing_eyes(field, self.alpha, centers, spots, cheeks))
        self.assertFalse(enclosing_eyes(field, self.alpha, centers, None, self.pair))
        field[90:100, 80:120] = 252
        self.assertFalse(enclosing_eyes(field, self.alpha, centers, spots, self.pair))

    def test_small_catchlights_survive_fractional_box_size_changes(self):
        field = np.full((220, 200, 3), 25, np.uint8)
        for x in (75, 125):
            field[92:97, x:x+2] = 250
        for width in (142., 144.):
            cost, pair, kind = contrast_pair(field, self.alpha, [100., 110., width, 140., .1])
            self.assertEqual(kind, "glints")
            np.testing.assert_allclose(pair, self.pair + [.5, -1.])

    def votes(self):
        points = np.zeros((2, 28, 3), np.float32)
        points[:, 11:17, :] = [75, 95, .6]
        points[:, 17:23, :] = [125, 95, .6]
        return points

    def test_two_votes_are_required_and_only_the_detector_assigns_a_score(self):
        engine = Features.__new__(Features)
        engine.face, engine.points = Mock(), Mock()
        points = np.zeros((3, 28, 3), np.float32)
        engine.points.detect.return_value = self.votes()
        with patch('landmarks.boxes', return_value=[]):
            box, _ = engine._refine(self.paint(), self.box, points, self.pair)
            self.assertEqual(box[4], 0.)
            self.assertEqual(box[:2], [100., 95.])
        detected = [100., 104., 112., 120., .24]
        with patch('landmarks.boxes', return_value=[detected]):
            box, votes = engine._refine(self.paint(), self.box, points, self.pair)
            self.assertEqual(box, detected)
            self.assertEqual(len(votes), 5)
            engine.points.detect.return_value[1, 17:23, 2] = .01
            box, votes = engine._refine(self.paint(), self.box, points, self.pair)
            self.assertEqual(box, self.box)
            self.assertIs(votes, points)


if __name__ == "__main__":
    unittest.main()
