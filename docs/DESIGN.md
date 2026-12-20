# Solver architecture

## Entry points

The CLI, Wasm and Axum solve SGF positions with an explicit playing area (`XQ`) through the same [`tsumego_spec::Game` entry point](../crates/tsumego_core/src/solver/tsumego_spec.rs). Results are life, death or ko with four components, as defined by [tsumego-spec](https://gasin.github.io/tsumego-spec/introduction.html). If the budget runs out before the value is established, the result is `Unknown`.

[SGF parsing](../crates/tsumego_sgf/src/lib.rs) can load an unfinished draft. `Setup::game` requires an explicit `XQ` area for CLI validation, analysis and server-side fixture saves. Wasm accepts the area from SGF or the editor. All paths construct the same `Game`. An omitted area and an explicitly empty area (`XQ[]`) are distinct.

The [fixture crate](../crates/tsumego_fixtures/src/lib.rs) handles TOML manifests for the local editor and regression tests. Its tests use the core and SGF crates as development dependencies. The CLI and Wasm builds need only the core and SGF crates from this workspace.

## Current search

Depth-first proof-number search (df-pn) compares values. By default the solver expands positions on demand. In line mode it reconstructs one value-preserving sequence after establishing the value. Tied moves may produce lines of different lengths. To evaluate every legal first move it shares a graph across moves and retains the same comparison procedure when memory limits force it to split the work.

See the [search algorithm](SPEC_SEARCH.md), [life and death checks](TERMINAL.md), [move restrictions](SEARCH_RULES.md) and [data structures](SEARCH_DATA.md).

## History and reuse

Board terminal checks use the stones and surviving targets. Legal plays also depend on the player to move, the ko ban and whether ko threats are still available. Before using a finite proof that reaches a terminal board, the solver checks it against the revisit history. It reuses bounds and exact values at entry points with empty revisit history. See [terminal proofs and caching](SPEC_SEARCH.md#terminal-proofs-and-caching).

## Implementation map

| Source | Responsibility |
| --- | --- |
| [spec_engine.rs](../crates/tsumego_core/src/solver/spec_engine.rs) | Board operations, terminal checks, value comparisons and result assembly |
| [dfpn.rs](../crates/tsumego_core/src/solver/spec_engine/dfpn.rs) · [initial_values.rs](../crates/tsumego_core/src/solver/spec_engine/initial_values.rs) | Proof-number search and evaluation of all legal first moves |
| [history.rs](../crates/tsumego_core/src/solver/spec_engine/history.rs) | Resource consumption, revisits and rational ko values |
| [board_graph.rs](../crates/tsumego_core/src/solver/spec_engine/board_graph.rs), [board_builder.rs](../crates/tsumego_core/src/solver/spec_engine/board_builder.rs) | Board and position indices, expansion, strongly connected components and terminal proofs |
| [entry_cache.rs](../crates/tsumego_core/src/solver/spec_engine/entry_cache.rs) | Bounds and exact values for entries with empty revisit history |
| [finite_proof.rs](../crates/tsumego_core/src/solver/spec_engine/finite_proof.rs), [cnn_order.rs](../crates/tsumego_core/src/solver/spec_engine/cnn_order.rs) | Depth-limited proofs and move ordering |

Check value-only, optimal-line and all-first-move modes separately. Compare exact values, values per move and lines. Use the [work counters](benchmarks/README.md#metrics) to separate history and finite-proof checks, attack simulations and position expansions.

[Verification](VERIFICATION.md) · [Benchmarks](benchmarks/README.md) · [Web clients](../web/README.md)
