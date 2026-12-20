#!/usr/bin/env python3
"""Fit spatial context and local moves from whole-board comparison shards."""

import argparse
from collections import Counter
import gzip
import json
import os
from pathlib import Path

import numpy as np

from scripts.gotools_private import private_path, private_root

PAIR_HEADER = b"golver-private-gotools\nspec-board-order-pairs-v2\n"
LOCAL_HEADER = b"golver-private-gotools\nspec-order-cnn-v1\n"
BOARD_HEADER = b"golver-private-gotools\nspec-board-order-cnn-v2\n"
SPATIAL_HEADER = b"golver-private-gotools\nspec-spatial-order-cnn-v3\n"
BUNDLED_HEADER = b"golver-spec-order-cnn-v1\n"
ROW, CHANNELS, BINS, HIDDEN, PHASES, PATCH = 104, 6, 3, 8, 8, 5
DECAY = np.float32(0.75)
EQUAL_CUTOFF_COST = 4


def shards(directory, split, limit):
    for path in sorted(directory.glob(f"gotools-board-{split}-*")):
        if path.is_dir():
            stem = path.name
            data_path = private_path(directory, stem, "examples.pairs.gz")
            index_path = private_path(directory, stem, "cases.jsonl")
        elif path.name.endswith(".pairs.gz"):
            # Existing shards from earlier collection runs.
            stem = path.name.removesuffix(".pairs.gz")
            data_path = private_path(directory, path.name)
            index_path = private_path(directory, stem + ".jsonl")
        else:
            continue
        start, stop = (int(n) for n in stem.rsplit("-", 2)[-2:])
        if limit is not None and start >= limit:
            continue
        with gzip.open(data_path, "rb") as src:
            payload = src.read()
        if not payload.startswith(PAIR_HEADER) or (len(payload) - len(PAIR_HEADER)) % ROW:
            raise ValueError(f"invalid sample shard {stem}")
        rows = np.frombuffer(payload, dtype=np.uint8, offset=len(PAIR_HEADER)).reshape(-1, ROW)
        with index_path.open() as src:
            cases = [json.loads(line) for line in src]
        yield start, stop, rows, cases


def spatial_kernel(width, height):
    # This is the direct kernel of the Rust implementation's four separable scans.
    point = np.arange(width * height)
    x = point % width
    y = point // width
    dx = x[None, :] - x[:, None]
    dy = y[None, :] - y[:, None]
    kernel = (1 - DECAY)**2 * np.power(DECAY, np.abs(dx) + np.abs(dy), dtype=np.float32)
    return np.stack([kernel * (sx * dx >= 0) * (sy * dy >= 0)
                     for sy in (-1, 1) for sx in (-1, 1)], axis=1)


def decode(rows, weights, spatial=False):
    w, h, phase, a, b, kind = rows[:, :6].astype(np.int16).T
    if (w < 1).any() or (h < 1).any() or (w * h > 128).any() or (phase >= PHASES).any() \
            or (a >= w * h).any() or (b >= w * h).any() or (a == b).any() or (kind > EQUAL_CUTOFF_COST).any():
        raise ValueError("invalid board dimensions, phase, candidate or label kind")
    patches, contexts = feature_arrays(w, h, rows[:, 8:], np.stack((a, b), axis=1), spatial)
    return patches, contexts, phase, kind, weights


