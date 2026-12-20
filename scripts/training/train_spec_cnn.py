#!/usr/bin/env python3
"""Fit the current-spec ordering CNN from pairs collected by tsumego_cli."""

import argparse
from pathlib import Path
import sys

import numpy as np

from scripts.gotools_private import private_path, private_root


PAIR_HEADER = b"golver-private-gotools\nspec-order-pairs-v1\n"
MODEL_HEADER = b"golver-private-gotools\nspec-order-cnn-v1\n"
PATCH = 5
CHANNELS = 6
HIDDEN = 8
PHASES = 8


def read_pairs(directory):
    rows = []
    for path in sorted(directory.glob("*.pairs")):
        blob = private_path(directory, path.name).read_bytes()
        if not blob.startswith(PAIR_HEADER) or (len(blob) - len(PAIR_HEADER)) % 51:
            raise ValueError(f"invalid spec-order pairs: {path.name}")
        rows.append(np.frombuffer(blob, np.uint8, offset=len(PAIR_HEADER)).reshape(-1, 51))
    if not rows or not sum(len(batch) for batch in rows):
        raise ValueError(f"no ordering comparisons: {directory}")
    data = np.concatenate(rows)
    if (data[:, 0] >= PHASES).any() or (data[:, 1:] >= 1 << CHANNELS).any():
        raise ValueError(f"invalid ordering features: {directory}")
    return data


def transformation_indices():
    patch = np.arange(PATCH * PATCH).reshape(PATCH, PATCH)
    return np.array(
        [np.rot90(board, turns).ravel()
         for board in (patch, np.fliplr(patch)) for turns in range(4)]
    )


def features(rows, permutation):
    patches = rows[:, 1:].reshape(-1, 2, PATCH * PATCH)
    patches = np.take_along_axis(patches, permutation[:, None, :], axis=2)
    bits = (patches[..., None] >> np.arange(CHANNELS, dtype=np.uint8)) & 1
    return bits.reshape(-1, PATCH * PATCH * CHANNELS).astype(np.float32)


def forward(rows, permutation, parameters):
    kernel, biases, heads = parameters
    phase = rows[:, 0].repeat(2)
    inputs = features(rows, permutation)
    embeddings = inputs @ kernel + biases[phase]
    active = embeddings.clip(min=0.0)
    scores = (active * heads[phase]).sum(axis=1).reshape(-1, 2)
    return scores[:, 0] - scores[:, 1], (phase, inputs, embeddings, active)


def gradients(rows, permutation, parameters):
    margins, (phase, inputs, embeddings, active) = forward(rows, permutation, parameters)
    derivative = -1 / (1 + np.exp(margins.clip(-60, 60))) / len(rows)
    derivative = np.stack((derivative, -derivative), axis=1).reshape(-1, 1)
    hidden = derivative * parameters[2][phase] * (embeddings > 0)
    bias_grad = np.zeros_like(parameters[1])
    head_grad = np.zeros_like(parameters[2])
    np.add.at(bias_grad, phase, hidden)
    np.add.at(head_grad, phase, derivative * active)
    return (inputs.T @ hidden, bias_grad, head_grad)


def evaluate(rows, transforms, parameters):
    margins = [
        forward(batch, np.tile(permutation, (len(batch), 1)), parameters)[0]
        for permutation in transforms
        for batch in np.array_split(rows, max(1, (len(rows) + 1023) // 1024))
    ]
    margins = np.concatenate(margins)
    return float(np.logaddexp(0, -margins).mean()), float((margins > 0).mean())


def train(train_rows, dev_rows, epochs, seed):
    rng = np.random.default_rng(seed)
    transforms = transformation_indices()
    parameters = [
        rng.normal(0, 0.10, (PATCH * PATCH * CHANNELS, HIDDEN)).astype(np.float32),
        np.zeros((PHASES, HIDDEN), dtype=np.float32),
        rng.normal(0, 0.15, (PHASES, HIDDEN)).astype(np.float32),
    ]
    first = [np.zeros_like(p) for p in parameters]
    second = [np.zeros_like(p) for p in parameters]
    step = 0
    best = None
    print(f"training pairs={len(train_rows):,} validation pairs={len(dev_rows):,}", flush=True)
    for epoch in range(epochs):
        indices = rng.permutation(len(train_rows))
        for offset in range(0, len(indices), 512):
            batch = train_rows[indices[offset:offset + 512]]
            permutation = transforms[rng.integers(len(transforms), size=len(batch))]
            step += 1
            for value, mean, square, gradient in zip(
                parameters, first, second, gradients(batch, permutation, parameters)
            ):
                gradient += 0.0002 * value
                mean *= 0.9
                mean += 0.1 * gradient
                square *= 0.999
                square += 0.001 * gradient * gradient
                value -= 0.002 * (mean / (1 - 0.9**step)) / ((square / (1 - 0.999**step))**0.5 + 1e-8)
        loss, accuracy = evaluate(dev_rows, transforms, parameters)
        print(f"epoch {epoch + 1:2} validation loss={loss:.4f} accuracy={accuracy:.2%}", flush=True)
        if best is None or loss < best[0]:
            best = loss, [p.copy() for p in parameters]
    return best[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("private_dir", type=Path)
    parser.add_argument("--epochs", type=int, default=8)
    parser.add_argument("--seed", type=int, default=2026)
    args = parser.parse_args()
    if args.epochs < 1:
        parser.error("--epochs must be positive")
    root = private_root(args.private_dir)
    train_path = private_path(root, "train")
    dev_path = private_path(root, "dev")
    model_path = private_path(root, "gotools-spec-order.cnn")
    train_rows = read_pairs(train_path)
    dev_rows = read_pairs(dev_path)
    parameters = train(train_rows, dev_rows, args.epochs, args.seed)
    with model_path.open("xb") as out:
        out.write(MODEL_HEADER)
        for weights in parameters:
            out.write(weights.astype("<f4").tobytes())
    print(model_path)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError) as error:
        sys.exit(str(error))
