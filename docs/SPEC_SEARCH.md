# Search algorithm

The SGF supplies an explicit playing area (`XQ`). The defender owns the targets and maximizes the value. The attacker minimizes it. Death ranks below ko, and ko below life. See the [v3 migration guide](V3_MIGRATION.md) for changes in ko scoring. See [rules and assumptions](SEARCH_RULES.md) for the status of shortcuts and [data structures](SEARCH_DATA.md) for storage.

## Entry points

[`Game::solve` and `Game::continue_after`](../crates/tsumego_core/src/solver/tsumego_spec.rs) check the initial board and stop at the [first terminal position](SEARCH_RULES.md#first-terminal-position). Trial play checks just the requested move at each step and adjudicates revisits. It generates the full list of legal moves only at the end of the prefix. A replay without an output request returns the legal moves at an open position without running df-pn.

For an open position with a requested output, [`solve_open_position`](../crates/tsumego_core/src/solver/spec_engine.rs) starts one on-demand graph. Node zero is the position being solved. Earlier visits in the current interval get graph IDs for history checks. Resource totals carry over from the start of play.

| Mode | Request | Search |
| --- | --- | --- |
| `Value` | CLI default or Axum | Resolve the optimum. A winning move suffices |
| `ValueLine` | `--show-value-line` | Establish the value, then reconstruct one optimal line with history |
| `InitialValues` | `--show-initial-values` or browser | If the board check leaves play open, compare all legal moves including pass and take the optimum |

All three modes share df-pn comparisons, [deferred registration](SEARCH_DATA.md#deferred-registration), internal move ordering and [proof propagation](SEARCH_DATA.md#proofs-and-entries). Only `Value` and `ValueLine` at ply zero can end the value search immediately when a proof reaches the root. Trial play requires checking the prefix. `InitialValues` must still evaluate the other moves.

### All first moves and memory limits

[Shared search](../crates/tsumego_core/src/solver/spec_engine/initial_values.rs) covers all legal first moves in two batches.

1. Within the [restricted candidate set](SEARCH_RULES.md#order-of-application), try moves with more on-board neighbors on the trimmed board first, ignoring occupancy. Keep generation order on ties and try pass last in this batch.
2. Evaluate every legal placement omitted by the area, dame, pocket or wall-cut rules in row-major order.

Both batches reuse boards and proofs. Within the first batch, the solver can also try the point that refuted a previous first move. It rechecks legality and value. Stream results in completion order. The Rust API and CLI return placements in row-major order followed by pass. The browser sorts by value for the player to move.

The browser and CLI share the bundled model and first-move order by default. The CLI supports `--model`.

On browser memory exhaustion, discard the affected worker, keep established moves and evaluate remaining moves separately. A second split can evaluate individual replies. Replay from the original problem and run df-pn per branch. When splitting by reply, a winning reply settles that branch immediately. If a [split retry](../web/browser/split-search.js) cannot finish every first move, a proven life for the defender to move or death for the attacker to move still settles the position. Keep the move table incomplete and out of the variation cache. The UI time limit covers all attempts. Display established results as they arrive and mark ko optimal only after comparing every move.

Both shared and split searches first test a win for the previous player. After an attack, one reply reaching at least ko rules out death. Proving death requires every reply. Try the opposite boundary next, then refine ko on the expanded graph.

### Proof-number search

[Depth-first proof-number search](../crates/tsumego_core/src/solver/spec_engine/dfpn.rs) asks whether defense can reach or exceed a threshold, with either inclusive or strict comparison. After testing life and death, defense tries to attain the upper bound. Failure lowers it. On attack, test whether defense can exceed the lower bound. Success raises it. Only matching bounds establish a value.

For $n$ candidates and zero-based rank $i$, start an unexplored child at proof number 1 and disproof number $1 + i \times n$. For the player to move take the minimum unresolved child disproof number and the sum of child proof numbers respectively. Explore the minimum. Switch at $s + 1$ for runner-up $s$. After rejecting a move, allow $2s + 1$ for defense proving life, attack proving death and either side comparing ko. Respect parent limits. When the leading move loses outright, reset an unexplored new leader's disproof number to 1.

Resume suspended branches at the same comparison and history. With multiple candidates, recheck previously acquired proofs. Across a history reset, match the main-game position including its ko ban. Otherwise check repetition and ancestor ranks. This check never expands an unexplored child.

## Board and history checks

Trim to stones, playable points and their on-board neighbors, up to 128 points. A board comprises stones and surviving representatives, one per initial target chain. A captured target stays gone if a stone returns. Position adds turn and ko ban. State adds the current revisit history and the resource totals from the beginning.

Trial plays and displayed first moves use the full `XQ` area. Chains, liberties and captures use the whole board, including points outside `XQ`. `MA` is a display mark. A move needs a liberty after capture. Only internal [move generation](../crates/tsumego_core/src/solver/spec_engine/move_generation.rs) applies the [candidate restrictions](SEARCH_RULES.md#order-of-application), allowing paths through capturable stones.

A placement sets a ko ban on the captured point if it captures one stone inside the area and leaves the new stone alone with that point as its only liberty. Other moves clear the ban. Playing at the banned point spends a ko threat. Pass is always legal during play and switches turns.

Run the [life and death checks](TERMINAL.md) first. During move generation, complete capture, [death in every marked component](TERMINAL.md#sealed-components), external liberties and eye checks can settle a child immediately. Only the real attacking wall separates components. Search still uses one history for the whole position.

### Resource balances

Each resource has its own event sequence. An ordinary placement contributes to neither. See [storage](SEARCH_DATA.md#history-and-resources) for the long-run mean of each running balance.

| Event | Defender | Attacker |
| --- | ---: | ---: |
| Pass | +1 | −1 |
| Recapture spending a ko threat | −1 | +1 |

### Repetition

For a new position, continue play. For a repeat, sum each resource's events since the previous identical position, including turn and ban. Apply the first matching row.

| Cycle | Decision |
| --- | --- |
| Nonzero pass or ko-threat balance | First nonzero balance in that order gives life if positive, death if negative |
| A threat was spent | Ko with ρ = 0 |
| No pass | Life |
| Otherwise | End play and evaluate the balanced pass loop |

[Auxiliary search](../crates/tsumego_core/src/solver/spec_engine/rho.rs) starts from the repeated position and its pass successor. Each has fresh history. Only the successor clears the ban. Call the attack start a and the defense start d.

First allow only the attacker to spend ko threats. δ is zero for a forced capture without payment, infinite when capture cannot be forced, and otherwise one plus the number of defender passes before the first payment under optimal play. The attacker minimizes and the defender maximizes.

| δ(d) | Ruling |
| --- | --- |
| ∞ | Alive |
| 0 | Allow only the defender to pay. If the defender can force a position with nonzero delay, return Ko with ρ = 0. Otherwise return Dead. |
| Positive and finite | Ko with ρ = (δ(a) + δ(d)) / 2 |

The zero-delay row tests the specification's **Kill(d)**. The attacker must force capture without paying for every finite window in which the defender may pay. The window counts both players' moves, including passes. Equivalently, the defender must have no way to force escape from the zero-delay region while only the defender may pay. This lets the solver test Kill without enumerating window lengths.

Order ko results lexicographically by **(U, μk)** with **U = μp + ρ/2**. The two means use the main line alone. A finite positive ruling adds (δ(a) + δ(d)) / 4 once. A balanced paid cycle and an escape at delay zero leave U = μp. Equal pairs share the same value regardless of the ruling or the selected line.

With known positive finite δ(d), passing gives 0 ≤ δ(a) ≤ δ(d). Shift μp by δ(d)/4 for a lower bound and δ(d)/2 for an upper bound. Both bounds retain μk. If capture without payment fails, a positive finite delay contributes at least 1/4 and infinite delay gives life. A lower bound can prove a threshold and an upper bound can refute one. For a strict threshold, equality refutes it. The solver requests an exact ruling when the known bounds do not decide the comparison. It does not infer a delay from cache size.

[DFPN](../crates/tsumego_core/src/solver/spec_engine/rho/reach.rs) shares board IDs and certified proofs with the main search. Lazy bounds can settle a comparison. Replay requires an exact ruling. A back edge or an interrupted proof cannot certify infinite delay.

### Auxiliary search

The default build uses `rho-dfpn` for on-demand expansion, `rho-reuse` for implications between queries and `rho-lazy` for bounds. The [auxiliary solver](../crates/tsumego_core/src/solver/spec_engine/rho.rs) uses a least fixed point over cached transitions when `rho-dfpn` is disabled.

- `Limit(0)` tests forced capture with no payments. For positive k, `Limit(k)` allows only the attacker to pay. Any first payment must occur before the defender has passed k times.
- `Capture` allows only the attacker to pay, without a pass deadline. Failure gives infinite delay.
- `Escape` tests whether the defender can force an exit from the zero-delay region when only the defender can pay.

A short probe can yield after roughly 128 work units. The search retains completed proofs, clears unresolved dependencies and charges the work to the original budget. A shared proof must cover paid replies whenever the query allows them. See the [auxiliary checks](../experiments/rho/README.md) for the optional `rho-safety` shortcut and comparison commands.

## Comparisons and ordering

Check compatible proofs and immediate terminal wins before hints or CNN scoring. After a paid recapture, the opponent may be able to spend a threat and restore the preceding position in the same interval. Check [corner bent four](TERMINAL.md#corner-bent-four) after terminal and repetition checks but before using the paid reply. That reply gives an upper bound if defense recaptured first or a lower bound if attack recaptured first. If the bound settles the comparison, skip expanding the recapture position. The position can already have a graph ID.

**Classification.** When a move fits several categories, check category 1 first, then 11, then attacking eye fills in 7. Otherwise use the highest applicable priority.

**Search order.** Try the resulting categories from 1 to 11. Category 11 comes after pass. Break ties in row-major order unless specified below.

1. Winning terminal moves, then revisits with a final value. Revisits requiring auxiliary search use normal ordering.
2. Previous best comparison move for the same main-game position, including cutoff hints.
3. Capture of some but not all targets.
4. A winning reply against a sibling, rechecked here. Skip this promotion for an immediately capturable attacking chain, even with the CNN disabled.
5. Other captures without creating a ko ban.
6. Ordinary moves. Score groups of at least four by descending CNN score when enabled. Promote attacking connections and pressure on target liberties. Penalize self-atari and ko, charging ko captures only once. Promote defensive liberty gains. Adjust by reply history.
7. Attacking fills surrounded by one friendly nonexternal chain.
8. Isolated defensive plays with one liberty.
9. Defensive moves from 4–6 that create no ko ban and leave the played chain open to capture on its sole playable liberty.
10. Pass.
11. Plays forming chains of three or more with one liberty.

For the defender, a move that creates a ko ban stays ordinary if it falls outside 1–3. A refuting reply at B can promote playing B first within unvisited moves of the same class 1–6. Leave suspended branches and displayed move order unchanged. Noncapturing replies by either side may use [deferred registration](SEARCH_DATA.md#deferred-registration).

[Reply scores](../crates/tsumego_core/src/solver/spec_engine/reply_history.rs) key on side, previous point including pass and reply point. Skip missing predecessors and pass replies. Reward a favorable comparison after new expansion. Penalize outright loss only. Subtract $s/8$ rounded toward zero from score $s$, then add or subtract 128. Stably sort ordinary rank $i$ by increasing $256i - s$ using generation-time scores across suspensions. Share hints across histories, always recomputing values.

- [CNN](../crates/tsumego_core/src/solver/spec_engine/cnn_order.rs) options include pooling into nine regions or preserving positions with four directional scans and local 5×5 features. The bundled network scores empty area points including banned points. See [training](../models/TRAINING.md).
- [Similar positions](../crates/tsumego_core/src/solver/spec_engine/similar_order.rs) suggest ordinary moves that won in the source position. Only their order carries over. Search checks the value in the current history. Use `--no-similar-order` or `--similar-order` where supported. Match turn, ban, survivors and flags. Each of three disjoint partitions indexes 2,048 buckets holding the two most recent distinct positions per bucket. One or two changed intersections always leave a partition unchanged. Also accept three changes if a lookup finds a match. Verify the full board distance and prefer the closest match, breaking ties by recency. Rank remaining moves lazily.
- [--threat-order](../crates/tsumego_core/src/solver/spec_engine/move_generation.rs) temporarily gives the opponent another turn with the current ban cleared. Prioritize legal ordinary plays blocking complete capture, external liberties or two independent regions.

## Terminal proofs and caching

A finite terminal proof needs one witness on the winner’s turn and all retained replies on the opponent’s. Its validity under unrestricted play relies on the [move restrictions](SEARCH_RULES.md#move-pruning) preserving the value. Reuse a proof only when its [table](SEARCH_DATA.md#proofs-and-entries) matches the current availability of ko threats.

Ranks strictly decrease along proof paths. Reject a proof if an earlier position in the current interval has a lower rank for the same winner.

- The current position has already passed the board and repetition checks.
- A child being considered for expansion still needs a repetition check before applying the rank test. A board terminal takes precedence over repetition. An irreversible move starts a fresh interval.

A missing proof gives no bound. Continue the comparison under the current history.

Cache board tests by stones and survivors, transitions by position, and main-game hints by position. Only empty-history entries reuse exact values or decisive bounds. Strip the resource prefix when storing ko and restore it on read. See [data structures](SEARCH_DATA.md).

Reset interval history after target growth or loss, acquiring external liberties, extending or capturing chains containing outside stones. Keep resource consumption. A played chain whose capture requires irreversible target or wall change can also reset history if its point was vacant throughout the interval.

## Output and budget

- `--show-value-line` checks only that defense reaches at least the established value or attack at most it. Try immediate wins first. If a win was proved before a move hint was recorded, use a proven winning child as the hint. Recheck the move under the actual history. When already losing outright, any legal move suffices. Length is unrestricted. Record the terminal reason and, on repetition, the prior ply and either cycle balances or the auxiliary ruling.
- `--show-initial-values` uses the inherited history for every legal `XQ` move and pass. If a [board check](TERMINAL.md#board-checks) settles the root first, the CLI prints the value without any `move` lines. This includes [early decisions](SEARCH_RULES.md#why-history-matters) where the specification would still allow play.
- By default the CLI shares a budget of ten million evaluations between the value and any requested details. Return `Unknown` before establishing the value, otherwise keep it with `pv=Unknown` or `initial=Unknown` for incomplete detail. Use `--move-budget` and `--stats` for [accounting](benchmarks/README.md#metrics).
- An interrupted `InitialValues` request preserves exact moves in `Report::initial_progress`. A winning move or a history-compatible proof of a win for the mover also settles the root value. Check `initial_complete` to distinguish a terminal root with no moves from an unfinished list.
- Interactive [browser analysis](../web/README.md#browser-behavior) uses memory and time limits. Each Wasm search with memory monitoring enabled defaults to the engine ceiling of one billion evaluations. The static fixture build uses ten million per run.
