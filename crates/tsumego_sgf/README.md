# tsumego_sgf

Read and write a root position with [`Setup`](src/lib.rs). Use `load_setup(path)` for a file or `parse_setup(text)` for a string. The setup contains the board and player, all target representatives (`TR`) and the playing area (`XQ`).

```rust
let setup = tsumego_sgf::parse_setup("(;SZ[3]PL[B]AB[ba]AW[aa]TR[aa]XQ[ab])")?;
let game = setup.game()?;
let sgf = setup.to_sgf();
```

Use `setup.game()` to validate the position for analysis. Drafts may omit `XQ`. An explicit `XQ[]` supplies an empty area. [Serialization](src/encode.rs) preserves this distinction, target order and `MA` marks. It writes the supported root properties only. Comments, variations and subsequent moves are omitted.

See the [worked example](../../README.md#solve-an-sgf-from-the-command-line) and [solver entry points](../../docs/DESIGN.md#entry-points).

## Errors and tests

[`SgfError`](src/error.rs) distinguishes parsing and I/O errors. Their stable tags are `SgfParse` and `Io`. [`LoadProblemError`](src/error.rs) delegates `stable_tag` to its underlying SGF or [validation error](../tsumego_core/src/validation_error.rs).

[`load_sgf_fixture_cases`](../tsumego_fixtures/src/fixture_cases.rs) reads [shared cases](../../fixtures/sgf/cases/README.md). The [loader tests](../tsumego_fixtures/tests/sgf_load.rs) check only `[expect].load`. The [integration tests](../tsumego_fixtures/tests/sgf_acceptance.rs) check `[expect].validate` and the expected life status.
