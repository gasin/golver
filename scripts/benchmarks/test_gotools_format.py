import gzip
import tempfile
import unittest
from pathlib import Path
from zipfile import ZipFile

from .gotools_format import FormatError, iter_problems


class GoToolsFormatTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.archive = Path(folder.name) / "synthetic.zip"

    def write_groups(self, groups):
        with ZipFile(self.archive, "w") as archive:
            archive.writestr("readme", "Synthetic test archive")
            for name, body in groups.items():
                archive.writestr(name, gzip.compress(body.encode("ascii")))

    def test_multiline_records_and_unlabelled_positions_ignore_solutions(self):
        # Invented positions and IDs. The reader only needs the setup, including
        # for a problem with no published line of play.
        self.write_groups({
            "nested/D9002P.GZ": "$ p9002001\nASS?SR[SS]\n",
            "d9001p.gz": (
                "preamble\r\n$ P9001002\r\nACA?BD\\\r\nAAC[CA][AC]\r\n"
                "A+d#ignored\r\n:ignored continuation:\r\n"
                "$ P9001003\r\nABD?CA\r\n"
            ),
        })
        data = list(iter_problems(self.archive))
        self.assertEqual([p.problem_id for p in data], ["P9001002", "P9001003", "P9002001"])
        self.assertEqual([p.source_group for p in data], ["d9001p", "d9001p", "d9002p"])
        self.assertEqual(data[0].black, {"ca", "ac"})
        self.assertEqual(data[0].white, {"bd"})
        self.assertEqual(data[0].targets, ("ca", "ac"))
        self.assertEqual(data[1].targets, ())
        self.assertEqual(data[2].black, {"ss"})

    def test_unusable_overlap_keeps_the_following_position_readable(self):
        self.write_groups({"d9001p.gz": "$ P9001001\nABB?BB\n$ P9001002\nAAA?BB\n"})
        first, second = iter_problems(self.archive)
        self.assertEqual(first.issue, "overlapping_stones")
        self.assertIsNone(second.issue)

    def test_malformed_setups_and_identifiers(self):
        bad = [
            "$ invalid\nAAA\n", "$ P9002001\nAAA\n",
            "$ P9001001\nAAA\n$ P9001001\n?BB\n",
            "$ P9001001\nATT\n", "$ P9001001\nAAA[CC]\n",
            "$ P9001001\nAAA\\\n", "$ P9001001\n",
        ]
        for body in bad:
            with self.subTest(body=body):
                self.write_groups({"d9001p.gz": body})
                with self.assertRaises(FormatError):
                    list(iter_problems(self.archive))

    def test_missing_duplicate_or_corrupt_groups(self):
        self.write_groups({})
        with self.assertRaisesRegex(FormatError, "no GoTools"):
            list(iter_problems(self.archive))
        self.write_groups({"d9001p.gz": "", "sub/d9001p.gz": ""})
        with self.assertRaisesRegex(FormatError, "duplicate source group"):
            list(iter_problems(self.archive))
        with ZipFile(self.archive, "w") as archive:
            archive.writestr("d9001p.gz", b"invalid")
        with self.assertRaises(FormatError):
            list(iter_problems(self.archive))


if __name__ == "__main__":
    unittest.main()
