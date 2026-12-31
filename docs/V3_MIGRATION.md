# Golver 3.0.0 draft migration

The product and rules both report `3.0.0-draft.1`. This build starts from golver
`db61fbadf6b598b75d58fa8c888db9e4b884cfe6`. The [manifest](../fixtures/benchmarks/spec-v3.json)
pins [tsumego-spec 3e9873c](https://github.com/gasin/tsumego-spec/tree/3e9873c192d1bd34614c218c70a73138ee41ac60)
for the board diagrams and shared v2 rules. The v3 scoring expectations come
from the migration plan's independent Python calculation in
[draft14.json](../fixtures/benchmarks/draft14.json). Upstream v3 sign-off is pending.

## What changes

The defender maximizes and the attacker minimizes **Dead < Ko < Alive**.
Compare ko by the exact pair **(U, μk)**. U = μp + ρ/2 is the effective pass
balance. A finite positive pass-loop ruling contributes (δa + δd)/4 once.
Equal pairs tie. The first revisit, capture rules, ko payments and the
auxiliary life and death decisions are unchanged. The [search description](SPEC_SEARCH.md#repetition)
covers the thresholds and the evidence required for each shortcut.

| Position | Optimal first moves | Root value |
| --- | --- | --- |
| KO-005 | D9 and D8 | `Ko(0,1/2)` |
| KO-006 and KO-007 | Pass only | `Ko(3/4,0)` |
| KO-008 | A7 only | `Ko(5/4,0)` |

In KO-005, pass twice to see the delays 1 and 2. With μp = −1/2, the
pass scores `Ko(1/4,0)`. Undo both passes to see White's two better moves.
The UI derives ρ from a terminal ruling. The value alone cannot identify
the path or its individual delays.

## Compatibility

- Rust exposes `Value::Ko([Rat; 2])`. The CLI prints `Ko(5/4,0)`. Wasm returns
  `"ko":["5/4","0"]` for that result. The fields are `effective_pass` and `mu_k`.
  Keep fractions reduced with positive denominators and integer strings for whole numbers.
- Recompute values, first moves and variations from the SGF and full history.
  KO-006 after `aa` evaluates to `Ko(1,1/2)`. Converting the old optimal
  line would give `Ko(5/4,0)` because the best continuation changed.
- Require matching `spec_version` even if every result is Alive or Dead.
  Saved positions in `golver.saved-sgf.v1` and shared links using `#v1=` still work.
  Reload existing tabs for the workers and Wasm under `/v3/`.
- Regenerate [training labels](../models/TRAINING.md) with the new headers.
  The bundled CNN only orders moves. Its inputs and weights are unchanged.

## Practice collections

The [input-by-input comparison](v3-collections.csv) lists stable IDs, display
numbers, first moves and shortest stored practice lines in SGF coordinates.
An empty v3 number means the old ID opens the solver. The original SGFs
remain in each collection's `retired.json`. Existing shared lines are replayed
from their original setup. Use stable IDs for links because numbering changed.

| Collection | Original | v3 practice | Alive | Dead | Ko | Analysis only | Shorter / longer retained lines |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 4×4 | 187 | 183 | 100 | 38 | 45 | 4 | 2 / 0 |
| 5×4 | 1,287 | 1,215 | 261 | 646 | 308 | 72 | 9 / 8 |

[Screening revision 2](GENERATION.md) requires at least three consecutive
unique decisions by the starting player along the longest forced run of
optimal replies. Other optimal replies can end sooner. This restores 1,045
life and death problems excluded by the previous three-ply filter. Of the
1,398 retained problems, 212 require exactly three unique decisions.
The CSV records the length of this run in `v3_forced_decisions`. The
historical `kept_on_v2_rescreen` column uses the earlier screening rule.

Four openings lost uniqueness, four problems had no qualifying mistake and
ten allowed a choice too early. One position was replaceable and 57 had
solutions contained in other retained lines. All eight positions whose best
opening set changed moved to analysis. No searches remained unresolved.

The `rescreen` command read the base revision's
`collections/<id>/puzzles.json` and `run.json`, with 50 million evaluations
for screening and 100 million for verification. Each `run-v2.json` preserves
the original generation record. The new `run.json` covers only those
existing entries. No new shapes were enumerated.

## Verification

The [standard checks](VERIFICATION.md) include the workspace, script tests and
a separate multi-target pruning comparison. The latter matched on 1,458
roots and 7,337 first moves. Use the [Web build tools](../web/README.md)
and check out the exact board revision above at `../tsumego-spec`.

```sh
cargo test --release --locked -p tsumego_fixtures --test v3_regression native_reference_lines_and_rulings
cargo build --release --locked -p tsumego_cli
python3 experiments/rho/check.py
node --test web/browser/*.test.mjs web/practice/*.test.mjs
bash web/build-browser.sh --wasm-only
node web/practice/build.mjs --plans corner4
node web/practice/build.mjs --plans corner5x4
node web/practice/build.mjs --check-openings
node web/practice/build.mjs --check-replies
bash web/build-browser.sh target/release/tsumego_cli
node web/check-spec.mjs ../tsumego-spec
```

The independent reference calculation reproduced the checked-in 14 cases.
Native and Wasm agreed with all 14 roots and 46 first moves. Both replayed
each reference line and checked the value at every ply, the terminal reason,
the first occurrence of the repeated position and the pass-loop ruling. The site has
22 initial positions and four continuations. Keep the benchmark and Web
CHOSEI-001 separate because the white stones and playing areas differ.

To rerun the pre-selection corpus, unpack the migration plan, then run

```sh
export GOLVER_V3_PLAN=/path/to/gr-v3-plan
python3 -B "$GOLVER_V3_PLAN/reference-check.py" ../tsumego-spec target/draft14.json
cmp target/draft14.json fixtures/benchmarks/draft14.json
cargo test --release --locked -p tsumego_fixtures --test v3_regression -- --ignored --nocapture
```

Both configurations matched all expected root values, optimal sets and
20,250 legal first moves across 1,505 inputs at eight million evaluations
each. These include four prefixes and two terminal roots. The 1,505-case
corpus contains experimental regression values. The independent reference
covers the 14 upstream cases.

| Auxiliary search | Rule states | Attack states | Board states | Search seconds | Peak KiB | Unresolved |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Default | 41,561,746 | 81,735,400 | 15,219,578 | 190.048 | 20,284 | 0 |
| Eager | 41,650,640 | 81,397,611 | 15,145,624 | 182.385 | 19,508 | 0 |

For the eager control remove only `rho-lazy` from the core default features
in a separate checkout. Keep `rho-dfpn`, `rho-reuse` and `wall-dame-areas`.
The timings are single runs under concurrent load. See the separate
[public benchmark](benchmarks/README.md) for v2 and v3 work counts.
The solver no longer assumes a delay bound from the number of cached
positions. These tests give empirical coverage. The [proof inventory](SEARCH_RULES.md#proof-status)
describes outstanding limits.

### Cache and pass-loop timing follow-up

We repeated the comparison after removing redundant fraction reduction
on integer cache shifts. All three builds matched all 1,505 inputs and
20,250 first moves. With lazy ruling enabled, every input retained its
original rule, attack and board state counts.

| Cache shift | Pass-loop evaluation | Evaluations | Sum of per-input medians (s) |
| --- | --- | ---: | ---: |
| Full reduction (`997416a`) | Lazy | 138,516,724 | 84.05 |
| Integer shift | Lazy | 138,516,724 | 80.10 |
| Integer shift | Eager | 138,193,875 | 80.39 |

Each release build ran three times, one build at a time. Four pinned
workers split the corpus by input index modulo four. Each worker timed
`continue_after` separately for each input. These sums measure search time
across workers. Wall time and the earlier single-run timings use different
measurement conditions.

Eager evaluation reduced work on 448 inputs, increased it on 674 and
left 383 unchanged. To check sensitivity to the input set, we also ran
[the CLI comparison](../experiments/rho/compare.py) on one pinned CPU
with all initial values, one warm-up and six timed rounds per input,
alternating build order. Both builds used integer shifts. All values matched.

| Inputs | Lazy evaluations | Eager evaluations | Lazy sum of medians (ms) | Eager sum of medians (ms) |
| --- | ---: | ---: | ---: | ---: |
| 21 public benchmark cases | 315,092 | 351,065 | 330.06 | 392.42 |
| 3 adjacent ko diagrams with both turns | 14,943 | 13,389 | 26.85 | 21.88 |
| 30 corners (first and every 50th thereafter in corpus order) | 3,236,866 | 3,286,725 | 1,862.56 | 1,937.22 |

Timing varied across runs and the advantage changed with the inputs.
The default retains `rho-lazy`.

## Before release

1. Pin the published v3 revision in the manifest and CI. Verify the upstream
   field names, boards, reference values, lines and rulings. Investigate
   differences before updating expectations. Replace the draft reference in
   the [native test](../crates/tsumego_fixtures/tests/v3_regression.rs) and remove
   the draft fallback in the [Wasm check](../web/check-spec.mjs).
2. Set the product and rules versions independently, regenerate versioned
   inputs and reply tables, regenerate the benchmark from a clean build and
   repeat the checks above. Review the collection changes before tagging.
3. Follow the [Pages procedure](../web/README.md#release) separately.
   Record the previous deployment before publishing.

## Deployment checks

1. Reload open tabs. Confirm the expected product and rules versions in
   the solver and check that the browser loads JS, workers and Wasm from
   `/v3/`. Repeat the following checks in Japanese and English.
2. Open a saved SGF and a shared `#v1=` link with moves. Verify the board,
   turn and history. If the page and solver versions differ, expect a
   reload prompt. Reload and confirm that the same link works.
3. Pass twice in [KO-005](https://golver.pages.dev/solver/?example=mannen).
   Expand the result. Expect `(0.25, 0)`, pass balance −0.5 and resistance
   1.5. Undo once to resume play, then undo again to restore D9 and D8
   as optimal moves. Two passes in [bent four](https://golver.pages.dev/solver/?example=bent)
   should give Dead.
4. Play a problem in each collection (183 in 4×4 and 1,215 in 5×4).
   Check that retired links such as [this 4×4 problem](https://golver.pages.dev/practice/corner4/#corner4-e884-bd-W)
   and [this 5×4 problem](https://golver.pages.dev/practice/corner5x4/#corner5x4-d8882-bd-W)
   open their original diagrams in the solver.

If any check fails, restore the previous Pages deployment as a unit,
including JS, Wasm, examples and practice tables.
