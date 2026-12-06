#!/usr/bin/env python3
"""Collect current-spec cutoff pairs from a local prepared GoTools manifest."""

import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import csv
from hashlib import blake2b
import json
from pathlib import Path
import re
import subprocess
import sys

from gotools_private import private_path, private_root


PAIR_HEADER = b"golver-private-gotools\nspec-order-pairs-v1\n"


def stable_hash(text):
    return int.from_bytes(blake2b(text.encode(), digest_size=8).digest(), "little")


def split_positions(prepared, quotas, reserved):
    splits = {"train": [], "dev": [], "test": []}
    with private_path(prepared, "manifest.tsv").open() as stream:
        for row in csv.DictReader(stream, delimiter="\t"):
            source = row["source_id"]
            group = Path(row["sgf"]).parts[0]
            if group in reserved or (row["turn"] == "B") != (stable_hash(source) % 2 == 0):
                continue
            path = private_path(prepared, row["sgf"])
            props = dict(re.findall(r"([A-Z]+)((?:\[[^\]]*\])+)", path.read_text()))
            region = set(re.findall(r"\[(\w\w)\]", props["XQ"]))
            stones = set(re.findall(r"\[(\w\w)\]", props.get("AW", "") + props.get("AB", "")))
            if 8 <= len(region) <= 19 and 4 <= len(region - stones) <= 9:
                bucket = stable_hash(group) % 10
                split = "train" if bucket < 6 else "dev" if bucket < 8 else "test"
                splits[split].append(row)
    return {
        name: sorted(rows, key=lambda r: stable_hash(r["source_id"] + "spec-cnn"))[:quota]
        for (name, rows), quota in zip(splits.items(), quotas)
    }


def collect(solver, prepared, output, budget, task):
    name, row = task
    path = private_path(output, name, row["case"] + ".pairs")
    command = [
        solver, "solve", "--sgf", private_path(prepared, row["sgf"]), "--show-trace",
        "--move-budget", str(budget), "--no-cnn", "--collect-cnn", path,
    ]
    try:
        result = subprocess.run(command, capture_output=True, text=True, timeout=30)
    except subprocess.TimeoutExpired:
        return name, "timeout", 0
    if result.returncode:
        return name, "error", 0
    status = "unknown" if result.stdout == "Unknown\n" else "solved"
    return name, status, (path.stat().st_size - len(PAIR_HEADER)) // 51


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("prepared", type=Path, help="private prepared directory containing manifest.tsv")
    parser.add_argument("output", type=Path, help="new private output directory")
    parser.add_argument("--solver", required=True, type=Path)
    parser.add_argument("--workers", type=int, default=2)
    parser.add_argument("--budget", type=int, default=900_000)
    parser.add_argument("--counts", type=int, nargs=3, default=(384, 72, 96),
                        metavar=("TRAIN", "DEV", "TEST"))
    parser.add_argument("--reserve", nargs="*", default=[])
    args = parser.parse_args()
    if min(args.workers, args.budget, *args.counts) < 1:
        parser.error("workers, budget and counts must be positive")
    prepared = private_root(args.prepared)
    output = private_root(args.output)
    if any(output.iterdir()):
        parser.error("the output directory must be empty")
    splits = split_positions(prepared, args.counts, set(args.reserve))
    with private_path(output, "splits.json").open("x") as index:
        json.dump(splits, index, indent=2)
    tasks = []
    for name, rows in splits.items():
        private_path(output, name).mkdir(mode=0o700)
        tasks.extend((name, row) for row in rows)
    counts = Counter()
    pairs = Counter()
    solver = args.solver.resolve(strict=True)
    with ThreadPoolExecutor(max_workers=args.workers) as workers:
        for name, status, count in workers.map(
            lambda task: collect(solver, prepared, output, args.budget, task), tasks
        ):
            counts[name, status] += 1
            pairs[name] += count
    for name in splits:
        print(name, f"{pairs[name]:,} pairs",
              ", ".join(f"{status}={count}" for (split, status), count in counts.items() if split == name))


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError) as error:
        sys.exit(str(error))
