import csv
import hashlib
import tempfile
import unittest
from pathlib import Path

from . import gotools_cases as bench


class GoToolsCaseTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.prepared = self.root / "prepared"
        self.prepared.mkdir()

        self.sgf = "(;SZ[3]PL[W]AW[aa]TR[aa]XQ[aa][ab])"
        for name in ("a", "b"):
            (self.prepared / f"{name}.sgf").write_text(self.sgf)
        self.manifest = self.prepared / "manifest.tsv"
        with self.manifest.open("w", newline="") as f:
            writer = csv.DictWriter(f, bench.FIELDS, delimiter="\t", lineterminator="\n")
            writer.writeheader()
            for name in ("a", "b"):
                writer.writerow(dict(case=f"private-{name}-W", source_id=f"source-{name}", turn="W",
                                     sgf_sha256=hashlib.sha256(self.sgf.encode()).hexdigest(), sgf=f"{name}.sgf"))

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

    def test_rejects_absolute_paths_and_wrong_turn(self):
        text = self.manifest.read_text()
        self.manifest.write_text(text.replace("\ta.sgf", f"\t{self.prepared}/a.sgf"))
        with self.assertRaisesRegex(ValueError, "outside"):
            bench.read_cases(self.prepared, None)
        self.manifest.write_text(text.replace("source-a\tW", "source-a\tX"))
        with self.assertRaisesRegex(ValueError, "turn"):
            bench.read_cases(self.prepared, None)


if __name__ == "__main__":
    unittest.main()
