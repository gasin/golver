#!/usr/bin/env python3
"""Record or compare a benchmark of the current-spec solver."""

import argparse
from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import platform
import re
from statistics import geometric_mean, median
import subprocess
import sys
from tempfile import TemporaryDirectory

from gotools_bench import read_cases
from gotools_private import private_path, private_root


ROOT = Path(__file__).resolve().parents[1]
MANIFEST = ROOT / "fixtures/benchmarks/spec-v1.json"
BUNDLED_MODEL = ROOT / "models/spatial-pair-v3.cnn"
BUNDLED_PROOF_MODEL = ROOT / "crates/tsumego_core/src/solver/spec_engine/bundled-proof-cost.cnn"
WORK = ("rule_states", "attack_states", "board_states")
COUNTS = ("generated_moves", "board_layouts")
DETAIL_FLAGS = {
    "trace": "--show-trace",
    "value-line": "--show-value-line",
    "initial-values": "--show-initial-values",
}
VALUE = re.compile(r"(?:Alive|Dead|Unknown|Ko\(-?\d+(?:/\d+)?(?:,-?\d+(?:/\d+)?){3}\))")
BOARD_LIMIT = "ValidationError: spec solver supports up to 128 intersections after trimming empty margins"


def read_json(path):
    return json.loads(path.read_text(encoding="utf-8"))


def digest(data):
    return hashlib.sha256(data).hexdigest()


def speed_suite_cases(root, entries):
    if not isinstance(entries, list) or len(entries) != 20:
        raise ValueError("GoTools speed-v1 requires exactly 20 cases")
    cases = {}
    for entry in entries:
        if not isinstance(entry, dict):
            raise ValueError("invalid GoTools speed-v1 case")
        case, path, expected = (entry.get(key) for key in ("case", "path", "sha256"))
        if not all(isinstance(value, str) and value for value in (case, path, expected)):
            raise ValueError("GoTools speed-v1 cases require an ID, path and SGF hash")
        if case in cases:
            raise ValueError("duplicate GoTools speed-v1 case")
        data = private_path(root, path).read_bytes()
        if digest(data) != expected:
            raise ValueError("a GoTools speed-v1 SGF differs from its manifest")
        cases[case] = data
    return cases


SPEED_TIERS = {
    "golver-private-gotools/speed-v2": ("light", "medium", "heavy"),
    "golver-private-gotools/speed-v2-hard": ("hard",),
    "golver-private-gotools/speed-v2-unresolved": ("unresolved",),
}


def speed_tiers(suite, cases, tiers):
    """Keep the baseline's bins even if a new solver changes the runtime."""
    names = SPEED_TIERS[suite]
    if not isinstance(tiers, dict) or tiers.keys() != set(cases):
        raise ValueError("each speed-v2 case needs a frozen tier")
    if not all(isinstance(t, str) for t in tiers.values()) or set(tiers.values()) != set(names):
        raise ValueError("unexpected speed-v2 tiers")
    if len(names) > 1 and Counter(tiers.values()) != {name: 20 for name in names}:
        raise ValueError("speed-v2 requires exactly 20 cases per tier")
    if len({case.rsplit("-", 1)[0] for case in cases}) != len(cases):
        raise ValueError("duplicate speed-v2 source problem")
    return tiers


