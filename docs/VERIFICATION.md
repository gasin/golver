# Verification and measurement

## Tests

```sh
cargo fmt --all -- --check
cargo test --workspace --release --locked
python3 -m unittest discover -s scripts -t . -p 'test_*.py'
cargo build --release --locked -p tsumego_cli
bash web/build-browser.sh target/release/tsumego_cli
```

The [browser build](../web/README.md) checks three modes against known results for 22 public examples. Supply the native CLI to compare first moves and lines with Wasm. After building, run `node web/bench-static-fixtures.mjs 5` to time all first moves in Wasm.

See [tsumego-spec](https://gasin.github.io/tsumego-spec/introduction.html) for the model and scope of formal proofs.

## Changing move restrictions or early decisions

Record the ID, conditions, dependencies, preserved values and [proof status](SEARCH_RULES.md#proof-status). A proof needs a link and explicit coverage of histories and outputs. Tests alone leave the obligation open.

Hold board, turn, trial sequence, other rules and budget fixed. Compare whole values and each legal move including pass separately. Distinguish early termination preventing enumeration, mismatches and unresolved values. Supply reproduction steps and the violated condition for counterexamples.

The [K2 and K3 tests](../crates/tsumego_core/src/solver/spec_engine/closed_dame/tests.rs) prohibit reusing points within or across layers. For shared intermediate chains and three-layer examples, play reserved connections against every defense including pass until capture or insufficient eye potential against actual walls. Earlier revisit history is excluded.

Run `cargo test --release --locked -p tsumego_core --lib suicide_bridge -- --nocapture` for K4. Check priority for two chains over one and immediate connection against every reply. Exclude defensive captures at the bridge and conflicting spare liberties.

Enumerate empty, attacking and defending points in 3×3 and 4×3 corners bounded on the right and bottom by attacking walls. Try each legal defending chain as target. Among death decisions check K4 reservations, K1 virtual merges and capturable exterior attackers. Leave one point vacant at a time and verify surrounding reachability, regional liberty sets, exclusion of target dame and agreement with chain-by-chain merging.

- Test actual capture from both turns against every legal defense including pass. Disable early cutoffs, pruning and proof tables.
- As for X2, allow unlimited immediate defensive ko recaptures. Attack cannot pass and can take a nontarget only once while connecting to a friendly chain.
- If inconclusive, start with empty history and no ban at each of three resource stages. Apply revisit rules. While threats remain, restrict attack to capture of the target, wall contact or pass. Require actual capture within 26 plies in this test.

For L2 run `cargo test --release --locked -p tsumego_core --lib live_pocket -- --nocapture`. Check legal single-chain enclosures up to six points at center, edge and corner using real captures. Check table lookup, conflicting death shapes and excluded nonadjacent attackers. In the five-point example, waiting answers both attacks even where playing first loses. Outside sequences and arbitrary histories remain untested.

For X2 run `cargo test --release --locked -p tsumego_core --lib pocket_oracle -- --nocapture`. Compare all 307 shapes against center recursion with and without dame. For every orientation at center, edge and corner, check actual capture from both turns with zero to two simple outside dame and the attack limits above. Exterior false eyes with ko may need further analysis.

`x2_bent_four` selects only A, B and B′ among all orientations of four- and five-point corner L shapes with vacancies. Test both turns and all three stages without shortcuts, restrictions or proof tables. While threats remain allow only attacking passes and target captures. Require capture within 32 plies against all replies in this test alone. Also check life by answering a preceding attacking pass with pass.

`x2_uses_the_same_exterior_eye_test_as_smaller_pockets` varies exterior false-eye connectivity around a fixed four-point pocket. Check whether removing an attacker creates an eye. This leaves arbitrary histories and bans open.

## Checking all first moves

Compare [df-pn](SPEC_SEARCH.md#proof-number-search) in value, line, all-move and split browser searches against value-only solves with each move fixed and history retained. Match all four ko components. On exhaustion, check that reported moves are unique and match completed results.

The browser build simulates memory exhaustion in a direct ko before and after trial passes and recapture. Compare Wasm branches split by first move and by reply against shared search.

Resuming a branch alone costs no evaluations. Report elapsed time, expanded positions and registered layouts too. At equal Wasm limits measure first notification, completion and linear memory separately.

## Native benchmarks

Build the release CLI. Run [spec-v1](../fixtures/benchmarks/spec-v1.json) in three modes with ten million evaluations each, one warm-up and three timed runs. Save the candidate separately.

```sh
cargo build --release --locked -p tsumego_cli
python3 -m scripts.benchmarks.spec_benchmark run --output /tmp/golver-candidate.json
python3 -m scripts.benchmarks.spec_benchmark compare docs/benchmarks/spec-v1-three-modes.json /tmp/golver-candidate.json
```

Add `--details` to compare individual cases. Use `run --no-cnn` for old snapshots with CNN disabled.

Choose `--mode value`, `value-line` or `initial-values`. Default `all` matches CI. Use `--mode value --breadth-first` for breadth-first expansion. See [entry points](SPEC_SEARCH.md#entry-points).

| Metric | What it counts |
| --- | --- |
| `rule_states` | History-aware checks across root, line and first moves, plus finite proof queries requiring fresh work beyond cached proofs or bounds |
| `attack_states` | Simulated attack-only checks during terminal evaluation |
| `board_states` | Expanded positions distinguished by stones, survivors, turn and ban |
| `evaluations` | Sum of the three preceding counters |
| `generated_moves` | Legal candidates including pass, discarded moves and regeneration. Cached reads add nothing |
| `board_layouts` | Registered stone and survivor sets, even before expansion. Zero without a graph |
| `median_ms` | Median solve time per position and mode excluding input, model loading, setup and formatting |
| `peak_rss_kib` | Linux process `VmHWM` per case and maximum across the suite |

For search changes match input SHA-256, specification commit, budget and CNN settings. Compare ko using all four exact fractions.

- Exit 1 signals changed established values or first moves, lost values or incomplete previously complete output. Line, invalidation and terminal reason changes appear separately.
- Exit 2 signals incompatible budgets, inputs, modes or CNN settings. Compare time and memory under identical conditions and run counts.
- For specification changes record `run --spec-revision <commit>`, compare semantics on identical inputs and save the new baseline with the revision. Version the suite when changing inputs.

Compare timing and RSS separately for cases complete on both versions, unresolved on both, or established but missing detail on both. Check changed cases individually. Use suite RSS if older snapshots lack per-case data.

[CI](../.github/workflows/checks.yml) times one public run and retains the comparison and commit-specific JSON. See [baseline](benchmarks/README.md).

Compare `board_states` for expansion and `rule_states` for repeated work or finite proofs at similar expansion counts. Sum counters across problems. Missing historical metrics remain unmeasured. With identical counts profile lookups and allocation costs.

### CNN models

CLI and Wasm use the spatial model trained on GoTools pairs for at least four ordinary moves. Configure `--no-cnn`, `--model <file>` or `--cnn-min-candidates`. Snapshots record weight SHA-256 and activation settings.

The earlier `models/bundled-order.cnn` used NumPy on successful and failed cutoffs in identical windows across 3,072 synthetic training and 512 validation positions. Current training pairs moves resolved in the same df-pn comparison. Run `OPENBLAS_NUM_THREADS=1 python3 -m scripts.training.train_bundled_cnn --solver target/release/tsumego_cli --output /tmp/golver-bundled-order.cnn`.

Experimental `solve --finite-proof` seeks a bounded terminal win using the proof-cost CNN. Ko and exhausted searches return `Unknown`. Benchmark with `run --finite-proof --mode value`. With `--collect-cnn`, start each placement with empty caches and pair established proof costs, omitting exhausted candidates.

Experimental `solve --shared-proof` alternates finite proofs and breadth-first expansion, handling ko and repetition on the same graph. Use `run --shared-proof --mode value`. Here `--model` changes finite ordering while history comparisons use bundled df-pn weights.

```sh
OPENBLAS_NUM_THREADS=1 python3 -m scripts.training.train_bundled_cnn --solver target/release/tsumego_cli --proof-cost --budget 4096 --output /tmp/golver-bundled-proof-cost.cnn
```

Store local GoTools collections and experimental weights in an owner-only directory outside Git.

The CLI prefers `gotools-default-order.cnn` in the working directory when present. Force `--bundled-cnn` or choose `--model` explicitly. Match older baselines with `--model models/bundled-order.cnn`. See [weights and provenance](../models/README.md).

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

For result and proof-size supervision reuse the split with `collect --move-targets --split train` and `collect --move-targets --split dev`. Train spatial weights via `OPENBLAS_NUM_THREADS=1 python3 -m scripts.training.train_move_targets "$BOARD_CNN_DIR"`. For pair labels use `python3 -m scripts.training.train_board_order --spatial`.

Compare exact child values to the parent optimum. For outright wins measure minimum proof tree size. Add one to the minimum provable child size on winning turns or sum of children on opposing turns. Count terminals and revisits as leaves and repeated branches separately. Keep only the value when minimality exceeds the work cap.

Label optimal moves 1 and others 0. Add $1/(2(1+\log_2 N))$ for known size $N$. Otherwise accept predictions in the corresponding interval of width 0.5.

#### Scalar move values

Keep resolved child values with before and after boards, turn, resources, ban and threat use. Skip parent optima and proof sizes.

```sh
for split in train dev test; do
  python3 -m scripts.training.collect_board_order "$GOTOOLS_DATA_DIR/prepared" "$MOVE_VALUES_DIR" \
    collect --move-values --split "$split" --solver target/release/tsumego_cli --budget 50000
done
python3 -m scripts.training.encode_move_values "$MOVE_VALUES_DIR"
```

Put the planned split in `$MOVE_VALUES_DIR`. The compressed TSV under `scalar/` retains exact values and a final defensive score from `value-map.json`. Death scores 0, life 1. Order training ko tuples lexicographically and symmetrically around `Ko(0,0,0,0)` at 0.5. Use midpoints for new intermediate values. Defense prefers higher scores and attack lower.

Train the spatial CNN on the parent board with target $v$ for defense and $1-v$ for attack. Apply sigmoid during training, rank by descending logits at inference and save the lowest validation loss.

```sh
OPENBLAS_NUM_THREADS=1 python3 -m scripts.training.train_move_values "$MOVE_VALUES_DIR" \
  --name value4488 --epochs 60 --report-test
target/release/tsumego_cli solve --sgf "$PROBLEM_SGF" --stats \
  --model "$MOVE_VALUES_DIR/gotools-board-value4488.cnn"
```

#### Residual blocks and decisive outcomes

Add two 3×3 convolutions with four hidden channels to the eight-channel spatial model as a residual block. Combine a 9×9 patch with full-board directional features to reproduce the candidate computation.

Weight decisive cross-entropy by $1+4(p-y)^2$ for mover prediction $p$ and label $y$, approaching five for confident errors. Keep ordinary cross-entropy for ko.

Train four PyTorch variants from common scalar weights, toggling residual block and penalty. Select checkpoints by ordinary validation cross-entropy. Use owner-only GoTools storage.

```sh
OPENBLAS_NUM_THREADS=1 python3 -m scripts.training.train_residual_move_values \
  "$MOVE_VALUES_DIR" "$RESIDUAL_RUN_DIR" "$MOVE_VALUES_DIR/gotools-board-value4488.cnn"
target/release/tsumego_cli solve --sgf "$PROBLEM_SGF" --stats \
  --model "$RESIDUAL_RUN_DIR/gotools-board-residualterminal.cnn"
```

### Local GoTools measurements

Keep the official archive outside Git in an owner-only directory. For high budgets supply frozen IDs and SGF SHA-256 values via `--gotools-suite`. Otherwise measure 512 fixed positions with targets of at least five stones from both turns. Oversize boards yield `Unsupported` and unfinished values `Unknown`. See [selection and terms](../fixtures/benchmarks/README.md#gotools).

```sh
# Skip conversion if already done.
python3 -m scripts.benchmarks.gotools_prepare --min-target-stones 5
python3 -m scripts.benchmarks.spec_benchmark run --gotools "$GOTOOLS_DATA_DIR" \
  --gotools-suite "$GOTOOLS_DATA_DIR/runs/gotools-hard-v1-1m.json" \
  --mode value --budget 1000000 --runs 1 --output "$GOTOOLS_DATA_DIR/gotools-candidate-1m.json"
python3 -m scripts.benchmarks.spec_benchmark run --gotools "$GOTOOLS_DATA_DIR" \
  --gotools-suite "$GOTOOLS_DATA_DIR/runs/gotools-hard-v1-10m.json" \
  --mode value --budget 10000000 --runs 1 --output "$GOTOOLS_DATA_DIR/gotools-candidate-10m.json"
```

Use `compare` against a local snapshot. Keep originals, converted SGFs, individual results and experimental models outside Git. Enable [guards](../scripts/gotools_private.py) with `git config core.hooksPath .githooks`. See [distributed weights](../models/README.md).

For the earlier 512-position baseline omit `--gotools-suite` and use `--budget 100000`.

### First-move timing with speed-v2

Freeze 20 positions per tier, ten per starting role. Baseline intervals start at 10 ms, 100 ms and 1 s and end below 100 ms, 1 s and 10 s respectively. Keep `speed-v2-hard` for at least 10 s and `speed-v2-unresolved` for incomplete output at 100 million evaluations. Retain the older 20 for regressions.

Check completion counts and exact moves including ko first. Only aggregate matching complete cases. Take geometric means of candidate-to-baseline median time ratios by tier and overall. Negative changes indicate speedups. Sum evaluations, candidates and layouts and take maximum RSS. Exclude interrupted runs from gains.

Use private storage, identical inputs and logical CPU, fresh processes and no extra warm-up. Switch `suite` for separate groups and choose fresh output names.

```sh
suite=speed-v2
dir="$GOTOOLS_DATA_DIR/benchmarks/speed-v2"
out="$GOTOOLS_DATA_DIR/runs/gotools-$suite-$(date +%Y%m%d-%H%M%S).json"
taskset -c "${BENCH_CPU:-4}" python3 -m scripts.benchmarks.spec_benchmark run \
  --gotools "$GOTOOLS_DATA_DIR" --gotools-suite "$dir/gotools-$suite.json" \
  --mode initial-values --budget 100000000 --runs 2 --output "$out"
python3 -m scripts.benchmarks.spec_benchmark compare "$dir/gotools-$suite-baseline-3316bf0.json" "$out" --details
```

Run the older 20-case regression as follows.

```sh
taskset -c "${BENCH_CPU:-4}" python3 -m scripts.benchmarks.spec_benchmark run --gotools "$GOTOOLS_DATA_DIR" \
  --gotools-suite "$GOTOOLS_DATA_DIR/benchmarks/speed-v1/gotools-speed-v1.json" \
  --mode initial-values --budget 100000000 --runs 1 \
  --output "$GOTOOLS_DATA_DIR/runs/gotools-speed20-candidate.json"
python3 -m scripts.benchmarks.spec_benchmark compare \
  "$GOTOOLS_DATA_DIR/runs/gotools-speed20-baseline-4cb09c0.json" \
  "$GOTOOLS_DATA_DIR/runs/gotools-speed20-candidate.json"
```
