import csv
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


COMPARE = Path(__file__).with_name("compare-search.py")
ROW = dict(fixture="ko", turn="B", target="aa", mode="trace", limit="1000",
           runs="1", input_sgf="(;SZ[3]PL[B]TR[aa]XQ[ab])", result="Ko",
           visited_boards="3", evaluations="20", normal="17", pass_adjudication="3", median_ms="0.5",
           ko_pass_delta="0", ko_threat_delta="0", ko_pass_order="attack",
           ko_threat_order="", sgf_path=";B[];W[];B[aa];W[ab]", trace_end="repetition",
           first_seen_at="0", infinite_passes="")
UNKNOWN = dict(ROW, result="Unknown", sgf_path="", trace_end="", first_seen_at="",
               ko_pass_delta="", ko_threat_delta="", ko_pass_order="", evaluations="1000", normal="997")
VALUE = dict(ROW, mode="value", sgf_path="", trace_end="", first_seen_at="")
ALIVE = dict(ROW, result="Alive", ko_pass_delta="", ko_threat_delta="", ko_pass_order="",
             trace_end="board", first_seen_at="")


def write_snapshot(path, rows):
    with path.open("w", newline="") as file:
        writer = csv.DictWriter(file, fieldnames=list(rows[0] if rows else ROW), delimiter="\t")
        writer.writeheader()
        writer.writerows(rows)


def run_tool(*args):
    return subprocess.run([sys.executable, COMPARE, *args], capture_output=True, text=True)


