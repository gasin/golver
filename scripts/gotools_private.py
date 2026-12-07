#!/usr/bin/env python3
"""Keep local GoTools inputs outside Git and check staged or outgoing data."""

import argparse
import gzip
import io
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import zlib


REPO = Path(__file__).resolve().parents[1]
PRIVATE_DIRS = {"golver-private-data", "golver-private-gotools", "gotools-private"}
RAW_NAME = re.compile(r"d[0-9]{4}p(?:\.gz)?", re.IGNORECASE)


def _git_dir_check(path):
    directory = path if path.is_dir() else path.parent
    while not directory.is_dir():
        directory = directory.parent
    env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
    env.update(LC_ALL="C", GIT_DISCOVERY_ACROSS_FILESYSTEM="1")
    result = subprocess.run(["git", "-c", "safe.directory=*", "-C", str(directory),
                             "rev-parse", "--git-dir"], capture_output=True, env=env)
    if result.returncode == 0:
        raise ValueError(f"GoTools private data cannot be inside a Git repository: {directory}")
    if result.returncode != 128 or b"not a git repository" not in result.stderr:
        raise ValueError(f"cannot confirm that {directory} is outside Git")


def private_root(path):
    """Validate the data directory before writing, creating a dedicated 0700 directory if new."""
    if not hasattr(os, "getuid"):
        raise ValueError("private data requires POSIX ownership and permissions; use a POSIX filesystem")
    original = Path(path).expanduser().absolute()
    root = original.resolve()
    candidates = {original, root}
    candidates.update(p.parent for p in (original, *original.parents) if p.is_symlink())
    for candidate in candidates:
        if ".git" in candidate.parts or candidate.is_relative_to(REPO):
            raise ValueError("GoTools private data must be outside the repository")
        _git_dir_check(candidate)
    root.mkdir(mode=0o700, parents=True, exist_ok=True)
    info = root.stat()
    if info.st_uid != os.getuid() or stat.S_IMODE(info.st_mode) & 0o077:
        raise ValueError(f"use a dedicated owner-only directory (chmod 700): {root}")
    return root


def private_path(root, *parts):
    """Validate a path under an already checked root, including after resolving symlinks."""
    path = root.joinpath(*parts).resolve()
    if not path.is_relative_to(root) or ".git" in path.parts:
        raise ValueError("private data path escapes its data directory")
    # Files in the same directory can number in the tens of thousands. Git worktrees,
    # linked worktrees and bare repositories all leave one of these markers.
    directory = path if path.is_dir() else path.parent
    while directory.is_relative_to(root):
        if (directory / ".git").exists() or (directory / "HEAD").is_file():
            _git_dir_check(directory)
        if directory == root:
            break
        directory = directory.parent
    if path.is_file() and path.stat().st_nlink > 1:
        raise ValueError(f"use a private copy instead of a hard-linked file: {path.name}")
    return path


def private_name(name):
    path = Path(name)
    base = path.name.lower()
    return (bool(PRIVATE_DIRS.intersection(part.lower() for part in path.parts))
            or any(part.lower().startswith("gotools-board-") for part in path.parts[:-1])
            or base == "ld40000.zip" or RAW_NAME.fullmatch(base) is not None
            or (base.startswith("gotools-")
                and base.endswith((".sgf", ".pdf", ".png", ".svg", ".tsv", ".json", ".jsonl", ".pairs", ".pairs.gz", ".cnn"))))


def private_header(prefix):
    # A renamed original ZIP still starts with a local header for a data member.
    if prefix.startswith(b"PK\x03\x04") and len(prefix) >= 30:
        name_length = int.from_bytes(prefix[26:28], "little")
        member = prefix[30:30 + name_length].decode("ascii", errors="replace")
        if RAW_NAME.fullmatch(Path(member).name):
            return True
    if prefix.startswith(b"\x1f\x8b"):
        try:
            with gzip.GzipFile(fileobj=io.BytesIO(prefix)) as gz:
                prefix = gz.read(256)
        except (OSError, EOFError, zlib.error):
            return False
    if re.match(br"\s*Copyright\s+1994\s+Thomas Wolf\s+All Rights Reserved", prefix):
        return True
    return (b"AP[golver-private-gotools:" in prefix and prefix.lstrip().startswith(b"(;")
            or re.match(br'\{\s*"format"\s*:\s*1\s*,\s*"suite"\s*:\s*"golver-private-gotools/', prefix) is not None
            or re.search(br"(?:^|\n)golver-private-gotools/[^\r\n\t]+\t", prefix) is not None
            or b"golver-private-gotools" in prefix.split(b"\n", 1)[0].split(b"\t"))


