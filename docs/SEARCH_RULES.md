# Search rules and assumptions

These rules restrict moves or decide a value early. See [Search](SPEC_SEARCH.md) for ordering, revisits and value comparisons.

## What must be preserved

The [formal model](https://gasin.github.io/tsumego-spec/spec/formal-model.html) ends a board when all targets have been captured or at least one survivor is unconditionally alive. An earlier decision relying on alternating play needs a separate argument.

Let `h` denote a legal history and its state, including ko ban, resources, revisits and the sequence used to value resources. Write `L(h)` for the legal moves, `h·a` for the state after `a`, `V(h)` for the optimal value including terminal decisions, revisits and resource invalidation, and `V_S` for search under rule set `S`. Equality of established values includes all four ko components. It excludes budget exhaustion, line length and tie breaking.

| Output | Obligation |
| --- | --- |
| Whole problem | `V_S(h₀) = V(h₀)` for every initial state |
| First moves, including after trial play | Enumerate all of `L(h)`, including pass. Play each move unrestricted and require `V_S(h·a) = V(h·a)` for every established result |
| Early decision | At every first cutoff, return `V(h)`, even if the cutoff precedes revisit adjudication |

A correct root value says little about a suboptimal move. A [board decision](TERMINAL.md#board-checks) before enumeration leaves the first-move list empty, even if the specification still allows moves. Check this gap separately from incorrect or [incomplete results](SPEC_SEARCH.md#output-and-budget).

With downstream values fixed to the specification, a restriction from `M₀` to `M₁` preserves the local optimum exactly when

```text
∅ ≠ M₁(h) ⊆ M₀(h)
∃ a ∈ M₁(h), ∀ b ∈ M₀(h),
  defender: V(h·a) ≥ V(h·b)
  attacker: V(h·a) ≤ V(h·b)
```

If this and the cutoff condition hold everywhere reached, backward induction on the finite tree suffices, assuming correct legality and revisit handling. Check combined restrictions against the actual sets at each step.

## Proof status

**Assumed** means the solver relies on preservation. **Open** means there is local evidence but the full argument with history is missing. Both categories have outstanding proof obligations.

| ID | Rule | Status | Open question |
| --- | --- | --- | --- |
| D1 | [Skip defensive target dame](#defensive-dame) | Assumed | Does a preserving strategy exist after fixing each first move? |
| D2 | [Keep one attacking target dame](#attacking-dame) | Assumed | Can a fixed order change revisits or ko values? |
| D3 | [Skip defensive fills in small pockets](#small-pockets) | Assumed | Can filling an eye or taking one stone affect ko or revisits? |
| R1 | [Skip disconnected regions](#geometry) | Open | Remote play may affect board equality and pass consumption |
| K1 | [Insufficient eye potential](TERMINAL.md#eye-potential) | Assumed | Can a capture or ko in an excluded region, seki or a revisit before virtual connection save the group? |
| K2 | [One layer of two-point connections](TERMINAL.md#virtual-walls) | Open | Check revisits before connection and K1 afterwards |
| K3 | [Multiple layers](TERMINAL.md#virtual-walls) in closed regions with distinct connection points | Open | Check intermediate life, revisits and resources as well as K1 and K2 |
| K4 | [Reserve an unplayable bridge](TERMINAL.md#virtual-walls) and spare liberties in a closed region | Open | Check life and revisits before connecting, including interactions with K1 and K3 |
| L1 | [Life after virtual connection](TERMINAL.md#independent-and-shared-eyes) through a shared two-point eye | Open | Can the defender answer every attack under alternating play? |
| L2 | [Local life in a four- to six-point pocket](TERMINAL.md#local-life) | Open | Check revisits while waiting outside and competing cutoffs |
| X1 | A [four-point path](TERMINAL.md#eye-potential) with attackers on both middle points gives at most one eye | Open | Verify K1 with end plays and passes |
| X2 | [Pocket table](TERMINAL.md#pocket-table) for up to six points plus K1 outside | Open | Check board edges, false eyes and exterior ko interfering with local replies |

[Corner bent four](TERMINAL.md#corner-bent-four) short-circuits X2 only at the start of a revisit interval. Forms A, B and B′ apply to both turns and all resource stages. A previous pass may allow life by repetition. See [capture tests](VERIFICATION.md#x2-and-corner-bent-four).

### Why history matters

Black attacks the marked white stone. Only the top left two points are playable.

```sgf
(;SZ[3]PL[B]AB[ca][ab][bb][cb]AW[aa]TR[aa]XQ[aa][ba])
```

Black can capture at `ba` immediately. K1 returns death before enumerating either `ba` or pass. The CLI prints `value=Dead` with no `move` lines. If play continues under the specification, repeated passes invalidate the pass resource on move two and the ko resource on move four. After Black passes on move five, White can pass to repeat and live. The same stones can therefore have different values under different histories.

## Geometry

Let `P` be the board, `M ⊆ P` the `XQ` area, `A,D` the attacking and defending stones before play, `E = P \ (A ∪ D)` and `G ⊆ D` the surviving target representatives. Subscript `₀` means initial.

- `N(S)` contains on-board orthogonal neighbors. The boundary is `∂S = N(S) \ S`. `Reach(U,S)` floods through `U` from `S ∩ U`, including the seeds.
- Chains are maximal orthogonally connected components of one color. A defending chain meeting `G` is a target chain.
- External liberties are adjacent points in `E \ M`. For each color `S`, initial external stones are `H_S = Reach(S₀,N(E₀ \ M))`. Current external stones are `W_S = Reach(S,H_S ∪ N(E \ M))`. Both colors form the wall.
- R1 recomputes the search area as walls grow. If external empty points exist, use `M ∩ Reach(P \ ((E \ M) ∪ W_A ∪ W_D), G)`. Otherwise use `M`. First-move enumeration uses all of `M`.

A maximal component `R` of `E ∩ M` is a **dame region** if every point touches `W_A` and a single defending chain `C` touches every point with `∂R ⊆ W_A ∪ C`. All its points are dame. They are **target dame** if `C ∩ G ≠ ∅`. The same test applies at board edges. See [walls](../crates/tsumego_core/src/solver/spec_engine.rs) and [dame](../crates/tsumego_core/src/solver/spec_engine/defense_order.rs).

### Small pockets

D3 skips defensive plays in `R ∩ E` for a maximal component `R` of `P \ D` wholly in `M`, with one or two points and `∅ ≠ ∂R ⊆ C` for one target chain. A board edge may enclose the pocket. An area boundary cannot. This covers one or two empty points and the capture of a single attacker next to one empty point. We assume an optimal reply survives after other restrictions.

### Defensive dame

Let `B = S ∖ {D1}`. From the remaining moves `L_B(h)`, D1 removes defensive plays on current target dame, including moves using a ko threat. Attacking choices stay unchanged.

Assume that for each initial state the defender has a history-dependent strategy guaranteeing at least `V_B(h₀)` against every legal attack without ever playing target dame. Under this assumption the restricted value equals `V_B(h₀)` because the strategy survives and fewer defensive choices cannot improve the optimum. At intermediate histories a target dame can be the sole best move. The assumption concerns initial values only.

### Attacking dame

With one surviving representative, D2 keeps only the first target dame in row-major order from the upper left, regardless of ko resource availability. Starting without a ko ban, the banned point after a defensive capture cannot touch another attacker. Such a stone would have belonged to the captured chain and been taken too, contradicting a single-stone capture. Every target dame touches an external attacker, so D2 retains ko recaptures.

For `B = S ∖ {D2}`, assume the attacker can guarantee at most `V_B(h₀)` with that fixed order throughout play. This covers ko comparison values but makes no claim about length.

D1–D3 apply from the root in value and line modes. Trial moves and enumerated first moves use normal legality. Restrictions resume after each such move.

## Other stopping conditions

- Check capture, external liberties, survival under repeated attack, independent eyes, virtual connections and enclosed death as described in [board tests](TERMINAL.md). Repetition can decide a value or disable a resource.
- One immediate best terminal move suffices unless other outputs are required. After terminal and revisit checks, use a compatible [terminal proof](SPEC_SEARCH.md#terminal-proofs-and-caching) or a proven child. With both resources disabled on a complete graph, failure to force capture in finite play implies life.
- A single witness for defense or counterexample for attack settles a comparison. A threat-backed recapture returning to the preceding position can bound it before candidate generation. If the displayed root is still open after board checks, evaluate each legal move separately.
- [Proof-number thresholds](SPEC_SEARCH.md#proof-number-search) suspend work on the same history and comparison. Only coincident bounds establish an exact value. Empty-history entries reuse compatible bounds and compose the resource prefix for ko.
- [Finite proofs](../crates/tsumego_core/src/solver/spec_engine/finite_proof.rs) reuse successful and failed depth bounds. See [graph expansion](../crates/tsumego_core/src/solver/spec_engine/board_builder.rs).