def manifest_cases(args):
    manifest = read_json(MANIFEST)
    if args.gotools is None:
        if args.gotools_suite is not None:
            raise ValueError("--gotools-suite requires --gotools")
        return manifest, "public/spec-v1", {case: (ROOT / path).read_bytes()
                                            for case, path in manifest["cases"].items()}
    root = private_root(args.gotools)
    if args.output is None or not re.fullmatch(r"gotools-[\w.-]+\.json", args.output.name):
        raise ValueError("GoTools runs require --output <private-dir>/gotools-*.json")
    destination = args.output.resolve()
    if not destination.is_relative_to(root):
        raise ValueError("GoTools output must be inside the owner-only data directory")
    args.output = private_path(root, destination.relative_to(root))
    suite = "golver-private-gotools/spec-v1"
    selected = None
    if args.gotools_suite is not None:
        selection = args.gotools_suite.resolve()
        if not selection.is_relative_to(root):
            raise ValueError("GoTools suite must be inside the owner-only data directory")
        selection = read_json(private_path(root, selection.relative_to(root)))
        if not isinstance(selection, dict) or selection.get("format") != 1:
            raise ValueError("invalid GoTools suite format")
        suite = selection.get("suite")
        if not isinstance(suite, str) or not re.fullmatch(r"golver-private-gotools/[a-z0-9-]+", suite):
            raise ValueError("invalid GoTools suite format or name")
        selected = selection.get("cases")
        if suite == "golver-private-gotools/speed-v1":
            return manifest, suite, speed_suite_cases(root, selected)
        if not isinstance(selected, dict) or not selected:
            raise ValueError("GoTools suite must list case IDs and SGF hashes")
        if suite in SPEED_TIERS:
            if args.mode != "initial-values" or args.budget != 100_000_000:
                raise ValueError("speed-v2 requires --mode initial-values --budget 100000000")
            manifest["tiers"] = speed_tiers(suite, selected, selection.get("tiers"))
    prepared = private_path(root, "prepared")
    input_metadata = read_json(private_path(prepared, "source.json"))
    if input_metadata["min_target_stones"] != 5 or input_metadata["selection"] != "largest-enclosed-chain-v3":
        raise ValueError("the GoTools suite requires gotools_prepare.py --min-target-stones 5")
    if selected is None:
        rows = read_cases(prepared, None, 512)
    else:
        by_case = {r["case"]: r for r in read_cases(prepared, None)}
        rows = []
        for case, expected in selected.items():
            row = by_case.get(case)
            if row is None or row["sgf_sha256"] != expected:
                raise ValueError("GoTools suite case missing or differs from prepared manifest")
            rows.append(row)
    cases = {}
    for row in rows:
        data = private_path(prepared, row["sgf"]).read_bytes()
        if digest(data) != row["sgf_sha256"]:
            raise ValueError("a prepared GoTools SGF differs from its manifest")
        cases[row["case"]] = data
    return manifest, suite, cases


def measure(command, path, mode, private_suite, *, collect_rss=False):
    cmd = [*command, "--sgf", str(path)]
    if mode in DETAIL_FLAGS:
        cmd.append(DETAIL_FLAGS[mode])
    proc = subprocess.run(cmd, text=True, capture_output=True)
    if private_suite and proc.returncode == 1 and proc.stderr.strip() == BOARD_LIMIT:
        return {"value": "Unsupported", **dict.fromkeys(WORK, 0)}, None
    if proc.returncode and not private_suite:
        raise ValueError(f"solver failed: {proc.stderr.strip()}")
    proc.check_returncode()
    work, result = [dict(field.split("=", 1) for field in line.split())
                    for line in proc.stderr.splitlines()]
    value = result["value"]
    if not VALUE.fullmatch(value):
        raise ValueError(f"unexpected solver value: {value}")
    row = {"value": value, **{key: int(work[key]) for key in WORK}}
    row.update({key: int(work[key]) for key in COUNTS if key in work})
    if collect_rss and "peak_rss_kib" in result:
        row["peak_rss_kib"] = int(result["peak_rss_kib"])
    if mode in DETAIL_FLAGS:
        initial = {}
        fields = {}
        for line in proc.stdout.splitlines():
            if line.startswith("move "):
                _, move, move_value = line.split()
                initial[move] = move_value
            elif "=" in line:
                key, field_value = line.split("=", 1)
                fields[key] = field_value
        full_line = fields.get("pv", "Unknown") != "Unknown"
        if mode == "initial-values":
            has_initial = value != "Unknown" and fields.get("initial") != "Unknown"
        else:
            has_initial = mode == "trace" and (initial or fields.get("pv") == "[]")
        if has_initial:
            row["initial"] = initial
            row["best_moves"] = sorted(move for move in initial if initial[move] == value)
        if full_line:
            row["line"] = fields["pv"][1:-1].split()
            row["end"] = fields["end"]
            row["deactivations"] = fields.get("deactivations", "[]")
    return row, int(result["solve_ns"])


