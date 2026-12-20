#!/usr/bin/env python3
"""Check private paths and the Git hooks with synthetic files."""

import gzip
import io
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
import zipfile

from scripts.gotools_private import private_root, private_path


ROOT = Path(__file__).resolve().parents[1]


class PrivateDataTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.work = Path(self.temp.name)
        self.repo = self.work / "repo"
        subprocess.run(["git", "init", "-q", self.repo], check=True)

    def git(self, *args, check=True):
        return subprocess.run(["git", *args], cwd=self.repo, capture_output=True, check=check)

    def check_staged(self):
        return subprocess.run([sys.executable, ROOT / "scripts/gotools_private.py", "--check-index"],
                              cwd=self.repo, capture_output=True)

    def test_private_root(self):
        root = private_root(self.work / "outside" / "data")
        self.assertEqual(root.stat().st_mode & 0o777, 0o700)
        self.assertEqual(private_path(root, "prepared", "p.sgf"), root / "prepared" / "p.sgf")
        with self.assertRaises(ValueError):
            private_path(root, "../data-other/escaped")
        root.chmod(0o755)
        with self.assertRaisesRegex(ValueError, "owner-only"):
            private_root(root)

    def test_git_repository_and_escape(self):
        root = private_root(self.work / "private")
        (root / "output").symlink_to(self.repo)
        (self.repo / "private-alias").symlink_to(root)
        with self.assertRaises(ValueError):
            private_root(self.repo / "private-alias" / "new-dir")
        with self.assertRaises(ValueError):
            private_path(root, "output", "p.sgf")
        with self.assertRaises(ValueError):
            private_root(ROOT / "future-private-data")
        subprocess.run(["git", "init", "--bare", "-q", root / "bare.git"], check=True)
        with self.assertRaises(ValueError):
            private_path(root, "bare.git", "some-directory", "p")
        with patch.dict(os.environ, {"GIT_DIR": str(self.work / "invalid-git-dir"),
                                     "GIT_CEILING_DIRECTORIES": str(self.repo)}):
            with self.assertRaises(ValueError):
                private_root(self.repo / "new" / "data")
        with patch.dict(os.environ, {"PATH": ""}):
            with self.assertRaises(OSError):
                private_root(self.work / "uncheckable")
        linked = self.work / "externally-linked-worktree"
        self.git("-c", "user.name=test", "-c", "user.email=test@example.test",
                 "commit", "--allow-empty", "-qm", "initial")
        self.git("worktree", "add", "-q", "--detach", str(linked))
        with self.assertRaises(ValueError):
            private_root(linked / "data")

    def test_staging_and_ignore(self):
        (self.repo / ".gitignore").write_bytes((ROOT / ".gitignore").read_bytes())
        self.git("add", ".gitignore")
        for name in ("sub/gotools-private/p.sgf", "golver-private-data/dummy",
                     "x/gotools-custom.sgf", "input/ld40000.zip", "input/d9999p.gz",
                     "sub/golver-private-gotools/p.sgf"):
            self.assertEqual(self.git("check-ignore", "-q", "--", name, check=False).returncode, 0)
        self.assertNotEqual(self.git("check-ignore", "-q", "test.sgf", check=False).returncode, 0)
        public = self.repo / "ordinary.sgf"
        public.write_text("(;SZ[3]AB[aa])")
        self.git("add", str(public))
        self.assertEqual(self.check_staged().returncode, 0)
        forced = self.repo / "gotools-example.sgf"
        forced.write_text("synthetic example")
        self.git("add", "-f", str(forced))
        self.assertNotEqual(self.check_staged().returncode, 0)
        self.git("rm", "--cached", "-q", str(forced))
        public.write_text("(;FF[4]AP[" + "golver-private-gotools:1])")
        self.git("add", str(public))
        public.write_text("innocuous replacement")
        self.assertNotEqual(self.check_staged().returncode, 0)

    def test_hook_blocks_forced_commit(self):
        self.git("config", "core.hooksPath", str(ROOT / ".githooks"))
        self.git("config", "user.name", "test")
        self.git("config", "user.email", "test@example.test")
        (self.repo / "scripts").mkdir()
        (self.repo / "scripts/gotools_private.py").symlink_to(ROOT / "scripts/gotools_private.py")
        self.git("commit", "--allow-empty", "-qm", "valid")
        previous = self.git("rev-parse", "HEAD").stdout
        (self.repo / "gotools-example.sgf").write_text("synthetic")
        self.git("add", "-f", "gotools-example.sgf")
        failed = self.git("commit", "-qm", "blocked", check=False)
        self.assertNotEqual(failed.returncode, 0)
        self.assertIn(b"unstage", failed.stderr)
        self.assertEqual(self.git("rev-parse", "HEAD").stdout, previous)

    def test_copied_visualizations_and_tsv_outside_private_directory(self):
        (self.repo / ".gitignore").write_bytes((ROOT / ".gitignore").read_bytes())
        docs = self.repo / "docs"
        docs.mkdir()
        for extension in ("pdf", "png", "svg", "tsv", "json"):
            with self.subTest(extension=extension):
                diagram = docs / f"gotools-ten-boards.{extension}"
                diagram.write_bytes(b"synthetic")
                self.git("check-ignore", "-q", "--", str(diagram))
                self.git("add", "-f", "--", str(diagram))
                self.assertIn(b"unstage", self.check_staged().stderr)
                self.git("rm", "--cached", "-q", "--", str(diagram))
                self.assertNotEqual(self.git("check-ignore", "-q", f"docs/ordinary.{extension}",
                                             check=False).returncode, 0)

    def test_pre_push_checks_commits_even_when_the_tip_is_clean(self):
        remote = self.work / "remote.git"
        subprocess.run(["git", "init", "--bare", "-q", remote], check=True)
        self.git("config", "core.hooksPath", str(ROOT / ".githooks"))
        self.git("config", "user.name", "test")
        self.git("config", "user.email", "test@example.test")
        (self.repo / "scripts").mkdir()
        (self.repo / "scripts/gotools_private.py").symlink_to(ROOT / "scripts/gotools_private.py")
        self.git("commit", "--allow-empty", "-qm", "valid")
        self.git("remote", "add", "origin", str(remote))
        self.git("push", "-q", "origin", "HEAD:refs/heads/main")
        prior = self.git("ls-remote", "origin", "refs/heads/main").stdout

        (self.repo / "renamed.sgf").write_text("(;FF[4]AP[" + "golver-private-gotools:1])")
        self.git("add", "renamed.sgf")
        # Simulate an earlier commit that was made without the hooks installed.
        self.git("-c", "core.hooksPath=/dev/null", "commit", "-qm", "private input")
        self.git("rm", "-q", "renamed.sgf")
        self.git("commit", "-qm", "remove private input")
        self.assertEqual(self.check_staged().returncode, 0)
        for branch in ("main", "fresh"):
            with self.subTest(branch=branch):
                failed = self.git("push", "origin", f"HEAD:refs/heads/{branch}", check=False)
                self.assertNotEqual(failed.returncode, 0)
                self.assertIn(b"GoTools private data in outgoing commit", failed.stderr)
        self.assertEqual(self.git("ls-remote", "origin", "refs/heads/main").stdout, prior)
        self.assertEqual(self.git("ls-remote", "origin", "refs/heads/fresh").stdout, b"")

    def test_recognizes_renamed_private_outputs(self):
        archive = io.BytesIO()
        with zipfile.ZipFile(archive, "w") as z:
            z.writestr("d1234p.gz", b"synthetic content")
        header = b"  Copyright 1994 Thomas Wolf All Rights Reserved\n" + b"test"
        samples = [archive.getvalue(), gzip.compress(header), header,
                   b"fixture\tresult\ngolver-private-gotools/p0\tAlive\n",
                   b'{\n  "format": 1,\n  "suite": "golver-private-gotools/spec-v1"\n}',
                   b"case\tgolver-private-gotools\tid\n"]
        for contents in samples:
            with self.subTest(sample=contents[:8]):
                renamed = self.repo / "example.bin"
                renamed.write_bytes(contents)
                self.git("add", str(renamed))
                checked = self.check_staged()
                self.assertNotEqual(checked.returncode, 0)
                self.assertIn(b"unstage", checked.stderr)


if __name__ == "__main__":
    unittest.main()
