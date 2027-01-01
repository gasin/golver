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
    return dict(format=1, suite="public/spec-v3", spec_version="3.0.0", spec_revision="s",
                input_set_sha256="inputs", budget=100_000_000, results=[row], peak_rss_kib=600)


class BenchmarkTest(unittest.TestCase):
    def test_concurrent_run_is_rejected_before_starting_the_solver(self):
        with TemporaryDirectory() as directory, patch.object(bench, "gettempdir", return_value=directory):
            argv = ["benchmark", "run", "--suite", "tsumego-ou-2026", "--problems", "1"]
            with patch("sys.argv", argv), patch.object(bench, "record", return_value=0) as record:
                with bench.exclusive_run(), redirect_stderr(StringIO()) as err:
                    with self.assertRaises(SystemExit) as failure:
                        bench.main()
                    self.assertEqual(failure.exception.code, 2)
                    self.assertIn("already running", err.getvalue())
                    record.assert_not_called()
                self.assertEqual(bench.main(), 0)
                record.assert_called_once()

    def test_failed_run_releases_the_lock(self):
        with TemporaryDirectory() as directory, patch.object(bench, "gettempdir", return_value=directory):
            with self.assertRaisesRegex(RuntimeError, "interrupted"):
                with bench.exclusive_run():
                    raise RuntimeError("interrupted")
            with bench.exclusive_run():
                pass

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
                    patch.object(bench.subprocess, "check_output", side_effect=["cli (tsumego-spec 3.0.0)", "rustc test"]),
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
            args = Namespace(gotools=None, gotools_suite=None, suite=None, problems=None)
            suite, cases, tiers = bench.manifest_cases(args, bench.read_json(bench.MANIFEST))
            self.assertEqual(suite, "public/spec-v3")
            self.assertEqual(len(cases), 21)
            self.assertIsNone(tiers)
            with redirect_stdout(StringIO()):
                self.assertEqual(bench.compare(fixture(), fixture(), False), 0)

    def test_championship_is_opt_in_and_can_run_a_numbered_subset(self):
        args = Namespace(gotools=None, gotools_suite=None, suite="tsumego-ou-2026", problems=None)
        manifest = bench.read_json(bench.MANIFEST)
        suite, cases, tiers = bench.manifest_cases(args, manifest)
        self.assertEqual(suite, "public/tsumego-ou-2026")
        self.assertIsNone(tiers)
        self.assertEqual(len(set(cases.values())), 12)
        for n, targets in enumerate([4, 3, 3, 3, 4, 5, 2, 3, 3, 2, 2, 2], 1):
            sgf = cases[f"tsumego-ou-2026-{n:02d}"]
            self.assertIn(b"PL[B]", sgf)
            self.assertEqual(sgf.split(b"TR")[1].split(b"XQ")[0].count(b"["), targets)
        args.problems = [7, 1, 4, 6, 1]
        _, selected, _ = bench.manifest_cases(args, manifest)
        expected = [f"tsumego-ou-2026-{n:02d}" for n in (1, 4, 6, 7)]
        self.assertEqual(list(selected), expected)
        self.assertEqual(selected, {case: cases[case] for case in expected})

    def test_numbered_problems_cannot_silently_run_another_suite(self):
        args = Namespace(gotools=None, gotools_suite=None, suite=None, problems=[1])
        with self.assertRaisesRegex(ValueError, "--problems requires"):
            bench.manifest_cases(args, {})
        args.suite = "tsumego-ou-2026"
        args.gotools = args.gotools_suite = Path("private")
        with self.assertRaisesRegex(ValueError, "cannot be combined"):
            bench.manifest_cases(args, {})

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
