#!/usr/bin/env python3
"""Train the spatial ordering CNN on the exact move outcome's scalar encoding."""

import argparse
import gzip
import json
import os
from pathlib import Path
from runpy import run_path

import numpy as np

from gotools_private import private_path, private_root

POINTWISE = run_path(str(Path(__file__).with_name("train-move-targets.py")))
CNN = POINTWISE["CNN"]
HEADER = b"golver-private-gotools\nspec-move-values-scalar-v1\n"
CHANNELS, HIDDEN, PHASES = (CNN[k] for k in ("CHANNELS", "HIDDEN", "PHASES"))


def value_rows(directory, split, limit=None):
    rows, weights, groups = [], [], []
    covered = set()
    group_count = 0
    for shard in sorted(directory.glob(f"gotools-board-values-{split}-*")):
        start, stop = (int(n) for n in shard.name.rsplit("-", 2)[-2:])
        if covered.intersection(range(start, stop)):
            raise ValueError(f"overlapping {split} value shards")
        covered.update(range(start, stop))
        if limit is not None and start >= limit:
            continue
        with gzip.open(private_path(directory, shard.name, "values.tsv.gz"), "rb") as stream:
            if stream.read(len(HEADER)) != HEADER:
                raise ValueError(f"unexpected move-value header in {shard.name}")
            labels = [line.decode("ascii").rstrip("\n").split("\t") for line in stream]
        with private_path(directory, shard.name, "cases.jsonl").open() as stream:
            cases = [json.loads(line) for line in stream]
        if len(cases) != 2 * (stop - start) or sum(c["moves"] for c in cases) != len(labels):
            raise ValueError(f"case index does not match {shard.name}")
        if limit is not None:
            cases = cases[:2 * (limit - start)]
        for case in cases:
            if case["status"] != "ok":
                raise ValueError(f"unavailable value labels for {case['source']}")
            offset, count = case["offset"], case["moves"]
            given = labels[offset:offset + count]
            if not given:
                continue
            local_groups = {}
            for row in given:
                if len(row) != 21:
                    raise ValueError(f"invalid value row in {shard.name}")
                key = (row[2], row[4], *row[8:14])
                if key not in local_groups:
                    local_groups[key] = group_count
                    group_count += 1
                groups.append(local_groups[key])
            rows.extend(given)
            weights.extend([1 / np.sqrt(count)] * count)
    if not rows:
        raise ValueError(f"no move values in {split}")
    w, h, phase, candidate = np.array([[int(row[i]) for i in (0, 1, 2, 5)] for row in rows],
                                     dtype=np.int32).T
    defender = np.array([float(row[-1]) for row in rows], dtype=np.float32)
    if (w < 1).any() or (h < 1).any() or (w * h > 128).any() or (phase < 0).any() \
            or (phase >= PHASES).any() or (candidate < 0).any() or (candidate >= w * h).any() \
            or not np.all(np.isfinite(defender) & (defender >= 0) & (defender <= 1)):
        raise ValueError("invalid position or scalar target")

    # Runtime's sort uses higher scores for both sides.
    targets = np.where(phase & 4, defender, 1 - defender)
    planes = b"".join(int(mask, 16).to_bytes(16, "little") for row in rows for mask in row[8:14])
    packed = np.frombuffer(planes, dtype=np.uint8).reshape(-1, CHANNELS * 16)
    print(split, f"{len(rows):,} moves", f"{group_count:,} sampled positions", flush=True)
    return (w, h, packed, candidate, phase, targets,
            np.asarray(weights, dtype=np.float32), np.asarray(groups, dtype=np.int32))


def dataset(directory, split, limit=None):
    w, h, packed, candidate, *labels = value_rows(directory, split, limit)
    local, spatial = CNN["feature_arrays"](w, h, packed, candidate[:, None], True)
    return (local[:, 0], spatial[:, 0], *labels)


def logistic(score):
    return 1 / (1 + np.exp(np.clip(-score, -60, 60)))


