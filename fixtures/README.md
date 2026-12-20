# Shared test fixtures

Small tests specific to a single crate can keep their data in `crates/<crate>/tests/`. Use these shared fixtures for cross-component checks.

| Data | Purpose |
| --- | --- |
| [tsumego-spec.json](tsumego-spec.json) | Expected values for examples from the current specification |
| [SGF cases](sgf/README.md) | Loading, validation, moves and results after a sequence |
| [Game model](game_model/README.md) | Small transition graphs for checking history and pass branches against the same expectations in Rust and Lean |
| [Benchmarks](benchmarks/README.md) | Fixed public suite for current search and individual compatibility benchmarks |

Each [SGF case](sgf/cases/README.md) pairs `problem.sgf` with `case.toml`. Under `[expect]`, the SGF crate checks `load` against stable error tags. Integration tests check `validate` and any specified `life` result. For resource differences and the order of ko resource consumption, see `ko_rules.toml` or the static preview expectations.

The static preview and benchmarks reuse SGF inputs. See [verification and measurement](../docs/VERIFICATION.md).
