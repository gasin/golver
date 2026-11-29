import csv
import hashlib
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import gotools_bench as bench


def fake_native(argv, *, cwd, stdout, check):
    paths = argv[argv.index("--sgf") + 1:]
    modes = [argv[argv.index("--mode") + 1]] if "--mode" in argv else ["value", "trace"]
    writer = csv.DictWriter(stdout, ("fixture turn target mode limit runs result evaluations normal pass_adjudication "
                                         "median_ms visited_boards ko_pass_delta ko_threat_delta ko_pass_order "
                                         "ko_threat_order sgf_path trace_end first_seen_at infinite_passes input_sgf").split(),
                            delimiter="\t", lineterminator="\n")
    writer.writeheader()
    for path in paths:
        sgf = Path(path).read_text()
        for mode in modes:
            writer.writerow(dict(fixture=path, turn="B" if "PL[B]" in sgf else "W", target="aa", mode=mode,
                                 limit=argv[argv.index("--budget") + 1], runs=argv[argv.index("--runs") + 1],
                                 result="Alive", evaluations="0", normal="0", pass_adjudication="0",
                                 visited_boards="1", median_ms="0.25", input_sgf=sgf,
                                 trace_end="board" if mode == "trace" else ""))


class GoToolsBenchmarkTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.prepared = self.root / "prepared"
        self.prepared.mkdir()
        self.source_hash = "1" * 64
        self.sgf = "(;SZ[3]PL[W]AW[aa]TR[aa]XQ[aa][ab])"
        for name in ("a", "b"):
            (self.prepared / f"{name}.sgf").write_text(self.sgf)
        (self.prepared / "source.json").write_text(json.dumps({"archive_sha256": self.source_hash}))
        self.manifest = self.prepared / "manifest.tsv"
        with self.manifest.open("w", newline="") as f:
            writer = csv.DictWriter(f, bench.FIELDS, delimiter="\t", lineterminator="\n")
            writer.writeheader()
            for name in ("a", "b"):
                writer.writerow(dict(case=f"private-{name}-W", source_id=f"source-{name}", turn="W",
                                     sgf_sha256=hashlib.sha256(self.sgf.encode()).hexdigest(), sgf=f"{name}.sgf"))

    def run_bench(self, name="test", native=fake_native, mode="both", max_cases=None,
                  sample_positions=None, **settings):
        run = bench.subprocess.run

        def dispatch(argv, **kwargs):
            return native(argv, **kwargs) if argv[0] == __file__ else run(argv, **kwargs)

        with (patch.object(bench, "build_benchmark", return_value=Path(__file__)),
              patch.object(bench, "git_revision", return_value=("abcdef", True)),
              patch("subprocess.run", side_effect=dispatch)):
            return bench.run(self.root, name, mode, 100, 1, max_cases, sample_positions, **settings)

    def test_sample_picks_both_turns_by_hash_across_manifest(self):
        # The SHA-256 ranks start bf61c612 for source-a and 73d35498 for source-b.
        black = self.sgf.replace("PL[W]", "PL[B]")
        with self.manifest.open("a", newline="") as file:
            writer = csv.DictWriter(file, bench.FIELDS, delimiter="\t", lineterminator="\n")
            for name in ("b", "a"):
                path = self.prepared / f"{name}-black.sgf"
                path.write_text(black)
                writer.writerow(dict(case=f"private-{name}-B", source_id=f"source-{name}", turn="B",
                                     sgf_sha256=hashlib.sha256(black.encode()).hexdigest(), sgf=path.name))

        summary = json.loads(self.run_bench(mode="value", sample_positions=1))
        self.assertEqual(summary["cases"], 2)
        self.assertEqual(summary["sampling"], {"method": "sha256-source-id-v1", "positions": 1})
        cases = bench.read_cases(self.prepared, None, 1)
        self.assertEqual([r["case"] for r in cases], ["private-b-W", "private-b-B"])
        lines = self.manifest.read_text().splitlines()
        self.manifest.write_text("\n".join([lines[0], *reversed(lines[1:])]) + "\n")
        self.assertEqual(bench.read_cases(self.prepared, None, 1), cases[::-1])
        for count in (0, 3):
            with self.assertRaisesRegex(ValueError, "sample size"):
                bench.read_cases(self.prepared, None, count)

    def test_sample_requires_unique_source_turn_pairs(self):
        with self.assertRaisesRegex(ValueError, "mutually exclusive"):
            bench.read_cases(self.prepared, 1, 1)
        with self.assertRaisesRegex(ValueError, "both starting turns"):
            bench.read_cases(self.prepared, None, 1)
        self.manifest.write_text(self.manifest.read_text().replace("source-b", "source-a"))
        with self.assertRaisesRegex(ValueError, "repeats a source ID"):
            bench.read_cases(self.prepared, None, 1)

    def test_summary_records_target_size_filter(self):
        source = self.prepared / "source.json"
        source.write_text(json.dumps({"archive_sha256": self.source_hash, "min_target_stones": 5}))
        self.assertEqual(json.loads(self.run_bench())["min_target_stones"], 5)
        source.write_text(json.dumps({"archive_sha256": self.source_hash, "min_target_stones": "private"}))
        with self.assertRaisesRegex(ValueError, "min_target_stones"):
            self.run_bench("invalid")

    def test_public_summary_and_private_reproducible_snapshot(self):
        serialized = self.run_bench()
        stats = json.loads(serialized)
        self.assertEqual(stats["cases"], 2)
        self.assertEqual(stats["archive_sha256"], self.source_hash)
        self.assertEqual(stats["min_target_stones"], 1)
        self.assertEqual(stats["modes"]["trace"]["visited_boards"], 2)
        self.assertEqual(stats["modes"]["value"]["results"]["Alive"], 2)
        self.assertEqual(stats["modes"]["value"]["sum_median_ms"], 0.5)
        self.assertEqual(stats["modes"]["value"]["evaluations"], 0)
        for private in (str(self.root), "private-a-W", "source-b", bench.PRIVATE, "(;SZ"):
            self.assertNotIn(private, serialized)
        reports = self.root / "runs" / "test"
        self.assertEqual((reports / "summary.json").read_text(), serialized)
        with (reports / "manifest.tsv").open() as file:
            manifest = list(csv.DictReader(file, delimiter="\t"))
        self.assertEqual([r["case"] for r in manifest], ["private-a-W", "private-b-W"])
        self.assertTrue(all(r[bench.PRIVATE] == "1" for r in manifest))
        rows = bench.READ_SNAPSHOT(reports / "details.tsv")
        self.assertEqual(len(rows), 4)
        self.assertEqual(rows[(bench.PRIVATE + "/private-a-W", "W", "aa", "trace")]["input_sgf"], self.sgf)
        again = json.loads(self.run_bench("again", mode="value"))
        prefix = json.loads(self.run_bench("one", mode="value", max_cases=1))
        self.assertEqual(stats["input_set_sha256"], again["input_set_sha256"])
        self.assertNotEqual(stats["input_set_sha256"], prefix["input_set_sha256"])
        self.assertEqual(prefix["cases"], 1)
        with self.assertRaisesRegex(ValueError, "already exists"):
            self.run_bench()
        self.assertEqual((reports / "summary.json").read_text(), serialized)

    def test_rejects_missing_and_duplicate_rows(self):
        def missing(argv, **kwargs):
            fake_native(argv[:-1], **kwargs)
        def duplicate(argv, **kwargs):
            fake_native([*argv, argv[-1]], **kwargs)
        for native in [missing, duplicate]:
            with self.subTest(native=native), self.assertRaises(ValueError):
                self.run_bench(native=native)
            self.assertEqual(list((self.root / "runs").iterdir()), [])

    def test_cnn_settings_are_forwarded_and_recorded(self):
        model = self.root / "input-model.bin"
        data = b"test model"
        model.write_bytes(data)
        digest = hashlib.sha256(data).hexdigest()

        def native(argv, **kwargs):
            staged = Path(argv[argv.index("--model") + 1])
            self.assertEqual(staged.read_bytes(), data)
            self.assertEqual(argv[argv.index("--cnn-min-candidates") + 1], "5")
            fake_native(argv, **kwargs)

        summary = json.loads(self.run_bench(native=native, model=model, cnn_min_candidates=5))
        self.assertEqual(summary["cnn_model_sha256"], digest)
        self.assertEqual(summary["cnn_min_candidates"], 5)
        run = self.root / "runs" / "test"
        rows = bench.READ_SNAPSHOT(run / "details.tsv")
        self.assertTrue(all(row["cnn_model_sha256"] == digest and row["cnn_min_candidates"] == "5"
                            for row in rows.values()))
        self.assertFalse((run / "model.bin").exists())

    def test_rejects_changed_input(self):
        (self.prepared / "b.sgf").write_text("(;SZ[2])")
        with self.assertRaisesRegex(ValueError, "differs from its manifest"):
            self.run_bench()
        self.assertEqual(list((self.root / "runs").iterdir()), [])

    def test_rejects_absolute_paths_and_wrong_turn(self):
        text = self.manifest.read_text()
        self.manifest.write_text(text.replace("\ta.sgf", f"\t{self.prepared}/a.sgf"))
        with self.assertRaisesRegex(ValueError, "outside"):
            self.run_bench()
        self.manifest.write_text(text.replace("source-a\tW", "source-a\tB"))
        with self.assertRaisesRegex(ValueError, "turn"):
            self.run_bench()


if __name__ == "__main__":
    unittest.main()
