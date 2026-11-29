#!/usr/bin/env python3
"""Measure a local GoTools suite. Standard output contains only shareable aggregate statistics."""

import argparse
import csv
import hashlib
import json
import os
import re
import runpy
import subprocess
import sys
import tempfile
from datetime import datetime, timezone
from pathlib import Path
from uuid import uuid4

from gotools_private import private_path, private_root


ROOT = Path(__file__).resolve().parents[1]
READ_SNAPSHOT = runpy.run_path(str(ROOT / "scripts/compare-search.py"))["read_snapshot"]
FIELDS = ("case", "source_id", "turn", "sgf_sha256", "sgf")
PRIVATE = "golver-private-gotools"
SOURCE = "Thomas Wolf, GoTools life and death problem database"
SOURCE_URL = "https://lie.math.brocku.ca/GoTools/index.php?content=extra_probs"


def sample_cases(rows, count):
    """Keep both starting turns for N source IDs, independent of case order or outcomes."""
    turns = {}
    for row in rows:
        pair = turns.setdefault(row["source_id"], set())
        if row["turn"] in pair:
            raise ValueError("prepared manifest repeats a source ID and starting turn")
        pair.add(row["turn"])
    if any(pair != {"B", "W"} for pair in turns.values()):
        raise ValueError("position sampling requires both starting turns for each source ID")
    if not 1 <= count <= len(turns):
        raise ValueError(f"sample size must be between 1 and {len(turns)} positions")

    def rank(source_id):
        digest = hashlib.sha256(b"gotools-sample-v1\0" + source_id.encode("utf-8")).digest()
        return digest, source_id

    chosen = set(sorted(turns, key=rank)[:count])
    return [row for row in rows if row["source_id"] in chosen]


def read_cases(prepared, max_cases, sample_positions=None):
    if max_cases is not None and sample_positions is not None:
        raise ValueError("--max-cases and --sample-positions are mutually exclusive")
    rows = []
    seen = set()
    with private_path(prepared, "manifest.tsv").open(encoding="utf-8", newline="") as file:
        reader = csv.DictReader(file, delimiter="\t", strict=True)
        fields = reader.fieldnames or []
        if not set(FIELDS).issubset(fields) or len(set(fields)) != len(fields):
            raise ValueError("prepared manifest has missing or duplicate columns")
        for row in reader:
            if None in row or not all(row[key] for key in FIELDS):
                raise ValueError(f"manifest row {reader.line_num} is incomplete")
            if row["case"] in seen or row["turn"] not in {"B", "W"}:
                raise ValueError(f"manifest row {reader.line_num} has a duplicate case or invalid turn")
            if not re.fullmatch(r"[a-f0-9]{64}", row["sgf_sha256"]):
                raise ValueError(f"manifest row {reader.line_num} has an invalid SGF SHA-256")
            path = Path(row["sgf"])
            if path.is_absolute() or ".." in path.parts:
                raise ValueError(f"manifest row {reader.line_num} points outside prepared/")
            seen.add(row["case"])
            rows.append({key: row[key] for key in FIELDS})
            if len(rows) == max_cases:
                break
    if not rows:
        raise ValueError("prepared manifest contains no cases")
    if sample_positions is not None:
        rows = sample_cases(rows, sample_positions)
    for row in rows:
        private_path(prepared, row["sgf"])
    return rows


def build_benchmark():
    built = subprocess.run(
        ["cargo", "bench", "--locked", "-p", "tsumego_integration", "--bench", "sgf_search",
         "--no-run", "--message-format=json-render-diagnostics"],
        cwd=ROOT, stdout=subprocess.PIPE, text=True, check=True,
    )
    for line in built.stdout.splitlines():
        record = json.loads(line)
        if (record.get("target", {}).get("name") == "sgf_search"
                and record.get("executable") and record.get("reason") == "compiler-artifact"):
            return Path(record["executable"])
    raise ValueError("Cargo did not report the sgf_search benchmark executable")


def git_revision():
    if not (ROOT / ".git").exists():
        return None, None
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    dirty = subprocess.check_output(["git", "status", "--porcelain"], cwd=ROOT)
    return revision, bool(dirty)


