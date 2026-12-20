# Adding a regression case

Create a directory under `fixtures/sgf/cases/` with a `problem.sgf` and a `case.toml`. For example, [one_move_capture](one_move_capture/) uses the following expectations.

```toml
note = "Black captures White at ab."

[expect]
load = "ok"
validate = "ok"
life = "Dead"
```

- `load` is `ok` or a [loader error tag](../../../crates/tsumego_sgf/src/error.rs).
- `validate` is `ok` or the error returned by `Setup::game`. The solver requires an explicit playing area (`XQ`).
- `life` is the expected result for the defending group (`Alive`, `Dead`, `Ko` or `Unknown`). Use `-` for checks that do not apply.

For a shared SGF, the optional top-level `sgf` path is relative to `fixtures/sgf/`. Prefer a local `problem.sgf` so that the [fixture editor](../../../web/README.md#local-fixture-editor) can open it.
