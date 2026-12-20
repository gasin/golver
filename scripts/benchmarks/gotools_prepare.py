#!/usr/bin/env python3
"""Prepare local-only golver inputs from an independently obtained GoTools research ZIP."""

import argparse
import csv
import hashlib
import json
import os
import sys
import tempfile
from collections import Counter
from pathlib import Path

from .gotools_board import UnsupportedPosition, connected, local_position, make_sgf
from .gotools_format import iter_problems
from scripts.gotools_private import private_path, private_root


FIELDS = ("case", "source_id", "turn", "sgf_sha256", "sgf", "golver-private-gotools")
SOURCE = "Thomas Wolf, GoTools life and death problem database"
SOURCE_URL = "https://lie.math.brocku.ca/GoTools/index.php?content=extra_probs"


def digest(path):
    with path.open("rb") as data:
        return hashlib.file_digest(data, "sha256").hexdigest()


def prepare(data_dir, min_target_stones=1):
    if min_target_stones < 1:
        raise ValueError("--min-target-stones must be positive")
    root = private_root(data_dir)
    archive = private_path(root, "ld40000.zip")
    if not archive.is_file():
        raise ValueError(f"place the official ld40000.zip in the private data directory: {root}")
    destination = private_path(root, "prepared")
    if destination.exists():
        raise ValueError("prepared/ already exists; use it directly, or move it aside before rebuilding")
    fingerprint = digest(archive)
    rejected = Counter()
    unique_setups = set()
    with tempfile.TemporaryDirectory(dir=root, prefix=".preparing-") as temp:
        staging = Path(temp)
        with (staging / "manifest.tsv").open("x", encoding="utf-8", newline="") as manifest:
            writer = csv.writer(manifest, delimiter="\t", lineterminator="\n")
            writer.writerow(FIELDS)
            for problem in iter_problems(archive):
                if problem.issue:
                    rejected[problem.issue] += 1
                    continue
                try:
                    target, points = local_position(problem)
                except UnsupportedPosition as error:
                    rejected[error.reason] += 1
                    continue
                defender = problem.black if target in problem.black else problem.white
                if len(connected(target, defender)) < min_target_stones:
                    rejected["target_chain_too_small"] += 1
                    continue
                # SGF has a deterministic order and contains the whole setup, TR and XQ.
                # Count an identical setup only once, retaining its first source ID.
                black_sgf = make_sgf(problem, target, points, "B")
                if black_sgf in unique_setups:
                    rejected["duplicate_setup"] += 1
                    continue
                unique_setups.add(black_sgf)
                # Both names come from the format parser's restricted identifier grammar.
                group = staging / problem.source_group
                group.mkdir(exist_ok=True)
                for turn in ("B", "W"):
                    case = f"gotools-{problem.problem_id.lower()}-{turn}"
                    path = group / f"{case}.sgf"
                    sgf = (black_sgf if turn == "B" else make_sgf(problem, target, points, turn)).encode("ascii")
                    with path.open("xb") as output:
                        output.write(sgf)
                    writer.writerow((case, problem.problem_id, turn, hashlib.sha256(sgf).hexdigest(),
                                     path.relative_to(staging).as_posix(), 1))
        selected = len(unique_setups)
        if not selected:
            raise ValueError(f"no supported positions with a target chain of at least {min_target_stones} stones")
        if fingerprint != digest(archive):
            raise ValueError("source ZIP changed while it was being read")
        summary = {"source": SOURCE, "source_url": SOURCE_URL, "archive_sha256": fingerprint,
                   "min_target_stones": min_target_stones,
                   "selection": "largest-enclosed-chain-v3", "scanned": selected + rejected.total(),
                   "selected_positions": selected, "cases": selected * 2, "excluded": dict(sorted(rejected.items()))}
        (staging / "source.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
        # Publish only a complete suite. Existing completed destinations are never overwritten.
        staging.rename(destination)
    return summary


def main():
    os.umask(0o077)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--data-dir", type=Path, default=os.environ.get("GOTOOLS_DATA_DIR"))
    parser.add_argument("--min-target-stones", type=int, default=1, metavar="N",
                        help="minimum number of connected stones in the initial target chain (default: 1)")
    args = parser.parse_args()
    if not args.data_dir:
        parser.error("set GOTOOLS_DATA_DIR or provide --data-dir")
    try:
        print(json.dumps(prepare(args.data_dir, args.min_target_stones), indent=2))
    except (OSError, ValueError) as error:
        parser.exit(2, f"{parser.prog}: {error}\n")


if __name__ == "__main__":
    main()
