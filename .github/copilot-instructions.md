# Development in golver

- See [docs/DESIGN.md](../docs/DESIGN.md) for crate boundaries. Keep `tsumego_core` independent of SGF and I/O.
- [docs/GAME_MODEL.md](../docs/GAME_MODEL.md) defines game values. [docs/SEARCH.md](../docs/SEARCH.md) describes the running solver. [docs/SEARCH_DESIGN.md](../docs/SEARCH_DESIGN.md) identifies the main search path and the contracts for changing each component.
- Keep fixture expectations alongside their SGF in [fixtures/sgf](../fixtures/sgf/README.md). Use exact game values for semantic regressions and the benchmark for search counts and timings.
- Follow [docs/VERIFICATION.md](../docs/VERIFICATION.md) for Rust, Lean, Wasm, and benchmark commands.
