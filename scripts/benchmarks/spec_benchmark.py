#!/usr/bin/env python3
"""Record or compare a benchmark of the current-spec solver."""

import argparse
from collections import Counter
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import platform
import re
from statistics import geometric_mean, median
import subprocess
import sys
from tempfile import TemporaryDirectory, gettempdir

from scripts.exact_values import parse_value


ROOT = Path(__file__).resolve().parents[2]
MANIFEST = ROOT / "fixtures/benchmarks/spec-v3.json"
CHAMPIONSHIP = "tsumego-ou-2026"
CORNER = "golver-168"
BUNDLED_MODEL = ROOT / "models/spatial-pair-v3.cnn"
WORK = ("rule_states", "attack_states", "board_states")
COUNTS = ("generated_moves", "board_layouts")
DETAIL_FLAGS = {
    "value-line": "--show-value-line",
    "initial-values": "--show-initial-values",
}
BOARD_LIMIT = "ValidationError: spec solver supports up to 128 intersections after trimming empty margins"


@contextmanager
def exclusive_run():
    """Reject concurrent measurements across checkouts, suites and solver builds."""
    if os.name == "nt":
        import msvcrt

        with (Path(gettempdir()) / "golver-benchmark.lock").open("a+b") as lock:
            lock.seek(0)
            try:
                msvcrt.locking(lock.fileno(), msvcrt.LK_NBLCK, 1)
            except PermissionError:
                raise ValueError("a golver benchmark is already running. Retry after it finishes.") from None
            try:
                yield
            finally:
                msvcrt.locking(lock.fileno(), msvcrt.LK_UNLCK, 1)
        return

    import fcntl

    path = Path(gettempdir()) / f"golver-benchmark-{os.getuid()}.lock"
    # Leave the file in place so all contenders lock the same inode.
    fd = os.open(path, os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW, 0o600)
    try:
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            raise ValueError("a golver benchmark is already running. Retry after it finishes.") from None
        yield
    finally:
        os.close(fd)


def read_json(path):
    return json.loads(path.read_text(encoding="utf-8"))


def digest(data):
    return hashlib.sha256(data).hexdigest()


def manifest_cases(args, manifest):
    if (args.gotools is None) != (args.gotools_suite is None):
        raise ValueError("provide --gotools and --gotools-suite together")
    if args.problems:
        limits = {CHAMPIONSHIP: 12, CORNER: 168}
        if args.suite not in limits:
            raise ValueError(f"--problems requires --suite {CHAMPIONSHIP} or {CORNER}")
        limit = limits[args.suite]
        if any(not 1 <= n <= limit for n in args.problems):
            raise ValueError(f"problem numbers for {args.suite} must be in 1..{limit}")
    if args.gotools is not None:
        if args.suite:
            raise ValueError("--suite cannot be combined with --gotools")
        from .gotools.suite import load_suite
        return load_suite(args)
    suite = args.suite or MANIFEST.stem
    if suite == CORNER:
        from .golver168 import select
        return f"public/{suite}", select(manifest, args.problems), None
    if suite == CHAMPIONSHIP:
        manifest = read_json(MANIFEST.with_name(f"{suite}.json"))
    paths = manifest["cases"]
    if args.problems:
        paths = {f"{suite}-{n:02d}": paths[f"{suite}-{n:02d}"] for n in sorted(set(args.problems))}
    cases = {case: (ROOT / path).read_bytes() for case, path in paths.items()}
    return f"public/{suite}", cases, None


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
    if value != "Unknown":
        parse_value(value)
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
                parse_value(move_value)
                if move in initial:
                    raise ValueError(f"duplicate first move {move}")
                initial[move] = move_value
            elif "=" in line:
                key, field_value = line.split("=", 1)
                fields[key] = field_value
        full_line = fields.get("pv", "Unknown") != "Unknown"
        if mode == "initial-values" and value != "Unknown" and fields.get("initial") != "Unknown":
            row["initial"] = initial
            row["best_moves"] = sorted(move for move in initial if initial[move] == value)
        if full_line:
            row["line"] = fields["pv"][1:-1].split()
            row["end"] = fields["end"]
    return row, int(result["solve_ns"])


