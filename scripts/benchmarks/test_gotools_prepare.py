import csv
import gzip
import hashlib
import json
import tempfile
import unittest
from pathlib import Path
from zipfile import ZipFile

from .gotools_prepare import prepare


class PrepareTests(unittest.TestCase):
    def test_duplicate_setups_inputs_and_non_destructive_retry(self):
        # A synthetic walled corner, a duplicate ID-independent setup, and an invalid board.
        setup = "ABB?AD?BD?CD?DD?DC?DB?DA"
        records = f"$ P9001001\n{setup}\n$ P9001002\n{setup}\n$ P9001003\nABB?BB\n"
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            with ZipFile(root / "ld40000.zip", "w") as archive:
                archive.writestr("d9001p.gz", gzip.compress(records.encode()))
            summary = prepare(root)
            self.assertEqual(summary["min_target_stones"], 1)
            self.assertEqual((summary["scanned"], summary["selected_positions"], summary["cases"]), (3, 1, 2))
            self.assertEqual(summary["excluded"], {"duplicate_setup": 1, "overlapping_stones": 1})
            prepared = root / "prepared"
            with (prepared / "manifest.tsv").open() as source:
                cases = list(csv.DictReader(source, delimiter="\t"))
            self.assertEqual([case["turn"] for case in cases], ["B", "W"])
            for case in cases:
                self.assertEqual(case["source_id"], "P9001001")
                path = prepared / case["sgf"]
                self.assertTrue(path.name.startswith("gotools-"))
                data = path.read_bytes()
                self.assertEqual(case["sgf_sha256"], hashlib.sha256(data).hexdigest())
                self.assertIn(f"PL[{case['turn']}]".encode(), data)
            with self.assertRaisesRegex(ValueError, "already exists"):
                prepare(root)

    def test_min_target_stones_counts_only_the_selected_chain(self):
        # An enclosed 4x4 corner. DD is disconnected from the stones along the A file.
        wall = ["AE", "BE", "CE", "DE", "EE", "ED", "EC", "EB", "EA"]
        four = ["AA", "AB", "AC", "AD"]
        five = four + ["BD"]
        records = []
        for ordinal, (interior, mark, defender) in enumerate(
            [(five, "", "A"), (four + ["DD"], "", "A"), (five + ["DD"], "[DD]", "A"),
             (five, "", "?")], 1
        ):
            opponent = "?" if defender == "A" else "A"
            setup = "".join(defender + p for p in interior) + "".join(opponent + p for p in wall)
            records.append(f"$ P900100{ordinal}\n{setup}{mark}\n")
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            with ZipFile(root / "ld40000.zip", "w") as archive:
                archive.writestr("d9001p.gz", gzip.compress("".join(records).encode()))
            summary = prepare(root, min_target_stones=5)
            self.assertEqual(summary["excluded"], {"target_chain_too_small": 2})
            self.assertEqual(summary["scanned"], 4)
            prepared = root / "prepared"
            self.assertEqual(json.loads((prepared / "source.json").read_text())["min_target_stones"], 5)
            with (prepared / "manifest.tsv").open() as source:
                cases = [(r["source_id"], r["turn"]) for r in csv.DictReader(source, delimiter="\t")]
            self.assertEqual(cases, [(ident, turn) for ident in ("P9001001", "P9001004")
                                    for turn in ("B", "W")])

    def test_min_target_stones_must_be_positive(self):
        with tempfile.TemporaryDirectory() as temp:
            for n in (0, -1):
                with self.subTest(n=n), self.assertRaisesRegex(ValueError, "must be positive"):
                    prepare(Path(temp), min_target_stones=n)

    def test_failed_import_leaves_no_partial_suite(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            with ZipFile(root / "ld40000.zip", "w") as archive:
                archive.writestr("d9001p.gz", gzip.compress(b"$ P9001001\nABB?AD?BD?CD?DD?DC?DB?DA\n$ invalid"))
            with self.assertRaises(ValueError):
                prepare(root)
            self.assertEqual([p.name for p in root.iterdir()], ["ld40000.zip"])


if __name__ == "__main__":
    unittest.main()
