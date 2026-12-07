#!/usr/bin/env python3
"""Fine-tune a spatial move ranker with optional residual and terminal losses."""

import argparse
import copy
import json
import math
import os
from pathlib import Path
from runpy import run_path

import numpy as np
import torch
from torch import nn
from torch.nn import functional as F

from gotools_private import private_path, private_root

VALUES = run_path(str(Path(__file__).with_name("train-move-values.py")))
CNN = VALUES["CNN"]
CHANNELS, HIDDEN, PHASES = (VALUES[k] for k in ("CHANNELS", "HIDDEN", "PHASES"))
BOTTLENECK = 4
HEADER = b"golver-private-gotools\nspec-residual-order-cnn-v4\n"


def dataset(directory, split):
    widths, heights, packed, moves, phase, targets, weights, groups = VALUES["value_rows"](directory, split)
    patches = np.empty((len(moves), 81), dtype=np.uint8)
    fields = np.empty((len(moves), 25, 4, CHANNELS), dtype=np.float32)
    mask = np.empty((len(moves), 25), dtype=np.bool_)
    channels = np.arange(CHANNELS, dtype=np.uint8)
    offsets = np.arange(81, dtype=np.int32).reshape(1, -1)
    center = np.arange(81).reshape(9, 9)[2:7, 2:7].ravel()
    for ids in CNN["shape_groups"](widths * 129 + heights):
        w, h = int(widths[ids[0]]), int(heights[ids[0]])
        size = w * h
        kernel = CNN["spatial_kernel"](w, h).reshape(size * 4, size)
        boards, inverse = np.unique(packed[ids], axis=0, return_inverse=True)
        planes = np.unpackbits(boards.reshape(-1, CHANNELS, 16), axis=2, bitorder="little")[:, :, :size]
        planes = np.ascontiguousarray(planes.transpose(2, 0, 1), dtype=np.float32)
        context = np.einsum("xy,ybc->xbc", kernel, planes, optimize=True)
        context = context.reshape(size, 4, len(boards), CHANNELS).transpose(2, 0, 1, 3)
        planes = planes.astype(np.uint8)
        board_bits = (planes << channels).sum(axis=2, dtype=np.uint8).T
        x = moves[ids, None] % w + offsets % 9 - 4
        y = moves[ids, None] // w + offsets // 9 - 4
        valid = (x >= 0) & (x < w) & (y >= 0) & (y < h)
        q = (y * w + x).clip(0, size - 1)
        patches[ids] = board_bits[inverse[:, None], q] * valid
        mask[ids] = valid[:, center]
        for start in range(0, len(ids), 2048):
            batch = slice(start, start + 2048)
            fields[ids[batch]] = context[inverse[batch, None], q[batch, :][:, center]]
    return patches, fields, mask, phase, targets, weights, groups


