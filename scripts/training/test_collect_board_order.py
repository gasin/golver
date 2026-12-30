"""Synthetic checks for train/dev/test grouping before collecting labels."""
import unittest

from .collect_board_order import shape


class ShapeTest(unittest.TestCase):
    def test_variants_of_one_position_share_a_split_key(self):
        original = shape("(;SZ[9]PL[B]AB[aa][ba]AW[bc]TR[aa]XQ[aa][ba][bc][bb])")
        for variant in [
            "(;SZ[9]PL[W]AB[ba][aa]AW[bc]TR[ba]XQ[aa][ba][bc][bb])",
            "(;SZ[9]PL[B]AW[aa][ab]AB[cb]TR[cb]XQ[ab][aa][cb][bb])",
            "(;SZ[9]PL[B]AB[ii][hi]AW[hg]TR[ii]XQ[hi][ii][hg][hh])",
        ]:
            self.assertEqual(shape(variant), original)
        changed = shape("(;SZ[9]PL[B]AB[aa][ba]AW[bc]TR[aa]XQ[aa][ba][bc][ab])")
        self.assertNotEqual(changed[0], original[0])
