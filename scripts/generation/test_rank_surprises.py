import unittest

from .rank_surprises import close_mistakes, compare, qualifies, query, reply_position, shortlist, transform


class PolicyTests(unittest.TestCase):
    def setUp(self):
        self.row = dict(black=['aa'], white=['ii'], turn='B', value='Alive',
                        steps=[dict(move='ab', legal=4)],
                        refutations={'bc': dict(value='Ko', score=2), 'cc': dict(value='Dead', score=0)})

    def test_coordinate_mapping(self):
        q = query(self.row, 0, 0)
        self.assertEqual(q['initialStones'], [['B', 'A9'], ['W', 'J1']])
        self.assertEqual(len({transform('ab', s) for s in range(8)}), 8)
        self.assertEqual(transform('ab', 7), (7, 8))

    def test_normalize_over_legal_moves_before_averaging(self):
        views = []
        for s in range(8):
            v = [0.0] * 82
            v[-1] = 0.8
            v[40] = 0.1
            for q, w in [('ab', 1), ('bc', 6), ('cc', 3)]:
                x, y = transform(q, s)
                v[9*y+x] = w * 0.001 * (1+s)
            views.append(v)
        p = compare(self.row, views)
        self.assertAlmostEqual(p['policy']['ab'], 0.1)
        self.assertEqual(p['ranks'], [3] * 8)
        self.assertEqual(p['top'], 'bc')
        self.assertTrue(qualifies(dict(self.row, prior=p)))
        p['ranks'][0] = 1
        self.assertFalse(qualifies(dict(self.row, prior=p)))

    def test_reject_missing_moves_and_illegal_mask(self):
        with self.assertRaises(ValueError):
            compare(self.row, [[-1] * 82])
        with self.assertRaises(ValueError):
            compare(dict(self.row, refutations={}), [[1] * 82])

    def test_third_move_can_rescue_ko_but_must_lose_if_played_first(self):
        row = dict(self.row, score=3, value='Ko(0,-3/2,0,1/4)',
                   steps=[dict(move=q) for q in ('ab', 'bb', 'cc', 'ba', 'aa')],
                   prior=dict(top='cc', ranks=[2]*8))
        self.assertEqual(list(shortlist([row])), [])
        self.assertEqual(list(shortlist([row], third_move=True)), [row])
        self.assertTrue(qualifies(row, third_move=True))
        self.assertFalse(qualifies(dict(row, turn='W'), third_move=True))
        wrong_order = dict(row, steps=[dict(move=q) for q in ('ab', 'bb', 'bc', 'ba', 'aa')])
        self.assertFalse(qualifies(wrong_order, third_move=True))
        self.assertFalse(list(shortlist([dict(row, score=2)], third_move=True)))

    def test_close_ko_needs_five_unique_plies_after_mistake(self):
        step = dict(move='aa', choices={'aa': 1})
        branch = dict(value='Ko(0,1/2,0,1/4)', steps=[step]*5)
        row = dict(value='Ko(0,-1/2,0,-1/4)', score=2, steps=[step]*3,
                   refutations={'bb': branch, 'cc': dict(branch, value='Alive'),
                                'dd': dict(branch, steps=[step]*4)})
        self.assertEqual(close_mistakes(row), ['bb'])
        branch['steps'][3] = dict(step, choices={'aa': 1, 'ab': 0})
        self.assertEqual(close_mistakes(row), [])

    def test_reply_position_keeps_ko_recapture_and_excludes_suicide(self):
        row = dict(black=['ab', 'ba'], white=['bb', 'ac', 'bc', 'cb', 'dc', 'cd'],
                   turn='W', area=['aa', 'ab', 'cc', 'db'],
                   steps=[dict(move='aa'), dict(move='ab', legal=3)])
        # ab is captured; cc would be suicide, db captures nothing and has air at eb.
        child = reply_position(row)
        self.assertNotIn('ab', child['black'])
        self.assertEqual(child['turn'], 'B')
        self.assertEqual(set(child['refutations']), {'db'})
