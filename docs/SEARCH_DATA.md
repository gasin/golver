# Search data structures

[Search](../crates/tsumego_core/src/solver/spec_engine.rs) checks the board, repetition and terminal proofs in that order. Positions reached through different histories can share layouts and transitions. See [Search algorithm](SPEC_SEARCH.md) for the conditions on reuse.

| Owner | Scope |
| --- | --- |
| [BoardContext](../crates/tsumego_core/src/solver/spec_engine/board_context.rs) | Geometry, life tests, statistics and the evaluation budget |
| [BoardBuilder](../crates/tsumego_core/src/solver/spec_engine/board_builder.rs) | Positions, moves and a growing proof table shared across first moves |
| [Frame and Branch](../crates/tsumego_core/src/solver/spec_engine/dfpn.rs) | Proof numbers for one comparison on one path |
| [Epoch](../crates/tsumego_core/src/solver/spec_engine/epoch.rs) | Current revisit interval, including trial visits translated to position IDs in play order |
| [EntryCache](../crates/tsumego_core/src/solver/spec_engine/entry_cache.rs) | Values and bounds at the start of an interval |
| [MoveHints](../crates/tsumego_core/src/solver/spec_engine/move_hints.rs) | One ordering hint per main-game position |

All three output modes build the graph on demand. Trial play starts without a graph. A search from the displayed position assigns IDs to the active history. Independent probes can use `ProofMode::Disabled` to read positions directly without reusing graph proofs.

