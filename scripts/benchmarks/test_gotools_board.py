import unittest
from types import SimpleNamespace

from .gotools_board import AXIS, UnsupportedPosition, local_position, make_sgf


# An independently constructed corner with a three-by-three interior.
WALL = frozenset({"ad", "bd", "cd", "dd", "dc", "db", "da"})
INSIDE = frozenset(x + y for x in "abc" for y in "abc")


def position(black=("bb", "bc"), white=WALL, marks=()):
    return SimpleNamespace(black=frozenset(black), white=frozenset(white), targets=marks)


class GoToolsBoardTests(unittest.TestCase):
    def test_selects_single_defender_and_includes_capturable_inside_stones(self):
        problem = position(white=WALL | {"ab"})
        target, domain = local_position(problem)
        self.assertEqual((target, domain), ("bb", INSIDE))
        sgf = make_sgf(problem, target, domain, "W")
        self.assertIn("PL[W]", sgf)
        self.assertIn("TR[bb]", sgf)
        self.assertIn("XQ[aa][ab][ac][ba][bb][bc][ca][cb][cc]", sgf)
        self.assertIn("AP[golver-private-gotools:", sgf)
        self.assertNotIn("MA[", sgf)

    def test_keeps_marked_chain_when_other_defenders_are_present(self):
        problem = position(black={"bb", "bc", "ca"}, marks=("bc", "bb"))
        self.assertEqual(local_position(problem), ("bb", INSIDE))

    def test_unmarked_target_is_largest_defender_chain(self):
        stones = {"aa", "bb", "bc"}
        self.assertEqual(local_position(position(black=stones)), ("bb", INSIDE))
        self.assertEqual(local_position(position(black=WALL, white=stones)), ("bb", INSIDE))
        self.assertEqual(local_position(position(black=stones, marks=("aa",))), ("aa", INSIDE))

    def test_tied_largest_defenders_use_first_sgf_coordinate(self):
        stones = ("ca", "cb", "ac", "ab")
        for ordered in (stones, reversed(stones)):
            self.assertEqual(local_position(position(black=ordered)), ("ab", INSIDE))
        self.assertEqual(local_position(position(black=stones, marks=("ca",))), ("ca", INSIDE))

    def test_rejects_explicit_marks_spanning_multiple_chains(self):
        with self.assertRaisesRegex(UnsupportedPosition, "^multiple_target_chains$"):
            local_position(position(black={"bb", "bc", "ca"}, marks=("bb", "ca")))

    def test_unmarked_mixed_exterior_is_ambiguous(self):
        with self.assertRaisesRegex(UnsupportedPosition, "^ambiguous_wall_color$"):
            local_position(position(black={"bb", "ss"}))

    def test_ignores_a_disconnected_enclosure(self):
        # A remote single empty corner with its own exterior-anchored chain.
        problem = position(white=WALL | {"rs", "rr", "sr"})
        self.assertEqual(local_position(problem), ("bb", INSIDE))

    def test_rejects_setup_that_cannot_be_a_valid_local_start(self):
        with self.assertRaisesRegex(UnsupportedPosition, "^marked_exterior_chain$"):
            local_position(position(marks=("dd",)))
        with self.assertRaisesRegex(UnsupportedPosition, "^no_enclosed_defender$"):
            local_position(position(black=()))
        with self.assertRaisesRegex(UnsupportedPosition, "^chain_without_liberties$"):
            local_position(position(black={"aa"}, white=WALL | {"ab", "ba"}))
        with self.assertRaisesRegex(UnsupportedPosition, "^no_clear_exterior$"):
            local_position(position(black={x + y for x in AXIS[::2] for y in AXIS}, white=()))


if __name__ == "__main__":
    unittest.main()
