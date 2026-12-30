# Solver benchmarks

The [public suite](../../fixtures/benchmarks/spec-v2.json) contains 21 positions. CI runs each position in three modes with a budget of ten million evaluations per run. The [baseline](spec-v2-three-modes.json) records results from commit `1fb6bdf` with the bundled model and a release build. It is a historical reference, so the current version may visit fewer or more positions.

| Output requested | Complete positions | Total evaluations |
| --- | ---: | ---: |
| Value | 21/21 | 121,742 |
| Value and one optimal line | 21/21 | 168,086 |
| All legal first moves | 21/21 | 371,198 |

The [v1 snapshot](spec-v1-three-modes.json) remains available for historical comparisons. The input diagrams are unchanged. Compare v2 runs against the v2 baseline. The baseline predates the final specification revision.

See [wall-reply pruning](wall-dame.md) for a comparison of D4 and D5 against the same solver with both rules disabled.

## Reproduce the comparison

Run in a POSIX shell from the root of a Git checkout with Rust and Python 3.11 or later. Build from a clean checkout. Use a fresh directory for each comparison as the benchmark refuses to overwrite snapshots.

```sh
out=$(mktemp -d) &&
  revision=$(git rev-parse HEAD) &&
  cargo build --release --locked -p tsumego_cli &&
  python3 -m scripts.benchmarks.spec_benchmark run --solver-revision "$revision" --runs 1 --output "$out/candidate.json" &&
  python3 -m scripts.benchmarks.spec_benchmark compare docs/benchmarks/spec-v2-three-modes.json "$out/candidate.json"
```

The runner hashes the executable before and after measurement. With `--solver /path/to/tsumego_cli`, pass the full commit ID from **that build** as `--solver-revision`. This ID is caller-supplied. Omit it for an unknown or uncommitted build to record `solver_revision: null`. The binary hash remains available. CI supplies the commit it builds.

`checkout_revision`, `checkout_dirty` and `runner_rustc` describe the measurement environment. Older snapshots used the checkout HEAD as `solver_revision` even for external executables. Check their binary hashes before attributing results to a commit.

Compare exact values, including all five ko components, and the value of each legal first move. Several moves can share the best value, so inspect changes in the representative line separately. For timing comparisons, repeat runs on the same machine with the same budget and model.

For browser measurements, keep the Chromium version and Wasm memory limit fixed. Compare completion counts and timings for positions completed by both builds.

## Metrics

Add `--details` to compare individual cases. Use `run --no-cnn` for old snapshots with CNN disabled.

Choose `--mode value`, `value-line` or `initial-values`. Default `all` matches CI. See [entry points](../SPEC_SEARCH.md#entry-points).

| Metric | What it counts |
| --- | --- |
| `rule_states` | History-aware checks across root, line and first moves. |
| `attack_states` | One per iteration of the [repeated-attack test](../TERMINAL.md#survival-under-repeated-attack). Merged markers share a chain check |
| `board_states` | Expanded positions distinguished by stones, survivors, turn and ban |
| `evaluations` | Sum of the three preceding counters |
| `generated_moves` | Legal candidates including pass, discarded moves and regeneration. Cached reads add nothing |
| `board_layouts` | Registered stone and survivor sets, even before expansion. Zero without a graph |
| `median_ms` | Median solve time per position and mode excluding input, model loading, setup and formatting |
| `peak_rss_kib` | Linux process `VmHWM` per case and maximum across the suite |

For search changes match input SHA-256, specification commit, budget and CNN settings. Compare ko using all five exact fractions.

- Exit 1 signals changed established values or first moves, lost values or incomplete previously complete output. Line, invalidation and terminal reason changes appear separately.
- Exit 2 signals incompatible budgets, inputs, modes or CNN settings. Compare time and memory under identical conditions and run counts.
- For specification changes record `run --spec-revision <commit>`, compare semantics on identical inputs and save the new baseline with the revision. Version the suite when changing inputs.

Compare timing and RSS separately for cases complete on both versions, unresolved on both, or established but missing detail on both. Check changed cases individually. Use suite RSS if older snapshots lack per-case data.

[CI](../../.github/workflows/checks.yml) runs one timed repetition after warm-up and saves the JSON for that commit. For local timing, omit `--runs 1` to use three timed repetitions.

All three evaluation counters spend the same budget. A [short auxiliary probe](../../crates/tsumego_core/src/solver/spec_engine/rho/reach.rs) uses that budget to decide when to yield. Saving repeated-attack checks can therefore change which branch runs next, even when every board verdict agrees.

Compare `board_states` for expansion and `rule_states` for repeated work at similar expansion counts. Sum counters across problems. Missing historical metrics remain unmeasured. With identical counts profile lookups and allocation costs.

## Optional private suites

The public tests and benchmarks run without GoTools. For private measurements, see [input selection and terms](../../fixtures/benchmarks/README.md#gotools) and the [local benchmark guide](GOTOOLS.md). Only publish aggregate measurements.
