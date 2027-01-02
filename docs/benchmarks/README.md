# Solver benchmarks

The [public suite](../../fixtures/benchmarks/spec-v3.json) contains 21 positions. CI runs each position in three modes with a budget of ten million evaluations per run. The [v3 baseline](spec-v3-three-modes.json) records three timed runs after warm-up at `7c88136`. The [migration guide](../V3_MIGRATION.md) identifies the published reference data and board revision.

## Run benchmarks in isolation

Run **one timed solver process at a time** on an otherwise idle machine. This applies to public, championship, private, browser and ad hoc benchmarks. Finish builds, tests and other heavy jobs before timing. Wait for each problem, repetition and build to finish before starting the next, even on separate CPU cores. Exclude overlapping measurements from speed comparisons and rerun them in isolation.

For comparisons, keep the CPU allocation fixed and alternate the order of the two builds across repetitions. Report the run count and separate budget-limited results from completed solves.

On POSIX and Windows, `spec_benchmark run` rejects a second simultaneous run by the same user in the same temporary directory, including runs from other checkouts. The lock covers the whole run. Check for unrelated workloads separately. The `compare` command reads saved results without starting the solver.

## Migration comparison

Both release builds used Rust 1.94.0, the same input SGFs and the bundled CNN. The v2 column is a fresh run of the base solver at `db61fba`. Both builds completed every case. The table measures search work under each scoring rule. Machine load varied during the runs, so the timings should be measured again for a speed comparison.

| Output requested | Complete per build | v2 evaluations | v3 evaluations | Change |
| --- | ---: | ---: | ---: | ---: |
| Value | 21/21 | 110,923 | 114,650 | +3.4% |
| Value and one optimal line | 21/21 | 131,813 | 135,566 | +2.8% |
| All legal first moves | 21/21 | 327,743 | 315,092 | −3.9% |

The [v1](spec-v1-three-modes.json) and [v2](spec-v2-three-modes.json) snapshots retain their original historical results. Use the corresponding checkout to interpret earlier formats. CI compares exact values only within a single rules version.

See [wall-reply pruning](wall-dame.md) for a comparison of D4 and D5 against the same solver with both rules disabled.

## Reproduce the comparison

Run in a POSIX shell from the root of a Git checkout with Rust and Python 3.11 or later. Build from a clean checkout. Use a fresh directory for each comparison as the benchmark refuses to overwrite snapshots.

```sh
out=$(mktemp -d) &&
  revision=$(git rev-parse HEAD) &&
  cargo build --release --locked -p tsumego_cli &&
  python3 -m scripts.benchmarks.spec_benchmark run --solver-revision "$revision" --runs 1 --output "$out/candidate.json" &&
  python3 -m scripts.benchmarks.spec_benchmark compare docs/benchmarks/spec-v3-three-modes.json "$out/candidate.json"
```

The runner hashes the executable before and after measurement. With `--solver /path/to/tsumego_cli`, pass the full commit ID from **that build** as `--solver-revision`. This ID is caller-supplied. Omit it for an unknown or uncommitted build to record `solver_revision: null`. The binary hash remains available. CI supplies the commit it builds.

`checkout_revision`, `checkout_dirty` and `runner_rustc` describe the measurement environment. Older snapshots used the checkout HEAD as `solver_revision` even for external executables. Check their binary hashes before attributing results to a commit.

Compare exact values, including both ko components, and the value of each legal first move. Several moves can share the best value, so inspect changes in the representative line separately. For timing comparisons, repeat runs on the same machine with the same budget and model.

For browser measurements, keep the Chromium version and Wasm memory limit fixed. Compare completion counts and timings for positions completed by both builds.

## Golver 168

The [corner suite](../../fixtures/benchmarks/golver-168.json) uses the problem
numbers in *隅の詰碁*. White plays first in 001–120 and Black in 121–168.
Every position has a unique best placement under the reference solver.
Where A4 is playable, the booklet draws an extra white stone at B3 to
connect the outer wall. The benchmark preserves the original SGFs without
that illustration detail. This suite adds no timed solves to standard CI.

Build the release CLI and use fresh output paths under `target/`. Start with
the five positions in the first command below. They
include both turns, life, death and ko. This sample favors shorter searches.

```sh
cargo build --locked --release -p tsumego_cli
python3 -m scripts.benchmarks.spec_benchmark run --suite golver-168 --problems 30 48 104 130 140 --output target/quick.json
python3 -m scripts.benchmarks.spec_benchmark run --suite golver-168 --output target/full.json
```

For another build, repeat the same selection and use a different output path.
Use `--solver` and `--solver-revision` for an external release binary. Run one
solver at a time on the same machine. Compare like selections with
`python3 -m scripts.benchmarks.spec_benchmark compare target/quick.json target/quick-next.json --details`.

This suite defaults to one timed run per position, no warm-up, all first
moves and a budget of 1,000,000,000 evaluations per position. The default
mode checks the complete table, including pass and both ko components.
A missing move, a tie, a best pass or a changed value yields exit code 1
after saving the snapshot. Inspect `verification` before comparing speed.
Only matching rows count towards the two evaluation totals there.
The other output modes alone cannot verify opening uniqueness.

The reference comes from Golver 3.0.0 at `9b9760c` (3,283 legal first moves,
8,544,209,002 evaluations). The original solves ran concurrently, so their
wall times are excluded. Counts are descriptive and may change with search
order. The reference stores a SHA-256 digest of the compact, sorted-key JSON
array `[sgf, value, initial]` per position. The actual run snapshots include
answers. Keep them separate from the reader-facing booklet.

## Championship positions