def metrics(scores, targets, groups):
    loss = float(np.mean(np.logaddexp(0, scores) - targets * scores))
    mae = float(np.mean(np.abs(logistic(scores) - targets)))
    count = int(groups.max()) + 1
    best = np.full(count, -np.inf, dtype=np.float32)
    worst = np.full_like(best, np.inf)
    chosen_score = np.full_like(best, -np.inf)
    np.maximum.at(best, groups, targets)
    np.minimum.at(worst, groups, targets)
    np.maximum.at(chosen_score, groups, scores)
    candidates = np.flatnonzero(scores == chosen_score[groups])
    chosen = np.full(count, len(scores), dtype=np.int64)
    np.minimum.at(chosen, groups[candidates], candidates)
    informative = best > worst
    top = float((targets[chosen[informative]] == best[informative]).mean()) if informative.any() else None
    return {"loss": loss, "mae": mae, "best_labeled_move": top,
            "positions_with_different_values": int(informative.sum())}


def report(data, params):
    scores = []
    for start in range(0, len(data[0]), 2048):
        ids = np.arange(start, min(start + 2048, len(data[0])))
        scores.append(POINTWISE["forward"](data, ids, np.zeros(len(ids), dtype=np.int64), params)[0])
    return metrics(np.concatenate(scores), data[3], data[5])


def fit(train, dev, params, epochs, seed):
    rng = np.random.default_rng(seed)
    first, second = ([np.zeros_like(p) for p in params] for _ in range(2))
    step = 0
    best, best_epoch, best_loss = None, 0, float("inf")
    for epoch in range(1, epochs + 1):
        for ids in np.array_split(rng.permutation(len(train[0])), (len(train[0]) + 511) // 512):
            scores, (local, context, phase, hidden, active) = POINTWISE["forward"](
                train, ids, rng.integers(0, 8, size=len(ids)), params,
            )
            weight = train[4][ids]
            ds = (logistic(scores) - train[3][ids]) * weight / weight.sum()
            dh = ds[:, None] * params[2][phase] * (hidden > 0)
            biases, heads = (np.zeros((PHASES, HIDDEN), dtype=np.float32) for _ in range(2))
            np.add.at(biases, phase, dh)
            np.add.at(heads, phase, ds[:, None] * active)
            step += 1
            scale = 0.0015 * np.sqrt(1 - 0.999**step) / (1 - 0.9**step)
            for p, m, v, grad in zip(params, first, second, (local.T @ dh, biases, heads, context.T @ dh)):
                m *= 0.9
                m += 0.1 * grad
                v *= 0.999
                v += 0.001 * grad**2
                p -= scale * m / (np.sqrt(v) + 1e-7)
        result = report(dev, params)
        print(json.dumps({"epoch": epoch, "dev": result}), flush=True)
        if result["loss"] < best_loss:
            best = [p.copy() for p in params]
            best_epoch, best_loss = epoch, result["loss"]
    return best, best_epoch


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="move-value collection directory containing scalar/")
    parser.add_argument("--name", default="value")
    parser.add_argument("--epochs", type=int, default=60)
    parser.add_argument("--seed", type=int, default=2026)
    parser.add_argument("--train-sources", type=int)
    parser.add_argument("--report-test", action="store_true")
    args = parser.parse_args()
    if not args.name.isalnum() or args.epochs < 1 or (args.train_sources is not None and args.train_sources < 1):
        parser.error("positive epochs and an alphanumeric model name are required")

    os.umask(0o077)
    output = private_root(args.directory)
    scalar = private_path(output, "scalar")
    path = private_path(output, f"gotools-board-{args.name}.cnn")
    if path.exists():
        raise FileExistsError(path)
    train, dev = dataset(scalar, "train", args.train_sources), dataset(scalar, "dev")
    bundled = Path(__file__).resolve().parents[1] / "crates/tsumego_core/src/solver/spec_engine/bundled-order.cnn"
    initial = CNN["initialize"](bundled, spatial=True)
    print(json.dumps({"initial_dev": report(dev, initial)}), flush=True)
    params, epoch = fit(train, dev, initial, args.epochs, args.seed)
    with path.open("xb") as out:
        out.write(CNN["SPATIAL_HEADER"])
        for weights in params:
            out.write(weights.astype("<f4").tobytes())
    result = {"model": path.name, "epoch": epoch, "dev": report(dev, params)}
    if args.report_test:
        test = dataset(scalar, "test")
        result["test"] = report(test, params)
        result["initial_test"] = report(test, CNN["initialize"](bundled, spatial=True))
    print(json.dumps(result), flush=True)


if __name__ == "__main__":
    main()
