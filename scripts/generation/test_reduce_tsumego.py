import unittest

from .reduce_tsumego import deletions, inward_walls, reduce_puzzle


class ReductionTests(unittest.TestCase):
    def setUp(self):
        self.puzzle = dict(turn='B', target='aa', area=['aa', 'ab', 'ba', 'bb'],
                           black=['aa', 'ab'], white=['ba', 'ca'], value='Alive',
                           steps=[dict(move='bb'), dict(move='pass')])

    def test_keep_target_and_area_and_try_wall(self):
        edits = dict(deletions(self.puzzle))
        self.assertEqual(set(edits), {'ab', 'ba', 'ca'})
        self.assertEqual(edits['ca']['white'], ['ba'])
        self.assertEqual(edits['ab']['area'], self.puzzle['area'])
        self.assertNotIn('steps', edits['ab'])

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