def measure_suite(args, cases, *, warmup=True):
    command = [str(args.solver.resolve()), "solve", "--stats", "--move-budget", str(args.budget)]
    modes = ("value", *DETAIL_FLAGS) if args.mode == "all" else (args.mode,)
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
    manifest = read_json(MANIFEST)
    if args.suite == CORNER:
        reference = read_json(MANIFEST.with_name(f"{CORNER}.json"))
        if (manifest["spec_version"], args.spec_revision or manifest["spec_revision"]) != (
                reference["spec_version"], reference["spec_revision"]):
            raise ValueError("incompatible golver-168 reference specification")
        manifest = reference
    suite, cases, tiers = manifest_cases(args, manifest)
    if args.output is not None and args.output.exists():
        raise ValueError("output already exists; choose a new snapshot path")
    version = subprocess.check_output([str(args.solver.resolve()), "--version"], text=True).strip()
    if not version.endswith(f"(tsumego-spec {manifest['spec_version']})"):
        raise ValueError(f"incompatible solver version: {version}")
    binary_hash = digest(args.solver.read_bytes())
    # The executable can come from another worktree or an earlier build.
    checkout_revision = git("rev-parse", "HEAD")
    checkout_dirty = bool(git("status", "--porcelain"))
    # Long suites use a fresh process per sample without an extra full solve.
    warmup = tiers is None and args.suite not in (CHAMPIONSHIP, CORNER)
    results, model_sha = measure_suite(args, cases, warmup=warmup)
    peaks = [row["peak_rss_kib"] for row in results if row["peak_rss_kib"] is not None]
    peak_rss = max(peaks) if peaks else linux_peak_rss()
    if digest(args.solver.read_bytes()) != binary_hash:
        raise ValueError("solver executable changed during benchmarking")
    identities = sorted([case, digest(data)] for case, data in cases.items())
    snapshot = {
        "format": 1,
        "suite": suite,
        "input_set_sha256": digest(json.dumps(identities, separators=(",", ":")).encode()),
        "spec_version": manifest["spec_version"],
        "spec_revision": args.spec_revision or manifest["spec_revision"],
        "solver_revision": args.solver_revision,
        "solver_binary_sha256": binary_hash,
        "checkout_revision": checkout_revision,
        "checkout_dirty": checkout_dirty,
        "runner_rustc": subprocess.check_output(["rustc", "--version"], text=True).strip(),
        "platform": platform.platform(),
        "budget": args.budget,
        "runs": args.runs,
        "model_sha256": model_sha,
        "cnn_min_candidates": args.cnn_min_candidates if model_sha else None,
        "peak_rss_kib": peak_rss,
        "summary": summarize(results),
        "results": results,
    }
    if tiers is not None:
        snapshot["tiers"] = tiers
    if args.suite == CORNER and args.mode in ("initial-values", "all"):
        from .golver168 import check
        snapshot["verification"] = check(manifest, results)
    if args.output is not None:
        # Exclusive create keeps previous snapshots available for future comparisons.
        with args.output.open("x", encoding="utf-8") as output:
            json.dump(snapshot, output, indent=2, ensure_ascii=False)
            output.write("\n")
    payload = snapshot["summary"] if args.gotools else snapshot
    if args.gotools or args.output is None:
        print(json.dumps(payload, indent=2, ensure_ascii=False))
    if "verification" in snapshot:
        if args.output is not None:
            print(json.dumps(snapshot["verification"], indent=2))
        return int(snapshot["verification"]["matched"] != len(cases))
    return 0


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
            raise ValueError("non-positive time in tiered comparison")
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


def print_mode_comparison(base, candidate, left, right):
    baseline_summary = summarize(base["results"])
    candidate_summary = summarize(candidate["results"])
    for mode in baseline_summary:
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
    print(f"peak_rss_kib: {base['peak_rss_kib']} -> {candidate['peak_rss_kib']}")


