from argparse import Namespace
from contextlib import redirect_stderr, redirect_stdout
from copy import deepcopy
from io import StringIO
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from . import spec_benchmark as bench


def fixture():
    row = dict(case="test-B", mode="value", value="Dead", rule_states=1,
               board_states=2, attack_states=3, median_ms=10, peak_rss_kib=600)
    return dict(format=1, suite="public/spec-v3", spec_version="3.0.0-draft.1", spec_revision="s",
                input_set_sha256="inputs", budget=100_000_000, results=[row], peak_rss_kib=600)


class BenchmarkTest(unittest.TestCase):
    @patch.object(bench, "measure_suite", return_value=(fixture()["results"], None))
    @patch.object(bench, "manifest_cases", return_value=("public/spec-v3", {}, None))
    def test_solver_revision_is_independent_of_the_checkout(self, _cases, _measure):
        with TemporaryDirectory() as directory:
            solver = Path(directory) / "other-build"
            solver.write_bytes(b"external executable")
            for revision in (None, "a" * 40):
                output = Path(directory) / f"{revision}.json"
                argv = ["benchmark", "run", "--solver", str(solver), "--spec-revision", "model",
                        "--output", str(output)]
                if revision:
                    argv += ["--solver-revision", revision]
                with (
                    patch("sys.argv", argv),
                    patch.object(bench, "git", side_effect=["b" * 40, " M file"]),
                    patch.object(bench.platform, "platform", return_value="test"),
                    patch.object(bench.subprocess, "check_output", side_effect=["cli (tsumego-spec 3.0.0-draft.1)", "rustc test"]),
                ):
                    self.assertEqual(bench.main(), 0)
                record = json.loads(output.read_text())
                self.assertEqual(record["solver_revision"], revision)
                self.assertEqual(record["solver_binary_sha256"], bench.digest(solver.read_bytes()))
                self.assertEqual(record["spec_revision"], "model")
                self.assertEqual(record["checkout_revision"], "b" * 40)
                self.assertTrue(record["checkout_dirty"])

    def test_solver_revision_does_not_resolve_a_moving_ref_in_the_runner(self):
        with patch("sys.argv", ["benchmark", "run", "--solver-revision", "HEAD"]), redirect_stderr(StringIO()) as err:
            with self.assertRaises(SystemExit) as failure:
                bench.main()
        self.assertEqual(failure.exception.code, 2)
        self.assertIn("--solver-revision", err.getvalue())

    def test_legacy_values_and_unversioned_comparisons_are_rejected(self):
        legacy = fixture()
        legacy["results"][0]["value"] = "Ko(0,0,0,0,0)"
        with self.assertRaisesRegex(ValueError, "invalid exact"):
            bench.compare(legacy, legacy, False)
        for version in [None, "2.0.0"]:
            with self.assertRaisesRegex(ValueError, "spec_version"):
                bench.compare(fixture(), dict(fixture(), spec_version=version), False)

    def test_duplicate_results_are_rejected_before_aggregation(self):
        base = fixture()
        duplicate = deepcopy(base)
        duplicate["results"].insert(0, dict(base["results"][0], value="Unknown"))
        for a, b in ((base, duplicate), (duplicate, base)):
            with self.assertRaisesRegex(ValueError, "duplicate"):
                bench.compare(a, b, False)

    def test_public_run_and_comparison_need_no_private_modules(self):
        with patch.dict("sys.modules", {"scripts.benchmarks.gotools.suite": None,
                                        "scripts.gotools_private": None}):
            args = Namespace(gotools=None, gotools_suite=None)
            suite, cases, tiers = bench.manifest_cases(args, bench.read_json(bench.MANIFEST))
            self.assertEqual(suite, "public/spec-v3")
            self.assertTrue(cases)
            self.assertIsNone(tiers)
            with redirect_stdout(StringIO()):
                self.assertEqual(bench.compare(fixture(), fixture(), False), 0)

    def test_private_run_requires_both_options(self):
        for root, path in [(None, Path("selection")), (Path("root"), None)]:
            with self.assertRaisesRegex(ValueError, "--gotools-suite"):
                bench.manifest_cases(Namespace(gotools=root, gotools_suite=path), {})

    @patch("scripts.benchmarks.spec_benchmark.subprocess.run")
    def test_duplicate_move_rows_cannot_overwrite_a_value(self, run):
        run.return_value.returncode = 0
        run.return_value.stderr = "rule_states=1 attack_states=2 board_states=3\nvalue=Alive solve_ns=10"
        run.return_value.stdout = "move pass Dead\nmove pass Alive"
        with self.assertRaisesRegex(ValueError, "duplicate first move"):
            bench.measure(["solver"], "test.sgf", "initial-values", False)
