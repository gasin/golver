"""Synthetic fixtures only. The frozen suites and their SGFs stay outside Git."""

from contextlib import redirect_stdout
from copy import deepcopy
from io import StringIO
import unittest
from unittest.mock import patch

from . import spec_benchmark as bench


def fixture():
    rows = [dict(case=f"test{i}-B", mode="initial-values", value="Dead",
                 initial={"pass": "Dead"}, rule_states=1, board_states=2, attack_states=3,
                 board_layouts=4, generated_moves=5, median_ms=ms, peak_rss_kib=600)
            for i, ms in enumerate([100, 10000])]
    return dict(format=1, suite="golver-private-gotools/speed-v2-hard", spec_revision="s",
                input_set_sha256="inputs", budget=100_000_000, results=rows,
                tiers={row["case"]: "hard" for row in rows})


class SpeedBenchmarkTest(unittest.TestCase):
    def test_duplicate_results_are_rejected_before_aggregation(self):
        base = fixture()
        for suite in (base["suite"], "public/spec-v2"):
            base["suite"] = suite
            duplicate = deepcopy(base)
            duplicate["results"].insert(0, dict(base["results"][0], value="Unknown"))
            for a, b in ((base, duplicate), (duplicate, base)):
                with self.assertRaisesRegex(ValueError, "duplicate"):
                    bench.compare(a, b, False)

    @patch("scripts.benchmarks.spec_benchmark.subprocess.run")
    def test_duplicate_move_rows_cannot_overwrite_a_value(self, run):
        run.return_value.returncode = 0
        run.return_value.stderr = "rule_states=1 attack_states=2 board_states=3\nvalue=Alive solve_ns=10"
        run.return_value.stdout = "move pass Dead\nmove pass Alive"
        with self.assertRaisesRegex(ValueError, "duplicate first move"):
            bench.measure(["solver"], "test.sgf", "initial-values", False)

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
        tiers = {f"test{i}-B": name for i, name in enumerate(
            ["light"] * 20 + ["medium"] * 20 + ["heavy"] * 20)}
        suite = dict(suite="golver-private-gotools/speed-v2", tiers=tiers, cases=dict(tiers))
        self.assertEqual(bench.speed_tiers(**suite), tiers)
        tiers["test0-B"] = "heavy"
        with self.assertRaisesRegex(ValueError, "20 cases"):
            bench.speed_tiers(**suite)
        for mapping in (tiers, suite["cases"]):
            mapping["test1-W"] = mapping.pop("test0-B")
        tiers["test1-W"] = "light"
        with self.assertRaisesRegex(ValueError, "duplicate"):
            bench.speed_tiers(**suite)
