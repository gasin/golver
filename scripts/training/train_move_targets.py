#!/usr/bin/env python3
"""Fit one move score from an exact outcome and optional minimum proof-tree size."""

import argparse
import gzip
import json
import os
from pathlib import Path

import numpy as np

from scripts.exact_values import parse_value
from scripts.gotools_private import private_path, private_root

from . import train_board_order as CNN
HEADER = b"golver-private-gotools\nspec-move-targets-v3\n"
CHANNELS, HIDDEN, PHASES = CNN.CHANNELS, CNN.HIDDEN, CNN.PHASES


def dataset(directory, split, outcome_only=False):
    rows = []
    weights = []
    covered = set()
    for shard in sorted(directory.glob(f"gotools-board-targets-{split}-*")):
        start, end = (int(n) for n in shard.name.rsplit("-", 2)[-2:])
        if covered.intersection(range(start, end)):
            raise ValueError(f"overlapping {split} target shards")
        covered.update(range(start, end))
        data_path = private_path(directory, shard.name, "targets.tsv.gz")
        with gzip.open(data_path, "rb") as stream:
            if stream.read(len(HEADER)) != HEADER:
                raise ValueError(f"unexpected move-target header in {shard.name}")
            values = [line.decode("ascii").split() for line in stream]
        with private_path(directory, shard.name, "cases.jsonl").open() as stream:
            cases = [json.loads(line) for line in stream]
            if sum(case["moves"] for case in cases) != len(values):
                raise ValueError(f"move counts do not match the index in {shard.name}")
            for case in cases:
                offset, count = case["offset"], case["moves"]
                # The parent needs an exact value to label whether a move achieves its optimum.
                given = [row for row in values[offset:offset + count] if row[5] != "-"]
                for row in given:
                    parse_value(row[5])
                    parse_value(row[6])
                if given:
                    rows.extend(given)
                    weights.extend([1 / np.sqrt(len(given))] * len(given))
    if not rows:
        raise ValueError(f"no exact parent and move results in {split}")
    metadata = np.array([[int(row[i]) for i in (0, 1, 2, 4, 7)] for row in rows], dtype=np.int32)
    w, h, phase, candidate, size = metadata.T
    winning = np.fromiter((row[6] == ("Alive" if int(row[2]) & 4 else "Dead")
                           for row in rows), dtype=bool, count=len(rows))
    size = np.where(winning, size, 0)
    if (w < 1).any() or (h < 1).any() or (w * h > 128).any() or (phase >= PHASES).any() \
            or (phase < 0).any() or (candidate < 0).any() or (candidate >= w * h).any() or (size < 0).any():
        raise ValueError("invalid move target")
    plane_bytes = b"".join(int(plane, 16).to_bytes(16, "little") for row in rows for plane in row[9:])
    planes = np.frombuffer(plane_bytes, np.uint8).reshape(-1, CHANNELS * 16)
    local, context = CNN.feature_arrays(w, h, planes, candidate[:, None], True)
    # A known best result has a score in [1, 1.5], other results in [0, 0.5].
    # An unproved minimum imposes only the result's interval.
    best = np.array([row[5] == row[6] for row in rows], dtype=np.float32)
    if outcome_only:
        size = np.zeros_like(size)
    cost_bonus = 0.5 / (1 + np.log2(np.maximum(1, size)))
    lower = np.where(size > 0, best + cost_bonus, best).astype(np.float32)
    upper = np.where(size > 0, lower, best + 0.5).astype(np.float32)
    print(split, "moves", len(rows), "minimum", int((size > 0).sum()),
          "achieves_best", int(best.sum()), flush=True)
    return (local[:, 0], context[:, 0], phase, lower, upper, np.array(weights, dtype=np.float32))


def forward(data, ids, directions, params):
    local, context, phase = data[:3]
    patches = np.take_along_axis(local[ids], CNN.ROT_PATCH[directions], axis=1)
    bits = ((patches[..., None] >> np.arange(CHANNELS, dtype=np.uint8)) & 1)
    features = bits.reshape(len(ids), -1).astype(np.float32)
    context = np.take_along_axis(context[ids], CNN.ROT_SPATIAL[directions, :, None], axis=1)
    context = context.reshape(len(ids), -1)
    phase = phase[ids]
    hidden = features @ params[0] + params[1][phase] + context @ params[3]
    active = np.maximum(hidden, 0)
    return (active * params[2][phase]).sum(axis=1), (features, context, phase, hidden, active)


def error(score, lower, upper):
    return score - np.clip(score, lower, upper)


def fit(train, dev, params, epochs):
    rng = np.random.default_rng(2026)
    first, second = ([np.zeros_like(p) for p in params] for _ in range(2))
    step = 0
    best, best_loss = None, float("inf")
    params[2] *= 0.1
    for epoch in range(epochs):
        for ids in np.array_split(rng.permutation(len(train[0])), (len(train[0]) + 511) // 512):
            scores, (local, context, phase, hidden, active) = forward(
                train, ids, rng.integers(0, 8, size=len(ids)), params,
            )
            weight = train[5][ids]
            ds = 2 * error(scores, train[3][ids], train[4][ids]) * weight / weight.sum()
            dh = ds[:, None] * params[2][phase] * (hidden > 0)
            biases, heads = (np.zeros((PHASES, HIDDEN), dtype=np.float32) for _ in range(2))
            np.add.at(biases, phase, dh)
            np.add.at(heads, phase, ds[:, None] * active)
            step += 1
            for p, m, v, gradient in zip(params, first, second, (local.T @ dh, biases, heads, context.T @ dh)):
                m *= 0.9
                m += 0.1 * gradient
                v *= 0.999
                v += 0.001 * gradient**2
                p -= (0.0015 * np.sqrt(1 - 0.999**step) / (1 - 0.9**step)) * m / (np.sqrt(v) + 1e-7)
        ids = np.arange(len(dev[0]))
        scores, _ = forward(dev, ids, np.zeros(len(ids), dtype=np.int64), params)
        loss = float(np.mean(error(scores, dev[3], dev[4])**2))
        print(f"epoch {epoch + 1} dev loss {loss:.6f}", flush=True)
        if loss < best_loss:
            best, best_loss = [p.copy() for p in params], loss
    return best


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--epochs", type=int, default=12)
    parser.add_argument("--name", default="pointwise")
    parser.add_argument("--outcome-only", action="store_true",
                        help="train the same architecture without proof-size supervision")
    args = parser.parse_args()
    if args.epochs < 1 or not args.name.isalnum():
        parser.error("positive epochs and an alphanumeric model name are required")
    os.umask(0o077)
    directory = private_root(args.directory)
    train = dataset(directory, "train", outcome_only=args.outcome_only)
    dev = dataset(directory, "dev", outcome_only=args.outcome_only)
    bundled = Path(__file__).resolve().parents[2] / "models/bundled-order.cnn"
    params = fit(train, dev, CNN.initialize(bundled, spatial=True), args.epochs)
    path = private_path(directory, f"gotools-board-{args.name}.cnn")
    with path.open("xb") as out:
        out.write(CNN.SPATIAL_HEADER)
        for weights in params:
            out.write(weights.astype("<f4").tobytes())
    print("saved", path.name)


if __name__ == "__main__":
    main()
