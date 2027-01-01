"""Regression probes for enclosed material only. No figure bitmap or network needed."""
from pathlib import Path
import sys
import unittest
from unittest.mock import patch, Mock

import cv2 as cv
import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "skills/voxlet-craft/scripts/figure/vision"))
from face_cues import closed_face
from landmarks import Features
from measure import measure


class ClosedTest(unittest.TestCase):
    def setUp(self):
        self.image = np.full((220,200,3), 25, np.uint8)
        self.alpha = np.full((220,200),255,np.uint8)
        self.pair = np.array([[75.,95.],[125.,95.]])
        self.marks = {"heatmap_pair":self.pair.tolist(), "spread":.02}
        cv.ellipse(self.image, (100,95), (75,60), 0, 0, 360, (222,193,158),-1)
        for x in (75,125):
            cv.ellipse(self.image, (x,95), (7,12), 0, 0, 360, (20,20,20),-1)
            cv.line(self.image, (x,90), (x-10,86), (20,20,20),1)

    def test_dark_shapes_must_close_and_the_cheeks_must_agree_with_the_center(self):
        pair, jaw, evidence = closed_face(self.image, self.alpha, self.marks)
        np.testing.assert_allclose(pair, self.pair, atol=.3)
        self.assertAlmostEqual(jaw[1],155,delta=1.)
        self.assertGreater(evidence["edge_strength"],.2)
        self.assertIsNone(closed_face(self.image, self.alpha, {**self.marks, "spread":None}))
        shifted = self.image.copy()
        shifted[140:178,92:108] = shifted[95,100]
        self.assertIsNone(closed_face(shifted, self.alpha, self.marks))
        self.alpha[93,75] = 0
        self.assertIsNone(closed_face(self.image, self.alpha, self.marks))

    def test_a_corroborated_outline_still_cannot_authorize_a_zero_or_displaced_detector(self):
        alpha = self.alpha.copy()
        alpha[:, :15] = alpha[:,185:] = 0
        alpha[:20] = alpha[200:] = 0
        alpha[170:,85:115] = 0
        alpha[20:60,:45] = 0
        alpha[20:60,155:] = 0
        # Make the rectangular backdrop transparent, preserving the paint evidence.
        image = np.dstack([self.image,alpha])
        reader = Mock()
        reader.reflected_box.return_value = None
        for box in ([100.,95.,130.,100.,0.], [50.,95.,100.,100.,.8]):
            reader.run.return_value = (box,False,None)
            with patch('measure.read',return_value=(image,[{}])), \
                    patch('measure.eyes',return_value=(self.pair,'heatmaps',self.marks)), \
                    patch('measure.chin',return_value=(None,{})):
                result = measure(reader, None)
            if not box[4]:
                self.assertEqual(result['evidence']['eye_source'],'closed_ink')
                self.assertIn("weak_face_evidence",result["reasons"])
            else:
                self.assertIn("missing_chin",result["reasons"])

    def test_both_reflections_must_independently_locate_a_single_consistent_box(self):
        net = Features.__new__(Features)
        net.face = None
        hit = [[112.,92.,120.,90.,.08]]
        marks = {}
        with patch("landmarks.boxes",side_effect=[hit,[[113.,92.,120.,90.,.04]]]):
            pair = net.reflected_box(self.image,self.pair,marks)
        self.assertEqual([v[-1] for v in pair],[.08,.04])
        self.assertEqual(marks["contrast_probes"],2)
        with patch("landmarks.boxes",side_effect=[hit,[]]):
            self.assertIsNone(net.reflected_box(self.image,self.pair,marks))
            self.assertEqual(marks["contrast_probes"],2)
        with patch("landmarks.boxes",side_effect=[hit,hit+hit]):
            self.assertIsNone(net.reflected_box(self.image,self.pair,marks))
        with patch("landmarks.boxes",side_effect=[hit,[[129.,92.,120.,90.,.6]]]):
            self.assertIsNone(net.reflected_box(self.image,self.pair,marks))


if __name__ == '__main__':
    unittest.main()
