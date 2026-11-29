#!/usr/bin/env python3
"""Validate an sgf_search --compare-data snapshot or compare two snapshots of the same inputs."""

import argparse
import csv
import math
import re
import sys
from collections import Counter
from pathlib import Path


KEY = ("fixture", "turn", "target", "mode")
KO = ("ko_pass_delta", "ko_threat_delta", "ko_pass_order", "ko_threat_order")
CACHE_COUNTS = ("cached_boards", "cached_nonterminal_boards")
MODEL_SETTINGS = ("cnn_model_sha256", "cnn_min_candidates")
TRACE = ("sgf_path", "trace_end", "first_seen_at", "infinite_passes")
REQUIRED = {*KEY, *KO, *TRACE, "limit", "result", "input_sgf", "visited_boards",
            "evaluations", "normal", "pass_adjudication", "median_ms", "runs"}
SOLVED = {"Alive", "Dead", "Ko"}
SIDES = {"attack", "defense"}
PASS_EVENTS = SIDES | {"omega(attack)", "omega(defense)"}
MOVE = re.compile(r";([BW])\[([a-s]{2}|)\]")


def validate_trace(row):
    if row["mode"] != "trace" or row["result"] == "Unknown":
        if any(row[field] for field in TRACE):
            raise ValueError("unexpected trace fields on a value-only or Unknown row")
        return

    end = row["trace_end"]
    if end not in {"board", "passes", "repetition"}:
        raise ValueError("missing or invalid trace_end")
    if row["result"] == "Ko" and end == "board":
        raise ValueError("a Ko trace must end at a repetition or permanent wait")

    # sgf_search emits a flat sequence of moves (the starting SGF stays opaque).
    path = row["sgf_path"]
    moves = MOVE.findall(path)
    if "".join(f";{color}[{point}]" for color, point in moves) != path:
        raise ValueError("malformed sgf_path")
    if not moves and (end != "board" or int(row["evaluations"]) != 0):
        raise ValueError("only a terminal root can have an empty sgf_path")
    turn = row["turn"]
    for color, _ in moves:
        if color != turn:
            raise ValueError("sgf_path colors do not alternate from the specified turn")
        turn = "W" if turn == "B" else "B"

    first = row["first_seen_at"]
    if end == "repetition":
        if not first or not 0 <= int(first) < len(moves):
            raise ValueError("first_seen_at must identify a position before the repetition")
    elif first:
        raise ValueError("first_seen_at requires a repetition")

    previous_end = -1
    starts = row["infinite_passes"].split(",") if row["infinite_passes"] else []
    for start in starts:
        i = int(start)
        if i <= previous_end or i + 1 >= len(moves) or moves[i][1] or moves[i + 1][1]:
            raise ValueError("infinite_passes must identify ordered, disjoint pairs of passes")
        previous_end = i + 1
    if row["result"] == "Ko" and end == "passes":
        if len(moves) < 3 or previous_end != len(moves) - 2 or moves[-1][1]:
            raise ValueError("a permanent-wait Ko must end with a marked pair and one more pass")


def validate_row(row):
    result = row["result"]
    if result not in SOLVED | {"Unknown"} or row["mode"] not in {"trace", "value"}:
        raise ValueError("unrecognized result or mode")
    if row["turn"] not in {"B", "W"} or not re.fullmatch(r"[a-s]{2}", row["target"]):
        raise ValueError("invalid turn or target")
    if any(field in row for field in MODEL_SETTINGS):
        digest, threshold = (row.get(field, "") for field in MODEL_SETTINGS)
        if not re.fullmatch(r"[a-f0-9]{64}", digest) or int(threshold) < 2:
            raise ValueError("invalid CNN model hash or minimum candidate count")

    work, limit, boards = (int(row[k]) for k in ("evaluations", "limit", "visited_boards"))
    normal, passes = int(row["normal"]), int(row["pass_adjudication"])
    if not (0 <= work <= limit and 1 <= boards <= work + 1
            and normal >= 0 and passes >= 0 and normal + passes == work):
        raise ValueError("inconsistent work counts")
    if "cached_boards" in row:
        cached = int(row["cached_boards"])
        if cached < boards or not 0 <= int(row.get("cached_nonterminal_boards", "0")) <= cached:
            raise ValueError("inconsistent board cache counts")
    if result == "Unknown" and work != limit:
        raise ValueError("Unknown before the evaluation budget is exhausted")
    median = float(row["median_ms"])
    if int(row["runs"]) < 1 or not math.isfinite(median) or median < 0:
        raise ValueError("invalid runs or median_ms")

    if result == "Ko":
        for field in ("ko_pass_delta", "ko_threat_delta"):
            if not re.fullmatch(r"-?[0-9]+", row[field]):
                raise ValueError(f"missing or invalid {field}")
        for field, allowed in (("ko_pass_order", PASS_EVENTS), ("ko_threat_order", SIDES)):
            if row[field] and not set(row[field].split(",")).issubset(allowed):
                raise ValueError(f"invalid {field}")
    elif any(row[field] for field in KO):
        raise ValueError("unexpected Ko fields on a non-Ko row")
    validate_trace(row)


def check_matching_modes(rows):
    for (fixture, turn, target, mode), trace in rows.items():
        value = rows.get((fixture, turn, target, "value"))
        if mode != "trace" or value is None:
            continue
        fields = ["input_sgf"]
        if trace["result"] in SOLVED and value["result"] in SOLVED:
            fields.extend(("result", "ko_pass_delta", "ko_threat_delta", "ko_threat_order"))
            # Two infinite streams can compare equal under different raw decompositions.
            if "omega" not in trace["ko_pass_order"] or "omega" not in value["ko_pass_order"]:
                fields.append("ko_pass_order")
        for field in fields:
            if trace[field] != value[field]:
                raise ValueError(f"{fixture} / {turn} / {target}: value and trace disagree on {field}")


