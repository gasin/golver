# Training move-ordering models

The [shipped model](README.md) uses spatial features and pair comparisons (v3). Training is optional. The [public benchmark](../docs/benchmarks/README.md) uses the bundled weights. To train without external data, start with [synthetic positions](#synthetic-positions).

Run from the repository root with Python 3.11 or later and NumPy. Only the residual model experiment needs PyTorch. Build the CLI once.

```sh
cargo build --release --locked -p tsumego_cli
```

## Spatial pair model (v3)

These steps use the architecture of `spatial-pair-v3.cnn` to train new weights. The [trainer](../scripts/training/train_board_order.py) initializes its local filters, biases and output weights from `bundled-order.cnn` and starts the spatial context weights at zero. Keep that file in `models/` when training. The output can differ from the shipped file.

### Private training data

Follow the [GoTools preparation steps](../docs/benchmarks/GOTOOLS.md#prepare-the-data). Set `BOARD_CNN_DIR` to a fresh, owner-only directory outside Git and `PROBLEM_SGF` to a test input. Keep derived positions, labels and experimental weights private.

### Collect pairs and train

Group both turns and symmetric boards into the same split before collecting comparisons. Reserve the test split until settings are final. The solver compares moves during df-pn search. Use `--spatial` to preserve their locations.

```sh
python3 -m scripts.training.collect_board_order "$GOTOOLS_DATA_DIR/prepared" "$BOARD_CNN_DIR" plan
for split in train dev; do
  python3 -m scripts.training.collect_board_order "$GOTOOLS_DATA_DIR/prepared" "$BOARD_CNN_DIR" \
    collect --split "$split" --solver target/release/tsumego_cli
done
OPENBLAS_NUM_THREADS=1 python3 -m scripts.training.train_board_order "$BOARD_CNN_DIR" --name spatial --spatial
target/release/tsumego_cli solve --sgf "$PROBLEM_SGF" --stats \
  --model "$BOARD_CNN_DIR/gotools-board-spatial.cnn" --move-budget 1000000
```

## Synthetic positions

Train a proof-cost model without an external database. The script generates 3,072 training positions and 512 validation positions by default. With `--proof-cost` the script calls `tsumego_cli collect-proof-costs`. At an open root, each placement retained by the [search rules](../docs/SEARCH_RULES.md#order-of-application) gets a fresh breadth-first search with the same budget and no CNN. Stop at the first finite proof. Skip passes and placements without such a proof. The collector does not adjudicate revisits. Prefer wins over losses and lower evaluation counts between wins. Skip ties and pairs of losses. The cost is the number of evaluations used by this search.

```sh
out=$(mktemp -d) &&
  OPENBLAS_NUM_THREADS=1 python3 -m scripts.training.train_bundled_cnn \
    --solver target/release/tsumego_cli --proof-cost --budget 4096 \
    --output "$out/synthetic.cnn" &&
  target/release/tsumego_cli solve --sgf fixtures/sgf/cases/one_move_capture/problem.sgf \
    --model "$out/synthetic.cnn"
```

The example should print `Dead`. The synthetic v1 weights used to initialize v3 came from an earlier cutoff collector. Without `--proof-cost`, `--collect-cnn` samples cutoffs during the same on-demand search used for solving. These pairs can differ from earlier collections.

## Other experiments

For experiments using [private data](#private-training-data), choose fresh owner-only directories outside Git for `MOVE_VALUES_DIR` and `RESIDUAL_RUN_DIR`.

### Comparing architectures

Reuse the [v3 comparison data](#collect-pairs-and-train). Run `python3 -m scripts.training.train_board_order "$BOARD_CNN_DIR" --name full` for pooled board features (v2) or replace `--name full` with `--name local --local-only` for a 5×5 local model (v1). Use `--cnn-raw-order` with a custom CLI model to disable hand adjustments to ordinary CNN ordering.

### Move values and proof sizes

For result and proof-size supervision reuse the split with `collect --move-targets --split train` and `collect --move-targets --split dev`. Train spatial weights via `OPENBLAS_NUM_THREADS=1 python3 -m scripts.training.train_move_targets "$BOARD_CNN_DIR"`.

Compare exact child values to the parent optimum. For outright wins measure minimum proof tree size. Add one to the minimum provable child size on winning turns or sum of children on opposing turns. Count terminals and revisits as leaves and repeated branches separately. Keep only the value when minimality exceeds the work cap.

Label optimal moves 1 and others 0. Add $\frac{1}{2(1+\log_2 N)}$ for known size $N$. Otherwise accept predictions in the corresponding interval of width 0.5.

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

Regenerate the raw and encoded labels from SGFs for v3. Collectors and readers check v3 data headers independently of the network format. The bundled CNN only orders moves.

The compressed TSV under `scalar/` retains exact values and a final defensive score from `value-map.json`. Death scores 0, life 1. Order training ko tuples lexicographically and symmetrically around `Ko(0,0)` at 0.5. Use midpoints for new intermediate values. Defense prefers higher scores and attack lower.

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
