#!/usr/bin/env python3
"""Encode exact move values into a defender-oriented scalar, using only training anchors."""

import argparse
from bisect import bisect_left, bisect_right
from collections import Counter, defaultdict
from fractions import Fraction
import gzip
import json
import os
from pathlib import Path
import re
import shutil
import tempfile

from scripts.gotools_private import private_path, private_root

RAW_HEADER = b"golver-private-gotools\nspec-move-values-v2\n"
ENCODED_HEADER = b"golver-private-gotools\nspec-move-values-scalar-v2\n"
SPLITS = ("train", "dev", "test")
ZERO_KO = (Fraction(0),) * 5
RATIONAL = re.compile(r"-?\d+(?:/[1-9]\d*)?")
PLANES = ("attack", "defense", "move_domain", "objectives", "ko_ban", "on_board")
COLUMNS = ("width", "height", "before_phase", "after_phase", "ply", "move", "paid_ko",
           "exact_value", *(f"{side}_{plane}" for side in ("before", "after") for plane in PLANES),
           "defense_score")


def parse_value(value):
    if value in ("Alive", "Dead"):
        return value
    if value.startswith("Ko(") and value.endswith(")"):
        coordinates = value[3:-1].split(",")
        if len(coordinates) == len(ZERO_KO) and all(RATIONAL.fullmatch(x) for x in coordinates):
            return tuple(Fraction(x) for x in coordinates)
    raise ValueError(f"invalid exact move value: {value!r}")


def ko_anchors(values):
    # Reflect the training anchors so reversing the advantage reflects the
    # encoded value about 1/2, even in an imbalanced training collection.
    anchors = set(values)
    return sorted({ZERO_KO, *anchors, *(tuple(-x for x in value) for value in anchors)})


def scalar(value, anchors):
    if value == "Dead":
        return Fraction(0)
    if value == "Alive":
        return Fraction(1)
    lower = bisect_left(anchors, value)
    upper = bisect_right(anchors, value)
    return Fraction(lower + upper + 1, 2 * (len(anchors) + 1))


def shards(directory, split):
    by_start = []
    for shard in directory.glob(f"gotools-board-values-{split}-*"):
        if shard.is_dir():
            start, stop = (int(n) for n in shard.name.rsplit("-", 2)[-2:])
            by_start.append((start, stop, private_path(directory, shard.name)))
    ordered = sorted(by_start)
    if not ordered:
        raise ValueError(f"missing {split} move-value shards")
    for first, second in zip(ordered, ordered[1:]):
        if first[1] > second[0]:
            raise ValueError(f"overlapping {split} move-value shards")
    return ordered


def read_rows(shard):
    with gzip.open(private_path(shard, "values.tsv.gz"), "rb") as stream:
        if stream.read(len(RAW_HEADER)) != RAW_HEADER:
            raise ValueError(f"invalid move-value header in {shard.name}")
        for line in stream:
            fields = line.decode("ascii").rstrip("\n").split("\t")
            if len(fields) != len(COLUMNS) - 1:
                raise ValueError(f"invalid move-value record in {shard.name}")
            yield fields


def validate_transition(fields):
    width, height, before_phase, after_phase, depth, move, paid_ko = map(int, fields[:7])
    size = width * height
    if not (width > 0 and height > 0 and 0 < size <= 128 and 0 <= before_phase < 8
            and after_phase == (before_phase ^ 4) and 0 <= move < size and depth >= 0 and paid_ko in (0, 1)):
        raise ValueError("invalid move dimensions, phase or index")
    masks = [int(plane, 16) for plane in fields[8:]]
    board = (1 << size) - 1
    if any(plane < 0 or plane & ~board for plane in masks):
        raise ValueError("input plane extends outside the board")
    a, d, region, targets, ban, _ = before = masks[:6]
    na, nd, nr, nt, nb, _ = after = masks[6:]
    played = 1 << move
    if not (before[5] == after[5] == board and not (a & d or na & nd)
            and region == nr and region & played and not (played & (a | d))
            and not targets & ~d and nt == targets & nd
            and ban.bit_count() <= 1 and nb.bit_count() <= 1
            and not (ban & (a | d) or nb & (na | nd))
            and paid_ko == int(ban == played) and (not paid_ko or before_phase & 2)):
        raise ValueError("inconsistent board planes for a move")
    if before_phase & 4:
        legal_transition = nd == d | played and na & ~a == 0
    else:
        legal_transition = na == a | played and nd & ~d == 0
    if not legal_transition:
        raise ValueError("move places or removes stones on the wrong side")