def measure_suite(args, cases, *, warmup=True):
    command = [str(args.solver.resolve()), "solve", "--stats", "--move-budget", str(args.budget)]
    if args.finite_proof:
        command.append("--finite-proof")
    if args.shared_proof:
        command.append("--shared-proof")
    if args.on_demand:
        command.append("--on-demand")
    if args.breadth_first:
        command.append("--breadth-first")
    modes = ("value", "trace") if args.mode == "both" else (args.mode,)
    private_suite = args.gotools is not None
    with TemporaryDirectory(dir=args.gotools, prefix="golver-spec-benchmark-") as temporary:
        path = Path(temporary)
        if args.model is not None:
            content = args.model.read_bytes()
            model = path / "model.cnn"
            model.write_bytes(content)
            command += ["--model", str(model), "--cnn-min-candidates", str(args.cnn_min_candidates)]
            model_sha = digest(content)
        else:
            command.append("--no-cnn")
            model_sha = None
        results = []
        # Private cases land in the owner-only temporary directory with the GoTools prefix.
        sgf = path / ("gotools-input.sgf" if private_suite else "input.sgf")
        for case, data in cases.items():
            sgf.write_bytes(data)
            known_values = set()
            for mode in modes:
                reference, first = measure(command, sgf, mode, private_suite, collect_rss=not warmup)
                times = []
                peaks = []
                if reference["value"] != "Unsupported":
                    if not warmup:
                        times.append(first)
                        rss = reference.pop("peak_rss_kib", None)
                        if rss is not None:
                            peaks.append(rss)
                    for _ in range(args.runs - len(times)):
                        row, elapsed = measure(command, sgf, mode, private_suite, collect_rss=True)
                        rss = row.pop("peak_rss_kib", None)
                        if rss is not None:
                            peaks.append(rss)
                        if row != reference:
                            raise ValueError("solver returned different values, traces or counters across repetitions")
                        times.append(elapsed)
                if reference["value"] not in ("Unknown", "Unsupported"):
                    known_values.add(reference["value"])
                results.append({"case": case, "mode": mode, **reference,
                                "median_ms": round(median(times) / 1_000_000, 6) if times else None,
                                "peak_rss_kib": max(peaks, default=None)})
            if len(known_values) > 1:
                raise ValueError("solver output modes disagree on the value")
        return results, model_sha


def linux_peak_rss():
    if sys.platform == "linux":
        from resource import getrusage, RUSAGE_CHILDREN
        return getrusage(RUSAGE_CHILDREN).ru_maxrss
    return None


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, text=True).strip()


def record(args):
    manifest, suite, cases = manifest_cases(args)
    if args.output is not None and args.output.exists():
        raise ValueError("output already exists; choose a new snapshot path")
    binary_hash = digest(args.solver.read_bytes())
    revision = git("rev-parse", "HEAD")
    dirty = bool(git("status", "--porcelain"))
    # Each solve runs in a fresh process. Avoid an unreported extra 100M
    # evaluation run for every difficult or unresolved speed-v2 position.
    results, model_sha = measure_suite(args, cases, warmup=suite not in SPEED_TIERS)
    peaks = [row["peak_rss_kib"] for row in results if row["peak_rss_kib"] is not None]
    peak_rss = max(peaks) if peaks else linux_peak_rss()
    if digest(args.solver.read_bytes()) != binary_hash:
        raise ValueError("solver executable changed during benchmarking")
    identities = sorted([case, digest(data)] for case, data in cases.items())
    snapshot = {
        "format": 1,
        "suite": suite,
        "input_set_sha256": digest(json.dumps(identities, separators=(",", ":")).encode()),
        "spec_revision": args.spec_revision or manifest["spec_revision"],
        "solver_revision": revision,
        "dirty": dirty,
        "solver_binary_sha256": binary_hash,
        "rustc": subprocess.check_output(["rustc", "--version"], text=True).strip(),
        "platform": platform.platform(),
        "budget": args.budget,
        "runs": args.runs,
        "finite_proof": args.finite_proof,
        "shared_proof": args.shared_proof,
        "on_demand": args.on_demand,
        "breadth_first": args.breadth_first,
        "model_sha256": model_sha,
        "cnn_min_candidates": args.cnn_min_candidates if model_sha else None,
        "peak_rss_kib": peak_rss,
        "summary": summarize(results),
        "results": results,
    }
    if suite in SPEED_TIERS:
        snapshot["tiers"] = manifest["tiers"]
    if args.output is not None:
        # Exclusive create keeps previous snapshots available for future comparisons.
        with args.output.open("x", encoding="utf-8") as output:
            json.dump(snapshot, output, indent=2, ensure_ascii=False)
            output.write("\n")
    payload = snapshot["summary"] if args.gotools else snapshot
    if args.gotools or args.output is None:
        print(json.dumps(payload, indent=2, ensure_ascii=False))


