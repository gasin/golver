"""Checks for the optional numbered corner suite. No solver processes needed."""
from argparse import Namespace
import json
import unittest
from unittest.mock import patch

from . import golver168
from . import spec_benchmark as bench


class CornerSuiteTest(unittest.TestCase):
    def test_numbering_and_baseline(self):
        suite = bench.read_json(bench.MANIFEST.with_name("golver-168.json"))
        cases = golver168.select(suite, None)
        self.assertEqual(len(set(cases.values())), 168)
        self.assertEqual(len(suite["cases"]), 168)
        identities = sorted([name, bench.digest(data)] for name, data in cases.items())
        self.assertEqual(bench.digest(json.dumps(identities, separators=(",", ":")).encode()),
                         "1fa3a99166573279966b117d38385a95a6c27c1471af9fe7790b42a67d8c90c4")
        for n, sgf in enumerate(cases.values(), 1):
            self.assertIn(b"PL[W]" if n <= 120 else b"PL[B]", sgf)
        selected = golver168.select(suite, [168, 1, 1])
        self.assertEqual(list(selected), ["golver-168-001", "golver-168-168"])
        refs = suite["cases"].values()
        self.assertEqual(sum(row["legal_moves"] for row in refs), 3283)
        self.assertEqual(sum(row["evaluations"] for row in refs), 8_544_209_002)

    def test_check_exact_table_ties_and_cutoffs(self):
        # Synthetic input only. The table includes an inferior ko and a pass.
        table = {"ab": "Ko(0,1/2)", "bb": "Ko(0,-1/2)", "pass": "Dead"}
        case = dict(sgf="sample", legal_moves=3, evaluations=40,
                    reference_sha256=bench.digest(b'["sample","Ko(0,1/2)",{"ab":"Ko(0,1/2)","bb":"Ko(0,-1/2)","pass":"Dead"}]'))
        ref = {"cases": {"sample": case}}
        row = dict(case="sample", mode="initial-values", value=table["ab"],
                   rule_states=11, attack_states=9, board_states=5)

        def verify(moves):
            return golver168.check(ref, [dict(row, initial=moves)])

        result = verify(dict(reversed(list(table.items()))))
        self.assertEqual(result["matched"], 1)
        self.assertEqual(result["matched_evaluations"], 25)
        self.assertEqual(result["matched_reference_evaluations"], 40)
        self.assertEqual(verify(dict(table, bb="Ko(0,-3/2)"))["changed_values"], ["sample"])
        self.assertEqual(verify(dict(table, bb=table["ab"]))["not_unique_placement"], ["sample"])
        self.assertEqual(verify({"ab": table["ab"]})["incomplete"], ["sample"])
        self.assertEqual(golver168.check(ref, [row])["incomplete"], ["sample"])

    def test_suite_defaults_and_selection_guards(self):
        with (
            patch("sys.argv", ["bench", "run", "--suite", "golver-168", "--problems", "30"]),
            patch.object(bench, "record", return_value=0) as record,
        ):
            self.assertEqual(bench.main(), 0)
        args = record.call_args.args[0]
        self.assertEqual((args.mode, args.runs, args.budget), ("initial-values", 1, 1_000_000_000))
        manifest = bench.read_json(bench.MANIFEST.with_name("golver-168.json"))
        suite, cases, tiers = bench.manifest_cases(args, manifest)
        self.assertEqual((suite, list(cases), tiers), ("public/golver-168", ["golver-168-030"], None))
        with self.assertRaisesRegex(ValueError, "--problems"):
            bench.manifest_cases(Namespace(**{**vars(args), "suite": None}), {})
        with self.assertRaisesRegex(ValueError, "--gotools"):
            bench.manifest_cases(Namespace(**{**vars(args), "gotools": "dir", "gotools_suite": "file"}), {})

    def test_problem_numbers_respect_each_suite(self):
        for suite, number in (("tsumego-ou-2026", 13), ("golver-168", 0), ("golver-168", 169)):
            args = Namespace(suite=suite, problems=[number], gotools=None, gotools_suite=None)
            with self.assertRaisesRegex(ValueError, "problem numbers"):
                bench.manifest_cases(args, {})
