#!/usr/bin/env python3
"""Train the bundled move ranker from synthetic local Go positions."""

import argparse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import random
from runpy import run_path
import subprocess
from tempfile import TemporaryDirectory

import numpy as np

FIT = run_path(str(Path(__file__).with_name("train-spec-cnn.py")))
SIZE = 8
BOARD = {(x, y) for y in range(SIZE) for x in range(SIZE)}
NEIGHBORS = {p: {(p[0] + dx, p[1] + dy) for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1))}
             & BOARD for p in BOARD}


def chains(stones):
    pending = set(stones)
    while pending:
        group = {min(pending)}
        frontier = group
        while frontier:
            frontier = set().union(*(NEIGHBORS[p] for p in frontier)) & stones - group
            group.update(frontier)
        yield group
        pending.difference_update(group)


def positions(count, rng):
    seen = set()
    while len(seen) < count:
        width, height = rng.randint(3, 5), rng.randint(2, 4)
        x0, y0 = rng.choice(((0, 0), (0, 1), (1, 0), (1, 1), (2, 0)))
        # Use both rectangular and tapered shapes bounded by outside stones.
        region = {(x, y) for y in range(y0, y0 + height) for x in range(x0, x0 + width)}
        if rng.randrange(2):
            region.remove((x0 + width - 1, y0 + height - 1))
        cells = sorted(region)
        wall = set().union(*(NEIGHBORS[p] for p in region)) - region
        owners = rng.choices((None, "B", "W"), (0.46, 0.20, 0.34), k=len(cells))
        black = wall | {p for p, owner in zip(cells, owners) if owner == "B"}
        white = {p for p, owner in zip(cells, owners) if owner == "W"}
        if len(white) < 2 or not 4 <= len(region - black - white) <= 9:
            continue
        empty = BOARD - black - white
        if any(not any(NEIGHBORS[p] & empty for p in group)
               for stones in (black, white) for group in chains(stones)):
            continue
        target = max(chains(white), key=lambda group: (len(group), min(group)))
        if len(target) < 2:
            continue

        def prop(name, points):
            return name + "".join(f"[{chr(97+x)}{chr(97+y)}]" for x, y in sorted(points))

        shape = prop("AB", black) + prop("AW", white) + prop("TR", [min(target)]) + prop("XQ", region)
        if shape not in seen:
            seen.add(shape)
            yield f"(;SZ[{SIZE}]PL[{rng.choice(('B', 'W'))}]{shape})"


def collect(solver, unranked, directory, budget, job, proof_cost=False):
    index, sgf = job
    path = directory / f"{index}.sgf"
    output = directory / f"{index}.pairs"
    path.write_text(sgf, encoding="ascii")
    mode = "--finite-proof" if proof_cost else "--show-trace"
    command = [str(solver), "solve", "--sgf", str(path), mode,
               "--move-budget", str(budget), "--collect-cnn", str(output), *unranked]
    subprocess.run(command, check=True, capture_output=True)
    blob = output.read_bytes()
    if not blob.startswith(FIT["PAIR_HEADER"]):
        raise ValueError("the solver did not produce current-spec training pairs")
    return np.frombuffer(blob, np.uint8, offset=len(FIT["PAIR_HEADER"])).reshape(-1, 51)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--solver", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--train", type=int, default=3072)
    parser.add_argument("--validation", type=int, default=512)
    parser.add_argument("--budget", type=int, default=100_000)
    parser.add_argument("--proof-cost", action="store_true",
                        help="use measured finite-proof costs instead of cutoff pairs")
    parser.add_argument("--workers", type=int, default=4)
    parser.add_argument("--epochs", type=int, default=16)
    parser.add_argument("--seed", type=int, default=2026)
    args = parser.parse_args()
    if min(args.train, args.validation, args.budget, args.workers, args.epochs) < 1:
        parser.error("position counts, budget, workers and epochs must be positive")

    solver = args.solver.resolve(strict=True)
    help_text = subprocess.check_output([solver, "solve", "--help"], text=True)
    unranked = ["--no-cnn"] if "--no-cnn" in help_text else []
    rng = random.Random(args.seed)
    with TemporaryDirectory(prefix="golver-bundled-cnn-") as temporary:
        with ThreadPoolExecutor(max_workers=args.workers) as workers:
            rows = list(workers.map(
                lambda job: collect(solver, unranked, Path(temporary), args.budget, job, args.proof_cost),
                enumerate(positions(args.train + args.validation, rng)),
            ))
    train_rows = np.concatenate(rows[:args.train])
    validation_rows = np.concatenate(rows[args.train:])
    if not len(train_rows) or not len(validation_rows):
        parser.error("the synthetic positions produced no training or validation comparisons")
    kernel, bias, output = FIT["train"](train_rows, validation_rows, args.epochs, args.seed)
    # Unobserved phases should give every move the same score.
    output[np.bincount(train_rows[:, 0], minlength=FIT["PHASES"]) == 0] = 0
    with args.output.open("xb") as file:
        file.write(b"golver-spec-order-cnn-v1\n")
        for weights in (kernel, bias, output):
            file.write(weights.astype("<f4").tobytes())


if __name__ == "__main__":
    main()