def measure(prepared, output, cases, binary, mode, budget, runs, model, cnn_min_candidates):
    modes = ["value", "trace"] if mode == "both" else [mode]
    totals = {
        m: {"results": dict.fromkeys(("Alive", "Dead", "Ko", "Unknown"), 0),
            "evaluations": 0, "visited_boards": 0, "sum_median_ms": 0.0}
        for m in modes
    }
    with (output / "manifest.tsv").open("x", encoding="utf-8", newline="") as file:
        writer = csv.DictWriter(file, (*FIELDS, PRIVATE), delimiter="\t", lineterminator="\n")
        writer.writeheader()
        writer.writerows({**case, PRIVATE: "1"} for case in cases)

    suite_hash = hashlib.sha256()
    command = [str(binary), "--compare-data", "--runs", str(runs), "--budget", str(budget)]
    cnn = {}
    if model is not None:
        cnn = {"cnn_model_sha256": hashlib.sha256(model.read_bytes()).hexdigest(),
               "cnn_min_candidates": cnn_min_candidates}
        command.extend(["--model", str(model), "--cnn-min-candidates", str(cnn_min_candidates)])
    if mode != "both":
        command.extend(["--mode", mode])
    with (output / "details.tsv").open("x", encoding="utf-8", newline="") as details:
        writer = None
        # Bounding each batch also bounds argument length and the size of each validated snapshot.
        for start in range(0, len(cases), 64):
            with tempfile.TemporaryDirectory(dir=output) as temp:
                incoming = {}
                for index, case in enumerate(cases[start:start + 64]):
                    # Stage exactly the verified bytes consumed by this run, even if inputs are edited.
                    data = private_path(prepared, case["sgf"]).read_bytes()
                    if hashlib.sha256(data).hexdigest() != case["sgf_sha256"]:
                        raise ValueError(f"{case['case']}: prepared SGF differs from its manifest")
                    copy = Path(temp) / f"gotools-{index}.sgf"
                    copy.write_bytes(data)
                    incoming[str(copy)] = case
                    identity = [case[k] for k in ("case", "source_id", "turn", "sgf_sha256")]
                    suite_hash.update(json.dumps(identity, separators=(",", ":")).encode() + b"\n")

                snapshot = Path(temp) / "gotools-batch.tsv"
                with snapshot.open("w", encoding="utf-8", newline="") as native:
                    subprocess.run([*command, "--sgf", *incoming], cwd=ROOT, stdout=native, check=True)
                rows = READ_SNAPSHOT(snapshot)
                expected = {(path, m) for path in incoming for m in modes}
                for row in rows.values():
                    path, m = row["fixture"], row["mode"]
                    if (path, m) not in expected:
                        raise ValueError("native benchmark returned a duplicate or unexpected case")
                    case = incoming[path]
                    if (row["turn"] != case["turn"] or int(row["limit"]) != budget
                            or int(row["runs"]) != runs):
                        raise ValueError("native benchmark turn, budget or run count differs from requested")
                    expected.remove((path, m))
                    row["fixture"] = PRIVATE + "/" + case["case"]
                    row.update(cnn)
                    if writer is None:
                        writer = csv.DictWriter(details, list(row), delimiter="\t", lineterminator="\n")
                        writer.writeheader()
                    writer.writerow(row)
                    stats = totals[m]
                    stats["results"][row["result"]] += 1
                    stats["evaluations"] += int(row["evaluations"])
                    stats["visited_boards"] += int(row["visited_boards"])
                    stats["sum_median_ms"] += float(row["median_ms"])
                if expected:
                    raise ValueError("native benchmark did not return all requested cases")

    for stats in totals.values():
        stats["sum_median_ms"] = round(stats["sum_median_ms"], 3)
    return {"source": SOURCE, "source_url": SOURCE_URL, "cases": len(cases),
            "input_set_sha256": suite_hash.hexdigest(), "budget": budget, "runs": runs, "modes": totals,
            **cnn}


