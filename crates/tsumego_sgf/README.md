# SGF input

golver reads the root node of the first game. Later moves, annotations on those moves and variations do not change the starting position.

## A one-move capture

```sgf
(;SZ[3]PL[B]AB[ba]AW[aa]TR[aa]XQ[ab])
```

Coordinates start at `aa` in the upper left. The first letter is the column and the second is the row. In this [3×3 example](../../fixtures/sgf/cases/one_move_capture/problem.sgf), `ab` is directly below `aa`.

| Property | Meaning |
| --- | --- |
| `SZ[3]` | Square board, 3 intersections per side |
| `PL[B]` | Black plays first. Use `PL[W]` for White. |
| `AB[ba]AW[aa]` | Black stone at `ba`, white stone at `aa` |
| `TR[aa]` | White is defending the marked stone. |
| `XQ[ab]` | Either side may play at `ab`. Passing is also legal. |

## Preparing a position

Use one property per name in the root. If present, `GM` must be `GM[1]` (Go).
Write consecutive points as `AB[ba][ca]` or use an inclusive rectangle such as
`AB[ba:ca]`. Rectangles run from upper left to lower right and expand in row
order for `AB`, `AW`, `TR`, `MA` and `XQ`. Overlaps within one list keep the
first occurrence. The parser rejects concatenated coordinates such as
`AB[baca]` and repeated properties such as `PL[B]PL[W]`.

The root must specify `SZ`, `PL` and at least one `TR` on a stone. To analyze the position, also supply `XQ`.

- Use a board size from 1 to 19. The rectangle containing all stones and playing points, plus a one-point margin wherever the board allows, must fit in 128 intersections.
- Every chain must start with at least one liberty. An empty point outside `XQ` counts as a permanent liberty. A stone outside `XQ` can still be captured, but its point cannot be replayed.
- Mark one stone per target chain. The CLI and public editor accept multiple chains of the same color, for example `TR[aa][cc]`. The defender needs only one to live. The local fixture editor selects a single target.
- Set the playing area explicitly with golver’s `XQ` extension, for example `XQ[ab][bb]`. Include points that may become empty after captures. `MA` marks are for display only and must fall on stones. They do not define walls.
- A missing `XQ` is valid in a draft. Analysis requires an area. `XQ[]` explicitly allows no board plays.

From the repository root, check the example without solving it. Successful validation prints `Ok`.

```sh
cargo run --release --locked -p tsumego_cli -- validate --sgf fixtures/sgf/cases/one_move_capture/problem.sgf
```

[Run the solver](../../README.md#solve-an-sgf-from-the-command-line) or replace the example path with your SGF.

Use `solve` for the overall result, `solve --show-value-line` for one optimal sequence or `solve --show-initial-values` for the value of each legal first move. All three require `--sgf FILE`. See `target/release/tsumego_cli solve --help` for search limits and [model options](../../models/README.md).

### Reading a ko result

For [direct ko](../../fixtures/benchmarks/spec-v1/ko-001.sgf), the default output is `Ko`. Add `--stats` for the exact value on standard error, or use the following command for one line.

```sh
target/release/tsumego_cli solve --sgf fixtures/benchmarks/spec-v1/ko-001.sgf --show-value-line
```

```text
value=Ko(0,1/2,0,0,1/4)
pv=[ba ca ba* ca*]
end=Revisit { first_seen_at: 2, difference: [0, 0] }
```

The five entries are μ for passes, μ for ko threats, resistance ρ, β for passes and β for ko threats. A star marks a recapture paid for with a ko threat. The position after move four repeats the position after move two. Both resource balances over that cycle are zero.

## Rust API

Read a [`Setup`](src/lib.rs) with `load_setup(path)` or `parse_setup(text)`. Call `game()` to validate it for analysis. [Serialization](src/encode.rs) writes the supported root properties and preserves the distinction between missing and empty areas.

```rust
let setup = tsumego_sgf::parse_setup("(;SZ[3]PL[B]AB[ba]AW[aa]TR[aa]XQ[ab])")?;
let game = setup.game()?;
let sgf = setup.to_sgf();
```

## Errors and tests

[`SgfError`](src/error.rs) distinguishes parsing and I/O errors. Their stable tags are `SgfParse` and `Io`. [`LoadProblemError`](src/error.rs) delegates `stable_tag` to its underlying SGF or [validation error](../tsumego_core/src/validation_error.rs).

[`load_sgf_fixture_cases`](../tsumego_fixtures/src/fixture_cases.rs) reads [shared cases](../../fixtures/sgf/cases/README.md). The [loader tests](../tsumego_fixtures/tests/sgf_load.rs) check only `[expect].load`. The [integration tests](../tsumego_fixtures/tests/sgf_acceptance.rs) check `[expect].validate` and the expected life status.