def summarize(results):
    summary = {}
    for mode in sorted({row["mode"] for row in results}):
        rows = [row for row in results if row["mode"] == mode]
        counts = Counter(row["value"].split("(", 1)[0] for row in rows)
        counts["complete_lines"] = sum("line" in row for row in rows)
        counts["complete_initial"] = sum("initial" in row for row in rows)
        work = {key: sum(row[key] for row in rows) for key in WORK}
        supported = [row for row in rows if row["value"] != "Unsupported"]
        counters = {key: sum(row[key] for row in supported) for key in COUNTS
                    if supported and all(key in row for row in supported)}
        summary[mode] = {**{key: counts[key] for key in ("Alive", "Dead", "Ko", "Unknown", "Unsupported",
                                                        "complete_lines", "complete_initial")},
                         **work, "evaluations": sum(work.values()), **counters,
                         "sum_median_ms": round(sum(row["median_ms"] or 0 for row in rows), 3)}
    return summary


def outcome(row):
    if row["value"] == "Unsupported":
        return "unsupported"
    if row["value"] == "Unknown":
        return "unresolved"
    if row["mode"] == "trace" and ("line" not in row or "initial" not in row):
        return "partial_trace"
    if row["mode"] == "value-line" and "line" not in row:
        return "partial_trace"
    if row["mode"] == "initial-values" and "initial" not in row:
        return "partial_initial"
    return "completed"


def print_outcome_comparison(pairs):
    for status in ("completed", "unresolved", "partial_trace", "partial_initial"):
        cohort = [(a, b) for a, b in pairs if outcome(a) == outcome(b) == status]
        if not cohort:
            continue
        print(f"  {status} (common cases: {len(cohort)})")
        clocks = [sum(row["median_ms"] for row in rows) for rows in zip(*cohort)]
        print(f"    sum_median_ms: {clocks[0]:.3f} -> {clocks[1]:.3f}")
        peaks = []
        for rows in zip(*cohort):
            rss = [row.get("peak_rss_kib") for row in rows]
            peaks.append(max(rss) if all(value is not None for value in rss) else "unavailable")
        print(f"    peak_rss_kib: {peaks[0]} -> {peaks[1]}")


