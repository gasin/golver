# tsumego_sgf

Read the root node of an SGF into a [Problem](../tsumego_core/src/problem.rs). See the [worked example](../../README.md#solve-an-sgf-from-the-command-line) and [solver entry points](../../docs/DESIGN.md#entry-points).

- [`load_setup`](src/lib.rs) and `parse_setup` preserve all targets and the playing area. Call `setup.game()` to validate the position for analysis.
- [`load_problem`](src/lib.rs) reads a single-target position without returning its playing area.
- [`parse_sgf_to_problem`](src/lib.rs) takes SGF text directly.

## Errors and tests

[`SgfError`](src/error.rs) distinguishes parsing and I/O errors. Their stable tags are `SgfParse` and `Io`. [`LoadProblemError`](src/error.rs) delegates `stable_tag` to its underlying SGF or [validation error](../tsumego_core/src/validation_error.rs).

[`load_sgf_fixture_cases`](src/fixture_cases.rs) reads [shared cases](../../fixtures/sgf/cases/README.md). The [loader tests](tests/fixtures.rs) check only `[expect].load`. The [integration tests](../tsumego_integration/tests/sgf_acceptance.rs) check `[expect].validate` and the expected life status.
