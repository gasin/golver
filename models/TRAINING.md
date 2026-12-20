# Move-ordering experiments

For the weights shipped with golver, see [models and provenance](README.md). Training is optional. The [public benchmark](../docs/benchmarks/README.md) runs with the bundled weights.

Run from the repository root with Python 3.11 or later and NumPy. Only the residual model experiment needs PyTorch. Build the CLI once.

```sh
cargo build --release --locked -p tsumego_cli
```

## Synthetic positions

The earlier `bundled-order.cnn` used 3,072 synthetic training positions and 512 validation positions. The training pairs compare successful and failed cutoffs within the same search window. Use a fresh output path.

```sh
OPENBLAS_NUM_THREADS=1 python3 -m scripts.training.train_bundled_cnn \
  --solver target/release/tsumego_cli --output /tmp/golver-bundled-order.cnn
```

## Finite proofs

Experimental `solve --finite-proof` seeks a bounded terminal win using the proof-cost CNN. Ko and exhausted searches return `Unknown`. Benchmark with `run --finite-proof --mode value`. With `--collect-cnn`, start each placement with empty caches and pair established proof costs, omitting exhausted candidates.

Experimental `solve --shared-proof` alternates finite proofs and breadth-first expansion, handling ko and repetition on the same graph. Use `run --shared-proof --mode value`. Here `--model` changes finite ordering while history comparisons use bundled df-pn weights.

```sh
OPENBLAS_NUM_THREADS=1 python3 -m scripts.training.train_bundled_cnn --solver target/release/tsumego_cli --proof-cost --budget 4096 --output /tmp/golver-bundled-proof-cost.cnn
```

## Private training data

Follow the [GoTools preparation steps](../docs/benchmarks/GOTOOLS.md#prepare-the-data) first. Use separate owner-only output directories outside Git for `CNN_DATA_DIR`, `BOARD_CNN_DIR`, `MOVE_VALUES_DIR` and `RESIDUAL_RUN_DIR`. Set `PROBLEM_SGF` to an input for testing. Keep all derived positions, labels and experimental weights private.

### Pair comparisons

The spatial model learns from moves compared in the same df-pn search. The commands below train new weights. They do not reproduce the published model byte for byte.

```sh
python3 -m scripts.training.collect_spec_cnn "$GOTOOLS_DATA_DIR/prepared" "$CNN_DATA_DIR" \
  --solver target/release/tsumego_cli
OPENBLAS_NUM_THREADS=1 python3 -m scripts.training.train_spec_cnn "$CNN_DATA_DIR"
```

For global features, freeze splits grouping both turns and symmetric boards before collecting train and validation comparisons. Include proven differences and independent searches with matching thresholds and history. Reserve `--split test` until settings are final.

```sh
python3 -m scripts.training.collect_board_order "$GOTOOLS_DATA_DIR/prepared" "$BOARD_CNN_DIR" plan
for split in train dev; do
  python3 -m scripts.training.collect_board_order "$GOTOOLS_DATA_DIR/prepared" "$BOARD_CNN_DIR" \
    collect --split "$split" --solver target/release/tsumego_cli
done
OPENBLAS_NUM_THREADS=1 python3 -m scripts.training.train_board_order "$BOARD_CNN_DIR" --name full
target/release/tsumego_cli solve --sgf "$PROBLEM_SGF" --stats \
  --model "$BOARD_CNN_DIR/gotools-board-full.cnn" --move-budget 1000000
```

Use `--local-only` for a 5×5 control and `--cnn-raw-order` to disable hand adjustments to ordinary CNN ordering.

For result and proof-size supervision reuse the split with `collect --move-targets --split train` and `collect --move-targets --split dev`. Train spatial weights via `OPENBLAS_NUM_THREADS=1 python3 -m scripts.training.train_move_targets "$BOARD_CNN_DIR"`. To train on pairs with spatial features, run `python3 -m scripts.training.train_board_order "$BOARD_CNN_DIR" --name spatial --spatial`.

Compare exact child values to the parent optimum. For outright wins measure minimum proof tree size. Add one to the minimum provable child size on winning turns or sum of children on opposing turns. Count terminals and revisits as leaves and repeated branches separately. Keep only the value when minimality exceeds the work cap.

Label optimal moves 1 and others 0. Add $1/(2(1+\log_2 N))$ for known size $N$. Otherwise accept predictions in the corresponding interval of width 0.5.

### Scalar move values

Keep resolved child values with before and after boards, turn, resources, ban and threat use. Skip parent optima and proof sizes.

```sh
python3 -m scripts.training.collect_board_order "$GOTOOLS_DATA_DIR/prepared" "$MOVE_VALUES_DIR" plan
for split in train dev test; do
  python3 -m scripts.training.collect_board_order "$GOTOOLS_DATA_DIR/prepared" "$MOVE_VALUES_DIR" \
    collect --move-values --split "$split" --solver target/release/tsumego_cli --budget 50000
done
python3 -m scripts.training.encode_move_values "$MOVE_VALUES_DIR"
```

The compressed TSV under `scalar/` retains exact values and a final defensive score from `value-map.json`. Death scores 0, life 1. Order training ko tuples lexicographically and symmetrically around `Ko(0,0,0,0)` at 0.5. Use midpoints for new intermediate values. Defense prefers higher scores and attack lower.

Train the spatial CNN on the parent board with target $v$ for defense and $1-v$ for attack. Apply sigmoid during training, rank by descending logits at inference and save the lowest validation loss.

```sh
OPENBLAS_NUM_THREADS=1 python3 -m scripts.training.train_move_values "$MOVE_VALUES_DIR" \
  --name value4488 --epochs 60 --report-test
target/release/tsumego_cli solve --sgf "$PROBLEM_SGF" --stats \
  --model "$MOVE_VALUES_DIR/gotools-board-value4488.cnn"
```

### Residual blocks and decisive outcomes

Add two 3×3 convolutions with four hidden channels to the eight-channel spatial model as a residual block. Combine a 9×9 patch with full-board directional features to reproduce the candidate computation.

Weight decisive cross-entropy by $1+4(p-y)^2$ for mover prediction $p$ and label $y$, approaching five for confident errors. Keep ordinary cross-entropy for ko.

Train four PyTorch variants from common scalar weights, toggling residual block and penalty. Select checkpoints by ordinary validation cross-entropy. Use owner-only GoTools storage.

```sh
OPENBLAS_NUM_THREADS=1 python3 -m scripts.training.train_residual_move_values \
  "$MOVE_VALUES_DIR" "$RESIDUAL_RUN_DIR" "$MOVE_VALUES_DIR/gotools-board-value4488.cnn"
target/release/tsumego_cli solve --sgf "$PROBLEM_SGF" --stats \
  --model "$RESIDUAL_RUN_DIR/gotools-board-residualterminal.cnn"
```