Internal `Stop` values distinguish a limit, a proof of the root winner and an error. Only a limit permits [partial results](SPEC_SEARCH.md#output-and-budget).

## Geometry and layouts

[Input conversion](../crates/tsumego_core/src/solver/tsumego_spec.rs) stores the area, trimmed width and origin, orthogonal and diagonal neighbors, wall stones and their neighbors. Number points from the top left in row-major order. Use `u128` for up to 128 points and `u64` adjacency for up to 64. Start a flood with a neighbor lookup. Even on larger boards use 64 bits if seeds, traversable points and destinations fit. Eye tests stop once all neighbors are reachable without filling the point.

Share both walls across area, dame and capture tests. Extend the attacking wall by a newly connected chain. Recompute after captures outside the area because new external liberties can appear. Sibling attacks reuse one surviving target chain. Start the component flood from that whole chain and recompute the room and its eyes against the current wall for each move.

A layout stores attacking stones, defending stones and surviving initial representatives. Choose once per problem.

| Format | Bytes | Contents |
| --- | ---: | --- |
| [Packed](../crates/tsumego_core/src/solver/spec_engine/board_graph/packed_layout.rs) | 8 | Two bits per mutable point and one per mutable representative if the total fits in 64 bits |
| Full | 48 | Three `u128` masks |

Mutable points include playable intersections and initially occupied points, excluding initial walls. This includes capturable stones outside the area. Share fixed wall stones and targets. Unpack before move generation. [Layout indices](../crates/tsumego_core/src/solver/spec_engine/board_graph.rs) use `u32` IDs and check hash matches against full contents.

### Layout projection after a wall cut

Initial walls are constant within a problem. The packed format restores them on decode. [R4](SEARCH_RULES.md#sealed-layouts) also lets the [graph builder](../crates/tsumego_core/src/solver/spec_engine/board_builder.rs) share a layout across different stones behind a wall formed during play. It fills the sealed area with attacking stones so the front stays connected to external air.

A changed layout needs an explicit child ID. A deferred edge can reconstruct only a single added stone. Trial play keeps the actual board. To display a solution line, replay each chosen move on that board so the fill never appears in the output.

## Position graph

A position adds turn and ko ban to a layout ID. Without a ban, index two `u32` slots per layout by turn. With a ban, check hash candidates against position records. A pass changes position while keeping the layout.

| Record | Bytes | Encoding |
| --- | ---: | --- |
| `BoardNode` | 12 | Four-byte layout ID. Metadata uses 40 bits for edge offset, 8 for count, 1 for threat move presence, 2 for terminal status, 8 for ban, 1 for turn and 1 for completed enclosure check |
| `BoardEdge` | 6 | Four-byte child ID and two bytes for point (0–127 or pass 128) and flags for irreversible, conditionally irreversible, large self-atari and checked nonterminal moves |

An all-ones offset denotes an unexpanded node. A move at the banned point needs a threat. Subtract its presence from the count when threats are disabled. Keep outgoing edges contiguous. Allocate positions, growing proofs, terminal statuses and ban-free ID pairs in blocks of 4,096 to avoid copying large arrays.

Cache unchecked, ongoing, alive or dead per layout. Share life checks across separated regions by target-side stones and survivors. Enclosed death requires the full layout. Skip that test if already ruled out during generation and copy terminal status into the expanded node.

### Suspended comparisons

`Frame` holds unresolved moves, proof and disproof numbers, selected child, runner-up disproof number and best rejected move and bound. `Branch` stores the parent edge offset, point, initial disproof number, priority and ordering score. Allocate a child frame only on first suspension. Drop suspended work when the comparison finishes.

### Deferred registration

Record each child's offset in the parent's edge list before filtering ko moves or sorting candidates. The list stays in generation order. Inspection, registration and resumption use the same offset, even if another visit has already attached the child.

All three modes defer eligible replies below the root. The root always registers its retained moves.

- Propagate a one-ply terminal win without threats directly to the parent. The parent still needs revisit checks. If line reconstruction reaches this position, expand it again to recover the winning move.
- Register passes, captures, known terminals and R4 layout changes immediately. Link existing positions. Other new placements on either side can wait.
- For attacks, generation rules out immediate death. Check life on traversal. For defenses, keep the usual one-ply check in move order. Attach a terminal immediately. Otherwise remember the negative check on the edge and transfer it to the layout on traversal.
- Keep the edge with child ID `u32::MAX`. Reconstruct by adding one stone, switching turn and clearing the ban. Count pending replies when proving all moves.
- On traversal assign an ID and link parent and child once before reuse or revisit checks. Exclude threat moves from proofs without threats.

`board_layouts` counts registered layouts only. Two pending edges to the same layout can repeat the terminal check. Until attachment, a proof found through another parent cannot propagate along that edge. This can change search order and the amount of work before a cutoff.

## History and resources

`Position` contains the reconstructed position, optional ID and cumulative resource statistics. Passes always count. The main game permits paid recaptures throughout. Auxiliary searches have separate keys for each reachability test.

Keep separate `i128` accumulators for passes and ko threats. For each [signed event](SPEC_SEARCH.md#resource-balances) $x$, update only the affected resource. Its $n$ counts events for that resource, so ordinary placements leave both sets unchanged. Primes denote the new values.

```math
\begin{aligned}
n' &= n + 1 \\[0pt]
s' &= s + x \\[0pt]
a' &= a + s'
\end{aligned}
```

On a balanced lap, divide the change in a by the change in n. For a resource with no events on the lap, use s. `KoMeans` holds the unadjusted pair (μp, μk). Applying the resistance correction, or explicitly choosing zero resistance, produces a `Value::Ko` with (U, μk). Only `KoMeans` accepts a correction. Comparisons and the entry cache use `Value`.

Each `Visit` snapshots the current `History`, including both sets of totals and the ply. Scan backward by position ID in the interval or use full position keys off graph. Differences give cycle balances and pass presence. Restore the parent stack and union of occupied points on return. Conditional irreversibility requires the point to have stayed vacant throughout. Irreversible moves start fresh intervals retaining [resource totals](../crates/tsumego_core/src/solver/spec_engine/history.rs).

The [auxiliary search](../crates/tsumego_core/src/solver/spec_engine/rho.rs) caches an exact `Rank` per starting configuration. Delays can be zero, positive or infinite. At zero delay the defense start also requires an escape test. A failed escape is stored as `Killed`, while a successful escape retains `Zero`. The attack start needs only the delay.

## Proofs and entries

Each on-demand search keeps one [propagation table](../crates/tsumego_core/src/solver/spec_engine/board_proofs.rs). The main game allows both sides to pay. A board proof transfers to an auxiliary game when it needs no paid winning moves and covers all paid replies. Auxiliary results never overwrite main-game proof distances.

The table stores a winner and a `u32` upper bound on terminal distance per position. During propagation track unresolved counts and notifying parents. Store up to two parents inline. With more, store the second onward in reusable shared links.

`ProofCheck` compares a proof with the minimum ancestor rank for the same winner. An ancestor can gain a proof after entry, so each sibling scan reads the latest ranks at most once per winner. The scan borrows the graph and history immutably, so neither can change before the scan ends. See [proof reuse](SPEC_SEARCH.md#terminal-proofs-and-caching).

Cache only main-game entries with empty revisit history. Use the position ID or the full off-graph position, including turn and ko ban. One byte per indexed position stores the winner or an empty slot. Hash other exact values and bounds once per key.

Store the pair (U, μk) relative to entry. Subtract the two prefix balances on insertion and add them back on lookup. Each balance is an integer, so shifting a reduced fraction by $k$ preserves its denominator and requires no further reduction ($\gcd(n+kd,d)=\gcd(n,d)$). The pass-loop correction can change the denominator and still requires reduction. Translation preserves ties for the same first revisit and ruling. A lower or upper bound remains directional until the bounds coincide.

## Ordering and output

- One hint byte per graph position encodes missing as 0, point plus one or pass as 255. Sibling hints last for one parent.
- Allocate zeroed signed 16-bit reply scores lazily for $2 \times 129 \times 128$ entries (turn, previous move, reply), totaling 64.5 KiB. See [score updates](SPEC_SEARCH.md#comparisons-and-ordering).
- [CNN features](../crates/tsumego_core/src/solver/spec_engine/cnn_order.rs) encode both colors, area, targets, ban and board membership in six bits. The spatial model combines a 5×5 neighborhood and distance-decayed global features. Keep the trained model’s channel numbering. The main game uses channel 3 for attack and 7 for defense. Cache all scores by position and channel in 1,024 slots. The local model uses 32,768 individual slots.
- Line steps carry move, threat use, resulting board and survivors. Attach the terminal reason and any auxiliary ruling to the line. Return first moves separately and restore original coordinates.

## Memory estimates

Release build on x86-64 Linux with Rust 1.94.0. Add hash keys, bookkeeping, parent links, scratch space and spare capacity to the array sizes above.

| Auxiliary data | Bytes |
| --- | ---: |
| Two ban-free IDs and terminal status | 9 per layout |
| Growing `RootFact` | 16 per position in the on-demand table |
| `Position` and `Visit` | 224 current, 144 per history value |
| `Bound` | 192 per hash value |

Graphs and caches last one solve. Distinct turns and bans increase `board_states` separately. Revisiting a position under different histories increases `rule_states`. See [metrics](benchmarks/README.md#metrics).
