"""Compare native solvers on the same SGFs. Never time a partial answer as a win."""
import argparse
import csv
import re
import statistics
import subprocess
import sys
from pathlib import Path


def solve(binary, path, value_only):
    command = [binary, "solve", "--sgf", path, "--bundled-cnn", "--stats",
               "--move-budget", "10000000"]
    if not value_only:
        command.append("--show-initial-values")
    run = subprocess.run(command, capture_output=True, text=True, check=True)
    result = sorted(run.stdout.splitlines())
    exact = re.search(r"^value=(\S+)", run.stderr, re.MULTILINE)
    if not exact:
        raise ValueError((path, binary, run.stderr))
    result.append(exact[1])
    stats = dict(re.findall(r"(\w+)=(\d+)", run.stderr))
    if not result or any("Unknown" in row for row in result):
        raise ValueError((path, binary, result))
    work = sum(int(stats[k]) for k in ("rule_states", "attack_states", "board_states"))
    return result, work, int(stats["solve_ns"]), int(stats["peak_rss_kib"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("binaries", nargs="+", type=Path)
    parser.add_argument("--rounds", type=int, default=11)
    parser.add_argument("--value-only", action="store_true")
    parser.add_argument("--status-only", action="store_true",
                        help="For cross-spec timing only. Compare move sets and Alive/Dead/Ko.")
    args = parser.parse_args()
    paths = sorted(args.directory.glob("*.sgf"))
    if not paths or args.rounds < 1:
        parser.error("Need SGFs and at least one timed round")
    binaries = [b.resolve() for b in args.binaries]
    writer = csv.writer(sys.stdout)
    writer.writerow(["case", "moves"] + [b.name + field for b in binaries
                                         for field in ("_work", "_ms", "_rss_kib")])
    for path in paths:
        expected = None
        times = {b: [] for b in binaries}
        rss = {b: [] for b in binaries}
        work = {}
        for i in range(args.rounds + 1):
            start = i % len(binaries)
            for binary in binaries[start:] + binaries[:start]:
                result, count, ns, peak = solve(binary, path, args.value_only)
                if args.status_only:
                    result = [re.sub(r"Ko\([^)]+\)", "Ko", line) for line in result]
                if expected is None:
                    expected = result
                if work.setdefault(binary, count) != count or result != expected:
                    raise ValueError((path, binary, expected, result, work[binary], count))
                if i:
                    times[binary].append(ns)
                    rss[binary].append(peak)
        row = [path.stem, sum(line.startswith("move ") for line in expected)]
        for b in binaries:
            row.extend([work[b], statistics.median(times[b]) / 1e6, statistics.median(rss[b])])
        writer.writerow(row)


if __name__ == "__main__":
    main()
