# Development in golver

- See [docs/DESIGN.md](../docs/DESIGN.md) for crate boundaries. Keep `tsumego_core` independent of SGF and I/O.
- [tsumego-spec](https://gasin.github.io/tsumego-spec/v3/formal-model.html) defines game values. [docs/DESIGN.md](../docs/DESIGN.md#current-search) describes the current search.
- Keep current-spec expectations in [fixtures/tsumego-spec.json](../fixtures/tsumego-spec.json). Use exact game values for semantic regressions and the [benchmark](../docs/benchmarks/README.md) for work counts and timings.
- Follow [docs/VERIFICATION.md](../docs/VERIFICATION.md) for Rust and Wasm checks. Run the [public benchmark](../docs/benchmarks/README.md#reproduce-the-comparison) for search changes.
