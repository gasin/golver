# Balanced pass loops on the current search engine

This branch uses 2.0.0-draft.2 by default in native and Wasm builds.
The core-only v1 comparison remains available with `--no-default-features`.
The original experiment was based on Golver main at `da77ce1`. Benchmark
tables below describe those experimental builds before integration.

## Build and check

```sh
# First build /tmp/golver-default from a separate checkout of da77ce1.
cargo build --release --locked -p tsumego_cli \
  --features tsumego_core/rho-dfpn,tsumego_core/rho-lazy,tsumego_core/rho-reuse
python3 experiments/rho/check.py
cargo test --release --locked -p tsumego_core --lib --all-features
python3 -m scripts.generation.multi_cases > /tmp/golver-multi.txt
GOLVER_MULTI_CASES=/tmp/golver-multi.txt cargo test --release --locked \
  -p tsumego_core --lib --all-features compare_multi_corpus -- --ignored --nocapture
python3 experiments/rho/compare.py experiments/rho /tmp/golver-default \
  target/release/tsumego_cli --status-only --rounds 3
```

Build a clean baseline from the named main commit for timing. Use different
binary names for CSV headers. The comparison script requires complete
answers. It runs a warmup, rotates the order, then reports work, median
solver time and median process peak RSS for each input. Use exact comparison
within a specification and `--status-only` across specifications. The latter
compares move sets and Alive, Dead or Ko for each root and move. It cannot
validate numerical ko values. Add `--value-only` to measure root search.

## Semantics and implementation

The draft compares
(μp, μk, ρ, βp, βk) and ends a balanced pass lap on its first return.
It keeps neither frozen resource vector in the main-game history. A replay
reports this ending separately from a balanced ko. The [browser](../../web/README.md) shows the ruling without extending the played line.
Raw training exports use v2 headers to distinguish the five-coordinate data.

The continuation has fresh history. Its configuration includes the board,
surviving targets, turn and ko ban. The second starting configuration follows
one pass, so only that configuration clears the ban.

- `Limit(0)` tests finite capture when neither side can pay.
- Inside that set, `Escape` tests whether the defender can force an exit
  when only the defender can pay. Exit gives rank 0. Otherwise the rank is −1.
- Outside that set, `Capture` tests finite capture when only the attacker
  can pay. Failure gives infinity. Otherwise the rank is the least positive
  k allowing a first payment before the defender's kth pass.

The signed ranks are internal. Both 0 and −1 represent δ = 0. Positive
thresholds implement δ ≤ k and are only needed to refine a finite delay.
Neither recurrence nor budget exhaustion establishes infinite delay.

The graph-free `rho` implementation remains available for small comparisons.
`rho-dfpn` shares board IDs, legal moves and terminal proofs with the main
on-demand engine. An ordinary proof is transferable to every test only
when the winning strategy requires no payment and covers paid replies.
`rho-reuse` uses implications between tests. `rho-lazy` computes only the
bounds needed by a comparison. Every displayed exact answer still needs a
closed interval.

### Optional reuse of no-escape proofs

The additional `tsumego_core/rho-safety` feature checks a sufficient
condition while proving `Limit(0)`. At an attack node a single free move
to a child with a completed no-escape certificate suffices. At a defense
node all children must be certified. Because this search omits paid
defenses, it skips this shortcut at any defense node with a ko ban.
A terminal capture or a free board proof covering paid defenses can seed
the propagation. A pending dependency never supplies a certificate.
The general rule is `PassLoop.Delta.no_escape_step` in tsumego-spec
commit `38c9574`. The ordinary escape test still handles unresolved cases.

To compare the two draft builds, first save the draft binary built above.
The comparison checks every root and move including the ko coefficients.

```sh
cp target/release/tsumego_cli /tmp/golver-draft
cargo build --release --locked -p tsumego_cli \
  --features tsumego_core/rho-safety,tsumego_core/rho-lazy,tsumego_core/rho-reuse
python3 experiments/rho/compare.py experiments/rho /tmp/golver-draft \
  target/release/tsumego_cli --rounds 3
```

