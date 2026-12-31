import unittest

from .generate_forced import (
    scored_row, SPEC_VERSION,
    different_reply_mistakes, distinct_counters, empty_count, forced_replies, neighbors, parse,
)
from .generate_tsumego import positions, points


class ForcedTests(unittest.TestCase):
    def test_scored_inputs_require_current_rules_even_for_plain_results(self):
        import json
        row = dict(value='Dead', spec_version=SPEC_VERSION)
        self.assertEqual(scored_row(json.dumps(row)), row)
        for old in [dict(value='Alive'), dict(row, spec_version='2.0.0'),
                    dict(row, value='Ko(0,0,0,0,0)')]:
            with self.assertRaises(ValueError):
                scored_row(json.dumps(old))

    def test_opponent_branches_and_stop(self):
        line = parse("""value=Alive score=2 work=200
play aa 4 aa=2
play ab 3 ab=1 pass=0
play bb 3 bb=1
play pass 2 pass=0
choice ba pass""")
        self.assertEqual(line['stop'], ['ba', 'pass'])
        self.assertEqual(line['steps'][1]['choices'], {'ab': 1, 'pass': 0})
        self.assertEqual(line['score'], 2)

    def test_forced_replies_stop_at_first_tied_opponent_turn(self):
        single = dict(choices={'aa': 1})
        tied = dict(choices={'bb': 1, 'pass': 0})
        self.assertEqual(forced_replies(dict(steps=[single])), 0)
        self.assertEqual(forced_replies(dict(steps=[single]*6)), 3)
        self.assertEqual(forced_replies(dict(steps=[single]*3 + [tied, single, single])), 1)

    def test_tied_root_and_unknown(self):
        self.assertEqual(parse('value=Dead score=0 work=1\nchoice aa pass')['score'], 0)
        self.assertIsNone(parse('Unknown\n'))

    def test_rejects_incomplete_or_unforced_steps(self):
        for rows in ['play aa 2 aa=1 pass=1', 'play aa 2 aa=1\nplay ab 2 ab=0 pass=1']:
            with self.assertRaises(ValueError):
                parse(f'value=Alive score=1 work=200\n{rows}\nterminal')

    def test_edits_keep_target_and_wall(self):
        item = next(positions(5, 1))
        edits = list(neighbors(item))
        self.assertTrue(edits)
        for changed in edits:
            for key in ['black', 'area', 'target']:
                self.assertEqual(item[key], changed[key])
            diff = points(changed['white']) ^ points(item['white'])
            self.assertEqual(len(diff), 1)
            self.assertTrue(diff <= points(item['area']))

    def test_refutations_preserve_values_and_rank_by_shorter_line(self):
        text = """value=Alive score=1 work=99
play aa 4 aa=1
terminal
mistake ab value=Dead score=2 aa=Dead bb=Alive pass=Alive
play aa 3 aa=2
play bb 2 bb=1 pass=0
play ba 2 ba=1
terminal
mistake bb value=Dead score=0 aa=Dead pass=Ko(0,1/2)
choice aa pass"""
        result = parse(text, refutations=True)
        self.assertEqual(result['trap'], 'ab')
        self.assertEqual(result['depth'], 2)
        self.assertEqual(result['balance'], 1)
        self.assertEqual(different_reply_mistakes(result), [])
        self.assertEqual(result['refutations']['ab']['replies']['bb'], 'Alive')
        self.assertEqual(result['refutations']['bb']['stop'], ['aa', 'pass'])
        with self.assertRaises(ValueError):
            parse(text.split('mistake bb')[0], refutations=True)

    def test_different_reply_includes_only_moves_that_need_another_point(self):
        result = parse("""value=Alive score=1 work=120
play aa 6 aa=1
terminal
mistake ab value=Dead score=1 aa=Alive ba=Dead pass=Alive
play ba 3 ba=1
terminal
mistake ac value=Dead score=0 aa=Ko(0,0) ba=Dead pass=Alive
choice aa ba
mistake ad value=Dead score=0 aa=Alive ba=Dead bb=Dead pass=Alive
choice ba bb
mistake bb value=Dead score=0
terminal""", refutations=True)
        self.assertEqual(different_reply_mistakes(result), ['ab', 'ad'])

    def test_terminal_mistake_is_not_a_trap(self):
        result = parse("""value=Alive score=1 work=99
play pass 2 pass=1
terminal
mistake aa value=Dead score=0
terminal""", refutations=True)
        self.assertIsNone(result['trap'])
        self.assertEqual(result['balance'], 0)

    def test_black_edits_keep_the_target_stone(self):
        item = next(positions(5, 1))
        edits = list(neighbors(item, edit_black=True))
        self.assertTrue(edits)
        for changed in edits:
            self.assertEqual(item['white'], changed['white'])
            self.assertIn(item['target'], changed['black'])
            self.assertEqual(item['target'], changed['target'])
            self.assertEqual(len(points(item['black']) ^ points(changed['black'])), 1)

    def test_empty_count_only_counts_initially_empty_region_points(self):
        self.assertEqual(empty_count(dict(area=['aa','ab','ac'], black=['aa','ba'], white=['ac'])), 1)

    def test_distinct_counters_group_shared_replies(self):
        def line(reply, score=2, value='Dead'):
            return dict(value=value, score=score, steps=[dict(move=q) for q in (reply,'bc','bd')])
        item = dict(value='Alive', steps=[dict(move='ad')], refutations={
            'aa':line('bb'), 'ab':line('bb'), 'ac':line('cc'), 'ba':line('da',1),
            'ca':line('pass'), 'da':line('dc', value='Ko(0,1/2)')})
        self.assertEqual(distinct_counters(item), {'bb':['aa','ab'], 'cc':['ac']})
        item['steps'].append(dict(move='pass'))
        self.assertFalse(distinct_counters(item))

    def test_race_has_separate_groups_with_shared_and_private_liberties(self):
        from .generate_tsumego import adjacent, chains
        for r in positions(146, 20, race=True):
            area, black, white = [points(r[k]) for k in ('area', 'black', 'white')]
            inside = white & area
            self.assertEqual(len(list(chains(inside))), 1)
            self.assertFalse(adjacent(inside) & (white - area))
            target = next(c for c in chains(black) if c & points([r['target']]))
            empty = area - black - white
            a, b = adjacent(target) & empty, adjacent(inside) & empty
            self.assertTrue(a & b and a - b and b - a)
            self.assertTrue(13 <= len(empty) <= 16)
