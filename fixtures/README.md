# Shared test fixtures

Small tests specific to a single crate can keep their data in `crates/<crate>/tests/`. Use these shared fixtures for cross-component checks.

| Data | Purpose |
| --- | --- |
| [tsumego-spec.json](tsumego-spec.json) | Expected values for examples from the current specification |
| [SGF cases](sgf/README.md) | Loading, validation, moves and results after a sequence |
| [Benchmarks](benchmarks/README.md) | Fixed public suite for current search |

Each [SGF case](sgf/cases/README.md) pairs `problem.sgf` with `case.toml`. Under `[expect]`, the [loader tests](../crates/tsumego_fixtures/tests/sgf_load.rs) check `load` against stable error tags. Integration tests check `validate` and any specified `life` result. The [static examples](tsumego-spec.json) also check exact ko values.

The browser client and benchmarks reuse SGF inputs. See [verification and measurement](../docs/VERIFICATION.md).