### Scheduling

The auxiliary search retains a sparse memo and a single suspended frontier
per board ID in each fixed-point search. A second parent either finishes the
child or leaves a dependency for closure. Cyclic dependencies stay open until
no new proof can enter the component. Ordered moves use offsets into the
board graph. An unvisited placement need not allocate a child board.

A limited main comparison gives an auxiliary query a short probe of roughly
128 work units. If the probe yields, its unproved dependencies are cleared,
its completed certificates survive and its work stays charged. The estimate
8,192 only affects scheduling. A second visit with sufficient thresholds
runs the query to completion. Neither a yield nor a back edge is a result.
The recursive auxiliary search still has a depth guard of 512.

## Correctness checks

- All 20,736 multi-target roots on 3×2 boards compare against literal
  minimax. A separate synchronous iteration computes continuation payoffs
  without proof-number scheduling, graph sharing or the pass omission.
- On sampled 3×3 boards, including generated bans, deliberately interrupted
  queries restart on the same graph and agree with graph-free fixed points.
- The corner oracle checks capture independently of the bent-four shortcut.
  The optional pruning comparison checks 14,902 generated multi-target
  cases and 62,440 first moves. This corpus has no ko moves.
- Three adjacent-ko fixtures check 30 first moves across both starting turns.
  Under draft.1 a local set of 19 examples and 83 continuations, including the
  carpenter's square, agreed with the earlier five-coordinate implementation
  on all 383 moves and all roots.

## Draft.2 performance check

The three binaries used the same native release settings, bundled CNN,
all first moves and a 10,000,000 evaluation budget per input. Main is
`da77ce1`. Draft enables `rho-dfpn`, `rho-reuse` and `rho-lazy`. The last
build also enables `rho-safety`. The input groups overlap.

- Random 600 samples the 10,560 supported GoTools inputs without replacement
  using Python 3.12, sorted stems and seed 123.
- Heavy 306 includes every input with at least 100,000 evaluations on main.
- Outliers 15 includes the cases where draft.1 took at least twice the work
  of main. This selected group measures regressions, not typical performance.

Three workers each ran all three binaries on a given input, rotating their
order. Random and heavy inputs ran once, outliers five times with per-input
medians. Time is solver time. P95 is the nearest-rank percentile. RSS is
process peak memory. All runs completed. Both draft builds agreed exactly
at every root and first move. Across versions only move sets and outcomes
(Dead, Ko or Alive) were compared. The draft results also matched all 46
first moves and 14 roots in the draft.2 reference fixtures.

| Group | Build | Evaluations | Total s | P95 ms | Max ms | Max MiB |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Random 600 | Main | 8,300,689 | 7.887 | 47.8 | 935.5 | 21.1 |
| Random 600 | Draft | 8,465,563 | 8.179 | 50.4 | 1029.3 | 22.3 |
| Random 600 | Draft + safety | 8,448,948 | 8.590 | 48.6 | 1110.7 | 22.2 |
| Heavy 306 | Main | 95,503,028 | 94.778 | 961.9 | 3386.5 | 49.6 |
| Heavy 306 | Draft | 94,135,784 | 94.095 | 938.9 | 2822.5 | 47.0 |
| Heavy 306 | Draft + safety | 94,194,679 | 94.575 | 978.1 | 2715.4 | 47.0 |
| Outliers 15 | Main | 59,478 | 0.074 | 12.5 | 12.5 | 3.8 |
| Outliers 15 | Draft | 220,181 | 0.302 | 66.1 | 66.1 | 5.2 |
| Outliers 15 | Draft + safety | 213,783 | 0.305 | 66.2 | 66.2 | 5.2 |

The safety check reduced work on every selected outlier but left most of
the extra work in place. Its effect on total work in the heavy group was
below 0.1%. Keep it opt-in. These samples do not establish timing equivalence
or predict browser performance. No GoTools data is included.