class ComparisonTests(unittest.TestCase):
    def compare(self, before, after):
        with tempfile.TemporaryDirectory() as directory:
            baseline = Path(directory) / "before.tsv"
            candidate = Path(directory) / "after.tsv"
            write_snapshot(baseline, before)
            write_snapshot(candidate, after)
            return run_tool(baseline, candidate)

    def test_check_validates_one_snapshot(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "snapshot.tsv"
            write_snapshot(path, [VALUE, ROW])
            good = run_tool("--check", path)
            self.assertEqual(good.returncode, 0, good.stderr)
            self.assertIn("Validated 2 rows", good.stdout)
            for rows in ([dict(ROW, trace_end="")], [VALUE, ALIVE]):
                write_snapshot(path, rows)
                bad = run_tool("--check", path)
                self.assertEqual(bad.returncode, 2, bad.stderr)
                self.assertFalse(bad.stdout)

    def test_check_and_comparison_take_distinct_arguments(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "snapshot.tsv"
            write_snapshot(path, [VALUE])
            for args in [(), (path,), ("--check",), ("--check", path, path),
                         (path, path, "--check", path)]:
                with self.subTest(args=args):
                    self.assertEqual(run_tool(*args).returncode, 2)

    def test_work_deltas_and_changes_in_coverage(self):
        faster = dict(ROW, visited_boards="2", evaluations="18", normal="15")
        result = self.compare([ROW], [faster])
        self.assertEqual(result.returncode, 0, result.stderr)
        row = next(csv.DictReader(result.stdout.splitlines(), delimiter="\t"))
        self.assertEqual((row["verdict"], row["boards_delta"], row["eval_delta"]), ("same", "-1", "-2"))
        for before, after, verdict, code in [
            (UNKNOWN, ROW, "newly_solved", 0), (ROW, UNKNOWN, "lost", 1),
            (UNKNOWN, UNKNOWN, "unresolved", 0),
        ]:
            with self.subTest(verdict=verdict):
                result = self.compare([before], [after])
                self.assertEqual(result.returncode, code, result.stderr)
                self.assertIn(verdict, result.stdout)

    def test_cached_boards_are_compared_when_present_in_both_snapshots(self):
        before = dict(ROW, cached_boards="10", cached_nonterminal_boards="7")
        after = dict(ROW, cached_boards="8", cached_nonterminal_boards="6")
        result = self.compare([before], [after])
        self.assertEqual(result.returncode, 0, result.stderr)
        row = next(csv.DictReader(result.stdout.splitlines(), delimiter="\t"))
        self.assertEqual((row["cached_boards_delta"], row["cached_nonterminal_boards_delta"]), ("-2", "-1"))
        self.assertEqual(self.compare([ROW], [after]).returncode, 0)
        self.assertEqual(self.compare([before], [dict(after, cached_boards="2")]).returncode, 2)

    def test_full_value_and_trace_differences_are_reported(self):
        for row, field, value in [
            (ROW, "ko_pass_delta", "1"), (ROW, "ko_threat_order", "attack"),
            (ROW, "ko_pass_order", "defense"), (ROW, "sgf_path", ";B[ab];W[]"),
            (ALIVE, "trace_end", "passes"), (ROW, "first_seen_at", "1"),
            (ROW, "infinite_passes", "0"),
        ]:
            with self.subTest(field=field):
                result = self.compare([row], [dict(row, **{field: value})])
                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertIn(field, result.stderr)

    def test_malformed_answers_cannot_self_compare_as_same(self):
        for row in [
            dict(ROW, ko_pass_delta=""), dict(ROW, ko_threat_delta="0.5"),
            dict(ROW, ko_threat_order="omega(attack)"), dict(ROW, ko_pass_order="unknown"),
            dict(ALIVE, ko_pass_order="attack"), dict(UNKNOWN, ko_threat_delta="0"),
            dict(VALUE, sgf_path=";B[]"), dict(UNKNOWN, trace_end="board"),
            dict(ROW, trace_end=""), dict(ROW, trace_end="board", first_seen_at=""),
            dict(ALIVE, sgf_path=""), dict(ALIVE, first_seen_at="0"),
            dict(ROW, first_seen_at="4"), dict(ROW, first_seen_at="-1"),
            dict(ROW, infinite_passes="-1"), dict(ROW, infinite_passes="1"),
            dict(ROW, infinite_passes="4"), dict(ROW, infinite_passes="0,0"),
            dict(ROW, sgf_path=";B[];B[ab]"), dict(ROW, sgf_path=";B[aa]trailing"),
            dict(UNKNOWN, evaluations="999", normal="996"), dict(ROW, pass_adjudication="5"),
            dict(ROW, normal="-1", pass_adjudication="21"), dict(ROW, visited_boards="22"),
            dict(ROW, runs="0"), dict(ROW, median_ms="NaN"), dict(ROW, median_ms="-1"),
        ]:
            with self.subTest(row=row):
                result = self.compare([row], [row])
                self.assertEqual(result.returncode, 2, result.stderr)

    def test_terminal_root_with_no_moves(self):
        row = dict(ALIVE, sgf_path="", evaluations="0", normal="0", pass_adjudication="0",
                   visited_boards="1", limit="0")
        result = self.compare([row], [row])
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_ko_at_a_permanent_wait(self):
        settled = dict(ROW, sgf_path=";B[];W[];B[]", trace_end="passes", first_seen_at="",
                       infinite_passes="0", ko_pass_order="omega(attack)")
        good = self.compare([settled], [settled])
        self.assertEqual(good.returncode, 0, good.stderr)
        for fields in [dict(infinite_passes=""), dict(first_seen_at="0"),
                       dict(sgf_path=";B[];W[];B[ab]")]:
            bad = dict(settled, **fields)
            with self.subTest(fields=fields):
                self.assertEqual(self.compare([bad], [bad]).returncode, 2)

    def test_mode_pairs(self):
        for trace, expected_code in [
            (ROW, 0), (UNKNOWN, 0), (ALIVE, 2), (dict(ROW, ko_pass_delta="1"), 2),
            (dict(ROW, ko_pass_order="defense"), 2), (dict(ROW, ko_pass_order="omega(attack)"), 2),
            (dict(ROW, input_sgf="different"), 2),
        ]:
            with self.subTest(trace=trace):
                rows = [VALUE, trace]
                result = self.compare(rows, rows)
                self.assertEqual(result.returncode, expected_code, result.stderr)

        # A finite alternating prefix can be absorbed by an omega interval.
        rows = [dict(VALUE, ko_pass_order="attack,defense,omega(attack)"),
                dict(ROW, ko_pass_order="omega(attack)")]
        result = self.compare(rows, rows)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_quoted_fixture_path(self):
        row = dict(ROW, fixture='dir/a\t"ko"\nb.sgf')
        result = self.compare([row], [row])
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_incompatible_snapshots_are_rejected(self):
        for rows in [[dict(ROW, limit="100")], [dict(ROW, input_sgf="(;SZ[4])")],
                     [dict(ROW, target="bb")], [ROW, ROW], []]:
            with self.subTest(rows=rows):
                self.assertEqual(self.compare([ROW], rows).returncode, 2)

    def test_subset_still_checks_candidate_identity_and_setup(self):
        with tempfile.TemporaryDirectory() as directory:
            baseline = Path(directory) / "before.tsv"
            candidate = Path(directory) / "after.tsv"
            write_snapshot(baseline, [VALUE, ROW])
            write_snapshot(candidate, [ROW])
            self.assertEqual(run_tool(baseline, candidate).returncode, 2)
            compared = run_tool("--subset", baseline, candidate)
            self.assertEqual(compared.returncode, 0, compared.stderr)
            self.assertEqual(len(compared.stdout.splitlines()), 2)
            for row in (dict(ROW, fixture="extra"), dict(ROW, input_sgf="changed"),
                        dict(ROW, limit="100")):
                write_snapshot(candidate, [row])
                self.assertEqual(run_tool("--subset", baseline, candidate).returncode, 2)

    def test_cnn_model_settings_must_match_when_recorded(self):
        baseline = dict(ROW, cnn_model_sha256="a" * 64, cnn_min_candidates="4")
        self.assertEqual(self.compare([baseline], [baseline]).returncode, 0)
        for row in (ROW, dict(baseline, cnn_model_sha256="b" * 64),
                    dict(baseline, cnn_min_candidates="5"),
                    dict(baseline, cnn_min_candidates="1")):
            self.assertEqual(self.compare([baseline], [row]).returncode, 2)


if __name__ == "__main__":
    unittest.main()
