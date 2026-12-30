# Solver architecture

## Entry points

The CLI, Wasm and Axum solve SGF positions with an explicit playing area (`XQ`) through the same [`tsumego_spec::Game` entry point](../crates/tsumego_core/src/solver/tsumego_spec.rs). Results are life, death or ko with five components under [Tsumego Specification 2.0.0](SPEC_SEARCH.md#repetition). If the budget runs out before the value is established, the result is `Unknown`.

[SGF parsing](../crates/tsumego_sgf/src/lib.rs) can load an unfinished draft. `Setup::game` requires an explicit `XQ` area for CLI validation, analysis and server-side fixture saves. Wasm accepts the area from SGF or the editor. All paths construct the same `Game`. `Setup.problem.targets` holds all initial representatives in SGF order. An omitted area and an explicitly empty area (`XQ[]`) are distinct.

The [fixture crate](../crates/tsumego_fixtures/src/lib.rs) handles TOML manifests for the local editor and regression tests. Its tests use the core and SGF crates as development dependencies. The CLI and Wasm builds need only the core and SGF crates from this workspace.

## Current search

Fresh positions and trial continuations use the same [on-demand search](SPEC_SEARCH.md#entry-points). Depth-first proof-number search (df-pn) expands positions as needed. The output mode determines whether to resolve one value, reconstruct a value-preserving line or evaluate every legal first move. First moves share a graph within a search. A browser retry after a memory limit creates a fresh graph and replays the prefix.

On native builds, `Game::solve`, continuation searches and forced-line scoring use a 32 MiB stack. A preview with at least two passes also uses the search stack because a revisit can require auxiliary search. Shorter pass histories can be previewed on the caller’s thread. Wasm reserves its stack at link time.

See the [search algorithm](SPEC_SEARCH.md), [life and death checks](TERMINAL.md), [move restrictions](SEARCH_RULES.md) and [data structures](SEARCH_DATA.md).

## History and reuse

Board terminal checks use the stones and surviving targets. The player to move and ko ban determine which plays require payment. Both players can always spend threats in the main game. Auxiliary searches impose their own restrictions. Before reusing a terminal proof, the solver checks it against the revisit history. It reuses bounds and exact values at entry points with empty revisit history. See [terminal proofs and caching](SPEC_SEARCH.md#terminal-proofs-and-caching).

## Implementation map

| Source | Responsibility |
| --- | --- |
| [spec_engine.rs](../crates/tsumego_core/src/solver/spec_engine.rs) | Root preparation and search orchestration |
| [grid.rs](../crates/tsumego_core/src/solver/spec_engine/grid.rs) | Grid geometry, connectivity, captures and setup checks |
| [normalization.rs](../crates/tsumego_core/src/solver/spec_engine/normalization.rs) | External walls, playable regions and projection at history resets |
| [epoch.rs](../crates/tsumego_core/src/solver/spec_engine/epoch.rs) | Revisit history and checks for terminal proof reuse |
| [replay.rs](../crates/tsumego_core/src/solver/spec_engine/replay.rs) | Trial moves, revisit reporting and reconstruction of one optimal line |
| [board_terminal.rs](../crates/tsumego_core/src/solver/spec_engine/board_terminal.rs) · [move_generation.rs](../crates/tsumego_core/src/solver/spec_engine/move_generation.rs) | Board checks shared between generation and evaluation, legal moves and candidate restrictions |
| [dfpn.rs](../crates/tsumego_core/src/solver/spec_engine/dfpn.rs) · [initial_values.rs](../crates/tsumego_core/src/solver/spec_engine/initial_values.rs) | Proof-number search and evaluation of all legal first moves |
| [history.rs](../crates/tsumego_core/src/solver/spec_engine/history.rs) | Resource consumption, revisits and rational ko values |
| [board_graph.rs](../crates/tsumego_core/src/solver/spec_engine/board_graph.rs), [board_builder.rs](../crates/tsumego_core/src/solver/spec_engine/board_builder.rs) | Board and position indices and on-demand expansion |
| [board_proofs.rs](../crates/tsumego_core/src/solver/spec_engine/board_proofs.rs) | Terminal proof propagation and parent links |
| [entry_cache.rs](../crates/tsumego_core/src/solver/spec_engine/entry_cache.rs) | Bounds and exact values for entries with empty revisit history |
| [cnn_order.rs](../crates/tsumego_core/src/solver/spec_engine/cnn_order.rs) | CNN move ordering |
| [training.rs](../crates/tsumego_core/src/solver/spec_engine/training.rs) | Independent searches for move-order training data |

Check value-only, optimal-line and all-first-move modes separately. Compare exact values, values per move and lines. Use the [work counters](benchmarks/README.md#metrics) to separate history-aware checks, attack simulations and position expansions.

[Verification](VERIFICATION.md) · [Benchmarks](benchmarks/README.md) · [Web clients](../web/README.md)