## Historical draft.1 comparison with da77ce1

These results used the earlier order (μp, μk, βp, βk, ρ).

Private GoTools corpus, native release builds, bundled CNN and a shared
10,000,000 evaluation cap per input. Both solvers rejected the same 34
inputs above the board-size limit. Both completed every supported input
and reported the same move sets and the same classifications for every
root and all 86,748 moves. The work count adds rule, attack and board
states. No corpus data are included.

Three workers shared three CPUs. A worker ran both versions on the same
input, alternating which went first. Every input ran once. The 306 inputs
requiring at least 100,000 evaluations on main ran twice more, with order
reversed between the extra rounds. The table sums per-input medians of
`solve_ns` and reports the largest per-input median process peak RSS.
The subsets overlap. GM is the geometric mean of candidate/main work.

| Main work threshold | Inputs | Main work | Draft work | GM | Main s | Draft s | Main MiB | Draft MiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| All | 10,560 | 151,496,184 | 150,271,398 | 1.016 | 134.349 | 135.693 | 49.8 | 47.0 |
| ≥100,000 | 306 | 95,503,028 | 94,092,942 | 0.981 | 83.905 | 84.406 | 49.8 | 47.0 |
| ≥1,000,000 | 12 | 19,943,810 | 19,176,578 | 0.962 | 19.061 | 18.064 | 49.8 | 47.0 |

Time ratios by geometric mean were 1.021, 1.005 and 0.943 respectively.
The heavy subset used marginally more time in each round. The three pairs
of totals were 82.90/84.50, 86.85/87.42 and 84.22/84.59 seconds. Its 95th
percentile of per-input peak RSS increased from 18.7 to 19.7 MiB. One
input went from 37.7 to 45.6 MiB. The aggregate is close to main on this
machine, with meaningful variation by position. This measurement does
not establish statistical equivalence or predict browser performance.

Work fell on 1,597 inputs, stayed equal on 5,916 and rose on 3,047. On
15 it at least doubled. The largest factor was about 10.1, from 587 to
5,905 evaluations. The largest absolute increase was 150,434 evaluations,
from 382,861 to 533,295. Testing smaller and larger probe thresholds on
outliers found no uniformly better setting. The faster ranking on some
hard inputs coexists with a cost on simple ones.

The first four coefficients changed for 1,976 moves across 1,923 inputs.
The set of optimal moves changed on two inputs. In both cases the new set
was a strict subset of the previous tie. Changed values are a consequence
of ending a balanced pass lap before the old resource retirement phases.
Exact comparisons against earlier builds must also account for the four
inputs that main now treats as terminal before any move is displayed.

In a separate single pass over the same supported inputs, root-only work
fell from 35,769,185 to 35,274,537, total solver time from 35.58 to 34.85
seconds and maximum process peak RSS from 22.2 to 20.6 MiB. For each
binary all 10,560 exact root values, including ko coefficients from CLI
stats, matched its all-moves run.

### Investigating the changes

The two changed best-move sets were checked separately with full legal
graphs (78,610 and 229,828 configurations). The draft Python evaluator
and the native solver agreed on every first move. One former tie broke
on the fifth coordinate. In the other, two pass-loop continuations lost
their former ko component while a paid-ko continuation retained it.
All 14 public board examples and their 46 moves also matched the draft
evaluator and the graph-free native build.

Tracing work at the boundary of each auxiliary query showed that
`Escape` was the largest auxiliary cost on 14 of the 15 inputs with at
least twice the work of main. This includes the cost of nested tests.
In the 5,484 to 46,823 case, 39,480 evaluations were spent on one
unsuccessful escape search. Decreasing the probe allowance to 16 or
increasing it to 512 left that count of total evaluations unchanged.
Putting an attacking pass first or preferring a cached capture witness
also failed to give a consistent improvement on the outlier set.
The next optimization target is a cheaper certificate that the defender
cannot escape. Any such certificate must cover paid defensive replies.
