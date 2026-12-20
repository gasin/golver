# Solver benchmarks

The [public suite](../../fixtures/benchmarks/spec-v1.json) contains 21 positions. CI runs each position in three modes with a budget of ten million evaluations per run. The [baseline](spec-v1-three-modes.json) records results from commit `89eda88` with the bundled model and a release build.

| Output requested | Complete positions | Total evaluations |
| --- | ---: | ---: |
| Value | 21/21 | 433,724 |
| Value and one optimal line | 21/21 | 435,081 |
| All legal first moves | 21/21 | 639,877 |

## Reproduce the comparison

Run from the repository root with Rust and Python 3 installed.

```sh
cargo build --release --locked -p tsumego_cli
python3 -m scripts.benchmarks.spec_benchmark run --runs 1 --output /tmp/golver-candidate.json
python3 -m scripts.benchmarks.spec_benchmark compare docs/benchmarks/spec-v1-three-modes.json /tmp/golver-candidate.json
```

Compare exact values, including all four ko components, and the value of each legal first move. Several moves can share the best value, so inspect changes in the representative line separately. For timing comparisons, repeat runs on the same machine with the same budget and model.

For browser measurements, keep the Chromium version and Wasm memory limit fixed. Compare completion counts and timings for positions completed by both builds.

## Optional private suites

The public checks run without GoTools data. The private suites include 60 positions across three difficulty levels for first-move timing, 24 positions for value comparisons, 12 difficult positions and 512 positions with both starting players. See [input selection and terms](../../fixtures/benchmarks/README.md#gotools) and [local measurement instructions](../VERIFICATION.md#local-gotools-measurements). Keep the inputs and individual results outside Git. Run both builds locally when using private positions.
