"""Read the private position manifest for spec_benchmark.py."""

import csv
import re
from pathlib import Path

from scripts.gotools_private import private_path

FIELDS = ("case", "source_id", "turn", "sgf_sha256", "sgf")


def read_cases(prepared):
    rows = {}
    with private_path(prepared, "manifest.tsv").open(encoding="utf-8", newline="") as file:
        reader = csv.DictReader(file, delimiter="\t", strict=True)
        fields = reader.fieldnames or []
        if not set(FIELDS).issubset(fields) or len(set(fields)) != len(fields):
            raise ValueError("prepared manifest has missing or duplicate columns")
        for row in reader:
            if None in row or not all(row[key] for key in FIELDS):
                raise ValueError(f"manifest row {reader.line_num} is incomplete")
            if row["case"] in rows or row["turn"] not in {"B", "W"}:
                raise ValueError(f"manifest row {reader.line_num} has a duplicate case or invalid turn")
            if not re.fullmatch(r"[a-f0-9]{64}", row["sgf_sha256"]):
                raise ValueError(f"manifest row {reader.line_num} has an invalid SGF SHA-256")
            path = Path(row["sgf"])
            if path.is_absolute() or ".." in path.parts:
                raise ValueError(f"manifest row {reader.line_num} points outside prepared/")
            rows[row["case"]] = row
    if not rows:
        raise ValueError("prepared manifest contains no cases")
    return rows
