"""Tiered comparisons use synthetic cases only."""

from contextlib import redirect_stdout
from copy import deepcopy
from io import StringIO
import unittest

from .. import spec_benchmark as bench
from .suite import tier_names


def fixture():
    rows = [dict(case=f"test{i}-B", mode="initial-values", value="Dead",
                 initial={"pass": "Dead"}, rule_states=1, board_states=2, attack_states=3,
                 board_layouts=4, generated_moves=5, median_ms=ms, peak_rss_kib=600)
            for i, ms in enumerate([100, 10000])]
    return dict(format=1, suite="golver-private-gotools/speed-v2-hard", spec_version="3.0.0-draft.1", spec_revision="s",
                input_set_sha256="inputs", budget=100_000_000, results=rows,
                tiers={row["case"]: "hard" for row in rows})


class TieredBenchmarkTest(unittest.TestCase):
    def test_duplicate_results_cannot_skew_timing(self):
        base = fixture()
        bad = deepcopy(base)
        bad["results"].append(bad["results"][0])
        with self.assertRaisesRegex(ValueError, "duplicate"):
            bench.compare(base, bad, False)

    def test_equal_weight_for_each_problem_despite_time_scale(self):
        base = fixture()
        candidate = deepcopy(base)
        candidate["results"][0]["median_ms"] *= 2
        candidate["results"][1]["median_ms"] /= 2
        with redirect_stdout(StringIO()) as out:
            self.assertEqual(bench.compare(base, candidate, False), 0)
        self.assertIn("time geomean: +0.00%", out.getvalue())
        self.assertIn("faster=1 slower=1", out.getvalue())
        self.assertIn("peak_rss_kib: 600 -> 600", out.getvalue())

    def test_partial_or_inconsistent_initial_values_do_not_count_as_speedups(self):
        base = fixture()
        candidate = deepcopy(base)
        del candidate["results"][0]["initial"]
        candidate["results"][1]["initial"]["pass"] = "Alive"
        with redirect_stdout(StringIO()) as out:
            self.assertEqual(bench.compare(base, candidate, False), 1)
        self.assertIn("lost=1 comparable=0", out.getvalue())
        self.assertNotIn("geomean", out.getvalue())

    def test_gains_and_incomplete_searches_are_separate(self):
        base = fixture()
        for row in base["results"]:
            row.pop("initial")
            row["value"] = "Unknown"
        candidate = deepcopy(base)
        candidate["results"][0] = fixture()["results"][0]
        with redirect_stdout(StringIO()) as out:
            self.assertEqual(bench.compare(base, candidate, False), 0)
        self.assertIn("gained=1 lost=0 comparable=0", out.getvalue())

    def test_frozen_tiers_are_required(self):
        base = fixture()
        new = deepcopy(base)
        new["tiers"]["test1-B"] = "medium"
        with self.assertRaisesRegex(ValueError, "tier"):
            bench.compare(base, new, False)

    def test_fixed_and_auxiliary_tiers(self):
        for suite, groups, size in [
            ("speed-v2", ("light", "medium", "heavy"), 20),
            ("aux-v2", ("count", "share"), 30),
        ]:
            suite = f"golver-private-gotools/{suite}"
            tiers = {f"test{i}-B": groups[i // size] for i in range(60)}
            self.assertEqual(tier_names(suite, tiers, tiers), groups)
            with self.assertRaisesRegex(ValueError, "frozen tier"):
                tier_names(suite, tiers, None)
            wrong = {**tiers, "test0-B": groups[1]}
            with self.assertRaisesRegex(ValueError, f"{size} cases"):
                tier_names(suite, tiers, wrong)
            tiers["test1-W"] = tiers.pop("test0-B")
            with self.assertRaisesRegex(ValueError, "duplicate"):
                tier_names(suite, tiers, tiers)