def compare(base, candidate, details):
    if not base.get("spec_version") or base["spec_version"] != candidate.get("spec_version"):
        raise ValueError("missing or different spec_version")
    # Older snapshots can describe retired search modes. Missing flags mean off.
    for strategy in ("finite_proof", "shared_proof"):
        if base.get(strategy, False) != candidate.get(strategy, False):
            raise ValueError(f"different {strategy}; benchmark conditions must match")
    for field in ("format", "suite", "input_set_sha256", "budget", "model_sha256", "cnn_min_candidates"):
        if base.get(field) != candidate.get(field):
            raise ValueError(f"different {field}; benchmark conditions must match")
    for snapshot in (base, candidate):
        for row in snapshot["results"]:
            if row["value"] not in ("Unknown", "Unsupported"):
                parse_value(row["value"])
            for value in row.get("initial", {}).values():
                parse_value(value)
    left, right = ({(r["case"], r["mode"]): r for r in snapshot["results"]}
                   for snapshot in (base, candidate))
    if len(left) != len(base["results"]) or len(right) != len(candidate["results"]):
        raise ValueError("duplicate case and mode in benchmark results")
    if left.keys() != right.keys():
        raise ValueError("different cases or modes")
    if base["spec_revision"] != candidate["spec_revision"]:
        print(f"spec revision: {base['spec_revision']} -> {candidate['spec_revision']}")
    names = ()
    if base["suite"].startswith("golver-private-gotools/"):
        from .gotools.suite import tier_names
        if base.get("tiers") != candidate.get("tiers"):
            raise ValueError("tier membership differs")
        names = tier_names(base["suite"], {case for case, _ in left}, base.get("tiers"))
    if names:
        if any(mode != "initial-values" for _, mode in left):
            raise ValueError("tiered suites require initial-values mode")
        print_speed_comparison([(a, right[k]) for k, a in left.items()], base["tiers"], names)
    else:
        print_mode_comparison(base, candidate, left, right)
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
                before[field] != after[field] for field in ("line", "end")):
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
    run.add_argument("--suite", choices=(MANIFEST.stem, CHAMPIONSHIP, CORNER),
                     help="public benchmark selection (default: spec-v3)")
    run.add_argument("--problems", nargs="+", type=int, metavar="N",
                     help="numbers in tsumego-ou-2026 (1 to 12) or golver-168 (1 to 168)")
    executable = "tsumego_cli.exe" if os.name == "nt" else "tsumego_cli"
    run.add_argument("--solver", type=Path, default=ROOT / "target/release" / executable)
    run.add_argument("--output", type=Path)
    run.add_argument("--solver-revision", help="full Git commit ID used to build the executable (default: unknown)")
    run.add_argument("--spec-revision", help="spec Git revision for this solver")
    run.add_argument("--mode", choices=("value", *DETAIL_FLAGS, "all"))
    run.add_argument("--budget", type=int)
    run.add_argument("--runs", type=int)
    ordering = run.add_mutually_exclusive_group()
    ordering.add_argument("--model", type=Path, help="replace the bundled CNN weights")
    ordering.add_argument("--no-cnn", action="store_true", help="measure without CNN move ordering")
    run.add_argument("--cnn-min-candidates", type=int, help="minimum candidates for CNN (default: 4)")
    private = run.add_argument_group("Optional private benchmarks")
    private.add_argument("--gotools", type=Path, help="owner-only GoTools data directory")
    private.add_argument("--gotools-suite", type=Path, help="fixed suite manifest required with --gotools")
    diff = sub.add_parser("compare", help="compare two snapshots of the same input suite")
    diff.add_argument("baseline", type=Path)
    diff.add_argument("candidate", type=Path)
    diff.add_argument("--details", action="store_true", help="include case-level work and time")
    args = parser.parse_args()
    try:
        if args.command == "compare":
            return compare(read_json(args.baseline), read_json(args.candidate), args.details)
        corner = args.suite == CORNER
        if args.mode is None:
            args.mode = "initial-values" if corner else "all"
        if args.budget is None:
            args.budget = 1_000_000_000 if corner else 10_000_000
        if args.runs is None:
            args.runs = 1 if corner else 3
        if args.solver_revision is not None and not re.fullmatch(r"[0-9a-f]{40}", args.solver_revision):
            raise ValueError("--solver-revision requires a full lowercase Git commit ID")
        if args.no_cnn and args.cnn_min_candidates is not None:
            raise ValueError("--cnn-min-candidates requires CNN move ordering")
        if args.cnn_min_candidates is None:
            args.cnn_min_candidates = 4
        if args.budget < 1 or args.runs < 1 or args.cnn_min_candidates < 2:
            raise ValueError("budget and runs must be positive and CNN minimum at least two")
        if args.gotools is not None:
            os.umask(0o077)
        if not args.no_cnn and args.model is None:
            args.model = BUNDLED_MODEL
        with exclusive_run():
            return record(args)
    except subprocess.CalledProcessError as error:
        # SGF diagnostics may contain GoTools data. Keep them out of shared output.
        parser.exit(2, f"{parser.prog}: solver or metadata command failed ({error.returncode})\n")
    except (OSError, KeyError, ValueError) as error:
        parser.exit(2, f"{parser.prog}: {error}\n")


if __name__ == "__main__":
    sys.exit(main())