def print_speed_comparison(pairs, tiers, names):
    if len(names) > 1:
        names = (*names, "all")
    for name in names:
        group = [(a, b) for a, b in pairs if name == "all" or tiers[a["case"]] == name]
        old = {a["case"] for a, _ in group if outcome(a) == "completed"}
        new = {b["case"] for _, b in group if outcome(b) == "completed"}
        # A faster cutoff or a different answer is not a speed improvement.
        common = old & new
        valid = [(a, b) for a, b in group if a["case"] in common
                 and a["value"] == b["value"] and a["initial"] == b["initial"]]
        print(f"  {name}: completed {len(old)} -> {len(new)} / {len(group)}, "
              f"gained={len(new - old)} lost={len(old - new)} comparable={len(valid)}")
        if not valid:
            continue
        times = [(a["median_ms"], b["median_ms"]) for a, b in valid]
        if any(x <= 0 or y <= 0 for x, y in times):
            raise ValueError("non-positive time in speed-v2 comparison")
        faster = sum(y < x for x, y in times)
        slower = sum(y > x for x, y in times)
        change = geometric_mean(y / x for x, y in times) - 1
        print(f"    time geomean: {change:+.2%}  faster={faster} slower={slower} "
              f"equal={len(times) - faster - slower}")
        for field in ("evaluations", *COUNTS, "peak_rss_kib"):
            values = []
            for rows in zip(*valid):
                if field == "evaluations":
                    values.append(sum(row[key] for row in rows for key in WORK))
                elif all(row.get(field) is not None for row in rows):
                    aggregate = max if field == "peak_rss_kib" else sum
                    values.append(aggregate(row[field] for row in rows))
            if len(values) == 2:
                x, y = values
                change = f" ({y / x - 1:+.2%})" if x else ""
                print(f"    {field}: {x} -> {y}{change}")


