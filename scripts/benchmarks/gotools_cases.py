"""Read the private position manifest for spec_benchmark.py."""

import csv
import hashlib
import re
from pathlib import Path

from scripts.gotools_private import private_path

FIELDS = ("case", "source_id", "turn", "sgf_sha256", "sgf")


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
