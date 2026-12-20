import unittest

from .generate_tsumego import adjacent, chains, coord, family, points, positions, sgf


class GeneratedTests(unittest.TestCase):
    def test_reproduction_and_geometry(self):
        cases = list(positions(1771, 120))
        self.assertEqual(cases, list(positions(1771, 120)))
        self.assertEqual(len({sgf(dict(c, turn="B")) for c in cases}), len(cases))
        self.assertEqual({c['kind'] for c in cases}, {'corner', 'side', 'center'})
        for c in cases:
            black, white, region = map(points, (c['black'], c['white'], c['area']))
            self.assertIn(c['target'], c['black'])
            self.assertFalse(black & white)
            self.assertEqual(list(chains(black)), [black])
            self.assertTrue(black < region)
            self.assertEqual(white - region, adjacent(region))
            self.assertFalse(adjacent(black) - white - region)
            self.assertGreaterEqual(len(adjacent(black) - white), 2)
            for block in chains(white):
                air = adjacent(block) - black
                self.assertTrue(air)
                self.assertEqual(bool(air - region), not bool(block & region))

    def test_family_ignores_orientation_and_location(self):
        room = {(0, 0), (1, 0), (2, 0), (1, 1), (1, 2)}
        self.assertEqual(family(room), family({(4-y, x+3) for x, y in room}))
        self.assertEqual(family(room), family({(y, x) for x, y in room}))


class VariedTests(unittest.TestCase):
    def test_styles_and_goal_are_consistent(self):
        from .generate_tsumego import dame

        cases = list(positions(1771, 100, varied=True))
        self.assertEqual(cases, list(positions(1771, 100, varied=True)))
        self.assertEqual({x['style'] for x in cases}, {'ko', 'outside', 'split', 'invasion'})
        for r in cases:
            area, black, white = map(points, (r['area'], r['black'], r['white']))
            groups = list(chains(black))
            goal = next(c for c in groups if coord(min(c)) == r['target'])
            self.assertEqual(len(groups), r['groups'])
            self.assertEqual(max(map(len, groups)), len(goal))
            self.assertTrue(black <= area and adjacent(area) <= white)
            self.assertEqual(points(r['dame']), dame(area, black, white, goal))
            self.assertGreaterEqual(len(adjacent(goal) - white), 2)
            self.assertFalse(black & white)
            for c in groups + list(chains(white)):
                self.assertTrue(adjacent(c) - black - white)
            if r['style'] == 'outside':
                self.assertTrue(r['dame'])
            if r['style'] == 'split':
                self.assertGreater(len(groups), 1)
