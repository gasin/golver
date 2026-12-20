#!/usr/bin/env python3
"""Prepare disjoint GoTools splits and collect whole-board ordering examples locally."""

import argparse
from collections import Counter, defaultdict, deque
from concurrent.futures import ThreadPoolExecutor
import csv
import gzip
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

from scripts.gotools_private import private_path, private_root

HEADER = b"golver-private-gotools\nspec-board-order-pairs-v2\n"
ROW = 104
MOVE_HEADER = b"golver-private-gotools\nspec-move-targets-v1\n"
VALUE_HEADER = b"golver-private-gotools\nspec-move-values-v1\n"
FORMATS = {
    "pairs": (HEADER, "--collect-board-order", "pairs", "gotools-board", "examples.pairs.gz"),
    "targets": (MOVE_HEADER, "--collect-move-targets", "moves", "gotools-board-targets", "targets.tsv.gz"),
    "values": (VALUE_HEADER, "--collect-move-values", "moves", "gotools-board-values", "values.tsv.gz"),
}
SPLITS = ("train", "dev", "test")
SEED = "board-order-v2"


def stable(text):
    return hashlib.blake2b(f"{SEED}:{text}".encode(), digest_size=16).hexdigest()


def shape(text):
    """Match board copies and symmetries, including color swaps and target variants."""
    size = int(re.search(r"SZ\[(\d+)\]", text)[1])

    def points(prop):
        found = re.search(rf"{prop}((?:\[[a-z]{{2}}\])+)", text)
        return {(ord(x) - 97, ord(y) - 97) for x, y in re.findall(r"\[([a-z])([a-z])\]", found[1])} if found else set()

    black, white, region = (points(prop) for prop in ("AB", "AW", "XQ"))
    filled = black | white | region
    keys = []
    span = 0
    for transpose in (False, True):
        for sx in (-1, 1):
            for sy in (-1, 1):
                def transform(p):
                    x, y = p[::-1] if transpose else p
                    return (x if sx > 0 else size - 1 - x, y if sy > 0 else size - 1 - y)
                all_points = [transform(p) for p in filled]
                x0 = max(0, min(x for x, y in all_points) - 1)
                y0 = max(0, min(y for x, y in all_points) - 1)
                width = min(size - 1, max(x for x, y in all_points) + 1) - x0 + 1
                height = min(size - 1, max(y for x, y in all_points) + 1) - y0 + 1
                span = width * height
                packed = [tuple(sorted((y - y0) * width + x - x0 for x, y in map(transform, color)))
                          for color in (black, white, region)]
                keys.append((width, height, *sorted(packed[:2]), packed[2]))
    return stable(repr(min(keys))), len(region), len(region - black - white), span