def read_index(shard, expected):
    path = private_path(shard, "cases.jsonl")
    with path.open() as stream:
        index = [json.loads(line) for line in stream]
    if len(index) != expected:
        raise ValueError(f"case count does not match the shard range in {shard.name}")
    offset = 0
    for case in index:
        if case["offset"] != offset:
            raise ValueError(f"unexpected case offset in {shard.name}")
        if case["status"] != "ok":
            raise ValueError(f"collecting {case['source']} ended with {case['status']}")
        offset += case["moves"]
    return path, index, offset


def encode(directory):
    by_split = {split: shards(directory, split) for split in SPLITS}
    training_ko = {parse_value(row[7]) for _, _, shard in by_split["train"]
                   for row in read_rows(shard) if row[7].startswith("Ko(")}
    anchors = ko_anchors(training_ko)
    known = set(anchors)
    destination = private_path(directory, "scalar")
    if destination.exists():
        raise FileExistsError(destination)
    summary = {}
    shapes = defaultdict(set)
    with tempfile.TemporaryDirectory(dir=directory) as temp:
        staging = Path(temp) / "scalar"
        staging.mkdir(mode=0o700)
        for split, entries in by_split.items():
            counts = Counter()
            sources = set()
            for start, stop, shard in entries:
                source_index, cases, expected = read_index(shard, 2 * (stop - start))
                shapes[split].update(case["shape"] for case in cases)
                sources.update(case["source"] for case in cases if case["moves"])
                counts["positions"] += len(cases)
                counts["positions_with_labels"] += sum(case["moves"] > 0 for case in cases)
                path = staging / shard.name
                path.mkdir(mode=0o700)
                shutil.copyfile(source_index, path / "cases.jsonl")
                records = 0
                with gzip.open(path / "values.tsv.gz", "xb", compresslevel=1) as stream:
                    stream.write(ENCODED_HEADER)
                    for fields in read_rows(shard):
                        validate_transition(fields)
                        value = parse_value(fields[7])
                        label = value if isinstance(value, str) else "Ko"
                        counts[label] += 1
                        counts["ko_rows_without_anchor"] += int(label == "Ko" and value not in known)
                        score = scalar(value, anchors)
                        # Decimal serialization has ample precision for the anchor cardinality.
                        stream.write(("\t".join((*fields, f"{float(score):.12g}")) + "\n").encode("ascii"))
                        records += 1
                if records != expected:
                    raise ValueError(f"move rows do not match the case index in {shard.name}")
                counts["rows"] += records
            summary[split] = {**counts, "source_count_with_labels": len(sources),
                              "source_count": len(shapes[split])}
        if any(shapes[a] & shapes[b] for i, a in enumerate(SPLITS) for b in SPLITS[i + 1:]):
            raise ValueError("source shapes appear in more than one split")
        metadata = {"columns": COLUMNS, "perspective": "defense", "dead": 0, "alive": 1, "neutral_ko": 0.5,
                    "training_distinct_ko_values": len(training_ko),
                    "lexicographic_ko_anchors": [list(map(str, k)) for k in anchors],
                    "splits": summary}
        (staging / "value-map.json").write_text(json.dumps(metadata, indent=2) + "\n")
        staging.rename(destination)
    print(json.dumps({"training_distinct_ko_values": len(training_ko),
                      "ko_anchors": len(anchors), "splits": summary}, indent=2))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    os.umask(0o077)
    encode(private_root(args.directory))


if __name__ == "__main__":
    main()