def compare(base, candidate, details):
    for strategy in ("finite_proof", "shared_proof"):
        if base.get(strategy, False) != candidate.get(strategy, False):
            raise ValueError(f"different {strategy}; benchmark conditions must match")
    for field in ("format", "suite", "input_set_sha256", "budget", "model_sha256", "cnn_min_candidates"):
        if base.get(field) != candidate.get(field):
            raise ValueError(f"different {field}; benchmark conditions must match")
    left, right = ({(r["case"], r["mode"]): r for r in snapshot["results"]}
                   for snapshot in (base, candidate))
    if left.keys() != right.keys():
        raise ValueError("different cases or modes")
    if base["spec_revision"] != candidate["spec_revision"]:
        print(f"spec revision: {base['spec_revision']} -> {candidate['spec_revision']}")
    baseline_summary = summarize(base["results"])
    candidate_summary = summarize(candidate["results"])
    if base["suite"] in SPEED_TIERS:
        tiers = base.get("tiers")
        if tiers != candidate.get("tiers"):
            raise ValueError("speed-v2 tier membership differs")
        speed_tiers(base["suite"], {k[0] for k in left}, tiers)
        if any(mode != "initial-values" for _, mode in left):
            raise ValueError("speed-v2 requires initial-values mode")
        if any(len(s["results"]) != len(left) for s in (base, candidate)):
            raise ValueError("duplicate speed-v2 result")
        print_speed_comparison([(a, right[k]) for k, a in left.items()], tiers, SPEED_TIERS[base["suite"]])
    for mode in baseline_summary:
        if base["suite"] in SPEED_TIERS:
            continue
        print(mode)
        base_metrics = baseline_summary[mode]
        candidate_metrics = candidate_summary[mode]
        for field in dict.fromkeys([*base_metrics, *candidate_metrics]):
            before = base_metrics.get(field)
            after = candidate_metrics.get(field)
            change = f" ({after / before - 1:+.1%})" if before and after is not None else ""
            old = "unavailable" if before is None else before
            new = "unavailable" if after is None else after
            print(f"  {field}: {old} -> {new}{change}")
        print_outcome_comparison([(row, right[key]) for key, row in left.items() if key[1] == mode])
    if base["suite"] not in SPEED_TIERS:
        print(f"peak_rss_kib: {base['peak_rss_kib']} -> {candidate['peak_rss_kib']}")
    failures = 0
    for (case, mode), before in left.items():
        after = right[case, mode]
        old, new = (row["value"] for row in (before, after))
        label = f"{case}/{mode}"
        if old != new:
            print(f"{label}: {old} -> {new}")
            failures += old not in ("Unknown", "Unsupported") or new == "Unsupported"
        if "line" in before and "line" not in after:
            print(f"{label}: full line lost")
            failures += 1
        if "initial" in before:
            if "initial" not in after:
                print(f"{label}: initial values lost")
                failures += 1
            elif before["initial"] != after["initial"]:
                print(f"{label}: initial values changed")
                for move in sorted(before["initial"].keys() | after["initial"].keys()):
                    a, b = before["initial"].get(move), after["initial"].get(move)
                    if a != b:
                        print(f"  {move}: {a} -> {b}")
                failures += 1
        if "line" in before and "line" in after and any(
                before[field] != after[field] for field in ("line", "end", "deactivations")):
            print(f"{label}: representative trace changed")
        if details:
            fields = (*WORK, *(key for key in COUNTS if key in before or key in after), "median_ms")
            changes = (f"{key} {before.get(key, 'unavailable')} -> {after.get(key, 'unavailable')}"
                       for key in fields)
            print(f"{label}: {', '.join(changes)}")
    return int(bool(failures))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    run = sub.add_parser("run", help="record a snapshot with a release CLI")
    run.add_argument("--solver", type=Path, default=ROOT / "target/release/tsumego_cli")
    run.add_argument("--output", type=Path)
    run.add_argument("--spec-revision", help="spec Git revision for this solver")
    run.add_argument("--mode", choices=("value", *DETAIL_FLAGS, "both"), default="both")
    strategy = run.add_mutually_exclusive_group()
    strategy.add_argument("--finite-proof", action="store_true", help="run the finite board-proof experiment")
    strategy.add_argument("--shared-proof", action="store_true", help="interleave finite proofs and exact search")
    strategy.add_argument("--on-demand", action="store_true", help="compare exact values while expanding the board graph")
    strategy.add_argument("--breadth-first", action="store_true", help="expand the board graph before exact comparisons")
    run.add_argument("--budget", type=int, default=10_000_000)
    run.add_argument("--runs", type=int, default=3)
    ordering = run.add_mutually_exclusive_group()
    ordering.add_argument("--model", type=Path, help="replace the bundled CNN weights")
    ordering.add_argument("--no-cnn", action="store_true", help="measure without CNN move ordering")
    run.add_argument("--cnn-min-candidates", type=int, help="minimum candidates for CNN (default: 4)")
    run.add_argument("--gotools", type=Path, help="owner-only GoTools data directory")
    run.add_argument("--gotools-suite", type=Path, help="private manifest for a fixed GoTools suite, including speed-v1 and speed-v2")
    diff = sub.add_parser("compare", help="compare two snapshots of the same input suite")
    diff.add_argument("baseline", type=Path)
    diff.add_argument("candidate", type=Path)
    diff.add_argument("--details", action="store_true", help="include case-level work and time")
    args = parser.parse_args()
    try:
        if args.command == "compare":
            return compare(read_json(args.baseline), read_json(args.candidate), args.details)
        if args.no_cnn and args.cnn_min_candidates is not None:
            raise ValueError("--cnn-min-candidates requires CNN move ordering")
        if (args.finite_proof or args.shared_proof) and args.mode != "value":
            raise ValueError("proof strategies require --mode value")
        if args.breadth_first and args.mode in ("value-line", "initial-values"):
            raise ValueError(f"--mode {args.mode} uses on-demand expansion")
        if args.cnn_min_candidates is None:
            args.cnn_min_candidates = 4
        if args.budget < 1 or args.runs < 1 or args.cnn_min_candidates < 2:
            raise ValueError("budget and runs must be positive and CNN minimum at least two")
        if args.gotools is not None:
            os.umask(0o077)
        if not args.no_cnn and args.model is None:
            args.model = BUNDLED_PROOF_MODEL if args.finite_proof or args.shared_proof else BUNDLED_MODEL
        record(args)
        return 0
    except subprocess.CalledProcessError as error:
        # SGF diagnostics may contain GoTools data. Keep them out of shared output.
        parser.exit(2, f"{parser.prog}: solver or metadata command failed ({error.returncode})\n")
    except (OSError, KeyError, ValueError) as error:
        parser.exit(2, f"{parser.prog}: {error}\n")


if __name__ == "__main__":
    sys.exit(main())
