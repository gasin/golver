# Search algorithm

The SGF supplies an explicit playing area (`XQ`). The defender owns the targets and maximizes the value. The attacker minimizes it. Death ranks below ko, and ko below life. [tsumego-spec](https://gasin.github.io/tsumego-spec/introduction.html) defines revisits and ko. See [rules and assumptions](SEARCH_RULES.md) for the status of shortcuts and [data structures](SEARCH_DATA.md) for storage.

## Entry points

[Game::solve](../crates/tsumego_core/src/solver/tsumego_spec.rs) checks the root board first. Choose one `OutputMode` per call.

| Mode | Request | Search |
| --- | --- | --- |
| `Value` | CLI default or Axum | Expand positions as comparisons require them. The CLI also supports `--breadth-first` |
| `ValueLine` | `--show-value-line` | Establish the value, then reconstruct one optimal line with history |
| `InitialValues` | `--show-initial-values` or browser | Compare every legal move on a shared graph and take the optimum |

Dynamic value and line searches propagate terminal proofs separately with and without ko threats. With the CNN enabled they also try [finite proofs](../crates/tsumego_core/src/solver/spec_engine/finite_proof.rs) on the same graph and budget. Order by predicted proof cost and double the depth after trying both sides. A root proof settles the value.

Since the last local expansion or start, count generation requests for expanded but unclosed positions. When these exceed fresh expansions, [expand locally](../crates/tsumego_core/src/solver/spec_engine/board_builder/closed_region.rs) up to known irreversible transitions and closed positions, record strongly connected component exits and resume the comparison.

### All first moves and memory limits

[Shared search](../crates/tsumego_core/src/solver/spec_engine/initial_values.rs) skips local batch expansion. Try moves with more on-board neighbors on the trimmed board first, ignoring occupancy. Keep generation order on ties and pass last. Report progress in completion order and return the original order. Reuse boards and proofs. A winning sibling reply supplies only a coordinate. Recheck legality and value. Evaluate moves outside the reduced area separately.

The browser and CLI share the bundled model and first-move order. The CLI supports `--model`. Build a separate proof table excluding threat moves if threats are already disabled at the displayed root. After trial play, translate earlier positions in the interval to graph IDs and carry resource totals and previously occupied points forward. Even on interruption, reject proofs conflicting with history.

On browser memory exhaustion, keep established moves and evaluate remaining moves in fresh Workers. A second split can evaluate individual replies. Replay from the original problem and run df-pn per branch. Stop when the side to move has its best possible outcome. The UI time limit covers all attempts. Display established results as they arrive and mark ko optimal only after comparing every move.

Both shared and split searches first test a win for the previous player. After an attack, one reply reaching at least ko rules out death. Proving death requires every reply. Try the opposite boundary next, then refine ko on the expanded graph.

### Proof-number search

[Depth-first proof-number search](../crates/tsumego_core/src/solver/spec_engine/dfpn.rs) asks whether defense can reach or exceed a threshold, with either inclusive or strict comparison. After testing life and death, defense tries to attain the upper bound. Failure lowers it. On attack, test whether defense can exceed the lower bound. Success raises it. Only matching bounds establish a value.

For `n` candidates and zero-based rank `i`, start an unexplored child at proof number 1 and disproof number `1 + i × n`. For the player to move take the minimum unresolved child disproof number and the sum of child proof numbers respectively. Explore the minimum. Switch at `s + 1` for runner-up `s`. After rejecting a move, allow `2s + 1` for defense proving life, attack proving death and either side comparing ko. Respect parent limits. When the leading move loses outright, reset an unexplored new leader's disproof number to 1.

Resume suspended branches at the same comparison and history. With multiple candidates, recheck previously acquired proofs. Across a history reset, match position and both resource flags. Otherwise check repetition and ancestor ranks. This check never expands an unexplored child.

## Board and history checks

Trim to stones, playable points and their on-board neighbors, up to 128 points. A board comprises stones and surviving representatives, one per initial target chain. A captured target stays gone if a stone returns. Position adds turn and ko ban. State adds resource flags, current revisit interval and resource valuation from the beginning.

[Move generation](../crates/tsumego_core/src/solver/spec_engine/move_generation.rs) uses the [reduced area and dame rules](SEARCH_RULES.md#geometry), allowing paths through capturable stones. Use original `XQ` for liberties, capture, trial play and displayed first moves. `MA` is a mark. A move needs a liberty after capture. Passing always switches turns and clears the ban. Immediate recapture consumes one active ko threat. Extending the external wall resets the interval.

1. [Check the board](../crates/tsumego_core/src/solver/spec_engine/board_terminal.rs). Losing every target means death. One survivor immune even to consecutive attacks means life. Check external liberties and simulated liberty-filling captures of targets and other defending chains. During generation also recognize complete capture, external liberties and independent eyes. The shortcuts below use alternating play.
2. For a new position, continue play. For a repeat, compare the cycle since the previous identical position, including turn and ban. Resource flags remain constant within an interval. Apply the first matching row.

| Cycle | Decision |
| --- | --- |
| Nonzero pass or ko-threat balance | First nonzero balance in that order gives life if positive, death if negative |
| A threat was spent | Ko. Compare rational long-run pass and threat means, then their first-order corrections, lexicographically |
| No pass | Life |
| Pass resource active | Freeze the periodic pass valuation, disable passes as a resource and continue |
| Ko resource active | Freeze threat valuation, disable threats and continue |
| Both disabled | Life |

[Resource invalidation](../crates/tsumego_core/src/solver/spec_engine/history.rs) clears revisit history without advancing play. Keep the position and accrued valuation. Passes remain legal with zero balance change when disabled. Pass-only cycles follow the same table.

After defense, two separate regions bounded only by one target chain and board edges suffice if all their empty points touch the chain. Each region retains a liberty while the chain stands and one move cannot fill both. Regions may contain attackers.

For L1, two adjacent empty points enclosed by two defending chains, each touching both points, can share an eye if the region touches at most one board edge. Virtually connect at one point and test life. After an invasion, defense can connect at the other point and capture. This relies on alternating replies.

### Local life

L2 uses a connected four- to six-point pocket of empties and attackers entirely in the area, bounded by a single actual target chain and board edges. Every point must touch that chain. Defense can pass after outside play. The build table requires at least two empty points and a defensive extension after every legal internal attack. After captures, removing the extension must split the pocket or leave one smaller qualifying pocket. Each component retains an empty point. Replies connect directly and require no threat.

```text
───────  board edge
○ ○ ● ● ○
○ ・ ● ○ ○
○ ○ ・ ○ ○
○ ○ ○ ○ ○
```

White is the target. After Black fills one vacancy, White captures four at the other. The remaining path can split into two eyes. Use the [pocket key](#pocket-table) regardless of outside liberties. A miss leaves other checks available. See [L1 and L2 obligations](SEARCH_RULES.md#proof-status).

## Enclosed targets

### Eye potential

[Enclosed death](../crates/tsumego_core/src/solver/spec_engine/closed_dame.rs) assumes K1 at the **first cutoff**. The test ignores turn, ko ban and resources. [Later histories can differ](SEARCH_RULES.md#why-history-matters). A potential eye can stay empty while the target connects to all its on-board neighbors. Include reachable capturable stones as future empty points. A false eye fails if connection requires filling it.

Use [geometry notation](SEARCH_RULES.md#geometry) and `Comp(U)` for connected components. With no survivors the caller declares death. Otherwise take the first surviving point `g` in row-major order. Require `G ⊆ T` and `L ⊆ M`.

```text
T = Reach(D, {g})                 target chain
L = E ∩ N(T)                      liberties
W = Reach(A, H_A ∪ N(E \ M))     attacking wall
I = A \ W                         other attackers
U = P ∖ (T ∪ W)
Q₀(C) = { p ∈ C ∖ N(W) | N({p}) ⊆ Reach((T ∪ C) ∖ {p}, T) }
J = ⋃ { C ∈ Comp(U) | C ⊆ M ∧ Q₀(C) = ∅ }
L′ = L ∖ J
S = ⋃ { C ∈ Comp(D ∖ T) | L′ ⊆ N(C) }    if L′ ≠ ∅, else ∅
V = T ∪ S                                  if S ⊆ M, else T
Lᵥ = E ∩ N(V)
```

Ignore closed eyeless regions only when comparing shared liberties. Keep all liberties in open or potentially eyed regions. Include a sharing chain once, without iterating, and retain its own liberties. Dame generation stays unchanged.

```text
F = { C ∈ Comp(P ∖ (V ∪ W)) | C ∩ N(V) ≠ ∅ }
B(C) = N(C) ∖ (C ∪ V)
K = { C ∈ F | B(C) = ∅ }                  internal pockets
R = ⋃ { C | C ∈ F ∖ K }                   exterior
Q = { p ∈ R ∖ N(W) | N({p}) ⊆ Reach((V ∪ R) ∖ {p}, V) }
```

Combine internal shapes and exterior eye potential only under all these conditions.

```text
∅ ≠ Lᵥ ⊆ M
V ∩ H_D = ∅
|K| ≤ 1
∀ C ∈ F, C ⊆ M
∀ C ∈ K, C ∩ D = ∅ ∧ AtMostOneEye(C, C ∩ I)
∀ C ∈ F ∖ K, C ∩ I ≠ ∅ ⇒ C ∩ Q = ∅
```

With one pocket require `Q = ∅` for death. With none require no nonadjacent pair in `Q`. An exterior containing removable attackers must remain eyeless after removal. The area condition excludes routes to external defenders since they touch an external liberty. If decomposition fails, revert to actual `T` and test the closed reachable exterior with no pocket. Neither moves nor shared board data change.

`AtMostOneEye(C,J)` accepts X2 or the following shapes, where `J` denotes attackers inside and `d` counts internal neighbors.

| Shape | Condition |
| --- | --- |
| One or two points | Always |
| Three points | Attacker at degree two |
| Four-cycle | Except exactly two opposite attackers |
| Four-point path | Exactly both middle points occupied by attackers |
| Degree sequence 1,1,1,3 | Attacker at the junction with at least two empty neighbors |

### Virtual walls

Use actual `T`, attacking wall `W₀`, `U₀ = Reach(T ∪ (M ∖ W₀), T)` and reservations `S₀ = ∅`. Closed means `N(Uᵢ) ⊆ M ∪ T ∪ Wᵢ`. Temporarily extend the wall for eye testing only.

**K4** runs once before paired connections in initially closed regions. Consider `p ∈ E ∩ M ∩ U₀ ∩ N(W₀)` surrounded on board by attackers. Prefer points touching multiple distinct non-wall chains, then single chains, in index order. Require an unreserved point and all adjacent non-wall chains still unassigned. In order of smallest touching stone index, reserve one distinct spare liberty per chain from unused `E ∩ M ∩ U₀` excluding `p`, lowest index first. Roll back the entire attempt on failure without backtracking. On success reserve `p`, add the chains, then update the wall, reservations and reachability before K2. Playing at `p` first would be suicide for defense. Filling a spare allows attack to connect at `p`.

**K2 and K3** scan remaining reachable attacking chains by index. Reserve the first two unused empty points touching both chain and current wall in `Uᵢ ∩ M`, skipping chains without a pair. For added chains `Jᵢ` and points `Lᵢ` update

```text
Wᵢ₊₁ = Wᵢ ∪ Jᵢ
Sᵢ₊₁ = Sᵢ ∪ Lᵢ
Uᵢ₊₁ = Reach(Uᵢ ∖ Jᵢ, T)
```

Repeat until no addition. Each addition consumes at least two points. Test for insufficient nonadjacent eyes. Originally open regions allow only one layer and require closure, insufficient eyes and all of the following for `R₁ = U₁ ∖ T`.

```text
U₁ = U₀ ∖ J₀
L₀ ⊆ R₁ ⊆ N(T)
|R₁ ∩ E ∩ N(W₁)| ≥ 2
```

Answer an invaded pair at its partner, prioritize K4 responses, otherwise connect any outstanding pair. Reservations never overlap and connections depend on earlier layers only. This local argument leaves [history and K1 open](SEARCH_RULES.md#proof-status).

### Pocket table

X2 accepts listed pockets up to six points including attackers, excluding pockets touching opposite edges. Apply the same exterior test `Q`. [Build-time enumeration](../crates/tsumego_core/build.rs) groups connected shapes by translation, numbers points in row-major order and keys rows by internal adjacency. Bit `i` of a `u64` records the attacker mask `i`. Use central-board contact `d(p) < 4` and require success both with and without outside dame. Beyond the direct shapes this adds 18 shapes and 78 configurations up to symmetry, or 517 oriented configurations.

1. Defense moves first. Every vacancy must touch the target. Remove each defensive play from the pocket. Skip empty remainders and reject splits. Remove captured attackers and require the attack test for every reply. Also require it on the same pocket after filling outside dame.
2. With one vacancy, attack succeeds without outside dame. With dame, test defense with dame on the same pocket. Otherwise require a play leaving a liberty and passing the next defense test.

Defensive moves shrink the pocket and attacks reduce vacancies. Aggregating passes and outside fills, applying the central table at edges where defense may fail to connect, and preserving history remain open. See [oracle tests](../crates/tsumego_core/src/solver/spec_engine/closed_dame/pocket_oracle.rs).

### Corner bent four

After revisit handling, with empty interval history and no ban, these five-point corner forms and their symmetries give optimal death for either turn and any resource stage. Keep all first moves. The shortcut does not mark a terminal board. All targets share one enclosing chain. The L lies entirely inside the area, stops short of other corners and leaves no external target liberties or other playable vacancies.

```text
A           B         B′
● ● ● ・ ○   ● ● ・ ○   ・ ● ・ ○
・ ○ ○ ○ ○   ● ○ ○ ○   ● ○ ○ ○
○ ○ ○ ○ ○   ・ ○ ○ ○   ・ ○ ○ ○
            ○ ○ ○ ○   ○ ○ ○ ○
```

Black attacks. Filling an end lets Black capture at the other. The vacant corner in B′ is suicidal for White. Black can wait for threats to expire. In `bent-001` Black passing yields death, `ab` ko and `da` life.

## Comparisons and ordering

Check compatible proofs and immediate terminal wins before hints or CNN scoring. A threat-backed recapture that permits another back to the previous position in this interval bounds the value after terminal and repetition checks. Defense recapturing first gives an upper bound, attack a lower bound. Skip registration if that settles the comparison.

Use row-major ties by default. Test category 1 first, then 11, then attacking eye fills in 7. Otherwise use the highest applicable priority.

1. Winning terminal moves, then revisits with a final value. Resource invalidation continues in normal order.
2. Previous best comparison move for the same position and resource flags, including cutoff hints.
3. Capture of some targets.
4. Captures without creating a ko ban.
5. A winning reply against a sibling, rechecked here. With CNN enabled skip this promotion for an immediately capturable attacking chain.
6. Ordinary moves. Score groups of at least four by descending CNN score when enabled. Promote attacking connections and pressure on target liberties. Penalize self-atari and ko, charging ko captures only once. Promote defensive liberty gains. Adjust by reply history.
7. Attacking fills surrounded by one friendly nonexternal chain, or legal defensive dame.
8. Isolated defensive plays with one liberty.
9. Defensive moves from 4–7 disconnected from external stones with a sole playable liberty and immediate capture without a threat.
10. Pass.
11. Plays forming chains of three or more with one liberty.

Defensive ko captures and threat recaptures outside 1–3 stay ordinary. A refuting reply at B can promote playing B first within unvisited moves of the same class 1–6. Leave suspended branches and displayed move order unchanged. Noncapturing, nonterminal attacking replies may use [deferred registration](SEARCH_DATA.md#deferred-registration).

[Reply scores](../crates/tsumego_core/src/solver/spec_engine/reply_history.rs) key on side, previous point including pass and reply point. Skip missing predecessors and pass replies. Reward a favorable comparison after new expansion. Penalize outright loss only. Subtract `s / 8` rounded toward zero from score `s`, then add or subtract 128. Stably sort ordinary rank `i` by increasing `256i − s` using generation-time scores across suspensions. Share hints across histories, always recomputing values.

- [CNN](../crates/tsumego_core/src/solver/spec_engine/cnn_order.rs) options include pooling into nine regions or preserving positions with four directional scans and local 5×5 features. The bundled network scores empty area points including banned points. See [training](VERIFICATION.md#cnn-models).
- [Similar positions](../crates/tsumego_core/src/solver/spec_engine/similar_order.rs) supply winning ordinary moves for CNN all-move search. Use `--no-similar-order` or `--similar-order` where supported. Match turn, ban, survivors and flags with one or two changed intersections. Three disjoint partitions each have 4,096 slots retaining the newest match. Verify full differences and prefer closest then newest. Rank remaining moves lazily.
- [--eye-order](../crates/tsumego_core/src/solver/spec_engine/eye_order.rs) scores potential eyes after ordinary moves across the original board, including external empties and board edges. Reward enclosure by connected or connectable defenders. Penalize distance from the target and adjacent or diagonal attackers. Exclude points touching the attacking wall. Take each component's maximum and weight the second best of the top two more heavily. Defense maximizes, attack minimizes.
- [--threat-order](../crates/tsumego_core/src/solver/spec_engine/move_generation.rs) temporarily gives the opponent another turn with the current ban cleared. Prioritize legal ordinary plays blocking complete capture, external liberties or two independent regions.

## Terminal proofs and caching

A finite terminal proof needs one witness on the winner's turn and all legal replies on the opponent's. Store separate proofs by threat availability. After board and repetition checks reject a proof if the interval contains a lower rank for the same winner. Ranks strictly decrease along proof paths. Include newly discovered proofs and check child repetition before using a child proof unless terminal or irreversible. On a complete graph with both resources disabled, defense lives if attack cannot force finite death.

Cache board tests by stones and survivors, transitions by position, and hints by position and flags. Filter disabled threat moves on read. Only empty-history entries reuse exact values or decisive bounds. Strip the resource prefix when storing ko and restore it on read. See [data structures](SEARCH_DATA.md).

Reset interval history after target growth or loss, acquiring external liberties, extending or capturing chains containing outside stones, or leaving a strongly connected component. Keep resource consumption. A played chain whose capture requires irreversible target or wall change can also reset history if its point was vacant throughout the interval.

## Output and budget

- `--show-value-line` checks only that defense reaches at least the established value or attack at most it. Recheck hints under actual history. When already losing outright, any legal move suffices. Length is unrestricted. Record invalidations, terminal reason and, on repetition, prior ply and cycle balances.
- `--show-initial-values` includes pass and every legal `XQ` move with inherited history. Terminal boards return an empty list.
- Share the default ten million evaluations between value and details. Return `Unknown` before establishing the value, otherwise keep it with `pv=Unknown` or `initial=Unknown` for incomplete detail. Use `--move-budget` and `--stats` for [accounting](VERIFICATION.md#native-benchmarks).
