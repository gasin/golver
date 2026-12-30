"""Validate and load a named selection from the private GoTools database."""

from collections import Counter
import hashlib
import json
import re

from scripts.gotools_private import private_path, private_root
from .cases import read_cases


# Membership is frozen at selection time, even when the solver gets faster.
TIERS = {
    "golver-private-gotools/speed-v2": {"light": 20, "medium": 20, "heavy": 20},
    "golver-private-gotools/speed-v2-hard": {"hard": None},
    "golver-private-gotools/speed-v2-unresolved": {"unresolved": None},
    "golver-private-gotools/aux-v2": {"count": 30, "share": 30},
}


def tier_names(suite, cases, tiers):
    expected = TIERS.get(suite)
    if expected is None:
        if tiers is not None:
            raise ValueError("unknown tiered suite")
        return ()
    if not isinstance(tiers, dict) or tiers.keys() != set(cases):
        raise ValueError("each case needs a frozen tier")
    if not all(isinstance(t, str) for t in tiers.values()) or set(tiers.values()) != expected.keys():
        raise ValueError("unexpected benchmark tiers")
    counts = Counter(tiers.values())
    for name, count in expected.items():
        if count is not None and counts[name] != count:
            raise ValueError(f"{name} requires exactly {count} cases")
    if len({case.rsplit("-", 1)[0] for case in cases}) != len(cases):
        raise ValueError("duplicate source problem")
    return tuple(expected)


def checked_path(root, path):
    resolved = path.resolve()
    if not resolved.is_relative_to(root):
        raise ValueError("GoTools suite and output must be inside the owner-only data directory")
    return private_path(root, resolved.relative_to(root))


def load_suite(args):
    root = private_root(args.gotools)
    if args.output is None or not re.fullmatch(r"gotools-[\w.-]+\.json", args.output.name):
        raise ValueError("GoTools runs require --output <private-dir>/gotools-*.json")
    args.output = checked_path(root, args.output)
    args.gotools = root
    selection = json.loads(checked_path(root, args.gotools_suite).read_text(encoding="utf-8"))
    if not isinstance(selection, dict) or selection.get("format") != 1:
        raise ValueError("invalid GoTools suite format")
    suite = selection.get("suite")
    if not isinstance(suite, str) or not re.fullmatch(r"golver-private-gotools/[a-z0-9-]+", suite):
        raise ValueError("invalid GoTools suite name")
    selected = selection.get("cases")
    if not isinstance(selected, dict) or not selected:
        raise ValueError("GoTools suite must list case IDs and SGF hashes")
    tiers = selection.get("tiers")
    if tier_names(suite, selected, tiers):
        if args.mode != "initial-values" or args.budget != 100_000_000:
            raise ValueError("tiered suites require --mode initial-values --budget 100000000")

    prepared = private_path(root, "prepared")
    source = json.loads(private_path(prepared, "source.json").read_text(encoding="utf-8"))
    if source["min_target_stones"] != 5 or source["selection"] != "largest-enclosed-chain-v3":
        raise ValueError("prepare GoTools with --min-target-stones 5")
    rows = read_cases(prepared)
    cases = {}
    for case, expected in selected.items():
        row = rows.get(case)
        if row is None or row["sgf_sha256"] != expected:
            raise ValueError("GoTools suite case missing or differs from prepared manifest")
        data = private_path(prepared, row["sgf"]).read_bytes()
        if hashlib.sha256(data).hexdigest() != expected:
            raise ValueError("a prepared GoTools SGF differs from its manifest")
        cases[case] = data
    return suite, cases, tiers