def read_snapshot(path):
    rows = {}
    with path.open(encoding="utf-8", newline="") as file:
        reader = csv.DictReader(file, delimiter="\t", strict=True)
        columns = reader.fieldnames or []
        if len(columns) != len(set(columns)):
            raise ValueError(f"{path}: duplicate column name")
        missing = REQUIRED.difference(columns)
        if missing:
            raise ValueError(f"{path}: missing columns {', '.join(sorted(missing))}. Use --compare-data.")
        for row in reader:
            key = tuple(row[field] for field in KEY)
            if None in row or None in row.values() or not all(key) or not row["input_sgf"]:
                raise ValueError(f"{path}:{reader.line_num}: incomplete or malformed row")
            if key in rows:
                raise ValueError(f"{path}:{reader.line_num}: duplicate case {key}")
            try:
                validate_row(row)
            except ValueError as error:
                raise ValueError(f"{path}:{reader.line_num}: {error}") from error
            rows[key] = row
    if not rows:
        raise ValueError(f"{path}: empty snapshot")
    check_matching_modes(rows)
    return rows


def verdict(before, after):
    if before["result"] != after["result"]:
        if before["result"] == "Unknown":
            return "newly_solved", ["result"]
        if after["result"] == "Unknown":
            return "lost", ["result"]
        return "changed", ["result"]
    if before["result"] == "Unknown":
        return "unresolved", []
    fields = KO if before["result"] == "Ko" else ()
    if before["mode"] == "trace":
        fields += TRACE
    differences = [field for field in fields if before[field] != after[field]]
    return ("changed" if differences else "same"), differences


def compare(before, after, subset=False):
    if after.keys() - before.keys() or (not subset and before.keys() != after.keys()):
        missing = sorted(before.keys() - after.keys())
        added = sorted(after.keys() - before.keys())
        raise ValueError(f"different case sets. Missing in candidate: {missing}. Added: {added}")
    if subset:
        before = {key: row for key, row in before.items() if key in after}
    for key, old in before.items():
        new = after[key]
        for field in ("input_sgf", "limit"):
            if old[field] != new[field]:
                raise ValueError(f"{key}: {field} changed; compare the same setup and budget")
        for field in MODEL_SETTINGS:
            if old.get(field) != new.get(field):
                raise ValueError(f"{key}: {field} changed; compare the same CNN settings")

    metrics = [field for field in CACHE_COUNTS
               if field in next(iter(before.values())) and field in next(iter(after.values()))]
    columns = [column for field in metrics for column in (f"old_{field}", f"new_{field}", f"{field}_delta")]
    output = csv.writer(sys.stdout, delimiter="\t", lineterminator="\n")
    output.writerow([*KEY, "verdict", "old_result", "new_result", "old_boards", "new_boards",
                     "boards_delta", "eval_delta", "old_ms", "new_ms", "differences", *columns])
    counts = Counter()
    for key, old in before.items():
        new = after[key]
        status, differences = verdict(old, new)
        counts[status] += 1
        changes = [value for field in metrics
                   for value in (old[field], new[field], int(new[field]) - int(old[field]))]
        output.writerow([*key, status, old["result"], new["result"], old["visited_boards"],
                         new["visited_boards"], int(new["visited_boards"]) - int(old["visited_boards"]),
                         int(new["evaluations"]) - int(old["evaluations"]),
                         old["median_ms"], new["median_ms"], ",".join(differences), *changes])
        for field in differences:
            if field != "result":
                print(f"{' / '.join(key)} {field}: {old[field]!r} -> {new[field]!r}", file=sys.stderr)
    print(", ".join(f"{label}={counts[label]}" for label in
                    ("same", "newly_solved", "lost", "changed", "unresolved")), file=sys.stderr)
    if any(old["runs"] != after[key]["runs"] for key, old in before.items()):
        print("Timing medians were taken with different run counts.", file=sys.stderr)
    return int(bool(counts["lost"] or counts["changed"]))


def main():
    parser = argparse.ArgumentParser(
        description=__doc__, usage="%(prog)s [--subset] BASELINE CANDIDATE | %(prog)s --check FILE"
    )
    parser.add_argument("baseline", type=Path, nargs="?", help="baseline snapshot")
    parser.add_argument("candidate", type=Path, nargs="?", help="candidate snapshot")
    parser.add_argument("--check", type=Path, metavar="FILE", help="validate a single snapshot")
    parser.add_argument("--subset", action="store_true", help="compare only the cases measured in the candidate")
    args = parser.parse_args()
    try:
        if args.check is not None:
            if args.baseline is not None or args.candidate is not None or args.subset:
                parser.error("--check takes one file and cannot be combined with a comparison")
            rows = read_snapshot(args.check)
            print(f"Validated {len(rows)} rows in {args.check}")
            return 0
        if args.baseline is None or args.candidate is None:
            parser.error("provide BASELINE and CANDIDATE or use --check FILE")
        return compare(read_snapshot(args.baseline), read_snapshot(args.candidate), args.subset)
    except (OSError, csv.Error, ValueError) as error:
        parser.exit(2, f"{parser.prog}: {error}\n")


if __name__ == "__main__":
    sys.exit(main())
