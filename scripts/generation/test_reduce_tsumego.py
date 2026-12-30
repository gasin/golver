import unittest

from .reduce_tsumego import (
    after_first_key, deletions, has_replaceable_stone, inward_walls, merge_after_first,
    reduce_puzzle, wall_replacements,
)


class ReductionTests(unittest.TestCase):
    def setUp(self):
        self.puzzle = dict(turn='B', target='aa', area=['aa', 'ab', 'ba', 'bb'],
                           black=['aa', 'ab'], white=['ba', 'ca'], value='Alive',
                           steps=[dict(move='bb'), dict(move='pass')])

    def test_opening_merge_keeps_first_and_uses_target_chain(self):
        a = dict(self.puzzle, black=['aa', 'ab', 'cc'], area=['aa', 'ab', 'bb', 'cc'])
        b = dict(a, black=['aa', 'bb', 'cc'], target='bb', steps=[dict(move='ab')])
        c = dict(b, target='cc')
        d = dict(b, value='Ko(0,0,0,0,0)')
        self.assertEqual(list(merge_after_first([a, b, c, d])), [a, c, d])
        self.assertEqual(list(merge_after_first([b, a])), [b])

    def test_opening_merge_transposes_all_points(self):
        a = self.puzzle
        b = dict(a, black=['aa', 'ba'], white=['ab', 'ac'])
        self.assertEqual(after_first_key(a), after_first_key(b))
        self.assertNotEqual(after_first_key(a), after_first_key(dict(b, area=['bb'])))

    def test_capture_does_not_merge_with_no_ko_ban(self):
        a = dict(self.puzzle, black=['bb', 'ca'], white=['ba', 'ab'], target='ca',
                 steps=[dict(move='aa')])
        b = dict(a, white=['ab'])
        self.assertNotEqual(after_first_key(a), after_first_key(b))
        self.assertEqual(after_first_key(dict(a, area=['aa'])), after_first_key(dict(b, area=['aa'])))

    def test_keep_target_and_area_and_try_wall(self):
        edits = dict(deletions(self.puzzle))
        self.assertEqual(set(edits), {'ab', 'ba', 'ca'})
        self.assertEqual(edits['ca']['white'], ['ba'])
        self.assertEqual(edits['ab']['area'], self.puzzle['area'])
        self.assertNotIn('steps', edits['ab'])

    def test_wall_replacement_moves_marker_only_within_target(self):
        puzzle = dict(self.puzzle, white=['ba', 'ca'], area=['aa', 'ab', 'ba', 'bb', 'ac'])
        edits = dict(wall_replacements(puzzle))
        self.assertEqual(set(edits), {'aa'})
        self.assertEqual(edits['aa']['target'], 'ab')
        self.assertEqual(edits['aa']['black'], ['ab'])
        self.assertEqual(edits['aa']['white'], ['aa', 'ba', 'ca'])
        self.assertEqual(edits['aa']['area'], puzzle['area'])
        self.assertFalse(list(wall_replacements(dict(puzzle, black=['aa']))))

    def test_isolated_white_stone_inside_area_is_not_a_wall(self):
        puzzle = dict(self.puzzle, area=['aa', 'ab', 'ba', 'bb', 'ca'], white=['ba'])
        self.assertFalse(list(wall_replacements(puzzle)))

    def test_filter_checks_unique_opening_and_exact_value(self):
        puzzle = dict(self.puzzle, value='Ko(0,0,0,1/4,0)')
        def check(value, steps):
            def score(rows):
                for q, r in rows:
                    yield q, 'scored', dict(r, value=value, steps=steps)
            return has_replaceable_stone(puzzle, score)
        first = puzzle['steps'][:1]
        self.assertTrue(check(puzzle['value'], first))
        self.assertFalse(check('Ko(0,0,0,-1/4,0)', first))
        self.assertFalse(check('Ko(0,0,1/2,1/4,0)', first))  # Only resistance differs.
        self.assertFalse(check(puzzle['value'], []))
        self.assertFalse(check(puzzle['value'], [dict(move='ac')]))
        with self.assertRaisesRegex(ValueError, 'incomplete wall checks'):
            has_replaceable_stone(puzzle, lambda edits: [('aa', 'unknown', {})])

    def test_recheck_after_deletion(self):
        def score(rows):
            for q, child in rows:
                if q == 'ca':
                    yield q, 'unknown', child
                    continue
                steps = self.puzzle['steps'] if child['black'] == ['aa', 'ab'] or q == 'ab' else []
                yield q, 'scored', dict(child, value='Alive', steps=steps)

        result = reduce_puzzle(self.puzzle, score)
        self.assertEqual(result['removed'], ['ab'])
        self.assertEqual(result['deletion_checks'], {'ba': 'changed', 'ca': 'unknown'})

    def test_same_first_move_is_insufficient(self):
        def score(rows):
            for q, child in rows:
                steps = self.puzzle['steps']
                yield q, 'scored', dict(child, value='Dead' if q == 'ab' else 'Alive',
                                        steps=steps if q == 'ab' else steps[:1])

        self.assertEqual(reduce_puzzle(self.puzzle, score)['removed'], [])

    def test_trim_wall_rebuilds_boundary_and_rechecks_remaining_points(self):
        puzzle = dict(self.puzzle, black=['aa'], white=['ac', 'bc', 'ca', 'cb'],
                      steps=[dict(move='ba')])
        def score(rows):
            for q, child in rows:
                if q == 'bb':
                    yield q, 'scored', dict(child, value='Alive', steps=puzzle['steps'])
                else:
                    yield q, 'unknown', child

        result = reduce_puzzle(puzzle, score, trim_wall=True)
        self.assertEqual(result['trimmed'], ['bb'])
        self.assertEqual(result['white'], ['ac', 'bb', 'ca'])
        self.assertEqual(result['area'], ['aa', 'ab', 'ba'])
        self.assertEqual(result['wall_checks'], {'ab': 'unknown', 'ba': 'unknown'})

    def test_trim_never_fills_last_liberty_or_rewrites_arbitrary_walls(self):
        puzzle = dict(self.puzzle, black=['aa'], area=['aa', 'ba'], white=['ab', 'bb', 'ca'])
        self.assertEqual(list(inward_walls(puzzle)), [])
        with self.assertRaises(ValueError):
            list(inward_walls(self.puzzle))