def run(data_dir, name, mode, budget, runs, max_cases, sample_positions=None, *,
        model=None, cnn_min_candidates=4):
    data = private_root(data_dir)
    prepared = private_path(data, "prepared")
    reports = private_path(data, "runs")
    if name is None:
        name = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ-") + uuid4().hex[:8]
    if not re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9_.-]*", name):
        raise ValueError("--name must be a single alphanumeric filename (also allows ._-)")
    destination = private_path(data, "runs", name)
    if destination.exists():
        raise ValueError("a run with this name already exists")
    source = json.loads(private_path(prepared, "source.json").read_text(encoding="utf-8"))
    archive_hash = source.get("archive_sha256") if isinstance(source, dict) else None
    if not isinstance(archive_hash, str) or not re.fullmatch(r"[a-f0-9]{64}", archive_hash):
        raise ValueError("prepared/source.json must contain a valid archive_sha256")
    min_target_stones = source.get("min_target_stones", 1)
    if type(min_target_stones) is not int or min_target_stones < 1:
        raise ValueError("prepared/source.json min_target_stones must be a positive integer")
    cases = read_cases(prepared, max_cases, sample_positions)
    model_bytes = model.expanduser().read_bytes() if model is not None else None
    binary = build_benchmark()
    revision, dirty = git_revision()
    with binary.open("rb") as file:
        executable_hash = hashlib.file_digest(file, "sha256").hexdigest()
    reports.mkdir(mode=0o700, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=reports, prefix=".inprogress-") as staging:
        output = Path(staging)
        staged_model = None
        if model_bytes is not None:
            staged_model = output / "model.bin"
            staged_model.write_bytes(model_bytes)
        summary = measure(prepared, output, cases, binary, mode, budget, runs,
                          staged_model, cnn_min_candidates)
        if staged_model is not None:
            staged_model.unlink()
        if sample_positions is not None:
            summary["sampling"] = {"method": "sha256-source-id-v1", "positions": sample_positions}
        with binary.open("rb") as file:
            if hashlib.file_digest(file, "sha256").hexdigest() != executable_hash:
                raise ValueError("the benchmark executable changed during the run")
        summary.update(archive_sha256=archive_hash, min_target_stones=min_target_stones, revision=revision, dirty=dirty,
                       binary_sha256=executable_hash)
        summary_text = json.dumps(summary, indent=2, ensure_ascii=False) + "\n"
        (output / "summary.json").write_text(summary_text, encoding="utf-8")
        # Completed directories are nonempty, so racing same-name runs cannot replace one another.
        output.rename(destination)
    return summary_text


def main():
    os.umask(0o077)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--data-dir", type=Path, default=os.environ.get("GOTOOLS_DATA_DIR"))
    parser.add_argument("--name", help="run directory name (default: generated UTC timestamp and suffix)")
    parser.add_argument("--mode", choices=("value", "trace", "both"), default="value")
    parser.add_argument("--runs", type=int, default=1)
    parser.add_argument("--budget", type=int, default=1_000_000)
    parser.add_argument("--model", type=Path, help="local CNN model for move ordering")
    parser.add_argument("--cnn-min-candidates", type=int, help="CNN threshold (default: 4)")
    selection = parser.add_mutually_exclusive_group()
    selection.add_argument("--max-cases", type=int, help="first N cases in manifest order (default: entire suite)")
    selection.add_argument("--sample-positions", type=int, metavar="N",
                           help="both starting turns for N positions selected by stable SHA-256 rank")
    args = parser.parse_args()
    if not args.data_dir:
        parser.error("set GOTOOLS_DATA_DIR or provide --data-dir")
    if args.budget < 0 or args.runs < 1 or (args.max_cases is not None and args.max_cases < 1):
        parser.error("budget must be nonnegative; runs and max-cases must be positive")
    if args.cnn_min_candidates is not None and (args.model is None or args.cnn_min_candidates < 2):
        parser.error("--cnn-min-candidates requires --model and a value of at least 2")
    try:
        sys.stdout.write(run(args.data_dir, args.name, args.mode, args.budget, args.runs, args.max_cases,
                             args.sample_positions, model=args.model,
                             cnn_min_candidates=args.cnn_min_candidates or 4))
    except (OSError, ValueError, csv.Error, subprocess.CalledProcessError) as error:
        parser.exit(2, f"{parser.prog}: {error}\n")


if __name__ == "__main__":
    main()