def feature_arrays(w, h, packed_planes, candidates, spatial):
    count = len(packed_planes)
    num_candidates = candidates.shape[1]
    points = candidates[..., None]
    coords = np.arange(PATCH**2, dtype=np.int16)
    x = points % w[:, None, None] + coords % PATCH - PATCH // 2
    y = points // w[:, None, None] + coords // PATCH - PATCH // 2
    ok = (x >= 0) & (y >= 0) & (x < w[:, None, None]) & (y < h[:, None, None])
    positions = np.clip(y * w[:, None, None] + x, 0, 127)
    packed = np.zeros((count, 128), np.uint8)
    context_shape = (num_candidates, 4, CHANNELS) if spatial else (BINS * BINS, CHANNELS)
    contexts = np.zeros((count, *context_shape), np.float32)
    channels = np.arange(CHANNELS, dtype=np.uint8)
    groups = shape_groups(w * 129 + h)
    for indices in groups:
        first = indices[0]
        width, height = int(w[first]), int(h[first])
        bit_planes = np.unpackbits(packed_planes[indices].reshape(-1, CHANNELS, 16),
                                   axis=-1, bitorder="little")
        packed[indices] = np.sum(bit_planes << channels[None, :, None], axis=1, dtype=np.uint8)
        if spatial:
            kernel = spatial_kernel(width, height)
            size = width * height
            for start in range(0, len(indices), 4096):
                group = indices[start:start + 4096]
                offsets = kernel[points[group, :, 0]].reshape(-1, num_candidates * 4, size)
                planes = bit_planes[start:start + len(group), :, :size].transpose(0, 2, 1)
                contexts[group] = (offsets @ planes).reshape(-1, num_candidates, 4, CHANNELS)
        else:
            point = np.arange(width * height)
            cells = ((2 * (point // width) + 1) * BINS // (2 * height)) * BINS \
                + (2 * (point % width) + 1) * BINS // (2 * width)
            for cell in range(BINS * BINS):
                members = point[cells == cell]
                if len(members):
                    contexts[indices, cell] = bit_planes[:, :, members].mean(axis=2, dtype=np.float32)
    patches = np.take_along_axis(packed, positions.reshape(-1, num_candidates * PATCH**2), axis=1)
    return patches.reshape(-1, num_candidates, PATCH**2) * ok, contexts


def shape_groups(values):
    order = values.argsort(kind="stable")
    cuts = np.flatnonzero(np.diff(values[order])) + 1
    return np.split(order, cuts)


def dataset(directory, split, limit=None, spatial=False):
    parts = []
    totals = Counter()
    covered = set()
    for start, stop, rows, cases in shards(directory, split, limit):
        if covered.intersection(range(start, stop)):
            raise ValueError(f"overlapping {split} shards")
        covered.update(range(start, stop))
        if limit is not None:
            count = 2 * max(0, min(stop, limit) - start)
            cases = cases[:count]
            rows = rows[:sum(row["pairs"] for row in cases)]
        if not len(rows):
            continue
        if sum(r["pairs"] for r in cases) != len(rows):
            raise ValueError(f"{split} sample counts do not match the index")
        for r in cases:
            totals[r["status"]] += 1
            totals["labeled"] += int(r["pairs"] > 0)
        # Give harder problems more weight than a one-pair problem, while limiting
        # the effect of a large number of adjacent positions from a single root.
        weights = np.repeat(
            [1.0 / np.sqrt(max(1, r["pairs"])) for r in cases],
            [r["pairs"] for r in cases],
        ).astype(np.float32)
        parts.append(decode(rows, weights, spatial))
    if not parts:
        raise ValueError(f"no {split} comparisons")
    full = tuple(np.concatenate(items) for items in zip(*parts))
    print(split, len(full[0]), "pairs", dict(totals), "kinds", np.bincount(full[3], minlength=EQUAL_CUTOFF_COST + 1).tolist(), flush=True)
    return full


def transforms(size):
    image = np.arange(size**2).reshape(size, size)
    return np.array([np.rot90(f, turns).ravel() for f in (image, np.fliplr(image)) for turns in range(4)])


def forward(dataset, ids, directions, params, use_context):
    patches, contexts, phases, _, _ = dataset
    patches = np.take_along_axis(patches[ids], ROT_PATCH[directions, None, :], axis=2)
    local = ((patches[..., None] >> np.arange(CHANNELS, dtype=np.uint8)) & 1)
    local = local.reshape(-1, PATCH**2 * CHANNELS).astype(np.float32)
    phase = phases[ids]
    base = params[1][phase]
    board = None
    if use_context and contexts.ndim == 4:
        board = np.take_along_axis(contexts[ids], ROT_SPATIAL[directions, None, :, None], axis=2)
        board = board.reshape(-1, 4 * CHANNELS)
        base = base[:, None] + (board @ params[3]).reshape(-1, 2, HIDDEN)
    elif use_context:
        board = np.take_along_axis(contexts[ids], ROT_BOARD[directions, :, None], axis=1)
        board = board.reshape(-1, BINS * BINS * CHANNELS)
        base = (base + board @ params[3])[:, None]
    else:
        base = base[:, None]
    hidden = (local @ params[0]).reshape(-1, 2, HIDDEN) + base
    activated = np.maximum(hidden, 0)
    head = params[2][phase]
    margin = ((activated[:, 0] - activated[:, 1]) * head).sum(axis=1)
    return margin, (local, board, phase, hidden, activated, head)


def measure(data, params, use_context, include_cutoff=True):
    margins = []
    for start in range(0, len(data[0]), 2048):
        ids = np.arange(start, min(start + 2048, len(data[0])))
        margin, _ = forward(data, ids, np.zeros(len(ids), dtype=np.int64), params, use_context)
        margins.append(margin)
    margins = np.concatenate(margins)
    kind = data[3]
    correct = (margins > 0).astype(np.float32) + 0.5 * (margins == 0)
    loss = np.logaddexp(0, -margins)
    by_kind = [float(correct[kind == k].mean()) if (kind == k).any() else None
               for k in range(EQUAL_CUTOFF_COST + 1)]
    cost = (kind >= 2) & ((kind != EQUAL_CUTOFF_COST) | include_cutoff)
    buckets = (kind == 0, kind == 1, cost)
    # Give the value and cost comparison types their own validation weight.
    focus = [float(loss[bucket].mean()) for bucket in buckets if bucket.any()]
    return float(np.mean(focus)), float(correct.mean()), by_kind


def initialize(bundled, spatial=False):
    raw = bundled.read_bytes()
    if not raw.startswith(BUNDLED_HEADER):
        raise ValueError("expected bundled v1 ordering CNN")
    weights = np.frombuffer(raw, dtype="<f4", offset=len(BUNDLED_HEADER))
    kernel, bias, head = np.split(weights.reshape(-1, HIDDEN),
                                  [PATCH**2 * CHANNELS, PATCH**2 * CHANNELS + PHASES])
    return [kernel.copy(), bias.copy(), head.copy(),
            np.zeros(((4 if spatial else BINS * BINS) * CHANNELS, HIDDEN), dtype=np.float32)]


def fit(train, dev, params, use_context, seed, epochs, cost_weight, cutoff_cost_weight):
    rng = np.random.default_rng(seed)
    first, second = ([np.zeros_like(p) for p in params] for _ in range(2))
    best, best_loss, step = None, float("inf"), 0
    kinds, weight = train[3:]
    weight = weight * np.asarray(
        [1.0, 1.5, cost_weight, cost_weight, cutoff_cost_weight], dtype=np.float32,
    )[kinds]
    for epoch in range(epochs):
        for ids in np.array_split(rng.permutation(len(train[0])), (len(train[0]) + 511) // 512):
            batch_weight = weight[ids].sum()
            if batch_weight == 0:
                continue
            directions = rng.integers(0, 8, size=len(ids))
            margin, (local, board, phase, hidden, activated, head) = forward(train, ids, directions, params, use_context)
            derivative = -weight[ids] / (1 + np.exp(np.clip(margin, -50, 50))) / batch_weight
            dh = np.stack((derivative, -derivative), axis=1)[..., None] * head[:, None] * (hidden > 0)
            bias, head_grad = (np.zeros((PHASES, HIDDEN), dtype=np.float32) for _ in range(2))
            joint = dh.sum(axis=1)
            np.add.at(bias, phase, joint)
            np.add.at(head_grad, phase, derivative[:, None] * (activated[:, 0] - activated[:, 1]))
            point_grad = dh.reshape(-1, HIDDEN)
            context_grad = np.zeros_like(params[3])
            if board is not None:
                context_grad = board.T @ (point_grad if train[1].ndim == 4 else joint)
            gradients = (local.T @ point_grad, bias, head_grad, context_grad)
            step += 1
            for p, m, v, gradient in zip(params, first, second, gradients):
                m *= 0.9
                m += 0.1 * gradient
                v *= 0.999
                v += 0.001 * gradient**2
                p -= (0.0015 * (np.sqrt(1 - 0.999**step) / (1 - 0.9**step))) * m / (np.sqrt(v) + 1e-7)
        loss, accuracy, by_kind = measure(dev, params, use_context, include_cutoff=cutoff_cost_weight > 0)
        print("epoch", epoch + 1, "dev loss", round(loss, 5), "accuracy", round(accuracy, 5),
              "by_kind", by_kind, flush=True)
        if loss < best_loss:
            best, best_loss = [p.copy() for p in params], loss
    return best


ROT_PATCH, ROT_BOARD, ROT_SPATIAL = transforms(PATCH), transforms(BINS), transforms(2)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--name", required=True)
    parser.add_argument("--bundled", type=Path, default=Path(__file__).resolve().parents[2] /
                        "crates/tsumego_core/src/solver/spec_engine/bundled-order.cnn")
    parser.add_argument("--epochs", type=int, default=12)
    parser.add_argument("--cost-weight", type=float, default=2.0)
    parser.add_argument("--cutoff-cost-weight", type=float, default=0.0,
                        help="weight for cost pairs that only prove the same cutoff")
    parser.add_argument("--seed", type=int, default=2026)
    parser.add_argument("--train-sources", type=int)
    architecture = parser.add_mutually_exclusive_group()
    architecture.add_argument("--local-only", action="store_true")
    architecture.add_argument("--spatial", action="store_true",
                              help="apply position-preserving convolutions to the full board")
    parser.add_argument("--report-test", action="store_true")
    args = parser.parse_args()
    if not np.isfinite(args.cost_weight) or args.cost_weight <= 0:
        parser.error("cost weight must be finite and positive")
    if not np.isfinite(args.cutoff_cost_weight) or args.cutoff_cost_weight < 0:
        parser.error("cutoff cost weight must be finite and nonnegative")
    if args.epochs < 1 or not args.name.isalnum() or (args.train_sources is not None and args.train_sources < 1):
        parser.error("positive epochs and an alphanumeric model name are required")
    os.umask(0o077)
    directory = private_root(args.directory)
    train = dataset(directory, "train", args.train_sources, spatial=args.spatial)
    dev = dataset(directory, "dev", spatial=args.spatial)
    context = not args.local_only
    initial = initialize(args.bundled, spatial=args.spatial)
    print("bundled dev", measure(dev, initial, False), flush=True)
    model = fit(train, dev, initial, context, args.seed, args.epochs, args.cost_weight, args.cutoff_cost_weight)
    path = private_path(directory, f"gotools-board-{args.name}.cnn")
    with path.open("xb") as out:
        out.write(SPATIAL_HEADER if args.spatial else BOARD_HEADER if context else LOCAL_HEADER)
        for weights in model[:4 if context else 3]:
            out.write(weights.astype("<f4").tobytes())
    print("saved", path.name, "dev", measure(dev, model, context,
                                            include_cutoff=args.cutoff_cost_weight > 0), flush=True)
    if args.report_test:
        test = dataset(directory, "test", spatial=args.spatial)
        print("test bundled", measure(test, initialize(args.bundled), False),
              "candidate", measure(test, model, context), flush=True)


if __name__ == "__main__":
    main()