def git_entries(command, *, tree=False):
    entries = subprocess.check_output(["git", *command]).split(b"\0")
    for entry in filter(None, entries):
        metadata, name = entry.split(b"\t", 1)
        mode, second, third = metadata.split()
        yield mode, third if tree else second, os.fsdecode(name)


def private_git_paths(entries, known_blobs):
    blocked = set()
    with subprocess.Popen(["git", "cat-file", "--batch"], stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE) as blobs:
        try:
            for mode, oid, name in entries:
                if private_name(name):
                    blocked.add(name)
                    continue
                if mode not in (b"100644", b"100755"):
                    continue
                if oid in known_blobs:
                    if known_blobs[oid]:
                        blocked.add(name)
                    continue
                blobs.stdin.write(oid + b"\n")
                blobs.stdin.flush()
                header = blobs.stdout.readline().split()
                if len(header) != 3 or header[1] != b"blob":
                    raise ValueError("could not inspect Git blob")
                size = int(header[2])
                prefix = blobs.stdout.read(min(size, 16384))
                remaining = size - len(prefix)
                while remaining:
                    chunk = blobs.stdout.read(min(remaining, 1024 * 1024))
                    if not chunk:
                        raise ValueError("truncated Git blob")
                    remaining -= len(chunk)
                if blobs.stdout.read(1) != b"\n":
                    raise ValueError("incomplete Git blob")
                known_blobs[oid] = private_header(prefix)
                if known_blobs[oid]:
                    blocked.add(name)
        finally:
            blobs.stdin.close()
    if blobs.returncode:
        raise ValueError("git cat-file failed")
    return sorted(blocked)


def check_index():
    """Inspect the staged blobs themselves, even if the working copy changed since git add."""
    blocked = private_git_paths(git_entries(["ls-files", "--stage", "-z"]), {})
    if blocked:
        raise ValueError("GoTools private data in Git index; unstage: " + ", ".join(map(repr, blocked)))


def outgoing_commits(updates):
    seen = set()
    for update in updates:
        _, local_oid, _, remote_oid = update.split()
        for oid in (local_oid, remote_oid):
            if not re.fullmatch(r"[0-9a-f]{40}|[0-9a-f]{64}", oid):
                raise ValueError("cannot identify the Git objects in a push update")
        if not local_oid.strip("0"):
            continue
        # Use the actual remote tip reported by Git. If it is unavailable
        # locally (including new branches), inspect all ancestors of the tip.
        revisions = [local_oid]
        if remote_oid.strip("0") and subprocess.run(
            ["git", "cat-file", "-e", remote_oid + "^{commit}"], capture_output=True
        ).returncode == 0:
            revisions.append("^" + remote_oid)
        for commit in subprocess.check_output(["git", "rev-list", *revisions]).decode().splitlines():
            if commit not in seen:
                seen.add(commit)
                yield commit


def check_push(updates):
    """Check every outgoing commit, including files later removed from the branch."""
    known_blobs = {}
    for commit in outgoing_commits(updates):
        blocked = private_git_paths(git_entries(["ls-tree", "-r", "-z", commit], tree=True), known_blobs)
        if blocked:
            raise ValueError(f"GoTools private data in outgoing commit {commit[:12]}: "
                             + ", ".join(map(repr, blocked)))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    command = parser.add_mutually_exclusive_group(required=True)
    command.add_argument("--check-index", action="store_true")
    command.add_argument("--check-push", action="store_true")
    args = parser.parse_args()
    try:
        if args.check_index:
            check_index()
        else:
            check_push(sys.stdin)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        print(error, file=sys.stderr)
        sys.exit(1)
