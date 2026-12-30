from argparse import Namespace
import csv
import hashlib
import json
import tempfile
import unittest
from pathlib import Path

from .cases import FIELDS, read_cases
from .suite import load_suite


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
            writer = csv.DictWriter(f, FIELDS, delimiter="\t", lineterminator="\n")
            writer.writeheader()
            for name in ("a", "b"):
                writer.writerow(dict(case=f"private-{name}-W", source_id=f"source-{name}", turn="W",
                                     sgf_sha256=hashlib.sha256(self.sgf.encode()).hexdigest(), sgf=f"{name}.sgf"))

        source = {"min_target_stones": 5, "selection": "largest-enclosed-chain-v3"}
        (self.prepared / "source.json").write_text(json.dumps(source))
        self.selection = self.root / "gotools-suite.json"
        self.suite = dict(format=1, suite="golver-private-gotools/custom",
                          cases={"private-b-W": hashlib.sha256(self.sgf.encode()).hexdigest()})
        self.selection.write_text(json.dumps(self.suite))
        self.args = Namespace(gotools=self.root, gotools_suite=self.selection,
                              output=self.root / "gotools-result.json")

    def test_only_load_explicitly_selected_inputs(self):
        suite, cases, tiers = load_suite(self.args)
        self.assertEqual(suite, self.suite["suite"])
        self.assertEqual(cases, {"private-b-W": self.sgf.encode()})
        self.assertIsNone(tiers)

    def test_check_both_manifest_and_file_hashes(self):
        (self.prepared / "b.sgf").write_text("changed")
        with self.assertRaisesRegex(ValueError, "SGF differs"):
            load_suite(self.args)
        self.manifest.write_text(self.manifest.read_text().replace(
            self.suite["cases"]["private-b-W"], hashlib.sha256(b"changed").hexdigest()))
        with self.assertRaisesRegex(ValueError, "prepared manifest"):
            load_suite(self.args)

    def test_reject_external_manifest_or_output(self):
        for field in ("gotools_suite", "output"):
            args = Namespace(**vars(self.args))
            setattr(args, field, self.root.parent / "gotools-external.json")
            with self.assertRaisesRegex(ValueError, "inside"):
                load_suite(args)
        self.args.output = self.root / "public.json"
        with self.assertRaisesRegex(ValueError, "--output"):
            load_suite(self.args)

    def test_no_implicit_sampling_or_legacy_path_lists(self):
        for cases in ({}, [{"case": "old", "path": "a.sgf"}] * 20):
            self.selection.write_text(json.dumps(dict(self.suite, cases=cases)))
            with self.assertRaisesRegex(ValueError, "case IDs"):
                load_suite(self.args)

    def test_rejects_absolute_paths_and_wrong_turn(self):
        text = self.manifest.read_text()
        self.manifest.write_text(text.replace("\ta.sgf", f"\t{self.prepared}/a.sgf"))
        with self.assertRaisesRegex(ValueError, "outside"):
            read_cases(self.prepared)
        self.manifest.write_text(text.replace("source-a\tW", "source-a\tX"))
        with self.assertRaisesRegex(ValueError, "turn"):
            read_cases(self.prepared)


if __name__ == "__main__":
    unittest.main()