def plan(prepared, output):
    sources = defaultdict(list)
    with private_path(prepared, "manifest.tsv").open() as source:
        for row in csv.DictReader(source, delimiter="\t"):
            sources[row["source_id"]].append(row)
    grouped = defaultdict(list)
    for source, rows in sources.items():
        if {r["turn"] for r in rows} != {"B", "W"} or len(rows) != 2:
            raise ValueError(f"expected both starting turns for {source}")
        path = private_path(prepared, rows[0]["sgf"])
        key, area, empty, span = shape(path.read_text())
        if span <= 128:
            grouped[key].append((source, path.parent.name, area, empty, rows))
    # Keep one representative per symmetric shape. Split before extracting labels.
    strata = {split: defaultdict(list) for split in SPLITS}
    for key, variants in grouped.items():
        source, book, area, empty, rows = min(variants, key=lambda v: stable(v[0]))
        bucket = int(stable(key)[:8], 16) % 100
        split = "test" if bucket < 7 else "dev" if bucket < 14 else "train"
        stratum = (book, 0 if area <= 10 else 1 if area <= 20 else 2, min(empty // 5, 5))
        strata[split][stratum].append((key, source, book, area, empty, sorted(rows, key=lambda r: r["turn"])))
    splits = {}
    for split, groups in strata.items():
        # Interleave shape sizes and source collections. Every prefix is useful for scaling tests.
        queues = [deque(sorted(group, key=lambda v: stable(v[0])))
                  for _, group in sorted(groups.items(), key=lambda p: stable(repr(p[0])))]
        splits[split] = []
        while queues:
            for queue in queues:
                splits[split].append(queue.popleft())
            queues = [queue for queue in queues if queue]
    with private_path(output, "gotools-board-splits.json").open("x") as stream:
        json.dump(splits, stream, separators=(",", ":"))
    print("input sources", len(sources), "unique supported shapes", len(grouped), flush=True)
    for split, groups in splits.items():
        print(split, len(groups), "sources,", len({row[2] for row in groups}), "collections", flush=True)


def collect_one(solver, prepared, temporary, budget, task, mode):
    index, (key, source, book, area, empty, rows) = task
    header, option, count_label, _, _ = FORMATS[mode]
    for row in rows:
        sgf = private_path(prepared, row["sgf"])
        if hashlib.sha256(sgf.read_bytes()).hexdigest() != row["sgf_sha256"]:
            raise ValueError(f"prepared input changed since planning: {row['case']}")
        output = temporary / f"{index}-{row['turn']}.pairs"
        options = ["--no-cnn"] if int(stable(row["case"])[:8], 16) % 3 == 0 else []
        command = [solver, "solve", "--sgf", sgf, "--move-budget", str(budget),
                   "--stats", option, output, *options]
        status = "ok"
        stats = {}
        try:
            run = subprocess.run(command, capture_output=True, text=True, timeout=45)
            if run.returncode:
                status = "error"
                stats["error"] = run.stderr.strip()[:300]
            else:
                stats = dict(field.split("=", 1) for field in run.stderr.split())
        except subprocess.TimeoutExpired:
            status = "timeout"
        data = b""
        if status == "ok":
            data = output.read_bytes()
            if not data.startswith(header) or (mode == "pairs" and (len(data) - len(header)) % ROW):
                raise ValueError("unexpected board sample format")
            data = data[len(header):]
        count = len(data) // ROW if mode == "pairs" else data.count(b"\n")
        output.unlink(missing_ok=True)
        yield {"shape": key, "source": source, "collection": book, "area": area, "empty": empty,
               "turn": row["turn"], "teacher": "unranked" if options else "cnn", "status": status,
               count_label: count, **stats}, data


def collect(prepared, output, args):
    with private_path(output, "gotools-board-splits.json").open() as stream:
        groups = json.load(stream)[args.split][args.start:None if args.count is None else args.start + args.count]
    if not groups:
        raise ValueError("empty collection slice")
    header, _, count_label, prefix, payload_name = FORMATS[args.mode]
    name = f"{prefix}-{args.split}-{args.start}-{args.start + len(groups)}"
    solver = args.solver.resolve(strict=True)
    counts = Counter()
    destination = private_path(output, name)
    if destination.exists():
        raise FileExistsError(destination)
    with tempfile.TemporaryDirectory(dir=output) as tmp:
        temporary = Path(tmp)
        shard = temporary / name
        shard.mkdir(mode=0o700)
        with ThreadPoolExecutor(max_workers=args.workers) as pool, \
             gzip.open(shard / payload_name, "xb", compresslevel=1) as data, \
             (shard / "cases.jsonl").open("x") as index:
            data.write(header)
            tasks = enumerate(groups, args.start)

            def run(task):
                return list(collect_one(solver, prepared, temporary, args.budget, task, args.mode))

            for games in pool.map(run, tasks):
                for row, payload in games:
                    row["offset"] = counts[count_label]
                    counts[count_label] += row[count_label]
                    counts[row["status"]] += 1
                    data.write(payload)
                    index.write(json.dumps(row, separators=(",", ":")) + "\n")
                if sum(counts[k] for k in ("ok", "error", "timeout")) % 400 == 0:
                    print(name, dict(counts), flush=True)
        shard.rename(destination)
    print(name, dict(counts), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("prepared", type=Path)
    parser.add_argument("output", type=Path)
    sub = parser.add_subparsers(dest="action", required=True)
    sub.add_parser("plan")
    run = sub.add_parser("collect")
    run.add_argument("--split", choices=SPLITS, required=True)
    run.add_argument("--solver", type=Path, required=True)
    run.add_argument("--start", type=int, default=0)
    run.add_argument("--count", type=int)
    run.add_argument("--budget", type=int, default=180_000)
    run.add_argument("--workers", type=int, default=4)
    target = run.add_mutually_exclusive_group()
    target.add_argument("--move-targets", action="store_const", dest="mode", const="targets",
                        help="collect target values and minimum proof-tree sizes per move")
    target.add_argument("--move-values", action="store_const", dest="mode", const="values",
                        help="collect exact values and before/after boards per move")
    run.set_defaults(mode="pairs")
    args = parser.parse_args()
    os.umask(0o077)
    prepared, output = private_root(args.prepared), private_root(args.output)
    if args.action == "plan":
        plan(prepared, output)
    else:
        if min(args.workers, args.budget, args.count if args.count is not None else 1) < 1 or args.start < 0:
            parser.error("invalid collection size, work, or worker count")
        collect(prepared, output, args)


if __name__ == "__main__":
    main()