class Ranker(nn.Module):
    def __init__(self, initial, residual):
        super().__init__()
        self.local = nn.Conv2d(CHANNELS, HIDDEN, 5, bias=False)
        self.spatial = nn.Conv2d(4 * CHANNELS, HIDDEN, 1, bias=False)
        self.phase_bias = nn.Parameter(torch.from_numpy(initial[1].copy()))
        self.head = nn.Parameter(torch.from_numpy(initial[2].copy()))
        with torch.no_grad():
            self.local.weight.copy_(torch.from_numpy(initial[0].reshape(5, 5, CHANNELS, HIDDEN))
                                    .permute(3, 2, 0, 1))
            self.spatial.weight.copy_(torch.from_numpy(initial[3].T[:, :, None, None]))
        self.residual = None
        if residual:
            self.residual = nn.Sequential(nn.Conv2d(HIDDEN, BOTTLENECK, 3),
                                          nn.ReLU(), nn.Conv2d(BOTTLENECK, HIDDEN, 3))
            nn.init.zeros_(self.residual[2].weight)
            nn.init.zeros_(self.residual[2].bias)

    def forward(self, patch, context, mask, phase):
        hidden = (self.local(patch) + self.spatial(context)
                  + self.phase_bias[phase, :, None, None]).relu()
        center = hidden[:, :, hidden.shape[2] // 2, hidden.shape[3] // 2]
        if self.residual is not None:
            intermediate = self.residual[1](self.residual[0](hidden * mask)) * mask[:, :, 1:4, 1:4]
            center = (center + self.residual[2](intermediate)[:, :, 0, 0]).relu()
        return (center * self.head[phase]).sum(dim=1)

    def export(self, path):
        with torch.no_grad(), path.open("xb") as out:
            out.write(HEADER if self.residual is not None else CNN["SPATIAL_HEADER"])
            weights = [self.local.weight.permute(2, 3, 1, 0), self.phase_bias, self.head,
                       self.spatial.weight[:, :, 0, 0].T]
            if self.residual is not None:
                for convolution in (self.residual[0], self.residual[2]):
                    weights.extend([convolution.weight.permute(2, 3, 1, 0), convolution.bias])
            for weight in weights:
                out.write(weight.numpy().astype("<f4").tobytes())


TRANSFORMS = {size: CNN["transforms"](size) for size in (2, 5, 9)}
LOCAL_CENTER = np.arange(81).reshape(9, 9)[2:7, 2:7].ravel()


def batch(data, ids, symmetries, residual):
    patches, fields, mask, phase, *_ = data
    local = TRANSFORMS[9][symmetries]
    if residual:
        point = TRANSFORMS[5][symmetries]
        mask = torch.from_numpy(mask[ids[:, None], point].reshape(-1, 1, 5, 5))
        patch_width, field_width = 9, 5
    else:
        local = local[:, LOCAL_CENTER]
        point = 12
        mask = None
        patch_width, field_width = 5, 1
    patch = patches[ids[:, None], local]
    patch = ((patch[..., None] >> np.arange(CHANNELS, dtype=np.uint8)) & 1).astype(np.float32)
    field = fields[ids[:, None, None], np.reshape(point, (-1, field_width**2, 1)),
                   TRANSFORMS[2][symmetries, None, :]]
    patch = torch.from_numpy(patch.reshape(-1, patch_width, patch_width, CHANNELS)).permute(0, 3, 1, 2)
    field = torch.from_numpy(field.reshape(-1, field_width, field_width, 4 * CHANNELS)).permute(0, 3, 1, 2)
    return patch, field, mask, torch.from_numpy(phase[ids])


def move_loss(scores, targets, terminal_penalty):
    loss = F.binary_cross_entropy_with_logits(scores, targets, reduction="none")
    terminal = (targets == 0) | (targets == 1)
    return loss * (1 + terminal_penalty * terminal * (scores.sigmoid() - targets).square())


@torch.no_grad()
def measure(model, data):
    scores = []
    for start in range(0, len(data[0]), 1024):
        ids = np.arange(start, min(start + 1024, len(data[0])))
        scores.append(model(*batch(data, ids, np.zeros(len(ids), dtype=np.int64),
                                   model.residual is not None)).numpy())
    scores = np.concatenate(scores)
    targets = data[-3]
    result = VALUES["metrics"](scores, targets, data[-1])
    endpoint = (targets == 0) | (targets == 1)
    error = np.abs(VALUES["logistic"](scores[endpoint]) - targets[endpoint])
    result.update(terminal_moves=int(endpoint.sum()),
                  terminal_opposite=float((error > .5).mean()),
                  terminal_severe=float((error >= .75).mean()))
    return result


def train(model, train_data, dev, penalty, args):
    rng = np.random.default_rng(args.seed)
    optim = torch.optim.Adam(model.parameters(), lr=args.learning_rate)
    residual = model.residual is not None
    initial = measure(model, dev)
    print(json.dumps({"initial_dev": initial}), flush=True)
    best = None
    best_key = math.inf
    for epoch in range(1, args.epochs + 1):
        for ids in np.array_split(rng.permutation(len(train_data[0])),
                                  math.ceil(len(train_data[0]) / 512)):
            optim.zero_grad()
            scores = model(*batch(train_data, ids, rng.integers(8, size=len(ids)), residual))
            targets, weights = (torch.from_numpy(column[ids]) for column in train_data[-3:-1])
            objective = (move_loss(scores, targets, penalty) * weights).sum() / weights.sum()
            objective.backward()
            optim.step()
        result = measure(model, dev)
        print(json.dumps({"epoch": epoch, "dev": result}), flush=True)
        if result["loss"] < best_key:
            best_key = result["loss"]
            best = copy.deepcopy(model.state_dict()), epoch
    state, epoch = best
    model.load_state_dict(state)
    return epoch


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="private move-value directory containing scalar/")
    parser.add_argument("output", type=Path, help="private output directory")
    parser.add_argument("initial", type=Path, help="private pre-trained spatial scalar model")
    parser.add_argument("--epochs", type=int, default=12)
    parser.add_argument("--seed", type=int, default=2026)
    parser.add_argument("--learning-rate", type=float, default=.0005)
    parser.add_argument("--terminal-penalty", type=float, default=4.)
    parser.add_argument("--threads", type=int, default=2)
    args = parser.parse_args()
    if min(args.epochs, args.threads) < 1 or not all(
        math.isfinite(value) and value > 0
        for value in (args.learning_rate, args.terminal_penalty)
    ):
        parser.error("positive training settings required")
    os.umask(0o077)
    torch.set_num_threads(args.threads)
    torch.set_num_interop_threads(1)
    output = private_root(args.output)
    scalar = private_path(private_root(args.directory), "scalar")
    source = private_path(private_root(args.initial.parent), args.initial.name).read_bytes()
    payload = source.removeprefix(CNN["SPATIAL_HEADER"])
    if not source.startswith(CNN["SPATIAL_HEADER"]) or (
        len(payload) != 4 * HIDDEN * (25 * CHANNELS + 2 * PHASES + 4 * CHANNELS)
    ):
        raise ValueError("expected a spatial v3 initial model")
    initial = np.split(np.frombuffer(payload, dtype="<f4").copy(), np.cumsum([
        25 * CHANNELS * HIDDEN, PHASES * HIDDEN, PHASES * HIDDEN]))
    initial = [weights.reshape(-1, HIDDEN) for weights in initial]
    models = [("shallow", False, 0.), ("shallowterminal", False, args.terminal_penalty),
              ("residual", True, 0.), ("residualterminal", True, args.terminal_penalty)]
    train_data, dev, test = (dataset(scalar, split) for split in ("train", "dev", "test"))
    baseline = Ranker(initial, False)
    print(json.dumps({"baseline_dev": measure(baseline, dev), "baseline_test": measure(baseline, test)}),
          flush=True)
    for name, residual, penalty in models:
        path = private_path(output, f"gotools-board-{name}.cnn")
        if path.exists():
            raise FileExistsError(path)
        torch.manual_seed(args.seed)
        model = Ranker(initial, residual)
        print(json.dumps({"model": name, "terminal_penalty": penalty}), flush=True)
        epoch = train(model, train_data, dev, penalty, args)
        model.export(path)
        print(json.dumps({"model": name, "epoch": epoch,
                          "dev": measure(model, dev), "test": measure(model, test)}), flush=True)


if __name__ == "__main__":
    main()