The [詰碁王決定戦 2026 diagrams](../../fixtures/benchmarks/README.md#詰碁王決定戦-2026) are a separate, long-running suite. To measure all first moves for problems 01, 04, 06 and 07, use a release build and a fresh output path.

```sh
python3 -m scripts.benchmarks.spec_benchmark run \
  --suite tsumego-ou-2026 --problems 1 4 6 7 \
  --mode initial-values --budget 100000000 --runs 1 --output championship.json
```

Omit `--problems` to select all 12. Each sample uses a fresh process with no warm-up. The snapshot hashes the selected case IDs and SGFs. Compare the same subset and budget on both builds. Check for incomplete results before interpreting times. An `Unknown` records work up to the budget, with no solved time.

### Single-step miai in the solver

The [L3 candidate filter](../TERMINAL.md#miai-for-life) skips liberties that can neither join another chain nor close a new eye. The solver also stops when too few candidates or independent eyes remain. In isolated runs against the previous implementation without these optimizations, both builds agreed on all 45 first-move values and the evaluation counts. Each pair used the same CPU, a budget of 100 million and the bundled CNN. The order alternated across repetitions.

| Problem | Runs per build | Evaluations | Median before | Median after |
| --- | ---: | ---: | ---: | ---: |
| 01 | 4 | 19,325,071 | 21.59 s | 18.71 s |
| 06 | 2 | 8,551,003 | 11.74 s | 11.40 s |

The following experiments used the optimized L3 solver as their baseline. Neither extension is enabled.

### Two successive miai connections

An experiment after [L3](../TERMINAL.md#miai-for-life) tried connecting the marked chain A to B and B to C. Each pair needed two shared playable liberties, with four distinct points across the pairs. Requiring C to have outside air or two sealed eyes gave zero extra hits in 19,131,414 calls across the four cases below. A second version also accepted two eyes formed by joining A, B and C, provided all four combinations worked.

| Problem | Additional hits with the second version | L3 evaluations | Extended evaluations |
| --- | ---: | ---: | ---: |
| 01 | 36,090 | 19,325,071 | 19,292,635 |
| 06 | 4,433 | 8,551,003 | 8,278,707 |
| 04 | 941 | 5,000,000 (limit) | 5,000,000 (limit) |
| 07 | 3,546 | 5,000,000 (limit) | 5,000,000 (limit) |

Hits count successful checks, including repeated calls on the same layout. The two completed cases used the 100 million budget and agreed on all 45 first moves. Together they saved 1.09% of evaluations. On 01, generated moves increased from 9,722,804 to 10,006,964 despite the extra hits. The limited runs give no estimate of work saved to completion. The solver retains the single-step L3 check.

### Counting eyes after virtual connections

A separate experiment joined chains to the marked chain in layers. Each link reserved two unused shared liberties. The solver then checked the combined boundary once without placing stones. A room needed a spare vacancy or both points of one pair. In a room containing a reserved point, all interior attackers also had to touch the joined stones. Greedy reservations recovered eight of twelve samples from the previous experiment. Choosing an alternative partner in one position recovered a ninth.

| Problem | Additional hits | L3 evaluations | Virtual connections | L3 seconds | Trial seconds |
| --- | ---: | ---: | ---: | ---: | ---: |
| 01 | 38,743 | 19,325,071 | 17,171,208 | 19.20 | 18.92 |
| 06 | 5,609 | 8,551,003 | 10,114,674 | 12.29 | 13.28 |
| 04 | 818 | 5,000,000 (limit) | 5,000,000 (limit) | 6.52 | 6.59 |
| 07 | 5,814 | 5,000,000 (limit) | 5,000,000 (limit) | 7.83 | 9.05 |

Each build ran once per problem in isolation on CPU 2. A separate instrumented run counted hits. Problems 01 and 06 agreed on all 45 first moves. Total evaluations fell 2.12% while time rose 2.24%. Timing is indicative only. On 06, generated moves rose from 4,650,310 to 5,336,857. An earlier terminal can change the work search performs elsewhere.

Stopping after the first two reservations increased evaluations by 3.61% on 01 and 13.24% on 06. A separate pair of isolated runs took 32.27 seconds for L3 and 36.03 seconds with this limit. Both experimental variants remain outside the default solver.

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

For search changes match input SHA-256, specification commit, budget and CNN settings. Compare ko using both exact fractions.

- Exit 1 signals changed established values or first moves, lost values or incomplete previously complete output. Line, invalidation and terminal reason changes appear separately.
- Exit 2 signals incompatible rules versions, budgets, inputs, modes or CNN settings. Compare time and memory under identical conditions and run counts.
- For specification changes record `run --spec-revision <commit>`, compare semantics on identical inputs and save the new baseline with the revision. Version the suite when changing inputs.

Compare timing and RSS separately for cases complete on both versions, unresolved on both, or established but missing detail on both. Check changed cases individually. Use suite RSS if older snapshots lack per-case data.

[CI](../../.github/workflows/checks.yml) runs one timed repetition after warm-up and saves the JSON for that commit. For local timing, omit `--runs 1` to use three timed repetitions.

All three evaluation counters spend the same budget. A [short auxiliary probe](../../crates/tsumego_core/src/solver/spec_engine/rho/reach.rs) uses that budget to decide when to yield. Saving repeated-attack checks can therefore change which branch runs next, even when every board verdict agrees.

Compare `board_states` for expansion and `rule_states` for repeated work at similar expansion counts. Sum counters across problems. Missing historical metrics remain unmeasured. With identical counts profile lookups and allocation costs.

## Optional private suites

The public tests and benchmarks run without GoTools. For private measurements, see [input selection and terms](../../fixtures/benchmarks/README.md#gotools) and the [local benchmark guide](GOTOOLS.md). Only publish aggregate measurements.
