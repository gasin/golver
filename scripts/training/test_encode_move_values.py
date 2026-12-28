import unittest
from fractions import Fraction

from .encode_move_values import ko_anchors, parse_value, scalar


class EncodeMoveValuesTests(unittest.TestCase):
    def test_order_uses_exact_components_instead_of_string_order(self):
        values = [parse_value(v) for v in (
            "Dead", "Ko(-1,0,0,0,0)", "Ko(0,-2,0,0,0)", "Ko(0,0,0,0,0)",
            "Ko(0,2,0,0,0)", "Ko(0,10,0,-3/2,1/4)", "Ko(1,-1,0,0,0)", "Alive",
        )]
        anchors = ko_anchors(value for value in values if isinstance(value, tuple))
        scores = [scalar(value, anchors) for value in values]
        self.assertEqual(scores[0], 0)
        self.assertEqual(scores[-1], 1)
        self.assertEqual(scores[3], Fraction(1, 2))
        self.assertTrue(all(a < b for a, b in zip(scores, scores[1:])))

    def test_resistance_precedes_both_order_terms(self):
        self.assertLess(parse_value("Ko(0,1/2,2,7/4,0)"), parse_value("Ko(0,1/2,5/2,-7/4,0)"))

    def test_held_out_ko_inside_or_outside_train_anchors_stays_ordered(self):
        train = [parse_value("Ko(0,1/2,0,0,0)"), parse_value("Ko(0,3/2,0,0,0)")]
        anchors = ko_anchors(train)
        midpoint = parse_value("Ko(0,1,0,0,0)")
        reflected = parse_value("Ko(0,-1,0,0,0)")
        far = parse_value("Ko(3,0,0,0,0)")
        self.assertLess(scalar(train[0], anchors), scalar(midpoint, anchors))
        self.assertLess(scalar(midpoint, anchors), scalar(train[1], anchors))
        self.assertEqual(scalar(midpoint, anchors) + scalar(reflected, anchors), 1)
        self.assertLess(scalar(train[1], anchors), scalar(far, anchors))
        self.assertLess(scalar(far, anchors), 1)

    def test_unknown_and_malformed_values_are_not_targets(self):
        for invalid in ("Unknown", "Ko(0,0,0)", "Ko(0,0,0,0)", "Ko(0,1/0,0,0,0)"):
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                parse_value(invalid)
